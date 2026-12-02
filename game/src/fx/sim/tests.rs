use super::super::draw::particle_sample;
use super::super::lib::{Curve, parse_prim};
use super::super::spawn;
use super::*;
use crate::assets_dir;
use serde_json::Value;

#[test]
#[ignore = "needs imported assets"]
fn meteor_shower_spreads_above_the_emitter_and_falls_vertically() {
    let doc: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("fx/MeteorStorm.json")).unwrap()).unwrap();
    let gt = GlobalTransform::from(Transform::from_xyz(30.0, 20.0, -40.0));
    let mut rng = FxRng(12345);
    for (i, data) in doc["Primitive"].as_array().unwrap().iter().enumerate() {
        let prim = parse_prim(data, &mut vec![]);
        for _ in 0..64 {
            let particle = spawn_particle(&prim, 0.0, &gt, &mut rng, 1.0);
            if i < 2 {
                assert!(particle.pos.y > gt.translation().y + 99.0);
                assert!(particle.vel.y <= -50.0);
                assert!(Vec2::new(particle.vel.x, particle.vel.z).length() < 1e-5);
                assert!(particle_sample(&particle, TICK).0.y < particle.pos.y);
                assert!(prim.along_velocity);
            } else {
                assert_eq!(particle.vel, Vec3::ZERO, "splash motion must not inherit the position cone");
            }
        }
    }
}

#[test]
#[ignore = "needs imported assets"]
fn meteor_streaks_end_at_the_splash_plane_at_their_authored_lifetime() {
    let doc: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("fx/MeteorStorm.json")).unwrap()).unwrap();
    let mut rng = FxRng(13);
    for surface in [0.0, 25.0] {
        let gt = GlobalTransform::from(Transform::from_xyz(10.0, surface, 20.0));
        for (i, data) in doc["Primitive"].as_array().unwrap().iter().enumerate() {
            let prim = parse_prim(data, &mut vec![]);
            for _ in 0..100 {
                let mut p = spawn_particle(&prim, 0.0, &gt, &mut rng, 1.0);
                let horizontal = p.pos.with_y(0.0);
                align_meteor_particle(&mut p, surface);
                assert_eq!(p.pos.with_y(0.0), horizontal);
                assert!((p.pos.y + p.vel.y.min(0.0) * p.life - surface).abs() < 0.001);
                if i < 2 {
                    assert!(p.pos.y > surface);
                    assert!(p.pos.y + p.vel.y * (p.life - 0.01) > surface);
                } else {
                    assert_eq!(p.pos.y, surface, "splashes begin at flight height");
                }
            }
        }
    }
}

#[test]
#[ignore = "needs imported assets"]
fn angle_velocity_uses_its_own_emitter_or_the_position_when_requested() {
    let doc: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("fx/CannonBall_Light_Muzzle.json")).unwrap()).unwrap();
    let mut prim = parse_prim(&doc["Primitive"][0], &mut vec![]);
    let mut rng = FxRng(12345);
    let particle = spawn_particle(&prim, 0.0, &GlobalTransform::IDENTITY, &mut rng, 1.0);
    assert!(particle.pos.length() > 0.0);
    assert_eq!(particle.vel, particle.pos);
    prim.angle_pos_velocity = false;
    prim.vel_ang_dir = [Curve::default(), Curve::default(), Curve(vec![(0.0, -1.0)], None, false)];
    prim.vel_ang_len = Curve(vec![(0.0, 12.0)], None, false);
    prim.vel_ang_len_err = Curve::default();
    prim.vel_ang_min = Curve::default();
    prim.vel_ang_max = Curve::default();
    let particle = spawn_particle(&prim, 0.0, &GlobalTransform::IDENTITY, &mut rng, 1.0);
    assert_eq!(particle.vel, Vec3::NEG_Y * 12.0);
}

#[test]
fn catch_up_emission_is_spread_along_the_frames_motion() {
    let previous = Transform::default();
    let current = Transform::from_xyz(3.0, 0.0, 0.0).with_rotation(Quat::from_rotation_y(0.3));
    for (remainder, x) in [(0.2, 1.0), (0.1, 2.0), (0.0, 3.0)] {
        let at = emitter_transform(previous, current, remainder, 0.3);
        assert!((at.translation.x - x).abs() < 1e-5);
        assert!((at.rotation.angle_between(previous.rotation) - x * 0.1).abs() < 1e-4);
    }
    assert_eq!(emitter_transform(previous, current, 0.0, 0.0), current);
}

#[test]
#[ignore = "needs imported assets"]
fn sos_beacon_keeps_its_fixed_particles_and_pulses_until_released() {
    let mut app = App::new();
    app.init_resource::<Time>().init_resource::<FxLib>().insert_resource(FxRng(123)).add_systems(Update, update_fx);
    let beacon = app.world_mut().resource_scope(|world, lib: Mut<FxLib>| {
        for p in &lib.list[lib.effects["BottleRocket_Light_Impact"]].prims {
            assert!(p.fallback_life.is_infinite());
            assert!(assets_dir().join(format!("fx/tex/{}.png", lib.tex_names[p.tex.unwrap()])).is_file());
            assert!((p.size.at(0.6, 0.0) - p.size.at(50.6, 0.0)).abs() < 0.001);
        }
        spawn(&mut world.commands(), &lib, "BottleRocket_Light_Impact", None, Transform::default(), Transform::default(), false).unwrap()
    });
    app.world_mut().flush();
    for _ in 0..1800 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
        app.update();
        assert_eq!(app.world().get::<Fx>(beacon).unwrap().particle_count(), 9, "SOS beacon must remain visible without accumulating particles");
    }
    app.world_mut().despawn(beacon);
    app.update();
    assert!(app.world().get::<Fx>(beacon).is_none());
}

#[test]
#[ignore = "needs imported assets"]
fn docking_marker_particles_are_bounded_over_a_long_mission() {
    let mut app = App::new();
    app.init_resource::<Time>().init_resource::<FxLib>().insert_resource(FxRng(123)).add_systems(Update, update_fx);
    let marker = app
        .world_mut()
        .resource_scope(|world, lib: Mut<FxLib>| spawn(&mut world.commands(), &lib, "Docking_Point", None, Transform::default(), Transform::default(), false).unwrap());
    app.world_mut().flush();
    for i in 0..9000 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
        app.update();
        if i >= 899 && i % 900 == 899 {
            let fx = app.world().get::<Fx>(marker).unwrap();
            assert!(fx.particle_count() <= 4000, "docking marker grew to {} particles after {} ticks", fx.particle_count(), i + 1);
        }
    }
}

#[test]
#[ignore = "needs imported assets"]
fn mission_effect_particle_counts_do_not_grow_with_elapsed_time() {
    let mut app = App::new();
    app.init_resource::<Time>().init_resource::<FxLib>().insert_resource(FxRng(123)).add_systems(Update, update_fx);
    app.world_mut().resource_scope(|world, lib: Mut<FxLib>| {
        let mut commands = world.commands();
        for name in ["NavyEngine_Light", "Torpedo_Trail", "Damaged Section_Heavy", "Docking_Point"] {
            spawn(&mut commands, &lib, name, None, Transform::default(), Transform::default(), false).unwrap();
        }
    });
    app.world_mut().flush();
    let mut counts = vec![];
    for i in 0..1800 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
        app.update();
        if i == 899 || i == 1799 {
            let total: usize = app.world_mut().query::<&Fx>().iter(app.world()).flat_map(|f| &f.prims).map(|p| p.parts.len()).sum();
            counts.push(total);
        }
    }
    // 20%: thinned smoke spawns by chance (a fractional rate per tick), so the two counts differ by a few percent either way
    assert!(counts[0] > 0 && counts[1] <= counts[0] * 6 / 5, "particle counts at 30/60 seconds: {counts:?}");
}

#[test]
fn detail_scales_spawn_rate_by_camera_distance() {
    assert_eq!(detail_factor(0.1, 0.0), 1.0);
    assert!((detail_factor(0.1, 175.0) - 0.55).abs() < 1e-6);
    assert!((detail_factor(0.1, 1000.0) - 0.1).abs() < 1e-6);
}

#[test]
fn an_effect_off_screen_emits_at_its_low_detail_rate() {
    use bevy::camera::CameraProjection;
    // a camera at the origin looking along +x
    let at = GlobalTransform::from(Transform::IDENTITY.looking_to(Vec3::X, Vec3::Z));
    let clip = PerspectiveProjection { far: 2000.0, ..default() }.get_clip_from_view() * at.to_matrix().inverse();
    let frustum = Frustum(bevy::shape::ViewFrustum::from_clip_from_world(&clip));
    let view = Some((Vec3::ZERO, Some(&frustum)));
    assert_eq!(effect_distance(view, Vec3::X * 30.0), 30.0, "in view: its camera distance");
    assert_eq!(detail_factor(0.1, effect_distance(view, Vec3::X * -30.0)), 0.1, "behind the camera: D = 0");
    assert_eq!(effect_distance(view, Vec3::X * -0.5), 0.5, "its unit sphere still reaches into the view");
    assert_eq!(effect_distance(Some((Vec3::ZERO, None)), Vec3::X * -30.0), 30.0, "no frustum yet: by distance only");
    assert_eq!(effect_distance(None, Vec3::X * -30.0), 0.0, "no camera: full detail");
}

#[test]
fn scene_budget_only_bites_above_the_budget() {
    assert_eq!(scene_budget_factor(0), 1.0);
    assert_eq!(scene_budget_factor(15_000), 1.0);
    assert!((scene_budget_factor(30_000) - 0.5).abs() < 1e-6);
}

#[test]
fn attraction_is_constant_along_the_unit_direction() {
    // Retail: a constant k accelerates by |k| units/s^2 at any distance (Star mortar glow: 20 and 27 outward).
    for d in [2.0, 70.0] {
        let a = attraction(Vec3::new(d, 0.0, 0.0), [-20.0, 0.0, 0.0]);
        assert!((a - Vec3::new(-20.0, 0.0, 0.0)).length() < 1e-5, "{a} at {d}");
    }
    assert!((attraction(Vec3::new(0.0, 4.0, 0.0), [0.0, 8.0, 16.0]) - Vec3::new(0.0, 3.0, 0.0)).length() < 1e-5);
    assert_eq!(attraction(Vec3::ZERO, [5.0, 1.0, 1.0]), Vec3::ZERO);
}

/// Runs one effect at full detail for `ticks` and returns each primitive's particle distances from the origin.
fn run_effect(name: &str, ticks: usize) -> Vec<Vec<f32>> {
    let mut app = App::new();
    app.init_resource::<Time>().init_resource::<FxLib>().insert_resource(FxRng(7)).add_systems(Update, update_fx);
    let e = app.world_mut().resource_scope(|world, lib: Mut<FxLib>| spawn(&mut world.commands(), &lib, name, None, Transform::default(), Transform::default(), false).unwrap());
    app.world_mut().flush();
    for _ in 0..ticks {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
        app.update();
    }
    app.world().get::<Fx>(e).unwrap().prims.iter().map(|p| p.parts.iter().map(|q| q.pos.length()).collect()).collect()
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

#[test]
#[ignore = "needs imported assets"]
fn star_mortar_glow_reaches_the_retail_radius_at_three_seconds() {
    // Retail (particles read from the running game): at 2.97 s the two glows' median radius is 72 and 96.5 units, from rest at 1.5-2.4.
    let r = run_effect("StarMortar_Heavy_Impact", 90);
    assert_eq!((r[0].len(), r[1].len()), (50, 200));
    let (a, b) = (median(r[0].clone()), median(r[1].clone()));
    assert!((a - 72.0).abs() < 6.0 && (b - 96.5).abs() < 8.0, "medians {a} {b}");
}

#[test]
#[ignore = "needs imported assets"]
fn gravity_well_ring_is_three_key_bursts_swinging_through_the_centre() {
    // Retail: the ring gets the rate key's 180 at 0.3, 0.8 and 1.3 s (x detail), the particles live on, and a constant pull of
    // 5 units/s^2 brings the ring (radius 10-11) to the centre in about 2 s.
    let r = run_effect("GravCharge_Medium_Impact", 15);
    assert_eq!((r[0].len(), r[1].len(), r[2].len()), (180, 50, 3));
    assert_eq!(run_effect("GravCharge_Medium_Impact", 45)[0].len(), 540);
    let r = run_effect("GravCharge_Medium_Impact", 100);
    assert!(r[0].iter().cloned().fold(f32::MAX, f32::min) < 2.0, "the first burst reached the centre by 3.3 s");
    assert!(r[0].iter().all(|&d| d < 12.5), "and nothing flew off");
}

#[test]
fn grav_charge_flight_effect_spawns_its_authored_core_and_flare() {
    // Retail GravCharge_Medium_Bullet: a start-only additive Core (RGB 0.4, 0.3, 0.9, size 1-1.5) and LensFlare.
    let core = serde_json::json!({
        "Duration": 25.0,
        "NumberParticlesAtStart": 3,
        "ParticleRateInterpolator": {"curve": [[0.0, 0.0]]},
        "CHUNKDATA_ENABLE_TARGET_EMITTER": true,
        "CommonPropertiesChunk": {
            "SimpleTextureChunk": {"TextureName": "TestparticleTextureBW.tga"},
            "SizeChunk": {"SizeInterpolatorChunk": {"curve": [[0.0, 1.0], [1.0, 1.5]]}},
            "BlendChunk": {"BlendSource": "ONE", "BlendDestination": "ONE"},
            "ColorFaderChunk": {
                "ColorInterpolator3Chunk": {
                    "Value1Interpolator": {"curve": [[0.0, 0.4], [24.0, 0.4], [25.0, 0.0]]},
                    "Value2Interpolator": {"curve": [[0.0, 0.3], [24.0, 0.3], [25.0, 0.0]]},
                    "Value3Interpolator": {"curve": [[0.0, 0.9], [24.0, 0.9], [25.0, 0.0]]}
                },
                "AlphaComponentChunk": {"curve": [[0.0, 1.0]]}
            }
        }
    });
    let flare = serde_json::json!({
        "Duration": 25.0,
        "NumberParticlesAtStart": 1,
        "ParticleRateInterpolator": {"curve": [[0.0, 0.0]]},
        "CHUNKDATA_ENABLE_TARGET_EMITTER": true,
        "CommonPropertiesChunk": {
            "SimpleTextureChunk": {"TextureName": "Ring.tga"},
            "SizeChunk": {"SizeInterpolatorChunk": {"curve": [[0.0, 1.1]]}},
            "BlendChunk": {"BlendSource": "ONE", "BlendDestination": "ONE"},
            "ColorFaderChunk": {
                "ColorInterpolator3Chunk": {
                    "Value1Interpolator": {"curve": [[0.0, 0.2], [24.0, 0.2], [25.0, 0.0]]},
                    "Value2Interpolator": {"curve": [[0.0, 0.1], [24.0, 0.1], [25.0, 0.0]]},
                    "Value3Interpolator": {"curve": [[0.0, 0.01], [24.0, 0.01], [25.0, 0.0]]}
                },
                "AlphaComponentChunk": {"curve": [[0.0, 0.2]]}
            }
        }
    });
    let mut tex = vec![];
    let core_p = parse_prim(&core, &mut tex);
    let flare_p = parse_prim(&flare, &mut tex);
    assert_eq!((core_p.start, flare_p.start), (3, 1));
    assert!(matches!(core_p.blend, super::super::lib::Blend::Add));
    assert!(matches!(flare_p.blend, super::super::lib::Blend::Add));
    assert!((core_p.rgb[0].at(0.0, 0.0) - 0.4).abs() < 1e-5 && (core_p.rgb[1].at(0.0, 0.0) - 0.3).abs() < 1e-5 && (core_p.rgb[2].at(0.0, 0.0) - 0.9).abs() < 1e-5);
    assert!((core_p.alpha.at(0.0, 0.0) - 1.0).abs() < 1e-5);
    assert!((core_p.size.at(0.0, 0.0) - 1.0).abs() < 1e-5 && (core_p.size.at(1.0, 0.0) - 1.5).abs() < 1e-5);
    assert!(core_p.fallback_life >= 24.0, "the core stays lit through a charge's flight, got {}", core_p.fallback_life);

    let dir = std::env::temp_dir().join(format!("procyon-fx-grav-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.json"), r#"["GravCharge_Medium_Bullet"]"#).unwrap();
    std::fs::write(dir.join("GravCharge_Medium_Bullet.json"), serde_json::json!({"EffectName": "GravCharge_Medium_Bullet", "Primitive": [core, flare]}).to_string()).unwrap();
    let mut app = App::new();
    app.init_resource::<Time>().insert_resource(FxLib::from_dir(&dir, None)).insert_resource(FxRng(123)).add_systems(Update, update_fx);
    let shell = app.world_mut().spawn(Transform::default()).id();
    let effect = app.world_mut().resource_scope(|world, lib: Mut<FxLib>| {
        crate::fx::spawn_with(
            &mut world.commands(),
            &lib,
            "GravCharge_Medium_Bullet",
            Some(shell),
            Transform::default(),
            Transform::default(),
            false,
            crate::fx::Origin { shell: Some(shell), ..default() },
        )
        .unwrap()
    });
    app.world_mut().flush();
    assert_eq!(app.world().entity(effect).get::<ChildOf>().map(|c| c.parent()), Some(shell), "the glow is a child of the shell");
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
    app.update();
    let fx = app.world().get::<Fx>(effect).unwrap();
    assert_eq!(fx.prims[0].parts.len(), 3, "Core NumberParticlesAtStart");
    assert_eq!(fx.prims[1].parts.len(), 1, "LensFlare NumberParticlesAtStart");
    // still there a second later (rate is 0, so a short life would already have emptied the pool)
    for _ in 0..30 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
        app.update();
    }
    assert_eq!(app.world().get::<Fx>(effect).unwrap().particle_count(), 4);
    std::fs::remove_dir_all(dir).unwrap();
}

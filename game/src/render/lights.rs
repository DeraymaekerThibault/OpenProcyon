//! Not retail: point lights the render profile's `lights` list puts on effects by file name (part of render/mod.rs's look).
//! A flash fades out quadratically over `seconds`; a steady light (`seconds` 0) lives as long as its effect and may flicker.
//! Effect lights are not occluded (no shadow maps unless `shadows`), so a point light on a gun lights the deck behind it and the
//! hull around it. A light on a ship's engine exhaust follows the engine's thrust, so a ship at All Stop sheds no engine light.
//! A replaced ship flame's light follows its burn strength and goes out when it stops emitting.
//! `cone` makes a light a spot light facing along the shot (the shot's direction the effect message carries) and `offset` moves it that far ahead of the effect, off the barrel and its hull.

use bevy::math::ops;
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

use super::{Look, bursts::FlameSource, kit::Names, num, rgb};
use crate::fx::{EffectStarted, Fx, FxLib};

/// A point light the profile gives every effect whose file name contains one of `matching` (`match`).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectLight {
    pub matching: Names,
    /// Optional fragments the name must also contain one of, e.g. `_Impact` to exclude the same weapon's muzzle and trail effects.
    pub also_matches: Names,
    pub color: Color,
    /// Peak intensity in lumens.
    pub lumens: f32,
    pub range: f32,
    /// Apparent source radius in world units, for broader specular highlights.
    pub radius: f32,
    /// How long it fades out (quadratically); 0 = steady for as long as the effect lives.
    pub seconds: f32,
    /// Share of the intensity that flickers (fires).
    pub flicker: f32,
    /// Full opening angle in degrees of a spot light facing along the shot; 0 = a point light shining all round.
    pub cone: f32,
    /// Distance the light sits ahead of the effect along the shot.
    pub offset: f32,
    /// The light casts shadows (a point light renders the scene six times while it lives: use sparingly, with `cone` for one).
    pub shadows: bool,
}

/// The `lights` list; an entry without `match` is dropped. `effects`, the key before `match`, is still read.
pub fn parse(v: &Value) -> Vec<EffectLight> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let matching = Names::parse(if l["match"].is_null() { &l["effects"] } else { &l["match"] });
            if matching.is_empty() {
                return None;
            }
            Some(EffectLight {
                matching,
                also_matches: Names::parse(&l["also_matches"]),
                color: rgb(&l["color"]).map_or(Color::WHITE, |c| Color::linear_rgb(c.x, c.y, c.z)),
                lumens: num(&l["lumens"], 1e6),
                range: num(&l["range"], 100.0),
                radius: num(&l["radius"], 0.0).max(0.0),
                seconds: num(&l["seconds"], 0.3),
                flicker: num(&l["flicker"], 0.0),
                cone: num(&l["cone"], 0.0).clamp(0.0, 170.0),
                offset: num(&l["offset"], 0.0),
                shadows: l["shadows"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

/// The light for one effect file name: the first entry it matches (and, when the entry has `also_matches`, matches those too).
pub fn light_for<'a>(lights: &'a [EffectLight], name: &str) -> Option<&'a EffectLight> {
    let lower = name.to_lowercase();
    lights.iter().find(|l| l.matching.matches_lower(&lower) && (l.also_matches.is_empty() || l.also_matches.matches_lower(&lower)))
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (effect_lights, fade_lights));
}

/// A light following an effect (its child), fading over `seconds` (0: steady), part of it flickering.
#[derive(Component)]
pub struct EffectGlow {
    pub peak: f32,
    pub seconds: f32,
    pub age: f32,
    pub flicker: f32,
    /// On an engine exhaust: the smoothed thrust (0..1) the light is scaled by; None until it is known, and on other effects.
    pub thrust: Option<f32>,
}

fn effect_lights(
    mut commands: Commands,
    look: Res<Look>,
    lib: Option<Res<FxLib>>,
    mut started: MessageReader<EffectStarted>,
    frames: Query<&GlobalTransform>,
    mut by_effect: Local<Option<HashMap<usize, EffectLight>>>,
) {
    let Some(lib) = lib else { return };
    let table = by_effect.get_or_insert_with(|| lib.names().filter_map(|(n, i)| Some((i, light_for(&look.lights, n)?.clone()))).collect());
    for m in started.read() {
        let e = m.entity;
        let Some(l) = table.get(&m.effect) else { continue };
        // a flash starts at its peak; a steady light starts at a random point of its flicker, so fires do not pulse in step
        let age = if l.seconds > 0.0 { 0.0 } else { e.index().index() as f32 * FLICKER_PHASE_STEP % FLICKER_PHASE_WRAP };
        let glow = EffectGlow { peak: l.lumens, seconds: l.seconds, age, flicker: l.flicker, thrust: None };
        let (mut at, mut spot) = (Transform::default(), None);
        if l.cone > 0.0 || l.offset != 0.0 {
            // the light is the effect's child: its place and facing are given in the effect's frame
            let turn = frames.get(e).map_or(Quat::IDENTITY, |g| g.rotation());
            let local = (turn.inverse() * m.forward).normalize_or(Vec3::NEG_Z);
            at = Transform::from_translation(local * l.offset).looking_to(local, Vec3::Y);
            if l.cone > 0.0 {
                let outer = (l.cone.to_radians() * 0.5).min(std::f32::consts::FRAC_PI_2 - 0.01);
                spot = Some(SpotLight {
                    color: l.color,
                    intensity: l.lumens,
                    range: l.range,
                    radius: l.radius,
                    shadow_maps_enabled: l.shadows,
                    outer_angle: outer,
                    inner_angle: outer * 0.5,
                    ..default()
                });
            }
        }
        let point = PointLight { color: l.color, intensity: l.lumens, range: l.range, radius: l.radius, shadow_maps_enabled: l.shadows, ..default() };
        // short effects can be gone by the time commands apply
        commands.entity(e).queue_silenced(move |mut fx: EntityWorldMut| match spot {
            Some(spot) => {
                fx.with_child((spot, glow, at, Visibility::Inherited, super::kit::ProfileOnly { shown: Visibility::Inherited }));
            }
            None => {
                fx.with_child((point, glow, at, Visibility::Inherited, super::kit::ProfileOnly { shown: Visibility::Inherited }));
            }
        });
    }
}

/// A steady light starts at a point of its flicker given by the entity index times this (seconds), so fires do not pulse in step. Engine choice, not the original's.
const FLICKER_PHASE_STEP: f32 = 0.37;
/// The per-entity flicker start wraps at this many seconds. Engine choice, not the original's.
const FLICKER_PHASE_WRAP: f32 = 7.0;
/// Flicker: angular rates (rad/s) of the three sine waves multiplied and added into the noise. Engine choice, not the original's.
const FLICKER_RATES: [f32; 3] = [13.0, 7.3, 23.0];
/// Flicker: phase offsets (rad) of the second and third wave. Engine choice, not the original's.
const FLICKER_OFFSETS: [f32; 2] = [1.1, 2.0];
/// Flicker: weights of the product wave and of the third wave (they sum to 1). Engine choice, not the original's.
const FLICKER_MIX: [f32; 2] = [0.7, 0.3];
/// How fast an exhaust light follows the engine's thrust, per second. Engine choice, not the original's.
const THRUST_LIGHT_RATE: f32 = 2.5;

/// Intensity of a light `age` seconds in: the quadratic fade (if any) times the flicker.
fn glow_at(g: &EffectGlow) -> Option<f32> {
    let fade = if g.seconds > 0.0 {
        let left = 1.0 - g.age / g.seconds;
        if left <= 0.0 {
            return None;
        }
        left * left
    } else {
        1.0
    };
    Some(g.peak * fade * (1.0 - g.flicker * flicker_noise(g.age)) * g.thrust.unwrap_or(1.0))
}

/// The flicker of a flame `t` seconds in, 0..1: a light that flickers by share `f` burns at `1 - f * noise`. Also the placed lights'
/// (`lamps.rs`), so a lantern flickers like a fire.
pub fn flicker_noise(t: f32) -> f32 {
    0.5 + 0.5
        * (ops::sin(FLICKER_RATES[0] * t) * ops::sin(FLICKER_RATES[1] * t + FLICKER_OFFSETS[0]) * FLICKER_MIX[0]
            + ops::sin(FLICKER_RATES[2] * t + FLICKER_OFFSETS[1]) * FLICKER_MIX[1])
}

fn fade_lights(
    mut commands: Commands,
    time: Res<Time>,
    engines: Query<(&crate::combat::Engine, Option<&Fx>)>,
    flames: Query<&Fx, With<FlameSource>>,
    mut lights: Query<(Entity, &mut EffectGlow, Option<&ChildOf>, Option<&mut PointLight>, Option<&mut SpotLight>)>,
) {
    for (e, mut glow, parent, point, spot) in &mut lights {
        // the plume's rule (render/trails.rs): an exhaust that is not emitting has no thrust; a new light starts at it, no fade-in
        let parent = parent.map(ChildOf::parent);
        if let Some((engine, fx)) = parent.and_then(|p| engines.get(p).ok()) {
            let target = if fx.is_none_or(|f| f.emitting) { engine.thrust() } else { 0.0 };
            glow.thrust = Some(glow.thrust.map_or(target, |t| t + (target - t) * (time.delta_secs() * THRUST_LIGHT_RATE).min(1.0)));
        }
        let flame = parent.and_then(|p| flames.get(p).ok()).map(FlameSource::strength);
        if glow.thrust.is_none() && glow.seconds <= 0.0 && glow.flicker <= 0.0 && flame.is_none() {
            continue;
        }
        let flame = flame.unwrap_or(1.0);
        // a flash's age starts at 0; a steady light's offset only decorrelates its flicker
        glow.age += time.delta_secs();
        match glow_at(&glow) {
            Some(i) => {
                if let Some(mut p) = point {
                    p.intensity = i * flame;
                }
                if let Some(mut s) = spot {
                    s.intensity = i * flame;
                }
            }
            None => commands.entity(e).despawn(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn the_first_matching_light_wins_and_entries_need_a_match() {
        let lights = parse(&serde_json::json!([
            {"match": "explosion_", "lumens": 5.0, "seconds": 1}, {"effects": "_Impact", "color": [1, 0.5, 0.25]}, {"color": [1, 1, 1]}, {"match": []}
        ]));
        assert_eq!(lights.len(), 2, "an entry without `match` is dropped; the older key `effects` still reads");
        assert_eq!(light_for(&lights, "Explosion_Huge").map(|l| l.lumens), Some(5.0), "letter case is ignored");
        assert_eq!(light_for(&lights, "CannonBall_Heavy_Impact").map(|l| l.color), Some(Color::linear_rgb(1.0, 0.5, 0.25)));
        assert!(light_for(&lights, "NavyEngine_Heavy").is_none());
        let both = parse(&serde_json::json!([{"match": ["Lancer", "Plasma"], "also_matches": ["_impact", "_hit"]}]));
        assert!(light_for(&both, "Plasma_Hit").is_some() && light_for(&both, "Lancer_IMPACT").is_some() && light_for(&both, "Lancer_Muzzle").is_none());
    }

    #[test]
    fn the_remaster_lights_energy_shots_in_flight_but_not_cannonballs() {
        let profile: Value = serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap();
        let lights = parse(&profile["lights"]);
        let steady = |name: &str| light_for(&lights, name).map(|l| l.seconds == 0.0);
        for flight in ["Lancer_HeavyBullet_Sprite", "PlasmaCannon_Light_Trail", "Torpedo_Trail", "Nova_Mortar_Trail", "ArcturianFire_Heavy_Bullet", "GravCharge_Medium_Bullet"] {
            assert_eq!(steady(flight), Some(true), "{flight} carries a light for its flight");
        }
        for hit in ["ArcturianFire_Heavy_Bullet_Impact", "Lancer_Heavy_Impact", "PlasmaCannon_Heavy_Impact", "Torpedo_Impact"] {
            assert_eq!(steady(hit), Some(false), "{hit} flashes and fades");
        }
        for dark in ["CannonBall_Heavy_Bullet_Particles", "Carronade_Heavy_Bullet", "BurrowingHarpoon_Light_Trail"] {
            assert_eq!(steady(dark), None, "{dark} carries no light");
        }
        assert!(light_for(&lights, "Explosion_Huge").is_some_and(|l| l.shadows), "only the ship-death blast casts shadows");
        assert!(lights.iter().filter(|l| l.shadows).count() == 1);
    }

    #[test]
    fn a_weapon_rule_can_match_impacts_without_lighting_its_flight_effect() {
        let lights = parse(&serde_json::json!([
            {"match": "Plasma", "also_matches": "_Impact", "color": [0.5, 1, 0.45]},
            {"match": "_Impact", "color": [1, 0.65, 0.35]}
        ]));
        assert_eq!(light_for(&lights, "Plasma_Heavy_Impact").map(|l| l.color), Some(Color::linear_rgb(0.5, 1.0, 0.45)));
        assert_eq!(light_for(&lights, "Cannon_Impact").map(|l| l.color), Some(Color::linear_rgb(1.0, 0.65, 0.35)));
        assert!(light_for(&lights, "Plasma_Heavy_Trail").is_none());
    }

    #[test]
    fn a_started_effect_gets_the_light_of_its_file_name() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<Messages<EffectStarted>>();
        world.insert_resource(FxLib::with_names(&["Gun_Muzzle_Flash", "Gun_Impact", "NavyEngine_Heavy"]));
        world.insert_resource(Look::parse(&serde_json::json!({"lights": [
            {"match": "Muzzle", "lumens": 5.0, "seconds": 0.2, "radius": 1.0, "cone": 75},
            {"match": "Impact", "radius": 2.0, "offset": 1.5}
        ]})));
        let (flash, impact, engine) = world
            .run_system_once(|mut commands: Commands, lib: Res<FxLib>| {
                let at = Transform::from_xyz(1.0, 2.0, 3.0);
                let flash = crate::fx::spawn(&mut commands, &lib, "Gun_Muzzle_Flash", None, at, at, true).unwrap();
                let rotated = at.looking_to(Vec3::X, Vec3::Y);
                let hit =
                    crate::fx::spawn_with(&mut commands, &lib, "Gun_Impact", None, rotated, rotated, true, crate::fx::Origin { forward: Some(Vec3::Y), ..default() }).unwrap();
                (flash, hit, crate::fx::spawn(&mut commands, &lib, "NavyEngine_Heavy", None, at, at, false).unwrap())
            })
            .unwrap();
        world.run_system_once(effect_lights).unwrap();
        let muzzle = world.get::<Children>(flash).unwrap()[0];
        let light = world.get::<EffectGlow>(muzzle).unwrap();
        assert_eq!((light.peak, light.seconds, light.age), (5.0, 0.2, 0.0));
        assert_eq!(world.get::<SpotLight>(muzzle).unwrap().radius, 1.0);
        let hit = world.get::<Children>(impact).unwrap()[0];
        assert_eq!(world.get::<PointLight>(hit).unwrap().radius, 2.0);
        assert_eq!(world.get::<Transform>(hit).unwrap().translation, Vec3::Y * 1.5, "lift the light along the surface normal, not the shot");
        assert!(world.get::<Children>(engine).is_none(), "no rule, no light");
    }

    #[test]
    fn a_light_can_be_a_cone_ahead_of_its_effect() {
        let l = &parse(&serde_json::json!([{"match": "_Muzzle", "cone": 70, "offset": 3, "shadows": true}, {"match": "x", "cone": 400}]));
        assert_eq!((l[0].cone, l[0].offset, l[0].shadows), (70.0, 3.0, true));
        assert_eq!((l[1].cone, l[1].offset, l[1].shadows), (170.0, 0.0, false), "a cone is kept below a half sphere; all off by default");
    }

    #[test]
    fn effect_lights_fade_out_and_steady_ones_stay() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let flash = world.spawn((EffectGlow { peak: 100.0, seconds: 1.0, age: 0.0, flicker: 0.0, thrust: None }, PointLight::default())).id();
        let cone = world.spawn((EffectGlow { peak: 100.0, seconds: 1.0, age: 0.0, flicker: 0.0, thrust: None }, SpotLight::default())).id();
        let steady = world.spawn((EffectGlow { peak: 100.0, seconds: 0.0, age: 0.0, flicker: 0.0, thrust: None }, PointLight { intensity: 100.0, ..default() })).id();
        let fire = world.spawn((EffectGlow { peak: 100.0, seconds: 0.0, age: 0.0, flicker: 0.5, thrust: None }, PointLight { intensity: 100.0, ..default() })).id();
        world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.5));
        world.run_system_once(fade_lights).unwrap();
        assert!((world.get::<PointLight>(flash).unwrap().intensity - 25.0).abs() < 1e-3, "quadratic fade: half way is a quarter");
        assert!((world.get::<SpotLight>(cone).unwrap().intensity - 25.0).abs() < 1e-3, "a cone fades like a point light");
        let flame = world.get::<PointLight>(fire).unwrap().intensity;
        assert!((50.0..=100.0).contains(&flame), "flicker takes at most its share: {flame}");
        world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.6));
        world.run_system_once(fade_lights).unwrap();
        assert!(world.get_entity(flash).is_err(), "gone once faded");
        assert_eq!(world.get::<PointLight>(steady).unwrap().intensity, 100.0);
        assert!(world.get_entity(fire).is_ok(), "a fire's light lasts as long as the fire");
    }

    #[test]
    fn a_replaced_fire_light_follows_the_burn_and_goes_dark_before_its_source_despawns() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(FxLib::with_names(&["FireOnShip"]));
        let fire = world
            .run_system_once(|mut c: Commands, lib: Res<FxLib>| {
                let at = Transform::default();
                crate::fx::spawn(&mut c, &lib, "FireOnShip", None, at, at, false).unwrap()
            })
            .unwrap();
        world.entity_mut(fire).insert(FlameSource::parse(&serde_json::json!({})).unwrap());
        let glow = EffectGlow { peak: 100.0, seconds: 0.0, age: 0.0, flicker: 0.0, thrust: None };
        let light = world.spawn((glow, PointLight { intensity: 100.0, ..default() }, ChildOf(fire))).id();
        for (rate, emitting, want) in [(0.2, true, 20.0), (1.0, true, 100.0), (1.0, false, 0.0)] {
            let mut fx = world.get_mut::<Fx>(fire).unwrap();
            fx.rate_scale = rate;
            fx.emitting = emitting;
            world.run_system_once(fade_lights).unwrap();
            assert_eq!(world.get::<PointLight>(light).unwrap().intensity, want);
        }
    }

    #[test]
    fn an_engine_light_follows_its_engine_thrust_and_is_dark_at_all_stop() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let exhaust = world.spawn(crate::combat::Engine::default()).id(); // thrust 0: All Stop
        let glow = EffectGlow { peak: 100.0, seconds: 0.0, age: 0.0, flicker: 0.0, thrust: None };
        let light = world.spawn((glow, PointLight { intensity: 100.0, ..default() }, ChildOf(exhaust))).id();
        world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.1));
        world.run_system_once(fade_lights).unwrap();
        assert_eq!(world.get::<PointLight>(light).unwrap().intensity, 0.0, "a stopped ship's engine starts dark, no fade-in");
    }
}

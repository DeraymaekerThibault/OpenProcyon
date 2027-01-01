use super::*;
use bevy::math::ops;

/// `subdivide` of one mesh.
fn cut(mesh: &Mesh, fan: Option<&Fan>, mast: &[Vec3]) -> Option<(Mesh, Billow)> {
    subdivide(&[mesh], fan, mast).map(|(mut m, b)| (m.remove(0), b))
}

fn quad(w: f32, h: f32) -> Mesh {
    let mut quad = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    quad.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, h, 0.0], [0.0, h, 0.0]]);
    quad.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    quad.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
    quad.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    quad
}

#[test]
fn sail_rules_match_by_name_and_take_shader_numbers_either_way() {
    let s = parse(&serde_json::json!({"plain": ["Pirate"], "line": 0.04})).unwrap();
    let name = |n: &str| GltfMaterialName(n.into());
    assert!(s.matches(&name("111front Sail.tga")) && !s.matches(&name("hull.tga")), "default rule: names containing 'sail'");
    assert!(s.is_plain(&name("sails pirate orange.tga")) && !s.is_plain(&name("sail.tga")));
    assert_eq!(s.params.x, 0.04);
    assert_eq!((s.glow_strength, s.glow_vary, s.line_width, s.crest), (0.0, 0.0, 0.0, 0.0), "the energy line stays off");
    assert_eq!((s.motion, s.motion_speed), (0.0, 0.0), "the ripple stays off");
    assert!(s.colors.is_empty() && !s.energy_on());
    let own = parse(&serde_json::json!({"match": ["canvas"], "params": [1, 2, 3]})).unwrap();
    assert!(own.matches(&name("Canvas_01")) && !own.matches(&name("sail.tga")));
    assert_eq!(own.params, Vec4::new(1.0, 2.0, 3.0, 0.0), "a mod's own shader takes raw params");
    assert_eq!(own.crest, 0.0, "no wave beside params: the crest spacing stays the shader's");
    assert!(parse(&Value::Null).is_none());
}

#[test]
fn energy_colour_follows_the_race_and_each_sail_varies_on_its_own() {
    let wave = parse(&serde_json::json!({"wave": 14.0, "line": 0.04})).unwrap();
    assert_eq!(wave.params.y, 14.0, "`wave` without a params array stays the bolt alias");
    assert_eq!(wave.crest, 0.0);
    let s = parse(&serde_json::json!({
        "glow": [1.0, 0.8, 0.6],
        "params": [0.3, 0.55, 0.004, 0.06],
        "wave": 5.0,
        "colors": {"Navy": [1.0, 0.58, 0.1], "Pirate": [0.62, 0.02, 0.04]},
        "glow_strength": 0.08,
        "glow_vary": 0.25,
        "line_width": 0.018,
    }))
    .unwrap();
    assert_eq!(s.params, Vec4::new(0.3, 0.55, 0.004, 0.06), "a params array is not rewritten by wave");
    assert_eq!(s.crest, 5.0);
    assert!(s.energy_on());
    assert_eq!(s.glow_for(Some("navy")), Vec3::new(1.0, 0.58, 0.1));
    assert_eq!(s.glow_for(Some("Pirate")), Vec3::new(0.62, 0.02, 0.04));
    assert_eq!(s.glow_for(Some("Procyon")), s.glow, "a race with no entry keeps glow");
    assert_eq!(s.glow_for(None), s.glow);
    let flat = parse(&serde_json::json!({"glow_strength": 0.08})).unwrap();
    assert_eq!(glow_strength_for(&flat, 7), 0.08);
    let varied = glow_strength_for(&s, 3);
    assert_eq!(varied, glow_strength_for(&s, 3), "the shift is stable");
    assert!((0.08 * 0.75..=0.08 * 1.25).contains(&varied), "{varied}");
    assert_ne!(glow_strength_for(&s, 3), glow_strength_for(&s, 4));
    let capped = parse(&serde_json::json!({"glow_strength": 9.0, "glow_vary": 4.0, "line_width": 1.0, "wave": 80.0, "params": [0]})).unwrap();
    assert_eq!((capped.glow_strength, capped.glow_vary, capped.line_width, capped.crest), (2.0, 1.0, 0.2, 64.0));
}

#[test]
fn the_ripple_only_lifts_outward_and_is_gone_once_the_sail_is_furled() {
    let capped = parse(&serde_json::json!({"motion": 1.0, "motion_speed": 40.0})).unwrap();
    assert_eq!((capped.motion, capped.motion_speed), (0.15, 12.0));
    let s = parse(&serde_json::json!({"motion": 0.015, "motion_speed": 1.4})).unwrap();
    assert_eq!((s.motion, s.motion_speed), (0.015, 1.4));
    assert!(!s.energy_on(), "the ripple does not turn the energy line on");
    assert_eq!(ripple_lift(Vec3::ZERO, 10.0, -std::f32::consts::FRAC_PI_2, 0.0, 1.4), 0.0, "a trough adds nothing");
    assert_eq!(ripple_lift(Vec3::ZERO, 10.0, std::f32::consts::FRAC_PI_2, 0.0, 1.4), 1.0, "a crest is the full lift");
    assert!((0.0..=1.0).contains(&ripple_lift(Vec3::new(3.0, 4.0, 0.0), 12.0, 1.2, 0.7, 1.4)));
    assert_eq!(ripple_open(0.0, 0.9), 1.0);
    assert!((ripple_open(0.45, 0.9) - 0.5).abs() < 1e-6);
    assert_eq!(ripple_open(0.9, 0.9), 0.0, "fully furled, the ripple is gone");
    assert_eq!(ripple_open(0.0, 0.0), 1.0, "a sail that never furls keeps it");

    let (_, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    let n = b.normal[b.pin.iter().position(|p| *p > 0.5).unwrap()].normalize();
    let quiet = parse(&serde_json::json!({"billow": 0.04, "furl": 0.9})).unwrap();
    let explicit = parse(&serde_json::json!({"billow": 0.04, "furl": 0.9, "motion": 0.0})).unwrap();
    let (a0, a0b) = (fold_bounds(&b, &quiet), fold_bounds(&b, &explicit));
    assert_eq!((a0.min(), a0.max()), (a0b.min(), a0b.max()), "motion 0 does not move the bounds");
    let moving = parse(&serde_json::json!({"billow": 0.04, "furl": 0.9, "motion": 0.02})).unwrap();
    let a1 = fold_bounds(&b, &moving);
    // the outward support is the corner furthest along the billow; the other side does not move
    let support = |min: Vec3, max: Vec3, sign: f32| {
        n.dot(Vec3::new(if n.x * sign >= 0.0 { max.x } else { min.x }, if n.y * sign >= 0.0 { max.y } else { min.y }, if n.z * sign >= 0.0 { max.z } else { min.z }))
    };
    let (min0, max0) = (Vec3::from(a0.min()), Vec3::from(a0.max()));
    let (min1, max1) = (Vec3::from(a1.min()), Vec3::from(a1.max()));
    assert!((support(min1, max1, 1.0) - support(min0, max0, 1.0) - 0.02 * b.size).abs() < 1e-3, "the outward side grows by motion times size");
    assert!((support(min1, max1, -1.0) - support(min0, max0, -1.0)).abs() < 1e-3, "the inward side stays");
}

#[test]
fn a_ripple_cuts_the_sail_even_when_it_does_not_belly_or_furl() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<SailMaterial>()
        .init_asset::<ShaderBuffer>()
        .insert_resource(Look::parse(&serde_json::json!({"sails": {"motion": 0.015, "motion_speed": 1.4}})))
        .add_systems(Startup, make_state)
        .add_systems(Update, sails);
    let w = app.world_mut();
    let cloth = w.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
    let mesh = w.resource_mut::<Assets<Mesh>>().add(quad(10.0, 8.0));
    let e = w.spawn((Mesh3d(mesh), MeshMaterial3d(cloth), GltfMaterialName("Sail.tga".into()))).id();
    w.spawn(Transform::default()).add_child(e);
    app.update();
    let w = app.world();
    let mesh = w.get::<Mesh3d>(e).unwrap().0.clone();
    let verts = w.resource::<Assets<Mesh>>().get(&mesh).unwrap().count_vertices();
    assert!(verts > 4, "motion needs the cut cloth, or the ripple has nothing to lift");
    let id = w.get::<MeshMaterial3d<SailMaterial>>(e).unwrap().0.id();
    let u = w.resource::<Assets<SailMaterial>>().get(id).unwrap().extension.u;
    assert_eq!(u.ripple, Vec4::new(0.015, 1.4, 0.0, 0.0));
    assert_eq!(u.energy.w, 0.0, "the bolts stay; only the ripple was asked for");
}

#[test]
fn a_sail_quad_is_cut_finely_with_its_edges_pinned() {
    let (fine, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    let tris = fine.indices().unwrap().len() / 3;
    assert!(tris >= 2 * 10 * 10, "two triangles become many: {tris}");
    assert!(fine.indices().unwrap().iter().all(|i| i < b.rest.len()));
    for (p, pin) in b.rest.iter().zip(&b.pin) {
        let edge = p.x.min(10.0 - p.x).min(p.y).min(10.0 - p.y) < 1e-4;
        assert!(!edge || *pin < 1e-3, "edges stay where the yards hold them: {p} {pin}");
    }
    assert!(b.pin.iter().any(|&x| x > 0.9), "the middle bellies out");
    assert!((0.0..=1.1).contains(&belly(Vec3::ZERO, 14.0, 0.3, 2.0, 1.0)));
    assert!(belly(Vec3::ZERO, 14.0, 0.3, 2.0, 0.0) < belly(Vec3::ZERO, 14.0, 0.3, 2.0, 1.0), "slack without wind");
}

#[test]
fn each_sail_of_a_mesh_folds_up_to_its_own_top() {
    // two sails in one mesh, one above the other: 0..10 and 20..25 high
    let mut two = quad(10.0, 10.0);
    let upper = [[0.0, 20.0, 0.0], [10.0, 20.0, 0.0], [10.0, 25.0, 0.0], [0.0, 25.0, 0.0]];
    let Some(VertexAttributeValues::Float32x3(p)) = two.attribute(Mesh::ATTRIBUTE_POSITION).cloned() else { panic!() };
    two.insert_attribute(Mesh::ATTRIBUTE_POSITION, [p, upper.to_vec()].concat());
    two.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 8]);
    two.insert_attribute(Mesh::ATTRIBUTE_UV_0, [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]].repeat(2));
    two.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]));
    let (_, b) = cut(&two, None, &[]).unwrap();
    for (p, top) in b.rest.iter().zip(&b.top) {
        assert_eq!(*top, if p.y >= 20.0 { 25.0 } else { 10.0 }, "{p}");
        let f = furled(*p, *top, 0.9);
        assert!((top - f.y - 0.1 * (top - p.y)).abs() < 1e-4 && f.x == p.x && f.z == p.z, "{p} -> {f}");
    }
    assert_eq!(parse(&serde_json::json!({})).unwrap().furl, 0.0, "classic unless asked");
}

/// A half disc of radius 10 standing on its straight edge (the yard, along x), 48 wedges from the centre, as many vertices as a
/// retail fan has.
fn fan_mesh() -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    let rib = |k: usize| {
        let a = std::f32::consts::PI * k as f32 / 48.0;
        [10.0 * ops::cos(a), 10.0 * ops::sin(a), 0.0]
    };
    let mut pos = vec![[0.0, 0.0, 0.0]];
    pos.extend((0..=48).map(rib));
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 50]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, (0..50).map(|i| [i as f32 / 50.0, 0.5 * (i % 2) as f32]).collect::<Vec<_>>());
    m.insert_indices(Indices::U32((1..49).flat_map(|k| [0, k, k + 1]).collect()));
    m
}

#[test]
fn a_fan_sail_folds_from_both_sides_onto_its_middle_rib_keeping_every_ribs_length() {
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 4.0, depth: 0.0 };
    let (_, b) = cut(&fan_mesh(), Some(&fan), &[]).unwrap();
    assert_eq!(b.fan.len(), b.rest.len());
    let pivot = Vec3::ZERO;
    for (rest, pt) in b.rest.iter().zip(&b.fan) {
        let pt = pt.expect("a real fan");
        assert!((pt.pivot - pivot).length() < 1e-3, "the ribs meet in the middle of the straight edge: {}", pt.pivot);
        assert!((fanned(&pt, 0.0, 4.0, 0.0) - *rest).length() < 1e-3, "open is unchanged: {rest}");
        let shut = fanned(&pt, 1.0, 4.0, 0.0);
        assert!((shut.distance(pivot) - rest.distance(pivot)).abs() < 1e-3, "the rib keeps its length: {rest} -> {shut}");
        assert!(shut.x.abs() < 1e-3 && shut.y >= -1e-3, "{rest} folds up onto the mast, not {shut}");
        let half = fanned(&pt, 0.5, 4.0, 0.0);
        assert!((half.distance(pivot) - rest.distance(pivot)).abs() < 1e-3);
    }
}

#[test]
fn fans_on_a_raked_mast_fold_onto_the_mast_not_onto_their_own_lean() {
    // two half discs on a mast that leans 10 degrees aft (+z), each sail leaning back a further 25 degrees
    let mast = Vec3::new(0.0, ops::cos(10f32.to_radians()), ops::sin(10f32.to_radians()));
    let lean = Quat::from_rotation_x(35f32.to_radians());
    let fan = |hub: Vec3| -> Vec<(Vec3, Vec3)> {
        let mut v = vec![(hub, lean * Vec3::Z)];
        v.extend((0..=48).map(|k| {
            let a = std::f32::consts::PI * k as f32 / 48.0;
            (hub + lean * Vec3::new(4.0 * ops::cos(a), 4.0 * ops::sin(a), 0.0), lean * Vec3::Z)
        }));
        v
    };
    let (lo, hi) = (mast * 5.0, mast * 12.0);
    let (mut a, mut b) = (FanSail::new(&fan(lo), lo).unwrap(), FanSail::new(&fan(hi), hi).unwrap());
    assert!(a.middle().angle_between(mast) > 20f32.to_radians(), "the sail leans off its mast at rest");
    fold_lines(&mut [&mut a, &mut b], &[]);
    for f in [&a, &b] {
        for (q, _) in fan(f.pivot) {
            let shut = fanned(&f.point(q), 1.0, 0.0, 0.0) - f.pivot;
            assert!((shut.length() - (q - f.pivot).length()).abs() < 1e-3, "ribs keep their length");
            assert!(shut.length() < 1e-3 || shut.normalize().dot(mast) > 0.999, "{q} shut at {shut}, not along the mast");
        }
    }
}

#[test]
fn the_mast_is_found_beside_its_fans_not_the_yard_or_a_stay_and_shut_fans_lie_against_it() {
    // a vertical mast at depth -4 (a cylinder: points only at its ends), a yard crossing the centre line at each hub, and a
    // stay from the deck up to the masthead; the fans hang aft of the mast on their yards
    let mut pts = vec![Vec3::new(0.1, 3.0, -4.0), Vec3::new(-0.1, 3.0, -4.0), Vec3::new(0.1, 16.0, -4.0), Vec3::new(-0.1, 16.0, -4.0)];
    let hubs = [Vec3::new(0.0, 6.0, -6.8), Vec3::new(0.0, 11.0, -5.9)];
    for h in hubs {
        pts.extend([h + Vec3::new(-0.2, 0.0, 0.0), h + Vec3::new(0.2, 0.0, 0.0)]);
    }
    pts.extend([Vec3::new(0.0, 2.0, -10.0), Vec3::new(0.0, 16.0, -4.0)]);
    let mains: Vec<(Vec3, f32)> = hubs.iter().map(|&h| (h, 4.0)).collect();
    let (at, up) = mast_line(&mains, &pts).expect("a mast");
    assert!((at.z - -4.0).abs() < 0.2 && up.dot(Vec3::Y) > 0.999, "{at} {up}");
    let fan = |hub: Vec3| -> Vec<(Vec3, Vec3)> {
        let mut v = vec![(hub, Vec3::X)];
        v.extend((0..=48).map(|k| {
            let a = std::f32::consts::PI * k as f32 / 48.0;
            (hub + Vec3::new(0.0, 4.0 * ops::sin(a), 4.0 * ops::cos(a)), Vec3::X)
        }));
        v
    };
    let (mut a, mut b) = (FanSail::new(&fan(hubs[0]), hubs[0]).unwrap(), FanSail::new(&fan(hubs[1]), hubs[1]).unwrap());
    fold_lines(&mut [&mut a, &mut b], &pts);
    for f in [&a, &b] {
        for (q, _) in fan(f.pivot) {
            let shut = fanned(&f.point(q), 1.0, 0.0, 0.0);
            assert!((shut.z - -4.0).abs() < 0.2 && shut.y >= f.pivot.y - 1e-3, "{q} shut at {shut}, off the mast");
        }
        assert!((fanned(&f.point(f.pivot), 0.0, 0.0, 0.0) - f.pivot).length() < 1e-4, "open, the hub stays on its yard");
    }
}

#[test]
fn a_jib_sized_fan_keeps_the_roller_fold() {
    // 12 wedges about a hub, 13 vertices: the size of the cutters' front sail pieces
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    let mut pos = vec![[0.0, 0.0, 0.0]];
    pos.extend((0..=11).map(|k| {
        let a = std::f32::consts::PI * k as f32 / 11.0;
        [2.0 * ops::cos(a), 2.0 * ops::sin(a), 0.0]
    }));
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 13]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, (0..13).map(|i| [i as f32 / 13.0, 0.5 * (i % 2) as f32]).collect::<Vec<_>>());
    m.insert_indices(Indices::U32((1..12).flat_map(|k| [0, k, k + 1]).collect()));
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 4.0, depth: 0.0 };
    let (_, b) = cut(&m, Some(&fan), &[]).unwrap();
    assert!(b.fan.iter().all(Option::is_none), "too small to be a fan sail");
}

#[test]
fn a_side_fan_standing_on_a_vertical_edge_closes_to_horizontal() {
    // the same half disc turned so its straight edge is upright and it opens outward along +x
    let mut m = fan_mesh();
    if let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        pos.iter_mut().for_each(|p| *p = [p[1], -p[0], 0.0]);
    }
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 4.0, depth: 0.0 };
    let (_, b) = cut(&m, Some(&fan), &[]).unwrap();
    for pt in b.fan.iter().flatten() {
        let shut = fanned(pt, 1.0, 4.0, 0.0);
        assert!(shut.y.abs() < 1e-3 && shut.x >= -1e-3, "closed flat along the spar: {shut}");
    }
}

#[test]
fn the_belly_never_passes_its_bound_and_its_slope_is_the_shaders() {
    let (size, phase, wind) = (12.0, 0.7, 1.0);
    for i in 0..400 {
        let (clock, p) = (i as f32 * 0.37, Vec3::new((i % 17) as f32 * 0.6, (i % 23) as f32 * 0.5, 0.0));
        assert!(belly(p, size, phase, clock, wind) <= BELLY_MAX + 1e-6);
        let e = 1e-3;
        let fd = Vec3::new(
            belly(p + Vec3::X * e, size, phase, clock, wind) - belly(p - Vec3::X * e, size, phase, clock, wind),
            belly(p + Vec3::Y * e, size, phase, clock, wind) - belly(p - Vec3::Y * e, size, phase, clock, wind),
            0.0,
        ) / (2.0 * e);
        assert!((fd - belly_slope(p, size, phase, clock, wind)).length() < 2e-3, "{fd} vs {}", belly_slope(p, size, phase, clock, wind));
    }
}

#[test]
fn gradients_are_exact_for_a_plane_ramp() {
    let (fine, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    let g = gradients(&b.rest, &triangles(&fine, b.rest.len()), |i| Some(2.0 * b.rest[i].x - 3.0 * b.rest[i].y));
    assert!(g.iter().all(|g| (*g - Vec3::new(2.0, -3.0, 0.0)).length() < 1e-3));
    let none = gradients(&b.rest, &triangles(&fine, b.rest.len()), |_| None);
    assert!(none.iter().all(|g| *g == Vec3::ZERO), "no values, no slope");
}

#[test]
fn the_fold_rows_are_laid_out_as_the_vertex_stage_reads_them() {
    // a roller sail: no fans
    let (_, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    let d = fold_rows(&b);
    assert_eq!(d.len(), b.rest.len());
    for (i, r) in d.iter().enumerate() {
        assert_eq!((r[0].x, r[0].y, r[1].w), (b.pin[i], b.top[i], 0.0), "pin, top, not a fan");
        assert_eq!(r[3], Vec4::from(Quat::IDENTITY));
        assert_eq!(r[4], b.normal[i].extend(0.0), "the rest normal, for the passes that get none");
        assert_eq!((r[5], r[6], r[7]), (Vec4::ZERO, Vec4::ZERO, Vec4::ZERO), "no fan");
    }
    // a fan: each point's span, rim, turn and its fan's pivot, plane and slide onto the mast
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 6.0, depth: 0.02 };
    let (_, b) = cut(&fan_mesh(), Some(&fan), &[]).unwrap();
    let d = fold_rows(&b);
    assert!(b.fan.iter().any(Option::is_some));
    for (p, r) in b.fan.iter().zip(&d) {
        let Some(p) = p else { continue };
        assert_eq!((r[0].z, r[0].w, r[1].w), (p.span, p.rim, 1.0));
        assert_eq!((r[5].truncate(), r[6].truncate(), r[7].truncate()), (p.pivot, p.n, p.to_mast), "its fan");
        assert_eq!(r[3], Vec4::from(p.shut));
    }
}

#[test]
fn a_cut_sail_carries_its_rows_as_vertex_attributes_and_its_numbers_in_the_shared_table() {
    let (m, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    let rows = fold_rows(&b);
    let mut fine = m.clone();
    add_fold(&mut fine, &rows[b.parts[0].clone()]);
    for (k, a) in FOLD_ATTRIBUTES.iter().enumerate() {
        let Some(VertexAttributeValues::Float32x4(v)) = fine.attribute(a.id) else { panic!("row {k} missing") };
        assert_eq!(v.len(), fine.count_vertices());
        assert_eq!(v[3], rows[3][k].to_array());
    }
    let [i0, i1] = info(1.5, Some(&b), Vec2::new(4.0, 2.0), 0.0);
    assert_eq!((i0, i1), (Vec4::new(1.5, b.size, 1.0, 0.0), Vec4::new(4.0, 2.0, b.pleats, b.depth * b.size)));
    assert_eq!(info(0.0, None, Vec2::ONE, 0.08)[0], Vec4::new(0.0, 0.0, 0.0, 0.08), "an uncut sail keeps its energy strength");
}

#[test]
fn the_bounds_hold_the_sail_open_bellied_and_shut() {
    let s = parse(&serde_json::json!({"billow": 0.04, "furl": 0.9, "fan": {}})).unwrap();
    let fan = s.fan.clone().unwrap();
    for (mesh, fan) in [(quad(10.0, 10.0), None), (fan_mesh(), Some(&fan))] {
        let (_, b) = cut(&mesh, fan, &[]).unwrap();
        let bounds = fold_bounds(&b, &s);
        let (lo, hi) = (Vec3::from(bounds.min()), Vec3::from(bounds.max()));
        let inside = |q: Vec3| q.cmpge(lo - 1e-4).all() && q.cmple(hi + 1e-4).all();
        for i in 0..b.rest.len() {
            for a in [0.0, 0.3, 0.6, 0.9] {
                let q = match b.fan.get(i).copied().flatten() {
                    Some(p) => fanned(&p, a, b.pleats, b.depth * b.size),
                    None => furled(b.rest[i], b.top[i], a),
                };
                assert!(inside(q), "{q} at fold {a} outside {lo}..{hi}");
            }
            assert!(inside(b.rest[i] + b.normal[i] * s.billow * b.size * BELLY_MAX));
        }
    }
}

#[test]
fn a_sail_eases_its_bulge_out_as_it_folds() {
    let s = parse(&serde_json::json!({"billow": 0.04, "furl": 0.9})).unwrap();
    let mut sail = Sail { ship: None, wind: 0.0, clock: 0.0, row: 0, furl: 0.0, size: 10.0, pleats: 6.0, depth: 0.02 };
    assert!(sail.fold(&s).abs_diff_eq(Vec4::new(0.4, 0.0, 6.0, 0.2), 1e-6), "open: the full bulge, not folded");
    sail.furl = 1.0;
    assert!(sail.fold(&s).abs_diff_eq(Vec4::new(0.0, 0.9, 6.0, 0.2), 1e-6), "shut: no bulge, folded by `furl`");
}

#[test]
fn a_fan_pleats_out_of_its_plane_only_while_it_is_closing() {
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 4.0, depth: 0.1 };
    let (_, b) = cut(&fan_mesh(), Some(&fan), &[]).unwrap();
    let depth = b.depth * b.size;
    assert!(depth > 0.0);
    let open = b.fan.iter().flatten().map(|pt| fanned(pt, 0.0, 4.0, depth).z.abs()).fold(0.0, f32::max);
    let shut = b.fan.iter().flatten().map(|pt| fanned(pt, 1.0, 4.0, depth).z.abs()).fold(0.0, f32::max);
    assert!(open < 1e-4 && shut > 0.01, "open {open}, shut {shut}");
}

#[test]
fn fan_rules_match_by_material_or_race_and_stay_off_without_the_key() {
    let s = parse(&serde_json::json!({"fan": {"match": ["gold"], "pleats": 99}})).unwrap();
    let fan = s.fan.unwrap();
    assert_eq!(fan.pleats, 24.0, "clamped");
    let name = |n: &str| GltfMaterialName(n.into());
    assert!(fan.applies(&name("gold sails.tga"), None) && fan.applies(&name("sail.tga"), Some("Navy")) && !fan.applies(&name("sail.tga"), Some("Pirate")));
    assert!(parse(&serde_json::json!({})).unwrap().fan.is_none());
    // a sail that does not fan keeps the roller-blind fold
    let (_, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    assert!(b.fan.is_empty());
}

/// Every sail primitive (material name contains "sail") of a ship GLB: positions, normals, triangles, the mast points of its
/// mesh and the mesh's index.
#[expect(clippy::type_complexity, reason = "test helper: the parsed parts of each sail, read once")]
fn glb_sails(bytes: &[u8]) -> Vec<(String, Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[usize; 3]>, Vec<Vec3>, usize)> {
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let bin_at = 20 + json_len + 8;
    let bin = &bytes[bin_at..];
    let read = |acc: usize, width: usize| -> Vec<u8> {
        let a = &doc["accessors"][acc];
        let v = &doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        bin[off..off + a["count"].as_u64().unwrap() as usize * width].to_vec()
    };
    let f3 = |b: Vec<u8>| -> Vec<[f32; 3]> { b.as_chunks::<12>().0.iter().map(|c| std::array::from_fn(|i| f32::from_le_bytes(c[4 * i..4 * i + 4].try_into().unwrap()))).collect() };
    let mut out = vec![];
    for (index, mesh) in doc["meshes"].as_array().unwrap().iter().enumerate() {
        let prims = mesh["primitives"].as_array().unwrap();
        let name_of = |p: &Value| doc["materials"][p["material"].as_u64().unwrap_or(0) as usize]["name"].as_str().unwrap_or("").to_string();
        let mast: Vec<Vec3> = prims
            .iter()
            .filter(|p| !name_of(p).to_lowercase().contains("sail"))
            .flat_map(|p| f3(read(p["attributes"]["POSITION"].as_u64().unwrap() as usize, 12)))
            .map(Vec3::from)
            .filter(|q| q.x.abs() < MAST_HALF_WIDTH)
            .collect();
        for p in prims {
            let name = name_of(p);
            if !name.to_lowercase().contains("sail") {
                continue;
            }
            let pos = f3(read(p["attributes"]["POSITION"].as_u64().unwrap() as usize, 12));
            let nor = f3(read(p["attributes"]["NORMAL"].as_u64().unwrap() as usize, 12));
            let ia = p["indices"].as_u64().unwrap() as usize;
            let wide = doc["accessors"][ia]["componentType"].as_u64() == Some(5125);
            let raw = read(ia, if wide { 4 } else { 2 });
            let idx: Vec<usize> = if wide {
                raw.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c) as usize).collect()
            } else {
                raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c) as usize).collect()
            };
            out.push((name, pos, nor, idx.as_chunks::<3>().0.to_vec(), mast.clone(), index));
        }
    }
    out
}

#[test]
#[ignore = "needs imported assets"]
fn every_navy_sail_is_one_connected_fan() {
    let (mut fans, mut main_fans, mut mains, mut on_mast) = (0, 0, 0, 0);
    for dir in std::fs::read_dir(crate::assets_dir().join("ships")).unwrap().flatten() {
        let ship: Value = crate::data::read_json(&dir.path().join("ship.json"));
        if ship["race"] != "Navy" {
            continue;
        }
        let Ok(bytes) = std::fs::read(dir.path().join("model.glb")) else { continue };
        for (name, pos, nor, tris, mast, _) in glb_sails(&bytes) {
            let groups = fan_groups(&pos, &tris);
            let mut by: std::collections::BTreeMap<usize, (Vec3, Vec<(Vec3, Vec3)>)> = Default::default();
            let mut scraps = 0;
            for t in &tris {
                for &i in t {
                    match groups[i] {
                        Some((k, hub)) => {
                            let g = by.entry(k).or_insert((hub, vec![]));
                            if !g.1.iter().any(|v| v.0 == Vec3::from(pos[i])) {
                                g.1.push((Vec3::from(pos[i]), Vec3::from(nor[i])));
                            }
                        }
                        None => scraps += 1,
                    }
                }
            }
            println!("{:?} {name}: {} fans, {scraps} corners of non-fan cloth (roller-blind fold)", dir.file_name(), by.len());
            let mut built: Vec<(usize, usize, FanSail)> = by.iter().filter_map(|(k, (hub, vs))| FanSail::new(vs, *hub).map(|f| (*k, vs.len(), f))).collect();
            for (k, (_, vs)) in &by {
                if !built.iter().any(|b| b.0 == *k) {
                    println!("   #{k}: {} verts, not a fan: roller-blind fold", vs.len());
                }
            }
            fold_lines(&mut built.iter_mut().map(|b| &mut b.2).collect::<Vec<_>>(), &mast);
            for (k, n, f) in &built {
                fans += 1;
                main_fans += usize::from(*n >= 80);
                println!(
                    "   #{k}: {n} verts, hub {:.2?}, span {:.0}..{:.0} deg, middle rib {:.0} deg from up, folds onto {:.2?}, hub moves {:.2?}",
                    f.pivot,
                    f.min.to_degrees(),
                    f.max.to_degrees(),
                    f.middle().angle_between(Vec3::Y).to_degrees(),
                    f.target,
                    f.to_mast
                );
                if f.middle().y > 0.5 {
                    mains += 1;
                    on_mast += usize::from(f.to_mast != Vec3::ZERO);
                }
            }
        }
    }
    println!("{on_mast} of {mains} main fans slide onto a mast");
    assert!(on_mast * 10 >= mains * 9, "only {on_mast} of {mains} main fans found their mast");
    assert!(fans > 20 && main_fans > 20, "{fans} fans, {main_fans} big ones");
}

#[test]
fn uv_scale_measures_world_length_per_uv_unit() {
    // 20 wide along u, 5 tall along v, UV 0..1 both ways: a stretched texture
    let s = uv_world_scale(&quad(20.0, 5.0)).unwrap();
    assert!((s - Vec2::new(20.0, 5.0)).length() < 1e-3, "{s}");
}

/// How far (a share of the sail size) a sail point bellies out at the sail's clock: a slow breath plus ripples running
/// across it; with little wind the cloth hangs slacker. The reference `sail_fold.wesl` repeats (with its gradient, `belly_slope`).
fn belly(rest: Vec3, size: f32, phase: f32, clock: f32, wind: f32) -> f32 {
    let k = 6.0 / size;
    let shape = 0.65 + 0.25 * ops::sin(1.1 * clock + phase) + 0.12 * ops::sin(3.3 * clock - k * (rest.y + 0.6 * rest.x) + phase);
    shape * (0.3 + 0.7 * wind)
}

/// The gradient of `belly` along the rest position, as `sail_fold.wesl` works it out for the bellied cloth's normal.
fn belly_slope(rest: Vec3, size: f32, phase: f32, clock: f32, wind: f32) -> Vec3 {
    let k = 6.0 / size;
    let arg = 3.3 * clock - k * (rest.y + 0.6 * rest.x) + phase;
    (0.3 + 0.7 * wind) * 0.12 * ops::cos(arg) * -k * Vec3::new(0.6, 1.0, 0.0)
}

#[test]
fn a_cut_sail_maps_its_cloth_from_the_hub_for_the_shader() {
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 4.0, depth: 0.0 };
    for (mesh, fan) in [(fan_mesh(), Some(&fan)), (quad(10.0, 10.0), None)] {
        let (fine, b) = cut(&mesh, fan, &[]).unwrap();
        let Some(VertexAttributeValues::Float32x2(place)) = fine.attribute(Mesh::ATTRIBUTE_UV_1) else { panic!("no uv_b") };
        for (i, [d, around]) in place.iter().enumerate() {
            match b.fan.get(i).copied().flatten() {
                Some(p) => assert_eq!((*d, *around), (p.rim, p.span), "a fan: from its hub, across its span"),
                None => assert!((b.rest[i].y - 10.0 * *d).abs() < 1e-4 && (b.rest[i].x - 10.0 * *around).abs() < 1e-4, "else up from the bottom edge, across"),
            }
        }
    }
}

/// `mesh`'s other layer: every triangle wound the other way, the normals turned round and other art (UVs) on it.
fn back_of(mesh: &Mesh) -> Mesh {
    let mut back = mesh.clone();
    let Some(VertexAttributeValues::Float32x3(n)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!() };
    back.insert_attribute(Mesh::ATTRIBUTE_NORMAL, n.iter().map(|n| n.map(|c| -c)).collect::<Vec<_>>());
    let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!() };
    back.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv.iter().map(|t| [0.5 + 0.25 * t[1], 0.1 * t[0]]).collect::<Vec<_>>());
    let tris = triangles(mesh, n.len());
    back.insert_indices(Indices::U32(tris.iter().flat_map(|&[a, b, c]| [a, c, b]).map(|i| i as u32).collect()));
    back
}

/// Both layers of one mesh: `mesh`'s triangles, then its other layer's.
fn two_layers(mesh: &Mesh) -> Mesh {
    let back = back_of(mesh);
    let attr = |m: &Mesh, a| m.attribute(a).cloned().unwrap();
    let mut both = mesh.clone();
    let n = mesh.count_vertices();
    for a in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
        let (VertexAttributeValues::Float32x3(f), VertexAttributeValues::Float32x3(b)) = (attr(mesh, a), attr(&back, a)) else { panic!() };
        both.insert_attribute(a, [f, b].concat());
    }
    let (VertexAttributeValues::Float32x2(f), VertexAttributeValues::Float32x2(b)) = (attr(mesh, Mesh::ATTRIBUTE_UV_0), attr(&back, Mesh::ATTRIBUTE_UV_0)) else { panic!() };
    both.insert_attribute(Mesh::ATTRIBUTE_UV_0, [f, b].concat());
    let tris = [triangles(mesh, n), triangles(&back, n).into_iter().map(|t| t.map(|i| i + n)).collect()].concat();
    both.insert_indices(Indices::U32(tris.into_iter().flatten().map(|i| i as u32).collect()));
    both
}

/// Where the cut cloth's vertex `i` is with the cloth bellied (`amp` mesh units) and folded (`furl`), as the vertex stage puts
/// it from the fold rows (`sail_fold.wesl`).
fn shaped(b: &Billow, d: &[[Vec4; FOLD_ROWS]], i: usize, amp: f32, furl: f32) -> Vec3 {
    let r = &d[i];
    let (r0, r1, n) = (r[0], r[1], r[4].truncate());
    let bellied = b.rest[i] + n * amp * r0.x * belly(b.rest[i], b.size, 0.4, 1.7, 0.8);
    if r1.w > 0.5 {
        let p = FanPoint {
            pivot: r[5].truncate(),
            n: r[6].truncate(),
            span: r0.z,
            rim: r0.w,
            rest: b.rest[i] - r[5].truncate(),
            shut: Quat::from_vec4(r[3]),
            to_mast: r[7].truncate(),
        };
        fanned(&p, furl, b.pleats, b.depth * b.size) + (bellied - b.rest[i])
    } else {
        furled(bellied, r0.y, furl)
    }
}

/// The cloth's two layers in one mesh or in two (emblem and plain cloth): cut and folded together, every vertex of the back
/// layer moves exactly as the front one at its place, however the cloth bellies and folds.
#[test]
fn both_layers_of_a_sail_belly_and_fold_as_one() {
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 6.0, depth: 0.05 };
    for (front, fan) in [(quad(10.0, 8.0), None), (fan_mesh(), Some(&fan))] {
        let back = back_of(&front);
        let one = two_layers(&front);
        for parts in [vec![&one], vec![&front, &back]] {
            let (meshes, b) = subdivide(&parts, fan, &[]).unwrap();
            assert_eq!(meshes.len(), parts.len());
            assert_eq!(b.tris.len(), meshes.iter().map(|m| m.indices().unwrap().len() / 3).sum::<usize>(), "no copies: every triangle has its twin");
            let twins = (0..b.rest.len()).filter(|&i| b.leader[i] != i).count();
            assert_eq!(2 * twins, b.rest.len(), "half the cut vertices are the other layer's");
            let d = fold_rows(&b);
            for i in 0..b.rest.len() {
                let l = b.leader[i];
                assert!(b.rest[i].distance(b.rest[l]) < 1e-5, "a twin lies on its leader: {} {}", b.rest[i], b.rest[l]);
                for (amp, furl) in [(0.0, 0.0), (0.4, 0.0), (0.4, 0.5), (0.1, 0.9), (0.0, 1.0)] {
                    let (q, ql) = (shaped(&b, &d, i, amp, furl), shaped(&b, &d, l, amp, furl));
                    assert!(q.distance(ql) < 1e-5, "billow {amp}, furl {furl}: the layers part, {q} vs {ql}");
                }
                // the ripple rides the shared billow direction, so the two layers take the same lift
                let lift = |k: usize| d[k][4].truncate() * d[k][0].x * ripple_lift(b.rest[k], b.size, 0.4, 1.7, 1.4);
                assert!(lift(i).distance(lift(l)) < 1e-5, "the ripple opens the seam");
            }
            // each part's mesh gets its own vertices' rows
            for (k, part) in b.parts.iter().enumerate() {
                assert_eq!(part.len(), meshes[k].count_vertices());
            }
        }
    }
}

#[test]
fn a_triangle_with_no_twin_gets_a_reversed_copy_so_the_sail_shows_from_behind() {
    let (fine, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    let tris = triangles(&fine, b.rest.len());
    let facing = |t: &[usize; 3]| (b.rest[t[1]] - b.rest[t[0]]).cross(b.rest[t[2]] - b.rest[t[0]]).z;
    let (front, behind) = (tris.iter().filter(|t| facing(t) > 0.0).count(), tris.iter().filter(|t| facing(t) < 0.0).count());
    assert!(front > 0 && front == behind, "{front} facing forward, {behind} back");
    // the copy is the same cloth: it moves with the original
    assert!((0..b.rest.len()).all(|i| b.pin[i] == b.pin[b.leader[i]] && b.normal[i] == b.normal[b.leader[i]]));
}

/// Two triangles sharing an edge, folded so they are not one plane.
fn crease() -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 1.2]]);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    m
}

fn float_bits(mesh: &Mesh, position: bool) -> Vec<[u32; 3]> {
    let attr = if position { Mesh::ATTRIBUTE_POSITION } else { Mesh::ATTRIBUTE_NORMAL };
    let Some(VertexAttributeValues::Float32x3(v)) = mesh.attribute(attr) else { panic!() };
    v.iter().map(|c| c.map(f32::to_bits)).collect()
}

fn vecs(mesh: &Mesh, position: bool) -> Vec<Vec3> {
    let attr = if position { Mesh::ATTRIBUTE_POSITION } else { Mesh::ATTRIBUTE_NORMAL };
    let Some(VertexAttributeValues::Float32x3(v)) = mesh.attribute(attr) else { panic!() };
    v.iter().map(|c| Vec3::from(*c)).collect()
}

/// `parts` are the layers of one cloth. A cut keeps the welded normal at a vertex shared by adjacent triangles of one layer,
/// and the other layer faces the opposite way. Shading does not move a vertex.
fn layers_share_a_normal(parts: &[&Mesh]) {
    let (meshes, b) = subdivide(parts, None, &[]).unwrap();
    assert!(b.normal.iter().zip(&b.leader).all(|(n, &l)| *n == b.normal[l]), "the belly direction stays one way for both layers");
    let (mut at, mut facets_at) = (std::collections::HashMap::<([i64; 3], bool), Vec<Vec3>>::new(), std::collections::HashMap::<([i64; 3], bool), Vec<Vec3>>::new());
    for (k, mesh) in meshes.iter().enumerate() {
        let part = b.parts[k].clone();
        let mut facet = mesh.clone();
        facet.compute_smooth_normals();
        let mut shaded = mesh.clone();
        shade_normals(&mut shaded, &b.leader, part.clone());
        assert_eq!(float_bits(&shaded, true), float_bits(mesh, true), "shading does not move a vertex");
        let (pos, nor, was) = (vecs(&shaded, true), vecs(&shaded, false), vecs(mesh, false));
        let fnor = vecs(&facet, false);
        for i in 0..pos.len() {
            let v = part.start + i;
            let (got, src) = (nor[i], was[i]);
            if b.leader[v] == v {
                assert_eq!(got, src, "the leader layer keeps the welded normal");
            } else {
                assert_eq!(got, -src, "the back layer faces the other way");
            }
            let key = (spot(pos[i].to_array()), b.leader[v] == v);
            at.entry(key).or_default().push(got);
            facets_at.entry(key).or_default().push(fnor[i]);
        }
    }
    let (mut welded, mut creased, mut opposed) = (0, 0, 0);
    for (key, ns) in &at {
        if ns.len() < 2 {
            continue;
        }
        welded += 1;
        assert!(ns.iter().all(|n| (*n - ns[0]).length() < 1e-5), "one layer shares a normal at {key:?}: {ns:?}");
        let facets = &facets_at[key];
        if facets.iter().any(|n| (*n - facets[0]).length() > 1e-3) {
            creased += 1;
        }
    }
    for ((p, leader), ns) in &at {
        if !leader {
            continue;
        }
        let Some(back) = at.get(&(*p, false)) else { continue };
        assert!((ns[0] + back[0]).length() < 1e-4, "layers face apart at {p:?}: {} vs {}", ns[0], back[0]);
        opposed += 1;
    }
    assert!(welded > 0 && creased > 0 && opposed > 0, "shared {welded}, creased when faceted {creased}, opposed {opposed}");
}

#[test]
fn cut_shading_welds_a_layer_and_turns_the_back_around() {
    let front = crease();
    let back = back_of(&front);
    layers_share_a_normal(&[&two_layers(&front)]);
    layers_share_a_normal(&[&front, &back]);
    // a fan's hub is where its wedges meet; the weld must not move it
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 6.0, depth: 0.02 };
    let (meshes, b) = subdivide(&[&fan_mesh()], Some(&fan), &[]).unwrap();
    let hub = |m: &Mesh| vecs(m, true).iter().any(|p| p.length() < 1e-5);
    assert!(hub(&meshes[0]), "the cut keeps the hub");
    let mut shaded = meshes[0].clone();
    shade_normals(&mut shaded, &b.leader, b.parts[0].clone());
    assert_eq!(float_bits(&shaded, true), float_bits(&meshes[0], true), "shading does not move the hub");
    assert!(hub(&shaded));
}

/// Two panels sharing a diagonal, with the edge's vertices duplicated so each panel has its own UVs.
fn seam_panels() -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.6], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.6]]);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 6]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.2, 0.8], [0.9, 0.7], [0.3, 0.1]]);
    m.insert_indices(Indices::U32(vec![0, 1, 2, 3, 4, 5]));
    m
}

/// A long panel and a short one sharing an edge, so the long one is cut finer and would leave T-junctions.
fn stepped_panels() -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [-0.4, 1.0, 0.3]]);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 6]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.0, 0.0], [0.0, 1.0], [0.2, 0.5]]);
    m.insert_indices(Indices::U32(vec![0, 1, 2, 3, 4, 5]));
    m
}

fn bits3(v: Vec3) -> [u32; 3] {
    v.to_array().map(f32::to_bits)
}

/// Which output vertices face the same way as the panels above (their triangles' normals have +z).
fn facing_up(b: &Billow) -> Vec<bool> {
    let mut z = vec![0.0f32; b.rest.len()];
    for t in &b.tris {
        let n = (b.rest[t[1]] - b.rest[t[0]]).cross(b.rest[t[2]] - b.rest[t[0]]);
        for &i in t {
            z[i] += n.z;
        }
    }
    z.into_iter().map(|z| z >= 0.0).collect()
}

fn on_segment(p: Vec3, a: Vec3, c: Vec3) -> bool {
    let d = c - a;
    let t = (p - a).dot(d) / d.length_squared();
    let hit = a + d * t.clamp(0.0, 1.0);
    (-1e-4..=1.0 + 1e-4).contains(&t) && (p - hit).length() < 1e-4
}

/// Leader-layer vertices that lie on segment `a`–`c`, grouped by place.
fn edge_groups(b: &Billow, a: Vec3, c: Vec3) -> std::collections::HashMap<[i64; 3], Vec<usize>> {
    let up = facing_up(b);
    let mut g = std::collections::HashMap::<[i64; 3], Vec<usize>>::new();
    for (i, (&faces_up, rest)) in up.iter().zip(&b.rest).enumerate() {
        if faces_up && on_segment(*rest, a, c) {
            g.entry(spot(rest.to_array())).or_default().push(i);
        }
    }
    g
}

/// Shared-edge copies of one layer, at rest and after the fold the shader applies, are one point. `rows` is what the vertex
/// stage reads, with the gradients welded across the edge.
fn assert_edge_shut(b: &Billow, rows: &[[Vec4; FOLD_ROWS]], a: Vec3, c: Vec3) {
    let groups = edge_groups(b, a, c);
    let mut mids = 0;
    for (k, vs) in &groups {
        assert!(vs.len() >= 2, "a T-junction at {k:?}: only {} vertex on the edge", vs.len());
        let p0 = bits3(b.rest[vs[0]]);
        assert!(vs.iter().all(|&i| bits3(b.rest[i]) == p0), "rest positions on the edge differ");
        assert!(vs.iter().all(|&i| rows[i][0].x.to_bits() == rows[vs[0]][0].x.to_bits()), "pins on the edge differ");
        assert!(vs.iter().all(|&i| bits3(rows[i][4].truncate()) == bits3(rows[vs[0]][4].truncate())), "fold normals on the edge differ");
        for &(amp, furl) in &[(0.0, 0.0), (0.45, 0.0), (0.3, 0.6), (0.0, 1.0)] {
            let q0 = bits3(shaped(b, rows, vs[0], amp, furl));
            for &i in &vs[1..] {
                assert_eq!(bits3(shaped(b, rows, i, amp, furl)), q0, "amp {amp} furl {furl} opens the edge");
            }
        }
        if b.rest[vs[0]].distance(a) > 1e-3 && b.rest[vs[0]].distance(c) > 1e-3 {
            mids += 1;
        }
    }
    assert!(mids > 0, "the shared edge has no sample between its corners");
    for i in 0..b.rest.len() {
        let l = b.leader[i];
        assert_eq!(bits3(b.rest[i]), bits3(b.rest[l]), "the back layer leaves the front");
        for &(amp, furl) in &[(0.45, 0.0), (0.2, 0.8)] {
            assert_eq!(bits3(shaped(b, rows, i, amp, furl)), bits3(shaped(b, rows, l, amp, furl)), "the layers part along the edge");
        }
    }
}

fn rows_of(b: &Billow) -> Vec<[Vec4; FOLD_ROWS]> {
    let mut rows = fold_rows(b);
    weld_fold_edges(&mut rows, b);
    rows
}

#[test]
fn shared_edges_stay_shut_when_the_cloth_moves() {
    let diagonal = (Vec3::new(4.0, 0.0, 0.0), Vec3::new(0.0, 4.0, 0.6));
    let step = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
    for (mesh, seg) in [(seam_panels(), diagonal), (stepped_panels(), step)] {
        let back = back_of(&mesh);
        for parts in [vec![mesh.clone()], vec![mesh.clone(), back]] {
            let (_, b) = subdivide(&parts.iter().collect::<Vec<_>>(), None, &[]).unwrap();
            let rows = rows_of(&b);
            assert_edge_shut(&b, &rows, seg.0, seg.1);
            let groups = edge_groups(&b, seg.0, seg.1);
            for vs in groups.values() {
                let g0 = (rows[vs[0]][1].truncate(), rows[vs[0]][2].truncate());
                assert!(vs.iter().all(|&i| (rows[i][1].truncate(), rows[i][2].truncate()) == g0), "the tilt differs across the edge");
            }
        }
    }
    // a fan's ribs share an edge; the weld must not open it, and the hub stays put
    let fan = Fan { matching: Default::default(), races: vec![], pleats: 6.0, depth: 0.02 };
    let (_, b) = subdivide(&[&fan_mesh()], Some(&fan), &[]).unwrap();
    let rows = rows_of(&b);
    assert!(b.rest.iter().any(|p| p.length() < 1e-5), "the hub stays");
    let up = facing_up(&b);
    let mut at: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for (i, (&faces_up, rest)) in up.iter().zip(&b.rest).enumerate() {
        if faces_up {
            at.entry(spot(rest.to_array())).or_default().push(i);
        }
    }
    let mut shared = 0;
    for vs in at.values() {
        if vs.len() < 2 {
            continue;
        }
        shared += 1;
        for &(amp, furl) in &[(0.4, 0.0), (0.2, 0.7)] {
            let q0 = bits3(shaped(&b, &rows, vs[0], amp, furl));
            assert!(vs.iter().all(|&i| bits3(shaped(&b, &rows, i, amp, furl)) == q0), "a fan edge opens");
        }
    }
    assert!(shared > 8, "fan wedges did not meet along an edge");
}

/// `shaped`, plus the outward ripple the vertex stage adds on a welded fold (`sail_fold.wesl` when `motion` is set).
fn rippled(b: &Billow, d: &[[Vec4; FOLD_ROWS]], i: usize, amp: f32, furl: f32) -> Vec3 {
    let n = d[i][4].truncate();
    let pin = d[i][0].x;
    let travel = 0.02 * b.size * ripple_open(furl, 0.9);
    shaped(b, d, i, amp, furl) + n * pin * travel * ripple_lift(b.rest[i], b.size, 0.4, 1.7, 1.4)
}

/// Welded shading and a shared-edge cut (including a T-junction) still take one ripple: both layers lift alike, a seam
/// does not open, and a pinned outline does not move.
#[test]
fn the_ripple_follows_the_welded_fold_without_opening_a_seam() {
    let cases = [(seam_panels(), Vec3::new(4.0, 0.0, 0.0), Vec3::new(0.0, 4.0, 0.6)), (stepped_panels(), Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0))];
    for (mesh, a, c) in cases {
        let back = back_of(&mesh);
        for parts in [vec![mesh.clone()], vec![mesh, back]] {
            let (_, b) = subdivide(&parts.iter().collect::<Vec<_>>(), None, &[]).unwrap();
            let rows = rows_of(&b);
            let states = [(0.45, 0.0), (0.3, 0.6), (0.0, 0.9)];
            for vs in edge_groups(&b, a, c).values() {
                assert!(vs.len() >= 2, "a shared edge needs both copies, including a T-junction's");
                for &(amp, furl) in &states {
                    let q0 = rippled(&b, &rows, vs[0], amp, furl);
                    for &i in &vs[1..] {
                        assert!(rippled(&b, &rows, i, amp, furl).distance(q0) < 1e-5, "the ripple opens the welded edge at {q0}");
                    }
                }
            }
            let mut pinned = 0;
            for i in 0..b.rest.len() {
                let l = b.leader[i];
                for &(amp, furl) in &states {
                    let (q, ql) = (rippled(&b, &rows, i, amp, furl), rippled(&b, &rows, l, amp, furl));
                    assert!(q.distance(ql) < 1e-5, "the layers lift apart under the ripple: {q} vs {ql}");
                }
                if rows[i][0].x < 1e-4 {
                    pinned += 1;
                    let extra = rippled(&b, &rows, i, 0.4, 0.0) - shaped(&b, &rows, i, 0.4, 0.0);
                    assert!(extra.length() < 1e-5, "a pinned edge takes the ripple: {extra}");
                }
            }
            assert!(pinned > 0, "the outline is not pinned");
        }
    }
    let (_, b) = cut(&quad(10.0, 10.0), None, &[]).unwrap();
    let rows = rows_of(&b);
    let mut hem = 0;
    for (i, rest) in b.rest.iter().enumerate() {
        let edge = rest.x.min(10.0 - rest.x).min(rest.y).min(10.0 - rest.y) < 1e-4;
        if edge {
            hem += 1;
            assert!(rows[i][0].x < 1e-3, "the hem is not pinned: {}", rows[i][0].x);
            let extra = rippled(&b, &rows, i, 0.5, 0.0) - shaped(&b, &rows, i, 0.5, 0.0);
            assert!(extra.length() < 1e-3, "the ripple lifts the hem by {}", extra.length());
        }
    }
    assert!(hem > 0, "the quad has no hem");
}

#[test]
fn sail_meshes_sharing_triangles_are_one_cloth() {
    let front = quad(10.0, 10.0);
    let back = back_of(&front);
    let mut apart = quad(4.0, 4.0);
    let Some(VertexAttributeValues::Float32x3(p)) = apart.attribute(Mesh::ATTRIBUTE_POSITION).cloned() else { panic!() };
    apart.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.iter().map(|q| [q[0] + 20.0, q[1], q[2]]).collect::<Vec<_>>());
    assert_eq!(layer_groups(&[&front, &apart, &back]), vec![vec![0, 2], vec![1]]);
}

#[test]
#[ignore = "needs imported assets"]
fn on_every_ship_the_cloth_stays_whole_however_it_bellies_and_folds() {
    let (mut vertices, mut lone, mut cloths) = (0, 0, 0);
    for dir in std::fs::read_dir(crate::assets_dir().join("ships")).unwrap().flatten() {
        let ship: Value = crate::data::read_json(&dir.path().join("ship.json"));
        let Ok(bytes) = std::fs::read(dir.path().join("model.glb")) else { continue };
        let fan = (ship["race"] == "Navy").then_some(Fan { matching: Default::default(), races: vec![], pleats: 7.0, depth: 0.03 });
        let mut by_node: std::collections::BTreeMap<usize, (Vec<Mesh>, Vec<Vec3>)> = Default::default();
        for (_, pos, nor, tris, mast, node) in glb_sails(&bytes) {
            let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.clone());
            m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
            m.insert_attribute(Mesh::ATTRIBUTE_UV_0, pos.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>());
            m.insert_indices(Indices::U32(tris.iter().flatten().map(|&i| i as u32).collect()));
            let e = by_node.entry(node).or_insert((vec![], mast));
            e.0.push(m);
        }
        for (meshes, mast) in by_node.values() {
            let all: Vec<&Mesh> = meshes.iter().collect();
            for group in layer_groups(&all) {
                let parts: Vec<&Mesh> = group.iter().map(|&k| all[k]).collect();
                let Some((_, b)) = subdivide(&parts, fan.as_ref(), mast) else { continue };
                cloths += 1;
                let mut d = fold_rows(&b);
                weld_fold_edges(&mut d, &b);
                let mut paired = vec![false; b.rest.len()];
                let mut at: std::collections::HashMap<[i64; 3], Vec<usize>> = Default::default();
                for i in 0..b.rest.len() {
                    if b.leader[i] != i {
                        (paired[i], paired[b.leader[i]]) = (true, true);
                    }
                    at.entry(spot(b.rest[i].to_array())).or_default().push(i);
                }
                // every vertex at a place stays with the others of its sail there: the other layer, and the next wedge of a fan
                // (two sails that touch fold apart, and a seam in the art's UVs, where the cloth is pinned differently on either
                // side, may open)
                let sail = |i: usize| (b.pin[i], b.top[i], d[i][1].w, d[i][5].to_array().map(f32::to_bits));
                for v in at.values() {
                    for &i in v.iter().filter(|&&i| sail(i) == sail(v[0])) {
                        for (amp, furl) in [(0.3, 0.0), (0.2, 0.6), (0.0, 0.9)] {
                            let (q, q0) = (shaped(&b, &d, i, amp, furl), shaped(&b, &d, v[0], amp, furl));
                            assert!(q.distance(q0) < 1e-4, "{:?}: the cloth tears at {q} vs {q0}", dir.file_name());
                        }
                    }
                }
                vertices += b.rest.len();
                lone += paired.iter().filter(|p| !**p).count();
            }
        }
    }
    println!("{cloths} cloths, {vertices} cut vertices, {lone} with no twin");
    assert!(cloths > 100 && lone * 1000 < vertices, "{lone} of {vertices} cut vertices have no other layer");
}

/// Two sails of one retail texture on two masts: one shared material (so they batch in every pass), each its own row (its
/// `MeshTag`) with its numbers in the shared table, and its fold rows in its own cut mesh.
#[test]
fn sails_of_one_texture_share_a_material_and_differ_only_by_their_row() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<SailMaterial>()
        .init_asset::<ShaderBuffer>()
        .insert_resource(Look::parse(&serde_json::json!({"sails": {"billow": 0.04, "furl": 0.9}})))
        .add_systems(Startup, make_state)
        .add_systems(Update, sails);
    let w = app.world_mut();
    let cloth = w.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
    let sail = |w: &mut World| {
        let mesh = w.resource_mut::<Assets<Mesh>>().add(quad(10.0, 8.0));
        let e = w.spawn((Mesh3d(mesh), MeshMaterial3d(cloth.clone()), GltfMaterialName("Sail.tga".into()))).id();
        w.spawn(Transform::default()).add_child(e);
        e
    };
    let (a, b) = (sail(w), sail(w));
    app.update();
    let w = app.world();
    let mat = |e: Entity| w.get::<MeshMaterial3d<SailMaterial>>(e).expect("restyled").0.id();
    assert_eq!(mat(a), mat(b), "one material for both");
    assert_eq!(w.resource::<Assets<SailMaterial>>().len(), 1);
    let id = mat(a);
    let styled = w.resource::<Assets<SailMaterial>>().get(id).unwrap();
    assert_eq!(styled.extension.u.energy, Vec4::new(0.0, 0.0, 0.9, 0.0), "the line is off; furl is stored and unread");
    assert_eq!(styled.extension.u.ripple, Vec4::ZERO, "no ripple unless the profile asks");
    let (ta, tb) = (w.get::<MeshTag>(a).unwrap().value, w.get::<MeshTag>(b).unwrap().value);
    assert_ne!(ta, tb, "each its own row");
    let rows = w.resource::<Assets<ShaderBuffer>>().get(&INFO).and_then(|t| t.cast_slice::<Vec4>()).expect("the shared table").to_vec();
    for t in [ta, tb] {
        assert_eq!(rows[2 * t as usize].z, 1.0, "row {t}: a cut sail");
        assert_eq!(rows[2 * t as usize].w, 0.0, "row {t}: no energy unless the profile asks");
        assert!(rows[2 * t as usize + 1].x > 0.0, "row {t}: its pattern scale");
    }
    let meshes = w.resource::<Assets<Mesh>>();
    for e in [a, b] {
        let m = meshes.get(&w.get::<Mesh3d>(e).unwrap().0).unwrap();
        assert!(FOLD_ATTRIBUTES.iter().all(|f| m.attribute(f.id).is_some()), "its fold rows in its own mesh");
    }
}

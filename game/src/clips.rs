//! Mesh scene animation clips (`data/animations.json`, docs/re/effects.md "Break-apart animation clips"): keyframed offsets of a
//! node's position and yaw/pitch/roll from its rest pose. Ships play theirs once on death, base windmills loop theirs.
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

/// One keyframe: time, value, curve kind (0 linear, 1 Hermite with the stored tangents, 2 Kochanek-Bartels), tension, continuity,
/// bias, in tangent, out tangent.
type Key = [f32; 8];

#[derive(Clone, Debug, Default)]
pub struct Clip {
    pub duration: f32,
    /// Per animated element name.
    motions: HashMap<String, Motion>,
}

/// Six channels (x, y, z in game axes, then yaw, pitch, roll in radians). A mesh layer also has its pivot (Bevy axes, where the
/// layer's mesh holds its turning point) and rest yaw, pitch, roll; other elements have neither.
#[derive(Clone, Debug, Default)]
struct Motion {
    channels: [Vec<Key>; 6],
    pivot: Vec3,
    rot: [f32; 3],
}

/// Every scene's clips by scene name, as in `data/animations.json`.
pub type Clips = HashMap<String, Vec<(String, Clip)>>;

/// Load `data/animations.json`; empty for imports that predate it.
pub fn load(root: &std::path::Path) -> Clips {
    let Some(doc) = crate::data::try_json(&root.join("data/animations.json")) else { return default() };
    let num = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
    let scenes = doc.as_object().into_iter().flatten();
    scenes
        .map(|(scene, clips)| {
            let clips = clips.as_array().into_iter().flatten().map(|c| {
                let motions = c["motions"].as_array().into_iter().flatten().filter_map(|m| {
                    let ch = m["channels"].as_array()?;
                    let keys = |i: usize| ch.get(i)?.as_array().map(|k| k.iter().map(|k| std::array::from_fn(|j| num(&k[j]))).collect::<Vec<Key>>());
                    let three = |v: &Value| -> [f32; 3] { std::array::from_fn(|i| num(&v[i])) };
                    let [px, py, pz] = three(&m["pivot"]);
                    let motion = Motion { channels: [keys(0)?, keys(1)?, keys(2)?, keys(3)?, keys(4)?, keys(5)?], pivot: crate::data::conv(px, py, pz), rot: three(&m["rot"]) };
                    Some((m["target"].as_str()?.to_string(), motion))
                });
                (c["name"].as_str().unwrap_or("").to_string(), Clip { duration: num(&c["duration"]), motions: motions.collect() })
            });
            (scene.clone(), clips.collect())
        })
        .collect()
}

/// One channel at time `t`: a segment's first key picks the curve; values are held outside the keys. Matches `tools/skin.py`.
fn sample(keys: &[Key], t: f32) -> f32 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else { return 0.0 };
    if t <= first[0] {
        return first[1];
    }
    for (k, w) in keys.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        if t > b[0] {
            continue;
        }
        let u = (t - a[0]) / (b[0] - a[0]).max(1e-6);
        if a[2] == 0.0 {
            return a[1] + (b[1] - a[1]) * u;
        }
        let (u2, u3) = (u * u, u * u * u);
        let h = [2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u, -2.0 * u3 + 3.0 * u2, u3 - u2];
        let (s0, s1) = if a[2] == 1.0 {
            (a[7], b[6])
        } else {
            let p = if k > 0 { keys[k - 1] } else { a };
            let (t0, c0, b0, t1, c1, b1) = (a[3], a[4], a[5], b[3], b[4], b[5]);
            (
                ((1.0 - t0) * (1.0 + c0) * (1.0 + b0) * (a[1] - p[1]) + (1.0 - t0) * (1.0 - c0) * (1.0 - b0) * (b[1] - a[1])) * ((b[0] - a[0]) / (b[0] - p[0]).max(1e-6)),
                (1.0 - t1) * (1.0 - c1) * (1.0 + b1) * (b[1] - a[1]),
            )
        };
        return h[0] * a[1] + h[1] * s0 + h[2] * b[1] + h[3] * s1;
    }
    last[1]
}

impl Clip {
    /// A hand-made clip for tests: `target` slides `x` units along starboard over `duration` seconds.
    #[cfg(test)]
    pub fn slide(target: &str, duration: f32, x: f32) -> Clip {
        let line = |v: f32| vec![[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [duration, v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
        let channels = [line(x), line(0.0), line(0.0), line(0.0), line(0.0), line(0.0)];
        Clip { duration, motions: HashMap::from([(target.to_string(), Motion { channels, ..default() })]) }
    }
    /// The pose of element `name` at clip time `t`, in Bevy axes: the clip's offsets added to the rest position and to the rest
    /// yaw, pitch, roll, the rotation rebuilt from those angles (yaw about up, then pitch about starboard, then roll about forward)
    /// and applied about the element's pivot. `rest` is the node as placed without its rest angles (a mesh layer sits at its
    /// position minus its pivot); its own rotation is kept underneath. None if the clip does not animate it.
    pub fn pose(&self, name: &str, t: f32, rest: Transform) -> Option<Transform> {
        let m = self.motions.get(name)?;
        let v: [f32; 6] = std::array::from_fn(|i| sample(&m.channels[i], t));
        let [yaw, pitch, roll] = [m.rot[0] + v[3], m.rot[1] + v[4], m.rot[2] + v[5]];
        let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(-roll);
        let rotation = rest.rotation * turn;
        let about_pivot = rest.rotation * m.pivot - rotation * m.pivot;
        Some(Transform { translation: rest.translation + crate::data::conv(v[0], v[1], v[2]) + about_pivot, rotation, scale: rest.scale })
    }
    /// Whether the clip animates `name`.
    pub fn animates(&self, name: &str) -> bool {
        self.motions.contains_key(name)
    }
}

/// A base or island whose mesh scene has a looping `ENVIRONMENT` clip (windmills, mine machinery): plays from spawn.
#[derive(Component)]
pub struct SceneLoop(pub String);

/// The animated node's pose before the clip touched it.
#[derive(Component)]
pub struct Rest(Transform);

pub fn plugin(app: &mut App) {
    app.add_systems(Update, play_loops);
}

/// The nodes a clip animates, with their pre-clip pose.
pub type Nodes<'w, 's> = Query<'w, 's, (&'static Name, &'static mut Transform, Option<&'static Rest>)>;

/// Poses the nodes below `root` at clip time `t`. The first call only records each node's rest pose (applied from the next frame).
pub fn pose_scene(commands: &mut Commands, clip: &Clip, t: f32, root: Entity, children: &Query<&Children>, nodes: &mut Nodes) {
    for d in children.iter_descendants(root) {
        let Ok((name, mut tf, rest)) = nodes.get_mut(d) else { continue };
        if !clip.animates(name) {
            continue;
        }
        let Some(rest) = rest else {
            commands.entity(d).insert(Rest(*tf));
            continue;
        };
        if let Some(pose) = clip.pose(name, t, rest.0) {
            *tf = pose;
        }
    }
}

/// The named clip of a scene.
pub fn find<'a>(clips: &'a Clips, scene: &str, name: &str) -> Option<&'a Clip> {
    clips.get(scene)?.iter().find(|(n, _)| n == name).map(|(_, c)| c)
}

fn play_loops(mut commands: Commands, time: Res<Time>, lib: Option<Res<crate::data::Library>>, scenery: Query<(Entity, &SceneLoop)>, children: Query<&Children>, mut nodes: Nodes) {
    let Some(lib) = lib else { return };
    for (e, SceneLoop(scene)) in &scenery {
        let Some(clip) = find(&lib.clips, scene, "ENVIRONMENT") else { continue };
        pose_scene(&mut commands, clip, time.elapsed_secs() % clip.duration.max(1e-3), e, &children, &mut nodes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(keys: [Vec<Key>; 6]) -> Clip {
        Clip { duration: 2.0, motions: HashMap::from([("n".to_string(), Motion { channels: keys, ..default() })]) }
    }

    #[test]
    fn linear_offsets_move_and_turn_from_the_rest_pose() {
        let line = |v: f32| vec![[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [2.0, v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
        let c = clip([line(4.0), line(2.0), line(0.0), line(1.0), vec![], line(0.0)]);
        let rest = Transform::from_xyz(10.0, 0.0, 0.0);
        let p = c.pose("n", 1.0, rest).unwrap();
        // game +y (forward) is Bevy -z; yaw turns about up
        assert!((p.translation - Vec3::new(12.0, 0.0, -1.0)).length() < 1e-5, "{:?}", p.translation);
        assert!((p.rotation.angle_between(Quat::from_rotation_y(0.5))) < 1e-5);
        assert!(c.pose("other", 1.0, rest).is_none());
        assert_eq!(c.pose("n", 9.0, rest).unwrap().translation, Vec3::new(14.0, 0.0, -2.0), "held after the last key");
    }

    #[test]
    fn a_layer_turns_about_its_pivot_at_its_rest_angles_plus_the_clip() {
        // Norville's windmill (BaseSafetytown): blades modelled about a hub 13.19 up (pivot), rest yaw -0.569, the clip one full
        // pitch turn over 16.67 s. The hub stays put and the blade axis is the rest-yawed starboard axis.
        let pivot = crate::data::conv(0.0, 0.0, 13.19);
        let turn = vec![[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [16.67, -std::f32::consts::TAU, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
        let channels = [vec![], vec![], vec![], vec![], turn, vec![]];
        let c = Clip { duration: 16.67, motions: HashMap::from([("w".to_string(), Motion { channels, pivot, rot: [-0.569, 0.0, 0.0] })]) };
        let rest = Transform::from_translation(crate::data::conv(-76.7, 26.8, 25.0));
        let hub = rest.translation + pivot;
        for t in [0.0, 2.0, 5.0, 8.335, 12.0] {
            let p = c.pose("w", t, rest).unwrap();
            assert!((p.transform_point(pivot) - hub).length() < 1e-4, "hub moved at t {t}");
            let axis = p.rotation * Vec3::X;
            let want = crate::data::conv(ops::cos(-0.569f32), ops::sin(-0.569f32), 0.0);
            assert!((axis - want).length() < 1e-4, "spin axis {axis:?} at t {t}");
        }
        let half = c.pose("w", 8.335, rest).unwrap();
        assert!((half.transform_point(pivot + Vec3::Y) - (hub - Vec3::Y)).length() < 1e-3, "half a turn puts the top blade at the bottom");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn norvilles_windmill_turns_about_its_hub_once_per_16_7_seconds() {
        let clips = load(crate::assets_dir());
        let c = find(&clips, "BaseSafetytown", "ENVIRONMENT").expect("Norville's windmill clip");
        assert!((c.duration - 16.667).abs() < 1e-3);
        let m = &c.motions["WindMill_Layer2"];
        assert!((m.pivot - crate::data::conv(0.0, -0.038, 13.192)).length() < 1e-3, "pivot {:?}; re-import for the pivot", m.pivot);
        assert!((m.rot[0] + 0.569).abs() < 1e-3);
        let rest = Transform::from_xyz(1.0, 2.0, 3.0);
        let quarter = c.pose("WindMill_Layer2", c.duration / 4.0, rest).unwrap();
        assert!((quarter.transform_point(m.pivot) - (rest.translation + m.pivot)).length() < 1e-3, "hub fixed");
        let axis = crate::data::conv(ops::cos(-0.569f32), ops::sin(-0.569f32), 0.0);
        let (spin, angle) = (quarter.rotation * Quat::from_rotation_y(0.569)).to_axis_angle();
        assert!((spin.dot(axis).abs() - 1.0).abs() < 1e-3 && (angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "a quarter turn about the yawed axis");
    }
}

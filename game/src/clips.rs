//! Mesh scene animation clips (`data/animations.json`, docs/re/effects.md "Break-apart animation clips"): keyframed offsets of a
//! node's position and yaw/pitch/roll from its rest pose. Ships play theirs once on death, base windmills loop theirs.
use bevy::math::Affine3A;
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

/// One keyframe: time, value, curve kind (0 linear, 1 Hermite with the stored tangents, 2 Kochanek-Bartels), tension, continuity,
/// bias, in tangent, out tangent.
type Key = [f32; 8];

#[derive(Clone, Debug, Default)]
pub struct Clip {
    pub duration: f32,
    /// The elements the clip poses: those it animates, every element above them and every element below them.
    motions: Vec<Motion>,
    /// Index into `motions` by element name (the last element of a name: the remake draws one mesh per name).
    by_name: HashMap<String, usize>,
}

/// Six channels (x, y, z in game axes, then yaw, pitch, roll in radians; empty for an element the clip does not animate) and the
/// element's rest values: its parent (an index into the clip's motions), position and pivot (Bevy axes; a layer's mesh is modelled
/// about its pivot) and yaw, pitch, roll.
#[derive(Clone, Debug, Default)]
struct Motion {
    channels: [Vec<Key>; 6],
    parent: Option<usize>,
    pos: Vec3,
    pivot: Vec3,
    rot: [f32; 3],
    /// The scene's root element (exported parent -1), which `Clip::carry` falls back to.
    root: bool,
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
                let motions: Vec<_> = c["motions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| {
                        let ch = m["channels"].as_array()?;
                        let keys = |i: usize| ch.get(i)?.as_array().map(|k| k.iter().map(|k| std::array::from_fn(|j| num(&k[j]))).collect::<Vec<Key>>());
                        let three = |v: &Value| -> [f32; 3] { std::array::from_fn(|i| num(&v[i])) };
                        let at = |v: &Value| {
                            let [x, y, z] = three(v);
                            crate::data::conv(x, y, z)
                        };
                        let motion = Motion {
                            channels: [keys(0)?, keys(1)?, keys(2)?, keys(3)?, keys(4)?, keys(5)?],
                            parent: None,
                            pos: at(&m["pos"]),
                            pivot: at(&m["pivot"]),
                            rot: three(&m["rot"]),
                            root: m["parent"].as_i64() == Some(-1),
                        };
                        Some((m["target"].as_str()?.to_string(), m["node"].as_i64(), m["parent"].as_i64(), motion))
                    })
                    .collect();
                let index: HashMap<i64, usize> = motions.iter().enumerate().filter_map(|(i, (_, node, ..))| Some((node.as_ref().copied()?, i))).collect();
                let names: Vec<String> = motions.iter().map(|(name, ..)| name.clone()).collect();
                let motions = motions.into_iter().map(|(_, _, parent, m)| Motion { parent: parent.and_then(|p| index.get(&p).copied()), ..m }).collect();
                (c["name"].as_str().unwrap_or("").to_string(), Clip::named(num(&c["duration"]), motions, names))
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
    /// A clip of `motions` named `names` (one each). A name used twice (PROVISIONAL: drawn once) keeps an element that moves over
    /// one the clip only lists, else the last.
    fn named(duration: f32, motions: Vec<Motion>, names: Vec<String>) -> Clip {
        let mut clip = Clip { duration, motions, by_name: default() };
        for (i, name) in names.into_iter().enumerate() {
            if clip.by_name.get(&name).is_none_or(|&j| clip.moves(i) || !clip.moves(j)) {
                clip.by_name.insert(name, i);
            }
        }
        clip
    }
    /// A hand-made clip for tests: `target` slides `x` units along starboard over `duration` seconds.
    #[cfg(test)]
    pub fn slide(target: &str, duration: f32, x: f32) -> Clip {
        let line = |v: f32| vec![[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [duration, v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
        let channels = [line(x), line(0.0), line(0.0), line(0.0), line(0.0), line(0.0)];
        Clip { duration, motions: vec![Motion { channels, ..default() }], by_name: HashMap::from([(target.to_string(), 0)]) }
    }
    /// Element `i` in its parent's frame at clip time `t` (None: at rest), Bevy axes: the clip's offsets added to the rest position
    /// and to the rest yaw, pitch, roll, the rotation rebuilt from those angles (yaw about up, then pitch about starboard, then roll
    /// about forward), and the element placed at that position minus its pivot turned by that rotation.
    fn local(&self, i: usize, t: Option<f32>) -> Transform {
        let m = &self.motions[i];
        let v: [f32; 6] = std::array::from_fn(|k| t.map_or(0.0, |t| sample(&m.channels[k], t)));
        let [yaw, pitch, roll] = [m.rot[0] + v[3], m.rot[1] + v[4], m.rot[2] + v[5]];
        let rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(-roll);
        Transform { translation: m.pos + crate::data::conv(v[0], v[1], v[2]) - rotation * m.pivot, rotation, scale: Vec3::ONE }
    }
    /// Element `i` in the scene's frame: its parents' poses times its own (the scene build's rule, docs/re/effects.md).
    fn world(&self, i: usize, t: Option<f32>) -> Affine3A {
        let mut at = self.local(i, t).compute_affine();
        let mut up = self.motions[i].parent;
        for _ in 0..32 {
            let Some(p) = up else { break };
            at = self.local(p, t).compute_affine() * at;
            up = self.motions[p].parent;
        }
        at
    }
    /// The pose of element `name` at clip time `t`: `rest` (the node as the model places it, its rest pose) moved as the clip moves
    /// the element along its parent chain, its parents' motion included. None if the clip does not pose it.
    pub fn pose(&self, name: &str, t: f32, rest: Transform) -> Option<Transform> {
        let &i = self.by_name.get(name)?;
        let delta = Transform::from_matrix(Mat4::from(self.world(i, None).inverse() * self.world(i, Some(t))));
        Some(rest * delta)
    }
    /// Something hung on element `name` (on the scene's root when None or not in the clip) at `rest` in the model frame, at clip
    /// time `t`: moved as the clip moves that element. Ships only: their model frame is the scene root's own (`mdb_to_glb
    /// --with-root`), the frame the clip's elements are placed in. The guns and flags of a breaking-up ship ride on their section or the root
    /// this way, as the nodes they hang under in the original. None when the clip has no such element.
    pub fn carry(&self, name: Option<&str>, t: f32, rest: Transform) -> Option<Transform> {
        let i = name.and_then(|n| self.by_name.get(n).copied()).or_else(|| self.motions.iter().position(|m| m.root))?;
        Some(Transform::from_matrix(Mat4::from(self.world(i, Some(t)) * self.world(i, None).inverse())) * rest)
    }
    /// Whether the clip poses `name`: it animates it, or something above it. An element the clip lists only because something
    /// below it moves is left alone, so another clip of the scene (a base's cranes and its ENVIRONMENT) may move it.
    pub fn animates(&self, name: &str) -> bool {
        self.by_name.get(name).is_some_and(|&i| self.moves(i))
    }
    /// Whether element `i` or one of its parents has keys.
    fn moves(&self, i: usize) -> bool {
        let mut at = Some(i);
        for _ in 0..32 {
            let Some(j) = at else { break };
            if self.motions[j].channels.iter().any(|c| !c.is_empty()) {
                return true;
            }
            at = self.motions[j].parent;
        }
        false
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

    fn clip(motions: Vec<(&str, Motion)>) -> Clip {
        let names = motions.iter().map(|(n, _)| n.to_string()).collect();
        Clip::named(2.0, motions.into_iter().map(|(_, m)| m).collect(), names)
    }

    #[test]
    fn a_clip_poses_only_what_moves_and_carries_on_its_root() {
        // arm (root) - wheel (keys) - hub; arm is listed only as the wheel's parent: another clip of the scene may move it.
        let keys = || [line(2.0, 0.0), vec![], vec![], line(2.0, 1.0), vec![], vec![]];
        let c = clip(vec![
            ("wheel", Motion { channels: keys(), parent: Some(1), ..default() }),
            ("arm", Motion { root: false, ..default() }),
            ("hub", Motion { parent: Some(0), ..default() }),
            ("base", Motion { root: true, ..default() }),
            ("wheel", Motion { parent: Some(3), ..default() }),
        ]);
        assert!(c.animates("wheel") && c.animates("hub") && !c.animates("arm") && !c.animates("base"));
        assert_eq!(c.by_name["wheel"], 0, "the moving element of a repeated name");
        assert_eq!(c.carry(None, 1.0, Transform::IDENTITY), Some(Transform::IDENTITY), "the root, not the first parentless element");
    }

    fn line(end: f32, v: f32) -> Vec<Key> {
        vec![[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [end, v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]]
    }

    /// The node as the model places it: the element's rest pose along its parent chain.
    fn rest(c: &Clip, name: &str) -> Transform {
        Transform::from_matrix(Mat4::from(c.world(c.by_name[name], None)))
    }

    #[test]
    fn linear_offsets_move_and_turn_from_the_rest_pose() {
        let channels = [line(2.0, 4.0), line(2.0, 2.0), line(2.0, 0.0), line(2.0, 1.0), vec![], line(2.0, 0.0)];
        let c = clip(vec![("n", Motion { channels, ..default() })]);
        let rest = Transform::from_xyz(10.0, 0.0, 0.0);
        let p = c.pose("n", 1.0, rest).unwrap();
        // game +y (forward) is Bevy -z; yaw turns about up
        assert!((p.translation - Vec3::new(12.0, 0.0, -1.0)).length() < 1e-5, "{:?}", p.translation);
        assert!((p.rotation.angle_between(Quat::from_rotation_y(0.5))) < 1e-5);
        assert!(c.pose("other", 1.0, rest).is_none());
        assert!((c.pose("n", 9.0, rest).unwrap().translation - Vec3::new(14.0, 0.0, -2.0)).length() < 1e-5, "held after the last key");
    }

    #[test]
    fn a_layer_turns_about_its_pivot_at_its_rest_angles_plus_the_clip() {
        // Norville's windmill (BaseSafetytown): blades modelled about a hub 13.19 up (pivot), rest yaw -0.569, the clip one full
        // pitch turn over 16.67 s. The hub stays put and the blade axis is the rest-yawed starboard axis.
        let (pos, pivot) = (crate::data::conv(-76.7, 26.8, 25.0), crate::data::conv(0.0, 0.0, 13.19));
        let turn = line(16.67, -std::f32::consts::TAU);
        let channels = [vec![], vec![], vec![], vec![], turn, vec![]];
        let c = clip(vec![("w", Motion { channels, pos, pivot, rot: [-0.569, 0.0, 0.0], ..default() })]);
        let rest = rest(&c, "w");
        assert!((rest.transform_point(pivot) - pos).length() < 1e-4, "at rest the pivot sits on the position");
        for t in [0.0, 2.0, 5.0, 8.335, 12.0] {
            let p = c.pose("w", t, rest).unwrap();
            assert!((p.transform_point(pivot) - pos).length() < 1e-3, "hub moved at t {t}");
            let axis = p.rotation * Vec3::X;
            let want = crate::data::conv(ops::cos(-0.569f32), ops::sin(-0.569f32), 0.0);
            assert!((axis - want).length() < 1e-4, "spin axis {axis:?} at t {t}");
        }
        let half = c.pose("w", 8.335, rest).unwrap();
        assert!((half.transform_point(pivot + Vec3::Y) - (pos - Vec3::Y)).length() < 1e-3, "half a turn puts the top blade at the bottom");
    }

    #[test]
    fn a_child_follows_its_parents_shift_and_turn_about_the_parents_pivot() {
        // #964's case: a layer with pivot (2, 0, 0) and rest yaw 90 degrees sits at its position minus the turned pivot; a child
        // under it (no clip of its own) follows when the clip turns and shifts the parent.
        let q = std::f32::consts::FRAC_PI_2;
        let parent = Motion {
            channels: [line(1.0, 0.0), line(1.0, 3.0), vec![], line(1.0, q), vec![], vec![]],
            pos: Vec3::new(5.0, 0.0, 0.0),
            pivot: Vec3::X * 2.0,
            rot: [q, 0.0, 0.0],
            ..default()
        };
        let child = Motion { pos: crate::data::conv(1.0, 0.0, 0.0), parent: Some(0), ..default() };
        let c = clip(vec![("layer", parent), ("child", child)]);
        let layer = rest(&c, "layer");
        // yaw 90 degrees turns starboard (Bevy +x) to forward (Bevy -z): the pivot (2, 0, 0) lands at (0, 0, -2)
        assert!((layer.translation - Vec3::new(5.0, 0.0, 2.0)).length() < 1e-5, "{:?}", layer.translation);
        assert!((layer.transform_point(Vec3::X * 2.0) - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-5, "the pivot sits on the position");
        let child_rest = rest(&c, "child");
        assert!((child_rest.translation - layer.transform_point(Vec3::X)).length() < 1e-5, "the child hangs in the layer's frame");
        // At t 1 the layer has moved 3 forward and turned another 90 degrees about its pivot; the child keeps its place on the layer.
        let (lp, cp) = (c.pose("layer", 1.0, layer).unwrap(), c.pose("child", 1.0, child_rest).unwrap());
        let hub = Vec3::new(5.0, 0.0, -3.0);
        assert!((lp.transform_point(Vec3::X * 2.0) - hub).length() < 1e-4, "turned about the pivot: {:?}", lp.transform_point(Vec3::X * 2.0));
        assert!((cp.translation - lp.transform_point(Vec3::X)).length() < 1e-4, "child {:?} left its parent", cp.translation);
        assert!((cp.rotation * Vec3::X - lp.rotation * Vec3::X).length() < 1e-4 && (cp.rotation * Vec3::Y - lp.rotation * Vec3::Y).length() < 1e-4);
        // A rest pose placed elsewhere (a model frame offset by the scene root) moves the same way.
        let shifted = Transform::from_xyz(0.0, -1.0, 4.0) * child_rest;
        let moved = c.pose("child", 1.0, shifted).unwrap();
        assert!((moved.translation - (cp.translation + Vec3::new(0.0, -1.0, 4.0))).length() < 1e-4);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn norvilles_windmill_turns_about_its_hub_once_per_16_7_seconds() {
        let clips = load(crate::assets_dir());
        let c = find(&clips, "BaseSafetytown", "ENVIRONMENT").expect("Norville's windmill clip");
        assert!((c.duration - 16.667).abs() < 1e-3);
        let m = &c.motions[c.by_name["WindMill_Layer2"]];
        assert!((m.pivot - crate::data::conv(0.0, -0.038, 13.192)).length() < 1e-3, "pivot {:?}; re-import for the pivot", m.pivot);
        assert!((m.rot[0] + 0.569).abs() < 1e-3);
        let rest = rest(c, "WindMill_Layer2");
        let hub = rest.transform_point(m.pivot);
        let quarter = c.pose("WindMill_Layer2", c.duration / 4.0, rest).unwrap();
        assert!((quarter.transform_point(m.pivot) - hub).length() < 1e-3, "hub fixed");
        let axis = crate::data::conv(ops::cos(-0.569f32), ops::sin(-0.569f32), 0.0);
        let (spin, angle) = (quarter.rotation * rest.rotation.inverse()).to_axis_angle();
        let angle = angle.min(std::f32::consts::TAU - angle);
        assert!((spin.dot(axis).abs() - 1.0).abs() < 1e-3 && (angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "a quarter turn about the yawed axis");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn a_sinking_frigates_layers_and_guns_go_down_with_its_root() {
        // The Navy Frigate's break-apart clip sinks its root node 20.8 units and tilts it: every layer and what hangs on the root
        // go with it, a layer with channels of its own on top of that.
        let clips = load(crate::assets_dir());
        let c = find(&clips, "NavyFrigateShip", "ANIMATION00").expect("the Frigate's clip");
        let root = c.motions.iter().position(|m| m.root).expect("the root is in the clip");
        let end = c.duration;
        let sunk = c.carry(None, end, Transform::IDENTITY).unwrap();
        assert!((sunk.translation.y + 20.845).abs() < 0.05, "the root sinks: {:?}", sunk.translation);
        assert_eq!(c.carry(Some("not a node"), end, Transform::IDENTITY).unwrap(), sunk, "unknown carrier: the root");
        let still = c.motions.iter().position(|m| m.parent == Some(root) && m.channels.iter().all(Vec::is_empty)).expect("a node with no channels under the root");
        let rest = Transform::from_matrix(Mat4::from(c.world(still, None)));
        let name = c.by_name.iter().find(|&(_, &i)| i == still).map(|(n, _)| n.clone()).unwrap();
        let moved = c.pose(&name, end, rest).unwrap();
        assert!((moved.translation - (sunk * rest).translation).length() < 1e-3, "{name} rides on the root");
    }
}

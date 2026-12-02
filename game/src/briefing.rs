//! Mission one's in-engine opening; retail paths/voices and provisional camera interpolation. `classic/mission_ui.rs` draws it.
use crate::EngineOrder;
use crate::{
    Scenario,
    campaign::{Mission, MissionShip},
    game_to_bevy,
};
use bevy::prelude::*;
use serde_json::Value;

pub struct Opening {
    pub elapsed: f32,
    speech: Option<usize>,
}
impl Default for Opening {
    fn default() -> Self {
        Self { elapsed: 0.0, speech: None }
    }
}
/// The briefing's widgets, spawned by a view while `Mission::opening` runs and despawned here when it ends.
#[derive(Component)]
pub struct BriefingUi;
/// Text: the current speech line.
#[derive(Component)]
pub struct Subtitle;
/// Shown while a line plays.
#[derive(Component)]
pub struct Portrait;
#[derive(Component)]
pub struct Voice;

/// What the scripted opening (mission 1's NIS) reads from the mission data: four speech cues with a name, text and duration, the
/// camera paths and landmark it flies, and the ships it frames. `None` when all are there; else what is missing. A mod that replaces
/// `mission01` without them starts without the opening (`campaign::load_id` logs why) instead of panicking in `update`.
pub fn opening_problem(data: &Value) -> Option<String> {
    let cues = data["opening_speech"].as_array().filter(|c| c.len() == 4).ok_or("`opening_speech` must list 4 speech cues");
    let cues = match cues {
        Ok(c) => c,
        Err(e) => return Some(e.into()),
    };
    if cues.iter().any(|c| c["name"].as_str().is_none() || c["text"].as_str().is_none() || c["duration"].as_f64().is_none()) {
        return Some("every `opening_speech` cue needs a `name`, `text` and `duration`".into());
    }
    for path in ["Opening NIS", "Opneing NIS 2c", "Opening NIS 2d"] {
        if !data["paths"][path].as_array().is_some_and(|p| !p.is_empty() && p.iter().all(Value::is_array)) {
            return Some(format!("`paths` has no camera path \"{path}\""));
        }
    }
    if !data["landmarks"]["Montressor Archipelago"].is_array() {
        return Some("`landmarks` has no \"Montressor Archipelago\"".into());
    }
    let ships = data["ships"].as_array();
    for id in [222, 227, 228, 229, 231] {
        if !ships.is_some_and(|s| s.iter().any(|s| s["id"].as_i64() == Some(id))) {
            return Some(format!("`ships` has no ship {id}, which the opening frames"));
        }
    }
    None
}

pub fn active(mission: Option<&Mission>) -> bool {
    mission.is_some_and(|m| m.opening.is_some())
}

// Opening NIS 2 queues the speech at world timer >10. Audio uses real time, independent of --speed.
fn cue_at(elapsed: f32, cues: &[Value]) -> Option<(usize, f32)> {
    let mut start = 10.0;
    for (i, cue) in cues.iter().enumerate() {
        let end = start + cue["duration"].as_f64().expect("speech duration") as f32;
        if elapsed >= start && elapsed < end {
            return Some((i, elapsed - start));
        }
        start = end;
    }
    None
}

/// Start time of the first cue (or the end of the last) after `elapsed`: where Space (Skip Speech Event) jumps to.
fn next_cue_start(elapsed: f32, cues: &[Value]) -> f32 {
    let mut t = 10.0;
    for cue in cues {
        if t > elapsed {
            break;
        }
        t += cue["duration"].as_f64().expect("speech duration") as f32;
    }
    t
}

/// PROVISIONAL: piecewise-linear path sampled by distance; native spline and acceleration remain unverified.
fn path_position(points: &[Value], mut distance: f32) -> Vec3 {
    assert!(!points.is_empty());
    for pair in points.windows(2) {
        let (a, b) = (game_to_bevy(&pair[0]), game_to_bevy(&pair[1]));
        let len = a.distance(b);
        if len > 0.0 && distance <= len {
            return a.lerp(b, (distance / len).clamp(0.0, 1.0));
        }
        distance -= len;
    }
    game_to_bevy(points.last().unwrap())
}

pub(crate) fn halt_arrival(mission: Option<Res<Mission>>, mut ships: Query<&mut crate::Ship, With<crate::PlayerShip>>) {
    if active(mission.as_deref()) {
        for mut sh in &mut ships {
            if sh.waypoints.is_empty() {
                sh.order = EngineOrder::Stop;
            }
        }
    }
}

/// Scripts (`--script`) that skip the mission 1 opening instead of playing it.
fn scripted_skip(cfg: &crate::Config) -> bool {
    cfg.script.is_some_and(|s| {
        use crate::smoke::Script as S;
        matches!(s, S::BriefingSkip | S::Mission | S::Asteroid | S::Dock | S::DockClick | S::DockMenu) || s.is_lifeboat()
    })
}

/// Game seconds an unattended autoplay run plays of the opening before skipping it (about what 60 rendered frames were).
const AUTOPLAY_SKIP_AT: f32 = 11.0;

/// Autoplay skips the opening on a fixed tick, not on a rendered frame: how many ticks 60 frames hold depends on the machine's
/// frame times, which made two runs of one mission diverge from the first rule on.
pub fn autoplay_skip(
    mut commands: Commands,
    mut mission: Option<ResMut<Mission>>,
    time: Res<Time>,
    cfg: Res<crate::Config>,
    mut elapsed: Local<f32>,
    ui: Query<Entity, With<BriefingUi>>,
    voices: Query<Entity, With<Voice>>,
    mut ships: Query<(&mut Transform, &MissionShip, &mut crate::Ship, Has<crate::PlayerShip>), Without<Camera3d>>,
) {
    if !crate::smoke::autoplay() || !scripted_skip(&cfg) {
        return;
    }
    let Some(ref mut mission) = mission else { return };
    let mission = &mut **mission;
    if mission.opening.is_none() {
        return;
    }
    *elapsed += time.delta_secs();
    if *elapsed >= AUTOPLAY_SKIP_AT {
        mission.opening = None;
        finish(&mut commands, mission, true, &ui, &voices, &mut ships);
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    commands: &mut Commands,
    mission: &mut Mission,
    skip: bool,
    ui: &Query<Entity, With<BriefingUi>>,
    voices: &Query<Entity, With<Voice>>,
    ships: &mut Query<(&mut Transform, &MissionShip, &mut crate::Ship, Has<crate::PlayerShip>), Without<Camera3d>>,
) {
    for e in ui.iter().chain(voices.iter()) {
        commands.entity(e).despawn();
    }
    // Skipping must leave the player where the arrival path ends.
    for (mut tf, _, mut sh, primary) in ships {
        if let (true, Some(&end)) = (primary, sh.waypoints.last()) {
            tf.translation = end;
            sh.waypoints.clear();
            sh.speed = 0.0;
            sh.order = EngineOrder::Stop;
        }
    }
    // Rules 'END Opening NIS' (music, command-ship focus at 60 / 10 degrees, throttle) run in rules.rs once these are marked played.
    let names: Vec<String> = mission.data["opening_speech"].as_array().expect("opening speech export").iter().map(|c| c["name"].as_str().unwrap().to_string()).collect();
    mission.script.played.extend(names);
    info!("Mission 1 briefing complete{}", if skip { " (skipped)" } else { "" });
}

pub fn update(
    mut commands: Commands,
    mut mission: Option<ResMut<Mission>>,
    (time, loading): (Res<Time<Real>>, Option<Res<crate::loading::Loading>>),
    keys: Res<ButtonInput<KeyCode>>,
    assets: Res<AssetServer>,
    cfg: Res<crate::Config>,
    mut camera: Single<&mut Transform, (With<Camera3d>, With<crate::MainCamera>)>,
    mut ships: Query<(&mut Transform, &MissionShip, &mut crate::Ship, Has<crate::PlayerShip>), Without<Camera3d>>,
    ui: Query<Entity, With<BriefingUi>>,
    voices: Query<Entity, With<Voice>>,
    binds: Res<crate::bindings::Bindings>,
    mut subtitles: Query<&mut Text, With<Subtitle>>,
    mut portraits: Query<&mut Visibility, With<Portrait>>,
) {
    let Some(ref mut mission) = mission else { return };
    let mission = &mut **mission;
    let Some(mut opening) = mission.opening.take() else { return };
    // the opening holds its first frame while the battle loads
    opening.elapsed += if loading.is_some() { 0.0 } else { time.delta_secs() };
    let cues = mission.data["opening_speech"].as_array().expect("opening speech export");
    let end = 10.0 + cues.iter().map(|c| c["duration"].as_f64().unwrap() as f32).sum::<f32>();
    if binds.just_pressed(&keys, crate::bindings::Act::SkipSpeech) {
        opening.elapsed = next_cue_start(opening.elapsed, cues);
    }
    let skip = scripted_skip(&cfg) && !crate::smoke::autoplay() && cfg.frame == 60;
    if skip || opening.elapsed >= end {
        finish(&mut commands, mission, skip, &ui, &voices, &mut ships);
        return;
    }
    let cue = cue_at(opening.elapsed, cues);
    let index = cue.map(|c| c.0);
    if opening.speech != index {
        for e in &voices {
            commands.entity(e).despawn();
        }
        if let Some(i) = opening.speech {
            mission.script.played.insert(cues[i]["name"].as_str().unwrap().to_string());
        }
        if let Some(i) = index {
            commands.spawn((
                Scenario,
                Voice,
                AudioPlayer::new(assets.load(crate::audio::sound(cues[i]["name"].as_str().unwrap()))),
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(crate::menu::volume(crate::menu::Setting::Dialogue))),
            ));
            info!("Briefing speech {}", cues[i]["name"]);
        }
        opening.speech = index;
    }
    let line = cue.map_or("", |(i, _)| cues[i]["text"].as_str().unwrap());
    for mut text in &mut subtitles {
        if text.0 != line {
            text.0 = line.into();
        }
    }
    for mut vis in &mut portraits {
        vis.set_if_neq(if cue.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    }
    let ship_pos = |id| ships.iter().find(|(_, s, ..)| s.id == id).expect("briefing ship").0.translation + Vec3::Y * 4.0;
    let (path, distance, focus) = match cue {
        None => ("Opening NIS", opening.elapsed * 115.0, game_to_bevy(&mission.data["landmarks"]["Montressor Archipelago"])),
        Some((0 | 1, _)) => ("Opening NIS", 10.0 * 115.0 + (opening.elapsed - 10.0) * 65.0, ship_pos(222)),
        // The rule says 'Opneing NIS 2c', the actual path is 'Opneing NIS 2c' (retail typo preserved).
        Some((2, local)) => ("Opneing NIS 2c", local * 125.0, (ship_pos(227) + ship_pos(228) + ship_pos(229)) / 3.0),
        Some((3, local)) => ("Opening NIS 2d", local * 70.0, if local < 3.0 { ship_pos(222) } else { ship_pos(231) }),
        _ => unreachable!(),
    };
    let points = mission.data["paths"][path].as_array().expect("briefing camera path");
    let desired = path_position(points, distance);
    // PROVISIONAL: soften focus/path switches; native transition controller is not decoded.
    camera.translation = if opening.elapsed <= time.delta_secs() { desired } else { camera.translation.lerp(desired, (time.delta_secs() * 3.0).min(1.0)) };
    if camera.translation.distance_squared(focus) > 0.01 {
        camera.look_at(focus, Vec3::Y);
    }
    mission.opening = Some(opening);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn complete() -> Value {
        let path = json!([[0, 0, 0], [1, 1, 1]]);
        let ships: Vec<Value> = [222, 227, 228, 229, 231].iter().map(|id| json!({"id": id})).collect();
        json!({
            "opening_speech": (0..4).map(|i| json!({"name": format!("M{i}"), "text": "t", "duration": 1.0})).collect::<Vec<_>>(),
            "paths": {"Opening NIS": path, "Opneing NIS 2c": path, "Opening NIS 2d": path},
            "landmarks": {"Montressor Archipelago": [0, 0, 0]},
            "ships": ships,
        })
    }

    #[test]
    fn a_mission_without_the_openings_data_is_named_not_a_panic() {
        assert_eq!(opening_problem(&complete()), None);
        let mut cases = vec![];
        for (what, edit) in [
            ("opening_speech", (|d: &mut Value| d["opening_speech"] = json!([])) as fn(&mut Value)),
            ("name", |d| d["opening_speech"][1] = json!({"text": "t", "duration": 1})),
            ("camera path", |d| d["paths"] = json!({})),
            ("landmark", |d| d["landmarks"] = json!({})),
            ("ship 229", |d| d["ships"] = json!([{"id": 222}])),
            ("no ships list", |d| d["ships"] = Value::Null),
        ] {
            let mut d = complete();
            edit(&mut d);
            cases.push((what, opening_problem(&d)));
        }
        for (what, problem) in cases {
            assert!(problem.is_some(), "{what}");
        }
        assert!(opening_problem(&Value::Null).is_some());
    }
    #[test]
    #[ignore = "needs imported assets"]
    fn cue_boundaries_and_path_endpoints() {
        let cues = vec![serde_json::json!({"duration":2}), serde_json::json!({"duration":3})];
        assert_eq!(cue_at(9.9, &cues), None);
        assert_eq!(cue_at(10.0, &cues), Some((0, 0.0)));
        assert_eq!(cue_at(12.0, &cues), Some((1, 0.0)));
        assert_eq!(cue_at(15.0, &cues), None);
        assert_eq!((next_cue_start(0.0, &cues), next_cue_start(10.5, &cues), next_cue_start(12.5, &cues), next_cue_start(15.0, &cues)), (10.0, 12.0, 15.0, 15.0));
        let path = vec![serde_json::json!([0, 0, 0]), serde_json::json!([0, 0, 0]), serde_json::json!([10, 0, 0])];
        assert_eq!(path_position(&path, 0.0), Vec3::ZERO);
        assert_eq!(path_position(&path, 5.0), Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(path_position(&path, 100.0), Vec3::new(10.0, 0.0, 0.0));
        let m = crate::campaign::load();
        for name in ["Opening NIS", "Opneing NIS 2c", "Opening NIS 2d"] {
            assert!(path_position(m.data["paths"][name].as_array().unwrap(), 0.0).is_finite());
        }
        assert_eq!(m.data["opening_speech"].as_array().unwrap().len(), 4);
    }
}

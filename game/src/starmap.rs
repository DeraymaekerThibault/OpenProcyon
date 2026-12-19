//! Star map: clicking the radar disk (or `M`) opens the retail world map, a full-screen overlay.
//!
//! From the original: the map is the mission's `Backdrop Texture Name` (`maps/<id>/backdrop.png`) stretched over the playable square
//! (world size minus the border buffer, `world_half` in the map JSON). It opens over `Animation Speed MapBackdrop` (1 s):
//! blue background and world lines fade in over 0..1, ten "alien text" strips drawn from `MapBackdrop_RandomText0` scroll
//! across it (10..100 px/s, fading in at 0.8..1) and wrap at the right edge. Icons are drawn per world object at its world
//! position, turned by its orientation: the player's ship and the objective point animate (0.1 s/frame), enemies, allies and
//! whales are static sprites. Map text points show their translated name when visible (rules `Set Map Text Visibility`); the
//! current objective point obeys `Set Current Objective Point Visible On Starmap`. Open/close play `HUD_Map_Open/Close`, a
//! `HUD_Map_BackgroundLoop` runs while open and `HUD_Map_MouseOver` plays when the cursor enters the radar.
//! This module owns opening/closing, the sounds and what the map shows (`StarmapContents`); the HUD layout's `screens.map` draws it (`layout/map.rs`; the retail map is in `content/data/hud/retail.json`).
//! A line that starts at the floating talking head at the top left (speech `head` 0) closes the map (#913).
//! PROVISIONAL: the window layout (centred square, flipped quadrants of the world-line corner texture), close controls
//! (click, Esc, M), label colour and icon orientation sign are unknown; the original's pause-when-open gate is a tutorial rule
//! (`Pause when starmap opens`) the remake does not model, so the battle keeps running behind the map.
use bevy::audio::{AudioPlayer, PlaybackSettings};
use bevy::prelude::*;

use crate::audio::Sfx;
use crate::combat::Health;
use crate::panels::RadarButton;
use crate::panels::UiClick;
use crate::{PlayerShip, Ship};

/// The open star map; despawning it closes the map. Views build their art under it.
#[derive(Component)]
pub struct Starmap {
    /// Real time it opened, for the open animation.
    pub opened: f32,
    /// Half the playable square's side in world units (map JSON `world_half`).
    pub half: f32,
    /// The map's id, for its backdrop texture (`maps/<id>/backdrop.png`), when it has one.
    pub backdrop: Option<String>,
}

/// `Animation Speed MapBackdrop`: how long the map takes to open, seconds (docs/re/starmap.md).
pub const OPEN_SECS: f32 = 1.0;

impl Starmap {
    /// How far the open animation has run at real time `now`: 0 when it opens, 1 once it is open.
    pub fn opening(&self, now: f32) -> f32 {
        ((now - self.opened) / OPEN_SECS).clamp(0.0, 1.0)
    }
}

/// The alpha of a part that fades in over `[from, to]` of the open animation (hud.json `Map Display`: the background and the world
/// lines over 0..1, the alien text over 0.8..1).
pub fn reveal(opening: f32, from: f32, to: f32) -> f32 {
    if to <= from {
        return if opening >= to { 1.0 } else { 0.0 };
    }
    ((opening - from) / (to - from)).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MapIconKind {
    PlayerShip,
    AlliedShip,
    EnemyShip,
    Whale,
    Objective,
}
pub struct MapIcon {
    pub kind: MapIconKind,
    pub position: Vec3,
    pub yaw: f32,
}
pub struct MapLabel {
    pub text: String,
    pub position: Vec3,
}
/// What the open map shows this frame: only what the player may see (sensors, mission visibility rules).
#[derive(Resource, Default)]
pub struct StarmapContents {
    pub icons: Vec<MapIcon>,
    pub labels: Vec<MapLabel>,
    /// The "Objectives:" panel's text (skirmish: the human team's objective task; campaign: the active tasks, one per line).
    pub objective: Option<String>,
}

/// Opening, closing and `describe`; views draw after it.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct StarmapSet;

pub fn plugin(app: &mut App) {
    app.init_resource::<StarmapContents>().add_systems(Update, (toggle, describe).chain().in_set(StarmapSet).in_set(crate::battle::BattleActive));
}

/// Run after `panels::hud_input`: while the map is open every click belongs to it.
pub fn block_world(open: Query<(), With<Starmap>>, mut ui: ResMut<UiClick>) {
    ui.0 |= !open.is_empty();
}

/// Whether a line starts at the floating talking head at the top left this frame (`line`: its text, kept in `last`); one that
/// starts closes the map.
fn top_line_starts(line: Option<String>, last: &mut Option<String>) -> bool {
    let starts = line.is_some() && line != *last;
    *last = line;
    starts
}

#[allow(deprecated)] // Interaction, see pointer.rs
fn toggle(
    mut commands: Commands,
    assets: Res<AssetServer>,
    cfg: Res<crate::Config>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    binds: Res<crate::bindings::Bindings>,
    mouse: Res<ButtonInput<MouseButton>>,
    time: Res<Time<Real>>,
    radar: Query<&Interaction, With<RadarButton>>,
    open: Query<Entity, With<Starmap>>,
    mut over: Local<bool>,
    mut sfx: MessageWriter<Sfx>,
    mut auto: Local<Option<bool>>,
    mut chat: ResMut<crate::panels::ChatLog>,
    (screen, mut top): (Option<Res<crate::rules::MissionScreen>>, Local<Option<String>>),
) {
    let hovered = radar.iter().any(crate::pointer::over);
    if hovered && !*over {
        sfx.write(Sfx::ui("HUD_Map_MouseOver"));
    }
    *over = hovered;
    // `--starmap` opens the map on the first frame (screenshots).
    let first = auto.is_none_or(|a| !a) && crate::cli::has("--starmap");
    *auto = Some(true);
    let click = mouse.just_pressed(MouseButton::Left);
    let new_top_line = top_line_starts(screen.and_then(|s| s.top.clone()), &mut top);
    if let Ok(root) = open.single() {
        if click || keys.just_pressed(KeyCode::Escape) || binds.just_pressed(&keys, crate::bindings::Act::StarMap) || new_top_line {
            keys.clear_just_pressed(KeyCode::Escape); // this Esc closed the map; it must not also open the in-game menu
            commands.entity(root).despawn();
            sfx.write(Sfx::ui("HUD_Map_Close"));
        }
        return;
    }
    if !(first || (click && hovered) || binds.just_pressed(&keys, crate::bindings::Act::StarMap)) {
        return;
    }
    let map: serde_json::Value = cfg.map.as_ref().and_then(|id| crate::data::map_json(id)).unwrap_or_default();
    let half = map["world_half"].as_f64().unwrap_or(1000.0) as f32;
    let backdrop = cfg.map.clone().filter(|_| map["backdrop"].is_string());
    let root = commands.spawn((Starmap { opened: time.elapsed_secs(), half, backdrop }, crate::Scenario)).id();
    commands.spawn((
        AudioPlayer::new(assets.load(crate::audio::sound("hud_map_backgroundloop"))),
        PlaybackSettings::LOOP.with_volume(bevy::audio::Volume::Linear(crate::menu::volume(crate::menu::Setting::Effects))),
        ChildOf(root),
    ));
    chat.open = false; // the map covers the screen; the Chat History does not stay open under it
    sfx.write(Sfx::ui("HUD_Map_Open"));
}

/// Fills `StarmapContents` while the map is open.
/// The map's place names the script has not hidden (its own `visible` flag decides where the script says nothing).
fn push_labels(labels: &mut Vec<MapLabel>, map_text: &serde_json::Value, shown: &std::collections::HashMap<String, bool>) {
    for text in map_text.as_array().into_iter().flatten() {
        let name = text["name"].as_str().unwrap_or_default();
        if shown.get(name).copied().unwrap_or(text["visible"].as_bool().unwrap_or(false)) {
            labels.push(MapLabel { text: text["text"].as_str().unwrap_or_default().into(), position: crate::game_to_bevy(&text["pos"]) });
        }
    }
}

fn describe(
    mut contents: ResMut<StarmapContents>,
    open: Query<(), With<Starmap>>,
    mission: Option<Res<crate::rules::BattleScript>>,
    ships: Query<(Entity, &Ship, &Health, &Transform, Option<&crate::campaign::MissionShip>, Has<PlayerShip>)>,
    animals: Query<(Entity, &Transform), (With<crate::environment::SpaceAnimal>, Without<Ship>)>,
    (sensors, table, lib): (Res<crate::environment::Sensors>, crate::alliance::Viewer, Res<crate::combat::Library>),
    fleets: Res<crate::ship::Fleets>,
) {
    contents.icons.clear();
    contents.labels.clear();
    contents.objective = None;
    if open.is_empty() {
        return;
    }
    let yaw = |t: &Transform| t.rotation.to_euler(EulerRot::YXZ).0;
    let mut icon = |kind, transform: &Transform| contents.icons.push(MapIcon { kind, position: transform.translation, yaw: yaw(transform) });
    for (entity, ship, health, transform, mission_ship, is_player) in &ships {
        if is_player {
            icon(MapIconKind::PlayerShip, transform);
        } else if !health.destroyed && mission_ship.is_none_or(|m| m.visible) && sensors.player_sees(entity, mission.as_deref()) {
            icon(if table.friendly(crate::alliance::Party::ship(ship, &lib)) { MapIconKind::AlliedShip } else { MapIconKind::EnemyShip }, transform);
        }
    }
    for (entity, transform) in &animals {
        if sensors.player_sees(entity, mission.as_deref()) {
            icon(MapIconKind::Whale, transform);
        }
    }
    let Some(mission) = mission else { return };
    let script = &mission.script;
    push_labels(&mut contents.labels, mission.map_text(), &script.map_text);
    // The same panel on every map (#939 step 7). A team objective of the human's team ('Setup Team Objective', Border Dispute) gives
    // the objective point and the "Objectives:" text. PROVISIONAL: otherwise the panel lists the active tasks and the rules' objective
    // point, as a mission shows them (the battle screen itself shows none); which of the two the original prefers is not read.
    if let Some(team) = script.team_of(&table.owner(fleets.local))
        && let Some((point, task)) = script.team_objective(team)
    {
        if let Some(p) = point {
            contents.icons.push(MapIcon { kind: MapIconKind::Objective, position: crate::game_to_bevy(&p), yaw: 0.0 });
        }
        contents.objective = task;
        return;
    }
    let tasks = script.tasks_text();
    contents.objective = (!tasks.is_empty()).then_some(tasks);
    if script.point_on_map
        && let Some(position) = mission.objective_point()
    {
        contents.icons.push(MapIcon { kind: MapIconKind::Objective, position, yaw: 0.0 });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_line_starting_at_the_top_left_head_closes_the_map_once() {
        let mut last = None;
        assert!(!super::top_line_starts(None, &mut last), "nobody speaks");
        assert!(super::top_line_starts(Some("Ahoy".into()), &mut last), "a line starts");
        assert!(!super::top_line_starts(Some("Ahoy".into()), &mut last), "the same line goes on: the player may reopen the map");
        assert!(super::top_line_starts(Some("Avast".into()), &mut last), "the next line");
        assert!(!super::top_line_starts(None, &mut last));
        assert!(super::top_line_starts(Some("Avast".into()), &mut last), "the same text spoken again");
    }

    #[test]
    fn parts_fade_in_over_their_share_of_the_one_second_open() {
        let map = super::Starmap { opened: 10.0, half: 1.0, backdrop: None };
        assert_eq!(map.opening(10.0), 0.0);
        assert_eq!(map.opening(10.5), 0.5);
        assert_eq!(map.opening(12.0), 1.0, "open after OPEN_SECS");
        assert_eq!(super::reveal(0.5, 0.0, 1.0), 0.5, "the background fades over the whole open");
        assert_eq!(super::reveal(0.5, 0.8, 1.0), 0.0, "the alien text waits");
        assert!((super::reveal(0.9, 0.8, 1.0) - 0.5).abs() < 1e-5);
        assert_eq!((super::reveal(0.3, 0.5, 0.5), super::reveal(0.5, 0.5, 0.5)), (0.0, 1.0), "an empty window is a step");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn exported_maps_carry_backdrop_and_world_size() {
        let m: serde_json::Value = crate::data::read_json(&crate::assets_dir().join("maps/mission01/map.json"));
        assert_eq!(m["world_half"], 1500.0);
        assert!(crate::assets_dir().join("maps/mission01/backdrop.png").exists());
    }
}

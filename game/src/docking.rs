//! Docking (docs/re/docking-and-orders.md): dock points, the original's dock routine (wait for a point, approach leg, final approach,
//! docked, then for AI ships move away / turn / return), repair while docked, dock-point marker effects and the rule hooks
//! (`Dock Ships`, `Set Group/Unit Dockable`, `Set Dock Time`, `Toggle Island Repair When Docked`, `Group/Unit Is Docked`).
//! Clicks and the right-click menu issue `DockMsg`s; rules.rs reads `Script::docked`, which this module keeps up to date.
//! The movement is the original's (docs/re/docking-and-orders.md): one approach point on the dock point's axis,
//! sailed under the collision avoider (no route planning), then a scripted glide onto the point; leaving glides away, turns in place
//! and sails one leg back. PROVISIONAL: dock-point yaw sign and the repair effect placement (one at the ship centre).
//! Tows (menu Tow start / stop): the tower steers for the towee and the link is registered inside 50 units of surface distance; the
//! rigid tow itself lives in rules.rs. The docking status icon lives on the primary ship's bottom-bar portrait in panels.rs.
//! PROVISIONAL: the tow approach point (the towee's centre, not its tow node).
use crate::EngineOrder;
use crate::Nearest;
use bevy::ecs::system::{ParamSet, SystemParam};
use bevy::math::ops;
use bevy::prelude::*;
use serde_json::Value;
use std::f32::consts::PI;

use crate::audio::Sfx;
use crate::campaign::MissionBase;
use crate::combat::{Health, Library, ray_hit, ray_sphere};
use crate::fx::FxLib;
use crate::rules::BattleScript;
use crate::{PlayerShip, Ship, assets_dir};

/// Docked once this close to the dock point (retail 10.0, also the approach-leg arrival tolerance here).
const ARRIVE: f32 = 10.0;
/// With every point taken, a waiting ship holds this far from the nearest one (retail 80.0).
const WAIT_DIST: f32 = 80.0;
/// Retail default dock duration; the actual one is the larger of this ('Set Dock Time' overrides it) and the repair time.
const MIN_DOCK_SECS: f32 = 5.0;
/// The glide (final leg, moving away, turning to return): full turn rate (rad/s) reached at this heading error, speeds while turning and
/// once lined up (capped by the ship's own top speed), all retail.
const GLIDE_TURN: f32 = 0.5;
const GLIDE_FULL_ERR: f32 = 20.0 * PI / 180.0;
const GLIDE_TURNING: f32 = 4.0;
const GLIDE_STRAIGHT: f32 = 8.0;
/// Leaving a ship dockee: distance ⅔·(both lengths) along the dock axis, done within 5 units or after 10 s (retail constant).
const AWAY_FRAC: f32 = 2.0 / 3.0;
const AWAY_DONE: f32 = 5.0;
const LEG_SECS: f32 = 10.0;
/// Turning back toward the start point ends within 0.1 rad (or after 10 s); the return trip's first leg is 100 units.
const TURN_DONE: f32 = 0.1;
const RETURN_LEG: f32 = 100.0;
/// A tow link is registered when the hulls are this close (surface distance, retail 50).
const TOW_RANGE: f32 = 50.0;

/// One dock point in the owner's local Bevy frame; `fwd` is the node's own forward axis (the original lines dockers up along it).
#[derive(Clone, Copy, Debug)]
pub struct DockPoint {
    pub pos: Vec3,
    pub fwd: Vec3,
}

/// Something ships can dock with: a ship or a base.
#[derive(Component)]
pub struct Dockable {
    pub points: Vec<DockPoint>,
    taken: Vec<Option<Entity>>,
    /// 'Can Be Docked With' / 'Set Group/Unit Dockable': on for tenders and every base/island, off for other ships.
    pub enabled: bool,
    /// 'Repair When Docked With' / 'Toggle Island Repair When Docked': same defaults as `enabled`.
    pub repairs: bool,
    markers: Vec<Entity>,
    /// Per point, the number in its label (`DockPoint3` -> 3, 0 if none): picks the base's `CRANESnn` clip.
    pub numbers: Vec<u32>,
    /// Per point, the layer of the damage section it sits on (bases and islands).
    pub layers: Vec<Option<String>>,
    /// docs/re/docking-and-orders.md: a base or island lost a section carrying a dock point; its docks stay closed for good,
    /// whatever 'Set Group/Unit Dockable' says.
    pub lost: bool,
}
impl Dockable {
    pub fn new(points: Vec<DockPoint>, enabled: bool) -> Self {
        let taken = vec![None; points.len()];
        Dockable { numbers: vec![0; points.len()], layers: vec![None; points.len()], points, taken, enabled, repairs: enabled, markers: vec![], lost: false }
    }
    /// Can be docked with now: switched on and its docks not lost.
    pub fn open(&self) -> bool {
        self.enabled && !self.lost
    }
    fn world(&self, tf: &Transform, i: usize) -> (Vec3, Vec3) {
        let p = &self.points[i];
        (tf.transform_point(p.pos), (tf.rotation * p.fwd).with_y(0.0).normalize_or(Vec3::NEG_Z))
    }
    /// The point nearest `from` (world), free or not.
    fn nearest(&self, tf: &Transform, from: Vec3) -> Option<usize> {
        (0..self.points.len()).nearest_to(from, |a| self.world(tf, *a).0)
    }
    /// The free point nearest `from`.
    pub fn nearest_free(&self, tf: &Transform, from: Vec3) -> Option<usize> {
        (0..self.points.len()).filter(|i| self.taken[*i].is_none()).nearest_to(from, |a| self.world(tf, *a).0)
    }
    fn release(&mut self, docker: Entity) {
        for t in &mut self.taken {
            if *t == Some(docker) {
                *t = None;
            }
        }
    }
}

/// (Repair Time, Repair Effect Time) per 'Repair Effect Name' (hud.hdt 'Repair Speed Info', docs/re/refit-resupply.md
/// §3.1): Small 4/7; Medium and IC_Small 10/15; Large and IC_Medium 20/25; IC_Large 30/35. Repair_Tender (and no name) set no
/// time; PROVISIONAL Medium so such ships still get repaired.
fn repair_secs(class: Option<&str>) -> (f32, f32) {
    match class {
        Some("Repair_Small") => (4.0, 7.0),
        Some("Repair_Large" | "Repair_IC_Medium") => (20.0, 25.0),
        Some("Repair_IC_Large") => (30.0, 35.0),
        _ => (10.0, 15.0),
    }
}

/// Dock entries by entity type: `data/docks.json` (bases, islands) plus each ship's own `ships/<id>/docks.json`.
pub type Docks = std::collections::HashMap<String, crate::data::scenery_docs::DocksDoc>;

/// Dock points by entity: `data/docks.json` (bases, islands) plus each ship's own `ships/<id>/docks.json`. A file that does not read,
/// or an entry that is not a dock entry, is reported by file and field and left out: that type takes no docking ships.
pub fn load_docks() -> Docks {
    let root = assets_dir();
    let rel = "data/docks.json";
    let mut docks = Docks::new();
    if let Some(mut file) = crate::data::load_or_base::<std::collections::BTreeMap<String, Value>>(&root.join(rel), None, "no base or island takes docking ships") {
        file.remove("$schema"); // an editor hint (`docs/modding.md` "JSON schemas"), not a type
        // A null entry (a mod's `"Type": null` merged in) is no entry, as before the table was typed.
        for (ty, entry) in file.into_iter().filter(|(_, e)| !e.is_null()) {
            match serde_json::from_value(entry) {
                Ok(d) => {
                    docks.insert(ty, d);
                }
                Err(e) => eprintln!("error: {rel}: {ty:?}: {e}; {ty:?} takes no docking ships"),
            }
        }
    }
    for id in crate::data::ship_ids(root) {
        if let Some(d) = ship_docks(&id) {
            docks.insert(id, d);
        }
    }
    docks
}
/// One ship's own `ships/<id>/docks.json`, if it has one that reads. One that does not is reported once per file for the run (every
/// ship of the class is spawned through here), and the ship takes no docking ships.
pub fn ship_docks(id: &str) -> Option<crate::data::scenery_docs::DocksDoc> {
    static REPORTED: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
    let path = assets_dir().join(format!("ships/{id}/docks.json"));
    if !path.is_file() {
        return None;
    }
    match crate::data::load(&path) {
        Ok(d) => Some(d),
        Err(e) => {
            if REPORTED.lock().is_ok_and(|mut r| r.insert(path.clone())) {
                eprintln!("error: {e}; the ship takes no docking ships");
            }
            None
        }
    }
}
/// The number of a dock point's `label` (`DockPoint3` -> 3): the digits after its leading non-digits, 0 when they are not a number.
/// It picks the base's `CRANESnn` clip for a ship docked there.
pub fn dock_number(label: &str) -> u32 {
    label.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(0)
}

/// `Dockable` for an entity type from `load_docks` (tools/export_docks.py), if it has dock points. Non-ship types (bases,
/// islands) are always dockable; ships only when they are tenders.
pub fn dockable_for(docks: &Docks, entity: &str) -> Option<Dockable> {
    let d = docks.get(entity)?;
    let list = d.points.as_ref()?;
    let points: Vec<DockPoint> = list
        .iter()
        .map(|p| DockPoint { pos: crate::authoring::game_to_bevy(p.pos.unwrap_or_default()), fwd: Quat::from_rotation_y(p.yaw.unwrap_or(0.0) as f32) * Vec3::NEG_Z })
        .collect();
    let enabled = !entity.starts_with("Ship_") || d.tender.unwrap_or(false);
    let numbers: Vec<u32> = list.iter().map(|p| dock_number(p.label.as_deref().unwrap_or(""))).collect();
    let layers = list.iter().map(|p| p.layer.clone()).collect();
    (!points.is_empty()).then(|| Dockable { numbers, layers, ..Dockable::new(points, enabled) })
}

#[derive(Message, Debug)]
pub enum DockMsg {
    /// Every order names its ship: the original has no "the player's ship" default (#699).
    Dock {
        docker: Entity,
        dockee: Entity,
    },
    /// A computer ship's own choice of a repair dock (it may be replaced by a nearer one until the ship is docked).
    Repair {
        docker: Entity,
        dockee: Entity,
    },
    Enabled(Entity, bool),
    Repairs(Entity, bool),
    /// Abort the player's approach (X, Stop).
    CancelShip(Entity),
    /// `tower` tows `towee`: it approaches until the link is registered.
    TowStart {
        tower: Entity,
        towee: Entity,
    },
    /// Break every tow of `tower`.
    TowBreak {
        tower: Entity,
    },
}

/// A ship on its way to tow `towee` (PROVISIONAL approach), the routine of its tow order (`helm::Order::Tow`, pushed when this is
/// inserted, ended when it goes). It becomes a rules tow link once in range.
#[derive(Component)]
#[component(on_insert = tow_started, on_discard = tow_ended)]
pub struct Tower {
    towee: Entity,
}
impl Tower {
    pub fn towee(&self) -> Entity {
        self.towee
    }
}

fn tow_started(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(towee) = world.get::<Tower>(ctx.entity).map(|t| t.towee) else { return };
    crate::helm::routine_started(&mut world, ctx.entity, crate::helm::Order::Tow(towee));
}
fn tow_ended(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(towee) = world.get::<Tower>(ctx.entity).map(|t| t.towee) else { return };
    crate::helm::routine_ended(&mut world, ctx.entity, &crate::helm::Order::Tow(towee));
}

/// True when two hulls (centres `here` / `there`, collision radii) are within the tow range of each other.
pub fn tow_in_range(here: Vec3, there: Vec3, r_tower: f32, r_towee: f32) -> bool {
    (here - there).with_y(0.0).length() - r_tower - r_towee < TOW_RANGE
}

/// A ship's own dock time, on every map: 'Set Dock Time' (the rules) sets it, and each docking stores the docked time back
/// (`dock_duration`), so the ship's later dockings keep it. None yet: the 5 s default.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct DockTime(pub f32);

/// The docked time: the larger of the ship's dock time (the default when it has none) and the repair effect time.
fn dock_duration(time: Option<f32>, effect: f32) -> f32 {
    time.unwrap_or(MIN_DOCK_SECS).max(effect)
}

/// The dock a computer ship picks for repair: the nearest by surface gap (centre distance minus both radii) over (object, sphere) pairs.
fn nearest_dock(own: (Vec3, f32), docks: impl IntoIterator<Item = (Entity, (Vec3, f32))>) -> Option<Entity> {
    docks.into_iter().min_by(|a, b| crate::geom::surface_distance(own, a.1).total_cmp(&crate::geom::surface_distance(own, b.1))).map(|d| d.0)
}

/// The retail dock phases: waiting to dock, approach (+ pre-docked), docked, moving away, turning to return, returning.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Wait,
    Approach,
    Docked,
    /// The human ship after its time is up: still inside the dockee's hull, so collision stays off until it has sailed clear.
    Clear,
    Away,
    Turn,
    Return,
}
/// The dock routine of one ship, the routine of its dock order (`helm::Order::Dock`, pushed when this is inserted, ended when it
/// goes). A new order ends it (`routine`); the ship may keep this in the `Clear` phase after that, to sail clear of the dockee.
#[derive(Component)]
#[component(on_insert = dock_started, on_discard = dock_ended)]
pub struct Docker {
    dockee: Entity,
    point: Option<usize>,
    phase: Phase,
    /// Approach: the approach point is reached and the ship glides onto the dock point.
    final_leg: bool,
    timer: f32,
    duration: f32,
    repair_secs: f32,
    /// The dock was picked by the ship itself for repair (not ordered by the player or a rule), so a nearer dock may replace it until docked.
    chosen: bool,
    /// The one-step heal has happened (it lands at Repair Time; the scaffold plays on until the dock duration ends).
    healed: bool,
    /// Full refit (revive destroyed sections and re-create every gun): the dockee is a base, or the battle is on a campaign map.
    full: bool,
    start: Vec3,
    /// While docked: the ship's position in the dockee's frame (it keeps station on a moving dockee).
    offset: Vec3,
}
impl Docker {
    /// The ship or base it docks with: its captain's target while the order lasts (`ship::ai`).
    pub fn dockee(&self) -> Entity {
        self.dockee
    }
    /// A computer captain's order to repair at `dockee` (test worlds).
    #[cfg(test)]
    pub(crate) fn repair(dockee: Entity) -> Docker {
        Docker {
            dockee,
            point: None,
            phase: Phase::Wait,
            final_leg: false,
            timer: 0.0,
            duration: 0.0,
            repair_secs: 0.0,
            chosen: true,
            healed: false,
            full: false,
            start: Vec3::ZERO,
            offset: Vec3::ZERO,
        }
    }
    /// A ship docked at `dockee` (test worlds).
    #[cfg(test)]
    pub(crate) fn docked_at(dockee: Entity) -> Docker {
        Docker { phase: Phase::Docked, chosen: false, ..Docker::repair(dockee) }
    }
    pub fn is_docked(&self) -> bool {
        self.phase == Phase::Docked
    }
    /// What the ship is docked with, while docked: the rules' 'Is Docked' reads this (the dock routine, not a relation list), so a
    /// base or island counts as well as a ship.
    pub fn docked_with(&self) -> Option<Entity> {
        self.is_docked().then_some(self.dockee)
    }
    /// The docking status icon shows while the ship waits for, approaches or sits in a dock.
    pub fn shows_status(&self) -> bool {
        matches!(self.phase, Phase::Wait | Phase::Approach | Phase::Docked)
    }
    /// Moved by the dock routine's glide, not by sailing: the final leg, moving away and turning to return.
    pub fn gliding(&self) -> bool {
        (self.phase == Phase::Approach && self.final_leg) || matches!(self.phase, Phase::Away | Phase::Turn)
    }
    /// Sails under the collision avoider: waiting for a point, the approach leg and the leg back.
    pub fn avoids(&self) -> bool {
        matches!(self.phase, Phase::Wait | Phase::Return) || (self.phase == Phase::Approach && !self.final_leg)
    }
    /// Whether the ship's order is still this dock: a new order ends the routine (`routine`), and until it has, the glide and the
    /// docked hold leave the ship alone.
    fn ordered(&self, order: &crate::helm::Order) -> bool {
        *order == crate::helm::Order::Dock(self.dockee)
    }
    /// A dock the ship chose itself for repair and has not yet docked at: a nearer dock replaces it.
    fn retargets(&self) -> bool {
        self.chosen && matches!(self.phase, Phase::Wait | Phase::Approach)
    }
    pub fn ignores_collision(&self, other: Entity) -> bool {
        // PROVISIONAL: allow docking contact until the retail collision rejection list is decoded.
        self.dockee == other && (matches!(self.phase, Phase::Docked | Phase::Clear | Phase::Away) || (self.phase == Phase::Approach && self.final_leg))
    }
}
fn dock_started(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(dockee) = world.get::<Docker>(ctx.entity).map(|d| d.dockee) else { return };
    crate::helm::routine_started(&mut world, ctx.entity, crate::helm::Order::Dock(dockee));
}
fn dock_ended(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(dockee) = world.get::<Docker>(ctx.entity).map(|d| d.dockee) else { return };
    crate::helm::routine_ended(&mut world, ctx.entity, &crate::helm::Order::Dock(dockee));
}

/// The battle's tow links (tower, towee), in every battle: the menu's Tow, the rules' Tow Ship / Break Tow / Is Ship In Tow, the cable
/// physics and the tow line read this one list. The rules borrow it while they run (`rules::Script::lend_tows`). Cleared at each battle
/// start (`scenario::reset_sim`).
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct Tows(pub Vec<(Entity, Entity)>);
impl Tows {
    /// The ship `tower` is towing (the first link), if any.
    pub fn towee_of(&self, tower: Entity) -> Option<Entity> {
        self.0.iter().find(|t| t.0 == tower).map(|t| t.1)
    }
    /// Registers (`on`) or breaks the link `tower` -> `towee`; one link per pair.
    pub fn set(&mut self, tower: Entity, towee: Entity, on: bool) {
        self.0.retain(|t| *t != (tower, towee));
        if on {
            self.0.push((tower, towee));
        }
    }
    /// Ends the tow joining two ships, whichever of them is the tower: a dock release removes any link between docker and dockee,
    /// so docking at one's own tower (or tower docking at its towee) ends the tow.
    pub fn break_between(&mut self, a: Entity, b: Entity) {
        self.0.retain(|t| *t != (a, b) && *t != (b, a));
    }
    /// Breaks every link `tower` has (the menu's Tow stop).
    pub fn break_tower(&mut self, tower: Entity) {
        self.0.retain(|t| t.0 != tower);
    }
    /// Drops every tow link `ship` is in, as tower or towee (a won boarding fight).
    pub fn drop_of(&mut self, ship: Entity) {
        self.0.retain(|t| t.0 != ship && t.1 != ship);
    }
    /// Whether `ship` is in tow.
    pub fn towed(&self, ship: Entity) -> bool {
        self.0.iter().any(|t| t.1 == ship)
    }
}

pub fn plugin(app: &mut App) {
    // Where the original runs each part: the player's orders only record an order (step 3); the link keeper holds a docked ship to its
    // dock (7.1); the dock's glide is part of the ship's movement (7.2); the routine's decisions and the AI's repair and tow decisions
    // run after collision (8); the repair heal is an upkeep armed by the dock decision.
    // Backspace's dock cancel is an order (`commands::Kind::CancelDock`).
    app.add_message::<DockMsg>()
        .init_resource::<Tows>()
        .init_resource::<crate::commands::Outbox>()
        .add_systems(FixedUpdate, handle_messages.in_set(crate::battle::Step::Orders).in_set(crate::battle::BattleActive))
        .add_systems(FixedUpdate, docked_hold.in_set(crate::battle::Step::Links).in_set(crate::battle::BattleActive))
        .add_systems(
            FixedUpdate,
            dock_glide.in_set(crate::battle::Step::Ships).after(crate::collision::sail).before(crate::environment::swim::contact).in_set(crate::battle::BattleActive),
        )
        .add_systems(FixedUpdate, (ai_repair_dock, routine, tow_routine).chain().in_set(crate::battle::Step::Routines).in_set(crate::battle::BattleActive))
        .add_systems(FixedUpdate, docks_lost.in_set(crate::battle::Step::Repair).before(docked_repair).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(FixedUpdate, docked_repair.in_set(crate::battle::Step::Repair).in_set(crate::battle::BattleActive))
        .add_systems(Update, play_cranes.run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(Update, (cancel_input, markers).chain().before(crate::input).in_set(crate::battle::BattleActive));
}

/// Where a base's crane clips are: `CRANES` (one set, any dock) or `CRANESnn` (the set of dock point nn) run from their first frame
/// while a ship sits docked at a matching point, and stop on their end pose (docs/re/effects.md). Per clip: (time, running).
#[derive(Component, Default)]
struct CranePlay(Vec<(String, f32, bool)>);

fn play_cranes(
    mut commands: Commands,
    time: Res<Time>,
    lib: Option<Res<Library>>,
    mut bases: Query<(Entity, &crate::clips::SceneLoop, &Dockable, Option<&mut CranePlay>)>,
    dockers: Query<&Docker>,
    children: Query<&Children>,
    mut nodes: crate::clips::Nodes,
) {
    let Some(lib) = lib else { return };
    for (e, crate::clips::SceneLoop(scene), dockable, play) in &mut bases {
        let Some(mut play) = play else {
            commands.entity(e).insert(CranePlay::default());
            continue;
        };
        for (name, clip) in lib.clips.get(scene).into_iter().flatten().filter(|(n, _)| n.starts_with("CRANES")) {
            let number: Option<u32> = name.trim_start_matches("CRANES").parse().ok();
            let active = dockable
                .taken
                .iter()
                .enumerate()
                .any(|(i, t)| number.is_none_or(|n| dockable.numbers[i] == n) && t.and_then(|d| dockers.get(d).ok()).is_some_and(|d| d.is_docked()));
            let i = match play.0.iter().position(|(n, ..)| n == name) {
                Some(i) => i,
                None if active => {
                    play.0.push((name.clone(), 0.0, false));
                    play.0.len() - 1
                }
                None => continue,
            };
            let (_, t, running) = &mut play.0[i];
            if active {
                *t = if *running { (*t + time.delta_secs()).min(clip.duration) } else { 0.0 };
            } else if *running {
                *t = clip.duration;
            }
            *running = active;
            crate::clips::pose_scene(&mut commands, clip, *t, e, &children, &mut nodes);
        }
    }
}

fn cancel_input(keys: Res<ButtonInput<KeyCode>>, fleets: Res<crate::ship::Fleets>, player: Query<Entity, With<PlayerShip>>, mut orders: crate::commands::Orders) {
    if keys.just_pressed(KeyCode::Backspace)
        && let Some(e) = fleets.selected.or_else(|| player.single().ok())
    {
        orders.send(crate::commands::Kind::CancelDock { ship: e });
    }
}

fn handle_messages(
    mut msgs: MessageReader<DockMsg>,
    mut commands: Commands,
    pos: Query<&Transform, With<Ship>>,
    mut dockables: Query<&mut Dockable>,
    (dockers, orders): (Query<(&Docker, &crate::helm::Order)>, Query<&crate::helm::Order>),
    mut tows: ResMut<Tows>,
) {
    for m in msgs.read() {
        match *m {
            DockMsg::TowStart { tower, towee } => {
                if tower == towee || !pos.contains(towee) {
                    continue;
                }
                info!("tow: {tower} sails to tow {towee}");
                commands.entity(tower).insert(Tower { towee });
            }
            DockMsg::TowBreak { tower } => {
                commands.entity(tower).remove::<Tower>();
                tows.break_tower(tower);
            }
            DockMsg::Dock { docker, dockee } | DockMsg::Repair { docker, dockee } => {
                let chosen = matches!(*m, DockMsg::Repair { .. });
                // The dock it is ordered to already (one a new order broke off, leaving it to sail clear, is none).
                let current = dockers.get(docker).ok().filter(|(d, o)| d.ordered(o));
                if docker == dockee || current.is_some_and(|(d, _)| d.dockee == dockee) || !dockables.get(dockee).is_ok_and(Dockable::open) {
                    continue;
                }
                // A repair dock is the captain's own choice: an order given since it chose (a rule's) stands (#288).
                if chosen && current.is_none_or(|(d, _)| !d.chosen) && orders.get(docker).is_ok_and(|o| *o != crate::helm::Order::None) {
                    continue;
                }
                let Ok(start) = pos.get(docker).map(|t| t.translation) else { continue };
                if let Ok((old, _)) = dockers.get(docker)
                    && let Ok(mut od) = dockables.get_mut(old.dockee)
                {
                    od.release(docker);
                }
                info!("docking: {docker} ordered to dock with {dockee}");
                // First step: remember the start (the return point), then wait for / approach a point.
                commands.entity(docker).insert(Docker {
                    dockee,
                    point: None,
                    phase: Phase::Wait,
                    final_leg: false,
                    timer: 0.0,
                    duration: 0.0,
                    repair_secs: 0.0,
                    chosen,
                    healed: false,
                    full: false,
                    start,
                    offset: Vec3::ZERO,
                });
            }
            DockMsg::Enabled(e, on) => {
                if let Ok(mut d) = dockables.get_mut(e) {
                    d.enabled = on;
                }
            }
            DockMsg::Repairs(e, on) => {
                if let Ok(mut d) = dockables.get_mut(e) {
                    d.repairs = on;
                }
            }
            DockMsg::CancelShip(e) => {
                commands.entity(e).remove::<Tower>();
                if let Ok((d, _)) = dockers.get(e)
                    && matches!(d.phase, Phase::Wait | Phase::Approach)
                {
                    if let Ok(mut dk) = dockables.get_mut(d.dockee) {
                        dk.release(e);
                    }
                    commands.entity(e).remove::<Docker>();
                }
            }
        }
    }
}

/// Towers steer for their towee; inside `TOW_RANGE` (surface distance) the link is registered and the tower is free again. A tow ends
/// when either ship is destroyed or gone (mission 10: the Plunder sunk with the SS Spirit of the West in tow).
fn tow_routine(
    mut commands: Commands,
    lib: Res<Library>,
    mut tows: ResMut<Tows>,
    mut ships: ParamSet<(Query<(Entity, &Transform, &Ship, &Health)>, Query<(Entity, &Tower, &crate::helm::Order, &mut Ship)>)>,
) {
    let live = ships.p0();
    tows.0.retain(|t| [t.0, t.1].iter().all(|e| live.get(*e).is_ok_and(|s| !s.3.destroyed)));
    let snap: Vec<_> = ships
        .p0()
        .iter()
        .map(|(e, tf, sh, h)| {
            let class = &lib.classes[sh.class];
            (e, tf.translation, class.radius, h.destroyed, tf.transform_point(class.tow_points[0]), tf.transform_point(class.tow_points[1]))
        })
        .collect();
    // A new order ended the tow (#288): the approach stops, with no link made.
    let towers: Vec<(Entity, Entity, bool)> = ships.p1().iter().map(|(e, t, o, _)| (e, t.towee, *o == crate::helm::Order::Tow(t.towee))).collect();
    let find = |e: Entity| snap.iter().find(|s| s.0 == e).copied();
    let mut movers = ships.p1();
    for (tower, towee, ordered) in towers {
        if !ordered {
            commands.entity(tower).remove::<Tower>();
            continue;
        }
        let (Some((_, here, rh, hd, rear, _)), Some((_, there, rt, td, _, front))) = (find(tower), find(towee)) else {
            commands.entity(tower).remove::<Tower>();
            continue;
        };
        if hd || td {
            commands.entity(tower).remove::<Tower>();
            continue;
        }
        let Ok((_, _, _, mut sh)) = movers.get_mut(tower) else { continue };
        if tow_in_range(here, there, rh, rt) {
            info!("tow: {tower} tows {towee}");
            tows.set(tower, towee, true);
            commands.entity(tower).remove::<Tower>();
            crate::helm::halt(&mut sh);
        } else {
            crate::helm::sail_from(&mut sh, here, [(front - (rear - here)).with_y(here.y)], EngineOrder::Full);
        }
    }
}

/// The dock heal, in one step: damaged sections back to full; a `full` refit also revives
/// destroyed sections and restores the core (the traced heal does not show the core write; restoring it is confirmed in play) — the gun re-creation is
/// `GunStates::rearm` at the call site. A destroyed ship stays destroyed.
pub(crate) fn repair(lib: &Library, ship: &Ship, h: &mut Health, full: bool) {
    let class = &lib.classes[ship.class];
    for (hp, s) in h.sections.iter_mut().zip(&class.sections) {
        if *hp > 0.0 || full {
            *hp = s.hp;
        }
    }
    if full {
        h.core = class.core_hp;
    }
}

/// Bevy heading (as `Ship::heading`) that points the bow from `from` to `to`.
fn bearing(from: Vec3, to: Vec3) -> f32 {
    let d = to - from;
    crate::geom::heading_of(d)
}
fn flat(a: Vec3, b: Vec3) -> f32 {
    (a - b).with_y(0.0).length()
}

/// The approach point lies on the dock point's own axis, on the docker's side of it, one docker length out for a base
/// and 1.5 dockee lengths out for a ship.
fn approach_point(point: Vec3, fwd: Vec3, ship: Vec3, leg: f32) -> Vec3 {
    let dir = if fwd.dot((ship - point).with_y(0.0)) >= 0.0 { fwd } else { -fwd };
    (point + dir * leg).with_y(ship.y)
}

/// `e` reserves dock point `i` and (re)starts its approach to it.
fn claim(dockable: &mut Dockable, docker: &mut Docker, e: Entity, i: usize) {
    dockable.taken[i] = Some(e);
    docker.point = Some(i);
    docker.phase = Phase::Approach;
    docker.final_leg = false;
}

/// One tick of the original's dock glide toward `to`: the heading turns at up to `GLIDE_TURN` (in proportion inside `GLIDE_FULL_ERR`)
/// and the ship moves along its own heading, `GLIDE_TURNING` while turning and up to `GLIDE_STRAIGHT` once lined up; `turn_only`
/// turns in place. Normal sailing is off meanwhile (`collision::sail` skips gliding ships).
fn glide(ship: &mut Ship, tf: &mut Transform, to: Vec3, top: f32, turn_only: bool, dt: f32) {
    let err = crate::ship::angdiff(bearing(tf.translation, to), ship.heading);
    let step = err.signum() * (err.abs() / GLIDE_FULL_ERR).min(1.0) * GLIDE_TURN * dt;
    ship.heading += step;
    ship.ang_vel = 0.0;
    ship.speed = if turn_only {
        0.0
    } else if step.abs() < 0.001 {
        top.min(GLIDE_STRAIGHT)
    } else {
        GLIDE_TURNING
    };
    crate::helm::halt(ship);
    tf.translation += Vec3::new(-ops::sin(ship.heading), 0.0, -ops::cos(ship.heading)) * ship.speed * dt;
    tf.rotation = Quat::from_rotation_y(ship.heading);
}

/// Where the move-away leg glides to: out along the dock axis (the way the bow already points), a fraction of both lengths.
fn away_target(p: Vec3, fwd: Vec3, heading: f32, lengths: f32, y: f32) -> Vec3 {
    let bow = Vec3::new(-ops::sin(heading), 0.0, -ops::cos(heading));
    let dir = if bow.dot(fwd) >= 0.0 { fwd } else { -fwd };
    (p + dir * AWAY_FRAC * lengths).with_y(y)
}

/// The link keeper's hold on a docked ship (step 7.1): it stays where the glide left it, carried along by a moving dockee.
pub(crate) fn docked_hold(mut dockers: Query<(&Docker, &crate::helm::Order, &mut Transform)>, dockees: Query<&Transform, Without<Docker>>) {
    for (docker, order, mut tf) in &mut dockers {
        if docker.phase == Phase::Docked
            && docker.ordered(order)
            && let Ok(dockee_tf) = dockees.get(docker.dockee)
        {
            tf.translation = dockee_tf.transform_point(docker.offset);
        }
    }
}

/// The dock's glide as part of the ship's movement (step 7.2): the final approach leg, moving away and turning in place, toward the
/// target the dock decision's phase names. Sailing is off for these ships (`Docker::gliding`).
fn dock_glide(
    time: Res<Time>,
    lib: Res<Library>,
    mut dockers: Query<(&Docker, &crate::helm::Order, &mut Ship, &mut Transform)>,
    dockees: Query<(&Transform, &Dockable, Option<&Ship>), Without<Docker>>,
) {
    let dt = time.delta_secs();
    for (docker, order, mut ship, mut tf) in &mut dockers {
        if !docker.gliding() || !docker.ordered(order) {
            continue;
        }
        let Ok((dockee_tf, dockable, dockee_ship)) = dockees.get(docker.dockee) else { continue };
        let class = &lib.classes[ship.class];
        let top = crate::ship::full_speed(class);
        match docker.phase {
            Phase::Approach => {
                let Some(i) = docker.point else { continue };
                glide(&mut ship, &mut tf, dockable.world(dockee_tf, i).0, top, false, dt);
            }
            Phase::Away => {
                let (p, fwd) = docker.point.map_or((dockee_tf.translation, Vec3::NEG_Z), |i| dockable.world(dockee_tf, i));
                let dockee_len = dockee_ship.map_or(0.0, |s| lib.classes[s.class].length);
                let to = away_target(p, fwd, ship.heading, dockee_len + class.length, tf.translation.y);
                glide(&mut ship, &mut tf, to, top, false, dt);
            }
            _ => glide(&mut ship, &mut tf, docker.start, 0.0, true, dt),
        }
    }
}

/// The dock repair, an upkeep that starts once the dock decision has armed it (the repair time of the ship's repair effect): when the
/// docked time reaches it, damaged sections go back to full (a full refit also revives them and rearms the guns), once per docking.
fn docked_repair(lib: Res<Library>, mut dockers: Query<(Entity, &Ship, &mut Health, &mut Docker, Option<&mut crate::combat::GunStates>)>) {
    for (e, ship, mut health, mut docker, mut guns) in &mut dockers {
        if docker.phase == Phase::Docked && docker.repair_secs > 0.0 && !docker.healed && docker.timer >= docker.repair_secs {
            docker.healed = true;
            repair(&lib, ship, &mut health, docker.full);
            if docker.full
                && let Some(g) = guns.as_mut()
            {
                g.rearm();
            }
            info!("docking: {e} repaired ({})", if docker.full { "full refit" } else { "damaged sections" });
        }
    }
}

/// What one docker's step reads: its own and its dockee's situation this tick.
struct Step<'a> {
    e: Entity,
    dt: f32,
    here: Vec3,
    class: &'a crate::data::Class,
    core: f32,
    base: bool,
    /// The battle is on a campaign map (`scenario::Battle`): a tender gives the full refit.
    campaign: bool,
    human: bool,
    dockee_len: f32,
    dockee_tf: &'a Transform,
}

/// `e` leaves its dock: the point is released and the tow links between the pair end.
fn release_dock(tows: &mut Tows, e: Entity, dockable: &mut Dockable, docker: &Docker) {
    dockable.release(e);
    // Retail: releasing (or cancelling) a dock removes any link between the pair, so docking at one's own tower ends the tow.
    tows.break_between(e, docker.dockee);
}

/// Waiting for a point: reserve the nearest free one, else compete for the nearest taken one or hold short of it. Returns the ship
/// whose point was taken over.
fn wait_phase(st: &Step, dockable: &mut Dockable, docker: &mut Docker, ship: &mut Ship, pos_of: &impl Fn(Entity) -> Option<Vec3>) -> Option<Entity> {
    let Step { e, here, dockee_tf, .. } = *st;
    if let Some(i) = dockable.nearest_free(dockee_tf, here) {
        claim(dockable, docker, e, i);
        return None;
    }
    let i = dockable.nearest(dockee_tf, here)?;
    let (p, _) = dockable.world(dockee_tf, i);
    // Every point taken: take this one over if we would get there sooner than its holder (the original compares distance ÷ own
    // speed, so a stopped ship never does), else hold short of it.
    let holder = dockable.taken[i].and_then(pos_of);
    if ship.speed.abs() > 0.01 && holder.is_some_and(|h| here.distance(p) < h.distance(p)) {
        let bumped = dockable.taken[i];
        claim(dockable, docker, e, i);
        return bumped;
    } else if here.distance(p) < WAIT_DIST {
        crate::helm::drop_course(ship);
        crate::helm::stop(ship);
    } else {
        crate::helm::sail_from(ship, here, [p.with_y(here.y)], EngineOrder::Emergency);
    }
    None
}

/// The ship has reached its dock point: dock, arm the repair and tell the rules.
fn arrive(
    st: &Step,
    tf: &Transform,
    kept: Option<&DockTime>,
    dockable: &Dockable,
    docker: &mut Docker,
    ship: &mut Ship,
    world: (&mut Commands, &mut MessageWriter<Sfx>, Option<&FxLib>),
) {
    let Step { e, here, class, base, campaign, dockee_tf, .. } = *st;
    let (commands, sfx, fxl) = world;
    docker.phase = Phase::Docked;
    docker.timer = 0.0;
    let (heal_at, effect) = if dockable.repairs { repair_secs(class.repair_fx.as_deref()) } else { (0.0, 0.0) };
    docker.repair_secs = heal_at;
    docker.healed = false;
    // Every base and, on a campaign map (IsCampaign), a tender give the full refit; elsewhere a tender only tops up.
    docker.full = base || campaign;
    // The ship's dock time (5 s unless 'Set Dock Time' changed it) becomes the longer of itself and the repair time, and stays
    // that long for its later dockings.
    docker.duration = dock_duration(kept.map(|k| k.0), effect);
    commands.entity(e).insert(DockTime(docker.duration));
    docker.offset = dockee_tf.compute_affine().inverse().transform_point3(here);
    info!("docking: {e} docked with {} for {:.1} s (repair {:.1} s)", docker.dockee, docker.duration, docker.repair_secs);
    crate::helm::halt(ship);
    ship.speed = 0.0;
    // The rules' 'Is Docked' reads the dock routine (`Docker::docked_with`), so a base or island counts as well: mission 11's Cydonia
    // shipyard starts its cutscene and the Man-O-War handover from it.
    // Retail: the dock routine plays HUD_Options_Dock on docking (for every ship) and the repair setup starts the repair effect.
    sfx.write(Sfx::ui("HUD_Options_Dock"));
    if docker.repair_secs > 0.0
        && let (Some(fxl), Some(name)) = (fxl, class.repair_fx.as_deref())
    {
        let local = Transform::from_translation(class.centre);
        crate::fx::spawn(commands, fxl, name, Some(e), local, *tf * local, true);
    }
}

/// Approach: arrive when on the point, else sail to the approach point and switch to the glide for the final leg.
fn approach_phase(st: &Step, dockable: &Dockable, docker: &mut Docker, ship: &mut Ship) -> bool {
    let Some(i) = docker.point else {
        docker.phase = Phase::Wait;
        return false;
    };
    let (p, fwd) = dockable.world(st.dockee_tf, i);
    if flat(p, st.here) < ARRIVE {
        return true;
    }
    // Retail, every think: the approach point on the dock point's axis on the ship's present side (no check for land), sailed
    // under the avoider; inside two of its radii the glide takes over.
    let leg = if st.base { st.class.length } else { 1.5 * st.dockee_len };
    let ap = approach_point(p, fwd, st.here, leg);
    if !docker.final_leg && flat(ap, st.here) < 2.0 * st.class.radius {
        docker.final_leg = true;
    }
    // The final leg's glide is movement: `dock_glide` runs it in the next tick's step.
    if !docker.final_leg {
        crate::helm::sail(ship, vec![ap], EngineOrder::Emergency);
    }
    false
}

/// Docked: count the time, and when it is up release the dock and pick what the ship does next. True: the dock was released.
fn docked_phase(st: &Step, docker: &mut Docker, ship: &mut Ship) -> bool {
    docker.timer += st.dt;
    // Retail: the ship stays where the glide left it (within 10 units, any heading); the link pull (`docked_hold`) keeps it on
    // station on a moving dockee, and the heal (`docked_repair`) is the upkeep armed at docking.
    crate::helm::stop(ship);
    ship.speed = 0.0;
    if docker.timer < docker.duration {
        return false;
    }
    info!("docking: {} released by {} (core {:.0}/{:.0})", st.e, docker.dockee, st.core, st.class.core_hp);
    true
}

/// After the release: the human ship just stays where it is; AI ships leave along the dock axis (ship dockees) and sail back.
fn leave_dock(st: &Step, docker: &mut Docker) {
    docker.phase = if st.human {
        Phase::Clear
    } else if st.base {
        Phase::Turn
    } else {
        Phase::Away
    };
    docker.timer = 0.0;
}

/// The legs after the release (clear, away, turn, return). True: the ship is done with the dock routine.
fn leave_phase(st: &Step, dockable: &Dockable, docker: &mut Docker, ship: &mut Ship) -> bool {
    let here = st.here;
    match docker.phase {
        Phase::Clear => {
            docker.timer += st.dt;
            let out = docker.point.is_none_or(|i| flat(dockable.world(st.dockee_tf, i).0, here) > st.class.length);
            out || docker.timer >= LEG_SECS
        }
        Phase::Away => {
            docker.timer += st.dt;
            let (p, fwd) = docker.point.map_or((st.dockee_tf.translation, Vec3::NEG_Z), |i| dockable.world(st.dockee_tf, i));
            let to = away_target(p, fwd, ship.heading, st.dockee_len + st.class.length, here.y);
            if flat(to, here) < AWAY_DONE || docker.timer >= LEG_SECS {
                docker.phase = Phase::Turn;
                docker.timer = 0.0;
            }
            false
        }
        Phase::Turn => {
            docker.timer += st.dt;
            if crate::ship::angdiff(bearing(here, docker.start), ship.heading).abs() < TURN_DONE || docker.timer >= LEG_SECS {
                // Retail: one leg of 100 units toward where the ship came from, not back to that point.
                let dir = (docker.start - here).with_y(0.0).normalize_or_zero();
                crate::helm::sail(ship, vec![here + dir * RETURN_LEG], EngineOrder::Emergency);
                docker.phase = Phase::Return;
            }
            false
        }
        Phase::Return => {
            let done = ship.waypoints.is_empty();
            if done {
                crate::helm::stop(ship);
            }
            done
        }
        _ => false,
    }
}

fn routine(
    time: Res<Time>,
    lib: Res<Library>,
    fxl: Option<Res<FxLib>>,
    mut commands: Commands,
    mut sfx: MessageWriter<Sfx>,
    battle: Option<Res<crate::scenario::Battle>>,
    mut tows: ResMut<Tows>,
    mut dockers: Query<(Entity, &Transform, &mut Ship, &Health, &mut Docker, &crate::helm::Order, Has<crate::commands::Commander>, Option<&DockTime>)>,
    mut dockees: Query<(&Transform, &mut Dockable, Option<&Ship>, Option<&Health>), Without<Docker>>,
    mut tally: crate::stats::Tallies,
) {
    let dt = time.delta_secs();
    let positions: Vec<(Entity, Vec3)> = dockers.iter().map(|(e, tf, ..)| (e, tf.translation)).collect();
    let pos_of = |e: Entity| positions.iter().find(|w| w.0 == e).map(|w| w.1);
    let mut bumped = vec![];
    for (e, tf, mut ship, health, mut docker, order, human, kept) in &mut dockers {
        let Ok((dockee_tf, mut dockable, dockee_ship, dockee_health)) = dockees.get_mut(docker.dockee) else {
            commands.entity(e).remove::<Docker>();
            continue;
        };
        if health.destroyed || dockee_health.is_some_and(|h| h.destroyed) || (!dockable.open() && matches!(docker.phase, Phase::Wait | Phase::Approach)) {
            release_dock(&mut tows, e, &mut dockable, &docker);
            commands.entity(e).remove::<Docker>();
            continue;
        }
        if !docker.ordered(order) && docker.phase != Phase::Clear {
            // A new order ended the dock (#288): a point it holds is released and any link between the pair goes, as at a cancel or
            // the end of the dock time. A ship not yet docked is free at once; a docked one, or one already leaving, sails clear of
            // the dockee on its new order (`Clear`: no collision with the dockee until it is out, at most `LEG_SECS`). PROVISIONAL:
            // what the original does with a docked ship given a new order is not observed; a repair not yet landed is lost.
            if matches!(docker.phase, Phase::Wait | Phase::Approach | Phase::Docked) {
                release_dock(&mut tows, e, &mut dockable, &docker);
            }
            if matches!(docker.phase, Phase::Wait | Phase::Approach) {
                commands.entity(e).remove::<Docker>();
                continue;
            }
            (docker.phase, docker.timer) = (Phase::Clear, 0.0);
        }
        let st = Step {
            e,
            dt,
            here: tf.translation,
            class: &lib.classes[ship.class],
            core: health.core,
            base: dockee_ship.is_none(),
            campaign: crate::scenario::Battle::campaign(battle.as_deref()),
            human,
            dockee_len: dockee_ship.map_or(0.0, |s| lib.classes[s.class].length),
            dockee_tf,
        };
        // Retail: a reserved point that is no longer the nearest gives way to the nearest one when that is free.
        if let (Some(i), Phase::Approach) = (docker.point, docker.phase)
            && let Some(n) = dockable.nearest(dockee_tf, st.here)
            && n != i
            && dockable.taken[n].is_none()
        {
            dockable.release(e);
            claim(&mut dockable, &mut docker, e, n);
            tally.write(crate::stats::Tally::Dock(e));
        }
        match docker.phase {
            Phase::Wait => {
                bumped.extend(wait_phase(&st, &mut dockable, &mut docker, &mut ship, &pos_of));
                // Each reservation of a dock point counts for the statistics (only a claim leaves the wait).
                if docker.phase == Phase::Approach {
                    tally.write(crate::stats::Tally::Dock(e));
                }
            }
            Phase::Approach => {
                if approach_phase(&st, &dockable, &mut docker, &mut ship) {
                    arrive(&st, tf, kept, &dockable, &mut docker, &mut ship, (&mut commands, &mut sfx, fxl.as_deref()));
                }
            }
            Phase::Docked => {
                if docked_phase(&st, &mut docker, &mut ship) {
                    release_dock(&mut tows, e, &mut dockable, &docker);
                    leave_dock(&st, &mut docker);
                }
            }
            Phase::Clear | Phase::Away | Phase::Turn | Phase::Return => {
                if leave_phase(&st, &dockable, &mut docker, &mut ship) {
                    commands.entity(e).remove::<Docker>();
                }
            }
        }
    }
    // A ship whose point was taken over goes back to waiting.
    for bumped_ship in bumped {
        if let Ok((_, _, _, _, mut docker, ..)) = dockers.get_mut(bumped_ship) {
            docker.point = None;
            docker.phase = Phase::Wait;
        }
    }
}

/// docs/re/docking-and-orders.md: a base or island whose damage section under a dock point is destroyed loses all its docks for good.
/// PROVISIONAL: the crane parts of that point keep their clip; stopping them is cosmetic.
fn docks_lost(mut q: Query<(&mut Dockable, &crate::combat::ArmedBase, &Health)>, lib: Res<Library>) {
    for (mut dk, base, h) in &mut q {
        if !dk.lost && section_under_dock_lost(&dk.layers, &lib.classes[base.class].sections, &h.sections) {
            dk.lost = true;
        }
    }
}
fn section_under_dock_lost(layers: &[Option<String>], sections: &[crate::data::Section], hp: &[f32]) -> bool {
    sections.iter().zip(hp).any(|(s, h)| *h <= 0.0 && layers.iter().flatten().any(|l| l.eq_ignore_ascii_case(&s.layer)))
}

/// Every dock point of a dockable object shows the 'Docking_Point' effect while the object can be
/// docked with; the effects go away when it cannot (disabled, destroyed or a hostile base).
#[expect(clippy::type_complexity, reason = "a Bevy query")]
fn markers(
    mut commands: Commands,
    fxl: Option<Res<FxLib>>,
    table: crate::alliance::Viewer,
    mut q: Query<(Entity, &Transform, &mut Dockable, Option<&Health>, Option<&MissionBase>)>,
) {
    let Some(fxl) = fxl else { return };
    for (e, tf, mut dk, h, base) in &mut q {
        let on = dk.open() && !h.is_some_and(|h| h.destroyed) && !hostile_base(&table, base);
        if on && dk.markers.is_empty() {
            dk.markers = (0..dk.points.len())
                .filter_map(|i| {
                    let p = dk.points[i];
                    let local = Transform::from_translation(p.pos).looking_to(p.fwd, Vec3::Y);
                    crate::fx::spawn(&mut commands, &fxl, "Docking_Point", Some(e), local, *tf * local, false)
                })
                .collect();
        } else if !on && !dk.markers.is_empty() {
            for m in std::mem::take(&mut dk.markers) {
                if let Ok(mut c) = commands.get_entity(m) {
                    c.despawn();
                }
            }
        }
    }
}

/// 'Set Group/Unit Towable' FALSE: no tow can be started on this ship.
#[derive(Component, Clone)]
pub struct NoTow;
/// The original's repair decision for computer ships: at least two sections hurt to half their hit points or less (destroyed ones
/// do not count).
pub fn needs_repair(lib: &Library, ship: &Ship, h: &Health) -> bool {
    lib.classes[ship.class].sections.iter().zip(&h.sections).filter(|(s, hp)| **hp > 0.0 && **hp <= 0.5 * s.hp).count() >= 2
}

/// Computer ships that need repair sail for the nearest friendly dock that repairs (docs/re/docking-and-orders.md, AI repair).
/// Persistent captains never decide this (scripted convoys keep their route: mission 10's damaged merchants), and on a campaign map
/// (`scenario::Battle`) the dock must be within the ship's scan range; elsewhere there is no limit. The nearest dock by surface gap
/// (centre distance minus both collision radii) is picked at every think while the ship has not yet docked, so a nearer dock replaces
/// an earlier pick; once docked the routine runs to its end. The repair dock is the computer captain's own choice, so it only fills an
/// empty order (#288): a ship under any order (a script's path, follow or attack order) keeps it.
#[expect(clippy::type_complexity, reason = "a Bevy query")]
fn ai_repair_dock(
    lib: Res<Library>,
    mut msg: MessageWriter<DockMsg>,
    sensors: Option<Res<crate::environment::Sensors>>,
    ships: Query<
        (Entity, &Ship, &Health, &Transform, Option<&crate::campaign::MissionShip>, (Option<&Docker>, &crate::helm::Order), Option<&crate::ship::FleetMember>),
        // A lifeboat is never computer-captained (it keeps its owner since #940, so it may be a computer player's).
        (Without<crate::commands::Commander>, Without<crate::lifeboats::Lifeboat>),
    >,
    docks: Query<(Entity, &Transform, &Dockable, Option<&Ship>, Option<&MissionBase>)>,
    (table, players, battle): (crate::alliance::Hostility, Option<Res<crate::commands::Players>>, Option<Res<crate::scenario::Battle>>),
) {
    let factors = crate::combat::difficulty::Factors::new(0, players.as_deref(), None);
    for (e, ship, h, tf, ms, (docking, order), member) in &ships {
        let own_dock = docking.filter(|d| d.ordered(order));
        if own_dock.is_some_and(|d| !d.retargets()) || (own_dock.is_none() && *order != crate::helm::Order::None) {
            continue;
        }
        // Computer players only (#719: per owner player, not per side): mission ships the human does not own, and in a skirmish every
        // fleet no person plays, whatever its team.
        let computer = !factors.human(member, ship.side) && seeks_repair(ms.map(|m| m.stance));
        if h.destroyed || !computer || !needs_repair(&lib, ship, h) {
            continue;
        }
        // A dock of a ship or base the table does not call hostile.
        let friendly = |dship: Option<&Ship>, base: Option<&MissionBase>| dship.map(|d| d.side).or_else(|| base.map(|b| b.side)).is_none_or(|d| table.allied(ship.side, d));
        let candidates = docks.iter().filter(|(d, _, dk, dship, base)| *d != e && dk.open() && dk.repairs && friendly(*dship, *base));
        // On a campaign map only a dock within scan range (the sight test, else the class's sight), elsewhere any.
        let in_scan = |d: Entity, at: Vec3| sensors.as_ref().map_or(at.distance(tf.translation) <= lib.classes[ship.class].sight, |s| s.in_scan(e, d));
        let candidates = candidates.filter(|d| crate::ship::in_reach(crate::scenario::Battle::campaign(battle.as_deref()), || in_scan(d.0, d.1.translation)));
        let sphere = |e: Entity, tf: &Transform| sensors.as_ref().and_then(|s| s.sphere(e)).unwrap_or((tf.translation, 0.0));
        let own = sphere(e, tf);
        let nearest = nearest_dock(own, candidates.map(|d| (d.0, sphere(d.0, d.1))));
        if let Some(dockee) = nearest
            && own_dock.is_none_or(|d| d.dockee != dockee)
        {
            info!("docking: {e} needs repair, sails for {dockee}");
            msg.write(DockMsg::Repair { docker: e, dockee });
        }
    }
}

/// Whether a computer captain of this stance may dock for repair (PROVISIONAL): Aggressive, Defensive and Neutral may, a Dummy and a
/// Persistent ship never do. A ship without a scripted stance is Aggressive.
pub(crate) fn seeks_repair(stance: Option<crate::rules::Stance>) -> bool {
    !matches!(stance, Some(crate::rules::Stance::Dummy | crate::rules::Stance::Persistent))
}

/// Click picking shared by the left-click dock and the right-click menu: what is under the cursor and whether the player can dock there.
#[derive(SystemParam)]
pub struct Dockees<'w, 's> {
    q: Query<'w, 's, (Entity, &'static Transform, &'static Dockable, Option<&'static Ship>, Option<&'static MissionBase>)>,
    hulls: Query<'w, 's, &'static crate::collision::Obstacle>,
    armed: Query<'w, 's, (&'static crate::combat::ArmedBase, &'static Health)>,
    untowable: Query<'w, 's, (), With<NoTow>>,
    lib: Res<'w, Library>,
    sensors: Res<'w, crate::environment::Sensors>,
    mission: Option<Res<'w, BattleScript>>,
    tows: Option<Res<'w, Tows>>,
    table: crate::alliance::Viewer<'w>,
}
/// A base hostile to the human in the alliance table.
fn hostile_base(table: &crate::alliance::Viewer, base: Option<&MissionBase>) -> bool {
    base.is_some_and(|b| !table.friendly(b.side))
}
impl<'w> Dockees<'w, '_> {
    /// The battle's alliance table, seen from the local player's side.
    pub fn viewer(&self) -> &crate::alliance::Viewer<'w> {
        &self.table
    }
    fn base_hostile(&self, base: Option<&MissionBase>) -> bool {
        hostile_base(&self.table, base)
    }
    pub fn can_dock(&self, dockee: Entity) -> bool {
        let Ok((_, _, d, ship, base)) = self.q.get(dockee) else { return false };
        d.open() && !self.base_hostile(base) && ship.is_none_or(|s| self.table.friendly(s.side)) && self.sensors.sees_now(dockee)
    }
    /// Dockable ally under the ray, with whether the interface's sight test passes (no separate dock range).
    pub fn under(&self, ray: Ray3d) -> Option<(Entity, bool)> {
        self.q
            .iter()
            .filter(|(e, _, _, ship, base)| ship.is_none_or(|s| self.table.friendly(s.side)) && !self.base_hostile(*base) && self.sensors.player_sees(*e, self.mission.as_deref()))
            .filter_map(|(e, tf, d, ship, _)| {
                // Islands hover on their collision hull: dock points sit far offshore, so a dock-point sphere swallowed nearby waypoint clicks.
                let t = match (ship, self.hulls.get(e)) {
                    (Some(s), _) => ray_hit(&self.lib.classes[s.class], tf, ray)?,
                    (None, Ok(hull)) => hull.ray_hit(ray)?,
                    (None, Err(_)) => {
                        let r = d.points.iter().map(|p| p.pos.length()).fold(0.0, f32::max) + 8.0;
                        ray_sphere(ray, tf.translation, r)?
                    }
                };
                Some((e, t, self.can_dock(e)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(e, _, ok)| (e, ok))
    }
    /// Hostile base gun tower under the ray, including the clicked point in base-local coordinates.
    pub fn hostile_base_hit(&self, ray: Ray3d, at: Vec3) -> Option<(Entity, f32, Vec3)> {
        self.q
            .iter()
            .filter_map(|(e, tf, _, _, base)| {
                let base = base?;
                if !self.base_hostile(Some(base)) || !self.sensors.can_see(at, tf.translation) {
                    return None;
                }
                let (armed, hp) = self.armed.get(e).ok()?;
                let t = crate::combat::base_ray_hit(&self.lib.classes[armed.class], hp, tf, ray)?;
                Some((e, t, tf.to_matrix().inverse().transform_point3(ray.get_point(t))))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
    /// The ship `tower` is towing, if any.
    pub fn towee_of(&self, tower: Entity) -> Option<Entity> {
        self.tows.as_deref()?.towee_of(tower)
    }
    pub fn towable(&self, e: Entity) -> bool {
        !self.untowable.contains(e)
    }
}

#[cfg(test)]
mod tests;

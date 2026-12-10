//! ECS side of the rule interpreter: the one rule update for missions and skirmish map scripts, dispatch of `Script` effects,
//! mission AI, mission UI, music and NIS camera.
pub(super) mod apply;
mod dev_console;
mod mission_ai;
mod presentation;
mod report;
mod teleport;

use crate::Nearest;

use bevy::audio::Volume;

use bevy::ecs::query::QueryData;

use bevy::prelude::*;

use serde_json::Value;

use super::*;
use apply::each_ship;
pub use dev_console::enabled as console_enabled;
pub use mission_ai::leash;
use mission_ai::{follow_path, leash_player, mission_ai, path_points};
pub(super) use presentation::{EventFx, event_effect};
pub use presentation::{MissionScreen, screen};
use presentation::{music, nis_camera, presentation};
pub use report::{path_arg as report_path_arg, set_path as set_report_path, write as write_report, write_world as write_report_world};

use crate::campaign::{Mission, MissionBase, MissionShip};

use crate::combat::{Asteroid, Destroyed, Fired, Health, Hit, Library};

use crate::docking::DockMsg;

use crate::{Config, Orbit, Scenario, Ship, Side, game_to_bevy};

// ---------------------------------------------------------------------------------------------------------------- ECS side

/// Parameters of `update` beyond Bevy's 16-argument limit.
#[derive(bevy::ecs::system::SystemParam)]
struct Extra<'w, 's> {
    fx: apply::FxParam<'w, 's>,
    /// Where the frame's units are left for the dev autopilot.
    snapshot: ResMut<'w, RuleWorld>,
    captured: MessageReader<'w, 's, crate::boarding::Captured>,
    storm_shift: Res<'w, crate::nebula::StormShift>,
    in_nebula: Option<Res<'w, crate::nebula::InNebula>>,
    campaign_points: ResMut<'w, crate::campaign::CampaignPoints>,
    /// Not retail: what a won custom mission hands on to the next one (`OP Set Campaign Counter`).
    campaign_values: Option<ResMut<'w, crate::campaign::CampaignValues>>,
    sensors: Res<'w, crate::environment::Sensors>,
    voices: Query<'w, 's, Entity, With<crate::briefing::Voice>>,
    /// Cheats used in this battle: its victory points are not recorded (`console::Cheats`).
    cheats: Option<Res<'w, console::Cheats>>,
    /// The battle's alliance table, lent to the script while it runs.
    alliances: Option<ResMut<'w, crate::alliance::Alliances>>,
    /// The battle's tow links, lent to the script while it runs.
    tows: Option<ResMut<'w, crate::docking::Tows>>,
    /// `--script dock` skipped the briefing already.
    dock_smoke_skipped: Local<'s, bool>,
}

/// The units `update` saw this frame (before its effects applied), left for the dev autopilot.
#[derive(Resource, Default)]
pub struct RuleWorld(pub Vec<Unit>);

#[derive(Resource, Default)]
struct RuleInput {
    skip_speech: bool,
}

/// The rules' run conditions, in the frame and the tick schedules alike (`battle::schedule_rules`).
#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct RulesOn;

/// The rules run on game time and not while the in-game menu is open (the battle clock stops under Esc, and so do the rules' timers),
/// for a mission and a skirmish map's script alike. In a match the menu does not stop the battle, so it does not stop the rules either.
fn rules_on(app: &mut App) {
    let has_script = |m: Option<Res<Mission>>, s: Option<Res<skirmish::SkirmishScript>>| m.is_some() || s.is_some();
    app.configure_sets(Update, RulesOn.run_if(in_state(crate::menu::Screen::Battle)).run_if(crate::menu::overlay_closed).run_if(has_script))
        .configure_sets(FixedUpdate, RulesOn.run_if(in_state(crate::menu::Screen::Battle)).run_if(crate::battle::battle_runs).run_if(has_script));
    crate::battle::schedule_rules(app, update, RulesOn);
}

fn capture_input(keys: Res<ButtonInput<KeyCode>>, binds: Res<crate::bindings::Bindings>, mission: Res<Mission>, mut input: ResMut<RuleInput>) {
    input.skip_speech |= mission.opening.is_none() && binds.just_pressed(&keys, crate::bindings::Act::SkipSpeech);
}

pub fn plugin(app: &mut App) {
    use crate::menu::Screen;
    app.add_plugins((dev_console::plugin, report::plugin))
        .insert_resource(crate::campaign::CampaignPoints::load())
        .init_resource::<crate::campaign::CampaignValues>()
        .init_resource::<RuleInput>()
        .init_resource::<RuleWorld>()
        .add_systems(
            FixedUpdate,
            (
                crate::briefing::autoplay_skip.in_set(crate::battle::Step::Script),
                crate::smoke::autoplay_end.in_set(crate::battle::Step::End),
                (mission_ai, leash_player).chain().after(crate::ai).in_set(crate::battle::Step::Captains),
            )
                .run_if(in_state(Screen::Battle))
                .run_if(resource_exists::<Mission>),
        )
        .add_systems(
            Update,
            (
                capture_input.before(crate::briefing::update).before(crate::FrameRules),
                crate::smoke::autopilot::drive.after(update).in_set(crate::FrameRules).run_if(crate::menu::overlay_closed),
                crate::smoke::screenshot_hooks,
                presentation.after(nis_camera),
                (music, nis_camera.after(crate::camera)),
            )
                .run_if(in_state(Screen::Battle))
                .run_if(resource_exists::<Mission>),
        )
        .init_resource::<MissionScreen>()
        .add_systems(Update, screen.after(crate::briefing::update).before(crate::panels::HudSet).run_if(in_state(Screen::Battle)))
        .add_plugins(rules_on);
}

/// A mission ship as the rule dispatcher reads and changes it; named fields instead of tuple positions.
#[derive(QueryData)]
#[query_data(mutable)]
pub struct RuleShip {
    pub entity: Entity,
    pub ship: &'static mut Ship,
    pub transform: &'static mut Transform,
    pub health: &'static mut Health,
    pub mission: &'static mut MissionShip,
    pub visibility: &'static mut Visibility,
    /// The human's own ship.
    pub primary: Has<crate::commands::Commander>,
    /// Its interpolation: rules see the simulation pose (`RuleShip::sim_pos`), not the drawn one.
    pub interp: Option<&'static crate::interpolate::Interp>,
    /// Fully cloaked ships answer `OP Group Is Cloaked`.
    pub cloak: Option<&'static crate::cloak::Cloak>,
    /// Not retail: the crew was ordered off by `OP Abandon Ship` (lifeboats.rs).
    pub abandoned: Has<crate::lifeboats::Abandoned>,
    /// A pre-placed lifeboat (mission 4): its rules owner is the name it carries (#940).
    pub boat: Option<&'static mut crate::lifeboats::Lifeboat>,
}

/// The simulation position of a ship whose drawn pose is `tf` (interpolated between ticks when it has an `Interp`).
pub fn sim_pos(tf: &Transform, interp: Option<&crate::interpolate::Interp>) -> Vec3 {
    interp.map_or(tf.translation, |i| i.sim_pose(tf).translation)
}

/// A mission base as a rule unit: its damage and its per-kind section damage (none without a class of sections).
pub(crate) fn base_unit(
    b: &crate::campaign::MissionBase,
    e: Entity,
    tf: &Transform,
    armed: Option<(&crate::combat::ArmedBase, &Health)>,
    lib: &Library,
    table: &crate::alliance::Alliances,
) -> Unit {
    let mut u = b.unit(e, tf, armed.map_or(0.0, |(a, h)| crate::combat::base_mission_damage(&lib.classes[a.class], h)), table);
    u.vital = Some(armed.map_or([None; 4], |(a, h)| crate::combat::vital_damage(&lib.classes[a.class].sections, &h.sections)));
    u
}

/// Which list a rule world is built for: a battle's (every ship with its damage and vital sections, remembered sunk ships, the bases,
/// belts, animals and mines) or the dev console's one-off list (the same without sunk-ship memory and mines).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WorldKind {
    /// `campaign`: a mission is loaded. Not retail: a mission's mines answer to an explicit group (their world-object ids) only, never
    /// to their owner's name (a faction whose ships are all gone is destroyed although its mines rest, and owner-wide orders do not
    /// reach them); a skirmish map's mines keep their owner, as before.
    Battle {
        campaign: bool,
    },
    Console,
}

/// The unit list a script sees: ships, remembered sunk ships, animals, bases, rocks, mines, then the script's group tags.
pub(super) fn build_world(
    script: &mut Script,
    kind: WorldKind,
    ships: &Query<RuleShip>,
    animals: &Query<(Entity, &mut crate::environment::SpaceAnimal, &mut Transform, &mut Visibility), Without<Ship>>,
    rocks: &Query<(Entity, &Transform, &Asteroid), (Without<Ship>, Without<crate::environment::SpaceAnimal>)>,
    fx: &apply::FxParam,
    lib: &Library,
) -> Vec<Unit> {
    let mut world = units(ships, lib, &script.alliances);
    if kind != WorldKind::Console {
        script.keep_sunk(&mut world);
    }
    world.extend(animals.iter().map(|(e, a, tf, _)| a.unit(e, tf)));
    world.extend(fx.bases.iter().map(|(e, b, tf, armed)| base_unit(b, e, tf, armed, lib, &script.alliances)));
    world.extend(rocks.iter().map(|(e, tf, a)| a.unit(e, tf)));
    if let WorldKind::Battle { campaign } = kind {
        world.extend(fx.mines.iter().map(|(e, tf, m, _)| if campaign { Unit { owner: GroupName::default(), ..m.unit(e, tf) } } else { m.unit(e, tf) }));
    }
    script.tag(&mut world);
    world
}

/// The ships as rule units, with their damage and vital sections; each one's owner is the player of its side in `table` (a lifeboat's,
/// the name it carries, #940).
fn units(ships: &Query<RuleShip>, lib: &Library, table: &crate::alliance::Alliances) -> Vec<Unit> {
    ships
        .iter()
        .map(|RuleShipReadOnlyItem { entity: e, ship, transform: tf, health: h, mission: m, primary, interp, cloak, boat, .. }| {
            let class = &lib.classes[ship.class];
            let secs =
                if h.sections.is_empty() { 0.0 } else { h.sections.iter().zip(&class.sections).map(|(x, c)| 1.0 - x / c.hp.max(1.0)).sum::<f32>() / h.sections.len() as f32 };
            Unit {
                name: m.name.as_str().into(),
                owner: boat.map_or_else(|| table.owner(ship.side), |b| b.owner.clone()).as_str().into(),
                alive: !h.destroyed,
                visible: m.visible,
                primary,
                flag: m.flag.clone(),
                attack: m.attack.clone(),
                heading: ship.heading,
                speed: Some(ship.speed.abs()),
                cloaked: cloak.is_some_and(|c| c.state == crate::cloak::State::Full),
                damage: (1.0 - h.core / class.core_hp).max(secs).clamp(0.0, 1.0),
                vital: Some(crate::combat::vital_damage(&class.sections, &h.sections)),
                ..Unit::new(e, m.id, sim_pos(tf, interp))
            }
        })
        .collect()
}

/// One frame of the battle's script, a mission's or a skirmish map's: the same unit list, events and effects for both.
fn update(
    (mut mission, mut skirmish): (Option<ResMut<Mission>>, Option<ResMut<skirmish::SkirmishScript>>),
    time: Res<Time>,
    mut input: ResMut<RuleInput>,
    cfg: Res<Config>,
    lib: Res<Library>,
    mut orbit: ResMut<Orbit>,
    mut hits: MessageReader<Hit>,
    mut fired: MessageReader<Fired>,
    mut killed: MessageReader<Destroyed>,
    rocks: Query<(Entity, &Transform, &Asteroid), (Without<Ship>, Without<crate::environment::SpaceAnimal>)>,
    mut animals: Query<(Entity, &mut crate::environment::SpaceAnimal, &mut Transform, &mut Visibility), Without<Ship>>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut ships: Query<RuleShip>,
    mut extra: Extra,
) {
    let input = std::mem::take(&mut *input);
    let (campaign, opening, dt) = (mission.is_some(), mission.as_ref().is_some_and(|m| m.opening.is_some()), time.delta_secs());
    if let Some(m) = mission.as_deref_mut() {
        // Tutorials and mods' custom missions run the same interpreter but do not count toward the retail campaign; nor does a
        // `--ship` play-test.
        if crate::campaign::is_campaign(&m.id) && !extra.cheats.as_ref().is_some_and(|c| c.used) && cfg.mission_ship.is_none() {
            extra.campaign_points.record(&m.id, m.script.score);
        }
        crate::smoke::dock(&cfg, m, &mut extra.dock_smoke_skipped, &mut ships, extra.alliances.as_deref().unwrap_or(crate::alliance::empty()));
    }
    let (script, paths, environment, volumes) = match (mission.as_deref_mut(), skirmish.as_deref_mut()) {
        (Some(Mission { script, data, .. }), _) => (script, &data["paths"], &data["environment"], &data["volumes"]),
        (None, Some(skirmish::SkirmishScript { script, paths, environment, volumes, .. })) => (script, &*paths, &*environment, &*volumes),
        _ => return,
    };
    // The script holds the battle's alliance table while it runs: its captures, 'Set alliance' and effects read the same table.
    if let Some(t) = extra.alliances.as_deref_mut() {
        script.lend(t);
    }
    if let Some(t) = extra.tows.as_deref_mut() {
        script.lend_tows(t);
    }
    let world = build_world(script, WorldKind::Battle { campaign }, &ships, &animals, &rocks, &extra.fx, &lib);
    let owner_of = |e: Entity| world.iter().find(|u| u.e == e).map(|u| u.owner.to_string());
    for h in hits.read() {
        script.record_hit(owner_of(h.shooter).as_deref(), h.victim);
    }
    for fr in fired.read() {
        script.record_fire(fr.shooter, fr.target);
    }
    for c in extra.captured.read() {
        script.record_capture(&c.by, &c.victim, c.unit, extra.fx.bases.contains(c.unit));
    }
    for u in world.iter().filter(|u| rocks.contains(u.e)) {
        script.belt.entry(u.e).or_insert_with(|| std::iter::once(u.owner.to_string()).chain(u.groups.iter().map(ToString::to_string)).collect());
    }
    for d in killed.read() {
        if let Some(o) = owner_of(d.by) {
            // A destroyed rock is one the belt remembers (it may already be gone from the unit list).
            let rock = script.belt.contains_key(&d.victim);
            // A sunk ship is a kill for the player who dealt the last damage (`combat::deaths`); a hull of the shooter's own player is not.
            // PROVISIONAL: retail's treatment of friendly fire is not measured (the Game Summary does not credit it either).
            if !rock && owner_of(d.victim).is_some_and(|v| v == o) {
                continue;
            }
            *script.kills.entry((o.clone(), rock)).or_default() += 1;
            script.record_destroyed(&o, d.victim);
        }
    }
    // Space (Skip Speech Event) ends the current line in every cutscene/gameplay speech, as in the opening NIS.
    if !opening && input.skip_speech && script.skip_speech() {
        for e in &extra.voices {
            commands.entity(e).despawn();
        }
    }
    // The battle's storms move its nebulae, a mission's or a skirmish map's alike.
    script.nebulae = crate::nebula::polygons(environment, volumes, &extra.storm_shift);
    script.in_nebula = extra.in_nebula.as_ref().map(|n| n.0.clone()).unwrap_or_default();
    let (fxs, voice) = script.step(&world, dt, opening);
    if let Some(file) = voice {
        apply::spawn_voice(&mut commands, &assets, &file);
    }
    let mut env = extra.fx.env(script, paths, &lib, campaign.then_some(&mut *orbit), campaign);
    apply::apply(fxs, &mut env, &mut commands, &mut ships, &mut animals);
    if let Some(t) = extra.alliances.as_deref_mut() {
        script.lend(t);
    }
    if let Some(t) = extra.tows.as_deref_mut() {
        script.lend_tows(t);
    }
    if let Some(mission) = mission.as_deref_mut() {
        if let Some(values) = mission.script.campaign_commit()
            && let Some(handed_on) = extra.campaign_values.as_mut()
        {
            handed_on.commit(&mission.id, values);
        }
        // Mission 1's refit task: the scripted smokes dock with the weapons tender once it is in range (docking itself is docking.rs).
        // `world` is last frame-start's snapshot: good enough for this and the dev autopilot.
        mission.script.hint.clear();
        if let (Some(p), Some(t)) = (world.iter().find(|u| u.primary && u.alive), world.iter().find(|u| u.name == "RLS Bounty")) {
            let wants = mission.script.task_active("Dock With Tender");
            let near = extra.sensors.in_sight(p.e, t.e, Some(mission)) && !mission.script.docked.contains(&(p.e, t.e));
            if near && wants && matches!(cfg.script, Some(crate::smoke::Script::Mission | crate::smoke::Script::Dock)) {
                extra.fx.dock.write(DockMsg::Dock { docker: p.e, dockee: t.e });
            }
        }
    }
    // The frame's snapshot, for the dev autopilot (smoke/autopilot.rs), which runs right after this system.
    extra.snapshot.0 = world;
}

#[cfg(test)]
mod tests;

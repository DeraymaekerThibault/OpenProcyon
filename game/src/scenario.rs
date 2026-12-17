//! Battle lifecycle: spawning ships/scenery from a map or mission, restart, leave, outcome.
use crate::*;

mod lighting;
mod outcome;
mod script;
pub mod setup;
mod spawn;
pub mod try_weapon;

pub use lighting::{Lighting, MapLighting, apply_lighting, lighting_of};
#[cfg(test)]
use outcome::end_line_id;
pub use outcome::{END_LINE_SECS, EndLine, EndMessage, EndSummary, Outcome, RULE_PASS_SECS, RulePass, decide, force_outcome, outcome, start_undecided};
pub use script::{scripted_kills, scripted_steps};
pub use spawn::{
    ClassKind, Namer, PlayerColor, SceneryKind, battle_alliances, faction, game_rotation, game_to_bevy, load_scenery, load_scenery_in, map_sky, may_be_armed, scenery_kind,
    scenery_transform, spawn_scenario, spawn_ship, takes_owner,
};
#[cfg(test)]
use spawn::{ambient_effect, base_owner, skirmish_refusal};

#[derive(Component)]
pub struct Scenario;

/// What kind of battle this is, set from the map at every battle start (`spawn_scenario`). `campaign` is the map's campaign flag
/// (`map.json` `campaign`, `data::MapDoc::is_campaign`) and the only map-kind test of the rules it changes (#939): a computer ship
/// looks for a target and a repair dock only within its scan range (`ship::in_reach`), docking at a tender gives the full refit
/// (`docking`), the change-command-ship key does nothing (`ship::promote`), a ship captured by boarding leaves its named groups
/// (`rules::Script::leave_groups`), and launching a mission writes the mission-start save (`campaign::start_save`). Absent (unit-test worlds) or without a map (the test
/// arena): not a campaign map.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battle {
    pub campaign: bool,
}

impl Battle {
    /// Whether the battle (if any) is on a campaign map.
    pub fn campaign(battle: Option<&Battle>) -> bool {
        battle.is_some_and(|b| b.campaign)
    }
}

/// Creation order within one kind of object (ships among ships, shells among shells), counted from 0 at every battle start. The
/// original updates objects in creation order (docs/re/tick.md); systems whose random draws or tie-breaks depend on order go by this
/// (`in_spawn_order`), not by query or `Entity` order, which change with despawns and between a battle and its restart.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpawnIndex(pub u32);

impl SpawnIndex {
    /// `e`'s number, 0 when it has none (unit-test worlds).
    pub fn of(order: &Query<&SpawnIndex>, e: Entity) -> SpawnIndex {
        order.get(e).copied().unwrap_or(SpawnIndex(0))
    }
    /// A fixed draw in [0, 1) for this object (`salt` picks one of several), the same in every run of the battle.
    pub fn draw(self, salt: u32) -> f32 {
        let h = (u64::from(self.0) << 32 | u64::from(salt)).wrapping_add(0x9E37_79B9_7F4A_7C15).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        ((h ^ (h >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A map scenery object's position in the map's `objects` list (`spawn::spawn_map_objects`): bases, islands, docks and rocks are
/// spawned in that order, so it names the object the same way in every run of the map. It is what gives a base without guns its
/// `commands::NetId`; numbered kinds (armed bases, asteroids) keep their `SpawnIndex`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SceneryIndex(pub u32);

/// The next `SpawnIndex` of each numbered kind; cleared at battle start.
#[derive(Resource, Default)]
pub struct SpawnCounters(std::collections::HashMap<std::any::TypeId, u32>);

/// Numbers every new `T` in the order it is added (command order, so the order the systems spawned them). One kind per entity.
pub fn number_spawns<T: Component>(app: &mut App) {
    app.init_resource::<SpawnCounters>().add_observer(|add: On<Add<T>>, mut counters: ResMut<SpawnCounters>, mut commands: Commands| {
        let n = counters.0.entry(std::any::TypeId::of::<T>()).or_default();
        commands.entity(add.entity).try_insert(SpawnIndex(*n));
        *n += 1;
    });
}

/// Counts battle starts (the first and every restart). A system that keeps per-entity state in a `Local` asks `BattleStart` and
/// drops it when a new battle began, so nothing of the last battle survives a restart.
#[derive(Resource, Default)]
pub struct BattleEpoch(u32);

/// `is_new()` is true once for each battle start, on the first run of the system after it.
#[derive(bevy::ecs::system::SystemParam)]
pub struct BattleStart<'w, 's> {
    epoch: Option<Res<'w, BattleEpoch>>,
    seen: Local<'s, u32>,
}

impl BattleStart<'_, '_> {
    pub fn is_new(&mut self) -> bool {
        let now = self.epoch.as_ref().map_or(0, |e| e.0);
        std::mem::replace(&mut *self.seen, now) != now
    }
}

/// `items` in spawn order (`entity` names each item's entity; `order` looks up its number). Unnumbered items (unit-test worlds) come
/// first, in their given order, as before.
pub fn in_spawn_order<T>(order: &Query<&SpawnIndex>, items: impl IntoIterator<Item = T>, entity: impl Fn(&T) -> Entity) -> Vec<T> {
    let mut v: Vec<_> = items.into_iter().map(|t| (order.get(entity(&t)).ok().copied(), t)).collect();
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, t)| t).collect()
}

/// The difficulty option (0 Easy, 1 Normal, 2 Hard) as it stood when the battle started: the simulation reads this, not the live
/// option. PROVISIONAL: whether the original applies a difficulty change made during a battle is not observed.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Difficulty(pub u8);

impl Default for Difficulty {
    fn default() -> Self {
        Self(1)
    }
}

impl Difficulty {
    /// The level a battle starting now plays at: a replay's recorded level (`commands::RecordedLevel`), else the local option.
    pub fn of(world: &World) -> Self {
        Self(world.get_resource::<crate::commands::RecordedLevel>().map_or_else(menu::difficulty, |l| l.0))
    }
}

/// Battle start (the first one and every restart): reseed the simulation's random numbers, restart spawn numbering, take the
/// difficulty. The seed is logged so a run can be repeated with `--seed`.
pub fn reset_sim(world: &mut World) {
    let seed = combat::SimRng::configured_seed();
    let difficulty = Difficulty::of(world);
    info!("battle seed {seed} (repeat with --seed {seed}), difficulty {}", difficulty.0);
    world.insert_resource(combat::SimRng::new(seed));
    world.insert_resource(SpawnCounters::default());
    world.insert_resource(difficulty);
    world.insert_resource(fx::DetailScale(menu::detail_scale()));
    world.get_resource_or_insert_with(BattleEpoch::default).0 += 1;
    // Per-battle state no other start path clears: a restart (R, N, `restart`) never re-enters the Battle screen, so the summary
    // counts started over only on the first battle; a mission sets no lobby roster, so a skirmish's stayed; the
    // nebula module only replaces what the next map has (meteor plans and the in-nebula set were kept).
    world.insert_resource(crate::stats::GameStats::default());
    world.insert_resource(crate::docking::Tows::default());
    world.remove_resource::<crate::alliance::Roster>();
    crate::nebula::reset(world);
}

/// A fleet type, as the TWT numbers it: 0 Navy, 2 Pirate, 3 Procyon; 4 (and any other number) is no fleet type chosen or known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Race {
    Navy,
    Pirate,
    Procyon,
    #[default]
    Unchosen,
}

impl Race {
    /// The fleet types a lobby slot can pick, in the lobby's order.
    pub const PLAYABLE: [Race; 3] = [Race::Navy, Race::Pirate, Race::Procyon];

    /// The race of a TWT `race` number (the map JSON keeps the number).
    pub fn from_twt(n: u64) -> Self {
        match n {
            0 => Race::Navy,
            2 => Race::Pirate,
            3 => Race::Procyon,
            _ => Race::Unchosen,
        }
    }

    /// The TWT number (`from_twt(r.twt())` is `r`); 4 for no fleet type.
    pub fn twt(self) -> u8 {
        match self {
            Race::Navy => 0,
            Race::Pirate => 2,
            Race::Procyon => 3,
            Race::Unchosen => 4,
        }
    }

    /// The race of a ship class (`Class::race`: "Navy", "Pirate", "Procyon"); None for any other.
    pub fn from_class(name: &str) -> Option<Self> {
        Self::PLAYABLE.into_iter().find(|r| r.class_name() == Some(name))
    }

    /// The `race` the ship classes of this fleet type carry; None for no fleet type.
    pub fn class_name(self) -> Option<&'static str> {
        match self {
            Race::Navy => Some("Navy"),
            Race::Pirate => Some("Pirate"),
            Race::Procyon => Some("Procyon"),
            Race::Unchosen => None,
        }
    }

    /// The string-table id of the fleet type's name in the lobby's pull-down; None for no fleet type.
    pub fn fleet_text(self) -> Option<&'static str> {
        match self {
            Race::Navy => Some("IDGS_TPFRONTENDTEXT03_FLEET_NAVY"),
            Race::Pirate => Some("IDGS_TPFRONTENDTEXT03_FLEET_PIRATE"),
            Race::Procyon => Some("IDGS_TPFRONTENDTEXT03_FLEET_PROCYON"),
            Race::Unchosen => None,
        }
    }

    /// First flag icon of the fleet type's block of ten (`FrontEnd_Flag_*Icon_NN`): Navy 0, Pirate 10, Procyon 20 (Navy's for none).
    pub fn flag_base(self) -> usize {
        match self {
            Race::Pirate => 10,
            Race::Procyon => 20,
            Race::Navy | Race::Unchosen => 0,
        }
    }
}

/// One fleet of a battle: whose start point it uses (index in the map's player list), which side it fights for, whether the
/// human commands it, and its ships with an explicit start position (historical maps) or none (formation at the start point).
#[derive(Debug, PartialEq, Default, Clone)]
pub struct Group {
    pub player: usize,
    /// The lobby slot (`commands::PlayerId`) that plays this fleet; none for a fleet that is no player's (a map script's).
    pub slot: Option<u8>,
    pub side: Side,
    pub human: bool,
    /// Fleet type: which base the fleet defends.
    pub race: Race,
    /// Index in the map's team list (or the lobby team on free-for-all maps), -1: on its own.
    pub team: i32,
    /// The lobby slot behind this fleet (the in-battle player list shows one row per slot): the human's name (none: "Computer") and the
    /// fleet type's flag icon number. None for fleets that are no lobby slot.
    pub row: Option<(Option<String>, usize)>,
    /// The map's world-object id of each ship that the map placed (historical maps), else none.
    pub ids: Vec<Option<i64>>,
    pub ships: Vec<(String, Option<[f32; 3]>, Option<String>)>, // class, start position, scripted name
    pub weapons: Vec<std::collections::BTreeMap<usize, String>>,
    /// Named crew per ship and post (skirmish fleets assembled in the front end).
    pub crew: Vec<[Vec<String>; 8]>,
}

/// Battle start: the front end's choice (map, fleets) if any, else the command line.
pub fn enter_battle(
    mut commands: Commands,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    fxl: Res<fx::FxLib>,
    shapes: Res<collision::Shapes>,
    asteroids: Res<data::AsteroidDefs>,
    mut cfg: ResMut<Config>,
    sk: Res<menu::Skirmish>,
) {
    if sk.map.is_some() {
        cfg.map = sk.map.clone();
        cfg.groups = sk.plan(&lib);
        (cfg.ended, cfg.mission_ship) = (None, None);
    }
    spawn_scenario(&mut commands, &assets, &lib, &fxl, &shapes, &asteroids, &cfg);
}

/// F10: back to the main menu (the retail in-game menu is not done).
pub fn leave_battle(keys: Res<ButtonInput<KeyCode>>, mut commands: Commands, old: Query<Entity, Or<(With<Scenario>, With<Transient>)>>, mut next: ResMut<NextState<menu::Screen>>) {
    if !keys.just_pressed(KeyCode::F10) {
        return;
    }
    commands.queue(|world: &mut World| crate::rules::write_report_world(world)); // `--rule-report`, before the script is removed
    for e in &old {
        commands.entity(e).despawn();
    }
    commands.remove_resource::<crate::rules::BattleScript>();
    commands.remove_resource::<campaign::CampaignRun>();
    commands.remove_resource::<Battle>();
    commands.insert_resource(ship::Fleets::default());
    commands.queue(|world: &mut World| {
        world.resource_mut::<Orbit>().focus = None;
    });
    next.set(menu::Screen::Main);
}

/// A fresh scenario must not inherit pause from the battle it replaces; keep the chosen game speed.
pub fn reset_fleets(world: &mut World) {
    world.remove_resource::<crate::rules::BattleScript>();
    world.remove_resource::<campaign::CampaignRun>();
    world.remove_resource::<Battle>();
    world.insert_resource(ship::Fleets::default());
    world.insert_resource(crate::environment::Sensors::default());
    if let Some(mut orbit) = world.get_resource_mut::<Orbit>() {
        orbit.focus = None;
    }
    world.insert_resource(crate::combat::ArmedBank::default());
    world.insert_resource(panels::ChatLog::default());
    if let Some(mut hud) = world.get_resource_mut::<panels::FleetHud>() {
        *hud = default();
    }
    if let Some(menu) = world.get_resource::<options_menu::OptionsMenu>() {
        menu.reset();
    }
    if let Some(mut request) = world.get_resource_mut::<options_menu::BarMenuRequest>() {
        request.0 = None;
    }
}
pub fn resume_scenario(world: &mut World) {
    reset_fleets(world);
    world.resource_mut::<Time<Virtual>>().unpause();
}

/// Dev cheats: H hurts the player ship, K destroys all enemies, J destroys the player. Test scripts live in `scenario/script.rs`.
pub fn debug_kill(keys: Res<ButtonInput<KeyCode>>, cfg: Res<Config>, mut ships: Query<(&Ship, &mut Health), Without<lifeboats::Lifeboat>>) {
    // Cheat keys only in debug builds or scripted runs, so a stray H/J/K never ends a real game.
    let keys_on = cfg!(debug_assertions) || cfg.script.is_some();
    let pressed = |k| keys_on && keys.just_pressed(k);
    apply_kills(&mut ships, pressed(KeyCode::KeyH), pressed(KeyCode::KeyK), pressed(KeyCode::KeyJ));
}

/// A dev kill stands in for a combat death: `combat::deaths` reports it and breaks the hull up. `hurt` damages the player's ship and
/// destroys its stern (shows the Damage_ swap mesh).
fn apply_kills(ships: &mut Query<(&Ship, &mut Health), Without<lifeboats::Lifeboat>>, hurt: bool, kill_enemies: bool, kill_player: bool) {
    for (ship, mut h) in ships {
        if hurt && ship.side == Side::Player {
            for hp in h.sections.iter_mut() {
                *hp *= 0.35;
            }
            h.sections[1] = 0.0;
        }
        if (ship.side != Side::Player && kill_enemies) || (ship.side == Side::Player && kill_player) {
            h.core = 0.0;
        }
    }
}

/// Set by the developer console's `restart`: the same as pressing R.
#[derive(Resource, Default)]
pub struct RestartRequest(pub bool);

/// A request to start the campaign's next mission (the Game Summary's next arrow, or the end of a battle without a summary), taken
/// by `restart` once the battle runs again.
#[derive(Resource, Default)]
pub struct NextMission(pub bool);

/// The campaign's next mission after this battle: a won battle of a campaign run whose mission has a next one (`campaign::next`).
pub fn next_mission(run: Option<&campaign::CampaignRun>, outcome: Outcome) -> Option<String> {
    run.filter(|_| outcome == Outcome::Victory).and_then(|r| campaign::next(&r.mission))
}

/// The respawned scenario is a fresh battle for the console: no cheats used, `god` off (the new script is vulnerable again).
/// The developer view survives a restart of the same mission (`show` overlays are rebuilt) but not a different mission.
fn reset_console_state(cheats: &mut crate::rules::console::Cheats, dev: &mut crate::rules::console::DevView, new_mission: bool) {
    *cheats = Default::default();
    if new_mission {
        dev.reset();
    }
}

pub fn restart(
    mut request: Option<ResMut<RestartRequest>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    fxl: Res<fx::FxLib>,
    mut cfg: ResMut<Config>,
    mut cheats: ResMut<crate::rules::console::Cheats>,
    mut dev: ResMut<crate::rules::console::DevView>,
    (outcome, run, mut next_asked): (Res<Outcome>, Option<Res<campaign::CampaignRun>>, ResMut<NextMission>),
    shapes: Res<collision::Shapes>,
    asteroids: Res<data::AsteroidDefs>,
    old: Query<Entity, Or<(With<Scenario>, With<Transient>)>>,
    loading: Option<Res<crate::loading::Loading>>,
    players: Option<Res<crate::commands::Players>>,
) {
    // Not in a match (#369 phase 3 F): a restart on one machine would leave the others in the old battle. The menu's request is dropped.
    if players.is_some_and(|p| p.is_match()) {
        if let Some(r) = request.as_mut() {
            r.0 = false;
        }
        return;
    }
    // Not while the restarted battle loads: the frame count stands still then, and frame 400 would restart it again.
    let scripted = cfg.script == Some(crate::smoke::Script::Restart) && cfg.frame == 400 && loading.is_none();
    // N after a won mission, or the Game Summary's next arrow, continues the campaign.
    let next_key = keys.just_pressed(KeyCode::KeyN) || std::mem::take(&mut next_asked.0);
    let next = next_mission(run.as_deref(), *outcome).filter(|_| next_key);
    let asked = request.as_mut().is_some_and(|r| std::mem::take(&mut r.0));
    if !keys.just_pressed(KeyCode::KeyR) && !scripted && !asked && next.is_none() {
        return;
    }
    let new_mission = next.is_some();
    if new_mission {
        // `--ship` play-tests the one mission it was given with.
        (cfg.map, cfg.mission_ship) = (next, None);
    }
    cfg.ended = None;
    reset_console_state(&mut cheats, &mut dev, new_mission);
    for e in &old {
        commands.entity(e).despawn();
    }
    // Quality (and, later, comfort) was chosen in this battle: the rebuilt one reads it before the next frame's camera.
    commands.queue(|world: &mut World| crate::render::on_battle(world));
    spawn_scenario(&mut commands, &assets, &lib, &fxl, &shapes, &asteroids, &cfg);
}

/// The battle lifecycle: outcome and map-lighting state, entering and leaving a battle.
pub fn plugin(app: &mut App) {
    app.insert_resource(Outcome::Playing)
        .init_resource::<EndMessage>()
        .init_resource::<EndLine>()
        .init_resource::<EndSummary>()
        .init_resource::<NextMission>()
        .init_resource::<MapLighting>()
        .add_systems(Update, apply_lighting.run_if(resource_changed::<MapLighting>))
        .add_systems(Update, try_weapon::open_fire.in_set(crate::battle::BattleActive))
        .add_systems(OnEnter(menu::Screen::Battle), enter_battle)
        .add_systems(OnExit(menu::Screen::Battle), (reset_fleets, despawn_battle).chain());
}

/// Leaving the battle screen ends the battle: whatever of it is still there goes. The ways out (Quit to Menu, a network dialog's OK,
/// F10) despawn the battle's entities during the frame, and the HUD's build systems, which run while the screen is still the battle,
/// could spawn their roots again in that same frame; those then stayed on the menus, the message layer's "Game Lost!  Exiting..."
/// among them (#833: seen after the first internet match).
pub fn despawn_battle(mut commands: Commands, old: Query<Entity, Or<(With<Scenario>, With<Transient>)>>) {
    for e in &old {
        commands.entity(e).try_despawn();
    }
}

#[cfg(test)]
mod tests;

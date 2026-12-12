//! Cloaking (docs/re/cloaking.md): the Procyon submersible's cloak, ordered from the right-click menu (CLOAK_START/STOP), by the
//! rules ('Set Group/Unit Cloak State', mission 12) or by its own AI. Four states (off, cloaking, fully cloaked, decloaking) with
//! a 5 s fade each way and a 5 s idle gate before the next start; viewers see the hull at `1 - level`, or at no less than a third
//! when their side is in the ship's list of who knows it. The list is filled only when a torpedo launcher fires while the ship is
//! fully cloaked (`Cloak::torpedo_fired`, called by gunnery in firing order): mutual allies, its own side included, are added at once,
//! every other side by a lookout's draw; a new cloak prunes it to mutual allies, so a new cloaker is hidden even from its owner until
//! its first torpedo. A gravity well, a net or a blast on a section decloaks it; the hull sinks 3.65 while the level changes.
use std::collections::HashMap;

use bevy::prelude::*;

use crate::alliance::{Alliances, Party};
use crate::audio::Sfx;
use crate::combat::{Health, Hit, Library, Splashed};
use crate::environment::ScanFactor;
use crate::ship::{Fleets, ThinkClock};
use crate::{PlayerShip, Ship, Side};

/// Seconds a cloak takes to close, and the idle time after creation or a finished decloak before it may start again.
pub const FADE: f32 = 5.0;
const IDLE_GATE: f32 = 5.0;
/// Speed and thrust fall to `1 - SLOWING` at full cloak.
const SLOWING: f32 = 0.6;
/// Opacity a team that knows a cloaked ship still sees, as a floor.
const KNOWN_FLOOR: f32 = 0.33;
/// A watcher within this share of its own scan range (sight x lookout factor) of a torpedo-firing cloaked ship may spot it.
const DETECT_REACH: f32 = 0.5;
/// How deep the hull sinks (game units) while the cloak closes; the original's decloak always ramps over `FADE` seconds.
const DIVE: f32 = 3.65;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    Off,
    Cloaking,
    Full,
    Decloaking,
}

#[derive(Component)]
pub struct Cloak {
    pub state: State,
    /// Seconds in the current state.
    elapsed: f32,
    /// Seconds the decloak takes: the time already spent cloaking for a stop during cloaking, else `FADE`.
    length: f32,
    /// Seconds since the ship was created or last finished decloaking.
    idle: f32,
    /// The rules' 'AI Can Override' (stored whatever the rule says; the default lets every computer sub cloak by itself).
    pub ai_modify: bool,
    /// The sides that know the ship: filled only when a torpedo launcher fires while fully cloaked (`torpedo_fired`), pruned to the
    /// owner's mutual allies when a cloak starts, never shrunk otherwise.
    pub knows: Vec<Side>,
    /// The ship's think clock, which runs the computer's cloak routine (`ai`); started at the ship's first tick.
    think: Option<ThinkClock>,
    // Presentation.
    shown: Option<Entity>,
    sound: Option<Entity>,
    seen_state: State,
}
impl Default for Cloak {
    fn default() -> Self {
        Cloak { state: State::Off, elapsed: 0.0, length: FADE, idle: 0.0, ai_modify: true, knows: vec![], think: None, shown: None, sound: None, seen_state: State::Off }
    }
}
impl Cloak {
    /// A ship that begins the battle fully cloaked (smokes), or plain.
    pub fn new(cloaked: bool) -> Self {
        Cloak { state: if cloaked { State::Full } else { State::Off }, idle: IDLE_GATE, seen_state: if cloaked { State::Full } else { State::Off }, ..default() }
    }
    /// 0 visible .. 1 fully cloaked. A decloak starts from 1 whenever it was ordered and falls to 0 over its length.
    pub fn level(&self) -> f32 {
        match self.state {
            State::Off => 0.0,
            State::Cloaking => (self.elapsed / FADE).min(1.0),
            State::Full => 1.0,
            State::Decloaking => (1.0 - self.elapsed / self.length.max(1e-3)).max(0.0),
        }
    }
    pub fn can_start(&self) -> bool {
        self.state == State::Off && self.idle >= IDLE_GATE
    }
    /// The menu shows Start in off and decloaking, Stop in cloaking and fully cloaked.
    pub fn stop_shown(&self) -> bool {
        matches!(self.state, State::Cloaking | State::Full)
    }
    /// The order to cloak; false when it is not allowed now. The list keeps only the sides mutually allied with the ship's `side`
    /// now (its own side is not added: it learns of the ship again with its first torpedo).
    pub fn start(&mut self, side: Side, table: &Alliances) -> bool {
        if !self.can_start() {
            return false;
        }
        (self.state, self.elapsed) = (State::Cloaking, 0.0);
        self.knows.retain(|t| mutual(table, *t, side));
        true
    }
    /// A start (`on`) or stop order, from the menu, the rules or the AI: each only through its own gate.
    pub fn order(&mut self, on: bool, side: Side, table: &Alliances) -> bool {
        if on { self.start(side, table) } else { self.stop() }
    }
    /// `team` is in the list of sides that know the ship. Every target scan (captains, gunners, HUD lists) asks this, or
    /// `hidden_from`, about a cloaked ship.
    pub fn known(&self, team: Side) -> bool {
        self.knows.contains(&team)
    }
    /// The order to decloak: accepted while cloaking or fully cloaked. The level jumps to 1 and falls over the time already spent
    /// cloaking (a stop during cloaking), else over `FADE`.
    pub fn stop(&mut self) -> bool {
        if !self.stop_shown() {
            return false;
        }
        self.length = if self.state == State::Cloaking { self.elapsed } else { FADE };
        (self.state, self.elapsed) = (State::Decloaking, 0.0);
        true
    }
    /// How opaque the hull is to a viewer of `team`.
    pub fn alpha_for(&self, team: Side) -> f32 {
        let open = 1.0 - self.level();
        if self.known(team) { KNOWN_FLOOR + (1.0 - KNOWN_FLOOR) * open } else { open }
    }
    /// Fully gone to a viewer of `team` (cursor picking, labels, contacts and every target scan skip it).
    pub fn hidden_from(&self, team: Side) -> bool {
        self.state == State::Full && !self.known(team)
    }
    /// Guns that cannot fire while cloaked hold (no tracking, no fire) from the first moment of cloaking until the decloak is over.
    pub fn holds_fire(&self) -> bool {
        self.state != State::Off
    }
    /// Height of the hull while the level changes (negative: sunk); none when the ship is not moving through a cloak or decloak.
    /// Retail quirk kept: the decloak ramp always takes the constant `FADE`, even after a shortened decloak.
    pub fn dive(&self) -> Option<f32> {
        match self.state {
            State::Cloaking => Some(-DIVE * self.level()),
            State::Decloaking => Some(-DIVE * (1.0 - self.elapsed / FADE).clamp(0.0, 1.0)),
            _ => None,
        }
    }
    /// Speed and thrust multiplier.
    pub fn speed_factor(&self) -> f32 {
        1.0 - SLOWING * self.level()
    }
    /// A torpedo launcher of this ship (of side `owner`, at `at`) fired and its shells are out. Only while fully cloaked: each side of
    /// `observers` not yet in the list is added at once when it is mutually allied with the owner; otherwise its ships are walked in
    /// order, each within its reach of the ship taking one `draw` in [0, 1), and the side is added when the draw is below the ship's
    /// chance (the walk of that side ends at its first success). No alive or visibility test: a sinking ship draws until it is
    /// removed. `observers` lists every ship, side by side in player order and ship by ship within a side.
    pub fn torpedo_fired(&mut self, owner: Side, at: Vec3, observers: &[Observer], table: &Alliances, mut draw: impl FnMut() -> f32) {
        if self.state != State::Full {
            return;
        }
        let mut sides: Vec<Side> = observers.iter().map(|o| o.side).collect();
        sides.dedup();
        for side in sides {
            if self.known(side) {
                continue;
            }
            if mutual(table, side, owner) || observers.iter().filter(|o| o.side == side).any(|o| o.at.distance(at) < o.reach && draw() < o.chance) {
                self.knows.push(side);
            }
        }
    }
}

/// Two sides mutually allied for the cloak (each counts the other an ally; a side with itself). PROVISIONAL: NO PLAYER's side counts
/// only by its offers here, not as every side's ally (`Alliances::allied`): the original's test reads the alliance value both ways.
fn mutual(table: &Alliances, a: Side, b: Side) -> bool {
    table.offered(a, b) && table.offered(b, a)
}

/// One ship as a watcher of a torpedo-firing cloaked ship (`Cloak::torpedo_fired`).
#[derive(Clone, Copy, Debug)]
pub struct Observer {
    pub side: Side,
    pub at: Vec3,
    /// Half its scan range (class sight x lookout factor).
    pub reach: f32,
    /// Its lookouts' chance (lookout factor - 1, 0 ..= 0.5: `crew_arms::CrewPosts::spotting_chance`).
    pub chance: f32,
}
impl Observer {
    /// `sight`: the ship's scan range; `chance`: its lookouts' (0 for a ship without crew posts).
    pub fn new(side: Side, at: Vec3, sight: f32, chance: f32) -> Self {
        Observer { side, at, reach: DETECT_REACH * sight, chance }
    }
}

/// Every ship as an observer, in player order (side number; PROVISIONAL: the original's player list order is taken to be the side
/// order) and, within a side, in `ships`' order (the caller's spawn order).
pub fn observers(ships: impl Iterator<Item = Observer>) -> Vec<Observer> {
    let mut out: Vec<Observer> = ships.collect();
    out.sort_by_key(|o| o.side.0);
    out
}

/// The rules' 'Set Group/Unit Cloak State' on one ship: 'AI Can Override' is stored whatever happens, TRUE orders a start and FALSE a
/// stop, each only through its gate (so a TRUE at world start, inside the 5 s idle gate, does nothing). Only cloakable ships are
/// touched; one whose keeper `attach` has not added yet gets the keeper it would get (idle from zero), never a cloak of its own.
pub fn rule_order(w: &mut World, e: Entity, on: bool, ai_override: bool) {
    let Some(side) = w.get::<Ship>(e).map(|s| s.side) else { return };
    if w.get::<Cloak>(e).is_none() {
        let cloakable = w.get::<Ship>(e).zip(w.get_resource::<Library>()).is_some_and(|(s, lib)| lib.classes.get(s.class).is_some_and(|c| c.cloakable));
        if !cloakable {
            return;
        }
        w.entity_mut(e).insert(Cloak::default());
    }
    let table = w.get_resource::<Alliances>().cloned().unwrap_or_default();
    if let Some(mut c) = w.get_mut::<Cloak>(e) {
        c.ai_modify = ai_override;
        c.order(on, side, &table);
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(FixedUpdate, (attach, advance, ai, slow).chain().in_set(crate::battle::Step::Cloak).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(Update, (present, fade).chain().run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(Update, cloak_smoke.before(present).run_if(in_state(crate::menu::Screen::Battle)));
}

/// Every cloakable hull carries the keeper from the start (retail: each ship has one).
fn attach(mut commands: Commands, lib: Res<Library>, new: Query<(Entity, &Ship), (Added<Ship>, Without<Cloak>)>) {
    for (e, ship) in &new {
        if lib.classes[ship.class].cloakable {
            commands.entity(e).insert(Cloak::default());
        }
    }
}

fn advance(
    time: Res<Time>,
    mut splashes: MessageReader<Splashed>,
    mut ships: Query<(Entity, &mut Cloak, &mut Transform, &Health)>,
    mut slots: Query<&mut crate::ship::TargetSlot>,
) {
    let dt = time.delta_secs();
    let splashed: Vec<Entity> = splashes.read().map(|s| s.0).collect();
    let mut gone = Vec::new();
    for (e, mut c, mut tf, health) in &mut ships {
        c.idle += dt;
        c.elapsed += dt;
        if health.destroyed || splashed.contains(&e) {
            c.stop();
        }
        match c.state {
            State::Cloaking if c.elapsed >= FADE => {
                (c.state, c.elapsed) = (State::Full, 0.0);
                gone.push(e);
            }
            State::Decloaking if c.elapsed >= c.length => (c.state, c.elapsed, c.idle) = (State::Off, 0.0, 0.0),
            _ => {}
        }
        // The hull sinks while the level changes and keeps its last height afterwards (a stopped decloak leaves it part sunk until the
        // next cloak overwrites it, as the original does).
        if let Some(y) = c.dive() {
            tf.translation.y = y;
        }
    }
    if !gone.is_empty() {
        for mut slot in &mut slots {
            drop_cloaked(&mut slot, &gone);
        }
    }
}

/// The moment a ship is fully cloaked, every ship holding it as target drops it, an ordered target included and whether or not its
/// team knows the ship is there; the guns follow the slot, so theirs go too. A captain picks it again only once its team knows it
/// (the scan skips it otherwise), and a computer sub that nobody targets stays down (`ai`).
fn drop_cloaked(slot: &mut crate::ship::TargetSlot, gone: &[Entity]) {
    if slot.target().is_some_and(|t| gone.contains(&t)) {
        slot.0 = None;
    }
}

/// Whether some bank's first live gun (in mount order: `(bank, live, may fire cloaked)` per mount) is free to fire: out of the cloak
/// every gun is; from the first moment of cloaking until the decloak is over only one that may fire while cloaked.
fn bank_free(holds_fire: bool, mounts: impl Iterator<Item = (usize, bool, bool)>) -> bool {
    let mut banks = Vec::new();
    for (bank, live, cloak_fire) in mounts {
        if !live || banks.contains(&bank) {
            continue;
        }
        banks.push(bank);
        if !holds_fire || cloak_fire {
            return true;
        }
    }
    false
}

/// What the computer's cloak routine orders: `Some(false)` a stop when a contact's hull overlaps this one (`overlap`), when no
/// candidate is left, or when fully cloaked and a candidate holds this ship as its target; otherwise `Some(true)` a start when a bank's
/// first live gun is free (`bank_free`); else nothing.
fn sub_order(full: bool, overlap: bool, candidates: bool, targeted: bool, free: bool) -> Option<bool> {
    if overlap || !candidates || (full && targeted) { Some(false) } else { free.then_some(true) }
}

/// Computer submarines, on the ship's think (`ship::ThinkClock`: every 0.5 s, the first one period plus 0.05 s x (spawn number mod
/// 10) after its first tick); not the humans' ships, and not when the rules cleared 'AI Can Override'. Contacts: the ships in scan
/// range but itself and those the relation test finds no enemy (allies, lifeboats, NO PLAYER: `Alliances::hostile`, #940). A contact whose hull overlaps this one decloaks it (the original's "within 1.5 x
/// range" reads a field that is about zero). Candidates: contacts that are not script-hidden, abandoned, destroyed or fully cloaked
/// and unknown to this side. Then `sub_order`. PROVISIONAL: "in scan range" is the centre distance below sight x lookout factor, and
/// "inactive" / "disabled" are read as script-hidden / abandoned.
fn ai(
    time: Res<Time>,
    lib: Res<Library>,
    fleets: Res<Fleets>,
    targets: Query<&crate::ship::TargetSlot>,
    mut ships: Query<(Entity, &mut Cloak, &Ship, &Transform, &Health, Option<&crate::combat::GunStates>, Has<crate::commands::Commander>, Option<&ScanFactor>)>,
    others: Query<(Entity, &Ship, &Transform, &Health, Option<&crate::campaign::MissionShip>, Has<crate::lifeboats::Abandoned>)>,
    table: crate::alliance::Hostility,
    (members, players, spawn_order): (Query<&crate::ship::FleetMember>, Option<Res<crate::commands::Players>>, Query<&crate::scenario::SpawnIndex>),
) {
    let now = time.elapsed_secs();
    // Who is fully cloaked, and who knows them, as the tick began: one ship's order does not change another's view this tick.
    let full: HashMap<Entity, Vec<Side>> = ships.iter().filter(|s| s.1.state == State::Full).map(|s| (s.0, s.1.knows.clone())).collect();
    for (e, mut c, ship, tf, health, guns, primary, scan) in &mut ships {
        let key = crate::scenario::SpawnIndex::of(&spawn_order, e);
        if c.think.get_or_insert_with(|| ThinkClock::new(now, key.0 as usize)).due(now).is_none() {
            continue;
        }
        // Not a human's ship: any human player's fleet, judged alike on every machine of a match (this machine's own fleet alone, as
        // before, cloaked another player's subs here and not on their machine: #750 phase 5 L found the desync).
        let human = crate::ship::is_human_ship(ship.side, members.get(e).ok(), players.as_deref(), Some(&fleets));
        if !c.ai_modify || primary || health.destroyed || human {
            continue;
        }
        let class = &lib.classes[ship.class];
        let scan_range = class.sight * scan.map_or(1.0, |s| s.0);
        let hull = (tf.transform_point(class.sphere.0), class.sphere.1 * tf.scale.abs().max_element());
        let contacts: Vec<_> = others
            .iter()
            .filter(|(o, s, otf, ..)| *o != e && table.hostile(Party::ship(s, &lib), Party::ship(ship, &lib)) && otf.translation.distance(tf.translation) < scan_range)
            .collect();
        let overlap = contacts.iter().any(|(_, s, otf, ..)| {
            let oc = &lib.classes[s.class];
            crate::lifeboats::surface_distance(hull, (otf.transform_point(oc.sphere.0), oc.sphere.1 * otf.scale.abs().max_element())) < 0.0
        });
        let candidates: Vec<Entity> = contacts
            .iter()
            .filter(|(o, _, _, h, m, abandoned)| !h.destroyed && !abandoned && m.is_none_or(|m| m.visible) && full.get(o).is_none_or(|knows| knows.contains(&ship.side)))
            .map(|c| c.0)
            .collect();
        let targeted = candidates.iter().any(|h| targets.get(*h).is_ok_and(|t| t.target() == Some(e)));
        let free = guns.is_some_and(|g| {
            bank_free(
                c.holds_fire(),
                class.mounts.iter().enumerate().map(|(i, m)| (m.bank, m.parent.is_none_or(|p| health.sections[p] > 0.0), lib.guns.get(g.gun(i)).is_some_and(|d| d.cloak_fire))),
            )
        });
        if let Some(on) = sub_order(c.state == State::Full, overlap, !candidates.is_empty(), targeted, free) {
            c.order(on, ship.side, &table);
        }
    }
}
/// Speed and thrust fall with the level; the nets' factor is where the ship's speed multipliers meet, so the cloak's rides there.
fn slow(mut ships: Query<(&Cloak, &mut Ship), Without<crate::combat::Netted>>) {
    for (c, mut ship) in &mut ships {
        ship.net = c.speed_factor();
    }
}

/// --script cloak (with `--ship Ship_Procyon_Submersible`): the command ship starts a cloak at frame 10 and stops it at frame 600, so
/// a screenshot mid-fade (`--shot-frame 150`) and a late one (`--late-frame 400`, fully cloaked) show the hull alpha, the bubble and the
/// periscope trail. Its own side is put in the list at the start, as after a first torpedo: a new cloaker is otherwise gone for its
/// owner at full cloak, effects and all.
fn cloak_smoke(world: &mut World) {
    let cfg = world.resource::<crate::Config>();
    if cfg.script != Some(crate::smoke::Script::Cloak) || ![10, 600].contains(&cfg.frame) {
        return;
    }
    let frame = cfg.frame;
    let Ok(me) = world.query_filtered::<Entity, With<PlayerShip>>().single(world) else { return };
    let side = world.get::<Ship>(me).map_or(Side::Player, |s| s.side);
    let mut keeper = world.entity_mut(me).take::<Cloak>().unwrap_or_default();
    keeper.idle = IDLE_GATE;
    if frame == 10 {
        assert!(keeper.start(side, crate::alliance::empty()), "cloak smoke: the start was refused");
        keeper.knows.push(side);
    } else {
        assert!(keeper.stop(), "cloak smoke: the stop was refused");
    }
    world.entity_mut(me).insert(keeper);
}

#[derive(Component)]
struct Faded {
    /// Mesh entity and the material it came with.
    originals: HashMap<Entity, Handle<StandardMaterial>>,
    clones: HashMap<Entity, Handle<StandardMaterial>>,
}

/// Sounds and effects at each state change, the periscope trail while fully cloaked, and `Cloaked_Impact` on hits.
fn present(
    mut commands: Commands,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    fxl: Option<Res<crate::fx::FxLib>>,
    mut hits: MessageReader<Hit>,
    mut ships: Query<(Entity, &mut Cloak, &Ship, &Transform)>,
    mut sfx: MessageWriter<Sfx>,
) {
    let struck: Vec<Entity> = hits.read().map(|h| h.victim).collect();
    for (e, mut c, ship, tf) in &mut ships {
        let points = lib.classes[ship.class].cloak_points;
        let at = |i: usize| points.map_or(Transform::default(), |p| Transform { translation: p[i].0, rotation: p[i].1, ..default() });
        let (was, now) = (c.seen_state, c.state);
        if was != now {
            c.seen_state = now;
            let (sound, effect, point) = match now {
                State::Cloaking => (Some("IC_Sub_Cloak"), Some("Cloaking"), 0),
                State::Decloaking => (Some("IC_Sub_UnCloak"), Some("DeCloaking"), 0),
                _ => (None, None, 0),
            };
            if let Some(s) = sound {
                sfx.write(Sfx { name: s.into(), at: Some(tf.translation), vol: 1.0, max: 600.0 });
            }
            if let (Some(effect), Some(fxl)) = (effect, fxl.as_deref()) {
                let local = at(point);
                crate::fx::spawn(&mut commands, fxl, effect, Some(e), local, *tf * local, true);
            }
            if let Some(f) = c.shown.take() {
                commands.entity(f).try_despawn(); // the periscope trail ends when the decloak starts
            }
            if let Some(s) = c.sound.take() {
                commands.entity(s).try_despawn();
            }
            if now == State::Full {
                if let Some(fxl) = fxl.as_deref() {
                    let local = at(1);
                    c.shown = crate::fx::spawn(&mut commands, fxl, "FullyCloaked", Some(e), local, *tf * local, false);
                }
                c.sound = Some(
                    commands
                        .spawn((
                            ChildOf(e),
                            AudioPlayer::new(assets.load(crate::audio::sound("IC_Sub_CloakingLoop"))),
                            PlaybackSettings::LOOP.with_volume(bevy::audio::Volume::Linear(0.3 * crate::menu::volume(crate::menu::Setting::Effects))),
                        ))
                        .id(),
                );
            }
        }
        if now == State::Full
            && struck.contains(&e)
            && let Some(fxl) = fxl.as_deref()
        {
            let local = at(0);
            crate::fx::spawn(&mut commands, fxl, "Cloaked_Impact", Some(e), local, *tf * local, true);
        }
    }
}

/// The opacity of a ship's materials: every material of the ship's scene is cloned and faded while its opacity is below one, and put
/// back when it is not. The hull is faded by the cloak's level for the local player's team (a ship the player's team does not know
/// disappears at full cloak), and a sail mesh of the ship the camera follows is faded by `sail_fade::SailOpacity` as well, the two
/// multiplied.
fn fade(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ships: Query<
        (Entity, Option<&Cloak>, Option<&crate::sail_fade::SailOpacity>, &mut Visibility, Option<&mut Faded>, Option<&crate::campaign::MissionShip>),
        Or<(With<Cloak>, With<crate::sail_fade::SailOpacity>, With<Faded>)>,
    >,
    children: Query<&Children>,
    (mut meshes, sails, table): (Query<&mut MeshMaterial3d<StandardMaterial>>, Query<(), With<crate::sail_sides::Sail>>, crate::alliance::Viewer),
) {
    for (e, cloak, sail, mut vis, faded, ms) in &mut ships {
        let hull = cloak.map_or(1.0, |c| {
            let script_visible = ms.is_none_or(|m| m.visible);
            vis.set_if_neq(if !script_visible || c.hidden_from(table.side()) { Visibility::Hidden } else { Visibility::Inherited });
            c.alpha_for(table.side())
        });
        let sail = sail.map_or(1.0, |s| s.0);
        if hull >= 1.0 && sail >= 1.0 {
            if let Some(f) = faded {
                for (m, original) in &f.originals {
                    if let Ok(mut mat) = meshes.get_mut(*m) {
                        mat.0 = original.clone();
                    }
                }
                commands.entity(e).remove::<Faded>();
            }
            continue;
        }
        let mut f = faded;
        let mut fresh = Faded { originals: HashMap::new(), clones: HashMap::new() };
        let state = f.as_deref_mut().unwrap_or(&mut fresh);
        for d in children.iter_descendants(e) {
            let Ok(mut mat) = meshes.get_mut(d) else { continue };
            let alpha = if sails.contains(d) { hull * sail } else { hull };
            if alpha >= 1.0 {
                // this mesh is solid (a hull mesh while only the sails fade): it gets its own material back
                if let Some(original) = state.originals.remove(&d) {
                    state.clones.remove(&d);
                    mat.0 = original;
                }
                continue;
            }
            if !state.clones.contains_key(&d) {
                let Some(copy) = materials.get(&mat.0).cloned() else { continue };
                state.originals.insert(d, mat.0.clone());
                state.clones.insert(d, materials.add(copy));
            }
            let clone = state.clones[&d].clone();
            if mat.0 != clone {
                mat.0 = clone.clone();
            }
            if let Some(mut m) = materials.get_mut(&clone) {
                m.alpha_mode = AlphaMode::Blend;
                m.base_color.set_alpha(alpha);
                // the focused ship's see-through sails are drawn last, after their depth-only copies (`sail_fade::SAILS_LAST`)
                m.depth_bias = if sail < 1.0 && sails.contains(d) { crate::sail_fade::SAILS_LAST } else { 0.0 };
            }
        }
        if f.is_none() {
            commands.entity(e).insert(fresh);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alliance::empty as e;

    #[test]
    fn a_ship_going_fully_cloaked_is_dropped_by_everyone_holding_it() {
        let (sub, other) = (Entity::from_bits(7), Entity::from_bits(8));
        let mut ordered = crate::ship::TargetSlot::order(Some(sub), None);
        let mut elsewhere = crate::ship::TargetSlot::order(Some(other), None);
        drop_cloaked(&mut ordered, &[sub]);
        drop_cloaked(&mut elsewhere, &[sub]);
        assert_eq!(ordered.target(), None, "an ordered target is dropped too");
        assert_eq!(elsewhere.target(), Some(other));
    }

    /// A stop at 2 s of cloaking: the level reads 1.0, then 0.5 one second later and 0 two seconds later (over the time spent).
    #[test]
    fn a_stop_at_two_seconds_of_cloaking_jumps_to_full_and_falls_over_the_two_seconds_spent() {
        let mut c = Cloak { idle: IDLE_GATE, ..default() };
        assert!(c.start(Side::Enemy, e()) && c.state == State::Cloaking);
        c.elapsed = 2.0;
        assert!((c.level() - 0.4).abs() < 1e-6);
        assert!(c.stop());
        assert_eq!((c.state, c.level()), (State::Decloaking, 1.0));
        c.elapsed = 1.0;
        assert!((c.level() - 0.5).abs() < 1e-6);
        c.elapsed = 2.0;
        assert_eq!(c.level(), 0.0);
        assert!(!c.can_start(), "start is refused while decloaking");
    }

    /// A start is refused inside the first 5 s after the ship's creation and accepted after; a finished decloak starts the 5 s again.
    #[test]
    fn a_start_is_refused_inside_the_first_five_seconds_after_creation_and_accepted_after() {
        let mut app = App::new();
        app.init_resource::<Time>().add_message::<Splashed>().add_systems(Update, advance);
        let sub = app.world_mut().spawn((Cloak::default(), Transform::default(), Health::new(&crate::fixed_tests::synthetic_class()))).id();
        let tick = |app: &mut App, secs: f32| {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(secs));
            app.update();
        };
        let start = |app: &mut App| app.world_mut().get_mut::<Cloak>(sub).unwrap().start(Side::Enemy, e());
        tick(&mut app, 4.9);
        assert!(!start(&mut app), "4.9 s after creation");
        tick(&mut app, 0.1);
        assert!(start(&mut app), "5 s after creation");
        tick(&mut app, 1.0);
        assert!(app.world_mut().get_mut::<Cloak>(sub).unwrap().stop());
        tick(&mut app, 1.0);
        assert_eq!(app.world().get::<Cloak>(sub).unwrap().state, State::Off, "the decloak took the 1 s spent cloaking");
        assert!(!start(&mut app), "the idle gate starts again at the decloak's end");
    }

    #[test]
    fn viewers_see_the_hull_at_the_inverse_level_or_a_third_when_their_side_is_in_the_list() {
        let mut c = Cloak::new(true);
        c.knows = vec![Side::Player];
        assert_eq!(c.alpha_for(Side::Player), KNOWN_FLOOR);
        assert_eq!(c.alpha_for(Side::Enemy), 0.0);
        assert!(c.hidden_from(Side::Enemy) && !c.hidden_from(Side::Player));
        c.state = State::Cloaking;
        c.elapsed = 2.5;
        assert_eq!(c.alpha_for(Side::Enemy), 0.5);
        assert!(!c.hidden_from(Side::Enemy), "only a fully cloaked ship drops out of every list");
        assert!(c.holds_fire() && (c.speed_factor() - 0.7).abs() < 1e-6);
    }

    #[test]
    fn stop_is_only_accepted_while_cloaking_or_fully_cloaked() {
        let mut c = Cloak::default();
        assert!(!c.stop() && !c.stop_shown());
        c.state = State::Full;
        assert!(c.stop() && c.state == State::Decloaking && c.length == FADE);
        assert!(!c.stop());
    }

    #[test]
    fn the_hull_sinks_with_the_level_and_a_stopped_decloak_ramps_over_the_full_five_seconds() {
        let mut c = Cloak { idle: IDLE_GATE, ..default() };
        assert_eq!(c.dive(), None);
        c.start(Side::Enemy, e());
        c.elapsed = 2.0;
        assert!((c.dive().unwrap() + DIVE * 0.4).abs() < 1e-5);
        // Retail quirk: stopping at 2 s jumps to the full dive, then climbs back at 1/5 per second.
        c.stop();
        assert_eq!(c.dive(), Some(-DIVE));
        c.elapsed = 2.0;
        assert!((c.dive().unwrap() + DIVE * 0.6).abs() < 1e-5);
        c.state = State::Full;
        assert_eq!(c.dive(), None, "a fully cloaked ship keeps its height");
    }

    /// The cloak routine's gun test looks at each bank's first live gun only: out of the cloak any such gun is free, from cloaking on
    /// only one that may fire cloaked.
    #[test]
    fn the_sub_routine_tests_each_banks_first_live_gun() {
        // (bank, live, may fire cloaked) in mount order
        assert!(bank_free(false, [(0, true, false)].into_iter()), "out of the cloak every gun is free");
        assert!(!bank_free(false, std::iter::empty()), "no gun at all");
        assert!(!bank_free(false, [(0, false, true)].into_iter()), "a dead mount is no bank's first live gun");
        assert!(!bank_free(true, [(0, true, false), (1, true, false)].into_iter()), "non-cloak guns are held");
        assert!(bank_free(true, [(0, true, false), (1, true, true)].into_iter()), "bank 1's first live gun is a torpedo launcher");
        assert!(!bank_free(true, [(0, true, false), (0, true, true)].into_iter()), "the torpedo launcher is not bank 0's first live gun");
        assert!(bank_free(true, [(0, false, false), (0, true, true)].into_iter()), "with the first one dead, the launcher is");
    }

    /// The routine's orders: a stop for an overlapping hull, for no candidate, or when fully cloaked and targeted by a candidate; else
    /// a start when a bank's first live gun is free; else nothing.
    #[test]
    fn the_sub_routine_decloaks_with_no_candidate_or_when_targeted_fully_cloaked_and_cloaks_with_a_free_bank() {
        assert_eq!(sub_order(false, false, false, false, true), Some(false), "no candidate");
        assert_eq!(sub_order(true, false, true, true, true), Some(false), "fully cloaked and targeted");
        assert_eq!(sub_order(false, false, true, true, true), Some(true), "targeted but not fully cloaked: cloak");
        assert_eq!(sub_order(false, true, true, false, true), Some(false), "an overlapping hull");
        assert_eq!(sub_order(true, false, true, false, false), None, "no free bank: no order (no flicker)");
    }

    /// The routine runs on the ship's think: the first one period plus 0.05 s x (spawn number mod 10) after the first tick, then every
    /// 0.5 s; a sub with no candidate is ordered out on that think and not before.
    #[test]
    fn the_sub_routine_runs_on_the_ship_think_staggered_by_a_twentieth_of_a_second_per_spawn_number() {
        let mut app = App::new();
        let lib = Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() };
        app.insert_resource(lib).init_resource::<Time>().init_resource::<Fleets>().add_systems(Update, ai);
        let spawn = |app: &mut App, n: u32| {
            let health = Health::new(&crate::fixed_tests::synthetic_class());
            app.world_mut().spawn((Cloak { state: State::Full, ..Cloak::new(true) }, Ship::new(0, Side::Enemy), Transform::default(), health, crate::scenario::SpawnIndex(n))).id()
        };
        let (plain, staggered) = (spawn(&mut app, 10), spawn(&mut app, 13));
        // spawn number 10: no stagger; 13: 0.15 s, then a full 0.5 s period. Ticks of 1/64 s (exact in binary).
        const TICK: f32 = 1.0 / 64.0;
        let mut first = [None, None];
        for tick in 0..60 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(if tick == 0 { 0.0 } else { TICK }));
            app.update();
            for (k, sub) in [plain, staggered].into_iter().enumerate() {
                if first[k].is_none() && app.world().get::<Cloak>(sub).unwrap().state == State::Decloaking {
                    first[k] = Some(tick as f32 * TICK);
                }
            }
        }
        let [Some(plain), Some(staggered)] = first else { panic!("the routine thinks: {first:?}") };
        assert_eq!(plain, 0.5, "the first think, with no candidate, decloaks one period after the first tick");
        assert!((staggered - 0.65).abs() <= TICK, "and 0.15 s later for spawn number 13: {staggered}");
    }

    /// #369 phase 3 A: the fade is drawn for the local player's side. Playing the second human (`Players.local` on `Side(1)`), its own
    /// fully cloaked ship stays drawn at the known floor and the first human's is gone; playing the first, the other way round.
    #[test]
    fn the_cloak_fade_follows_the_local_players_side() {
        use crate::commands::{Player, PlayerId, Players};
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>().add_systems(Update, fade);
        let full = |side| (Cloak { state: State::Full, knows: vec![side], ..default() }, Visibility::Inherited);
        let (first, second) = (app.world_mut().spawn(full(Side::Player)).id(), app.world_mut().spawn(full(Side(1))).id());
        let human = |side| Player { side, human: true };
        let list: std::collections::BTreeMap<_, _> = [(PlayerId(0), human(Side::Player)), (PlayerId(1), human(Side(1)))].into();
        for (local, seen, gone) in [(PlayerId(1), second, first), (PlayerId(0), first, second)] {
            app.insert_resource(Players { list: list.clone(), local, ..Default::default() });
            app.update();
            assert_eq!(*app.world().get::<Visibility>(seen).unwrap(), Visibility::Inherited, "as {local:?}: its own ship stays drawn");
            assert_eq!(*app.world().get::<Visibility>(gone).unwrap(), Visibility::Hidden, "as {local:?}: the other human's is gone");
        }
    }

    /// The focused ship's sails fade through the same copies as the cloak: a ship that cannot cloak still fades its sail meshes, the hull
    /// meshes keep their own material, the cloak's level and the sail opacity multiply on a sail mesh, and everything is put back.
    #[test]
    fn the_sail_opacity_and_the_cloak_level_multiply_on_a_sail_mesh_and_leave_the_hull_alone() {
        use crate::commands::{Player, PlayerId, Players};
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>().add_systems(Update, fade);
        let player = Player { side: Side::Player, human: true };
        app.insert_resource(Players { list: [(PlayerId(0), player)].into(), local: PlayerId(0), ..Default::default() });
        let mut mats = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let (sail_mat, hull_mat) = (mats.add(StandardMaterial::default()), mats.add(StandardMaterial::default()));
        let ship = app.world_mut().spawn((Visibility::Inherited, crate::sail_fade::SailOpacity(0.5))).id();
        let mesh = |app: &mut App, m: &Handle<StandardMaterial>, sail: bool| {
            let e = app.world_mut().spawn((MeshMaterial3d(m.clone()), ChildOf(ship))).id();
            if sail {
                app.world_mut().entity_mut(e).insert(crate::sail_sides::Sail);
            }
            e
        };
        let (sail, hull) = (mesh(&mut app, &sail_mat, true), mesh(&mut app, &hull_mat, false));
        let shown = |app: &App, e: Entity| {
            let id = app.world().get::<MeshMaterial3d<StandardMaterial>>(e).unwrap().0.id();
            (id, app.world().resource::<Assets<StandardMaterial>>().get(id).unwrap().base_color.alpha())
        };
        app.update();
        let (sail_now, hull_now) = (shown(&app, sail), shown(&app, hull));
        assert!(sail_now.0 != sail_mat.id() && sail_now.1 == 0.5, "the sail mesh fades on a ship with no cloak");
        let bias = |app: &App, e: Entity| {
            let id = app.world().get::<MeshMaterial3d<StandardMaterial>>(e).unwrap().0.id();
            app.world().resource::<Assets<StandardMaterial>>().get(id).unwrap().depth_bias
        };
        assert_eq!(bias(&app, sail), crate::sail_fade::SAILS_LAST, "a see-through sail is drawn after the other see-through objects");
        assert_eq!(hull_now.0, hull_mat.id(), "the hull keeps its own material");
        // a fully cloaked ship the local team knows: the hull is at the known floor and the sails at the floor times their opacity
        app.world_mut().entity_mut(ship).insert(Cloak { state: State::Full, knows: vec![Side::Player], ..default() });
        app.update();
        assert!((shown(&app, sail).1 - KNOWN_FLOOR * 0.5).abs() < 1e-6 && (shown(&app, hull).1 - KNOWN_FLOOR).abs() < 1e-6);
        // the focus leaves: the sails and the cloak's hull are put back as they were
        app.world_mut().entity_mut(ship).remove::<crate::sail_fade::SailOpacity>().remove::<Cloak>();
        app.update();
        assert_eq!((shown(&app, sail).0, shown(&app, hull).0), (sail_mat.id(), hull_mat.id()));
        assert!(app.world().get::<Faded>(ship).is_none());
    }

    /// Draws from a fixed list, counting how many were taken.
    fn draws(list: &[f32]) -> (impl FnMut() -> f32 + '_, std::rc::Rc<std::cell::Cell<usize>>) {
        let taken = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = taken.clone();
        (
            move || {
                let i = count.get();
                count.set(i + 1);
                list[i]
            },
            taken,
        )
    }

    /// A new cloaker, fully cloaked, no torpedo fired: its own side sees it at 1 - level = 0 (hidden, even from its owner). After a torpedo
    /// salvo its own side, and a mutual ally, are added at once without a draw: they see it at 0.33.
    #[test]
    fn a_new_cloaker_is_hidden_from_its_own_side_until_its_first_torpedo() {
        let (me, ally) = (Side(1), Side(2));
        let mut table = Alliances::default();
        table.set(me, ally, true);
        let mut c = Cloak { idle: IDLE_GATE, knows: vec![me, ally, Side::Player], ..default() };
        c.start(me, &table);
        assert_eq!(c.knows, vec![me, ally], "a start keeps only the mutual allies' entries");
        let mut c = Cloak { idle: IDLE_GATE, ..default() };
        c.start(me, &table);
        c.state = State::Full;
        assert_eq!(c.alpha_for(me), 0.0, "its own side does not know it");
        assert!(c.hidden_from(me) && c.hidden_from(ally));
        let watchers = observers([Observer::new(me, Vec3::ZERO, 1000.0, 0.5), Observer::new(ally, Vec3::ZERO, 1000.0, 0.5)].into_iter());
        let (draw, taken) = draws(&[]);
        c.torpedo_fired(me, Vec3::ZERO, &watchers, &table, draw);
        assert_eq!(taken.get(), 0, "allies take no draw");
        assert_eq!(c.alpha_for(me), KNOWN_FLOOR);
        assert_eq!(c.alpha_for(ally), KNOWN_FLOOR);
        // A torpedo while still cloaking adds nobody.
        let mut closing = Cloak { state: State::Cloaking, ..default() };
        closing.torpedo_fired(me, Vec3::ZERO, &watchers, &table, || 0.0);
        assert!(closing.knows.is_empty());
    }

    /// An enemy ship inside half its scan range with the chance forced to 0.5: added when the draw is below 0.5, not at 0.5. A second ship
    /// of the same side takes no draw after a success, and does after a failure. A ship outside its reach takes none.
    #[test]
    fn an_enemy_lookout_inside_half_its_scan_range_spots_on_a_draw_below_its_chance() {
        let (me, enemy) = (Side(1), Side(2));
        let at = Vec3::new(0.0, 0.0, 0.0);
        // scan range 200: reach 100; the first ship is 99 off, the second 50, a third 101
        let ships = [Observer::new(enemy, Vec3::X * 99.0, 200.0, 0.5), Observer::new(enemy, Vec3::X * 50.0, 200.0, 0.5)];
        let full = || Cloak { knows: vec![me], ..Cloak::new(true) };
        for (list, known, taken_draws) in [(&[0.4999][..], true, 1), (&[0.5, 0.9][..], false, 2), (&[0.5, 0.1][..], true, 2)] {
            let mut c = full();
            let (draw, taken) = draws(list);
            c.torpedo_fired(me, at, &observers(ships.into_iter()), e(), draw);
            assert_eq!((c.known(enemy), taken.get()), (known, taken_draws), "draws {list:?}");
        }
        let mut c = full();
        let (draw, taken) = draws(&[]);
        c.torpedo_fired(me, at, &[Observer::new(enemy, Vec3::X * 101.0, 200.0, 0.5)], e(), draw);
        assert_eq!((c.known(enemy), taken.get()), (false, 0), "outside half its scan range: no draw");
        // A side in the list already takes no draw; the walk goes player by player, ship by ship.
        let mut c = Cloak { knows: vec![me, enemy], ..Cloak::new(true) };
        let (draw, taken) = draws(&[]);
        c.torpedo_fired(me, at, &observers(ships.into_iter()), e(), draw);
        assert_eq!(taken.get(), 0);
        let third = Side(3);
        let mixed = observers([Observer::new(third, Vec3::X, 200.0, 0.5), Observer::new(enemy, Vec3::X, 200.0, 0.5)].into_iter());
        assert_eq!(mixed.iter().map(|o| o.side).collect::<Vec<_>>(), vec![enemy, third], "in player order");
        let mut c = full();
        let (draw, _) = draws(&[0.9, 0.1]);
        c.torpedo_fired(me, at, &mixed, e(), draw);
        assert_eq!(c.knows, vec![me, third], "the first draw was the enemy's (failed), the second the third side's");
        // NO PLAYER is no mutual ally here: it is not added without a draw.
        let mut c = full();
        c.torpedo_fired(me, at, &[Observer::new(crate::alliance::NEUTRAL, Vec3::X, 200.0, 0.0)], e(), || 0.0);
        assert!(!c.known(crate::alliance::NEUTRAL));
    }

    /// An observer with no lookout, first mate or captain slot has a chance of 0 and is never added, whatever it draws; an unrated
    /// lookout scores 0.075 on a tick with both leadership bonuses, and a rating can lift it to the 0.5 cap at most.
    #[test]
    fn an_observer_with_no_lookout_first_mate_or_captain_slot_is_never_added() {
        let none = crate::crew_arms::CrewPosts(Default::default());
        assert_eq!(none.spotting_chance(&[0; 8], 0.15), 0.0);
        let mut c = Cloak { knows: vec![Side(1)], ..Cloak::new(true) };
        c.torpedo_fired(Side(1), Vec3::ZERO, &[Observer::new(Side(2), Vec3::X, 200.0, none.spotting_chance(&[0; 8], 0.15))], e(), || 0.0);
        assert!(!c.known(Side(2)), "a draw of 0 is not below a chance of 0");
        let mut caps = [0; 8];
        caps[7] = 2;
        let unrated = crate::crew_arms::CrewPosts(std::array::from_fn(|r| if r == 7 { vec!["Nobody_On_Record".into()] } else { vec![] }));
        assert!((unrated.spotting_chance(&caps, 0.15) - 0.075).abs() < 1e-6, "two lookout slots, one unrated hand and one empty: 0.075");
        assert_eq!(unrated.spotting_chance(&caps, 0.0), 0.0);
        // No lookout slot: the first mate's slots stand in (without the bonus), then the captain's.
        let mate = crate::crew_arms::CrewPosts(std::array::from_fn(|r| if r == 2 { vec!["Nobody_On_Record".into()] } else { vec![] }));
        assert_eq!(mate.spotting_chance(&[0; 8], 0.15), 0.0, "the first mate's unrated slot stands in, without the bonus");
        caps[7] = 0;
        caps[1] = 1;
        assert_eq!(none.spotting_chance(&caps, 0.15), 0.0, "the captain's empty slot stands in, without the bonus");
        caps[7] = 1;
        assert_eq!(unrated.spotting_chance(&caps, 2.0), 0.5, "capped at 0.5");
    }

    /// The rules' 'Set Group/Unit Cloak State' TRUE at world start on a cloakable ship does nothing (the 5 s gate) but stores 'AI Can
    /// Override'; a ship that cannot cloak gets no cloak at all. Mission 12's subs therefore start uncloaked.
    #[test]
    fn a_true_cloak_action_at_world_start_leaves_the_sub_uncloaked_and_never_adds_a_cloak() {
        let mut cloakable = crate::fixed_tests::synthetic_class();
        cloakable.cloakable = true;
        let mut world = World::new();
        world.insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class(), cloakable], guns: default(), bullets: default(), names: default(), clips: default() });
        let (plain, sub, keeper) =
            (world.spawn(Ship::new(0, Side::Enemy)).id(), world.spawn(Ship::new(1, Side::Enemy)).id(), world.spawn((Ship::new(1, Side::Enemy), Cloak::default())).id());
        for e in [plain, sub, keeper] {
            rule_order(&mut world, e, true, false);
        }
        assert!(world.get::<Cloak>(plain).is_none(), "no cloak on a hull that cannot cloak");
        for e in [sub, keeper] {
            let c = world.get::<Cloak>(e).expect("a cloakable hull has its keeper");
            assert_eq!((c.state, c.ai_modify), (State::Off, false), "uncloaked, the AI flag stored");
        }
        // Five seconds on, the same order starts the cloak; FALSE stops it.
        world.get_mut::<Cloak>(sub).unwrap().idle = IDLE_GATE;
        rule_order(&mut world, sub, true, true);
        assert_eq!(world.get::<Cloak>(sub).unwrap().state, State::Cloaking);
        rule_order(&mut world, sub, false, false);
        assert_eq!(world.get::<Cloak>(sub).unwrap().state, State::Decloaking);
    }

    /// Mission 12's opening: its world-start rule orders the subs cloaked (TRUE, AI override FALSE), and on the retail submersible that
    /// order does nothing inside the 5 s gate, so the subs start uncloaked.
    #[test]
    #[ignore = "needs imported assets"]
    fn mission_12_starts_with_its_subs_uncloaked() {
        let mission = crate::rules::BattleScript::load_id("mission12");
        let truthy = |v: &serde_json::Value| v.as_bool().unwrap_or_else(|| v.as_str().is_some_and(|t| t.eq_ignore_ascii_case("TRUE")));
        let opening = mission.data["rules"].as_array().unwrap().iter().find(|r| {
            r["conditions"].as_array().is_some_and(|c| c.iter().any(|c| c["Type"] == "World Initialize"))
                && r["actions"].as_array().is_some_and(|a| a.iter().any(|a| a["Type"] == "Set Group/Unit Cloak State" && truthy(&a["Cloak State"])))
        });
        assert!(opening.is_some(), "mission 12's world-start rule orders a cloak");
        let lib = Library::load(crate::assets_dir());
        let class = lib.index("Ship_Procyon_Submersible");
        assert!(lib.classes[class].cloakable);
        let mut world = World::new();
        world.insert_resource(lib);
        let sub = world.spawn(Ship::new(class, Side::Enemy)).id();
        rule_order(&mut world, sub, true, false);
        let c = world.get::<Cloak>(sub).unwrap();
        assert_eq!((c.state, c.level(), c.ai_modify), (State::Off, 0.0, false), "the sub starts uncloaked");
    }
}

//! Cloaking (docs/re/cloaking.md): the Procyon submersible's cloak, ordered from the right-click menu (CLOAK_START/STOP), by the
//! rules ('Set Group/Unit Cloak State', mission 12) or by its own AI. Four states (off, cloaking, fully cloaked, decloaking) with
//! a 5 s fade each way and a 5 s idle gate before the next start; viewers see the hull at `1 - level`, or at no less than a third
//! when their team knows the ship. Enemies learn of it only when it launches a torpedo while fully cloaked (a lookout-factor chance
//! per watching ship in range); a gravity well or a blast on a section decloaks it; the hull sinks 3.65 while the level changes.
//! PROVISIONAL: the ship's own team is known from the start (retail seems to hide it from its owner until its first torpedo, medium
//! confidence), and the AI's check of who targets it.
use std::collections::HashMap;

use bevy::prelude::*;

use crate::alliance::Alliances;
use crate::audio::Sfx;
use crate::combat::{Health, Hit, Library, Splashed};
use crate::environment::ScanFactor;
use crate::ship::Fleets;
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
/// The computer's cloak check runs twice a second per ship (staggered by ship).
const AI_PERIOD: f32 = 0.5;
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
    /// Level when the decloak began and the seconds it takes (a stop during cloaking decloaks over the time already spent).
    from: f32,
    length: f32,
    /// Seconds since the ship was created or last finished decloaking.
    idle: f32,
    /// The rules' 'AI Can Override' (stored whatever the rule says; the default lets every computer sub cloak by itself).
    pub ai_modify: bool,
    /// Teams that see the ship; filled while it is fully cloaked, pruned to its own team when a cloak starts.
    pub knows: Vec<Side>,
    ai_in: f32,
    // Presentation.
    shown: Option<Entity>,
    sound: Option<Entity>,
    seen_state: State,
}
impl Default for Cloak {
    fn default() -> Self {
        Cloak { state: State::Off, elapsed: 0.0, from: 0.0, length: FADE, idle: 0.0, ai_modify: true, knows: vec![], ai_in: 0.0, shown: None, sound: None, seen_state: State::Off }
    }
}
impl Cloak {
    /// A ship that begins the battle fully cloaked (smokes), or plain.
    pub fn new(cloaked: bool) -> Self {
        Cloak { state: if cloaked { State::Full } else { State::Off }, idle: IDLE_GATE, seen_state: if cloaked { State::Full } else { State::Off }, ..default() }
    }
    /// 0 visible .. 1 fully cloaked.
    pub fn level(&self) -> f32 {
        match self.state {
            State::Off => 0.0,
            State::Cloaking => (self.elapsed / FADE).min(1.0),
            State::Full => 1.0,
            State::Decloaking => self.from * (1.0 - self.elapsed / self.length.max(1e-3)).max(0.0),
        }
    }
    pub fn can_start(&self) -> bool {
        self.state == State::Off && self.idle >= IDLE_GATE
    }
    /// The menu shows Start in off and decloaking, Stop in cloaking and fully cloaked.
    pub fn stop_shown(&self) -> bool {
        matches!(self.state, State::Cloaking | State::Full)
    }
    /// The order to cloak; false when it is not allowed now. The list keeps the sides still allied with the ship's `side`.
    pub fn start(&mut self, side: Side, table: &Alliances) -> bool {
        if !self.can_start() {
            return false;
        }
        (self.state, self.elapsed) = (State::Cloaking, 0.0);
        self.knows.retain(|t| table.allied(*t, side));
        true
    }
    /// `team` knows the ship is there: it, or a side mutually allied with it now (allies share cloak knowledge), is in the list.
    pub fn known_to(&self, team: Side, table: &Alliances) -> bool {
        self.knows.iter().any(|k| table.allied(*k, team))
    }
    /// The order to decloak: accepted while cloaking or fully cloaked.
    pub fn stop(&mut self) -> bool {
        if !self.stop_shown() {
            return false;
        }
        self.from = self.level();
        self.length = self.from * FADE;
        (self.state, self.elapsed) = (State::Decloaking, 0.0);
        true
    }
    /// How opaque the hull is to a viewer of `team`.
    pub fn alpha_for(&self, team: Side, table: &Alliances) -> f32 {
        let open = 1.0 - self.level();
        if self.known_to(team, table) { KNOWN_FLOOR + (1.0 - KNOWN_FLOOR) * open } else { open }
    }
    /// Fully gone to a viewer of `team` (cursor picking, labels, contacts and every AI target filter skip it).
    pub fn hidden_from(&self, team: Side, table: &Alliances) -> bool {
        self.state == State::Full && !self.known_to(team, table)
    }
    /// Guns that cannot fire while cloaked hold from the first moment of cloaking until the decloak is over.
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
}

pub fn plugin(app: &mut App) {
    app.add_systems(FixedUpdate, (attach, advance, spotted, ai, slow).chain().in_set(crate::battle::Step::Cloak).run_if(in_state(crate::menu::Screen::Battle)))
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
    mut ships: Query<(Entity, &mut Cloak, &Ship, &mut Transform, &Health)>,
    mut slots: Query<&mut crate::ship::TargetSlot>,
) {
    let dt = time.delta_secs();
    let splashed: Vec<Entity> = splashes.read().map(|s| s.0).collect();
    let mut gone = Vec::new();
    for (e, mut c, ship, mut tf, health) in &mut ships {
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
        if c.state != State::Off && !c.knows.contains(&ship.side) {
            c.knows.push(ship.side);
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

/// A fully cloaked ship that launches a torpedo may be spotted: for each team not yet in its list, every ship of that team within half
/// its scan range (sight x lookout factor) of the sub gets one draw with the chance (factor - 1), and the team is added on the first
/// success. A watcher without lookouts never spots it. This is the only way an enemy learns of it (no periodic detection).
fn spotted(
    mut rng: ResMut<crate::combat::SimRng>,
    mut fired: MessageReader<crate::combat::Fired>,
    lib: Res<Library>,
    mut ships: Query<(&mut Cloak, &Transform)>,
    watchers: Query<(Entity, &Ship, &Transform, &Health, Option<&ScanFactor>)>,
    (spawn_order, table): (Query<&crate::scenario::SpawnIndex>, crate::alliance::Hostility),
) {
    let rng = &mut rng.cloak;
    let watchers = crate::scenario::in_spawn_order(&spawn_order, watchers.iter(), |w| w.0);
    for f in fired.read().filter(|f| f.torpedo) {
        let Ok((mut c, tf)) = ships.get_mut(f.shooter) else { continue };
        if c.state != State::Full {
            continue;
        }
        for &(_, w, wtf, wh, scan) in &watchers {
            let factor = scan.map_or(0.0, |s| s.0);
            let reach = lib.classes[w.class].sight * factor * DETECT_REACH;
            if wh.destroyed || c.known_to(w.side, &table) || wtf.translation.distance(tf.translation) >= reach || rng.f() >= factor - 1.0 {
                continue;
            }
            c.knows.push(w.side);
        }
    }
}

/// Whether a computer sub's cloak routine wants to be cloaked: some gun is free to fire. Out of the cloak every gun is free; from the
/// first moment of cloaking until the decloak is over only the guns that may fire while cloaked are (`cloak_fire` per gun).
fn wants_cloak(state: State, mut cloak_fire: impl Iterator<Item = bool>) -> bool {
    cloak_fire.any(|f| state == State::Off || f)
}

/// Computer submarines (twice a second per ship, staggered; not the player's, and not when the rules cleared 'AI Can Override'): no
/// hostile in scan range decloaks; a fully cloaked ship that a hostile is targeting decloaks; otherwise a ship with a gun free to fire starts a
/// cloak (the start itself is gated) and one without is ordered out again (see `wants_cloak`). The original's "reveal when close" branch reads a bogus range and so never fires; it is left out.
/// A sub without a cloak-firing gun therefore flickers (cloaks, is ordered out half a second later). PROVISIONAL: "hostile" is any other team; the hunt routine is not decoded.
fn ai(
    time: Res<Time>,
    lib: Res<Library>,
    fleets: Res<Fleets>,
    targets: Query<&crate::ship::TargetSlot>,
    mut ships: Query<(Entity, &mut Cloak, &Ship, &Transform, &Health, Has<crate::commands::Commander>, Option<&ScanFactor>, Option<&crate::scenario::SpawnIndex>)>,
    others: Query<(Entity, &Ship, &Transform, &Health)>,
    table: crate::alliance::Hostility,
    (members, players): (Query<&crate::ship::FleetMember>, Option<Res<crate::commands::Players>>),
) {
    for (e, mut c, ship, tf, health, primary, scan, number) in &mut ships {
        c.ai_in -= time.delta_secs();
        // Not a human's ship: any human player's fleet, judged alike on every machine of a match (this machine's own fleet alone, as
        // before, cloaked another player's subs here and not on their machine: #750 phase 5 L found the desync).
        let human = crate::ship::is_human_ship(ship.side, members.get(e).ok(), players.as_deref(), Some(&fleets));
        if c.ai_in > 0.0 || !c.ai_modify || primary || health.destroyed || human {
            continue;
        }
        // Staggered by ship: by its spawn number, which every machine and build shares (not the entity id, #369 section 3).
        c.ai_in = AI_PERIOD + (number.map_or(0, |n| n.0) % 5) as f32 * 0.1;
        let class = &lib.classes[ship.class];
        let scan_range = class.sight * scan.map_or(1.0, |s| s.0);
        let hostile: Vec<Entity> = others
            .iter()
            .filter(|(o, s, otf, oh)| {
                *o != e
                    && table.hostile(crate::alliance::Party::ship(s, &lib), crate::alliance::Party::ship(ship, &lib))
                    && !oh.destroyed
                    && otf.translation.distance(tf.translation) < scan_range
            })
            .map(|(o, ..)| o)
            .collect();
        let targeted = hostile.iter().any(|h| targets.get(*h).is_ok_and(|t| t.target() == Some(e)));
        if hostile.is_empty() || (c.state == State::Full && targeted) {
            c.stop();
        } else if wants_cloak(c.state, class.mounts.iter().map(|m| lib.guns[&m.gun].cloak_fire)) {
            c.start(ship.side, &table);
        } else {
            c.stop();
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
/// periscope trail.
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
            vis.set_if_neq(if !script_visible || c.hidden_from(table.side(), &table) { Visibility::Hidden } else { Visibility::Inherited });
            c.alpha_for(table.side(), &table)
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

    #[test]
    fn a_cloak_takes_five_seconds_each_way_and_waits_out_the_idle_gate() {
        let mut c = Cloak::default();
        assert!(!c.start(Side::Enemy, e()), "not before the ship is five seconds old");
        c.idle = IDLE_GATE;
        assert!(c.start(Side::Enemy, e()) && c.state == State::Cloaking);
        c.elapsed = 2.5;
        assert_eq!(c.level(), 0.5);
        // A stop halfway decloaks over the time already spent, without a jump.
        assert!(c.stop());
        assert_eq!((c.state, c.level()), (State::Decloaking, 0.5));
        c.elapsed = 1.25;
        assert_eq!(c.level(), 0.25);
        assert!(!c.can_start(), "start is refused while decloaking");
    }

    #[test]
    fn viewers_see_the_hull_at_the_inverse_level_or_a_third_when_their_team_knows_it() {
        let mut c = Cloak::new(true);
        c.knows = vec![Side::Player];
        assert_eq!(c.alpha_for(Side::Player, e()), KNOWN_FLOOR);
        assert_eq!(c.alpha_for(Side::Enemy, e()), 0.0);
        assert!(c.hidden_from(Side::Enemy, e()) && !c.hidden_from(Side::Player, e()));
        c.state = State::Cloaking;
        c.elapsed = 2.5;
        assert_eq!(c.alpha_for(Side::Enemy, e()), 0.5);
        assert!(!c.hidden_from(Side::Enemy, e()), "only a fully cloaked ship drops out of every list");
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

    #[test]
    fn a_sub_wants_the_cloak_only_while_a_gun_is_free_to_fire() {
        fn some(v: &[bool]) -> impl Iterator<Item = bool> + '_ {
            v.iter().copied()
        }
        assert!(wants_cloak(State::Off, some(&[false])), "out of the cloak every gun is free");
        assert!(!wants_cloak(State::Off, some(&[])), "no gun at all");
        for s in [State::Cloaking, State::Full, State::Decloaking] {
            assert!(!wants_cloak(s, some(&[false, false])), "non-cloak guns are held");
            assert!(wants_cloak(s, some(&[false, true])), "a torpedo launcher is never held");
        }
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

    /// Allies share cloak knowledge through the alliance table: an allied computer's fully cloaked ship stays at the known floor for
    /// the human (its own side knows it), an enemy's is gone; a break of the alliance ends it.
    #[test]
    fn an_allys_cloaked_ship_stays_visible_to_the_human_an_enemys_does_not() {
        let (ally, enemy) = (Side(1), Side(2));
        let mut table = Alliances::default();
        table.set(Side::Player, ally, true);
        let cloaked = |owner| Cloak { knows: vec![owner], ..Cloak::new(true) };
        assert_eq!(cloaked(ally).alpha_for(Side::Player, &table), KNOWN_FLOOR);
        assert!(!cloaked(ally).hidden_from(Side::Player, &table));
        assert!(cloaked(enemy).hidden_from(Side::Player, &table) && cloaked(enemy).alpha_for(Side::Player, &table) == 0.0);
        let mut c = Cloak { idle: IDLE_GATE, knows: vec![Side::Player, ally, enemy], ..default() };
        c.start(ally, &table);
        assert_eq!(c.knows, vec![Side::Player, ally], "a new cloak keeps only the sides still allied with the owner");
        table.set(Side::Player, ally, false);
        assert!(cloaked(ally).hidden_from(Side::Player, &table), "a broken alliance shares nothing");
    }
}

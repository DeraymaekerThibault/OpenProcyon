//! The in-battle player list (docs/re/player-names.md): one row per lobby slot with its flag, name, whether its fleet still floats
//! and, on every row but the human's, the alliance icon, which on free-for-all maps (`Is Alliance Change Allowed`) is a button.
//! State, rules and input live here (with the battle's alliance table, `Alliances`); the view only draws `Roster` and spawns the
//! `AllianceIcon` / `RosterName` buttons.
use bevy::prelude::*;

use crate::combat::Health;
use crate::names::Owner;
use crate::ship::{FleetMember, Fleets};
use crate::{Orbit, Side};

#[derive(Clone, PartialEq)]
pub struct Row {
    /// The human's lobby name; none: the computer's label.
    pub name: Option<String>,
    /// Flag icon number (`FrontEnd_Flag_Small_Icon_NN`).
    pub flag: usize,
    pub colour: Color,
    pub local: bool,
    /// The fleet still has a ship afloat; a struck-out name otherwise.
    pub alive: bool,
    /// Allied with the local player (both directions).
    pub allied: bool,
    /// The local player has offered an alliance / this player has offered one to the local player.
    pub request_out: bool,
    pub request_in: bool,
    /// The slot's side in the alliance table: the owner of its ships.
    pub side: Side,
}
impl Row {
    pub fn new(name: Option<String>, flag: usize, colour: Color, side: Side) -> Row {
        Row { name, flag, colour, local: false, alive: true, allied: side == Side::Player, request_out: false, request_in: false, side }
    }
}

/// The rows (lobby slot order) and whether alliances can be changed. Absent when the battle has no lobby slots (the window is then hidden).
#[derive(Resource, Default)]
pub struct Roster {
    pub rows: Vec<Row>,
    pub changeable: bool,
}

/// Marks the alliance icon button of row `.0`; the name and flag of a row are `RosterName`.
#[derive(Component)]
pub struct AllianceIcon(pub usize);
#[derive(Component)]
pub struct RosterName(pub usize);

/// What pressing a row's alliance icon does, from the row's state (retail: the command's four cases).
#[derive(Debug, PartialEq)]
pub enum Press {
    /// Allied: both directions are cleared at once.
    Break,
    /// Only we had offered: the offer is withdrawn.
    Withdraw,
    /// Only they had offered: both directions are set.
    Accept,
    /// Neither: our offer is set (it only becomes an alliance when they press back).
    Offer,
}
pub fn press(allied: bool, out: bool, inn: bool) -> Press {
    match (allied, out, inn) {
        (true, ..) => Press::Break,
        (_, true, false) => Press::Withdraw,
        (_, _, true) => Press::Accept,
        _ => Press::Offer,
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Alliances>().add_systems(Update, update.run_if(resource_exists::<Roster>).run_if(in_state(crate::menu::Screen::Battle))).add_systems(
        PreUpdate,
        click.after(bevy::ui::UiSystems::Focus).run_if(resource_exists::<Roster>).run_if(in_state(crate::menu::Screen::Battle)).run_if(crate::menu::overlay_closed),
    );
}

/// Alive, allied and the offers are read each tick: from the ships and the alliance table.
fn update(mut roster: ResMut<Roster>, fleets: Res<Fleets>, ships: Query<(&crate::Ship, &Health), With<FleetMember>>, table: Hostility) {
    let me = fleets.local;
    let next: Vec<[bool; 5]> = roster
        .rows
        .iter()
        .map(|r| {
            let alive = ships.iter().any(|s| s.0.side == r.side && !s.1.destroyed);
            let them = r.side;
            let allied = table.allied(me, them);
            [r.side == fleets.local, alive, allied, !allied && table.offered(me, them), !allied && table.offered(them, me)]
        })
        .collect();
    if roster.rows.iter().zip(&next).all(|(r, n)| [r.local, r.alive, r.allied, r.request_out, r.request_in] == *n) {
        return;
    }
    for (r, n) in roster.rows.iter_mut().zip(next) {
        [r.local, r.alive, r.allied, r.request_out, r.request_in] = n;
    }
}

/// Pressing row `them`'s alliance icon, as the local player `me` (`press`): edits the table.
pub fn apply_press(table: &mut Alliances, me: Side, them: Side) {
    match press(table.allied(me, them), table.offered(me, them), table.offered(them, me)) {
        Press::Break => table.set(me, them, false),
        Press::Withdraw => table.offer(me, them, false),
        Press::Accept => table.set(me, them, true),
        Press::Offer => table.offer(me, them, true),
    }
}

/// Player `player` presses player `with`'s alliance icon (`commands::Kind::Alliance`), applied in the tick on every machine. As the
/// original's interface allows it (docs/re/player-names.md, "Clicking the icon" and "Rows"): only on a map that allows changes, on
/// another player of the battle, while both still have a ship afloat (a dead player's icon is no button); otherwise the command is
/// dropped, the same way everywhere. The sides are the table's, else the players table's.
pub fn apply_alliance(world: &mut World, player: crate::commands::PlayerId, with: crate::commands::PlayerId) {
    let changeable = world.get_resource::<Roster>().is_some_and(|r| r.changeable);
    let (Some(me), Some(them)) = (crate::commands::fleet_of(world, player), crate::commands::fleet_of(world, with)) else { return };
    let afloat = |world: &mut World, side: Side| world.query_filtered::<(&crate::Ship, &Health), With<FleetMember>>().iter(world).any(|(s, h)| s.side == side && !h.destroyed);
    if !changeable || me == them || !afloat(world, me) || !afloat(world, them) {
        debug!("alliance press dropped: player {} on player {}", player.0, with.0);
        return;
    }
    apply_press(&mut world.resource_mut::<Alliances>(), me, them);
}

#[allow(deprecated)] // Interaction, see pointer.rs
fn click(
    mouse: Res<ButtonInput<MouseButton>>,
    roster: Res<Roster>,
    icons: Query<(&AllianceIcon, &Interaction)>,
    names: Query<(&RosterName, &Interaction)>,
    mut orbit: ResMut<Orbit>,
    ships: Query<(Entity, &crate::Ship, &FleetMember, &Health)>,
    (players, mut orders): (Option<Res<crate::commands::Players>>, crate::commands::Orders),
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let local_alive = roster.rows.iter().any(|r| r.local && r.alive);
    if let Some((AllianceIcon(i), _)) = icons.iter().find(|(_, i)| crate::pointer::over(i)) {
        let Some(row) = roster.rows.get(*i).filter(|r| roster.changeable && !r.local && local_alive) else { return };
        // The press is an order like any other (#369 phase 3 D): every machine applies it in the same tick.
        if let Some(with) = players.as_deref().and_then(|p| p.list.iter().find(|(_, p)| p.side == row.side)).map(|(id, _)| *id) {
            orders.send(crate::commands::Kind::Alliance { with });
        }
        return;
    }
    if let Some((RosterName(i), _)) = names.iter().find(|(_, i)| crate::pointer::over(i)) {
        // The camera goes to the player's first ship, when the local player has none left or is allied with it.
        let Some(row) = roster.rows.get(*i).filter(|r| r.alive && !r.local && (!local_alive || r.allied)) else { return };
        if let Some((e, ..)) = ships.iter().filter(|s| s.1.side == row.side && !s.3.destroyed).min_by_key(|s| s.2.0) {
            orbit.focus = Some(e);
        }
    }
}

/// The side of things of the no-owner owner ('NO PLAYER', an unset owner): allied with every player, so never a
/// captain's target, a friend's dock, and an order against one is dropped; the human may still fire at one by hand. PROVISIONAL.
pub const NEUTRAL: Side = Side(u8::MAX - 1);
/// The sides handed out, in turn, to owners that name no player of the battle (`Alliances::side_or_neutral`); the battle's players
/// come first.
const OUTSIDERS: std::ops::Range<u8> = 128..252;
/// The side every further outsider shares once `OUTSIDERS` is used up (a debug build stops there instead): such owners are then
/// allied with each other, still hostile to every player.
pub const OUTSIDER_OVERFLOW: Side = Side(OUTSIDERS.end);

/// The sides given to owners outside the battle, by name, in the order first asked for. Filled while the table is read (a shared
/// read hands one out), so it sits behind a lock; it goes with the table, so each battle starts with none.
#[derive(Default, Debug)]
struct Outsiders(std::sync::Mutex<Vec<(Owner, Side)>>);
impl Clone for Outsiders {
    fn clone(&self) -> Self {
        Outsiders(std::sync::Mutex::new(self.0.lock().map(|v| v.clone()).unwrap_or_default()))
    }
}

/// One object in the relation test (`Alliances::alliance`): the side of its owner and whether it is a lifeboat. A bare side is an
/// object that is no lifeboat (a base, a shell, a dragon, a player).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Party {
    pub side: Side,
    pub lifeboat: bool,
}
impl Party {
    /// A ship: its owner's side, and a lifeboat by its class flag (`Class::is_lifeboat`, the only lifeboat test).
    pub fn ship(ship: &crate::Ship, lib: &crate::combat::Library) -> Party {
        Party { side: ship.side, lifeboat: lib.classes.get(ship.class).is_some_and(|c| c.is_lifeboat) }
    }
    /// The entity `e` as the relation test sees it: a ship, else a base; none for anything else.
    pub fn of(world: &World, e: Entity) -> Option<Party> {
        let lifeboat = |s: &crate::Ship| world.get_resource::<crate::combat::Library>().is_some_and(|l| l.classes.get(s.class).is_some_and(|c| c.is_lifeboat));
        world.get::<crate::Ship>(e).map(|s| Party { side: s.side, lifeboat: lifeboat(s) }).or_else(|| world.get::<crate::campaign::MissionBase>(e).map(|b| b.side.into()))
    }
}
impl From<Side> for Party {
    fn from(side: Side) -> Party {
        Party { side, lifeboat: false }
    }
}

/// What the relation test asks (the original's three modes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Hostile,
    Friendly,
    /// Either: every pair passes.
    Any,
}

/// The battle's alliance table: the one answer to "is X hostile to Y" for ships, shells, bases, docks, boarding and the rules. Each
/// player has a side (the human's is `Side::Player`); two sides are allied only while each counts the other an ally, and hostile
/// otherwise. A side is always its own ally. Filled at setup (each lobby team, a mission's allied player pairs), then changed by the
/// rules' 'Set alliance' and the player list's alliance button.
#[derive(Resource, Clone, Default, Debug)]
pub struct Alliances {
    /// The side of each player name: one side per player, so a side names its player (`owner`).
    sides: Vec<(Owner, Side)>,
    /// One-way offers: (a, b) = a counts b as an ally.
    offers: Vec<(Side, Side)>,
    outsiders: Outsiders,
}

static EMPTY: Alliances = Alliances { sides: Vec::new(), offers: Vec::new(), outsiders: Outsiders(std::sync::Mutex::new(Vec::new())) };

impl Alliances {
    pub fn add_player(&mut self, owner: &str, side: Side) {
        debug_assert!(self.side_of(owner).is_some() || self.sides.iter().all(|p| p.1 != side), "side {side:?} already names another player than '{owner}'");
        if self.side_of(owner).is_none() {
            self.sides.push((owner.into(), side));
        }
    }
    /// The side of player `owner`; none for a name that is no player.
    pub fn side_of(&self, owner: &str) -> Option<Side> {
        self.sides.iter().find(|p| p.0 == owner).map(|p| p.1)
    }
    /// The side a thing of `owner` fights for: its player's; `NEUTRAL` for no owner ('NO PLAYER', unset); and for an owner that names
    /// no player of this battle (a map's base player whose slot is not in play, say) a side of its own, allied with nobody else, so
    /// hostile to everyone (PROVISIONAL). Each such name gets the next free side the first time it is asked for, and keeps it for the
    /// battle; two names never share one (`OUTSIDERS`, then `OUTSIDER_OVERFLOW`).
    pub fn side_or_neutral(&self, owner: &str) -> Side {
        if let Some(side) = self.side_of(owner) {
            return side;
        }
        if owner.trim().is_empty() || owner.trim().eq_ignore_ascii_case("NO PLAYER") {
            return NEUTRAL;
        }
        let Ok(mut given) = self.outsiders.0.lock() else { return OUTSIDER_OVERFLOW };
        if let Some(side) = given.iter().find(|g| g.0 == owner).map(|g| g.1) {
            return side;
        }
        let next = OUTSIDERS.start as usize + given.len();
        debug_assert!(next < OUTSIDERS.end as usize, "more than {} owners outside the battle: '{owner}' shares a side", OUTSIDERS.len());
        let side = if next < OUTSIDERS.end as usize { Side(next as u8) } else { OUTSIDER_OVERFLOW };
        given.push((owner.into(), side));
        side
    }
    /// The name of the player of `side`, the one owner every ship and base stores (`Ship::side`, `MissionBase::side`): the first name the
    /// table gives that side (each player has a side of its own), else the outsider name that took it; "NO PLAYER" for `NEUTRAL`, and
    /// empty for a side that is nobody's (a volcano's, or a table without that player).
    pub fn owner(&self, side: Side) -> Owner {
        if let Some(p) = self.sides.iter().find(|p| p.1 == side) {
            return p.0.clone();
        }
        if side == NEUTRAL {
            return "NO PLAYER".into();
        }
        self.outsiders.0.lock().ok().and_then(|g| g.iter().find(|g| g.1 == side).map(|g| g.0.clone())).unwrap_or_default()
    }
    /// `a` counts `b` an ally.
    pub fn offered(&self, a: Side, b: Side) -> bool {
        a == b || self.offers.contains(&(a, b))
    }
    /// The relation test (#940), the one every target finder, gun, captain and rule condition asks: whether two objects stand in
    /// relation `want`. They are friendly when either is a lifeboat (friendly to everyone, whoever owns it), when either has no owner
    /// (NO PLAYER, `NEUTRAL`, is allied with everyone), or when their owners are allied both ways (an owner with itself); hostile
    /// otherwise, so a one-way offer is still hostile. The rule is the same on every map. A volcano's aim asks nothing
    /// (`combat::gunnery::base_fire`).
    pub fn alliance(&self, a: impl Into<Party>, b: impl Into<Party>, want: Relation) -> bool {
        let (a, b) = (a.into(), b.into());
        let friendly = a.lifeboat || b.lifeboat || a.side == NEUTRAL || b.side == NEUTRAL || (self.offered(a.side, b.side) && self.offered(b.side, a.side));
        match want {
            Relation::Hostile => !friendly,
            Relation::Friendly => friendly,
            Relation::Any => true,
        }
    }
    /// `alliance(a, b, Relation::Friendly)`.
    pub fn allied(&self, a: impl Into<Party>, b: impl Into<Party>) -> bool {
        self.alliance(a, b, Relation::Friendly)
    }
    /// `alliance(a, b, Relation::Hostile)`.
    pub fn hostile(&self, a: impl Into<Party>, b: impl Into<Party>) -> bool {
        self.alliance(a, b, Relation::Hostile)
    }
    /// `shooter` may shoot at `target`: a hostile, or (`by_hand`, the human's own aim) a thing of no player that is no lifeboat.
    /// PROVISIONAL.
    pub fn targetable(&self, shooter: impl Into<Party>, target: impl Into<Party>, by_hand: bool) -> bool {
        let target = target.into();
        self.hostile(shooter, target) || (by_hand && target.side == NEUTRAL && !target.lifeboat)
    }
    /// On `Side::Player`'s side of the table (its own ships included): the single human's team, for the lobby's setup and the battle's
    /// end until it decides for every player alike (#369 phase 3 C, #720). The view asks `Viewer::friendly`, a ship's crew and AI its
    /// owner (#719).
    pub fn with_human(&self, s: Side) -> bool {
        self.allied(Side::Player, s)
    }
    /// `a` offers (or withdraws) its alliance to `b`; it holds once `b` offers back.
    pub fn offer(&mut self, a: Side, b: Side, on: bool) {
        self.offers.retain(|o| *o != (a, b));
        if on && a != b {
            self.offers.push((a, b));
        }
    }
    /// Both directions at once.
    pub fn set(&mut self, a: Side, b: Side, on: bool) {
        self.offer(a, b, on);
        self.offer(b, a, on);
    }
    /// By player names (non-players are neutral).
    pub fn hostile_owners(&self, a: &str, b: &str) -> bool {
        self.hostile(self.side_or_neutral(a), self.side_or_neutral(b))
    }
    /// Two players allied with each other (one player with itself); a name that is no player is nobody's ally.
    pub fn players_allied(&self, a: &str, b: &str) -> bool {
        a == b || self.side_of(a).zip(self.side_of(b)).is_some_and(|(x, y)| self.allied(x, y))
    }
}

/// The battle's `Alliances` as a system parameter; a world without one (a unit test) has the empty table: each side on its own.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Hostility<'w> {
    table: Option<Res<'w, Alliances>>,
}
impl std::ops::Deref for Hostility<'_> {
    type Target = Alliances;
    fn deref(&self) -> &Alliances {
        self.table.as_deref().unwrap_or(&EMPTY)
    }
}

/// The battle's `Alliances` seen from this machine's player (#369 phase 3 A): `Players.local`'s side (`Side::Player` without a players
/// table, and always in single-player). Friend-or-foe in the view and the local player's input (banners, lists, click filters, docks,
/// the cloak fade, crew lines) asks it, so a second human on another team sees its own ships as friends. The simulation never asks it:
/// what it decides is the same on every machine, so it keys on owners (`tests/test_layers.py`).
#[derive(bevy::ecs::system::SystemParam)]
pub struct Viewer<'w> {
    table: Hostility<'w>,
    players: Option<Res<'w, crate::commands::Players>>,
}
impl Viewer<'_> {
    /// The local player's side.
    pub fn side(&self) -> Side {
        self.players.as_deref().map_or(Side::Player, crate::commands::Players::local_side)
    }
    /// On the local player's side of the table (its own ships included).
    pub fn friendly(&self, s: impl Into<Party>) -> bool {
        self.table.allied(self.side(), s)
    }
    /// The local player may aim at a thing of side `s` by hand: a hostile, or a thing of no player.
    pub fn aimable(&self, s: impl Into<Party>) -> bool {
        self.table.targetable(self.side(), s, true)
    }
}
impl std::ops::Deref for Viewer<'_> {
    type Target = Alliances;
    fn deref(&self) -> &Alliances {
        &self.table
    }
}

/// The empty table: each side on its own.
pub fn empty() -> &'static Alliances {
    &EMPTY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_follows_the_retail_command_cases() {
        assert_eq!(press(true, false, false), Press::Break);
        assert_eq!(press(false, true, false), Press::Withdraw);
        assert_eq!(press(false, false, true), Press::Accept);
        assert_eq!(press(false, true, true), Press::Accept);
        assert_eq!(press(false, false, false), Press::Offer);
    }

    /// Three factions, A and B each at war with the player and with each other: the one table says A and B are hostile to each other
    /// too, by name and by side alike, and every ship's side comes from it (each player its own).
    #[test]
    fn three_factions_are_each_hostile_to_the_other_two() {
        let data = serde_json::json!({"rules": [], "players": ["Hero", "A", "B"], "alliances": [], "player_start": {"name": "Hero"}});
        let t = crate::rules::Script::new(&data, serde_json::Value::Null).alliances;
        let side = |o: &str| t.side_of(o).unwrap();
        assert_eq!((side("Hero"), side("A"), side("B")), (Side::Player, Side(1), Side(2)), "each player its own side, the human's first");
        for (x, y) in [("A", "Hero"), ("B", "Hero"), ("A", "B"), ("B", "A")] {
            assert!(t.hostile_owners(x, y) && t.hostile(side(x), side(y)), "{x} vs {y}");
        }
        assert!(!t.hostile_owners("A", "A") && !t.hostile_owners("A", "NO PLAYER"), "a player is its own ally; a non-player is nobody's foe");
    }

    #[test]
    fn an_alliance_needs_both_directions() {
        let (a, b) = (Side(1), Side(2));
        let mut t = Alliances::default();
        assert!(t.hostile(a, b) && t.allied(a, a));
        t.offer(a, b, true);
        assert!(t.hostile(a, b) && t.hostile(b, a), "one offer is no alliance");
        t.offer(b, a, true);
        assert!(t.allied(a, b) && t.allied(b, a));
        assert!(t.allied(NEUTRAL, a), "neutral things are nobody's foe");
    }

    #[test]
    fn the_alliance_button_offers_accepts_and_breaks() {
        let (me, them) = (Side::Player, Side(1));
        let mut t = Alliances::default();
        apply_press(&mut t, me, them);
        assert!(t.offered(me, them) && t.hostile(me, them), "an offer");
        apply_press(&mut t, me, them);
        assert!(!t.offered(me, them), "pressed again: withdrawn");
        t.offer(them, me, true);
        apply_press(&mut t, me, them);
        assert!(t.allied(me, them), "their offer accepted");
        apply_press(&mut t, me, them);
        assert!(t.hostile(me, them) && !t.offered(them, me), "a break clears both directions");
    }

    /// #369 phase 3 A: the view's friend-or-foe is the local player's: playing the second human (on `Side(1)`), its own ships are
    /// friends and the first human's are foes; without a players table (single-player tests) the local side is `Side::Player`.
    #[test]
    fn the_viewer_sees_from_the_local_players_side() {
        use crate::commands::{Player, PlayerId, Players};
        let mut world = World::new();
        world.insert_resource(Alliances::default());
        let mut viewer = bevy::ecs::system::SystemState::<Viewer>::new(&mut world);
        let v = viewer.get(&world).unwrap();
        assert!(v.side() == Side::Player && v.friendly(Side::Player) && !v.friendly(Side(1)) && v.aimable(Side(1)));
        let human = |side| Player { side, human: true };
        let list = [(PlayerId(0), human(Side::Player)), (PlayerId(1), human(Side(1)))].into();
        world.insert_resource(Players { list, local: PlayerId(1), ..Default::default() });
        let v = viewer.get(&world).unwrap();
        assert_eq!(v.side(), Side(1));
        assert!(v.friendly(Side(1)) && !v.friendly(Side::Player), "its own ships are friends, the other human's foes");
        assert!(v.aimable(Side::Player) && !v.aimable(Side(1)) && v.aimable(NEUTRAL), "by hand: foes and things of no player");
    }

    /// A free-for-all battle with three players (two humans and a computer), each on its own side with one ship afloat.
    fn free_for_all(changeable: bool) -> World {
        use crate::commands::{Player, PlayerId, Players};
        let mut w = World::new();
        let mut table = Alliances::default();
        let mut list = std::collections::BTreeMap::new();
        for (i, (owner, human)) in [("A", true), ("B", true), ("C", false)].into_iter().enumerate() {
            table.add_player(owner, Side(i as u8));
            list.insert(PlayerId(i as u8), Player { side: Side(i as u8), human });
            w.spawn((crate::Ship::new(0, Side(i as u8)), FleetMember(0), Health { sections: vec![1.0], core: 1.0, destroyed: false, struck: false }));
        }
        w.insert_resource(table);
        w.insert_resource(Players { list, local: PlayerId(0), ..Default::default() });
        w.insert_resource(Roster { changeable, ..default() });
        w
    }

    /// #369 phase 3 D: the alliance icon is an order. Player 1 offers to player 0 and player 0 accepts by pressing back, whichever machine
    /// is local; a break then clears both directions. The sender is the command's player, never the local one.
    #[test]
    fn an_alliance_press_is_the_senders_whoever_plays_this_machine() {
        use crate::commands::{Kind, PlayerId, apply};
        let mut w = free_for_all(true);
        let (a, b) = (Side(0), Side(1));
        apply(&mut w, PlayerId(1), &Kind::Alliance { with: PlayerId(0) });
        assert!(w.resource::<Alliances>().offered(b, a) && !w.resource::<Alliances>().offered(a, b), "player 1's offer, not the local player's");
        apply(&mut w, PlayerId(0), &Kind::Alliance { with: PlayerId(1) });
        assert!(w.resource::<Alliances>().allied(a, b), "pressed back: allied");
        apply(&mut w, PlayerId(1), &Kind::Alliance { with: PlayerId(0) });
        assert!(w.resource::<Alliances>().hostile(a, b) && !w.resource::<Alliances>().offered(a, b), "a break clears both directions");
        apply(&mut w, PlayerId(0), &Kind::Alliance { with: PlayerId(2) });
        assert!(w.resource::<Alliances>().offered(a, Side(2)) && w.resource::<Alliances>().hostile(a, Side(2)), "a computer never answers");
    }

    /// The press is dropped on every machine alike where the interface would not offer it: a map that allows no change, a sender or a
    /// row with no ship afloat, a press on oneself or on a player not in the battle.
    #[test]
    fn an_alliance_press_the_interface_would_not_allow_is_dropped() {
        use crate::commands::{Kind, PlayerId, apply};
        let press = |w: &mut World, from: u8, with: u8| {
            let before = format!("{:?}", w.resource::<Alliances>().offers);
            apply(w, PlayerId(from), &Kind::Alliance { with: PlayerId(with) });
            before == format!("{:?}", w.resource::<Alliances>().offers)
        };
        assert!(press(&mut free_for_all(false), 1, 0), "a team map allows no change");
        let mut w = free_for_all(true);
        assert!(press(&mut w, 1, 1) && press(&mut w, 1, 9) && press(&mut w, 9, 1), "oneself, or a player not in the battle");
        let sunk: Vec<Entity> = w.query::<(Entity, &crate::Ship)>().iter(&w).filter(|(_, s)| s.side == Side(1)).map(|(e, _)| e).collect();
        for e in sunk {
            w.get_mut::<Health>(e).unwrap().destroyed = true;
        }
        assert!(press(&mut w, 1, 0) && press(&mut w, 0, 1), "player 1 has no ship afloat: its press, and a press on its row");
        assert!(!press(&mut w, 0, 2), "the live players still can");
    }

    #[test]
    fn the_lobby_team_starts_allied() {
        let group = |side, team| crate::Group { player: side as usize, slot: Some(side), side: Side(side), team, ..default() };
        let t = crate::scenario::battle_alliances(&[group(0, 1), group(1, 1), group(2, 2), group(3, -1), group(4, -1)], &[], None);
        assert!(t.allied(Side(0), Side(1)), "same lobby team");
        assert!(t.hostile(Side(0), Side(2)) && t.hostile(Side(1), Side(2)), "another team");
        assert!(t.hostile(Side(3), Side(4)), "slots on no team are each their own");
    }

    /// A thing of no player is allied with every player: never a target or a foe's dock, its mines bounce off every hull (they damage
    /// no one); only the human's own aim may still fire at it.
    #[test]
    fn a_thing_of_no_player_is_everyones_ally_but_can_be_fired_on_by_hand() {
        let mut t = Alliances::default();
        t.add_player("Hero", Side::Player);
        let nobody = t.side_or_neutral("NO PLAYER");
        for s in [Side::Player, Side(1)] {
            assert!(t.allied(nobody, s) && !t.targetable(s, nobody, false), "never a captain's target");
        }
        assert_eq!(nobody, NEUTRAL, "its base is a friendly dock");
        assert_eq!(t.owner(nobody), "NO PLAYER");
        assert!(t.targetable(Side::Player, nobody, true) && !t.targetable(Side::Player, Side::Player, true), "by hand: things of no player only");
    }

    /// Only the no-owner owner is everyone's ally; an owner that names no player of this battle (Border Dispute's base players when
    /// their slots are not in play) fights alone, hostile to every player and to other such owners.
    #[test]
    fn an_owner_outside_the_battle_fights_alone_and_only_no_owner_is_everyones_ally() {
        let mut t = Alliances::default();
        t.add_player("Hero", Side::Player);
        t.add_player("Raiders", Side(1));
        let (outsider, other) = (t.side_or_neutral("player 8"), t.side_or_neutral("player 9"));
        assert_eq!(outsider, t.side_or_neutral("player 8"), "the same side every time");
        for s in [Side::Player, Side(1), other] {
            assert!(t.hostile(outsider, s) && t.targetable(s, outsider, false), "hostile and a target");
        }
        for nobody in ["NO PLAYER", "", "No Player"] {
            assert_eq!(t.side_or_neutral(nobody), NEUTRAL, "{nobody:?}");
        }
        assert_eq!((t.owner(other), t.owner(outsider)), (Owner::from("player 9"), Owner::from("player 8")), "an outsider's side names it");
        assert_eq!((t.owner(Side(1)), t.owner(Side(77))), (Owner::from("Raiders"), Owner::default()), "a player's side names it; nobody's side is empty");
    }

    /// A skirmish's table: the map's allied pairs hold for slots nobody plays (each its own side), and the lobby's teams decide every
    /// pair of slots in play, whatever the map says; a map without pairs (an older import) works as before.
    #[test]
    fn the_maps_pairs_ally_unplayed_slots_and_the_lobby_decides_the_played_ones() {
        let group = |player, side, team| crate::Group { player, slot: Some(side), side: Side(side), team, ..default() };
        let players: Vec<serde_json::Value> = ["A", "B", "C", "D"].iter().map(|n| serde_json::json!({"name": n, "team": 5})).collect();
        let pairs = serde_json::json!([["A", "C"], ["A", "B"], ["C", "D"]]);
        let t = crate::scenario::battle_alliances(&[group(0, 0, 0), group(1, 1, 1)], &players, Some(&pairs));
        let side = |n: &str| t.side_of(n).unwrap();
        assert!(side("C") != side("D") && side("C").0 >= 2, "each unplayed slot its own side");
        assert!(t.allied(side("A"), side("C")) && t.allied(side("C"), side("D")), "the map's pairs");
        assert!(t.hostile(side("A"), side("B")), "played slots: the lobby's teams, not the map");
        assert!(t.hostile(side("B"), side("C")) && t.allied(side("C"), NEUTRAL), "the rest: only with itself and with no one");
        let old = crate::scenario::battle_alliances(&[group(0, 0, 0), group(1, 1, 5)], &players, None);
        let c = old.side_of("C").unwrap();
        assert!(c != Side(1) && old.allied(c, Side(1)) && old.hostile(c, Side(0)), "without pairs: a side of its own, allied with its team's group");
        assert_eq!(old.owner(c), "C", "each player's side names it");
        // Two lobby groups on C's team: C is allied with both, as with the side it used to share.
        let both = crate::scenario::battle_alliances(&[group(0, 0, 5), group(1, 1, 5)], &players, None);
        let c = both.side_of("C").unwrap();
        assert!(both.allied(c, Side(0)) && both.allied(c, Side(1)), "allied with every group of its team");
    }

    /// A map script's fleet (no lobby slot, on no team: Mousetrap's Procyon supply fleet) keeps the map's pairs: allied with the
    /// slots the map pairs it with, played or not, and hostile to the rest (#710).
    #[test]
    fn a_map_scripts_fleet_keeps_the_maps_allies() {
        let players: Vec<serde_json::Value> =
            [("Pirate1", 0), ("Procyon1", 1), ("Procyon2", 1), ("supply", -1)].iter().map(|(n, t)| serde_json::json!({"name": n, "team": t})).collect();
        let pairs = serde_json::json!([["Procyon1", "Procyon2"], ["Procyon1", "supply"], ["Procyon2", "supply"]]);
        let lobby = |player, side, team| crate::Group { player, slot: Some(side), side: Side(side), team, ..default() };
        let supply = crate::Group { player: 3, side: Side(5), team: -1, ..default() };
        let t = crate::scenario::battle_alliances(&[lobby(0, 0, 0), lobby(1, 1, 1), supply], &players, Some(&pairs));
        let side = |n: &str| t.side_of(n).unwrap();
        assert_eq!(side("supply"), Side(5));
        assert!(t.allied(side("supply"), side("Procyon1")), "the played ally");
        assert!(t.allied(side("supply"), side("Procyon2")), "the unplayed ally");
        assert!(t.hostile(side("supply"), side("Pirate1")), "the other team");
        assert!(t.hostile(side("Pirate1"), side("Procyon1")), "the lobby still decides the slots in play");
    }

    /// Two owners outside the battle never share a side: each gets its own, kept for the battle, and they are hostile to each other.
    #[test]
    fn two_outsiders_get_different_sides_and_are_hostile_to_each_other() {
        let t = Alliances::default();
        let names: Vec<String> = (0..OUTSIDERS.len()).map(|i| format!("player {i}")).collect();
        let sides: Vec<Side> = names.iter().map(|n| t.side_or_neutral(n)).collect();
        let mut distinct = sides.clone();
        distinct.sort_by_key(|s| s.0);
        distinct.dedup();
        assert_eq!(distinct.len(), names.len(), "no two share a side");
        assert_eq!(t.side_or_neutral("player 8"), sides[8], "the same name keeps its side");
        assert!(t.hostile(sides[8], sides[9]) && t.hostile(sides[9], sides[8]));
        assert!(Alliances::default().side_or_neutral("player 9") == Side(OUTSIDERS.start), "a new battle's table starts afresh");
    }

    /// #940, the original's relation test: a one-way offer is hostile, an offer both ways friendly; a lifeboat is friendly with every
    /// object whoever owns it; NO PLAYER is never hostile; `Any` passes every pair.
    #[test]
    fn the_relation_test_follows_the_owners_and_the_lifeboat_exception() {
        let (a, b) = (Side(1), Side(2));
        let mut t = Alliances::default();
        t.offer(a, b, true);
        assert!(t.alliance(a, b, Relation::Hostile) && t.alliance(b, a, Relation::Hostile), "a one-way offer is hostile, both ways round");
        assert!(!t.alliance(a, b, Relation::Friendly));
        t.offer(b, a, true);
        assert!(t.alliance(a, b, Relation::Friendly) && !t.alliance(a, b, Relation::Hostile), "allied both ways: friendly");
        let boat = Party { side: Side(3), lifeboat: true };
        for other in [Party::from(a), Party::from(Side(3)), Party::from(Side(9)), Party::from(NEUTRAL), Party { side: Side(4), lifeboat: true }] {
            assert!(t.alliance(boat, other, Relation::Friendly) && t.alliance(other, boat, Relation::Friendly), "a lifeboat is friendly to {other:?}");
            assert!(!t.hostile(boat, other) && !t.targetable(other, boat, true), "and never a target, by hand included");
        }
        assert_eq!(boat.side, Side(3), "it keeps its owner");
        for s in [a, b, Side(9), Side(200)] {
            assert!(!t.hostile(NEUTRAL, s) && !t.hostile(s, NEUTRAL), "NO PLAYER is never hostile to {s:?}");
        }
        for (x, y) in [(a, b), (a, Side(9)), (NEUTRAL, a)] {
            assert!(t.alliance(x, y, Relation::Any) && t.alliance(boat, y, Relation::Any));
        }
    }
}

//! Battle statistics (retail `GameStats`, docs/re/scoring-saves.md §3): per player the starting and ending fleet size, the kills by
//! object kind, the damage inflicted and received and the dock reservations. The rules' end text (missions) and the skirmish Game
//! Summary page (classic view) show them.
//! The simulation reports what it counts as `Tally` messages (a hit's core points, a gun, dragon or shot destroyed, a dock point
//! reserved); `combat::Destroyed` reports a ship, a rock or an island whose destruction began. PROVISIONAL: the bar art and the
//! kill-by-object-type table of the retail screen are not reproduced.
use bevy::prelude::*;
use std::collections::BTreeMap;

use crate::Ship;
use crate::Side;
use crate::combat::{Destroyed, Health};

/// The kind of an object whose destruction began, the kill table's second key ("Player Kill Count by World Object Type"): one per
/// world object class, a mounted gun lost with its section, a shot-down shell. An island is destroyed as a whole only when it has a
/// section vital to its survival (the armed asteroids, `combat::deaths`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Ship,
    Rock,
    Island,
    Dragon,
    Gun,
    /// A shell shot down (point defence, a blast).
    Shot,
}
impl Kind {
    /// What the summary's details line calls `n` of them.
    fn label(self, n: u32) -> String {
        let name = match self {
            Kind::Ship => "Ship",
            Kind::Rock => "Rock",
            Kind::Island => "Island",
            Kind::Dragon => "Dragon",
            Kind::Gun => "Gun",
            Kind::Shot => "Shot",
        };
        format!("{n} {name}{}", if n == 1 { "" } else { "s" })
    }
}

/// What the simulation tells the statistics, in the order it happens. A player is named by its side (`by`: the attacker's; None for
/// no player: a hit with no attacker, a rock's touch).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum Tally {
    /// A hit through the shared hit routine took `core` whole core hit points from ship `victim` (before minus after; section hit
    /// points are not counted). `by` the attacking player: a shell's owner, a blast's, a rammer's.
    Core { by: Option<Side>, victim: Entity, core: f32 },
    /// The destruction of `n` objects of `kind` began, credited to `by` (the kinds `combat::Destroyed` does not report: guns, dragons,
    /// shots).
    Kill { by: Option<Side>, kind: Kind, n: u32 },
    /// The docking routine reserved a dock point for ship `.0` (a re-pick of a nearer point reserves again).
    Dock(Entity),
}

/// Where systems write their `Tally`s; a world without the message (a unit test that does not count) drops them.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Tallies<'w> {
    out: Option<ResMut<'w, Messages<Tally>>>,
}
impl Tallies<'_> {
    pub fn write(&mut self, t: Tally) {
        if let Some(out) = self.out.as_mut() {
            out.write(t);
        }
    }
    /// One hit's count: `core` whole core points taken from `victim` and `guns` mounted guns lost with their sections.
    pub fn hit(&mut self, by: Option<Side>, victim: Entity, core: f32, guns: u32) {
        if core > 0.0 {
            self.write(Tally::Core { by, victim, core });
        }
        if guns > 0 {
            self.write(Tally::Kill { by, kind: Kind::Gun, n: guns });
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Line {
    /// The fleet list's length at battle launch.
    pub start: u32,
    /// The fleet list's length now (read when the summary opens).
    pub end: u32,
    /// Core hit points this player's hits took from ships of players it is not allied with both ways.
    pub inflicted: f32,
    /// Core hit points this player's ships lost, from any hit.
    pub taken: f32,
    /// Race of the player's first ship (picks the flag on the summary).
    pub race: String,
    /// The name the summary shows ([`SummaryName`] of the fleet's first ship); empty: the row's key (the owner) is shown.
    pub name: String,
    /// Objects whose destruction this player began, by kind (its own and its allies' count too).
    pub kills: BTreeMap<Kind, u32>,
    /// Not retail: ships this player's crews captured by boarding.
    pub taken_over: u32,
    /// Not retail: lifeboats this player's ships picked up (anyone's boats).
    pub rescued: u32,
    /// Dock points reserved for this player's ships. Kept, not shown: the summary has no dock column.
    pub docked: u32,
}
impl Line {
    /// The name the summary shows for the row keyed `key`.
    pub fn shown<'a>(&'a self, key: &'a str) -> &'a str {
        if self.name.is_empty() { key } else { &self.name }
    }
    /// Ships Sunk: the ship kills.
    pub fn sunk(&self) -> u32 {
        self.kills.get(&Kind::Ship).copied().unwrap_or(0)
    }
    /// The summary columns in retail order: Ships Sunk, Ships Left, Damage Inflicted, Damage Taken.
    pub fn cells(&self) -> [String; 4] {
        [self.sunk().to_string(), format!("{}/{}", self.end, self.start), format!("{:.0}", self.inflicted), format!("{:.0}", self.taken)]
    }
    /// Not retail: the line under a summary row: "Destroyed 2 Ships, 1 Rock · Captured 1 · Lifeboats 3", leaving out what is zero
    /// (no dock count: the original's summary shows none).
    pub fn details(&self) -> String {
        let mut parts = vec![];
        if !self.kills.is_empty() {
            let mut kills: Vec<_> = self.kills.iter().collect();
            kills.sort_by_key(|(kind, n)| (std::cmp::Reverse(**n), **kind));
            parts.push(format!("Destroyed {}", kills.iter().map(|(kind, n)| kind.label(**n)).collect::<Vec<_>>().join(", ")));
        }
        for (n, what) in [(self.taken_over, "Captured"), (self.rescued, "Lifeboats")] {
            if n > 0 {
                parts.push(format!("{what} {n}"));
            }
        }
        parts.join("  ·  ")
    }
}

#[derive(Resource, Default)]
pub struct GameStats {
    pub players: BTreeMap<String, Line>,
    /// The starting sizes are taken (on the first count of the battle).
    launched: bool,
    /// The match's statistics-off setting: nothing is counted but the ending fleet size. PROVISIONAL: no match setting sets it yet.
    pub off: bool,
}
impl GameStats {
    /// The summary table as text.
    pub fn table(&self) -> String {
        let mut s = format!("{:<22}{:>7}{:>7}{:>11}{:>9}\n", "", "Left", "Sunk", "Inflicted", "Taken");
        for (name, l) in &self.players {
            s += &format!("{:<22}{:>4}/{:<2}{:>7}{:>11.0}{:>9.0}\n", l.shown(name).chars().take(21).collect::<String>(), l.end, l.start, l.sunk(), l.inflicted, l.taken);
        }
        s
    }
    /// Per player and column: whether that cell shows the green bar. Observed on two retail summaries: the best value of each column
    /// is green, ties included (most sunk / left / inflicted, least taken); the rest are plain boxes. PROVISIONAL: only 2-player games seen.
    pub fn best(&self) -> Vec<[bool; 4]> {
        let key = |l: &Line| [l.sunk() as f32, l.end as f32 / l.start.max(1) as f32, l.inflicted.round(), -l.taken.round()];
        let top = self.players.values().map(key).fold([f32::MIN; 4], |a, k| std::array::from_fn(|i| a[i].max(k[i])));
        self.players.values().map(|l| std::array::from_fn(|i| key(l)[i] >= top[i])).collect()
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<GameStats>()
        .add_message::<Tally>()
        .add_message::<crate::lifeboats::PickedUp>()
        .add_message::<crate::boarding::Captured>()
        .add_systems(OnEnter(crate::menu::Screen::Battle), reset)
        .add_systems(FixedUpdate, collect.in_set(crate::battle::Step::Stats).run_if(in_state(crate::menu::Screen::Battle)));
}

fn reset(mut commands: Commands) {
    commands.insert_resource(GameStats::default());
}

/// The name the summary shows for the skirmish fleet a ship starts in ([`summary_name`]).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SummaryName(pub String);

/// The summary's name of a skirmish fleet: its lobby name (`lobby`: the human's typed name, or `None` for a computer, which shows as
/// `computer` and the map player index, "Computer 1"), else the map player's `name` (`map.json` `players[i].name`), else none.
/// Source: the two retail summaries measured (docs/re/scoring-saves.md section 3) show lobby names, "Computer 0" and "player 0".
/// PROVISIONAL: the number after "Computer" (the map player index here), and the map name as the fallback for a fleet with no
/// lobby slot (a quick `--map` battle, a map script's fleets); format 1 defines `players[i].name` as that fallback.
pub fn summary_name(lobby: Option<&Option<String>>, map_player: usize, map_name: Option<&str>, computer: &str) -> Option<String> {
    match lobby {
        Some(Some(typed)) if !typed.trim().is_empty() => Some(typed.clone()),
        Some(None) => Some(format!("{computer} {map_player}")),
        _ => map_name.filter(|n| !n.is_empty()).map(String::from),
    }
}

/// The key of a ship's row: its owner's name (`alliance::Alliances::owner`, one row per player, #792); a ship whose owner has no name
/// counts for "Your fleet" or "Enemy fleet" as the local player sees it.
fn owner(ours: bool, name: crate::names::Owner) -> String {
    if name.is_empty() { if ours { "Your fleet".into() } else { "Enemy fleet".into() } } else { name.to_string() }
}

/// Counts one step (docs/re/scoring-saves.md §3). Ships Left: each player's fleet list is its ships that are not lifeboats, bases or
/// scenery hulls and whose destruction has not begun; its length on the battle's first count is the starting size, and its length
/// now the ending size, so a sunk ship leaves it, a captured one moves to its captor and one arriving later joins its owner's.
/// Damage, kills and docks come from the step's `Tally`s and `combat::Destroyed`s and are skipped while statistics are off. A
/// player is credited only once it has a row (a fleet ship); a credit to no player (no attacker, the no-player owner without
/// ships) goes nowhere.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(crate) fn collect(
    mut stats: ResMut<GameStats>,
    lib: Res<crate::combat::Library>,
    (mut tallies, mut destroyed): (MessageReader<Tally>, MessageReader<Destroyed>),
    mut rescues: MessageReader<crate::lifeboats::PickedUp>,
    mut captures: MessageReader<crate::boarding::Captured>,
    ships: Query<(&Ship, &Health, Option<&SummaryName>, Has<crate::lifeboats::Lifeboat>)>,
    rocks: Query<(), With<crate::combat::Asteroid>>,
    islands: Query<(), With<crate::combat::ArmedBase>>,
    table: crate::alliance::Viewer,
) {
    let key = |side: Side| owner(table.friendly(side), table.owner(side));
    let stats = &mut *stats;
    let fleet = |s: &Ship, boat: bool| !boat && lib.classes[s.class].phys.max_speed > 0.0;
    for l in stats.players.values_mut() {
        l.end = 0;
    }
    for (s, h, map_name, boat) in &ships {
        if !fleet(s, boat) {
            continue;
        }
        let class = &lib.classes[s.class];
        let l = stats.players.entry(key(s.side)).or_default();
        if l.race.is_empty() {
            l.race = class.race.clone();
        }
        if let Some(n) = map_name.filter(|_| l.name.is_empty()) {
            l.name = n.0.clone();
        }
        if !h.destroyed {
            l.end += 1;
            if !stats.launched && !stats.off {
                l.start += 1;
            }
        }
    }
    stats.launched = true;
    let (tallies, destroyed): (Vec<Tally>, Vec<(Option<Side>, Entity)>) = (tallies.read().copied().collect(), destroyed.read().map(|d| (d.side, d.victim)).collect());
    let (rescues, captures): (Vec<Entity>, Vec<Entity>) = (rescues.read().map(|p| p.0).collect(), captures.read().map(|c| c.boarder).collect());
    if stats.off {
        return;
    }
    let players = &mut stats.players;
    for t in tallies {
        match t {
            Tally::Core { by, victim, core } => {
                let Some(victim) = ships.get(victim).ok().map(|s| s.0.side) else { continue };
                if let Some(l) = players.get_mut(&key(victim)) {
                    l.taken += core;
                }
                // Not dealt between players allied both ways (a player with itself; the no-player owner with everyone).
                if let Some(l) = by.filter(|by| !table.allied(*by, victim)).and_then(|by| players.get_mut(&key(by))) {
                    l.inflicted += core;
                }
            }
            Tally::Kill { by, kind, n } => {
                if let Some(l) = by.and_then(|by| players.get_mut(&key(by))) {
                    *l.kills.entry(kind).or_default() += n;
                }
            }
            Tally::Dock(e) => {
                if let Some(l) = ships.get(e).ok().and_then(|s| players.get_mut(&key(s.0.side))) {
                    l.docked += 1;
                }
            }
        }
    }
    // A ship, rock or island whose destruction began, credited to the player whose hit or touch began it (the shell's owner, not the firing
    // ship as it is now), own and allied kills too.
    for (by, victim) in destroyed {
        let kind = if ships.contains(victim) {
            Kind::Ship
        } else if rocks.contains(victim) {
            Kind::Rock
        } else if islands.contains(victim) {
            Kind::Island
        } else {
            continue;
        };
        if let Some(l) = by.and_then(|by| players.get_mut(&key(by))) {
            *l.kills.entry(kind).or_default() += 1;
        }
    }
    // Not retail: only fleet ships with a row count (bases and scenery hulls pick up boats too, but have no row).
    let fleet_row = |e: Entity| ships.get(e).ok().filter(|s| fleet(s.0, s.3)).map(|s| key(s.0.side));
    for by in rescues.into_iter().filter_map(fleet_row) {
        players.entry(by).or_default().rescued += 1;
    }
    for by in captures.into_iter().filter_map(fleet_row) {
        players.entry(by).or_default().taken_over += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Side;
    use crate::combat::Library;

    const A: Side = Side::Player;
    const B: Side = Side::Enemy;

    /// A world that counts: players "a" (`A`) and "b" (`B`), one synthetic class, `collect` on every update.
    fn world() -> (App, crate::data::Class) {
        let mut app = App::new();
        app.add_message::<Tally>()
            .add_message::<Destroyed>()
            .add_message::<crate::lifeboats::PickedUp>()
            .add_message::<crate::boarding::Captured>()
            .insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() })
            .init_resource::<GameStats>()
            .add_systems(Update, collect);
        let class = app.world().resource::<Library>().classes[0].clone();
        let mut table = crate::alliance::Alliances::default();
        table.add_player("a", A);
        table.add_player("b", B);
        app.insert_resource(table);
        (app, class)
    }
    fn ship(app: &mut App, class: &crate::data::Class, side: Side) -> Entity {
        app.world_mut().spawn((Ship::new(0, side), Health::new(class))).id()
    }
    fn begin_destruction(app: &mut App, e: Entity) {
        app.world_mut().get_mut::<Health>(e).unwrap().destroyed = true;
    }
    fn line<'a>(app: &'a App, key: &str) -> &'a Line {
        &app.world().resource::<GameStats>().players[key]
    }

    #[test]
    fn table_lists_every_player() {
        let mut s = GameStats::default();
        let mut l = Line { start: 3, end: 2, inflicted: 512.0, taken: 300.0, ..default() };
        l.kills.insert(Kind::Ship, 4);
        s.players.insert("Navy".into(), l);
        let t = s.table();
        assert!(t.contains("Navy") && t.contains("2/3") && t.contains("512"));
    }
    #[test]
    fn the_details_line_lists_kills_by_kind_and_skips_zeros_and_docks() {
        let mut l = Line { taken_over: 1, docked: 2, ..default() };
        l.kills.insert(Kind::Rock, 1);
        l.kills.insert(Kind::Ship, 2);
        assert_eq!(l.details(), "Destroyed 2 Ships, 1 Rock  ·  Captured 1", "no dock count on the summary");
        assert_eq!(Line::default().details(), "");
    }
    #[test]
    fn best_cells_match_the_retail_summaries() {
        // The two retail defeats: Computer 0 sunk 2/2 1201 65 vs player 0 sunk 0/1 0 1469; Computer 2 2/3 2340 1253 vs 1 0/2 1253 6566.
        let sunk = |n: u32, l: Line| Line { kills: [(Kind::Ship, n)].into(), ..l };
        let mut s = GameStats::default();
        s.players.insert("A".into(), sunk(0, Line { start: 2, end: 2, inflicted: 1201.0, taken: 65.0, ..default() }));
        s.players.insert("B".into(), sunk(0, Line { start: 1, end: 0, inflicted: 0.0, taken: 1469.0, ..default() }));
        assert_eq!(s.best(), vec![[true; 4], [true, false, false, false]]);
        s.players.insert("A".into(), sunk(2, Line { start: 3, end: 2, inflicted: 2340.0, taken: 1253.0, ..default() }));
        s.players.insert("B".into(), sunk(1, Line { start: 2, end: 0, inflicted: 1253.0, taken: 6566.0, ..default() }));
        assert_eq!(s.best(), vec![[true; 4], [false; 4]]);
        assert_eq!(s.players["A"].cells(), ["2", "2/3", "2340", "1253"].map(String::from));
    }
    #[test]
    fn a_fleet_shows_its_lobby_name_and_the_map_name_only_without_one() {
        let typed = Some("Jim".to_string());
        assert_eq!(summary_name(Some(&typed), 0, Some("Player 1"), "Computer").as_deref(), Some("Jim"));
        assert_eq!(summary_name(Some(&None), 1, Some("Player 2"), "Computer").as_deref(), Some("Computer 1"));
        assert_eq!(summary_name(Some(&Some("  ".into())), 0, Some("Player 1"), "Computer").as_deref(), Some("Player 1"), "an empty typed name");
        assert_eq!(summary_name(None, 3, Some("Pirates"), "Computer").as_deref(), Some("Pirates"), "no lobby slot");
        assert_eq!(summary_name(None, 3, Some(""), "Computer"), None);
    }

    /// #959 Tests: a fleet of 5 that loses 2 ships (destruction begun) and launches with 5: start 5, end 3. A ship arriving later
    /// joins the list (the end can pass the start); the start is not reduced.
    #[test]
    fn a_fleet_of_5_that_loses_2_ships_starts_5_and_ends_3() {
        let (mut app, class) = world();
        let fleet: Vec<Entity> = (0..5).map(|_| ship(&mut app, &class, A)).collect();
        app.update();
        begin_destruction(&mut app, fleet[0]);
        begin_destruction(&mut app, fleet[1]);
        app.update();
        assert_eq!((line(&app, "a").start, line(&app, "a").end), (5, 3));
        app.world_mut().despawn(fleet[0]); // gone after sinking: still not counted
        let _late = ship(&mut app, &class, A);
        app.update();
        assert_eq!((line(&app, "a").start, line(&app, "a").end), (5, 4), "a ship arriving later joins the list, not the start");
    }

    /// #959 Tests: a ship captured: end drops for the old owner and rises for the captor.
    #[test]
    fn a_captured_ship_moves_its_end_count_to_the_captor() {
        let (mut app, class) = world();
        let prize = ship(&mut app, &class, B);
        ship(&mut app, &class, A);
        app.update();
        assert_eq!([line(&app, "a").end, line(&app, "b").end], [1, 1]);
        app.world_mut().get_mut::<Ship>(prize).unwrap().side = A;
        app.update();
        assert_eq!([line(&app, "a").end, line(&app, "b").end], [2, 0]);
        assert_eq!([line(&app, "a").start, line(&app, "b").start], [1, 1], "the starting size stays");
    }

    /// #959 Tests: a hit between mutual allies adds no damage dealt but adds damage taken; a hostile hit of 17 core points adds 17
    /// to both.
    #[test]
    fn a_hit_between_mutual_allies_adds_damage_taken_only() {
        let (mut app, class) = world();
        let (a, b) = (ship(&mut app, &class, A), ship(&mut app, &class, B));
        app.update();
        app.world_mut().write_message(Tally::Core { by: Some(A), victim: b, core: 17.0 });
        app.update();
        assert_eq!((line(&app, "a").inflicted, line(&app, "b").taken), (17.0, 17.0), "hostile: dealt and taken");
        app.world_mut().resource_mut::<crate::alliance::Alliances>().offer(A, B, true);
        app.world_mut().write_message(Tally::Core { by: Some(A), victim: b, core: 5.0 });
        app.update();
        assert_eq!((line(&app, "a").inflicted, line(&app, "b").taken), (22.0, 22.0), "one-way alliance still counts as hostile");
        app.world_mut().resource_mut::<crate::alliance::Alliances>().offer(B, A, true);
        app.world_mut().write_message(Tally::Core { by: Some(A), victim: b, core: 8.0 });
        app.world_mut().write_message(Tally::Core { by: Some(A), victim: a, core: 3.0 }); // its own ship
        app.world_mut().write_message(Tally::Core { by: None, victim: a, core: 2.0 }); // a fire
        app.update();
        assert_eq!((line(&app, "a").inflicted, line(&app, "b").taken, line(&app, "a").taken), (22.0, 30.0, 5.0));
    }

    /// #959 Tests: a rock destroyed adds a kill (kind rock) for the shell's owner; a ship destroyed by its own owner's hit adds one
    /// for that owner. Guns, dragons and shots count under their own kinds; a credit to no player goes nowhere.
    #[test]
    fn a_rock_kill_counts_for_the_shells_owner_and_an_own_ship_kill_for_its_owner() {
        let (mut app, class) = world();
        let (a, a2) = (ship(&mut app, &class, A), ship(&mut app, &class, A));
        let rock = app.world_mut().spawn(crate::combat::Asteroid::new_for_test()).id();
        // The shell's owner is credited, whatever fired it: here a map mine (no ship, no base), owned by "a".
        let mine = app.world_mut().spawn_empty().id();
        app.update();
        app.world_mut().write_message(Destroyed { by: mine, victim: rock, side: Some(A) });
        begin_destruction(&mut app, a2);
        app.world_mut().write_message(Destroyed { by: a, victim: a2, side: Some(A) });
        app.world_mut().write_message(Tally::Kill { by: Some(A), kind: Kind::Gun, n: 2 });
        app.world_mut().write_message(Tally::Kill { by: None, kind: Kind::Gun, n: 1 });
        app.update();
        let l = line(&app, "a");
        assert_eq!(l.kills, [(Kind::Ship, 1), (Kind::Rock, 1), (Kind::Gun, 2)].into());
        assert_eq!((l.sunk(), l.end), (1, 1));
        assert_eq!(app.world().resource::<GameStats>().players.len(), 1, "no row for no player");
    }

    /// #959 Tests: a docker assigned twice (re-pick) to dock points: dock record 2 for its owner (not shown on the summary).
    #[test]
    fn a_docker_assigned_twice_records_2_docks_for_its_owner() {
        let (mut app, class) = world();
        let a = ship(&mut app, &class, A);
        app.update();
        app.world_mut().write_message(Tally::Dock(a));
        app.world_mut().write_message(Tally::Dock(a));
        app.update();
        assert_eq!(line(&app, "a").docked, 2);
        assert!(!line(&app, "a").details().contains('2'), "{}", line(&app, "a").details());
    }

    /// The statistics-off setting stops every count but the ending fleet size.
    #[test]
    fn statistics_off_counts_only_the_ending_fleet_size() {
        let (mut app, class) = world();
        app.world_mut().resource_mut::<GameStats>().off = true;
        let (a, b) = (ship(&mut app, &class, A), ship(&mut app, &class, B));
        app.update();
        app.world_mut().write_message(Tally::Core { by: Some(A), victim: b, core: 9.0 });
        app.world_mut().write_message(Tally::Dock(a));
        begin_destruction(&mut app, b);
        app.world_mut().write_message(Destroyed { by: a, victim: b, side: Some(A) });
        app.update();
        let (la, lb) = (line(&app, "a"), line(&app, "b"));
        assert_eq!((la.end, lb.end, la.start), (1, 0, 0));
        assert_eq!((la.inflicted, lb.taken, la.docked, la.sunk()), (0.0, 0.0, 0, 0));
    }

    /// The details line counts what happened to each fleet's own ships: a boat picked up and a capture by boarding (credited to the
    /// boarder, not to whoever a ship's row moves to); a stranger (no fleet ship) has no row.
    #[test]
    fn the_details_count_rescues_and_captures() {
        let (mut app, class) = world();
        let (a, b) = (ship(&mut app, &class, A), ship(&mut app, &class, B));
        let stranger = app.world_mut().spawn_empty().id();
        app.update();
        app.world_mut().write_message(crate::lifeboats::PickedUp(a));
        app.world_mut().write_message(crate::lifeboats::PickedUp(stranger));
        app.world_mut().write_message(crate::boarding::Captured { by: "a".into(), victim: "b".into(), unit: b, boarder: a });
        app.update();
        let stats = app.world().resource::<GameStats>();
        assert_eq!((stats.players["a"].rescued, stats.players["a"].taken_over), (1, 1));
        assert_eq!(stats.players.len(), 2, "no row for the stranger");
    }

    /// #792 round 5: a two-player skirmish without a script showed four rows (`player0`, `Enemy fleet`, `Your fleet`, `player1`) with
    /// the ships left swapped (0/2 and 2/0), because the console gave every ship a `MissionShip` mid-battle and the statistics took
    /// the new owner for a capture. Rows are keyed by the one owner (the side's player) and named after the map's players; a later
    /// `MissionShip` change does not move a ship.
    #[test]
    fn a_skirmish_summary_has_one_row_per_map_player_even_after_the_ships_mission_state_changes() {
        let (mut app, class) = world();
        let mut table = crate::alliance::Alliances::default();
        table.add_player("player0", A);
        table.add_player("player1", B);
        app.insert_resource(table);
        let mut ships = vec![];
        for (side, name) in [(A, "Player 1"), (B, "Player 2")] {
            for i in 0..2 {
                let member = crate::ship::FleetMember(i);
                ships.push(app.world_mut().spawn((Ship::new(0, side), Health::new(&class), member, SummaryName(name.into()))).id());
            }
        }
        app.update();
        for e in &ships {
            app.world_mut().entity_mut(*e).insert(crate::campaign::MissionShip::placed(-1, "ship".into()));
        }
        app.update();
        let stats = app.world().resource::<GameStats>();
        let rows: Vec<(&str, String)> = stats.players.iter().map(|(k, l)| (l.shown(k), l.cells()[1].clone())).collect();
        assert_eq!(rows, [("Player 1", "2/2".to_string()), ("Player 2", "2/2".to_string())]);
        assert!(stats.table().contains("Player 1") && !stats.table().contains("player0"), "{}", stats.table());
    }
}

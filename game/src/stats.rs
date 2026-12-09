//! Battle statistics (retail `GameStats`, docs/re/scoring-saves.md §3): per player the starting and ending fleet size, ships sunk,
//! damage inflicted and received. The rules' end text (missions) and the skirmish Game Summary page (classic view) show them.
//! PROVISIONAL: damage is hit points lost by hulls (sections + core) credited to the last shooter of that hull; the retail column set,
//! bar art and kill-by-object-type table are not reproduced (only ships are counted).
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap};

use crate::Ship;
use crate::combat::{Health, Hit};

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Line {
    pub start: u32,
    pub end: u32,
    pub sunk: u32,
    pub inflicted: f32,
    pub taken: f32,
    /// Race of the player's first ship (picks the flag on the summary).
    pub race: String,
    /// The name the summary shows ([`SummaryName`] of the fleet's first ship); empty: the row's key (the owner) is shown.
    pub name: String,
    /// Not retail: the summary's second line. Ships this player sank, by class name.
    pub kills: BTreeMap<String, u32>,
    /// Not retail: ships this player's crews captured by boarding.
    pub taken_over: u32,
    /// Not retail: lifeboats this player's ships picked up (anyone's boats).
    pub rescued: u32,
    /// Not retail: times this player's ships docked.
    pub docked: u32,
}
impl Line {
    /// The name the summary shows for the row keyed `key`.
    pub fn shown<'a>(&'a self, key: &'a str) -> &'a str {
        if self.name.is_empty() { key } else { &self.name }
    }
    /// The summary columns in retail order: Ships Sunk, Ships Left, Damage Inflicted, Damage Taken.
    pub fn cells(&self) -> [String; 4] {
        [self.sunk.to_string(), format!("{}/{}", self.end, self.start), format!("{:.0}", self.inflicted), format!("{:.0}", self.taken)]
    }
    /// Not retail: the line under a summary row: "Sank 2 Frigate, 1 Sloop · Captured 1 · Lifeboats 3 · Docked 2", leaving out what is
    /// zero; `pretty` turns a class name into what the player reads.
    pub fn details(&self, pretty: impl Fn(&str) -> String) -> String {
        let mut parts = vec![];
        if !self.kills.is_empty() {
            let mut kills: Vec<_> = self.kills.iter().collect();
            kills.sort_by_key(|(name, n)| (std::cmp::Reverse(**n), *name));
            parts.push(format!("Sank {}", kills.iter().map(|(name, n)| format!("{n} {}", pretty(name))).collect::<Vec<_>>().join(", ")));
        }
        for (n, what) in [(self.taken_over, "Captured"), (self.rescued, "Lifeboats"), (self.docked, "Docked")] {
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
    /// Per hull: (owner, hit points last frame, destroyed, last shooter's owner, docked last frame).
    hulls: HashMap<Entity, (String, f32, bool, Option<String>, bool)>,
}
impl GameStats {
    /// The summary table as text.
    pub fn table(&self) -> String {
        let mut s = format!("{:<22}{:>7}{:>7}{:>11}{:>9}\n", "", "Left", "Sunk", "Inflicted", "Taken");
        for (name, l) in &self.players {
            s += &format!("{:<22}{:>4}/{:<2}{:>7}{:>11.0}{:>9.0}\n", l.shown(name).chars().take(21).collect::<String>(), l.end, l.start, l.sunk, l.inflicted, l.taken);
        }
        s
    }
    /// Per player and column: whether that cell shows the green bar. Observed on two retail summaries: the best value of each column
    /// is green, ties included (most sunk / left / inflicted, least taken); the rest are plain boxes. PROVISIONAL: only 2-player games seen.
    pub fn best(&self) -> Vec<[bool; 4]> {
        let key = |l: &Line| [l.sunk as f32, l.end as f32 / l.start.max(1) as f32, l.inflicted.round(), -l.taken.round()];
        let top = self.players.values().map(key).fold([f32::MIN; 4], |a, k| std::array::from_fn(|i| a[i].max(k[i])));
        self.players.values().map(|l| std::array::from_fn(|i| key(l)[i] >= top[i])).collect()
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<GameStats>()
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

/// The key of a ship's row: its owner, as the rules (`MissionShip::owner`) or else its fleet (`FleetMember`) name it, so a ship keeps
/// its row when the console later gives it a `MissionShip` owned by the same fleet (#792); a ship of neither counts for "Your fleet"
/// or "Enemy fleet" as the local player sees it.
fn owner(ours: bool, m: Option<&crate::campaign::MissionShip>, member: Option<&crate::ship::FleetMember>) -> String {
    m.map(|m| m.owner.to_string()).or_else(|| member.map(|f| f.0.to_string())).unwrap_or_else(|| if ours { "Your fleet".into() } else { "Enemy fleet".into() })
}

pub(crate) fn collect(
    mut stats: ResMut<GameStats>,
    lib: Res<crate::combat::Library>,
    mut hits: MessageReader<Hit>,
    mut rescues: MessageReader<crate::lifeboats::PickedUp>,
    mut captures: MessageReader<crate::boarding::Captured>,
    ships: Query<
        (
            Entity,
            &Ship,
            &Health,
            Option<&crate::campaign::MissionShip>,
            Option<&crate::ship::FleetMember>,
            Option<&SummaryName>,
            Has<crate::blackhole::Swallowed>,
            Option<&crate::docking::Docker>,
        ),
        Without<crate::lifeboats::Lifeboat>,
    >,
    table: crate::alliance::Viewer,
) {
    let owners: HashMap<Entity, String> = ships.iter().map(|(e, s, _, m, f, ..)| (e, owner(table.friendly(s.side), m, f))).collect();
    for h in hits.read() {
        if let (Some(by), Some(entry)) = (owners.get(&h.shooter).cloned(), stats.hulls.get_mut(&h.victim)) {
            entry.3 = Some(by);
        }
    }
    // Only ships with a row count (bases and scenery hulls pick up boats too, but have no row).
    let row = |stats: &GameStats, e: &Entity| stats.hulls.get(e).map(|h| h.0.clone());
    for crate::lifeboats::PickedUp(by) in rescues.read() {
        if let Some(by) = row(&stats, by) {
            stats.players.entry(by).or_default().rescued += 1;
        }
    }
    for c in captures.read() {
        if let Some(by) = row(&stats, &c.boarder) {
            stats.players.entry(by).or_default().taken_over += 1;
        }
    }
    let stats = &mut *stats;
    for (e, s, h, _, _, map_name, swallowed, docker) in &ships {
        let docked = docker.is_some_and(|d| d.is_docked());
        let class = &lib.classes[s.class];
        if class.phys.max_speed <= 0.0 {
            continue; // bases and scenery hulls are not fleet ships
        }
        let hp = h.sections.iter().sum::<f32>() + h.core.max(0.0);
        let me = owners[&e].clone();
        let Some(entry) = stats.hulls.get_mut(&e) else {
            stats.hulls.insert(e, (me.clone(), hp, h.destroyed, None, docked));
            let l = stats.players.entry(me).or_default();
            if l.race.is_empty() {
                l.race = class.race.clone();
            }
            if let Some(n) = map_name.filter(|_| l.name.is_empty()) {
                l.name = n.0.clone();
            }
            l.start += 1;
            l.end += !h.destroyed as u32;
            continue;
        };
        if entry.0 != me {
            // Captured or transferred: it now counts for its new owner.
            let old = stats.players.entry(entry.0.clone()).or_default();
            old.end = old.end.saturating_sub(!entry.2 as u32);
            let new = stats.players.entry(me.clone()).or_default();
            new.end += !h.destroyed as u32;
            entry.0 = me.clone();
        }
        // A black hole's kill zeroes the core but counts as nobody's damage or kill (retail summary).
        let lost = if swallowed { 0.0 } else { (entry.1 - hp).max(0.0) };
        if lost > 0.0 {
            stats.players.entry(me.clone()).or_default().taken += lost;
            if let Some(by) = entry.3.clone() {
                stats.players.entry(by).or_default().inflicted += lost;
            }
        }
        if h.destroyed && !entry.2 {
            let l = stats.players.entry(me.clone()).or_default();
            l.end = l.end.saturating_sub(1);
            if let Some(by) = entry.3.clone().filter(|b| *b != me && !swallowed) {
                let l = stats.players.entry(by).or_default();
                l.sunk += 1;
                *l.kills.entry(class.name.clone()).or_default() += 1;
            }
        }
        if docked && !entry.4 {
            stats.players.entry(me.clone()).or_default().docked += 1;
        }
        entry.1 = hp;
        entry.2 = h.destroyed;
        entry.4 = docked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_lists_every_player() {
        let mut s = GameStats::default();
        s.players.insert("Navy".into(), Line { start: 3, end: 2, sunk: 4, inflicted: 512.0, taken: 300.0, ..default() });
        let t = s.table();
        assert!(t.contains("Navy") && t.contains("2/3") && t.contains("512"));
    }
    #[test]
    fn the_details_line_lists_what_happened_and_skips_zeros() {
        let mut l = Line { taken_over: 1, docked: 2, ..default() };
        l.kills.insert("Ship_Sloop".into(), 1);
        l.kills.insert("Ship_Frigate".into(), 2);
        let pretty = |n: &str| n.trim_start_matches("Ship_").to_string();
        assert_eq!(l.details(pretty), "Sank 2 Frigate, 1 Sloop  ·  Captured 1  ·  Docked 2");
        assert_eq!(Line::default().details(pretty), "");
    }
    #[test]
    fn best_cells_match_the_retail_summaries() {
        // The two retail defeats: Computer 0 sunk 2/2 1201 65 vs player 0 sunk 0/1 0 1469; Computer 2 2/3 2340 1253 vs 1 0/2 1253 6566.
        let mut s = GameStats::default();
        s.players.insert("A".into(), Line { start: 2, end: 2, sunk: 0, inflicted: 1201.0, taken: 65.0, ..default() });
        s.players.insert("B".into(), Line { start: 1, end: 0, sunk: 0, inflicted: 0.0, taken: 1469.0, ..default() });
        assert_eq!(s.best(), vec![[true; 4], [true, false, false, false]]);
        s.players.insert("A".into(), Line { start: 3, end: 2, sunk: 2, inflicted: 2340.0, taken: 1253.0, ..default() });
        s.players.insert("B".into(), Line { start: 2, end: 0, sunk: 1, inflicted: 1253.0, taken: 6566.0, ..default() });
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

    /// The summary's details line counts what happened to each fleet's own ships: a boat picked up, a docking (once per docking),
    /// a capture by boarding (credited to the boarder, not to whoever a ship's row moves to) and a kill by class.
    #[test]
    fn the_details_count_rescues_dockings_captures_and_kills() {
        use crate::combat::Library;
        let mut app = App::new();
        app.add_message::<Hit>()
            .add_message::<crate::lifeboats::PickedUp>()
            .add_message::<crate::boarding::Captured>()
            .insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() })
            .init_resource::<GameStats>()
            .add_systems(Update, collect);
        let class = app.world().resource::<Library>().classes[0].clone();
        let mut spawn = |side, owner: &str| app.world_mut().spawn((Ship::new(0, side), Health::new(&class), crate::ship::FleetMember(owner.into(), 0))).id();
        let (a, b) = (spawn(crate::Side::Player, "a"), spawn(crate::Side::Enemy, "b"));
        let stranger = app.world_mut().spawn_empty().id();
        app.update();
        app.world_mut().write_message(crate::lifeboats::PickedUp(a));
        app.world_mut().write_message(crate::lifeboats::PickedUp(stranger));
        app.world_mut().write_message(crate::boarding::Captured { by: "a".into(), victim: "b".into(), unit: b, boarder: a });
        app.world_mut().entity_mut(a).insert(crate::docking::Docker::docked_at(b));
        app.update();
        app.update();
        app.world_mut().write_message(Hit { shooter: a, victim: b });
        app.world_mut().get_mut::<Health>(b).unwrap().destroyed = true;
        app.update();
        let stats = app.world().resource::<GameStats>();
        let line = &stats.players["a"];
        assert_eq!((line.rescued, line.docked, line.taken_over), (1, 1, 1), "the stranger has no row; one docking counts once");
        assert_eq!(line.kills.get(&class.name), Some(&1));
        assert_eq!(stats.players.len(), 2, "no row for the stranger");
    }

    /// #792 round 5: a two-player skirmish without a script showed four rows (`player0`, `Enemy fleet`, `Your fleet`, `player1`) with
    /// the ships left swapped (0/2 and 2/0), because the console gave every ship a `MissionShip` mid-battle and the statistics took
    /// the new owner for a capture. Rows are keyed by fleet owner from the start and named after the map's players.
    #[test]
    fn a_skirmish_summary_has_one_row_per_map_player_even_after_the_console_names_the_ships() {
        use crate::combat::Library;
        let mut app = App::new();
        app.add_message::<Hit>()
            .add_message::<crate::lifeboats::PickedUp>()
            .add_message::<crate::boarding::Captured>()
            .insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() })
            .init_resource::<GameStats>()
            .add_systems(Update, collect);
        let class = app.world().resource::<Library>().classes[0].clone();
        let mut ships = vec![];
        for (side, owner, name) in [(crate::Side::Player, "player0", "Player 1"), (crate::Side::Enemy, "player1", "Player 2")] {
            for i in 0..2 {
                let member = crate::ship::FleetMember(owner.into(), i);
                ships.push((app.world_mut().spawn((Ship::new(0, side), Health::new(&class), member, SummaryName(name.into()))).id(), owner));
            }
        }
        app.update();
        // What the console's `attach_ship_state` does before its first command that needs the ships.
        for (e, owner) in &ships {
            app.world_mut().entity_mut(*e).insert(crate::campaign::MissionShip::placed(-1, "ship".into(), (*owner).into()));
        }
        app.update();
        let stats = app.world().resource::<GameStats>();
        let rows: Vec<(&str, String)> = stats.players.iter().map(|(k, l)| (l.shown(k), l.cells()[1].clone())).collect();
        assert_eq!(rows, [("Player 1", "2/2".to_string()), ("Player 2", "2/2".to_string())]);
        assert!(stats.table().contains("Player 1") && !stats.table().contains("player0"), "{}", stats.table());
    }
}

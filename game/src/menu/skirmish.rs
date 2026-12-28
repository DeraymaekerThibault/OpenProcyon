//! Skirmish lobby model: map list, player slots, races, fleets within the victory points and ship stats for the views.
use crate::data::MapDoc;
use crate::scenario::Race;
use bevy::math::ops;
use bevy::prelude::*;
use serde_json::Value;

use super::*;
use crate::profiles::{Profile, ShipProfile};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Human,
    Computer,
    /// Nobody there (the original's 'Open', free for another player to join) ...
    Open,
    /// ... and 'Close'd by the host. Both are empty in a single-player skirmish.
    Closed,
}

impl Kind {
    /// Fields ships.
    pub fn live(self) -> bool {
        matches!(self, Kind::Human | Kind::Computer)
    }
}

/// A pull-down cell of the lobby's player table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    Player(usize),
    Fleet(usize),
    Team(usize),
}
impl Cell {
    /// The lobby row the cell belongs to.
    pub fn row(self) -> usize {
        match self {
            Cell::Player(i) | Cell::Fleet(i) | Cell::Team(i) => i,
        }
    }
}

/// An entry of a lobby pull-down. Retail lists the current value first, then the others in a fixed order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Computer,
    Open,
    Close,
    Fleet(Race),
    Team(i32),
    /// The host's slot menu on a joined machine's row: the player's name (the current value; picks nothing).
    Seated,
    /// The host's slot menu on a joined machine's row: send that machine away (`NetSeats::slot_menu`).
    Kick,
}

/// The original's lobby has eight teams to pick from on free-for-all maps.
pub const TEAMS: i32 = 8;
/// Fleet slots the Ships / Crew / Arms screens show at once.
pub const SLOT_BAR: usize = 5;

/// One lobby row = one playable player of the map (docs/re/skirmish-setup.md).
#[derive(Clone, PartialEq, Debug)]
pub struct Slot {
    pub player: usize, // index in the map's player list
    pub name: String,
    pub kind: Kind,
    pub race: Race, // fleet type; `Unchosen` until picked
    pub team: i32,  // -1: on its own
    /// Which of the fleet type's ten flags the player flies (0-9); only the human slot's can be changed.
    pub flag: u8,
    pub fleet: Vec<String>,
    pub weapons: Vec<std::collections::BTreeMap<usize, String>>,
    /// The name picked from the ship-name drop-down per fleet entry (`None`: the default, see `ship_names`).
    pub names: Vec<Option<String>>,
    /// Named crew per fleet entry and post (`crew_arms::ROLES` order); posts left empty are filled by generic crew.
    pub crew: Vec<[Vec<String>; 8]>,
}

impl Slot {
    pub fn clear_fleet(&mut self) {
        self.fleet.clear();
        self.weapons.clear();
        self.names.clear();
        self.crew.clear();
    }
    pub fn truncate_fleet(&mut self, n: usize) {
        self.fleet.truncate(n);
        self.weapons.truncate(n);
        self.names.truncate(n);
        self.crew.truncate(n);
    }
    pub fn push_ship(&mut self, class: &str) {
        self.weapons.resize_with(self.fleet.len(), Default::default);
        self.names.resize_with(self.fleet.len(), Default::default);
        self.crew.resize_with(self.fleet.len(), Default::default);
        self.fleet.push(class.into());
        self.weapons.push(Default::default());
        self.names.push(None);
        self.crew.push(Default::default());
    }
    pub fn remove_ship(&mut self, i: usize) {
        self.fleet.remove(i);
        if i < self.weapons.len() {
            self.weapons.remove(i);
        }
        if i < self.names.len() {
            self.names.remove(i);
        }
        if i < self.crew.len() {
            self.crew.remove(i);
        }
    }
    /// The name of every fleet ship: the picked one, else the first name of the hull's pool that no other ship of the fleet bears.
    /// PROVISIONAL: the original's default looked random (two adds of the same hull gave different names).
    pub fn ship_names(&self, lib: &Library) -> Vec<Option<String>> {
        let mut taken: std::collections::HashSet<&str> = self.names.iter().flatten().map(String::as_str).collect();
        let mut out: Vec<Option<String>> = (0..self.fleet.len()).map(|i| self.names.get(i).cloned().flatten()).collect();
        for (i, n) in out.iter_mut().enumerate().filter(|(_, n)| n.is_none()) {
            *n = lib.names.get(&self.fleet[i]).and_then(|pool| pool.iter().find(|p| !taken.contains(p.as_str())).cloned());
            if let Some(n) = n {
                taken.insert(n);
            }
        }
        out
    }
    /// The pull-down's entries for fleet ship `i`: its hull's pool in order, without the name it bears.
    pub fn name_choices(&self, lib: &Library, i: usize) -> Vec<String> {
        let own = self.ship_names(lib).get(i).cloned().flatten();
        self.fleet.get(i).and_then(|c| lib.names.get(c)).map_or_else(Vec::new, |pool| pool.iter().filter(|n| Some(*n) != own.as_ref()).cloned().collect())
    }
    pub fn set_name(&mut self, i: usize, name: &str) {
        self.names.resize_with(self.fleet.len(), Default::default);
        if let Some(n) = self.names.get_mut(i) {
            *n = Some(name.into());
        }
    }
    /// The fitting of fleet entry `i`, created on demand.
    pub fn crew_mut(&mut self, i: usize) -> &mut [Vec<String>; 8] {
        if self.crew.len() <= i {
            self.crew.resize_with(i + 1, Default::default);
        }
        &mut self.crew[i]
    }
    /// Victory points the fleet costs: hulls, weapon swaps and named crew.
    pub fn spent(&self, lib: &Library) -> i64 {
        fleet_points(lib, &self.fleet, &self.weapons, &self.crew)
    }
    /// What Save writes for `kind`: the fleet's hulls only (stock guns, no crew), or the ship `i`'s crew or guns.
    pub fn profile_of(&self, kind: crate::profiles::Kind, i: usize) -> Profile {
        if kind == crate::profiles::Kind::Fleet {
            return Profile { name: String::new(), ships: self.fleet.iter().map(|c| ShipProfile { class: c.clone(), ..Default::default() }).collect() };
        }
        let ship =
            |i: usize| ShipProfile { class: self.fleet[i].clone(), crew: self.crew.get(i).cloned().unwrap_or_default(), arms: self.weapons.get(i).cloned().unwrap_or_default() };
        Profile { name: String::new(), ships: (i..(i + 1).min(self.fleet.len())).map(ship).collect() }
    }
    /// Load: a fleet replaces the fleet with its hulls (stock guns, no crew); crew or arms replace those of ship `i` (any ship of the
    /// same hull class). Refused, leaving the slot as it was, when
    /// the fleet would exceed the size limit or go over the victory points (a load that adds no cost always goes through), a hull is not
    /// on offer, or crew would be posted twice. PROVISIONAL: retail's over-budget Load is not measured.
    pub fn apply_profile(&mut self, kind: crate::profiles::Kind, p: &Profile, i: usize, lib: &Library, limit: u32, fleet_size: usize) -> Result<(), &'static str> {
        use crate::profiles::Kind;
        let mut next = self.clone();
        match kind {
            Kind::Fleet => {
                if p.ships.len() > fleet_size {
                    return Err("The fleet is larger than the fleet size limit.");
                }
                let offered = offered(lib, self.race);
                next.clear_fleet();
                for s in &p.ships {
                    if !offered.iter().any(|&ci| lib.classes[ci].name == s.class) {
                        return Err("The fleet has ships this fleet type cannot field.");
                    }
                    next.push_ship(&s.class);
                }
            }
            Kind::Crew | Kind::Arms => {
                let (Some(s), Some(own)) = (p.ships.first(), self.fleet.get(i)) else { return Err("Pick a ship first.") };
                if &s.class != own {
                    return Err("The file is for another ship.");
                }
                if kind == Kind::Crew {
                    let elsewhere = |id: &String| self.crew.iter().enumerate().any(|(j, c)| j != i && c.iter().flatten().any(|x| x == id));
                    if s.crew.iter().flatten().any(elsewhere) {
                        return Err("Some of the crew are posted on another ship.");
                    }
                    *next.crew_mut(i) = s.crew.clone();
                } else {
                    let class = lib.classes.iter().find(|c| &c.name == own).ok_or("Unknown ship.")?;
                    if s.arms.iter().any(|(&b, g)| !crate::crew_arms::bank_compatible(lib, class, b, g)) {
                        return Err("The weapons do not fit this ship.");
                    }
                    next.weapons.resize_with(self.fleet.len(), Default::default);
                    next.weapons[i] = s.arms.clone();
                }
            }
        }
        // A load that costs no more than what it replaces is always allowed (a fleet already over a lowered budget can still swap).
        if next.spent(lib) > i64::from(limit) && next.spent(lib) > self.spent(lib) {
            return Err("Not enough victory points.");
        }
        *self = next;
        Ok(())
    }
    /// Where a named crew member is posted in this fleet: (fleet entry, post).
    pub fn crew_at(&self, id: &str) -> Option<(usize, usize)> {
        self.crew.iter().enumerate().find_map(|(i, c)| c.iter().position(|r| r.iter().any(|x| x == id)).map(|r| (i, r)))
    }
}

/// The Load / Save dialog of the Ships, Crew and Arms screens (retail Fleet / Crew / Arms File Dialog Screen): the profiles on offer,
/// the picked one and the file name being typed.
#[derive(Clone, PartialEq, Debug)]
pub struct ProfileDialog {
    pub kind: crate::profiles::Kind,
    pub save: bool,
    pub files: Vec<crate::profiles::Profile>,
    pub picked: Option<usize>,
    pub name: String,
    pub scroll: usize,
    pub error: Option<&'static str>,
}

/// What the front end has chosen; read by the battle setup.
#[derive(Resource, Clone, Default)]
pub struct Skirmish {
    pub map: Option<String>,
    pub slots: Vec<Slot>,
    pub maps: Vec<(String, String, bool, usize)>, // id, name, open (MustAssembleFleet), playable players
    pub selected: usize,
    pub historical: bool,
    pub fleet_size: usize,
    /// Varies the computers' fleet draw (0 = the usual one): lobby scenarios set it so repeated runs are different samples.
    pub draw: u64,
    /// Victory points a fleet may cost (the setup's Victory Limit; ships spend their 'Victory Point Cost').
    pub victory_limit: u32,
    /// The selected map's `map.json`, typed (empty when none is selected).
    pub map_doc: crate::data::MapDoc,
    pub error: Option<&'static str>, // string id (or plain text) shown under the player list
    /// The open lobby pull-down, if any (its list is drawn under the cell; a click elsewhere closes it).
    pub dropdown: Option<Cell>,
    /// The fleet screen's ship-name pull-down is open.
    pub name_open: bool,
    /// The lobby's flag picker is open (retail: a modal gold frame with the fleet type's ten flags).
    pub flag_picker: bool,
    pub ship_pick: usize,
    /// A hull type has been clicked in Available Ships (retail starts with none: no preview, Add greyed).
    pub ship_chosen: bool,
    /// The info panel and preview show the fleet slot `fleet_pick` rather than the clicked hull type.
    pub view_slot: bool,
    pub fleet_pick: usize,
    /// First fleet slot shown in the bar of five.
    pub slot_scroll: usize,
    /// First row of the Create Skirmish map list.
    pub map_scroll: usize,
    pub arms_open: bool,
    /// The crew & arms screen opens on the Arms tab (else Crew).
    pub arms_tab: bool,
    /// The lobby's Map Description dialog ('Map Info') is open.
    pub map_info: bool,
    /// The Load / Save Fleet, Crew or Arms dialog, if open.
    pub profile: Option<ProfileDialog>,
    /// First row of the classic fixed-height ship list.
    pub scroll: usize,
    /// A network lobby's player names by row (`net::lobby` fills them); a human row with a name shows it instead of "Player".
    pub seat_names: Vec<String>,
    /// The row this machine's player holds in a network lobby (`me`); None: the first human row, as in a skirmish.
    pub seat: Option<usize>,
}

/// See [`Skirmish::place`].
pub(super) struct Place {
    /// `ship_pick`, `fleet_pick`, `scroll`, `slot_scroll`.
    picks: (usize, usize, usize, usize),
    /// `ship_chosen`, `view_slot`, `arms_open`.
    shown: (bool, bool, bool),
    seat_names: Vec<String>,
    seat: Option<usize>,
}

/// Victory points a fleet costs: its hulls, the weapon swaps per hull and the named crew (what the lobby shows as spent).
pub fn fleet_points(lib: &Library, fleet: &[String], weapons: &[std::collections::BTreeMap<usize, String>], crew: &[[Vec<String>; 8]]) -> i64 {
    fleet
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let class = lib.classes.iter().find(|c| &c.name == n)?;
            Some(i64::from(class.points) + weapons.get(i).map_or(0, |fit| crate::crew_arms::fitting_delta(lib, class, fit)))
        })
        .sum::<i64>()
        + crew.iter().flatten().flatten().map(|id| i64::from(crate::crew_arms::crew_points(id))).sum::<i64>()
}

/// A Create Skirmish slider (measured on the original: victory points 50-1000 in steps of 10, default 300; fleet size 1-10, default 5).
pub struct SliderRange {
    pub min: u32,
    pub max: u32,
    pub step: u32,
    pub default: u32,
}

impl SliderRange {
    pub fn step_value(&self, value: u32, steps: i32) -> u32 {
        (i64::from(value) + i64::from(steps) * i64::from(self.step)).clamp(i64::from(self.min), i64::from(self.max)) as u32
    }
    /// The value a knob at `fraction` (0 to 1) stands for, rounded to a step.
    pub fn at(&self, fraction: f32) -> u32 {
        let steps = ((self.max - self.min) / self.step) as f32;
        self.min + (fraction.clamp(0.0, 1.0) * steps).round() as u32 * self.step
    }
    /// Knob position, 0 (min) to 1 (max).
    pub fn fraction(&self, value: u32) -> f32 {
        (value.saturating_sub(self.min)) as f32 / (self.max - self.min) as f32
    }
}

pub const VICTORY_LIMIT: SliderRange = SliderRange { min: 50, max: 1000, step: 10, default: 300 };
pub const FLEET_SIZE: SliderRange = SliderRange { min: 1, max: 10, step: 1, default: 5 };

/// Ship classes the fleet screen offers for a race: those flagged `"skirmish"` (retail's own "Available in Multiplayer?"; mods can flag more).
pub fn offered(lib: &Library, race: Race) -> Vec<usize> {
    let Some(name) = race.class_name() else { return vec![] };
    let mut list: Vec<usize> = (0..lib.classes.len()).filter(|&i| lib.classes[i].race == name && lib.classes[i].skirmish).collect();
    // As the original's 'Available Ships': most expensive first (StarHammer, Man-O-War, Frigate, ...).
    list.sort_by(|&a, &b| lib.classes[b].points.cmp(&lib.classes[a].points).then_with(|| lib.classes[a].name.cmp(&lib.classes[b].name)));
    list
}

/// The guns computer captains may fit: the guns retail computers were seen to fit (`RETAIL_COMPUTER_GUNS`), then `data/ai/weapons.json`
/// (`{gun: true|false}`, merged key by key across mods) adds each gun it marks `true` and removes each it marks `false`.
fn computer_guns() -> Option<std::collections::HashSet<String>> {
    Some(allowed_guns(&crate::data::try_json(&crate::assets_dir().join("data/ai/weapons.json")).unwrap_or_default()))
}

/// The guns retail computers swapped in, read from 104 computer ships in 19 battle saves (docs/re/skirmish-setup.md): never a harpoon,
/// lancer, energy net or gravity charge, whatever the hull; Heavy fire launchers and Heavy cannons only at large budgets. PROVISIONAL: a
/// gun that never appeared may still be allowed.
pub(super) const RETAIL_COMPUTER_GUNS: &[&str] = &[
    "Gun_Carronade_Light",
    "Gun_Carronade_Med",
    "Gun_Carronade_Heavy",
    "Gun_Gattling_Light",
    "Gun_Plasma_Light",
    "Gun_Plasma_Med",
    "Gun_Plasma_Heavy",
    "Gun_CannonBall_Light",
    "Gun_CannonBall_Med",
    "Gun_CannonBall_Heavy",
    "Gun_ArcturianFire_Heavy",
    "Gun_StarMortar",
];

/// `RETAIL_COMPUTER_GUNS` with `list`'s changes: a gun marked `true` is added, one marked `false` removed, anything else ignored.
fn allowed_guns(list: &Value) -> std::collections::HashSet<String> {
    let mut guns: std::collections::HashSet<String> = RETAIL_COMPUTER_GUNS.iter().map(|g| g.to_string()).collect();
    for (gun, on) in list.as_object().into_iter().flatten() {
        match on.as_bool() {
            Some(true) => guns.insert(gun.clone()),
            Some(false) => guns.remove(gun),
            None => false,
        };
    }
    guns
}

/// A hull computers buy: armed, able to sail, and no Tender or Tug (none of these among 104 computer ships in retail battle saves; tenders
/// and tugs carry a gun or two, so "armed" alone let them in, and Weapon Barges have a MaxSpeed of 0.003). PROVISIONAL: tenders and tugs by
/// class name, the data has no support-ship flag.
fn computer_hull(class: &crate::data::Class) -> bool {
    !class.mounts.is_empty() && class.phys.max_speed > 1.0 && !class.name.contains("Tender") && !class.name.contains("Tug")
}

/// The guns a computer's swap draws from, by the stock gun's mount size (retail pools: 4 light, 3 medium and 8 heavy entries; a gun
/// listed twice has double weight). Other mounts (two-deck, point defence, mines, torpedoes, special) are never swapped.
fn swap_pool(mount: &str) -> &'static [&'static str] {
    if mount.starts_with("Light") {
        &["Gun_CannonBall_Light", "Gun_Gattling_Light", "Gun_Carronade_Light", "Gun_Plasma_Light"]
    } else if mount.starts_with("Medium") {
        &["Gun_CannonBall_Med", "Gun_Carronade_Med", "Gun_Plasma_Med"]
    } else if mount.starts_with("Heavy") {
        &[
            "Gun_CannonBall_Heavy",
            "Gun_CannonBall_Heavy",
            "Gun_Carronade_Heavy",
            "Gun_Carronade_Heavy",
            "Gun_Plasma_Heavy",
            "Gun_Plasma_Heavy",
            "Gun_ArcturianFire_Heavy",
            "Gun_StarMortar",
        ]
    } else {
        &[]
    }
}

/// The style roll's list (computer fleets): index drawn uniformly. Style 0 has six entries, 2, 1 and 5 one each; style 4 (cheap boats up to the
/// limit) joins when the points per free slot are under 30 and there are more than 6 slots; style 3 (a few big hulls) joins at 600+ points
/// with 4+ slots. The six-entry weight of style 0 comes from the original's data, not seen run (PROVISIONAL).
pub(super) fn style_list(points: i64, slots: i64) -> Vec<u8> {
    let mut list = vec![0, 0, 0, 0, 0, 0, 2, 1];
    if slots > 0 && points / slots < 30 && slots > 6 {
        list.push(4);
    }
    if points >= 600 && slots >= 4 {
        list.push(3);
    }
    list.push(5);
    list
}

/// Fractions (A, B) of the points left that a batch of styles 0-2 spends on hulls; `u` and `v` are the two fractional draws (style 2 draws one).
pub(super) fn batch_fractions(style: u8, u: f64, v: f64) -> (f64, f64) {
    match style {
        0 => (0.5 + 0.2 * u, 0.1 + 0.2 * v),
        1 => (0.45 + 0.1 * u, 0.2 + 0.2 * v),
        _ => (0.6 + 0.2 * u, 0.0),
    }
}

/// Hulls a batch tries to buy: |Gaussian| rounded (1.5 x), plus a minimum `m` (0.2 % of the points, at least 1), capped by the free slots but
/// never below `m`.
pub(super) fn hull_count(u1: f64, u2: f64, m: i64, slots: i64) -> i64 {
    // In f32 through `ops`, portable across platforms (#369): the draw decides which ships the computers buy.
    let z = f64::from(((-2.0 * ops::ln(u1 as f32)).sqrt() * ops::cos(std::f32::consts::TAU * u2 as f32)).abs());
    let n = (1.5 * z).round() as i64;
    (n.saturating_add(m)).min(slots).max(m)
}

/// A batch's per-hull price window (lowest, highest): around the batch's average hull price `avg`, but never above what is left of the
/// batch's hull allowance `room` (its first share A minus what this batch already spent: points left - R - B) except that every hull may
/// cost at least 22, and never above the points `cur` left.
pub(super) fn price_window(avg: i64, room: i64, cur: i64) -> (i64, i64) {
    let lo = (0.5 * avg as f64).round() as i64;
    let hi = (1.5 * avg as f64).round() as i64;
    let room = room.max(0);
    (lo.min(room), hi.min(room).max(HULL_PRICE_FLOOR).min(cur))
}
/// Every hull of a styles 0-2 batch may cost at least this much.
pub(super) const HULL_PRICE_FLOOR: i64 = 22;

/// Selection multiplier of styles 3 and 5 (the hull's price is only scaled in the choice; the points paid are the plain price).
fn race_multiplier(race: Race) -> f64 {
    match race {
        Race::Navy => 1.57,
        Race::Pirate => 1.72,
        Race::Procyon => 1.42,
        Race::Unchosen => 1.0,
    }
}

/// One fleet being built: the slot, the fleet random stream (one draw per random choice, in the order the rules list them) and the
/// rules that decide what is allowed.
struct Build<'a> {
    slot: &'a mut Slot,
    lib: &'a Library,
    seed: u64,
    limit: u32,
    fleet_size: usize,
    armed_only: bool,
    /// Fleet type whose crew roster the named crew come from.
    crew_race: Race,
    allowed: Option<std::collections::HashSet<String>>,
}

impl Build<'_> {
    fn draw(&mut self) -> u64 {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.seed >> 33
    }
    /// A draw as a fraction in [0, 1).
    fn fraction(&mut self) -> f64 {
        self.draw() as f64 / 2_147_483_648.0
    }
    fn left(&self) -> i64 {
        i64::from(self.limit) - self.slot.spent(self.lib)
    }
    /// One hull of the slot's race at random among those whose price (times `mult`) lies in [lo, hi]; no draw when none does.
    fn pick(&mut self, lo: f64, hi: f64, mult: f64) -> Option<usize> {
        let lib = self.lib;
        let fits: Vec<usize> = offered(lib, self.slot.race)
            .into_iter()
            .filter(|&c| (!self.armed_only || computer_hull(&lib.classes[c])) && (lo..=hi).contains(&(f64::from(lib.classes[c].points) * mult)))
            .collect();
        if fits.is_empty() {
            return None;
        }
        Some(fits[self.draw() as usize % fits.len()])
    }
    /// Buys the hull for its plain price; refused when it costs more than is left or the fleet is full.
    fn add(&mut self, class: usize) -> bool {
        if i64::from(self.lib.classes[class].points) > self.left() || self.slot.fleet.len() >= self.fleet_size {
            return false;
        }
        self.slot.push_ship(&self.lib.classes[class].name);
        // The original draws the new ship's name here; the remake names ships by pool order, so the draw is only kept for the stream's order.
        self.draw();
        true
    }
    /// Pick a hull in the window and buy it. False when none is found or it is refused (the loops stop then).
    fn buy(&mut self, lo: f64, hi: f64, mult: f64) -> bool {
        self.pick(lo, hi, mult).is_some_and(|c| self.add(c))
    }
    /// Weapon swaps of one ship: every light, medium or heavy bank gets exactly one draw from its mount size's pool.
    fn swap_ship(&mut self, ship: usize) {
        let lib = self.lib;
        let class = &lib.classes[lib.index(&self.slot.fleet[ship])];
        for (bank, first) in crate::crew_arms::selectable_banks(lib, class) {
            let stock = &class.mounts[first].gun;
            let Some(mount) = lib.guns.get(stock).and_then(|g| g.mount_type.as_deref()) else { continue };
            // Retail: every light, medium or heavy bank gets exactly one draw from its mount size's pool (no coin flip); the draw may
            // be the stock gun. Guns barred for the hull's race are redrawn, which is a uniform pick among the others.
            let pool: Vec<&str> = swap_pool(mount)
                .iter()
                .copied()
                .filter(|g| self.allowed.as_ref().is_none_or(|a| a.contains(*g)) && crate::crew_arms::bank_compatible(lib, class, bank, g))
                .collect();
            if pool.is_empty() {
                continue;
            }
            let gun = pool[self.draw() as usize % pool.len()];
            let stock_cost = i64::from(crate::crew_arms::bank_cost(lib, class, bank, stock).unwrap_or(0));
            // Kept only if points remain after the swap.
            if gun == stock || !crate::crew_arms::bank_cost(lib, class, bank, gun).is_some_and(|c| self.left() - (i64::from(c) - stock_cost) > 0) {
                continue;
            }
            self.slot.weapons.resize_with(self.slot.fleet.len(), Default::default);
            self.slot.weapons[ship].insert(bank, gun.to_string());
        }
    }
    /// Crew for one ship's posts, in post order, while points last.
    fn crew_ship(&mut self, ship: usize) {
        // Every crew comes from the roster of the human player's fleet type, computers' included (the original filters on the local
        // player's fleet type when it builds a computer fleet).
        let name = self.crew_race.class_name().unwrap_or("Navy");
        let class = &self.lib.classes[self.lib.index(&self.slot.fleet[ship])];
        let caps = crate::boarding::counts(&class.name);
        for (role, &cap) in caps.iter().enumerate() {
            while self.slot.crew_mut(ship)[role].len() < cap as usize {
                let budget = self.left();
                let used: Vec<String> = self.slot.crew.iter().flatten().flatten().cloned().collect();
                let skill = crate::crew_arms::post_skill_name(role);
                // Computers: 257 of 319 retail picks were rated exactly 7 in the post's skill and the 8-9s were all gunners, so they take
                // the best gunner and otherwise the crewman nearest 7. PROVISIONAL: the original's pick is not recovered.
                let armed_only = self.armed_only;
                let score = |id: &String| {
                    let a = crate::crew_arms::ability(id, skill).unwrap_or(0.0);
                    if armed_only && skill != "gunnery" { -(a - 0.7).abs() } else { a }
                };
                let best = crate::crew_arms::roster(name, 0)
                    .into_iter()
                    .filter(|id| !used.contains(id) && i64::from(crate::crew_arms::crew_points(id)) <= budget)
                    .max_by(|a, b| score(a).total_cmp(&score(b)).then_with(|| b.cmp(a)));
                let Some(id) = best else { break };
                self.slot.crew_mut(ship)[role].push(id);
            }
        }
    }
    /// Styles 0-2: up to five batches, each a share A of the points left for a few hulls priced in a window around their average, with
    /// a second share B as the room each hull may use. Each batch's new ships get their weapon swaps while more than the unspent rest R
    /// is left, then crew (which spends everything left on the first new ship's posts).
    fn batches(&mut self, style: u8) {
        for _ in 0..5 {
            let p = self.left();
            if p <= 0 {
                break;
            }
            let u = self.fraction();
            let v = if style == 2 { 0.0 } else { self.fraction() };
            let (a, b) = batch_fractions(style, u, v);
            let ai = (p as f64 * a).ceil() as i64;
            let bi = (p as f64 * b).ceil() as i64;
            let r = p - ai - bi;
            let m = ((p as f64 * 0.002).ceil() as i64).max(1);
            let slots = self.fleet_size as i64 - self.slot.fleet.len() as i64;
            let (u1, u2) = (self.fraction(), self.fraction());
            let t = hull_count(u1, u2, m, slots);
            let avg = ai / t.max(1);
            let first_new = self.slot.fleet.len();
            let mut added = 0;
            while added < t && self.left() > (p - ai).max(0) {
                let cur = self.left();
                let (lo, hi) = price_window(avg, cur - r - bi, cur);
                if !self.buy(lo as f64, hi as f64, 1.0) {
                    break;
                }
                added += 1;
            }
            for ship in first_new..self.slot.fleet.len() {
                if self.left() > r.max(0) {
                    self.swap_ship(ship);
                }
            }
            for ship in first_new..self.slot.fleet.len() {
                if self.left() > 0 {
                    self.crew_ship(ship);
                }
            }
        }
    }
    /// Style 3: a few big hulls (225-460 by the race's scaled price), then mid-size ones (95-225), each crewed as it is bought.
    fn big_hulls(&mut self, points: i64) {
        let l = self.fleet_size as f64;
        let a = (0.1 * l).ceil() as usize;
        let b = (0.35 * l).floor() as usize;
        let k = (0.33 * points as f64).floor() as i64;
        let mult = race_multiplier(self.slot.race);
        while self.slot.fleet.len() < a && self.left() > (points - k).max(0) {
            if !self.buy(225.0, self.left().min(460) as f64, mult) {
                break;
            }
            self.crew_ship(self.slot.fleet.len() - 1);
        }
        for _ in 0..b {
            if self.left() <= (points - 3 * k).max(0) || !self.buy(95.0, self.left().min(225) as f64, mult) {
                break;
            }
            self.crew_ship(self.slot.fleet.len() - 1);
        }
    }
    /// Styles 4 and 5: fill to the fleet limit while points last, cheap boats only (4, plain price up to 45) or any hull (5, scaled price
    /// up to 460, each crewed as it is bought).
    fn fill(&mut self, style: u8) {
        let mult = if style == 5 { race_multiplier(self.slot.race) } else { 1.0 };
        let cap = if style == 5 { 460 } else { 45 };
        while self.left() > 0 && self.slot.fleet.len() < self.fleet_size {
            if !self.buy(0.0, self.left().min(cap) as f64, mult) {
                break;
            }
            if style == 5 {
                self.crew_ship(self.slot.fleet.len() - 1);
            }
        }
    }
}

/// Auto Assign. Measured on the original (docs/re/skirmish-setup.md): it fills the fleet with hulls that fit the points still left,
/// mixing classes (300 points / 5 ships gave a Heavy Scout, a Heavy Escort and three Warsloops; 50 points two Torpedo Boats). Hulls it
/// adds itself also get weapon swaps (a hand-added ship only gets crew), and the points that remain buy named crew. The player's own
/// Auto Assign is PROVISIONAL (random hulls that fit). Computers follow the original's fleet build: a style roll, then that style's hull
/// batches or fills, weapon swaps (styles 0-2 only) and crew (`Build`, docs/re/skirmish-setup.md).
pub fn auto_build(slot: &mut Slot, limit: u32, fleet_size: usize, lib: &Library, salt: u64, armed_only: bool, crew_race: Race) {
    let allowed = if armed_only { computer_guns() } else { None };
    let seed = u64::from(limit) * 31 + fleet_size as u64 * 7 + 1 + salt * 977;
    let first_new = slot.fleet.len();
    let mut b = Build { slot, lib, seed, limit, fleet_size, armed_only, crew_race, allowed };
    if armed_only {
        // Computers (source: the original's fleet build, docs/re/skirmish-setup.md): a style is rolled first, then hulls are bought by
        // that style's rules; the style decides which later passes run (swaps only in styles 0-2).
        let slots = fleet_size.saturating_sub(first_new) as i64;
        let list = style_list(i64::from(limit), slots);
        let style = list[b.draw() as usize % list.len()];
        match style {
            0..=2 => b.batches(style),
            3 => b.big_hulls(i64::from(limit)),
            _ => b.fill(style),
        }
    } else {
        // Player Auto Assign: PROVISIONAL, plain random hulls that fit, then swaps, then crew (the original runs the computer's rules).
        while b.slot.fleet.len() < fleet_size {
            let budget = b.left();
            if !b.buy(0.0, budget as f64, 1.0) {
                break;
            }
        }
        for ship in first_new..b.slot.fleet.len() {
            b.swap_ship(ship);
        }
    }
    // Last pass: any crewman still affordable goes onto the posts left, ship by ship.
    for ship in 0..b.slot.fleet.len() {
        b.crew_ship(ship);
    }
}

pub fn pretty(name: &str) -> String {
    name.trim_start_matches("Ship_").replace('_', " ")
}

/// The name the menus show for the ship class `id`: the text its `display_name` (a string id) has in `strings` (the merged
/// `menu/strings.json`), else the id without `Ship_`, `_` read as spaces (also for a `display_name` the strings do not have).
pub fn shown_ship_name(id: &str, display_name: Option<&str>, strings: &Value) -> String {
    display_name.and_then(|d| strings[d].as_str()).map_or_else(|| pretty(id), String::from)
}

pub(super) fn ships_of(map: &MapDoc, player: usize) -> Vec<String> {
    map.ships.iter().filter(|s| s.player == Some(player as u64)).filter_map(|s| s.kind.clone()).collect()
}

/// Lobby rows of a map. Historical maps (MustAssembleFleet false) keep their pre-placed fleets and fixed fleet types: the only
/// choice is which side you take. Open maps start with you, one opponent and the other slots closed; fleet types come from the
/// map's team list (locked) or are chosen by the player (maps without teams start with no fleet type).
pub(super) fn new_slots(map: &MapDoc) -> Vec<Slot> {
    let open = map.assemble.unwrap_or(false);
    let teams = &map.teams;
    let mut slots: Vec<Slot> = map
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| p.playable.unwrap_or(false))
        .map(|(i, p)| {
            let team = p.team.unwrap_or(-1) as i32;
            let team_race = usize::try_from(team).ok().and_then(|t| teams.get(t)).map_or(Race::Unchosen, |t| Race::from_twt(t.race.unwrap_or(4)));
            // Historical maps name each player's race, or leave it open (4) and the team's race stands.
            let race = if open { team_race } else { Some(Race::from_twt(p.race.unwrap_or(4))).filter(|r| *r != Race::Unchosen).unwrap_or(team_race) };
            let fleet = if open { vec![] } else { ships_of(map, i) };
            Slot { player: i, name: p.name.as_deref().unwrap_or("").trim().into(), kind: Kind::Computer, race, team, flag: 0, fleet, weapons: vec![], names: vec![], crew: vec![] }
        })
        .collect();
    if let Some(h) = slots.first_mut() {
        h.kind = Kind::Human;
    }
    if !open {
        // Historical rows open on the flag with the row's own number among its type's ten, the same index `choose` gives a
        // computer. On Ambush the pirate fleets each fly a flag different from the pirates' base flag (observed in the
        // original); the exact number per row is inferred from that computer-row rule and not yet checked on the original.
        // A player who takes a row keeps that flag until picking another. Open maps still open every row on flag 0.
        for (row, s) in slots.iter_mut().enumerate() {
            s.flag = (row % 10) as u8;
        }
    }
    if open {
        // Retail: you alone, every other slot Open until a pull-down turns it into a Computer. Free-for-all maps start you as Navy, Team 1.
        for s in slots.iter_mut().skip(1) {
            s.kind = Kind::Open;
        }
        if let Some(h) = slots.first_mut().filter(|_| teams.is_empty()) {
            (h.race, h.team) = (Race::Navy, 0);
        }
        for s in slots.iter_mut().skip(1).filter(|_| teams.is_empty()) {
            (s.race, s.team) = (Race::Unchosen, -1);
        }
    }
    slots
}

impl Skirmish {
    /// Shows skirmish map `id` with its rows as the lobby opens them (`--host <port> --map <id>`). False when there is no such map.
    pub fn select_map(&mut self, id: &str) -> bool {
        let Some(at) = self.maps.iter().position(|m| m.0 == id) else { return false };
        (self.selected, self.historical) = (at, !self.maps[at].2);
        self.load_map();
        true
    }
    pub(super) fn load_map(&mut self) {
        self.map_doc = self.maps.get(self.selected).and_then(|m| MapDoc::load(&m.0)).unwrap_or_default();
        self.opening_rows();
    }
    /// The selected map's rows as a lobby opens them (`new_slots`). A previous match's seats, teams and fleets are dropped:
    /// Create Network Game picks the map, and the next hosted game starts from those rows again (`net::lobby`).
    pub(crate) fn opening_rows(&mut self) {
        self.slots = new_slots(&self.map_doc);
        self.error = None;
        (self.ship_pick, self.fleet_pick, self.scroll) = (0, 0, 0);
        (self.ship_chosen, self.view_slot) = (false, false);
        self.dropdown = None;
        self.flag_picker = false;
        self.slot_scroll = 0;
        self.arms_open = false;
        self.seat_names.clear();
        self.seat = None;
    }
    /// Where this machine's player is in the lobby and fleet screens: what `opening_rows` resets and a lobby update must not.
    pub(super) fn place(&self) -> Place {
        Place {
            picks: (self.ship_pick, self.fleet_pick, self.scroll, self.slot_scroll),
            shown: (self.ship_chosen, self.view_slot, self.arms_open),
            seat_names: self.seat_names.clone(),
            seat: self.seat,
        }
    }
    pub(super) fn put_place(&mut self, place: Place) {
        (self.ship_pick, self.fleet_pick, self.scroll, self.slot_scroll) = place.picks;
        (self.ship_chosen, self.view_slot, self.arms_open) = place.shown;
        (self.seat_names, self.seat) = (place.seat_names, place.seat);
    }
    /// The hull the Ship Information panel and the preview show: the picked fleet slot after clicking it (or adding a ship), else the
    /// clicked type, else nothing. Retail: the fleet screen opens blank.
    pub fn shown_class(&self, lib: &Library) -> Option<usize> {
        let h = self.human()?;
        if self.view_slot
            && let Some(name) = h.fleet.get(self.fleet_pick)
        {
            return lib.classes.iter().position(|c| &c.name == name);
        }
        self.ship_chosen.then(|| offered(lib, h.race).get(self.ship_pick).copied()).flatten()
    }
    /// Crew, Arms and Drop are greyed until the picked fleet slot holds a ship (retail, empty fleet).
    pub fn slot_filled(&self) -> bool {
        self.human().is_some_and(|h| self.fleet_pick < h.fleet.len())
    }
    /// Names the shown fleet ship (the human's) and closes the ship-name pull-down.
    pub fn pick_name(&mut self, name: &str) {
        let pick = self.fleet_pick;
        if let Some(h) = self.human_mut() {
            h.set_name(pick, name);
        }
        self.name_open = false;
    }
    /// Whether fleet types and teams are chosen by the players (free-for-all open maps); team maps lock both to the map's team list.
    pub fn free_teams(&self) -> bool {
        // The map's 'Is Alliance Change Allowed' (true on exactly the free-for-all maps); older imports fall back to 'no team list'.
        self.open() && self.map_doc.alliance_change.unwrap_or(self.map_doc.teams.is_empty())
    }
    /// On a free-for-all map, a machine that joins the network lobby takes team number `i` (its slot, as a new computer does) when
    /// its Open row has no team or shares one (that row keeps the map file's team, which can be the host's). PROVISIONAL: which team
    /// the original gives a joining machine is not read.
    pub fn own_team(&mut self, i: usize) {
        let taken = |t: i32| self.slots.iter().enumerate().any(|(j, s)| j != i && s.kind.live() && s.team == t);
        if self.free_teams()
            && let Some(team) = self.slots.get(i).map(|s| s.team)
            && (team < 0 || taken(team))
        {
            self.slots[i].team = i as i32;
        }
    }
    /// The entries of a pull-down, the current value first (as the original lists them). Empty = the cell is not editable.
    pub fn choices(&self, cell: Cell) -> Vec<Choice> {
        let open = self.open();
        match cell {
            Cell::Player(i) => match self.slots.get(i).map(|s| s.kind) {
                Some(Kind::Computer) if open => vec![Choice::Computer, Choice::Open, Choice::Close],
                Some(Kind::Open) => vec![Choice::Open, Choice::Close, Choice::Computer],
                Some(Kind::Closed) => vec![Choice::Close, Choice::Open, Choice::Computer],
                _ => vec![],
            },
            Cell::Fleet(i) if self.free_teams() && self.slots.get(i).is_some_and(|s| s.kind.live()) => {
                let now = self.slots[i].race;
                let mut v: Vec<Choice> = Race::PLAYABLE.into_iter().filter(|&r| r == now).chain(Race::PLAYABLE.into_iter().filter(|&r| r != now)).map(Choice::Fleet).collect();
                v.dedup();
                v
            }
            Cell::Team(i) if self.free_teams() && self.slots.get(i).is_some_and(|s| s.kind.live()) => {
                let now = self.slots[i].team;
                (0..TEAMS).filter(|&t| t == now).chain((0..TEAMS).filter(|&t| t != now)).map(Choice::Team).collect()
            }
            _ => vec![],
        }
    }
    pub fn choose(&mut self, cell: Cell, choice: Choice) {
        let was = self.slots.get(cell.row()).map(|s| (s.kind, s.race));
        self.choose_inner(cell, choice);
        // The original: a slot that becomes a Computer, or changes fleet type, flies flag number `slot` of its type's ten
        // (slots 8 and 9 never occur); nothing keeps two fleets of a type off one flag, the human's picker included.
        if let Some(s) = self.slots.get_mut(cell.row())
            && s.kind.live()
            && was != Some((s.kind, s.race))
        {
            s.flag = (cell.row() % 10) as u8;
        }
    }
    fn choose_inner(&mut self, cell: Cell, choice: Choice) {
        self.dropdown = None;
        self.error = None;
        let free = self.free_teams();
        match (cell, choice) {
            (Cell::Player(i), Choice::Computer | Choice::Open | Choice::Close) => {
                let Some(s) = self.slots.get_mut(i).filter(|s| s.kind != Kind::Human) else { return };
                match choice {
                    Choice::Computer if s.kind != Kind::Computer => {
                        s.kind = Kind::Computer;
                        if free && s.team < 0 {
                            // The original: Navy, Pirate, Procyon by slot, round again (the player is slot 0, Navy), and with no
                            // map team the slot number is the team, whoever else is on it.
                            s.race = Race::PLAYABLE[i % 3];
                            s.team = i as i32;
                        }
                    }
                    Choice::Computer => {}
                    _ => {
                        s.kind = if choice == Choice::Open { Kind::Open } else { Kind::Closed };
                        s.clear_fleet();
                        if free {
                            (s.race, s.team) = (Race::Unchosen, -1);
                        }
                    }
                }
            }
            (Cell::Fleet(i), Choice::Fleet(race)) if free => {
                if let Some(s) = self.slots.get_mut(i).filter(|s| s.race != race) {
                    s.race = race;
                    s.clear_fleet(); // a fleet only holds hulls of its fleet type
                }
            }
            (Cell::Team(i), Choice::Team(team)) if free => {
                if let Some(s) = self.slots.get_mut(i).filter(|s| s.team != team) {
                    // The original keeps the fleet on a free-for-all map (no team list fixes a race); its reset text belongs to
                    // a fleet type change.
                    s.team = team;
                }
            }
            _ => {}
        }
    }
    /// Scroll the slot bar by `d` slots, within the fleet size limit (retail shows five at a time).
    /// Scrolls the slot bar by `d` slots, keeping it inside the fleet.
    pub fn scroll_slots(&mut self, d: i32) {
        let max = self.fleet_size.saturating_sub(SLOT_BAR);
        self.slot_scroll = (self.slot_scroll as i64 + i64::from(d)).clamp(0, max as i64) as usize;
    }
    /// The profiles the dialog offers: a fleet's by fleet type, a ship's crew or arms by hull class.
    pub fn open_profile(&mut self, kind: crate::profiles::Kind, save: bool, lib: &Library) {
        use crate::profiles::Kind as K;
        let Some(h) = self.human() else { return };
        let ship = h.fleet.get(self.fleet_pick);
        if save && (h.fleet.is_empty() || (kind != K::Fleet && ship.is_none())) || !save && kind != K::Fleet && ship.is_none() {
            return;
        }
        let (offered, class) = (offered(lib, h.race), ship.cloned());
        let fits = |p: &Profile| match kind {
            K::Fleet => p.ships.iter().all(|s| offered.iter().any(|&ci| lib.classes[ci].name == s.class)),
            _ => p.ships.len() == 1 && Some(&p.ships[0].class) == class.as_ref(),
        };
        let files = crate::profiles::list(kind).into_iter().filter(fits).collect();
        self.profile = Some(ProfileDialog { kind, save, files, picked: None, name: String::new(), scroll: 0, error: None });
    }
    pub fn pick_profile(&mut self, n: usize) {
        if let Some(d) = self.profile.as_mut().filter(|d| n < d.files.len()) {
            d.picked = Some(n);
            d.error = None;
            if d.save {
                d.name = d.files[n].name.clone();
            }
        }
    }
    /// Save writes the typed name; Load applies the picked file. A refused load keeps the dialog open with the reason.
    pub fn do_profile(&mut self, lib: &Library) {
        let Some(d) = self.profile.clone() else { return };
        let (limit, size, pick) = (self.victory_limit, self.fleet_size, self.fleet_pick);
        let Some(h) = self.human_mut() else { return };
        let result = if d.save {
            let mut p = h.profile_of(d.kind, pick);
            p.name = d.name.clone();
            crate::profiles::write(d.kind, &p).map_err(|e| {
                warn!("could not save the profile: {e}");
                "Could not write the file."
            })
        } else if let Some(p) = d.picked.and_then(|n| d.files.get(n)) {
            h.apply_profile(d.kind, p, pick, lib, limit, size)
        } else {
            return;
        };
        match result {
            Ok(()) => {
                self.profile = None;
                if !d.save && d.kind == crate::profiles::Kind::Fleet {
                    (self.fleet_pick, self.slot_scroll, self.view_slot, self.name_open) = (0, 0, true, false);
                    self.show_picked_slot();
                }
            }
            Err(e) => self.profile.as_mut().unwrap().error = Some(e),
        }
    }
    pub fn show_picked_slot(&mut self) {
        if self.fleet_pick < self.slot_scroll {
            self.slot_scroll = self.fleet_pick;
        } else if self.fleet_pick >= self.slot_scroll + SLOT_BAR {
            self.slot_scroll = self.fleet_pick + 1 - SLOT_BAR;
        }
    }
    pub fn open(&self) -> bool {
        self.map_doc.assemble.unwrap_or(false)
    }
    /// The row this machine's player edits (the fleet screen, the flag, Auto Assign): its network lobby seat, else the first human row.
    pub fn me(&self) -> Option<usize> {
        self.seat.filter(|&i| i < self.slots.len()).or_else(|| self.slots.iter().position(|s| s.kind == Kind::Human))
    }
    pub fn human(&self) -> Option<&Slot> {
        self.me().map(|i| &self.slots[i])
    }
    pub fn human_mut(&mut self) -> Option<&mut Slot> {
        let i = self.me()?;
        self.slots.get_mut(i)
    }
    /// Victory points the human player has left to spend on ships ('Current Victory Points').
    pub fn points_left(&self, lib: &Library) -> i64 {
        i64::from(self.victory_limit) - self.human().map_or(0, |h| h.spent(lib))
    }
    /// Why the game cannot launch yet (a string id, or plain text), if so.
    pub fn launch_error(&self) -> Option<&'static str> {
        // A map with no playable player gives the lobby no row: nothing to start (the spawner would have no fleet to place).
        let Some(h) = self.human() else { return Some("This map has no playable player.") };
        if !self.slots.iter().any(|s| s.kind.live() && self.hostile(h, s)) {
            return Some("No opponent: open another slot on a different team.");
        }
        if self.open() {
            if h.race == Race::Unchosen {
                return Some("IDGS_TPFRONTENDTEXT01_PLEASE_SELECT_A_RACE");
            }
            if h.fleet.is_empty() {
                return Some("IDGS_TPFRONTENDTEXT_SCREENS_ERROR_FLEET");
            }
        }
        None
    }
    pub(super) fn hostile(&self, a: &Slot, b: &Slot) -> bool {
        b.kind.live() && rivals(a, b)
    }
    /// The battle: one group per open slot, each its own side in the alliance table (the human's first); slots of one team start
    /// allied (`scenario::spawn`), every other pair hostile (The Maw: Navy, Procyon and Pirates all fight each other).
    /// Historical maps use their pre-placed ships and positions; open maps use the assembled (or auto-built computer) fleets.
    pub fn plan(&self, lib: &Library) -> Vec<crate::Group> {
        // The first human row, not this machine's (`me`): a computer's fleet follows it, and must come out alike on every machine.
        let Some(h) = self.slots.iter().find(|s| s.kind == Kind::Human) else { return vec![] };
        let open = self.open();
        // The computer slots' sides in slot order: Enemy for the first, then Side(2), Side(3), ... The first human row is the
        // player's side; a second human (#369 phase 2 E) takes the next side like a computer, the same on every machine.
        let mut computers = 0;
        let first_human = self.slots.iter().position(|s| s.kind == Kind::Human);
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind.live())
            .map(|(slot, s)| {
                let (ships, ids, computer_build) = if !open {
                    let (ships, ids) = self.placed_fleet(s, lib);
                    (ships, ids, None)
                } else if s.fleet.is_empty() {
                    // A computer builds its fleet with the same routine as Auto Assign, inside the same budget.
                    let mut c = s.clone();
                    auto_build(&mut c, self.victory_limit, self.fleet_size, lib, s.player as u64 + 1 + self.draw * 101, true, h.race);
                    (c.fleet.iter().map(|n| (n.clone(), None, None)).collect(), vec![], Some((c.weapons.clone(), c.crew.clone())))
                } else {
                    let names = s.ship_names(lib);
                    (s.fleet.iter().zip(names).map(|(n, label)| (n.clone(), None, label)).collect(), vec![], None)
                };
                let side = if Some(slot) == first_human {
                    crate::Side::Player
                } else {
                    computers += 1;
                    crate::Side(computers)
                };
                // A built computer fleet keeps its weapons and its named crew (retail computer ships carry named crew; their speed and sight follow the posts).
                let (weapons, crew) = match computer_build {
                    Some(built) => built,
                    None if open => (s.weapons.clone(), s.crew.clone()),
                    None => (vec![], vec![]),
                };
                let race = if s.race == Race::Unchosen { crate::scenario::faction(&s.name).unwrap_or(Race::Unchosen) } else { s.race };
                crate::Group {
                    player: s.player,
                    slot: u8::try_from(slot).ok(),
                    side,
                    human: s.kind == Kind::Human,
                    race,
                    team: s.team,
                    row: Some((matches!(s.kind, Kind::Human).then(|| s.name.clone()), flag_icon(race, s.flag))),
                    ids,
                    ships,
                    weapons,
                    crew,
                }
            })
            .collect()
    }
    /// A historical map's pre-placed ships of slot `s` (class, position, name) and their ids. The first ship becomes the command ship:
    /// the one the map flags as primary (its Setup Ship rule), else map order.
    fn placed_fleet(&self, s: &Slot, lib: &Library) -> (Vec<(String, Option<[f32; 3]>, Option<String>)>, Vec<Option<i64>>) {
        let mut placed: Vec<_> = self.map_doc.ships.iter().filter(|o| o.player == Some(s.player as u64)).collect();
        placed.sort_by_key(|o| o.primary != Some(true));
        placed
            .into_iter()
            .filter_map(|o| Some(((o.kind.clone()?, Some([0, 1, 2].map(|i| o.pos.as_ref().and_then(|p| p.at(i)).unwrap_or(0.0) as f32)), o.name.clone()), o.id)))
            .filter(|(t, _)| lib.classes.iter().any(|c| c.name == t.0))
            .unzip()
    }
}

/// The fleets `--map <id>` plays on a historical map (fleets placed by the map, `assemble` false): the lobby's plan of the rows it opens
/// with (the first playable player human, the others computers), so the command line places the map's own fleets as a player launching
/// it from the lobby gets them (#939 step 9). None on an open map, whose fleets the command line gives, or one that places no ship for its playable players.
pub fn placed_fleets(map: &MapDoc, lib: &Library) -> Option<Vec<crate::Group>> {
    if map.assemble.unwrap_or(false) {
        return None;
    }
    let lobby = Skirmish { slots: new_slots(map), map_doc: map.clone(), ..Skirmish::default() };
    Some(lobby.plan(lib)).filter(|g| g.iter().any(|g| !g.ships.is_empty()))
}

/// Two rows that can fight: different players, not on one team (a team is shared only when it is 0 or more and equal).
fn rivals(a: &Slot, b: &Slot) -> bool {
    !(a.team >= 0 && a.team == b.team) && a.player != b.player
}

/// What the skirmish lobby makes of a map (`map.json`, and whether its folder has a `mission.json`: a mission is never listed), read
/// with the lobby's own rules (`skirmish_entry`, `new_slots`, `launch_error`): whether it lists, its rows, and why a listed map cannot start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LobbyCheck {
    /// The map is a campaign map (`MapDoc::is_campaign`): its `campaign`, else whether the folder has a `mission.json`.
    pub campaign: bool,
    /// The lobby lists the map: it is no campaign map and its folder has no `mission.json` (a mission is played from the Custom
    /// Missions list).
    pub listed: bool,
    /// The lobby's rows: the indices into `players` of the playable players, in order; the first is the human's.
    pub rows: Vec<usize>,
    /// A row after the first is a different player on another team than the first's (or on none), so an opponent can be opened.
    /// Without one the lobby refuses to start ("No opponent").
    pub opponent: bool,
    /// The rows of a historical map (`assemble` false, fleets placed by the map) whose player no placed `ships` entry names: their
    /// fleet is empty. Always empty for an open map (`assemble` true), whose players assemble fleets in the lobby.
    pub without_ships: Vec<usize>,
    /// Why a listed map cannot start, each at its place in `map.json` with a message: no players, no playable player, no opponent,
    /// a row without ships (above), and each team without a `race` on an open map whose teams are not free (the lobby takes the
    /// human's fleet type from the team and stops at `PLEASE_SELECT_A_RACE`). Empty when the map is not listed.
    pub problems: Vec<(crate::rules::check::JsonPath, String)>,
}

/// The [`LobbyCheck`] of a map's `map.json` value in a folder without a `mission.json` ([`lobby_check_folder`] with `false`).
/// Needs no assets.
pub fn lobby_check(map: &Value) -> LobbyCheck {
    lobby_check_folder(map, false)
}

/// The [`LobbyCheck`] of a map's `map.json` value whose folder has a `mission.json` when `mission`. Needs no assets.
pub fn lobby_check_folder(map: &Value, mission: bool) -> LobbyCheck {
    use crate::rules::check::JsonPath;
    let doc = MapDoc::from_value(map);
    let slots = new_slots(&doc);
    let rows: Vec<usize> = slots.iter().map(|s| s.player).collect();
    let opponent = slots.first().is_some_and(|h| slots.iter().skip(1).any(|s| rivals(h, s)));
    let without_ships: Vec<usize> = if doc.assemble.unwrap_or(false) { vec![] } else { rows.iter().copied().filter(|&i| ships_of(&doc, i).is_empty()).collect() };
    let campaign = doc.is_campaign(mission);
    let listed = !mission && !campaign;
    let mut problems = vec![];
    if listed {
        let players = JsonPath::default().key("players");
        if doc.players.is_empty() {
            problems.push((players, "the map has no players: the lobby has no row and a battle on it cannot start (add players, at least two `playable`)".to_string()));
        } else if rows.is_empty() {
            problems.push((players, "no player is `playable`: the lobby's rows are the playable players, so nobody can take the map".to_string()));
        } else if !opponent {
            let message = "no opponent: the lobby needs a second playable player on another team than the first one's (or on none); it refuses to start with \"No opponent\"";
            problems.push((players, message.to_string()));
        }
        for &i in &without_ships {
            let name = doc.players[i].name.as_deref().map_or(String::new(), |n| format!(" ({n})"));
            let message = format!(
                "player {i}{name} is playable on a historical map (`assemble` false) but no entry of `ships` names it, so its fleet is empty (place ships with `\"player\": {i}`, or make the map open with `assemble`)"
            );
            problems.push((JsonPath::default().key("players").index(i), message));
        }
        // An open map whose fleet types are not free takes each row's fleet type from its team (free: `alliance_change`, or no teams).
        let free = doc.alliance_change.unwrap_or(doc.teams.is_empty());
        if doc.assemble == Some(true) && !free {
            for (i, t) in map["teams"].as_array().into_iter().flatten().enumerate().filter(|(_, t)| t["race"].as_u64().is_none()) {
                let name = t["name_id"].as_str().map_or(String::new(), |n| format!(" ({n})"));
                let message = format!(
                    "team {i}{name} has no `race`: the skirmish lobby takes each team's fleet type from it and cannot start the map (set the team's `race`, or make the map free-for-all with `alliance_change`)"
                );
                problems.push((JsonPath::default().key("teams").index(i).key("race"), message));
            }
        }
    }
    LobbyCheck { campaign, listed, rows, opponent, without_ships, problems }
}

/// The skirmish list: every map that is not a campaign map (the original filters its map lists by the map's campaign flag, #939),
/// sorted by id, with whether it is open (`assemble`: the Open radio button lists those, Historical the rest) and its playable player
/// count (the original's 'Players' column; ports and towns excluded).
pub fn skirmish_maps() -> Vec<(String, String, bool, usize)> {
    let mut maps: Vec<(String, String, bool, usize)> = std::fs::read_dir(assets_dir().join("maps"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = crate::data::try_json(&e.path().join("map.json"))?;
            skirmish_entry(e.file_name().to_string_lossy().into(), &m, e.path().join("mission.json").is_file())
        })
        .collect();
    maps.sort();
    maps
}

/// One row of [`skirmish_maps`] from a map's `map.json`; none for a campaign map (`MapDoc::is_campaign`) or a folder with a
/// `mission.json` (`mission`): a mission, whose players are in that file, is played from the Custom Missions list, not the lobby.
pub(super) fn skirmish_entry(id: String, map: &Value, mission: bool) -> Option<(String, String, bool, usize)> {
    let m = crate::data::MapDoc::from_value(map);
    (!mission && !m.is_campaign(mission)).then(|| (id, m.name_or_empty().into(), m.assemble.unwrap_or(false), m.playable_players()))
}

/// The fleet screen's ship information, as the original lists it.
#[derive(Debug, PartialEq)]
pub struct ShipStats {
    pub hit_points: u32,
    pub max_speed_kmh: u32,
    /// String id of the turning grade ('IDGS_TPFRONTENDTEXT_TURNINGRATE_*').
    pub turning: &'static str,
    pub crew: u32,
    pub heavy: usize,
    pub medium: usize,
    pub light: usize,
    pub points: u32,
}

/// Stats for one class: hit points = core plus every damage section, speed = WOT MaxSpeed (m/s) in km/h, crew = all crew posts,
/// guns counted by the mount type's size word (dual and non-selectable mounts included), point cost = 'Victory Point Cost'.
/// Matches the original's Navy Frigate panel (3150, 21 km/h, Average, 23, 6/6/9, 131). PROVISIONAL: the turning grade bands on
/// MaxAngularAcceleration are anchored on that one panel (frigate 0.609 = Average).
pub fn ship_stats(lib: &Library, ci: usize) -> ShipStats {
    let c = &lib.classes[ci];
    let size = |word: &str| c.mounts.iter().filter(|m| lib.guns.get(&m.gun).and_then(|g| g.mount_type.as_deref()).is_some_and(|t| t.contains(word))).count();
    let a = c.phys.max_ang_acc;
    let turning = match a {
        _ if a < 0.35 => "IDGS_TPFRONTENDTEXT_TURNINGRATE_VERYPOOR",
        _ if a < 0.55 => "IDGS_TPFRONTENDTEXT_TURNINGRATE_POOR",
        _ if a < 1.5 => "IDGS_TPFRONTENDTEXT_TURNINGRATE_AVERAGE",
        _ if a < 4.0 => "IDGS_TPFRONTENDTEXT_TURNINGRATE_GOOD",
        _ => "IDGS_TPFRONTENDTEXT_TURNINGRATE_VERYGOOD",
    };
    ShipStats {
        hit_points: (c.core_hp + c.sections.iter().map(|s| s.hp).sum::<f32>()).round() as u32,
        max_speed_kmh: (c.phys.max_speed * 3.6).round() as u32,
        turning,
        crew: c.crew_posts,
        heavy: size("Heavy"),
        medium: size("Medium"),
        light: size("Light"),
        points: c.points,
    }
}

/// First flag icon of a fleet type's block of ten (`FrontEnd_Flag_*Icon_NN`): Navy 0, Pirate 10, Procyon 20, plus the slot's flag.
pub fn flag_icon(race: Race, flag: u8) -> usize {
    race.flag_base() + usize::from(flag)
}

#[cfg(test)]
mod ai_weapon_tests {
    use super::{RETAIL_COMPUTER_GUNS, allowed_guns, swap_pool};
    #[test]
    fn swap_pools_by_mount_size() {
        assert_eq!(swap_pool("Light Mount").len(), 4);
        assert_eq!(swap_pool("Medium Mount").len(), 3);
        let heavy = swap_pool("Heavy Mount");
        assert_eq!(heavy.len(), 8);
        let count = |g: &str| heavy.iter().filter(|x| **x == g).count();
        assert_eq!((count("Gun_CannonBall_Heavy"), count("Gun_Carronade_Heavy"), count("Gun_Plasma_Heavy"), count("Gun_StarMortar")), (2, 2, 2, 1));
        assert!(swap_pool("Non-Selectable Light Mount").is_empty());
        assert!(swap_pool("Non-Selectable Special Mount").is_empty());
    }
    /// `data/ai/weapons.json` changes the retail list: `true` adds a gun, `false` removes one, the rest of the retail list stays.
    #[test]
    fn the_ai_weapons_file_adds_to_and_removes_from_the_retail_list() {
        let retail: std::collections::HashSet<String> = RETAIL_COMPUTER_GUNS.iter().map(|g| g.to_string()).collect();
        assert_eq!(allowed_guns(&serde_json::Value::Null), retail, "no file: the retail list");
        let got = allowed_guns(&serde_json::json!({"Gun_Spark_Light": true, "Gun_StarMortar": false, "Gun_Gattling_Light": "yes"}));
        assert!(got.contains("Gun_Spark_Light") && !got.contains("Gun_StarMortar"));
        assert_eq!(got.len(), retail.len(), "one added, one removed, a value that is no bool changes nothing");
        assert!(got.contains("Gun_Gattling_Light"));
    }
}

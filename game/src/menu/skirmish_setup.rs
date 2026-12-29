//! A whole skirmish setup as data (#369 Phase 1): what the lobby holds when Launch is pressed. One type for the command-log header
//! (a menu-built battle replays with `--replay <file>` alone), the JSON form of `--lobby`, and later what a host's lobby sends.
//!
//! Identifiers only, never text from the game files: map id, ship class ids, gun keys and crew keys; a ship's picked name is its
//! position in the hull's name list. Player names are not kept. Computer fleets are not written: the lobby draws them at launch from
//! `draw` and the game data (`Skirmish::plan`), so a setup replays only on the same data (and mods). PROVISIONAL: the layout.
//!
//! ```json
//! {"map":"border_dispute","points":1000,"limit":10,"draw":0,"slots":[
//!   {"kind":"human","race":"navy","team":1,"flag":0,"fleet":[{"class":"Ship_Navy_Frigate","guns":{"3":"<gun key>"},"name":2,"crew":[["<crew key>"],[]]}]},
//!   {"kind":"computer","race":"pirate","team":2,"flag":0}]}
//! ```
use super::*;
use crate::scenario::Race;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Most crew keys one post may hold in a setup: a damaged file cannot ask for unbounded work.
const MAX_CREW_PER_POST: usize = 16;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkirmishSetup {
    pub map: String,
    /// Victory points (the lobby's slider).
    pub points: u32,
    /// Fleet size limit.
    pub limit: usize,
    /// Varies the fleets the computers draw (`Skirmish::draw`).
    #[serde(default)]
    pub draw: u64,
    /// Every lobby row of the map, in order.
    pub slots: Vec<SlotSetup>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    Human,
    Computer,
    Open,
    Closed,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotSetup {
    pub kind: SlotKind,
    /// Fleet type; left out while none is chosen.
    #[serde(default, skip_serializing_if = "unchosen")]
    pub race: Race,
    /// -1: on its own.
    pub team: i32,
    pub flag: u8,
    /// The ships the player picked (empty for computers: their fleets are drawn at launch).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fleet: Vec<ShipSetup>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShipSetup {
    /// Ship class id.
    pub class: String,
    /// Swapped guns: weapon bank (`Mount::bank`) to gun key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "bank_keys")]
    pub guns: BTreeMap<usize, String>,
    /// The picked name: its position in the hull's name list. Left out: the default name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<usize>,
    /// Named crew keys per post (`crew_arms::ROLES` order), trailing empty posts left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crew: Vec<Vec<String>>,
}

/// The gun swaps as JSON writes them, banks as string keys (`"29"`). Read through strings, so they also read inside a network message
/// (an internally tagged enum, which serde buffers, and whose buffer no longer turns a string key into a number).
fn bank_keys<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<usize, String>, D::Error> {
    let raw = BTreeMap::<String, String>::deserialize(d)?;
    raw.into_iter().map(|(k, v)| k.parse().map(|k| (k, v)).map_err(|_| serde::de::Error::custom(format!("weapon bank {k:?} is not a number")))).collect()
}

fn unchosen(r: &Race) -> bool {
    *r == Race::Unchosen
}

impl SlotKind {
    fn of(k: Kind) -> Self {
        match k {
            Kind::Human => SlotKind::Human,
            Kind::Computer => SlotKind::Computer,
            Kind::Open => SlotKind::Open,
            Kind::Closed => SlotKind::Closed,
        }
    }
    fn kind(self) -> Kind {
        match self {
            SlotKind::Human => Kind::Human,
            SlotKind::Computer => Kind::Computer,
            SlotKind::Open => Kind::Open,
            SlotKind::Closed => Kind::Closed,
        }
    }
}

impl SkirmishSetup {
    /// The JSON form (`--lobby '{...}'`).
    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("lobby setup: {e}"))
    }

    /// What the lobby holds now (the map it shows, its sliders and every row).
    pub fn capture(sk: &Skirmish, lib: &Library) -> Option<Self> {
        let map = sk.maps.get(sk.selected)?.0.clone();
        // A historical map's fleets are its placed ships, not the players' picks: they stay out of the setup.
        let open = sk.open();
        let slots = sk
            .slots
            .iter()
            .map(|s| SlotSetup {
                kind: SlotKind::of(s.kind),
                race: s.race,
                team: s.team,
                flag: s.flag,
                fleet: s
                    .fleet
                    .iter()
                    .filter(|_| open)
                    .enumerate()
                    .map(|(i, class)| {
                        let pool = lib.names.get(class);
                        let name = s.names.get(i).cloned().flatten().and_then(|n| pool.and_then(|p| p.iter().position(|x| *x == n)));
                        let mut crew: Vec<Vec<String>> = s.crew.get(i).map(|c| c.to_vec()).unwrap_or_default();
                        while crew.last().is_some_and(Vec::is_empty) {
                            crew.pop();
                        }
                        ShipSetup { class: class.clone(), guns: s.weapons.get(i).cloned().unwrap_or_default(), name, crew }
                    })
                    .collect(),
            })
            .collect();
        Some(SkirmishSetup { map, points: sk.victory_limit, limit: sk.fleet_size, draw: sk.draw, slots })
    }

    /// Sets the lobby to this setup, as the lobby's own controls would have left it, checked against the lobby's rules and this
    /// game's data. The lobby is then ready for Launch.
    pub fn apply(&self, sk: &mut Skirmish, lib: &Library) -> Result<(), String> {
        self.set(sk, lib)?;
        match sk.launch_error() {
            Some(error) => Err(format!("lobby setup cannot launch: {error}")),
            None => Ok(()),
        }
    }

    /// `apply` without the launch check: a lobby still being set up (a network lobby's rows as the host sends them, `net::lobby`).
    /// All or nothing: a refused setup leaves the lobby as it was (its callers in `net::lobby` go on with the lobby they have).
    pub fn set(&self, sk: &mut Skirmish, lib: &Library) -> Result<(), String> {
        let mut next = sk.clone();
        self.set_on(&mut next, lib)?;
        *sk = next;
        Ok(())
    }

    /// [`Self::set`] on a lobby that may be left half set when the setup is refused.
    fn set_on(&self, sk: &mut Skirmish, lib: &Library) -> Result<(), String> {
        let at = sk.maps.iter().position(|m| m.0 == self.map).ok_or_else(|| format!("lobby setup: no skirmish map {:?}", self.map))?;
        if !(VICTORY_LIMIT.min..=VICTORY_LIMIT.max).contains(&self.points) || !(self.points - VICTORY_LIMIT.min).is_multiple_of(VICTORY_LIMIT.step) {
            return Err(format!("lobby setup points {}: {}-{} in steps of {}", self.points, VICTORY_LIMIT.min, VICTORY_LIMIT.max, VICTORY_LIMIT.step));
        }
        if !(FLEET_SIZE.min as usize..=FLEET_SIZE.max as usize).contains(&self.limit) {
            return Err(format!("lobby setup limit {}: {}-{}", self.limit, FLEET_SIZE.min, FLEET_SIZE.max));
        }
        // The same map again (a network lobby's rows, sent anew on every player's edit): the player's place in the screens stays.
        let place = (sk.selected == at && sk.slots.len() == self.slots.len()).then(|| sk.place());
        sk.historical = !sk.maps[at].2;
        sk.selected = at;
        sk.load_map();
        if let Some(place) = place {
            sk.put_place(place);
        }
        sk.victory_limit = self.points;
        sk.fleet_size = self.limit;
        sk.draw = self.draw;
        if self.slots.len() != sk.slots.len() {
            return Err(format!("lobby setup: {} rows, but {} has {}", self.slots.len(), self.map, sk.slots.len()));
        }
        let (open, free) = (sk.open(), sk.free_teams());
        for (i, want) in self.slots.iter().enumerate() {
            let row = &sk.slots[i];
            // The map's human row stays human; another row may be a second human (#369 phase 2 E).
            if row.kind == Kind::Human && want.kind != SlotKind::Human {
                return Err(format!("lobby setup row {i}: the human plays row {i}"));
            }
            if !(-1..TEAMS).contains(&want.team) {
                return Err(format!("lobby setup row {i}: team {} (-1 for none, 0-{})", want.team, TEAMS - 1));
            }
            if !free && (want.race, want.team) != (row.race, row.team) {
                return Err(format!("lobby setup row {i}: {} sets fleet type and team ({:?}, team {})", self.map, row.race, row.team));
            }
            if want.flag >= 10 {
                return Err(format!("lobby setup row {i}: flag {} (0-9)", want.flag));
            }
            if !want.fleet.is_empty() && (!open || !want.kind.kind().live()) {
                return Err(format!("lobby setup row {i}: a fleet on a row or map that does not assemble one"));
            }
            if want.fleet.len() > self.limit {
                return Err(format!("lobby setup row {i}: {} ships, the limit is {}", want.fleet.len(), self.limit));
            }
            for ship in &want.fleet {
                check_ship(ship, want.race, lib).map_err(|e| format!("lobby setup row {i}: {e}"))?;
            }
        }
        for (s, want) in sk.slots.iter_mut().zip(&self.slots) {
            (s.kind, s.race, s.team, s.flag) = (want.kind.kind(), want.race, want.team, want.flag);
            if !open {
                continue; // the map's placed ships stay
            }
            s.clear_fleet();
            for (n, ship) in want.fleet.iter().enumerate() {
                s.push_ship(&ship.class);
                s.weapons[n] = ship.guns.clone();
                s.names[n] = ship.name.and_then(|k| lib.names.get(&ship.class)?.get(k).cloned());
                for (post, keys) in s.crew[n].iter_mut().zip(&ship.crew) {
                    post.clone_from(keys);
                }
            }
        }
        // The player's own fleet may be shorter now, or gone (the host changed its fleet type): nothing stays picked past its end.
        let ships = sk.human().map_or(0, |h| h.fleet.len());
        sk.fleet_pick = sk.fleet_pick.min(ships.saturating_sub(1));
        sk.view_slot &= ships > 0;
        sk.arms_open &= ships > 0;
        sk.map = None;
        Ok(())
    }
}

/// A picked ship names a hull of its fleet type, guns its banks take (the Arms screen's rule), a name of its hull's list and at most
/// eight crew posts.
fn check_ship(ship: &ShipSetup, race: Race, lib: &Library) -> Result<(), String> {
    let class = lib.classes.iter().position(|c| c.name == ship.class).ok_or_else(|| format!("no ship class {:?}", ship.class))?;
    if !offered(lib, race).contains(&class) {
        return Err(format!("{} is not a {race:?} hull", ship.class));
    }
    let c = &lib.classes[class];
    for (&bank, gun) in &ship.guns {
        if !c.mounts.iter().any(|m| m.bank == bank) {
            return Err(format!("{} has no weapon bank {bank}", ship.class));
        }
        if !lib.guns.contains_key(gun) || !crate::crew_arms::bank_compatible(lib, c, bank, gun) {
            return Err(format!("{} bank {bank} cannot take the gun {gun:?}", ship.class));
        }
    }
    if let Some(k) = ship.name
        && lib.names.get(&ship.class).is_none_or(|p| k >= p.len())
    {
        return Err(format!("{} has no name number {k}", ship.class));
    }
    if ship.crew.len() > 8 || ship.crew.iter().any(|p| p.len() > MAX_CREW_PER_POST) {
        return Err(format!("{}: crew for more than eight posts or too many on one", ship.class));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_json_form_reads_and_writes_alike() {
        let text = r#"{"map":"border_dispute","points":1000,"limit":10,"draw":0,"slots":[{"kind":"human","race":"navy","team":1,"flag":0,"fleet":[{"class":"C","guns":{"3":"G"},"name":2,"crew":[["K"],[]]}]},{"kind":"computer","race":"pirate","team":2,"flag":0},{"kind":"open","team":-1,"flag":0}]}"#;
        let s = SkirmishSetup::parse(text).unwrap();
        assert_eq!(s.slots[0].fleet[0].guns.get(&3).map(String::as_str), Some("G"));
        assert_eq!(s.slots[0].fleet[0].name, Some(2));
        assert_eq!(s.slots[2].race, Race::Unchosen);
        assert_eq!(serde_json::to_string(&s).unwrap(), text);
    }

    /// A setup refused after its map loads (here: the wrong number of rows) leaves the lobby as it was, sliders included.
    #[test]
    fn a_refused_setup_leaves_the_lobby_as_it_was() {
        let lib = Library { classes: vec![], guns: Default::default(), bullets: Default::default(), names: Default::default(), clips: Default::default() };
        let mut sk = crate::menu::tests::skirmish("no_such_map_on_disk");
        let before = (sk.victory_limit, sk.fleet_size, sk.draw, sk.slots.clone());
        let setup = SkirmishSetup::parse(r#"{"map":"no_such_map_on_disk","points":500,"limit":3,"draw":7,"slots":[{"kind":"human","team":0,"flag":0}]}"#).unwrap();
        let err = setup.set(&mut sk, &lib).unwrap_err();
        assert!(err.contains("rows"), "{err}");
        assert_eq!((sk.victory_limit, sk.fleet_size, sk.draw, sk.slots.clone()), before);
    }

    #[test]
    fn unknown_fields_and_kinds_are_refused() {
        for bad in [
            r#"{"map":"a","points":300,"limit":5,"slots":[],"speed":3}"#,
            r#"{"map":"a","points":300,"limit":5,"slots":[{"kind":"robot","team":0,"flag":0}]}"#,
            r#"{"map":"a","points":300,"limit":5,"slots":[{"kind":"human","team":0,"flag":0,"name":"Jim"}]}"#,
        ] {
            assert!(SkirmishSetup::parse(bad).is_err(), "{bad}");
        }
    }

    /// A lobby set up by hand (fleet type, a gun swap, a picked name, named crew, a second flag) captures to a setup that sets a
    /// fresh lobby up so that it plans the same battle.
    /// A historical map's rows keep the map's ships: a captured lobby sets again (a network lobby mirrors the host's rows so).
    #[test]
    #[ignore = "needs imported assets"]
    fn a_historical_lobby_captures_and_sets_again() {
        let lib = Library::load(crate::assets_dir());
        let mut sk = crate::menu::tests::skirmish("ambush");
        sk.load_map();
        let ships: Vec<Vec<String>> = sk.slots.iter().map(|s| s.fleet.clone()).collect();
        assert!(ships.iter().any(|f| !f.is_empty()), "ambush places ships");
        let setup = SkirmishSetup::capture(&sk, &lib).unwrap();
        assert!(setup.slots.iter().all(|s| s.fleet.is_empty()), "a historical map's fleets are the map's, not the setup's");
        setup.set(&mut sk, &lib).unwrap();
        assert_eq!(sk.slots.iter().map(|s| s.fleet.clone()).collect::<Vec<_>>(), ships, "the map's ships stay");
        assert_eq!(SkirmishSetup::capture(&sk, &lib), Some(setup));
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn a_captured_lobby_plans_the_same_battle() {
        let lib = Library::load(crate::assets_dir());
        let mut sk = crate::menu::tests::skirmish("border_dispute");
        LobbyScenario::parse("map=border_dispute;points=1000;limit=10;slots=human,3*computer,open,closed").unwrap().apply(&mut sk, &lib).unwrap();
        let h = sk.slots.iter().position(|s| s.kind == Kind::Human).unwrap();
        let class = sk.slots[h].fleet[0].clone();
        let pool = lib.names.get(&class).cloned().unwrap_or_default();
        if let Some(name) = pool.get(1) {
            sk.slots[h].set_name(0, name);
        }
        let hull = lib.classes.iter().find(|c| c.name == class).unwrap();
        let swap = hull.mounts.iter().find_map(|m| {
            let mut guns: Vec<&String> = lib.guns.keys().filter(|g| **g != m.gun && crate::crew_arms::bank_compatible(&lib, hull, m.bank, g)).collect();
            guns.sort();
            guns.first().map(|g| (m.bank, (*g).clone()))
        });
        let (bank, gun) = swap.expect("some bank of the hull takes another gun");
        sk.slots[h].weapons[0].insert(bank, gun);
        sk.slots[h].crew_mut(0)[2] = vec!["crew_key".into()];
        sk.slots[h].flag = 3;
        let setup = SkirmishSetup::capture(&sk, &lib).unwrap();
        let text = serde_json::to_string(&setup).unwrap();
        assert!(!text.contains(pool.get(1).map_or("\u{0}", String::as_str)), "names go as numbers: {text}");
        let mut again = crate::menu::tests::skirmish("border_dispute");
        SkirmishSetup::parse(&text).unwrap().apply(&mut again, &lib).unwrap();
        sk.map = None;
        assert_eq!(again.slots, sk.slots);
        assert_eq!(again.plan(&lib), sk.plan(&lib));
        assert_eq!(SkirmishSetup::capture(&again, &lib), Some(setup));
    }

    /// Every machine of a network match draws the same computer fleets from the same setup, whichever row it plays (`Skirmish::me`).
    #[test]
    #[ignore = "needs imported assets"]
    fn the_computers_fleets_do_not_depend_on_which_human_row_this_machine_plays() {
        let lib = crate::testutil::lib();
        let mut sk = crate::menu::tests::skirmish("border_dispute");
        LobbyScenario::parse("map=border_dispute;points=1000;limit=10;slots=human,human,2*computer").unwrap().apply(&mut sk, &lib).unwrap();
        (sk.slots[0].race, sk.slots[1].race) = (Race::Navy, Race::Pirate);
        sk.map = None;
        let host = sk.plan(&lib);
        sk.seat = Some(1);
        assert_eq!(sk.plan(&lib), host, "the joined machine playing the Pirate row");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn setups_this_lobby_would_not_allow_are_refused() {
        let lib = Library::load(crate::assets_dir());
        let mut sk = crate::menu::tests::skirmish("border_dispute");
        LobbyScenario::parse("map=border_dispute;slots=human,computer").unwrap().apply(&mut sk, &lib).unwrap();
        let good = SkirmishSetup::capture(&sk, &lib).unwrap();
        let mut cases: Vec<(SkirmishSetup, &str)> = vec![];
        let mut s = good.clone();
        s.map = "nowhere".into();
        cases.push((s, "no skirmish map"));
        let mut s = good.clone();
        s.slots.pop();
        cases.push((s, "rows"));
        let mut s = good.clone();
        s.slots[0].fleet[0].class = "Nope".into();
        cases.push((s, "no ship class"));
        let mut s = good.clone();
        s.slots[0].fleet[0].guns.insert(99, "x".into());
        cases.push((s, "no weapon bank"));
        let mut s = good.clone();
        s.slots[0].fleet[0].name = Some(9999);
        cases.push((s, "no name number"));
        let mut s = good.clone();
        s.slots[0].kind = SlotKind::Computer;
        cases.push((s, "the human plays"));
        let mut s = good.clone();
        s.points = 55;
        cases.push((s, "steps of 10"));
        for (setup, needle) in cases {
            let err = setup.apply(&mut crate::menu::tests::skirmish("border_dispute"), &lib).unwrap_err();
            assert!(err.contains(needle), "{needle}: {err}");
        }
    }

    /// #882: on Border Dispute a computer on team 2 (row 1) and a joiner seated on the second Navy row (row 2) make rows the host's
    /// lobby screen takes, both Navy fleets on flag 0, so the host's merge keeps the joiner and sends no stale row back.
    #[test]
    #[ignore = "needs imported assets"]
    fn the_host_screen_keeps_a_joiner_seated_past_a_computer() {
        use crate::commands::net::lobby::{Lobby, lobby_rows_over};
        let lib = Library::load(crate::assets_dir());
        let mut sk = crate::menu::tests::skirmish("border_dispute");
        sk.load_map();
        sk.slots[1].kind = Kind::Computer;
        let last = SkirmishSetup::capture(&sk, &lib).unwrap();
        let mut lobby = Lobby::new(last.clone(), "Host");
        let row = lobby.free_row(0).expect("an Open row past the computer");
        assert_eq!(row, 2);
        lobby.seat(row, 1, "SYPIAC");
        let merged = lobby_rows_over(&SkirmishSetup::capture(&sk, &lib).unwrap(), &last, &lobby.setup).expect("the lobby changed a row");
        merged.set(&mut sk, &lib).expect("the screen takes the joiner's row");
        assert_eq!((sk.slots[1].kind, sk.slots[2].kind), (Kind::Computer, Kind::Human));
        assert_eq!((sk.slots[0].flag, sk.slots[2].flag), (0, 0), "two Navy fleets on one flag");
        assert_eq!(SkirmishSetup::capture(&sk, &lib).unwrap().slots, lobby.setup.slots, "nothing stale goes back to the lobby");
    }
}

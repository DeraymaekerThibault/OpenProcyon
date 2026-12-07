//! The network lobby's rules (#750 phase 2 E, `docs/re/multiplayer-lobby.md` "The lobbies"): who may change which cell, the host's
//! slot menu, I'm Ready and Launch. The skirmish rules (`Skirmish::choices`) still decide what a cell may become; these decide who
//! may change it. The host's lobby applies them to its own controls and to every joined machine's request (`net::lobby`); the lobby
//! views will grey cells by them (phase 4 J).
use super::*;
use crate::scenario::Race;

/// What the rules need to know of a row beyond the skirmish lobby's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowState {
    /// A human on a joined machine (the host never changes its fleet type).
    pub remote: bool,
    pub ready: bool,
}

/// A network lobby as one machine sees it: every row's state, whether this machine hosts, and the row it plays. Present (as a
/// resource) only while a network lobby is open; a skirmish has none and its rules are unchanged.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct NetSeats {
    pub rows: Vec<RowState>,
    pub host: bool,
    pub me: usize,
}

/// An entry of the host's slot menu (the name cell of another row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotAction {
    Open,
    Close,
    Computer,
    /// Sends the joined machine on that row away ("kicked").
    Kick,
}

/// The original's I'm Ready refusal on an open map with no fleet.
pub const READY_NO_FLEET: &str = "You must select a fleet to continue.";

/// What the network lobby screens show beyond the rows (#750 phase 4 J): the game's name, the gameplay mods its data comes from, and
/// the lobby's notices (who joined or left, "The host has changed your team", why I'm Ready was refused), oldest first. Present
/// only while a network lobby is open (`commands::net::lobby` keeps it). Not retail: the original's chat list showed the left-game
/// line; this lobby has no chat (#750 decision 7), so its notices stand in that place alone.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct LobbyView {
    pub game: String,
    /// Not retail: an internet game's code (#833 phase B): what other players join with, shown with a Copy button. The host's while
    /// the relay lists its game; a joined machine's when it came through the relay.
    pub code: Option<String>,
    pub mods: Vec<String>,
    pub notices: Vec<String>,
}

/// Notices a lobby keeps (the oldest go first).
pub const MAX_NOTICES: usize = 32;

impl LobbyView {
    pub fn note(&mut self, line: impl Into<String>) {
        self.notices.push(line.into());
        let extra = self.notices.len().saturating_sub(MAX_NOTICES);
        self.notices.drain(..extra);
    }
}

impl NetSeats {
    /// This machine is ready (I'm Ready was taken: one-way).
    pub fn me_ready(&self) -> bool {
        self.ready(self.me)
    }

    /// The entries of the pull-down of `cell` as this machine may pick them (the current value first, as `Skirmish::choices`): the
    /// host's slot menu on another row's name cell (a joined machine's row: its name, then Kick); a fleet type or team cell this
    /// machine may change; nothing else.
    pub fn choices(&self, sk: &Skirmish, cell: Cell) -> Vec<Choice> {
        match cell {
            Cell::Player(i) => {
                let menu = self.slot_menu(sk, i);
                if menu == [SlotAction::Kick] {
                    return vec![Choice::Seated, Choice::Kick];
                }
                let now = match sk.slots.get(i).map(|s| s.kind) {
                    Some(Kind::Computer) => Choice::Computer,
                    Some(Kind::Closed) => Choice::Close,
                    _ => Choice::Open,
                };
                let all: Vec<Choice> = menu
                    .iter()
                    .filter_map(|a| match a {
                        SlotAction::Open => Some(Choice::Open),
                        SlotAction::Close => Some(Choice::Close),
                        SlotAction::Computer => Some(Choice::Computer),
                        SlotAction::Kick => None,
                    })
                    .collect();
                all.iter().copied().filter(|&c| c == now).chain(all.iter().copied().filter(|&c| c != now)).collect()
            }
            _ if self.may(sk, cell) => sk.choices(cell),
            _ => vec![],
        }
    }

    /// Row `i` is ready.
    pub fn ready(&self, i: usize) -> bool {
        self.rows.get(i).is_some_and(|r| r.ready)
    }

    fn remote(&self, i: usize) -> bool {
        self.rows.get(i).is_some_and(|r| r.remote)
    }

    /// Whether this machine may change `cell` of lobby `sk`:
    /// - another row's name cell (the slot menu): the host only;
    /// - fleet type: on free-for-all maps, a machine's own row while it is not ready, and the host's computer rows too; never a
    ///   remote human's;
    /// - team: on free-for-all maps, the host, for any row that is not ready.
    pub fn may(&self, sk: &Skirmish, cell: Cell) -> bool {
        let kind = |i: usize| sk.slots.get(i).map(|s| s.kind);
        match cell {
            Cell::Player(i) => self.host && i != self.me && kind(i).is_some(),
            Cell::Fleet(i) => {
                let own = i == self.me && !self.ready(i);
                sk.free_teams() && (own || (self.host && kind(i) == Some(Kind::Computer)))
            }
            Cell::Team(i) => self.host && sk.free_teams() && kind(i).is_some_and(Kind::live) && !self.ready(i),
        }
    }

    /// Whether this machine may change its own row's flag and fleet (the fleet screen, Auto Assign): while it is not ready, on an open
    /// map, and (a joined machine) once its row has a fleet type.
    pub fn may_assemble(&self, sk: &Skirmish) -> bool {
        let me = sk.slots.get(self.me);
        !self.ready(self.me) && sk.open() && me.is_some_and(|s| self.host || s.race != Race::Unchosen)
    }

    /// Whether this machine may run lobby action `action` (a button of the lobby, fleet or crew screens): a pull-down entry of a
    /// cell it may change; its own flag and fleet while it may assemble; never the map, its sliders or claiming another side (the
    /// original sets them on Create Network Game). Anything else (screens, dialogs, scrolling) is not the lobby's to refuse.
    pub fn allows(&self, sk: &Skirmish, action: &Action) -> bool {
        match action {
            Action::Choose(cell, _) => self.may(sk, *cell),
            Action::Claim(_) | Action::PickMap(_) | Action::Historical(_) | Action::VictoryLimit(_) | Action::FleetSize(_) => false,
            Action::PickFlag(_) | Action::AddShip | Action::DropShip | Action::AutoAssign | Action::PickName(_) | Action::DoProfile => self.may_assemble(sk),
            // Launch is the host's, once every player is ready (the view greys it by `launch_error`, phase 4 J).
            Action::Launch => self.host && self.launch_error(sk).is_none(),
            _ => true,
        }
    }

    /// The host's slot menu for row `i`: Kick for a joined machine's row; Open, Close and Computer for an empty, closed or
    /// computer row; nothing for the host's own row or for another machine.
    pub fn slot_menu(&self, sk: &Skirmish, i: usize) -> Vec<SlotAction> {
        if !self.may(sk, Cell::Player(i)) {
            return vec![];
        }
        if self.remote(i) {
            return vec![SlotAction::Kick];
        }
        match sk.slots[i].kind {
            Kind::Open | Kind::Closed | Kind::Computer => vec![SlotAction::Open, SlotAction::Close, SlotAction::Computer],
            Kind::Human => vec![],
        }
    }

    /// Why this machine may not press I'm Ready now, if so: it is ready already (ready is one-way), or its row on an open map has no
    /// fleet (`READY_NO_FLEET`). PROVISIONAL: the original's "select a flag" refusal never applies here, a row always flies a flag.
    pub fn ready_error(&self, sk: &Skirmish) -> Option<&'static str> {
        if self.ready(self.me) {
            return Some("ready already");
        }
        let me = sk.slots.get(self.me)?;
        (sk.open() && me.fleet.is_empty()).then_some(READY_NO_FLEET)
    }

    /// Why the host may not launch, if so: every human must be ready (computers are), at least two rows must play, and on a
    /// free-for-all map at least one of them must be on a team other than the host's. Then the skirmish lobby's own check
    /// (`Skirmish::launch_error`: a fleet type and a fleet on an open map).
    pub fn launch_error(&self, sk: &Skirmish) -> Option<&'static str> {
        let live: Vec<usize> = (0..sk.slots.len()).filter(|&i| sk.slots[i].kind.live()).collect();
        if live.iter().any(|&i| sk.slots[i].kind == Kind::Human && !self.ready(i)) {
            return Some("Every player must be ready.");
        }
        if live.len() < 2 {
            return Some("A network game needs at least two players.");
        }
        let mine = sk.slots.get(self.me).map_or(-1, |s| s.team);
        if sk.free_teams() && !live.iter().any(|&i| i != self.me && (mine < 0 || sk.slots[i].team != mine)) {
            return Some("No opponent: put a player on another team.");
        }
        sk.launch_error()
    }
}

impl Skirmish {
    /// The host's slot menu entry `action` on row `i` (not Kick: that is the network's). False when the row may not become that.
    pub fn slot_action(&mut self, i: usize, action: SlotAction) -> bool {
        let choice = match action {
            SlotAction::Open => Choice::Open,
            SlotAction::Close => Choice::Close,
            SlotAction::Computer => Choice::Computer,
            SlotAction::Kick => return false,
        };
        let Some(before) = self.slots.get(i).map(|s| s.kind).filter(|k| *k != Kind::Human) else { return false };
        // The original's host opens, closes or fills any row, historical maps included (a skirmish offers that on open maps only,
        // `choices`). A historical row's ships are the map's whoever takes it (`SkirmishSetup::capture`).
        self.choose(Cell::Player(i), choice);
        self.slots[i].kind != before
    }

    /// Row `seats.me` as the machine on it wants it (a joined machine's request, which the host's lobby applies): its fleet type when
    /// it may change it, its flag and fleet while it may assemble, checked like a launch setup (`SkirmishSetup::set`: hull types,
    /// fleet size, flags) and against the victory points. An error, with the lobby as it was, when it asks for what it may not have.
    /// True when the row changed.
    pub fn request_row(&mut self, seats: &NetSeats, want: &SlotSetup, lib: &Library) -> Result<bool, String> {
        let r = seats.me;
        let before = SkirmishSetup::capture(self, lib).ok_or("no lobby")?;
        let now = before.slots.get(r).ok_or("no row")?.clone();
        if want.race != now.race {
            if !seats.may(self, Cell::Fleet(r)) {
                return Err(format!("row {r} may not change its fleet type now"));
            }
            self.choose(Cell::Fleet(r), Choice::Fleet(want.race));
        }
        let mut next = SkirmishSetup::capture(self, lib).ok_or("no lobby")?;
        let row = &mut next.slots[r];
        if (want.flag, &want.fleet) != (row.flag, &row.fleet) {
            if !seats.may_assemble(self) {
                let _ = before.set(self, lib);
                return Err(format!("row {r} may not change its flag or fleet now"));
            }
            (row.flag, row.fleet) = (want.flag, want.fleet.clone());
        }
        let checked = next.set(self, lib).and_then(|()| {
            let spent = self.slots[r].spent(lib);
            if spent > i64::from(self.victory_limit) { Err(format!("row {r}: the fleet costs {spent} points of {}", self.victory_limit)) } else { Ok(()) }
        });
        if let Err(e) = checked {
            let _ = before.set(self, lib);
            return Err(e);
        }
        Ok(SkirmishSetup::capture(self, lib).as_ref() != Some(&before))
    }
}

#[cfg(test)]
mod tests;

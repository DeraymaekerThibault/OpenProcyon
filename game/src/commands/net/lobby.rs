//! The network lobby (#750 phase 2 D, `docs/re/multiplayer-lobby.md`): machines join a lobby before any battle loads. The host's
//! lobby is the authority: its rows are the skirmish lobby's (`menu::SkirmishSetup`, the same form a launch and a command log use)
//! and each row's network part (`Seat`: the player's name, ready, which machine). It sends the whole lobby after every change; a
//! joined machine sends only its own row's changes and its ready. There is no player chat (#750: only if players ask for it).
//!
//! Joining: the machine asks what the match is (`net::start_join`); a host in its lobby answers `lobby_open` with the map, so the
//! machine digests that map's data, opens the lobby screen and sends `join` with its hello on the same connection. The host
//! checks in the original's order, the first failure deciding: versions, the match has started, the lobby is full, the simulation
//! data (`Refusal`). An accepted machine takes the first Open row (a computer on another row does not block a later one), as a human
//! who is not ready. A machine that leaves the lobby
//! frees its row (a machine started with `--as-player N` asks for row N). The map is fixed for the lobby's life (the original picks
//! it on Create Network Game, before hosting): a host that picks another map sends every joined machine away.
//!
//! A joined machine's changes and ready are requests (`Request`): the host's lobby screen applies them by the lobby rules
//! (`menu::NetSeats`, #750 phase 2 E: own row only, fleet type where the map lets players pick it, nothing once ready) and the
//! skirmish lobby's own checks, then sends the lobby on. The host kicks from its slot menu (`NetPeer::kick`, `Refusal::Kicked`).
//!
//! Launch (#750 phase 2 F): the host's Launch button (pressed only when `NetSeats::launch_error` lets it, `NetSeats::allows`) sends every seated machine the final
//! setup and the seed (`NetPeer::launch`); each machine loads that battle with its own row (`commands::set_lobby_row`) and the
//! host's seed (`combat::set_match_seed`), and the peer goes on to the battle's lock-step (`launch`), whose start waits for every
//! row to load (Waiting For Players, `net.rs`). A host started with `--lobby <setup>` opens its lobby filled in from it, is ready,
//! and launches by itself once every human row is held and ready; a joined machine started with `--as-player` presses Auto Assign
//! if its row has no ships and asks to be ready as soon as the rules let it (`battle_check net_match`).
//! PROVISIONAL: names are cut to `MAX_NAME` characters.
use super::Hello;
use crate::menu::{SkirmishSetup, SlotKind, SlotSetup};
use serde::{Deserialize, Serialize};

/// Longest player name (the original's profile names).
pub const MAX_NAME: usize = 10;

/// The machine id of the host. A joined machine's is given by the host (`Msg::Welcome`).
pub const HOST: u32 = 0;

/// The network part of a lobby row.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    /// The player's name; empty on a row nobody holds.
    pub name: String,
    pub ready: bool,
    /// The machine that holds the row (`HOST` or a joined machine's id); none for computers and empty rows.
    pub machine: Option<u32>,
    /// After the Launch: that machine's battle has loaded (Waiting For Players).
    #[serde(default)]
    pub loaded: bool,
}

/// A network lobby: the rows and their seats, one each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lobby {
    pub setup: SkirmishSetup,
    pub seats: Vec<Seat>,
    /// The game's name (Create Network Game), for the lobby screens' information panel.
    pub game: String,
}

/// Why a host turns a joining machine away, in the original's order (each has its own dialog, phase 4 K).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// Different Versions: network protocol, game version or CPU.
    Version,
    /// Game Started: the lobby has launched.
    Started,
    /// Game Full: no Open row.
    Full,
    /// Bad Game Data: the simulation data differs (`hello::data_differences`).
    Data,
    /// Kicked: the host sent the machine away from its lobby (the original's Connection Lost Kicked).
    Kicked,
}

/// What a joined machine asks of the host's lobby; the host's lobby screen decides by the rules (`menu::NetSeats`, `sync`).
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Its own row as it wants it.
    Change(SlotSetup),
    Ready,
}

/// A name as the lobby shows it: no control characters (#865: a name is logged), no leading spaces, at most `MAX_NAME` characters;
/// `Player N` (N = row + 1) when that leaves nothing.
pub fn name_for(name: &str, row: usize) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = crate::menu::net_menu::clean_name(&name, MAX_NAME);
    if name.is_empty() { format!("Player {}", row + 1) } else { name }
}

impl Lobby {
    /// The host's new lobby: its setup, the host on the first human row under `name`.
    pub fn new(setup: SkirmishSetup, name: &str) -> Self {
        let mut seats = vec![Seat::default(); setup.slots.len()];
        if let Some(row) = setup.slots.iter().position(|s| s.kind == SlotKind::Human) {
            seats[row] = Seat { name: name_for(name, row), machine: Some(HOST), ..Seat::default() };
        }
        let game = seats.iter().find(|s| s.machine == Some(HOST)).map(|s| super::discovery::default_name(&s.name)).unwrap_or_default();
        Lobby { setup, seats, game }
    }

    /// Every player name and the game's name in this lobby are names reports hide (`report::seen`).
    pub fn see_names(&self) {
        for name in self.seats.iter().map(|s| &s.name).chain([&self.game]) {
            crate::report::seen(name);
        }
    }

    /// The row machine `machine` holds.
    pub fn row_of(&self, machine: u32) -> Option<usize> {
        self.seats.iter().position(|s| s.machine == Some(machine))
    }

    /// The row a joining machine takes: `want` if it is free, else the first free one. A free row is Open, or a human row nobody
    /// holds (a lobby filled in from a setup, `--lobby`, keeps its other human rows and their fleets for the machines that join).
    /// A computer row is not free, and it does not hide an Open row after it.
    pub fn free_row(&self, want: usize) -> Option<usize> {
        let free = |i: usize| self.setup.slots[i].kind == SlotKind::Open || (self.setup.slots[i].kind == SlotKind::Human && self.seats[i].machine.is_none());
        (want < self.setup.slots.len() && free(want)).then_some(want).or_else(|| (0..self.setup.slots.len()).find(|&i| free(i)))
    }

    /// Machine `machine` takes row `row` as a human who is not ready. The row keeps its flag: in the original a joining player picks
    /// their own, and two fleets of a type may fly one flag (`docs/re/skirmish-setup.md`).
    pub fn seat(&mut self, row: usize, machine: u32, name: &str) {
        self.setup.slots[row].kind = SlotKind::Human;
        self.seats[row] = Seat { name: name_for(name, row), machine: Some(machine), ..Seat::default() };
    }

    /// Machine `machine` left: its row is Open again, with no fleet. False when it held none.
    pub fn leave(&mut self, machine: u32) -> bool {
        let Some(row) = self.row_of(machine) else { return false };
        let slot = &mut self.setup.slots[row];
        slot.kind = SlotKind::Open;
        slot.fleet.clear();
        self.seats[row] = Seat::default();
        true
    }

    /// Machine `machine` is ready (one-way). False when it already was, or holds no row.
    pub fn ready(&mut self, machine: u32) -> bool {
        let Some(row) = self.row_of(machine) else { return false };
        !std::mem::replace(&mut self.seats[row].ready, true)
    }

    /// The host's lobby rows changed to `setup` (its controls, or a joined machine's request it let through): the seats follow the
    /// rows; a row that is no longer human loses its machine, and a row whose fleet type changed is no longer ready (the original's
    /// "The host has changed your team, resetting your fleet."). Returns the machines that lost their rows.
    pub fn set_setup(&mut self, setup: SkirmishSetup) -> Vec<u32> {
        let mut gone = vec![];
        self.seats.resize(setup.slots.len(), Seat::default());
        for ((seat, slot), before) in self.seats.iter_mut().zip(&setup.slots).zip(&self.setup.slots) {
            if slot.kind != SlotKind::Human && seat.machine.is_some() {
                gone.extend(seat.machine.filter(|&m| m != HOST));
                *seat = Seat::default();
            } else if slot.race != before.race {
                seat.ready = false;
            }
        }
        self.setup = setup;
        gone
    }

    /// The network part of the rules (`menu::NetSeats`) as machine `machine` sees this lobby.
    pub fn seats_for(&self, machine: u32) -> crate::menu::NetSeats {
        let rows = self.seats.iter().map(|s| crate::menu::RowState { remote: s.machine.is_some_and(|m| m != HOST), ready: s.ready }).collect();
        crate::menu::NetSeats { rows, host: machine == HOST, me: self.row_of(machine).unwrap_or(usize::MAX) }
    }
}

/// The host's verdict on a machine joining `lobby` (the host's hello `host`, the machine's `joiner`): the row it takes, or why not
/// and what differs, the first failing check of the original's order deciding.
pub fn check_join(host: &Hello, joiner: &Hello, started: bool, lobby: &Lobby) -> Result<usize, (Refusal, Vec<String>)> {
    let versions = super::hello::version_differences(host, joiner);
    if !versions.is_empty() {
        return Err((Refusal::Version, versions));
    }
    if started {
        return Err((Refusal::Started, vec!["the match has already started".into()]));
    }
    let Some(row) = lobby.free_row(joiner.player.0 as usize) else {
        return Err((Refusal::Full, vec![format!("the lobby is full: every row of {} is taken or closed", lobby.setup.map)]));
    };
    let data = super::hello::data_differences(host, joiner);
    if !data.is_empty() {
        return Err((Refusal::Data, data));
    }
    Ok(row)
}

// ---- In the game: the lobby screen's systems ---------------------------------------------------------------------------------

/// The network lobby's peer while the lobby screen is open (`net::plugin` inserts it for `--host <port>` and for a machine that joins
/// such a host). The Launch hands the peer on to the battle (`launch`).
#[derive(bevy::prelude::Resource)]
pub struct NetLobby {
    peer: super::NetPeer,
    /// The player's name (`--name`).
    name: String,
    /// A joining machine: the host's map (from `lobby_open`); the host: the map `--map` asked for.
    map: Option<String>,
    /// The rows as this machine's lobby last showed them (to tell its own controls' changes from the host's).
    last: Option<SkirmishSetup>,
    /// A joined machine: its row as it last asked the host for it, and when, until the host's lobby shows it (`hold_own_row`).
    asked: Option<(SlotSetup, std::time::Instant)>,
    joined: bool,
    /// `--script net-join`: how far the scripted joined machine has got.
    script: u8,
    /// The host: its lobby was filled in from `--lobby`, and launches by itself once it may.
    autolaunch: bool,
    /// A joined machine started with `--as-player`: it pressed Auto Assign; it asked to be ready.
    assembled: bool,
    readied: bool,
    /// The host: its answers to the game list (`discovery`) and its TCP port; the game's id (the relay's list shows it too); and its
    /// data for the lobby's map.
    advert: Option<(super::discovery::Advert, u16)>,
    id: u64,
    local: Option<(String, super::discovery::Local)>,
    /// The host: the game's name (Create Network Game; none: `discovery::default_name`).
    game: Option<String>,
    /// A joined machine that came through the relay: the game's code (the host's is its relay's, `NetPeer::relay_code`).
    code: Option<String>,
    /// The host: the relay keeps the game out of its list (a private game, joined by its code only).
    private: bool,
    /// Started from the command line (`--host`, `--join`): a refusal or the host leaving ends the program with an exit code (the
    /// tests read it) instead of going back to the game list.
    command_line: bool,
    /// The lobby ended (a refusal, the host left): `sync` takes it away and opens the game list.
    ended: bool,
    /// The seats as this machine last saw them (who joined or left, for the notices).
    seen: Vec<Seat>,
    /// What the lobby screens show beyond the rows; `sync` publishes it as the resource `menu::LobbyView`.
    view: crate::menu::LobbyView,
}

impl NetLobby {
    pub fn new(peer: super::NetPeer, name: String, map: Option<String>) -> Self {
        crate::report::seen(&name);
        NetLobby {
            peer,
            name,
            map,
            last: None,
            asked: None,
            joined: false,
            script: 0,
            autolaunch: false,
            assembled: false,
            readied: false,
            advert: None,
            id: super::discovery::new_id(),
            local: None,
            game: None,
            code: None,
            private: false,
            command_line: false,
            ended: false,
            seen: vec![],
            view: crate::menu::LobbyView::default(),
        }
    }

    /// The host's game is named `game` (none: the player's name's game).
    pub fn named(mut self, game: Option<String>) -> Self {
        if let Some(game) = &game {
            crate::report::seen(game);
        }
        self.game = game;
        self
    }

    /// The host's game is private on the relay (the relay honoured it): the notice says only the code finds it.
    pub fn private(mut self, private: bool) -> Self {
        self.private = private;
        self
    }

    /// A joined machine reached this game through the relay by its code `code`.
    pub fn with_code(mut self, code: Option<String>) -> Self {
        self.view.code = code.clone();
        self.code = code;
        self
    }

    /// Opens with `line` among the lobby's notices (why an internet game is hosted on the local network instead, #833).
    pub fn noted(mut self, line: Option<String>) -> Self {
        if let Some(line) = line {
            self.note(line);
        }
        self
    }

    /// The lobby of `--host` or `--join` (exit codes instead of the game list).
    pub fn from_command_line(mut self) -> Self {
        self.command_line = true;
        self
    }

    /// The host's lobby opens on map `map` (`--map`) instead of the one Create Network Game picked.
    pub fn on_map(mut self, map: Option<String>) -> Self {
        self.map = map;
        self
    }

    /// The host answers the game list with its lobby (`discovery`); joining machines connect on TCP port `port`.
    pub fn advertised(mut self, advert: super::discovery::Advert, port: u16) -> Self {
        self.advert = Some((advert, port));
        self
    }

    /// The host, each frame: its lobby hello follows the lobby's map (a host that picks another map compares joining machines with
    /// that map's data), and the game list's answer follows the lobby.
    fn advertise(&mut self, world: &bevy::prelude::World, sk: &crate::menu::Skirmish) {
        let Some(map) = self.peer.lobby().map(|l| l.setup.map.clone()) else { return };
        if self.local.as_ref().is_none_or(|(m, _)| *m != map) {
            let hello = Hello::lobby(world, &self.name, &map);
            self.local = Some((map, super::discovery::Local::of(&hello)));
            self.peer.set_hello(hello);
        }
        // The code shows while the relay lists the game: once it unlisted it (the relay went down), nobody joins with it.
        let code = self.peer.relay_code().map(str::to_string).or_else(|| self.code.clone());
        if self.view.code != code {
            self.view.code = code;
        }
        if self.advert.is_none() && !self.peer.relayed() {
            return;
        }
        let (Some(lobby), Some((_, local))) = (self.peer.lobby(), &self.local) else { return };
        // A game listed on the relay has no port: it is joined by its code.
        let port = self.advert.as_ref().map_or(0, |(_, port)| *port);
        let info = super::discovery::game_info(self.id, &lobby.game, lobby, sk.historical, local, port);
        if let Some((advert, _)) = &self.advert {
            advert.set(Some(info.clone()));
        }
        self.peer.set_relay_info(info);
    }

    pub fn peer(&self) -> &super::NetPeer {
        &self.peer
    }

    pub fn peer_mut(&mut self) -> &mut super::NetPeer {
        &mut self.peer
    }
}

/// Every frame of the lobby screen: opens or joins the lobby, takes in what came, and keeps the lobby screen (`menu::Skirmish`) and
/// the network lobby alike. A refusal or the host leaving goes back to the game list with why (`net::Notice`; the dialogs are
/// phase 4 K); from the command line it ends the program, a refusal with code 2, the host leaving with code 4.
pub fn sync(world: &mut bevy::prelude::World) {
    world.resource_scope::<NetLobby, ()>(|world, mut net| net.sync(world));
    if world.resource::<NetLobby>().ended {
        leave(world);
        return;
    }
    publish(world);
}

/// Away from the lobby screen (the Fleet screen) while the lobby lasts. The host still answers what joined machines ask, or their edits
/// would wait until it is back (`sync`: its own row and its place in the screens stay). A joined machine's connection is taken in
/// (`NetLobby::pump`) but its rows are not touched, so a fleet being assembled is not overwritten; back on the lobby screen `sync`
/// brings them up to date.
pub fn pump_away(world: &mut bevy::prelude::World) {
    world.resource_scope::<NetLobby, ()>(|world, mut net| {
        // Not before the lobby has opened or joined (the lobby screen's first frame does that).
        if net.peer.lobby().is_none() {
            return;
        }
        if net.peer.is_host() {
            net.sync(world);
        } else {
            net.pump(world);
        }
    });
    if world.resource::<NetLobby>().ended {
        leave(world);
    }
}

/// The lobby's view (`NetLobby::view`) as the resource the lobby screens draw from, when it changed.
fn publish(world: &mut bevy::prelude::World) {
    let Some(view) = world.get_resource::<NetLobby>().map(|n| n.view.clone()) else { return };
    if world.get_resource::<crate::menu::LobbyView>() != Some(&view) {
        world.insert_resource(view);
    }
}

/// This machine leaves its network lobby (the lobby's Abort or Quit, or the lobby ended): the connections close and the game list
/// opens.
pub fn leave(world: &mut bevy::prelude::World) {
    world.remove_resource::<NetLobby>();
    world.remove_resource::<crate::menu::NetSeats>();
    world.remove_resource::<crate::menu::LobbyView>();
    forget_match(world);
    world.resource_mut::<bevy::prelude::NextState<crate::menu::Screen>>().set(crate::menu::Screen::GameList);
}

/// No network lobby or match any more: this process's battles play its own row and seed again (`commands::set_lobby_row`,
/// `combat::set_match_seed`), the match's connections close (the other machines are told it left) and the tick gate opens again.
/// Run on leaving a lobby and when a battle ends (`OnExit(Screen::Battle)`; a match never restarts in place).
pub fn forget_match(world: &mut bevy::prelude::World) {
    crate::commands::set_lobby_row(None);
    crate::combat::set_match_seed(None);
    if let Some(mut turns) = world.remove_resource::<crate::commands::lockstep::Turns>() {
        turns.leave("it left the match", None);
    }
    world.insert_resource(crate::commands::lockstep::Gate::default());
}

/// The lobby's I'm Ready (`menu::Action::Ready`): the host is ready at once, a joined machine asks the host; refused with why (in the
/// notices) when this machine may not be ready now (`NetSeats::ready_error`: an open map's row without a fleet). Ready is one-way.
pub fn press_ready(world: &mut bevy::prelude::World) {
    let Some(seats) = world.get_resource::<crate::menu::NetSeats>().cloned() else { return };
    let refused = seats.ready_error(world.resource::<crate::menu::Skirmish>());
    let Some(mut net) = world.get_resource_mut::<NetLobby>() else { return };
    if let Some(why) = refused {
        net.note(why);
    } else if net.peer.is_host() {
        net.peer.set_ready(HOST);
    } else {
        net.peer.ready();
    }
    publish(world);
}

/// The host's slot menu Kick on row `row` (`menu::Choice::Kick`): the machine on that row is sent away; the others see it leave.
pub fn kick(world: &mut bevy::prelude::World, row: usize) {
    let Some(mut net) = world.get_resource_mut::<NetLobby>().filter(|n| n.peer.is_host()) else { return };
    let Some(machine) = net.peer.lobby().and_then(|l| l.seats.get(row)).and_then(|s| s.machine).filter(|&m| m != HOST) else { return };
    net.peer.kick(machine);
}

/// The host's lobby screen rows `mine` with each row the lobby itself changed between `last` (what the screen last took from it)
/// and `now` (a machine joined or left) taken from `now`; the other rows keep the host's edits. None when the lobby changed no row,
/// or the map or row count differ (the host picked another map: its rows stand).
pub fn lobby_rows_over(mine: &SkirmishSetup, last: &SkirmishSetup, now: &SkirmishSetup) -> Option<SkirmishSetup> {
    if last.map != now.map || mine.map != now.map || mine.slots.len() != now.slots.len() || last.slots == now.slots {
        return None;
    }
    let mut merged = mine.clone();
    for ((row, was), is) in merged.slots.iter_mut().zip(&last.slots).zip(&now.slots) {
        if was != is {
            *row = is.clone();
        }
    }
    Some(merged)
}

/// How long a joined machine shows its own edit while the host has not answered it. A refused request gets no answer: after this
/// the host's row stands. Long, because an answer that comes later than this costs the player the edit, and the rules a joined
/// machine's screens go by refuse nearly everything the host would.
const ASKED_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// Keeps the fleet and flag a joined machine asked for (`asked`) on its row `row` of the host's `setup` until the host's lobby has
/// them. The lobby in hand is older than the request for a round trip; shown as it is, it would undo the edit, and the next edit
/// would be made on the undone fleet. The fleet type and team are always the host's: when it changed the type, its row stands.
pub fn hold_own_row(asked: &mut Option<(SlotSetup, std::time::Instant)>, setup: &mut SkirmishSetup, row: usize, now: std::time::Instant) {
    let Some((want, since)) = asked else { return };
    let waiting =
        |is: &&mut SlotSetup| is.kind == SlotKind::Human && is.race == want.race && (is.flag, &is.fleet) != (want.flag, &want.fleet) && now.duration_since(*since) < ASKED_FOR;
    match setup.slots.get_mut(row).filter(waiting) {
        Some(is) => (is.flag, is.fleet) = (want.flag, want.fleet.clone()),
        None => *asked = None,
    }
}

/// The lobby's notices between two lobbies a machine read (`was`, `now`): who joined or left a row, not this machine (`me`). A row
/// that changed machine between the two (one left, another took it) gives both lines.
pub fn seat_notices(was: &[Seat], now: &[Seat], me: Option<u32>) -> Vec<String> {
    let mut lines = vec![];
    for (was, now) in was.iter().zip(now) {
        if was.machine == now.machine {
            continue;
        }
        if was.machine.is_some_and(|m| Some(m) != me) {
            lines.push(format!("{} has left the game.", was.name));
        }
        if now.machine.is_some_and(|m| Some(m) != me) {
            lines.push(format!("{} has joined the game.", now.name));
        }
    }
    lines
}

impl NetLobby {
    /// Adds a line to the lobby screen's notices (`menu::LobbyView`).
    fn note(&mut self, line: impl Into<String>) {
        let line = line.into();
        bevy::log::info!("network: {line}");
        self.view.note(line);
    }

    /// What the lobby screens show beyond the rows (`menu::LobbyView`): the game's name, the gameplay mods of the lobby's data, and a
    /// notice for each player who joined or left since the last lobby.
    fn show(&mut self, lobby: &Lobby) {
        let me = self.peer.seat().map(|(_, m)| m);
        if !self.seen.is_empty() {
            for line in seat_notices(&self.seen, &lobby.seats, me) {
                self.view.note(line);
            }
        }
        self.seen = lobby.seats.clone();
        // This machine's gameplay mods: a joined machine's data matched the host's to get in, so they play the same rules (#750 3).
        let mods = self.local.as_ref().map(|(_, l)| l.mods.iter().map(|m| super::discovery::mod_label(m)).collect()).unwrap_or_default();
        // The host's string, as received: cut as the game list cuts it.
        self.view.game = lobby.game.chars().take(super::discovery::MAX_GAME_NAME).collect();
        self.view.mods = mods;
    }

    /// The lobby ended for `why`: from the command line the program exits with `code`; else the game list shows why, under the
    /// dialog `kind`.
    fn end(&mut self, world: &mut bevy::prelude::World, why: String, kind: super::DialogKind, code: u8) {
        bevy::log::error!("network: {why}");
        if self.command_line {
            world.write_message(crate::exit::app_exit(code));
        } else {
            world.resource_mut::<super::NetDialog>().show(kind, &why);
            world.resource_mut::<super::Notice>().0 = Some(why);
            self.ended = true;
        }
    }
}

impl NetLobby {
    /// Takes in what the other machines sent and acts on what ends the lobby: a refusal, the other side leaving, the host's Launch.
    /// False when the lobby screen has nothing more to do this frame. Runs on every screen while the lobby lasts (the Fleet screen
    /// is reached from it: #750 O), so joins, leaves, kicks and the Launch are not held up there.
    fn pump(&mut self, world: &mut bevy::prelude::World) -> bool {
        use crate::menu::Skirmish;
        self.peer.update();
        if let Some((why, refusal)) = self.peer.refused() {
            let why = why.to_string();
            self.end(world, why, super::DialogKind::of(refusal), 2);
            return false;
        }
        if let Some(why) = self.peer.left_why() {
            let why = why.to_string();
            self.end(world, why, super::DialogKind::ConnectionLost, 4);
            return false;
        }
        if let Some((setup, seed)) = self.peer.launch_order().cloned() {
            // The host's Launch: this machine loads the battle with the host's final rows and seed.
            crate::combat::set_match_seed(Some(seed));
            world.resource_scope::<Skirmish, ()>(|world, mut sk| {
                if let Err(e) = setup.set(&mut sk, world.resource::<crate::combat::Library>()) {
                    bevy::log::warn!("network: the host's launch setup: {e}");
                }
                crate::menu::start_battle(&mut sk, &mut world.resource_mut::<bevy::prelude::NextState<crate::menu::Screen>>());
            });
            return false;
        }
        true
    }

    fn sync(&mut self, world: &mut bevy::prelude::World) {
        use crate::menu::Skirmish;
        let host = self.peer.is_host();
        if host && self.peer.lobby().is_none() {
            if world.contains_resource::<crate::menu::LobbyLaunch>() {
                // `--lobby <setup>`: the lobby filled in from it (the host's row and the others' fleets), launching by itself.
                let applied = world.resource_scope::<crate::menu::LobbyLaunch, _>(|world, launch| {
                    world.resource_scope::<Skirmish, _>(|world, mut sk| launch.apply(&mut sk, world.resource::<crate::combat::Library>()))
                });
                if let Err(e) = applied {
                    bevy::log::error!("{e}");
                    world.write_message(crate::exit::app_exit(2));
                    return;
                }
                self.autolaunch = true;
            } else if let Some(map) = self.map.take()
                && !world.resource_mut::<Skirmish>().select_map(&map)
            {
                bevy::log::error!("--map {map}: no such skirmish map");
                world.write_message(crate::exit::app_exit(2));
                return;
            } else if !self.command_line {
                // Create Network Game: the map's own rows. Aborting a lobby, or leaving a match, leaves the previous seats in
                // `Skirmish` until the map is picked again; a new game must not open on them.
                world.resource_mut::<Skirmish>().opening_rows();
            }
            let Some(setup) = SkirmishSetup::capture(world.resource::<Skirmish>(), world.resource::<crate::combat::Library>()) else { return };
            let hello = Hello::lobby(world, &self.name, &setup.map);
            self.local = Some((setup.map.clone(), super::discovery::Local::of(&hello)));
            let mut lobby = Lobby::new(setup, &self.name);
            if let Some(game) = self.game.clone() {
                lobby.game = game;
            }
            // The match's seed, chosen now so the host's own battle and the one it sends at the Launch agree (`launch`). A new one per
            // match unless the run was given one (#750).
            crate::combat::set_match_seed(Some(crate::combat::SimRng::new_match_seed()));
            self.peer.open_lobby(hello, lobby);
            if let Some(code) = self.peer.relay_code().map(str::to_string) {
                // The players join with it (the game list's code box, `--join-code`); the lobby screen shows it with a Copy button.
                self.note(if self.private { format!("Only players with the game code {code} can join.") } else { format!("Players join with the game code {code}.") });
            }
            if self.autolaunch {
                self.peer.set_ready(HOST);
            }
        }
        if !host && !self.joined {
            let Some(map) = self.map.clone() else { return };
            self.joined = true;
            let hello = Hello::lobby(world, &self.name, &map);
            self.local = Some((map, super::discovery::Local::of(&hello)));
            self.peer.join_lobby(hello);
        }
        if !self.pump(world) {
            return;
        }
        if let Some((row, _)) = self.peer.seat() {
            crate::commands::set_lobby_row(Some(crate::commands::PlayerId(row as u8)));
        }
        world.resource_scope::<Skirmish, ()>(|world, mut sk| {
            let lib = world.resource::<crate::combat::Library>();
            if host {
                // Rows the lobby changed itself since the last frame (a machine joined or left in `pump`) come to the lobby screen first,
                // so the host's own edits and the requests below are made on them, not on rows that no longer are.
                if let (Some(last), Some(now)) = (self.last.as_ref(), self.peer.lobby().map(|l| &l.setup))
                    && let Some(merged) = SkirmishSetup::capture(&sk, lib).and_then(|mine| lobby_rows_over(&mine, last, now))
                {
                    if let Err(e) = merged.set(&mut sk, lib) {
                        // The host's edits do not fit the new rows: the lobby's rows stand, so no stale row goes back to it.
                        bevy::log::warn!("network: the host's edits do not fit the lobby's new rows ({e}); they are dropped");
                        if let Err(e) = now.set(&mut sk, lib) {
                            bevy::log::warn!("network: the lobby screen cannot show the lobby's new rows ({e})");
                        }
                    }
                    // A machine that took an Open row gets a team of its own on a free-for-all map (`Skirmish::own_team`); the change
                    // goes to every machine below as a host edit.
                    for (i, _) in last.slots.iter().zip(&now.slots).enumerate().filter(|(_, (was, is))| was.kind != SlotKind::Human && is.kind == SlotKind::Human) {
                        sk.own_team(i);
                    }
                    self.last = Some(now.clone());
                }
                // What joined machines asked, by the rules (`menu::NetSeats`); a request let through changes the rows below.
                for (machine, request) in self.peer.take_requests() {
                    let Some(seats) = self.peer.lobby().map(|l| l.seats_for(machine)) else { continue };
                    let refused = match request {
                        Request::Change(want) => sk.request_row(&seats, &want, lib).err(),
                        Request::Ready => match seats.ready_error(&sk) {
                            None => {
                                self.peer.set_ready(machine);
                                None
                            }
                            why => why.map(str::to_string),
                        },
                    };
                    if let Some(why) = refused {
                        bevy::log::info!("network: the lobby refused machine {machine}'s request: {why}");
                    }
                }
            }
            let mine = SkirmishSetup::capture(&sk, lib);
            let edited = mine.is_some() && self.last.is_some() && mine != self.last;
            if host && edited {
                self.peer.set_lobby_setup(mine.clone().expect("captured"));
            }
            if host {
                self.advertise(world, &sk);
            } else if edited && let (Some(mine), Some((row, _))) = (&mine, self.peer.seat()) {
                // This machine's controls changed its row: the host decides; its answer comes as the next lobby.
                if let Some(want) = mine.slots.get(row) {
                    self.peer.change(want.clone());
                    self.asked = Some((want.clone(), std::time::Instant::now()));
                }
                self.last = Some(mine.clone());
                return;
            }
            let Some(mut lobby) = self.peer.lobby().cloned() else { return };
            if let Some((row, _)) = self.peer.seat().filter(|_| !host) {
                // The host takes no change of a ready row: one made while the Ready was on its way is refused.
                if lobby.seats[row].ready {
                    self.asked = None;
                }
                hold_own_row(&mut self.asked, &mut lobby.setup, row, std::time::Instant::now());
            }
            if let (false, Some((row, _)), Some(last)) = (host, self.peer.seat(), &self.last)
                && let (Some(was), Some(now)) = (last.slots.get(row), lobby.setup.slots.get(row))
                && was.race != now.race
                && sk.free_teams()
                && !was.fleet.is_empty()
            {
                self.note("The host has changed your team, resetting your fleet.");
            }
            self.show(&lobby);
            if mine.as_ref() != Some(&lobby.setup)
                && let Err(e) = lobby.setup.set(&mut sk, lib)
            {
                bevy::log::warn!("network: the lobby screen cannot show the host's rows: {e}");
            }
            let names: Vec<String> = lobby.seats.iter().map(|s| s.name.clone()).collect();
            if sk.seat_names != names {
                sk.seat_names = names;
            }
            let seat = self.peer.seat().map(|(row, _)| row);
            if sk.seat != seat {
                sk.seat = seat;
            }
            let seats = self.peer.seat().map(|(_, machine)| lobby.seats_for(machine));
            self.last = Some(lobby.setup.clone());
            if !host && world.resource::<crate::Config>().script == Some(crate::smoke::Script::NetJoin) {
                self.script_step(&mut sk, lib);
            }
            if let Some(s) = seats.as_ref().filter(|_| !host && !self.readied && crate::cli::has("--as-player")) {
                // As a player would: Auto Assign a row left without ships (once), then I'm Ready as soon as the rules let it.
                match s.ready_error(&sk) {
                    None => {
                        bevy::log::info!("network: --as-player: asking to be ready");
                        self.peer.ready();
                        self.readied = true;
                    }
                    Some(crate::menu::READY_NO_FLEET) if !self.assembled && s.may_assemble(&sk) => {
                        bevy::log::info!("network: --as-player: Auto Assign");
                        crate::menu::auto_assign(&mut sk, lib);
                        self.assembled = true;
                    }
                    _ => {}
                }
            }
            if self.autolaunch && seats.as_ref().is_some_and(|s| s.launch_error(&sk).is_none()) {
                bevy::log::info!("network: --lobby: every player is ready; launching");
                self.autolaunch = false;
                crate::menu::start_battle(&mut sk, &mut world.resource_mut::<bevy::prelude::NextState<crate::menu::Screen>>());
            }
            if let Some(seats) = seats
                && world.get_resource::<crate::menu::NetSeats>() != Some(&seats)
            {
                world.insert_resource(seats);
            }
        });
    }
}

/// The lobby's Copy button: the game's code onto the system clipboard, and a notice that it is there (or why not).
pub fn copy_code(world: &mut bevy::prelude::World) {
    let Some(code) = world.get_resource::<NetLobby>().and_then(|n| n.view.code.clone()) else { return };
    let copied = match world.get_resource_mut::<bevy::clipboard::Clipboard>() {
        Some(mut clipboard) => clipboard.set_text(code.clone()).map_err(|e| format!("{e:?}")),
        None => Err("no clipboard".into()),
    };
    let line = match copied {
        Ok(()) => format!("Game code {code} copied."),
        Err(why) => format!("The game code could not be copied ({why}): give the players {code}."),
    };
    world.resource_mut::<NetLobby>().note(line);
}

/// The battle of a network lobby starts (`OnEnter(Screen::Battle)`): the host sends its Launch (the rows its battle loads and the
/// seed), and the peer goes on to the battle's lock-step, whose start waits for every machine to load (`net.rs`).
pub fn launch(world: &mut bevy::prelude::World) {
    let Some(mut net) = world.remove_resource::<NetLobby>() else { return };
    if net.peer.is_host() {
        let setup = SkirmishSetup::capture(world.resource::<crate::menu::Skirmish>(), world.resource::<crate::combat::Library>());
        match setup {
            Some(setup) => net.peer.launch(setup, crate::combat::SimRng::configured_seed()),
            None => bevy::log::error!("network: the lobby has no setup to launch"),
        }
    }
    // What a report of this match is labelled with (#833 phase C): the game code the lobby showed, this machine's row. It hides
    // every name the run saw (`report::seen`).
    let code = world.get_resource::<crate::menu::LobbyView>().and_then(|v| v.code.clone()).or_else(|| net.code.clone());
    let player = net.peer.seat().and_then(|(row, _)| u8::try_from(row).ok());
    world.insert_resource(crate::report::MatchLabel { code, player, desync: vec![] });
    world.remove_resource::<crate::menu::NetSeats>();
    world.remove_resource::<crate::menu::LobbyView>();
    if !net.command_line {
        world.insert_resource(super::MenuMatch);
    }
    world.insert_resource(crate::commands::lockstep::Turns::network(net.peer));
}

impl NetLobby {
    /// `--script net-join` on a joined machine: as a player would, picks the Pirate fleet type (a free-for-all map), Auto Assigns once
    /// the host let that through, then asks to be ready, each step a request the host decides by the rules.
    fn script_step(&mut self, sk: &mut crate::menu::Skirmish, lib: &crate::combat::Library) {
        use crate::menu::{Cell, Choice};
        use crate::scenario::Race;
        let (Some((row, _)), Some(lobby)) = (self.peer.seat(), self.peer.lobby()) else { return };
        let shown = &lobby.setup.slots[row];
        match self.script {
            0 => {
                if sk.free_teams() {
                    sk.choose(Cell::Fleet(row), Choice::Fleet(Race::Pirate));
                }
                self.script = 1;
            }
            1 if !sk.free_teams() || shown.race == Race::Pirate => {
                crate::menu::auto_assign(sk, lib);
                self.script = 2;
            }
            2 if !shown.fleet.is_empty() => {
                bevy::log::info!("network: net-join: fleet accepted ({} ships); asking to be ready", shown.fleet.len());
                self.peer.ready();
                self.script = 3;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;

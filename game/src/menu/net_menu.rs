//! The game list and Create Network Game (#750 phase 4 I, `docs/re/multiplayer-lobby.md`): the state and input the classic view
//! draws from. Main menu > Multiplayer opens the game list. The list asks the local network (`commands::net::discovery`) and, when a
//! relay is set (#833 phase B), the relay's list (`commands::net::relay::Finder`), and shows each game with whether this machine can
//! join it; Join enters the selected game's lobby (`commands::net::start_join`), Create opens Create Network Game, whose Next hosts
//! the game (`commands::net::host_lobby`) and opens the host's lobby.
//!
//! Not retail: with a relay set (#833 phase B), Create Network Game chooses where the game is found (`HostMode`: on the internet,
//! privately, or on the local network), the list's internet games are marked as such, and a code box joins a game by its code
//! (it fills itself from the clipboard when that holds a code).
//!
//! Not retail: in the places the original gives its online chat and friends list, the player's name (stored in the user settings,
//! #750 decision 6), an address box for virtual LANs where the list's broadcast does not reach, and why the last game ended or
//! could not start (`commands::net::Notice`, until the dialogs of phase 4 K). A game whose map is not installed is shown greyed
//! (#750 decision 2; the original hides it). A game of another version or network protocol is hidden unless the player asks to
//! see every game ("Show all", #833 phase D); shown, it is greyed. A greyed game can be picked to read why, never joined.
use super::{Screen, Skirmish};
use crate::commands::net::discovery::{GameInfo, GameList, Local, MAX_GAME_NAME, Status, other_version, status};
use crate::commands::net::relay::Finder;
use bevy::prelude::*;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Instant;

/// Longest typed address (a host name or address, with a port).
pub const MAX_ADDRESS: usize = 64;

/// A text box of these screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// The player's name (game list).
    Name,
    /// Another machine's address to ask (game list).
    Address,
    /// The game's name (Create Network Game).
    GameName,
    /// A game's code to join through the relay (game list, #833 phase B).
    Code,
    /// The Relay option (Display Options, #833 phase D): saved in the user settings as it is typed.
    Relay,
}

impl Field {
    /// The screen whose box this is.
    pub fn screen(self) -> Screen {
        match self {
            Field::Name | Field::Address | Field::Code => Screen::GameList,
            Field::GameName => Screen::CreateNetwork,
            Field::Relay => Screen::Display,
        }
    }
}

/// Not retail: where Create Network Game's game is found (#833 phase B; the original's Friends Only toggle's place). Without a
/// relay every game is on the local network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HostMode {
    /// On the relay and in its list.
    #[default]
    Internet,
    /// On the relay, joined by its code only.
    Private,
    /// On the local network (broadcast, or its address), as before relays.
    Local,
}

impl HostMode {
    /// The toggle's next choice.
    pub fn next(self) -> Self {
        match self {
            HostMode::Internet => HostMode::Private,
            HostMode::Private => HostMode::Local,
            HostMode::Local => HostMode::Internet,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HostMode::Internet => "On the internet",
            HostMode::Private => "By game code only",
            HostMode::Local => "On the local network",
        }
    }
}

/// One row of the game list as the screen shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct GameRow {
    /// The game's id (`GameInfo::id`): picks and joins name the game by it, as rows move when a game goes.
    pub id: u64,
    pub name: String,
    /// The map's display name (its id when the map is not installed here).
    pub map: String,
    pub historical: bool,
    pub players: usize,
    pub max: usize,
    pub status: Status,
    pub selected: bool,
    /// An internet game (#833 phase B): its code on the relay. None: a game of the local network.
    pub code: Option<String>,
    /// The game runs another release or network protocol (`discovery::other_version`): hidden unless every game is shown.
    pub other_version: bool,
}

impl GameRow {
    /// Greyed: the game cannot be joined (its map is not installed here, it is full, or it runs another version).
    pub fn greyed(&self) -> bool {
        self.other_version || matches!(self.status, Status::MapMissing | Status::Full)
    }
}

/// The game list's and Create Network Game's state (what the screens show; the sockets are in `Games`).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct NetMenu {
    pub rows: Vec<GameRow>,
    /// The text box being typed in.
    pub field: Option<Field>,
    pub address: String,
    pub game_name: String,
    /// The game list could not open its socket (the original's No LAN Connection).
    pub no_network: Option<String>,
    /// A join on its way (`commands::net::Joining`): what is joined ("the game at <address>", "game <code>").
    pub joining: Option<String>,
    /// A relay is set (`commands::net::relay_address`): internet games are listed, hosted and joined by code.
    pub relay: bool,
    /// Why the relay's list could not be had (shown as "internet games unavailable"; the LAN games still show).
    pub internet_down: Option<String>,
    /// Create Network Game's choice of where the game is found (`mode` reads it with the relay).
    pub host_mode: HostMode,
    /// The game list's code box.
    pub code: String,
    /// The game list shows the games of other versions too ("Show all"); off when the list opens.
    pub show_all: bool,
    /// How many games of other versions the list hides now.
    pub hidden: usize,
    /// First visible row of the game list (`GAME_ROWS` show).
    pub scroll: usize,
}

impl NetMenu {
    /// The selected game's id, if it can be joined.
    pub fn joinable(&self) -> Option<u64> {
        self.rows.iter().find(|r| r.selected && !r.greyed()).filter(|_| self.joining.is_none()).map(|r| r.id)
    }

    /// Where Create Network Game's game will be found: its choice, or the local network when no relay is set.
    pub fn mode(&self) -> HostMode {
        if self.relay { self.host_mode } else { HostMode::Local }
    }

    /// The code box holds a game code.
    pub fn code_to_join(&self) -> Option<String> {
        crate::commands::net::relay::clean_code(&self.code).filter(|_| self.relay && self.joining.is_none())
    }

    /// Create Network Game's Next: a map is chosen and the game has a name.
    pub fn may_host(&self, sk: &Skirmish) -> bool {
        sk.maps.get(sk.selected).is_some() && !self.game_name.trim().is_empty()
    }
}

/// The game list's sockets and what it knows behind the rows: the games' answers, this machine's data per map, the selection.
#[derive(Resource, Default)]
pub struct Games {
    list: Option<GameList>,
    /// The relay's list (none: no relay set) and the relay's address, read when the list opens.
    internet: Option<(Finder, String)>,
    opened: bool,
    /// The selected game's id and its answer when picked: a changed answer drops the selection (the original keeps it only while
    /// the answer is the same).
    selected: Option<(u64, GameInfo)>,
    local: HashMap<String, Option<Local>>,
    /// Games a smoke script lists as if the local network had answered (`--script game-list-versions`); none otherwise.
    smoke: Vec<GameInfo>,
    /// The list shows the games of other versions too (`NetMenu::show_all`, copied each frame): which rows count toward its length.
    show_all: bool,
}

impl Games {
    /// Smoke hook: lists `info` as a game of the local network (nothing answers at its address).
    pub fn list_for_smoke(&mut self, info: GameInfo) {
        self.smoke.push(info);
    }

    /// The games of both lists, merged (`merge`).
    fn found(&self) -> Vec<(GameInfo, Where)> {
        let mut lan: Vec<(GameInfo, Where)> = self.list.iter().flat_map(|l| l.rows()).map(|r| (r.info.clone(), Where::Lan(r.addr))).collect();
        lan.extend(self.smoke.iter().map(|i| (i.clone(), Where::Lan(SocketAddr::from(([127, 0, 0, 1], 9))))));
        merge(lan, self.internet.iter().flat_map(|(f, _)| f.games()), self.show_all)
    }

    /// Picks the game `id`.
    pub fn pick(&mut self, id: u64) {
        self.selected = self.found().into_iter().find(|(i, _)| i.id == id).map(|(i, _)| (id, i));
    }

    /// How to join the game `id`: at its address, or through the relay by its code.
    pub fn route(&self, id: u64) -> Option<crate::commands::net::Route> {
        use crate::commands::net::Route;
        match self.found().into_iter().find(|(i, _)| i.id == id)?.1 {
            Where::Lan(addr) => Some(Route::Direct(addr.to_string())),
            Where::Relay(code) => self.internet.as_ref().map(|(_, relay)| Route::Relay { relay: relay.clone(), code }),
        }
    }

    pub fn refresh(&mut self) {
        if let Some(l) = self.list.as_mut() {
            l.refresh();
        }
        if let Some((f, _)) = self.internet.as_mut() {
            f.refresh();
        }
    }

    /// Also asks `text` (the address box). Err: why it cannot be asked.
    pub fn add_address(&mut self, text: &str) -> Result<(), String> {
        self.list.as_mut().ok_or("no network")?.add_address(text).map(drop)
    }
}

/// Where a listed game is joined.
#[derive(Clone, Debug, PartialEq)]
enum Where {
    Lan(SocketAddr),
    /// Through the relay, by this code.
    Relay(String),
}

/// The local network's games, then the relay's with their codes, while the list shows fewer than `MAX_ROWS` (a game of another
/// version counts only when `show_all`: hidden, it leaves its place to another). A relay row whose id a LAN row already has is left
/// out: the same game, or a relay that lies (#833 Security).
fn merge<'a>(mut found: Vec<(GameInfo, Where)>, relay: impl Iterator<Item = &'a (String, GameInfo)>, show_all: bool) -> Vec<(GameInfo, Where)> {
    let shows = |i: &GameInfo| show_all || !other_version(i);
    let mut shown = found.iter().filter(|(i, _)| shows(i)).count();
    for (code, info) in relay {
        if shown < crate::commands::net::discovery::MAX_ROWS && !found.iter().any(|(i, _)| i.id == info.id) {
            shown += usize::from(shows(info));
            found.push((info.clone(), Where::Relay(code.clone())));
        }
    }
    found
}

/// The rows the list shows and how many it hides: games of another version are left out unless `show_all`.
pub fn filter(rows: Vec<GameRow>, show_all: bool) -> (Vec<GameRow>, usize) {
    let all = rows.len();
    let shown: Vec<GameRow> = rows.into_iter().filter(|r| show_all || !r.other_version).collect();
    let hidden = all - shown.len();
    (shown, hidden)
}

/// The rows of `games` (each with its code when it is an internet game) for the screen: each game's map by its display name in
/// `maps` (id, name, ...), its status for this machine (`local`: this machine's data for each map, none when the map is not
/// installed), the picked one marked.
pub fn rows(games: &[(GameInfo, Option<String>)], selected: Option<u64>, maps: &[(String, String, bool, usize)], local: &HashMap<String, Option<Local>>) -> Vec<GameRow> {
    games
        .iter()
        .map(|(info, code)| GameRow {
            id: info.id,
            name: info.name.chars().take(MAX_GAME_NAME).collect(),
            map: maps.iter().find(|m| m.0 == info.map).map_or_else(|| info.map.clone(), |m| m.1.clone()),
            historical: info.historical,
            players: info.players,
            max: info.max,
            status: status(info, local.get(&info.map).and_then(Option::as_ref)),
            selected: selected == Some(info.id),
            code: code.clone(),
            other_version: other_version(info),
        })
        .collect()
}

/// The game code in `text` (the clipboard's): a code alone, or an invite link `openprocyon://join/<code>`, its letters from the
/// relay's alphabet (no 0/O, 1/I, so most words are not taken for one). None for anything else.
pub fn code_in(text: &str) -> Option<String> {
    let text = text.trim();
    crate::commands::net::relay::link_code(text).or_else(|| crate::commands::net::relay::link_code(&format!("openprocyon://join/{text}")))
}

/// A typed name as the lobby takes it: no leading spaces, at most `max` characters.
pub fn clean_name(text: &str, max: usize) -> String {
    text.trim_start().chars().take(max).collect()
}

/// Each frame of the game list and Create Network Game: asks and takes in answers, digests this machine's data for each new map
/// (once), drops a selection whose game changed or went, and shows the rows and why the last game ended.
pub(super) fn update_games(world: &mut World) {
    let screen = *world.resource::<State<Screen>>().get();
    if !matches!(screen, Screen::GameList | Screen::CreateNetwork) {
        // Opened, whether or not its socket could be had (the relay's list runs without it).
        if world.resource::<Games>().opened {
            *world.resource_mut::<Games>() = Games::default();
            world.resource_mut::<NetMenu>().show_all = false;
        }
        return;
    }
    let mut games = std::mem::take(&mut *world.resource_mut::<Games>());
    games.show_all = world.resource::<NetMenu>().show_all;
    let mut no_network = None;
    if !games.opened {
        games.opened = true;
        games.internet = crate::commands::net::relay_address().map(|relay| (Finder::new(relay.clone()), relay));
    }
    // ponytail: retried every frame while there is no network (one failed bind); throttle it if that ever shows in a profile.
    if games.list.is_none() {
        match GameList::new() {
            Ok(l) => games.list = Some(l),
            Err(e) => no_network = Some(format!("No LAN connection: {e}")),
        }
    }
    let now = Instant::now();
    if let Some(list) = games.list.as_mut() {
        list.update(now);
    }
    if let Some((finder, _)) = games.internet.as_mut() {
        finder.update(now);
    }
    let found: Vec<(GameInfo, Option<String>)> = games.found().into_iter().map(|(i, w)| (i, if let Where::Relay(code) = w { Some(code) } else { None })).collect();
    let internet_down = games.internet.as_ref().and_then(|(f, relay)| f.down().map(|why| down_text(why, relay)));
    let relay = games.internet.is_some();
    // One entry per map a listed game plays (a full list's worth at most: #750 O), each digested once.
    if games.local.len() > 2 * crate::commands::net::discovery::MAX_ROWS {
        games.local.clear();
    }
    for (info, _) in &found {
        if !games.local.contains_key(&info.map) {
            let local = Local::for_map(world, &info.map);
            games.local.insert(info.map.clone(), local);
        }
    }
    if let Some((id, info)) = &games.selected
        && !found.iter().any(|(i, _)| i.id == *id && i == info)
    {
        games.selected = None;
    }
    let all = rows(&found, games.selected.as_ref().map(|s| s.0), &world.resource::<Skirmish>().maps, &games.local);
    let (shown, hidden) = filter(all, world.resource::<NetMenu>().show_all);
    // A picked game that is hidden now is not picked any more.
    if let Some((id, _)) = &games.selected
        && !shown.iter().any(|r| r.id == *id)
    {
        games.selected = None;
    }
    *world.resource_mut::<Games>() = games;
    let joining = world.get_resource::<crate::commands::net::Joining>().map(|j| j.address().to_string());
    let mut menu = world.resource_mut::<NetMenu>();
    if menu.rows != shown {
        menu.rows = shown;
    }
    if menu.hidden != hidden {
        menu.hidden = hidden;
    }
    if menu.internet_down != internet_down {
        menu.internet_down = internet_down;
    }
    if menu.relay != relay {
        menu.relay = relay;
    }
    // Some exactly while the socket cannot open: cleared once the network comes up. The dialog shows when it is lost.
    let lost = (menu.no_network != no_network).then(|| no_network.clone()).flatten();
    if menu.no_network != no_network {
        menu.no_network = no_network;
    }
    if menu.joining != joining {
        menu.joining = joining;
    }
    if let Some(why) = lost {
        world.resource_mut::<crate::commands::net::NetDialog>().show(crate::commands::net::DialogKind::NoLan, &why);
    }
}

/// Why internet games are unavailable, in a player's words: a relay that cannot be reached "did not answer"; any other reason
/// (another protocol version, a broken answer) is kept, calling the relay the server as the menus do.
pub fn down_text(why: &str, relay: &str) -> String {
    if why.starts_with("cannot reach") || why.contains("did not answer") { format!("the server at {relay} did not answer.") } else { why.replace("the relay", "the server") }
}

/// Typing into the text box in focus: characters, Backspace, Enter (the address box asks that address; the game name box acts as
/// Next, as in the original; the code box joins that game). The name is saved in the user settings as it is typed. Ctrl+V pastes
/// the clipboard into the code box (a code, or an invite link's code).
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(super) fn type_text(
    mut keys: MessageReader<bevy::input::keyboard::KeyboardInput>,
    (held, mut clipboard): (Res<ButtonInput<KeyCode>>, Option<ResMut<bevy::clipboard::Clipboard>>),
    state: Res<State<Screen>>,
    mut menu: ResMut<NetMenu>,
    mut settings: ResMut<super::Settings>,
    mut games: ResMut<Games>,
    mut notice: ResMut<crate::commands::net::Notice>,
    sk: Res<Skirmish>,
    mut actions: MessageWriter<NetAction>,
) {
    use bevy::input::keyboard::Key;
    // A box types only on its own screen (the name and address boxes of the game list also while Create Network Game shows).
    let Some(field) = menu.field.filter(|f| f.screen() == *state.get() || (f.screen() == Screen::GameList && *state.get() == Screen::CreateNetwork)) else {
        keys.clear();
        return;
    };
    for k in keys.read().filter(|k| k.state.is_pressed()) {
        let mut text = match field {
            Field::Name => settings.player_name.clone(),
            Field::Address => menu.address.clone(),
            Field::GameName => menu.game_name.clone(),
            Field::Code => menu.code.clone(),
            // Typing starts from what the box shows: the release's default while none is set.
            Field::Relay => settings.relay.clone().or_else(crate::commands::net::default_relay).unwrap_or_default(),
        };
        let ctrl = held.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
        match &k.logical_key {
            Key::Character(c) if field == Field::Code && ctrl && c.eq_ignore_ascii_case("v") => {
                if let Some(code) = clipboard.as_mut().and_then(|c| c.fetch_text().poll_result()).and_then(Result::ok).and_then(|t| code_in(&t)) {
                    menu.code = code;
                }
                continue;
            }
            Key::Character(_) if ctrl => continue,
            Key::Character(c) => text.extend(c.chars().filter(|c| !c.is_control())),
            Key::Space => text.push(' '),
            Key::Backspace => {
                text.pop();
            }
            Key::Enter if field == Field::Address && menu.address.is_empty() => continue,
            Key::Enter if field == Field::Address => {
                notice.0 = games.add_address(&menu.address).err();
                if notice.0.is_none() {
                    menu.address.clear();
                }
                continue;
            }
            Key::Enter if field == Field::GameName && menu.may_host(&sk) => {
                actions.write(NetAction::Host);
                continue;
            }
            Key::Enter if field == Field::Code => {
                if let Some(code) = menu.code_to_join() {
                    actions.write(NetAction::JoinCode(code));
                }
                continue;
            }
            Key::Escape => {
                menu.field = None;
                continue;
            }
            _ => continue,
        }
        match field {
            Field::Name => {
                let name = clean_name(&text, crate::commands::net::lobby::MAX_NAME);
                if settings.player_name != name {
                    settings.player_name = name;
                    settings.save();
                }
            }
            Field::Address => menu.address = text.chars().filter(|c| !c.is_whitespace()).take(MAX_ADDRESS).collect(),
            Field::GameName => menu.game_name = clean_name(&text, MAX_GAME_NAME),
            Field::Code => menu.code = text.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).take(6).collect(),
            Field::Relay => {
                let relay = super::settings::typed_relay(&text, crate::commands::net::default_relay().as_deref());
                if settings.relay != relay {
                    settings.relay = relay;
                    settings.save();
                }
            }
        }
    }
}

/// What the game list's and Create Network Game's buttons ask of the network (they need the world: `run_actions`).
#[derive(Message, Clone, Debug, PartialEq)]
pub enum NetAction {
    /// Join the game whose id is `.0`.
    Join(u64),
    /// Join the internet game whose code is `.0` (the code box).
    JoinCode(String),
    /// The lobby's Copy button: its game code onto the clipboard.
    CopyCode,
    /// Create Network Game's Next.
    Host,
    /// The lobby's Abort / Quit.
    Leave,
    /// The lobby's I'm Ready.
    Ready,
    /// The host's slot menu: send the machine on row `.0` away.
    Kick(usize),
}

/// Runs the network buttons: Join starts joining the picked game, Next hosts on the `--host` port (else `DEFAULT_PORT`) and opens the
/// lobby, Leave leaves the network lobby for the game list, Ready and Kick go to the network lobby (`commands::net::lobby`). A port
/// in use stays on Create Network Game with why.
pub(super) fn run_actions(world: &mut World) {
    let actions: Vec<NetAction> = world.resource_mut::<Messages<NetAction>>().drain().collect();
    for action in actions {
        let name = world.resource::<super::Settings>().player_name.clone();
        let name = crate::cli::value("--name").unwrap_or(name);
        match action {
            NetAction::Join(id) => {
                let Some(route) = world.resource::<Games>().route(id).filter(|_| !world.contains_resource::<crate::commands::net::Joining>()) else { continue };
                world.resource_mut::<crate::commands::net::Notice>().0 = None;
                let game = world.resource::<NetMenu>().rows.iter().find(|r| r.id == id).map(|r| r.name.clone());
                let joining = crate::commands::net::start_join(route, name, false);
                world.insert_resource(match game {
                    Some(game) => joining.with_game(&game),
                    None => joining,
                });
            }
            NetAction::JoinCode(_) if world.contains_resource::<crate::commands::net::Joining>() => {}
            NetAction::JoinCode(code) => {
                let Some(relay) = world.resource::<Games>().internet.as_ref().map(|(_, r)| r.clone()) else {
                    world.resource_mut::<crate::commands::net::Notice>().0 = Some("Joining by code needs a relay: set one in Options > Display Options.".into());
                    continue;
                };
                world.resource_mut::<crate::commands::net::Notice>().0 = None;
                world.resource_mut::<NetMenu>().field = None;
                world.insert_resource(crate::commands::net::start_join(crate::commands::net::Route::Relay { relay, code }, name, false));
            }
            NetAction::CopyCode => crate::commands::net::lobby::copy_code(world),
            // A second Next of the same frame (key repeat, Enter and a click): the game is already hosted.
            NetAction::Host if world.contains_resource::<crate::commands::net::lobby::NetLobby>() => {}
            // The relay has not answered the first Next yet (#853).
            NetAction::Host if world.contains_resource::<crate::commands::net::Hosting>() => {}
            NetAction::Host => {
                let port = crate::cli::value("--host").and_then(|p| p.trim().parse().ok()).unwrap_or(crate::commands::net::DEFAULT_PORT);
                let game = world.resource::<NetMenu>().game_name.trim().to_string();
                use crate::commands::net::Listing;
                let relay = world.resource::<Games>().internet.as_ref().map(|(_, r)| r.clone()).or_else(crate::commands::net::relay_address);
                let listing = match (world.resource::<NetMenu>().mode(), relay) {
                    (HostMode::Internet, Some(relay)) => Listing::Relay { relay, private: false },
                    (HostMode::Private, Some(relay)) => Listing::Relay { relay, private: true },
                    _ => Listing::Local,
                };
                match listing {
                    // The relay may take seconds to answer: asked on a thread, the screen keeps drawing (#853).
                    Listing::Relay { relay, private } => {
                        world.insert_resource(crate::commands::net::start_hosting(relay, private, port, name, Some(game)));
                        world.resource_mut::<NetMenu>().field = None;
                        world.resource_mut::<crate::commands::net::Notice>().0 = Some(CREATING.into());
                    }
                    Listing::Local => hosted(world, crate::commands::net::host_lobby(port, name, Some(game), listing)),
                }
            }
            NetAction::Leave => crate::commands::net::lobby::leave(world),
            NetAction::Ready => crate::commands::net::lobby::press_ready(world),
            NetAction::Kick(row) => crate::commands::net::lobby::kick(world, row),
        }
    }
}

/// What Create Network Game says while the relay is asked to list the game (#853).
pub const CREATING: &str = "Creating the game on the internet...";

/// Opens the host's lobby, or says why the game could not be hosted.
fn hosted(world: &mut World, lobby: Result<crate::commands::net::lobby::NetLobby, String>) {
    match lobby {
        Ok(lobby) => {
            world.resource_mut::<crate::commands::net::Notice>().0 = None;
            world.insert_resource(lobby);
            world.resource_mut::<NetMenu>().field = None;
            world.resource_mut::<NextState<Screen>>().set(Screen::Lobby);
        }
        Err(why) => {
            warn!("network: {why}");
            world.resource_mut::<crate::commands::net::NetDialog>().show(crate::commands::net::DialogKind::NoLan, &why);
            world.resource_mut::<crate::commands::net::Notice>().0 = Some(why);
        }
    }
}

/// Each frame while the relay is asked to list the game (`commands::net::Hosting`): opens the lobby once it answered (on the local
/// network when it failed). Leaving Create Network Game first drops it: the relay's answer, if any, closes unread.
pub(super) fn poll_hosting(world: &mut World) {
    let Some(hosting) = world.get_resource::<crate::commands::net::Hosting>() else { return };
    if world.get_resource::<State<Screen>>().is_some_and(|s| *s.get() != Screen::CreateNetwork) {
        world.remove_resource::<crate::commands::net::Hosting>();
        if world.resource::<crate::commands::net::Notice>().0.as_deref() == Some(CREATING) {
            world.resource_mut::<crate::commands::net::Notice>().0 = None;
        }
        return;
    }
    let Some(lobby) = hosting.poll() else { return };
    world.remove_resource::<crate::commands::net::Hosting>();
    hosted(world, lobby);
}

/// The game list opens with no text box in focus (Create Network Game's Prev leaves the game name's).
pub(super) fn open_list(mut menu: ResMut<NetMenu>) {
    menu.field = None;
    // An invite link's code (`--invite`), shown in the code box while its join is on its way, and to try again should it fail.
    if menu.code.is_empty()
        && let Some(code) = crate::cli::value("--invite").as_deref().and_then(crate::commands::net::relay::clean_code)
    {
        menu.code = code;
    }
}

/// The code box fills itself from the clipboard when the clipboard holds a game code (`code_in`) and the box is empty: when the game
/// list opens, and when the window comes back to the front on it (the player copied a code from a chat).
pub(super) fn code_from_clipboard(
    state: Res<State<Screen>>,
    mut focus: MessageReader<bevy::window::WindowFocused>,
    mut menu: ResMut<NetMenu>,
    mut clipboard: Option<ResMut<bevy::clipboard::Clipboard>>,
    mut was: bevy::prelude::Local<bool>,
) {
    let on = *state.get() == Screen::GameList;
    let refocused = focus.read().any(|f| f.focused);
    let opened = on && !*was;
    *was = on;
    if !on || !(opened || refocused) || !menu.relay || !menu.code.is_empty() || menu.field == Some(Field::Code) {
        return;
    }
    if let Some(code) = clipboard.as_mut().and_then(|c| c.fetch_text().poll_result()).and_then(Result::ok).and_then(|t| code_in(&t)) {
        menu.code = code;
    }
}

/// Create Network Game opens with the game's name as the player's name's game, until the player types one.
pub(super) fn open_create(mut menu: ResMut<NetMenu>, settings: Res<super::Settings>) {
    if menu.game_name.is_empty() {
        let name = crate::cli::value("--name").unwrap_or_else(|| settings.player_name.clone());
        menu.game_name = crate::commands::net::discovery::default_name(&crate::commands::net::lobby::name_for(&name, 0));
    }
    menu.field = Some(Field::GameName);
}

pub fn plugin(app: &mut App) {
    app.init_resource::<NetMenu>()
        .init_resource::<Games>()
        .add_message::<NetAction>()
        .add_systems(OnEnter(Screen::CreateNetwork), open_create)
        .add_systems(OnEnter(Screen::GameList), open_list)
        .add_systems(Update, (update_games, code_from_clipboard, type_text, run_actions, poll_hosting).chain());
}

#[cfg(test)]
mod tests;

//! The game list and Create Network Game (#750 phase 4 I, `docs/re/multiplayer-lobby.md`): the state and input the classic view
//! draws from. Main menu > Multiplayer opens the game list (LAN only, #750 decision 1: there is no LAN / Internet choice). The list
//! asks the local network (`commands::net::discovery`) and shows each game with whether this machine can join it; Join enters the
//! selected game's lobby (`commands::net::start_join`), Create opens Create Network Game, whose Next hosts the game
//! (`commands::net::host_lobby`) and opens the host's lobby.
//!
//! Not retail: in the places the original gives its online chat and friends list, the player's name (stored in the user settings,
//! #750 decision 6), an address box for virtual LANs where the list's broadcast does not reach, and why the last game ended or
//! could not start (`commands::net::Notice`, until the dialogs of phase 4 K). A game whose map is not installed is shown greyed
//! (#750 decision 2; the original hides it).
use super::{Screen, Skirmish};
use crate::commands::net::discovery::{GameInfo, GameList, Local, MAX_GAME_NAME, Status, status};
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
}

impl GameRow {
    /// Greyed: the game cannot be joined (its map is not installed here, or it is full).
    pub fn greyed(&self) -> bool {
        matches!(self.status, Status::MapMissing | Status::Full)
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
    /// A join on its way (`commands::net::Joining`): the address.
    pub joining: Option<String>,
}

impl NetMenu {
    /// The selected game's id, if it can be joined.
    pub fn joinable(&self) -> Option<u64> {
        self.rows.iter().find(|r| r.selected && !r.greyed()).filter(|_| self.joining.is_none()).map(|r| r.id)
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
    /// The selected game's id and its answer when picked: a changed answer drops the selection (the original keeps it only while
    /// the answer is the same).
    selected: Option<(u64, GameInfo)>,
    local: HashMap<String, Option<Local>>,
}

impl Games {
    /// Picks the game `id`.
    pub fn pick(&mut self, id: u64) {
        self.selected = self.list.as_ref().and_then(|l| l.rows().iter().find(|r| r.info.id == id)).map(|r| (id, r.info.clone()));
    }

    /// The address to join the game `id` on.
    pub fn address(&self, id: u64) -> Option<SocketAddr> {
        self.list.as_ref().and_then(|l| l.rows().iter().find(|r| r.info.id == id)).map(|r| r.addr)
    }

    pub fn refresh(&mut self) {
        if let Some(l) = self.list.as_mut() {
            l.refresh();
        }
    }

    /// Also asks `text` (the address box). Err: why it cannot be asked.
    pub fn add_address(&mut self, text: &str) -> Result<(), String> {
        self.list.as_mut().ok_or("no network")?.add_address(text).map(drop)
    }
}

/// The rows of `games` for the screen: each game's map by its display name in `maps` (id, name, ...), its status for this machine
/// (`local`: this machine's data for each map, none when the map is not installed), the picked one marked.
pub fn rows(games: &[(GameInfo, SocketAddr)], selected: Option<u64>, maps: &[(String, String, bool, usize)], local: &HashMap<String, Option<Local>>) -> Vec<GameRow> {
    games
        .iter()
        .map(|(info, _)| GameRow {
            id: info.id,
            name: info.name.chars().take(MAX_GAME_NAME).collect(),
            map: maps.iter().find(|m| m.0 == info.map).map_or_else(|| info.map.clone(), |m| m.1.clone()),
            historical: info.historical,
            players: info.players,
            max: info.max,
            status: status(info, local.get(&info.map).and_then(Option::as_ref)),
            selected: selected == Some(info.id),
        })
        .collect()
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
        if world.resource::<Games>().list.is_some() {
            *world.resource_mut::<Games>() = Games::default();
        }
        return;
    }
    let mut games = std::mem::take(&mut *world.resource_mut::<Games>());
    let mut no_network = None;
    // ponytail: retried every frame while there is no network (one failed bind); throttle it if that ever shows in a profile.
    if games.list.is_none() {
        match GameList::new() {
            Ok(l) => games.list = Some(l),
            Err(e) => no_network = Some(format!("No LAN connection: {e}")),
        }
    }
    let mut found = vec![];
    if let Some(list) = games.list.as_mut() {
        list.update(Instant::now());
        found = list.rows().iter().map(|r| (r.info.clone(), r.addr)).collect::<Vec<_>>();
    }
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
    let shown = rows(&found, games.selected.as_ref().map(|s| s.0), &world.resource::<Skirmish>().maps, &games.local);
    *world.resource_mut::<Games>() = games;
    let joining = world.get_resource::<crate::commands::net::Joining>().map(|j| j.address().to_string());
    let mut menu = world.resource_mut::<NetMenu>();
    if menu.rows != shown {
        menu.rows = shown;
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

/// Typing into the text box in focus: characters, Backspace, Enter (the address box asks that address; the game name box acts as
/// Next, as in the original). The name is saved in the user settings as it is typed.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(super) fn type_text(
    mut keys: MessageReader<bevy::input::keyboard::KeyboardInput>,
    state: Res<State<Screen>>,
    mut menu: ResMut<NetMenu>,
    mut settings: ResMut<super::Settings>,
    mut games: ResMut<Games>,
    mut notice: ResMut<crate::commands::net::Notice>,
    sk: Res<Skirmish>,
    mut actions: MessageWriter<NetAction>,
) {
    use bevy::input::keyboard::Key;
    if !matches!(state.get(), Screen::GameList | Screen::CreateNetwork) {
        keys.clear();
        return;
    }
    let Some(field) = menu.field else {
        keys.clear();
        return;
    };
    for k in keys.read().filter(|k| k.state.is_pressed()) {
        let mut text = match field {
            Field::Name => settings.player_name.clone(),
            Field::Address => menu.address.clone(),
            Field::GameName => menu.game_name.clone(),
        };
        match &k.logical_key {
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
        }
    }
}

/// What the game list's and Create Network Game's buttons ask of the network (they need the world: `run_actions`).
#[derive(Message, Clone, Debug, PartialEq)]
pub enum NetAction {
    /// Join the game whose id is `.0`.
    Join(u64),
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
                let Some(addr) = world.resource::<Games>().address(id).filter(|_| !world.contains_resource::<crate::commands::net::Joining>()) else { continue };
                world.resource_mut::<crate::commands::net::Notice>().0 = None;
                world.insert_resource(crate::commands::net::start_join(crate::commands::net::Route::Direct(addr.to_string()), name, false));
            }
            // A second Next of the same frame (key repeat, Enter and a click): the game is already hosted.
            NetAction::Host if world.contains_resource::<crate::commands::net::lobby::NetLobby>() => {}
            NetAction::Host => {
                let port = crate::cli::value("--host").and_then(|p| p.trim().parse().ok()).unwrap_or(crate::commands::net::DEFAULT_PORT);
                let game = world.resource::<NetMenu>().game_name.trim().to_string();
                match crate::commands::net::host_lobby(port, name, Some(game), crate::commands::net::relay_address()) {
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
            NetAction::Leave => crate::commands::net::lobby::leave(world),
            NetAction::Ready => crate::commands::net::lobby::press_ready(world),
            NetAction::Kick(row) => crate::commands::net::lobby::kick(world, row),
        }
    }
}

/// The game list opens with no text box in focus (Create Network Game's Prev leaves the game name's).
pub(super) fn open_list(mut menu: ResMut<NetMenu>) {
    menu.field = None;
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
        .add_systems(Update, (update_games, type_text, run_actions).chain());
}

#[cfg(test)]
mod tests;

//! Front-end model shared by both presentations: Main Menu -> Single Player -> Create Skirmish Game -> Skirmish Game Lobby -> battle.
//! Owns the screen state, the lobby/fleet choices (`Skirmish`), saves, the in-game Esc menu and the `Action`s buttons carry.
//! Views (`classic/menu.rs` retail screens) draw the current screen in `BuildMenu` from `MenuModel`
//! and tag their buttons with an `Action`; `buttons` / `save_actions` here run them. Maps: assets/maps/<id> (tools/export_maps.py).

pub mod journal;
mod lobby_scenario;
mod missions;
mod mods;
pub mod net_menu;
mod net_rules;
mod preview;
mod saves;
mod script_hooks;
mod scroll;
mod settings;
mod skirmish;
mod skirmish_setup;
pub use lobby_scenario::*;
pub use missions::*;
pub use mods::*;
pub use net_menu::{Field, GameRow, HostMode, NetMenu};
pub use net_rules::*;
pub use preview::*;
pub use saves::*;
pub use scroll::*;
pub use settings::*;
pub use skirmish::*;
pub use skirmish_setup::*;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde_json::Value;

use crate::bindings::Bindings;
use crate::campaign::{CampaignPoints, CampaignSave};
use crate::{assets_dir, combat::Library};

#[derive(States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Screen {
    #[default]
    Main,
    SinglePlayer,
    CreateSkirmish,
    Lobby,
    Fleet,
    Load,
    Options,
    /// Options > Mods: enable or disable the mods installed in the user folder.
    Mods,
    Controls,
    /// Main menu > Tutorial: Basic Training / Full Training (`Tutorial Screen.tst`).
    Tutorial,
    /// Not retail: Single Player > Custom Missions, the missions mods add (`MissionList`).
    Missions,
    /// Options > Sound Options (`Audio_Options.tst`) and Display Options (`Display Options Screen.tst`).
    Audio,
    Display,
    /// Not retail: Options > Graphics. The look and the five cost groups. Comfort is the next page.
    Graphics,
    /// Not retail: Options > Comfort. Camera shake, colour fringing, vignette, bloom and screen flashes.
    Comfort,
    /// Main menu > Multiplayer: the LAN game list (`Multiplayer Lan Screen.tst`, `net_menu`).
    GameList,
    /// The game list's Create (`Create Network Game Screen.tst`).
    CreateNetwork,
    Battle,
}

/// Ordering handle for the system that runs `Action`s on pressed buttons.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RunButtons;
/// Views draw the current screen here: after key capture, before `RunButtons`, only while a menu is shown.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BuildMenu;
#[derive(Component)]
pub struct MenuRoot;
#[derive(Component, Clone)]
pub enum Action {
    Goto(Screen),
    Quit,
    PickMap(usize),
    Historical(bool),
    /// Step the fleet size limit by this many ships (open maps; the slider's arrows).
    FleetSize(i32),
    /// Step the victory point limit by this many 10-point steps (open maps; the slider's arrows).
    VictoryLimit(i32),
    Claim(usize),
    /// Open or close a lobby pull-down (`None` closes).
    Dropdown(Option<Cell>),
    /// Open or close the fleet screen's ship-name pull-down.
    NameList(bool),
    /// Give the shown fleet ship the name `.0` and close the pull-down.
    PickName(String),
    /// Open or close the lobby's flag picker.
    FlagPicker(bool),
    /// Fly the human slot's flag number `n` (0-9) and close the picker.
    PickFlag(u8),
    /// Scroll the fleet slot bar.
    SlotScroll(i32),
    /// The fleet screen's Crew button (opens the crew tab).
    OpenCrew,
    /// Pick an entry of the open pull-down.
    Choose(Cell, Choice),
    PickShip(usize),
    PickFleet(usize),
    AddShip,
    /// Fill the fleet within the victory points.
    AutoAssign,
    DropShip,
    OpenArms,
    Launch,
    Campaign,
    /// Start a tutorial map ("basic_tutorial" or "tutorial"), run by the same rule interpreter as the campaign.
    Tutorial(&'static str),
    /// Pick custom mission `n` (`MissionList`) for the Custom Missions panel; play it.
    PickMission(usize),
    PlayMission(usize),
    /// Not retail: fold a campaign's missions away on the Custom Missions page, or show them again.
    ToggleCampaign(String),
    OpenLoad,
    Ingame(Option<Page>),
    PickSave(usize),
    /// Not retail: flip the Load Campaign list between newest and oldest save first.
    SortSaves,
    DoLoad,
    DoSave,
    Remove,
    /// Open or close the lobby's Map Description dialog.
    MapInfo(bool),
    /// Open the Load (false) or Save (true) dialog of fleets, crews or arms; pick a file in it; Load / Save; Cancel.
    OpenProfile(crate::profiles::Kind, bool),
    PickProfile(usize),
    DoProfile,
    CloseProfile,
    QuitToMenu,
    /// The Game Summary's next arrow after a won campaign mission: the campaign's next mission starts (`scenario::NextMission`).
    NextMission,
    QuickSave,
    QuickLoad,
    /// Not retail: load the player's newest save (the main menu's Continue).
    Continue,
    /// Not retail: the main menu's update line (#894) opens the newer release's page (`update::open_page`).
    OpenUpdate,
    Rebind(usize),
    RestoreKeys,
    /// Step one Sound / Display option (`Settings`).
    Setting(Setting),
    /// Switch installed mod `n` on or off (applies on the next launch).
    ToggleMod(usize),
    SortMods(ModCol),
    /// Pick mod `n` for the Mods screen's right-hand panel.
    PickMod(usize),
    /// Not retail: move switched-on mod `n` one place later (`true`) or earlier in the load order.
    MoveMod(usize, bool),
    /// Not retail: fold a category's mods away on the Mods page, or show them again.
    ToggleModGroup(String),
    /// Bake the HD skies from the imported ones (`SkyBake`), or stop the bake running.
    BakeSkies,
    /// The game list (`net_menu`): pick row `n`; Join it; Refresh; type in a text box (none: stop typing).
    /// Picks the game with this id (`net_menu::GameRow::id`).
    PickGame(u64),
    /// Not retail: the game list shows the games of other versions too, or hides them again (#833 phase D).
    ShowAllGames,
    JoinGame,
    RefreshGames,
    Focus(Option<Field>),
    /// Not retail: the Relay option back to the release's default (#833 phase D).
    ResetRelay,
    /// Create Network Game's Next: host the game and open its lobby.
    HostGame,
    /// A network lobby's Abort (host) / Quit (joined): leave it for the game list.
    LeaveNetwork,
    /// A network lobby's I'm Ready (one-way; `NetSeats::ready_error` may refuse it).
    Ready,
    /// A network dialog's OK (`commands::net::NetDialog`): it closes and the game list opens, leaving the battle if one is loaded.
    NetDialogOk,
    /// Create Network Game's where-to-host toggle (`net_menu::HostMode`, #833 phase B).
    HostMode,
    /// The game list's code box's Join (#833 phase B).
    JoinCode,
    /// A network lobby's Copy: its game code onto the clipboard (#833 phase B).
    CopyCode,
    /// The report offer (`report::Offer`, #833 phase C): send it to the relay, open it in a text viewer, say no, or open the page
    /// on what the relay keeps.
    SendReport,
    ViewReport,
    DropReport,
    ReportInfo,
}

impl Action {
    /// In game, "go to screen" means "show this in-game page" instead.
    pub fn with_page(self, page: Option<Page>) -> Self {
        match page {
            Some(p) => Action::Ingame(Some(p)),
            None => self,
        }
    }
}

/// Pages of the retail in-game menu (Esc): the menu itself and the Load / Save lists (InGameMenu_Default / _Load_Campaign.tst).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Menu,
    Load,
    Save,
    Options,
    Controls,
    Audio,
    Display,
    /// Not retail: Options > Graphics, the same page as [`Screen::Graphics`].
    Graphics,
    /// Not retail: Options > Comfort, the same page as [`Screen::Comfort`].
    Comfort,
    /// Game Summary (`Multiplayer Stats Screen.tst`): opened by the in-game menu's Summary button and when a skirmish is decided.
    Summary,
    /// The mission's journal (`Journal Screen.tst`, `journal.rs`): the layout draws it, not the menu view.
    Journal,
}
/// The in-game menu is an overlay on the running battle (not a `Screen`), so the battle stays loaded; it pauses the simulation.
/// A sub-state of `Screen::Battle`: it exists only there and starts closed. A change set this frame takes effect next frame.
#[derive(SubStates, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[source(Screen = Screen::Battle)]
pub enum Overlay {
    #[default]
    Closed,
    Open(Page),
}
impl Overlay {
    pub fn page(self) -> Option<Page> {
        match self {
            Overlay::Closed => None,
            Overlay::Open(p) => Some(p),
        }
    }
    /// The page Esc leads to from `page` (None: closed): open -> Menu, Menu -> closed, Controls / Audio / Display / Graphics / Comfort -> Options, others -> Menu.
    pub fn after_esc(page: Option<Page>) -> Overlay {
        match page {
            None => Overlay::Open(Page::Menu),
            Some(Page::Menu) => Overlay::Closed,
            Some(Page::Controls | Page::Audio | Page::Display | Page::Graphics | Page::Comfort) => Overlay::Open(Page::Options),
            Some(_) => Overlay::Open(Page::Menu),
        }
    }
}
/// Reads the open page of the in-game menu: `None` when closed or outside a battle.
#[derive(bevy::ecs::system::SystemParam)]
pub struct InGame<'w> {
    state: Option<Res<'w, State<Overlay>>>,
}
impl InGame<'_> {
    pub fn changed(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.is_changed())
    }
    pub fn page(&self) -> Option<Page> {
        self.state.as_ref().and_then(|s| s.get().page())
    }
}
/// Whether the in-game menu paused the simulation (so closing it resumes; a battle paused by the console or the player stays paused).
#[derive(Resource, Default)]
pub struct PausedByMenu(crate::panels::PauseClaim);
/// What the retail screen files' button elements (`menu/<screen>.json`, by their `impl` name) do in this engine.
#[derive(Clone)]
pub enum RetailButton {
    /// Enabled: runs this action.
    Run(Action),
    /// Shown greyed out (retail greys the button out until its condition holds).
    Disabled,
    /// The tab of the screen that is open now: drawn lit, does nothing.
    CurrentTab,
}

/// The state `retail_button` decides from.
pub struct ButtonContext<'a> {
    /// The open page of the in-game menu.
    pub page: Option<Page>,
    pub skirmish: &'a Skirmish,
    pub outcome: crate::scenario::Outcome,
    /// The game list and Create Network Game (`net_menu`).
    pub net: Option<&'a NetMenu>,
    /// This machine is in a network lobby (`commands::net::lobby::NetLobby`).
    pub net_lobby: bool,
    /// That lobby's rules as this machine sees it, once the host sent the lobby (`NetSeats`).
    pub seats: Option<&'a NetSeats>,
    /// A won campaign run has a next mission (`scenario::next_mission`): the Game Summary's next arrow starts it.
    pub next_mission: bool,
}

/// The action table of the retail buttons and when they are enabled. `None`: not a button of this table (a backdrop, a list, a label,
/// a slider ...), or a retail button this engine does not implement on `screen` (the view then greys it out when it has a label).
/// Views only draw the result.
pub fn retail_button(screen: Screen, impl_: &str, cx: &ButtonContext) -> Option<RetailButton> {
    use RetailButton::{CurrentTab, Disabled, Run};
    let sk = cx.skirmish;
    Some(match (screen, impl_) {
        (Screen::Main, "Open Single Player Menu Button") => Run(Action::Goto(Screen::SinglePlayer)),
        (Screen::Main, "Open Option Screen") => Run(Action::Goto(Screen::Options)),
        (Screen::Main, "Open Multiplayer Screen") => Run(Action::Goto(Screen::GameList)),
        (Screen::GameList, "Open Create Network Game Screen") => Run(Action::Goto(Screen::CreateNetwork)),
        // Join: with a game picked whose map is installed here (`NetMenu::joinable`).
        (Screen::GameList, "Open Next Screen Button") => enabled_if(cx.net.is_some_and(|n| n.joinable().is_some()), Action::JoinGame),
        (Screen::GameList, "Refresh List Of Available Games") => Run(Action::RefreshGames),
        (Screen::GameList, "Open Prev Arrow Button") => Run(Action::Goto(Screen::Main)),
        (Screen::CreateNetwork, "Open Prev Arrow Button") => Run(Action::Goto(Screen::GameList)),
        (Screen::CreateNetwork, "Open Next Arrow Button") if cx.net.is_some_and(|n| n.may_host(sk)) => Run(Action::HostGame),
        (Screen::Main, "Open Tutorial Button") => Run(Action::Goto(Screen::Tutorial)),
        (Screen::Main, "Open Next Screen Button") => Run(Action::Quit),
        (Screen::Tutorial, "Start Basic Training Tutorial Button") => Run(Action::Tutorial("basic_tutorial")),
        (Screen::Tutorial, "Start Full Training Tutorial Button") => Run(Action::Tutorial("tutorial")),
        (Screen::Tutorial, "Open Prev Arrow Button") => Run(Action::Goto(Screen::Main)),
        (Screen::SinglePlayer, "Open Load Campaign Screen Button") => Run(Action::OpenLoad),
        (Screen::SinglePlayer, "Open Next Screen Button") => Run(Action::Campaign),
        (Screen::SinglePlayer, "Open Create Skirmish Game Screen") => Run(Action::Goto(Screen::CreateSkirmish)),
        (Screen::SinglePlayer, "Open Prev Arrow Button") => Run(Action::Goto(Screen::Main)),
        (Screen::CreateSkirmish, "Open Prev Arrow Button") => Run(Action::Goto(Screen::SinglePlayer)),
        (Screen::CreateSkirmish, "Open Next Arrow Button") => Run(Action::Goto(Screen::Lobby)),
        (Screen::Load, "Open Prev Arrow Button") => Run(Action::Goto(Screen::SinglePlayer)),
        (Screen::Load | Screen::Battle, "Load or Save Campaign Button") => Run(if cx.page == Some(Page::Save) { Action::DoSave } else { Action::DoLoad }),
        (Screen::Load | Screen::Battle, "Open Confirm Saved Game Delete Dialog Button") => Run(Action::Remove),
        (Screen::Battle, "Open Next Screen Button") => Run(Action::Ingame(Some(Page::Options))),
        (Screen::Battle, "In Game Menu Stats Screen Button") => Run(Action::Ingame(Some(Page::Summary))),
        // A decided battle continues to the main menu (measured on a won skirmish); opened from the in-game menu it goes back there.
        (Screen::Battle, "Open Next Arrow Button") => Run(match cx.outcome {
            crate::scenario::Outcome::Playing => Action::Ingame(Some(Page::Menu)),
            _ if cx.next_mission => Action::NextMission,
            _ => Action::QuitToMenu,
        }),
        (Screen::Battle, "Open Saved Campaign Screen Button") => Run(Action::Ingame(Some(Page::Save))),
        (Screen::Battle, "Open Load Campaign Screen Button") => Run(Action::Ingame(Some(Page::Load))),
        (Screen::Battle, "InGameMenu QuitGame Button") => Run(Action::QuitToMenu),
        (Screen::Battle, "Open Previous Screen Button") => Run(Action::Ingame(if cx.page == Some(Page::Menu) { None } else { Some(Page::Menu) })),
        // A network lobby: Launch is the host's, once every player is ready (`NetSeats::launch_error`); I'm Ready until it is taken
        // (one-way); Assemble Fleet while the rules let this machine change its fleet; a joined machine's Map Info goes grey once it
        // is ready. Before the host's lobby came, all of them wait.
        (Screen::Lobby, "Open Next Screen Button") if cx.net_lobby => enabled_if(cx.seats.is_some_and(|n| n.host && n.launch_error(sk).is_none()), Action::Launch),
        (Screen::Lobby, "Player Ready Button") if cx.net_lobby => enabled_if(cx.seats.is_some_and(|n| !n.me_ready()), Action::Ready),
        (Screen::Lobby, "Open Ship Selection Screen") if cx.net_lobby => enabled_if(cx.seats.is_some_and(|n| n.may_assemble(sk)), Action::Goto(Screen::Fleet)),
        (Screen::Lobby, "Open Map Description Dialog Button") if cx.net_lobby => enabled_if(cx.seats.is_some_and(|n| n.host || !n.me_ready()), Action::MapInfo(true)),
        // Retail greys Launch Game until a computer opponent is in and (open maps) a fleet is assembled.
        (Screen::Lobby, "Open Next Screen Button") => {
            if sk.launch_error().is_some() {
                Disabled
            } else {
                Run(Action::Launch)
            }
        }
        (Screen::Lobby, "Open Map Description Dialog Button") => Run(Action::MapInfo(true)),
        (Screen::Lobby, "Open Previous Screen Button") if cx.net_lobby => Run(Action::LeaveNetwork),
        (Screen::Lobby, "Open Previous Screen Button") => Run(Action::Goto(Screen::CreateSkirmish)),
        (Screen::Lobby, "Open Ship Selection Screen") if sk.open() => Run(Action::Goto(Screen::Fleet)),
        (Screen::Fleet, "Open Ship Selection Screen") => CurrentTab,
        // Retail greys these out: Crew, Arms and Drop until the picked fleet slot holds a ship, Add until a hull type is clicked.
        (Screen::Fleet, "Add Ship To Fleet Button") => enabled_if(sk.ship_chosen, Action::AddShip),
        (Screen::Fleet, "Drop Ship From Fleet Button") => enabled_if(sk.slot_filled(), Action::DropShip),
        (Screen::Fleet, "Open Crew Selection Screen") => enabled_if(sk.slot_filled(), Action::OpenCrew),
        (Screen::Fleet, "Open Arms Selection Screen") => enabled_if(sk.slot_filled(), Action::OpenArms),
        (Screen::Fleet, "Open Next Arrow Button") => Run(Action::Goto(Screen::Lobby)),
        (Screen::Fleet, "AutoAssign Button") => Run(Action::AutoAssign),
        (Screen::Fleet, "Open Load Fleet Profile Dialog Button") => Run(Action::OpenProfile(crate::profiles::Kind::Fleet, false)),
        (Screen::Fleet, "Open Save Fleet Profile Dialog Button") if sk.human().is_some_and(|h| !h.fleet.is_empty()) => Run(Action::OpenProfile(crate::profiles::Kind::Fleet, true)),
        _ => return None,
    })
}

fn enabled_if(on: bool, action: Action) -> RetailButton {
    if on { RetailButton::Run(action) } else { RetailButton::Disabled }
}

/// Run condition: no in-game menu is open (battle input systems use it so the menu does not click through).
pub fn overlay_closed(ig: InGame) -> bool {
    ig.page().is_none()
}
/// The front end, or the in-game menu over a battle.
pub fn menu_active(state: Res<State<Screen>>, ig: InGame) -> bool {
    *state.get() != Screen::Battle || ig.page().is_some()
}
/// Run condition: the battle's own pointer is in charge (the layout's drawn pointer and the context cursors over ships, with the
/// system pointer hidden): a battle with no in-game menu page and nothing covering it. Otherwise the system pointer shows. A
/// network dialog over a battle (Connection Lost, with a match's report offer above it, #849) and the campaign's Crew & Arms screen
/// (#984) are drawn above the battle's pointer, so the battle's pointer would be hidden under them.
pub fn battle_pointer(state: Res<State<Screen>>, ig: InGame, dialog: Option<Res<crate::commands::net::NetDialog>>, crew: Option<Res<crate::crew_arms::ScreenModel>>) -> bool {
    battle_owns_pointer(*state.get(), ig.page(), covered(dialog.as_deref(), crew.as_deref()))
}
/// A network dialog or the Crew & Arms screen is over the battle.
pub fn covered(dialog: Option<&crate::commands::net::NetDialog>, crew: Option<&crate::crew_arms::ScreenModel>) -> bool {
    dialog.is_some_and(|d| d.0.is_some()) || crew.is_some_and(|m| m.open)
}
/// [`battle_pointer`] from its inputs.
pub fn battle_owns_pointer(screen: Screen, page: Option<Page>, covered: bool) -> bool {
    screen == Screen::Battle && page.is_none() && !covered
}

/// Control Options screen: first visible row and the row waiting for a key press.
#[derive(Resource, Default)]
pub struct CtrlUi {
    /// First row of the classic fixed-height list.
    pub scroll: usize,
    pub capture: Option<usize>,
    /// Not retail: the row whose key the last rebinding took, which got that row's old key instead (the view says so).
    pub swapped: Option<usize>,
}

/// A back/forward arrow button (views mark them; the `Action` alone does not say which way it points).
#[derive(Component)]
pub struct ArrowButton {
    pub forward: bool,
}

/// The retail front-end sound for pointing at (`select == false`) or pressing a widget, chosen by what it does; the names come
/// from the retail `Sound/GUI` files.
pub fn button_sound(action: &Action, arrow: Option<&ArrowButton>, select: bool) -> &'static str {
    let list = matches!(action, Action::PickMap(_) | Action::PickShip(_) | Action::PickFleet(_) | Action::PickSave(_) | Action::Rebind(_));
    if !select {
        return if list { "FE_List_Rollover" } else { "FE_Button_Rollover" };
    }
    match (action, arrow) {
        (_, Some(a)) => {
            if a.forward {
                "FE_Button_Forward_Select"
            } else {
                "FE_Button_Backward_Select"
            }
        }
        _ if list => "FE_List_Select",
        (
            Action::FleetSize(_)
            | Action::VictoryLimit(_)
            | Action::Setting(_)
            | Action::ToggleMod(_)
            | Action::SortMods(_)
            | Action::PickMod(_)
            | Action::MoveMod(..)
            | Action::ToggleModGroup(_),
            _,
        ) => "SpinButton",
        (Action::Launch | Action::Campaign | Action::Tutorial(_), _) => "StartButton",
        (Action::AddShip, _) => "FE_Add",
        (Action::DropShip | Action::Remove, _) => "FE_Drop",
        _ => "FE_Button_Select",
    }
}

/// Rollover when the pointer first reaches a widget, the select sound when it is pressed (not again when the press is released).
#[allow(deprecated)] // Interaction, see pointer.rs
fn button_sounds(
    q: Query<(Entity, &Interaction, &Action, Option<&ArrowButton>), Changed<Interaction>>,
    mut pointed: Local<std::collections::HashSet<Entity>>,
    mut sfx: MessageWriter<crate::audio::Sfx>,
) {
    for (e, i, action, arrow) in &q {
        if !crate::pointer::over(i) {
            pointed.remove(&e);
            continue;
        }
        if pointed.insert(e) {
            sfx.write(crate::audio::Sfx::ui(button_sound(action, arrow, false)));
        }
        if crate::pointer::down(i) {
            sfx.write(crate::audio::Sfx::ui(button_sound(action, arrow, true)));
        }
    }
}

pub fn plugin(app: &mut App) {
    let maps = skirmish_maps();
    // `--menu lobby --map <id>` opens the lobby for that map.
    let asked = crate::cli::value("--map").and_then(|id| maps.iter().position(|m| m.0 == id));
    // The original opens on the historical maps (the 'Historical Maps' box ticked).
    let selected = asked.or_else(|| maps.iter().position(|m| !m.2)).unwrap_or(0);
    let historical = !maps.get(selected).is_some_and(|m| m.2);
    let mut sk = Skirmish {
        map: None,
        slots: vec![],
        maps,
        selected,
        historical,
        fleet_size: FLEET_SIZE.default as usize,
        draw: 0,
        victory_limit: VICTORY_LIMIT.default,
        map_doc: Default::default(),
        error: None,
        dropdown: None,
        name_open: false,
        flag_picker: false,
        ship_pick: 0,
        ship_chosen: false,
        view_slot: false,
        fleet_pick: 0,
        slot_scroll: 0,
        seat_names: vec![],
        seat: None,
        map_scroll: 0,
        scroll: 0,
        arms_open: false,
        arms_tab: false,
        map_info: false,
        profile: None,
    };
    sk.load_map();
    app.insert_resource(sk)
        .add_systems(OnEnter(Screen::Battle), (clear_menu, stop_music))
        .add_systems(OnEnter(Screen::Main), (start_music, exit_after_lobby_scenario))
        .add_systems(Update, follow_music_volume)
        .insert_resource(SaveUi { list: crate::campaign::list_saves(), ..default() })
        .add_sub_state::<Overlay>()
        .init_resource::<PausedByMenu>()
        .init_resource::<ScrollTo>()
        .init_resource::<CtrlUi>()
        .insert_resource(Settings::load())
        .insert_resource(ModList::load())
        .insert_resource(MissionList::load())
        .init_resource::<BakeJob>()
        .init_resource::<KindCheck>()
        .add_systems(Update, (start_kind_check, scan_mod_files).run_if(in_state(Screen::Mods)))
        .add_systems(Update, (apply_settings, poll_bake, poll_kind_check))
        .add_systems(Last, stop_bake_on_exit)
        .configure_sets(Update, BuildMenu.after(capture_key).before(RunButtons).run_if(menu_active))
        .add_systems(
            Update,
            (
                capture_key,
                slider_drag.run_if(|s: Res<State<Screen>>| matches!(s.get(), Screen::CreateSkirmish | Screen::CreateNetwork)),
                scroll_drag,
                dropdown_release,
                buttons.in_set(RunButtons).run_if(menu_active),
                button_sounds.before(RunButtons).run_if(menu_active),
                save_actions,
                save_text.run_if(menu_active),
                mods::search_text.run_if(menu_active),
                forget_swap,
                profile_keys.run_if(menu_active),
            ),
        )
        .init_resource::<journal::Journal>()
        .add_systems(Update, (journal::input, journal::sound).chain().run_if(in_state(Screen::Battle)))
        .add_systems(PostUpdate, (summary_on_end, esc_menu).chain().run_if(in_state(Screen::Battle)))
        .add_systems(Update, (lobby_scenario, autolaunch).chain().run_if(in_state(Screen::Lobby)))
        .add_systems(Update, (scroll_controls, scroll_saves, scroll_mods, scroll_missions, scroll_games).before(BuildMenu).run_if(menu_active))
        .add_systems(Update, scroll_skirmish.after(RunButtons).run_if(menu_active))
        .add_plugins((script_hooks::plugin, net_menu::plugin));
}

#[derive(Component)]
struct MenuMusic;

/// Retail front-end track (the original loads "FrontEndMusic"); plays from the main menu until a battle starts.
fn start_music(mut commands: Commands, assets: Res<AssetServer>, playing: Query<(), With<MenuMusic>>) {
    if playing.is_empty() {
        let e = crate::audio::music(&mut commands, &assets, "FrontEndMusic");
        // Starts silent: the saved levels are only applied in the first frame, so `follow_music_volume` sets the real level.
        commands.entity(e).remove::<crate::audio::Music>().insert((MenuMusic, PlaybackSettings::LOOP.with_volume(bevy::audio::Volume::Linear(0.0))));
    }
}

/// Keeps the menu track at the Music slider's level every frame (the volume given at spawn is never revisited).
fn follow_music_volume(mut music: Query<&mut AudioSink, With<MenuMusic>>) {
    for mut sink in &mut music {
        sink.set_volume(bevy::audio::Volume::Linear(crate::audio::MUSIC_VOL * volume(Setting::Music)));
    }
}

fn stop_music(mut commands: Commands, music: Query<Entity, With<MenuMusic>>) {
    for e in &music {
        commands.entity(e).despawn();
    }
}

// The menu builder does not run in battle, so it cannot remove the previous screen there.
fn clear_menu(mut commands: Commands, roots: Query<Entity, With<MenuRoot>>) {
    for e in &roots {
        commands.entity(e).despawn();
    }
}

pub fn text_of(strings: &Value, id: &str) -> String {
    strings[id].as_str().unwrap_or("").to_string()
}

/// An end message (`scenario::EndMessage`, `EndLine`) as shown: a game-string id's text, or the text a map's media gave in its place
/// (`rules::Script::end_message`).
pub fn end_text(strings: &Value, message: &str) -> String {
    if message.starts_with("IDGS_") { text_of(strings, message) } else { message.to_string() }
}

/// The retail string table (`menu/strings.json`), read once.
pub fn strings() -> &'static Value {
    static S: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    S.get_or_init(|| crate::data::try_json(&assets_dir().join("menu/strings.json")).unwrap_or(Value::Null))
}

/// Everything a front-end screen is drawn from.
#[derive(SystemParam)]
pub struct MenuModel<'w> {
    pub sk: Res<'w, Skirmish>,
    pub ig: InGame<'w>,
    pub saves: Res<'w, SaveUi>,
    pub binds: Res<'w, Bindings>,
    pub ctrl: Res<'w, CtrlUi>,
    pub lib: Res<'w, Library>,
    pub state: Res<'w, State<Screen>>,
    pub settings: Res<'w, Settings>,
    pub mods: Res<'w, ModList>,
    pub missions: Res<'w, MissionList>,
    pub stats: Res<'w, crate::stats::GameStats>,
    pub outcome: Res<'w, crate::scenario::Outcome>,
    pub end_message: Res<'w, crate::scenario::EndMessage>,
    /// The campaign chain being played, if any: the Game Summary's next arrow goes on to its next mission.
    pub run: Option<Res<'w, crate::campaign::CampaignRun>>,
    /// What the scripts show: the Game Summary's points on a campaign map.
    pub mission_screen: Res<'w, crate::rules::MissionScreen>,
    pub net: Res<'w, NetMenu>,
    pub notice: Res<'w, crate::commands::net::Notice>,
    pub net_lobby: Option<Res<'w, crate::commands::net::lobby::NetLobby>>,
    /// A network lobby's rules and what its screens show beyond the rows.
    pub seats: Option<Res<'w, NetSeats>>,
    pub lobby: Option<Res<'w, LobbyView>>,
    /// The update check (#894), when this run checks.
    pub update: Option<Res<'w, crate::update::Notice>>,
}
/// An entry of an open pull-down list (see `classic::menu::dropdown`); `.0` is whether it also picks on release.
#[derive(Component)]
pub struct ListEntry(pub bool);

/// Retail pull-downs stay open while the button is held: press the cell, drag to an entry, release to pick it. The lobby's current
/// value (a plain click) does not pick on release, so that click keeps the list open.
#[allow(deprecated)] // Interaction, see pointer.rs
fn dropdown_release(
    mouse: Res<ButtonInput<MouseButton>>,
    entries: Query<(&Action, &Interaction, &ListEntry)>,
    mut sk: ResMut<Skirmish>,
    lib: Res<Library>,
    net: Option<Res<NetSeats>>,
    mut net_actions: MessageWriter<net_menu::NetAction>,
) {
    if !mouse.just_released(MouseButton::Left) {
        return;
    }
    let Some((action, ..)) = entries.iter().find(|(_, i, e)| e.0 && crate::pointer::over(i)) else { return };
    // A network lobby: the same rules as a click (`buttons`).
    if net.as_ref().is_some_and(|n| !n.allows(&sk, action)) {
        return;
    }
    apply(&mut sk, &lib, action);
    if let Action::Choose(Cell::Player(i), Choice::Kick) = action {
        net_actions.write(net_menu::NetAction::Kick(*i));
    }
}

/// Which list a draggable scrollbar scrolls (retail scrollbars all work the same: press the track or thumb and drag).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScrollKind {
    Maps,
    Ships,
    Mods,
    /// The crew / weapon list of the Crew and Arms screens (owned by `crew_arms`, which reads `ScrollTo`).
    Crew,
    /// The multiplayer game list.
    Games,
    /// The campaign save lists (Load Campaign, in-game Load / Save).
    Saves,
    /// The Custom Missions list.
    Missions,
}
/// A scrollbar's track (views attach it, with a `RelativeCursorPosition`): the list's row counts and the thumb's share of the track.
#[derive(Component, Clone, Copy, Debug)]
pub struct ScrollTrack {
    pub kind: ScrollKind,
    pub total: usize,
    pub visible: usize,
    pub thumb: f32,
}
/// The first row a dragged scrollbar asks for; the owner of a list not held by `Skirmish` takes it.
#[derive(Resource, Default)]
pub struct ScrollTo(pub Option<(ScrollKind, usize)>);

/// The track a held mouse button is dragging: the one pressed when the drag began, until the button is let go.
fn held_track<T: Copy>(mouse: &ButtonInput<MouseButton>, dragging: &mut Option<T>, pressed: Option<T>) -> Option<T> {
    if !mouse.pressed(MouseButton::Left) {
        *dragging = None;
        return None;
    }
    if dragging.is_none() {
        *dragging = pressed;
    }
    *dragging
}

/// Dragging any scrollbar. The menu is rebuilt after every change, so the drag is remembered here rather than in the node.
#[allow(deprecated)] // Interaction, see pointer.rs
fn scroll_drag(
    tracks: Query<(&ScrollTrack, &Interaction, &bevy::ui::RelativeCursorPosition)>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut sk: ResMut<Skirmish>,
    mut to: ResMut<ScrollTo>,
    mut mods: ResMut<ModList>,
    mut net: ResMut<NetMenu>,
    mut saves: ResMut<SaveUi>,
    mut missions: ResMut<MissionList>,
    mut dragging: Local<Option<ScrollKind>>,
) {
    let Some(kind) = held_track(&mouse, &mut dragging, tracks.iter().find(|(_, i, _)| crate::pointer::down(i)).map(|(t, ..)| t.kind)) else { return };
    let Some((t, y)) = tracks.iter().find(|(t, ..)| t.kind == kind).and_then(|(t, _, rel)| rel.normalized.map(|p| (*t, p.y + 0.5))) else { return };
    // The thumb's centre follows the cursor along the room its length leaves.
    let pos = ((y - t.thumb / 2.0) / (1.0 - t.thumb).max(0.01)).clamp(0.0, 1.0);
    let row = (pos * t.total.saturating_sub(t.visible) as f32).round() as usize;
    match kind {
        ScrollKind::Maps => sk.map_scroll = row,
        ScrollKind::Ships => sk.scroll = row,
        ScrollKind::Mods => mods.scroll = row,
        ScrollKind::Crew => to.0 = Some((kind, row)),
        ScrollKind::Games => net.scroll = row,
        ScrollKind::Saves => saves.scroll = row,
        ScrollKind::Missions => missions.scroll = row,
    }
}

/// A Create Skirmish slider's track (views attach it, with a `RelativeCursorPosition`, to the node between the end caps): holding the
/// mouse on it drags the knob. Measured on a retail screenshot: a 134 px track and a 22 px knob.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum SliderTrack {
    Victory,
    Fleet,
}
pub const SLIDER_TRACK: f32 = 134.0;
pub const SLIDER_KNOB: f32 = 22.0;

/// Dragging a slider's knob. The menu is rebuilt after every change, so the drag is remembered here rather than in the node.
#[allow(deprecated)] // Interaction, see pointer.rs
fn slider_drag(
    tracks: Query<(&SliderTrack, &Interaction, &bevy::ui::RelativeCursorPosition)>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut sk: ResMut<Skirmish>,
    lib: Res<Library>,
    mut dragging: Local<Option<SliderTrack>>,
) {
    let Some(kind) = held_track(&mouse, &mut dragging, tracks.iter().find(|(_, i, _)| crate::pointer::down(i)).map(|(t, ..)| *t)) else { return };
    let Some(x) = tracks.iter().find(|(t, ..)| **t == kind).and_then(|(.., rel)| rel.normalized).map(|p| p.x + 0.5) else { return };
    let fraction = (x * SLIDER_TRACK - SLIDER_KNOB / 2.0) / (SLIDER_TRACK - SLIDER_KNOB);
    match kind {
        SliderTrack::Victory => {
            let v = VICTORY_LIMIT.at(fraction);
            if v != sk.victory_limit {
                sk.victory_limit = v;
            }
        }
        SliderTrack::Fleet => {
            let v = FLEET_SIZE.at(fraction) as i32 - sk.fleet_size as i32;
            if v != 0 {
                apply(&mut sk, &lib, &Action::FleetSize(v));
            }
        }
    }
}

/// Changes whenever the drawn screen would: views rebuild when it differs from the last one they drew.
pub type MenuKey = (Screen, usize, bool, usize, Vec<Slot>, Option<&'static str>, [usize; 6], u32, u32, String);
impl MenuModel<'_> {
    pub fn screen(&self) -> Screen {
        *self.state.get()
    }
    /// Whether anything `key` reads was touched this frame; when not, the key (a large formatted string) cannot have changed.
    pub fn changed(&self) -> bool {
        self.sk.is_changed()
            || self.ig.changed()
            || self.saves.is_changed()
            || self.binds.is_changed()
            || self.ctrl.is_changed()
            || self.state.is_changed()
            || self.settings.is_changed()
            || self.mods.is_changed()
            || self.missions.is_changed()
            || self.stats.is_changed()
            || self.net.is_changed()
            || self.notice.is_changed()
            || self.seats.as_ref().is_some_and(|r| r.is_changed())
            || self.lobby.as_ref().is_some_and(|r| r.is_changed())
    }
    pub fn key(&self, window: &Window) -> MenuKey {
        let (sk, ui, cui) = (&self.sk, &self.saves, &self.ctrl);
        (
            self.screen(),
            sk.selected,
            sk.historical,
            sk.fleet_size,
            sk.slots.clone(),
            sk.error,
            [sk.ship_pick, sk.fleet_pick, sk.scroll, usize::from(sk.ship_chosen), usize::from(sk.view_slot), sk.victory_limit as usize],
            window.width() as u32,
            window.height() as u32,
            format!(
                "{:?}|{:?}|{}|{:?}|{}|{}|{}|{:?}|{:?}|{:?}|{}|{}|{}",
                self.ig.page(),
                ui.selected,
                ui.name,
                ui.status,
                ui.scroll,
                ui.list.len(),
                cui.scroll,
                (cui.capture, &self.binds.rows),
                (&self.settings, &self.mods, (self.missions.picked, self.missions.scroll, &self.missions.collapsed)),
                (sk.dropdown, sk.name_open, sk.map_info, sk.arms_open, sk.arms_tab),
                sk.flag_picker,
                sk.map_scroll,
                sk.slot_scroll
            ) + &if self.ig.page() == Some(Page::Summary) { self.stats.table() } else { String::new() }
                + &format!("|{:?}|{:?}|{}|{:?}|{:?}", self.net, self.notice, self.net_lobby.is_some(), self.seats.as_deref(), self.lobby.as_deref())
                // the update answer comes after the menu is drawn
                + &format!("|{:?}", self.update.as_deref().and_then(crate::update::Notice::newer)),
        )
    }
}

/// The Launch button: the battle starts when the lobby has a human and an opponent (and, on open maps, a fleet).
fn launch(sk: &mut Skirmish, next: &mut NextState<Screen>) {
    sk.error = sk.launch_error();
    if sk.error.is_none() {
        start_battle(sk, next);
    }
}

/// The lobby's battle loads (Launch, or a network lobby's launch on every machine, `commands::net::lobby`).
pub fn start_battle(sk: &mut Skirmish, next: &mut NextState<Screen>) {
    sk.map = sk.maps.get(sk.selected).map(|m| m.0.clone());
    next.set(Screen::Battle);
}

/// `--lobby <spec>` (`lobby_scenario.rs`, tools/battle_check.py) or `--replay` of a lobby battle: sets the lobby up, then presses Launch. A spec the
/// lobby refuses ends the run with status 2 instead of silently playing something else.
fn lobby_scenario(
    scenario: Option<Res<LobbyLaunch>>,
    mut sk: ResMut<Skirmish>,
    lib: Res<Library>,
    mut next: ResMut<NextState<Screen>>,
    mut done: Local<bool>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(scenario) = scenario.filter(|_| !*done) else { return };
    *done = true;
    if crate::cli::has("--host") {
        // A network lobby's host: its lobby is filled in from the setup and launches when every player is ready (`commands::net::lobby`).
        return;
    }
    if let Err(err) = scenario.apply(&mut sk, &lib) {
        error!("{err}");
        exit.write(crate::exit::app_exit(2));
        return;
    }
    launch(&mut sk, &mut next);
}

/// A `--lobby` launch (a tool starting a battle, `lobby_scenario`) ends the process when the player leaves the battle for the main
/// menu (the Game Summary's continue arrow, F10, the in-game menu's quit), as a `--shot` run does after the battle: the tool waiting
/// on the process sees it exit instead of a menu nobody asked for. Interactive menu play has no `LobbyLaunch` and is unchanged.
fn exit_after_lobby_scenario(scenario: Option<Res<LobbyLaunch>>, mut exit: MessageWriter<AppExit>) {
    if scenario.is_some() {
        exit.write(AppExit::Success);
    }
}

/// Dev/smoke hook (`--menu lobby --autolaunch`): fills the human fleet like the fleet screen would and launches.
fn autolaunch(mut sk: ResMut<Skirmish>, lib: Res<Library>, cfg: Res<crate::Config>, mut next: ResMut<NextState<Screen>>) {
    if !cfg.autolaunch {
        return;
    }
    if sk.open() {
        sk.choose(Cell::Player(1), Choice::Computer);
        for _ in 0..sk.fleet_size {
            apply(&mut sk, &lib, &Action::AddShip);
        }
    }
    if sk.launch_error().is_none() {
        start_battle(&mut sk, &mut next);
    }
}

/// Esc: open the in-game menu (pausing the simulation), or step back / resume. Runs in PostUpdate so systems that used this Esc
/// (star map, right-click menu) can swallow it first. `--script ingame|ingame-load|ingame-save|ingame-quit` opens a page at frame 60 for screenshots.
fn esc_menu(
    mission: Option<Res<crate::rules::BattleScript>>,
    keys: Res<ButtonInput<KeyCode>>,
    cfg: Res<crate::Config>,
    (ig, mut paused, mut next): (InGame, ResMut<PausedByMenu>, ResMut<NextState<Overlay>>),
    mut ui: ResMut<SaveUi>,
    mut vtime: ResMut<Time<Virtual>>,
    mut commands: Commands,
    roots: Query<Entity, With<MenuRoot>>,
    players: Option<Res<crate::commands::Players>>,
) {
    // The crew screen, and the journal, which takes its own Esc (`journal::input`).
    if mission.as_ref().is_some_and(|m| m.script.crew_screen) || ig.page() == Some(Page::Journal) {
        return;
    }
    // In a match the menu opens over a battle that plays on (#369 phase 3 F).
    let pausable = crate::gametime::pausable(players.as_deref());
    use crate::smoke::Script as S;
    let scripted = (cfg.frame == 60).then(|| match cfg.script {
        Some(S::Ingame) => Some(Page::Menu),
        Some(S::IngameLoad | S::IngameDoLoad) => Some(Page::Load),
        Some(S::IngameQuit) => Some(Page::Menu),
        Some(S::IngameSave) => Some(Page::Save),
        Some(S::IngameOptions) => Some(Page::Options),
        Some(S::IngameControls) => Some(Page::Controls),
        _ => None,
    });
    if let Some(Some(page)) = scripted {
        ui.open();
        *next = NextState::Pending(Overlay::Open(page));
        if pausable {
            paused.0.claim_afresh(&mut vtime);
        }
    } else if keys.just_pressed(KeyCode::Escape) {
        let target = Overlay::after_esc(ig.page());
        match target {
            Overlay::Closed => close_overlay(&mut commands, &roots, &mut paused, &mut next, &mut vtime),
            Overlay::Open(_) => {
                if pausable && ig.page().is_none() {
                    paused.0.claim_afresh(&mut vtime);
                } else if pausable {
                    vtime.pause();
                }
                next.set(target);
            }
        }
    }
}

/// A decided battle plays on under the end line (`scenario::EndLine`) for `END_LINE_SECS`, then shows the Game Summary when its end
/// rule asks for it ('End Game' `Show Stats Screen`, `scenario::EndSummary`), on every map. Without it the campaign's next mission
/// starts after a won mission, and otherwise the game goes back to the main menu (mission 13's credits). A mission won by 'Goto Next
/// Level' opens its journal instead (#913), whose exit goes on to the next mission.
#[allow(clippy::too_many_arguments)]
fn summary_on_end(
    (run, out, summary): (Option<Res<crate::campaign::CampaignRun>>, Res<crate::scenario::Outcome>, Res<crate::scenario::EndSummary>),
    (script, mut book): (Option<Res<crate::rules::BattleScript>>, ResMut<journal::Journal>),
    (mut paused, mut next, mut screen): (ResMut<PausedByMenu>, ResMut<NextState<Overlay>>, ResMut<NextState<Screen>>),
    mut commands: Commands,
    mut vtime: ResMut<Time<Virtual>>,
    mut waited: Local<f32>,
    players: Option<Res<crate::commands::Players>>,
) {
    if *out == crate::scenario::Outcome::Playing {
        *waited = 0.0;
        return;
    }
    let before = *waited;
    *waited += vtime.delta_secs();
    if before >= crate::scenario::END_LINE_SECS || *waited < crate::scenario::END_LINE_SECS {
        return;
    }
    let pausable = crate::gametime::pausable(players.as_deref());
    if let Some(j) = journal::at_end(script.as_deref(), *out).filter(|_| pausable) {
        journal::open(j, &mut book, &mut next, &mut paused, &mut vtime, pausable);
        return;
    }
    if !summary.0 {
        if crate::scenario::next_mission(run.as_deref(), *out).is_some() {
            commands.insert_resource(crate::scenario::NextMission(true));
        } else {
            screen.set(Screen::Main);
        }
        return;
    }
    *next = NextState::Pending(Overlay::Open(Page::Summary));
    // PROVISIONAL: in a match the battle plays on under the summary, as under the in-game menu.
    if pausable {
        paused.0.claim_afresh(&mut vtime);
    }
}

fn close_overlay(commands: &mut Commands, roots: &Query<Entity, With<MenuRoot>>, paused: &mut PausedByMenu, next: &mut NextState<Overlay>, vtime: &mut Time<Virtual>) {
    for e in roots {
        commands.entity(e).despawn();
    }
    paused.0.release(vtime);
    next.set(Overlay::Closed);
}

/// While a Control Options row waits for a key: the next bindable key press rebinds it (Esc cancels, and is not seen by the in-game menu).
pub fn capture_key(mut keys: ResMut<ButtonInput<KeyCode>>, mut cui: ResMut<CtrlUi>, mut binds: ResMut<Bindings>) {
    let Some(row) = cui.capture else { return };
    let pressed = keys.get_just_pressed().copied().find(|k| crate::bindings::bindable(*k));
    if keys.just_pressed(KeyCode::Escape) {
        keys.clear_just_pressed(KeyCode::Escape);
        cui.capture = None;
    } else if let Some(k) = pressed {
        keys.clear_just_pressed(k);
        cui.swapped = binds.rebind(row, k);
        binds.save();
        cui.capture = None;
    }
}

/// Not retail: the "moved to" note of a rebinding lasts while Control Options shows; leaving the page (front end or in game) forgets it.
fn forget_swap(state: Res<State<Screen>>, ig: InGame, mut cui: ResMut<CtrlUi>) {
    let showing = *state.get() == Screen::Controls || ig.page() == Some(Page::Controls);
    if !showing && cui.swapped.is_some() {
        cui.swapped = None;
    }
}

/// The lobby / fleet-screen choices (everything that only edits the `Skirmish`).
/// Auto Assign for the human fleet (see `auto_build`).
pub fn auto_assign(sk: &mut Skirmish, lib: &Library) {
    let Some(i) = sk.me() else { return };
    let mut slot = sk.slots[i].clone();
    let race = slot.race;
    auto_build(&mut slot, sk.victory_limit, sk.fleet_size, lib, 0, false, race);
    sk.slots[i] = slot;
    sk.error = None;
    if let Some(h) = sk.human().filter(|h| !h.fleet.is_empty()) {
        sk.fleet_pick = h.fleet.len() - 1;
        sk.view_slot = true;
        sk.show_picked_slot();
    }
}

fn apply(sk: &mut Skirmish, lib: &Library, action: &Action) {
    match action {
        Action::PickMap(m) => {
            sk.selected = *m;
            sk.load_map();
        }
        Action::Historical(h) => {
            sk.historical = *h;
            sk.map_scroll = 0;
            if let Some(p) = sk.maps.iter().position(|m| m.2 != *h) {
                sk.selected = p;
                sk.load_map();
            }
        }
        Action::VictoryLimit(d) => sk.victory_limit = VICTORY_LIMIT.step_value(sk.victory_limit, *d),
        Action::FleetSize(d) => {
            sk.fleet_size = FLEET_SIZE.step_value(sk.fleet_size as u32, *d) as usize;
            let n = sk.fleet_size;
            for s in &mut sk.slots {
                s.truncate_fleet(n);
            }
            sk.fleet_pick = sk.fleet_pick.min(n - 1);
            sk.scroll_slots(0);
        }
        Action::Claim(i) => {
            if sk.slots[*i].kind != Kind::Human {
                for s in &mut sk.slots {
                    if s.kind == Kind::Human {
                        s.kind = Kind::Computer;
                    }
                }
                sk.slots[*i].kind = Kind::Human;
                sk.error = None;
                (sk.ship_pick, sk.fleet_pick, sk.scroll) = (0, 0, 0);
                (sk.ship_chosen, sk.view_slot) = (false, false);
            }
        }
        Action::FlagPicker(open) => sk.flag_picker = *open,
        Action::PickFlag(n) => {
            let n = (*n).min(9);
            // The original takes any of the ten, one another fleet of the type flies included.
            if let Some(i) = sk.me() {
                sk.slots[i].flag = n;
                sk.flag_picker = false;
            }
        }
        Action::SlotScroll(d) => sk.scroll_slots(*d),
        Action::Dropdown(cell) => sk.dropdown = *cell,
        Action::NameList(open) => sk.name_open = *open && sk.view_slot && sk.slot_filled(),
        Action::PickName(name) => sk.pick_name(name),
        Action::Choose(cell, choice) => sk.choose(*cell, *choice),
        Action::OpenArms | Action::OpenCrew => {
            sk.arms_open = sk.open() && sk.slot_filled();
            sk.arms_tab = matches!(action, Action::OpenArms);
        }
        Action::PickShip(row) => {
            (sk.ship_pick, sk.ship_chosen, sk.view_slot, sk.name_open) = (*row, true, false, false);
            sk.error = None;
        }
        Action::MapInfo(open) => sk.map_info = *open,
        Action::OpenProfile(kind, save) => sk.open_profile(*kind, *save, lib),
        Action::PickProfile(n) => sk.pick_profile(*n),
        Action::DoProfile => sk.do_profile(lib),
        Action::CloseProfile => sk.profile = None,
        Action::PickFleet(row) => {
            (sk.fleet_pick, sk.view_slot, sk.name_open) = (*row, true, false);
            sk.show_picked_slot();
        }
        Action::AddShip => {
            sk.name_open = false;
            let (limit, pick, left) = (sk.fleet_size, sk.ship_pick, sk.points_left(lib));
            let mut error = None;
            if let Some(h) = sk.human_mut().filter(|h| h.fleet.len() < limit)
                && let Some(&ci) = offered(lib, h.race).get(pick)
            {
                if i64::from(lib.classes[ci].points) <= left {
                    h.push_ship(&lib.classes[ci].name);
                    sk.fleet_pick = h.fleet.len() - 1;
                    sk.view_slot = true;
                } else {
                    // PROVISIONAL: retail greys the Add button only; the message is ours.
                    error = Some("Not enough victory points.");
                }
            }
            sk.error = error;
            sk.show_picked_slot();
        }
        // PROVISIONAL: the original's auto-assign rule is not recovered; `auto_build` picks random hulls that fit (skirmish.rs).
        Action::AutoAssign => auto_assign(sk, lib),
        Action::DropShip => {
            sk.name_open = false;
            let pick = sk.fleet_pick;
            if let Some(i) = sk.me().filter(|&i| pick < sk.slots[i].fleet.len()) {
                sk.slots[i].remove_ship(pick);
                sk.fleet_pick = pick.saturating_sub(1);
                sk.view_slot = !sk.slots[i].fleet.is_empty();
            }
        }
        _ => {}
    }
}

/// Seconds between two clicks on the same list row that make a double-click (Bevy has none). PROVISIONAL: the retail value is not
/// recovered.
pub const DOUBLE_CLICK: f64 = 0.4;

/// Remembers the last list-row click so the second of two quick clicks on one row can be told apart. `kind` separates the lists
/// (ships, crew roster, weapons); `row` is the row clicked; `now` is real time in seconds.
#[derive(Default, Debug)]
pub struct ClickClock {
    last: Option<(u8, usize, f64)>,
}
impl ClickClock {
    /// Records a click and says whether it completes a double-click (a third click starts over).
    pub fn double(&mut self, kind: u8, row: usize, now: f64) -> bool {
        let hit = self.last.is_some_and(|(k, r, t)| (k, r) == (kind, row) && now - t <= DOUBLE_CLICK);
        self.last = if hit { None } else { Some((kind, row, now)) };
        hit
    }
}

/// Runs the `Action` of a pressed button (whichever view drew it).
#[allow(deprecated)] // Interaction, see pointer.rs
fn buttons(
    q: Query<(&Interaction, &Action), Changed<Interaction>>,
    mut next: ResMut<NextState<Screen>>,
    mut sk: ResMut<Skirmish>,
    lib: Res<Library>,
    mut exit: MessageWriter<AppExit>,
    mut cfg: ResMut<crate::Config>,
    (mut binds, mut cui, mut settings, mut mods, mut bake, mut missions): (
        ResMut<Bindings>,
        ResMut<CtrlUi>,
        ResMut<Settings>,
        ResMut<ModList>,
        ResMut<BakeJob>,
        ResMut<MissionList>,
    ),
    time: Res<Time<Real>>,
    mut clicks: Local<ClickClock>,
    net: Option<Res<NetSeats>>,
    (mut games, mut net_menu, mut net_actions, mut notice): (ResMut<net_menu::Games>, ResMut<NetMenu>, MessageWriter<net_menu::NetAction>, ResMut<crate::commands::net::Notice>),
) {
    for (i, action) in &q {
        if !crate::pointer::down(i) {
            continue;
        }
        // A network lobby: what this machine may not change, it cannot press (`NetSeats::allows`).
        if net.as_ref().is_some_and(|n| !n.allows(&sk, action)) {
            continue;
        }
        let profile = matches!(action, Action::OpenProfile(..) | Action::PickProfile(_) | Action::DoProfile | Action::CloseProfile);
        if sk.arms_open && !profile {
            continue;
        }
        apply(&mut sk, &lib, action);
        // Double-click a hull in Available Ships: add it.
        if let Action::PickShip(row) = action
            && clicks.double(0, *row, time.elapsed_secs_f64())
        {
            apply(&mut sk, &lib, &Action::AddShip);
        }
        match action {
            Action::Goto(s) => next.set(*s),
            Action::Rebind(n) => (cui.capture, cui.swapped) = (Some(*n), None),
            Action::ToggleMod(n) => mods.toggle(*n),
            Action::SortMods(c) => mods.sort_by(*c),
            Action::PickMod(n) => {
                mods.picked = Some(*n);
                if clicks.double(1, *n, time.elapsed_secs_f64()) {
                    mods.toggle(*n);
                }
            }
            Action::ToggleModGroup(name) => mods.toggle_group(name),
            Action::MoveMod(n, later) => mods.move_mod(*n, *later),
            Action::BakeSkies => mods.bake_or_stop(&mut bake),
            Action::Setting(Setting::Look) => mods.cycle_look(),
            Action::Setting(Setting::RestoreGraphics) => {
                settings.step(Setting::RestoreGraphics);
                mods.set_look(None);
                settings.save();
            }
            Action::Setting(s) => {
                settings.step(*s);
                settings.save();
            }
            Action::RestoreKeys => {
                *binds = Bindings::default();
                binds.save();
                (cui.capture, cui.swapped) = (None, None);
            }
            Action::Quit => {
                exit.write(AppExit::Success);
            }
            Action::Campaign => {
                sk.map = None;
                cfg.map = Some("mission01".into());
                (cfg.ended, cfg.mission_ship) = (None, None);
                next.set(Screen::Battle);
            }
            Action::Tutorial(id) => {
                sk.map = None;
                cfg.map = Some((*id).into());
                (cfg.ended, cfg.mission_ship) = (None, None);
                next.set(Screen::Battle);
            }
            Action::PickMission(n) | Action::PlayMission(n) => {
                missions.picked = Some(*n);
                let play = matches!(action, Action::PlayMission(_)) || clicks.double(2, *n, time.elapsed_secs_f64());
                if let Some(id) = missions.id(*n).filter(|_| play) {
                    sk.map = None;
                    cfg.map = Some(id.into());
                    (cfg.ended, cfg.mission_ship) = (None, None);
                    next.set(Screen::Battle);
                }
            }
            Action::ToggleCampaign(name) => missions.toggle(name),
            Action::Launch => launch(&mut sk, &mut next),
            Action::PickGame(id) => {
                games.pick(*id);
                net_menu.field = None;
                // The picked game's details show, not why the last game ended.
                notice.0 = None;
                // Double-click a game: join it (`run_actions` ignores it while a join is on its way).
                if clicks.double(3, *id as usize, time.elapsed_secs_f64()) && net_menu.rows.iter().any(|r| r.id == *id && !r.greyed()) {
                    net_actions.write(net_menu::NetAction::Join(*id));
                }
            }
            Action::ShowAllGames => net_menu.show_all = !net_menu.show_all,
            Action::JoinGame => {
                if let Some(n) = net_menu.joinable() {
                    net_actions.write(net_menu::NetAction::Join(n));
                }
            }
            Action::RefreshGames => {
                notice.0 = None;
                games.refresh();
            }
            Action::Focus(f) => net_menu.field = *f,
            Action::ResetRelay => {
                net_menu.field = None;
                if settings.relay.is_some() {
                    settings.relay = None;
                    settings.save();
                }
            }
            Action::HostMode => net_menu.host_mode = net_menu.host_mode.next(),
            Action::JoinCode => {
                if let Some(code) = net_menu.code_to_join() {
                    net_actions.write(net_menu::NetAction::JoinCode(code));
                }
            }
            Action::CopyCode => {
                net_actions.write(net_menu::NetAction::CopyCode);
            }
            Action::HostGame => {
                net_actions.write(net_menu::NetAction::Host);
            }
            Action::LeaveNetwork => {
                net_actions.write(net_menu::NetAction::Leave);
            }
            Action::Ready => {
                net_actions.write(net_menu::NetAction::Ready);
            }
            Action::Choose(Cell::Player(i), Choice::Kick) => {
                net_actions.write(net_menu::NetAction::Kick(*i));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

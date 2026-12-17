//! Classic (retail) front-end screens: the retail Screens/*.tst element rectangles (800x600 reference, scaled to the window), texts
//! from the retail string table, list art from the hud.hdt FrontEnd_* sprites, buttons and the Prev / Next arrows drawn from
//! theme.json (`widgets.rs`), the backdrop BD_GUITextures FrontEndScreen0. State and actions live in `menu.rs`; this only draws and scrolls.
//! PROVISIONAL: which element shows the map picture (Lobby Information area), the description font, the fleet editor
//! no transitions.

use crate::scenario::Race;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use serde_json::Value;

use crate::bindings::Bindings;
use crate::combat::Library;
use crate::menu::{
    Action, BuildMenu, Cell, Choice, CtrlUi, FLEET_SIZE, GAME_ROWS, Kind, MAP_ROWS, MenuKey, MenuModel, MenuRoot, Page, RetailButton, SHIP_ROWS, SaveUi, Screen, ScrollKind,
    Skirmish, SliderTrack, VICTORY_LIMIT, menu_active, offered, strings, text_of,
};
use crate::sprites::{BODY_FONT, Fonts, HudData};

use super::widgets::{
    Ctx, GOLD, Point, Rest, arrow, canvas, cell, check_box, chevron, disabled, dropdown, fleet_bar, full_screen, heading, info_panel, list_row_cost, modal_blocker, pad, picked,
    piece, piece_flipped, pulldown_cell, radio, scrollbar, selected_tab, size_of, slider, stretched_window, tinted_pulldown_cell, victory_points, wrapped,
};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, build.in_set(BuildMenu).run_if(menu_active));
}

/// Rebuilds the current screen when the state, the selection or the window size changes.
fn build(
    mut commands: Commands,
    assets: Res<AssetServer>,
    hud: Option<Res<HudData>>,
    fonts: Option<Res<Fonts>>,
    model: MenuModel,
    window: Single<Ref<Window>, With<PrimaryWindow>>,
    roots: Query<Entity, With<MenuRoot>>,
    mut last: Local<Option<MenuKey>>,
    preview: Option<Res<super::ship_preview::ShipPreview>>,
) {
    let (Some(hud), Some(fonts)) = (hud, fonts) else { return };
    if fonts.0.is_empty() {
        return;
    }
    if last.is_some() && !roots.is_empty() && !model.changed() && !window.is_changed() {
        return;
    }
    let key = model.key(&window);
    if last.as_ref() == Some(&key) && !roots.is_empty() {
        return;
    }
    *last = Some(key);
    for e in &roots {
        commands.entity(e).despawn();
    }
    let MenuModel { sk, ig, binds, ctrl: cui, state, settings, .. } = &model;
    let strings = strings();
    let ingame = *state.get() == Screen::Battle;
    // Options / Control Options: no retail .tst is exported, so they are laid out below from the retail screenshots.
    let page = match (state.get(), ig.page()) {
        (Screen::Options, _) | (Screen::Battle, Some(Page::Options)) => Some(false),
        (Screen::Controls, _) | (Screen::Battle, Some(Page::Controls)) => Some(true),
        _ => None,
    };
    let settings_page = match (state.get(), ig.page()) {
        (Screen::Audio, _) | (Screen::Battle, Some(Page::Audio)) => Some(false),
        (Screen::Display, _) | (Screen::Battle, Some(Page::Display)) => Some(true),
        _ => None,
    };
    let graphics_page = matches!((state.get(), ig.page()), (Screen::Graphics, _) | (Screen::Battle, Some(Page::Graphics)));
    let comfort_page = matches!((state.get(), ig.page()), (Screen::Comfort, _) | (Screen::Battle, Some(Page::Comfort)));
    let mods_page = *state.get() == Screen::Mods;
    let missions_page = *state.get() == Screen::Missions;
    let file = match state.get() {
        _ if page.is_some() || settings_page.is_some() || graphics_page || comfort_page || mods_page || missions_page => "",
        Screen::Battle if ig.page() == Some(Page::Menu) => "ingamemenu_default",
        Screen::Battle if ig.page() == Some(Page::Summary) => "multiplayer_stats_screen",
        // The journal is drawn by the HUD layout (`screens.messages`).
        Screen::Battle if ig.page() == Some(Page::Journal) => return,
        Screen::Battle if ig.page().is_some() => "ingamemenu_load_campaign",
        Screen::Load => "load_campaign_screen",
        Screen::Tutorial => "tutorial_screen",
        Screen::Options | Screen::Mods | Screen::Missions | Screen::Controls | Screen::Audio | Screen::Display | Screen::Graphics | Screen::Comfort => unreachable!(),
        Screen::Main => "mainmenu",
        Screen::SinglePlayer => "singleplayer_menu",
        Screen::CreateSkirmish => "create_skirmish_game_screen",
        Screen::GameList => "multiplayer_lan_screen",
        Screen::CreateNetwork => "create_network_game_screen",
        // A network lobby: the host's or the joined machine's layout (a taller player list, no chat here: #750 decision 7).
        Screen::Lobby => match model.net_lobby.as_ref().map(|n| n.peer().is_host()) {
            Some(true) => "host_game_lobby",
            Some(false) => "join_game_lobby",
            None => "skirmish_game_lobby",
        },
        Screen::Fleet => "ship_selection_screen",
        Screen::Battle => return,
    };
    let els: Vec<Value> = crate::data::try_load(&format!("menu/{file}.json")).unwrap_or_default();
    let (canvas, scale) = canvas(&window);
    let ctx = Ctx { assets: &assets, hud: &hud, fonts: &fonts, scale, theme: crate::theme::Theme::current(), pad: pad(&window, scale) };
    commands
        .spawn((
            MenuRoot,
            full_screen(),
            BackgroundColor(if ingame && ig.page() != Some(Page::Summary) { Color::srgba(0.0, 0.0, 0.0, 0.5) } else { Color::BLACK }),
            GlobalZIndex(100),
        ))
        .with_children(|root| {
            root.spawn(canvas).with_children(|c| {
                if let Some(controls) = page {
                    options_page(&ctx, c, controls, ingame, strings, binds, cui);
                }
                if mods_page {
                    mods_page_view(&ctx, c, &model.mods);
                }
                if missions_page {
                    missions_page_view(&ctx, c, &model.missions);
                }
                if let Some(display) = settings_page {
                    sound_display_page(&ctx, c, display, ingame, strings, settings, model.net.field == Some(crate::menu::Field::Relay));
                }
                if graphics_page {
                    graphics_options_page(&ctx, c, ingame, strings, settings, &model.mods);
                }
                if comfort_page {
                    comfort_options_page(&ctx, c, ingame, strings, settings, &model.mods);
                }
                for e in &els {
                    element(&ctx, c, &model, e, strings, preview.as_deref());
                }
                if *state.get() == Screen::Main {
                    // Not retail: a small corner button with how many mods are on; the retail main menu has no Mods entry.
                    let on = model.mods.mods.iter().filter(|m| m.enabled).count();
                    let label = if on == 0 { "Mods".to_string() } else { format!("Mods ({on} on)") };
                    ctx.text_button(c, [640.0, 553.0, 780.0, 581.0], &label, "BlackChancery16", Action::Goto(Screen::Mods));
                    // Not retail: Continue loads the player's newest campaign save (the retail menu goes through Load Campaign).
                    if let Some((s, _)) = model.saves.newest().and_then(|n| model.saves.list.get(n)) {
                        let label = format!("Continue: {} · {} VP", crate::menu::mission_label(&s.mission), s.points);
                        ctx.text_button(c, [330.0, 553.0, 620.0, 581.0], &label, "BlackChancery16", Action::Continue);
                    }
                    // Not retail: the engine's version in the bottom-left corner and, when a newer release exists (#894), a button
                    // for it right after: one row with Continue and Mods, centred on its middle. A click opens the release page.
                    // Checked on a screenshot (`PROCYON_UPDATE_FAKE=v9.9.9 tools/shot.sh local/update.png --shot-frame 120 --menu main`).
                    let (top, bottom) = (553.0, 581.0);
                    let version = format!("OpenProcyon {}", env!("CARGO_PKG_VERSION"));
                    ctx.text(c, "Univers10", &version, 19.0, 212.0, (top + bottom) / 2.0, false, Color::srgb(0.6, 0.64, 0.7));
                    if let Some(newer) = model.update.as_deref().and_then(crate::update::Notice::newer).filter(|_| model.settings.update_check) {
                        let left = 19.0 + ctx.text_width("Univers10", &version) + 10.0;
                        let label = ctx.fit("BlackChancery16", &format!("{} available", newer.version), 136.0);
                        ctx.text_button(c, [left, top, left + 150.0, bottom], &label, "BlackChancery16", Action::OpenUpdate);
                    }
                }
                if *state.get() == Screen::SinglePlayer {
                    // Not retail: a small corner button, like Mods on the main menu; the retail Single Player menu has no Custom Missions entry.
                    ctx.text_button(c, [620.0, 553.0, 780.0, 581.0], "Custom Missions", "BlackChancery16", Action::Goto(Screen::Missions));
                }
                if *state.get() == Screen::Lobby
                    && let Some(code) = model.lobby.as_deref().and_then(|v| v.code.as_deref())
                {
                    game_code(&ctx, c, code);
                }
                if *state.get() == Screen::Lobby && sk.map_info {
                    map_info_dialog(&ctx, c, sk, strings);
                }
                if *state.get() == Screen::Fleet && !sk.arms_open {
                    profile_dialog(&ctx, c, sk, &model.lib, strings);
                }
            });
        });
}

/// One element of a retail screen file (`menu/<screen>.json`): its art and, for buttons, the `Action` it runs.
#[allow(deprecated)] // Interaction, see pointer.rs
fn element(ctx: &Ctx, c: &mut ChildSpawnerCommands, m: &MenuModel, e: &Value, strings: &Value, preview: Option<&super::ship_preview::ShipPreview>) {
    let MenuModel { sk, ig, saves: ui, lib, state, settings, stats, outcome, end_message, mission_screen, .. } = m;
    let impl_ = e["impl"].as_str().unwrap_or("");
    let r: Vec<f32> = e["rect"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default();
    if r.len() != 4 || e["enabled"] == Value::Bool(false) {
        return;
    }
    let rect = [r[0], r[1], r[2], r[3]];
    let font = e["font"].as_str().unwrap_or("BlackChancery22");
    let label = e["text"].as_str().map(|t| text_of(strings, t)).unwrap_or_default();
    let label = if impl_ == "Load or Save Campaign Button" && ig.page() == Some(Page::Save) { text_of(strings, "IDGS_TPFRONTENDTEXT_SCREENS_SAVE") } else { label };
    // Element colour (`Color Colour(r,g,b,a)`): titles are a black shadow label plus the coloured one.
    let tint = e["color"].as_array().filter(|c| c.len() == 4).map_or(Color::WHITE, |c| {
        let k = |i: usize| c[i].as_f64().unwrap_or(1.0) as f32;
        Color::srgba(k(0), k(1), k(2), k(3))
    });
    // The buttons of the retail table (`menu::retail_button`) are only drawn here; the rest of the elements are art and lists.
    let cx = crate::menu::ButtonContext {
        page: ig.page(),
        skirmish: sk,
        outcome: **outcome,
        net: Some(&m.net),
        net_lobby: m.net_lobby.is_some(),
        seats: m.seats.as_deref(),
        next_mission: crate::scenario::next_mission(m.run.as_deref(), **outcome).is_some(),
    };
    let action = match crate::menu::retail_button(*state.get(), impl_, &cx) {
        Some(RetailButton::Run(a)) if impl_.contains("Arrow") => {
            arrow(ctx, c, rect, !impl_.contains("Prev"), a);
            None
        }
        Some(RetailButton::Run(a)) => Some(a),
        Some(RetailButton::Disabled) => {
            disabled(ctx, c, rect, &label, font);
            None
        }
        Some(RetailButton::CurrentTab) => {
            selected_tab(ctx, c, rect, &label, font);
            None
        }
        None => match (state.get(), impl_) {
            (Screen::Battle, "Front End Dialog Screen Backdrop") => {
                // The retail frame does not fill this ReferenceArea (its buttons reach past the area's right edge).
                let [x, y, w, h] = dialog_frame(rect);
                ctx.image(c, "menu/frontenddialogscreen.png", None, x, y, w, h, Color::WHITE);
                None
            }
            (Screen::Battle, "In Game Backdrop") => {
                // The window frame occupies the top-left of the 768x512 sheet.
                ingame_window(ctx, c, rect);
                None
            }
            (Screen::Battle, "Game Lobby Backdrop") => {
                ctx.backdrop(c, "menu/gamelobby.png");
                None
            }
            (Screen::Battle, "Game Stats - Player Kills by Object Type") => {
                summary(ctx, c, stats, **outcome, end_message.0.as_deref(), mission_screen.points, strings);
                None
            }
            (Screen::Load | Screen::Battle, "Saved Campaign Scrollable List") => {
                save_list(ctx, c, rect, ui, strings);
                if *state.get() == Screen::Load {
                    save_details(ctx, c, ui);
                }
                None
            }
            (Screen::Battle, "Campaign Text Entry") if ig.page() == Some(Page::Save) => {
                cell(ctx, c, [r[0], r[1], r[2] - r[0], r[3] - r[1]], &format!("{}_", ui.name), false, None::<Action>);
                None
            }
            (Screen::Battle, "Right Justify Label") if ig.page() == Some(Page::Save) && r[0] as i32 == 272 => {
                ctx.text(c, BODY_FONT, &text_of(strings, "IDGS_TPFRONTENDTEXT_SCREENS_FILENAME"), r[0], r[2] - r[0], (r[1] + r[3]) / 2.0, true, Color::WHITE);
                None
            }
            (_, "Front End Screen Backdrop") => {
                frontend_backdrop(ctx, c, if matches!(state.get(), Screen::CreateSkirmish | Screen::CreateNetwork) { 2 } else { 0 });
                None
            }
            (_, "Center Justify Label") => {
                ctx.text(c, font, &label, r[0], r[2] - r[0], (r[1] + r[3]) / 2.0, true, tint);
                None
            }
            (Screen::GameList, "Static Label") => {
                ctx.text(c, font, &label, r[0], r[2] - r[0], (r[1] + r[3]) / 2.0, false, tint);
                None
            }
            (Screen::GameList, "Lists Available Games To Join") => {
                game_list(ctx, c, rect, &m.net, strings);
                None
            }
            (Screen::GameList, "Lobby Chat Backdrop") => {
                stretched_window(ctx, c, rect);
                None
            }
            // Not retail: the online chat's and friends list's places hold why the last game ended, the address box and the name box.
            (Screen::GameList, "Online Chat Scrollable List") => {
                // Why the last game ended, else the picked game's status in full, else how the list works.
                let picked = m.net.rows.iter().find(|r| r.selected);
                let lines: Vec<String> = match (&m.net.joining, &m.notice.0, &m.net.no_network, picked) {
                    (Some(what), ..) => vec![format!("Joining {what} ...")],
                    (None, Some(why), ..) => why.lines().map(|l| crate::commands::net::player_words(l.trim())).collect(),
                    (None, None, Some(why), _) => vec![why.clone()],
                    (None, None, None, Some(row)) => std::iter::once(format!("{}: {}", row.name, row.status.short()))
                        .chain(row.code.as_ref().map(|code| format!("An internet game, game code {code}.")))
                        .chain(row.status.details())
                        .collect(),
                    (None, None, None, None) if m.net.relay => vec![
                        "Games on your local network and on the internet are listed above. A private game is joined by its game code (left).".into(),
                        "On a virtual LAN, type the host's address below.".into(),
                    ],
                    (None, None, None, None) => vec!["Games on your local network are listed above. On a virtual LAN, type the host's address below.".into()],
                };
                // Each line wrapped to the area (#750 M), five in all; the first line of the text in white.
                let w = r[2] - r[0] - 16.0;
                let shown = lines.iter().enumerate().flat_map(|(i, l)| ctx.lines(BODY_FONT, l, w).into_iter().map(move |l| (i, l)));
                for (row, (i, l)) in shown.take(5).enumerate() {
                    let tint = if i == 0 { Color::WHITE } else { Color::srgb(0.85, 0.85, 0.85) };
                    ctx.text(c, BODY_FONT, &l, r[0] + 8.0, w, r[1] + 24.0 + 18.0 * row as f32, false, tint);
                }
                None
            }
            (Screen::GameList, "Online Chat Text Entry") => {
                text_box(ctx, c, rect, "Address:", &m.net.address, m.net.field == Some(crate::menu::Field::Address), crate::menu::Field::Address);
                None
            }
            (Screen::GameList, "Online Friends Scrollable List") => {
                let field = [r[0], r[1] + 26.0, r[2], r[1] + 56.0];
                ctx.text(c, BODY_FONT, &text_of(strings, "IDGS_TPFRONTENDTEXT_SCREENS_TYPE_IN_YOUR_NAME"), r[0], r[2] - r[0], r[1] + 12.0, false, GOLD);
                text_box(ctx, c, field, "", &settings.player_name, m.net.field == Some(crate::menu::Field::Name), crate::menu::Field::Name);
                // Not retail: join an internet game by its code, under the name (#833 phase B). Its caption on a line of its own, as
                // the name's, so the box holds a whole code and the caret.
                if m.net.relay {
                    let typing = m.net.field == Some(crate::menu::Field::Code);
                    ctx.text(c, BODY_FONT, "Game code:", r[0], r[2] - r[0], r[1] + 68.0, false, GOLD);
                    text_box(ctx, c, [r[0], r[1] + 76.0, r[2] - 62.0, r[1] + 106.0], "", &m.net.code, typing, crate::menu::Field::Code);
                    let join = [r[2] - 58.0, r[1] + 80.0, r[2], r[1] + 102.0];
                    if m.net.code_to_join().is_some() {
                        ctx.text_button(c, join, "Join", "Univers12", Action::JoinCode);
                    } else {
                        ctx.text(c, "Univers12", "Join", join[0], join[2] - join[0], (join[1] + join[3]) / 2.0, true, Color::srgb(0.5, 0.5, 0.5));
                    }
                }
                None
            }
            (Screen::CreateNetwork, "Multiplayer Game Name Text Entry") => {
                text_box(ctx, c, rect, "", &m.net.game_name, m.net.field == Some(crate::menu::Field::GameName), crate::menu::Field::GameName);
                if let Some(why) = &m.notice.0 {
                    // Wrapped (#750 M): a refusal or a port in use can be long. Three lines at most.
                    for (k, line) in why.lines().flat_map(|l| ctx.lines(BODY_FONT, l.trim(), 260.0)).take(3).enumerate() {
                        ctx.text(c, BODY_FONT, &line, r[0] - 40.0, 260.0, r[3] + 62.0 + 16.0 * k as f32, false, Color::srgb(1.0, 0.6, 0.5));
                    }
                }
                None
            }
            // The original's Friends Only toggle belongs to its online service. Not retail: in its place, where the game is found, a toggle
            // through Internet / Private internet / Local network when a relay is set (#833 phase B).
            (Screen::CreateNetwork, "Toggle Friends Only Button") => {
                let mode = m.net.mode();
                // A caption as Game Name's above its box, so the button reads as a choice.
                ctx.text(c, "Univers12", "Players find it", r[0] - 30.0, r[2] - r[0] + 60.0, r[1] - 11.0, true, Color::WHITE);
                if m.net.relay {
                    ctx.text_button(c, [r[0] - 30.0, r[1], r[2] + 30.0, r[3]], mode.label(), "Univers12", Action::HostMode);
                } else {
                    ctx.text(c, "Univers12", mode.label(), r[0] - 30.0, r[2] - r[0] + 60.0, (r[1] + r[3]) / 2.0, true, Color::srgb(0.75, 0.75, 0.75));
                }
                None
            }
            (Screen::SinglePlayer, "Toggle Difficulty Button") => {
                let level = ["IDGS_TPFRONTENDTEXT03_EASY", "IDGS_TPFRONTENDTEXT03_NORMAL", "IDGS_TPFRONTENDTEXT03_HARD"][settings.difficulty.min(2) as usize];
                ctx.text_button(c, rect, &text_of(strings, level), font, Action::Setting(crate::menu::Setting::Difficulty));
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "List World Files") => {
                map_list(ctx, c, sk, strings);
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Map Information Button") => {
                // Measured: framed panel at the element's area; gold 'Map Description:' then Univers10 lines 16 apart.
                stretched_window(ctx, c, [r[0], r[1] - 3.0, r[2], r[3] + 2.0]);
                ctx.text(c, "Univers10", &format!("{}:", text_of(strings, "IDGS_TPFRONTENDTEXT02_MAP_DESCRIPTION")), r[0] + 14.0, 200.0, r[1] + 16.0, false, GOLD);
                wrapped(ctx, c, "Univers10", sk.map_doc.description_or_empty(), [r[0] + 14.0, r[1] + 32.0, r[2] - 18.0, r[3] - 8.0]);
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Radio Historical Map Button") => {
                radio(ctx, c, rect, &text_of(strings, "IDGS_TPFRONTENDTEXT01_VIEW_PRESET_MAPS"), sk.historical, Action::Historical(true));
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Radio Open Map Button") => {
                radio(ctx, c, rect, &text_of(strings, "IDGS_TPFRONTENDTEXT01_VIEW_OPEN_MAPS"), !sk.historical, Action::Historical(false));
                None
            }
            // Fleet size (and the victory limit) only apply to open maps; historical maps bring their own fleets.
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Fleet Size Label" | "Fleet Size Scrollbar Button" | "Victory Limit Label" | "Victory Points Scrollbar Button")
                if sk.historical =>
            {
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Fleet Size Label") => {
                ctx.text(
                    c,
                    BODY_FONT,
                    &format!("{} : {}", text_of(strings, "IDGS_TPFRONTENDTEXT01_FLEET_SIZE_LIMIT"), sk.fleet_size),
                    r[0],
                    r[2] - r[0],
                    (r[1] + r[3]) / 2.0,
                    true,
                    Color::WHITE,
                );
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Fleet Size Scrollbar Button") => {
                slider(ctx, c, rect, FLEET_SIZE.fraction(sk.fleet_size as u32), Action::FleetSize(-1), Action::FleetSize(1), SliderTrack::Fleet);
                None
            }
            (Screen::Lobby, "Game Lobby Backdrop") => {
                ctx.backdrop(c, "menu/gamelobby.png");
                None
            }
            (Screen::Lobby, "Lobby Information Button") => {
                // Measured: a gold Univers10 'Map' label and the map name in Univers12 under the title.
                ctx.text(c, "Univers10", &text_of(strings, "IDGS_TPFRONTENDTEXT01_SERVER_MAPNAME"), r[0], r[2] - r[0], 84.0, true, GOLD);
                ctx.text(c, BODY_FONT, sk.map_doc.name_or_empty(), r[0], r[2] - r[0], 101.0, true, Color::WHITE);
                if let Some(view) = m.lobby.as_deref() {
                    lobby_information(ctx, c, r[0], r[2] - r[0], sk, view, strings);
                }
                None
            }
            (Screen::Lobby, "Lobby Chat Backdrop") if m.lobby.is_some() => {
                stretched_window(ctx, c, [222.0, 381.0, 782.0, 558.0]);
                None
            }
            (Screen::Lobby, "Lobby Chat Scrollable List") if m.lobby.is_some() => {
                lobby_notices(ctx, c, sk, m.lobby.as_deref(), m.seats.as_deref());
                None
            }
            (Screen::Lobby, "Lobby Player List Button") => {
                players_list(ctx, c, rect, sk, m.seats.as_deref(), strings);
                None
            }
            (Screen::Fleet, "Assemble Fleet Backdrop") => {
                super::widgets::ship_screen_backdrop(ctx, c);
                None
            }
            (Screen::Fleet, "Ship Types Available") => {
                ship_list(ctx, c, rect, sk, lib, strings);
                None
            }
            (Screen::Fleet, "Fleet Select Button") => {
                fleet_list(ctx, c, sk, lib);
                None
            }
            (Screen::Fleet, "Ship Information") => {
                ship_info(ctx, c, rect, sk, lib, strings);
                None
            }
            (Screen::Fleet, "Ship Victory Points") => {
                let left = sk.points_left(lib);
                victory_points(ctx, c, rect, &format!("{} : ", text_of(strings, "IDGS_TPFRONTENDTEXT01_CURRENT_VICTORY_POINTS")), left);
                // Not retail: how much of the victory limit the fleet spends, as a bar under the points (red when over).
                let limit = sk.victory_limit.max(1) as f32;
                let spent = (limit - left as f32) / limit;
                c.spawn((ctx.node(500.0, 110.0, 260.0, 5.0), BackgroundColor(Color::srgba(0.0, 0.05, 0.2, 0.8))));
                let tint = if spent > 1.0 { Color::srgb(0.9, 0.25, 0.2) } else { GOLD };
                c.spawn((ctx.node(500.0, 110.0, 260.0 * spent.clamp(0.0, 1.0), 5.0), BackgroundColor(tint)));
                None
            }
            (Screen::Fleet, "Ship ViewPort Button") => {
                // The globe grid with the 3D preview (classic/ship_preview.rs) on top.
                // The 512x288 texture holds the grid in its top-left 393x285, the viewport's size: drawn 1:1.
                ctx.image(c, "menu/fe_shipscreen_bg.png", Some(Rect::new(0.0, 0.0, r[2] - r[0], r[3] - r[1])), r[0], r[1], r[2] - r[0], r[3] - r[1], Color::WHITE);
                if let Some(p) = &preview {
                    c.spawn((ImageNode::new(p.image.clone()), ctx.node(r[0], r[1], r[2] - r[0], r[3] - r[1]), Interaction::None, super::ship_preview::PreviewDrag));
                }
                ship_name_field(ctx, c, sk, lib);
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Victory Limit Label") => {
                ctx.text(
                    c,
                    BODY_FONT,
                    &format!("{} : {}", text_of(strings, "IDGS_TPFRONTENDTEXT_VICTORY_POINTS"), sk.victory_limit),
                    r[0],
                    r[2] - r[0],
                    (r[1] + r[3]) / 2.0,
                    true,
                    Color::WHITE,
                );
                None
            }
            (Screen::CreateSkirmish | Screen::CreateNetwork, "Victory Points Scrollbar Button") => {
                slider(ctx, c, rect, VICTORY_LIMIT.fraction(sk.victory_limit), Action::VictoryLimit(-1), Action::VictoryLimit(1), SliderTrack::Victory);
                None
            }
            // Other retail buttons (multiplayer, options, profiles, campaign...) are shown but not implemented.
            (_, n) if !label.is_empty() && (n.starts_with("Open") || n.contains("Button")) && !n.contains("Arrow") => {
                disabled(ctx, c, rect, &label, font);
                None
            }
            _ => None,
        },
    };
    if let Some(a) = action {
        ctx.text_button(c, rect, &label, font, a);
    }
}

/// The Game Summary table, measured on two retail summaries (800x600 window): the VICTORY!/DEFEAT! label (UniversLightBold14)
/// centred at y 132, a framed panel from (35,160) to x 767 with a 30 px heading band (Univers10 column titles), and per player a
/// row 60 apart from y 210: the small flag at x 37, the name (Univers12) from x 77 and four 128x24 boxes at x 197 + 140 * column
/// (hud.hdt: name width 110, column width 130, gap 10, row height 30). A column's best value gets the green bar (`GameStats::best`).
/// The skirmish summary is this one page (retail: Next goes to the main menu; no kill-by-type table seen in skirmish).
/// On a campaign map (`points`: earned, and the retail campaign's total) "Victory Points Earned" and "Total Victory Points" replace
/// the winners header (#939). PROVISIONAL: the panel art (a stretched window stands in), flag choice, and where the points lines sit
/// (in the header's place, one line each; not measured).
fn summary(
    ctx: &Ctx,
    c: &mut ChildSpawnerCommands,
    stats: &crate::stats::GameStats,
    outcome: crate::scenario::Outcome,
    message: Option<&str>,
    points: Option<(u32, Option<u32>)>,
    strings: &Value,
) {
    let s = |id: &str| text_of(strings, id);
    let won = outcome == crate::scenario::Outcome::Victory;
    let status = if won { "IDGS_TPFRONTENDTEXT02_STATS_SCREEN_GAMEWON" } else { "IDGS_TPFRONTENDTEXT02_STATS_SCREEN_GAMELOST" };
    if let Some((earned, total)) = points {
        let line = |id: &str, n: u32| format!("{}: {n}", s(id));
        let (y, size) = if total.is_some() { (120.0, 24.0) } else { (132.0, 0.0) };
        ctx.text(c, "UniversLightBold14", &line("IDGS_TPFRONTENDTEXT02_STATS_SCREEN_SINGLEPLAYER_POINTSEARNED", earned), 35.0, 732.0, y, true, Color::WHITE);
        if let Some(total) = total {
            ctx.text(c, "UniversLightBold14", &line("IDGS_TPFRONTENDTEXT02_STATS_SCREEN_SINGLEPLAYER_TOTALPOINTS", total), 35.0, 732.0, y + size, true, Color::WHITE);
        }
    } else if outcome != crate::scenario::Outcome::Playing {
        ctx.text(c, "UniversLightBold14", &s(status), 230.0, 340.0, 132.0, true, Color::WHITE);
        // The map's own end message under the label. PROVISIONAL: retail position (and whether it shows here at all) not measured.
        if let Some(text) = message.map(|m| crate::menu::end_text(strings, m)).filter(|t| !t.is_empty()) {
            ctx.text(c, "Univers10", &text, 35.0, 732.0, 150.0, true, Color::WHITE);
        }
    }
    let rows = stats.players.len().max(1) as f32;
    // Not retail: 14 px more at the bottom for the last row's details line.
    let extra = if stats.players.values().any(|l| !l.details().is_empty()) { 14.0 } else { 0.0 };
    stretched_window(ctx, c, [35.0, 160.0, 767.0, 190.0 + rows * 60.0 - 20.0 + extra]);
    c.spawn((ctx.node(39.0, 162.0, 724.0, 28.0), BackgroundColor(heading())));
    let columns = ["SHIPSSUNK", "SHIPSLEFT", "DAMAGEINFLICTED", "DAMAGETAKEN"].map(|k| s(&format!("IDGS_TPFRONTENDTEXT02_STATS_SCREEN_{k}")));
    for (i, title) in columns.iter().enumerate() {
        ctx.text(c, "Univers10", title, 195.0 + i as f32 * 140.0, 130.0, 175.0, true, Color::WHITE);
    }
    // Retail lists the winner first (one victory and three defeats, two players each): rows by ships left, most first.
    // PROVISIONAL with more players or ties.
    let mut rows: Vec<_> = stats.players.iter().zip(stats.best()).collect();
    rows.sort_by_key(|((_, line), _)| std::cmp::Reverse(line.end));
    for (row, ((name, line), best)) in rows.into_iter().enumerate() {
        let cy = 210.0 + row as f32 * 60.0;
        let race = Race::from_class(&line.race).unwrap_or(Race::Navy);
        piece(ctx, c, &format!("FrontEnd_Flag_Small_Icon_{:02}", race.flag_base() + row % 10), [37.0, cy - 12.5, 65.0, cy + 12.5]);
        ctx.text(c, BODY_FONT, line.shown(name), 77.0, 110.0, cy, false, Color::WHITE);
        for (i, (cell, green)) in line.cells().iter().zip(best).enumerate() {
            let x = 197.0 + i as f32 * 140.0;
            // The gold-rimmed pill of the retail text buttons, with the retail bar colour (hud.hdt 0.207, 0.566, 0.265) inside.
            ctx.button_art(c, [x, cy - 12.0, 128.0, 24.0]);
            if green {
                let fill = Node { border_radius: BorderRadius::all(Val::Px(7.0 * ctx.scale)), ..ctx.node(x + 4.0, cy - 8.0, 120.0, 16.0) };
                c.spawn((fill, BackgroundColor(Color::srgb(0.207, 0.566, 0.265))));
            }
            ctx.text(c, "Univers10", cell, x, 128.0, cy, true, Color::WHITE);
        }
        // Not retail: what the player destroyed by kind, ships captured by boarding and lifeboats picked up, on one line under the row.
        let details = ctx.fit("Univers10", &line.details(), 686.0);
        ctx.text(c, "Univers10", &details, 77.0, 686.0, cy + 21.0, false, Color::srgb(0.75, 0.78, 0.85));
    }
}

/// Rows of a save list (19 px each, mouse wheel scrolls).
/// Not retail: the rows read in columns (save name, mission, victory points, how long ago it was saved) under a title line, and a
/// scrollbar appears when the list is longer than the box. Retail rows show only the save name.
#[allow(deprecated)] // Interaction, see pointer.rs
fn save_list(ctx: &Ctx, c: &mut ChildSpawnerCommands, [l, t, r, b]: [f32; 4], ui: &SaveUi, strings: &Value) {
    let rows = ((b - t) / 19.0) as usize;
    let bar = ui.list.len() > rows;
    let right = if bar { r - 18.0 } else { r };
    // Columns, right to left: Saved (90), VP (44), Mission (86); the name takes the rest.
    let cols = [(right - 94.0, 90.0), (right - 140.0, 44.0), (right - 228.0, 86.0)];
    let dim = Color::srgb(0.75, 0.75, 0.75);
    let now = std::time::SystemTime::now();
    for (i, (s, _)) in ui.list.iter().enumerate().skip(ui.scroll).take(rows) {
        let y = t + (i - ui.scroll) as f32 * 19.0;
        let name = ctx.fit(BODY_FONT, &s.name, cols[2].0 - l - 14.0);
        cell(ctx, c, [l, y, right - l, 18.0], &name, ui.selected == Some(i), Some(Action::PickSave(i)));
        let tint = if ui.selected == Some(i) { Color::srgb(1.0, 0.9, 0.4) } else { dim };
        let mission = ctx.fit(BODY_FONT, &crate::menu::mission_label(&s.mission), cols[2].1);
        for (text, (x, w)) in [(mission, cols[2]), (s.points.to_string(), cols[1]), (crate::menu::save_age(s.saved, now), cols[0])] {
            ctx.text(c, BODY_FONT, &text, x, w, y + 9.0, false, tint);
        }
    }
    if bar {
        scrollbar(ctx, c, [r - 14.0, t, r, b], ScrollKind::Saves, ui.list.len(), rows, ui.scroll);
    }
    if let Some(m) = ui.status {
        ctx.text(c, BODY_FONT, strings[m].as_str().unwrap_or(m), l, r - l, t - 10.0, false, Color::srgb(1.0, 0.9, 0.4));
    } else if !ui.list.is_empty() {
        for (text, x, w) in [("Save", l + 8.0, 120.0), ("Mission", cols[2].0, cols[2].1), ("VP", cols[1].0, cols[1].1)] {
            ctx.text(c, BODY_FONT, text, x, w, t - 10.0, false, dim);
        }
        // Not retail: clicking the Saved heading flips the list between newest and oldest first.
        let saved = if ui.oldest_first { "Saved (old)" } else { "Saved (new)" };
        c.spawn((ctx.node(cols[0].0, t - 19.0, cols[0].1, 18.0), Interaction::None, Action::SortSaves))
            .with_children(|c| ctx.text(c, BODY_FONT, saved, 0.0, cols[0].1, 9.0, false, Color::WHITE));
    }
}

/// Not retail: what the picked save holds, in the empty space under the Load / Remove buttons of the Load Campaign screen. Loading
/// plays at the current difficulty, so it is not shown.
fn save_details(ctx: &Ctx, c: &mut ChildSpawnerCommands, ui: &SaveUi) {
    let Some((s, shipped)) = ui.selected.and_then(|n| ui.list.get(n)) else { return };
    let mission = match crate::menu::mission_label(&s.mission) {
        m if crate::campaign::is_campaign(&s.mission) => format!("{m} of 13"),
        m => m,
    };
    let age = crate::menu::save_age(s.saved, std::time::SystemTime::now());
    let when = if *shipped {
        "Mission start".to_owned()
    } else if age.is_empty() {
        String::new()
    } else {
        format!("Saved {age}")
    };
    let name = ctx.fit(BODY_FONT, &s.name, 178.0);
    for (i, line) in [name, mission, format!("{} VP", s.points), when].iter().enumerate() {
        let tint = if i == 0 { Color::srgb(1.0, 0.9, 0.4) } else { Color::WHITE };
        ctx.text(c, BODY_FONT, line, 50.0, 178.0, 360.0 + i as f32 * 20.0, true, tint);
    }
}

/// Options and Control Options (front end: green-banner screen; in game: gold dialog). Rectangles are 800x600 canvas
/// coordinates measured from the retail screenshots (PROVISIONAL: no .tst exported).
#[allow(deprecated)] // Interaction, see pointer.rs
fn options_page(ctx: &Ctx, c: &mut ChildSpawnerCommands, controls: bool, ingame: bool, strings: &Value, binds: &Bindings, cui: &CtrlUi) {
    let s = |id: &str| text_of(strings, id);
    let gold = SETTINGS_GOLD;
    let back = if controls { (Page::Options, Screen::Options) } else { (Page::Menu, Screen::Main) };
    settings_frame(ctx, c, ingame, back);
    if !controls {
        ctx.text(c, "BlackChancery22", &s("IDGS_TPFRONTENDTEXT_SCREENS_OPTIONS"), 250.0, 300.0, if ingame { 190.0 } else { 195.0 }, true, gold);
        let to = |p: Page, s: Screen| Action::Goto(s).with_page(ingame.then_some(p));
        // Five rows. In game the back arrow starts near y 397, so the step is shorter than the front end's.
        let items: [(String, Option<Action>); 5] = [
            (s("IDGS_TPFRONTENDTEXT_SCREENS_AUDIO_OPTIONS"), Some(to(Page::Audio, Screen::Audio))),
            (s("IDGS_TPFRONTENDTEXT_SCREENS_CONTROL_OPTIONS"), Some(to(Page::Controls, Screen::Controls))),
            (s("IDGS_TPFRONTENDTEXT_SCREENS_DISPLAY_OPTIONS"), Some(to(Page::Display, Screen::Display))),
            ("Graphics".into(), Some(to(Page::Graphics, Screen::Graphics))),
            ("Comfort".into(), Some(to(Page::Comfort, Screen::Comfort))),
        ];
        let (top, step) = if ingame { (204.0, 36.0) } else { (214.0, 42.0) };
        for (i, (label, a)) in items.into_iter().enumerate() {
            let y = top + step * i as f32;
            let rect = [290.0, y, 508.0, y + 31.0];
            match a {
                Some(a) => ctx.text_button(c, rect, &label, "BlackChancery22", a),
                None => disabled(ctx, c, rect, &label, "BlackChancery22"),
            }
        }
        return;
    }
    // Control Options: header + scrolling list of (control, key).
    let (l, t, r, b, rows, title) = if ingame {
        (207.0, 211.0, 579.0, 365.0, 8, [(400.0, 182.0, "IDGS_TPFRONTENDTEXT_SCREENS_CONTROL_OPTIONS")].as_slice())
    } else {
        (
            229.0,
            163.0,
            667.0,
            457.0,
            17,
            [(160.0, 188.0, "IDGS_TPFRONTENDTEXT03_CONTROL_OPTIONS_1_OF_2"), (160.0, 216.0, "IDGS_TPFRONTENDTEXT03_CONTROL_OPTIONS_2_OF_2")].as_slice(),
        )
    };
    for (x, y, id) in title {
        ctx.text(c, "BlackChancery22", &s(id), x - 100.0, 200.0, *y, true, gold);
    }
    c.spawn((ctx.node(l, t, r - l, 26.0), BackgroundColor(Color::srgba(0.1, 0.4, 0.6, 0.8))));
    ctx.text(c, "UniversBold14", &s("IDGS_TPFRONTENDTEXT_SCREENS_CONTROL"), l + 12.0, 150.0, t + 13.0, false, Color::WHITE);
    ctx.text(c, "UniversBold14", &s("IDGS_TPFRONTENDTEXT01_SELECT_KEY"), l + (r - l) * 0.6, 100.0, t + 13.0, false, Color::WHITE);
    c.spawn((ctx.node(l, t + 26.0, r - l, b - t - 26.0), BackgroundColor(Color::srgba(0.0, 0.1, 0.3, 0.6))));
    let row_h = (b - t - 30.0) / rows as f32;
    for (n, (_, label, key)) in binds.rows.iter().enumerate().skip(cui.scroll).take(rows) {
        let y = t + 30.0 + (n - cui.scroll) as f32 * row_h;
        let key = if cui.capture == Some(n) { s("IDGS_TPFRONTENDTEXT_SCREENS_PRESS_A_KEY") } else { crate::bindings::key_name(*key).to_string() };
        let mut row = c.spawn((ctx.node(l, y, r - l, row_h), Interaction::None, Action::Rebind(n), BackgroundColor(Color::NONE), Rest(Color::NONE)));
        row.with_children(|c| {
            // Measured on the original: rows in Univers10, the header in UniversBold14 (the widget declares Univers12).
            ctx.text(c, "Univers10", label, 12.0, 200.0, row_h / 2.0, false, Color::WHITE);
            let lit = cui.capture == Some(n) || cui.swapped == Some(n);
            ctx.text(c, "Univers10", &key, (r - l) * 0.6, 100.0, row_h / 2.0, false, if lit { gold } else { Color::WHITE });
        });
    }
    // Not retail: a key taken from another control swaps that control onto the old key; say so, as the row may be out of view.
    if let Some((_, label, key)) = cui.swapped.and_then(|n| binds.rows.get(n)) {
        let note = format!("{label} moved to {}", crate::bindings::key_name(*key));
        ctx.text(c, "Univers10", &note, l, r - l, b + 12.0, true, gold);
    }
    // Scroll thumb (the mouse wheel scrolls).
    let (sx, st, sh) = if ingame { (592.0, 239.0, 132.0) } else { (683.0, 189.0, 271.0) };
    let max = binds.rows.len().saturating_sub(rows).max(1) as f32;
    let thumb = (sh * rows as f32 / binds.rows.len() as f32).max(20.0);
    c.spawn((ctx.node(sx, st, 18.0, sh), BackgroundColor(Color::srgba(0.0, 0.05, 0.2, 0.7))));
    c.spawn((ctx.node(sx, st + (sh - thumb) * cui.scroll as f32 / max, 18.0, thumb), BackgroundColor(Color::srgb(0.1, 0.2, 0.45))));
    let rect = if ingame { [450.0, 396.0, 609.0, 426.0] } else { [143.0, 481.0, 301.0, 511.0] };
    ctx.text_button(c, rect, &s("IDGS_TPFRONTENDTEXT_SCREENS_RESTORE_DEFAULTS"), "BlackChancery16", Action::RestoreKeys);
}

/// Sound Options / Display Options (`Audio_Options.tst`, `Display Options Screen.tst`): one row per option, label on the left and a
/// button with its value on the right at the retail rows' x; a click steps the option. PROVISIONAL: the retail scrollbars are
/// stepping buttons, and only the options with a remake equivalent are listed.
#[allow(deprecated)] // Interaction, see pointer.rs
fn sound_display_page(ctx: &Ctx, c: &mut ChildSpawnerCommands, display: bool, ingame: bool, strings: &Value, settings: &crate::menu::Settings, typing: bool) {
    let s = |id: &str| text_of(strings, id);
    settings_frame(ctx, c, ingame, (Page::Options, Screen::Options));
    let title = if display { "IDGS_TPFRONTENDTEXT_SCREENS_DISPLAY_OPTIONS" } else { "IDGS_TPFRONTENDTEXT_SCREENS_SOUND_OPTIONS" };
    ctx.text(c, "BlackChancery22", &s(title), 250.0, 300.0, if ingame { 190.0 } else { 160.0 }, true, SETTINGS_GOLD);
    // Display has eight rows (four more than retail), nine on the front end with Relay, so they sit closer: on the front end Restore
    // Defaults below them must end above the bottom frame (ref y 507, as before Check for Updates, #894); in game the last row must
    // clear the back arrow. PROVISIONAL: the in-game page with its eighth row is not checked on a screenshot yet.
    let relay = display && !ingame;
    let (top, step, l, r) = match (ingame, display) {
        (true, false) => (215.0, 38.0_f32, 170.0, 630.0),
        (true, true) => (190.0, 29.0, 170.0, 630.0),
        (false, false) => (205.0, 50.0, 60.0, 700.0),
        (false, true) => (188.0, 32.0, 60.0, 700.0),
    };
    let h = step.min(36.0) - 4.0;
    let font = if display { "UniversLightBold14" } else { "UniversBold14" };
    let rows = settings.rows(display);
    for (i, (setting, label, value)) in rows.iter().enumerate() {
        let y = top + step * i as f32;
        ctx.text(c, font, label, l, 220.0, y + h * 0.5, false, Color::WHITE);
        ctx.text_button(c, [l + (r - l) * 0.5, y, r, y + h], value, "BlackChancery16", Action::Setting(*setting));
    }
    if relay {
        relay_row(ctx, c, settings, typing, [l, top + step * rows.len() as f32, r, h], font);
    }
    if display {
        // In game: on the back arrow's row, left of it.
        let below = top + step * (rows.len() + usize::from(relay)) as f32;
        let rect = if ingame { [l, 426.0, l + 170.0, 458.0] } else { [l, below, l + 200.0, below + 32.0] };
        ctx.text_button(c, rect, &s("IDGS_TPFRONTENDTEXT_SCREENS_RESTORE_DEFAULTS"), "BlackChancery16", Action::Setting(crate::menu::Setting::RestoreDisplay));
    }
}

/// Not retail: Options > Graphics. Look (Classic, or a mod that ships a render profile), then Quality and the five cost
/// groups. The note is [`crate::render::APPLY_NOTE`]. With Classic the quality rows are greyed: there is nothing to turn
/// down. Comfort is the next page on the options list.
#[allow(deprecated)] // Interaction, see pointer.rs
fn graphics_options_page(ctx: &Ctx, c: &mut ChildSpawnerCommands, ingame: bool, strings: &Value, settings: &crate::menu::Settings, mods: &crate::menu::ModList) {
    let s = |id: &str| text_of(strings, id);
    settings_frame(ctx, c, ingame, (Page::Options, Screen::Options));
    let title_y = if ingame { 158.0 } else { 148.0 };
    ctx.text(c, "BlackChancery22", "Graphics", 250.0, 300.0, title_y, true, SETTINGS_GOLD);
    let (top, step, l, r) = if ingame { (188.0, 26.0_f32, 170.0, 630.0) } else { (186.0, 34.0, 60.0, 700.0) };
    let h = step.min(32.0) - 4.0;
    let classic = mods.classic_look();
    let note = Color::srgb(0.75, 0.82, 0.9);
    let note_y = top - if classic { 22.0 } else { 12.0 };
    ctx.text(c, "Univers10", crate::render::APPLY_NOTE, l, r - l, note_y, false, note);
    if classic {
        ctx.text(c, "Univers10", crate::render::CLASSIC_NOTE, l, r - l, note_y + 12.0, false, note);
    }
    let font = "UniversLightBold14";
    let grey = Color::srgb(0.55, 0.55, 0.55);
    let value_l = l + (r - l) * 0.5;
    ctx.text(c, font, "Look", l, 240.0, top + h * 0.5, false, Color::WHITE);
    ctx.text_button(c, [value_l, top, r, top + h], &mods.look_name(), "BlackChancery16", Action::Setting(crate::menu::Setting::Look));
    for (i, (setting, label, value)) in settings.graphics_rows().iter().enumerate() {
        let y = top + step * (i + 1) as f32;
        ctx.text(c, font, label, l, 240.0, y + h * 0.5, false, if classic { grey } else { Color::WHITE });
        let rect = [value_l, y, r, y + h];
        if classic {
            disabled(ctx, c, rect, value, "BlackChancery16");
        } else {
            ctx.text_button(c, rect, value, "BlackChancery16", Action::Setting(*setting));
        }
    }
    let rect = if ingame { [l, 400.0, l + 170.0, 426.0] } else { [l, 470.0, l + 220.0, 502.0] };
    ctx.text_button(c, rect, &s("IDGS_TPFRONTENDTEXT_SCREENS_RESTORE_DEFAULTS"), "BlackChancery16", Action::Setting(crate::menu::Setting::RestoreGraphics));
}

/// Not retail: Options > Comfort. Five toggles, each on until turned off. The note is [`crate::render::comfort_note`].
/// With the classic look the page stays and adds [`crate::render::comfort_classic_note`].
#[allow(deprecated)] // Interaction, see pointer.rs
fn comfort_options_page(ctx: &Ctx, c: &mut ChildSpawnerCommands, ingame: bool, strings: &Value, settings: &crate::menu::Settings, mods: &crate::menu::ModList) {
    let s = |id: &str| text_of(strings, id);
    settings_frame(ctx, c, ingame, (Page::Options, Screen::Options));
    let title_y = if ingame { 158.0 } else { 148.0 };
    ctx.text(c, "BlackChancery22", "Comfort", 250.0, 300.0, title_y, true, SETTINGS_GOLD);
    let (l, r) = if ingame { (170.0, 630.0) } else { (60.0, 700.0) };
    let note_y = title_y + 18.0;
    ctx.text(c, "Univers10", crate::render::comfort_note(), l, r - l, note_y, false, Color::srgb(0.75, 0.82, 0.9));
    let classic = mods.classic_look();
    if classic {
        ctx.text(c, "Univers10", crate::render::comfort_classic_note(), l, r - l, note_y + 14.0, false, Color::srgb(0.75, 0.82, 0.9));
    }
    let top = note_y + if classic { 32.0 } else { 18.0 };
    let step = if ingame { 30.0_f32 } else { 36.0 };
    let h = step.min(32.0) - 4.0;
    for (i, (setting, label, value)) in settings.comfort_rows().iter().enumerate() {
        let y = top + step * i as f32;
        ctx.text(c, "UniversLightBold14", label, l, 240.0, y + h * 0.5, false, Color::WHITE);
        ctx.text_button(c, [l + (r - l) * 0.5, y, r, y + h], value, "BlackChancery16", Action::Setting(*setting));
    }
    let rect = if ingame { [l, 400.0, l + 170.0, 426.0] } else { [l, 470.0, l + 220.0, 502.0] };
    ctx.text_button(c, rect, &s("IDGS_TPFRONTENDTEXT_SCREENS_RESTORE_DEFAULTS"), "BlackChancery16", Action::Setting(crate::menu::Setting::RestoreComfort));
}

/// Not retail: the Display page's Relay row (front end, #833 phase D), drawn as the rows above it: its label, then a value pill that
/// is a text box (a click types in it) holding the relay internet games go through, the release's default while none is set, "Off"
/// when emptied (local network only: the game contacts no relay); Reset brings the default back. PROVISIONAL: its words.
#[allow(deprecated)] // Interaction, see pointer.rs
fn relay_row(ctx: &Ctx, c: &mut ChildSpawnerCommands, settings: &crate::menu::Settings, typing: bool, [l, y, r, h]: [f32; 4], font: &str) {
    let default = crate::commands::net::default_relay();
    let address = settings.relay.clone().or_else(|| default.clone()).unwrap_or_default();
    ctx.text(c, font, "Relay", l, 220.0, y + h * 0.5, false, Color::WHITE);
    let reset = settings.relay.is_some() && default.is_some();
    let right = if reset { r - 90.0 } else { r };
    let rect = [l + (r - l) * 0.5, y, right, y + h];
    let shown = match (typing, address.is_empty()) {
        (true, _) => {
            let room = rect[2] - rect[0] - 24.0;
            match ctx.fonts.0.get("BlackChancery16") {
                Some(f) => super::widgets::fit_start(&format!("{address}_"), room, |s| f.drawn_width(s)),
                None => format!("{address}_"),
            }
        }
        (false, true) => "Off (local network only)".to_string(),
        (false, false) => ctx.fit("BlackChancery16", &address, rect[2] - rect[0] - 24.0),
    };
    ctx.text_button(c, rect, &shown, "BlackChancery16", Action::Focus(Some(crate::menu::Field::Relay)));
    if reset {
        ctx.text_button(c, [r - 84.0, y, r, y + h], "Reset", "BlackChancery16", Action::ResetRelay);
    }
}

/// Mods screen: the list on the left (sortable column titles, category headings, check boxes, scrollbar), the picked mod on the
/// right, the search above it. PROVISIONAL: no retail screen, so the layout and the strings are ours.
#[allow(deprecated)] // Interaction, see pointer.rs
fn mods_page_view(ctx: &Ctx, c: &mut ChildSpawnerCommands, mods: &crate::menu::ModList) {
    use crate::menu::{MOD_ROWS, ModCol, ModKind, ModRow};
    settings_frame(ctx, c, false, (Page::Options, Screen::Main));
    ctx.text(c, "BlackChancery22", "Mods", 250.0, 300.0, 120.0, true, SETTINGS_GOLD);
    let rows = mods.rows();
    let dim = Color::srgb(0.75, 0.78, 0.85);
    // Not retail: the page is the engine's own. Mods grouped under a folding heading per category with how many are on, an Effect
    // column coloured by the gameplay check, a search typed on the page, and on the right a one-line summary under the name, a
    // Needs attention box and what a gameplay mod changes.
    let effect = |i: usize| match mods.kind(i) {
        Some(ModKind::Gameplay(_)) => ("gameplay", Color::srgb(1.0, 0.62, 0.3)),
        Some(ModKind::Looks) => ("looks", Color::srgb(0.55, 0.85, 0.55)),
        Some(ModKind::Unknown(_)) => ("not checked", dim),
        None => ("checking...", dim),
    };
    // Left: the list.
    stretched_window(ctx, c, [48.0, 128.0, 470.0, 478.0]);
    ctx.fill(c, [52.0, 132.0, 414.0, 20.0], heading());
    let arrow = |col| if mods.sort.0 == col { if mods.sort.1 { " ^" } else { " v" } } else { "" };
    let cols = [(ModCol::Enabled, "On", 52.0, 36.0), (ModCol::Name, "Name", 88.0, 200.0), (ModCol::Effect, "Effect", 288.0, 100.0), (ModCol::Version, "Version", 388.0, 78.0)];
    for (col, label, x, w) in cols {
        c.spawn((ctx.node(x, 132.0, w, 20.0), Interaction::None, Action::SortMods(col), BackgroundColor(Color::NONE), Rest(Color::NONE))).with_children(|c| {
            ctx.text(c, BODY_FONT, &format!("{label}{}", arrow(col)), 6.0, w - 6.0, 10.0, false, Color::WHITE);
        });
    }
    for (n, row) in rows.iter().enumerate().skip(mods.scroll).take(MOD_ROWS) {
        let (y, h) = (154.0 + (n - mods.scroll) as f32 * 19.5, 19.5);
        match *row {
            ModRow::Category { name, on, total, open } => {
                let fill = BackgroundColor(heading().with_alpha(0.45));
                c.spawn((ctx.node(52.0, y, 414.0, h), Interaction::None, Action::ToggleModGroup(name.to_owned()), fill)).with_children(|c| {
                    chevron(ctx, c, if open { Point::Down } else { Point::Right }, 20.0, (14.0 * ctx.scale, h / 2.0 * ctx.scale), GOLD);
                    ctx.text(c, "UniversBold14", &ctx.fit("UniversBold14", name, 280.0), 30.0, 280.0, h / 2.0, false, GOLD);
                    ctx.text_end(c, "Univers10", &format!("{on} of {total} on"), 306.0, 100.0, h / 2.0, dim);
                });
            }
            ModRow::Mod(i) => {
                let m = &mods.mods[i];
                let fill = BackgroundColor(if mods.picked == Some(i) { picked() } else { Color::NONE });
                c.spawn((ctx.node(52.0, y, 414.0, h), Interaction::None, Action::PickMod(i), fill)).with_children(|c| {
                    c.spawn((ctx.node(12.0, 2.5, 14.0, 14.0), Interaction::None, Action::ToggleMod(i))).with_children(|c| check_box(ctx, c, [0.0, 0.0, 14.0, 14.0], m.enabled));
                    // Not retail: a mark between the check box and the name when the mod needs attention (the panel says why).
                    if !mods.warnings(i).is_empty() {
                        ctx.text(c, "UniversBold14", "!", 29.0, 10.0, h / 2.0, true, Color::srgb(1.0, 0.75, 0.55));
                    }
                    ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, &m.name, 192.0), 42.0, 196.0, h / 2.0, false, Color::WHITE);
                    let (label, tint) = effect(i);
                    ctx.text(c, BODY_FONT, label, 242.0, 100.0, h / 2.0, false, tint);
                    ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, &m.version, 66.0), 342.0, 70.0, h / 2.0, false, Color::WHITE);
                });
            }
        }
    }
    scrollbar(ctx, c, [472.0, 128.0, 488.0, 478.0], ScrollKind::Mods, rows.len(), MOD_ROWS, mods.scroll);
    let note = if mods.mods.is_empty() { String::new() } else { "Changes apply the next time the game starts.".to_string() };
    ctx.text(c, "Univers10", &note, 48.0, 422.0, 490.0, false, Color::WHITE);
    // Right: the search and the picked mod.
    let shown = mods.shown().len();
    let find = if mods.search.is_empty() { "Find: type a name".to_string() } else { format!("Find: {}_", mods.search) };
    cell(ctx, c, [490.0, 128.0, 180.0, 22.0], &find, !mods.search.is_empty(), None::<Action>);
    ctx.text_end(c, "Univers10", &format!("{shown} of {}", mods.mods.len()), 672.0, 80.0, 139.0, dim);
    stretched_window(ctx, c, [490.0, 158.0, 752.0, 478.0]);
    match mods.picked.and_then(|i| mods.mods.get(i).map(|m| (i, m))) {
        Some((i, m)) => {
            ctx.text(c, "UniversBold14", &ctx.fit("UniversBold14", &m.name, 230.0), 506.0, 230.0, 178.0, false, Color::WHITE);
            let bundled = crate::bundled_mods_dir().is_some_and(|d| m.dir.starts_with(d));
            let subtitle = format!("{}  ·  version {}  ·  {}", m.category, m.version, if bundled { "bundled" } else { "installed" });
            ctx.text(c, "Univers10", &ctx.fit("Univers10", &subtitle, 230.0), 506.0, 230.0, 195.0, false, dim);
            let folder = m.dir.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned());
            let order = mods.load_order(i).map_or_else(|| "off".to_string(), |(n, of)| format!("{n} of {of}"));
            let lines = [("Default", (if m.default { "on" } else { "off" }).to_string()), ("Folder", folder), ("Effect", mods.kind_label(i)), ("Load order", order)];
            for (k, (label, value)) in lines.iter().enumerate() {
                let cy = 214.0 + k as f32 * 16.0;
                ctx.text(c, "Univers10", label, 506.0, 60.0, cy, false, Color::WHITE);
                ctx.text(c, "Univers10", ":", 566.0, 8.0, cy, false, Color::WHITE);
                ctx.text(c, "Univers10", &ctx.fit("Univers10", value, 160.0), 576.0, 170.0, cy, false, GOLD);
            }
            // Not retail: a switched-on mod moves in the load order (a later mod's files are used over an earlier one's).
            if let Some((n, of)) = mods.load_order(i).filter(|&(_, of)| of > 1) {
                if n > 1 {
                    ctx.text_button(c, [622.0, 254.0, 678.0, 270.0], "Earlier", "Univers10", Action::MoveMod(i, false));
                }
                if n < of {
                    ctx.text_button(c, [682.0, 254.0, 738.0, 270.0], "Later", "Univers10", Action::MoveMod(i, true));
                }
            }
            let mut y = 276.0;
            let warnings = mods.warnings(i);
            if !warnings.is_empty() {
                let h = 18.0 + 26.0 * warnings.len().min(3) as f32;
                ctx.fill(c, [500.0, y, 242.0, h], Color::srgba(0.55, 0.12, 0.08, 0.55));
                ctx.text(c, "Univers12", "Needs attention", 508.0, 220.0, y + 9.0, false, Color::srgb(1.0, 0.75, 0.55));
                for (k, w) in warnings.iter().take(3).enumerate() {
                    let top = y + 18.0 + k as f32 * 26.0;
                    wrapped(ctx, c, "Univers10", w, [508.0, top, 736.0, top + 26.0]);
                }
                y += h + 6.0;
            }
            if let Some(ModKind::Gameplay(items)) = mods.kind(i) {
                wrapped(ctx, c, "Univers10", &format!("Changes: {}", items.join(", ")), [506.0, y, 736.0, y + 28.0]);
                y += 32.0;
            }
            let label = if m.enabled { "Switch off" } else { "Switch on" };
            if mods.offers_bake(i) {
                // The HD skies are baked here from the player's own copy (`menu::SkyBake`): a status line and a second button.
                use crate::menu::SkyBake;
                wrapped(ctx, c, "Univers10", &m.description, [506.0, y, 736.0, 380.0]);
                let status = match &mods.bake {
                    SkyBake::Idle => "HD skies are made once on this computer from your own game files. It takes a few minutes.".to_string(),
                    SkyBake::Running { percent: Some(p), .. } => format!("Baking the HD skies: {p}%"),
                    SkyBake::Running { .. } => "Baking the HD skies: starting".to_string(),
                    SkyBake::Done => "HD skies baked and switched on. They show the next time the game starts.".to_string(),
                    SkyBake::Failed(why) => format!("The bake failed: {}", why.lines().next().unwrap_or("")),
                };
                wrapped(ctx, c, "Univers10", &status, [506.0, 386.0, 736.0, 434.0]);
                let bake = if matches!(mods.bake, SkyBake::Running { .. }) { "Stop" } else { "Bake HD skies" };
                ctx.text_button(c, [498.0, 440.0, 618.0, 468.0], label, "BlackChancery16", Action::ToggleMod(i));
                ctx.text_button(c, [624.0, 440.0, 744.0, 468.0], bake, "BlackChancery16", Action::BakeSkies);
            } else {
                wrapped(ctx, c, "Univers10", &m.description, [506.0, y, 736.0, 430.0]);
                ctx.text_button(c, [546.0, 440.0, 696.0, 468.0], label, "BlackChancery16", Action::ToggleMod(i));
            }
        }
        None => {
            let dir = crate::modding::mods_dir().map_or(String::new(), |d| d.display().to_string());
            let help = if mods.mods.is_empty() {
                "No mods installed. Unzip a mod folder into the mods folder:"
            } else {
                "Pick a mod to see its details. To install one, unzip its folder into the mods folder:"
            };
            wrapped(ctx, c, "Univers10", help, [506.0, 172.0, 736.0, 250.0]);
            wrapped(ctx, c, "Univers10", &dir, [506.0, 256.0, 736.0, 330.0]);
        }
    }
}

/// Not retail: Single Player > Custom Missions (laid out like the Mods page), the missions mods add, grouped by campaign (mod),
/// and the picked one's description with Play.
#[allow(deprecated)] // Interaction, see pointer.rs
fn missions_page_view(ctx: &Ctx, c: &mut ChildSpawnerCommands, missions: &crate::menu::MissionList) {
    use crate::menu::{MISSION_ROWS, MissionRow};
    settings_frame(ctx, c, false, (Page::Options, Screen::SinglePlayer));
    ctx.text(c, "BlackChancery22", "Custom Missions", 250.0, 300.0, 120.0, true, SETTINGS_GOLD);
    stretched_window(ctx, c, [48.0, 128.0, 470.0, 478.0]);
    // Not retail: the page is the engine's own. Missions grouped under a heading per campaign that folds them away, a # and a Map
    // column, a scrollbar past 16 rows and a count under the list.
    let rows = missions.rows();
    let bar = rows.len() > MISSION_ROWS;
    let width = if bar { 396.0 } else { 414.0 };
    ctx.fill(c, [52.0, 132.0, 414.0, 20.0], heading());
    for (label, x, w) in [("#", 60.0, 20.0), ("Mission", 84.0, 190.0), ("Map", 290.0, 150.0)] {
        ctx.text(c, BODY_FONT, label, x, w, 142.0, false, Color::WHITE);
    }
    let dim = Color::srgb(0.75, 0.78, 0.85);
    for (i, row) in rows.iter().enumerate().skip(missions.scroll).take(MISSION_ROWS) {
        let (y, h) = (154.0 + (i - missions.scroll) as f32 * 19.5, 19.5);
        match *row {
            MissionRow::Campaign { name, count, open } => {
                let fill = BackgroundColor(heading().with_alpha(0.45));
                c.spawn((ctx.node(52.0, y, width, h), Interaction::None, Action::ToggleCampaign(name.to_owned()), fill)).with_children(|c| {
                    let point = if open { Point::Down } else { Point::Right };
                    chevron(ctx, c, point, 20.0, (14.0 * ctx.scale, h / 2.0 * ctx.scale), GOLD);
                    let label = ctx.fit("UniversBold14", name, width - 110.0);
                    ctx.text(c, "UniversBold14", &label, 30.0, width - 110.0, h / 2.0, false, GOLD);
                    let n = if count == 1 { "1 mission".to_string() } else { format!("{count} missions") };
                    ctx.text_end(c, "Univers10", &n, width - 108.0, 100.0, h / 2.0, dim);
                });
            }
            MissionRow::Mission { n, place } => {
                let m = &missions.list[n];
                let fill = BackgroundColor(if missions.picked == Some(n) { picked() } else { Color::NONE });
                c.spawn((ctx.node(52.0, y, width, h), Interaction::None, Action::PickMission(n), fill)).with_children(|c| {
                    ctx.text(c, BODY_FONT, &place.to_string(), 8.0, 20.0, h / 2.0, false, dim);
                    ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, &m.name, 200.0), 32.0, 200.0, h / 2.0, false, Color::WHITE);
                    ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, &m.id, width - 246.0), 238.0, width - 246.0, h / 2.0, false, dim);
                });
            }
        }
    }
    if bar {
        scrollbar(ctx, c, [452.0, 154.0, 466.0, 466.0], ScrollKind::Missions, rows.len(), MISSION_ROWS, missions.scroll);
    }
    let campaigns = missions.campaigns().len();
    if campaigns > 0 {
        let plural = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let count = format!("{} from {}", plural(missions.list.len(), "mission"), plural(campaigns, "mod"));
        ctx.text(c, "Univers10", &count, 56.0, 300.0, 488.0, false, dim);
    }
    stretched_window(ctx, c, [490.0, 128.0, 752.0, 478.0]);
    match missions.picked.and_then(|n| missions.list.get(n).map(|m| (n, m))) {
        Some((n, m)) => {
            ctx.text(c, "UniversBold14", &m.name, 506.0, 230.0, 148.0, false, Color::WHITE);
            let (at, of) = missions.place(n);
            let lines = [("Campaign", m.campaign.clone()), ("Mission", format!("{at} of {of}")), ("Map", m.id.clone())];
            for (k, (label, value)) in lines.iter().enumerate() {
                let cy = 172.0 + k as f32 * 16.0;
                ctx.text(c, "Univers10", label, 506.0, 60.0, cy, false, Color::WHITE);
                ctx.text(c, "Univers10", ":", 566.0, 8.0, cy, false, Color::WHITE);
                ctx.text(c, "Univers10", value, 576.0, 170.0, cy, false, GOLD);
            }
            wrapped(ctx, c, "Univers10", &m.description, [506.0, 230.0, 736.0, 430.0]);
            ctx.text_button(c, [546.0, 440.0, 696.0, 468.0], "Play", "BlackChancery16", Action::PlayMission(n));
        }
        None => {
            let help = "No custom missions. A mission mod adds maps/<id>/mission.json; install it in the mods folder and switch it on                         under Mods (main menu), then start the game again.";
            wrapped(ctx, c, "Univers10", help, [506.0, 172.0, 736.0, 300.0]);
        }
    }
}

/// Title gold of the Options pages.
const SETTINGS_GOLD: Color = Color::srgb(1.0, 0.85, 0.2);

/// The frame of the Options pages: the in-game window or the front-end backdrop, and the Prev arrow back to `back` (the in-game page or
/// the front-end screen). Retail 'Open Prev Arrow Button' areas: [357,397,447,487] in game, [351,500,453,602] in the front end.
fn settings_frame(ctx: &Ctx, c: &mut ChildSpawnerCommands, ingame: bool, (page, screen): (Page, Screen)) {
    if ingame {
        ingame_window(ctx, c, [140.0, 132.0, 660.0, 475.0]);
    } else {
        frontend_backdrop(ctx, c, 1);
    }
    let back = Action::Goto(if ingame { Screen::Battle } else { screen }).with_page(ingame.then_some(page));
    let ([cx, cy], r) = if ingame { ([402.0, 442.0], 45.0) } else { ([402.0, 551.0], 51.0) };
    arrow(ctx, c, [cx - r, cy - r, cx + r, cy + r], false, back);
}

/// The in-game window frame (top-left 672x446 of the 768x512 `fe_ingame_window` sheet) stretched over `[l, t, r, b]`.
fn ingame_window(ctx: &Ctx, c: &mut ChildSpawnerCommands, [l, t, r, b]: [f32; 4]) {
    ctx.image(c, "menu/fe_ingame_window.png", Some(Rect::new(10.0, 38.0, 682.0, 484.0)), l, t, r - l, b - t, Color::WHITE);
}

/// Where a 'Front End Dialog Screen Backdrop' frame (`frontenddialogscreen.png`) is drawn for its ReferenceArea `[l, t, r, b]`:
/// centred on the screen, top at the area's top, scaled by 653/485 x 256/242. Fitted on the in-game menu (area [101,185,586,427]
/// measured at x 74..727, y 185..441); it puts the frame's inner area around the dialog's content (in-game menu buttons x 174..629,
/// map description text x 146..641). PROVISIONAL: one measured dialog.
pub(super) fn dialog_frame([l, t, r, b]: [f32; 4]) -> [f32; 4] {
    let (w, h) = ((r - l) * 653.0 / 485.0, (b - t) * 256.0 / 242.0);
    [400.0 - w / 2.0, t, w, h]
}

/// The front-end frame around a "Front End Screen Backdrop" panel (y 113..507), as on original screenshots: grid letterbox strips above
/// and below (`FrontEnd_Letterbox_Tile`, mirrored below), one of the `FrontEndScreen0..4` scenes cropped to its 394 picture rows,
/// the faint `FrontEndMap` contour overlay and the `FrontEnd_TP_Logo` centred at the top. The engine draws these, not the screen files.
/// PROVISIONAL: which scene a screen shows is taken from screenshots (Skirmish 2, Options pages 1), 0 elsewhere.
fn frontend_backdrop(ctx: &Ctx, c: &mut ChildSpawnerCommands, scene: usize) {
    if let Some(r) = size_of("FrontEnd_Letterbox_Tile") {
        let (w, h) = (r.x, r.y);
        // The grid strips run on past the canvas to the window edges.
        let mut x = -(ctx.pad.x / w).ceil() * w;
        while x < 800.0 + ctx.pad.x {
            for (y, flip) in [(113.0 - h, false), (507.0, true)] {
                piece_flipped(ctx, c, "FrontEnd_Letterbox_Tile", [x, y, x + w, y + h], (false, flip));
            }
            x += w;
        }
    }
    let wide = 800.0 + 2.0 * ctx.pad.x;
    ctx.cover(c, &format!("menu/frontendscreen{scene}.png"), [-ctx.pad.x, 113.0, wide, 394.0], 394.0 / 800.0);
    ctx.cover(c, "menu/frontendmap.png", [-ctx.pad.x, 113.0 + (394.0 - 375.0) / 2.0, wide, 375.0], 375.0 / 800.0);
    if let Some(r) = size_of("FrontEnd_TP_Logo") {
        piece(ctx, c, "FrontEnd_TP_Logo", [400.0 - r.x / 2.0, 0.0, 400.0 + r.x / 2.0, r.y]);
    }
}

/// Map list as measured on the original: a framed panel (x 280..712, y 120..318) with a lighter header bar holding 'Historical Maps' /
/// 'Open Maps' and 'Players' in UniversBold14, Univers12 rows 19 apart from y 172 with the playable player count at x 578, a teal bar
/// behind the selected map, and the retail scrollbar at x 727..752. PROVISIONAL: header bar and selection colours are matched by eye.
#[allow(deprecated)] // Interaction, see pointer.rs
fn map_list(ctx: &Ctx, c: &mut ChildSpawnerCommands, sk: &Skirmish, strings: &Value) {
    let (l, r) = (280.0, 712.0);
    stretched_window(ctx, c, [l, 120.0, r, 318.0]);
    c.spawn((ctx.node(l + 4.0, 122.0, r - l - 8.0, 30.0), BackgroundColor(heading())));
    let heading = if sk.historical { "IDGS_TPFRONTENDTEXT01_VIEW_PRESET_MAPS" } else { "IDGS_TPFRONTENDTEXT01_VIEW_OPEN_MAPS" };
    ctx.text(c, "UniversBold14", &text_of(strings, heading), 298.0, 240.0, 136.0, false, Color::WHITE);
    ctx.text(c, "UniversBold14", &text_of(strings, "IDGS_TPFRONTENDTEXT01_PLAYERS"), 540.0, 80.0, 136.0, true, Color::WHITE);
    let rows: Vec<_> = sk.maps.iter().enumerate().filter(|(_, m)| m.2 != sk.historical).collect();
    for (row, (i, m)) in rows.iter().enumerate().skip(sk.map_scroll).take(MAP_ROWS) {
        let cy = 172.0 + (row - sk.map_scroll) as f32 * 19.0;
        let mut b = c.spawn((Interaction::None, Action::PickMap(*i), ctx.node(l + 4.0, cy - 9.5, r - l - 8.0, 19.0)));
        b.insert(BackgroundColor(if *i == sk.selected { picked() } else { Color::NONE }));
        b.with_children(|c| {
            ctx.text(c, BODY_FONT, &m.1, 14.0, 240.0, 9.5, false, Color::WHITE);
            ctx.text(c, BODY_FONT, &m.3.to_string(), 278.0, 40.0, 9.5, true, Color::WHITE);
        });
    }
    scrollbar(ctx, c, [727.0, 155.0, 752.0, 322.0], ScrollKind::Maps, rows.len(), MAP_ROWS, sk.map_scroll);
}

/// The game list (`menu::net_menu`): the original's Game Name / Map / Type / Players columns in its list area, plus our Status column
/// (#750 section 3). A game that cannot be joined (map not installed, full, another version) is greyed: it can be picked to read why,
/// not joined. Not retail: "Show all" shows the games of other versions the list hides (#833 phase D). PROVISIONAL: column positions
/// (not measured).
#[allow(deprecated)] // Interaction, see pointer.rs
fn game_list(ctx: &Ctx, c: &mut ChildSpawnerCommands, [l, t, r, b]: [f32; 4], net: &crate::menu::NetMenu, strings: &Value) {
    stretched_window(ctx, c, [l, t, r, b]);
    c.spawn((ctx.node(l + 4.0, t + 2.0, r - l - 8.0, 26.0), BackgroundColor(heading())));
    // Column left edges, from the list's left. Not retail: the Net column (local network or internet, #833 phase B) and Status.
    // Players' heading (retail) reads whole and the statuses fit: Game Name and Map give Status the room.
    let cols = [10.0, 130.0, 235.0, 305.0, 375.0, 435.0];
    let heads = [
        text_of(strings, "IDGS_TPFRONTENDTEXT02_GAME_NAME"),
        text_of(strings, "IDGS_TPFRONTENDTEXT01_SERVER_MAPNAME"),
        text_of(strings, "IDGS_TPFRONTENDTEXT01_SERVER_GAME_TYPE"),
        text_of(strings, "IDGS_TPFRONTENDTEXT01_PLAYERS"),
        "Net".into(),
        "Status".into(),
    ];
    // Status leaves room for the scrollbar at the right.
    let widths = [120.0, 105.0, 70.0, 70.0, 60.0, r - l - 470.0];
    for ((x, h), w) in cols.iter().zip(&heads).zip(widths) {
        ctx.text(c, "UniversBold14", &ctx.fit("UniversBold14", h, w - 4.0), l + x, w, t + 15.0, false, Color::WHITE);
    }
    let first = crate::menu::game_first(net);
    for (i, row) in net.rows.iter().skip(first).take(GAME_ROWS).enumerate() {
        let y = t + 32.0 + i as f32 * 19.0;
        let tint = if row.greyed() { Color::srgb(0.5, 0.5, 0.5) } else { Color::WHITE };
        let mut cell = c.spawn((ctx.node(l + 4.0, y, r - l - 8.0, 19.0), BackgroundColor(if row.selected { picked() } else { Color::NONE })));
        cell.insert((Interaction::None, Action::PickGame(row.id)));
        let kind = text_of(strings, if row.historical { "IDGS_TPFRONTENDTEXT01_HISTORICAL" } else { "IDGS_TPFRONTENDTEXT01_OPEN" });
        let place = if row.code.is_some() { "Internet" } else { "Local" };
        let texts = [row.name.clone(), row.map.clone(), kind, format!("{}/{}", row.players, row.max), place.into(), row.status.short()];
        cell.with_children(|c| {
            // Cut to the column (#750 M): a game's name and status can be longer than its column; the status area below shows it whole.
            for ((x, w), t) in cols.iter().zip(widths).zip(&texts) {
                ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, t, w - 6.0), x - 4.0, w, 9.5, false, tint);
            }
        });
    }
    scrollbar(ctx, c, [r - 26.0, t + 30.0, r - 6.0, t + 34.0 + GAME_ROWS as f32 * 19.0], ScrollKind::Games, net.rows.len(), GAME_ROWS, first);
    if net.rows.is_empty() {
        let none = if net.hidden > 0 { "No games of this version found yet." } else { "No games found yet." };
        ctx.text(c, BODY_FONT, none, l + 10.0, r - l - 20.0, t + 42.0, false, Color::srgb(0.75, 0.75, 0.75));
    }
    // Games of other versions: hidden, with a button that shows them (greyed) and hides them again.
    if net.hidden > 0 || net.show_all {
        let label = if net.show_all { "This version only".to_string() } else { format!("Show all ({} hidden)", net.hidden) };
        ctx.text_button(c, [r - 150.0, b - 26.0, r - 10.0, b - 6.0], &label, BODY_FONT, Action::ShowAllGames);
    }
    // The relay cannot be asked: the local network's games still show (#833). The whole width unless Show all is there.
    let w = if net.hidden > 0 || net.show_all { r - l - 170.0 } else { r - l - 20.0 };
    if let Some(why) = &net.internet_down {
        let line = ctx.fit(BODY_FONT, &format!("Internet games unavailable: {why}"), w);
        ctx.text(c, BODY_FONT, &line, l + 10.0, w, b - 14.0, false, Color::srgb(1.0, 0.6, 0.5));
    } else if !net.rows.is_empty() {
        // Not retail: how many games the list holds and where they are.
        let lan = net.rows.iter().filter(|r| r.code.is_none()).count();
        let games = if net.rows.len() == 1 { "1 game".to_string() } else { format!("{} games", net.rows.len()) };
        let line = format!("{games} · {lan} on your network{}", if net.relay { " · internet games listed" } else { "" });
        ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, &line, w), l + 10.0, w, b - 14.0, false, Color::srgb(0.75, 0.78, 0.85));
    }
}

/// Not retail: an internet lobby's game code with a Copy button (#833 phase B), in the left column, under the host's Launch and the
/// joined machine's I'm Ready (both lobbies have room there above Abort / Quit).
fn game_code(ctx: &Ctx, c: &mut ChildSpawnerCommands, code: &str) {
    ctx.text(c, "Univers12", "Game code:", 20.0, 90.0, 476.0, false, GOLD);
    ctx.text(c, "UniversBold14", code, 98.0, 70.0, 476.0, false, Color::WHITE);
    ctx.text_button(c, [150.0, 464.0, 204.0, 488.0], "Copy", "Univers12", Action::CopyCode);
}

/// A one-line text box (Not retail: a list cell, no retail art), with `caption` before it; a click types in it (`field`), the caret shows while
/// it does.
fn text_box(ctx: &Ctx, c: &mut ChildSpawnerCommands, [l, t, r, b]: [f32; 4], caption: &str, text: &str, typing: bool, field: crate::menu::Field) {
    let x = if caption.is_empty() {
        l
    } else {
        ctx.text(c, BODY_FONT, caption, l, 70.0, (t + b) / 2.0, false, GOLD);
        l + 72.0
    };
    // #750 M: a long address or name: while typing its end shows (the caret), else its beginning.
    let room = r - x - 16.0;
    let shown = match ctx.fonts.0.get(BODY_FONT) {
        Some(f) if typing => super::widgets::fit_start(&format!("{text}_"), room, |s| f.drawn_width(s)),
        _ => ctx.fit(BODY_FONT, text, room),
    };
    cell(ctx, c, [x, t + 4.0, r - x, b - t - 8.0], &shown, typing, Some(Action::Focus(Some(field))));
}

/// Lobby player table as measured on the original: a framed panel (x 222..782, y 122..448) with a 'Flag / Player / Fleet / Team' header
/// in UniversBold14 and one row per playable player, 32 apart from y 184: the small flag icon, then Univers10 text in retail pull-down
/// boxes (Player x 287..460, Fleet 470..561, Team 571..779 with its drop-down arrow). Clicking a player's box takes that slot, the
/// fleet box cycles the fleet type and the team box the team (open maps). PROVISIONAL: the human row shows "Player" (no profiles),
/// the flag icon is the race's icon block plus the slot number, and closing a slot on an open map is a click on its flag.
/// 'Team N' on free-for-all maps (the original's TEAM_1 .. TEAM_8 strings).
fn team_label(s: &dyn Fn(&str) -> String, team: i32) -> String {
    s(&format!("IDGS_TPTEAMNAMES_TEAM_{}", team + 1))
}

/// Not retail: the right end of the lobby's Team column in a network lobby, which leaves room for the Ready column.
const TEAM_END_NET: f32 = 735.0;

#[allow(deprecated)] // Interaction, see pointer.rs
fn players_list(ctx: &Ctx, c: &mut ChildSpawnerCommands, rect: [f32; 4], sk: &Skirmish, net: Option<&crate::menu::NetSeats>, strings: &Value) {
    let s = |id: &str| strings[id].as_str().unwrap_or(id).to_string();
    let open = sk.open();
    // The skirmish layout's list area starts at y 155; the network lobbies' is taller and starts higher (y 78): the whole list moves.
    let dy = rect[1] - 155.0;
    stretched_window(ctx, c, [222.0, 122.0 + dy, 782.0, 448.0 + dy]);
    c.spawn((ctx.node(226.0, 124.0 + dy, 552.0, 30.0), BackgroundColor(heading())));
    // Not retail: a network lobby gives the Team column's right end to a Ready column (a tick per ready player).
    let team_end = if net.is_some() { TEAM_END_NET } else { 779.0 };
    for (id, x0, x1) in [
        ("IDGS_TPFRONTENDTEXT03_FLAG", 236.0, 292.0),
        ("IDGS_TPFRONTENDTEXT_SCREENS_PLAYER", 287.0, 460.0),
        ("IDGS_TPFRONTENDTEXT03_FLEET", 470.0, 561.0),
        ("IDGS_TPFRONTENDTEXT02_TEAM", 571.0, team_end),
    ] {
        ctx.text(c, "UniversBold14", &s(id), x0, x1 - x0, 138.0 + dy, true, Color::WHITE);
    }
    if net.is_some() {
        ctx.text(c, "UniversBold14", "Ready", team_end, 779.0 - team_end, 138.0 + dy, true, Color::WHITE);
    }
    let teams = &sk.map_doc.teams;
    for (i, slot) in sk.slots.iter().enumerate() {
        let cy = 184.0 + dy + i as f32 * 32.0;
        let me = sk.me() == Some(i);
        let live = slot.kind.live();
        let base = slot.race.flag_base();
        if live {
            let mut flag = c.spawn((ctx.node(250.0, cy - 12.5, 28.0, 25.0), Interaction::None));
            if me {
                flag.insert(Action::FlagPicker(true));
            }
            flag.with_children(|c| {
                piece(ctx, c, &format!("FrontEnd_Flag_Small_Icon_{:02}", base + usize::from(slot.flag)), [0.0, 0.0, 28.0, 25.0]);
            });
        }
        // Historical maps tell several live players of one team apart by a letter (Pirates A, B, C); open maps show the plain team name (measured on Border Dispute).
        let mates: Vec<usize> = sk.slots.iter().enumerate().filter(|(_, o)| o.kind.live() && o.team == slot.team && slot.team >= 0).map(|(k, _)| k).collect();
        let letter = match mates.iter().position(|&k| k == i) {
            Some(n) if mates.len() > 1 && !open => format!(" {}", (b'A' + n as u8) as char),
            _ => String::new(),
        };
        let team = match usize::try_from(slot.team).ok().and_then(|n| teams.get(n)) {
            Some(tm) => s(tm.name_id.as_deref().unwrap_or("")) + &letter,
            None if slot.team >= 0 => team_label(&s, slot.team),
            None => "-".into(),
        };
        let race = slot.race.fleet_text().map_or_else(|| s("IDGS_TPFRONTENDTEXT01_PLEASE_SELECT_A_RACE"), s);
        let kind = match slot.kind {
            Kind::Human => sk.seat_names.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| s("IDGS_TPFRONTENDTEXT_SCREENS_PLAYER")),
            Kind::Computer => s("IDGS_TPFRONTENDTEXT01_COMPUTER"),
            Kind::Open => s("IDGS_TPFRONTENDTEXT01_OPEN"),
            Kind::Closed => s("IDGS_TPFRONTENDTEXT01_CLOSED"),
        };
        // A network lobby offers only what this machine may change (`NetSeats::choices`): those cells alone open and show an arrow.
        let pull = |cell: Cell| {
            let choices = net.map_or_else(|| sk.choices(cell), |n| n.choices(sk, cell));
            (!choices.is_empty()).then_some(Action::Dropdown(Some(cell)))
        };
        // Historical maps: clicking a name takes that side (no pull-down there); not in a network lobby (each machine has its row).
        let player = pull(Cell::Player(i)).or((!open && live && !me && net.is_none()).then_some(Action::Claim(i)));
        let player_drop = player.is_some() && (open || net.is_some());
        let mut cells = vec![(287.0, 460.0, kind, player.clone(), player_drop)];
        if live {
            let (fleet_pull, team_pull) = (pull(Cell::Fleet(i)), pull(Cell::Team(i)));
            let arrows = |a: &Option<Action>| sk.free_teams() && (net.is_none() || a.is_some());
            let (fleet_arrow, team_arrow) = (arrows(&fleet_pull), arrows(&team_pull));
            cells.push((470.0, 561.0, race, fleet_pull, fleet_arrow));
            cells.push((571.0, if net.is_some() { TEAM_END_NET } else { 772.0 }, team, team_pull, team_arrow));
        }
        if let Some(n) = net.filter(|_| slot.kind == Kind::Human) {
            check_box(ctx, c, [(team_end + 779.0) / 2.0 - 9.0, cy - 9.0, 18.0, 18.0], n.ready(i));
        }
        // PROVISIONAL (the spec does not say how the original marks it): a ready player's name in gold.
        let ready = net.is_some_and(|n| n.ready(i));
        for (k, (x0, x1, label, action, drop)) in cells.into_iter().enumerate() {
            let tint = if k == 0 && ready { GOLD } else { Color::WHITE };
            // Cut to the box, left of its arrow (#750 M).
            let label = ctx.fit("Univers10", &label, x1 - x0 - if drop { 30.0 } else { 8.0 });
            tinted_pulldown_cell(ctx, c, [x0, cy - 14.5, x1, cy + 14.5], &label, tint, false, action, drop);
        }
    }
    if sk.flag_picker {
        // Retail: a modal gold frame over the lobby with the fleet type's ten flags, two rows of five 75 apart, filled column by
        // column (flag k at column k / 2, row k % 2); only a pick closes it.
        let base = sk.human().map_or(Race::Navy, |h| h.race).flag_base();
        modal_blocker(ctx, c, Action::FlagPicker(true));
        c.spawn((ctx.node(150.0, 175.0, 475.0, 245.0), ZIndex(2))).with_children(|c| {
            ctx.image(c, "menu/frontenddialogscreen.png", None, 0.0, 0.0, 475.0, 245.0, Color::WHITE);
            for k in 0..10usize {
                let (x, y) = (87.0 + (k / 2) as f32 * 75.0 - 33.5, 76.0 + (k % 2) as f32 * 75.0 - 33.5);
                // The original draws all ten alike and takes any (another fleet of the type may fly it too).
                c.spawn((ctx.node(x, y, 67.0, 67.0), Interaction::None, bevy::ui::FocusPolicy::Block, Action::PickFlag(k as u8))).with_children(|c| {
                    piece(ctx, c, &format!("FrontEnd_Flag_Icon_{:02}", base + k), [0.0, 0.0, 67.0, 67.0]);
                });
            }
        });
    }
    if let Some(cell) = sk.dropdown {
        // The open list sits on its cell: the current value first, the other entries 28 apart below (retail).
        let (x0, x1, row) = match cell {
            Cell::Player(i) => (287.0, 460.0, i),
            Cell::Fleet(i) => (470.0, 561.0, i),
            Cell::Team(i) => (571.0, if net.is_some() { TEAM_END_NET } else { 779.0 }, i),
        };
        let choices = net.map_or_else(|| sk.choices(cell), |n| n.choices(sk, cell));
        let entries = choices.into_iter().map(|choice| {
            let label = match choice {
                Choice::Computer => s("IDGS_TPFRONTENDTEXT01_COMPUTER"),
                Choice::Open => s("IDGS_TPFRONTENDTEXT01_OPEN"),
                Choice::Close => s("IDGS_TPFRONTENDTEXT_SCREENS_CLOSE"),
                Choice::Fleet(r) => r.fleet_text().map_or_else(String::new, s),
                Choice::Team(t) => team_label(&s, t),
                Choice::Seated => sk.seat_names.get(row).cloned().unwrap_or_default(),
                Choice::Kick => s("IDGS_TPFRONTENDTEXT01_KICK"),
            };
            (label, Action::Choose(cell, choice))
        });
        dropdown(ctx, c, Action::Dropdown(None), [x0, 184.0 + dy + row as f32 * 32.0 - 14.5, x1 - x0, 28.0], entries.collect(), Some(0));
    }
    if let Some(e) = sk.error {
        ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, &s(e), 540.0), 236.0, 540.0, 184.0 + dy + 8.0 * 32.0, false, Color::srgb(1.0, 0.4, 0.3));
    }
}

/// A network lobby's information panel under the map name (the spec: the game name, and Victory Points and Fleet Size Limit on
/// open maps), and a line the original does not have: the gameplay mods the lobby's data comes from. PROVISIONAL: positions.
fn lobby_information(ctx: &Ctx, c: &mut ChildSpawnerCommands, x: f32, w: f32, sk: &Skirmish, view: &crate::menu::LobbyView, strings: &Value) {
    let s = |id: &str| text_of(strings, id);
    ctx.text(c, "Univers10", &s("IDGS_TPFRONTENDTEXT02_GAME_NAME"), x, w, 121.0, true, GOLD);
    ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, &view.game, w - 8.0), x, w, 137.0, true, Color::WHITE);
    let mut y = 157.0;
    if sk.open() {
        for line in [format!("{}: {}", s("IDGS_TPFRONTENDTEXT_VICTORY_POINTS"), sk.victory_limit), format!("{}: {}", s("IDGS_TPFRONTENDTEXT01_FLEET_SIZE_LIMIT"), sk.fleet_size)] {
            ctx.text(c, "Univers10", &line, x, w, y, true, Color::WHITE);
            y += 16.0;
        }
    }
    let mods = if view.mods.is_empty() { "Mods: none".to_string() } else { format!("Mods: {}", view.mods.join(", ")) };
    // Wrapped (#750 M): a lobby can have several gameplay mods with long names. Three lines; a cut last line ends in dots.
    let mut lines = ctx.lines("Univers10", &mods, w - 16.0);
    if lines.len() > 3 {
        lines.truncate(3);
        lines[2] = ctx.fit("Univers10", &format!("{} ...", lines[2]), w - 16.0);
    }
    for (k, line) in lines.iter().enumerate() {
        ctx.text(c, "Univers10", line, x + 8.0, w - 16.0, y + 4.0 + 14.0 * k as f32, true, Color::srgb(0.75, 0.75, 0.75));
    }
}

/// Lines of the lobby's notices shown at once (the newest).
const NOTICE_ROWS: usize = 8;

/// Where the original's lobby chat was: the lobby's notices, newest last (`menu::LobbyView`; no chat, #750 decision 7), and under
/// them what the lobby waits for: on the host why Launch is greyed (`NetSeats::launch_error`), on a ready joined machine the host.
fn lobby_notices(ctx: &Ctx, c: &mut ChildSpawnerCommands, sk: &Skirmish, view: Option<&crate::menu::LobbyView>, net: Option<&crate::menu::NetSeats>) {
    let Some(view) = view else { return };
    let waiting = match net {
        Some(n) if n.host => n.launch_error(sk).map(str::to_string),
        Some(n) if n.me_ready() => Some("Waiting for the host to launch the game.".into()),
        Some(_) => Some("Press I'm Ready when your fleet is set.".into()),
        None => Some("Joining the game...".into()),
    };
    // Wrapped to the panel (#750 M): a refusal's reason or a launch rule can be longer than a line. The gold line ends at the bottom
    // (two lines at most); the newest notice lines fill the rows above it.
    let gold: Vec<String> = waiting.map(|l| ctx.lines("Univers10", &l, 530.0)).unwrap_or_default().into_iter().take(2).collect();
    let bottom = 538.0 - 16.0 * gold.len().saturating_sub(1) as f32;
    for (k, line) in gold.iter().enumerate() {
        ctx.text(c, "Univers10", line, 240.0, 530.0, bottom + 16.0 * k as f32, false, GOLD);
    }
    let lines: Vec<String> = view.notices.iter().flat_map(|n| ctx.lines("Univers10", n, 530.0)).collect();
    let rows = NOTICE_ROWS + 1 - gold.len().max(1);
    let first = lines.len().saturating_sub(rows);
    for (k, line) in lines[first..].iter().enumerate() {
        ctx.text(c, "Univers10", line, 240.0, 530.0, 396.0 + k as f32 * 16.0, false, Color::WHITE);
    }
}

/// The lobby's Map Description dialog (`Map Description Dialog Screen.tst`): the dialog frame, the map description in Univers10 inside
/// 'Map Information Button' [146,207,641,330] and a 'Back' button [324,339,457,383]. A full-screen blocker keeps the lobby beneath
/// from reacting. The frame follows `dialog_frame` for the screen's backdrop area [61,165,603,436].
#[allow(deprecated)] // Interaction, see pointer.rs
fn map_info_dialog(ctx: &Ctx, c: &mut ChildSpawnerCommands, sk: &Skirmish, strings: &Value) {
    c.spawn((ctx.node(0.0, 0.0, 800.0, 600.0), Interaction::None, BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.35))));
    let [x, y, w, h] = dialog_frame([61.0, 165.0, 603.0, 436.0]);
    ctx.image(c, "menu/frontenddialogscreen.png", None, x, y, w, h, Color::WHITE);
    wrapped(ctx, c, "Univers10", sk.map_doc.description_or_empty(), [146.0, 207.0, 641.0, 330.0]);
    ctx.text_button(c, [324.0, 339.0, 457.0, 383.0], &text_of(strings, "IDGS_TPFRONTENDTEXT01_BACK"), "BlackChancery16", Action::MapInfo(false));
}

/// The Load / Save dialog of fleets, crews and arms (`Fleet File Dialog Screen.tst` and its Crew and Arms twins, same layout): the frame
/// over the screen, the profile list with its title, the picked profile's victory points, the file name entry, Save / Load and Cancel.
/// A full-screen blocker keeps what is beneath from reacting; it does not dim it (retail shows the screen behind through the frame art's
/// translucent middle, undimmed). PROVISIONAL: title and number positions are eyeballed from a screenshot.
#[allow(deprecated)] // Interaction, see pointer.rs
pub(super) fn profile_dialog(ctx: &Ctx, c: &mut ChildSpawnerCommands, sk: &Skirmish, lib: &Library, strings: &Value) {
    use crate::profiles::Kind as K;
    let Some(d) = &sk.profile else { return };
    let s = |id: &str| text_of(strings, id);
    modal_blocker(ctx, c, ());
    c.spawn((ctx.node(0.0, 0.0, 800.0, 600.0), ZIndex(2))).with_children(|c| {
        let [x, y, w, h] = dialog_frame([69.0, 169.0, 603.0, 420.0]);
        ctx.image(c, "menu/frontenddialogscreen.png", None, x, y, w, h, Color::WHITE);
        let title = match d.kind {
            K::Fleet => "IDGS_TPFRONTENDTEXT01_PROFILES_FLEET",
            K::Crew => "IDGS_TPFRONTENDTEXT01_PROFILES_CREW",
            K::Arms => "IDGS_TPFRONTENDTEXT01_PROFILES_ARMS",
        };
        ctx.text(c, "UniversBold14", &s(title), 189.0, 297.0, 232.0, true, Color::WHITE);
        for (i, p) in d.files.iter().enumerate().skip(d.scroll).take(crate::menu::PROFILE_ROWS) {
            cell(ctx, c, [189.0, 248.0 + (i - d.scroll) as f32 * 19.0, 297.0, 18.0], &p.name, d.picked == Some(i), Some(Action::PickProfile(i)));
        }
        ctx.text(c, "UniversBold14", &s("IDGS_TPFRONTENDTEXT_SCREENS_VICTORYPOINTS"), 500.0, 134.0, 232.0, true, Color::WHITE);
        if let Some(p) = d.picked.and_then(|n| d.files.get(n)) {
            ctx.text(c, "UniversBold14", &p.points(lib).to_string(), 500.0, 134.0, 262.0, true, Color::srgb(1.0, 0.9, 0.4));
        }
        let (go, ready) = if d.save { ("IDGS_TPFRONTENDTEXT_SCREENS_SAVE", !d.name.trim().is_empty()) } else { ("IDGS_TPFRONTENDTEXT_SCREENS_LOAD", d.picked.is_some()) };
        ctx.button(c, [505.0, 284.0, 627.0, 328.0], &s(go), "BlackChancery16", ready.then_some(Action::DoProfile));
        ctx.text_button(c, [505.0, 337.0, 627.0, 381.0], &s("IDGS_TPFRONTENDTEXT_SCREENS_CANCEL"), "BlackChancery16", Action::CloseProfile);
        ctx.text(c, BODY_FONT, &s("IDGS_TPFRONTENDTEXT_SCREENS_FILENAME"), 128.0, 135.0, 359.5, true, Color::WHITE);
        let typed = if d.save { format!("{}_", d.name) } else { String::new() };
        cell(ctx, c, [278.0, 341.0, 159.0, 41.0], &typed, false, None::<Action>);
        // Why the last Save or Load was refused, inside the frame above the file name (it used to sit on the frame's border).
        if let Some(e) = d.error {
            ctx.text(c, BODY_FONT, e, 128.0, 309.0, 322.0, true, Color::srgb(1.0, 0.45, 0.35));
        }
    });
}

/// The ship-name pull-down at the top left of the preview, shown while a fleet ship is displayed: the name and the pull-down arrow;
/// holding it lists the hull's other names 19 apart under it (measured with the retail driver). PROVISIONAL: the box is the lobby's
/// pull-down art, retail draws a plainer outlined box that grows with the name.
fn ship_name_field(ctx: &Ctx, c: &mut ChildSpawnerCommands, sk: &Skirmish, lib: &Library) {
    let Some(h) = sk.human().filter(|_| sk.view_slot && sk.slot_filled()) else { return };
    let Some(name) = h.ship_names(lib).get(sk.fleet_pick).cloned().flatten() else { return };
    let w = ctx.fonts.0.get("Univers10").map_or(120.0, |f| f.width(&name)) + 44.0;
    pulldown_cell(ctx, c, [55.0, 94.0, 55.0 + w, 116.0], &name, false, Some(Action::NameList(!sk.name_open)), true);
    if sk.name_open {
        let names = sk.human().map_or_else(Vec::new, |h| h.name_choices(lib, sk.fleet_pick));
        let entries = names.into_iter().map(|n| (n.clone(), Action::PickName(n))).collect();
        dropdown(ctx, c, Action::NameList(false), [55.0, 118.5, 140.0, 19.0], entries, None);
    }
}

/// Ship Types Available: the offered hulls of the human slot's fleet type (mouse wheel scrolls), the selected one highlighted.
/// 'Available Ships' as measured on the original: UniversBold14 header centred at y 311, Univers12 rows from x 525, 19 apart from
/// y 347.5, a teal selection bar (x 505..720) and the retail scrollbar at x 742..767; the box itself is part of the backdrop.
fn ship_list(ctx: &Ctx, c: &mut ChildSpawnerCommands, _rect: [f32; 4], sk: &Skirmish, lib: &Library, strings: &Value) {
    ctx.text(c, "UniversBold14", &text_of(strings, "IDGS_TPFRONTENDTEXT01_AVAILABLE_SHIPS"), 505.0, 215.0, 311.0, true, Color::WHITE);
    let list = sk.human().map(|h| offered(lib, h.race)).unwrap_or_default();
    let left = sk.points_left(lib);
    for (row, &ci) in list.iter().enumerate().skip(sk.scroll).take(SHIP_ROWS) {
        let y = 338.0 + (row - sk.scroll) as f32 * 19.0;
        // Point cost right-aligned; hulls the points left cannot pay for are dimmed (retail shows neither: PROVISIONAL). Not retail:
        // a dimmed hull says how many more points it needs.
        let cost = lib.classes[ci].points;
        let grey = i64::from(cost) > left;
        let need = grey.then(|| format!("need {}", i64::from(cost) - left));
        list_row_cost(
            ctx,
            c,
            [505.0, y, 215.0, 19.0],
            &class_name(lib, ci, strings),
            (None, need.as_deref(), Some(&cost.to_string())),
            sk.ship_chosen && row == sk.ship_pick,
            grey,
            Action::PickShip(row),
        );
    }
    scrollbar(ctx, c, [735.0, 330.0, 759.0, 497.0], ScrollKind::Ships, list.len(), SHIP_ROWS, sk.scroll);
}

/// Fleet Select: the assembled fleet on the slot bar (`fleet_bar`); the picked entry is the one Drop removes.
fn fleet_list(ctx: &Ctx, c: &mut ChildSpawnerCommands, sk: &Skirmish, lib: &Library) {
    let fleet = sk.human().map(|h| h.fleet.as_slice()).unwrap_or_default();
    // `Class::icon` falls back to the class name, so a mod ship's generated art (shipart.rs) shows like a retail icon.
    let icons: Vec<_> = fleet.iter().map(|n| lib.classes.iter().find(|cl| &cl.name == n).map(|cl| cl.icon("ShipBar"))).collect();
    let icons: Vec<_> = icons.iter().map(Option::as_deref).collect();
    fleet_bar(ctx, c, (sk.slot_scroll, sk.fleet_size), &icons, None, Action::SlotScroll, Action::PickFleet);
    // Not retail: each ship's hull cost along the bottom of its slot (the bar's frame ends just under the slots).
    for (k, name) in fleet.iter().enumerate().skip(sk.slot_scroll).take(crate::menu::SLOT_BAR) {
        if let Some(cl) = lib.classes.iter().find(|cl| &cl.name == name) {
            ctx.text(c, "Univers10", &cl.points.to_string(), 75.0 + (k - sk.slot_scroll) as f32 * 65.0, 60.0, 543.0, true, GOLD);
        }
    }
}

/// A class's displayable name ('Displayable Shipname String ID'), else its WOT name tidied up.
pub(super) fn class_name(lib: &Library, ci: usize, strings: &Value) -> String {
    let cl = &lib.classes[ci];
    crate::menu::shown_ship_name(&cl.name, cl.display_name.as_deref(), strings)
}

/// Ship Information for the picked hull (`info_panel`): seven stat lines and the point cost, as retail.
fn ship_info(ctx: &Ctx, c: &mut ChildSpawnerCommands, _rect: [f32; 4], sk: &Skirmish, lib: &Library, strings: &Value) {
    let Some(ci) = sk.shown_class(lib) else { return };
    let s = |id: &str| text_of(strings, id);
    let st = crate::menu::ship_stats(lib, ci);
    let rows = [
        (s("IDGS_TPFRONTENDTEXT_SHIP_HITPOINTS"), st.hit_points.to_string()),
        (s("IDGS_TPFRONTENDTEXT_MAX_SPEED"), format!("{} km/h", st.max_speed_kmh)),
        (s("IDGS_TPFRONTENDTEXT_MANEUVERABILITY"), s(st.turning)),
        (s("IDGS_TPFRONTENDTEXT_CREW"), st.crew.to_string()),
        (s("IDGS_TPFRONTENDTEXT_SHIP_MOUNTS_HEAVY"), st.heavy.to_string()),
        (s("IDGS_TPFRONTENDTEXT_SHIP_MOUNTS_MEDIUM"), st.medium.to_string()),
        (s("IDGS_TPFRONTENDTEXT_SHIP_MOUNTS_LIGHT"), st.light.to_string()),
    ];
    let cost = [s("IDGS_TPFRONTENDTEXT02_POINT_COST01"), s("IDGS_TPFRONTENDTEXT02_POINT_COST02")];
    info_panel(ctx, c, &class_name(lib, ci, strings), Some(&lib.classes[ci].icon("ShipBar")), Some(st.points), &rows, cost.each_ref().map(String::as_str));
    // A refused Add (PROVISIONAL: retail only greys the button) says why under the stats.
    if let Some(e) = sk.error {
        ctx.text(c, BODY_FONT, strings[e].as_str().unwrap_or(e), 496.0, 270.0, 292.0, true, Color::srgb(1.0, 0.4, 0.3));
    }
}

#[cfg(test)]
mod frame_tests {
    use super::dialog_frame;

    #[test]
    fn dialog_frame_matches_the_measured_in_game_menu() {
        let [x, y, w, h] = dialog_frame([101.0, 185.0, 586.0, 427.0]);
        assert!((x - 73.5).abs() < 0.5 && y == 185.0 && (w - 653.0).abs() < 0.5 && (h - 256.0).abs() < 0.5);
    }
}

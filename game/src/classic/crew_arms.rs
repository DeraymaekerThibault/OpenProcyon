//! Retail Crew Select / Arms Selection screens over the shared outfitting model (`crew_arms::FitView`), laid out as measured on
//! original screenshots: the fleet-assembly backdrop, Ships / Crew / Arms tabs, the slot bar, crew posts around the ship outline or
//! the weapon mounts on it, stat bars, and the crew or weapon list. Falls back to a plain list when the model has no `fit`.
use super::widgets::{
    ARMS_COLUMNS, Ctx, GOLD, PanelKind, arrow, canvas, canvas_scale, dropdown, fleet_bar, full_screen, info_panel, list_row, list_row_cost, pad, panel, piece, pulldown_cell,
    scrollbar, selected_tab, size_of, stretched_window, victory_points, wrapped,
};
use crate::combat::Library;
use crate::crew_arms::{Action, CrewSet, FitView, SORTS, ScreenModel};
use crate::menu::{Action as MenuAction, ScrollKind, strings, text_of};
use crate::sprites::{BODY_FONT, Fonts, HudData, offset};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use serde_json::Value;

#[derive(Component)]
struct Root;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (build.after(CrewSet), follow_cursor.after(build)));
}

/// What a drag carries, drawn under the cursor (portrait of the crew member or icon of the weapon).
#[derive(Component)]
struct Ghost;

fn follow_cursor(window: Single<&Window, With<PrimaryWindow>>, mut ghosts: Query<&mut Node, With<Ghost>>) {
    let Some(at) = window.cursor_position() else { return };
    for mut node in &mut ghosts {
        let half = FACE * 0.5 * canvas_scale(&window);
        (node.left, node.top) = (Val::Px(at.x - half), Val::Px(at.y - half));
    }
}

/// Origin of the weapon-panel layout on this screen: every mount measured on the original sits at
/// `WeaponBar_SlotOffset_From_TopLeft_NN` from here.
const PANEL: Vec2 = Vec2::new(286.5, 116.5);
/// Crew portrait size (reference units).
const FACE: f32 = 30.0;

#[allow(deprecated)] // Interaction, see pointer.rs
fn build(
    mut commands: Commands,
    model: Res<ScreenModel>,
    old: Query<Entity, With<Root>>,
    assets: Res<AssetServer>,
    hud: Option<Res<HudData>>,
    fonts: Option<Res<Fonts>>,
    lib: Res<Library>,
    sk: Res<crate::menu::Skirmish>,
    mut shown: Local<Option<crate::menu::ProfileDialog>>,
    window: Single<&Window, With<PrimaryWindow>>,
) {
    // The profile dialog lives in the skirmish state, which changes every frame here (the picked ship is written back): compare it.
    let dialog_changed = *shown != sk.profile;
    if !model.is_changed() && !dialog_changed && (model.open == !old.is_empty()) {
        return;
    }
    *shown = sk.profile.clone();
    for root in &old {
        commands.entity(root).despawn();
    }
    if !model.open {
        return;
    }
    let (Some(hud), Some(fonts), Some(fit)) = (hud, fonts, model.fit.as_ref()) else {
        plain(&mut commands, &model);
        return;
    };
    let (canvas, scale) = canvas(&window);
    let ctx = Ctx { assets: &assets, hud: &hud, fonts: &fonts, scale, theme: crate::theme::Theme::current(), pad: pad(&window, scale) };
    let strings = strings();
    let s = |id: &str| text_of(strings, id);
    commands.spawn((Root, crate::Scenario, Interaction::None, crate::panels::Solid, full_screen(), BackgroundColor(Color::BLACK), GlobalZIndex(180))).with_children(|root| {
        root.spawn(canvas).with_children(|c| {
            super::widgets::ship_screen_backdrop(&ctx, c);
            // Tabs: Ships goes back to the fleet screen; the current tab is the green selected button.
            ctx.text_button(c, [46.0, 45.0, 172.0, 83.0], &s("IDGS_TPFRONTENDTEXT_SCREENS_SHIPS"), "BlackChancery16", Action::Close);
            for (arms, rect, id) in
                [(false, [177.0, 45.0, 303.0, 83.0], "IDGS_TPFRONTENDTEXT_SCREENS_CREW"), (true, [308.0, 45.0, 434.0, 83.0], "IDGS_TPFRONTENDTEXT_SCREENS_ARMS")]
            {
                if arms == fit.arms {
                    selected_tab(&ctx, c, rect, &s(id), "BlackChancery16");
                } else {
                    ctx.text_button(c, rect, &s(id), "BlackChancery16", Action::Tab);
                }
            }
            let (load, save) = if fit.arms {
                ("IDGS_TPFRONTENDTEXT_SCREENS_LOAD_ARMS", "IDGS_TPFRONTENDTEXT_SCREENS_SAVE_ARMS")
            } else {
                ("IDGS_TPFRONTENDTEXT_SCREENS_LOAD_CREW", "IDGS_TPFRONTENDTEXT_SCREENS_SAVE_CREW")
            };
            let kind = if fit.arms { crate::profiles::Kind::Arms } else { crate::profiles::Kind::Crew };
            ctx.button(c, [502.0, 45.0, 628.0, 83.0], &s(load), "BlackChancery16", (!fit.fleet.is_empty()).then_some(MenuAction::OpenProfile(kind, false)));
            ctx.button(c, [634.0, 45.0, 759.0, 83.0], &s(save), "BlackChancery16", (!fit.fleet.is_empty()).then_some(MenuAction::OpenProfile(kind, true)));
            victory_points(&ctx, c, [488.0, 79.0, 772.0, 109.0], &format!("{} : ", s("IDGS_TPFRONTENDTEXT01_CURRENT_VICTORY_POINTS")), fit.points);
            slot_bar(&ctx, c, fit, &lib);
            if fit.arms {
                arms(&ctx, c, fit, &lib, strings);
            } else {
                crew(&ctx, c, fit, &lib, strings);
            }
            ctx.button(c, [168.0, 427.0, 320.0, 465.0], &s("IDGS_TPFRONTENDTEXT_SCREENS_AUTO_ASSIGN"), "BlackChancery16", fit.auto_assign.then_some(Action::AutoAssign));
            // Not retail: Fit All, where the Crew tab has Drop: what a shift-click on a weapon does, as a button.
            if let Some(all) = fit.fit_all.clone().filter(|_| fit.arms) {
                ctx.text_button(c, [60.0, 427.0, 158.0, 465.0], "Fit All", "BlackChancery16", all);
            }
            list(&ctx, c, fit, strings);
            // Next arrow: back to the ships.
            arrow(&ctx, c, [590.0, 510.0, 670.0, 590.0], true, Action::Close);
            super::menu::profile_dialog(&ctx, c, &sk, &lib, strings);
        });
        if let Some(icon) = &fit.carrying
            && let Some(e) = piece(&ctx, root, icon, [0.0, 0.0, FACE, FACE])
        {
            root.commands().entity(e).insert((Ghost, GlobalZIndex(181)));
        }
    });
}

/// The fleet slot bar as on the Ships screen: five framed slots with the ships' bar icons; clicking one outfits that ship.
/// PROVISIONAL: the ship being outfitted is marked by a gold tint over its slot.
fn slot_bar(ctx: &Ctx, c: &mut ChildSpawnerCommands, fit: &FitView, lib: &Library) {
    let icons: Vec<_> = fit.fleet.iter().map(|&ci| lib.classes[ci].icon("ShipBar")).collect();
    let icons: Vec<_> = icons.iter().map(|i| Some(i.as_str())).collect();
    fleet_bar(ctx, c, (fit.slot_scroll, fit.limit), &icons, Some(fit.ship), Action::Slots, Action::SelectShip);
}

/// A crew portrait: the named crew member's portrait, else the race's generic crew face; clicking selects the post's role.
#[allow(deprecated)] // Interaction, see pointer.rs
fn face(ctx: &Ctx, c: &mut ChildSpawnerCommands, centre: Vec2, size: f32, slot: &Option<(String, String)>, race: &str, (role, idx): (usize, usize)) {
    let action = if slot.is_some() { Action::PostFace(role, idx) } else { Action::SelectPost(role) };
    let mut b = c.spawn((Interaction::None, action, ctx.node(centre.x - size / 2.0, centre.y - size / 2.0, size, size)));
    b.with_children(|c| {
        let generic = format!("CrewFace_{race}_0");
        let name = slot.as_ref().map(|(_, p)| p.as_str()).filter(|p| size_of(p).is_some()).unwrap_or(&generic);
        piece(ctx, c, name, [0.0, 0.0, size, size]);
    });
}

/// The left edge of the crew rows (a portrait's left side) and their width: the measured seven 31-unit seats from x 46, short of
/// the ship outline.
const ROW_LEFT: f32 = 46.0;
const ROW_WIDTH: f32 = 7.0 * PITCH;
/// The first row label's y, and the lowest a portrait may reach: above the stat-bar labels at y 387.
const ROWS_TOP: f32 = 167.0;
const ROWS_BOTTOM: f32 = 383.0;
/// The measured seat pitch, a label's y to the top of its first portrait row, and the space under a group before the next label.
const PITCH: f32 = 31.0;
const LABEL_TO_FACE: f32 = 14.5;
const GAP: f32 = 15.5;
/// Not retail: label to portraits in the stacked rows, well under `GAP` so each label reads as its own row's.
const STACK_LABEL_TO_FACE: f32 = 9.5;

/// One labelled group of portraits in the crew rows: the post `role`, seats `first..first + centres.len()`, and the portraits' size.
#[derive(Debug, Clone, PartialEq)]
struct Group {
    role: usize,
    first: usize,
    label_y: f32,
    centres: Vec<Vec2>,
    size: f32,
}

/// Lays out the crew rows for `groups` of (role, first seat, seats). Engineers, Riggers and Fighters of at most seven seats each
/// keep the measured retail rows (labels at y 167, 228, 288, whether or not the ship has the post). Not retail: any other mix
/// (a post with more than seven seats, a single-seat post with several seats, gunners beyond the ship's banks) stacks the groups
/// from y 167, wrapping each onto as many rows as it needs; when that runs past the stat bars the portraits shrink (more fit
/// on a row) until everything fits, and only then do the gaps between groups close. Past 0.4 of the full size (only a mod with absurd crews gets there)
/// the smallest layout is used even if it runs into the stat bars.
fn crew_rows(groups: &[(usize, usize, usize)]) -> Vec<Group> {
    let place = |role, first, label_y: f32, n: usize, (size, pitch, cols): (f32, f32, usize), to_face: f32| Group {
        role,
        first,
        label_y,
        centres: (0..n).map(|i| Vec2::new(ROW_LEFT + pitch * (i % cols) as f32, label_y + to_face + pitch * (i / cols) as f32) + size / 2.0).collect(),
        size,
    };
    let retail = |role| match role {
        4 => Some(167.0),
        5 => Some(228.0),
        6 => Some(288.0),
        _ => None,
    };
    if groups.iter().all(|&(role, first, n)| first == 0 && n <= 7 && retail(role).is_some()) {
        return groups.iter().map(|&(role, first, n)| place(role, first, retail(role).unwrap_or(ROWS_TOP), n, (FACE, PITCH, 7), LABEL_TO_FACE)).collect();
    }
    let mut out = vec![];
    // Portraits shrink before the gaps close: with a gap smaller than STACK_LABEL_TO_FACE a label reads as the row above's.
    for gap in [GAP, 4.0] {
        for scale in [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.4] {
            let pitch = PITCH * scale;
            let cols = ((ROW_WIDTH / pitch + 1e-3).floor() as usize).max(1);
            let (mut y, mut bottom) = (ROWS_TOP, ROWS_TOP);
            out = groups
                .iter()
                .map(|&(role, first, n)| {
                    let g = place(role, first, y, n, (FACE * scale, pitch, cols), STACK_LABEL_TO_FACE);
                    bottom = y + STACK_LABEL_TO_FACE + pitch * n.div_ceil(cols) as f32;
                    y = bottom + gap;
                    g
                })
                .collect();
            if bottom <= ROWS_BOTTOM {
                return out;
            }
        }
    }
    out
}

/// Crew Select as measured: Captain / First Mate and Spotter / Helmsman pairs with their labels, rows of Engineers, Riggers and
/// Fighters, Gunners around the ship outline at the gun-bank slots, and the four stat bars. The selected role's label is gold.
fn crew(ctx: &Ctx, c: &mut ChildSpawnerCommands, fit: &FitView, lib: &Library, strings: &Value) {
    let s = |id: &str| text_of(strings, id);
    let tint = |role: usize| if fit.post == role { GOLD } else { Color::WHITE };
    let post = |role: usize| fit.posts.get(role).and_then(|p| p.first()).cloned().flatten();
    let has = |role: usize| fit.posts.get(role).is_some_and(|p| !p.is_empty());
    // Single-seat posts in their measured pairs: (role, label, label x, portrait x, row y). A post with more seats goes to the rows.
    let seats = |role: usize| fit.posts.get(role).map_or(0, Vec::len);
    let mut groups = vec![];
    for (role, id, lx, px, y) in [
        (1, "IDGS_TPFRONTENDTEXT02_CREW_POSITION_CAPTAIN", 45.0, 113.0, 105.0),
        (2, "IDGS_TPFRONTENDTEXT02_CREW_POSITION_FIRSTMATE", 165.0, 145.0, 105.0),
        (7, "IDGS_TPFRONTENDTEXT02_CREW_POSITION_SPOTTER", 45.0, 113.0, 138.0),
        (3, "IDGS_TPFRONTENDTEXT02_CREW_POSITION_NAVIGATOR", 165.0, 145.0, 138.0),
    ] {
        if seats(role) > 1 {
            groups.push((role, 0, seats(role)));
        } else if has(role) {
            ctx.text(c, "Univers10", &s(id), lx, 90.0, y - 3.0, false, tint(role));
            face(ctx, c, Vec2::new(px, y), FACE, &post(role), &fit.race, (role, 0));
        }
    }
    // Gunners: the ship outline with a portrait at each gun bank's slot; seats beyond the banks go to the rows.
    // Not retail: a post of several seats says how many hold named crew ("Gunners 4/11").
    let counted = |role: usize, id: &str| match fit.posts.get(role).filter(|p| p.len() > 1) {
        Some(p) => format!("{} {}/{}", s(id), p.iter().flatten().count(), p.len()),
        None => s(id),
    };
    ctx.text(c, "Univers10", &counted(0, "IDGS_TPFRONTENDTEXT03_GUNNERS"), 300.0, 120.0, 112.0, true, tint(0));
    outline(ctx, c, fit, lib);
    let gunners = fit.posts.first().map(Vec::as_slice).unwrap_or_default();
    for (k, ((bank, _), slot)) in fit.banks.iter().zip(gunners).enumerate() {
        face(ctx, c, slot_centre(ctx, *bank), FACE, slot, &fit.race, (0, k));
    }
    // Rows of Engineers, Riggers and Fighters, then any post that did not fit its place above.
    groups.extend([4, 5, 6].into_iter().filter(|&r| has(r)).map(|r| (r, 0, seats(r))));
    if gunners.len() > fit.banks.len() {
        groups.push((0, fit.banks.len(), gunners.len() - fit.banks.len()));
    }
    let label = |role: usize| match role {
        0 => "IDGS_TPFRONTENDTEXT03_GUNNERS",
        1 => "IDGS_TPFRONTENDTEXT02_CREW_POSITION_CAPTAIN",
        2 => "IDGS_TPFRONTENDTEXT02_CREW_POSITION_FIRSTMATE",
        3 => "IDGS_TPFRONTENDTEXT02_CREW_POSITION_NAVIGATOR",
        4 => "IDGS_TPFRONTENDTEXT03_ENGINEERS",
        5 => "IDGS_TPFRONTENDTEXT03_RIGGERS",
        6 => "IDGS_TPFRONTENDTEXT03_FIGHTERS",
        _ => "IDGS_TPFRONTENDTEXT02_CREW_POSITION_SPOTTER",
    };
    for g in crew_rows(&groups) {
        ctx.text(c, "Univers10", &counted(g.role, label(g.role)), 45.0, 160.0, g.label_y, false, tint(g.role));
        for (i, centre) in g.centres.iter().enumerate() {
            face(ctx, c, *centre, g.size, &fit.posts[g.role][g.first + i], &fit.race, (g.role, g.first + i));
        }
    }
    // Stat bars: label at y 387, the retail bar below, filled red to green with the value.
    for (k, id) in ["MANEUVERABILITY", "SPEED", "REPAIR_RATE", "STRENGTH"].iter().enumerate() {
        let cx = 95.0 + k as f32 * 100.0;
        ctx.text(c, "Univers10", &s(&format!("IDGS_TPFRONTENDTEXT01_STATBAR_LABEL_{id}")), cx - 50.0, 100.0, 387.0, true, Color::WHITE);
        let v = fit.bars[k].clamp(0.0, 1.0);
        let (l, r) = (cx - 39.0, cx + 39.0);
        panel(ctx, c, [l, 401.0, r, 418.0], PanelKind::Stat);
        let fill = Node { border_radius: BorderRadius::all(Val::Px(4.0 * ctx.scale)), ..ctx.node(l + 4.0, 404.0, (r - l - 8.0) * v, 11.0) };
        c.spawn((fill, BackgroundColor(Color::srgb(1.0 - v, 0.3 + 0.6 * v, 0.1))));
        // Not retail: the value on the bar, on the crew's 0-10 skill scale.
        ctx.text(c, "Univers10", &format!("{:.1}", v * 10.0), l, r - l, 409.5, true, Color::WHITE);
    }
    // Drop sends the selected post's last named crew member back to the roster.
    ctx.button(c, [60.0, 427.0, 158.0, 465.0], &s("IDGS_TPFRONTENDTEXT_SCREENS_DROP"), "BlackChancery16", fit.can_drop.then_some(Action::Drop));
}

/// The ship's weapon-bar outline at the panel origin.
fn outline(ctx: &Ctx, c: &mut ChildSpawnerCommands, fit: &FitView, lib: &Library) {
    let Some(&ci) = fit.fleet.get(fit.ship) else { return };
    let name = lib.classes[ci].icon("WeaponBar");
    if let Some(r) = size_of(&name) {
        let at = PANEL + offset(ctx.hud, "WEAPONBAR_SHIPICON_OFFSET_FROM_TOPLEFT");
        piece(ctx, c, &name, [at.x, at.y, at.x + r.x, at.y + r.y]);
    }
}

/// Centre of a gun bank's icon on this screen (31-unit icons, `Offset_WeaponBar_GunIcon` inside the slot).
fn slot_centre(ctx: &Ctx, bank: usize) -> Vec2 {
    PANEL + offset(ctx.hud, &format!("WeaponBar_SlotOffset_From_TopLeft_{bank:02}")) + offset(ctx.hud, "Offset_WeaponBar_GunIcon") + Vec2::splat(15.5)
}

/// Arms Selection as measured: the help text in a framed box, the ship outline with each selectable bank's gun icon in its frame;
/// clicking a mount selects it (gold frame) and the list on the right then offers the compatible weapons.
#[allow(deprecated)] // Interaction, see pointer.rs
fn arms(ctx: &Ctx, c: &mut ChildSpawnerCommands, fit: &FitView, lib: &Library, strings: &Value) {
    stretched_window(ctx, c, [52.0, 150.0, 253.0, 307.0]);
    let text = if fit.message.is_empty() { text_of(strings, "IDGS_TPFRONTENDTEXT02_WEAPON_UPGRADE_INFO") } else { fit.message.clone() };
    wrapped(ctx, c, BODY_FONT, &text, [63.0, 165.0, 245.0, 300.0]);
    // Not retail: the selected bank under the help box (number, mount size, gun, and the carried gun it would get).
    wrapped(ctx, c, BODY_FONT, &fit.bank_note, [56.0, 318.0, 250.0, 376.0]);
    outline(ctx, c, fit, lib);
    for (i, (bank, gun)) in fit.banks.iter().enumerate() {
        let at = slot_centre(ctx, *bank) - Vec2::splat(15.5);
        let mut b = c.spawn((Interaction::None, Action::SelectPost(i), ctx.node(at.x, at.y, 31.0, 31.0)));
        b.with_children(|c| {
            piece(ctx, c, "WeaponBar_GunBankCanHitTarget", [0.0, 0.0, 31.0, 31.0]);
            piece(ctx, c, &crate::combat::gun_icon(lib, gun), [0.0, 0.0, 31.0, 31.0]);
            if i == fit.post {
                let mut ring = ctx.node(-2.0, -2.0, 35.0, 35.0);
                ring.border = UiRect::all(Val::Px(2.0 * ctx.scale));
                c.spawn((ring, BorderColor::all(GOLD)));
            }
        });
    }
}

/// The right-hand panel: info lines in the box at the top, then 'Sort By:' (crew) or 'Available Weapons' (arms) over Univers12
/// rows 19.5 apart from y 346 and the retail scrollbar; clicking a row assigns that crew member or equips that weapon.
fn list(ctx: &Ctx, c: &mut ChildSpawnerCommands, fit: &FitView, strings: &Value) {
    if let Some(d) = &fit.detail {
        let cost = ["IDGS_TPFRONTENDTEXT02_POINT_COST01", "IDGS_TPFRONTENDTEXT02_POINT_COST02"].map(|id| text_of(strings, id));
        info_panel(ctx, c, &d.title, Some(&d.icon), d.cost, &d.lines, cost.each_ref().map(String::as_str));
    }
    if fit.arms {
        ctx.text(c, "UniversBold14", &text_of(strings, "IDGS_TPFRONTENDTEXT01_AVAILABLE_WEAPONS"), 505.0, 215.0, 311.0, true, Color::WHITE);
        // Not retail: the weapon table's column titles over the list's columns.
        if fit.rows.iter().any(|r| !r.extra.is_empty()) {
            for (title, end) in ["Range", "Dmg", "Cost"].into_iter().zip(ARMS_COLUMNS) {
                ctx.text_end(c, "Univers10", title, 505.0, 215.0 - end, 327.0, Color::srgb(0.6, 0.64, 0.7));
            }
        }
    } else {
        let sort = format!("{} {}", text_of(strings, "IDGS_TPFRONTENDTEXT01_SORT_BY"), fit.sort);
        pulldown_cell(ctx, c, [520.0, 297.0, 710.0, 326.0], &sort, fit.sort_open, Some(Action::Sort), true);
    }
    const ROWS: usize = 8;
    for (row, (label, action)) in fit.list.iter().enumerate().skip(fit.scroll).take(ROWS) {
        let y = 336.25 + (row - fit.scroll) as f32 * 19.5;
        // Rows with columns (the crew roster: skill rating and price) dim when the points left cannot pay.
        match fit.rows.get(row) {
            Some(r) => list_row_cost(
                ctx,
                c,
                [505.0, y, 215.0, 19.5],
                label,
                ((!r.extra.is_empty()).then_some(r.extra.as_str()), (!r.value.is_empty()).then_some(r.value.as_str()), Some(r.price.as_str())),
                fit.picked == Some(row),
                r.grey,
                action.clone(),
            ),
            None => list_row(ctx, c, [505.0, y, 215.0, 19.5], label, fit.picked == Some(row), action.clone()),
        }
    }
    scrollbar(ctx, c, [735.0, 330.0, 759.0, 497.0], ScrollKind::Crew, fit.list.len(), ROWS, fit.scroll);
    if fit.sort_open {
        // The entries hang under the box 25 apart (measured with the retail driver).
        let entries = SORTS.iter().enumerate().map(|(k, f)| (f.to_string(), Action::SortBy(k))).collect();
        dropdown(ctx, c, Action::Sort, [520.0, 339.0 - 12.5, 190.0, 25.0], entries, None);
    }
}

/// The plain presentation (no retail view data): title, details, navigation and rows as text buttons.
#[allow(deprecated)] // Interaction, see pointer.rs
fn plain(commands: &mut Commands, model: &ScreenModel) {
    commands
        .spawn((
            Root,
            crate::Scenario,
            Interaction::None,
            crate::panels::Solid,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), padding: UiRect::all(Val::Percent(5.0)), ..default() },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.8)),
            GlobalZIndex(180),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    padding: UiRect::all(Val::Px(12.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.02, 0.04, 0.1)),
            ))
            .with_children(|card| {
                card.spawn((Text::new(&model.title), TextFont { font_size: FontSize::Px(20.0), ..default() }, TextColor(Color::srgb(1.0, 0.92, 0.75))));
                card.spawn((Text::new(&model.detail), TextFont { font_size: FontSize::Px(14.0), ..default() }, TextColor(Color::WHITE)));
                for (label, action) in model.navigation.iter().chain(&model.rows) {
                    card.spawn((action.clone(), Interaction::None, Node { padding: UiRect::all(Val::Px(6.0)), ..default() }, BackgroundColor(Color::srgb(0.07, 0.12, 0.23))))
                        .with_children(|b| {
                            b.spawn((Text::new(label), TextFont { font_size: FontSize::Px(14.0), ..default() }, TextColor(Color::WHITE)));
                        });
                }
                card.spawn((Text::new(&model.message), TextFont { font_size: FontSize::Px(14.0), ..default() }, TextColor(Color::srgb(1.0, 0.8, 0.35))));
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every portrait inside the rows' box, and no two portraits or a portrait and another group's label overlapping.
    fn check(groups: &[(usize, usize, usize)]) -> Vec<Group> {
        let out = crew_rows(groups);
        assert_eq!(out.iter().map(|g| (g.role, g.first, g.centres.len())).collect::<Vec<_>>(), groups.to_vec(), "every seat is placed");
        let boxes: Vec<_> = out.iter().flat_map(|g| g.centres.iter().map(move |c| (*c, g.size))).collect();
        for &(c, size) in &boxes {
            assert!(c.x - size / 2.0 >= ROW_LEFT - 0.01 && c.x + size / 2.0 <= ROW_LEFT + ROW_WIDTH + 0.01, "x {c} in the rows");
            assert!(c.y + size / 2.0 <= ROWS_BOTTOM + 0.01, "y {c} above the stat bars ({groups:?})");
        }
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                assert!((a.0.x - b.0.x).abs() >= a.1 - 0.01 || (a.0.y - b.0.y).abs() >= a.1 - 0.01, "{a:?} and {b:?} overlap");
            }
        }
        for g in &out {
            for other in out.iter().filter(|o| o.label_y > g.label_y) {
                assert!(g.centres.iter().all(|c| c.y + g.size / 2.0 <= other.label_y + 0.01), "{g:?} runs into the next label");
            }
        }
        out
    }

    #[test]
    fn retail_rows_keep_their_measured_places() {
        let out = check(&[(4, 0, 3), (5, 0, 2), (6, 0, 7)]);
        assert_eq!(out.iter().map(|g| g.label_y).collect::<Vec<_>>(), [167.0, 228.0, 288.0]);
        assert_eq!(out[2].centres[0], Vec2::new(61.0, 317.5));
        assert_eq!(out[2].centres[6], Vec2::new(61.0 + 6.0 * 31.0, 317.5));
        // A ship without engineers keeps riggers and fighters where they were.
        assert_eq!(check(&[(5, 0, 2), (6, 0, 4)]).iter().map(|g| g.label_y).collect::<Vec<_>>(), [228.0, 288.0]);
    }

    #[test]
    fn a_post_past_seven_seats_wraps_at_full_size() {
        for n in 8..=14 {
            let out = check(&[(4, 0, 4), (5, 0, 3), (6, 0, n)]);
            assert!(out.iter().all(|g| g.size == FACE), "{n} fighters fit without shrinking");
            assert_eq!(out[2].centres[7].x, 61.0, "the eighth fighter starts a second row");
        }
        // Two large posts at once: the gaps close, still at full size.
        assert!(check(&[(4, 0, 4), (5, 0, 12), (6, 0, 12)]).iter().all(|g| g.size == FACE));
        // Three posts of two rows each need 238 px against 216: the portraits shrink to 0.8, eight to a row.
        let out = check(&[(4, 0, 9), (5, 0, 12), (6, 0, 12)]);
        assert!(out.iter().all(|g| (g.size - 0.8 * FACE).abs() < 1e-3));
    }

    #[test]
    fn every_post_with_extra_seats_fits_by_shrinking() {
        // Two navigators, a second captain, gunners beyond the banks and large rows: everything placed, nothing overlaps.
        check(&[(1, 0, 2), (3, 0, 2), (4, 0, 10), (5, 0, 12), (6, 0, 12), (0, 6, 4)]);
        let out = check(&[(1, 0, 2), (2, 0, 2), (4, 0, 8), (5, 0, 8), (6, 0, 12)]);
        assert!(out[0].size < FACE);
    }
}

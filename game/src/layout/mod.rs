//! Data-drawn HUD (Not retail: the layout format, docs/hud-layout.md; the retail layout is a file in it): this view builds the HUD
//! from `data/hud/layout.json` in the overlay, the parts it leaves out taken from the retail layout `content/` ships
//! (`data/hud/retail.json`). The file's format and binding names are shared code (`hud_layout.rs`); every binding is resolved once, when a widget is built, so nothing here looks a name up per frame.
//! Views only draw: every button is tagged with the shared marker of its action (`PauseButton`, `FleetButton`, `GunButton`,
//! `EngineTab`, ...), so clicks go through the same shared systems as the classic HUD, and every value is read from shared state.
mod boarding;
mod chat;
mod labels;
mod map;
mod messages;
mod pointer;
/// The pointer's test helpers, for the tests across views in `main.rs`.
#[cfg(test)]
pub(crate) use pointer::{seen as pointer_seen, test_app as pointer_app};
mod ring;
mod target;

use std::sync::Arc;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::ui::{BorderGradient, BoxShadow, FocusPolicy, ShadowStyle};

use crate::combat::{self, BankState, GunStates, Health};
use crate::hud_layout::{self as hl, Action, Cond, Flag, Layout, List, Paint, Pair, Picture, REF_H, Radius, Retail, Scope, Shadows, Source, Style, Template, Tint, UNIT_H, Widget};
use crate::panels::{FleetRow, HudRoot, HudSet, Solid};
use crate::ship::Formation;
use crate::{EngineOrder, Library, PlayerShip, Ship};

pub fn plugin(app: &mut App) {
    let Some(layout) = load() else { return };
    // The classic objective indicator stays hidden under a layout's ring.
    if layout.world.ring.is_some() {
        app.insert_resource(crate::panels::LayoutRing);
    }
    if let Some(course) = &layout.world.course {
        app.insert_resource(crate::course::CourseLook::from_json(course));
    }
    if let Some(menu) = &layout.pointer.menu {
        app.insert_resource(crate::options_menu::MenuGeometry(menu.clone()));
    }
    app.insert_resource(Loaded(Arc::new(layout))).init_resource::<Snap>().add_systems(
        Update,
        (
            build.before(HudSet).after(crate::sprites::choose_skin),
            (
                snapshot,
                labels::spawn,
                boarding::spawn,
                target::spawn,
                pointer::menu,
                map::open,
                chat::build,
                chat::lines,
                messages::build,
                apply,
                gauges,
                texts,
                images,
                paths,
                tints,
                sprite_art,
                blips,
            )
                .chain()
                .after(HudSet),
            (labels::place, boarding::place, target::place, map::chart).after(crate::camera).after(apply),
            map::reveal.after(map::chart).after(images),
            fit.after(images).after(paths),
            scroll.after(apply),
            ring::update.after(crate::camera).before(crate::sky).in_set(crate::battle::BattleActive).run_if(resource_exists::<crate::panels::LayoutRing>),
        )
            .run_if(in_state(crate::menu::Screen::Battle)),
    );
    app.add_systems(PostUpdate, pointer::cursor.before(bevy::ui::UiSystems::Prepare));
}

#[derive(Resource)]
struct Loaded(Arc<Layout>);

/// The overlay's layout with the parts it leaves out taken from the retail file (`content/`'s `data/hud/retail.json`), with every
/// problem `hud_layout::check` finds in it logged (the same list `--check-mod` prints).
fn load() -> Option<Layout> {
    let path = hl::path(crate::assets_dir());
    let retail = crate::data::try_json(&crate::assets_dir().join(hl::RETAIL));
    let doc = match (crate::data::try_json(&path), retail.clone()) {
        (Some(mut doc), Some(retail)) => {
            hl::fill_parts(&mut doc, &retail);
            doc
        }
        (doc, retail) => doc.or(retail)?,
    };
    let report = hl::check(&doc);
    for p in &report.problems {
        let at = p.at.dotted();
        if p.error {
            warn!("HUD layout {} {at}: {}", path.display(), p.message);
        } else {
            info!("HUD layout {} {at}: {}", path.display(), p.message);
        }
    }
    match serde_json::from_value::<Layout>(doc) {
        Ok(l) => Some(l),
        // A layout that does not load falls back to the retail one: nothing else draws the HUD.
        Err(e) => {
            let retail = retail.and_then(|r| serde_json::from_value::<Layout>(r).ok());
            let drawn = if retail.is_some() { "the retail layout is drawn" } else { "no HUD is drawn" };
            error!("HUD layout {}: {e}; {drawn}", path.display());
            retail
        }
    }
}

// ---- what the widgets read, gathered once a frame --------------------------------------------------------------------------

#[derive(Clone, Default)]
struct GunSnap {
    /// The bank's number on its class.
    bank: usize,
    /// Its button is under the mouse (hovered or pressed).
    hover: bool,
    state: Option<BankState>,
    recharge: f32,
    armed: bool,
    volley: bool,
    detonate: bool,
    icon: String,
}

/// Everything a binding can name, this frame.
#[derive(Resource, Default)]
struct Snap {
    paused: bool,
    cinematic: bool,
    weapons_shown: bool,
    direct: bool,
    ships_open: bool,
    commands_open: bool,
    chat_open: bool,
    advanced: bool,
    speed_control: bool,
    speed_label: String,
    speaking: bool,
    head_open: f32,
    /// Game time in seconds (stops while paused): the clock of `fps` animations.
    clock: f32,
    /// Real time in seconds: the clock of `fps` animations with `clock: real` (the star map's).
    real_clock: f32,
    docking: bool,
    boarding: bool,
    auto_fire: bool,
    radar: bool,
    /// `panels::volley_pulse` now.
    pulse: f32,
    engine: EngineOrder,
    hull: f32,
    crew: f32,
    sail: f32,
    ship_name: String,
    ship_class: String,
    ship_icon: String,
    outline: String,
    portrait: Option<String>,
    guns: Vec<GunSnap>,
    fleet: Vec<FleetRow>,
    formation: Option<Formation>,
    cease_fire: bool,
    /// Every ship a label may stand on.
    ships: std::collections::HashMap<Entity, ShipSnap>,
    /// The star map's "Objectives:" text.
    map_objectives: Option<String>,
    /// The ship or animal the target mark stands on.
    target: Option<Entity>,
    /// The open options menu.
    menu: Option<MenuSnap>,
    /// The selected ship's name, and whether its name plate shows (a ship other than the command ship is selected).
    selected_name: String,
    selected_other: bool,
    /// The player's art set.
    skin: &'static str,
    /// The network match's battle notice, while it shows.
    notice: Option<String>,
    /// The battle's end line: its string id and its text, once the battle is decided.
    end_line: Option<(String, String)>,
    /// The battle is loading.
    loading: bool,
    /// The mission rules' full-screen picture.
    overlay: Option<String>,
    /// What the mission's (or the skirmish map's) script shows over the battle.
    mission: crate::rules::MissionScreen,
    /// The player list's rows (`alliance::Roster`), and whether alliances can change.
    players: Vec<PlayerRow>,
    players_changeable: bool,
    /// Every live boarding fight, by its boarder: the player's side's share of strength, and whether the player's side boards.
    fights: std::collections::HashMap<Entity, (f32, bool)>,
    /// The mission's journal, while it is open.
    journal: crate::menu::journal::Journal,
}

/// A row of the player list as the layout shows it.
#[derive(Clone, Default, PartialEq, Debug)]
struct PlayerRow {
    /// The lobby name, or the string table's "Computer".
    name: String,
    flag: usize,
    colour: Color,
    alive: bool,
    local: bool,
    allied: bool,
}

#[derive(Clone, Default)]
struct MenuSnap {
    /// `enemy`, `friendly` or `own`.
    kind: &'static str,
    /// Per slot: its key, whether it can be clicked and its retail icon.
    slots: Vec<(&'static str, bool, &'static str)>,
    hover: Option<usize>,
}

#[derive(Clone, Default)]
struct ShipSnap {
    name: String,
    health: f32,
    friendly: bool,
    player: bool,
    colour: Color,
}

/// The item a widget inside a `repeat` stands for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    /// Index into `Snap::guns`.
    Gun(usize),
    Fleet(usize),
    Engine(EngineOrder),
    Formation(Formation),
    /// A ship under a `world.labels` label.
    Ship(Entity),
    /// Whatever the target mark stands on.
    Target,
    /// A slot of the open options menu.
    Slot(usize),
    /// A row of the ship bar (`fleet_rows`).
    Row(usize),
    /// A row of the player list (`players`).
    Player(usize),
    /// A live boarding fight under `world.boarding`, by its boarder.
    Fight(Entity),
}

/// What `item.` names in a binding read under `item`.
fn scope(item: Option<Item>) -> Scope {
    match item {
        None => Scope::None,
        Some(Item::Gun(_)) => Scope::Gun,
        Some(Item::Fleet(_)) => Scope::Fleet,
        Some(Item::Engine(_)) => Scope::Engine,
        Some(Item::Formation(_)) => Scope::Formation,
        Some(Item::Ship(_) | Item::Target) => Scope::Ship,
        Some(Item::Slot(_)) => Scope::Slot,
        Some(Item::Row(_)) => Scope::Row,
        Some(Item::Player(_)) => Scope::Player,
        Some(Item::Fight(_)) => Scope::Fight,
    }
}

#[derive(SystemParam)]
struct Sources<'w, 's> {
    lib: Res<'w, Library>,
    vtime: Res<'w, Time<Virtual>>,
    /// The frame's game clock, as the classic HUD's animations read it.
    time: Res<'w, Time>,
    mission: Option<Res<'w, crate::rules::BattleScript>>,
    toggles: Res<'w, crate::panels::Toggles>,
    fleet: Res<'w, crate::panels::FleetHud>,
    chat: Res<'w, crate::panels::ChatLog>,
    plot: Option<Res<'w, crate::course::Plot>>,
    speed: Option<Res<'w, crate::panels::SpeedControl>>,
    head: Res<'w, crate::panels::HeadState>,
    armed: Option<Res<'w, combat::ArmedBank>>,
    fused: Option<Res<'w, combat::FusedBanks>>,
    #[allow(clippy::type_complexity)]
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static Ship,
            &'static Health,
            &'static GunStates,
            &'static crate::boarding::Boardable,
            Option<&'static combat::ManualFire>,
            Option<&'static crate::ShipName>,
            Option<&'static crate::campaign::MissionShip>,
            Option<&'static crate::docking::Docker>,
            Option<&'static crate::boarding::Boarding>,
        ),
        With<PlayerShip>,
    >,
    fights: Query<'w, 's, (Entity, &'static crate::boarding::Boarding)>,
    crews: Query<'w, 's, (&'static crate::boarding::Boardable, Option<&'static Ship>)>,
    #[allow(clippy::type_complexity)]
    ships: Query<
        'w,
        's,
        (
            Entity,
            &'static Ship,
            &'static Health,
            Option<&'static crate::campaign::MissionShip>,
            Option<&'static crate::ShipName>,
            Option<&'static crate::scenario::PlayerColor>,
            Has<PlayerShip>,
        ),
    >,
    table: crate::alliance::Viewer<'w>,
    map: Res<'w, crate::starmap::StarmapContents>,
    loaded: Res<'w, Loaded>,
    marks: Res<'w, crate::panels::WorldMarks>,
    menu: Query<'w, 's, &'static crate::options_menu::OptionsMenuArt>,
    menu_state: Res<'w, crate::options_menu::OptionsMenu>,
    hud: Option<Res<'w, crate::sprites::HudData>>,
    real: Res<'w, Time<Real>>,
    notice: Res<'w, crate::commands::net::BattleNotice>,
    end_line: Option<Res<'w, crate::scenario::EndLine>>,
    loading: Option<Res<'w, crate::loading::Loading>>,
    screen: Res<'w, crate::rules::MissionScreen>,
    roster: Option<Res<'w, crate::alliance::Roster>>,
    journal: Res<'w, crate::menu::journal::Journal>,
}

#[allow(deprecated)] // Interaction, see pointer.rs
fn snapshot(src: Sources, gun_buttons: Query<(&crate::panels::GunButton, &Interaction)>, mut snap: ResMut<Snap>) {
    let s = &mut *snap;
    // The message layer's facts first: they show whether or not the player's ship exists.
    s.notice = src.notice.shown().map(str::to_string);
    let end = src.end_line.as_ref().and_then(|l| l.0.as_deref());
    if end != s.end_line.as_ref().map(|(id, _)| id.as_str()) {
        // The string table is read once, when the line appears.
        s.end_line = end.map(|id| (id.to_string(), crate::menu::end_text(crate::menu::strings(), id)));
    }
    s.loading = src.loading.is_some();
    let overlay = src.mission.as_ref().and_then(|m| m.script.overlay.as_deref());
    if s.overlay.as_deref() != overlay {
        s.overlay = overlay.map(str::to_string);
    }
    if s.mission != *src.screen {
        s.mission = src.screen.clone();
    }
    match &src.roster {
        Some(r) if r.is_changed() || s.players.len() != r.rows.len() => {
            let computer = || crate::menu::strings()["IDGS_TPFRONTENDTEXT01_COMPUTER"].as_str().unwrap_or("Computer").to_string();
            s.players = r
                .rows
                .iter()
                .map(|row| PlayerRow {
                    name: row.name.clone().unwrap_or_else(computer),
                    flag: row.flag,
                    colour: row.colour,
                    alive: row.alive,
                    local: row.local,
                    allied: row.allied,
                })
                .collect();
            s.players_changeable = r.changeable;
        }
        Some(_) => {}
        None => (s.players, s.players_changeable) = (vec![], false),
    }
    // Only a layout with a boarding bar reads the fights.
    s.fights.clear();
    if src.loaded.0.world.boarding.is_some() {
        let friendly = |e: Entity| src.crews.get(e).ok().and_then(|c| c.1).is_some_and(|ship| src.table.friendly(ship.side));
        for (boarder, fight) in src.fights.iter().filter(|f| f.1.live()) {
            let Ok([(b, _), (t, _)]) = src.crews.get_many([boarder, fight.target()]) else { continue };
            let attacking = !friendly(fight.target());
            s.fights.insert(boarder, (crate::boarding::friendly_share(&b.strength, &t.strength, !attacking), attacking));
        }
    }
    if s.journal != *src.journal {
        s.journal.clone_from(&src.journal);
    }
    let Ok((e, ship, health, guns, crew, fire, name, ms, dock, board)) = src.player.single() else { return };
    let class = &src.lib.classes[ship.class];
    let mission = src.mission.as_deref();
    s.paused = src.vtime.is_paused();
    s.cinematic = crate::panels::cinematic(mission) || crate::rules::console::hud_hidden();
    s.weapons_shown = src.toggles.weapons;
    s.direct = src.fleet.direct;
    s.ships_open = src.fleet.ships;
    s.commands_open = src.fleet.commands;
    s.chat_open = src.chat.open;
    s.advanced = src.plot.as_ref().is_some_and(|p| p.advanced);
    s.speed_control = src.speed.is_some();
    s.speed_label = crate::panels::speed_label(&src.vtime);
    s.speaking = src.head.speaking;
    s.head_open = src.head.open;
    s.clock = src.time.elapsed_secs();
    s.real_clock = src.real.elapsed_secs();
    s.portrait = src.head.speaker.clone();
    s.docking = dock.is_some_and(|d| d.shows_status());
    s.boarding = board.is_some_and(|f| f.live()) || src.fights.iter().any(|(_, f)| f.live() && f.target() == e);
    s.auto_fire = fire.is_some_and(|f| f.auto);
    s.radar = mission.is_none_or(|m| m.script.radar);
    s.pulse = crate::panels::volley_pulse(src.real.elapsed_secs());
    s.engine = ship.order;
    let gauge = |g| crate::panels::gauge_value(g, &src.lib, ship, health, crew, guns);
    s.hull = gauge(crate::panels::Gauge::Health);
    s.crew = gauge(crate::panels::Gauge::Combat);
    s.sail = gauge(crate::panels::Gauge::Sail);
    s.ship_name = name.map(|n| n.0.clone()).or_else(|| ms.map(|m| m.name.clone()).filter(|n| !n.is_empty())).unwrap_or_else(|| class.name.clone());
    s.ship_class = class.name.clone();
    s.ship_icon = class.icon("ShipBar");
    s.outline = class.icon("WeaponBar");
    let volley = fire.and_then(|f| f.bank);
    s.guns = combat::banks(&src.lib, class)
        .into_iter()
        .map(|(bank, first)| GunSnap {
            bank,
            hover: gun_buttons.iter().any(|(b, i)| b.0 == bank && crate::pointer::over(i)),
            state: Some(combat::bank_state(guns, class, health, bank)),
            recharge: gauge(crate::panels::Gauge::Recharge(bank)),
            armed: src.armed.as_ref().is_some_and(|a| a.0 == Some(bank)),
            volley: volley == Some(bank),
            detonate: src.fused.as_ref().is_some_and(|f| f.0.contains(&bank)),
            icon: combat::gun_icon(&src.lib, guns.gun(first)),
        })
        .collect();
    s.fleet.clone_from(&src.fleet.rows);
    s.formation = src.fleet.active;
    s.cease_fire = src.fleet.cease_fire;
    s.selected_name.clone_from(&src.fleet.name);
    // When the name plate shows: a fleet ship other than the command ship is selected.
    s.selected_other = src.fleet.shown && !src.fleet.direct && !src.fleet.name.is_empty();
    s.target = src.marks.reticle;
    s.menu = src.menu.iter().next().map(|m| MenuSnap { kind: m.kind, slots: m.keys.iter().zip(&m.slots).map(|(k, s)| (*k, s.1, s.0)).collect(), hover: src.menu_state.hover() });
    // Only a layout with ship labels or a target mark reads every ship.
    if src.loaded.0.world.labels.is_some() || src.loaded.0.world.target.is_some() {
        s.ships = src
            .ships
            .iter()
            .map(|(e, sh, h, ms, named, owner, player)| {
                let friendly = src.table.friendly(crate::alliance::Party::ship(sh, &src.lib));
                let snap = ShipSnap {
                    name: crate::panels::banner_text(&src.lib, sh, ms, named),
                    health: crate::panels::hull_share(&src.lib.classes[sh.class], h),
                    friendly,
                    player,
                    colour: crate::panels::banner_tint(friendly, ms, owner),
                };
                (e, snap)
            })
            .collect();
    }
    s.map_objectives.clone_from(&src.map.objective);
    s.skin = src.hud.as_ref().map_or(crate::sprites::MENU_SKIN, |h| h.skin);
}

impl Snap {
    /// The ship `item` stands for (a label's ship, or the target).
    fn ship_of(&self, item: Option<Item>) -> Option<&ShipSnap> {
        match item {
            Some(Item::Ship(e)) => self.ships.get(&e),
            Some(Item::Target) => self.ships.get(&self.target?),
            _ => None,
        }
    }

    fn flag(&self, f: Flag, item: Option<Item>) -> bool {
        let gun = |f: &dyn Fn(&GunSnap) -> bool| match item {
            Some(Item::Gun(i)) => self.guns.get(i).is_some_and(f),
            _ => false,
        };
        let row = |f: &dyn Fn(&FleetRow) -> bool| match item {
            Some(Item::Fleet(i)) => self.fleet.get(i).is_some_and(f),
            _ => false,
        };
        let ship = |f: &dyn Fn(&ShipSnap) -> bool| self.ship_of(item).is_some_and(f);
        let menu = |k: &str| self.menu.as_ref().is_some_and(|m| m.kind == k);
        let slot = |f: &dyn Fn(usize, &MenuSnap) -> bool| match (item, &self.menu) {
            (Some(Item::Slot(i)), Some(m)) => f(i, m),
            _ => false,
        };
        match f {
            Flag::Paused => self.paused,
            Flag::Cinematic => self.cinematic,
            Flag::WeaponsShown => self.weapons_shown,
            Flag::Direct => self.direct,
            Flag::ShipsOpen => self.ships_open,
            Flag::CommandsOpen => self.commands_open,
            Flag::ChatOpen => self.chat_open,
            Flag::AdvancedMovement => self.advanced,
            Flag::SpeedControl => self.speed_control,
            Flag::HeadSpeaking => self.speaking,
            Flag::HeadNamed => self.portrait.as_deref().is_some_and(|p| !speaker_name(p).is_empty()),
            Flag::HeadClosed => self.head_open <= 0.0,
            Flag::HeadOpened => self.head_open >= 1.0,
            Flag::Docking => self.docking,
            Flag::Boarding => self.boarding,
            Flag::AutoFire => self.auto_fire,
            Flag::Radar => self.radar,
            Flag::CeaseFire => self.cease_fire,
            Flag::MapHasObjectives => self.map_objectives.as_ref().is_some_and(|t| !t.is_empty()),
            Flag::SelectedOther => self.selected_other,
            Flag::Notice => self.notice.is_some(),
            Flag::Ended => self.end_line.is_some(),
            Flag::Loading => self.loading,
            Flag::Overlay => self.overlay.is_some(),
            Flag::MissionSpeech => self.mission.speech.is_some(),
            Flag::MissionCutscene => self.mission.cutscene.is_some(),
            Flag::MissionTop => self.mission.top.is_some(),
            Flag::MissionBottom => self.mission.bottom.is_some(),
            Flag::MissionPortrait => self.mission.portrait.is_some(),
            Flag::MissionBars => self.mission.bars,
            Flag::MissionFade => self.mission.fade > 0.0,
            // Retired (#834): the original has no hint line; kept so format 1 layouts that use it still load.
            Flag::MissionHint => false,
            // Kept so layouts written before #939 step 8 still load: every battle's end now shows the Game Summary.
            Flag::MissionEnd => false,
            Flag::Briefing => self.mission.briefing.is_some(),
            Flag::BriefingLine => self.mission.briefing.as_ref().is_some_and(|l| !l.is_empty()),
            Flag::Players => !self.players.is_empty(),
            Flag::PlayersChangeable => self.players_changeable,
            Flag::PlayerAlive => self.player_row(item).is_some_and(|p| p.alive),
            Flag::PlayerLocal => self.player_row(item).is_some_and(|p| p.local),
            Flag::PlayerAllied => self.player_row(item).is_some_and(|p| p.allied),
            Flag::GunReady => gun(&|g| g.state == Some(BankState::Ready)),
            Flag::GunRecharging => gun(&|g| g.state == Some(BankState::Recharging)),
            Flag::GunDestroyed => gun(&|g| g.state == Some(BankState::Destroyed)),
            Flag::GunOutOfRange => gun(&|g| g.state == Some(BankState::OutOfRange)),
            Flag::GunArmed => gun(&|g| g.armed),
            Flag::GunVolley => gun(&|g| g.volley),
            Flag::GunDetonate => gun(&|g| g.detonate),
            Flag::RowSelected => row(&|r| r.selected),
            Flag::RowDocking => row(&|r| r.status == "Docking"),
            Flag::RowBoarding => row(&|r| r.status == "Boarding"),
            Flag::ItemActive => match item {
                Some(Item::Formation(f)) => self.formation == Some(f),
                Some(Item::Engine(o)) => self.engine == o,
                _ => false,
            },
            Flag::ItemExists => match item {
                Some(Item::Fleet(i)) => i < self.fleet.len(),
                Some(Item::Gun(i)) => i < self.guns.len(),
                Some(Item::Row(i)) => i < hl::ship_bar_rows(self.fleet.len()),
                Some(Item::Player(i)) => i < self.players.len(),
                Some(Item::Fight(e)) => self.fights.contains_key(&e),
                _ => true,
            },
            Flag::ShipFriendly => ship(&|s| s.friendly),
            Flag::ShipEnemy => ship(&|s| !s.friendly),
            Flag::ShipPlayer => ship(&|s| s.player),
            Flag::MenuEnemy => menu("enemy"),
            Flag::MenuFriendly => menu("friendly"),
            Flag::MenuOwn => menu("own"),
            Flag::SlotEnabled => slot(&|i, m| m.slots.get(i).is_some_and(|s| s.1)),
            Flag::ItemHover => slot(&|i, m| m.hover == Some(i)) || gun(&|g| g.hover),
            Flag::RowLast => matches!(item, Some(Item::Row(i)) if i + 1 == hl::ship_bar_rows(self.fleet.len())),
            Flag::Formation(f) => self.formation == Some(f),
            Flag::FightAttacking => matches!(item, Some(Item::Fight(e)) if self.fights.get(&e).is_some_and(|f| f.1)),
            Flag::Journal => self.journal.is_open(),
            Flag::JournalReady => self.journal.ready(),
            Flag::JournalHasPrev => self.journal.has_prev(),
            Flag::JournalHasNext => self.journal.has_next(),
            Flag::JournalBook => self.journal.book.is_some(),
        }
    }

    fn cond(&self, c: &Cond, item: Option<Item>) -> bool {
        c.holds(&|f| self.flag(f, item), self.engine)
    }

    fn value(&self, v: hl::Value, item: Option<Item>) -> f32 {
        match (v, item) {
            (hl::Value::Hull, _) => self.hull,
            (hl::Value::Crew, _) => self.crew,
            (hl::Value::Sail, _) => self.sail,
            (hl::Value::HeadOpen, _) => self.head_open,
            (hl::Value::Pulse, _) => self.pulse,
            (hl::Value::EngineLevel, _) => self.engine.index() as f32 / 3.0,
            (hl::Value::MissionFade, _) => self.mission.fade,
            (hl::Value::JournalOpen, _) => self.journal.opened(),
            (hl::Value::FightShare, Some(Item::Fight(e))) => self.fights.get(&e).map_or(0.0, |f| f.0),
            (hl::Value::GunRecharge, Some(Item::Gun(i))) => self.guns.get(i).map_or(0.0, |g| g.recharge),
            (hl::Value::ItemHealth, Some(Item::Fleet(i))) => self.fleet.get(i).map_or(0.0, |r| r.health),
            (hl::Value::ItemHealth, Some(Item::Ship(_) | Item::Target)) => self.ship_of(item).map_or(0.0, |s| s.health),
            _ => 0.0,
        }
    }

    fn text(&self, t: hl::Text, item: Option<Item>) -> String {
        match (t, item) {
            (hl::Text::ShipName, _) => self.ship_name.clone(),
            (hl::Text::ShipClass, _) => self.ship_class.clone(),
            (hl::Text::SpeedLabel, _) => self.speed_label.clone(),
            (hl::Text::HeadName, _) => self.portrait.as_deref().map(speaker_name).unwrap_or_default(),
            (hl::Text::MapObjectives, _) => self.map_objectives.clone().unwrap_or_default(),
            (hl::Text::SelectedName, _) => self.selected_name.clone(),
            (hl::Text::Skin, _) => self.skin.to_lowercase(),
            (hl::Text::Faction, _) => self.skin.to_string(),
            (hl::Text::FleetRows, _) => hl::ship_bar_rows(self.fleet.len()).to_string(),
            (hl::Text::Notice, _) => self.notice.clone().unwrap_or_default(),
            (hl::Text::EndLine, _) => self.end_line.as_ref().map(|l| l.1.clone()).unwrap_or_default(),
            (hl::Text::Overlay, _) => self.overlay.clone().unwrap_or_default(),
            (hl::Text::MissionSpeech, _) => self.mission.speech.clone().unwrap_or_default(),
            (hl::Text::MissionCutscene, _) => self.mission.cutscene.clone().unwrap_or_default(),
            (hl::Text::MissionTop, _) => self.mission.top.clone().unwrap_or_default(),
            (hl::Text::MissionBottom, _) => self.mission.bottom.clone().unwrap_or_default(),
            (hl::Text::MissionHint, _) => String::new(),
            (hl::Text::MissionEnd, _) => String::new(),
            (hl::Text::BriefingLine, _) => self.mission.briefing.clone().unwrap_or_default(),
            (hl::Text::PlayersCount, _) => self.players.len().to_string(),
            (hl::Text::JournalTitle, _) => self.journal.title.clone(),
            (hl::Text::JournalText, _) => self.journal.current().map(|p| p.text.clone()).unwrap_or_default(),
            (hl::Text::JournalBackdrop, _) => self.journal.book.clone().unwrap_or_default(),
            (hl::Text::ItemFlag, _) => self.player_row(item).map(|p| p.flag.to_string()).unwrap_or_default(),
            (hl::Text::ItemName, Some(Item::Player(_))) => self.player_row(item).map(|p| p.name.clone()).unwrap_or_default(),
            (hl::Text::ItemName, Some(Item::Fleet(i))) => self.fleet.get(i).map(|r| r.name.clone()).unwrap_or_default(),
            (hl::Text::ItemName, Some(Item::Ship(_) | Item::Target)) => self.ship_of(item).map(|s| s.name.clone()).unwrap_or_default(),
            (hl::Text::ItemName, Some(Item::Engine(o))) => hl::engine_name(o).to_string(),
            (hl::Text::ItemKey, Some(Item::Engine(o))) => hl::engine_name(o).to_lowercase(),
            (hl::Text::ItemKey, Some(Item::Formation(f))) => hl::formation_key(f),
            (hl::Text::ItemBank, Some(Item::Gun(i))) => self.guns.get(i).map(|g| g.bank.to_string()).unwrap_or_default(),
            (hl::Text::ItemKey, Some(Item::Slot(i))) => self.menu.as_ref().and_then(|m| m.slots.get(i)).map(|s| s.0.to_string()).unwrap_or_default(),
            (hl::Text::ItemSprite, Some(Item::Slot(i))) => self.menu.as_ref().and_then(|m| m.slots.get(i)).map(|s| s.2.to_string()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    fn fill(&self, t: &Template, item: Option<Item>) -> String {
        t.fill(|b| self.text(b, item))
    }

    /// The sprite name (`hud/sprites/<name>/...`) a picture binding shows.
    fn image(&self, p: Picture, item: Option<Item>) -> Option<String> {
        match (p, item) {
            (Picture::ShipIcon, _) => Some(self.ship_icon.clone()),
            (Picture::ShipOutline, _) => Some(self.outline.clone()),
            (Picture::HeadPortrait, _) => self.portrait.clone(),
            (Picture::ItemIcon, Some(Item::Gun(i))) => self.guns.get(i).map(|g| g.icon.clone()),
            (Picture::ItemIcon, Some(Item::Fleet(i))) => self.fleet.get(i).map(|r| r.icon.clone()),
            (Picture::MissionPortrait, _) => self.mission.portrait.clone(),
            (Picture::JournalPicture, _) => self.journal.current().and_then(|p| p.picture.clone()),
            _ => None,
        }
    }

    fn tint(&self, t: Tint, item: Option<Item>) -> Color {
        match (t, item) {
            (Tint::Fixed(c), _) => c,
            (Tint::ItemColour, Some(Item::Player(_))) => self.player_row(item).map_or(Color::WHITE, |p| p.colour),
            (Tint::ItemColour, _) => self.ship_of(item).map_or(Color::WHITE, |s| s.colour),
            // PROVISIONAL, as the classic view had it: gold when the speech event names no colour.
            (Tint::SpeechColour, _) => self.mission.speech_colour.map_or(SPEECH_GOLD, |[r, g, b, a]| Color::srgba(r, g, b, a)),
            (Tint::JournalInk, _) if self.journal.book.is_some() => JOURNAL_INK,
            (Tint::JournalInk, _) => JOURNAL_GREEN,
        }
    }

    /// The player list's row an item stands for.
    fn player_row(&self, item: Option<Item>) -> Option<&PlayerRow> {
        match item {
            Some(Item::Player(i)) => self.players.get(i),
            _ => None,
        }
    }

    /// A style's `opacity` now (none is 1; an unknown binding, reported when the file loads, is 0).
    fn opacity(&self, o: Option<&hl::Opacity>, item: Option<Item>) -> f32 {
        match o {
            None => 1.0,
            Some(hl::Opacity::Fixed(v)) => *v,
            Some(hl::Opacity::By(by)) => hl::Value::parse(by, scope(item)).map_or(0.0, |v| self.value(v, item)).clamp(0.0, 1.0),
        }
    }

    /// A style's `tint` now: a colour, or the colour between its stops by its value; none is white.
    fn tint_of(&self, t: Option<&hl::TintSpec>, item: Option<Item>) -> Color {
        match t {
            None => Color::WHITE,
            Some(hl::TintSpec::Colour(c)) => self.colour(c, item),
            Some(hl::TintSpec::By { by, stops }) => {
                let v = hl::Value::parse(by, scope(item)).map_or(0.0, |v| self.value(v, item));
                hl::mix(&stops.iter().map(|c| self.colour(c, item)).collect::<Vec<_>>(), v)
            }
        }
    }

    /// A colour as a file writes it: `#RRGGBB[AA]` or `{item.colour}`; anything else is magenta (reported when the file loads).
    fn colour(&self, s: &str, item: Option<Item>) -> Color {
        Tint::parse(s, scope(item)).map_or(Color::srgb(1.0, 0.0, 1.0), |t| self.tint(t, item))
    }
}

/// "TalkingHead_Character_Admiral_Hoyt_Stern" -> "Admiral Hoyt": the name part of a face sprite (its last word is the mood when
/// there is more than one). PROVISIONAL: read off the sprite's name, not from a name the original shows; the retail HUD shows no
/// speaker name.
fn speaker_name(sprite: &str) -> String {
    // Crew callouts show a crew face (`CrewFace_Navy_0`), which names nobody.
    let Some(sprite) = sprite.strip_prefix("TalkingHead_Character_") else { return String::new() };
    let words: Vec<&str> = sprite.split('_').collect();
    let keep = if words.len() > 1 { &words[..words.len() - 1] } else { &words[..] };
    keep.join(" ")
}

// ---- building ---------------------------------------------------------------------------------------------------------

#[derive(Component)]
struct LayoutRoot;

/// A drawn widget: its styles per state and its show condition.
#[derive(Component)]
struct Live {
    base: Style,
    hover: Option<Style>,
    pressed: Option<Style>,
    on: Option<Style>,
    active: Option<Cond>,
    /// `when`: styles merged, in order, while their conditions hold.
    when: Vec<(Cond, Style)>,
    show: Option<Cond>,
    item: Option<Item>,
    /// The node of the widget's picture, when its `tint` changes with its state (`hover`, `on`, `when`, a tint by a value).
    art: Option<Entity>,
    /// The style last applied: the picture's tint is read from it every frame.
    style: Style,
    /// Whether `base.fill` paints this node (not on gauges, whose fill is the filled part).
    paints_fill: bool,
    /// Last applied (hover/pressed state, on, tint, the `when` entries that held) and whether it was applied at all.
    last: Option<(u8, bool, u32, u64, u32)>,
    /// How the node lays out while shown; a hidden widget leaves the layout (`Display::None`), so a list closes up.
    display: Display,
    /// Its units per window height (`units`: layout or ref), for the lengths of its styles.
    unit_h: f32,
}

#[derive(Component)]
struct GaugeFill {
    value: Option<hl::Value>,
    item: Option<Item>,
    kind: GaugeKind,
    last: f32,
}

#[derive(Clone)]
enum GaugeKind {
    /// Grows from this edge.
    Bar(&'static str),
    /// The part of a sprite's untrimmed box this long from this edge, rounded to whole reference px; `None`: the art set lacks it.
    /// With the widget's place in its parent in reference px: the part is placed from the parent's corner, as the classic bars are.
    Crop(&'static str, Option<crate::sprites::Sprite>, Vec2),
    /// Degrees clockwise from up, the filled colour (a gradient's first stop).
    Arc { from: f32, to: f32, colour: Color },
}

#[derive(Component)]
struct BoundText {
    template: Template,
    item: Option<Item>,
}

/// A text's colour or a picture's tint from the colour binding `{item.colour}`.
#[derive(Component)]
struct BoundTint {
    item: Option<Item>,
    tint: Tint,
}

/// A colour binding that follows the game (a fixed colour is set once), as a [`BoundTint`].
fn bound_tint(colour: Option<&str>, item: Option<Item>) -> Option<BoundTint> {
    match Tint::parse(colour?, scope(item)) {
        Ok(Tint::Fixed(_)) | Err(_) => None,
        Ok(tint) => Some(BoundTint { item, tint }),
    }
}

/// Gameplay and cutscene speech without a colour of its own.
const SPEECH_GOLD: Color = Color::srgb(1.0, 0.65, 0.1);
/// The journal's title and text on its black glass: hud.hdt's Journal Title Color and Journal Text Color.
const JOURNAL_GREEN: Color = Color::srgb(0.678, 0.890, 0.694);
/// The journal's title and text on the book picture's pages. PROVISIONAL: ours (#913 follow-up); hud.hdt's green is not readable there.
const JOURNAL_INK: Color = Color::srgb(0.169, 0.114, 0.055);

#[derive(Component)]
struct BoundImage {
    picture: Picture,
    item: Option<Item>,
    last: Option<String>,
}

#[derive(Clone)]
struct Ctx<'a> {
    layout: &'a Layout,
    assets: &'a AssetServer,
    /// Window px per unit of the widgets being built.
    u: f32,
    /// Units per window height of the widgets being built: layout units, retail reference px (`units: "ref"`) or front-end canvas px
    /// (`units: "canvas"`).
    units: f32,
    /// The player's art set.
    skin: &'static str,
    snap: &'a Snap,
    lib: &'a Library,
    /// The command ship's class and its selectable banks, in `combat::banks` order (the battle screen only: labels and the map
    /// have no gun list).
    ship: Option<(usize, Vec<usize>)>,
    /// The open star map's backdrop picture and half side of its playable square (charts only).
    map: Option<(Option<String>, f32)>,
    /// Painted panels take the clicks that land on them (HUD screens); a ship label lets them through to the ship under it.
    solid: bool,
    /// The fleet ships when the tree was built (the battle screen: the ship bar's rows and slots follow it; the tree is rebuilt when
    /// it changes).
    fleet: usize,
    /// The player list's rows when the tree was built (the battle screen: the window's height follows them).
    players: usize,
    /// The height of the screen the widgets being built stand on, in their units (a screen's own widgets: `floor` reads it).
    parent_h: Option<f32>,
    /// The window's size in px (`@screen`).
    screen: Vec2,
}

impl Ctx<'_> {
    fn banks(&self) -> &[usize] {
        self.ship.as_ref().map_or(&[], |s| &s.1)
    }
    /// Units per window height.
    fn unit_h(&self) -> f32 {
        self.units
    }
    /// Retail art px are drawn in units (`@` terms, a sprite's own size): reference px, or on the front-end canvas its own px.
    fn refs(&self) -> bool {
        self.units != UNIT_H
    }
    /// Units per retail art px: the canvas's art (the journal's) is drawn at its own px, the battle HUD's in reference px.
    fn k(&self) -> f32 {
        if self.units == hl::CANVAS_H { 1.0 } else { self.unit_h() / REF_H }
    }
    /// A template with `{skin}` and `{item.bank}` read from the tree being built (the snapshot's may be a frame old).
    fn fill(&self, t: &Template, item: Option<Item>) -> String {
        t.fill(|b| match (b, item) {
            (hl::Text::Skin, _) => self.skin.to_lowercase(),
            (hl::Text::Faction, _) => self.skin.to_string(),
            (hl::Text::ItemBank, Some(Item::Gun(i))) => self.banks().get(i).map(usize::to_string).unwrap_or_default(),
            (hl::Text::FleetRows, _) => hl::ship_bar_rows(self.fleet).to_string(),
            (hl::Text::PlayersCount, _) => self.players.to_string(),
            _ => self.snap.text(b, item),
        })
    }
    /// The command ship's own pictures, known when its tree is built (the battle screen); `None` for the others.
    fn picture(&self, p: Picture) -> Option<String> {
        let class = &self.lib.classes[self.ship.as_ref()?.0];
        match p {
            Picture::ShipIcon => Some(class.icon("ShipBar")),
            Picture::ShipOutline => Some(class.icon("WeaponBar")),
            _ => None,
        }
    }
    /// An `at` or `size` in units, its `@` terms read in `skin` (the text bindings in their names filled for `item`).
    fn resolve(&self, p: &Pair, skin: &str, item: Option<Item>) -> [f32; 2] {
        // The window in retail art px, as the retail numbers are.
        let screen = self.screen * self.unit_h() / self.k() / self.screen.y.max(1.0);
        p.filled(&|e| self.fill(&Template::parse(e, scope(item)).0, item)).resolve(self.k(), &|r| if r == Retail::Screen { Some(screen) } else { retail(skin, r) })
    }
}

/// A retail number in reference px: a hud.hdt offset or a sprite's untrimmed size in an art set.
fn retail(skin: &str, r: Retail) -> Option<Vec2> {
    match r {
        Retail::Offset(n) => crate::sprites::offset_in(skin, n),
        Retail::Size(n) => crate::sprites::meta_in(skin, n, crate::sprites::IDLE).map(|m| m.size),
        Retail::BarPart(n) => crate::sprites::bar_box_in(skin, n).map(|b| b.0),
        Retail::BarSize(n) => crate::sprites::bar_box_in(skin, n).map(|b| b.1),
        Retail::Value(g, k) => crate::sprites::value_in(skin, g, k).map(Vec2::splat),
        // The window is read where it is known (`Ctx::resolve`).
        Retail::Screen => None,
    }
}

type Key = (u32, usize, Vec<usize>, &'static str, usize, usize);

fn build(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    player: Single<&Ship, With<PlayerShip>>,
    old: Query<Entity, With<LayoutRoot>>,
    snap: Res<Snap>,
    hud: Option<Res<crate::sprites::HudData>>,
    fleet: Res<crate::panels::FleetHud>,
    roster: Option<Res<crate::alliance::Roster>>,
    mut last: Local<Option<Key>>,
) {
    let class = &lib.classes[player.class];
    let banks: Vec<usize> = combat::banks(&lib, class).iter().map(|b| b.0).collect();
    let skin = hud.as_ref().map_or(crate::sprites::MENU_SKIN, |h| h.skin);
    // The ship bar's size and slots follow the fleet (as the classic bar was rebuilt when a ship joined or left).
    let players = roster.as_ref().map_or(0, |r| r.rows.len());
    let key = (window.height() as u32, player.class, banks.clone(), skin, fleet.rows.len(), players);
    if last.as_ref() == Some(&key) && !old.is_empty() {
        return;
    }
    *last = Some(key);
    for e in &old {
        commands.entity(e).despawn();
    }
    let ctx = Ctx {
        layout: &loaded.0,
        assets: &assets,
        u: window.height().max(1.0) / UNIT_H,
        units: UNIT_H,
        skin,
        snap: &snap,
        lib: &lib,
        ship: Some((player.class, banks)),
        map: None,
        solid: true,
        fleet: fleet.rows.len(),
        players,
        parent_h: Some(screen_h()),
        screen: window.size(),
    };
    // The root is the `HudRoot`: the shared HUD systems show and hide it; the chat panel, the name plate and the classic
    // player-names window are built under it.
    let root = commands
        .spawn((
            crate::Scenario,
            HudRoot,
            LayoutRoot,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
            GlobalZIndex(10),
            FocusPolicy::Pass,
        ))
        .id();
    for w in &loaded.0.screens.battle {
        spawn(&mut commands, &ctx, root, w, None, false);
    }
}

fn px(v: f32, u: f32) -> Val {
    Val::Px((v * u).round())
}

/// A widget's node: its box, placed by `anchor` and `at` (resolved) in an absolute parent, or as the next item of a flowing
/// (row/column) one. Its place and its size are each rounded to whole pixels, as the classic HUD places its sprites (`Ctx::put`).
fn node_for(w: &Widget, at: [f32; 2], size: Option<[f32; 2]>, u: f32, in_flow: bool, refs: bool) -> Node {
    let [sw, sh] = size.unwrap_or([0.0, 0.0]);
    // A placed text without a size gets a box of no size, so `align` places the text on its point (centred by default); in a row
    // or column it takes its own size.
    let free = if w.kind == "text" && !in_flow { Val::Px(0.0) } else { Val::Auto };
    let mut n = Node { width: if size.is_some() { px(sw, u) } else { free }, height: if size.is_some() { px(sh, u) } else { free }, ..default() };
    // Both edges on whole pixels (from the top-left, which the file check requires).
    if w.snap.as_deref() == Some("edges") && size.is_some() && !in_flow {
        let span = |at: f32, len: f32| Val::Px(((at + len) * u).round() - (at * u).round());
        (n.width, n.height) = (span(at[0], sw), span(at[1], sh));
    }
    if in_flow {
        n.position_type = PositionType::Relative;
    } else {
        n.position_type = PositionType::Absolute;
        let (h, v) = anchor_sides(w.anchor.as_deref().unwrap_or("top-left"));
        let [x, y] = at;
        // Centred on the parent's centre. In reference px the box's whole-pixel length is centred, rounding down, as the classic HUD
        // centred the main bar (`floor((W - w) / 2)` in an even W): half a pixel of slack would put it a pixel off.
        let centred = |at: f32, len: f32| match (refs, size) {
            (true, Some(_)) => Val::Px((at * u).round() - ((len * u).round() / 2.0).ceil()),
            _ => px(at - len / 2.0, u),
        };
        match h {
            Side::Start => n.left = px(x, u),
            Side::End => n.right = px(-x, u),
            Side::Centre => {
                n.left = Val::Percent(50.0);
                n.margin.left = centred(x, sw);
            }
        }
        match v {
            Side::Start => n.top = px(y, u),
            Side::End => n.bottom = px(-y, u),
            Side::Centre => {
                n.top = Val::Percent(50.0);
                n.margin.top = centred(y, sh);
            }
        }
    }
    if matches!(w.kind.as_str(), "row" | "column") {
        n.display = Display::Flex;
        n.flex_direction = if w.kind == "row" { FlexDirection::Row } else { FlexDirection::Column };
        n.column_gap = px(w.gap, u);
        n.row_gap = px(w.gap, u);
        if let hl::Padding::All(p) = w.padding {
            n.padding = UiRect::all(px(p, u));
        }
        n.align_items = AlignItems::Center;
        n.justify_content = match w.align.as_deref() {
            Some("start") => JustifyContent::FlexStart,
            Some("end") => JustifyContent::FlexEnd,
            _ => JustifyContent::Center,
        };
    }
    n
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Start,
    Centre,
    End,
}

/// An anchor as its (across, down) sides; an unknown anchor (reported when the file loads) is the top-left corner.
fn anchor_sides(a: &str) -> (Side, Side) {
    use Side::*;
    match a {
        "top" => (Centre, Start),
        "top-right" => (End, Start),
        "left" => (Start, Centre),
        "centre" | "center" => (Centre, Centre),
        "right" => (End, Centre),
        "bottom-left" => (Start, End),
        "bottom" => (Centre, End),
        "bottom-right" => (End, End),
        _ => (Start, Start),
    }
}

/// Builds a widget and its children under `parent`; its node (none for a `repeat`, whose cells are the parent's children).
#[allow(deprecated)] // Interaction, see pointer.rs
fn spawn(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, item: Option<Item>, in_flow: bool) -> Option<Entity> {
    // `units` changes the units of this widget and its children.
    let sub;
    let c = match hl::units_h(w.units.as_deref()) {
        Some(h) if w.units.is_some() && h != c.unit_h() => {
            let u = c.u * c.unit_h() / h;
            sub = Ctx { u, units: h, parent_h: c.parent_h.map(|p| p * c.u / u), ..c.clone() };
            &sub
        }
        _ => c,
    };
    if w.kind == "repeat" {
        spawn_repeat(commands, c, parent, w, in_flow);
        return None;
    }
    if let Some(s) = &w.scroll {
        // Its copies, each strewn over the parent and scrolling on its own (`scroll`); the widget's own place is not read.
        let copy = Widget { scroll: None, at: Pair::default(), anchor: None, ..w.clone() };
        let [lo, hi] = s.speed;
        for i in 0..s.count {
            if let Some(e) = spawn(commands, c, parent, &copy, item, false) {
                commands.entity(e).insert(Scrolling { slot: i, speed: (lo + scroll_rnd(i, 3) * (hi - lo)) * c.u, placed: false });
            }
        }
        return None;
    }
    let u = c.u;
    let sc = scope(item);
    let skin = hl::skin_of(w.skin.as_deref(), c.skin);
    let at = c.resolve(&w.at, skin, item);
    let mut size = w.size.as_ref().map(|p| c.resolve(p, skin, item));
    // A sprite is drawn in its untrimmed box: the widget's size, else the sprite's own (a fixed name; one with bindings needs a size).
    let crop = w.kind == "gauge" && w.shape.as_deref() == Some("crop");
    // An animation is sized and first drawn by its first frame.
    let frames: Vec<Source> = w.frame_names().unwrap_or_default().iter().map(|s| Source::parse(s, sc).0).collect();
    let sprite = w.sprite.as_deref().filter(|_| matches!(w.kind.as_str(), "image" | "button") || crop).map(|s| frames.first().cloned().unwrap_or_else(|| Source::parse(s, sc).0));
    let mut missing = false;
    let known = match &sprite {
        Some(Source::Path(t)) if !t.is_live() || t.per_faction() => Some(c.fill(t, item)),
        Some(Source::Bound(p)) if size.is_none() => c.picture(*p),
        _ => None,
    };
    if let Some(name) = known {
        match crate::sprites::meta_in(skin, &name, crate::sprites::IDLE) {
            Some(m) => size = size.or(Some((m.size * c.k()).into())),
            // A name the art set lacks hides the widget, as the classic HUD leaves such parts out.
            None => missing = true,
        }
    }
    let mut node = node_for(w, at, size, u, in_flow, c.refs());
    if let hl::Padding::Sides(sides) = &w.padding {
        let [top, right, bottom, left] = sides.clone().map(|l| px(c.resolve(&l.as_pair(), skin, item)[1], u));
        node.padding = UiRect { left, right, top, bottom };
    }
    if let Some(m) = w.min.as_ref().filter(|_| size.is_none()) {
        let [x, y] = c.resolve(m, skin, item);
        (node.min_width, node.min_height) = (px(x, u), px(y, u));
    }
    if let (Some(f), Some(screen), Some([_, h])) = (&w.floor, c.parent_h.filter(|_| !in_flow), size) {
        let floor = c.resolve(&f.as_pair(), skin, item)[1];
        floor_node(&mut node, w, at[1], h, screen, floor, u);
    }
    let base = c.layout.base_style(w);
    let gauge = w.kind == "gauge";
    shape_node(&mut node, &base, u);
    if w.clip == Some(true) {
        node.overflow = Overflow::clip();
    }
    if (w.kind == "chart" && w.clip != Some(false)) || (w.kind == "image" && w.fit.as_deref() == Some("cover")) {
        // Icons near the edge stay inside the chart (unless it has `clip: false`); a covering picture is cut to its box.
        node.overflow = Overflow::clip();
    }
    if w.kind == "text" {
        // The widget's box aligns the text in it: a box of no width centres the text on its point.
        node.display = Display::Flex;
        node.justify_content = match w.align.as_deref() {
            Some("left") | Some("start") => JustifyContent::FlexStart,
            Some("right") | Some("end") => JustifyContent::FlexEnd,
            _ => JustifyContent::Center,
        };
        // A wrapped text stands at its box's edge on its anchor's side, so its lines grow away from the anchor.
        node.align_items = match (w.wrap, anchor_sides(w.anchor.as_deref().unwrap_or("top-left")).1) {
            (Some(true), Side::Start) => AlignItems::FlexStart,
            (Some(true), Side::End) => AlignItems::FlexEnd,
            _ => AlignItems::Center,
        };
        node.overflow = Overflow::visible();
    }
    let state = |r: &Option<hl::StyleRef>| r.as_ref().map(|r| base.merged(&c.layout.style(Some(r))));
    // Names the file check reported: an unknown `show` hides the widget, an unknown `active` never holds.
    let never = || Cond::Any(vec![]);
    let mut live = Live {
        base: base.clone(),
        hover: state(&w.hover),
        pressed: state(&w.pressed),
        on: state(&w.on),
        active: w.active.as_deref().map(|s| Cond::parse(s, sc).unwrap_or_else(|_| never())),
        when: w.when.iter().map(|x| (Cond::parse(&x.cond, sc).unwrap_or_else(|_| never()), x.style.clone())).collect(),
        show: if missing { Some(never()) } else { w.show.as_deref().map(|s| Cond::parse(s, sc).unwrap_or_else(|_| never())) },
        item,
        art: None,
        style: base.clone(),
        paints_fill: !gauge,
        last: None,
        display: node.display,
        unit_h: c.unit_h(),
    };
    // A picture whose tint follows the widget's state: its node is tinted every frame from the style last applied.
    let tints = [&live.hover, &live.pressed, &live.on].into_iter().flatten().chain(live.when.iter().map(|x| &x.1)).any(|s| s.tint.is_some())
        || matches!(base.tint, Some(hl::TintSpec::By { .. }));
    let box_px = [node.width, node.height];
    let mut e = commands.spawn((node, ChildOf(parent), FocusPolicy::Pass));
    // A placed widget without a size (a row that fits its contents) centres on its anchor point by its own size.
    if !in_flow && size.is_none() && w.kind != "text" {
        let (h, v) = anchor_sides(w.anchor.as_deref().unwrap_or("top-left"));
        let pc = |s: Side| Val::Percent(if s == Side::Centre { -50.0 } else { 0.0 });
        if h == Side::Centre || v == Side::Centre {
            e.insert(UiTransform { translation: Val2::new(pc(h), pc(v)), ..default() });
        }
    }
    if let Some(id) = &w.id {
        e.insert(Name::new(id.clone()));
    }
    if let (Some([from, to]), Some(_)) = (w.reveal, &c.map) {
        e.insert(map::Reveal { from, to });
    }
    if let Some(action) = w.action.as_deref().and_then(|a| Action::parse(a, sc).ok()) {
        e.insert((Interaction::None, FocusPolicy::Block, Solid));
        tag_action(&mut e, action, item, c.banks());
    } else if c.solid && !gauge && base.fill.is_some() {
        // A painted panel takes the clicks that land on it, as the classic HUD's art does.
        e.insert((Interaction::None, FocusPolicy::Block, Solid));
    }
    let id = e.id();
    let mut art = None;
    if let Some(sprite) = sprite.filter(|_| !crop) {
        // The art fills the widget's box as resolved, in reference px (the node's box is rounded to whole pixels).
        // An animation's frames fill the box as drawn (whole px), as the classic HUD swapped frames: frames trimmed differently
        // would otherwise be resampled differently.
        // A button's art fills its box as drawn (whole px), as the classic HUD redrew a button's art on its rounded box.
        let to = size.map(|[x, y]| Vec2::new(x, y) / c.k()).filter(|_| w.frames.is_none() && !w.states.unwrap_or(w.kind == "button"));
        let crop = size.map(|[x, y]| Vec2::new(x, y) / c.k()).filter(|_| w.crop == Some(true));
        art = Some(spawn_sprite(commands, c, id, w, sprite, frames, skin, box_px, to, crop, &base, item));
    }
    match w.kind.as_str() {
        "text" => spawn_text(commands, c, id, w, &base, item),
        "image" | "panel" | "row" | "column" if w.slice.is_some() => art = spawn_slice(commands, c, id, w, skin, &base, item),
        "panel" | "row" | "column" if w.sprite.is_some() => art = spawn_backdrop(commands, c, id, w, skin, &base, item),
        // A sprite image is drawn by its `SpriteArt` (above).
        "image" if w.sprite.is_none() => art = Some(spawn_image(commands, c, id, w, &base, item)),
        "gauge" if crop => art = Some(spawn_crop(commands, c, id, w, skin, Vec2::from(at) / c.k(), &base, item)),
        "radar" => spawn_radar(commands, c, id, w, skin, Vec2::from(at) / c.k(), size.map_or(Vec2::ZERO, |s| Vec2::from(s) / c.k())),
        "gauge" => spawn_gauge(commands, c, id, w, &base, item),
        "chart" => map::spawn_chart(commands, c, id, w),
        "chat" => chat::spawn_lines(commands, c, id, w),
        _ => {}
    }
    live.art = art.filter(|_| tints);
    // `apply` tints this art by state, the item colour included: `tints` must not write the item colour back over it.
    if let Some(a) = live.art {
        commands.entity(a).remove::<BoundTint>();
    }
    commands.entity(id).insert(live);
    let flow = matches!(w.kind.as_str(), "row" | "column");
    let inner;
    let c = match c.parent_h {
        // A widget's children stand in it, not on the screen.
        Some(_) => {
            inner = Ctx { parent_h: None, ..c.clone() };
            &inner
        }
        None => c,
    };
    for child in &w.children {
        spawn(commands, c, id, child, item, flow);
    }
    Some(id)
}

/// A screen's height in layout units, whatever the window's size: the `parent_h` its own widgets stand on.
const fn screen_h() -> f32 {
    UNIT_H
}

/// `floor`: a vertically centred widget `h` high, `y` below the centre of a screen `screen` high, is placed from the screen's bottom,
/// centred but never closer to it than `floor` (the classic ship bar: centred, never below its toggle).
fn floor_node(n: &mut Node, w: &Widget, y: f32, h: f32, screen: f32, floor: f32, u: f32) {
    if anchor_sides(w.anchor.as_deref().unwrap_or("top-left")).1 != Side::Centre {
        return;
    }
    let centred = (screen - h) / 2.0 - y;
    (n.top, n.margin.top, n.bottom) = (Val::Auto, Val::ZERO, px(centred.max(floor), u));
}

fn spawn_repeat(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, in_flow: bool) {
    let Some(list) = w.over.as_deref().and_then(|o| List::parse(o).ok()) else { return };
    let inner;
    let c = match c.parent_h {
        Some(_) => {
            inner = Ctx { parent_h: None, ..c.clone() };
            &inner
        }
        None => c,
    };
    let items: Vec<Item> = match list {
        List::Guns => (0..c.banks().len()).map(Item::Gun).collect(),
        List::Fleet => (0..w.max.unwrap_or(10)).map(Item::Fleet).collect(),
        List::EngineOrders => EngineOrder::ALL.iter().copied().map(Item::Engine).collect(),
        List::Formations => Formation::BUTTONS.iter().copied().map(Item::Formation).collect(),
        List::FleetRows => (0..hl::ship_bar_rows(c.fleet)).map(Item::Row).collect(),
        List::Players => (0..c.players).map(Item::Player).collect(),
    };
    let items: Vec<Item> = items.into_iter().take(w.max.unwrap_or(usize::MAX)).collect();
    let skin = hl::skin_of(w.skin.as_deref(), c.skin);
    let (at, size) = (c.resolve(&w.at, skin, None), w.size.as_ref().map(|p| c.resolve(p, skin, None)));
    let grid = w.grid.as_ref().map(|g| c.resolve(g, skin, None));
    let n = items.len();
    let places = match (w.place.as_deref(), list) {
        (Some("sides"), List::Guns) => Some(side_places(c, n, grid.unwrap_or([40.0, 36.0]))),
        (Some("stack"), _) => grid.map(|[x, y]| (0..n).map(|i| [i as f32 * x, i as f32 * y]).collect()),
        (Some("pairs"), List::Fleet) => grid.zip(size).map(|(g, s)| pair_places(c.fleet.min(n), n, s[0], g)),
        _ => None,
    };
    for (i, item) in items.iter().enumerate() {
        // Each item is a box of the repeat's size holding the repeat's children; it hides when its row is empty.
        let cell = Widget { kind: "panel".into(), anchor: w.anchor.clone(), ..default() };
        let at = places.as_ref().and_then(|p| p.get(i)).map_or(at, |p| [at[0] + p[0], at[1] + p[1]]);
        let flow = in_flow && places.is_none();
        let mut node = node_for(&cell, at, size, c.u, flow, c.refs());
        shape_node(&mut node, &Style::default(), c.u);
        let live = Live {
            base: Style::default(),
            hover: None,
            pressed: None,
            on: None,
            active: None,
            when: vec![],
            show: Some(Cond::Flag(Flag::ItemExists)),
            item: Some(*item),
            art: None,
            style: Style::default(),
            paints_fill: false,
            last: None,
            display: node.display,
            unit_h: c.unit_h(),
        };
        let id = commands.spawn((node, live, ChildOf(parent), FocusPolicy::Pass)).id();
        for child in &w.children {
            spawn(commands, c, id, child, Some(*item), false);
        }
    }
}

/// `place: "pairs"`: `n` cells `w` wide in two columns spread evenly over `grid[0]` (equal gaps beside and between them), rows
/// `grid[1]` apart; the last of `count` items alone in its row is centred (the classic ship bar's slots, docs/re/fleet-controls.md).
fn pair_places(count: usize, n: usize, w: f32, grid: [f32; 2]) -> Vec<[f32; 2]> {
    let gap = (grid[0] - 2.0 * w) / 3.0;
    (0..n)
        .map(|i| {
            let x = if i + 1 == count && i % 2 == 0 { (grid[0] - w) / 2.0 } else { gap + (i % 2) as f32 * (w + gap) };
            [x, (i / 2) as f32 * grid[1]]
        })
        .collect()
}

/// `place: "sides"`: gun banks in three columns by where their guns stand (port, centre line, starboard), bow first, as offsets
/// from the repeat's `at` (`grid`: column distance, row pitch). The centre line's bow banks go above the broadsides, its stern
/// banks below them.
fn side_places(c: &Ctx, n: usize, grid: [f32; 2]) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0, 0.0]; n];
    let Some((class, _)) = &c.ship else { return out };
    let class = &c.lib.classes[*class];
    let banks = combat::banks(c.lib, class);
    let mean = |bank: usize| {
        let ps: Vec<Vec3> = class.mounts.iter().filter(|m| m.bank == bank).map(|m| m.pos).collect();
        ps.iter().copied().sum::<Vec3>() / ps.len().max(1) as f32
    };
    let side_of = |p: Vec3| {
        if p.x < -0.5 {
            -1
        } else if p.x > 0.5 {
            1
        } else {
            0
        }
    };
    let spots: Vec<(usize, i32, f32)> = banks.iter().take(n).enumerate().map(|(i, b)| (i, side_of(mean(b.0)), mean(b.0).z)).collect();
    let rows = |s: i32| {
        let mut v: Vec<&(usize, i32, f32)> = spots.iter().filter(|x| x.1 == s).collect();
        v.sort_by(|a, b| a.2.total_cmp(&b.2));
        v
    };
    let (port, star, centre) = (rows(-1), rows(1), rows(0));
    let beam_z: Vec<f32> = port.iter().chain(star.iter()).map(|x| x.2).collect();
    let fore = beam_z.iter().copied().fold(f32::INFINITY, f32::min);
    let bow: Vec<_> = centre.iter().filter(|x| beam_z.is_empty() || x.2 <= fore).collect();
    let stern: Vec<_> = centre.iter().filter(|x| !(beam_z.is_empty() || x.2 <= fore)).collect();
    let top = bow.len() as f32;
    for (r, s) in bow.iter().enumerate() {
        out[s.0] = [0.0, r as f32 * grid[1]];
    }
    for (side, list) in [(-1.0, &port), (1.0, &star)] {
        for (r, s) in list.iter().enumerate() {
            out[s.0] = [side * grid[0], (top + r as f32) * grid[1]];
        }
    }
    let below = top + port.len().max(star.len()) as f32;
    for (r, s) in stern.iter().enumerate() {
        out[s.0] = [0.0, (below + r as f32) * grid[1]];
    }
    out
}

/// Tags a button with the shared marker of its action; the shared input systems do the rest.
fn tag_action(e: &mut EntityCommands, action: Action, item: Option<Item>, banks: &[usize]) {
    use crate::panels::*;
    match (action, item) {
        (Action::Pause, _) => e.insert(PauseButton),
        (Action::PanicFire, _) => e.insert(PanicButton),
        (Action::ToggleWeapons, _) => e.insert(ToggleButton),
        (Action::Ships, _) => e.insert(FleetButton::Ships),
        (Action::Commands, _) => e.insert(FleetButton::Commands),
        (Action::Chat, _) => e.insert(FleetButton::Chat),
        (Action::Movement, _) => e.insert(MovementButton),
        (Action::Ship, _) => e.insert(ShipIconButton),
        (Action::Map, _) => e.insert(RadarButton),
        (Action::EngineDial, _) => e.insert((EngineDial, bevy::ui::RelativeCursorPosition::default())),
        (Action::Attack, _) => e.insert(FleetButton::Attack),
        (Action::CeaseFire, _) => e.insert(FleetButton::CeaseFire),
        (Action::SpeedSlower, _) => e.insert(SpeedButton::Slower),
        (Action::SpeedFaster, _) => e.insert(SpeedButton::Faster),
        (Action::Engine(o), _) | (Action::Item, Some(Item::Engine(o))) => e.insert(EngineTab(o)),
        (Action::Formation(f), _) => e.insert(FleetButton::Formation(f)),
        (Action::Item, Some(Item::Gun(i))) => match banks.get(i) {
            Some(bank) => e.insert(GunButton(*bank)),
            None => e,
        },
        (Action::Item, Some(Item::Fleet(i))) => e.insert(FleetButton::Slot(i)),
        (Action::Item, Some(Item::Formation(f))) => e.insert(FleetButton::Formation(f)),
        (Action::Item, Some(Item::Player(i))) => e.insert(crate::alliance::RosterName(i)),
        (Action::Alliance, Some(Item::Player(i))) => e.insert(crate::alliance::AllianceIcon(i)),
        (Action::JournalPrev, _) => e.insert(crate::menu::journal::JournalButton::Prev),
        (Action::JournalNext, _) => e.insert(crate::menu::journal::JournalButton::Next),
        (Action::JournalExit, _) => e.insert(crate::menu::journal::JournalButton::Exit),
        // Refused by the file check: a player's action outside a repeat over players.
        (Action::Alliance, _) => e,
        // Refused by the file check: an item action outside a repeat.
        (Action::Item, _) => e,
    };
}

fn font_path(layout: &Layout, name: Option<&str>) -> String {
    name.and_then(|n| layout.fonts.get(n).cloned().or_else(|| n.ends_with(".otf").then(|| n.to_string()))).unwrap_or_else(|| "fonts/Sans.otf".into())
}

fn spawn_text(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, base: &Style, item: Option<Item>) {
    let sc = scope(item);
    let template = w.text.as_deref().map(|t| Template::parse(t, sc).0).unwrap_or_default();
    let tint = c.snap.tint_of(base.tint.as_ref(), item);
    let colour = w.colour.as_deref().map_or(Color::WHITE, |s| c.snap.colour(s, item));
    let (a, b) = (colour.to_linear(), tint.to_linear());
    let colour = Color::LinearRgba(LinearRgba::new(a.red * b.red, a.green * b.green, a.blue * b.blue, a.alpha * b.alpha));
    let justify = match w.align.as_deref() {
        Some("left") | Some("start") => Justify::Left,
        Some("right") | Some("end") => Justify::Right,
        _ => Justify::Center,
    };
    let size = w.font_size.unwrap_or(16.0) * c.u;
    let wrap = w.wrap == Some(true);
    let width = if wrap { Val::Percent(100.0) } else { Val::Auto };
    // A struck text stands in a box as wide as it, the line across that box's middle.
    let parent = match &w.strike {
        Some(st) => {
            let skin = hl::skin_of(w.skin.as_deref(), c.skin);
            let thick = c.resolve(&st.width.as_pair(), skin, item)[1];
            let line = Node { position_type: PositionType::Absolute, left: Val::ZERO, right: Val::ZERO, top: Val::Percent(50.0), height: px(thick, c.u), ..default() };
            let colour = c.snap.colour(&st.colour, item);
            let boxed = commands.spawn((Node { flex_shrink: 0.0, width, ..default() }, ChildOf(parent), FocusPolicy::Pass)).id();
            commands.spawn((line, BackgroundColor(colour), ChildOf(boxed), FocusPolicy::Pass, ZIndex(1)));
            boxed
        }
        None => parent,
    };
    let mut e = commands.spawn((
        Text::new(c.snap.fill(&template, item)),
        TextFont { font: c.assets.load(font_path(c.layout, w.font.as_deref())).into(), font_size: FontSize::Px(size), ..default() },
        TextColor(colour),
        TextLayout::new(justify, if wrap { LineBreak::WordBoundary } else { LineBreak::NoWrap }),
        Node { flex_shrink: 0.0, width, ..default() },
        ChildOf(parent),
        FocusPolicy::Pass,
    ));
    if template.is_live() {
        e.insert(BoundText { template, item });
    }
    if let Some(t) = bound_tint(w.colour.as_deref(), item) {
        e.insert(t);
    }
}

/// A `slice` image: the group's strip in the widget's art set as one 9-slice node over the widget's box (caps kept, middle stretched).
/// A group or a strip the import lacks draws nothing.
fn spawn_slice(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, skin: &'static str, base: &Style, item: Option<Item>) -> Option<Entity> {
    let mut img = crate::sprites::slice(c.assets, w.slice.as_deref()?, skin, "nocursor")?;
    img.color = c.snap.tint_of(base.tint.as_ref(), item);
    // Under the widget's children, over its whole box (a row's padding included).
    let full = Node { position_type: PositionType::Absolute, left: Val::ZERO, top: Val::ZERO, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    let mut e = commands.spawn((img, full, ChildOf(parent), FocusPolicy::Pass));
    if let Some(t) = bound_tint(base.tint.as_ref().and_then(hl::TintSpec::colour), item) {
        e.insert(t);
    }
    Some(e.id())
}

/// A panel's, row's or column's `sprite`: its idle art stretched over the whole box (a row's padding included), under its children,
/// placed by its trim in its untrimmed box (the name plate's centre piece, as wide as the name).
fn spawn_backdrop(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, skin: &'static str, base: &Style, item: Option<Item>) -> Option<Entity> {
    let name = c.fill(&Template::parse(w.sprite.as_deref()?, scope(item)).0, item);
    let art = crate::sprites::sprite_in(c.assets, skin, &name, crate::sprites::IDLE)?;
    // Across, shares of the box (its width may follow its contents). Down, with a known height (`size`, else `min`), whole px as an
    // image's art is placed (so the plate's centre lines up with the pieces beside it); else shares too.
    let tall = w.size.as_ref().or(w.min.as_ref()).map(|p| c.resolve(p, skin, item)[1] / c.k());
    let view = art.fit(Vec2::new(art.size.x, tall.unwrap_or(art.size.y)));
    let [left, top, width, height] = view.fractions();
    let mut node = Node { position_type: PositionType::Absolute, left, top, width, height, ..default() };
    if tall.is_some() {
        let (_, h, m) = view.geometry(c.u * c.k(), UiRect::DEFAULT);
        (node.top, node.height) = (m.top, h);
    }
    let img = ImageNode { color: c.snap.tint_of(base.tint.as_ref(), item), image_mode: NodeImageMode::Stretch, rect: view.rect, ..ImageNode::new(art.image.clone()) };
    Some(commands.spawn((img, node, ChildOf(parent), FocusPolicy::Pass)).id())
}

fn spawn_image(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, base: &Style, item: Option<Item>) -> Entity {
    let sc = scope(item);
    let tint = c.snap.tint_of(base.tint.as_ref(), item);
    let bound_tint = bound_tint(base.tint.as_ref().and_then(hl::TintSpec::colour), item);
    let full = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    // `contain`, `cover` and `none` keep the picture's shape: `fit` sizes it once its size is known.
    let fit = match w.fit.as_deref() {
        Some("contain") => Some(Fit::Contain),
        Some("cover") => Some(Fit::Cover),
        Some("none") => Some(Fit::None),
        _ => None,
    };
    let mut e = match Source::parse(w.src.as_deref().unwrap_or(""), sc).0 {
        // A picture binding follows the game, and so does a path with bindings outside a repeat (`{overlay.name}.png`); in a repeat
        // a path is filled once per item (`formation_{item.key}.png`).
        Source::Bound(picture) => {
            let img = ImageNode { color: tint, image_mode: NodeImageMode::Stretch, ..default() };
            commands.spawn((img, full, BoundImage { picture, item, last: None }, ChildOf(parent), FocusPolicy::Pass))
        }
        Source::Path(path) if item.is_none() && path.is_live() && !path.per_faction() => {
            let img = ImageNode { color: tint, image_mode: NodeImageMode::Stretch, ..default() };
            commands.spawn((img, full, BoundPath { path, last: None }, Visibility::Hidden, ChildOf(parent), FocusPolicy::Pass))
        }
        Source::Path(path) => {
            let img = ImageNode { color: tint, image_mode: NodeImageMode::Stretch, ..ImageNode::new(c.assets.load(c.fill(&path, item))) };
            commands.spawn((img, full, ChildOf(parent), FocusPolicy::Pass))
        }
    };
    if let Some(t) = bound_tint {
        e.insert(t);
    }
    if let Some(f) = fit {
        e.insert(f);
    }
    e.id()
}

/// One icon of a `radar`: contact `i` of the hostile or friendly ships, placed by `blips`. Reference px: the radar's place in its
/// parent (`at`, unrounded), its centre and full-range radius inside it, and the icon's untrimmed size.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
struct Blip {
    friendly: bool,
    i: usize,
    at: Vec2,
    centre: Vec2,
    radius: f32,
    size: Vec2,
}

/// A radar's icons: `MAX_CONTACTS` nodes per side, hidden until `blips` gives them a contact.
fn spawn_radar(commands: &mut Commands, c: &Ctx, radar: Entity, w: &Widget, skin: &'static str, at: Vec2, size: Vec2) {
    let s = c.u * c.k();
    for (kind, friendly) in [("enemy", false), ("friend", true)] {
        let Some(art) = w.icons.get(kind).and_then(|i| i.sprite.as_deref()).and_then(|n| crate::sprites::sprite_in(c.assets, skin, n, crate::sprites::IDLE)) else {
            continue;
        };
        let mut node = Node { position_type: PositionType::Absolute, ..default() };
        art.own().place(&mut node, s, UiRect::DEFAULT);
        let blip = Blip { friendly, i: 0, at, centre: size / 2.0, radius: size.x * w.range.unwrap_or(0.5), size: art.size };
        for i in 0..crate::panels::MAX_CONTACTS {
            commands.spawn((Blip { i, ..blip }, art.image_node(), node.clone(), Visibility::Hidden, ChildOf(radar), FocusPolicy::Pass));
        }
    }
}

/// Where a radar icon stands in its radar's node, in px: the contact's offset (x starboard, y ahead; length 1 at full range) from
/// the centre, ahead up. Placed from the radar's parent and less the radar's own rounded place, as the classic HUD placed its
/// contacts in the compass.
fn blip_place(b: &Blip, v: Vec2, s: f32) -> Vec2 {
    let p = b.at + b.centre + Vec2::new(v.x, -v.y) * b.radius - b.size / 2.0;
    (p * s).round() - (b.at * s).round()
}

/// Shows each radar icon on its contact of the shared `Contacts` (what the radar shows is shared code).
fn blips(window: Single<&Window, With<bevy::window::PrimaryWindow>>, found: Res<crate::panels::Contacts>, mut q: Query<(&Blip, &mut Node, &mut Visibility)>) {
    let s = window.height().max(1.0) / REF_H;
    for (b, mut node, mut vis) in &mut q {
        let Some(v) = (if b.friendly { &found.friendly } else { &found.hostile }).get(b.i) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let p = blip_place(b, *v, s);
        if (node.left, node.top) != (Val::Px(p.x), Val::Px(p.y)) {
            (node.left, node.top) = (Val::Px(p.x), Val::Px(p.y));
        }
    }
}

/// `flip`: the sprite mirrored across x, y (`sprite_art` places the art mirrored by the node's flags).
fn flip_of(w: &Widget) -> (bool, bool) {
    let f = w.flip.as_deref().unwrap_or("");
    (f.contains('x'), f.contains('y'))
}

/// One copy of a `scroll` image: its slot (which picks its place and speed) and its speed in px a second.
#[derive(Component)]
struct Scrolling {
    slot: u32,
    speed: f32,
    /// Strewn over its parent yet (once the parent has a size).
    placed: bool,
}

/// Pseudo-random in [0, 1) from a copy's slot and a salt (only the spread matters): the classic map's, so the alien text stands
/// where it stood.
fn scroll_rnd(i: u32, salt: u32) -> f32 {
    ((i.wrapping_add(1).wrapping_mul(2654435761) ^ salt.wrapping_mul(40503)).wrapping_mul(2246822519) >> 8) as f32 / 16_777_216.0
}

/// Moves each `scroll` copy right on real time, back past its parent's left edge once it has left on the right; strews it over its
/// parent first.
fn scroll(time: Res<Time<Real>>, mut q: Query<(&mut Scrolling, &mut Node, &ComputedNode, &ChildOf)>, parents: Query<&ComputedNode>) {
    for (mut s, mut node, own, parent) in &mut q {
        let Ok(p) = parents.get(parent.parent()) else { continue };
        let size = p.size() * p.inverse_scale_factor();
        if size.x <= 0.0 {
            continue;
        }
        let x = match node.left {
            Val::Px(x) if s.placed => x + s.speed * time.delta_secs(),
            _ => {
                s.placed = true;
                node.top = Val::Px(scroll_rnd(s.slot, 2) * size.y);
                scroll_rnd(s.slot, 1) * size.x
            }
        };
        node.left = Val::Px(if x > size.x { -own.size().x * own.inverse_scale_factor() } else { x });
    }
}

/// A widget's retail sprite: what it shows when, and the node that draws it (`sprite_art` swaps the art).
#[derive(Component)]
struct SpriteArt {
    sprite: Source,
    on: Option<Source>,
    states: bool,
    idle: bool,
    skin: &'static str,
    item: Option<Item>,
    /// An animation's sprites (empty: `sprite` alone), and what picks the one shown.
    frames: Vec<Source>,
    clock: Option<hl::Clock>,
    /// The frames' pictures, loaded when the widget is built and kept, so that a frame shows the first time it is due (one loaded
    /// on demand would draw nothing until it has loaded, as the classic HUD's preloaded frames never did).
    #[allow(dead_code)] // only held
    held: Vec<Handle<Image>>,
    image: Entity,
    /// The widget's box in reference px, which the art fills (`None`: the node's box, a widget sized by its contents).
    to: Option<Vec2>,
    /// `crop`: the part of the sprite's untrimmed box drawn, from its top-left, in reference px (the widget's box).
    crop: Option<Vec2>,
    /// `fit: "stretch"`: the art stretched over its box to the pixel (Bevy's `Stretch`), not drawn at its own shape inside it.
    stretch: bool,
    /// Art px per window height: reference px (`REF_H`), or the front-end canvas's own px (`units: "canvas"`).
    art_h: f32,
    /// The sprite and cursor state last drawn.
    last: Option<(Option<String>, usize)>,
}

/// The art of a cursor state, by `crate::pointer` state: off, over, down.
const STATES: [&str; 3] = [crate::sprites::IDLE, "CursorOver", "CursorDown"];

/// The node a widget's sprite is drawn on: the widget's whole box (`box_px`), the art placed in it by its trim when it is drawn.
#[allow(clippy::too_many_arguments)]
fn spawn_sprite(
    commands: &mut Commands,
    c: &Ctx,
    widget: Entity,
    w: &Widget,
    sprite: Source,
    frames: Vec<Source>,
    skin: &'static str,
    box_px: [Val; 2],
    to: Option<Vec2>,
    crop: Option<Vec2>,
    base: &Style,
    item: Option<Item>,
) -> Entity {
    let sc = scope(item);
    let tint = c.snap.tint_of(base.tint.as_ref(), item);
    let node = Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), width: box_px[0], height: box_px[1], ..default() };
    let (flip_x, flip_y) = flip_of(w);
    let img = ImageNode { color: tint, flip_x, flip_y, ..default() };
    let mut e = commands.spawn((img, node, Visibility::Hidden, ChildOf(widget), FocusPolicy::Pass));
    if let Some(t) = bound_tint(base.tint.as_ref().and_then(hl::TintSpec::colour), item) {
        e.insert(t);
    }
    let image = e.id();
    // A fixed name with `{skin}` in it is filled for the art set of this tree now.
    let fixed = |s: Source| match s {
        Source::Path(t) if !t.is_live() || t.0.iter().all(|p| matches!(p, hl::Piece::Plain(_) | hl::Piece::Bound(hl::Text::Skin | hl::Text::Faction))) => {
            Source::Path(Template(vec![hl::Piece::Plain(c.fill(&t, item))]))
        }
        s => s,
    };
    commands.entity(widget).insert(SpriteArt {
        sprite: fixed(sprite),
        on: w.on_sprite.as_deref().map(|s| fixed(Source::parse(s, sc).0)),
        states: w.states.unwrap_or(w.kind == "button"),
        stretch: w.fit.as_deref() == Some("stretch"),
        art_h: c.unit_h() / c.k(),
        idle: w.idle.unwrap_or(true),
        skin,
        item,
        held: frames
            .iter()
            .filter_map(|f| match fixed(f.clone()) {
                Source::Path(t) if !t.is_live() => crate::sprites::sprite_in(c.assets, skin, &c.fill(&t, item), crate::sprites::IDLE).map(|s| s.image),
                _ => None,
            })
            .collect(),
        frames: frames.into_iter().map(&fixed).collect(),
        clock: w.clock(sc),
        image,
        to,
        crop,
        last: None,
    });
    image
}

impl Snap {
    /// The sprite name a sprite source shows now.
    fn sprite(&self, s: &Source, item: Option<Item>) -> Option<String> {
        match s {
            Source::Bound(p) => self.image(*p, item),
            Source::Path(t) => Some(self.fill(t, item)),
        }
    }
}

/// Which sprite a widget shows and in which cursor state: its `on_sprite` while `active` holds, else nothing while idle when it
/// has `idle: false`, else its sprite; the hover/pressed art only with `states`.
fn sprite_shown(art: &SpriteArt, on: bool, pointer: usize, snap: &Snap) -> (Option<String>, usize) {
    let pointer = if art.states { pointer } else { 0 };
    match &art.on {
        Some(s) if on => (snap.sprite(s, art.item), pointer),
        _ if pointer == 0 && !art.idle => (None, 0),
        _ => (snap.sprite(art.frames.get(frame(art, snap)).unwrap_or(&art.sprite), art.item), pointer),
    }
}

/// The frame of an animation shown now: by its value, or by game time at its `fps` (0 when it is not animated).
fn frame(art: &SpriteArt, snap: &Snap) -> usize {
    let n = art.frames.len();
    match art.clock {
        _ if n == 0 => 0,
        Some(hl::Clock::By(v)) => (snap.value(v, art.item).clamp(0.0, 1.0) * (n - 1) as f32).round() as usize,
        // Counted in frame lengths, as the classic HUD counted its 0.1 s frames (`t * fps` steps a frame early now and then).
        Some(hl::Clock::Fps(fps, real)) => ((if real { snap.real_clock } else { snap.clock }) / (1.0 / fps)) as usize % n,
        None => 0,
    }
}

/// Draws each widget's sprite for its state, trim-aware in the widget's box (swapping the art never moves the box).
#[allow(deprecated)] // Interaction, see pointer.rs
fn sprite_art(
    snap: Res<Snap>,
    assets: Res<AssetServer>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    mut q: Query<(&mut SpriteArt, &Live, Option<&Interaction>)>,
    mut images: Query<(&mut ImageNode, &mut Node, &mut Visibility), Without<SpriteArt>>,
) {
    for (mut art, live, interaction) in &mut q {
        let s = window.height().max(1.0) / art.art_h;
        let pointer = interaction.map_or(0, |i| match crate::pointer::of(i) {
            crate::pointer::Pointer::Off => 0,
            crate::pointer::Pointer::Over => 1,
            crate::pointer::Pointer::Down => 2,
        });
        let on = live.active.as_ref().is_some_and(|c| snap.cond(c, live.item));
        let shown = sprite_shown(&art, on, pointer, &snap);
        if art.last.as_ref() == Some(&shown) {
            continue;
        }
        let Ok((mut img, mut node, mut vis)) = images.get_mut(art.image) else { continue };
        match shown.0.as_deref().and_then(|n| crate::sprites::sprite_in(&assets, art.skin, n, STATES[shown.1])) {
            Some(sprite) => {
                // `Auto` keeps the picture's shape in its box, as the classic HUD drew its sprites: their rounded boxes are a
                // fraction of a pixel off the art's shape, so stretching them all would move their pixels, and art drawn in a
                // box of another shape (the star map's world lines) keeps its own.
                let mode = if art.stretch { NodeImageMode::Stretch } else { NodeImageMode::Auto };
                if img.image_mode != mode {
                    img.image_mode = mode;
                }
                match (art.crop, art.to) {
                    // Cut to the widget's box, stretched over the node's box as drawn, as the classic bar's `show_region`.
                    (Some(region), _) => sprite.show_region(&mut img, &mut node, s, Rect::from_corners(Vec2::ZERO, region)),
                    (None, Some(to)) => sprite.fit(to).flipped(img.flip_x, img.flip_y).show(&sprite.image, &mut img, &mut node, s, UiRect::DEFAULT),
                    (None, None) => sprite.show(&mut img, &mut node, s),
                }
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
        art.last = Some(shown);
    }
}

/// A picture that keeps its shape in its widget's box: whole and centred (`contain`), or filling it, centred and cut (`cover`).
#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum Fit {
    Contain,
    Cover,
    /// The picture's own size in px, centred.
    None,
}

/// Where a picture of `image` px stands in a box of `outer` px: its top-left and size.
fn fitted(fit: Fit, image: Vec2, outer: Vec2) -> (Vec2, Vec2) {
    if image.x <= 0.0 || image.y <= 0.0 {
        return (Vec2::ZERO, outer);
    }
    let (kx, ky) = (outer.x / image.x, outer.y / image.y);
    let k = match fit {
        Fit::Contain => kx.min(ky),
        Fit::Cover => kx.max(ky),
        Fit::None => 1.0,
    };
    let size = image * k;
    ((outer - size) / 2.0, size)
}

/// Sizes `contain` and `cover` pictures in their boxes (again when the picture or the box changes).
fn fit(images: Res<Assets<Image>>, boxes: Query<&ComputedNode>, mut q: Query<(&Fit, &ImageNode, &mut Node, &ChildOf)>) {
    for (f, img, mut node, parent) in &mut q {
        let Ok(outer) = boxes.get(parent.parent()) else { continue };
        let Some(size) = img.rect.map(|r| r.size()).or_else(|| images.get(&img.image).map(|i| i.size_f32())) else { continue };
        let (at, size) = fitted(*f, size, outer.size() * outer.inverse_scale_factor());
        let want = [Val::Px(at.x), Val::Px(at.y), Val::Px(size.x), Val::Px(size.y)];
        if [node.left, node.top, node.width, node.height] != want {
            [node.left, node.top, node.width, node.height] = want;
        }
    }
}

fn first_colour(p: &Paint, snap: &Snap, item: Option<Item>) -> Color {
    match p {
        Paint::Colour(c) => snap.colour(c, item),
        Paint::Gradient(g) => hl::stops(&g.stops).first().map_or(Color::WHITE, |s| s.0),
    }
}

/// A paint as a Bevy gradient, or `None` for a plain colour.
fn gradient(p: &Paint) -> Option<bevy::ui::Gradient> {
    use bevy::ui::{AngularColorStop, ColorStop, ConicGradient, Gradient, LinearGradient, RadialGradient, RadialGradientShape, UiPosition};
    let Paint::Gradient(g) = p else { return None };
    let st = hl::stops(&g.stops);
    if let Some(c) = g.radial {
        let pos = UiPosition::anchor(Vec2::new(c[0] - 0.5, c[1] - 0.5));
        return Some(Gradient::Radial(RadialGradient::new(pos, RadialGradientShape::FarthestCorner, st.iter().map(|(c, t)| ColorStop::percent(*c, t * 100.0)).collect())));
    }
    if let Some(start) = g.conic {
        let mut cg = ConicGradient::new(UiPosition::CENTER, st.iter().map(|(c, t)| AngularColorStop::new(*c, t * std::f32::consts::TAU)).collect());
        cg.start = start.to_radians();
        return Some(Gradient::Conic(cg));
    }
    // CSS angles: 0 points up (bottom to top); the layout's 0 is top to bottom.
    let angle = (g.linear.unwrap_or(0.0) + 180.0).to_radians();
    Some(Gradient::Linear(LinearGradient { angle, stops: st.iter().map(|(c, t)| ColorStop::percent(*c, t * 100.0)).collect(), ..default() }))
}

fn spawn_gauge(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, base: &Style, item: Option<Item>) {
    let value = w.value.as_deref().and_then(|v| hl::Value::parse(v, scope(item)).ok());
    // PROVISIONAL: a gauge's colour binding is read when the gauge is built (a label's are built per ship).
    let fill = base.fill.clone().unwrap_or(Paint::Colour("#ffffff".into()));
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    if w.shape.as_deref() == Some("arc") {
        let from = w.from.as_ref().and_then(|v| v.as_f64()).unwrap_or(-120.0) as f32;
        let to = w.to.unwrap_or(120.0);
        let width = px(w.width.unwrap_or(3.0), c.u);
        let ring = || Node { border: UiRect::all(width), border_radius: BorderRadius::MAX, ..full() };
        if let Some(track) = &w.track {
            commands.spawn((ring(), arc_border(from, to, 1.0, first_colour(track, c.snap, item)), ChildOf(parent), FocusPolicy::Pass));
        }
        let colour = first_colour(&fill, c.snap, item);
        commands.spawn((
            ring(),
            arc_border(from, to, 0.0, colour),
            GaugeFill { value, item, kind: GaugeKind::Arc { from, to, colour }, last: -1.0 },
            ChildOf(parent),
            FocusPolicy::Pass,
        ));
        return;
    }
    let edge: &'static str = match w.from.as_ref().and_then(|v| v.as_str()) {
        Some("right") => "right",
        Some("top") => "top",
        Some("bottom") => "bottom",
        _ => "left",
    };
    if let Some(track) = &w.track {
        let mut n = full();
        shape_node(&mut n, base, c.u);
        let mut t = commands.spawn((n, ChildOf(parent), FocusPolicy::Pass));
        paint_background(&mut t, track, c.snap, item);
    }
    let mut n = full();
    shape_node(&mut n, base, c.u);
    n.border = UiRect::ZERO;
    match edge {
        "right" => n.right = Val::Px(0.0),
        "bottom" => n.bottom = Val::Px(0.0),
        _ => {}
    }
    let mut f = commands.spawn((n, GaugeFill { value, item, kind: GaugeKind::Bar(edge), last: -1.0 }, ChildOf(parent), FocusPolicy::Pass));
    paint_background(&mut f, &fill, c.snap, item);
}

/// `shape: "crop"`: the sprite in the widget's box (its untrimmed box), of which `gauges` shows the part the value says from `from`.
/// Its node is the picture; the tint is the widget's.
#[allow(clippy::too_many_arguments)]
fn spawn_crop(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, skin: &'static str, at: Vec2, base: &Style, item: Option<Item>) -> Entity {
    let value = w.value.as_deref().and_then(|v| hl::Value::parse(v, scope(item)).ok());
    let edge: &'static str = match w.from.as_ref().and_then(|v| v.as_str()) {
        Some("top") => "top",
        Some("left") => "left",
        Some("right") => "right",
        _ => "bottom",
    };
    let name = w.sprite.as_deref().map(|s| c.fill(&Template::parse(s, scope(item)).0, item)).unwrap_or_default();
    let art = crate::sprites::sprite_in(c.assets, skin, &name, crate::sprites::IDLE);
    let image = ImageNode { color: c.snap.tint_of(base.tint.as_ref(), item), image: art.as_ref().map(|a| a.image.clone()).unwrap_or_default(), ..default() };
    let node = Node { position_type: PositionType::Absolute, width: Val::Px(0.0), height: Val::Px(0.0), ..default() };
    commands.spawn((image, node, GaugeFill { value, item, kind: GaugeKind::Crop(edge, art, at), last: -1.0 }, ChildOf(parent), FocusPolicy::Pass)).id()
}

/// The part of a `size` box (reference px) `v` of the way from `edge`, its length rounded to whole reference px as the classic bars
/// are.
fn crop_region(size: Vec2, edge: &str, v: f32) -> Rect {
    let along = |len: f32| (len * v.clamp(0.0, 1.0)).round();
    match edge {
        "top" => Rect::new(0.0, 0.0, size.x, along(size.y)),
        "left" => Rect::new(0.0, 0.0, along(size.x), size.y),
        "right" => Rect::new(size.x - along(size.x), 0.0, size.x, size.y),
        _ => Rect::new(0.0, size.y - along(size.y), size.x, size.y),
    }
}

/// A ring border filled from `from` over `share` of the way to `to` (degrees clockwise from up).
fn arc_border(from: f32, to: f32, share: f32, colour: Color) -> BorderGradient {
    use bevy::ui::{AngularColorStop, ConicGradient, Gradient, UiPosition};
    let span = ((to - from) * share.clamp(0.0, 1.0)).to_radians().max(0.0);
    let mut g = ConicGradient::new(
        UiPosition::CENTER,
        vec![
            AngularColorStop::new(colour, 0.0),
            AngularColorStop::new(colour, span),
            AngularColorStop::new(Color::NONE, span),
            AngularColorStop::new(Color::NONE, std::f32::consts::TAU),
        ],
    );
    g.start = from.to_radians();
    BorderGradient(vec![Gradient::Conic(g)])
}

/// The box keys of a style (radius and border width) on a node.
fn shape_node(n: &mut Node, s: &Style, u: f32) {
    n.border_radius = match &s.radius {
        None => BorderRadius::ZERO,
        Some(Radius::All(r)) => BorderRadius::all(px(*r, u)),
        Some(Radius::Corners([a, b, cc, d])) => {
            BorderRadius { top_left: px(*a, u).into(), top_right: px(*b, u).into(), bottom_right: px(*cc, u).into(), bottom_left: px(*d, u).into() }
        }
        // "round"; any other word is reported when the file loads.
        Some(Radius::Word(_)) => BorderRadius::MAX,
    };
    n.border = s.edge.as_ref().map_or(UiRect::ZERO, |e| UiRect::all(Val::Px((e.1 * u).max(1.0).round())));
}

/// A paint as the node's background (a colour binding filled for `item`).
fn paint_background(e: &mut EntityCommands, p: &Paint, snap: &Snap, item: Option<Item>) {
    match gradient(p) {
        Some(g) => e.insert((bevy::ui::BackgroundGradient(vec![g]), BackgroundColor(Color::NONE))),
        None => e.insert((BackgroundColor(first_colour(p, snap, item)), bevy::ui::BackgroundGradient(vec![]))),
    };
}

fn faded(c: Color, opacity: f32) -> Color {
    c.with_alpha(c.alpha() * opacity)
}

/// Everything a style draws, on a node built earlier (fill only where the widget is not a gauge).
fn paint_style(e: &mut EntityCommands, s: &Style, u: f32, paints_fill: bool, snap: &Snap, item: Option<Item>) {
    let o = snap.opacity(s.opacity.as_ref(), item);
    if paints_fill {
        match &s.fill {
            Some(Paint::Colour(c)) => e.insert((BackgroundColor(faded(snap.colour(c, item), o)), bevy::ui::BackgroundGradient(vec![]))),
            Some(p @ Paint::Gradient(_)) => e.insert((bevy::ui::BackgroundGradient(gradient(p).into_iter().collect()), BackgroundColor(Color::NONE))),
            None => e.insert((BackgroundColor(Color::NONE), bevy::ui::BackgroundGradient(vec![]))),
        };
    }
    match &s.edge {
        Some((Paint::Colour(c), _)) => e.insert((BorderColor::all(faded(snap.colour(c, item), o)), BorderGradient(vec![]))),
        Some((p @ Paint::Gradient(_), _)) => e.insert((BorderColor::all(Color::NONE), BorderGradient(gradient(p).into_iter().collect()))),
        None => e.insert((BorderColor::all(Color::NONE), BorderGradient(vec![]))),
    };
    let shadows = match &s.shadow {
        None => vec![],
        Some(Shadows::One(c, x, y, b)) => vec![(c.clone(), *x, *y, *b)],
        Some(Shadows::Many(v)) => v.clone(),
    };
    e.insert(BoxShadow(
        shadows
            .into_iter()
            .map(|(c, x, y, b)| ShadowStyle { color: faded(snap.colour(&c, item), o), x_offset: px(x, u), y_offset: px(y, u), spread_radius: Val::ZERO, blur_radius: px(b, u) })
            .collect(),
    ));
}

// ---- every frame -------------------------------------------------------------------------------------------------------

#[allow(deprecated)] // Interaction, see pointer.rs
fn apply(
    mut commands: Commands,
    snap: Res<Snap>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    mut q: Query<(Entity, &mut Live, &mut Node, &mut Visibility, Option<&Interaction>)>,
    mut art: Query<&mut ImageNode>,
) {
    for (e, mut live, mut node, mut vis, interaction) in &mut q {
        let u = window.height().max(1.0) / live.unit_h;
        let shown = live.show.as_ref().is_none_or(|c| snap.cond(c, live.item));
        vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        let display = if shown { live.display } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        // A menu slot is hovered by the menu's own hit test (its boxes take no clicks).
        let slot_hover = matches!((live.item, &snap.menu), (Some(Item::Slot(i)), Some(m)) if m.hover == Some(i));
        let pointer = if slot_hover {
            1
        } else {
            interaction.map_or(0, |i| match crate::pointer::of(i) {
                crate::pointer::Pointer::Off => 0,
                crate::pointer::Pointer::Over => 1,
                crate::pointer::Pointer::Down => 2,
            })
        };
        let on = live.active.as_ref().is_some_and(|c| snap.cond(c, live.item));
        // A labelled ship's colour is part of the state: its owner (or the mission's banner) can change.
        let tint = snap.ship_of(live.item).map_or(0, |s| u32::from_be_bytes(s.colour.to_srgba().to_u8_array()));
        let when = live.when.iter().enumerate().filter(|(_, (c, _))| snap.cond(c, live.item)).fold(0u64, |m, (i, _)| m | 1 << i.min(63));
        // An opacity by a value repaints as the value changes (to a thousandth).
        let fade = match &live.style.opacity {
            Some(hl::Opacity::By(_)) => (snap.opacity(live.style.opacity.as_ref(), live.item) * 1000.0).round() as u32,
            _ => 0,
        };
        let state = (pointer, on, tint, when, fade);
        if live.last != Some(state) {
            live.last = Some(state);
            let s = live.styled(pointer, on, when);
            shape_node(&mut node, &s, u);
            paint_style(&mut commands.entity(e), &s, u, live.paints_fill, &snap, live.item);
            live.style = s;
        }
        // A tint by a value changes every frame.
        if let Some(mut img) = live.art.and_then(|a| art.get_mut(a).ok()) {
            let tint = snap.tint_of(live.style.tint.as_ref(), live.item);
            if img.color != tint {
                img.color = tint;
            }
        }
    }
}

impl Live {
    /// The widget's style in a state: its own, then `on` while active, its pointer state's, and the `when` entries in `when` (a
    /// bit per entry that holds).
    fn styled(&self, pointer: u8, on: bool, when: u64) -> Style {
        let live = self;
        let mut s = live.base.clone();
        if on && let Some(st) = &live.on {
            s = s.merged(st);
        }
        match pointer {
            1 => {
                if let Some(st) = &live.hover {
                    s = s.merged(st);
                }
            }
            2 => {
                if let Some(st) = live.pressed.as_ref().or(live.hover.as_ref()) {
                    s = s.merged(st);
                }
            }
            _ => {}
        }
        for (i, (_, st)) in live.when.iter().enumerate() {
            if when & (1 << i.min(63)) != 0 {
                s = s.merged(st);
            }
        }
        s
    }
}

fn gauges(
    snap: Res<Snap>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    mut q: Query<(&mut GaugeFill, &mut Node, Option<&mut BorderGradient>, Option<&mut ImageNode>, Option<&mut Visibility>)>,
) {
    let s = window.height().max(1.0) / REF_H;
    for (mut g, mut node, border, image, vis) in &mut q {
        let v = g.value.map_or(0.0, |v| snap.value(v, g.item)).clamp(0.0, 1.0);
        if (v - g.last).abs() < 0.002 {
            continue;
        }
        g.last = v;
        match g.kind.clone() {
            GaugeKind::Bar(edge) => {
                if matches!(edge, "top" | "bottom") {
                    node.height = Val::Percent(v * 100.0);
                } else {
                    node.width = Val::Percent(v * 100.0);
                }
            }
            GaugeKind::Arc { from, to, colour } => {
                if let Some(mut b) = border {
                    *b = arc_border(from, to, v, colour);
                }
            }
            GaugeKind::Crop(edge, art, at) => {
                let (Some(art), Some(mut img)) = (art, image) else { continue };
                let region = crop_region(art.size, edge, v);
                let view = art.view(region, region.size());
                let (width, height, margin) = view.geometry(s, UiRect::DEFAULT);
                // The widget stands at `px(at)`; the part at `px(at + its corner)` from the same parent corner.
                let from = |a: f32, d: f32| Val::Px(((a + d) * s).round() - (a * s).round());
                let (left, top) = (from(at.x, region.min.x), from(at.y, region.min.y));
                if (node.left, node.top, node.width, node.height, node.margin) != (left, top, width, height, margin) {
                    (node.left, node.top, node.width, node.height, node.margin) = (left, top, width, height, margin);
                }
                if img.rect != view.rect {
                    img.rect = view.rect;
                }
                if let Some(mut vis) = vis {
                    vis.set_if_neq(if region.size().min_element() > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
                }
            }
        }
    }
}

fn tints(snap: Res<Snap>, mut texts: Query<(&BoundTint, &mut TextColor)>, mut images: Query<(&BoundTint, &mut ImageNode), Without<TextColor>>) {
    for (b, mut c) in &mut texts {
        let next = snap.tint(b.tint, b.item);
        if c.0 != next {
            c.0 = next;
        }
    }
    for (b, mut img) in &mut images {
        let next = snap.tint(b.tint, b.item);
        if img.color != next {
            img.color = next;
        }
    }
}

fn texts(snap: Res<Snap>, mut q: Query<(&BoundText, &mut Text)>) {
    for (b, mut t) in &mut q {
        let next = snap.fill(&b.template, b.item);
        if t.0 != next {
            t.0 = next;
        }
    }
}

/// An image's overlay path with live bindings (outside a repeat): the file it names now, `None` while a binding in it is empty.
#[derive(Component)]
struct BoundPath {
    path: Template,
    last: Option<String>,
}

impl Snap {
    /// The path a live template names now, `None` while one of its bindings is empty.
    fn path(&self, t: &Template) -> Option<String> {
        let mut empty = false;
        let path = t.fill(|b| {
            let v = self.text(b, None);
            empty |= v.is_empty();
            v
        });
        (!empty).then_some(path)
    }
}

fn paths(snap: Res<Snap>, assets: Res<AssetServer>, mut q: Query<(&mut BoundPath, &mut ImageNode, &mut Visibility)>) {
    for (mut b, mut img, mut vis) in &mut q {
        let path = snap.path(&b.path);
        if path == b.last {
            continue;
        }
        match &path {
            Some(p) => {
                img.image = assets.load(p.clone());
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                img.image = Handle::default();
                vis.set_if_neq(Visibility::Hidden);
            }
        }
        b.last = path;
    }
}

fn images(snap: Res<Snap>, assets: Res<AssetServer>, hud: Option<Res<crate::sprites::HudData>>, mut q: Query<(&mut BoundImage, &mut ImageNode, &mut Visibility)>) {
    let Some(hud) = hud else { return };
    for (mut b, mut img, mut vis) in &mut q {
        let name = snap.image(b.picture, b.item);
        if name == b.last {
            continue;
        }
        b.last = name.clone();
        match name.and_then(|n| crate::sprites::sprite(&assets, &hud, &n)) {
            Some(art) => {
                img.image = art.image;
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_copies_are_strewn_over_their_parent_and_wrap_past_its_right_edge() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, scroll);
        let parent = app.world_mut().spawn(ComputedNode { size: Vec2::new(1000.0, 500.0), inverse_scale_factor: 1.0, ..default() }).id();
        let own = ComputedNode { size: Vec2::new(50.0, 10.0), inverse_scale_factor: 1.0, ..default() };
        let copies: Vec<Entity> = (0..10).map(|i| app.world_mut().spawn((Scrolling { slot: i, speed: 0.0, placed: false }, Node::default(), own, ChildOf(parent))).id()).collect();
        app.update();
        let at = |app: &App, e: Entity| {
            let n = app.world().get::<Node>(e).unwrap();
            match (n.left, n.top) {
                (Val::Px(x), Val::Px(y)) => Vec2::new(x, y),
                other => panic!("{other:?}"),
            }
        };
        let places: Vec<Vec2> = copies.iter().map(|e| at(&app, *e)).collect();
        assert_eq!(places[3], Vec2::new(scroll_rnd(3, 1) * 1000.0, scroll_rnd(3, 2) * 500.0), "the classic map's places");
        assert!(places.iter().all(|p| (0.0..1000.0).contains(&p.x) && (0.0..500.0).contains(&p.y)));
        assert!(places.windows(2).all(|w| w[0] != w[1]), "spread");
        app.world_mut().get_mut::<Node>(copies[0]).unwrap().left = Val::Px(1000.5);
        app.update();
        assert_eq!(at(&app, copies[0]).x, -50.0, "back past the left edge by its own width");
        assert_eq!(at(&app, copies[1]), places[1], "a copy at 0 px a second stays");
    }

    #[test]
    fn a_flip_mirrors_the_sprite() {
        let w = |f: Option<&str>| Widget { kind: "image".into(), flip: f.map(String::from), ..default() };
        assert_eq!(flip_of(&w(Some("x"))), (true, false));
        assert_eq!(flip_of(&w(Some("y"))), (false, true));
        assert_eq!(flip_of(&w(Some("xy"))), (true, true));
        assert_eq!(flip_of(&w(None)), (false, false));
        let v = crate::sprites::Sprite { image: Handle::default(), size: Vec2::new(10.0, 10.0), trim: crate::sprites::Trim { left: 2.0, ..default() }, scale: 1.0 }.own();
        assert_eq!(v.flipped(true, false).offset.x, 0.0, "the trimmed left edge lands on the right");
    }

    #[test]
    fn speaker_names_drop_the_mood() {
        assert_eq!(speaker_name("TalkingHead_Character_Amelia_Happy"), "Amelia");
        assert_eq!(speaker_name("TalkingHead_Character_Admiral_Hoyt_Stern"), "Admiral Hoyt");
        assert_eq!(speaker_name("TalkingHead_Character_1stMate"), "1stMate");
        assert_eq!(speaker_name("CrewFace_Navy_0"), "");
    }

    #[test]
    fn bindings_read_the_snapshot() {
        let s = Snap {
            paused: true,
            engine: EngineOrder::Full,
            ship_name: "RLS Centurion".into(),
            speed_label: "2x".into(),
            guns: vec![GunSnap { state: Some(BankState::Recharging), recharge: 0.4, ..default() }],
            ..default()
        };
        let cond = |c: &str, item| s.cond(&Cond::parse(c, scope(item)).unwrap(), item);
        assert!(cond("paused", None) && !cond("!paused", None));
        assert!(cond("engine.full", None) && !cond("engine.slow", None));
        assert!(cond("item.recharging", Some(Item::Gun(0))) && !cond("item.ready", Some(Item::Gun(0))));
        assert!(cond("item.active", Some(Item::Engine(EngineOrder::Full))));
        assert_eq!(s.value(hl::Value::GunRecharge, Some(Item::Gun(0))), 0.4);
        let (t, _) = Template::parse("{speed.label} on the {ship.name}", Scope::None);
        assert_eq!(s.fill(&t, None), "2x on the RLS Centurion", "speed.label inside a longer text");
        assert_eq!(s.text(hl::Text::ItemKey, Some(Item::Formation(Formation::LineAbreast))), "line_abreast");
    }

    #[test]
    fn contain_shows_the_whole_picture_and_cover_fills_the_box() {
        let (image, outer) = (Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0));
        assert_eq!(fitted(Fit::Contain, image, outer), (Vec2::new(0.0, 25.0), Vec2::new(100.0, 50.0)), "letterboxed, centred");
        assert_eq!(fitted(Fit::Cover, image, outer), (Vec2::new(-50.0, 0.0), Vec2::new(200.0, 100.0)), "cut at the sides, centred");
        assert_eq!(fitted(Fit::Cover, Vec2::ZERO, outer), (Vec2::ZERO, outer), "a picture not loaded yet fills the box");
    }

    #[test]
    fn the_selected_ship_binds_its_name_and_plate() {
        let s = Snap { selected_name: "Kestrel".into(), selected_other: true, ..default() };
        let (t, _) = Template::parse("{selected.name}", Scope::None);
        assert_eq!(s.fill(&t, None), "Kestrel");
        assert!(s.cond(&Cond::parse("selected.other", Scope::None).unwrap(), None));
    }

    #[test]
    fn reference_boxes_land_where_the_classic_hud_puts_its_sprites() {
        let w = Widget { kind: "image".into(), ..default() };
        // At 720 px high a reference px is 0.75 px: `Ctx::put` places a 98x99 sprite at (18, 12) at (14, 9), 74 px square.
        let n = node_for(&w, [18.0, 12.0], Some([98.0, 99.0]), 0.75, false, true);
        assert_eq!((n.left, n.top, n.width, n.height), (Val::Px(14.0), Val::Px(9.0), Val::Px(74.0), Val::Px(74.0)));
        // A bottom-anchored box keeps its own rounded height above its rounded distance from the bottom (the classic dial).
        let dial = Widget { anchor: Some("bottom-left".into()), ..w.clone() };
        let n = node_for(&dial, [76.0, -66.0], Some([86.0, 101.0]), 0.75, false, true);
        assert_eq!((n.left, n.bottom, n.height), (Val::Px(57.0), Val::Px(50.0), Val::Px(76.0)));
    }

    #[test]
    fn a_centred_reference_box_and_edge_snapped_parts_land_as_the_classic_main_bar() {
        // The Navy bar (549 px wide) at 900 px high: classic `floor((1600 - round(549 * s)) / 2)` = 542. Centred on the parent's
        // centre (50 %), its whole-pixel width rounds the half pixel down: 800 - 258.
        let bar = Widget { kind: "panel".into(), anchor: Some("bottom".into()), ..default() };
        let s = 900.0 / REF_H;
        let n = node_for(&bar, [0.0, 0.0], Some([549.0, 76.0]), s, false, true);
        assert_eq!((n.left, n.margin.left, n.width), (Val::Percent(50.0), Val::Px(-258.0), Val::Px(515.0)));
        assert_eq!(n.margin.left, Val::Px(542.0 - 800.0));
        // In layout units a centred box keeps rounding its offset as before (mods' layouts do not move).
        assert_eq!(node_for(&bar, [0.0, 0.0], Some([549.0, 76.0]), s, false, false).margin.left, px(-549.0 / 2.0, s));
        // A part box with `snap: edges` puts both edges on whole pixels, as the classic `Ctx::abs`: the Navy formations button at
        // 720 px is 46 px wide (its place and size rounded on their own would make it 47).
        let part = Widget { kind: "button".into(), snap: Some("edges".into()), ..default() };
        let n = node_for(&part, [129.0, 0.0], Some([62.0, 76.0]), 0.75, false, true);
        assert_eq!((n.left, n.width, n.height), (Val::Px(97.0), Val::Px(46.0), Val::Px(57.0)));
        assert_eq!(node_for(&Widget { snap: None, ..part }, [129.0, 0.0], Some([62.0, 76.0]), 0.75, false, true).width, Val::Px(47.0));
    }

    #[test]
    #[ignore = "needs imported assets"]
    #[allow(deprecated)] // Interaction, see pointer.rs
    fn on_the_retail_weapon_panel_only_the_gun_icons_and_the_back_take_the_pointer() {
        let lib = Library::load(crate::assets_dir());
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content").join(hl::RETAIL)).unwrap();
        let layout: Layout = serde_json::from_str(&text).unwrap();
        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .init_asset::<Image>()
            .init_asset::<bevy::text::Font>();
        let assets = app.world().resource::<AssetServer>().clone();
        let snap = Snap::default();
        let mut checked = 0;
        for (ci, class) in lib.classes.iter().enumerate().filter(|(_, c)| c.name.starts_with("Ship_Navy") && !combat::banks(&lib, c).is_empty()) {
            let banks: Vec<usize> = combat::banks(&lib, class).iter().map(|b| b.0).collect();
            let c = Ctx {
                layout: &layout,
                assets: &assets,
                u: 0.75,
                units: UNIT_H,
                skin: "Navy",
                snap: &snap,
                lib: &lib,
                ship: Some((ci, banks.clone())),
                map: None,
                solid: true,
                fleet: 0,
                players: 0,
                parent_h: None,
                screen: Vec2::ZERO,
            };
            let world = app.world_mut();
            let root = world.spawn_empty().id();
            let mut commands = world.commands();
            let panel = spawn(&mut commands, &c, root, &layout.screens.battle[0], None, false).unwrap();
            world.flush();
            let mut all = vec![];
            let mut stack = vec![panel];
            while let Some(e) = stack.pop() {
                all.push(e);
                stack.extend(world.get::<Children>(e).into_iter().flat_map(|k| k.iter()));
            }
            let mut icons: Vec<usize> = all.iter().filter_map(|e| world.get::<crate::panels::GunButton>(*e)).map(|b| b.0).collect();
            icons.sort();
            assert_eq!(
                icons,
                {
                    let mut b = banks.clone();
                    b.sort();
                    b
                },
                "{}: one icon button per bank",
                class.name
            );
            for e in &all {
                let named = world.get::<Name>(*e).map(|n| n.as_str().to_string()).unwrap_or_default();
                let takes = (world.get::<FocusPolicy>(*e), world.get::<Interaction>(*e).is_some());
                if world.get::<crate::panels::GunButton>(*e).is_some() || named == "weapons.back" {
                    assert_eq!(takes, (Some(&FocusPolicy::Block), true), "{}: {named} takes clicks", class.name);
                } else {
                    assert_eq!(takes, (Some(&FocusPolicy::Pass), false), "{}: {named} lets the pointer through", class.name);
                }
            }
            checked += 1;
        }
        assert!(checked > 0);
    }

    /// Builds the retail file's top-level part `id` in each art set (no ship) and calls `each` on every entity of it, by name.
    fn each_node_of_retail_part(id: &str, each: impl FnMut(&World, Entity, &str, &str)) {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content").join(hl::RETAIL)).unwrap();
        each_node_of_part(&serde_json::from_str(&text).unwrap(), id, each);
    }

    /// `each_node_of_retail_part` on any layout.
    fn each_node_of_part(layout: &Layout, id: &str, mut each: impl FnMut(&World, Entity, &str, &str)) {
        let lib = Library::load(crate::assets_dir());
        let part = layout.screens.battle.iter().find(|w| w.id.as_deref() == Some(id)).unwrap_or_else(|| panic!("the retail file has {id}"));
        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default())).init_asset::<Image>().init_asset::<bevy::text::Font>();
        let assets = app.world().resource::<AssetServer>().clone();
        let snap = Snap::default();
        for skin in hl::SKINS {
            let c = Ctx {
                layout,
                assets: &assets,
                u: 0.75,
                units: UNIT_H,
                skin,
                snap: &snap,
                lib: &lib,
                ship: None,
                map: None,
                solid: true,
                fleet: 0,
                players: 0,
                parent_h: None,
                screen: Vec2::ZERO,
            };
            let world = app.world_mut();
            let root = world.spawn_empty().id();
            let mut commands = world.commands();
            let top = spawn(&mut commands, &c, root, part, None, false).unwrap();
            world.flush();
            let mut stack = vec![top];
            while let Some(e) = stack.pop() {
                stack.extend(world.get::<Children>(e).into_iter().flat_map(|k| k.iter()));
                let named = world.get::<Name>(e).map(|n| n.as_str().to_string()).unwrap_or_default();
                each(world, e, &named, skin);
            }
        }
    }

    /// Whether a node takes the pointer: (blocks, has an `Interaction`).
    #[allow(deprecated)] // Interaction, see pointer.rs
    fn takes(world: &World, e: Entity) -> (Option<&FocusPolicy>, bool) {
        (world.get::<FocusPolicy>(e), world.get::<Interaction>(e).is_some())
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn on_the_retail_talking_head_only_the_housing_and_the_ship_bar_toggle_take_the_pointer() {
        let mut toggles = 0;
        each_node_of_retail_part("head", |world, e, named, skin| {
            if matches!(named, "head" | "head.toggle_arm" | "head.toggle") {
                assert_eq!(takes(world, e), (Some(&FocusPolicy::Block), true), "{skin}: {named} takes clicks");
            } else {
                assert_eq!(takes(world, e), (Some(&FocusPolicy::Pass), false), "{skin}: {named} lets the pointer through");
            }
            if matches!(world.get::<crate::panels::FleetButton>(e), Some(crate::panels::FleetButton::Ships)) {
                assert_eq!(named, "head.toggle", "{skin}");
                toggles += 1;
            }
        });
        assert_eq!(toggles, 3, "one ship-bar toggle in each art set");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn on_the_retail_compass_the_face_toggle_and_dial_take_the_pointer_and_the_radar_has_its_icons() {
        use crate::panels::{EngineDial, RadarButton, ToggleButton};
        let mut seen = std::collections::HashMap::<&str, usize>::new();
        let mut blips = 0;
        each_node_of_retail_part("compass", |world, e, named, skin| {
            let blocks = matches!(named, "compass" | "compass.face" | "compass.toggle_arm" | "compass.toggle");
            assert_eq!(takes(world, e), if blocks { (Some(&FocusPolicy::Block), true) } else { (Some(&FocusPolicy::Pass), false) }, "{skin}: {named}");
            for (marker, has) in [("compass.face", world.get::<RadarButton>(e).is_some()), ("compass.toggle", world.get::<ToggleButton>(e).is_some())] {
                if has {
                    assert_eq!(named, marker, "{skin}");
                    *seen.entry(marker).or_default() += 1;
                }
            }
            blips += usize::from(world.get::<Blip>(e).is_some());
        });
        assert_eq!(seen, std::collections::HashMap::from([("compass.face", 3), ("compass.toggle", 3)]));
        assert_eq!(blips, 3 * 2 * crate::panels::MAX_CONTACTS, "every contact of each side, in each art set");
        let mut dials = 0;
        each_node_of_retail_part("compass.dial", |world, e, named, skin| {
            if named == "compass.dial" {
                assert_eq!(takes(world, e), (Some(&FocusPolicy::Block), true), "{skin}");
                assert!(world.get::<EngineDial>(e).is_some() && world.get::<bevy::ui::RelativeCursorPosition>(e).is_some(), "{skin}: the dial reads the click's place");
                dials += 1;
            } else {
                assert_eq!(takes(world, e), (Some(&FocusPolicy::Pass), false), "{skin}: {named}");
            }
        });
        assert_eq!(dials, 3);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn on_the_retail_main_bar_the_bar_and_its_buttons_take_the_pointer_and_name_their_actions() {
        use crate::panels::{FleetButton, MovementButton, PanicButton, PauseButton, ShipIconButton};
        let mut seen = std::collections::HashMap::<String, usize>::new();
        each_node_of_retail_part("bar", |world, e, named, skin| {
            let blocks = matches!(named, "bar" | "bar.pause" | "bar.commands" | "bar.panic" | "bar.ship" | "bar.chat" | "bar.movement");
            assert_eq!(takes(world, e), if blocks { (Some(&FocusPolicy::Block), true) } else { (Some(&FocusPolicy::Pass), false) }, "{skin}: {named}");
            let marker = [
                ("bar.pause", world.get::<PauseButton>(e).is_some()),
                ("bar.commands", matches!(world.get::<FleetButton>(e), Some(FleetButton::Commands))),
                ("bar.panic", world.get::<PanicButton>(e).is_some()),
                ("bar.ship", world.get::<ShipIconButton>(e).is_some()),
                ("bar.chat", matches!(world.get::<FleetButton>(e), Some(FleetButton::Chat))),
                ("bar.movement", world.get::<MovementButton>(e).is_some()),
            ];
            for (id, has) in marker {
                if has {
                    assert_eq!(named, id, "{skin}");
                    *seen.entry(id.to_string()).or_default() += 1;
                }
            }
        });
        assert_eq!(seen.len(), 6, "{seen:?}");
        assert!(seen.values().all(|n| *n == 3), "each button once in each art set: {seen:?}");
    }

    #[test]
    fn radar_icons_stand_where_the_classic_compass_put_them() {
        // The Navy face (98x99 at its offset) at 720 px: centre, full range ahead, and a friend off the starboard beam.
        let b = Blip { friendly: false, i: 0, at: Vec2::new(14.0, 18.0), centre: Vec2::new(49.0, 49.5), radius: 98.0 * 0.47, size: Vec2::splat(22.0) };
        let s = 0.75;
        let classic = |v: Vec2| {
            let p = b.at + b.centre + Vec2::new(v.x, -v.y) * b.radius - b.size / 2.0;
            (p * s).round()
        };
        for v in [Vec2::ZERO, Vec2::Y, Vec2::new(0.6, -0.2), Vec2::new(-1.0, 0.0)] {
            // In the radar's node, whose own place is rounded: the same screen pixel as the classic contact in the compass.
            assert_eq!(blip_place(&b, v, s) + (b.at * s).round(), classic(v), "{v}");
        }
        assert!(blip_place(&b, Vec2::Y, s).y < blip_place(&b, Vec2::ZERO, s).y, "ahead is up");
        assert!(blip_place(&b, Vec2::X, s).x > blip_place(&b, Vec2::ZERO, s).x, "starboard is right");
    }

    #[test]
    fn ship_bar_slots_pair_up_and_a_lone_last_one_is_centred() {
        // The classic ship bar: two 60 px slots over the Navy frame's 149 px less its 8 px post, rows 51 px apart.
        let (w, grid) = (60.0, [141.0, 51.0]);
        let gap = (141.0 - 2.0 * w) / 3.0;
        let three = pair_places(3, 10, w, grid);
        assert_eq!(three[0], [gap, 0.0]);
        assert_eq!(three[1], [gap + w + gap, 0.0]);
        assert_eq!(three[2], [(141.0 - w) / 2.0, 51.0], "the lone third ship is centred");
        assert_eq!(three[3], [gap + w + gap, 51.0], "past the fleet: cells stand on, hidden");
        assert_eq!(pair_places(4, 4, w, grid)[2], [gap, 51.0], "a full row keeps its columns");
    }

    #[test]
    fn a_floor_keeps_a_centred_widget_above_it() {
        let w = Widget { kind: "panel".into(), anchor: Some("right".into()), ..default() };
        let mut n = node_for(&w, [0.0, 0.0], Some([149.0, 120.0]), 1.0, false, true);
        floor_node(&mut n, &w, 0.0, 120.0, 720.0, 200.0, 1.0);
        assert_eq!((n.top, n.margin.top, n.bottom), (Val::Auto, Val::ZERO, Val::Px(300.0)), "a short bar: centred");
        floor_node(&mut n, &w, 0.0, 500.0, 720.0, 200.0, 1.0);
        assert_eq!(n.bottom, Val::Px(200.0), "a tall one: just above its floor");
        let top = Widget { anchor: Some("top-right".into()), ..w };
        let mut n = node_for(&top, [0.0, 0.0], Some([1.0, 1.0]), 1.0, false, true);
        floor_node(&mut n, &top, 0.0, 1.0, 720.0, 200.0, 1.0);
        assert_eq!(n.bottom, Val::Auto, "only a vertically centred widget has a floor");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn the_retail_chat_panel_and_name_plate_draw_their_art_in_every_set() {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content").join(hl::RETAIL)).unwrap();
        let layout: Layout = serde_json::from_str(&text).unwrap();
        let lib = Library::load(crate::assets_dir());
        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default())).init_asset::<Image>().init_asset::<bevy::text::Font>();
        let assets = app.world().resource::<AssetServer>().clone();
        let snap = Snap::default();
        for skin in hl::SKINS {
            let c = Ctx {
                layout: &layout,
                assets: &assets,
                u: 720.0 / UNIT_H,
                units: UNIT_H,
                skin,
                snap: &snap,
                lib: &lib,
                ship: None,
                map: None,
                solid: true,
                fleet: 0,
                players: 0,
                parent_h: None,
                screen: Vec2::new(1280.0, 720.0),
            };
            let world = app.world_mut();
            let root = world.spawn_empty().id();
            let mut commands = world.commands();
            let chat = spawn(&mut commands, &c, root, layout.screens.chat.as_ref().unwrap(), None, false).unwrap();
            let plate = spawn(&mut commands, &c, root, layout.screens.plate.as_ref().unwrap(), None, false).unwrap();
            world.flush();
            let mut stretched = 0;
            let mut stack = vec![chat, plate];
            let mut backdrop = false;
            while let Some(e) = stack.pop() {
                stack.extend(world.get::<Children>(e).into_iter().flat_map(|k| k.iter()));
                let named = world.get::<Name>(e).map(|n| n.as_str().to_string()).unwrap_or_default();
                if let Some(art) = world.get::<SpriteArt>(e) {
                    assert!(art.stretch, "{skin}: {named} stretches over its box, as the classic pieces did");
                    stretched += 1;
                }
                if named == "plate.centre" {
                    // Its backdrop: the faction's centre piece, found in the set and stretched under the name.
                    let img = world.get::<Children>(e).and_then(|k| k.iter().find_map(|k| world.get::<ImageNode>(k)));
                    backdrop = img.is_some_and(|i| i.image_mode == NodeImageMode::Stretch);
                }
                if named == "plate.left" || named == "plate.right" {
                    assert!(world.get::<Node>(e).is_some_and(|n| matches!(n.width, Val::Px(w) if w > 0.0)), "{skin}: {named} is sized by its sprite");
                }
            }
            assert_eq!(stretched, 9 + 2, "{skin}: the chat frame's nine pieces and the plate's two ends");
            assert!(backdrop, "{skin}: the plate's centre piece");
        }
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn the_retail_ship_bar_is_centred_on_the_screen() {
        // 720 px high, three ships (two rows): the Navy bar is centred, as far above the bottom as its top is below the top (to the
        // pixel). With the window's px per unit as the screen's height it stood on its floor instead, 135 px above the bottom.
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content").join(hl::RETAIL)).unwrap();
        let layout: Layout = serde_json::from_str(&text).unwrap();
        let part = layout.screens.battle.iter().find(|w| w.id.as_deref() == Some("ships")).unwrap();
        let lib = Library::load(crate::assets_dir());
        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default())).init_asset::<Image>().init_asset::<bevy::text::Font>();
        let assets = app.world().resource::<AssetServer>().clone();
        let snap = Snap::default();
        let c = Ctx {
            layout: &layout,
            assets: &assets,
            u: 720.0 / UNIT_H,
            units: UNIT_H,
            skin: "Navy",
            snap: &snap,
            lib: &lib,
            ship: None,
            map: None,
            solid: true,
            fleet: 3,
            players: 0,
            parent_h: Some(screen_h()),
            screen: Vec2::new(1280.0, 720.0),
        };
        let world = app.world_mut();
        let root = world.spawn_empty().id();
        let mut commands = world.commands();
        let bar = spawn(&mut commands, &c, root, part, None, false).unwrap();
        world.flush();
        let node = world.get::<Node>(bar).unwrap();
        let (Val::Auto, Val::Px(bottom), Val::Px(h)) = (node.top, node.bottom, node.height) else { panic!("{node:?}") };
        assert!((bottom - (720.0 - h) / 2.0).abs() <= 1.0, "bottom {bottom}, height {h}");
    }

    #[test]
    fn ship_bar_rows_and_formations_read_the_fleet() {
        let s = Snap { fleet: vec![FleetRow::default(); 3], formation: Some(Formation::Column), ..default() };
        let flag = |f: Flag, item| s.flag(f, item);
        assert!(!flag(Flag::RowLast, Some(Item::Row(0))) && flag(Flag::RowLast, Some(Item::Row(1))), "three ships: two rows");
        assert!(flag(Flag::ItemExists, Some(Item::Row(1))) && !flag(Flag::ItemExists, Some(Item::Row(2))));
        assert!(flag(Flag::Formation(Formation::Column), None) && !flag(Flag::Formation(Formation::Convoy), None));
        assert_eq!(s.text(hl::Text::FleetRows, None), "2");
        assert_eq!(Snap::default().text(hl::Text::FleetRows, None), "1", "an empty bar still has its frame");
    }

    #[test]
    fn the_message_layer_reads_the_notice_and_the_end_line() {
        let s = Snap { notice: Some("Connection lost with Bob.".into()), end_line: Some(("IDS_LOST".into(), "Game Lost!".into())), ..default() };
        assert!(s.flag(Flag::Notice, None) && s.flag(Flag::Ended, None));
        assert_eq!((s.text(hl::Text::Notice, None), s.text(hl::Text::EndLine, None)), ("Connection lost with Bob.".to_string(), "Game Lost!".to_string()));
        let quiet = Snap::default();
        assert!(!quiet.flag(Flag::Notice, None) && !quiet.flag(Flag::Ended, None) && quiet.text(hl::Text::EndLine, None).is_empty());
    }

    #[test]
    fn the_message_layer_reads_the_loading_battle_and_the_overlay() {
        let s = Snap { loading: true, overlay: Some("credit01".into()), ..default() };
        assert!(s.flag(Flag::Loading, None) && s.flag(Flag::Overlay, None));
        let (path, _) = Template::parse("hud/overlay/{overlay.name}.png", Scope::None);
        assert_eq!(s.path(&path).as_deref(), Some("hud/overlay/credit01.png"));
        let quiet = Snap::default();
        assert!(!quiet.flag(Flag::Loading, None) && !quiet.flag(Flag::Overlay, None));
        assert_eq!(quiet.path(&path), None, "no picture while the name is empty");
    }

    #[test]
    fn the_message_layer_reads_the_mission_screen() {
        let mission = crate::rules::MissionScreen {
            speech: Some("Ahoy".into()),
            portrait: Some("TalkingHead_Character_Jim_Stoic".into()),
            speech_colour: Some([0.5, 0.0, 1.0, 1.0]),
            fade: 0.25,
            briefing: Some(String::new()),
            ..default()
        };
        let s = Snap { mission, ..default() };
        assert!(s.flag(Flag::MissionSpeech, None) && s.flag(Flag::MissionPortrait, None) && s.flag(Flag::MissionFade, None) && s.flag(Flag::Briefing, None));
        assert!(!s.flag(Flag::MissionCutscene, None) && !s.flag(Flag::BriefingLine, None), "the opening between two lines");
        assert_eq!(s.text(hl::Text::MissionSpeech, None), "Ahoy");
        assert_eq!(s.image(Picture::MissionPortrait, None).as_deref(), Some("TalkingHead_Character_Jim_Stoic"));
        assert_eq!(s.tint(Tint::SpeechColour, None), Color::srgba(0.5, 0.0, 1.0, 1.0));
        assert_eq!(Snap::default().tint(Tint::SpeechColour, None), SPEECH_GOLD, "a line without a colour of its own");
        assert_eq!(s.opacity(Some(&hl::Opacity::By("mission.fade".into())), None), 0.25);
        assert_eq!(s.opacity(Some(&hl::Opacity::Fixed(0.5)), None), 0.5);
        assert_eq!(s.opacity(None, None), 1.0);
    }

    /// #913 follow-up: the book picture draws behind the journal when the assets have it; without it (an older import) its path
    /// is empty, so the image loads nothing, and the black glass box shows instead.
    #[test]
    fn the_journal_book_shows_only_when_imported() {
        use crate::menu::journal::{BOOK, Journal, JournalPage};
        let pages = vec![JournalPage::default()];
        let old = Snap { journal: Journal { pages: pages.clone(), book: None, ..default() }, ..default() };
        assert!(!old.flag(Flag::JournalBook, None));
        assert_eq!(old.text(hl::Text::JournalBackdrop, None), "");
        let (path, _) = Template::parse("{journal.backdrop}", Scope::None);
        assert_eq!(old.path(&path), None, "nothing to load");
        let new = Snap { journal: Journal { pages, book: Some(BOOK.into()), ..default() }, ..default() };
        assert!(new.flag(Flag::JournalBook, None));
        assert_eq!(new.path(&path).as_deref(), Some("menu/journal_bg.png"));
        assert_eq!((old.tint(Tint::JournalInk, None), new.tint(Tint::JournalInk, None)), (JOURNAL_GREEN, JOURNAL_INK), "green on the glass, ink on the book");
    }

    /// #834: the original has no hint line. The retail layout keeps its `mission.hint` widget (format 1's ids are frozen), and it
    /// never shows, whatever the mission screen holds.
    #[test]
    fn the_retired_hint_widget_still_loads_and_never_shows() {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content").join(hl::RETAIL)).unwrap();
        let layout: Layout = serde_json::from_str(&text).unwrap();
        let w = layout.screens.messages.iter().find(|w| w.id.as_deref() == Some("mission.hint")).expect("the retail hint widget");
        let show = Cond::parse(w.show.as_deref().unwrap(), Scope::None).unwrap();
        let (line, _) = Template::parse(w.text.as_deref().unwrap(), Scope::None);
        let mission = crate::rules::MissionScreen {
            speech: Some("Ahoy".into()),
            top: Some("Ahoy".into()),
            portrait: Some("TalkingHead_Character_Jim_Stoic".into()),
            bars: true,
            fade: 0.5,
            briefing: Some("Ahoy".into()),
            ..default()
        };
        for s in [Snap::default(), Snap { mission, ..default() }] {
            assert!(!show.holds(&|f| s.flag(f, None), EngineOrder::Stop), "the hint widget never shows");
            assert!(s.fill(&line, None).is_empty(), "the hint text is always empty");
        }
    }

    #[test]
    fn a_boarding_bar_reads_its_fight() {
        let (ours, theirs) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
        let s = Snap { fights: [(ours, (0.75, true)), (theirs, (0.4, false))].into_iter().collect(), ..default() };
        assert!(s.flag(Flag::FightAttacking, Some(Item::Fight(ours))) && !s.flag(Flag::FightAttacking, Some(Item::Fight(theirs))));
        assert_eq!(s.value(hl::Value::FightShare, Some(Item::Fight(ours))), 0.75);
        assert_eq!(s.value(hl::Value::FightShare, Some(Item::Fight(theirs))), 0.4);
        let over = Entity::from_raw_u32(3).unwrap();
        assert!(s.flag(Flag::ItemExists, Some(Item::Fight(ours))) && !s.flag(Flag::ItemExists, Some(Item::Fight(over))), "a fight that ended");
    }

    #[test]
    fn a_picture_at_its_own_size_stands_centred_in_its_box() {
        let outer = Vec2::new(1280.0, 720.0);
        assert_eq!(fitted(Fit::None, Vec2::new(512.0, 256.0), outer), (Vec2::new(384.0, 232.0), Vec2::new(512.0, 256.0)));
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn on_the_retail_ship_bar_and_commands_window_the_frames_slots_and_buttons_take_the_pointer() {
        use crate::panels::FleetButton as B;
        let mut slots = std::collections::HashSet::new();
        each_node_of_retail_part("ships", |world, e, named, skin| {
            let blocks = matches!(named, "ships" | "ships.slot.back");
            assert_eq!(takes(world, e), if blocks { (Some(&FocusPolicy::Block), true) } else { (Some(&FocusPolicy::Pass), false) }, "{skin}: {named}");
            if let Some(B::Slot(i)) = world.get::<B>(e) {
                assert_eq!(named, "ships.slot.back", "{skin}");
                slots.insert((skin.to_string(), *i));
            }
        });
        assert_eq!(slots.len(), 3 * 10, "ten slots in each art set");
        let mut buttons = std::collections::HashMap::<String, usize>::new();
        each_node_of_retail_part("commands", |world, e, named, skin| {
            // The frame's pieces stretch over their boxes (`fit: stretch`), as the classic window's did; a button's art fills its
            // box as drawn (no `to`), as the classic HUD redrew a button's art on its rounded box.
            if let Some(art) = world.get::<SpriteArt>(e) {
                assert_eq!(art.stretch, matches!(named, "commands.centre" | "commands.left" | "commands.right"), "{skin}: {named}");
                assert_eq!(art.to.is_none(), world.get::<B>(e).is_some(), "{skin}: {named}");
            }
            let button = world.get::<B>(e).copied();
            let blocks = named == "commands" || button.is_some();
            assert_eq!(takes(world, e), if blocks { (Some(&FocusPolicy::Block), true) } else { (Some(&FocusPolicy::Pass), false) }, "{skin}: {named}");
            if let Some(b) = button {
                *buttons.entry(format!("{named} {b:?}")).or_default() += 1;
            }
        });
        let mut want: Vec<String> = Formation::BUTTONS.iter().map(|f| format!("commands.{} Formation({f:?})", hl::formation_key(*f))).collect();
        want.extend(["commands.attack Attack".to_string(), "commands.hold_fire CeaseFire".to_string()]);
        let mut got: Vec<String> = buttons
            .iter()
            .map(|(k, n)| {
                assert_eq!(*n, 3, "{k}: one in each art set");
                k.clone()
            })
            .collect();
        got.sort();
        want.sort();
        assert_eq!(got, want);
        // The window is as wide as the composed bar of each set.
        for skin in hl::SKINS {
            assert!(crate::sprites::bar_box_in(skin, "").is_some_and(|b| b.1.x > 0.0), "{skin}: hud/bar/<set>.json");
        }
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn the_game_speed_plate_on_the_retail_bar_takes_the_pointer_on_its_strip_and_buttons() {
        use crate::panels::SpeedButton as S;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let read = |p: &str| serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(root.join(p)).unwrap()).unwrap();
        let content = hl::extend(read("content/data/hud/retail.json"), &read("content/data/hud/layout.json"), false).unwrap().0;
        let merged = hl::extend(content, &read("mods/game-speed/data/hud/layout.json"), false).unwrap().0;
        let layout: Layout = serde_json::from_value(merged).unwrap();
        let mut buttons = vec![];
        each_node_of_part(&layout, "bar", |world, e, named, skin| {
            if !named.starts_with("speed") {
                return;
            }
            let blocks = matches!(named, "speed.backdrop" | "speed.slower" | "speed.faster");
            assert_eq!(takes(world, e), if blocks { (Some(&FocusPolicy::Block), true) } else { (Some(&FocusPolicy::Pass), false) }, "{skin}: {named}");
            if let Some(b) = world.get::<S>(e) {
                buttons.push(format!("{skin} {named} {b:?}"));
                // The arrows stretch over their 30 px boxes, as the classic plate's did.
                assert!(world.get::<SpriteArt>(e).is_some_and(|a| a.stretch), "{skin}: {named}");
            }
        });
        // The plate stands 6 px above the bar's bottom, measured from it (from the bar's top it rounds a pixel lower).
        let plate = layout.screens.battle.iter().find(|w| w.id.as_deref() == Some("bar")).and_then(|b| b.children.iter().find(|w| w.id.as_deref() == Some("speed")));
        assert_eq!(plate.and_then(|p| p.anchor.as_deref()), Some("bottom-left"));
        buttons.sort();
        let mut want: Vec<String> = hl::SKINS.iter().flat_map(|s| [format!("{s} speed.faster Faster"), format!("{s} speed.slower Slower")]).collect();
        want.sort();
        assert_eq!(buttons, want, "both buttons in every art set (their art is the front-end Navy set's)");
        for skin in hl::SKINS {
            assert!(crate::sprites::slice_caps("tooltip", skin).is_some(), "{skin}: the tooltip strip's caps");
        }
    }

    #[test]
    fn a_crop_gauge_shows_whole_reference_px_from_its_edge() {
        let bar = Vec2::new(32.0, 32.0);
        assert_eq!(crop_region(bar, "bottom", 1.0), Rect::new(0.0, 0.0, 32.0, 32.0));
        assert_eq!(crop_region(bar, "bottom", 0.25), Rect::new(0.0, 24.0, 32.0, 32.0), "the bottom quarter");
        assert_eq!(crop_region(bar, "bottom", 0.3), Rect::new(0.0, 22.0, 32.0, 32.0), "9.6 px rounds to 10");
        assert_eq!(crop_region(bar, "top", 0.5), Rect::new(0.0, 0.0, 32.0, 16.0));
        assert_eq!(crop_region(bar, "right", 0.25), Rect::new(24.0, 0.0, 32.0, 32.0));
        assert_eq!(crop_region(bar, "left", 2.0), Rect::new(0.0, 0.0, 32.0, 32.0), "clamped");
        assert_eq!(crop_region(bar, "bottom", 0.0).size().y, 0.0);
    }

    #[test]
    fn when_styles_go_over_the_pointer_state_in_order() {
        // The weapon panel's icon (retail.json): dimmed while recharging, darker still when also hovered, faded when destroyed.
        let tint = |c: &str| Style { tint: Some(hl::TintSpec::Colour(c.into())), ..default() };
        let live = Live {
            base: Style::default(),
            hover: Some(tint("#b3b3b3")),
            pressed: None,
            on: None,
            active: None,
            when: vec![(Cond::Flag(Flag::GunRecharging), tint("#8c8c8c")), (Cond::Flag(Flag::ItemHover), tint("#666666"))],
            show: None,
            item: None,
            art: None,
            style: Style::default(),
            paints_fill: false,
            last: None,
            display: Display::Flex,
            unit_h: REF_H,
        };
        let t = |pointer: u8, when: u64| live.styled(pointer, false, when).tint.and_then(|t| t.colour().map(String::from));
        assert_eq!(t(0, 0), None);
        assert_eq!(t(1, 0).as_deref(), Some("#b3b3b3"), "hovered");
        assert_eq!(t(1, 0b01).as_deref(), Some("#8c8c8c"), "a `when` that holds goes over hover");
        assert_eq!(t(2, 0b11).as_deref(), Some("#666666"), "pressed falls back to hover; the later entry wins");
    }

    #[test]
    fn a_sprite_shows_its_on_art_then_its_states() {
        let art = |on: bool, states: bool, idle: bool| SpriteArt {
            sprite: Source::Path(Template(vec![hl::Piece::Plain("PAUSE".into())])),
            on: on.then(|| Source::Path(Template(vec![hl::Piece::Plain("PAUSED".into())]))),
            states,
            idle,
            skin: "Navy",
            item: None,
            frames: vec![],
            clock: None,
            held: vec![],
            image: Entity::PLACEHOLDER,
            to: None,
            crop: None,
            stretch: false,
            art_h: REF_H,
            last: None,
        };
        let snap = Snap::default();
        let name = |s: &str| Some(s.to_string());
        assert_eq!(sprite_shown(&art(true, true, false), true, 0, &snap), (name("PAUSED"), 0), "while on, whatever the pointer");
        assert_eq!(sprite_shown(&art(true, true, false), true, 2, &snap), (name("PAUSED"), 2), "the on art's own pressed state");
        assert_eq!(sprite_shown(&art(true, true, false), false, 0, &snap), (None, 0), "idle: false draws nothing at rest");
        assert_eq!(sprite_shown(&art(true, true, false), false, 1, &snap), (name("PAUSE"), 1));
        assert_eq!(sprite_shown(&art(false, false, true), false, 2, &snap), (name("PAUSE"), 0), "an image keeps its idle art");
        let bound = SpriteArt { sprite: Source::Bound(Picture::ShipIcon), ..art(false, true, true) };
        let snap = Snap { ship_icon: "ShipBar_ShipIcon_Navy_Cutter".into(), ..default() };
        assert_eq!(sprite_shown(&bound, false, 0, &snap).0, name("ShipBar_ShipIcon_Navy_Cutter"));
        assert_eq!(Snap { skin: "Pirate", ..default() }.text(hl::Text::Skin, None), "pirate");
        assert_eq!(Snap { skin: "Pirate", ..default() }.text(hl::Text::Faction, None), "Pirate", "as retail names write it");
    }

    #[test]
    fn an_animation_shows_its_frame_by_value_or_by_game_time() {
        let w: Widget = serde_json::from_value(serde_json::json!(
            {"type": "image", "sprite": "Iris_{frame}", "frames": ["Closed", "A", "B", "Open"], "by": "head.open"}))
        .unwrap();
        let path = |s: &str| Source::Path(Template(vec![hl::Piece::Plain(s.into())]));
        let mut art = SpriteArt {
            sprite: path("Iris_Closed"),
            on: None,
            states: false,
            idle: true,
            skin: "Navy",
            item: None,
            frames: w.frame_names().unwrap().iter().map(|s| path(s)).collect(),
            clock: w.clock(hl::Scope::None),
            held: vec![],
            image: Entity::PLACEHOLDER,
            to: None,
            crop: None,
            stretch: false,
            art_h: REF_H,
            last: None,
        };
        let shown = |art: &SpriteArt, snap: &Snap| sprite_shown(art, false, 0, snap).0.unwrap();
        let open = |v: f32| Snap { head_open: v, ..default() };
        // round(open * 3), as the classic iris was: closed, then open only when fully open.
        assert_eq!([0.0, 0.2, 0.5, 0.9, 1.0, 2.0].map(|v| shown(&art, &open(v))), ["Iris_Closed", "Iris_A", "Iris_B", "Iris_Open", "Iris_Open", "Iris_Open"]);
        art.clock = Some(hl::Clock::Fps(10.0, false));
        let at = |t: f32| Snap { clock: t, ..default() };
        assert_eq!([0.0, 0.05, 0.1, 0.25, 0.39, 0.4].map(|t| shown(&art, &at(t))), ["Iris_Closed", "Iris_Closed", "Iris_A", "Iris_B", "Iris_Open", "Iris_Closed"]);
        // `clock: real` (the star map's, A8) runs on while the game is paused.
        art.clock = Some(hl::Clock::Fps(10.0, true));
        assert_eq!(shown(&art, &Snap { clock: 0.0, real_clock: 0.25, ..default() }), "Iris_B");
    }

    #[test]
    fn anchors_place_by_their_sides() {
        assert_eq!(anchor_sides("bottom"), (Side::Centre, Side::End));
        assert_eq!(anchor_sides("top-right"), (Side::End, Side::Start));
        assert_eq!(anchor_sides("nowhere"), (Side::Start, Side::Start));
        for a in hl::ANCHORS {
            assert!(*a == "top-left" || anchor_sides(a) != (Side::Start, Side::Start), "{a} is placed");
        }
    }
}

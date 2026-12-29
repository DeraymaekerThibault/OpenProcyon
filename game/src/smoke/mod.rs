//! Scripted wiring checks; these are not substitutes for manual gameplay validation.
pub mod autopilot;
mod fleet;
mod lifeboats;
mod orders;
mod report;
mod shells;
mod trace;
pub use fleet::fleet_smoke;

use crate::EngineOrder;
use crate::{Config, rules::BattleScript, rules::RuleShip};
use bevy::prelude::*;

// One list defines accepted CLI names and their existing string representation.
macro_rules! scripts {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Script { $($variant),+ }

        impl Script {
            pub fn parse(name: &str) -> Result<Self, String> {
                match name {
                    $($name => Ok(Self::$variant),)+
                    _ => Err(format!("unknown --script {name:?}; expected one of: {}", [$($name),+].join(", "))),
                }
            }
        }

        impl Script {
            /// The `--script` name (logs and messages only: code compares the variant, never this text).
            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),+ }
            }
        }

        impl std::fmt::Display for Script {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.name())
            }
        }

        #[cfg(test)]
        #[test]
        fn script_names_round_trip() {
            $(assert_eq!(Script::parse($name).unwrap(), Script::$variant);
              assert_eq!(Script::$variant.name(), $name);)+
            assert!(Script::parse("dock-clik").is_err());
            assert!(Script::parse("lifeboat-typo").is_err());
            assert!(Script::parse("").is_err());
        }
    };
}

scripts! {
    Animals => "animals", Asteroid => "asteroid", AsteroidDamage => "asteroid-damage", Board => "board", BriefingSkip => "briefing-skip",
    Cloak => "cloak", Commands => "commands", Detonate => "detonate", Console => "console", ConsoleView => "console-view", Course => "course", CurrentM3 => "current-m3", Damage => "damage", Defeat => "defeat", EndToMenu => "end-to-menu", ReportOffer => "report-offer",
    Dock => "dock", DockClick => "dock-click", DockMenu => "dock-menu",
    Fleet => "fleet", FleetPrimary => "fleet-primary", FleetCrew => "fleet-crew", FleetArms => "fleet-arms", FleetProfile => "fleet-profile", FleetProfileCrew => "fleet-profile-crew", FleetProfileArms => "fleet-profile-arms", FleetShips => "fleet-ships",
    Fire => "fire", FxTest => "fxtest", HudParts => "hud-parts", HuntM3 => "hunt-m3", Impacts => "impacts",
    Journal => "journal", JournalEnd => "journal-end",
    Ingame => "ingame", IngameLoad => "ingame-load", IngameDoLoad => "ingame-do-load", IngameQuit => "ingame-quit",
    IngameSave => "ingame-save", IngameOptions => "ingame-options", IngameControls => "ingame-controls",
    LifeboatM1 => "lifeboat-m1", LifeboatM1Fallback => "lifeboat-m1-fallback",
    LifeboatM2 => "lifeboat-m2", LifeboatM2Ladyj => "lifeboat-m2-ladyj",
    LifeboatM4 => "lifeboat-m4", LifeboatM9 => "lifeboat-m9", LifeboatKill => "lifeboat-kill",
    MapInfo => "map-info", MenuSelected => "menu-selected", MenuFriendly => "menu-friendly", MenuEnemy => "menu-enemy", MissionsPlay => "missions-play", ModsBake => "mods-bake", ModsPick => "mods-pick", NetJoin => "net-join", NetMenuHost => "net-menu-host", NetMenuJoin => "net-menu-join", NetPlayHost => "net-play-host", NetPlayJoin => "net-play-join", WaitingScreen => "waiting-screen", NetDialogs => "net-dialogs", NetDialogBattle => "net-dialog-battle", GameListVersions => "game-list-versions", RelayOption => "relay-option",
    Mission => "mission", OpeningM4 => "opening-m4", Pause => "pause", PauseRestart => "pause-restart", Quick => "quick",
    Restart => "restart", Shells => "shells", Sight => "sight", Speedtest => "speedtest",
    AllStop => "allstop", StormFlash => "stormflash", StormM3 => "storm-m3", StormM3Damage => "storm-m3-damage", Talk => "talk", Target => "target", TryWeapon => "try-weapon", Victory => "victory",
}

impl Script {
    /// One of the `lifeboat-*` smokes (`lifeboats::smoke`).
    pub fn is_lifeboat(self) -> bool {
        matches!(self, Self::LifeboatM1 | Self::LifeboatM1Fallback | Self::LifeboatM2 | Self::LifeboatM2Ladyj | Self::LifeboatM4 | Self::LifeboatM9 | Self::LifeboatKill)
    }
}

pub fn plugin(app: &mut App) {
    report::plugin(app);
    trace::plugin(app);
    app.add_systems(PreUpdate, fleet::fleet_smoke.after(bevy::ui::UiSystems::Focus).before(crate::panels::hud_input))
        .add_systems(PreUpdate, lifeboats::smoke.after(bevy::ui::UiSystems::Focus))
        .add_systems(Update, hud_parts_map.before(crate::starmap::StarmapSet))
        .add_systems(Update, journal.before(crate::menu::journal::input).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(
            Update,
            (
                shells::shells,
                animals,
                stormflash,
                allstop,
                detonate,
                try_weapon,
                fire,
                impacts,
                console,
                orders::orders,
                waiting_screen,
                net_dialogs,
                hud_parts,
                end_to_menu,
                report_offer,
                game_list_versions,
                relay_option,
            ),
        );
}

/// `--script console-view --mission N --dist D --pitch P`: shows the mission's volumes, paths and points, hides the HUD and switches to
/// the free camera (which starts where the orbit camera was), for a screenshot of the drawing.
/// `--script console --mission 1`: opens the developer console at frame 30 and submits a few lines (`god`, `tasks`, `flags`, `why`),
/// then checks at frame 60 that `god` reached the player's ship and that the session is marked as cheated. It also spawns a pirate
/// ship (`spawn`, through `OP Spawn Ship`), checks at frame 60 that it stands armed in its owner's fleet and despawns it, and at frame
/// 75 that it is gone. Shot frames after 60 show the open console. The batch has no `restart`: a restart clears the cheats and `god` (docs/development.md), so the checks
/// could not hold afterwards.
fn console(
    cfg: Res<Config>,
    mission: Option<Res<BattleScript>>,
    mut console: ResMut<crate::rules::console::Console>,
    cheats: Res<crate::rules::console::Cheats>,
    player: Query<&crate::campaign::MissionShip, With<crate::PlayerShip>>,
    spawned: Query<(&crate::campaign::MissionShip, Has<crate::combat::GunStates>, Has<crate::ship::FleetMember>, &crate::Ship)>,
    table: crate::alliance::Hostility,
    mut submitted: Local<bool>,
) {
    if cfg.script == Some(Script::ConsoleView) && mission.is_some() && cfg.frame >= 30 && !*submitted {
        *submitted = true;
        for line in ["nis end", "show volumes", "show paths", "show points", "hud off", "cam free", "fps on", "ships", "rules"] {
            console.submit(line);
        }
        return;
    }
    if cfg.script != Some(Script::Console) || mission.is_none() || cfg.frame < 30 {
        return;
    }
    if !*submitted {
        *submitted = true;
        console.open = true;
        for line in [
            "god",
            "tasks",
            "why Player Reaches Tender",
            "schema Set Flag Action",
            "kill",
            "rules",
            "ships",
            "where",
            "list groups",
            "list objects",
            "find a",
            "spawn Ship_Pirate_Gunboat",
        ] {
            console.submit(line);
        }
    }
    if cfg.frame == 45 {
        // Read back through the output, as PageUp does, so a picture after this shows the "more below" marker.
        console.scroll_by(30);
        assert!(console.scroll > 0, "the output is too short to scroll ({} lines)", console.log.len());
    }
    if cfg.frame == 60 {
        assert!(cheats.used && cheats.god, "the console's god command was not run");
        assert!(player.iter().all(|m| m.invuln >= 1.0), "god did not reach the player's ship");
        let new: Vec<_> = spawned.iter().filter(|(m, ..)| m.name == "Spawned 1").collect();
        assert!(matches!(new[..], [(_, true, true, _)]), "spawn did not place one armed fleet ship ({} found)", new.len());
        let owner = table.owner(new[0].3.side);
        info!("console smoke: spawned a ship for {owner}");
        console.submit(&format!("despawn \"{owner},Spawned 1\"",));
        info!("console smoke: {} lines of output", console.log.len());
    }
    if cfg.frame == 75 {
        assert!(!spawned.iter().any(|(m, ..)| m.name == "Spawned 1"), "despawn did not take the spawned ship out");
        info!("console smoke: despawned it");
    }
}

/// `--script hud-parts --allies Ship_Navy_Cutter`: from frame 20 the second ship of the fleet is selected (its name plate shows) and
/// the Chat History is open with a dozen lines and the network match's battle notice shows, for a screenshot of the plate, the chat
/// panel and the notice.
fn hud_parts(
    cfg: Res<Config>,
    mut fleets: ResMut<crate::ship::Fleets>,
    mut log: ResMut<crate::panels::ChatLog>,
    mut notice: ResMut<crate::commands::net::BattleNotice>,
    mut done: Local<bool>,
) {
    if cfg.script != Some(Script::HudParts) || *done || cfg.frame < 20 {
        return;
    }
    let Some(&second) = fleets.roster().get(1) else { return };
    *done = true;
    fleets.selected = Some(second);
    for i in 1..=12 {
        let colour = (i % 3 == 0).then_some([0.55, 0.85, 1.0, 1.0]);
        log.push(format!("Line {i} of the battle's speech, long enough to show how a line wraps in the panel."), colour);
    }
    log.open = true;
    notice.show("Connection lost with Bob.");
}

/// `--script hud-parts`: at frame 150 the star map's key is pressed, so pictures just after it catch the map's open animation
/// (`--starmap` opens it on the first frame, while loading still takes longer than the animation).
fn hud_parts_map(cfg: Res<Config>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if cfg.script != Some(Script::HudParts) {
        return;
    }
    match cfg.frame {
        150 => keys.press(KeyCode::KeyM),
        151 => keys.release(KeyCode::KeyM),
        _ => {}
    }
}

/// `--script impacts`: the same shot effect against all three materials, spaced around the player for a screenshot.
fn impacts(
    mut commands: Commands,
    cfg: Res<Config>,
    player: Query<(Entity, &Transform, &crate::Ship), With<crate::PlayerShip>>,
    lib: Res<crate::combat::Library>,
    fx: Res<crate::fx::FxLib>,
    mut done: Local<bool>,
) {
    if cfg.script != Some(Script::Impacts) || *done || cfg.frame < cfg.shot_frame.saturating_sub(12).max(30) {
        return;
    }
    let Ok((e, tf, ship)) = player.single() else { return };
    let [lo, hi] = lib.classes[ship.class].collision_bounds;
    for (material, offset) in [("Wood", Vec3::new(0.25, 0.4, 0.29)), ("Iron", Vec3::new(0.27, 0.45, -0.26)), ("Cloth", Vec3::new(0.05, 0.95, -0.03))] {
        let local = Transform::from_translation(lo.lerp(hi, 0.5) + (hi - lo) * offset);
        let origin = crate::fx::Origin { forward: Some(Vec3::new(0.6, 1.0, 0.0).normalize()), host: Some(e), material: Some(material), ..default() };
        crate::fx::spawn_with(&mut commands, &fx, "CannonBall_Med_Impact", Some(e), local, *tf * local, true, origin);
    }
    *done = true;
}

/// `--script fire`: light one attached fire for a screenshot, then stop it with smoke still in the air. Visual only.
fn fire(
    mut commands: Commands,
    cfg: Res<Config>,
    player: Query<(Entity, &Transform, &crate::Ship), With<crate::PlayerShip>>,
    lib: Res<crate::combat::Library>,
    fx: Res<crate::fx::FxLib>,
    mut live: Query<&mut crate::fx::Fx>,
    mut source: Local<Option<Entity>>,
) {
    if cfg.script != Some(Script::Fire) || cfg.frame < 30 {
        return;
    }
    // Use thresholds: the screenshot counter can advance before or after this system in a frame.
    if cfg.frame >= 210 {
        if let Some(mut f) = source.take().and_then(|e| live.get_mut(e).ok()) {
            f.emitting = false;
        }
    } else if source.is_none() {
        let Ok((e, tf, ship)) = player.single() else { return };
        let [lo, hi] = lib.classes[ship.class].collision_bounds;
        let at = lo.lerp(hi, 0.5) + (hi - lo) * Vec3::new(0.25, 0.4, 0.15);
        let local = Transform::from_translation(at);
        *source = crate::fx::spawn(&mut commands, &fx, "FireOnShip", Some(e), local, *tf * local, false);
    }
}

/// `--script animals --map dragons_nest --shot <png> --shot-frame N`: from frame 20 the first space animal (a dragon here, a
/// whale on Shadow Dance) is held 40 units ahead of the player's ship, so a screenshot shows its baked clip mid-beat. Visual only.
fn animals(
    cfg: Res<crate::Config>,
    player: Query<&Transform, (With<crate::PlayerShip>, Without<crate::environment::SpaceAnimal>)>,
    mut animals: Query<&mut Transform, With<crate::environment::SpaceAnimal>>,
) {
    if cfg.script != Some(Script::Animals) || cfg.frame < 20 {
        return;
    }
    let (Ok(ship), Some(mut tf)) = (player.single(), animals.iter_mut().next()) else { return };
    tf.translation = ship.translation + *ship.forward() * 40.0 + Vec3::Y * 4.0;
    tf.rotation = ship.rotation * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
}

/// Jump to the tender and damage the player to exercise repair; called at the original point in rule dispatch.
pub(crate) fn dock(cfg: &Config, mission: &mut BattleScript, skipped: &mut bool, ships: &mut Query<RuleShip>, table: &crate::alliance::Alliances) {
    if !matches!(cfg.script, Some(Script::Dock | Script::DockClick | Script::DockMenu)) || mission.opening.is_some() || *skipped {
        return;
    }
    *skipped = true;
    mission.script.skip_to_tender();
    let tender = ships.iter().find(|s| s.mission.name == "RLS Bounty").map(|s| s.transform.translation).expect("mission 1 tender");
    let mut k = 0.0;
    for mut s in ships.iter_mut() {
        if s.primary {
            s.transform.translation = tender + Vec3::new(-100.0, 0.0, 0.0);
            s.health.scale(0.5);
        } else if table.owner(s.ship.side) == "Small Ships (Red Team)" {
            k += 1.0;
            s.transform.translation = tender + Vec3::new(-170.0, 0.0, 45.0 * k - 110.0);
        } else {
            continue;
        }
        s.ship.waypoints.clear();
        s.ship.order = EngineOrder::Stop;
        s.ship.speed = 0.0;
    }
}

/// State of the PROCYON_*_SHOT hooks.
#[derive(Default)]
pub struct ShotHooks {
    nis_age: f32,
    nis_shot: bool,
    end_age: f32,
    end_shot: bool,
}

/// PROCYON_END_SHOT=<png> saves a screenshot 3 s after the mission ends and quits; PROCYON_NIS_SHOT=<png> saves one 4 s into the
/// third script NIS (rule time > 400 s) and quits shortly after.
pub fn screenshot_hooks(mut commands: Commands, time: Res<Time>, mission: Res<BattleScript>, mut hooks: Local<ShotHooks>, mut exit: MessageWriter<AppExit>) {
    static ENV: std::sync::OnceLock<(Option<std::ffi::OsString>, Option<std::ffi::OsString>)> = std::sync::OnceLock::new();
    let (end_path, nis_path) = ENV.get_or_init(|| (std::env::var_os("PROCYON_END_SHOT"), std::env::var_os("PROCYON_NIS_SHOT")));
    let dt = time.delta_secs();
    let shoot = |commands: &mut Commands, path: &std::ffi::OsString| {
        use bevy::render::view::screenshot::{Screenshot, save_to_disk};
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(std::path::PathBuf::from(path)));
    };
    if let (Some(path), Some(_)) = (end_path, mission.script.ended.as_ref()) {
        hooks.end_age += dt;
        if hooks.end_age > 3.0 && !hooks.end_shot {
            hooks.end_shot = true;
            shoot(&mut commands, path);
        } else if hooks.end_age > 8.0 {
            exit.write(crate::exit::app_exit(0));
        }
    }
    if let Some(path) = nis_path {
        if mission.script.nis && mission.opening.is_none() {
            hooks.nis_age += dt;
        } else {
            hooks.nis_age = 0.0;
        }
        if hooks.nis_age > 4.0 && !hooks.nis_shot && mission.script.time > 400.0 {
            hooks.nis_shot = true;
            shoot(&mut commands, path);
        } else if hooks.nis_shot {
            hooks.nis_age += dt;
            if hooks.nis_age > 12.0 {
                exit.write(crate::exit::app_exit(0));
            }
        }
    }
}

/// Game seconds a single NIS may run, or the player's ship stay within `STUCK_RANGE` units of one spot, before autoplay calls it stuck.
const STUCK_NIS: f32 = 600.0; // mission 13's credits roll runs ~303 s
const STUCK_RANGE: f32 = 50.0;

/// Whether this is an unattended autoplay run (`PROCYON_AUTOPLAY` set).
pub fn autoplay() -> bool {
    std::env::var_os("PROCYON_AUTOPLAY").is_some()
}

/// PROCYON_AUTOPLAY=<game seconds> (with `--script mission`, see tools/autoplay.py): when the mission ends, an NIS runs past
/// `STUCK_NIS`, the player's ship stops getting anywhere or the time limit passes, log one `autoplay end` line (outcome and the rules that never fired) and quit.
pub fn autoplay_end(
    time: Res<Time>,
    mission: Res<BattleScript>,
    player: Query<&Transform, With<crate::PlayerShip>>,
    mut nis: Local<f32>,
    mut since_end: Local<f32>,
    mut still: Local<(Vec3, f32)>,
    mut reported: Local<bool>,
    mut exit: MessageWriter<AppExit>,
) {
    if *reported {
        return;
    }
    static LIMIT: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    let Some(limit) = *LIMIT.get_or_init(|| std::env::var("PROCYON_AUTOPLAY").ok().and_then(|v| v.parse().ok())) else { return };
    let sc = &mission.script;
    *nis = if sc.nis && mission.opening.is_none() { *nis + time.delta_secs() } else { 0.0 };
    // The autopilot has no path planning: a ship pinned on a coast stays within `STUCK_RANGE` of one spot.
    if let Ok(tf) = player.single() {
        if tf.translation.distance(still.0) > STUCK_RANGE || sc.nis {
            *still = (tf.translation, 0.0);
        }
        still.1 += time.delta_secs();
    }
    if sc.ended.is_some() {
        *since_end += time.delta_secs(); // let the end rules (score, speech) run before reporting
    }
    let outcome = match sc.won() {
        Some(true) if *since_end > 3.0 => "won",
        Some(false) if *since_end > 3.0 => "lost",
        _ if *nis > STUCK_NIS => "stuck in NIS",
        _ if still.1 > STUCK_NIS => "player stuck",
        _ if sc.time > limit => "time limit",
        _ => return,
    };
    // Where the run stood, for triage: the objective point and the active tasks.
    let point = sc.objective().map_or("none", |(name, _)| name);
    info!("autoplay state point={point:?} tasks={:?}", sc.tasks_text());
    info!("autoplay end outcome={outcome:?} time={:.0} never_fired={:?}", sc.time, sc.never_fired());
    crate::rules::write_report(&mission.map, sc, None);
    *reported = true;
    exit.write(crate::exit::app_exit(0));
}

/// `--script stormflash`: a bolt of lightning (the effect and the `StormFlash` message) over the first cloud or storm every
/// 40 frames, to look at what the render profile does with it. Presentation only: no damage, no timers.
fn stormflash(
    cfg: Res<Config>,
    mut commands: Commands,
    fxl: Option<Res<crate::fx::FxLib>>,
    clouds: Query<&GlobalTransform, With<crate::nebula::Cloud>>,
    mut flashes: MessageWriter<crate::nebula::StormFlash>,
) {
    if cfg.script != Some(Script::StormFlash) || cfg.frame % 40 != 5 {
        return;
    }
    let (Some(fxl), Some(at)) = (fxl, clouds.iter().next().map(|c| c.translation())) else { return };
    let t = Transform::from_translation(at);
    crate::fx::spawn(&mut commands, &fxl, "Lightning", None, t, t, true);
    flashes.write(crate::nebula::StormFlash { at, from: at + Vec3::new(-150.0, 120.0, -60.0), to: at + Vec3::new(150.0, -60.0, 70.0), hit: true });
}

/// `--script waiting-screen`: a single-player battle shows Waiting For Players with example rows (one machine still loading), for
/// a screenshot of the view; a real wait lasts only while the slowest machine loads.
fn waiting_screen(cfg: Res<Config>, mut commands: Commands, shown: Option<Res<crate::commands::net::WaitingForPlayers>>) {
    if cfg.script == Some(Script::WaitingScreen) && shown.is_none() {
        let rows = [("Ann", true), ("Bob", false), ("Cyd", true)].map(|(n, l)| (n.to_string(), l)).to_vec();
        commands.insert_resource(crate::commands::net::WaitingForPlayers(rows));
    }
}

/// `--script net-dialogs`: shows each network dialog in turn, 60 frames each (Different Versions from frame 0, then Game Started, Game
/// Full, Bad Game Data, Kicked, Connection Lost, No LAN Connection), with example reasons, for screenshots of the view.
/// `--script net-dialog-battle`: in a battle, Connection Lost at frame 40 with a match's report offer above it; its OK is pressed at
/// frame 80; at frame 130 the run ends, with code 1 unless the game list is then open and the battle's ships are gone, or unless the
/// system pointer showed over the dialog at frame 70 (#849: the battle's drawn pointer is under it) and a click there stays off the
/// battle (`panels::UiClick`, #857). The mouse is put on the
/// window's centre at frames 30 and 70 (take pictures before then, e.g. 60,120).
#[allow(deprecated)] // Interaction, see pointer.rs
fn net_dialogs(
    cfg: Res<Config>,
    mut dialog: ResMut<crate::commands::net::NetDialog>,
    mut buttons: Query<(&mut Interaction, &crate::menu::Action)>,
    state: Res<State<crate::menu::Screen>>,
    ships: Query<(), With<crate::Ship>>,
    mut exit: MessageWriter<AppExit>,
    (mut commands, mut window, pointer, mut shown, ui, mut blocked): (
        Commands,
        Single<&mut Window, With<bevy::window::PrimaryWindow>>,
        Single<&bevy::window::CursorOptions, With<bevy::window::PrimaryWindow>>,
        Local<Option<bool>>,
        Option<Res<crate::panels::UiClick>>,
        Local<Option<bool>>,
    ),
) {
    use crate::commands::net::DialogKind as K;
    match cfg.script {
        Some(Script::NetDialogs) => {
            let kinds = [K::DifferentVersions, K::GameStarted, K::GameFull, K::BadGameData, K::Kicked, K::ConnectionLost, K::NoLan];
            let kind = kinds[(cfg.frame / 60) as usize % kinds.len()];
            if dialog.0.as_ref().map(|d| d.0) != Some(kind) {
                let why = match kind {
                    K::BadGameData => {
                        // Long enough to wrap and to be counted (#750 M).
                        "The host refused to let you in:
ship Ship_Navy_Frigate differs: the host has it from mod \"A Rather Long Gameplay Tweak Name\" 0.1.2, you from the original game
gun Gun_Long_Nine differs: the host has it from mod \"A Rather Long Gameplay Tweak Name\" 0.1.2, you from the original game
map border_dispute differs
table collision differs
table crew differs"
                    }
                    K::NoLan => "No LAN connection: the address is in use",
                    _ => "an example reason",
                };
                dialog.show(kind, why);
            }
        }
        Some(Script::NetDialogBattle) => match cfg.frame {
            30 => {
                let centre = window.size() / 2.0;
                window.set_cursor_position(Some(centre));
            }
            36 => info!("net-dialog-battle: before the dialog the system pointer is {}", if pointer.visible { "shown" } else { "hidden (the battle draws its own)" }),
            40 if dialog.0.is_none() => {
                dialog.show(K::ConnectionLost, "player 1 left (it closed the connection)");
                let report = crate::report::build(
                    Some("SMOKE"),
                    Some(1),
                    "openprocyon.log",
                    "INFO smoke
",
                    &[],
                    &crate::report::Hide::default(),
                );
                commands.insert_resource(crate::report::Offer::new(crate::report::Why::Match, report));
            }
            70 => {
                let centre = window.size() / 2.0;
                window.set_cursor_position(Some(centre));
            }
            72 => {
                *shown = Some(pointer.visible);
                *blocked = ui.map(|u| u.0);
                info!("net-dialog-battle: a click over the dialog {}", if *blocked == Some(true) { "stays off the battle" } else { "reaches the battle" });
                info!("net-dialog-battle: over the dialog the system pointer is {}", if pointer.visible { "shown" } else { "hidden" });
            }
            80 => {
                for (mut i, a) in &mut buttons {
                    if matches!(a, crate::menu::Action::NetDialogOk) {
                        *i = Interaction::Pressed;
                    }
                }
            }
            130 => {
                if *shown != Some(true) {
                    error!("net-dialog-battle: no pointer over the Connection Lost dialog (#849)");
                }
                if *blocked != Some(true) {
                    error!("net-dialog-battle: a click on the Connection Lost dialog reaches the battle (#857)");
                }
                let ok = *state.get() == crate::menu::Screen::GameList && dialog.0.is_none() && ships.is_empty() && *shown == Some(true) && *blocked == Some(true);
                info!("net-dialog-battle: {}", if ok { "OK left the battle for the game list" } else { "OK did not leave the battle for the game list" });
                exit.write(if ok { AppExit::Success } else { crate::exit::app_exit(1) });
            }
            _ => {}
        },
        _ => {}
    }
}

/// `--script end-to-menu` (a `--map` battle, not a screenshot run, which ends when the battle is decided): the dev key J sinks the
/// player's fleet 300 frames in, the Game Summary's continue arrow is pressed once it shows, and 60 frames into the main menu the run ends, with code
/// 1 if anything of the battle a player would see or hear is still there: its UI (such as the message layer with the end line
/// "Game Lost!  Exiting..."), lights or sounds, or a battle notice. (The render blocks' empty batch meshes are left out: each block
/// makes its one on any screen.)
#[allow(deprecated)] // Interaction, see pointer.rs
fn end_to_menu(
    cfg: Res<Config>,
    state: Res<State<crate::menu::Screen>>,
    mut buttons: Query<(&mut Interaction, &crate::menu::Action)>,
    left: Query<(), (Or<(With<crate::Scenario>, With<crate::Transient>)>, Or<(With<Node>, With<PointLight>, With<bevy::audio::AudioPlayer>)>)>,
    notice: Res<crate::commands::net::BattleNotice>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    (mut in_battle, mut on_menu): (Local<u32>, Local<u32>),
    mut exit: MessageWriter<AppExit>,
) {
    if cfg.script != Some(Script::EndToMenu) {
        return;
    }
    if *state.get() == crate::menu::Screen::Battle {
        *in_battle += 1;
        // The dev key J sinks the player's fleet (`scenario::debug_kill`), once the battle has loaded.
        match *in_battle {
            300 => keys.press(KeyCode::KeyJ),
            301 => keys.release(KeyCode::KeyJ),
            _ => {}
        }
        for (mut i, a) in &mut buttons {
            if matches!(a, crate::menu::Action::QuitToMenu) && *in_battle > 301 {
                *i = Interaction::Pressed;
            }
        }
        return;
    }
    *on_menu += 1;
    if *on_menu == 60 {
        let mut stale = vec![];
        if !left.is_empty() {
            stale.push(format!("{} battle entities", left.iter().count()));
        }
        if let Some(text) = notice.shown() {
            stale.push(format!("the notice {text:?}"));
        }
        if stale.is_empty() {
            info!("end-to-menu: PASS, nothing of the battle is left on the main menu");
            exit.write(AppExit::Success);
        } else {
            error!("end-to-menu: the main menu still has {}", stale.join(", "));
            exit.write(crate::exit::app_exit(1));
        }
    }
}

/// `--script report-offer --relay 127.0.0.1:9` (an address where no relay answers): on the main menu a crash's report is offered (#833
/// phase C), Send Report is pressed, and the run ends with code 0 once the offer says why it was not sent and the panel shows its
/// Try Again button, or with code 1 after 20 s.
#[allow(deprecated)] // Interaction, see pointer.rs
fn report_offer(
    mut commands: Commands,
    cfg: Res<Config>,
    offer: Option<Res<crate::report::Offer>>,
    mut buttons: Query<(&mut Interaction, &crate::menu::Action)>,
    time: Res<Time<Real>>,
    mut step: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    if cfg.script != Some(Script::ReportOffer) {
        return;
    }
    use crate::menu::Action;
    use crate::report::{Hide, Offer, Sending, Why, build};
    match *step {
        0 if time.elapsed_secs() > 2.0 => {
            let report = build(None, None, "openprocyon.previous.log", "ERROR openprocyon: panic: smoke\n", &[], &Hide::default());
            commands.insert_resource(Offer::new(Why::Crash, report));
            *step = 1;
        }
        1 => {
            for (mut i, a) in &mut buttons {
                if matches!(a, Action::SendReport) {
                    *i = Interaction::Pressed;
                    *step = 2;
                }
            }
        }
        2 => {
            let failed = offer.as_ref().is_some_and(|o| matches!(o.sending, Sending::Failed(_)));
            // The panel is drawn again with the failure: Send Report becomes Try Again (the same action).
            if failed && buttons.iter().any(|(_, a)| matches!(a, Action::SendReport)) {
                if let Some(Sending::Failed(why)) = offer.as_ref().map(|o| &o.sending) {
                    info!("report-offer: PASS, the offer shows and says why it was not sent: {why}");
                }
                exit.write(AppExit::Success);
                *step = 3;
            }
        }
        _ => {}
    }
    if *step < 3 && time.elapsed_secs() > 20.0 {
        error!("report-offer: the offer did not reach a failed send with its panel in 20 s (step {})", *step);
        exit.write(crate::exit::app_exit(1));
        *step = 3;
    }
}

/// `--script game-list-versions --menu games` (#833 phase D): the game list is given a game of this version and one of another
/// release (as if the local network had answered); the other is hidden, "Show all" shows it greyed and pickable, with its reason.
/// The run ends with code 0 when each step held, 1 at the first that did not or after 20 s. `--shot-frame` pictures: e.g. 60 (one
/// game, the button), 120 (both).
#[allow(deprecated)] // Interaction, see pointer.rs
fn game_list_versions(
    cfg: Res<Config>,
    mut games: Option<ResMut<crate::menu::net_menu::Games>>,
    menu: Option<Res<crate::menu::NetMenu>>,
    mut buttons: Query<(&mut Interaction, &crate::menu::Action)>,
    time: Res<Time<Real>>,
    mut step: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    if cfg.script != Some(Script::GameListVersions) {
        return;
    }
    use crate::commands::net::discovery::{GameInfo, Status};
    let (Some(games), Some(menu)) = (games.as_mut(), menu) else { return };
    let game = |id: u64, name: &str, build: String| GameInfo {
        id,
        name: name.into(),
        map: "red_rover".into(),
        players: 1,
        max: 4,
        protocol: crate::commands::net::PROTOCOL,
        build,
        os: crate::commands::net::hello::platform(),
        port: 9,
        ..GameInfo::default()
    };
    let ids = |rows: &[crate::menu::GameRow]| rows.iter().map(|r| r.id).collect::<Vec<_>>();
    let failed: Option<String> = match *step {
        0 if time.elapsed_secs() > 1.0 => {
            games.list_for_smoke(game(1, "This version", crate::commands::net::hello::build()));
            games.list_for_smoke(game(2, "A newer release", "99.0.0".into()));
            *step = 1;
            None
        }
        1 if cfg.frame >= 60 => {
            if ids(&menu.rows) != [1] || menu.hidden != 1 {
                Some(format!("expected game 1 shown and one hidden, got {:?} and {} hidden", ids(&menu.rows), menu.hidden))
            } else if let Some((mut i, _)) = buttons.iter_mut().find(|(_, a)| matches!(a, crate::menu::Action::ShowAllGames)) {
                *i = Interaction::Pressed;
                *step = 2;
                None
            } else {
                Some("no Show all button".into())
            }
        }
        2 if cfg.frame >= 90 => match menu.rows.iter().find(|r| r.id == 2) {
            None => Some("Show all did not show the other version's game".into()),
            Some(other) if !other.greyed() || !matches!(&other.status, Status::Version(why) if why.iter().any(|l| l.contains("99.0.0"))) => {
                Some(format!("the other version's game is not greyed with its reason: {:?}", other.status))
            }
            Some(other) => {
                info!("game-list-versions: PASS, the other version is hidden, then shown greyed: {}", other.status.details().join("; "));
                *step = 3;
                None
            }
        },
        3 if cfg.frame >= 130 => {
            exit.write(AppExit::Success);
            *step = 9;
            None
        }
        s if s < 9 && time.elapsed_secs() > 20.0 => Some(format!("did not finish in 20 s (step {s})")),
        _ => None,
    };
    if let Some(why) = failed {
        error!("game-list-versions: {why}");
        exit.write(crate::exit::app_exit(1));
        *step = 9;
    }
}

/// `--script relay-option --menu display` (#833 phase D): clicks the Display Options page's Relay row, types `127.0.0.1:9` into it as
/// key presses, checks the option is saved and is the relay the game uses, then empties the box and checks the game uses no relay.
/// The run ends with code 0 when each step held, 1 at the first that did not or after 20 s. Run it with a scratch user folder
/// (`tools/shot.sh` makes one): it saves `settings.json`. `--shot-frame` pictures: e.g. 70 (the address typed).
#[allow(deprecated)] // Interaction, see pointer.rs
fn relay_option(
    cfg: Res<Config>,
    settings: Option<Res<crate::menu::Settings>>,
    mut boxes: Query<(&mut Interaction, &crate::menu::Action)>,
    mut keys: MessageWriter<bevy::input::keyboard::KeyboardInput>,
    time: Res<Time<Real>>,
    mut step: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    use bevy::input::keyboard::{Key, KeyboardInput, NativeKeyCode};
    if cfg.script != Some(Script::RelayOption) {
        return;
    }
    let Some(settings) = settings else { return };
    let mut press = |key: Key| {
        let code = KeyCode::Unidentified(NativeKeyCode::Unidentified);
        keys.write(KeyboardInput { key_code: code, logical_key: key, state: bevy::input::ButtonState::Pressed, text: None, repeat: false, window: Entity::PLACEHOLDER });
    };
    const TYPED: &str = "127.0.0.1:9";
    let failed: Option<String> = match *step {
        0 if cfg.frame >= 30 => match boxes.iter_mut().find(|(_, a)| matches!(a, crate::menu::Action::Focus(Some(crate::menu::Field::Relay)))) {
            Some((mut i, _)) => {
                *i = Interaction::Pressed;
                *step = 1;
                None
            }
            None => Some("no Relay row on the Display Options page".into()),
        },
        1 if cfg.frame >= 40 => {
            // Clear what the box shows (a release's default), then type the address.
            for _ in 0..crate::menu::MAX_RELAY {
                press(Key::Backspace);
            }
            for c in TYPED.chars() {
                press(Key::Character(c.to_string().into()));
            }
            *step = 2;
            None
        }
        2 if cfg.frame >= 60 => {
            let used = crate::commands::net::relay_address();
            if settings.relay.as_deref() != Some(TYPED) || used.as_deref() != Some(TYPED) {
                Some(format!("typed {TYPED}, the option is {:?} and the game uses {used:?}", settings.relay))
            } else {
                *step = 3;
                None
            }
        }
        3 if cfg.frame >= 80 => {
            for _ in TYPED.chars() {
                press(Key::Backspace);
            }
            *step = 4;
            None
        }
        4 if cfg.frame >= 100 => {
            let used = crate::commands::net::relay_address();
            if settings.relay.as_deref() != Some("") || used.is_some() {
                Some(format!("emptied, the option is {:?} and the game uses {used:?}", settings.relay))
            } else {
                info!("relay-option: PASS, the typed relay is saved and used, and the emptied box turns internet games off");
                exit.write(AppExit::Success);
                *step = 9;
                None
            }
        }
        s if s < 9 && time.elapsed_secs() > 20.0 => Some(format!("did not finish in 20 s (step {s})")),
        _ => None,
    };
    if let Some(why) = failed {
        error!("relay-option: {why}");
        exit.write(crate::exit::app_exit(1));
        *step = 9;
    }
}

/// `--script detonate --mod <a mod whose heavy or medium cannon shells the player may set off>` (#257, an engine extension): auto fire on and
/// the nearest enemy targeted (again every 5 s), and half a second after a bank of the player's ship first has a shell in flight to
/// set off, a click on its icon (`Kind::Detonate`, through the order path). PASS once a shell of the ship splits or bursts after the
/// click (a separation's `Shoot` or a `Detonate` naming it; the mod's bullets do neither on their own before 100 s); exit 1 if no
/// bank had a shell to set off within 300 s of game time, or nothing went off within 10 s of the click.
fn detonate(
    cfg: Res<Config>,
    loading: Option<Res<crate::loading::Loading>>,
    time: Res<Time>,
    fused: Res<crate::combat::FusedBanks>,
    me: Query<(Entity, &crate::Ship, &Transform), With<crate::PlayerShip>>,
    ships: Query<(Entity, &crate::Ship, &crate::combat::Health, &Transform)>,
    mut orders: crate::commands::Orders,
    (mut clock, mut seen, mut sent): (Local<f32>, Local<Option<(usize, f32)>>, Local<Option<(usize, f32)>>),
    (mut split, mut burst): (MessageReader<crate::combat::Shoot>, MessageReader<crate::combat::Detonate>),
    mut exit: MessageWriter<AppExit>,
) {
    use crate::commands::Kind;
    if cfg.script != Some(Script::Detonate) || loading.is_some() {
        return;
    }
    let Ok((e, ship, tf)) = me.single() else { return };
    let before = *clock;
    *clock += time.delta_secs();
    if before == 0.0 {
        orders.send(Kind::AutoFire { ship: e, on: true });
    }
    if (before / 5.0).floor() != (*clock / 5.0).floor() || before == 0.0 {
        let enemy = ships
            .iter()
            .filter(|(_, s, h, _)| s.side != ship.side && !h.destroyed)
            .min_by(|a, b| a.3.translation.distance_squared(tf.translation).total_cmp(&b.3.translation.distance_squared(tf.translation)));
        orders.send(Kind::Target { ship: e, target: enemy.map(|x| x.0), spot: None });
    }
    let went_off = split.read().filter(|m| m.shooter == e).count() + burst.read().filter(|m| m.shooter == Some(e)).count() > 0;
    match (*sent, *seen) {
        (Some((usize::MAX, _)), _) => {}
        (Some((bank, _)), _) if went_off => {
            info!("detonate: PASS bank {bank}'s shell was set off");
            exit.write(AppExit::Success);
            *sent = Some((usize::MAX, 0.0));
        }
        (Some((bank, at)), _) if *clock > at + 10.0 => {
            error!("detonate: bank {bank}'s click set nothing off in 10 s");
            exit.write(crate::exit::app_exit(1));
            *sent = Some((usize::MAX, 0.0));
        }
        (Some(_), _) => {}
        (None, None) => *seen = fused.0.first().map(|b| (*b, *clock)),
        (None, Some((bank, at))) if *clock >= at + 0.5 => {
            info!("detonate: bank {bank} has a shell in flight, clicking its icon");
            orders.send(Kind::Detonate { ship: e, bank });
            *sent = Some((bank, *clock));
        }
        (None, Some(_)) => {}
    }
    if sent.is_none() && *clock > 300.0 {
        error!("detonate: no bank had a shell to set off in 300 s");
        exit.write(crate::exit::app_exit(1));
        *sent = Some((usize::MAX, 0.0));
    }
}

/// `--script try-weapon --try-weapon <gun>` (#1039): PASS once every mount of the player's ship carries the gun and the ship has fired
/// the gun's bullet at its target (a `Fired` naming it); exit 1 if it has not within 60 s of game time.
fn try_weapon(
    cfg: Res<Config>,
    loading: Option<Res<crate::loading::Loading>>,
    time: Res<Time>,
    lib: Res<crate::combat::Library>,
    me: Query<(Entity, &crate::combat::GunStates, &crate::scenario::try_weapon::TryGun), With<crate::PlayerShip>>,
    mut fired: MessageReader<crate::combat::Fired>,
    mut exit: MessageWriter<AppExit>,
    (mut clock, mut shot, mut done): (Local<f32>, Local<bool>, Local<bool>),
) {
    if cfg.script != Some(Script::TryWeapon) || loading.is_some() || *done {
        fired.clear();
        return;
    }
    *clock += time.delta_secs();
    let Ok((e, guns, tried)) = me.single() else { return };
    let names = guns.names();
    let bullet = &lib.guns[&tried.0].bullet;
    *shot |= fired.read().filter(|m| m.shooter == e && m.target.is_some()).any(|m| &m.bullet == bullet);
    if *shot && names.iter().all(|g| *g == tried.0) {
        info!("try-weapon: PASS all {} mounts carry {} and fired {bullet}", names.len(), tried.0);
        exit.write(AppExit::Success);
        *done = true;
    } else if *clock > 60.0 {
        error!("try-weapon: no {bullet} fired at the target in 60 s (mounts: {names:?})");
        exit.write(crate::exit::app_exit(1));
        *done = true;
    }
}

/// `--script allstop`: the player's ship is held at All Stop from frame `--shot-frame / 2` on (open sails before, then the crew
/// furls them), to look at how a render profile folds the sails.
fn allstop(cfg: Res<Config>, mut ships: Query<&mut crate::Ship, With<crate::ship::PlayerShip>>) {
    if cfg.script != Some(Script::AllStop) || cfg.frame < cfg.shot_frame / 2 {
        return;
    }
    for mut ship in &mut ships {
        crate::helm::halt(&mut ship);
    }
}

/// `--script journal --mission 2`: presses the journal's key from 60 frames into the battle (until the opening cutscene lets it) (the journal opens over the paused battle) and,
/// once it has opened, its Next button; 30 frames later the second page must show over the paused battle; 570 frames on (time for a
/// picture of it) Esc must close it and resume the battle. `--script journal-end --mission 2`: the console's `win` (Goto Next Level)
/// at 60; once the end line has shown, the journal must open by itself over the paused battle, its exit is pressed, and the next
/// mission must load. Each logs its PASS line and ends the run, or ends it with code 1 when a check fails.
#[allow(deprecated)] // Interaction, see pointer.rs
#[allow(clippy::too_many_arguments)]
fn journal(
    cfg: Res<Config>,
    (mut keys, binds): (ResMut<ButtonInput<KeyCode>>, Res<crate::bindings::Bindings>),
    (book, ig, vtime): (Res<crate::menu::journal::Journal>, crate::menu::InGame, Res<Time<Virtual>>),
    mut buttons: Query<(&mut Interaction, &crate::menu::journal::JournalButton)>,
    mut console: ResMut<crate::rules::console::Console>,
    loading: Option<Res<crate::loading::Loading>>,
    (mut frame, mut turned, mut waited): (Local<u32>, Local<Option<u32>>, Local<f32>),
    real: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    use crate::menu::journal::JournalButton;
    let script = cfg.script.filter(|s| matches!(s, Script::Journal | Script::JournalEnd));
    let Some(script) = script.filter(|_| loading.is_none()) else { return };
    *frame += 1;
    *waited += real.delta_secs();
    let key = binds.key(crate::bindings::Act::Journal);
    keys.release(key);
    keys.release(KeyCode::Escape);
    let open = ig.page() == Some(crate::menu::Page::Journal);
    let mut end = |why: Option<String>| match why {
        Some(why) => {
            error!("{}: {why}", script.name());
            exit.write(crate::exit::app_exit(1));
        }
        None => {
            info!("{}: PASS", script.name());
            exit.write(AppExit::Success);
        }
    };
    let mut press = |which: JournalButton| buttons.iter_mut().filter(|b| *b.1 == which).for_each(|mut b| *b.0 = Interaction::Pressed);
    if *waited > 90.0 {
        return end(Some(format!("timed out: open {open}, page {}, ending {}", book.page, book.ending)));
    }
    if script == Script::JournalEnd {
        match *frame {
            _ if cfg.map.as_deref() != Some("mission02") && turned.is_some() => end(None),
            1 if cfg.map.as_deref() != Some("mission02") => end(Some("run it with --mission 2".into())),
            60 => console.submit("win"),
            _ if open && book.ending && book.ready() && !vtime.is_paused() => end(Some("the battle runs under the journal".into())),
            _ if open && book.ending && book.ready() => {
                press(JournalButton::Exit);
                *turned = Some(*frame);
            }
            _ => {}
        }
        return;
    }
    match (*frame, *turned) {
        // The key does nothing under the opening cutscene: try every 10 frames until the journal opens.
        (f, None) if f >= 60 && f % 10 == 0 && !open => keys.press(key),
        (_, None) if open && book.ready() => {
            press(JournalButton::Next);
            *turned = Some(*frame);
        }
        (f, Some(t)) if f == t + 30 && !(open && book.page == 1 && vtime.is_paused()) => {
            end(Some(format!("expected the second page over the paused battle: open {open}, page {}, paused {}", book.page, vtime.is_paused())))
        }
        (f, Some(t)) if f == t + 600 => keys.press(KeyCode::Escape),
        (f, Some(t)) if f == t + 630 => end((open || vtime.is_paused()).then(|| "Esc did not close the journal and resume the battle".into())),
        _ => {}
    }
}

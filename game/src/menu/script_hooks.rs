//! Test-script hooks of the front end (`--menu <screen> --script <name>`): they press buttons and fill choices so smoke runs and
//! screenshots reach a screen's state without a player. They are not part of the menu's behaviour; `menu.rs` only registers them.

use bevy::prelude::*;

use super::{Action, BakeJob, BuildMenu, Kind, ModList, RunButtons, Screen, Skirmish, SkyBake, apply};
use crate::combat::Library;
use crate::scenario::Race;
use crate::smoke::Script;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, fleet_hook.run_if(in_state(Screen::Fleet)))
        .add_systems(Update, mods_bake_hook.run_if(in_state(Screen::Mods)))
        .add_systems(Update, mods_pick_hook.run_if(in_state(Screen::Mods)))
        .add_systems(Update, missions_play_hook.after(BuildMenu).before(RunButtons).run_if(in_state(Screen::Missions)))
        .add_systems(Update, map_info_hook.before(super::autolaunch).run_if(in_state(Screen::Lobby)))
        .add_systems(Update, net_menu_hook.after(BuildMenu).before(RunButtons));
}

/// Smoke hook (`--script net-menu-host` / `net-menu-join`, #750 phase 4 I; `net-play-host` / `net-play-join`, phase 4 J): plays the
/// network menus as a player clicks them, one press of a drawn button at a time. The host goes Multiplayer > Create > Next (hosting
/// the first open map listed); the joining machine goes Multiplayer, waits for a game it can join, picks it and presses Join. Each
/// logs when it is in the lobby.
/// With a relay set (`--relay`), the host hosts on it and the joining machine picks an internet row of the list (#833 phase B).
/// - `net-menu-join` then leaves the lobby (Quit) and quits once back on the game list, so the host's log shows the join and the leave.
/// - `net-play-host` / `net-play-join` pick a fleet type when their row has none, Assemble Fleet > Auto Assign > back, then I'm
///   Ready; the host then presses Launch once it lights. Both log when the match starts (after Waiting For Players) and quit a little later, the joining
///   machine first: it exits with 0, the host then sees it leave and exits with 4 ("a player left"), as any match a player quits.
#[allow(deprecated)] // Interaction, see pointer.rs
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
fn net_menu_hook(
    cfg: Res<crate::Config>,
    state: Res<State<Screen>>,
    net: Res<super::NetMenu>,
    (lobby, seats, waiting): (Option<Res<crate::commands::net::lobby::NetLobby>>, Option<Res<super::NetSeats>>, Option<Res<crate::commands::net::WaitingForPlayers>>),
    (sk, notice): (Res<Skirmish>, Res<crate::commands::net::Notice>),
    mut buttons: Query<(&mut Interaction, &Action)>,
    mut last: Local<u32>,
    mut frame: Local<u32>,
    mut done: Local<(bool, bool, bool, Option<u32>)>,
    mut exit: MessageWriter<AppExit>,
) {
    use crate::smoke::Script as S;
    let Some(script) = cfg.script.filter(|s| matches!(s, S::NetMenuHost | S::NetMenuJoin | S::NetPlayHost | S::NetPlayJoin)) else { return };
    let host = matches!(script, S::NetMenuHost | S::NetPlayHost);
    let play = matches!(script, S::NetPlayHost | S::NetPlayJoin);
    let (hosted, left, saw_waiting, started) = &mut *done;
    // One press, then a pause for the screen to rebuild (frames counted here: `Config::frame` counts only screenshot runs).
    *frame += 1;
    if *state.get() == Screen::Battle {
        *saw_waiting |= waiting.is_some();
        if *saw_waiting && waiting.is_none() && started.is_none() {
            info!("{}: the match started", script);
            *started = Some(*frame);
        }
        if started.is_some_and(|f| *frame > f + if host { 240 } else { 90 }) {
            exit.write(AppExit::Success);
        }
        return;
    }
    if *frame < 30 || *frame < *last + 20 {
        return;
    }
    // With a relay set, an internet game (the host's Create Network Game hosts there by default, #833 phase B), else a LAN game: a
    // game of another kind on the same network is not the one this run's host made.
    let pick = net.rows.iter().find(|r| !r.greyed() && r.code.is_some() == net.relay).map(|r| r.id);
    let want: Option<Box<dyn Fn(&Action) -> bool>> = match (*state.get(), host) {
        (Screen::Main, _) => Some(Box::new(|a| matches!(a, Action::Goto(Screen::GameList)))),
        (Screen::GameList, true) => Some(Box::new(|a| matches!(a, Action::Goto(Screen::CreateNetwork)))),
        // An open map: a historical map's other rows start as computers, which leaves no place to join.
        (Screen::CreateNetwork, true) if sk.historical => Some(Box::new(|a| matches!(a, Action::Historical(false)))),
        (Screen::CreateNetwork, true) => Some(Box::new(|a| matches!(a, Action::HostGame))),
        (Screen::GameList, false) if notice.0.is_some() && !*left => {
            error!("{}: the join failed: {}", script, notice.0.as_deref().unwrap_or_default());
            exit.write(crate::exit::app_exit(1));
            None
        }
        (Screen::GameList, false) if *left => {
            info!("net-menu-join: back on the game list; quitting");
            exit.write(AppExit::Success);
            None
        }
        (Screen::GameList, false) if net.joinable().is_some() => Some(Box::new(|a| matches!(a, Action::JoinGame))),
        (Screen::GameList, false) => pick.map(|n| -> Box<dyn Fn(&Action) -> bool> { Box::new(move |a| matches!(a, Action::PickGame(i) if *i == n)) }),
        (Screen::Fleet, _) if play => {
            let me = sk.me().and_then(|i| sk.slots.get(i));
            if me.is_some_and(|s| s.fleet.is_empty()) { Some(Box::new(|a| matches!(a, Action::AutoAssign))) } else { Some(Box::new(|a| matches!(a, Action::Goto(Screen::Lobby)))) }
        }
        (Screen::Lobby, _) => match lobby.as_ref().and_then(|l| l.peer().seat()).map(|(r, _)| r) {
            Some(row) if !host && !play && !*left => {
                info!("net-menu-join: in the lobby on row {row}; leaving");
                *left = true;
                Some(Box::new(|a| matches!(a, Action::LeaveNetwork)))
            }
            Some(row) if host && !*hosted => {
                info!("{}: hosting, in the lobby on row {row}", script);
                *hosted = true;
                None
            }
            Some(row) if play => {
                let me = &sk.slots[row];
                let ready = seats.as_ref().is_some_and(|s| s.me_ready());
                if ready && host {
                    Some(Box::new(|a| matches!(a, Action::Launch)))
                } else if ready {
                    None
                } else if sk.free_teams() && me.race == Race::Unchosen {
                    if sk.dropdown == Some(super::Cell::Fleet(row)) {
                        Some(Box::new(move |a| matches!(a, Action::Choose(super::Cell::Fleet(r), super::Choice::Fleet(Race::Pirate)) if *r == row)))
                    } else {
                        Some(Box::new(move |a| matches!(a, Action::Dropdown(Some(super::Cell::Fleet(r))) if *r == row)))
                    }
                } else if sk.open() && me.fleet.is_empty() {
                    Some(Box::new(|a| matches!(a, Action::Goto(Screen::Fleet))))
                } else {
                    Some(Box::new(|a| matches!(a, Action::Ready)))
                }
            }
            _ => None,
        },
        _ => None,
    };
    let Some(want) = want else { return };
    for (mut i, a) in &mut buttons {
        if want(a) {
            *i = Interaction::Pressed;
            *last = *frame;
            return;
        }
    }
}

/// Screenshot hook (`--menu lobby --script map-info`): opens the Map Description dialog.
fn map_info_hook(mut sk: ResMut<Skirmish>, cfg: Res<crate::Config>) {
    if !sk.map_info && cfg.script == Some(Script::MapInfo) {
        sk.map_info = true;
    }
}

/// Smoke hook (`--menu mods --script mods-bake`): picks the Remaster look and presses "Bake HD skies", so a screenshot shows the
/// bake running, then presses Stop after the late shot (`_late.png`) if it still runs, so the run also checks that stopping
/// ends the baker; a late frame past the bake's end shows it finished instead.
/// It bakes into the real user folder: point XDG_DATA_HOME at a scratch folder to keep a player's own skies.
fn mods_bake_hook(mut mods: ResMut<ModList>, mut job: ResMut<BakeJob>, cfg: Res<crate::Config>, mut pressed: Local<u8>) {
    if cfg.script != Some(crate::smoke::Script::ModsBake) {
        return;
    }
    let press = match *pressed {
        0 => true,
        1 => cfg.frame > cfg.late_frame + 20 && matches!(mods.bake, SkyBake::Running { .. }),
        _ => false,
    };
    if press {
        *pressed += 1;
        mods.picked = mods.mods.iter().position(|m| m.id == "remaster");
        mods.bake_or_stop(&mut job);
    }
}

/// Smoke hook (`--menu mods --script mods-pick`): picks the first switched-on mod, so a screenshot shows its panel with its place in
/// the load order (the Earlier / Later buttons) and any conflict with another switched-on mod.
fn mods_pick_hook(mut mods: ResMut<ModList>, cfg: Res<crate::Config>, mut done: Local<bool>) {
    if *done || cfg.script != Some(crate::smoke::Script::ModsPick) {
        return;
    }
    *done = true;
    mods.picked = mods.mods.iter().position(|m| m.enabled);
}

/// Smoke hook (`--menu missions --script missions-play`): presses the Custom Missions screen's Play button once it is drawn, so the
/// run starts the first custom mission the way a click does (needs a mission mod switched on or passed with `--mod`).
#[allow(deprecated)] // Interaction, see pointer.rs
fn missions_play_hook(cfg: Res<crate::Config>, mut buttons: Query<(&mut Interaction, &Action)>, mut done: Local<bool>) {
    if *done || cfg.script != Some(crate::smoke::Script::MissionsPlay) || cfg.frame < 30 {
        return;
    }
    for (mut i, a) in &mut buttons {
        if matches!(a, Action::PlayMission(_)) {
            *i = Interaction::Pressed;
            *done = true;
        }
    }
}

/// Screenshot hook (`--menu fleet --script fleet-crew|fleet-arms`): an auto-assigned Navy fleet with the Crew / Arms screen open;
/// `fleet-profile` / `fleet-profile-crew` open the Save Fleet / Save Crew dialog on it, typed with a name.
fn fleet_hook(mut sk: ResMut<Skirmish>, lib: Res<Library>, cfg: Res<crate::Config>, mut done: Local<bool>) {
    use crate::smoke::Script as S;
    if *done || !matches!(cfg.script, Some(S::FleetCrew | S::FleetArms | S::FleetProfile | S::FleetProfileCrew)) {
        return;
    }
    *done = true;
    if let Some(i) = sk.slots.iter().position(|s| s.kind == Kind::Human) {
        sk.slots[i].race = Race::Navy;
    }
    sk.fleet_size = 5;
    apply(&mut sk, &lib, &Action::AutoAssign);
    sk.arms_open = cfg.script != Some(S::FleetProfile);
    sk.arms_tab = cfg.script == Some(S::FleetArms);
    match cfg.script {
        Some(S::FleetProfile) => sk.open_profile(crate::profiles::Kind::Fleet, true, &lib),
        Some(S::FleetProfileCrew) => sk.open_profile(crate::profiles::Kind::Crew, true, &lib),
        _ => {}
    }
    if let Some(d) = sk.profile.as_mut() {
        d.name = "Strike fleet".into();
    }
    // The fleet profile is saved, then listed in the Load dialog with its points.
    if cfg.script == Some(S::FleetProfile) {
        sk.do_profile(&lib);
        sk.open_profile(crate::profiles::Kind::Fleet, false, &lib);
        sk.pick_profile(0);
    }
}

//! Campaign save and load lists (front end and in-game menu) and F3/F4 quick save/load.
use bevy::prelude::*;

use super::*;

/// State of the Load / Save lists (front-end Load Campaign screen and the in-game pages).
#[derive(Resource, Default)]
pub struct SaveUi {
    pub list: Vec<(CampaignSave, bool)>,
    pub selected: Option<usize>,
    /// First row of the classic fixed-height list.
    pub scroll: usize,
    pub name: String,
    pub status: Option<&'static str>, // string id (or plain text) shown above the list
    /// Not retail: the list is sorted oldest first (the Saved heading flips it); newest first otherwise.
    pub oldest_first: bool,
}
impl SaveUi {
    pub(super) fn open(&mut self) {
        *self = Self { list: crate::campaign::list_saves(), ..default() };
    }
    /// The player's newest save (shipped mission-start saves do not count), if any.
    pub fn newest(&self) -> Option<usize> {
        self.list.iter().enumerate().filter(|(_, s)| !s.1).max_by_key(|(_, s)| s.0.saved).map(|(i, _)| i)
    }
}

/// Not retail: how long ago a save was written, for the Load Campaign list ("just now", "5 min ago", "3 h ago", "2 days ago");
/// empty when unknown. Relative, so no calendar or time zone is needed.
pub fn save_age(saved: Option<std::time::SystemTime>, now: std::time::SystemTime) -> String {
    let Some(secs) = saved.and_then(|s| now.duration_since(s).ok()).map(|d| d.as_secs()) else { return String::new() };
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        86400..172800 => "1 day ago".into(),
        _ => format!("{} days ago", secs / 86400),
    }
}

/// Not retail: a save's mission as the list shows it: "Mission 4" for a retail campaign mission, else the mission id.
pub fn mission_label(id: &str) -> String {
    if crate::campaign::is_campaign(id) { format!("Mission {}", id["mission".len()..].trim_start_matches('0')) } else { id.to_owned() }
}

pub(super) const QUICK: &str = "QuickSave";

/// Load / Save / Remove / Quit buttons of the Load Campaign screen and the in-game menu.
/// PROVISIONAL: a save is a mission-start checkpoint plus the campaign counters; loading restarts that mission. No delete or overwrite
/// confirmation dialogs (the retail screens have them).
#[allow(deprecated)] // Interaction, see pointer.rs
pub(super) fn save_actions(
    q: Query<(&Interaction, &Action), Changed<Interaction>>,
    mut commands: Commands,
    (mut ui, ig, mut points, mut sk): (ResMut<SaveUi>, InGame, ResMut<CampaignPoints>, ResMut<Skirmish>),
    (mut paused, mut overlay): (ResMut<PausedByMenu>, ResMut<NextState<Overlay>>),
    mut cfg: ResMut<crate::Config>,
    mission: Option<Res<crate::campaign::CampaignRun>>,
    old: Query<Entity, Or<(With<crate::Scenario>, With<crate::Transient>)>>,
    roots: Query<Entity, With<MenuRoot>>,
    mut vtime: ResMut<Time<Virtual>>,
    mut next: ResMut<NextState<Screen>>,
    (keys, state, mut dialog): (Res<ButtonInput<KeyCode>>, Res<State<Screen>>, ResMut<crate::commands::net::NetDialog>),
) {
    let mut acts: Vec<Action> = q.iter().filter(|(i, _)| crate::pointer::down(i)).map(|(_, a)| a.clone()).collect();
    // Dev hook: `--script ingame-do-load` loads the mission 5 start save from the Load page at frame 120.
    if cfg.script == Some(crate::smoke::Script::IngameDoLoad) && cfg.frame == 120 {
        ui.selected = ui.list.iter().position(|s| s.0.mission == "mission05");
        acts.push(Action::DoLoad);
    }
    // Dev hook: `--script ingame-quit` presses Quit on the in-game menu at frame 120.
    if cfg.script == Some(crate::smoke::Script::IngameQuit) && cfg.frame == 120 {
        acts.push(Action::QuitToMenu);
    }
    // Dev hook: `--script quick` quick-saves at frame 60 and quick-loads at frame 120.
    acts.extend(match (cfg.script, cfg.frame) {
        (Some(crate::smoke::Script::Quick), 60) => Some(Action::QuickSave),
        (Some(crate::smoke::Script::Quick), 120) => Some(Action::QuickLoad),
        _ => None,
    });
    // Retail default bindings (UserProfiles/default.pft, DirectInput scancodes 0x3d / 0x3e): F3 Quick Save, F4 Quick Load.
    if *state.get() == Screen::Battle && ig.page().is_none() {
        acts.extend([(KeyCode::F3, Action::QuickSave), (KeyCode::F4, Action::QuickLoad)].into_iter().filter(|(k, _)| keys.just_pressed(*k)).map(|k| k.1));
    }
    acts.reverse();
    while let Some(a) = acts.pop() {
        match a {
            Action::QuickSave => {
                if let Some(m) = &mission {
                    match crate::campaign::write_save(&points.snapshot(QUICK, &m.mission)) {
                        Ok(()) => {
                            info!("quick saved {}", m.mission);
                            // The main menu's Continue reads this list: it must know the new save.
                            ui.list = crate::campaign::list_saves();
                            ui.selected = None;
                        }
                        Err(e) => warn!("quick save failed: {e}"),
                    }
                }
            }
            Action::QuickLoad => {
                ui.open();
                if let Some(n) = ui.list.iter().position(|s| !s.1 && s.0.name == QUICK) {
                    info!("quick loading {}", ui.list[n].0.mission);
                    ui.selected = Some(n);
                    acts.push(Action::DoLoad);
                }
            }
            Action::Continue => {
                ui.open();
                if let Some(n) = ui.newest() {
                    ui.selected = Some(n);
                    acts.push(Action::DoLoad);
                }
            }
            Action::OpenLoad => {
                ui.open();
                next.set(Screen::Load);
            }
            Action::Ingame(None) => close_overlay(&mut commands, &roots, &mut paused, &mut overlay, &mut vtime),
            Action::NextMission => {
                close_overlay(&mut commands, &roots, &mut paused, &mut overlay, &mut vtime);
                commands.insert_resource(crate::scenario::NextMission(true));
            }
            Action::Ingame(Some(p)) => {
                if p != Page::Menu {
                    ui.open();
                }
                overlay.set(Overlay::Open(p));
            }
            Action::SortSaves => {
                ui.oldest_first = !ui.oldest_first;
                let oldest = ui.oldest_first;
                ui.list.sort_by(|a, b| if oldest { a.0.saved.cmp(&b.0.saved) } else { b.0.saved.cmp(&a.0.saved) });
                (ui.selected, ui.scroll) = (None, 0);
            }
            Action::PickSave(n) => {
                ui.selected = Some(n);
                ui.status = None;
                if let (Some(Page::Save), Some((s, false))) = (ig.page(), ui.list.get(n)) {
                    ui.name = s.name.clone();
                }
            }
            Action::DoLoad => {
                let Some(save) = ui.selected.and_then(|n| ui.list.get(n)).map(|s| s.0.clone()) else { continue };
                points.restore(&save);
                (sk.map, cfg.map, cfg.ended, cfg.mission_ship) = (None, Some(save.mission), None, None);
                if *state.get() == Screen::Battle {
                    for e in &old {
                        commands.entity(e).despawn();
                    }
                    close_overlay(&mut commands, &roots, &mut paused, &mut overlay, &mut vtime);
                }
                next.set(Screen::Battle); // from the battle too: re-entering the state spawns the mission again
            }
            Action::DoSave => {
                let Some(m) = &mission else {
                    ui.status = Some("Only campaign missions can be saved.");
                    continue;
                };
                let name = if ui.name.trim().is_empty() { format!("Mission {}", m.mission.trim_start_matches("mission")) } else { ui.name.trim().to_string() };
                match crate::campaign::write_save(&points.snapshot(&name, &m.mission)) {
                    Ok(()) => {
                        ui.list = crate::campaign::list_saves();
                        ui.selected = ui.list.iter().position(|s| !s.1 && s.0.name == name);
                        ui.status = Some("IDGS_TPFRONTENDTEXT02_FILECHANGE_SAVED");
                    }
                    Err(e) => {
                        warn!("could not save: {e}");
                        ui.status = Some("Could not write the save file.");
                    }
                }
            }
            Action::Remove => {
                if let Some((s, false)) = ui.selected.and_then(|n| ui.list.get(n)) {
                    crate::campaign::delete_save(&s.name);
                    let status = ui.status;
                    ui.open();
                    ui.status = status;
                }
            }
            Action::QuitToMenu | Action::NetDialogOk => {
                let network = matches!(a, Action::NetDialogOk);
                if network {
                    dialog.0 = None;
                }
                if *state.get() == Screen::Battle {
                    for e in &old {
                        commands.entity(e).despawn();
                    }
                    // The mission is removed on leaving the battle (`reset_fleets`), not here: mission systems still running this frame would panic on it.
                    close_overlay(&mut commands, &roots, &mut paused, &mut overlay, &mut vtime);
                }
                // A network dialog goes back to the game list (the original), from the battle too.
                next.set(if network { Screen::GameList } else { Screen::Main });
            }
            _ => {}
        }
    }
}

/// Typing into the Save page's file name entry.
pub(super) fn save_text(mut keys: MessageReader<bevy::input::keyboard::KeyboardInput>, ig: InGame, mut ui: ResMut<SaveUi>) {
    use bevy::input::keyboard::Key;
    for k in keys.read().filter(|k| k.state.is_pressed() && ig.page() == Some(Page::Save)) {
        match &k.logical_key {
            Key::Character(c) if ui.name.chars().count() < 32 => ui.name.extend(c.chars().filter(|c| !c.is_control())),
            Key::Space if ui.name.chars().count() < 32 => ui.name.push(' '),
            Key::Backspace => {
                ui.name.pop();
            }
            _ => {}
        }
    }
}

/// Keys of the Load / Save profile dialog: typing the file name, Backspace, Enter (Load / Save), Escape (Cancel) and the wheel over the list.
pub(super) fn profile_keys(
    mut keys: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut sk: ResMut<Skirmish>,
    lib: Res<Library>,
) {
    use bevy::input::keyboard::Key;
    if sk.profile.is_none() {
        keys.clear();
        wheel.clear();
        return;
    }
    let dy: f32 = wheel.read().map(|w| w.y).sum();
    for k in keys.read().filter(|k| k.state.is_pressed()) {
        let Some(d) = sk.profile.as_mut() else { break };
        match &k.logical_key {
            Key::Character(c) if d.save && d.name.chars().count() < 32 => d.name.extend(c.chars().filter(|c| !c.is_control())),
            Key::Space if d.save && d.name.chars().count() < 32 => d.name.push(' '),
            Key::Backspace => {
                d.name.pop();
            }
            Key::Escape => sk.profile = None,
            Key::Enter => sk.do_profile(&lib),
            _ => {}
        }
    }
    if let Some(d) = sk.profile.as_mut().filter(|_| dy != 0.0) {
        d.scroll = (d.scroll as i64 - dy.signum() as i64).clamp(0, d.files.len().saturating_sub(PROFILE_ROWS) as i64) as usize;
    }
}

/// Rows of the dialog's file list (the retail list area is 90 units high).
pub const PROFILE_ROWS: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::CampaignSave;
    use std::time::{Duration, SystemTime};

    fn save(name: &str, shipped: bool, age: Option<u64>) -> (CampaignSave, bool) {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let saved = age.map(|a| now - Duration::from_secs(a));
        (CampaignSave { name: name.into(), mission: "mission02".into(), saved, ..default() }, shipped)
    }

    #[test]
    fn continue_picks_the_newest_save_of_the_player() {
        let mut ui = SaveUi { list: vec![save("start", true, Some(1)), save("old", false, Some(500)), save("new", false, Some(20))], ..default() };
        assert_eq!(ui.newest(), Some(2));
        ui.list.retain(|s| s.1);
        assert_eq!(ui.newest(), None, "a shipped mission-start save is not something to continue");
    }

    #[test]
    fn the_list_reads_ages_and_missions_in_words() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let ago = |s: u64| save_age(Some(now - Duration::from_secs(s)), now);
        assert_eq!([ago(5), ago(300), ago(7200), ago(90_000), ago(400_000)], ["just now", "5 min ago", "2 h ago", "1 day ago", "4 days ago"]);
        assert_eq!(save_age(None, now), "");
        assert_eq!(mission_label("mission04"), "Mission 4");
        assert_eq!(mission_label("mission12"), "Mission 12");
        assert_eq!(mission_label("my_mod_01"), "my_mod_01");
    }
}

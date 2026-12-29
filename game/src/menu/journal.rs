//! The mission journal (#913): retail `Journal Screen.tst`, a screen of the in-game menu (its `ImplName` is the in-game menu's), so
//! it is a page of the in-game menu overlay here and pauses the battle as that menu does (PROVISIONAL: inferred from the screen
//! file, not observed). One journal per mission: `media.json` `journal` (a title and pages of text, a spoken line and a picture,
//! the hud sprite `Journal_Mission<N>_Shot<K>`) and `mission.json` `journal_music`. The bindable "Show Journal Screen" opens and closes
//! it; it never opens by itself at the start of a mission. When 'Goto Next Level' won the mission, the end line's 10 s
//! (`summary_on_end`) open it instead of the Game Summary, and its exit then continues to the next mission (PROVISIONAL, as
//! #913 plans it; not observed).
//!
//! This module owns the journal's state, input and sound; the layout draws it (`screens.messages`, the `journal.*` bindings).
use bevy::prelude::*;
use serde_json::Value;

use super::{InGame, MenuRoot, Overlay, Page, PausedByMenu, Screen, close_overlay};

/// Seconds the journal takes to open when hud.hdt has no `Animation Speed: Journal Open/Close` (its value in the retail file).
const OPEN_SECS: f32 = 1.5;
/// The share of the opening at which the title and the buttons start to move in, when hud.hdt has no `Journal: Start Move Buttons`.
const READY_AT: f32 = 0.7;
/// The open-book picture the importer stitches from the retail `Journal_BG_*` tiles (800x640, its top 800x600 the screen).
/// PROVISIONAL: nothing in the retail files names or places it; the retail layout draws it at the canvas top left (#913 follow-up).
pub const BOOK: &str = "menu/journal_bg.png";

/// One page: its text, its spoken line and its picture (a hud sprite).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JournalPage {
    pub text: String,
    pub speech: Option<String>,
    pub picture: Option<String>,
}

/// The open journal; `pages` is empty while none is open.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Journal {
    pub title: String,
    pub pages: Vec<JournalPage>,
    /// The music track that plays while it is open.
    pub music: Option<String>,
    /// The page shown.
    pub page: usize,
    /// Real seconds since it opened (the battle is paused under it).
    pub shown: f32,
    /// Opened by the end of a won mission: its exit continues to the next mission.
    pub ending: bool,
    /// The opening's length and the share of it at which the contents show (hud.hdt's, read when it opens).
    pub open_secs: f32,
    pub ready_at: f32,
    /// The book picture's path when the assets have a picture there ([`BOOK`]; an older import or a mod may not): the layout draws
    /// it behind the pages (PROVISIONAL, see [`BOOK`]), else the black glass box.
    pub book: Option<String>,
}

impl Journal {
    /// The journal of a map's script: none when its `media.json` has no journal page (every skirmish map, a custom mission).
    pub fn of(script: &crate::rules::BattleScript) -> Option<Journal> {
        Self::from_docs(script.script.media(), &script.data)
    }
    /// The journal of a mission's `media.json` and `mission.json`.
    pub fn from_docs(media: &Value, mission: &Value) -> Option<Journal> {
        let j = &media["journal"];
        let pages: Vec<JournalPage> = j["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                let name = |k: &str| p[k].as_str().filter(|s| !s.is_empty()).map(String::from);
                JournalPage { text: p["text"].as_str().unwrap_or_default().into(), speech: name("speech"), picture: name("picture") }
            })
            .collect();
        if pages.is_empty() {
            return None;
        }
        let music = mission["journal_music"].as_str().filter(|m| !crate::rules::refs::is_no_music(m)).map(String::from);
        let hud = |group: &str, key: &str| crate::sprites::value_in(crate::sprites::MENU_SKIN, group, key);
        Some(Journal {
            title: j["title"].as_str().unwrap_or_default().into(),
            pages,
            music,
            open_secs: hud("Animation Speed", "Animation Speed: Journal Open/Close").filter(|s| *s > 0.0).unwrap_or(OPEN_SECS),
            ready_at: hud("Journal Display", "Journal: Start Move Buttons").unwrap_or(READY_AT),
            book: crate::sprites::png_size(&crate::assets_dir().join(BOOK)).map(|_| BOOK.to_string()),
            ..default()
        })
    }
    pub fn is_open(&self) -> bool {
        !self.pages.is_empty()
    }
    /// How far it has opened, 0..1. PROVISIONAL: the whole journal fades in over the opening; the retail pieces that hud.hdt's
    /// "Journal Display" timings move in (edges, glass, title backdrop, button art) have no texture in the retail install.
    pub fn opened(&self) -> f32 {
        (self.shown / self.open_secs.max(0.01)).clamp(0.0, 1.0)
    }
    /// The title, the page and the buttons show (from `Journal: Start Move Buttons` of the opening).
    pub fn ready(&self) -> bool {
        self.is_open() && self.opened() >= self.ready_at
    }
    pub fn current(&self) -> Option<&JournalPage> {
        self.pages.get(self.page)
    }
    pub fn has_prev(&self) -> bool {
        self.page > 0
    }
    pub fn has_next(&self) -> bool {
        self.page + 1 < self.pages.len()
    }
    /// Turns `by` pages, within the journal; whether the page changed. PROVISIONAL: the page changes at once (hud.hdt's
    /// `Animation Speed: Journal Page Transition` is not used).
    pub fn turn(&mut self, by: i32) -> bool {
        let to = (self.page as i64 + i64::from(by)).clamp(0, self.pages.len().saturating_sub(1) as i64) as usize;
        let changed = to != self.page;
        self.page = to;
        changed
    }
}

/// The journal's buttons; a view tags its widgets with them.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum JournalButton {
    Prev,
    Next,
    Exit,
}

/// The journal that a decided battle's end line opens: a mission won by 'Goto Next Level' whose map has a journal.
pub fn at_end(script: Option<&crate::rules::BattleScript>, outcome: crate::scenario::Outcome) -> Option<Journal> {
    let script = script.filter(|s| outcome == crate::scenario::Outcome::Victory && s.script.ended.as_ref().is_some_and(|e| e.next_level))?;
    Journal::of(script).map(|j| Journal { ending: true, ..j })
}

/// Opens `journal` as the in-game menu's journal page, pausing the battle as the menu does.
pub(super) fn open(journal: Journal, shown: &mut Journal, overlay: &mut NextState<Overlay>, paused: &mut PausedByMenu, vtime: &mut Time<Virtual>, pausable: bool) {
    *shown = journal;
    overlay.set(Overlay::Open(Page::Journal));
    if pausable {
        paused.0.claim_afresh(vtime);
    }
}

/// The bindable key, the buttons and Esc: open, turn the pages, exit. The exit of a journal the end of a mission opened continues to
/// the next mission (or the main menu when there is none, as the end of a battle without a summary does).
#[allow(deprecated)] // Interaction, see pointer.rs
#[allow(clippy::too_many_arguments)]
pub fn input(
    (keys, binds, ig): (Res<ButtonInput<KeyCode>>, Res<crate::bindings::Bindings>, InGame),
    buttons: Query<(&Interaction, &JournalButton), Changed<Interaction>>,
    (mut book, script, outcome, run): (ResMut<Journal>, Option<Res<crate::rules::BattleScript>>, Res<crate::scenario::Outcome>, Option<Res<crate::campaign::CampaignRun>>),
    (mut overlay, mut paused, mut vtime, mut screen): (ResMut<NextState<Overlay>>, ResMut<PausedByMenu>, ResMut<Time<Virtual>>, ResMut<NextState<Screen>>),
    mut commands: Commands,
    roots: Query<Entity, With<MenuRoot>>,
    real: Res<Time<Real>>,
    players: Option<Res<crate::commands::Players>>,
) {
    let key = binds.just_pressed(&keys, crate::bindings::Act::Journal);
    if ig.page() != Some(Page::Journal) {
        book.pages.clear();
        // Not in a network match: only missions have a journal, and a match never plays one.
        // Not under a cutscene or the Crew & Arms screen: their own pause and input would go on under the journal.
        if key
            && ig.page().is_none()
            && !crate::rules::locked(script.as_deref())
            && *outcome == crate::scenario::Outcome::Playing
            && crate::gametime::pausable(players.as_deref())
            && let Some(j) = script.as_deref().and_then(Journal::of)
        {
            open(j, &mut book, &mut overlay, &mut paused, &mut vtime, true);
        }
        return;
    }
    book.shown += real.delta_secs();
    let mut exit = key || keys.just_pressed(KeyCode::Escape);
    for (i, b) in &buttons {
        if !crate::pointer::down(i) || !book.ready() {
            continue;
        }
        match b {
            JournalButton::Prev => _ = book.turn(-1),
            JournalButton::Next => _ = book.turn(1),
            JournalButton::Exit => exit = true,
        }
    }
    if !exit {
        return;
    }
    close_overlay(&mut commands, &roots, &mut paused, &mut overlay, &mut vtime);
    if book.ending {
        if crate::scenario::next_mission(run.as_deref(), *outcome).is_some() {
            commands.insert_resource(crate::scenario::NextMission(true));
        } else {
            screen.set(Screen::Main);
        }
    }
    book.pages.clear();
}

/// The journal's sounds: its music while it is open, with the battle's music held, and the page's spoken line (PROVISIONAL: that a
/// page reads its line when it shows; the export pairs each page with one).
#[derive(Component)]
pub struct JournalSound;

pub(super) fn sound(
    mut commands: Commands,
    assets: Res<AssetServer>,
    book: Res<Journal>,
    mut playing: Local<Option<(Option<Entity>, usize, Option<Entity>)>>,
    music: Query<(Entity, &AudioSink), With<crate::audio::Music>>,
    mut held: Local<Vec<Entity>>,
) {
    use bevy::audio::{AudioSinkPlayback, Volume};
    if !book.is_open() {
        if let Some((tune, _, voice)) = playing.take() {
            for e in [tune, voice].into_iter().flatten() {
                commands.entity(e).try_despawn();
            }
        }
        for e in held.drain(..) {
            if let Ok((_, sink)) = music.get(e) {
                sink.play();
            }
        }
        return;
    }
    for (e, sink) in &music {
        if !sink.is_paused() {
            sink.pause();
            held.push(e);
        }
    }
    let dialogue = Volume::Linear(crate::menu::volume(crate::menu::Setting::Dialogue));
    let line = |commands: &mut Commands, page: Option<&JournalPage>| page?.speech.as_ref().map(|s| play(commands, &assets, s, PlaybackSettings::DESPAWN.with_volume(dialogue)));
    match &mut *playing {
        None => {
            let vol = Volume::Linear(crate::audio::MUSIC_VOL * crate::menu::volume(crate::menu::Setting::Music));
            let tune = book.music.as_ref().map(|m| play(&mut commands, &assets, m, PlaybackSettings::LOOP.with_volume(vol)));
            let voice = line(&mut commands, book.current());
            *playing = Some((tune, book.page, voice));
        }
        Some((_, page, voice)) if *page != book.page => {
            if let Some(e) = voice.take() {
                commands.entity(e).try_despawn();
            }
            *voice = line(&mut commands, book.current());
            *page = book.page;
        }
        Some(_) => {}
    }
}

fn play(commands: &mut Commands, assets: &AssetServer, name: &str, settings: PlaybackSettings) -> Entity {
    commands.spawn((crate::Scenario, JournalSound, AudioPlayer::new(assets.load(crate::audio::sound(name))), settings)).id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn media() -> Value {
        json!({"journal": {"title": "Mission 2", "pages": [
            {"text": "one", "speech": "J02A", "duration": 3.0, "picture": "Journal_Mission2_Shot1"},
            {"text": "two", "speech": "J02B", "duration": 3.0, "picture": "Journal_Mission2_Shot2"}]}})
    }

    #[test]
    fn a_journal_reads_its_pages_and_music_and_turns_within_them() {
        let mut j = Journal::from_docs(&media(), &json!({"journal_music": "JOURNAL_Sombre"})).unwrap();
        assert_eq!((j.title.as_str(), j.pages.len(), j.music.as_deref()), ("Mission 2", 2, Some("JOURNAL_Sombre")));
        assert_eq!(j.pages[1], JournalPage { text: "two".into(), speech: Some("J02B".into()), picture: Some("Journal_Mission2_Shot2".into()) });
        assert!(!j.has_prev() && j.has_next());
        assert!(!j.turn(-1), "no page before the first");
        assert!(j.turn(1) && j.has_prev() && !j.has_next());
        assert!(!j.turn(1), "no page after the last");
        // Mission 13's 'JournalMusic' is a track; 'None' is no music; a map without journal pages has no journal.
        assert_eq!(Journal::from_docs(&media(), &json!({"journal_music": "None"})).unwrap().music, None);
        assert_eq!(Journal::from_docs(&json!({"journal": {}}), &json!({})), None);
        assert_eq!(Journal::from_docs(&Value::Null, &Value::Null), None);
    }

    /// The importer stitches the retail Journal_BG tiles into the book picture, 800x640, and a mission's journal finds it.
    #[test]
    #[ignore = "needs imported assets"]
    fn the_imported_book_picture_is_found() {
        let file = crate::assets_dir().join(BOOK);
        let size = crate::sprites::png_size(&file).unwrap_or_else(|| panic!("{} is not a picture", file.display()));
        assert_eq!(size, (800, 640));
        assert_eq!(Journal::from_docs(&media(), &Value::Null).unwrap().book.as_deref(), Some(BOOK));
    }

    #[test]
    fn the_contents_show_once_the_opening_reaches_the_buttons_share() {
        let mut j = Journal::from_docs(&media(), &Value::Null).unwrap();
        (j.open_secs, j.ready_at) = (1.5, 0.7);
        assert!(!j.ready());
        j.shown = 1.0;
        assert!(!j.ready() && (j.opened() - 2.0 / 3.0).abs() < 1e-6);
        j.shown = 1.05;
        assert!(j.ready());
        j.shown = 9.0;
        assert_eq!(j.opened(), 1.0);
    }

    /// Only a mission won by 'Goto Next Level' opens its journal at the end: not a defeat, not another end rule, not a map without one.
    #[test]
    fn the_end_of_a_mission_won_by_goto_next_level_opens_its_journal() {
        use crate::scenario::Outcome;
        let data = json!({"rules": [], "journal_music": "JOURNAL_Dark"});
        let ended = |next_level| crate::rules::Ended { next_level, summary: true, ..default() };
        let script = |media: Value, end| {
            let mut s = crate::rules::BattleScript::new("m", data.clone(), crate::rules::Script::new(&data, media));
            s.script.ended = Some(end);
            s
        };
        let won = script(media(), ended(true));
        let j = at_end(Some(&won), Outcome::Victory).expect("the journal opens");
        assert!(j.ending && j.music.as_deref() == Some("JOURNAL_Dark"));
        assert_eq!(at_end(Some(&won), Outcome::Defeat), None);
        assert_eq!(at_end(None, Outcome::Victory), None);
        assert_eq!(at_end(Some(&script(media(), ended(false))), Outcome::Victory), None, "another end rule");
        assert_eq!(at_end(Some(&script(json!({}), ended(true))), Outcome::Victory), None, "a map without a journal");
    }
}

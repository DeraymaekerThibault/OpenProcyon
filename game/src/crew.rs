//! Crew voice callouts (docs/re/sound.md "Crew voice lines"). `Tracker` turns snapshots of the player's situation into event names
//! (`content/voice/events.json`); `callouts` queues them and plays one line at a time. PROVISIONAL: the event grouping is the community remake's (but `thrusters_hit`, #913),
//! the thresholds and 15 s per-event cooldown are guesses; the speaker's voice follows `voice_line`; spotting uses shared sensors. Hazards
//! (nebula, storm, black hole, asteroids, dragons, whales, currents, meteors), weapon reports (torpedoes, mortars), fires, the
//! collision alarm and out-of-bounds are reported on entering/starting; the rules' 'Crew Speech - Toggle On Off' mutes them all.

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;

use crate::combat::{Health, Library};
use crate::menu::Screen;
use crate::scenario::Outcome;
use crate::{PlayerShip, Ship};

const COOLDOWN: f32 = 15.0;

/// Chance a due event is spoken (the original's per-event value); every other event always plays. PROVISIONAL: the original may roll
/// per voice line (some events list lines with 1.0 and 0.5), and rolls before or after its interval check.
fn play_chance(ev: &str) -> f32 {
    match ev {
        "engine_hit" | "thrusters_hit" | "weapons_destroyed" | "fire_weapon" => 0.5,
        _ => 1.0,
    }
}

/// The engineer's event for a destroyed section's critical system (docs/re/movement.md "Critical hits"); the other tags are silent.
/// The subtitles split the engines: ENGINEER07/07B (transformers) go with the transformers, ENGINEER09 (thrusters) with "Engines" (#913).
fn critical_event(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "Power Transformer Engines" => "engine_hit",
        "Engines" => "thrusters_hit",
        "Power Transformer Guns" => "weapons_destroyed",
        "Rudder Linkage" => "rudder_destroyed",
        "Munnitions" => "ammo_hit",
        _ => return None,
    })
}

/// What `Tracker` watches, gathered from the ECS each frame.
#[derive(Default, Clone)]
pub struct Snapshot {
    /// Hull (core) HP remaining, 0..1.
    pub hull: f32,
    /// Remaining HP fraction of each sail section.
    pub sails: Vec<f32>,
    /// Enemy ships: (id, detected by the player's group, destroyed).
    pub enemies: Vec<(u64, bool, bool)>,
    pub allies_lost: usize,
    pub docked: bool,
    pub boarding: bool,
    pub outcome: Option<bool>,
    /// Faction of each newly spotted enemy, by id ("pirate", "navy", "procyon", "civilian"): picks the faction line when there is one.
    pub races: Vec<(u64, &'static str)>,
    /// Hazards near or around the ship this frame; each callout plays when it starts.
    pub hazards: Vec<&'static str>,
    /// One-shot reports this frame (weapon fired, collision, out of bounds...).
    pub reports: Vec<&'static str>,
    pub fires: usize,
    pub weapons_left: usize,
}

#[derive(Default)]
pub struct Tracker {
    prev: Option<Snapshot>,
    spotted: Vec<u64>,
    hull_level: usize,
    sails_hit: bool,
}

impl Tracker {
    pub fn observe(&mut self, s: Snapshot) -> Vec<&'static str> {
        let mut out = vec![];
        if let Some(p) = &self.prev {
            // Hull callouts at 75/50/25 % remaining, once each.
            let level = [0.75, 0.5, 0.25].iter().filter(|t| s.hull <= **t).count();
            if level > self.hull_level {
                self.hull_level = level;
                out.push("hull_damage");
            }
            if !self.sails_hit && s.sails.iter().any(|f| *f < 0.75) {
                self.sails_hit = true;
                out.push("sails_damaged");
            }
            let gone = |v: &[f32]| v.iter().filter(|f| **f <= 0.0).count();
            if !s.sails.is_empty() && gone(&s.sails) == s.sails.len() && gone(&p.sails) < p.sails.len() {
                out.push("all_sails_destroyed");
            } else if gone(&s.sails) > gone(&p.sails) {
                out.push("sails_destroyed");
            }
            for &(id, detected, dead) in &s.enemies {
                if dead && p.enemies.iter().any(|e| e.0 == id && e.1 && !e.2) {
                    out.push("enemy_ship_destroyed");
                } else if !dead && detected && !self.spotted.contains(&id) {
                    self.spotted.push(id);
                    out.push(match s.races.iter().find(|r| r.0 == id).map(|r| r.1) {
                        Some("pirate") => "enemy_ship_spotted_pirate",
                        Some("navy") => "enemy_ship_spotted_navy",
                        Some("procyon") => "enemy_ship_spotted_procyon",
                        // The original's lookout: "Ironclad sighted, Cap'n!" for a Dark Matter hull.
                        Some("ironclad") => "ironclad_spotted",
                        Some("civilian") => "enemy_ship_spotted_civilian",
                        _ => "enemy_ship_spotted",
                    });
                }
            }
            for h in &s.hazards {
                if !p.hazards.contains(h) {
                    out.push(h);
                }
            }
            out.extend(s.reports.iter().copied());
            if s.fires > p.fires {
                out.push("put_out_fire");
            }
            if s.weapons_left == 0 && p.weapons_left > 0 {
                out.push("all_weapons_destroyed");
            }
            if s.allies_lost > p.allies_lost {
                out.push("ship_lost");
            }
            if s.docked != p.docked {
                out.push(if s.docked { "dock" } else { "undock" });
            }
            if s.boarding && !p.boarding {
                out.push("landing_party");
            }
            if s.outcome.is_some() && p.outcome.is_none() {
                out.push(if s.outcome == Some(true) { "mission_won" } else { "mission_failed" });
            }
        }
        self.prev = Some(s);
        out
    }
}

/// `content/voice/events.json`: event name -> voice files, per speaker set. Only the human-male set is read (other speakers swap the prefix).
#[derive(serde::Deserialize, Default)]
struct VoiceEvents {
    #[serde(rename = "HumanMale", default)]
    human_male: HashMap<String, Vec<String>>,
}

/// The table, read once through `data::load_asset`: a file that does not parse gives one named `error:` line and silent crew.
fn events() -> &'static VoiceEvents {
    static EVENTS: std::sync::OnceLock<VoiceEvents> = std::sync::OnceLock::new();
    EVENTS.get_or_init(|| crate::data::load_asset("voice/events.json", "the crew stays silent").unwrap_or_default())
}

/// Retail dialogue files are `<species><post><nn>`: two letters per species, one line set per post (not every species voices
/// every post). The table names the human-male files; other speakers swap the prefix.
const SPECIES_VOICE: [(&str, &str); 16] = [
    ("Human_Male", "hm"),
    ("Human_Female", "hf"),
    ("Procyon", "pr"),
    ("WAR_BOT", "ro"),
    ("Aquanog", "aq"),
    ("Arcturian", "ar"),
    ("Canid", "ca"),
    ("Cragorian", "cr"),
    ("Densadron", "de"),
    ("Felinid", "fe"),
    ("Geeorie", "ge"),
    ("Macriki", "mc"),
    ("Mantavor", "mn"),
    ("Optoc", "op"),
    ("Tuskrus", "tu"),
    ("Zirrelian", "zi"),
];
/// Dialogue post name -> `crew_arms::ROLES` index.
/// What the lookout calls a sighted enemy: its race ("pirate", "navy", "procyon", "civilian", else ""), or "ironclad" for a Procyon
/// hull with a Dark Matter engine (the original picks "Ironclad sighted" over "Procyon vessel sighted" by the engine type alone).
fn sighting_kind(class: &crate::data::Class) -> &'static str {
    let race = class.race.to_lowercase();
    match ["pirate", "navy", "procyon", "civilian"].into_iter().find(|r| race.contains(r)).unwrap_or("") {
        "procyon" if class.dark_matter => "ironclad",
        kind => kind,
    }
}

const POSTS: [(&str, usize); 7] = [("gunner", 0), ("captain", 1), ("firstmate", 2), ("helmsman", 3), ("engineer", 4), ("rigger", 5), ("spotter", 7)];

/// The faction's generic crew (voice prefix, face) when no named crew member holds the post. The face is the Crew screen's default
/// for the faction (`CrewFace_<race>_0`, owner observation). PROVISIONAL: pirates' generic crew voice is not established (owner
/// recollection: possibly an alien set), human male until checked.
fn faction_crew(race: &str) -> (&'static str, &'static str) {
    match race {
        r if r.contains("Procyon") => ("pr", "CrewFace_Procyon_0"),
        r if r.contains("Pirate") => ("hm", "CrewFace_Pirate_0"),
        _ => ("hm", "CrewFace_Navy_0"),
    }
}

/// A voice file for `event` and the speaker's talking-head face, rotating through the event's variants with `n`: spoken by the
/// first named crew member at the line's post whose species voices it, else by the ship's faction crew (`race` = the hull's
/// race), else the human-male table entry. `exists` says whether a dialogue file was imported.
pub fn voice_line(event: &str, n: usize, race: &str, posts: Option<&crate::crew_arms::CrewPosts>, exists: impl Fn(&str) -> bool) -> Option<(String, String)> {
    let table = &events().human_male;
    // A mod's table from before #913 has no thrusters_hit: the thrusters say the shared engine line, as they did then.
    let files = table.get(event).or_else(|| table.get("engine_hit").filter(|_| event == "thrusters_hit")).filter(|a| !a.is_empty())?;
    let base = files[n % files.len()].as_str();
    let rest = base.strip_prefix("hm")?;
    let role = POSTS.iter().find(|(p, _)| rest.starts_with(p)).map(|(_, r)| *r);
    let named = role.and_then(|r| posts.map(|p| &p.0[r])).into_iter().flatten();
    let (faction, face) = faction_crew(race);
    let voices = named.filter_map(|id| {
        let prefix = SPECIES_VOICE.iter().find(|v| Some(v.0) == crate::crew_arms::species(id))?.1;
        Some((prefix, crate::crew_arms::portrait(id).unwrap_or(face)))
    });
    let (file, face) = voices.chain([(faction, face)]).map(|(v, f)| (format!("{v}{rest}"), f)).find(|(f, _)| exists(f)).unwrap_or_else(|| (base.to_string(), face));
    Some((file, face.to_string()))
}

pub fn voice_exists(file: &str) -> bool {
    crate::assets_dir().join(format!("voice/{file}.ogg")).is_file()
}

pub fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, callouts.run_if(in_state(Screen::Battle)));
}

/// The world around the player that crew callouts react to (beyond the ships).
#[derive(bevy::ecs::system::SystemParam)]
struct Surroundings<'w, 's> {
    mission: Option<ResMut<'w, crate::rules::BattleScript>>,
    table: crate::alliance::Viewer<'w>,
    sensors: Res<'w, crate::environment::Sensors>,
    holes: Query<'w, 's, &'static GlobalTransform, With<crate::blackhole::BlackHole>>,
    rocks: Query<'w, 's, (&'static Transform, &'static crate::combat::Asteroid), Without<PlayerShip>>,
    animals: Query<'w, 's, (Entity, &'static crate::environment::SpaceAnimal, Has<crate::dragons::Dragon>), Without<PlayerShip>>,
    currents: Query<'w, 's, &'static crate::environment::Current>,
    meteors: Query<'w, 's, &'static GlobalTransform, With<crate::nebula::MeteorEmitter>>,
    fired: MessageReader<'w, 's, crate::combat::Fired>,
    rams: MessageReader<'w, 's, crate::collision::Ram>,
    fires: Query<'w, 's, &'static crate::combat::Fires, With<PlayerShip>>,
    guns: Query<'w, 's, &'static crate::combat::GunStates, With<PlayerShip>>,
}

fn callouts(
    mut commands: Commands,
    assets: Res<AssetServer>,
    time: Res<Time>,
    lib: Res<Library>,
    outcome: Option<Res<Outcome>>,
    player: Option<
        Single<(Entity, &Transform, &Ship, &Health, Has<crate::docking::Docker>, Has<crate::boarding::Boarding>, Option<&crate::crew_arms::CrewPosts>), With<PlayerShip>>,
    >,
    ships: Query<(Entity, &Transform, &Ship, &Health), Without<PlayerShip>>,
    busy: Query<(), With<crate::panels::CrewSpeech>>,
    mut world: Surroundings,
    mut tracker: Local<Tracker>,
    mut queue: Local<VecDeque<&'static str>>,
    mut last: Local<HashMap<&'static str, f32>>,
    mut n: Local<usize>,
    mut dead: Local<Vec<bool>>,
    // Its own generator: this runs once per drawn frame, and drawing from the simulation's `combat::Rng` here made shot scatter
    // depend on the frame rate (two autoplay runs parted at the first callout of a fight).
    mut rng: Local<crate::combat::Rng>,
) {
    let Some(player) = player else { return };
    let (me, tf, ship, hp, docked, boarding, posts) = *player;
    let here = tf.translation;
    let mut hazards = vec![];
    let mut reports = vec![];
    hazards.extend(world.sensors.hazards_at(here));
    // The rule's helm line, or the command ship outside its border zone (the helm's border check zeroes its throttle at every think; the
    // line's cooldown spaces the repeats).
    let rule_line = world.mission.as_deref_mut().is_some_and(|m| std::mem::take(&mut m.script.helm_off_course));
    if rule_line || (!hp.destroyed && !ship.zone.contains(here)) {
        reports.push("out_of_bounds");
    }
    let near = |p: Vec3, r: f32| p.distance(here) < r;
    if world.holes.iter().any(|h| near(h.translation(), 600.0)) {
        hazards.push("black_hole");
    }
    if world.rocks.iter().any(|(t, a)| a.hp > 0.0 && near(t.translation, 250.0)) {
        hazards.push("asteroids");
    }
    for (e, a, dragon) in &world.animals {
        // 'Report spotting' false: no sighting line at all (#913).
        if a.visible && a.report && world.sensors.player_sees(e, world.mission.as_deref()) {
            hazards.push(if dragon { "dragons" } else { "whale_spotted" });
        }
    }
    if world.currents.iter().any(|c| c.force(here) != Vec3::ZERO) {
        hazards.push("ethereum_current");
    }
    if world.meteors.iter().any(|m| near(m.translation(), 300.0)) {
        hazards.push("meteor_shower");
    }
    for f in world.fired.read().filter(|f| f.shooter == me) {
        if f.torpedo {
            reports.push("torpedoes_away");
        } else if !f.mine {
            // Retail: every gun's Firing Crew Alert is fire_weapon except the torpedo's and the mine's (none); no gun uses fire_mortar.
            reports.push("fire_weapon");
        }
    }
    // A destroyed section's systems speak, once per tag (docs/re/movement.md "Critical hits").
    let now_dead: Vec<bool> = hp.sections.iter().map(|h| *h <= 0.0).collect();
    if dead.len() == now_dead.len() {
        for (k, _) in now_dead.iter().zip(dead.iter()).enumerate().filter(|(_, (n, o))| **n && !**o) {
            reports.extend(lib.classes[ship.class].sections[k].criticals.iter().map(String::as_str).filter_map(critical_event));
        }
    }
    *dead = now_dead;
    if world.rams.read().any(|r| r.a == me || r.b == me) {
        reports.push("collision_alarm");
    }
    let fires = world.fires.single().map_or(0, |f| f.list.len());
    let weapons_left = world.guns.single().map_or(1, |_| {
        let class = &lib.classes[ship.class];
        class.mounts.iter().filter(|m| m.parent.is_none_or(|p| hp.sections[p] > 0.0)).count()
    });
    // Not in a fixed-step run: a line starts when the one before has finished playing, which follows the audio device's clock.
    let crew_speech = !crate::fixed_step() && world.mission.as_deref().is_none_or(|m| m.script.crew_speech);
    let class = &lib.classes[ship.class];
    let sails = class.sections.iter().zip(&hp.sections).filter(|(c, _)| c.material.contains("Sail")).map(|(c, h)| h / c.hp.max(1.0)).collect();
    let mut enemies = vec![];
    let mut allies_lost = 0;
    let mut races = vec![];
    for (e, _, s, h) in &ships {
        match s.side {
            _ if !world.table.friendly(crate::alliance::Party::ship(s, &lib)) => {
                enemies.push((e.to_bits(), world.sensors.player_sees(e, world.mission.as_deref()), h.destroyed));
                races.push((e.to_bits(), sighting_kind(&lib.classes[s.class])));
            }
            _ => allies_lost += h.destroyed as usize,
        }
    }
    let now = time.elapsed_secs();
    let snap = Snapshot {
        hull: hp.core / class.core_hp.max(1.0),
        sails,
        enemies,
        allies_lost,
        docked,
        boarding,
        outcome: outcome.and_then(|o| match *o {
            Outcome::Playing => None,
            o => Some(o == Outcome::Victory),
        }),
        races,
        hazards,
        reports,
        fires,
        weapons_left,
    };
    for ev in tracker.observe(snap).into_iter().filter(|_| crew_speech) {
        if last.get(ev).is_none_or(|t| now - t >= COOLDOWN) && queue.len() < 3 && rng.f() < play_chance(ev) {
            last.insert(ev, now);
            queue.push_back(ev);
        }
    }
    if busy.is_empty()
        && let Some(ev) = queue.pop_front()
    {
        *n += 1;
        if let Some((f, face)) = voice_line(ev, *n, &lib.classes[ship.class].race, posts, voice_exists) {
            debug!("crew {ev}");
            commands.spawn((
                crate::panels::CrewSpeech(face),
                AudioPlayer::new(assets.load(format!("voice/{f}.ogg"))),
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(crate::menu::volume(crate::menu::Setting::Dialogue))),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    fn shipped() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/voice/events.json")
    }

    /// The typed table equals the untyped reader on the file the repository ships (no game assets needed).
    #[test]
    fn the_typed_voice_table_equals_the_untyped_reader_on_the_shipped_file() {
        let typed: VoiceEvents = crate::data::load(&shipped()).unwrap_or_else(|e| panic!("{e}"));
        let raw = crate::data::try_json(&shipped()).unwrap();
        let raw = raw["HumanMale"].as_object().unwrap();
        assert!(raw.len() > 20 && typed.human_male.len() == raw.len());
        for (event, files) in raw {
            let want: Vec<&str> = files.as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
            assert_eq!(typed.human_male[event], want, "{event}");
        }
    }

    #[test]
    fn a_voice_table_with_a_wrong_type_names_the_file_and_the_position() {
        let dir = std::env::temp_dir().join(format!("procyon-voice-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("events.json"), r#"["HumanMale"]"#).unwrap();
        let e = crate::data::load::<VoiceEvents>(&dir.join("events.json")).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("events.json") && e.contains("invalid type"), "{e}");
        std::fs::write(dir.join("events.json"), r#"{"HumanMale": {"ammo_hit": "hmgunner01"}}"#).unwrap();
        let e = crate::data::load::<VoiceEvents>(&dir.join("events.json")).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("events.json") && e.contains("expected a sequence") && e.contains("line 1 column"), "{e}");
        std::fs::write(dir.join("events.json"), r#"{"Other": {}}"#).unwrap();
        assert!(crate::data::load::<VoiceEvents>(&dir.join("events.json")).unwrap().human_male.is_empty(), "other speaker sets and unknown keys are allowed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    use super::*;

    fn snap() -> Snapshot {
        Snapshot { hull: 1.0, sails: vec![1.0, 1.0], enemies: vec![(1, false, false)], ..default() }
    }

    #[test]
    fn only_the_half_chance_events_can_stay_silent() {
        assert_eq!(play_chance("engine_hit"), 0.5);
        assert_eq!(play_chance("thrusters_hit"), 0.5);
        assert_eq!(play_chance("ammo_hit"), 1.0);
    }

    /// The two engine criticals say different lines (#913); unlisted tags stay silent.
    #[test]
    fn engine_transformers_and_thrusters_are_separate_events() {
        assert_eq!(critical_event("Power Transformer Engines"), Some("engine_hit"));
        assert_eq!(critical_event("Engines"), Some("thrusters_hit"));
        assert_eq!(critical_event("Munnitions"), Some("ammo_hit"));
        assert_eq!(critical_event("Hull"), None);
        let table: VoiceEvents = crate::data::load(&shipped()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(table.human_male["engine_hit"], ["hmengineer07", "hmengineer07b"]);
        assert_eq!(table.human_male["thrusters_hit"], ["hmengineer09"]);
    }

    #[test]
    fn events_fire_once_on_change() {
        let mut t = Tracker::default();
        assert!(t.observe(snap()).is_empty(), "first frame only records");
        let mut s = snap();
        s.hull = 0.7;
        s.sails = vec![0.5, 1.0];
        s.enemies = vec![(1, true, false)];
        assert_eq!(t.observe(s.clone()), ["hull_damage", "sails_damaged", "enemy_ship_spotted"]);
        assert!(t.observe(s.clone()).is_empty());
        s.sails = vec![0.0, 1.0];
        s.enemies = vec![(1, false, true)];
        s.allies_lost = 1;
        assert_eq!(t.observe(s.clone()), ["sails_destroyed", "enemy_ship_destroyed", "ship_lost"]);
        s.sails = vec![0.0, 0.0];
        s.outcome = Some(true);
        assert_eq!(t.observe(s), ["all_sails_destroyed", "mission_won"]);
    }

    /// A Procyon hull with a Dark Matter engine is called an ironclad; other Procyon hulls and other races keep their race (#290).
    #[test]
    fn the_lookout_calls_dark_matter_procyon_hulls_ironclads() {
        let class = |race: &str, dark_matter| crate::data::Class { race: race.into(), dark_matter, ..crate::fixed_tests::synthetic_class() };
        assert_eq!(sighting_kind(&class("Procyon", true)), "ironclad");
        assert_eq!(sighting_kind(&class("Procyon", false)), "procyon");
        assert_eq!(sighting_kind(&class("Pirate", false)), "pirate");
        assert_eq!(sighting_kind(&class("Monster", false)), "");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn every_wired_event_has_a_voice_file() {
        for ev in [
            "hull_damage",
            "sails_damaged",
            "sails_destroyed",
            "all_sails_destroyed",
            "enemy_ship_spotted",
            "enemy_ship_destroyed",
            "ship_lost",
            "dock",
            "undock",
            "landing_party",
            "mission_won",
            "mission_failed",
            "solar_storm",
            "nebula",
            "black_hole",
            "asteroids",
            "dragons",
            "whale_spotted",
            "ethereum_current",
            "meteor_shower",
            "torpedoes_away",
            "fire_mortar",
            "collision_alarm",
            "out_of_bounds",
            "put_out_fire",
            "all_weapons_destroyed",
            "engine_hit",
            "thrusters_hit",
            "weapons_destroyed",
            "rudder_destroyed",
            "ammo_hit",
            "fire_weapon",
            "enemy_ship_spotted_pirate",
            "enemy_ship_spotted_procyon",
            "ironclad_spotted",
        ] {
            let (f, _) = voice_line(ev, 0, "Navy", None, |_| false).unwrap_or_else(|| panic!("{ev}"));
            assert!(crate::assets_dir().join(format!("voice/{f}.ogg")).is_file(), "{f}");
        }
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn the_speaking_post_picks_the_voice_then_the_faction() {
        let all = |_: &str| true;
        let mut posts = crate::crew_arms::CrewPosts(Default::default());
        posts.0[7].push("Crew_Aqua_Pirate_BigD".into());
        let (spot, face) = voice_line("enemy_ship_spotted", 0, "Pirate", Some(&posts), all).unwrap();
        assert!(spot.starts_with("aqspotter"), "{spot}: the named lookout speaks spotter lines");
        assert_eq!(face, "TalkingHead_Character_Aquanogs_0", "and shows his portrait");
        let (hull, face) = voice_line("hull_damage", 0, "Procyon", Some(&posts), all).unwrap();
        assert!(hull.starts_with("pr"), "{hull}: other posts fall back to the faction crew");
        assert_eq!(face, "CrewFace_Procyon_0", "the Crew screen's default face");
        let only_hm = |f: &str| f.starts_with("hm");
        let (file, face) = voice_line("enemy_ship_spotted", 0, "Navy", Some(&posts), only_hm).unwrap();
        assert!(file.starts_with("hm") && face == "CrewFace_Navy_0", "unimported sets fall back to the faction crew");
    }
}

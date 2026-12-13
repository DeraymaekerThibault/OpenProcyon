//! `Script`: the interpreter state and its world bookkeeping (docks, tows, flags, tasks, teams, speech).

use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

use super::*;

/// Which event condition a count belongs to, with the names that tell its instances apart.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::rules) enum EventKey {
    Captured {
        team: String,
        group: String,
    },
    Destroyed {
        team: String,
        group: String,
    },
    /// Each unit of `group` entering `volume`, counted once.
    Once {
        group: String,
        volume: String,
    },
    Killed {
        player: Owner,
        kind: KillKind,
    },
}

/// The units seen inside a volume so far, for the two "entered trigger volume" conditions (they keep separate sets).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::rules) enum Entered {
    AllOnce { group: String, volume: String },
    OncePerUnit { group: String, volume: String },
}

/// Seconds to the hundredth, so the report shows 12.3 and not the float sum's 12.300001.
fn centis(secs: f32) -> f32 {
    (secs * 100.0).round() / 100.0
}

/// How often one rule's actions ran, and the script times of the first and last run (meaningful once `count` is above 0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::rules) struct Runs {
    pub count: u32,
    pub first: f32,
    pub last: f32,
}

pub struct Script {
    pub(in crate::rules) rules: Vec<Rule>,
    /// Engine-added rule features (`eval/ext.rs`).
    pub(in crate::rules) ext: Ext,
    pub(in crate::rules) fired: Vec<bool>,
    /// Per rule, how often its actions ran and when (repeating ones included): the one source of the autoplay log's never-fired list
    /// and of the `--rule-report` file.
    pub(in crate::rules) runs: Vec<Runs>,
    pub(in crate::rules) init_done: bool,
    /// Debug launch options (`--fire-rule`, `--start-at`, see `fire_start_rules`); consumed by the first step.
    pub start_rules: Vec<String>,
    pub start_at: Option<(f32, f32)>,
    /// The mission's opening NIS rules are played by briefing.rs instead (mission 1 only), so the interpreter skips them. Other
    /// missions (7, 8) have rules named "Opening NIS ..." of their own, which must run: mission 8's end its opening cutscene.
    pub briefing_opening: bool,
    pub time: f32,
    pub(in crate::rules) flags: HashMap<String, bool>,
    pub(in crate::rules) timers: HashMap<String, f32>,
    pub(in crate::rules) stopped: HashSet<String>,
    pub(in crate::rules) shots: HashMap<Entity, u32>,
    pub(in crate::rules) point_sets: Value,
    pub played: HashSet<String>,
    pub(in crate::rules) queue: VecDeque<String>,
    pub(in crate::rules) speaking: Option<(String, f32)>,
    pub subtitle: String,
    /// Text lines that started playing since the HUD last took them, with the speech event's text colour: the Chat History feed.
    pub started: Vec<(String, Option<[f32; 4]>)>,
    pub(in crate::rules) tasks: Vec<Task>,
    pub point: Option<usize>,
    /// Star map switches set by rules: the current objective point's visibility (PROVISIONAL default shown) and per-name map text visibility.
    pub point_on_map: bool,
    pub map_text: HashMap<String, bool>,
    /// `Setup Team Objective`: team name id -> (current objective point name, active task names), kept only for the teams of the
    /// battle's humans (each machine shows its own human's team). A setup activates its task (older ones stay active), sets the point
    /// when the name exists in the map and clears it for "NO OBJECTIVE POINT"; any other unknown name leaves the point as it was.
    pub(in crate::rules) team_objectives: HashMap<String, (String, Vec<String>)>,
    pub(in crate::rules) hold_fire: HashSet<Owner>,
    /// The battle's alliance table while the script steps (the ECS lends it the `alliances::Alliances` resource: `lend`); a script
    /// built outside a battle (tests, `--check-mission`) keeps the one its data starts with.
    pub alliances: crate::alliance::Alliances,
    pub(in crate::rules) player: String,
    /// The battle's tow links while the script steps (the ECS lends it the `docking::Tows` resource: `lend_tows`).
    pub(in crate::rules) tows: crate::docking::Tows,
    pub(in crate::rules) tow_specs: Vec<(String, String)>,
    pub(in crate::rules) cam: Cam,
    pub nis: bool,
    /// What the end rule that fired said, while its step runs (the first rule to speak in a step decides; `edit_end`).
    pub end: Option<ScriptEnd>,
    /// The rule that set `end`.
    pub(in crate::rules) end_by: usize,
    /// The battle the rules ended, with its winners: set at the end of the step an end rule fired in, and never changed after.
    pub ended: Option<Ended>,
    /// The players people play (the battle lends them each step, `set_humans`; a script outside a battle has its human player):
    /// 'No Human Controlled Ships Remain' and 'Goto Next Level' read them.
    pub(in crate::rules) humans: Vec<Owner>,
    /// A mission's script (`BattleScript::load` of a `mission.json`): 'End Game' with no winner action is a defeat for everyone; elsewhere the
    /// survivors win.
    pub mission: bool,
    /// 'Open/Close HUD Texture Overlay': the full-screen texture (assets/hud/overlay) the views draw, e.g. the end credits.
    pub overlay: Option<String>,
    pub score: u32,
    pub(in crate::rules) music: Vec<MusicCmd>,
    pub(in crate::rules) media: Value,
    pub(in crate::rules) paths: Value,
    pub(in crate::rules) points: Value,
    /// The mission's placed scenery (`objects`: islands, bases, rocks), for the console's `list objects`.
    pub(in crate::rules) objects: Value,
    pub(in crate::rules) volumes: HashMap<String, Region>,
    /// The objects on any nebula's inside list (`nebula::InNebula`), for 'Unit is Within any Nebula'.
    pub(in crate::rules) in_nebula: HashSet<Entity>,
    pub(in crate::rules) hits: HashMap<Entity, u32>,
    pub(in crate::rules) hits_by: HashMap<(String, Entity), u32>,
    /// Per ship, the script time of the last gunfire hit (a bullet or shell impact), starting at the time the ship was first seen
    /// ('Group Under Attack').
    pub(in crate::rules) gun_hit: HashMap<Entity, f32>,
    /// Per player name and object kind, the kills the battle statistics counted (`stats::GameStats`): 'Player World Object Kill Count'.
    pub(in crate::rules) kill_counts: HashMap<(String, crate::stats::Kind), u32>,
    pub(in crate::rules) fired_at: HashMap<Entity, (f32, Entity)>,
    /// The latch of each edge condition (Enter / Exit Volume, Team Member Enters Volume, Group Destroyed), per condition instance
    /// (`latch_key`); absent until the condition's first evaluation.
    pub(in crate::rules) latches: HashMap<usize, bool>,
    /// 'All Units from Group have entered trigger volume Once': members seen inside, per group|volume.
    pub(in crate::rules) entered: HashMap<Entered, HashSet<Entity>>,
    /// Every asteroid seen, with the group names it answered to (a destroyed rock leaves the unit list but still counts as attacked).
    pub(in crate::rules) belt: HashMap<Entity, Vec<String>>,
    /// TWT named groups by world object id (a unit also answers to its current owner, `matches`).
    pub(in crate::rules) groups: HashMap<i64, Vec<GroupName>>,
    pub(in crate::rules) group_names: HashSet<String>,
    /// Each named TWT group's world object ids in the order the map lists them: the group order of 'Group/Unit has X damage'.
    pub(in crate::rules) group_order: HashMap<String, Vec<i64>>,
    /// Ships hit by gunfire since the last step; the step stamps them with its time (`gun_hit`).
    pub(in crate::rules) gun_pending: Vec<Entity>,
    /// Lifeboats saved as the original tallies them: (collecting player, lifeboat owner, count). The only source of the rules'
    /// capture counts: no boarding, of a ship or a base, touches it (#941).
    pub(in crate::rules) lifeboats_saved: Vec<(Owner, Owner, u32)>,
    /// Owner of every lifeboat in the world, refreshed by lifeboats.rs each frame (`Player has no lifeboats`).
    pub(in crate::rules) lifeboat_owners: Vec<String>,
    /// Units captured by boarding (boarding.rs) and the capturing player, for 'Team has captured a ship'.
    pub(in crate::rules) captured: Vec<(Owner, Entity)>,
    /// The named groups each ship captured on a campaign map left (`leave_groups`): its capture still counts for them.
    pub(in crate::rules) captured_from: HashMap<Entity, Vec<GroupName>>,
    /// Ships destroyed and the player who destroyed them, for 'Team has destroyed a ship'.
    pub(in crate::rules) destroyed: Vec<(Owner, Entity)>,
    /// Ships that were destroyed, as they last stood: a sunk ship is removed from the world a tick after its break-up, but 'Group
    /// Destroyed' and the kill counts still answer for it (`keep_sunk`).
    pub(in crate::rules) sunk: Vec<Unit>,
    /// The map's teams: team name id -> its players (`set_teams`), on every map. A team condition naming a team not in this list holds
    /// for nobody.
    pub(in crate::rules) teams: HashMap<String, Vec<Owner>>,
    /// Each player's score: 'Grant Team X Points' adds the points shared over the team's players ('Team has X points' sums them,
    /// 'Team With Most Points Wins' compares them).
    pub(in crate::rules) scores: HashMap<Owner, f64>,
    /// Event conditions (kills, captures, per-unit volume entries): events seen and events already reported, per condition key.
    /// PROVISIONAL: a rule that fires reports one pending event, so a repeating rule fires once per event.
    pub(in crate::rules) events: HashMap<EventKey, (u32, u32)>,
    /// Event keys the rule being evaluated would report if all its conditions hold.
    pub(in crate::rules) consume: Vec<EventKey>,
    /// The TWT's players (the capture conditions credit a captor's allies too).
    pub(in crate::rules) players: Vec<String>,
    pub(in crate::rules) kills: HashMap<(String, bool), u32>,
    pub hint: String,
    pub(in crate::rules) warned: HashSet<String>,
    /// 'Set Radar Active State': radar contacts shown.
    pub radar: bool,
    /// 'Crew Speech - Toggle On Off': crew callouts (crew.rs) allowed.
    pub crew_speech: bool,
    /// 'Crew Speech - Helm Off Course': a pending helmsman off-course line (crew.rs takes it).
    pub helm_off_course: bool,
    /// 'NIS Zoom': (vertical field of view in radians, rate per second) for the NIS camera; cleared at NIS End.
    pub zoom: Option<(f32, f32)>,
    /// 'NIS Toggle NIS mode Gun Accuracy': scripted broadsides always hit.
    pub nis_accuracy: bool,
    /// 'NIS Toggle All Objects Visibility': false hides every unit but the camera's subject.
    pub all_visible: bool,
    /// 'Set Nebula to Lock Objects': ships inside a moving storm are carried with it.
    pub nebula_trap: bool,
    /// 'Set Nebula Fadeout Distance': clouds fade out beyond this camera distance.
    pub nebula_fade: Option<f32>,
    /// 'Set Is In Calyan Abyss': the abyss ambience plays.
    pub abyss: bool,
    /// 'TUTORIAL - Pause when starmap opens?' and the star map's open state (written by starmap.rs).
    pub starmap_pause: bool,
    pub starmap_open: bool,
    /// Lob-weapon (mortar) shell bursts this frame, world positions ('Mission 9 - If Mortar explodes within Area').
    pub mortar_bursts: Vec<Vec3>,
    pub(in crate::rules) mortar_seen: HashSet<String>,
    /// 'Open Crew and Arms Screens': the front end shows the crew and arms screen once (menu.rs clears it).
    pub crew_screen: bool,
    /// Rule trace and start-of-mission audit (diag.rs).
    pub(in crate::rules) diag: Diag,
}

impl Script {
    fn named_group(&self, name: &str) -> bool {
        self.group_names.contains(name)
    }
    /// Remembers the destroyed ships of `w` and puts back, as destroyed units, those no longer in the world (removed after their break-up).
    pub fn keep_sunk(&mut self, w: &mut Vec<Unit>) {
        for u in w.iter().filter(|u| !u.alive) {
            match self.sunk.iter_mut().find(|k| k.e == u.e) {
                Some(k) => *k = u.clone(),
                None => self.sunk.push(u.clone()),
            }
        }
        let gone: Vec<Unit> = self.sunk.iter().filter(|k| !w.iter().any(|u| u.e == k.e)).map(|k| Unit { removed: true, ..k.clone() }).collect();
        w.extend(gone);
    }
    /// Adds TWT groups and resolves owner/group name collisions for rule selectors.
    pub fn tag(&self, w: &mut [Unit]) {
        for u in w {
            u.owner_is_named_group = self.named_group(&u.owner);
            if let Some(g) = self.groups.get(&u.id) {
                u.groups.extend(g.iter().cloned());
            }
            // "Player0 Group" (aliased to the human's name) is the human's fleet: every ship the human owns, even where a TWT group
            // of the same name shadows the owner. Mission 5's TWT group "Player" is the starting Sea Sparrow and Comet; a rule later hands
            // the RLS Superior (TWT group "Jim") to the player as fleet primary. Without this its warning shot never counted.
            if u.owner == *self.player && !u.groups.contains(&GroupName::from(self.player.as_str())) {
                u.groups.push(self.player.as_str().into());
            }
        }
    }
    /// Whether a unit (TWT id, owner, name; `primary` for the human's command ship) answers to a rule spec, as `matches` does.
    pub fn answers(&self, id: i64, owner: &str, name: &str, primary: bool, spec: &str) -> bool {
        // `tag` lets the human's own name select its fleet even where a named group shadows it, as the owner clause here does.
        let owner_counts = !self.named_group(owner) || owner == self.player;
        selects(spec, name, primary, owner, owner_counts, || self.groups.get(&id).is_some_and(|g| g.iter().any(|g| g == spec)))
    }
    /// The map's `media.json` (its lines, end messages, ship names and journal).
    pub fn media(&self) -> &Value {
        &self.media
    }
    /// Talking-head sprite of the line being spoken: the TWT speech event's FaceTexture (media `face`), if exported.
    pub(in crate::rules) fn face(&self) -> Option<&str> {
        self.media["speech"][self.speaking.as_ref()?.0.as_str()]["face"].as_str()
    }
    /// Which talking head says the line being spoken: the TWT speech event's location (media `head`): 0 the floating head at the top
    /// left, 1 the docked portal (a floating head at the bottom right while the cutscene bars are up). Without one: 1 (#913).
    pub(in crate::rules) fn head(&self) -> u8 {
        let head = &self.media["speech"][self.speaking.as_ref().map_or("", |s| s.0.as_str())]["head"];
        if head.as_i64() == Some(0) { 0 } else { 1 }
    }
    /// Subtitle colour (RGBA) of the line being spoken: the TWT speech event's 'Text Color' (media `color`), if exported.
    pub fn speech_colour(&self) -> Option<[f32; 4]> {
        let c = self.media["speech"][self.speaking.as_ref()?.0.as_str()]["color"].as_array()?;
        Some(std::array::from_fn(|i| c.get(i).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32))
    }
    /// Swaps the battle's alliance table in (or back out): the rule update lends it for the step, so 'Set alliance' takes effect in
    /// the same tick for the rules and right after it for everything else.
    pub fn lend(&mut self, table: &mut crate::alliance::Alliances) {
        std::mem::swap(&mut self.alliances, table);
    }
    /// Players `a` and `b` are at war (by name; a name that is no player is never hostile).
    pub fn hostile(&self, a: &str, bb: &str) -> bool {
        self.alliances.hostile_owners(a, bb)
    }
    /// The human player's group name.
    pub fn player(&self) -> &str {
        &self.player
    }
    /// Swaps the battle's tow links in (or back out), as `lend` does the alliance table: Tow Ship, Break Tow and Is Ship In Tow work
    /// on the same list the menu's Tow and the cable physics use.
    pub fn lend_tows(&mut self, tows: &mut crate::docking::Tows) {
        std::mem::swap(&mut self.tows, tows);
    }
    /// Dev shortcut (`--script dock*`): mission 1 as it stands after the nebula battle, heading for the weapons tender (Objective 4).
    /// Every story rule before "Player Reaches Tender", the earlier objectives and the black-flag rules count as fired; their end state
    /// (flags, task, objective point) is applied. The tender volume, Objective 5 and the dock rules then run normally.
    pub fn skip_to_tender(&mut self) {
        let pos = |p: &str| self.rules.iter().position(|r| r.name.starts_with(p)).expect("mission 1 rule");
        let (tender, obj5) = (pos("Player Reaches Tender"), pos("Objective 5 "));
        for (i, r) in self.rules.iter().enumerate() {
            if i < tender || (i < obj5 && r.name.starts_with("Objective ")) || r.name.starts_with("Black Flag") {
                self.fired[i] = true;
            }
        }
        for f in ["Archapeligo Battle Over", "Lower Nebula Mark", "All Ships @ Nebula", "Battle @ Nebula", "Congrats Winners Played"] {
            self.flags.insert(f.into(), true);
        }
        let acts = [
            serde_json::json!({"Type": "Set Objective Task Active State", "Objective Task": "Head West Around Archipelago", "Active State": "FALSE"}),
            serde_json::json!({"Type": "Set Objective Task Active State", "Objective Task": "Head East To Weapons Tender", "Active State": "TRUE"}),
            serde_json::json!({"Type": "Set Current Objective Point", "Objective Point": "Head to Weapons Tender"}),
        ];
        for a in &acts {
            self.act(a, &[], &mut vec![], "dev skip");
        }
    }
    pub fn flag(&self, name: &str) -> bool {
        self.flags.get(name).copied().unwrap_or(false)
    }
    pub fn task_complete(&self, name: &str) -> bool {
        self.tasks.iter().any(|t| t.name == name && t.complete)
    }
    pub fn task_active(&self, name: &str) -> bool {
        self.tasks.iter().any(|t| t.name == name && t.active && !t.complete)
    }
    pub fn holds_fire(&self, owner: &str) -> bool {
        self.hold_fire.contains(owner)
    }
    /// Called by boarding.rs when `unit` is captured by player `by`, for 'Team has captured a ship'. A boarding never feeds the
    /// 'Player Vs Player capture count' (the lifeboat tally, #941).
    pub fn record_capture(&mut self, by: &str, unit: Entity) {
        self.captured.push((by.into(), unit));
    }
    /// A campaign map's capture rule (#939, read from the original): the ship of world object `id` taken by boarding leaves every named
    /// group but the human's starting group ("Player0 Group", the group named after the human player). Called only on a campaign map
    /// (`scenario::Battle`); elsewhere a captured ship keeps its groups. 'Team has captured a ship from Group/Unit' still counts the
    /// capture for the groups it left (`captured_from`). PROVISIONAL: when the original counts a capture against the groups is not read.
    pub fn leave_groups(&mut self, unit: Entity, id: i64) {
        let Some(groups) = self.groups.get_mut(&id).filter(|_| id >= 0) else { return };
        let (kept, left) = std::mem::take(groups).into_iter().partition(|g| *g == self.player.as_str() || *g == PLAYER);
        *groups = kept;
        self.captured_from.entry(unit).or_default().extend(left);
    }
    /// A ship was destroyed by player `by` (skirmish kills, 'Team has destroyed a ship').
    pub fn record_destroyed(&mut self, by: &str, unit: Entity) {
        self.destroyed.push((by.into(), unit));
    }
    /// A team's objective as the star map shows it: the objective point's game position (none for 'NO OBJECTIVE POINT') and
    /// the task's text.
    pub fn team_objective(&self, team: &str) -> Option<(Option<Value>, Option<String>)> {
        let (point, tasks) = self.team_objectives.get(team)?;
        let position = self.points.as_array().and_then(|p| p.iter().find(|x| x["Name"] == point.as_str())).map(|x| x["Position"].clone());
        let texts: Vec<&str> = tasks.iter().filter_map(|n| self.tasks.iter().find(|t| &t.name == n)).map(|t| t.text.as_str()).filter(|t| !t.is_empty()).collect();
        let text = (!texts.is_empty()).then(|| texts.join("\n"));
        Some((position, text))
    }
    /// A team's points: the sum of its players' scores ('Team has X points').
    pub fn team_score(&self, team: &str) -> f64 {
        self.teams.get(team).into_iter().flatten().map(|p| self.scores.get(p).copied().unwrap_or(0.0)).sum()
    }
    /// The current objective point (an index into the mission's points, which 'Set Current Objective Point On Ship' appends to): its
    /// name and its world position.
    pub fn objective(&self) -> Option<(&str, Vec3)> {
        let p = &self.points[self.point?];
        Some((p["Name"].as_str().unwrap_or(""), crate::game_to_bevy(&p["Position"])))
    }
    /// The team (name id) `player` plays for.
    pub fn team_of(&self, player: &str) -> Option<&str> {
        self.teams.iter().find(|(_, p)| p.iter().any(|x| x == player)).map(|(n, _)| n.as_str())
    }
    /// The map's teams: (team name id, its players), as `map_teams` reads them.
    pub fn set_teams(&mut self, teams: Vec<(String, Vec<String>)>) {
        self.teams = teams.into_iter().map(|(team, players)| (team, players.into_iter().map(Owner::from).collect())).collect();
    }
    /// Whether `player` plays for `team`. A team the map does not list (or no team name) has no members, on every map (#939 step 7).
    pub(in crate::rules) fn in_team(&self, team: &str, player: &str) -> bool {
        self.teams.get(team).is_some_and(|p| p.iter().any(|x| x == player))
    }
    /// An event condition: `seen` events so far under `key`; true while some are unreported (more than `quota`), queuing one
    /// to be reported if the rule fires.
    pub(in crate::rules) fn event(&mut self, key: EventKey, seen: u32, quota: f32) -> bool {
        let e = self.events.entry(key.clone()).or_default();
        e.0 = e.0.max(seen);
        let pending = (e.0 - e.1) as f32 > quota;
        if pending {
            self.consume.push(key);
        }
        pending
    }
    /// Whether two players are allied (a player is allied with itself; names that are no player, e.g. 'NO PLAYER', are not).
    pub fn allied(&self, a: &str, b: &str) -> bool {
        self.alliances.players_allied(a, b)
    }
    /// A ship of `collector` picked up a lifeboat of `owner` (lifeboats.rs). Counts it, and the local player collecting a boat of a
    /// player it is not allied with scores victory points, as the original does (the same counter as 'Add Victory Points').
    pub fn lifeboat_saved(&mut self, collector: &str, owner: &str) {
        match self.lifeboats_saved.iter_mut().find(|r| r.0 == collector && r.1 == owner) {
            Some(r) => r.2 += 1,
            None => self.lifeboats_saved.push((collector.into(), owner.into(), 1)),
        }
        if collector == self.player && !self.allied(collector, owner) {
            self.score += crate::lifeboats::PICKUP_POINTS;
        }
    }
    pub fn lifeboat_owners(&self) -> &[String] {
        &self.lifeboat_owners
    }
    pub fn set_lifeboat_owners(&mut self, owners: Vec<String>) {
        self.lifeboat_owners = owners;
    }
    /// Lifeboats `collector` saved of `owner`'s (the stats screen's future source).
    pub fn lifeboats_saved_by(&self, collector: &str, owner: &str) -> u32 {
        self.lifeboats_saved.iter().find(|r| r.0 == collector && r.1 == owner).map_or(0, |r| r.2)
    }
    pub fn tows(&self) -> &[(Entity, Entity)] {
        &self.tows.0
    }
    pub(in crate::rules) fn warn(&mut self, what: &str) {
        if self.warned.insert(what.into()) {
            warn!("mission rules: unsupported {what} (ignored)");
        }
    }
    pub(in crate::rules) fn volume(&self, name: &str) -> &Region {
        self.volumes.get(name).unwrap_or(&NO_VOLUME)
    }
    pub(in crate::rules) fn timer(&self, name: &str) -> Option<f32> {
        self.timers.get(name).copied()
    }
    /// docs/re/campaign.md: a timer condition is false unless the timer is started and not stopped; Greater and Less Than are
    /// strict, Equal To holds once the elapsed time has reached the number.
    pub(in crate::rules) fn timer_holds(&self, c: &Value) -> bool {
        let name = s(c, "Timer Name");
        let (Some(v), false) = (self.timer(name), self.stopped.contains(name)) else { return false };
        let n = f(c, "Time in seconds");
        match schema::Equivalence::parse(s(c, "Equivalence")) {
            Some(schema::Equivalence::EqualTo) => v >= n,
            Some(e) => e.holds(v, n, 0.0),
            None => false,
        }
    }

    /// A damaging hit on `victim` by a ship of `shooter_owner`; `gun`: a bullet or shell impact (not a blast), which restarts the
    /// victim's 'Group Under Attack' clock.
    pub fn record_hit(&mut self, shooter_owner: Option<&str>, victim: Entity, gun: bool) {
        *self.hits.entry(victim).or_default() += 1;
        if gun {
            self.gun_pending.push(victim);
        }
        if let Some(o) = shooter_owner {
            *self.hits_by.entry((o.into(), victim)).or_default() += 1;
        }
    }
    pub fn record_fire(&mut self, shooter: Entity, target: Option<Entity>) {
        *self.shots.entry(shooter).or_default() += 1;
        if let Some(t) = target {
            self.fired_at.insert(shooter, (self.time, t));
        }
    }
    #[cfg(test)]
    pub fn queue_speech(&mut self, name: &str) {
        self.queue.push_back(name.into());
    }
    /// Names of the rules that have not fired yet, in script order. The opening NIS rules are left out: briefing.rs plays them.
    pub fn never_fired(&self) -> Vec<&str> {
        self.rules.iter().zip(&self.runs).filter(|(r, runs)| runs.count == 0 && !(self.briefing_opening && opening_rule(&r.name))).map(|(r, _)| r.name.trim()).collect()
    }
    /// Rule `i`'s actions ran (or were started by `--fire-rule` / the console) now: counts it and notes the time.
    pub(in crate::rules) fn mark_ran(&mut self, i: usize) {
        let runs = &mut self.runs[i];
        if runs.count == 0 {
            runs.first = self.time;
        }
        runs.last = self.time;
        runs.count += 1;
    }
    /// What each rule did so far, in script order, for `--rule-report`: the same state `never_fired` reads. A rule counts as fired when
    /// its actions ran at least once; `active` is its "Is Active" state now (`OP Set Rule Active`). Mission 1's opening NIS rules are played by
    /// briefing.rs, not the interpreter (`briefing_opening`), so they report as not fired.
    pub fn rule_report(&self, mission: &str, outcome: crate::authoring::RuleReportOutcome) -> crate::authoring::RuleReport {
        let rules = self
            .rules
            .iter()
            .zip(&self.runs)
            .enumerate()
            .map(|(i, (r, runs))| crate::authoring::RuleReportEntry {
                name: r.name.trim().into(),
                fired: runs.count > 0,
                runs: runs.count,
                first_run: (runs.count > 0).then(|| centis(runs.first)),
                last_run: (runs.count > 0).then(|| centis(runs.last)),
                active: self.ext.is_active(i),
            })
            .collect();
        crate::authoring::RuleReport { version: crate::authoring::RULE_REPORT_VERSION, mission: mission.into(), outcome, play_time: centis(self.time), rules }
    }
    /// What a rule that has not fired yet waits for the player's ship to dock with ("Group/Unit Docked" with the player among the dockers),
    /// minus the pairs already docked: the dev autopilot's dock targets (missions 5, 7, 8 dock with bases their tasks only name loosely).
    pub fn dock_targets(&self, w: &[Unit]) -> Vec<Entity> {
        let Some(p) = w.iter().find(|u| u.primary && u.alive) else { return vec![] };
        let mut out = vec![];
        for (r, _) in self.rules.iter().zip(&self.fired).filter(|(_, fired)| !**fired) {
            // A dock behind an unmet flag/timer/speech gate is not wanted yet (mission 5's Elzrand waits for the warning shot; docking
            // there early just docks and undocks forever).
            if r.conds.iter().any(|c| self.gate(c) == Some(false)) {
                continue;
            }
            for c in r.conds.iter().filter(|c| matches!(RuleType::of(Role::Condition, c), Some(T::GroupUnitDocked | T::GroupUnitIsDocked))) {
                if !members(w, s(c, "Dockers Group/Unit Name")).iter().any(|u| u.e == p.e) {
                    continue;
                }
                for t in members(w, s(c, "Targets Group/Unit Name")) {
                    if t.e != p.e && p.docked_at != Some(t.e) && !out.contains(&t.e) {
                        out.push(t.e);
                    }
                }
            }
        }
        out
    }
    /// What the unfired rules wait for the player to do, for the dev autopilot (`--script mission`) when the objective point does not
    /// say (mission 4's "Search the Area Marked Red", mission 5's warning shot). A rule counts once its flag, timer and speech gates
    /// hold (other conditions are not checked); rules that only warn or fail the player are left out. PROVISIONAL heuristic.
    pub fn wants(&self, w: &[Unit]) -> Vec<Want> {
        let Some(p) = w.iter().find(|u| u.primary && u.alive) else { return vec![] };
        let mut out = vec![];
        for (r, _) in self.rules.iter().zip(&self.fired).filter(|(_, fired)| !**fired) {
            if (self.briefing_opening && opening_rule(&r.name)) || !self.worth_wanting(r) {
                continue;
            }
            if r.conds.iter().any(|c| self.gate(c) == Some(false)) {
                continue;
            }
            let player_in = |spec: &str| members(w, spec).iter().any(|u| u.e == p.e);
            for c in &r.conds {
                match RuleType::of(Role::Condition, c) {
                    Some(T::EnterVolume | T::IsGroupInVolume) if player_in(s(c, "Group Name")) => {
                        // The nearest point inside, not the centroid: mission 11's "Pursue Silver 1" is a bent band whose centroid lies
                        // outside it, and the bot circled there.
                        let vol = self.volume(s(c, "Volume Name"));
                        if let Some(m) = vol.near_inside(Vec2::new(p.pos.x, -p.pos.z)).filter(|_| !in_volume(vol, p.pos)) {
                            out.push(Want::Reach(Vec3::new(m.x, 0.0, -m.y)));
                        }
                    }
                    // Mission 4's stuck sloop and mission 6's PirateBigBrother are spotted by closing in.
                    Some(T::GroupToGroupDistance) if schema::Equivalence::parse(s(c, "Equivalence")) == Some(schema::Equivalence::LessThan) && player_in(s(c, "GroupA Name")) => {
                        if let Some(u) = members(w, s(c, "GroupB Name")).into_iter().filter(|u| u.alive && u.visible && u.e != p.e).nearest_to(p.pos, |u| u.pos)
                            && u.pos.distance(p.pos) >= f(c, "Distance")
                        {
                            out.push(Want::Reach(u.pos));
                        }
                    }
                    // Mission 5's warning shot: firing on the blockading fishing boats.
                    Some(T::IsGroupAAttackingGroupB) if player_in(s(c, "GroupA Name")) => {
                        out.extend(members(w, s(c, "GroupB Name")).iter().filter(|u| u.alive && u.visible && u.owner != p.owner).map(|u| Want::Hit(u.e)));
                    }
                    Some(T::IsShipInTow) if b(c, "Boolean") && player_in(s(c, "Towing Group")) => {
                        let towed = |e: Entity| self.tows.0.iter().any(|t| t.0 == p.e && t.1 == e);
                        out.extend(members(w, s(c, "Target to Tow")).iter().filter(|u| u.alive && u.e != p.e && !towed(u.e)).map(|u| Want::Tow(u.e)));
                    }
                    Some(T::ExitVolume) => {
                        let vol = self.volume(s(c, "Volume Name"));
                        // Only a ship the player tows: the player's own ship starts inside big area volumes (mission 2), and
                        // running from their centre took the bot off its objective.
                        let mine = |u: &Unit| self.tows.0.iter().any(|t| t.0 == p.e && t.1 == u.e);
                        if members(w, s(c, "Group Name")).iter().any(|u| mine(u) && u.alive && in_volume(vol, u.pos))
                            && let Some(m) = vol.centroid()
                        {
                            out.push(Want::Leave(Vec3::new(m.x, 0.0, -m.y)));
                        }
                    }
                    // The part of the volume nearest the player: mission 9's StarHammer cannot move, and the Dark Matter's centre lies
                    // beyond the Star Mortar's 350 reach.
                    Some(T::Mission9IfMortarExplodesWithinArea) => {
                        // The nearest point first, then a grid across the volume: the wreck's one Nova Mortar covers only 15
                        // degrees dead ahead, so the bot takes the first point a mount can reach.
                        let vol = self.volume(s(c, "Volume Name"));
                        let at = |m: Vec2| Want::Lob(Vec3::new(m.x, 0.0, -m.y));
                        out.extend(vol.near_inside(Vec2::new(p.pos.x, -p.pos.z)).map(at));
                        out.extend(vol.grid(8).into_iter().map(at));
                    }
                    Some(T::PlayerHasHitGroupUnitAtLeastXTimes | T::GroupUnitHitAtLeastXTimesByPlayerWithEqivalence) if base(s(c, "Player Name")) == p.owner.as_str() => {
                        out.extend(members(w, s(c, "Group/Unit Name")).iter().filter(|u| u.alive && u.visible && u.owner != p.owner).map(|u| Want::Hit(u.e)));
                    }
                    Some(ty @ (T::GroupDestroyed | T::GroupUnitVitalSectionHasXDamage | T::GroupUnitHasXDamage)) => {
                        let spec = if ty == T::GroupDestroyed { s(c, "Group Name") } else { s(c, "Group/Unit Name") };
                        out.extend(members(w, spec).iter().filter(|u| u.alive && u.visible && self.hostile(&u.owner, &p.owner)).map(|u| Want::Hit(u.e)));
                    }
                    _ => {}
                }
            }
        }
        out
    }
    /// A condition the rules decide without the world: Some(holds) for flag, timer and speech gates, None for the rest.
    fn gate(&self, c: &Value) -> Option<bool> {
        Some(match RuleType::of(Role::Condition, c)? {
            T::WorldInitialize => false,
            T::FlagCondition => self.flags.get(s(c, "Flag Name")).copied().unwrap_or(false) == b(c, "Boolean Value"),
            T::TimerCondition => self.timer(s(c, "Timer Name")).is_some_and(|v| cmp(s(c, "Equivalence"), v, f(c, "Time in seconds"))),
            T::SpeechEventPlayedOnce => self.played.contains(s(c, "Speech Event Name")),
            T::SpeechEventNotPlayedYet => !self.played.contains(s(c, "Speech Event Name")),
            _ => return None,
        })
    }
    /// A rule that moves the story on: it changes state (flags, objectives, paths, timers, the level) and neither ends the game nor
    /// only warns ("Player Goes Wrong Way", "Out Of Bounds", "FAIL Mission").
    fn worth_wanting(&self, r: &Rule) -> bool {
        let name = r.name.to_ascii_lowercase();
        let bad = ["fail", "wrong", "bounds", "dead", "punish", "too long", "ignores", "death", "lose", "lost"];
        if bad.iter().any(|x| name.contains(x)) || r.acts.iter().any(|a| RuleType::of(Role::Action, a) == Some(T::EndGame)) {
            return false;
        }
        r.acts.iter().any(|a| {
            let t = s(a, "Type");
            !(t.starts_with("Play ") || t.starts_with("NIS") || t.starts_with("Focus Camera") || t.contains("Music") || t.contains("Victory Points"))
        })
    }
    pub fn tasks_text(&self) -> String {
        self.tasks
            .iter()
            .filter(|t| t.active)
            .map(|t| {
                format!(
                    "{}{}",
                    if t.complete {
                        "[done] "
                    } else if t.failed {
                        "[failed] "
                    } else {
                        ""
                    },
                    t.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Speech queue: one line at a time. Lines without audio show their text for a length-based time.
    /// Returns the sound file to start, if a new line began.
    /// Cut the line being spoken short (it counts as played). False if nothing was playing.
    pub(in crate::rules) fn skip_speech(&mut self) -> bool {
        self.speaking.as_mut().map(|x| x.1 = 0.0).is_some()
    }

    pub(in crate::rules) fn speech_tick(&mut self, dt: f32) -> Option<String> {
        if let Some((name, left)) = &mut self.speaking {
            *left -= dt;
            if *left <= 0.0 {
                self.played.insert(name.clone());
                self.speaking = None;
                self.subtitle.clear();
            }
        }
        if self.speaking.is_none() {
            let name = self.queue.pop_front()?;
            let m = &self.media["speech"][name.as_str()];
            let text = m["text"].as_str().unwrap_or("");
            let dur = m["duration"].as_f64().map_or((text.len() as f32 / 14.0).max(2.0), |d| d as f32 + 0.3); // PROVISIONAL: reading-time formula and the 0.3 s tail are guesses
            self.subtitle = text.into();
            self.speaking = Some((name.clone(), dur));
            if !text.is_empty() {
                let colour = self.speech_colour();
                self.started.push((chat_line(text, m["speaker_name"].as_str()), colour));
            }
            // The sound file of the TWT speech event (media `file`); mission 1 names its events after their files.
            return m["duration"].as_f64().map(|_| m["file"].as_str().map_or(name, String::from));
        }
        None
    }

    /// 'Is Group In Volume' (docs/re/campaign.md "Volume conditions"): level-true while a member of the group is inside, or with
    /// 'Entire Group' TRUE while every member is (an empty group then counts as all inside).
    pub(super) fn group_in_volume(&self, c: &Value, w: &[Unit]) -> bool {
        let vol = self.volume(s(c, "Volume Name"));
        let m = present(w, s(c, "Group Name"));
        let inside = m.iter().filter(|u| in_volume(vol, u.pos)).count();
        if b(c, "Entire Group") { inside == m.len() } else { inside > 0 }
    }

    /// 'Enter Volume' / 'Exit Volume' (`entering` false): whether a ship of the group is in the volume, as an edge of `latch`.
    pub(super) fn group_volume_edge(&mut self, c: &Value, w: &[Unit], entering: bool) -> bool {
        let name = s(c, "Volume Name");
        if entering && !self.volumes.contains_key(name) && self.warned.insert(format!("no volume {name}")) {
            error!("mission rules: 'Enter Volume' names no volume '{name}'; it reads as outside");
        }
        let vol = self.volume(name);
        let inside = present_ships(w, s(c, "Group Name")).iter().any(|u| in_volume(vol, u.pos));
        self.edge(c, inside, entering)
    }

    /// An edge condition's answer from this pass's `inside` (docs/re/campaign.md "Volume conditions"): its first evaluation only
    /// latches `inside` and is false; after it, entering holds on the pass outside turns inside, leaving on the pass inside turns
    /// outside. The latch follows `inside` every pass.
    pub(super) fn edge(&mut self, c: &Value, inside: bool, entering: bool) -> bool {
        match self.latches.insert(latch_key(c), inside) {
            None => false,
            Some(was) => was != inside && inside == entering,
        }
    }

    /// The present ships of `spec` in group order: a named group's in the order the map lists their ids, any other ships after them by
    /// world object id, then by entity (spawned ships), so the order never depends on the ECS's query order. PROVISIONAL: the original's
    /// order of an owner's ships (a player's fleet) is not read.
    pub(super) fn ships_in_order<'a>(&self, w: &'a [Unit], spec: &str) -> Vec<&'a Unit> {
        let listed = self.group_order.get(spec);
        let mut m = present_ships(w, spec);
        m.sort_by_key(|u| (listed.and_then(|l| l.iter().position(|id| *id == u.id && u.id >= 0)).unwrap_or(usize::MAX), u.id < 0, u.id, u.e.index()));
        m
    }

    /// 'Group Destroyed' (docs/re/campaign.md): the first evaluation latches whether the group has a member at all; while latched it
    /// holds on the pass the group is empty and unlatches, so it holds once ever, and never for a group empty at its first evaluation.
    pub(super) fn group_destroyed(&mut self, c: &Value, w: &[Unit]) -> bool {
        let has = !present(w, s(c, "Group Name")).is_empty();
        let key = latch_key(c);
        match self.latches.get(&key) {
            None => {
                self.latches.insert(key, has);
                false
            }
            Some(true) if !has => {
                self.latches.insert(key, false);
                true
            }
            Some(_) => false,
        }
    }
}

/// One latch per condition instance: the address of the condition's JSON object. A mission's rules (and an engine-added task's
/// conditions) are loaded once and their lists are never reallocated, so each condition keeps its address for the battle; two rules
/// with the same condition keep separate latches, as in the original.
fn latch_key(c: &Value) -> usize {
    std::ptr::from_ref(c) as usize
}

/// A speech line as the Chat History shows it: `[ speaker ] text` when the event names a speaker, else the text alone (the subtitle
/// stays the text).
fn chat_line(text: &str, speaker: Option<&str>) -> String {
    match speaker.filter(|s| !s.is_empty()) {
        Some(s) => format!("[ {s} ] {text}"),
        None => text.into(),
    }
}

#[cfg(test)]
mod event_key_tests {
    use super::{Entered, EventKey};
    #[test]
    fn event_keys_tell_conditions_and_names_apart() {
        let (g, v) = ("Group".to_string(), "Vol".to_string());
        let once = EventKey::Once { group: g.clone(), volume: v.clone() };
        assert_eq!(once, EventKey::Once { group: g.clone(), volume: v.clone() });
        assert_ne!(once, EventKey::Captured { team: g.clone(), group: v.clone() });
        assert_ne!(EventKey::Captured { team: "T".into(), group: g.clone() }, EventKey::Destroyed { team: "T".into(), group: g.clone() });
        assert_ne!(Entered::AllOnce { group: g.clone(), volume: v.clone() }, Entered::OncePerUnit { group: g, volume: v });
    }
}

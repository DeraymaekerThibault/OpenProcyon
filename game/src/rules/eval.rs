use bevy::prelude::*;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

use super::BattleScript;
use crate::Nearest;
use crate::game_to_bevy;
use crate::names::Owner;

mod act;
mod cond;
mod diag;
mod end;
mod ext;
pub mod schema;
mod state;
mod types;

pub use diag::{Diag, TraceOptions, set_trace};
use ext::Ext;
use schema::RuleType as T;
pub use schema::{Role, RuleType};
use state::Runs;
pub use state::Script;
pub use types::*;

/// The name 'Set Current Objective Point On Ship' gives the points it adds (one fixed name; a mission's own points never use it).
pub(in crate::rules) const SHIP_POINT: &str = "OBJECTIVE POINT ON SHIP";

impl Script {
    pub fn new(data: &Value, media: Value) -> Script {
        let player = data["player_start"]["name"].as_str().unwrap_or(PLAYER).to_string();
        let none = vec![];
        let list = data["rules"].as_array().unwrap_or_else(|| {
            eprintln!("error: mission data has no \"rules\" list; it runs without rules");
            &none
        });
        let rules: Vec<Rule> = list
            .iter()
            .map(|r| Rule {
                name: s(r, "name").into(),
                once: r["Run Once"] != false,
                conds: r["conditions"].as_array().cloned().unwrap_or_default().into_iter().map(|c| alias_player(c, &player)).collect(),
                acts: r["actions"].as_array().cloned().unwrap_or_default().into_iter().map(|a| alias_player(a, &player)).collect(),
            })
            .collect();
        let n = rules.len();
        let diag = Diag::new(rules.iter().map(|r| r.name.trim().to_string()).collect(), crate::rules::check::known_names(data));
        // The TWT's PlayerAllianceInfoVector lists the allied player pairs; every other pair of players starts hostile. Each player
        // has its own side, the human's first; owners that are not players ('NO PLAYER', unset) are neutral (`alliance::Alliances`).
        let players: Vec<&str> = data["players"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let mut alliances = crate::alliance::Alliances::default();
        alliances.add_player(&player, crate::Side::Player);
        for (i, p) in players.iter().filter(|p| **p != player).enumerate() {
            alliances.add_player(p, crate::Side(1 + i as u8));
        }
        for (a, b) in data["alliances"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?, p[1].as_str()?))) {
            if let (Some(x), Some(y)) = (alliances.side_of(a), alliances.side_of(b)) {
                alliances.set(x, y, true);
            }
        }
        let mut groups: HashMap<i64, Vec<GroupName>> = HashMap::new();
        for (name, ids) in data["groups"].as_object().into_iter().flatten() {
            for id in ids.as_array().into_iter().flatten().filter_map(Value::as_i64) {
                groups.entry(id).or_default().push(name.as_str().into());
            }
        }
        let tasks = data["tasks"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| Task { name: s(t, "Name").into(), text: s(t, "text").into(), active: t["Active"] == true, complete: false, failed: false })
            .collect();
        let humans = vec![Owner::from(player.as_str())];
        Script {
            ext: Ext::new(data, &player),
            rules,
            fired: vec![false; n],
            runs: vec![Runs::default(); n],
            init_done: false,
            start_rules: vec![],
            start_at: None,
            briefing_opening: false,
            mission: false,
            time: 0.0,
            flags: HashMap::new(),
            timers: HashMap::new(),
            stopped: HashSet::new(),
            shots: HashMap::new(),
            point_sets: data["environment"]["point_sets"].clone(),
            played: HashSet::new(),
            queue: VecDeque::new(),
            speaking: None,
            subtitle: String::new(),
            started: vec![],
            tasks,
            // The objective system's start state (missions 2, 3, 5 and 7 start with a point set, before any rule runs).
            point: data["objective_point"].as_u64().map(|i| i as usize).filter(|i| *i < data["points"].as_array().map_or(0, Vec::len)),
            point_on_map: data["objective_on_map"].as_bool().unwrap_or(true),
            map_text: HashMap::new(),
            hold_fire: HashSet::new(),
            alliances,
            player,
            tows: default(),
            tow_specs: vec![],
            cam: Cam::default(),
            nis: false,
            end: None,
            end_by: 0,
            ended: None,
            humans,
            overlay: None,
            score: 0,
            music: vec![],
            media,
            paths: data["paths"].clone(),
            points: data["points"].clone(),
            objects: data["objects"].clone(),
            volumes: data["volumes"].as_object().into_iter().flatten().map(|(name, v)| (name.clone(), Region::from_json(v))).collect(),
            in_nebula: HashSet::new(),
            hits: HashMap::new(),
            hits_by: HashMap::new(),
            fired_at: HashMap::new(),
            latches: HashMap::new(),
            gun_hit: HashMap::new(),
            kill_counts: HashMap::new(),
            entered: HashMap::new(),
            belt: HashMap::new(),
            groups,
            lifeboats_saved: vec![],
            lifeboat_owners: vec![],
            captured: vec![],
            captured_from: HashMap::new(),
            destroyed: vec![],
            sunk: vec![],
            teams: HashMap::new(),
            scores: HashMap::new(),
            team_objectives: HashMap::new(),
            events: HashMap::new(),
            consume: vec![],
            players: players.iter().map(|p| p.to_string()).collect(),
            group_names: data["groups"].as_object().into_iter().flat_map(|g| g.keys().cloned()).collect(),
            group_order: data["groups"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, ids)| (name.clone(), ids.as_array().into_iter().flatten().filter_map(Value::as_i64).collect()))
                .collect(),
            gun_pending: vec![],
            kills: HashMap::new(),
            hint: String::new(),
            warned: HashSet::new(),
            radar: true,
            crew_speech: true,
            helm_off_course: false,
            zoom: None,
            nis_accuracy: false,
            all_visible: true,
            nebula_trap: false,
            nebula_fade: None,
            abyss: false,
            starmap_pause: false,
            starmap_open: false,
            mortar_bursts: vec![],
            mortar_seen: HashSet::new(),
            crew_screen: false,
            diag,
        }
    }

    /// Advance the script by `dt`: timers, speech, rules. Returns the ECS effects and any speech file to start.
    pub fn step(&mut self, w: &[Unit], dt: f32, opening: bool) -> (Vec<Fx>, Option<String>) {
        self.time += dt;
        self.advance_fade(dt);
        let first_step = !self.init_done;
        // Timers wait out the opening briefing so the fleets stay put until it is done.
        for (k, v) in self.timers.iter_mut().filter(|_| !opening) {
            if !self.stopped.contains(k) {
                *v += dt;
            }
        }
        let voice = if opening { None } else { self.speech_tick(dt) };
        let mut out = vec![];
        let mut w = w.to_vec();
        // A ship's gunfire clock starts when it is created, and restarts at each gunfire hit since the last step ('Group Under Attack').
        for u in w.iter().filter(|u| u.is_ship()) {
            self.gun_hit.entry(u.e).or_insert(self.time);
        }
        for e in std::mem::take(&mut self.gun_pending) {
            self.gun_hit.insert(e, self.time);
        }
        let rules = std::mem::take(&mut self.rules);
        if first_step {
            self.audit(&rules, &w);
        }
        self.resume_sequences(&rules, &mut w, &mut out, dt, opening);
        for (i, r) in rules.iter().enumerate() {
            self.diag.cur = i;
            // The opening NIS camera/speech rules are replaced by briefing.rs (which marks its speech as played).
            if self.fired[i] || (self.briefing_opening && opening_rule(&r.name)) {
                continue;
            }
            if !self.ext.is_active(i) {
                if self.diag.active() {
                    self.trace_state(i, "inactive (\"Is Active\" is false or OP Set Rule Active turned it off): its conditions are not evaluated");
                }
                continue;
            }
            // The conditions in file order, up to the first false one: a condition after it is not evaluated this pass, so an edge
            // condition's first evaluation is the first pass it is reached (docs/re/campaign.md "Rule order").
            self.consume.clear();
            let failed: Vec<usize> = r.conds.iter().position(|c| !self.cond(c, &w, !r.once)).into_iter().collect();
            if !failed.is_empty() {
                if self.diag.active() {
                    self.trace_waiting(i, r, &failed, &w);
                }
                continue;
            }
            if self.ext.busy(i) {
                if self.diag.active() {
                    let note = self.ext.busy_note(i);
                    self.trace_state(i, &note);
                }
                continue;
            }
            for key in std::mem::take(&mut self.consume) {
                self.events.entry(key).or_default().1 += 1;
            }
            if r.once {
                self.fired[i] = true;
            }
            self.mark_ran(i);
            info!("t={:.1} rule #{i} fired: {}", self.time, r.name.trim());
            self.run_from(i, r, 0, &mut w, &mut out);
        }
        self.update_objectives(&w);
        self.seal_end(&w);
        if first_step {
            self.fire_start_rules(&rules, &mut w, &mut out);
        }
        self.rules = rules;
        self.init_done = true;
        self.mortar_bursts.clear();
        let first = |spec: Option<&str>| members(&w, spec?).into_iter().find(|u| u.alive).map(|u| u.e);
        self.cam.attach_e = first(self.cam.attach.as_ref().map(|a| a.0.as_str()));
        self.cam.focus_e = first(self.cam.focus_unit.as_deref());
        for (tower, towed) in std::mem::take(&mut self.tow_specs) {
            if let (Some(a), Some(bb)) = (ids(&w, &tower).first(), ids(&w, &towed).first()) {
                out.push(Fx::Tow(*a, *bb));
            } else {
                self.tow_specs.push((tower, towed));
            }
        }
        (out, voice)
    }
}

impl Script {
    /// Debug aid for mission authors (`--fire-rule`, `--start-at`; not retail behaviour): once the world-initialise rules have run, the
    /// actions of each named rule run in the order given as if its conditions had held, and the rule counts as having run, so a run-once
    /// rule does not fire again. An unknown name is a warning listing the valid ones. `start_at` moves the primary ship.
    fn fire_start_rules(&mut self, rules: &[Rule], w: &mut [Unit], out: &mut Vec<Fx>) {
        for name in std::mem::take(&mut self.start_rules) {
            let Some(i) = rules.iter().position(|r| r.name.trim() == name.trim()) else {
                let valid: Vec<&str> = rules.iter().map(|r| r.name.trim()).collect();
                warn!("--fire-rule {name:?}: no such rule; the mission's rules are {valid:?}");
                continue;
            };
            if rules[i].once {
                self.fired[i] = true;
            }
            self.mark_ran(i);
            info!("t={:.1} rule #{i} fired at start (--fire-rule): {}", self.time, name.trim());
            self.run_from(i, &rules[i], 0, w, out);
        }
        if let Some((x, y)) = self.start_at.take() {
            match w.iter().find(|u| u.primary && u.alive) {
                Some(p) => out.push(Fx::Teleport(vec![p.e], crate::data::conv(x, y, 0.0))),
                None => warn!("--start-at: the mission has no primary ship to place"),
            }
        }
    }
}

fn opening_rule(name: &str) -> bool {
    name.starts_with("Opening NIS") || name.starts_with("START Opening NIS")
}

/// The script holds the player's input: a cutscene or the Crew & Arms screen. A battle the rules ended plays on under its end line
/// until the Game Summary opens, on every map.
pub fn locked(m: Option<&BattleScript>) -> bool {
    m.is_some_and(|m| m.script.nis || m.script.crew_screen)
}
pub fn nis(m: Option<&BattleScript>) -> bool {
    m.is_some_and(|m| m.script.nis)
}
/// A script NIS whose script has not aimed the camera (no focus and no attached unit, as in mission 4's opening): the NIS camera has
/// nothing to do, so the normal chase camera keeps running. PROVISIONAL: the original's default NIS camera is not decoded.
pub fn nis_camera_idle(m: Option<&BattleScript>) -> bool {
    m.is_some_and(|m| m.script.nis && m.script.cam.attach.is_none() && m.script.cam.focus_unit.is_none() && m.script.cam.focus_point.is_none())
}

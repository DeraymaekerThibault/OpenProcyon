//! Rule actions.

use serde_json::Value;

use super::*;

/// A follow-path order for `units` on the path named by field `path_key`; 'Follow Mode' "loop" repeats it.
pub(super) fn follow(units: Vec<Entity>, a: &Value, path_key: &str, closest: bool, fleet: bool) -> Fx {
    Fx::Path { units, path: s(a, path_key).into(), closest, mode: crate::combat::PathMode::parse(s(a, "Follow Mode")), fleet }
}

impl Script {
    /// 'Team With Most Points Wins': the players in turn, with the best score so far starting at 0. A higher score restarts the list with
    /// that player's team, an equal one adds its team again, a lower one is skipped. Exactly one entry left: that team wins; otherwise
    /// the winner stays as it was (two players of one team on top give two entries; with everyone at 0 every player ties).
    fn most_points_wins(&mut self) {
        let mut players: Vec<Owner> = self.players.iter().map(|p| Owner::from(p.as_str())).collect();
        players.extend(self.teams.values().flatten().cloned());
        players.sort();
        players.dedup();
        let (mut best, mut entries) = (0.0, vec![]);
        for p in &players {
            let score = self.scores.get(p).copied().unwrap_or(0.0);
            if score > best {
                best = score;
                entries.clear();
            }
            if score == best {
                entries.push(self.team_of(p).map(String::from));
            }
        }
        if let [Some(team)] = entries.as_slice() {
            let team = team.clone();
            self.edit_end(|e| e.kind = EndKind::Team(team));
        }
    }
    /// Where point `idx` of the mission's point set `set` lies (world position), if the set has that point.
    pub(in crate::rules) fn point_of(&self, set: &str, idx: usize) -> Option<Vec3> {
        self.point_sets[set].get(idx).map(|p| game_to_bevy(&p["pos"]))
    }
    /// Sets one state of the objective task the action names (field "Objective Task") to the boolean in `key`.
    fn set_task(&mut self, a: &Value, key: &str, set: impl FnOnce(&mut Task, bool)) {
        let n = s(a, "Objective Task");
        if let Some(t) = self.tasks.iter_mut().find(|t| t.name == n) {
            set(t, b(a, key));
        }
    }
    pub(in crate::rules) fn act(&mut self, a: &Value, w: &[Unit], out: &mut Vec<Fx>, rule: &str) {
        let Some(ty) = RuleType::of(Role::Action, a) else {
            self.warn(&format!("action '{}' in rule '{rule}'", s(a, "Type")));
            return;
        };
        let g = |k: &str| ids(w, s(a, k));
        match ty {
            T::StartTimer => {
                self.stopped.remove(s(a, "Timer Name"));
                self.timers.insert(s(a, "Timer Name").into(), 0.0);
            }
            T::StopTimer => {
                self.stopped.insert(s(a, "Timer Name").into());
            }
            T::SetFlagAction => {
                self.flags.insert(s(a, "Flag Name").into(), b(a, "Boolean Value"));
            }
            T::PlaySpeechEvent => self.queue.push_back(s(a, "Speech Event Name").into()),
            T::PlayMusicTrack => self.music.push(MusicCmd {
                file: s(a, "File Name").into(),
                fade_in: f(a, "Fade In Time ( secs )"),
                fade_out: f(a, "Fade Out Time ( secs )"),
                vol: f(a, "New Volume ( 0 to 1 )"),
            }),
            T::SetObjectiveTaskActiveState => self.set_task(a, "Active State", |t, on| t.active = on),
            T::SetObjectiveTaskFailedState => self.set_task(a, "Failed State", |t, on| t.failed = on),
            T::SetObjectiveTaskCompleteState => self.set_task(a, "Complete State", |t, on| t.complete = on),
            T::SetCurrentObjectivePoint => {
                let n = s(a, "Objective Point");
                self.point = self.points.as_array().and_then(|p| p.iter().position(|x| x["Name"] == n));
            }
            // A snapshot: a new point at the group's first ship as it is now, under one fixed name; the current objective becomes the
            // first point of that name, so a second run keeps pointing at the first run's position (docs/re/campaign.md "Rule actions").
            T::SetCurrentObjectivePointOnShip => {
                if let Some(u) = self.ships_in_order(w, s(a, "Group Name")).first() {
                    if !self.points.is_array() {
                        self.points = Value::Array(vec![]);
                    }
                    let points = self.points.as_array_mut().expect("an array");
                    points.push(serde_json::json!({"Name": SHIP_POINT, "Position": crate::authoring::bevy_to_game(u.pos)}));
                    self.point = points.iter().position(|x| x["Name"] == SHIP_POINT);
                }
            }
            T::SetCurrentObjectivePointVisibleOnStarmap => self.point_on_map = b(a, "Visible On Starmap"),
            T::SetMapTextVisibility => {
                self.map_text.insert(s(a, "Map Text Name").into(), b(a, "Visible On Starmap"));
            }
            T::GroupToFollowPath => {
                out.push(follow(g("Group Name"), a, "Path Name", b(a, "Find Closest Point"), true));
                out.push(Fx::MeteorPath {
                    group: s(a, "Group Name").into(),
                    path: s(a, "Path Name").into(),
                    closest: b(a, "Find Closest Point"),
                    mode: crate::combat::PathMode::parse(s(a, "Follow Mode")),
                });
            }
            T::SetupSpaceAnimalFlock => {
                out.push(follow(g("Group Name"), a, "Path Name", b(a, "Find Closest Point"), false));
                out.push(Fx::Velocity(g("Group Name"), f(a, "Velocity")));
            }
            T::SetupAsteroidBelt => out.push(Fx::Asteroids {
                units: g("Group Name"),
                path: s(a, "Path Name").into(),
                closest: b(a, "Find Closest Point"),
                mode: crate::combat::PathMode::parse(s(a, "Follow Mode")),
                speed: [f(a, "Velocity Lower m/sec"), f(a, "Velocity Upper m/sec")],
                tumble: [f(a, "Tumble Lower Rads/sec"), f(a, "Tumble Upper Rads/sec")],
            }),
            T::SetGroupThrottlePercent => out.push(Fx::Speed(g("Group Name"), f(a, "Throttle Percent"))),
            T::DestroyGroupUnit => out.push(Fx::Destroy(g("Group Name"))),
            T::TransferGroupUnitToGroup => out.push(Fx::Owner(g("Group/Unit to transfer"), s(a, "Target Group").into())),
            // An attack order flown bow-on at emergency speed; the contact damage is collision.rs `Ram`.
            T::GroupAToRamGroupB => out.push(Fx::Ram(g("Group Name"), s(a, "Group Unit Target").into())),
            T::TeleportGroupUnit => {
                if let Some(dest) = self.point_of(s(a, "Point Set Name"), 0) {
                    out.push(Fx::Teleport(g("Group/Unit Name"), dest));
                }
            }
            T::DockShips => out.push(Fx::Dock(g("Docking Group"), g("Target to Dock to"))),
            T::SetGroupUnitDockable => out.push(Fx::Dockable(g("Group Name"), b(a, "Boolean"))),
            T::SetGroupUnitBoardable => out.push(Fx::Boardable(g("Group Name"), b(a, "Boolean"))),
            T::ToggleIslandRepairWhenDocked => out.push(Fx::IslandRepair(g("Group Name"), b(a, "Repair when docked"))),
            T::SetDockTime => out.push(Fx::DockTime(g("Docking GroupUnit"), f(a, "Dock Time"))),
            T::SetGroupSpaceObjectsVelocity => {
                out.push(Fx::Velocity(g("Group Name"), f(a, "Velocity")));
                out.push(Fx::MeteorSpeed(s(a, "Group Name").into(), f(a, "Velocity")));
            }
            T::StateInitSetupNebula => {} // Spawned from the exported setup and point set by environment.rs.
            T::SetMaxThrottlePercentMaxUserSettable => out.push(Fx::Throttle(g("Group Name"), f(a, "Throttle Percent"))),
            // PROVISIONAL: a top-speed cap is the same speed limit as the max throttle (mission 9 nebula drain).
            T::SetShipTopSpeedPercentage => out.push(Fx::Throttle(g("Group Name"), f(a, "Throttle Speed"))),
            // The retail name string comes from the mission media (tools/export_campaign_media.py); unknown keys are ignored.
            T::SetShipName => match self.media["ship_names"][s(a, "New Ship Name")].as_str() {
                Some(name) => out.push(Fx::Label(g("Group/Unit Name"), name.into())),
                None => self.warn(&format!("ship name '{}'", s(a, "New Ship Name"))),
            },
            T::SetGroupUnitAIStance => {
                let st = Stance::parse(s(a, "AI Stance"));
                out.push(Fx::Stance(g("Group/Unit Name"), st));
            }
            T::SetGroupUnitOwner => out.push(Fx::Owner(g("Group/Unit Name"), s(a, "New Owner").into())),
            T::SetGroupUnitVisibility => out.push(Fx::Visible(g("Group/Unit Name"), b(a, "Boolean"))),
            T::SetGroupUnitVulnerability => out.push(Fx::Invuln(g("Group Name"), f(a, "Invulnerable Percent"))),
            T::SetShipsFlagTexture => out.push(Fx::Flag(g("Group Name"), s(a, "Flag Texture").into())),
            T::SetShipBannerType => out.push(Fx::Banner(g("Group/Unit Name"), s(a, "Banner Type").into())),
            T::GroupAToAttackGroupB => out.push(Fx::Attack(g("Attack Group"), s(a, "Target Group").into())),
            T::ClearAllAICommands => out.push(Fx::Clear(g("Group/Unit Name"))),
            T::DamageGroupUnitByXPercent => out.push(Fx::Damage(g("Group Name"), f(a, "Percent"))),
            // A missing Boolean (older rules) means hold.
            T::SetGroupUnitHoldPosition => out.push(Fx::Hold(g("Group/Unit Name"), a["Boolean"].is_null() || b(a, "Boolean"))),
            T::ResetHitCount => out.push(Fx::ResetHits(g("Group/Unit Name"))),
            T::SetFleetFormationType => {
                out.push(Fx::Formation(base(s(a, "Player Name")).into(), Some(crate::ship::Formation::parse(s(a, "Formation Type"))), b(a, "Hold Formation")))
            }
            T::SetFleetHoldFormation => out.push(Fx::Formation(base(s(a, "Player Name")).into(), None, b(a, "Hold Formation"))),
            T::SetFleetPrimaryShip => out.push(Fx::Primary(g("Group/Unit Name"))),
            T::SetFleetHoldFire => {
                let o = Owner::from(base(s(a, "PLAYER FLEET")));
                if b(a, "HOLD FIRE") {
                    self.hold_fire.insert(o);
                } else {
                    self.hold_fire.remove(&o);
                }
            }
            T::SetAllianceBetweenPlayerAAndPlayerBToTRUEFALSE => {
                let sides = (self.alliances.side_of(base(s(a, "PLAYER A"))), self.alliances.side_of(base(s(a, "PLAYER B"))));
                if let (Some(x), Some(y)) = sides {
                    self.alliances.set(x, y, b(a, "SET ALLIANCE TO"));
                }
            }
            T::TowShip => self.tow_specs.push((s(a, "Docking Group").into(), s(a, "Target to Tow").into())),
            // Either group may be the tower: mission 4's "pirated tender safe" and mission 11's "Player Saves Civ Galleon" name the towed
            // ship first and the player second.
            T::BreakTow => {
                let (ga, gb) = (s(a, "TowerGroupA"), s(a, "TowerGroupB"));
                let (x, y) = (ids(w, ga), ids(w, gb));
                self.tows.0.retain(|t| !((x.contains(&t.0) && y.contains(&t.1)) || (y.contains(&t.0) && x.contains(&t.1))));
                self.tow_specs.retain(|p| !((p.0 == ga && p.1 == gb) || (p.0 == gb && p.1 == ga)));
            }
            T::NISStart => {
                self.nis = true;
                self.cam = Cam::default();
            }
            T::NISEnd => {
                self.nis = false;
                self.cam = Cam::default();
                self.zoom = None;
                self.all_visible = true;
            }
            T::NISSetCameraPath => {
                self.cam.path = Some((s(a, "Path Name").into(), 0.0, 60.0)); // PROVISIONAL: default camera path speed 60 is a guess
            }
            T::NISSetCameraSpeed | T::NISSetTransitionCameraSpeed => {
                if let Some(p) = &mut self.cam.path {
                    p.2 = f(a, "Max Velocity");
                }
            }
            T::NISFocusCameraOnGroupUnit => {
                self.cam.focus_unit = Some(s(a, "GroupUnit Name").into());
                self.cam.focus_point = None;
                self.cam.attach = None;
            }
            T::NISFocusCameraOnPoint => {
                self.cam.focus_point = Some(s(a, "Point Set Name").into());
                self.cam.focus_unit = None;
            }
            T::NISAttachCamera => {
                self.cam.attach = Some((s(a, "Group/Unit Name").into(), f(a, "Distance"), f(a, "Angle YZ"), f(a, "Angle XY")));
                self.cam.path = None;
            }
            // PROVISIONAL: a fixed offset from the unit ('Jump to point'), shown like an attached camera.
            T::NISPositionCameraRelativeToObject => {
                self.cam.attach = Some((s(a, "Unit Name").into(), f(a, "Distance"), f(a, "Angle YZ"), f(a, "Angle XY")));
                self.cam.path = None;
            }
            T::NISFocusOnMainShip => {
                self.cam.focus_unit = Some(format!("{},HUMAN CONTROLLED COMMAND SHIP", self.player));
                self.cam.focus_point = None;
                self.cam.attach = None;
            }
            T::SetGroupUnitCloakState => out.push(Fx::Cloak(g("Group Name"), b(a, "Cloak State"), b(a, "AI Can Override"))),
            T::FocusCameraOnGroup => {
                let unit = members(w, s(a, "GroupUnit Name")).first().filter(|u| !u.primary).map(|u| u.e);
                out.push(Fx::Orbit { unit, dist: f(a, "Distance"), angle: f(a, "Relative Angle") });
            }
            T::AddVictoryPointsForSinglePlayer => self.score += a["Victory points to be added"].as_u64().unwrap_or(0) as u32,
            // The level is won: the human players win (the next mission is the campaign run's, `campaign::next`).
            T::GotoNextLevel => self.edit_end(|e| e.kind = EndKind::Human),
            // Ends the game with the firing rule's winners (none unless a winner action of the rule named them) and its messages.
            T::EndGame => {
                let (win, lose) = (self.end_message(s(a, "Winner - Custom Message String ID")), self.end_message(s(a, "Loser - Custom Message String ID")));
                // A rule without the field shows the summary, as every retail end rule but mission 13's does.
                let hide = a.get("Show Stats Screen").is_some_and(|v| !crate::data::wot_flag(v));
                self.edit_end(|e| (e.winner_message, e.loser_message, e.hide_summary) = (win, lose, hide));
            }
            T::CreateReleaseEventEffect => out.push(Fx::Event(s(a, "Point Set").into(), s(a, "Effect Name").into(), b(a, "Boolean State"))),
            T::OpenHUDTextureOverlay => self.overlay = Some(s(a, "Texture Base Name").to_lowercase()),
            T::CloseHUDTextureOverlay => self.overlay = None,
            T::OpenWeaponBar => out.push(Fx::WeaponBar(b(a, "OpenState"))),
            T::PlaySpecialEffect => out.push(Fx::Sound(s(a, "File Name").into())),
            T::SetLifeboatCreationState => out.push(Fx::Lifeboats(g("Group Name"), b(a, "Boolean"))),
            // Placement-time AI stance and path of one ship (the name/owner/primary fields are applied at spawn, campaign.rs).
            T::StateInitSetupShip => {
                let id = a["World Object ID"].as_i64().unwrap_or(-2);
                let units: Vec<Entity> = w.iter().filter(|u| u.id == id).map(|u| u.e).collect();
                out.push(Fx::Stance(units.clone(), Stance::parse(s(a, "AI Stance"))));
                if self.paths.get(s(a, "Ship Path")).is_some() {
                    out.push(follow(units, a, "Ship Path", false, false));
                }
            }
            // Island setups are applied at spawn (campaign.rs: owner, combat strength); mission essential is the primary-alive loss rule.
            T::StateInitSetupIsland | T::SetGroupUnitMissionEssential => {}
            T::SetRadarActiveState => self.radar = b(a, "Radar Active"),
            T::SetGroupUnitTowable => out.push(Fx::Towable(g("Group Name"), b(a, "Boolean"))),
            T::SetGroupUnitMovable => out.push(Fx::Movable(g("Group Name"), b(a, "Boolean"))),
            T::SetCollidable => out.push(Fx::Collidable(g("Group/Unit Name"), b(a, "Boolean"))),
            T::SetGroupUnitBorderZone => out.push(Fx::Border(g("Group/Unit Name"), Some(s(a, "Polygon Name").into()))),
            T::ClearGroupUnitBorderZone => out.push(Fx::Border(g("Group/Unit Name"), None)),
            T::SetGroupUnitBorderZoneReturnPoint => {
                if let Some(dest) = self.point_of(s(a, "Pointset Name"), 0) {
                    out.push(Fx::ReturnPoint(g("Group/Unit Name"), dest));
                }
            }
            T::CrewSpeechToggleOnOff => self.crew_speech = b(a, "Crew Speech State State"),
            T::CrewSpeechHelmOffCourse => self.helm_off_course = true,
            T::OpenCrewAndArmsScreens => self.crew_screen = true,
            T::SetIsInCalyanAbyss => self.abyss = b(a, "Boolean Value"),
            // Per ship member: Captain_Human hands the ship's owner to the human (the ship joins the human's fleet as its primary,
            // `Fx::Captain`); any other captain is only stored on the ship (the stance AI keeps it).
            T::SetGroupUnitAICaptain => out.push(Fx::Captain(g("Group/Unit Name"), s(a, "AI Stance") == "Captain_Human")),
            // PROVISIONAL: FOV is the vertical angle in radians, speed its change per second.
            T::NISZoom => self.zoom = Some((f(a, "FOV").max(0.05), f(a, "Speed").max(0.01))),
            T::NISToggleNISModeGunAccuracy => self.nis_accuracy = b(a, "Use NIS Gun Accuracy"),
            T::NISToggleAllObjectsVisibility => self.all_visible = b(a, "All Objects Visible"),
            T::SetNebulaFadeoutDistance => self.nebula_fade = Some(f(a, "Fadeout Distance")),
            T::SetNebulaToLockObjects => self.nebula_trap = b(a, "Trap"),
            T::SetGroupUnitWarningShotMode => out.push(Fx::WarningShots(g("GroupUnit Name"), b(a, "Boolean"))),
            T::TUTORIALPauseWhenStarmapOpens => self.starmap_pause = b(a, "Pause when starmap opens"),
            T::StateInitSetupEtheriumCurrent => match self.paths[s(a, "Etherium Path")].as_array() {
                Some(p) => out.push(Fx::Current(s(a, "Etherium Path").into(), p.iter().map(game_to_bevy).collect())),
                // Mission 10's 'bend' current names a path the TWT does not have (retail data); it has no effect there either.
                None => debug!("etherium current without path '{}'", s(a, "Etherium Path")),
            },
            T::Mission9DoDarkMatterExplosion => out.push(Fx::DarkMatter(s(a, "Affected Area").into())),
            T::Mission9TeleportLongboat => out.push(Fx::Longboat(g("Longboat Group Name"))),
            T::DragonSetAIStance => out.push(Fx::DragonStance(g("Group/Unit Name"), Stance::parse(s(a, "AI Stance")))),
            T::DragonSetDamageThreshold => out.push(Fx::DragonThreshold(g("Group Name"), f(a, "Damage Threshold"))),
            // Each player of the team gets an equal share (not rounded); an unknown or empty team gets nothing.
            T::GrantTeamXPoints => {
                let players = self.teams.get(s(a, "Team Name")).cloned().unwrap_or_default();
                let share = f64::from(f(a, "Points")) / players.len().max(1) as f64;
                for p in players {
                    *self.scores.entry(p).or_default() += share;
                }
            }
            T::TeamWithMostPointsWins => self.most_points_wins(),
            // Retail Types that do nothing: the slowdown looks its group up and stops there; the formation one is obsolete.
            T::SetShipsSlowdownFactor | T::SetGroupFormation => {}
            // Only for the teams of the battle's humans (each machine shows its own human's team): the objective point and task texts
            // are shown by the star map and the ship ring.
            T::SetupTeamObjective => {
                let team = s(a, "Team Name");
                if !self.humans.iter().any(|h| self.in_team(team, h)) {
                    return;
                }
                let (point, task) = (s(a, "Objective Point"), s(a, "Objective Task"));
                let known = self.points.as_array().is_some_and(|p| p.iter().any(|x| x["Name"] == point));
                let entry = self.team_objectives.entry(team.into()).or_default();
                if known {
                    entry.0 = point.into();
                } else if point == "NO OBJECTIVE POINT" {
                    entry.0.clear();
                }
                if !task.is_empty() && !entry.1.iter().any(|t| t == task) {
                    entry.1.push(task.into());
                }
            }
            // The named team wins ('Team X Wins' with no team: the survivors, as 'Remaining Team Wins').
            T::TeamXWins => {
                let team = s(a, "Team Name").to_string();
                self.edit_end(|e| e.kind = if team.is_empty() { EndKind::Winner } else { EndKind::Team(team) });
            }
            T::RemainingTeamWins => self.edit_end(|e| e.kind = EndKind::Winner),
            T::ResetShotsFiredCount => {
                for e in g("Group/Unit Name") {
                    self.shots.remove(&e);
                }
            }
            t if t.is_engine() => self.ext_act(t, a, w, out, rule),
            other => self.warn(&format!("action '{}' in rule '{rule}'", other.name())),
        }
    }
}

//! Rule conditions.

use serde_json::Value;

use super::state::{Entered, EventKey};
use super::*;

impl Script {
    /// Hits taken in all by the members of the condition's "Group/Unit Name": by anyone (`by` None) or by one player.
    fn hit_total(&self, w: &[Unit], c: &Value, by: Option<&str>) -> u32 {
        members(w, s(c, "Group/Unit Name")).iter().map(|u| by.map_or_else(|| self.hits.get(&u.e), |by| self.hits_by.get(&(by.into(), u.e))).copied().unwrap_or(0)).sum()
    }
    /// How many entries of `list` (captures or kills by player) are of a unit of the condition's "Group/Unit" made by the team ("Team Name");
    /// `left`: the groups a unit left since (a capture on a campaign map, `Script::leave_groups`) count too.
    fn team_tally(&self, list: &[(Owner, Entity)], w: &[Unit], c: &Value, left: Option<&HashMap<Entity, Vec<GroupName>>>) -> u32 {
        let (team, spec) = (s(c, "Team Name"), s(c, "Group/Unit"));
        let ids = ids(w, spec);
        let was_in = |e: &Entity| left.and_then(|l| l.get(e)).is_some_and(|g| g.iter().any(|g| *g == spec));
        list.iter().filter(|(by, e)| (ids.contains(e) || was_in(e)) && self.in_team(team, by)).count() as u32
    }
    pub(in crate::rules) fn cond(&mut self, c: &Value, w: &[Unit], repeating: bool) -> bool {
        let Some(t) = RuleType::of(Role::Condition, c) else {
            self.warn(&format!("condition '{}'", s(c, "Type")));
            return false;
        };
        match t {
            T::WorldInitialize => !self.init_done,
            T::FlagCondition => self.flags.get(s(c, "Flag Name")).copied().unwrap_or(false) == b(c, "Boolean Value"),
            T::TimerCondition => self.timer_holds(c),
            T::SpeechEventPlayedOnce => self.played.contains(s(c, "Speech Event Name")),
            T::SpeechEventNotPlayedYet => {
                let n = s(c, "Speech Event Name");
                !self.played.contains(n) && !self.queue.iter().any(|q| q == n) && self.speaking.as_ref().is_none_or(|x| x.0 != n)
            }
            T::IsGroupInVolume => self.group_in_volume(c, w),
            T::EnterVolume | T::ExitVolume => self.group_volume_edge(c, w, t == T::EnterVolume),
            // The edge of "a ship of one of the team's players is in the volume"; no alive or visibility test.
            T::TeamMemberEntersVolume => {
                let (team, vol) = (s(c, "Team Name"), self.volume(s(c, "Volume Name")));
                let inside = w.iter().any(|u| !u.removed && u.is_ship() && self.in_team(team, &u.owner) && in_volume(vol, u.pos));
                self.edge(c, inside, true)
            }
            T::GroupDestroyed => self.group_destroyed(c, w),
            // A member of the group has a damaging hit recorded and its last gunfire hit (or its creation) is under 2.5 s old. PROVISIONAL:
            // the original tests ship members; dragons (animals here, not ships) take gunfire too and are kept.
            T::GroupUnderAttack => present(w, s(c, "Group Name"))
                .iter()
                .any(|u| self.hits.get(&u.e).is_some_and(|n| *n > 0) && self.time - self.gun_hit.get(&u.e).copied().unwrap_or(self.time) < UNDER_ATTACK_SECS),
            T::GroupUnitFiredXShots => {
                let n: u32 = members(w, s(c, "Group/Unit Name")).iter().map(|u| self.shots.get(&u.e).copied().unwrap_or(0)).sum();
                cmp(s(c, "Equivalence"), n as f32, f(c, "Number Of Rounds Fired"))
            }
            T::GroupUnitVitalSectionHasXDamage => vital_section_holds(c, w),
            T::DoesGroupContainUnitName => {
                let (g, unit) = s(c, "Unit Name").split_once(',').unwrap_or((s(c, "Unit Name"), ""));
                // A unit the battle never had (a historical map's placed ship whose fleet is not in play) answers neither way: the
                // world keeps sunk units (`keep_sunk`), so only a never-placed one is missing. PROVISIONAL: the original always places it.
                w.iter().any(|u| u.name == unit) && w.iter().any(|u| u.alive && u.owner == g && u.name == unit) == b(c, "Exists?")
            }
            T::IsShipInTow => {
                let (x, y) = (ids(w, s(c, "Towing Group")), ids(w, s(c, "Target to Tow")));
                self.tows.0.iter().any(|t| x.contains(&t.0) && y.contains(&t.1)) == b(c, "Boolean")
            }
            T::IsGroupAAttackingGroupB => self.attacking(w, s(c, "GroupA Name"), s(c, "GroupB Name")),
            T::GroupUnitHitAtLeastXTimes => self.hit_total(w, c, None) as f32 >= f(c, "Number Of Times Hit"),
            T::GroupUnitHitAtLeastXTimesByPlayerWithEqivalence => {
                let n = self.hit_total(w, c, Some(base(s(c, "Player Name"))));
                cmp(s(c, "Equivalence"), n as f32, f(c, "Number Of Times Hit"))
            }
            // One member of the group hit at least X times by the player (per member, not summed); an unknown player is false.
            // PROVISIONAL: the original tests ship members; dragons (animals here, not ships) are kept, as mission 7 scores hits on them.
            T::PlayerHasHitGroupUnitAtLeastXTimes => {
                let (p, x) = (base(s(c, "Player Name")), f(c, "Number Of Times Hit"));
                self.known_player(p) && present(w, s(c, "Group/Unit Name")).iter().any(|u| self.hits_by.get(&(p.into(), u.e)).copied().unwrap_or(0) as f32 >= x)
            }
            // The player's kills of one object kind (the battle statistics); an unknown player, kind or comparison is false.
            T::PlayerWorldObjectKillCount => {
                let p = base(s(c, "Player Name"));
                let Some(kind) = kill_kind(s(c, "World Object Type")) else { return false };
                let n = self.kill_counts.get(&(p.to_string(), kind)).copied().unwrap_or(0);
                self.known_player(p) && cmp(s(c, "Equivalence"), n as f32, f(c, "Number Of Kills"))
            }
            T::GroupHasXMembers => cmp(s(c, "Equivalence"), members(w, s(c, "Group Name")).iter().filter(|u| u.alive).count() as f32, f(c, "number")),
            // The ships are tested in group order and the answer turns true once every ship tested so far passed: the first ship's
            // result. An empty group is false.
            T::GroupUnitHasXDamage => self
                .ships_in_order(w, s(c, "Group/Unit Name"))
                .first()
                .is_some_and(|u| schema::Equivalence::parse(s(c, "Equivalence")).is_some_and(|e| e.holds(u.damage, f(c, "Damage Percent"), f32::MIN_POSITIVE))),
            T::GroupUnitContainsNoMissionEssentialShips => !w.iter().any(|u| u.owner == base(s(c, "Group Name")) && u.primary && u.alive),
            T::UnitFlagTexture => {
                // TWT group membership: ships that left the group (owner 'Dead Ships') still count.
                let m = members(w, base(s(c, "Unit Name")));
                !m.is_empty() && m.iter().all(|u| u.flag == s(c, "Flag Type")) == b(c, "Boolean")
            }
            T::GroupToGroupDistance => {
                let (a, bb) = (live_members(w, s(c, "GroupA Name")), live_members(w, s(c, "GroupB Name")));
                let d = a.iter().flat_map(|x| bb.iter().map(move |y| x.pos.distance(y.pos))).fold(f32::INFINITY, f32::min);
                d.is_finite() && cmp(s(c, "Equivalence"), d, f(c, "Distance"))
            }
            T::GroupUnitDocked | T::GroupUnitIsDocked => {
                let (a, bb) = (members(w, s(c, "Dockers Group/Unit Name")), members(w, s(c, "Targets Group/Unit Name")));
                a.iter().any(|x| bb.iter().any(|y| x.docked_at == Some(y.e)))
            }
            // The group's first unit is on the inside list of a nebula (refreshed every 1.5 s, kept while a nebula traps); no polygon
            // test of its own.
            T::UnitIsWithinAnyNebula => members(w, s(c, "Unit Name")).first().is_some_and(|u| u.alive && self.in_nebula.contains(&u.e)),
            T::AllUnitsFromGroupHaveEnteredTriggerVolumeOnce => {
                let key = Entered::AllOnce { group: s(c, "Group Name").into(), volume: s(c, "Volume Name").into() };
                let vol = self.volume(s(c, "Volume Name")).clone();
                let m = alive_members(w, s(c, "Group Name"));
                let seen = self.entered.entry(key).or_default();
                seen.extend(m.iter().filter(|u| in_volume(&vol, u.pos)).map(|u| u.e));
                !m.is_empty() && m.iter().all(|u| seen.contains(&u.e))
            }
            // The original's count is the lifeboat table only, never a boarding (#941); an unknown player makes the condition false.
            T::PlayerVsPlayerCaptureCount => {
                let (a, bb) = (base(s(c, "Player Name A")), base(s(c, "Player Name B")));
                let known = |p: &str| self.players.iter().any(|x| x == p);
                let n = self.lifeboats_saved_by(a, bb);
                known(a) && known(bb) && cmp(s(c, "Equivalence"), n as f32, f(c, "Number Of Captures"))
            }
            // Captures by the team's players (mission 6 names its one team, whose member is the human's player).
            T::TeamHasCapturedAShipFromGroupUnit => {
                let (team, group) = (s(c, "Team Name"), s(c, "Group/Unit"));
                let n = self.team_tally(&self.captured, w, c, Some(&self.captured_from));
                self.event(EventKey::Captured { team: team.into(), group: group.into() }, n, f(c, "Number Of Captures"))
            }
            T::TeamHasDestroyedAShipFromGroupUnit => {
                let (team, group) = (s(c, "Team Name"), s(c, "Group/Unit"));
                let n = self.team_tally(&self.destroyed, w, c, None);
                self.event(EventKey::Destroyed { team: team.into(), group: group.into() }, n, f(c, "Number Of Ships Destroyed"))
            }
            // Each unit of the group counts once, the first time it is inside. PROVISIONAL: 'Team Name' is read as the team the rule
            // credits, not a filter on the units (Convoy Raid: the convoys entering the pirates' theft area score for the pirates).
            T::UnitFromGroupEntersTriggerVolumeOncePerUnit => {
                let (group, volume) = (s(c, "Group Name").to_string(), s(c, "Volume Name").to_string());
                let vol = self.volume(s(c, "Volume Name")).clone();
                let inside: Vec<Entity> = members(w, s(c, "Group Name")).iter().filter(|u| u.alive && in_volume(&vol, u.pos)).map(|u| u.e).collect();
                let seen = self.entered.entry(Entered::OncePerUnit { group: group.clone(), volume: volume.clone() }).or_default();
                seen.extend(inside);
                let n = seen.len() as u32;
                self.event(EventKey::Once { group, volume }, n, 0.0)
            }
            // The shares (points / team size) add back up to the points granted, up to rounding: a total a rounding error short counts.
            T::TeamHasXPoints => self.team_score(s(c, "Team Name")) >= f64::from(f(c, "Points")) - 1e-6,
            // True for an unknown player; otherwise no lifeboat is owned by the player (a boat counts until it is removed).
            T::PlayerHasNoLifeboats => {
                let p = base(s(c, "Player Name"));
                !self.players.iter().any(|x| x == p) || !self.lifeboat_owners.iter().any(|o| o == p)
            }
            T::IsStarmapOpen => self.starmap_open,
            // A mortar burst inside the volume since the rule last looked (bursts accumulate until the frame's step ends).
            T::Mission9IfMortarExplodesWithinArea => {
                let vol = self.volume(s(c, "Volume Name"));
                let hit = self.mortar_bursts.iter().any(|p| in_volume(vol, *p));
                if hit {
                    self.mortar_seen.insert(s(c, "Volume Name").into());
                }
                hit || self.mortar_seen.contains(s(c, "Volume Name"))
            }
            // One event per object destroyed by the player, by kind (rocks or ships); a repeating rule scores once per kill.
            T::PlayerKilledAObject => {
                let (player, kind) = (base(s(c, "Player Name")), KillKind::parse(s(c, "World Object Type")));
                let n = self.kills.get(&(player.to_string(), kind == KillKind::Asteroid)).copied().unwrap_or(0);
                self.event(EventKey::Killed { player: player.into(), kind }, n, 0.0)
            }
            T::NoHumanControlledShipsRemain | T::NoTeamHasShips | T::TeamXHasNoShips | T::SkirmishGameComplete | T::TeamGameComplete => self.end_cond(t, c, w),
            t if t.is_engine() => self.ext_cond(t, c, w, repeating),
            other => {
                self.warn(&format!("condition '{}'", other.name()));
                false
            }
        }
    }

    /// A player of the battle: the human's or one the map lists.
    fn known_player(&self, p: &str) -> bool {
        p == self.player || self.players.iter().any(|x| x == p)
    }

    pub(in crate::rules) fn attacking(&self, w: &[Unit], a: &str, bb: &str) -> bool {
        let target_group = base(bb);
        let targets = members(w, bb);
        // Rocks: a shot rock may already be gone from the unit list, so `belt` remembers which group names it answered to.
        let hit = |tg: &Entity| targets.iter().any(|x| x.e == *tg) || self.belt.get(tg).is_some_and(|g| g.iter().any(|g| g == target_group));
        members(w, a).iter().any(|u| u.attack.iter().any(|g| base(g) == target_group) || self.fired_at.get(&u.e).is_some_and(|(t, tg)| self.time - t < 6.0 && hit(tg))) // PROVISIONAL: the 6 s "attacking" window is a guess
    }
}

/// 'Group Under Attack': how long after a ship's last gunfire hit (or its creation) it counts as attacked.
const UNDER_ATTACK_SECS: f32 = 2.5;

/// The statistics kind 'Player World Object Kill Count' names. PROVISIONAL: no shipped map uses the condition, so the retail spellings
/// of its object types are not seen; these follow 'Player Killed A Object' ("Asteroid", "Ship").
fn kill_kind(name: &str) -> Option<crate::stats::Kind> {
    use crate::stats::Kind;
    match name {
        "Ship" => Some(Kind::Ship),
        "Asteroid" => Some(Kind::Rock),
        "Island" => Some(Kind::Island),
        _ => None,
    }
}

/// docs/re/campaign.md: 'Group/Unit Vital Section has X damage'. Each ship or base of the group, in order, is counted; it passes when
/// its damage of the named section kind compares (Greater/Less strict, Equal exact). The answer turns true as soon as every member
/// counted so far has passed, so in practice it follows the group's first ship or base.
pub(in crate::rules) fn vital_section_holds(c: &Value, w: &[Unit]) -> bool {
    use super::schema::Equivalence as E;
    let kind = match s(c, "Vital Section") {
        "vitalToShip" | "Vital To Survival" => 0,
        "vitalToMaxVelocity" | "Vital To Max Velocity" => 1,
        "vitalToManeuverability" | "Vital To Maneuverability" => 2,
        "vitalToMission" | "Vital To Mission" => 3,
        _ => return false,
    };
    let (n, eq) = (f(c, "Damage Percent"), E::parse(s(c, "Equivalence")));
    let (mut counted, mut passed, mut holds) = (0, 0, false);
    for v in members(w, s(c, "Group/Unit Name")).iter().filter_map(|u| u.vital) {
        counted += 1;
        passed += usize::from(v[kind].is_some_and(|d| match eq {
            Some(E::GreaterThan) => d > n,
            Some(E::LessThan) => d < n,
            Some(E::EqualTo) => d == n,
            None => false,
        }));
        holds |= passed == counted;
    }
    holds
}

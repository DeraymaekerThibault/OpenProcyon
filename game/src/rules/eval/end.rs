//! How a battle ends, the same on every map (#939 step 8): the end conditions (the ones a separate skirmish evaluator used to read)
//! and the winners of the end rule that fired. Everything here keys on player names, so a match decides the same winners on every
//! machine (#720); each machine then shows its own player's result (`scenario::outcome`).

use serde_json::Value;

use super::*;

impl Script {
    /// The players people play this step (the battle's players table; a script outside a battle keeps its human player).
    pub fn set_humans(&mut self, humans: Vec<String>) {
        self.humans = humans.into_iter().map(Owner::from).collect();
    }
    /// Whether the script's human player won the battle the rules ended (none while it goes on).
    pub fn won(&self) -> Option<bool> {
        self.ended.as_ref().map(|e| e.for_player(&self.player).0)
    }

    /// The map team of `owner`, or the owner itself when it is on no team.
    fn team_or_self(&self, owner: &str) -> String {
        self.team_of(owner).unwrap_or(owner).to_string()
    }
    /// Two players fight together: allied, or on one map team. PROVISIONAL: the original asks the alliance table only; a lobby team
    /// starts allied, so the two differ only for a map team whose members broke their alliance.
    fn together(&self, a: &str, b: &str) -> bool {
        a == b || self.allied(a, b) || self.team_or_self(a) == self.team_or_self(b)
    }
    /// The players' ships: fleet ships (lifeboats never count) of a player, not of no owner ('NO PLAYER': a neutral ship fights
    /// nobody, as the original's neutral side is everyone's ally).
    fn players_ship(u: &Unit) -> bool {
        u.is_fleet_ship() && !(u.owner.trim().is_empty() || u.owner.trim().eq_ignore_ascii_case("NO PLAYER"))
    }
    /// The owners of the players' ships afloat, sorted.
    fn alive_owners(w: &[Unit]) -> Vec<String> {
        Self::owners(w.iter().filter(|u| u.alive))
    }
    /// The owners of the players' ships, sunk or not, sorted: the players in the battle.
    fn owners<'a>(w: impl Iterator<Item = &'a Unit>) -> Vec<String> {
        let mut o: Vec<String> = w.filter(|u| Self::players_ship(u)).map(|u| u.owner.to_string()).collect();
        o.sort();
        o.dedup();
        o
    }
    /// Every player the battle knows: the map teams' and every ship's owner, sunk or not, sorted.
    fn all_owners(&self, w: &[Unit]) -> Vec<String> {
        let mut o: Vec<String> = self.teams.values().flatten().map(ToString::to_string).chain(Self::owners(w.iter())).collect();
        o.sort();
        o.dedup();
        o
    }
    /// Every two owners with ships afloat fight together.
    fn survivors_together(&self, w: &[Unit]) -> bool {
        let alive = Self::alive_owners(w);
        alive.iter().all(|a| alive.iter().all(|b| self.together(a, b)))
    }
    /// The winners when no team is named (#720): the owners with ships afloat when every two of them fight together, plus every
    /// player that fights with one of them (sunk or not: retail Border Dispute read VICTORY! for a sunk human whose allies cleared
    /// the field). Survivors hostile to each other, or none at all, give no winner: everybody loses.
    fn survivors_win(&self, w: &[Unit]) -> Vec<String> {
        let alive = Self::alive_owners(w);
        if alive.is_empty() || !self.survivors_together(w) {
            return vec![];
        }
        self.all_owners(w).into_iter().filter(|o| alive.iter().any(|a| self.together(a, o))).collect()
    }
    /// The teams of the ships afloat, mutual allies counted as one.
    fn alive_teams(&self, w: &[Unit]) -> Vec<String> {
        let alive = Self::alive_owners(w);
        let mut names: Vec<String> = alive.iter().map(|o| self.team_or_self(o)).collect();
        for (i, j) in (0..alive.len()).flat_map(|i| (0..alive.len()).map(move |j| (i, j))) {
            if names[i] != names[j] && self.allied(&alive[i], &alive[j]) {
                let (keep, drop) = (names[i].clone(), names[j].clone());
                names.iter_mut().filter(|n| **n == drop).for_each(|n| n.clone_from(&keep));
            }
        }
        names.sort();
        names.dedup();
        names
    }

    /// The end conditions: the human players' ships, every ship, a team's ships, and whether the game is complete.
    pub(in crate::rules) fn end_cond(&self, t: RuleType, c: &Value, w: &[Unit]) -> bool {
        let afloat = |keep: &dyn Fn(&Unit) -> bool| w.iter().any(|u| u.alive && Self::players_ship(u) && keep(u));
        // A battle with one player only (a test or dev run) never completes; map players nobody plays have no ships and do not count.
        let players = Self::owners(w.iter()).len();
        match t {
            T::NoHumanControlledShipsRemain => !afloat(&|u| self.humans.iter().any(|h| *h == *u.owner)),
            T::NoTeamHasShips => !afloat(&|_| true),
            // A team the map does not list has no ships, so the condition holds, as in the original.
            T::TeamXHasNoShips => !afloat(&|u| self.in_team(s(c, "Team Name"), &u.owner)),
            // Every owner with ships fights with every other one, or no human player has a ship (#720).
            T::SkirmishGameComplete => players >= 2 && (self.survivors_together(w) || !afloat(&|u| self.humans.iter().any(|h| *h == *u.owner))),
            // Exactly one team (allies counted as one) still has ships.
            T::TeamGameComplete => players >= 2 && self.alive_teams(w).len() == 1,
            _ => false,
        }
    }

    /// The winners an end rule names: a team's players (sunk or not), every player but a losing team's, the survivors, the human
    /// players with everyone who fights with them, or nobody.
    fn winners(&self, kind: &EndKind, w: &[Unit]) -> Vec<String> {
        let mut out: Vec<String> = match kind {
            EndKind::Nobody => vec![],
            EndKind::Unnamed if self.mission => vec![],
            EndKind::Winner | EndKind::Unnamed => self.survivors_win(w),
            EndKind::Team(team) => self.teams.get(team.as_str()).into_iter().flatten().map(ToString::to_string).collect(),
            EndKind::Loser(team) => self.all_owners(w).into_iter().filter(|o| !self.in_team(team, o)).collect(),
            EndKind::Human => {
                let humans: Vec<String> = self.humans.iter().map(ToString::to_string).collect();
                self.all_owners(w).into_iter().chain(humans.iter().cloned()).filter(|o| humans.iter().any(|h| self.together(h, o))).collect()
            }
        };
        out.sort();
        out.dedup();
        out
    }

    /// At the end of a step: an end rule that fired in it ends the battle with its winners, once.
    pub(in crate::rules) fn seal_end(&mut self, w: &[Unit]) {
        let Some(end) = self.end.as_ref().filter(|_| self.ended.is_none()) else { return };
        let winners = self.winners(&end.kind, w);
        info!("t={:.1} the rules ended the battle: winners {winners:?}", self.time);
        self.ended = Some(Ended {
            winners,
            winner_message: end.winner_message.clone(),
            loser_message: end.loser_message.clone(),
            summary: !end.hide_summary,
            next_level: end.kind == EndKind::Human,
        });
    }
}

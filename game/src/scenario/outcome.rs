//! Battle outcome: the end rules' pass, the end message and the end line.
use super::*;

#[derive(Resource, PartialEq, Clone, Copy, Debug)]
pub enum Outcome {
    Playing,
    Victory,
    Defeat,
}

/// The end message (string id) of the map rule that decided the battle, for the Game Summary; none: the default VICTORY/DEFEAT.
#[derive(Resource, Default)]
pub struct EndMessage(pub Option<String>);

/// Whether the end rule that fired shows the Game Summary ('End Game' `Show Stats Screen`); without it the battle goes on to the next
/// mission or the main menu once the end line has shown (`menu::summary_on_end`).
#[derive(Resource)]
pub struct EndSummary(pub bool);
impl Default for EndSummary {
    fn default() -> Self {
        EndSummary(true)
    }
}

/// The string id of the line the battlefield shows while a decided skirmish winds down (retail: "Game Lost!  Exiting..." under the
/// camera's centre; the battle plays on under it until the Game Summary opens).
#[derive(Resource, Default)]
pub struct EndLine(pub Option<String>);

/// Seconds the end line shows before the Game Summary opens (10 s after the end rule fires; the
/// rules run once a second, and a 1 frame/s recording saw about 13 s from the sinking).
pub const END_LINE_SECS: f32 = 10.0;

/// The battlefield's game-over line: the firing rule's own message for the human's side, else
/// "Game Won!" when the human is among the winners and "Game Lost!" otherwise. (Border Dispute's no-human-ships rule names "Game
/// Lost" for winners and losers alike, which is why that line showed under a VICTORY! summary.)
pub(super) fn end_line_id(outcome: Outcome, message: Option<&str>) -> Option<String> {
    (outcome != Outcome::Playing).then(|| message.map_or_else(|| format!("IDGS_TPINGAMEMESSAGE_GAME_{}", if outcome == Outcome::Victory { "WON" } else { "LOST" }), str::to_string))
}

/// A battle starts undecided: no outcome, no end message and no end line. The end line and message of the last battle stay in their
/// resources until something replaces them, and a map with end rules writes them only once it is decided, so without this the last
/// battle's "Game Won!  Exiting..." showed over the next one.
pub fn start_undecided(commands: &mut Commands) {
    commands.insert_resource(Outcome::Playing);
    commands.insert_resource(EndMessage::default());
    commands.insert_resource(EndLine::default());
    commands.insert_resource(EndSummary::default());
}

/// How often the original tests the battle's end rules: a pass runs once the game clock is more than this many seconds past the last pass.
pub const RULE_PASS_SECS: f32 = 1.0;

/// The rule-pass timer of one battle (game seconds since it began, and the clock at the last pass; the first pass is the first
/// frame more than a second in. PROVISIONAL: the original's starting value of the last-pass time was not read).
#[derive(Default)]
pub struct RulePass {
    clock: f32,
    last: f32,
}
impl RulePass {
    /// Advances the clock by `dt`; true when the rules are tested this frame.
    pub fn due(&mut self, dt: f32) -> bool {
        self.clock += dt;
        let due = self.clock - self.last > RULE_PASS_SECS;
        if due {
            self.last = self.clock;
        }
        due
    }
}

/// The battle's end, tested once a second of game time as the original does, so a battle ends up to a second after the cause.
/// A battle with a script ends when its end rules do (`rules::Ended`: the winners and messages of the rule that fired, the same on
/// every machine of a match, #720); each machine shows its own player's result. Without a script (the test arena) the battle is the
/// local player's: lost with its command ship, won when no ship hostile to it floats.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub fn outcome(
    time: Res<Time>,
    fresh: Query<(), Added<Scenario>>,
    (mut pass, mut seen_enemy): (Local<RulePass>, Local<bool>),
    (mut out, mut message, mut line, mut summary): (ResMut<Outcome>, ResMut<EndMessage>, ResMut<EndLine>, ResMut<EndSummary>),
    mut cfg: ResMut<Config>,
    player: Query<(&Health, &crate::commands::Commander)>,
    ships: Query<(&Health, &Ship), (Without<crate::commands::Commander>, Without<crate::lifeboats::Lifeboat>)>,
    script: Option<Res<crate::rules::BattleScript>>,
    players: Option<Res<crate::commands::Players>>,
    table: crate::alliance::Hostility,
) {
    // A decided battle stays decided (the end flow despawns ships, which must not turn a victory into a defeat).
    if *out != Outcome::Playing {
        return;
    }
    if !fresh.is_empty() {
        *pass = RulePass::default();
        *seen_enemy = false;
    }
    // The side this machine plays: the battle is decided once for everybody, and each machine shows its own player's result (#720).
    let mine = players.as_deref().map_or(Side::Player, crate::commands::Players::local_side);
    let enemies = || ships.iter().filter(|(_, s)| !table.allied(mine, s.side)).map(|(h, _)| h);
    *seen_enemy |= script.is_none() && enemies().next().is_some();
    if !pass.due(time.delta_secs()) {
        return;
    }
    if let Some(script) = &script {
        let Some(ended) = &script.script.ended else { return };
        let (won, end_message) = ended.for_player(&table.owner(mine));
        info!("battle decided: winners {:?}", ended.winners);
        summary.0 = ended.summary;
        decide(if won { Outcome::Victory } else { Outcome::Defeat }, end_message, &mut out, &mut message, &mut line, &mut cfg);
        return;
    }
    let me = players.as_deref().map_or_else(crate::commands::PlayerId::default, |p| p.local);
    let new = if player.iter().find(|(_, c)| c.0 == me).is_none_or(|(h, _)| h.destroyed) {
        Outcome::Defeat
    } else if *seen_enemy && enemies().all(|h| h.destroyed) {
        Outcome::Victory
    } else {
        Outcome::Playing
    };
    decide(new, None, &mut out, &mut message, &mut line, &mut cfg);
}

/// Records the battle's outcome: the one end path of a decided battle (`outcome`'s pass, and the developer console's `win` / `lose`).
/// Logs the first decision, stamps the frame the Game Summary countdown starts from, and sets the end line and end message.
pub fn decide(new: Outcome, end_message: Option<String>, out: &mut Outcome, message: &mut EndMessage, line: &mut EndLine, cfg: &mut Config) {
    if new != *out && new != Outcome::Playing {
        info!("{}", if new == Outcome::Victory { "VICTORY" } else { "DEFEAT" });
        cfg.ended = Some(cfg.frame);
    }
    *out = new;
    line.0 = end_line_id(new, end_message.as_deref());
    message.0 = end_message;
}

/// The developer console's `win` / `lose` in a battle without a script (the test arena): ends a still-undecided battle as a victory or defeat for the
/// human side through [`decide`]. A decided battle stays decided; returns whether it ended the battle.
pub fn force_outcome(world: &mut World, won: bool) -> bool {
    if !(world.contains_resource::<Outcome>() && world.contains_resource::<EndMessage>() && world.contains_resource::<EndLine>() && world.contains_resource::<Config>()) {
        return false;
    }
    let mut state = bevy::ecs::system::SystemState::<(ResMut<Outcome>, ResMut<EndMessage>, ResMut<EndLine>, ResMut<Config>)>::new(world);
    let Ok((mut out, mut message, mut line, mut cfg)) = state.get_mut(world) else { return false };
    if *out != Outcome::Playing {
        return false;
    }
    decide(if won { Outcome::Victory } else { Outcome::Defeat }, None, &mut out, &mut message, &mut line, &mut cfg);
    true
}

//! AI boarding of boardable bases.
use super::*;

/// Chance per tick (0.033 s) that a computer captain fires its harpoons at its target, and that a grappled one sends its
/// boarders; boarding also needs an attacking strength above `AI_MIN_ATTACK` (docs/re/boarding.md §5).
const AI_HARPOON_CHANCE: f32 = 0.05;
pub(super) const AI_BOARD_CHANCE: f32 = 0.2;
pub(super) const AI_MIN_ATTACK: i32 = 10;
/// The original's grapple-and-board routine, run by every AI-steered ship (not the player's command ship) against its current
/// target: with a free harpoon whose arc covers the target in harpoon range it fires at a 5 % chance per tick; once the grapple holds (or, at a
/// base, a boarding point is in reach) it boards at 20 % per tick if its boarding party is strong enough. It skips the harpoon (no
/// roll) while a friendly ship or scenery is on the line to the target (line_of_fire.rs). PROVISIONAL: only a ship its target has fired
/// at grapples (a retail Barque left an idle target alone and grappled ~17 s after being attacked).
#[expect(clippy::type_complexity, reason = "Bevy query filters spelled out where they are used")]
pub(super) fn ai_boarding(
    time: Res<Time>,
    lib: Res<Library>,
    (mut rng, spawn_order): (ResMut<SimRng>, Query<&crate::scenario::SpawnIndex>),
    mut commands: Commands,
    (mut sfx, mut shoot): (MessageWriter<Sfx>, MessageWriter<crate::combat::Shoot>),
    boarders: Boarders,
    mut msg: MessageWriter<BoardMsg>,
    ships: Query<
        (Entity, &Ship, &Transform, &Health, Option<&crate::combat::GunStates>, &Boardable, Option<&MissionShip>, Option<&crate::ship::FleetPilot>),
        Without<crate::commands::Commander>,
    >,
    bases: Query<Entity, With<MissionBase>>,
    targets: Query<(&Transform, &Ship, Option<&Drift>)>,
    all_ships: Query<(Entity, &Transform, &Ship)>,
    scenery: Query<(Entity, &crate::collision::Obstacle, Option<&Visibility>, Has<crate::combat::Asteroid>), (Without<Ship>, Without<crate::combat::GunPart>)>,
    (mut fired, mut attacked, captains, mut start): (
        MessageReader<crate::combat::Fired>,
        Local<std::collections::HashSet<(Entity, Entity)>>,
        Query<&crate::ship::TargetSlot>,
        crate::scenario::BattleStart,
    ),
) {
    if start.is_new() {
        attacked.clear();
    }
    attacked.extend(fired.read().filter_map(|f| f.target.map(|t| (f.shooter, t))));
    let dt = time.delta_secs();
    // In spawn order: every captain rolls from the battle generator.
    for (e, ship, tf, health, guns, own, ms, pilot) in crate::scenario::in_spawn_order(&spawn_order, ships, |t| t.0) {
        if ms.is_some_and(|m| m.stance == crate::rules::Stance::Dummy || m.hold_fire) || pilot.is_some_and(|p| p.hold_fire) {
            continue;
        }
        // The captain's target slot only (an explicit fleet order, else its own pick; ship::TargetSlot): an empty slot never grapples
        // (#699).
        let target = captains.get(e).ok().and_then(crate::ship::TargetSlot::target);
        let strong = own.strength.attack > AI_MIN_ATTACK;
        if let Some(t) = target.filter(|t| boarders.hostile(e, *t))
            && let Ok((ttf, tship, tdrift)) = targets.get(t)
        {
            if attacked.contains(&(t, e))
                && boarders.can_grapple(e)
                && !boarders.grappling(e, t)
                && harpoon_bears(&lib, ship, health, guns, tf, ttf.translation)
                && !boarders.line_blocked(e, ttf.translation, t, &all_ships, &scenery)
                && rng.f() < per_tick(AI_HARPOON_CHANCE, dt)
            {
                let tvel = velocity(&(ttf, Some(tship), tdrift));
                // `harpoon_bears` checked a mount covers the target, so this fires.
                fire_hook(&mut commands, &lib, (&mut shoot, &mut sfx), (e, ship, health, guns, tf), (t, ttf.translation, tvel));
            }
            if strong && boarders.can_board(e, t) && rng.f() < per_tick(AI_BOARD_CHANCE, dt) {
                msg.write(BoardMsg::Board { boarder: e, target: t });
            }
        }
        // PROVISIONAL: mission ships also board a boardable hostile base in reach without targeting it.
        if ms.is_some()
            && strong
            && let Some(t) = bases.iter().find(|t| boarders.can_board(e, *t))
            && rng.f() < per_tick(AI_BOARD_CHANCE, dt)
        {
            msg.write(BoardMsg::Board { boarder: e, target: t });
        }
    }
}

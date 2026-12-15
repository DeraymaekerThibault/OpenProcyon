//! `--script commands` (`tools/battle_check.py --replay`): gives the player's ship a fixed list of orders through `commands::Orders`,
//! as the keys and clicks do, including one sent while the battle is paused, so a recording of the run has something to replay.
//! Every human whose orders come from this machine gets the same list, each order sent as that player (#369 phase 2 E): in a lobby
//! with two humans, the second's orders are the script's, as a peer's would arrive; in a replay with `--as-player N`, only N's.
//! Step 22 presses another player's alliance icon (#369 phase 3 D): two humans pressing each other's ally on a free-for-all
//! map; on a team map the press is dropped. The last sets off bank 0's shells (none with the retail weapons).
use crate::commands::{Commander, Engine, Kind, Orders, PlayerId, Players, Replay};
use crate::interpolate::{Interp, tick_pose};
use crate::{EngineOrder, Ship};
use bevy::prelude::*;

/// What the script does next, by game seconds since the battle loaded (paused steps count frames).
#[derive(Default)]
pub struct Progress {
    time: f32,
    step: usize,
    paused_frames: u32,
}

pub fn orders(
    cfg: Res<crate::Config>,
    loading: Option<Res<crate::loading::Loading>>,
    mut vtime: ResMut<Time<Virtual>>,
    commanders: Query<(Entity, &Commander, &Ship, &Transform, Option<&Interp>)>,
    ships: Query<(Entity, &Ship, &crate::combat::Health, &Transform, Option<&Interp>)>,
    (replay, players): (Option<Res<Replay>>, Option<Res<Players>>),
    mut orders: Orders,
    mut p: Local<Progress>,
) {
    if cfg.script != Some(super::Script::Commands) || loading.is_some() {
        return;
    }
    // In player order, so the orders go out (and are recorded) in one order on every run.
    let mut live: Vec<_> = commanders.iter().filter(|c| replay.as_deref().is_none_or(|r| r.takes_live(c.1.0))).collect();
    live.sort_by_key(|c| c.1.0);
    if live.is_empty() {
        return;
    }
    p.time += vtime.delta_secs();
    let due = |t: f32| p.time >= t;
    // The step's clock and pause actions, once a frame; then the step's order for each live command ship.
    let at_time = [1.0, 4.0, 8.0, 0.0, 0.0, 14.0, 20.0, 26.0, 32.0, 36.0, 38.0, 44.0, 48.0, 52.0, 54.0, 58.0, 60.0, 64.0, 68.0, 70.0, 71.0, 76.0, 78.0, 80.0];
    // In a match the battle does not pause (#369 phase 3 F): the paused steps' orders go out on running frames and land on a tick.
    let pausable = crate::gametime::pausable(players.as_deref());
    match p.step {
        2 if due(at_time[2]) && pausable => vtime.pause(),
        2 if due(at_time[2]) => {}
        3 => {
            p.paused_frames += 1;
            if p.paused_frames < 3 {
                return;
            }
        }
        4 => {
            p.paused_frames += 1;
            if p.paused_frames < 6 {
                return;
            }
            if pausable {
                vtime.unpause();
            }
        }
        n if n < at_time.len() && due(at_time[n]) => {}
        _ => return,
    }
    for &(me, commander, mine, tf, interp) in &live {
        let order = if p.step == 22 {
            other_player(players.as_deref(), commander.0).map(|with| Kind::Alliance { with })
        } else {
            // The tick's poses, not the drawn ones: those depend on where the frame falls between ticks, so an order built from them
            // would differ between a run and its replay with `--as-player` (#792).
            let at = tick_pose(tf, interp);
            let enemy = ships
                .iter()
                .filter(|(_, s, h, ..)| s.side != mine.side && !h.destroyed)
                .map(|(e, _, _, tf, interp)| (e, tick_pose(tf, interp).translation.distance_squared(at.translation)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(e, _)| e);
            order(p.step, me, &at, enemy)
        };
        if let Some(order) = order {
            info!("--script commands: step {} player {} {order:?}", p.step, commander.0.0);
            orders.send_as(commander.0, order);
        }
    }
    p.step += 1;
}

/// The first player in the players table other than `me` (none alone): with two humans, each presses the other's icon.
fn other_player(players: Option<&Players>, me: PlayerId) -> Option<PlayerId> {
    players?.list.keys().copied().find(|id| *id != me)
}

/// Step `step`'s order for the command ship `me` at the tick pose `at`, `enemy` the nearest enemy (none for the steps that only
/// pause or resume).
fn order(step: usize, me: Entity, at: &Transform, enemy: Option<Entity>) -> Option<Kind> {
    match step {
        0 => Some(Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) }),
        1 => Some(Kind::Target { ship: me, target: enemy, spot: Some(Vec3::ZERO) }),
        3 => Some(Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Emergency) }),
        5 => Some(Kind::Engine { ship: me, engine: Engine::Slower }),
        6 => Some(Kind::Engine { ship: me, engine: Engine::Faster }),
        7 => Some(Kind::Target { ship: me, target: None, spot: None }),
        8 => Some(Kind::Target { ship: me, target: enemy, spot: None }),
        9 => Some(Kind::Move { ship: me, to: at.translation + at.forward() * 300.0, append: false }),
        10 => Some(Kind::Move { ship: me, to: at.translation + at.right() * 300.0, append: true }),
        11 => Some(Kind::Cancel { ship: me }),
        12 => Some(Kind::Hold { ship: me, on: true }),
        13 => Some(Kind::Hold { ship: me, on: false }),
        14 => Some(Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) }),
        15 => Some(Kind::Stop { ship: me }),
        16 => Some(Kind::Formation { formation: crate::ship::Formation::Diamond, hold: true }),
        17 | 18 => Some(Kind::CeaseFire),
        19 => Some(Kind::Target { ship: me, target: enemy, spot: None }),
        20 => Some(Kind::FleetAttack),
        21 => Some(Kind::PanicFire { ship: me }),
        // A click that sets off a bank's shells (#257, an engine extension): with the retail weapons there are none, so it only travels the
        // order path (recording, replay, a match's exchange).
        23 => Some(Kind::Detonate { ship: me, bank: 0 }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Outbox;
    use crate::fixed_tests::{frame_micros, interpolated_ship};

    /// #792: the replay with `--as-player 1` desynced because the script's move order was built from the drawn pose, which
    /// depends on where the frame falls between ticks (and a replay's overstep is not the recording's). Run on frames of half a
    /// tick, so every other frame is drawn half-way, the script's move orders still come from the tick's pose.
    #[test]
    fn the_scripts_orders_come_from_the_tick_pose_not_the_drawn_one() {
        let (mut app, e) = interpolated_ship();
        app.insert_resource(crate::Config { script: Some(crate::smoke::Script::Commands), ..default() }).init_resource::<Outbox>().add_systems(Update, orders);
        app.world_mut().entity_mut(e).insert(Commander(PlayerId(0)));
        let mut moves = 0;
        for _ in 0..2600 {
            frame_micros(&mut app, 16_500);
            let sent = std::mem::take(&mut app.world_mut().resource_mut::<Outbox>().0);
            let drawn = *app.world().get::<Transform>(e).unwrap();
            let tick = tick_pose(&drawn, app.world().get::<Interp>(e));
            for c in sent {
                let Kind::Move { to, append, .. } = c.kind else { continue };
                assert_ne!(drawn.translation, tick.translation, "the order must fall on a frame drawn between ticks for this test to mean anything");
                let side = if append { tick.right() } else { tick.forward() };
                assert_eq!(to, tick.translation + side * 300.0);
                moves += 1;
            }
        }
        assert_eq!(moves, 2, "steps 9 and 10");
    }
}

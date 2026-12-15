//! `--script commands` (`tools/battle_check.py --replay`): gives the player's ship a fixed list of orders through `commands::Orders`,
//! as the keys and clicks do, including one sent while the battle is paused, so a recording of the run has something to replay.
//! Every human whose orders come from this machine gets the same list, each order sent as that player (#369 phase 2 E): in a lobby
//! with two humans, the second's orders are the script's, as a peer's would arrive; in a replay with `--as-player N`, only N's.
//! The last step presses another player's alliance icon (#369 phase 3 D): two humans pressing each other's ally on a free-for-all
//! map; on a team map the press is dropped.
use crate::commands::{Commander, Engine, Kind, Orders, PlayerId, Players, Replay};
use crate::interpolate::Interp;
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
    let at_time = [1.0, 4.0, 8.0, 0.0, 0.0, 14.0, 20.0, 26.0, 32.0, 36.0, 38.0, 44.0, 48.0, 52.0, 54.0, 58.0, 60.0, 64.0, 68.0, 70.0, 71.0, 76.0, 78.0];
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
            let at = sim_pose(tf, interp);
            let enemy = ships
                .iter()
                .filter(|(_, s, h, ..)| s.side != mine.side && !h.destroyed)
                .map(|(e, _, _, tf, interp)| (e, sim_pose(tf, interp).translation.distance_squared(at.translation)))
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

/// A ship's pose on the battle tick, not the one drawn between ticks (`interpolate`): the drawn pose depends on how the frames
/// fall between ticks, so an order built from it would differ between a run and its replay with `--as-player` (#792).
fn sim_pose(tf: &Transform, interp: Option<&Interp>) -> Transform {
    interp.map_or(*tf, |i| i.sim_pose(tf))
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
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixed_tests::{frame, frame_micros, interpolated_ship, moving_ship};

    /// #792: the replay with `--as-player 1` desynced because the script's move order was built from the drawn pose, which
    /// depends on where the frame falls between ticks. Built from the tick's pose, it is the order a run without interpolation
    /// (or with other frame times) gives.
    #[test]
    fn the_scripts_orders_come_from_the_tick_pose_not_the_drawn_one() {
        let (mut drawn_app, e) = interpolated_ship();
        let (mut reference, r) = moving_ship();
        for app in [&mut drawn_app, &mut reference] {
            frame(app, 33);
            frame_micros(app, 16_500); // drawn half-way between two ticks
        }
        let drawn = *drawn_app.world().get::<Transform>(e).unwrap();
        let tick = *reference.world().get::<Transform>(r).unwrap();
        assert_ne!(drawn.translation, tick.translation, "the drawn pose must differ from the tick's for this test to mean anything");
        let at = sim_pose(&drawn, drawn_app.world().get::<Interp>(e));
        assert_eq!(at, tick);
        for (step, to) in [(9, tick.translation + tick.forward() * 300.0), (10, tick.translation + tick.right() * 300.0)] {
            assert_eq!(order(step, e, &at, None), Some(Kind::Move { ship: e, to, append: step == 10 }));
        }
    }
}

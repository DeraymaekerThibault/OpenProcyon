//! Harpoon range and bearing, the grapple flight and the winch that reels hulls together.
use super::*;
use crate::EngineOrder;
use bevy::math::ops;

/// Boarder and target must be this close (hull surface to hull surface) and this slow relative to each other.
pub(super) const SHIP_RANGE: f32 = 10.0;
const SHIP_SPEED: f32 = 4.5;
/// Boarder to a base's boarding point, and the boarder's own speed.
const BASE_RANGE: f32 = 15.0;
const BASE_SPEED: f32 = 2.0;
/// A fired harpoon whose shell was never seen in flight (its bullet is missing from the data) is given up after this many seconds.
const HOOK_UNSEEN: f32 = 1.0;
/// A grapple snaps when the ships' centres get this much further apart than when the hook bit.
const GRAPPLE_SLACK: f32 = 2.0;
/// Line shortened per tick (0.033 s) while a boarding is registered on the grapple and the line is reeled in.
const REEL_PER_TICK: f32 = 0.1;
/// The centre distance the reeling stops at.
pub(super) const REEL_MIN: f32 = 12.0;

/// The lines between ships, for views to draw (the original's Rope effect): world end points and how much longer than the gap the
/// line is (its slack).
#[derive(Resource, Default)]
pub struct Ropes(pub Vec<(Vec3, Vec3, f32)>);

/// A grapple's line runs from the firing gun's mount: to the harpoon while it flies, then to the point where it bit the target, slack
/// by how much the centres closed since; tows run taut from the tower's stern tow point to the towee's bow.
/// A line is drawn only while the player's view shows both its ends (docs/re/visibility.md section 5).
pub(super) fn ropes(
    mut out: ResMut<Ropes>,
    lib: Res<Library>,
    mission: Option<Res<BattleScript>>,
    tows: Option<Res<crate::docking::Tows>>,
    sensors: Option<Res<crate::environment::Sensors>>,
    hooks: Query<(Entity, &Grapple)>,
    shells: Query<(&crate::combat::Tether, &Transform)>,
    ships: Query<(&Ship, &Transform)>,
) {
    out.0.clear();
    let shown = |a: Entity, b: Entity| sensors.as_deref().is_none_or(|s| s.player_sees_both(a, b, mission.as_deref()));
    for (h, g) in &hooks {
        let (Ok((_, tf)), Ok((_, ttf))) = (ships.get(g.grappler), ships.get(g.target)) else { continue };
        if !shown(g.grappler, g.target) {
            continue;
        }
        let from = tf.transform_point(g.muzzle);
        match g.bite {
            // In flight the line runs taut from the gun to the harpoon.
            None => {
                if let Some((_, stf)) = shells.iter().find(|(t, _)| t.0 == h) {
                    out.0.push((from, stf.translation, 0.0));
                }
            }
            Some(at) => out.0.push((from, ttf.transform_point(at), (g.length - tf.translation.distance(ttf.translation)).max(0.0))),
        }
    }
    for &(tower, towee) in tows.as_deref().map_or(&[][..], |t| &t.0[..]) {
        if let (Ok((a, ta, ..)), Ok((b, tb, ..))) = (ships.get(tower), ships.get(towee))
            && shown(tower, towee)
        {
            out.0.push((ta.transform_point(lib.classes[a.class].tow_points[0]), tb.transform_point(lib.classes[b.class].tow_points[1]), 0.0));
        }
    }
}

pub(super) type Body<'a> = (&'a Transform, Option<&'a Ship>, Option<&'a Drift>);
pub(super) fn velocity(b: &Body) -> Vec3 {
    let (tf, ship, drift) = *b;
    ship.map_or(Vec3::ZERO, |s| tf.rotation * Vec3::NEG_Z * s.speed) + drift.map_or(Vec3::ZERO, |d| d.0)
}
pub(super) fn radius(lib: &Library, ship: Option<&Ship>) -> f32 {
    ship.map_or(0.0, |s| lib.classes[s.class].radius)
}
/// Ship targets need the hulls' surfaces close and nearly co-moving; a base needs a boarding point near the boarder's
/// hull and the boarder nearly stopped.
pub(super) fn in_range(lib: &Library, boarder: &Body, target: &Body, target_points: &[Vec3]) -> bool {
    let (rb, vb) = (radius(lib, boarder.1), velocity(boarder));
    if target.1.is_some() {
        let surface = boarder.0.translation.distance(target.0.translation) - rb - radius(lib, target.1);
        surface < SHIP_RANGE && (vb - velocity(target)).length() < SHIP_SPEED
    } else {
        target_points.iter().any(|p| boarder.0.translation.distance(target.0.transform_point(*p)) - rb < BASE_RANGE) && vb.length() < BASE_SPEED
    }
}
/// Whether gun `gun` is a harpoon gun, which grapples: it has a second bullet (`BulletTypeName_Secondary`, the grappling harpoon
/// that carries the line). Every retail gun with one is a harpoon gun, and every harpoon gun has one.
pub(crate) fn fires_harpoon(lib: &Library, gun: &str) -> bool {
    lib.guns.get(gun).is_some_and(|g| g.secondary.is_some())
}
/// The ship's live harpoon mounts (a gun whose section still stands) with the gun fitted there.
fn harpoons<'a>(lib: &'a Library, ship: &Ship, health: &'a Health, guns: Option<&'a crate::combat::GunStates>) -> impl Iterator<Item = (&'a crate::data::Mount, &'a str)> {
    lib.classes[ship.class]
        .mounts
        .iter()
        .enumerate()
        .map(move |(i, m)| (m, guns.map_or(m.gun.as_str(), |g| g.gun(i))))
        .filter(|(m, gun)| fires_harpoon(lib, gun) && m.parent.is_none_or(|p| health.sections[p] > 0.0))
}
/// How many grapples the ship may hold: every gun bank whose first working gun (the first of its mounts whose section still stands)
/// fires the grappling harpoon adds all its guns, working or not.
pub(super) fn grapple_limit(lib: &Library, ship: &Ship, health: &Health, guns: Option<&crate::combat::GunStates>) -> usize {
    let mounts = &lib.classes[ship.class].mounts;
    bank_limit(mounts.iter().enumerate().map(|(i, m)| (m.bank, m.parent.is_none_or(|p| health.sections[p] > 0.0), fires_harpoon(lib, guns.map_or(m.gun.as_str(), |g| g.gun(i))))))
}
/// `grapple_limit` over (bank, working, fires the harpoon) per gun, in mount order.
pub(super) fn bank_limit(guns: impl Iterator<Item = (usize, bool, bool)>) -> usize {
    let guns: Vec<_> = guns.collect();
    let mut banks: Vec<usize> = guns.iter().map(|g| g.0).collect();
    banks.sort_unstable();
    banks.dedup();
    banks.into_iter().map(|b| guns.iter().filter(|g| g.0 == b).collect::<Vec<_>>()).filter(|bank| bank.iter().find(|g| g.1).is_some_and(|g| g.2)).map(|bank| bank.len()).sum()
}
pub(super) fn has_harpoon(lib: &Library, ship: &Ship, health: &Health, guns: Option<&crate::combat::GunStates>) -> bool {
    harpoons(lib, ship, health, guns).next().is_some()
}
/// A live harpoon mount whose horizontal arc covers `at` (world point) within the gun's LongRange from the ship's centre.
/// PROVISIONAL range rule, chosen to match the retail runs (docs/re/boarding.md §5).
pub(super) fn harpoon_bears(lib: &Library, ship: &Ship, health: &Health, guns: Option<&crate::combat::GunStates>, tf: &Transform, at: Vec3) -> bool {
    harpoons(lib, ship, health, guns).any(|(m, gun)| {
        let local = (tf.rotation * m.rot).inverse() * (at - tf.transform_point(m.pos));
        crate::geom::arc_covers(local, m.arc) && tf.translation.distance(at) <= lib.guns[gun].range[1]
    })
}

pub(super) fn cancel_grapple_order(keys: Res<ButtonInput<KeyCode>>, mut orders: crate::commands::Orders, player: Query<Entity, With<PlayerShip>>) {
    if keys.just_pressed(KeyCode::Backspace) {
        for e in &player {
            orders.send(crate::commands::Kind::DropGrapple { ship: e });
        }
    }
}

/// The Grapple order: close to harpoon reach (a harpoon gun's LongRange from the ship's centre), stop, fire the grappling harpoon; the
/// grapple is made if it hits.
pub(super) fn grapple_orders(
    mut commands: Commands,
    lib: Res<Library>,
    (mut sfx, mut shoot): (MessageWriter<Sfx>, MessageWriter<crate::combat::Shoot>),
    mut orders: Query<(Entity, &GrappleOrder, &crate::helm::Order, &mut Ship, &Transform, &Health, Option<&crate::combat::GunStates>)>,
    others: Query<(&Transform, &Ship, &Health, Option<&Drift>), Without<GrappleOrder>>,
) {
    for (e, order, slot, mut ship, tf, health, guns) in &mut orders {
        if *slot != crate::helm::Order::Grapple(order.0) {
            // A new order ended the grapple order (#288): no harpoon is fired.
            commands.entity(e).remove::<GrappleOrder>();
            continue;
        }
        let Ok((ttf, tship, thealth, tdrift)) = others.get(order.0) else {
            commands.entity(e).remove::<GrappleOrder>();
            continue;
        };
        if health.destroyed || thealth.destroyed {
            commands.entity(e).remove::<GrappleOrder>();
            continue;
        }
        let reach = harpoons(&lib, &ship, health, guns).filter_map(|(_, gun)| lib.guns.get(gun).map(|g| g.range[1])).reduce(f32::max);
        let Some(reach) = reach else {
            warn!("grapple: {e} has no harpoon gun it can fire; the Grapple order is dropped");
            commands.entity(e).remove::<GrappleOrder>();
            continue;
        };
        // PROVISIONAL: the order closes to its harpoons' LongRange, hull surface to hull surface (big hulls cannot bring their
        // centres within it), then brings a harpoon to bear and fires.
        let surface = tf.translation.distance(ttf.translation) - lib.classes[ship.class].radius - lib.classes[tship.class].radius;
        if surface > reach {
            crate::helm::steer_to(&mut ship, tf.translation, ttf.translation, EngineOrder::Full);
            continue;
        }
        let tvel = velocity(&(ttf, Some(tship), tdrift));
        if fire_hook(&mut commands, &lib, (&mut shoot, &mut sfx), (e, &ship, health, guns, tf), (order.0, ttf.translation, tvel)) {
            crate::helm::halt(&mut ship);
            commands.entity(e).remove::<GrappleOrder>();
        } else if let Some(heading) = bearing_heading(&lib, &ship, health, guns, tf.translation, ttf.translation) {
            // No harpoon covers the target (they face the beam or the stern): turn slowly until the nearest one does.
            let ahead = tf.translation + Vec3::new(-ops::sin(heading), 0.0, -ops::cos(heading)) * TURN_LEG;
            crate::helm::steer_to(&mut ship, tf.translation, ahead, EngineOrder::Slow);
        }
    }
}

/// How far ahead the Grapple order sets its waypoint while it turns a harpoon onto the target.
const TURN_LEG: f32 = 60.0;

/// The heading (radians, `Ship::heading`'s convention) that points the live harpoon mount needing the smallest turn at `at`; None
/// without a live harpoon mount.
fn bearing_heading(lib: &Library, ship: &Ship, health: &Health, guns: Option<&crate::combat::GunStates>, from: Vec3, at: Vec3) -> Option<f32> {
    let angle = |v: Vec3| ops::atan2(-v.x, -v.z);
    let wrap = |a: f32| (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let to_target = angle(at - from);
    harpoons(lib, ship, health, guns)
        .map(|(m, _)| wrap(to_target - angle(m.rot * Vec3::NEG_Z)))
        .min_by(|a, b| wrap(a - ship.heading).abs().total_cmp(&wrap(b - ship.heading).abs()))
}

/// Fires a grappling harpoon from the ship's first live harpoon mount whose arc covers the target: the gun's second bullet, led and
/// arced as its gunners aim, carrying the line (`combat::Tether`) of a new `Grapple` in flight. False (nothing fired) when no live
/// harpoon mount with a known gun bears. PROVISIONAL: the aim (no spread) and the mount pick.
pub(super) fn fire_hook(
    commands: &mut Commands,
    lib: &Library,
    (shoot, sfx): (&mut MessageWriter<crate::combat::Shoot>, &mut MessageWriter<Sfx>),
    (e, ship, health, guns, tf): (Entity, &Ship, &Health, Option<&crate::combat::GunStates>, &Transform),
    (target, at, target_velocity): (Entity, Vec3, Vec3),
) -> bool {
    let bears = |m: &crate::data::Mount| crate::geom::arc_covers((tf.rotation * m.rot).inverse() * (at - tf.transform_point(m.pos)), m.arc);
    let Some((m, g)) = harpoons(lib, ship, health, guns).filter(|(m, _)| bears(m)).find_map(|(m, gun)| lib.guns.get(gun).map(|g| (m, g))) else {
        return false;
    };
    let from = tf.transform_point(m.pos);
    let d = at - from;
    let band = g.range.iter().position(|r| d.length() <= *r).unwrap_or(2);
    let hook = commands.spawn(Grapple::fired(e, target, m.pos)).id();
    shoot.write(crate::combat::Shoot {
        bullet: g.secondary.clone().unwrap_or_else(|| g.bullet.clone()),
        from,
        vel: crate::combat::launch_at(g, d, target_velocity),
        side: ship.side,
        shooter: e,
        target: Some(target),
        gravity: g.shell_gravity(),
        aim: None,
        ricochet: g.ricochet[band],
        tether: Some(hook),
    });
    sfx.write(Sfx { name: "Weapon_GrapHarpoon_Fire".into(), at: Some(from), vol: 0.7, max: 600.0 });
    info!("grapple: {e} fires its harpoon at {target} ({:.1} away, target moving {:.1})", d.length(), target_velocity.length());
    true
}

/// Grappling harpoons in flight, in the mission tick. One that struck a hull bites there: the line's far end moves to the hit point
/// (fixed in the struck ship's frame) and the link is made, on the ship it hit. If that ship cannot be linked (the shooter itself, a
/// ship not hostile to it, or one it already holds) the line is let go. A harpoon that is gone without a hit (it expired, or struck land,
/// a rock or an animal) takes its line with it (PROVISIONAL: the original's miss is not read).
pub(super) fn hook_flight(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<AssetServer>>,
    mut voice: Local<crate::combat::Rng>,
    mut sfx: MessageWriter<Sfx>,
    mut struck: MessageReader<crate::combat::Tethered>,
    mut hooks: Query<(Entity, &mut Grapple)>,
    shells: Query<&crate::combat::Tether>,
    ships: Query<(&Transform, &Ship)>,
    (table, lib): (crate::alliance::Hostility, Res<Library>),
    local: Query<Entity, With<PlayerShip>>,
) {
    let dt = time.delta_secs();
    let bites: Vec<_> = struck.read().map(|t| (t.tether, t.victim, t.at)).collect();
    let mut held: Vec<(Entity, Entity)> = hooks.iter().filter(|(_, g)| g.holds()).map(|(_, g)| (g.grappler, g.target)).collect();
    for (h, mut g) in &mut hooks {
        if g.holds() {
            continue;
        }
        let e = g.grappler;
        let Ok((_, ship)) = ships.get(e) else {
            commands.entity(h).despawn();
            continue;
        };
        if let Some(&(_, victim, at)) = bites.iter().find(|b| b.0 == h) {
            let linkable = |v: &Ship| victim != e && !held.contains(&(e, victim)) && hostile_pair(&table, thing_party(&lib, Some(ship), None), thing_party(&lib, Some(v), None));
            let Some(vtf) = ships.get(victim).ok().filter(|(_, v)| linkable(v)).map(|(t, _)| *t) else {
                info!("grapple: {e}'s harpoon struck {victim}, which cannot be held; the line is let go");
                commands.entity(h).despawn();
                continue;
            };
            g.target = victim;
            g.bite = Some(vtf.rotation.inverse() * (at - vtf.translation));
            held.push((e, victim));
            sfx.write(Sfx { name: "Weapon_GrapHarpoon_Impact_Wood".into(), at: Some(at), vol: 1.0, max: 600.0 });
            // Said only on the machine whose own command ship was hit, picked off a cosmetic generator (#699). The link is made only
            // with a hostile ship, so the shooter is always another owner's.
            if Some(victim) == local.single().ok() {
                say(&mut commands, assets.as_deref(), "grappled", voice.f());
            }
            info!("grapple: {e} holds {victim}");
            continue;
        }
        g.aloft += dt;
        if shells.iter().any(|t| t.0 == h) {
            g.seen = true;
        } else if g.seen || g.aloft > HOOK_UNSEEN {
            info!("grapple: {e}'s harpoon missed {} after {:.2} s", g.target, g.aloft);
            commands.entity(h).despawn();
        }
    }
}

/// The line length after reeling in for `dt` seconds: 0.1 less per tick of 0.033 s, not below `REEL_MIN`.
pub(super) fn reeled(distance: f32, dt: f32) -> f32 {
    (distance - REEL_PER_TICK * dt / crate::TICK_SECS).max(REEL_MIN)
}

/// A bitten grapple is a rope of the length the ships were apart when the hook bit (checked in play).
/// Each tick, if the centres are further apart than that, both hulls are moved toward each other along the line by the excess, split
/// by mass (the lighter one moves more), positions only. The line snaps when the centres were already `GRAPPLE_SLACK` further apart
/// than at the hit before that pull, which takes a relative speed of about 60 units/s. Once a boarding has been registered on the pair (even if it was dropped since) the
/// length is set to the centre distance less `REEL_PER_TICK`, down to `REEL_MIN`. A grapple on a destroyed or vanished ship is let go.
/// It also snaps when either ship's partner crosses to the other side of the hull it was grappled on.
/// It is also let go when the two players become allied (here: no longer hostile, as the boarding fight's own test reads it).
/// The break test and the reel-in are the mission tick (`winch_upkeep`); the pull itself is the link keeper's (`winch_pull`).
pub(super) fn winch_upkeep(
    mut commands: Commands,
    time: Res<Time>,
    mut sfx: MessageWriter<Sfx>,
    mut hooks: Query<(Entity, &mut Grapple)>,
    fighters: Query<(Entity, &Boarding)>,
    ships: Query<(&Transform, &Health), With<Ship>>,
    (table, lib): (crate::alliance::Hostility, Res<Library>),
    sides: Query<&Ship>,
) {
    let dt = time.delta_secs();
    for (hook, mut g) in &mut hooks {
        let e = g.grappler;
        if !g.holds() {
            continue;
        }
        let Ok([(atf, ha), (btf, hb)]) = ships.get_many([e, g.target]) else {
            commands.entity(hook).despawn();
            continue;
        };
        if ha.destroyed || hb.destroyed {
            commands.entity(hook).despawn();
            continue;
        }
        let who = |x: Entity| thing_party(&lib, sides.get(x).ok(), None);
        if let (Some(a), Some(b)) = (who(e), who(g.target))
            && !hostile_pair(&table, Some(a), Some(b))
        {
            info!("grapple: {e} lets go of {} (the players became allied)", g.target);
            commands.entity(hook).despawn();
            continue;
        }
        let axis = (btf.translation - atf.translation).with_y(0.0);
        let distance = axis.length();
        if g.span <= 0.0 {
            g.span = distance;
            g.length = distance;
            g.sides = [side_of(atf, btf.translation), side_of(btf, atf.translation)];
        }
        // The axis is the nearer of bow-stern and beam: the original's own pick rounds to an arbitrary one (docs/re/boarding.md §5).
        if distance > g.span + GRAPPLE_SLACK || crossed(atf, btf.translation, g.sides[0]) || crossed(btf, atf.translation, g.sides[1]) {
            info!("grapple: {e} loses {} (centres {distance:.1} apart, bit at {:.1})", g.target, g.span);
            sfx.write(Sfx { name: "rope_break_placeholder".into(), at: Some(atf.translation.lerp(btf.translation, 0.5)), vol: 1.0, max: 600.0 });
            commands.entity(hook).despawn();
            continue;
        }
        g.reeling |= fighters.iter().any(|(f, fight)| (f == e && fight.target == g.target) || (f == g.target && fight.target == e));
        if g.reeling && distance > REEL_MIN {
            g.length = reeled(distance, dt);
        }
    }
}

/// The link keeper's pull (step 7.1): a bitten grapple's hulls are moved toward each other by the excess over the rope's length, split by mass.
pub(super) fn winch_pull(lib: Res<Library>, hooks: Query<&Grapple>, mut ships: Query<(&Ship, &mut Transform)>) {
    for g in &hooks {
        if !g.holds() || g.span <= 0.0 {
            continue;
        }
        let Ok([(a, mut atf), (b, mut btf)]) = ships.get_many_mut([g.grappler, g.target]) else { continue };
        let axis = (btf.translation - atf.translation).with_y(0.0);
        let distance = axis.length();
        if distance > g.length && distance > 1e-3 {
            let (ma, mb) = (lib.classes[a.class].phys.mass, lib.classes[b.class].phys.mass);
            let pull = axis / distance * (distance - g.length);
            atf.translation += pull * (mb / (ma + mb));
            btf.translation -= pull * (ma / (ma + mb));
        }
    }
}

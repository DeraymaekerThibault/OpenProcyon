//! Space dragons (missions 6-8, docs/re/dragons.md): `Animal_SpaceDragon` placements from the mission JSON, spawned as space
//! animals (so the rules' owners, visibility and volumes work on them) plus a `Dragon` brain: a think every 0.5 s (stance, damage
//! threshold, target scan, then flee, attack pass or scripted path), the breath gun behind its bank gate, and roars (#963). A dragon
//! moves on the waypoint follower ships use (#951): its scripted path, attack pass and flee point are its waypoints, clamped to its border
//! zone (`border::Zone`) until its first flee; its own flight (`fly`) moves it.
//! Data: `environment.dragon` (Animal_SpaceDragon.wot and Gun_DragonBreath.wot via tools/export_environment.py) for its brain, and
//! the class `Animal_SpaceDragon` (`ships/Animal_SpaceDragon/ship.json`) for its damage sections, collision sphere and breath gun: a
//! dragon carries `Health` and takes every hit through the one hit routine (#950). It is never destroyed: at 0 it stays and flees.
//! PROVISIONAL: wander is not built; the flight is direct (no throttle band, no collision avoidance).
use bevy::prelude::*;
use serde_json::Value;

use crate::campaign::MissionShip;
use crate::combat::{Class, GunDef, Health, Library};
use crate::environment::SpaceAnimal;
use crate::rules::Stance;
use crate::{Scenario, Ship, game_to_bevy};

/// The attack pass between thinks (docs/re/dragons.md "Attack pass").
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Pass {
    /// Not running: the next think with a target only starts it.
    #[default]
    Off,
    /// Started: the next think sends the dragon at the target.
    Started,
    /// Flying at the target's point.
    Through,
    /// Flying to the point 150 beyond the target, since the time held.
    Beyond(f32),
}

#[derive(Component)]
#[component(on_insert = crate::border::take_world)]
pub struct Dragon {
    pub stance: Stance,
    /// 'Dragon - Set Damage Threshold': it breaks off while the fraction of its strength lost is at least this (default 1.0).
    pub threshold: f32,
    pub attack: Vec<String>,
    /// Its border zone (`Set/Clear Group/Unit Border Zone`, `Set Group/Unit Border Zone Return Point`), as a ship's.
    pub zone: crate::border::Zone,
    /// The follower's waypoints still ahead on its scripted path (`Follow Path`), clamped to the zone when given.
    pub waypoints: Vec<Vec3>,
    /// The follower's last point taken and the one after it (`ship::reached`).
    taken: Option<(Vec3, Vec3)>,
    /// A looping path's points, as clamped when it was given: the follower starts them again once it has run out.
    looping: Option<Vec<Vec3>>,
    /// Its class in the library (`Animal_SpaceDragon`); `None` when the import has none (`Dragon::class` falls back).
    class: Option<usize>,
    /// Its number among the battle's dragons, in creation order: it staggers the first think.
    number: usize,
    /// Its think clock (every 0.5 s, `ship::ThinkClock`), started at its first tick.
    clock: Option<crate::ship::ThinkClock>,
    /// Current target: set by the scan or an attack order, kept while the scan finds nothing.
    target: Option<Entity>,
    pass: Pass,
    /// The one waypoint the attack pass or the flee gives the follower; none while it follows its scripted path.
    leg: Option<Vec3>,
    /// Set by its first flee: from then on its follower no longer clamps to the border zone (nothing turns the clamp back on).
    unclamped: bool,
    /// The breath gun and the target the attack think gave it.
    gun: crate::combat::BareGun,
    gun_target: Option<Entity>,
    /// What the follower asks of the movement: velocity to fly and, when set, the heading to turn toward.
    drive: Vec3,
    face: Option<f32>,
    roar_in: f32,
    roars: usize,
    /// The mission's `environment.dragon` with the breath gun's data, read once at spawn.
    def: std::sync::Arc<DragonDef>,
}

/// A mission's `environment.dragon`: what every dragon of it flies, sees, breathes and roars with. Lenient, as the per-tick reads
/// it replaces were: a missing or mistyped field takes its default.
#[derive(Debug, Clone, PartialEq)]
pub struct DragonDef {
    pub max_speed: f32,
    pub sight: f32,
    /// The breath gun: the class mount's gun from `guns.json` (else the spec's breath gun, `spec_breath`), with what `environment.dragon.gun`
    /// gives (`bullet`, `muzzle`, `reload`, `range`, `dev`, `gravity`, `sound`) in place of its values.
    pub gun: GunDef,
    /// Roars, played in turn.
    pub sounds: Vec<String>,
    pub sound_distance: f32,
    /// Seconds between roars (low, high).
    pub sound_interval: (f32, f32),
}
impl DragonDef {
    /// `def` is `environment.dragon`; `base` the breath gun of the dragon's class in the library, if it has one.
    pub fn new(def: &Value, base: Option<&GunDef>) -> Self {
        let num = |v: &Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
        let g = &def["gun"];
        let mut gun = base.cloned().unwrap_or_else(spec_breath);
        (gun.muzzle, gun.reload) = (num(&g["muzzle"], gun.muzzle), num(&g["reload"], gun.reload));
        for i in 0..3 {
            gun.range[i] = num(&g["range"][i], gun.range[i]);
            gun.deviation[i] = num(&g["dev"][i], gun.deviation[i]);
        }
        gun.gravity = g["gravity"].as_bool().unwrap_or(gun.gravity);
        if let Some(b) = g["bullet"].as_str() {
            gun.bullet = b.to_string();
        }
        if let Some(name) = g["sound"].as_str() {
            let (vol, max) = gun.sound.as_ref().map_or((0.7, 500.0), |s| (s.1, s.2));
            gun.sound = Some((name.to_string(), vol, max));
        }
        DragonDef {
            max_speed: num(&def["physics"]["MaxSpeed"], 12.0),
            sight: num(&def["sight"], 500.0),
            gun,
            sounds: def["sounds"].as_array().into_iter().flatten().map(|s| s.as_str().unwrap_or_default().to_string()).collect(),
            sound_distance: num(&def["sound_distance"], 700.0),
            sound_interval: (num(&def["sound_interval"][0], 7.0), num(&def["sound_interval"][1], 13.0)),
        }
    }
}
impl Default for DragonDef {
    fn default() -> Self {
        DragonDef::new(&Value::Null, None)
    }
}

/// The breath gun of an import whose `guns.json` has none (made before #950): the spec's rounded values (docs/re/dragons.md "Breath"),
/// which `environment.dragon.gun` then overrides with the import's own.
fn spec_breath() -> GunDef {
    let g = serde_json::json!({
        "MuzzleSpeed": 50.0, "TimeBetweenBursts": 6.0, "BulletsPerBurst": 1, "DuringBurstReloadTime": 0.0,
        "EffectiveRange_Range": 150.0, "LongRange_Range": 270.0, "MaximumRange_Range": 350.0,
        "EffectiveRange_AccuracyDeviation": 0.05, "LongRange_AccuracyDeviation": 0.07, "MaximumRange_AccuracyDeviation": 0.09,
        "BulletAffectedByGravity": true, "BulletTypeName_Primary": BREATH, "HorizontalRotationSpeed": 1.13, "VerticalRotationSpeed": 1.13,
        "VerticalMinAngle": -std::f64::consts::FRAC_PI_3, "VerticalMaxAngle": std::f64::consts::FRAC_PI_3, "visual": {"pivot": [0.0, 0.0, 0.0], "muzzles": []},
    });
    crate::data::gun_from_value("breath", g).expect("the breath gun's spec parses")
}

/// The dragon's class: one 'Dragon Scale' section, no core (docs/re/dragons.md).
pub const CLASS: &str = "Animal_SpaceDragon";

/// The class an import made before the dragon was exported as a class falls back to: the retail class's one section (Dragon Scale,
/// 500 hit points, vital to nothing), no core, and the spec's rounded collision sphere (radius 25.3: half its model's box diagonal)
/// and breath gun mount (7.9 ahead, 1 below, pitched 0.22; docs/re/dragons.md).
fn fallback() -> &'static Class {
    static FALLBACK: std::sync::LazyLock<Class> = std::sync::LazyLock::new(|| Class {
        sections: vec![crate::data::Section { label: "default".into(), material: "Dragon Scale".into(), hp: 500.0, ..default() }],
        core_hp: 0.0,
        sphere: (Vec3::ZERO, 25.3),
        mounts: vec![crate::data::Mount {
            pos: Vec3::new(0.0, -1.0, -7.9),
            rot: crate::data::mount_rotation([0.0, -0.22, 0.0]),
            arc: 45f32.to_radians(),
            gun: "Gun_DragonBreath".into(),
            bank: 0,
            parent: Some(0),
        }],
        ..Class::bare(CLASS)
    });
    &FALLBACK
}

/// The fraction of its strength a dragon has lost, over all its sections plus the core (#950).
pub fn lost(class: &Class, hp: &Health) -> f32 {
    let max = class.sections.iter().map(|s| s.hp).sum::<f32>() + class.core_hp;
    let now = hp.sections.iter().map(|h| h.max(0.0)).sum::<f32>() + hp.core.max(0.0);
    1.0 - now / max.max(1.0)
}

impl Dragon {
    fn new(class: Option<usize>, number: usize, def: std::sync::Arc<DragonDef>) -> Dragon {
        Dragon {
            stance: Stance::Aggressive,
            threshold: 1.0,
            attack: vec![],
            zone: default(),
            waypoints: vec![],
            taken: None,
            looping: None,
            class,
            number,
            clock: None,
            target: None,
            pass: Pass::Off,
            leg: None,
            unclamped: false,
            gun: default(),
            gun_target: None,
            drive: Vec3::ZERO,
            face: None,
            roar_in: 4.0 + (number % 5) as f32,
            roars: number,
            def,
        }
    }
    /// An Aggressive dragon with no orders (test worlds), of the fallback class.
    #[cfg(test)]
    pub(crate) fn test() -> Dragon {
        Dragon::new(None, 0, default())
    }
    /// Its current target.
    pub fn target(&self) -> Option<Entity> {
        self.target
    }
    /// Its class: the library's `Animal_SpaceDragon`, else the fallback.
    pub fn class<'a>(&self, lib: &'a Library) -> &'a Class {
        self.class.and_then(|c| lib.classes.get(c)).unwrap_or_else(|| fallback())
    }
    /// The follower's waypoint for `to` from `pos`: clamped to the zone (`border::Zone::clamp`) until the dragon first fled.
    fn clamp(&mut self, pos: Vec3, to: Vec3) -> Vec3 {
        if self.unclamped { to } else { self.zone.clamp(pos, to) }
    }
    /// `Follow Path` on the follower, as a ship's (`helm::path`): every point clamped to the zone from `pos`, the course started
    /// at the point nearest `pos` when `closest`; a loop starts the whole clamped path again once it has run out.
    pub fn set_path(&mut self, pos: Vec3, points: &[Vec3], closest: bool, looping: bool) {
        let full: Vec<Vec3> = points.iter().map(|p| self.clamp(pos, *p)).collect();
        let from = if closest { crate::nearest(0..full.len(), pos, |i| full[*i]).unwrap_or(0) } else { 0 };
        self.waypoints = full[from..].to_vec();
        self.taken = from.checked_sub(1).map(|b| (full[b], full[from]));
        self.looping = looping.then_some(full);
    }
    /// The flee test, redone every think: no latch and no healing, so raising the threshold re-engages it. A dragon at 0 keeps fleeing
    /// at the default threshold.
    pub fn flees(&self, class: &Class, hp: &Health) -> bool {
        self.threshold <= lost(class, hp)
    }
}

pub fn plugin(app: &mut App) {
    // The dragon's decisions run after collision (step 8) and only set how it steers; the ship movement code moves it (step 7.2) next tick.
    app.add_systems(FixedUpdate, think.in_set(crate::battle::Step::Animals).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(FixedUpdate, fly.in_set(crate::battle::Step::Move).after(crate::collision::update_asteroids).run_if(in_state(crate::menu::Screen::Battle)));
}

/// The bullet a dragon breathes when the mission's `environment.dragon.gun` names none.
pub(crate) const BREATH: &str = "Bullet_DragonBreath";

pub fn spawn(commands: &mut Commands, assets: &AssetServer, lib: &Library, data: &Value) {
    let env = &data["environment"];
    let def = &env["dragon"];
    let Some(list) = env["dragons"].as_array().filter(|l| !l.is_empty()) else { return };
    let class = lib.classes.iter().position(|c| c.name == CLASS);
    let model: &Class = class.map_or(fallback(), |c| &lib.classes[c]);
    let scene = def["scene"].as_str().unwrap_or("SpaceDragon");
    let parsed = std::sync::Arc::new(DragonDef::new(def, model.mounts.first().and_then(|m| lib.guns.get(&m.gun))));
    for (number, d) in list.iter().enumerate() {
        let group = d["group"].as_str().unwrap_or("Dragons");
        let pos = game_to_bevy(&d["pos"]);
        let forward = crate::scenario::game_rotation(&d["rot"]) * Vec3::NEG_Z;
        let heading = crate::geom::heading_of(forward);
        let id = d["id"].as_i64().unwrap_or(-1);
        let mut animal = SpaceAnimal::new(group, 9.0, id.max(0) as u64, true);
        animal.report = crate::environment::report_spotting(def);
        let mut dragon = Dragon::new(class, number, parsed.clone());
        (dragon.roar_in, dragon.roars) = (4.0 + (id.rem_euclid(5)) as f32, id.max(0) as usize);
        commands.spawn((
            Scenario,
            animal,
            dragon,
            Health::new(model),
            crate::data::scene(assets, &format!("{scene}.glb")),
            crate::environment::Clip::load(assets, &format!("{scene}.glb")),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(heading)),
            Visibility::Inherited,
        ));
    }
}

/// The breath's accuracy factor on its deviation band (docs/re/gunnery.md "Deviation": a dragon's breath 0.8).
const BREATH_ACCURACY: f32 = 0.8;

/// The quadrant of a bearing (radians from the bow, in the body's frame), numbered as the original's bank flags:
/// 0 = [0, 90), 3 = [90, 180), 2 = [180, 270), 1 = [270, 360) degrees.
fn quadrant(bearing: f32) -> u8 {
    let q = (bearing.rem_euclid(std::f32::consts::TAU) / std::f32::consts::FRAC_PI_2) as usize;
    [0, 3, 2, 1][q.min(3)]
}

/// The bank gate (docs/re/dragons.md "Breath"): whether a gun bank whose mount faces `mount_yaw` (in the body's frame) with firing arc
/// `arc` may run against a target at `bearing`: the bank flags the quadrants of its mount direction and of its arc's two edges (all four
/// for an arc over 180 degrees), and the target must lie in one of them.
fn gate(mount_yaw: f32, arc: f32, bearing: f32) -> bool {
    let half = arc / 2.0;
    arc > std::f32::consts::PI || [mount_yaw, mount_yaw - half, mount_yaw + half].iter().any(|a| quadrant(*a) == quadrant(bearing))
}

/// Movement (step 7.2): a dragon is integrated like a ship; its decision only set the velocity and the heading to turn toward.
pub(crate) fn fly(time: Res<Time>, mut dragons: Query<(&Dragon, &SpaceAnimal, &mut Transform)>) {
    let dt = time.delta_secs();
    for (d, animal, mut tf) in &mut dragons {
        if !animal.visible {
            continue;
        }
        tf.translation += d.drive * dt;
        if let Some(heading) = d.face {
            tf.rotation = tf.rotation.slerp(Quat::from_rotation_y(heading), 1.0 - bevy::math::ops::exp(-3.0 * dt));
        }
    }
}

/// A ship as a dragon's think reads it (`Seen`: one item, the command ship flag as a bool).
type ShipData = (
    Entity,
    &'static Transform,
    &'static Ship,
    &'static Health,
    Option<&'static MissionShip>,
    Has<crate::commands::Commander>,
    &'static crate::ship::TargetSlot,
    Option<&'static crate::cloak::Cloak>,
);
type Seen<'a> = (Entity, &'a Transform, &'a Ship, &'a Health, Option<&'a MissionShip>, bool, &'a crate::ship::TargetSlot, Option<&'a crate::cloak::Cloak>);

/// The dragon's brain (docs/re/dragons.md "Behaviour"): every tick its roars, its follower and its breath gun; every 0.5 s (its think,
/// staggered by its number) the stance, the flee test, the target scan and the routine: flee, attack pass or scripted path.
pub(crate) fn think(
    time: Res<Time>,
    active: Option<Res<crate::rules::BattleScript>>,
    mut dragons: Query<(Entity, &mut Dragon, &Health, &mut SpaceAnimal, &Transform), Without<Ship>>,
    ships: Query<ShipData>,
    (spawn_order, mut rng): (Query<&crate::scenario::SpawnIndex>, ResMut<crate::combat::SimRng>),
    mut sfx: MessageWriter<crate::audio::Sfx>,
    (mut shoot, table, lib): (MessageWriter<crate::combat::Shoot>, crate::alliance::Hostility, Res<crate::combat::Library>),
) {
    let Some(sc) = active.as_ref().map(|a| &a.script) else { return };
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    // In creation order: dragons draw from the battle's stream.
    for (e, mut d, hp, mut animal, tf) in crate::scenario::in_spawn_order(&spawn_order, dragons.iter_mut(), |x| x.0) {
        let def = d.def.clone();
        if !animal.visible {
            continue;
        }
        // The clock starts at its first shown tick, so dragons a rule reveals later are staggered too.
        let number = d.number;
        let thinks = d.clock.get_or_insert_with(|| crate::ship::ThinkClock::new(now, number)).due(now).is_some();
        let pos = tf.translation;
        d.zone.note(pos);
        // Roars (WOT: every 7..13 s, heard within 700).
        d.roar_in -= dt;
        if d.roar_in <= 0.0 {
            if !def.sounds.is_empty() {
                sfx.write(crate::audio::Sfx { name: def.sounds[d.roars % def.sounds.len()].clone(), at: Some(tf.translation), vol: 0.8, max: def.sound_distance });
            }
            d.roars += 1;
            let (lo, hi) = def.sound_interval;
            d.roar_in = lo + (hi - lo) * ((d.roars * 37) % 101) as f32 / 100.0;
        }
        let class = d.class(&lib);
        let owner = table.side_or_neutral(&animal.owner);
        // Centre distance less both collision-sphere radii.
        let surface = |s: &Seen| s.1.translation.distance(pos) - class.sphere.1 - lib.classes[s.2.class].sphere.1;
        // A ship the dragon can see: alive, drawn, and not a cloaked ship hidden from its owner.
        let seen = |s: &Seen| !s.3.destroyed && s.4.is_none_or(|m| m.visible) && !s.7.is_some_and(|c| c.hidden_from(owner));
        let foe = |t: Entity| ships.get(t).ok().filter(|s| seen(s));
        if thinks {
            // PROVISIONAL: a held target that is gone, destroyed, hidden or no longer hostile (an alliance rule) is dropped (the original's
            // check of a held target is not read).
            if d.target.is_some_and(|t| foe(t).is_none_or(|s| !table.hostile(owner, crate::alliance::Party::ship(s.2, &lib)))) {
                d.target = None;
            }
            // The scan (Aggressive; Persistent and Neutral only among ships whose own target is this dragon; any other stance none): the
            // nearest ship hostile to the dragon's owner that it can see, by surface distance within sight, overwrites the target; with
            // none the old target stays. An island takes a dragon only when the dragon holds it (`combat::islands`), which never
            // happens (a dragon holds ships only), so no island answers the retaliation test.
            let retaliate = matches!(d.stance, Stance::Persistent | Stance::Neutral);
            let scan = |d: &mut Dragon| {
                if !matches!(d.stance, Stance::Aggressive | Stance::Persistent | Stance::Neutral) {
                    return;
                }
                let found = ships
                    .iter()
                    .filter(|s| !retaliate || s.6.target() == Some(e))
                    .filter(|s| table.hostile(owner, crate::alliance::Party::ship(s.2, &lib)) && seen(s))
                    .map(|s| (s.0, surface(&s)))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .filter(|s| s.1 <= def.sight);
                if let Some((t, _)) = found {
                    d.target = Some(t);
                }
            };
            if d.stance == Stance::Dummy {
                (d.target, d.gun_target) = (None, None);
                // It drops any attack or flee waypoint and keeps to its scripted path. PROVISIONAL: the original's follower after a Dummy
                // stance is not read.
                (d.pass, d.leg) = (Pass::Off, None);
            } else if d.flees(class, hp) {
                // The flee: loiter at the return point (a fresh offset under 10 every think, no scan), else 500 along the target's forward
                // axis from the world origin (the origin with no target). No attack; the gun keeps its last target and request.
                d.pass = Pass::Off;
                d.unclamped = true;
                let leg = match d.zone.return_point {
                    Some(rp) => {
                        let v = rng.direction();
                        let len = rng.range(0.0, 10.0);
                        // The vector's game (x, y) across the plane (Bevy x, -z); its height dropped without renormalising.
                        Vec3::new(rp.x + v.x * len, pos.y + rp.y, rp.z - v.y * len)
                    }
                    None => {
                        scan(&mut d);
                        d.target.and_then(foe).map_or(Vec3::ZERO, |s| s.1.forward() * 500.0)
                    }
                };
                d.leg = Some(leg);
            } else {
                scan(&mut d);
                // A rule's attack order names the target when the scan has none. Never a lifeboat, whose group an order may name
                // (mission 4's placed boats): it is everyone's friend.
                if d.target.is_none() {
                    let ordered = |s: &Seen| {
                        !crate::alliance::Party::ship(s.2, &lib).lifeboat && s.4.is_some_and(|m| d.attack.iter().any(|g| sc.answers(m.id, &table.owner(s.2.side), &m.name, s.5, g)))
                    };
                    d.target = crate::nearest(ships.iter().filter(|s| seen(s) && ordered(s)), pos, |s| s.1.translation).map(|s| s.0);
                }
                match d.target.and_then(foe) {
                    // A Persistent dragon keeps to its scripted path and never gives its gun the target.
                    Some(t) if d.stance != Stance::Persistent => {
                        attack_pass(&mut d, pos, now, t.1, surface(&t));
                        d.gun_target = Some(t.0);
                        d.gun.ask();
                    }
                    // The scripted path. PROVISIONAL: wander (no path, no target) is not built: the dragon holds where it is.
                    _ => (d.pass, d.leg) = (Pass::Off, None),
                }
            }
        }
        // The follower: the attack or flee waypoint, else the scripted path, whose arrival test drops each point reached; a loop starts
        // again from its first point.
        let goal = match d.leg {
            Some(leg) => Some(leg),
            None => {
                if d.waypoints.is_empty()
                    && let Some(p) = &d.looping
                {
                    d.waypoints = p.clone();
                }
                // The dragon flies level (`fly`), so a point counts as reached by its distance across, at whatever height the path has.
                let level = d.waypoints.first().map_or(pos, |p| pos.with_y(p.y));
                // PROVISIONAL: a dragon halts at its goal (it does not coast on as a ship does), so the last point of a path to its end counts
                // within 3, as before #979, not 2 x its sphere radius (about 50): it would stop that far short.
                let end = d.looping.is_none().then_some(crate::ship::SINGLE_POINT_REACH);
                let d = &mut *d;
                // Its flight halts within `ARRIVAL` of its goal, so a point counts there too (PROVISIONAL).
                crate::ship::reached(&mut d.waypoints, &mut d.taken, level, crate::ship::Take { end, near: ARRIVAL, ..default() });
                d.waypoints.first().copied()
            }
        };
        (d.drive, d.face) = (Vec3::ZERO, None);
        if let Some(g) = goal {
            let delta = (g - pos).with_y(0.0);
            let dist = delta.length();
            let speed = if dist < ARRIVAL { 0.0 } else { def.max_speed.min(dist / dt.max(1e-3)) };
            let dir = delta.normalize_or_zero();
            d.drive = dir * speed;
            if speed > 0.0 {
                d.face = Some(crate::geom::heading_of(dir));
            }
        }
        animal.velocity = d.drive;
        // The breath: the bank gate, then the gun's own rules (`BareGun`). PROVISIONAL: the gun aims at the target's hull centre (the
        // original's aim point on a ship is not read for the dragon).
        let Some(mount) = class.mounts.first() else { continue };
        let aim = d.gun_target.and_then(foe).map(|s| (s.0, s.1.transform_point(lib.classes[s.2.class].centre), s.1.rotation * Vec3::NEG_Z * s.2.speed));
        let bearing = |p: Vec3| crate::geom::heading_of(tf.rotation.inverse() * (p - pos));
        // Shut by the gate, the gun neither turns nor fires; its reload and fire request still run out (PROVISIONAL: the original's
        // timers of a gated gun are not read).
        if aim.is_some_and(|a| !gate(crate::geom::heading_of(mount.rot * Vec3::NEG_Z), mount.arc, bearing(a.1))) {
            d.gun.wait(dt);
            continue;
        }
        if let Some(shot) = d.gun.step(&def.gun, mount, tf, aim, BREATH_ACCURACY, dt, &mut rng) {
            shoot.write(crate::combat::Shoot {
                bullet: def.gun.bullet.clone(),
                from: shot.from,
                vel: shot.vel,
                // The breath fights for the dragon's owner.
                side: owner,
                shooter: e,
                target: aim.map(|a| a.0),
                gravity: def.gun.shell_gravity(),
                aim: None,
                ricochet: shot.ricochet,
                tether: None,
            });
            if let Some((name, vol, max)) = &def.gun.sound {
                sfx.write(crate::audio::Sfx { name: name.clone(), at: Some(shot.from), vol: *vol, max: *max });
            }
        }
    }
}

/// The follower's arrival radius: within it a waypoint is reached and the dragon stops.
const ARRIVAL: f32 = 2.0;

/// One think of the attack pass against the target at `t` (`surface`: their surface distance): the first think only starts it; then a
/// waypoint at the target (its x and z, the dragon's own height plus the target's); on arriving there, one 150 beyond the target's
/// position along its forward axis; and again from the first leg once 20 s have passed since that or the target is 150 or more away.
/// No stand-off: the dragon flies through the target. Every waypoint is clamped to the zone (`Dragon::clamp`).
fn attack_pass(d: &mut Dragon, pos: Vec3, now: f32, t: &Transform, surface: f32) {
    let at = Vec3::new(t.translation.x, pos.y + t.translation.y, t.translation.z);
    match d.pass {
        // PROVISIONAL: until the pass sets its first leg the dragon keeps to its scripted path (an old attack or flee waypoint is dropped).
        Pass::Off => (d.pass, d.leg) = (Pass::Started, None),
        Pass::Started => (d.leg, d.pass) = (Some(d.clamp(pos, at)), Pass::Through),
        Pass::Through => {
            if d.leg.is_none_or(|l| (l - pos).with_y(0.0).length() < ARRIVAL) {
                (d.leg, d.pass) = (Some(d.clamp(pos, t.translation + t.forward() * 150.0)), Pass::Beyond(now));
            }
        }
        Pass::Beyond(since) => {
            if now - since >= 20.0 || surface >= 150.0 {
                (d.leg, d.pass) = (Some(d.clamp(pos, at)), Pass::Through);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `environment.dragon` is read once at spawn; the breath gun is the class's (else the spec's), with what `environment.dragon.gun`
    /// gives in place of its values.
    #[test]
    fn a_dragon_definition_reads_its_fields_and_the_guns_data() {
        let d = DragonDef::default();
        assert_eq!((d.max_speed, d.sight, d.sound_distance, d.sound_interval), (12.0, 500.0, 700.0, (7.0, 13.0)));
        let g = &d.gun;
        assert_eq!((g.muzzle, g.reload, g.burst, g.range, g.gravity, g.bullet.as_str(), &g.sound), (50.0, 6.0, 1, [150.0, 270.0, 350.0], true, BREATH, &None));
        assert_eq!((g.yaw_speed, g.pitch_limits), (1.13, [-std::f32::consts::FRAC_PI_3, std::f32::consts::FRAC_PI_3]));
        assert!((g.shell_gravity() - 5.05).abs() < 0.01, "50^2 / (sqrt 2 x 350): {}", g.shell_gravity());
        let d = DragonDef::new(
            &serde_json::json!({"physics": {"MaxSpeed": 20}, "sight": 300, "sounds": ["Roar"], "sound_interval": [1, 2],
                "gun": {"bullet": "Fire", "sound": "Whoosh", "muzzle": 60, "reload": 3, "range": [10, 20, 90], "dev": [0.1, 0.2, 0.3], "gravity": false}}),
            None,
        );
        assert_eq!((d.max_speed, d.sight, d.sound_interval, d.sounds.as_slice()), (20.0, 300.0, (1.0, 2.0), &["Roar".to_string()][..]));
        let g = &d.gun;
        assert_eq!((g.muzzle, g.reload, g.range, g.deviation, g.gravity, g.bullet.as_str()), (60.0, 3.0, [10.0, 20.0, 90.0], [0.1, 0.2, 0.3], false, "Fire"));
        assert_eq!(g.sound.as_ref().map(|s| s.0.as_str()), Some("Whoosh"));
    }
    /// The bank gate's quadrants: a mount straight ahead with a 45-degree arc flags the two forward quadrants, so a target anywhere in
    /// the front half-plane passes and one behind does not; an arc over 180 degrees flags all four.
    #[test]
    fn the_bank_gate_passes_the_quadrants_of_the_mount_and_its_arc_edges() {
        let deg = |d: f32| d.to_radians();
        assert_eq!([0.0, 89.0, 90.0, 179.0, 180.0, 269.0, 270.0, 359.0].map(|d| quadrant(deg(d))), [0, 0, 3, 3, 2, 2, 1, 1]);
        let arc = deg(45.0);
        for bearing in [0.0, 30.0, 89.0, -30.0, -89.0, 271.0] {
            assert!(gate(0.0, arc, deg(bearing)), "front half-plane: {bearing}");
        }
        for bearing in [91.0, 180.0, -91.0, 269.0] {
            assert!(!gate(0.0, arc, deg(bearing)), "behind: {bearing}");
        }
        assert!(gate(0.0, deg(200.0), deg(180.0)), "an arc over 180 degrees: every quadrant");
    }
    /// The flee test reads `Health`: the fraction lost over all the sections plus the core, redone every tick.
    #[test]
    fn flee_test_is_fraction_lost_at_least_threshold_and_not_latched() {
        let class = fallback();
        let mut d = Dragon { threshold: 0.75, ..Dragon::test() };
        let mut hp = Health::new(class);
        assert_eq!((hp.sections.as_slice(), hp.core), (&[500.0][..], 0.0), "one 500 section, no core");
        hp.sections[0] = 126.0;
        assert!(!d.flees(class, &hp));
        hp.sections[0] = 125.0;
        assert!(d.flees(class, &hp));
        d.threshold = 0.85; // a rule raises it: the dragon re-engages at once
        assert!(!d.flees(class, &hp));
        d.threshold = 1.0;
        hp.sections[0] = 0.0;
        assert!(d.flees(class, &hp));
    }
    /// A class's core enters the fraction (a mod's dragon may have one).
    #[test]
    fn the_core_counts_in_the_fraction_lost() {
        let class = Class { core_hp: 500.0, ..fallback().clone() };
        let hp = Health { sections: vec![0.0], ..Health::new(&class) };
        assert_eq!(lost(&class, &hp), 0.5);
    }
}

#[cfg(test)]
mod fly_tests {
    use super::*;
    use std::time::Duration;

    /// docs/re/tick.md: a dragon decision (after collision) only stores how to steer; the movement of the next tick applies it.
    #[test]
    fn a_decision_moves_the_dragon_in_the_next_ticks_movement() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(crate::battle_schedule).insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let dragon = Dragon::test();
        let e = app.world_mut().spawn((dragon, SpaceAnimal::new("Dragons", 9.0, 0, true), Transform::default())).id();
        // Stand-in for `think`: the decision, in the decision step.
        app.add_systems(FixedUpdate, (|mut q: Query<&mut Dragon>| q.iter_mut().for_each(|mut d| d.drive = Vec3::new(6.0, 0.0, 0.0))).in_set(crate::BattleSet::Ai));
        app.add_systems(FixedUpdate, fly.in_set(crate::BattleSet::Simulate));
        app.update();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_millis(33)));
        app.update();
        assert_eq!(app.world().get::<Transform>(e).unwrap().translation.x, 0.0, "the tick that decided has already moved");
        app.update();
        assert!(app.world().get::<Transform>(e).unwrap().translation.x > 0.0, "the next tick moves it");
    }
}

/// #963: the dragon's think, scan, attack pass, flee and breath in a small world (no assets: the fallback class and the retail gun).
#[cfg(test)]
mod brain_tests {
    use super::*;
    use crate::Side;
    use std::time::Duration;

    const STEP: f32 = 0.033;
    /// The ships' class: a collision sphere of radius 10.
    const SHIP_RADIUS: f32 = 10.0;

    /// Every breath shell fired: (from, velocity, gravity).
    #[derive(Resource, Default)]
    struct Shots(Vec<(Vec3, Vec3, f32)>);

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(STEP)));
        let data = serde_json::json!({"players": ["Reds", "Wyrms"], "rules": []});
        let script = crate::rules::Script::new(&data, serde_json::json!({}));
        app.insert_resource(crate::rules::BattleScript { map: "t".into(), script, data, opening: None });
        let mut table = crate::alliance::Alliances::default();
        table.add_player("Reds", Side(1));
        table.add_player("Wyrms", Side(2));
        app.insert_resource(table);
        let class = Class { sphere: (Vec3::ZERO, SHIP_RADIUS), ..crate::fixed_tests::synthetic_class() };
        app.insert_resource(Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() });
        app.init_resource::<crate::combat::SimRng>().init_resource::<Shots>().add_message::<crate::audio::Sfx>().add_message::<crate::combat::Shoot>();
        let log = |mut shots: ResMut<Shots>, mut read: MessageReader<crate::combat::Shoot>| shots.0.extend(read.read().map(|s| (s.from, s.vel, s.gravity)));
        app.add_systems(Update, (think, fly, log).chain());
        app
    }
    /// A dragon of the Wyrms at `at`, facing -Z.
    fn dragon(app: &mut App, d: Dragon, at: Vec3) -> Entity {
        let hp = Health::new(fallback());
        app.world_mut().spawn((SpaceAnimal::new("Wyrms", 9.0, 0, true), d, hp, Transform::from_translation(at))).id()
    }
    /// A Reds ship at `at`, turned `heading` (radians about +Y).
    fn ship(app: &mut App, at: Vec3, heading: f32) -> Entity {
        let health = Health { sections: vec![], core: 100.0, destroyed: false, struck: false };
        app.world_mut().spawn((Ship::new(0, Side(1)), health, Transform::from_translation(at).with_rotation(Quat::from_rotation_y(heading)))).id()
    }
    fn run(app: &mut App, secs: f32) {
        for _ in 0..(secs / STEP).round() as usize {
            app.update();
        }
    }
    fn get(app: &App, e: Entity) -> &Dragon {
        app.world().get::<Dragon>(e).unwrap()
    }
    fn shots(app: &App) -> usize {
        app.world().resource::<Shots>().0.len()
    }

    /// Defensive (any stance the table does not know) never picks a target by itself.
    #[test]
    fn a_defensive_dragon_never_picks_a_target_by_itself() {
        let mut app = world();
        let d = dragon(&mut app, Dragon { stance: Stance::Defensive, ..Dragon::test() }, Vec3::ZERO);
        ship(&mut app, Vec3::NEG_Z * 100.0, 0.0);
        run(&mut app, 3.0);
        assert_eq!(get(&app, d).target(), None);
    }

    /// Neutral scans only retaliation: a hostile ship that does not target it is never picked; once it does, it is. Aggressive picks
    /// it without that, within 500 of surface distance only.
    #[test]
    fn a_neutral_dragon_picks_only_a_ship_that_targets_it_and_an_aggressive_one_any_in_sight() {
        let mut app = world();
        let d = dragon(&mut app, Dragon { stance: Stance::Neutral, ..Dragon::test() }, Vec3::ZERO);
        let s = ship(&mut app, Vec3::NEG_Z * 100.0, 0.0);
        run(&mut app, 3.0);
        assert_eq!(get(&app, d).target(), None, "not targeting it");
        app.world_mut().entity_mut(s).insert(crate::ship::TargetSlot::order(Some(d), None));
        run(&mut app, 0.6);
        assert_eq!(get(&app, d).target(), Some(s), "it targets the dragon");

        let mut app = world();
        let d = dragon(&mut app, Dragon::test(), Vec3::ZERO);
        let radii = fallback().sphere.1 + SHIP_RADIUS;
        let far = ship(&mut app, Vec3::X * (500.5 + radii), 0.0);
        run(&mut app, 1.0);
        assert_eq!(get(&app, d).target(), None, "beyond 500 surface distance");
        app.world_mut().get_mut::<Transform>(far).unwrap().translation = Vec3::X * (499.5 + radii);
        run(&mut app, 0.6);
        assert_eq!(get(&app, d).target(), Some(far), "Aggressive: within sight");
    }

    /// The think runs every 0.5 s, the first one 0.5 s + 0.05 s x (its number mod 10) after the dragon's first tick.
    #[test]
    fn the_first_think_is_staggered_by_the_dragons_number() {
        let mut app = world();
        let (first, ninth) = (dragon(&mut app, Dragon::test(), Vec3::ZERO), dragon(&mut app, Dragon { number: 9, ..Dragon::test() }, Vec3::X * 5.0));
        ship(&mut app, Vec3::NEG_Z * 100.0, 0.0);
        run(&mut app, 0.75);
        assert_eq!((get(&app, first).target().is_some(), get(&app, ninth).target().is_some()), (true, false), "0.5 s against 0.95 s");
        run(&mut app, 0.3);
        assert!(get(&app, ninth).target().is_some());
    }

    /// 250 of 500 lost at threshold 0.5: it flees to its return point (a fresh offset under 10 across, the height its own plus the
    /// point's) and neither scans, attacks nor breathes; at 249 lost it attacks.
    #[test]
    fn past_its_threshold_it_flees_to_the_return_point_without_scan_attack_or_breath() {
        let mut app = world();
        let mut d = Dragon { threshold: 0.5, ..Dragon::test() };
        d.zone.return_point = Some(Vec3::new(300.0, 5.0, 0.0));
        let e = dragon(&mut app, d, Vec3::Y * 20.0);
        app.world_mut().get_mut::<Health>(e).unwrap().sections[0] = 250.0;
        ship(&mut app, Vec3::NEG_Z * 100.0, 0.0);
        run(&mut app, 3.0);
        let d = get(&app, e);
        let leg = d.leg.expect("the flee waypoint");
        assert_eq!((d.target(), d.gun_target, d.pass, shots(&app)), (None, None, Pass::Off, 0), "no scan, no attack, no breath");
        assert!(leg.with_y(0.0).distance(Vec3::new(300.0, 0.0, 0.0)) < 10.0 && leg.y == 25.0, "{leg}");
        assert!(d.unclamped, "its follower no longer clamps");

        app.world_mut().get_mut::<Health>(e).unwrap().sections[0] = 251.0;
        run(&mut app, 1.0);
        let d = get(&app, e);
        assert!(d.target().is_some() && d.gun_target.is_some() && d.pass != Pass::Off, "249 lost: it attacks");
    }

    /// The pass: the first think only starts it; the first leg is at the target's x and z, at the dragon's height plus the target's;
    /// on arriving, the second point is 150 along the target's forward axis.
    #[test]
    fn the_attack_pass_flies_through_the_target_and_150_beyond_along_its_forward_axis() {
        let mut app = world();
        let e = dragon(&mut app, Dragon::test(), Vec3::Y * 20.0);
        let s = ship(&mut app, Vec3::new(0.0, 3.0, -100.0), std::f32::consts::FRAC_PI_2);
        run(&mut app, 0.55);
        assert_eq!((get(&app, e).pass, get(&app, e).leg), (Pass::Started, None), "the first think only starts it");
        run(&mut app, 0.55);
        assert_eq!(get(&app, e).leg, Some(Vec3::new(0.0, 23.0, -100.0)), "at the target, height 20 + 3");
        run(&mut app, 10.0);
        let forward = app.world().get::<Transform>(s).unwrap().forward().as_vec3();
        let d = get(&app, e);
        assert!(matches!(d.pass, Pass::Beyond(_)), "{:?}", d.pass);
        assert!(d.leg.unwrap().distance(Vec3::new(0.0, 3.0, -100.0) + forward * 150.0) < 1e-3, "{:?}", d.leg);
    }

    /// The breath fires with the gun's shell gravity (5.05, not 9.8): over 100 units the shell comes down at the target's height.
    #[test]
    fn the_breath_falls_by_the_guns_shell_gravity() {
        let mut app = world();
        dragon(&mut app, Dragon::test(), Vec3::Y * 20.0);
        let target = Vec3::new(0.0, 0.0, -100.0);
        ship(&mut app, target, 0.0);
        run(&mut app, 1.5);
        let (from, vel, g) = *app.world().resource::<Shots>().0.first().expect("a breath");
        assert!((g - 5.05).abs() < 0.01, "{g}");
        let t = (target - from).with_y(0.0).length() / vel.with_y(0.0).length();
        let y = |g: f32| from.y + vel.y * t - 0.5 * g * t * t;
        assert!(y(g).abs() < 2.0, "at the target's height under the gun's gravity: {}", y(g));
        assert!(y(9.8).abs() > 5.0, "not under 9.8: {}", y(9.8));
    }

    /// The bank gate: a target behind the dragon stops the gun outright (no turn, no shot); ahead, it fires.
    #[test]
    fn a_target_outside_the_banks_quadrants_gives_no_turn_and_no_shot() {
        for (z, fires) in [(100.0, false), (-100.0, true)] {
            let mut app = world();
            let e = dragon(&mut app, Dragon::test(), Vec3::Y * 20.0);
            ship(&mut app, Vec3::Z * z, 0.0);
            // Between the first think (the gun gets its target) and the second (the follower's first leg) the dragon holds still.
            run(&mut app, 0.9);
            let d = get(&app, e);
            assert!(d.gun_target.is_some());
            assert_eq!((shots(&app) > 0, d.gun.angles() != (0.0, 0.0)), (fires, fires), "target at z {z}");
        }
    }

    /// A Persistent dragon keeps its scripted path and never gives its gun a target: it never breathes.
    #[test]
    fn a_persistent_dragon_never_breathes() {
        let mut app = world();
        let e = dragon(&mut app, Dragon { stance: Stance::Persistent, ..Dragon::test() }, Vec3::Y * 20.0);
        let s = ship(&mut app, Vec3::NEG_Z * 100.0, 0.0);
        app.world_mut().entity_mut(s).insert(crate::ship::TargetSlot::order(Some(e), None));
        run(&mut app, 8.0);
        let d = get(&app, e);
        assert_eq!((d.target(), d.gun_target, d.leg, shots(&app)), (Some(s), None, None, 0));
    }

    /// A Dummy stance drops the targets and the attack waypoint (it keeps to its scripted path); an alliance rule that makes the held
    /// target a friend drops it at the next think.
    #[test]
    fn a_dummy_drops_its_attack_and_an_allied_target_is_dropped() {
        let mut app = world();
        let e = dragon(&mut app, Dragon::test(), Vec3::Y * 20.0);
        ship(&mut app, Vec3::NEG_Z * 100.0, 0.0);
        run(&mut app, 1.2);
        assert!(get(&app, e).leg.is_some(), "on its first leg");
        app.world_mut().get_mut::<Dragon>(e).unwrap().stance = Stance::Dummy;
        run(&mut app, 0.6);
        let d = get(&app, e);
        assert_eq!((d.target(), d.gun_target, d.pass, d.leg), (None, None, Pass::Off, None));

        app.world_mut().get_mut::<Dragon>(e).unwrap().stance = Stance::Aggressive;
        run(&mut app, 0.6);
        assert!(get(&app, e).target().is_some());
        app.world_mut().resource_mut::<crate::alliance::Alliances>().set(Side(1), Side(2), true);
        run(&mut app, 0.6);
        assert_eq!(get(&app, e).target(), None, "allied now");
    }
}

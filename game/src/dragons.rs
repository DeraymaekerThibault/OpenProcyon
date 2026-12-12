//! Space dragons (missions 6-8, docs/re/dragons.md): `Animal_SpaceDragon` placements from the mission JSON, spawned as space
//! animals (so the rules' owners, visibility and volumes work on them) plus a `Dragon` brain: stance, attack orders, damage threshold
//! (past it the dragon breaks off to its border-zone return point), fire breath and roars. A dragon moves on the waypoint follower ships
//! use (#951): its scripted path and attack pass are its waypoints, clamped to its border zone (`border::Zone`) when given, and its
//! flee point too, unclamped; its own flight (`fly`) moves it.
//! Data: `environment.dragon` (Animal_SpaceDragon.wot and Gun_DragonBreath.wot via tools/export_environment.py) for its brain, and
//! the class `Animal_SpaceDragon` (`ships/Animal_SpaceDragon/ship.json`) for its damage sections: a dragon carries `Health` and takes
//! every hit through the one hit routine (#950). It is never destroyed: at 0 it stays in the world and flees.
//! Decoded (docs/re/dragons.md): flee test, stances, target scan and the fly-through attack. PROVISIONAL: firing conditions and the
//! Neutral/Persistent target filter.
use bevy::math::ops;
use bevy::math::ops::FloatPow;
use bevy::prelude::*;
use serde_json::Value;

use crate::campaign::MissionShip;
use crate::combat::{Class, Health, Library};
use crate::environment::SpaceAnimal;
use crate::rules::Stance;
use crate::{Scenario, Ship, game_to_bevy};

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
    /// A looping path's points, as clamped when it was given: the follower starts them again once it has run out.
    looping: Option<Vec<Vec3>>,
    /// Its class in the library (`Animal_SpaceDragon`); `None` when the import has none (`Dragon::class` falls back).
    class: Option<usize>,
    /// Current target: set by the scan or an attack order, kept while nothing nearer is in range.
    target: Option<Entity>,
    /// Attack pass: the point flown through after the target, and the time the pass began.
    pass: Option<Vec3>,
    pass_start: f32,
    cooldown: f32,
    /// What the last decision asked of the movement: velocity to fly and, when set, the heading to turn toward.
    drive: Vec3,
    face: Option<f32>,
    roar_in: f32,
    roars: usize,
    /// The mission's `environment.dragon`, read once at spawn.
    def: std::sync::Arc<DragonDef>,
}

/// A mission's `environment.dragon`: what every dragon of it flies, sees, breathes and roars with. Lenient, as the per-tick reads
/// it replaces were: a missing or mistyped field takes its default.
#[derive(Debug, Clone, PartialEq)]
pub struct DragonDef {
    pub max_speed: f32,
    pub sight: f32,
    pub muzzle: f32,
    pub reload: f32,
    pub range: f32,
    pub bullet: String,
    /// The breath's own sound, played at the mouth.
    pub breath_sound: Option<String>,
    /// Roars, played in turn.
    pub sounds: Vec<String>,
    pub sound_distance: f32,
    /// Seconds between roars (low, high).
    pub sound_interval: (f32, f32),
}
impl DragonDef {
    pub fn from_json(def: &Value) -> Self {
        let num = |v: &Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
        let gun = &def["gun"];
        DragonDef {
            max_speed: num(&def["physics"]["MaxSpeed"], 12.0),
            sight: num(&def["sight"], 500.0),
            muzzle: num(&gun["muzzle"], 40.0),
            reload: num(&gun["reload"], 10.0),
            range: num(&gun["range"][2], 60.0),
            bullet: gun["bullet"].as_str().unwrap_or(BREATH).to_string(),
            breath_sound: gun["sound"].as_str().map(String::from),
            sounds: def["sounds"].as_array().into_iter().flatten().map(|s| s.as_str().unwrap_or_default().to_string()).collect(),
            sound_distance: num(&def["sound_distance"], 700.0),
            sound_interval: (num(&def["sound_interval"][0], 7.0), num(&def["sound_interval"][1], 13.0)),
        }
    }
}
impl Default for DragonDef {
    fn default() -> Self {
        DragonDef::from_json(&Value::Null)
    }
}
/// The dragon's class: one 'Dragon Scale' section, no core (docs/re/dragons.md).
pub const CLASS: &str = "Animal_SpaceDragon";

/// The class an import made before the dragon was exported as a class falls back to: the retail class's one section (Dragon Scale,
/// 500 hit points, vital to nothing) and no core (docs/re/dragons.md).
fn fallback() -> &'static Class {
    static FALLBACK: std::sync::LazyLock<Class> = std::sync::LazyLock::new(|| Class {
        sections: vec![crate::data::Section { label: "default".into(), material: "Dragon Scale".into(), hp: 500.0, ..default() }],
        core_hp: 0.0,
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
    /// An Aggressive dragon with no orders (test worlds), of the fallback class.
    #[cfg(test)]
    pub(crate) fn test() -> Dragon {
        Dragon {
            stance: Stance::Aggressive,
            threshold: 1.0,
            attack: vec![],
            zone: default(),
            waypoints: vec![],
            looping: None,
            class: None,
            target: None,
            pass: None,
            pass_start: 0.0,
            cooldown: 0.0,
            drive: Vec3::ZERO,
            face: None,
            roar_in: 4.0,
            roars: 0,
            def: default(),
        }
    }
    /// Its current target.
    pub fn target(&self) -> Option<Entity> {
        self.target
    }
    /// Its class: the library's `Animal_SpaceDragon`, else the fallback.
    pub fn class<'a>(&self, lib: &'a Library) -> &'a Class {
        self.class.and_then(|c| lib.classes.get(c)).unwrap_or_else(|| fallback())
    }
    /// `Follow Path` on the follower, as a ship's (`Ship::set_course`): every point clamped to the zone from `pos`, the course started
    /// at the point nearest `pos` when `closest`; a loop starts the whole clamped path again once it has run out.
    pub fn set_course(&mut self, pos: Vec3, points: &[Vec3], closest: bool, looping: bool) {
        let full: Vec<Vec3> = points.iter().map(|p| self.zone.clamp(pos, *p)).collect();
        let from = if closest { crate::nearest(0..full.len(), pos, |i| full[*i]).unwrap_or(0) } else { 0 };
        self.waypoints = full[from..].to_vec();
        self.looping = looping.then_some(full);
    }
    /// The flee test, redone every tick: no latch and no healing, so raising the threshold re-engages it. A dragon at 0 keeps fleeing
    /// at the default threshold.
    pub fn flees(&self, class: &Class, hp: &Health) -> bool {
        lost(class, hp) >= self.threshold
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
    let parsed = std::sync::Arc::new(DragonDef::from_json(def));
    for d in list {
        let group = d["group"].as_str().unwrap_or("Dragons");
        let pos = game_to_bevy(&d["pos"]);
        let forward = crate::scenario::game_rotation(&d["rot"]) * Vec3::NEG_Z;
        let heading = crate::geom::heading_of(forward);
        let id = d["id"].as_i64().unwrap_or(-1);
        let animal = SpaceAnimal::new(group, 9.0, Vec3::ZERO, id.max(0) as u64, true);
        commands.spawn((
            Scenario,
            animal,
            Dragon {
                stance: Stance::Aggressive,
                threshold: 1.0,
                attack: vec![],
                zone: default(),
                waypoints: vec![],
                looping: None,
                class,
                target: None,
                pass: None,
                pass_start: 0.0,
                cooldown: 0.0,
                drive: Vec3::ZERO,
                face: None,
                roar_in: 4.0 + (id.rem_euclid(5)) as f32,
                roars: id.max(0) as usize,
                def: parsed.clone(),
            },
            Health::new(model),
            crate::data::scene(assets, &format!("{scene}.glb")),
            crate::environment::Clip::load(assets, &format!("{scene}.glb")),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(heading)),
            Visibility::Inherited,
        ));
    }
}

/// Gravity-affected breath: the launch direction for muzzle speed `s` to reach offset `d` (low arc), or straight if out of reach.
/// PROVISIONAL gravity on dragon breath (dragons have no gun data to derive it from).
const BREATH_G: f32 = 9.8;

fn breath_dir(d: Vec3, s: f32) -> Vec3 {
    const G: f32 = BREATH_G;
    let (r, h) = (Vec2::new(d.x, d.z).length(), d.y);
    let disc = s.squared().squared() - G * (G * r * r + 2.0 * h * s * s);
    if disc < 0.0 || r < 0.01 {
        return d.normalize_or(Vec3::NEG_Z);
    }
    let theta = ops::atan((s * s - disc.sqrt()) / (G * r));
    Vec3::new(d.x, 0.0, d.z).normalize_or_zero() * ops::cos(theta) + Vec3::Y * ops::sin(theta)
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
            tf.rotation = tf.rotation.slerp(Quat::from_rotation_y(heading), 1.0 - ops::exp(-3.0 * dt));
        }
    }
}

pub(crate) fn think(
    time: Res<Time>,
    active: Option<Res<crate::rules::BattleScript>>,
    mut dragons: Query<(Entity, &mut Dragon, &Health, &mut SpaceAnimal, &Transform, Option<&crate::scenario::SpawnIndex>), Without<Ship>>,
    ships: Query<(Entity, &Transform, &Ship, &Health, Option<&MissionShip>, Has<crate::commands::Commander>)>,
    mut sfx: MessageWriter<crate::audio::Sfx>,
    (mut shoot, table, lib): (MessageWriter<crate::combat::Shoot>, crate::alliance::Hostility, Res<crate::combat::Library>),
) {
    let Some(sc) = active.as_ref().map(|a| &a.script) else { return };
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    for (e, mut d, hp, mut animal, tf, number) in &mut dragons {
        let def = d.def.clone();
        let DragonDef { max_speed, sight, muzzle, reload, range, .. } = *def;
        if !animal.visible {
            continue;
        }
        let pos = tf.translation;
        d.zone.note(pos);
        let flees = d.flees(d.class(&lib), hp);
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
        d.cooldown -= dt;
        // Target scan (every tick, Aggressive/Persistent/Neutral; Defensive and an unknown stance name never scan): the nearest ship not
        // allied with the dragon's owner (`Alliances::alliance`: never a lifeboat; an unowned dragon, NO PLAYER, finds none), by surface
        // distance within sight, replaces the current target; with none in range the old one stays (an attack order sets it).
        const SHIP_RADIUS: f32 = 8.0; // PROVISIONAL: no ship radius exported; centre distance less the two radii
        let surface = |p: Vec3| p.distance(tf.translation) - animal.radius - SHIP_RADIUS;
        let owner = table.side_or_neutral(&animal.owner);
        let candidates = || ships.iter().filter(|s| !s.3.destroyed && s.4.is_none_or(|m| m.visible)).map(|s| (s.0, s.1.translation, s.2, s.4, s.5));
        let nearest = |pred: &dyn Fn(&Ship, Option<&MissionShip>, bool) -> bool| crate::nearest(candidates().filter(|c| pred(c.2, c.3, c.4)), tf.translation, |c| c.1);
        if matches!(d.stance, Stance::Aggressive | Stance::Persistent | Stance::Neutral)
            && let Some(t) = nearest(&|s, _, _| table.hostile(owner, crate::alliance::Party::ship(s, &lib))).filter(|t| surface(t.1) <= sight)
        {
            d.target = Some(t.0);
        }
        if d.target.is_none()
            // Never a lifeboat, whose group an order may name (mission 4's placed boats): it is everyone's friend.
            && let Some(t) = nearest(&|s, m, primary| {
                !crate::alliance::Party::ship(s, &lib).lifeboat && m.is_some_and(|m| d.attack.iter().any(|g| sc.answers(m.id, &table.owner(s.side), &m.name, primary, g)))
            })
        {
            d.target = Some(t.0);
        }
        let target = if flees || d.stance == Stance::Dummy { None } else { d.target.and_then(|t| candidates().find(|c| c.0 == t)) };
        if d.stance == Stance::Dummy {
            d.target = None;
        }
        // The follower's goal: while past its threshold it loiters at the border-zone return point (the one goal not clamped to the
        // zone); otherwise it flies through the target and out 150 beyond it (restarting after 20 s or 150 clear), or follows the
        // rules' path. A Persistent dragon only follows its scripted path. Every other goal is clamped to the zone when it is given, so
        // a dragon outside its zone is sent to its return point; nothing else steers it back.
        let attacking = target.filter(|_| d.stance != Stance::Persistent);
        let goal = if flees {
            // Each dragon its own wobble, by its spawn number (not the entity id, #369 section 3).
            let n = number.map_or(0, |n| n.0) as f32;
            let k = ops::sin_cos(now * 7.3 + n * 1.7);
            let r = (ops::sin(now * 3.1 + n).abs()) * 10.0;
            Some(d.zone.return_point.unwrap_or(pos + tf.forward() * 100.0) + Vec3::new(k.0, 0.0, k.1) * r)
        } else if let Some(t) = attacking {
            if d.pass.is_some() && (now - d.pass_start > 20.0 || surface(t.1) >= 150.0) {
                d.pass = None;
            }
            if d.pass.is_none() {
                d.pass_start = now;
            }
            if d.pass.is_none() && surface(t.1) < 4.0 {
                // PROVISIONAL: the point 150 beyond is taken along the target's heading.
                d.pass = Some(t.1 + ships.get(t.0).map_or(Vec3::NEG_Z, |s| s.1.forward().as_vec3()) * 150.0);
            }
            let to = d.pass.unwrap_or(t.1);
            Some(d.zone.clamp(pos, to))
        } else {
            // The scripted path: the follower's arrival test drops each point reached; a loop starts again from its first point.
            if d.waypoints.is_empty()
                && let Some(p) = &d.looping
            {
                d.waypoints = p.clone();
            }
            // The dragon flies level (`fly`), so a point counts as reached by its distance across, at whatever height the path has.
            let level = d.waypoints.first().map_or(pos, |p| pos.with_y(p.y));
            let speed = d.drive.length();
            crate::ship::reached(&mut d.waypoints, level, speed);
            d.waypoints.first().copied()
        };
        (d.drive, d.face) = (Vec3::ZERO, None);
        if let Some(g) = goal {
            let delta = (g - tf.translation).with_y(0.0);
            let dist = delta.length();
            let speed = if dist < 2.0 { 0.0 } else { max_speed.min(dist / dt.max(1e-3)) };
            let dir = delta.normalize_or_zero();
            d.drive = dir * speed;
            let face = attacking.filter(|_| d.pass.is_none()).map_or(dir, |t| (t.1 - tf.translation).with_y(0.0).normalize_or(dir));
            if face.length_squared() > 0.5 {
                d.face = Some(crate::geom::heading_of(face));
            }
        }
        animal.velocity = d.drive;
        // Breath: in range and roughly facing.
        if let Some(t) = target
            && d.cooldown <= 0.0
            && t.1.distance(tf.translation) <= range
        {
            let mouth = tf.translation + tf.forward() * 6.0;
            let aim = t.1 + Vec3::Y * 2.0 - mouth;
            if tf.forward().dot(aim.with_y(0.0).normalize_or_zero()) > 0.5 {
                d.cooldown = reload;
                shoot.write(crate::combat::Shoot {
                    bullet: def.bullet.clone(),
                    from: mouth,
                    vel: breath_dir(aim, muzzle) * muzzle,
                    // The breath fights for the dragon's owner.
                    side: owner,
                    shooter: e,
                    target: Some(t.0),
                    gravity: BREATH_G,
                    aim: None,
                    // The dragon breath gun's factor: never ricochets.
                    ricochet: -200.0,
                    tether: None,
                });
                if let Some(name) = &def.breath_sound {
                    sfx.write(crate::audio::Sfx { name: name.clone(), at: Some(mouth), vol: 1.0, max: 700.0 });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `environment.dragon` is read once at spawn; what it leaves out takes the defaults the per-tick reads had.
    #[test]
    fn a_dragon_definition_reads_its_fields_and_defaults() {
        let d = DragonDef::default();
        assert_eq!((d.max_speed, d.sight, d.muzzle, d.reload, d.range, d.sound_distance, d.sound_interval), (12.0, 500.0, 40.0, 10.0, 60.0, 700.0, (7.0, 13.0)));
        assert_eq!((d.bullet.as_str(), d.breath_sound.as_deref(), d.sounds.len()), (BREATH, None, 0));
        let d = DragonDef::from_json(&serde_json::json!({"physics": {"MaxSpeed": 20}, "sight": 300, "sounds": ["Roar"], "sound_interval": [1, 2],
            "gun": {"bullet": "Fire", "sound": "Whoosh", "muzzle": 50, "reload": 3, "range": [0, 0, 90]}}));
        assert_eq!((d.max_speed, d.sight, d.muzzle, d.reload, d.range, d.sound_interval), (20.0, 300.0, 50.0, 3.0, 90.0, (1.0, 2.0)));
        assert_eq!((d.bullet.as_str(), d.breath_sound.as_deref(), d.sounds.as_slice()), ("Fire", Some("Whoosh"), &["Roar".to_string()][..]));
    }
    #[test]
    fn breath_arc_reaches_close_targets_and_falls_back_straight() {
        let d = Vec3::new(30.0, 0.0, -20.0);
        let v = breath_dir(d, 40.0);
        assert!(v.y > 0.0 && (v.length() - 1.0).abs() < 1e-4);
        assert_eq!(breath_dir(Vec3::new(0.0, 0.0, -5000.0), 10.0), Vec3::NEG_Z);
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
        let e = app.world_mut().spawn((dragon, SpaceAnimal::new("Dragons", 9.0, Vec3::ZERO, 0, true), Transform::default())).id();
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

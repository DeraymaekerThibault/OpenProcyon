//! Space dragons (missions 6-8, docs/re/dragons.md): `Animal_SpaceDragon` placements from the mission JSON, spawned as space
//! animals (so the rules' paths, owners, visibility and volumes work on them) plus a `Dragon` brain: stance, attack orders,
//! damage threshold (past it the dragon breaks off to its border-zone return point), border zone, fire breath and roars.
//! Data: `environment.dragon` (Animal_SpaceDragon.wot and Gun_DragonBreath.wot via tools/export_environment.py).
//! Decoded (docs/re/dragons.md): flee test, stances, target scan and the fly-through attack. PROVISIONAL: death at 0 HP, firing
//! conditions and the Neutral/Persistent target filter.
use bevy::math::ops;
use bevy::math::ops::FloatPow;
use bevy::prelude::*;
use serde_json::Value;

use crate::campaign::MissionShip;
use crate::combat::Health;
use crate::environment::SpaceAnimal;
use crate::rules::Stance;
use crate::{Scenario, Ship, game_to_bevy};

#[derive(Component)]
pub struct Dragon {
    pub stance: Stance,
    /// 'Dragon - Set Damage Threshold': it breaks off while the fraction of its strength lost is at least this (default 1.0).
    pub threshold: f32,
    pub border: Option<String>,
    pub home: Option<Vec3>,
    pub attack: Vec<String>,
    pub hold: bool,
    pub hp: f32,
    max_hp: f32,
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
impl Dragon {
    /// An Aggressive dragon of `hp` with no orders (test worlds).
    #[cfg(test)]
    pub(crate) fn test(hp: f32) -> Dragon {
        Dragon {
            stance: Stance::Aggressive,
            threshold: 1.0,
            border: None,
            home: None,
            attack: vec![],
            hold: false,
            hp,
            max_hp: hp,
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
    /// A shell or blast struck it (combat.rs).
    pub fn hurt(&mut self, amount: f32) {
        self.hp = (self.hp - amount).max(0.0);
    }
    /// The flee test, redone every tick: no latch and no healing, so raising the threshold re-engages it.
    pub fn flees(&self) -> bool {
        1.0 - self.hp / self.max_hp.max(1.0) >= self.threshold
    }
}

pub fn plugin(app: &mut App) {
    // The dragon's decisions run after collision (step 8) and only set how it steers; the ship movement code moves it (step 7.2) next tick.
    app.add_systems(FixedUpdate, think.in_set(crate::battle::Step::Animals).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(FixedUpdate, fly.in_set(crate::battle::Step::Move).after(crate::collision::update_asteroids).run_if(in_state(crate::menu::Screen::Battle)));
}

/// The bullet a dragon breathes when the mission's `environment.dragon.gun` names none.
pub(crate) const BREATH: &str = "Bullet_DragonBreath";

pub fn spawn(commands: &mut Commands, assets: &AssetServer, data: &Value) {
    let env = &data["environment"];
    let def = &env["dragon"];
    let Some(list) = env["dragons"].as_array().filter(|l| !l.is_empty()) else { return };
    let hp = def["hp"].as_f64().unwrap_or(500.0) as f32;
    let scene = def["scene"].as_str().unwrap_or("SpaceDragon");
    let parsed = std::sync::Arc::new(DragonDef::from_json(def));
    for d in list {
        let group = d["group"].as_str().unwrap_or("Dragons");
        let pos = game_to_bevy(&d["pos"]);
        let forward = crate::scenario::game_rotation(&d["rot"]) * Vec3::NEG_Z;
        let heading = crate::geom::heading_of(forward);
        let id = d["id"].as_i64().unwrap_or(-1);
        let mut animal = SpaceAnimal::new(group, 9.0, Vec3::ZERO, id.max(0) as u64, true);
        animal.speed = parsed.max_speed;
        commands.spawn((
            Scenario,
            animal,
            Dragon {
                stance: Stance::Aggressive,
                threshold: 1.0,
                border: None,
                home: None,
                attack: vec![],
                hold: false,
                hp,
                max_hp: hp,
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
fn fly(time: Res<Time>, mut dragons: Query<(&Dragon, &SpaceAnimal, &mut Transform)>) {
    let dt = time.delta_secs();
    for (d, animal, mut tf) in &mut dragons {
        if animal.dead || !animal.visible {
            continue;
        }
        tf.translation += d.drive * dt;
        if let Some(heading) = d.face {
            tf.rotation = tf.rotation.slerp(Quat::from_rotation_y(heading), 1.0 - ops::exp(-3.0 * dt));
        }
    }
}

fn think(
    time: Res<Time>,
    active: Option<Res<crate::rules::BattleScript>>,
    fxl: Option<Res<crate::fx::FxLib>>,
    mut commands: Commands,
    mut dragons: Query<(Entity, &mut Dragon, &mut SpaceAnimal, &Transform, &mut Visibility, Option<&crate::scenario::SpawnIndex>), Without<Ship>>,
    // Spawned lifeboats are nobody's target (they carry no world state).
    ships: Query<(Entity, &Transform, &Ship, &Health, Option<&MissionShip>, Has<crate::commands::Commander>), Without<crate::lifeboats::Lifeboat>>,
    mut sfx: MessageWriter<crate::audio::Sfx>,
    (mut shoot, table): (MessageWriter<crate::combat::Shoot>, crate::alliance::Hostility),
) {
    let Some(sc) = active.as_ref().map(|a| &a.script) else { return };
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    for (e, mut d, mut animal, tf, mut vis, number) in &mut dragons {
        let def = d.def.clone();
        let DragonDef { max_speed, sight, muzzle, reload, range, .. } = *def;
        if animal.dead || !animal.visible {
            animal.paused = false;
            continue;
        }
        // Death: the strength is gone.
        if d.hp <= 0.0 {
            animal.dead = true;
            animal.visible = false;
            *vis = Visibility::Hidden;
            if let Some(fxl) = fxl.as_deref() {
                let at = Transform::from_translation(tf.translation);
                crate::fx::spawn(&mut commands, fxl, "ShipExplosion_Medium", None, at, at, true);
            }
            sfx.write(crate::audio::Sfx { name: "Animal_SpaceDragon_Impact".into(), at: Some(tf.translation), vol: 1.0, max: 2000.0 });
            continue;
        }
        let flees = d.flees();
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
        // Target scan (every tick, Aggressive/Persistent/Neutral; Defensive and an unknown stance name never scan): the nearest hostile ship
        // by surface distance within sight replaces the current target; with none in range the old one stays (an attack order sets it).
        const SHIP_RADIUS: f32 = 8.0; // PROVISIONAL: no ship radius exported; centre distance less the two radii
        let surface = |p: Vec3| p.distance(tf.translation) - animal.radius - SHIP_RADIUS;
        let candidates = || ships.iter().filter(|s| !s.3.destroyed && s.4.is_none_or(|m| m.visible)).map(|s| (s.0, s.1.translation, s.2, s.4, s.5));
        let nearest = |pred: &dyn Fn(&Ship, Option<&MissionShip>, bool) -> bool| crate::nearest(candidates().filter(|c| pred(c.2, c.3, c.4)), tf.translation, |c| c.1);
        if matches!(d.stance, Stance::Aggressive | Stance::Persistent | Stance::Neutral)
            && let Some(t) = nearest(&|s, _, _| table.hostile(table.side_or_neutral(&animal.owner), s.side)).filter(|t| surface(t.1) <= sight)
        {
            d.target = Some(t.0);
        }
        if d.target.is_none()
            && let Some(t) = nearest(&|s, m, primary| m.is_some_and(|m| d.attack.iter().any(|g| sc.answers(m.id, &table.owner(s.side), &m.name, primary, g))))
        {
            d.target = Some(t.0);
        }
        let target = if flees || d.stance == Stance::Dummy { None } else { d.target.and_then(|t| candidates().find(|c| c.0 == t)) };
        if d.stance == Stance::Dummy {
            d.target = None;
        }
        // Steering goal: while past its threshold it loiters at the border-zone return point (not clamped to the zone); otherwise
        // return inside the border zone, or fly through the target and out 150 beyond it (restarting after 20 s or 150 clear), or
        // follow the rules' path. A Persistent dragon only follows its scripted path.
        let back = d.border.as_deref().and_then(|z| crate::rules::leash(sc, z, d.home, tf.translation));
        let attacking = target.filter(|_| d.stance != Stance::Persistent);
        let goal = if flees {
            // Each dragon its own wobble, by its spawn number (not the entity id, #369 section 3).
            let n = number.map_or(0, |n| n.0) as f32;
            let k = ops::sin_cos(now * 7.3 + n * 1.7);
            let r = (ops::sin(now * 3.1 + n).abs()) * 10.0;
            Some(d.home.unwrap_or(tf.translation + tf.forward() * 100.0) + Vec3::new(k.0, 0.0, k.1) * r)
        } else if let Some(b) = back {
            Some(b)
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
            Some(d.pass.unwrap_or(t.1))
        } else if d.hold {
            Some(tf.translation)
        } else {
            None
        };
        animal.paused = goal.is_some();
        (d.drive, d.face) = (Vec3::ZERO, None);
        if let Some(g) = goal {
            let delta = (g - tf.translation).with_y(0.0);
            let dist = delta.length();
            let speed = if dist < 2.0 { 0.0 } else { max_speed.min(dist / dt.max(1e-3)) };
            let dir = delta.normalize_or_zero();
            animal.velocity = dir * speed;
            d.drive = dir * speed;
            let face = attacking.filter(|_| d.pass.is_none()).map_or(dir, |t| (t.1 - tf.translation).with_y(0.0).normalize_or(dir));
            if face.length_squared() > 0.5 {
                d.face = Some(crate::geom::heading_of(face));
            }
        }
        // Breath: in range and roughly facing.
        if let Some(t) = target
            && d.cooldown <= 0.0
            && t.1.distance(tf.translation) <= range
        {
            let mouth = tf.translation + tf.forward() * 6.0;
            let aim = t.1 + Vec3::Y * 2.0 - mouth;
            if tf.forward().dot(aim.with_y(0.0).normalize_or_zero()) > 0.5 {
                d.cooldown = reload;
                // The breath fights for the dragon's player (hostile to every ship when it has none).
                let side = table.side_of(&animal.owner).unwrap_or(crate::scenario::HOSTILE_TO_ALL);
                shoot.write(crate::combat::Shoot {
                    bullet: def.bullet.clone(),
                    from: mouth,
                    vel: breath_dir(aim, muzzle) * muzzle,
                    side,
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
    #[test]
    fn flee_test_is_fraction_lost_at_least_threshold_and_not_latched() {
        let mut d = Dragon {
            stance: Stance::Aggressive,
            threshold: 0.75,
            border: None,
            home: None,
            attack: vec![],
            hold: false,
            hp: 500.0,
            max_hp: 500.0,
            target: None,
            pass: None,
            pass_start: 0.0,
            cooldown: 0.0,
            drive: Vec3::ZERO,
            face: None,
            roar_in: 0.0,
            roars: 0,
            def: default(),
        };
        d.hurt(374.0);
        assert!(!d.flees());
        d.hurt(1.0);
        assert!(d.flees());
        d.threshold = 0.85; // a rule raises it: the dragon re-engages at once
        assert!(!d.flees());
        d.threshold = 1.0;
        d.hurt(1000.0);
        assert_eq!(d.hp, 0.0);
        assert!(d.flees());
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
        let dragon = Dragon {
            stance: Stance::Aggressive,
            threshold: 1.0,
            border: None,
            home: None,
            attack: vec![],
            hold: false,
            hp: 500.0,
            max_hp: 500.0,
            target: None,
            pass: None,
            pass_start: 0.0,
            cooldown: 0.0,
            drive: Vec3::ZERO,
            face: None,
            roar_in: 0.0,
            roars: 0,
            def: default(),
        };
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

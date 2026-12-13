//! Mission environment: retail nebula mesh/point sets and space-whale placements, movement (`swim`) and calls.
//! PROVISIONAL: nebula energy rates and sensor occlusion.
use bevy::prelude::*;
use serde_json::Value;

use crate::{Scenario, Ship, game_to_bevy, rules::BattleScript, rules::Unit};

struct SensorObject {
    at: Vec3,
    sphere: (Vec3, f32),
    /// Its own scan range (a ship's sight x lookout factor, an armed base's class sight; none: it scans nothing).
    sight: Option<f32>,
    /// The owner whose fleet the ship belongs to (none: a lifeboat or no ship). The human's fleet supplies the interface's sight.
    fleet: Option<crate::Side>,
    /// Alive and not hidden by a rule (the render flag).
    shown: bool,
    /// The teams in this ship's cloak list while it is fully cloaked, the only ones that still see it (None: not fully cloaked).
    cloak: Option<Vec<crate::Side>>,
    /// Its owner's side: whose cloak knowledge its scan asks (scenery: none that any cloak knows).
    side: crate::Side,
    /// An island, base, asteroid or dock: the interface lists it by distance from the camera's focus, not by ship sight.
    scenery: bool,
}

/// Real seconds between re-tests of what the player sees (docs/re/visibility.md section 5).
pub const SIGHT_RETEST: f64 = 1.0;
/// The fade after a sighting rises (and after a loss falls) by this much per real second, between 0 and 1.
pub const SIGHT_FADE_RATE: f32 = 0.8;

/// What the player's view holds of one object: seen at the last re-test, and the fade that follows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sighting {
    seen: bool,
    fade: f32,
}

/// Frame-boundary snapshot shared by UI and target acquisition; never use camera position as an observer.
#[derive(Resource)]
pub struct Sensors {
    objects: std::collections::HashMap<Entity, SensorObject>,
    primary: Option<Entity>,
    /// The object the camera follows (the selected ship, else the primary): scenery is listed by its distance from it.
    focus: Option<Entity>,
    /// The draw-distance option, 0..1 (`scenery_range`). The remake has no such option yet: the retail default, 1.
    pub draw_distance: f32,
    /// The player's view, kept across snapshots: re-tested once a second, faded every frame.
    sightings: std::collections::HashMap<Entity, Sighting>,
    /// Real time of the last re-test (none yet: the next frame re-tests).
    retested: Option<f64>,
    /// Re-test on the next frame whatever the time (the smoke script, after it moves ships).
    pub retest_now: bool,
    /// The battle's nebulae (campaign mission or skirmish map), read from its script by `refresh_sensors`.
    nebulae: Vec<SensorNebula>,
}

/// A nebula as sight and the crew see it: its outline, whether it blocks sight, and the crew's hazard word for it.
struct SensorNebula {
    outline: crate::rules::Region,
    occludes: bool,
    hazard: Option<&'static str>,
}
impl Default for Sensors {
    fn default() -> Self {
        Sensors { objects: default(), primary: None, focus: None, draw_distance: 1.0, sightings: default(), retested: None, retest_now: false, nebulae: vec![] }
    }
}

/// How far from the camera's focus object the interface lists islands, bases and asteroids (surface distance, strictly less): 500
/// plus 500 x the draw-distance option (0..1; the retail default 1 gives 1000).
pub fn scenery_range(draw_distance: f32) -> f32 {
    500.0 + 500.0 * draw_distance
}

impl Sensors {
    /// The collision sphere (centre, radius) of a ship or base, as the sight test sees it.
    pub fn sphere(&self, e: Entity) -> Option<(Vec3, f32)> {
        self.objects.get(&e).map(|o| o.sphere)
    }
    /// Dead or hidden by a rule, as the snapshot has it (an object the snapshot does not hold is not).
    pub fn hidden(&self, e: Entity) -> bool {
        self.objects.get(&e).is_some_and(|o| !o.shown)
    }
    /// A computer scan (a captain's target and repair-dock scans, a ship's guns): the target is alive, not hidden by a rule, not fully
    /// cloaked from the observer's side, and within the observer's OWN scan range by surface distance (`geom::in_range`, at most the
    /// range). No nebula or other line test, and no sharing with fleet mates (#954).
    pub fn in_scan(&self, observer: Entity, target: Entity) -> bool {
        let (Some(from), Some(to)) = (self.objects.get(&observer), self.objects.get(&target)) else { return false };
        to.shown && to.cloak.as_ref().is_none_or(|knows| knows.contains(&from.side)) && from.sight.is_some_and(|range| crate::geom::in_range(from.sphere, to.sphere, range))
    }
    /// Whether the player's view shows the object: seen at the last once-a-second re-test, or still fading out after it was lost
    /// (and not script-hidden or dead). Interface, labels, radar, picking and the ship's own effects follow this.
    pub fn player_sees(&self, target: Entity, _mission: Option<&BattleScript>) -> bool {
        self.objects.get(&target).is_some_and(|o| o.shown) && self.sightings.get(&target).is_some_and(|s| s.seen || s.fade > 0.0)
    }
    /// A line between two objects (grapple, tow) is drawn only while the view shows both ends.
    pub fn player_sees_both(&self, a: Entity, b: Entity, mission: Option<&BattleScript>) -> bool {
        self.player_sees(a, mission) && self.player_sees(b, mission)
    }
    /// The interface's sight test as it stands this frame (what the once-a-second re-test asks; Dock and Focus ask it directly). Only
    /// the interface asks it: it depends on this machine's primary ship and camera, so the simulation never does (lock-step).
    /// - Islands, bases and asteroids: surface distance from the camera's focus object below `scenery_range` and a clear line
    ///   (nebulae); with no focus object always.
    /// - Anything else: with no primary ship always. A ship of another owner fully cloaked from the human's side is not. Otherwise the primary, then
    ///   each other ship of its fleet, supplies its own scan range: seen when the surface distance is strictly below it and no
    ///   nebula blocks the line.
    pub fn sees_now(&self, target: Entity) -> bool {
        let Some(to) = self.objects.get(&target).filter(|o| o.shown) else { return false };
        if to.scenery {
            return self
                .focus
                .and_then(|f| self.objects.get(&f))
                .is_none_or(|f| crate::geom::surface_distance(f.sphere, to.sphere) < scenery_range(self.draw_distance) && self.can_see(f.at, to.at));
        }
        let Some(from) = self.primary.and_then(|p| self.objects.get(&p)) else { return true };
        let fleet = from.fleet;
        // PROVISIONAL: the human's own fleet is exempt from the cloak drop. A cloak's list loses its owner's side at the start (until
        // its first torpedo), so the original's rule would drop the human's own cloaked ship from its menus, picking and camera.
        let own = Some(target) == self.primary || (fleet.is_some() && to.fleet == fleet);
        if !own && to.cloak.as_ref().is_some_and(|knows| !knows.contains(&from.side)) {
            return false;
        }
        self.objects.iter().any(|(e, member)| {
            (Some(*e) == self.primary || (fleet.is_some() && member.fleet == fleet))
                && member.shown
                && member.sight.is_some_and(|range| crate::geom::surface_distance(member.sphere, to.sphere) < range && self.can_see(member.at, to.at))
        })
    }
    /// One frame of the player's view, `now` and `dt` in real seconds. An object new to the snapshot that is in sight is shown at
    /// once at full fade. Otherwise every object is re-tested when more than `SIGHT_RETEST` has passed since the last re-test, and
    /// the fade moves toward 1 while seen and toward 0 while not by `SIGHT_FADE_RATE` x dt. On a re-test frame an object that was
    /// shown or is seen again takes no fade step (the original restarts its fade clock then).
    pub fn advance_sightings(&mut self, now: f64, dt: f32) {
        let retest = self.retest_now || self.retested.is_none_or(|t| now - t > SIGHT_RETEST);
        if retest {
            self.retested = Some(now);
            self.retest_now = false;
        }
        self.sightings.retain(|e, _| self.objects.contains_key(e));
        let tested: Vec<(Entity, bool)> = self.objects.keys().filter(|e| retest || !self.sightings.contains_key(e)).map(|&e| (e, self.sees_now(e))).collect();
        let mut fresh = std::collections::HashSet::new();
        for (e, seen) in tested {
            match self.sightings.entry(e) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(Sighting { seen, fade: if seen { 1.0 } else { 0.0 } });
                    fresh.insert(e);
                }
                std::collections::hash_map::Entry::Occupied(mut o) => {
                    let s = o.get_mut();
                    if s.seen || s.fade > 0.0 || seen {
                        fresh.insert(e);
                    }
                    s.seen = seen;
                }
            }
        }
        for (e, s) in &mut self.sightings {
            // A rule's hide drops the object at once; shown again, it fades in from 0.
            if !self.objects[e].shown {
                (s.seen, s.fade) = (false, 0.0);
                continue;
            }
            if fresh.contains(e) {
                continue;
            }
            s.fade = if s.seen { (s.fade + SIGHT_FADE_RATE * dt).min(1.0) } else { (s.fade - SIGHT_FADE_RATE * dt).max(0.0) };
        }
    }
}

/// After each snapshot: the player's view takes one frame (real time, so it runs on while the game is paused or sped up;
/// docs/re/visibility.md §5). It is a frame system, not a tick one, and nothing in the simulation reads it. Under `--fixed-step`
/// Bevy advances real time by one `BATTLE_TICK` per frame too, so a fixed-step run gets the same view whatever the machine's frame
/// rate (`under_fixed_step_the_view_advances_one_tick_per_frame_whatever_the_frame_rate`).
fn advance_sightings(mut sensors: ResMut<Sensors>, time: Res<Time<Real>>) {
    sensors.advance_sightings(time.elapsed_secs_f64(), time.delta_secs());
}

/// A ship's crew factor on its sight range. Retail saves store each computer ship's scan range as its WOT sight times its crew
/// factor (a Barque's 500 as 575 / 687.5 / 737.5 with Green / Average / Elite crews); ships without one use the plain sight.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ScanFactor(pub f32);

pub fn refresh_sensors(
    mut sensors: ResMut<Sensors>,
    lib: Res<crate::combat::Library>,
    ships: Query<(
        Entity,
        &Transform,
        &Ship,
        &crate::combat::Health,
        Option<&crate::campaign::MissionShip>,
        Option<&crate::cloak::Cloak>,
        Has<crate::PlayerShip>,
        Option<&ScanFactor>,
    )>,
    objects: Query<
        (
            Entity,
            &Transform,
            Option<&crate::combat::ArmedBase>,
            Option<&crate::combat::Health>,
            Option<&crate::campaign::MissionBase>,
            Option<&crate::collision::Obstacle>,
            Option<&SpaceAnimal>,
            Option<&crate::combat::Asteroid>,
            Option<&crate::docking::Dockable>,
            Option<&Visibility>,
        ),
        (Without<Ship>, Or<(With<crate::combat::ArmedBase>, With<crate::collision::Obstacle>, With<SpaceAnimal>, With<crate::combat::Asteroid>, With<crate::docking::Dockable>)>),
    >,
    active: Option<Res<crate::rules::BattleScript>>,
    orbit: Option<Res<crate::view::Orbit>>,
) {
    // ponytail: the few nebula outlines are copied every snapshot; keep them across snapshots if this shows in a profile.
    sensors.set_nebulae(active.as_ref().map_or(&Value::Null, |a| a.environment()), active.as_ref().map_or(&Value::Null, |a| a.volumes()));
    sensors.objects.clear();
    sensors.primary = None;
    let focus = orbit.and_then(|o| o.focus);
    for (e, tf, ship, health, ms, cloak, primary, scan) in &ships {
        let class = &lib.classes[ship.class];
        let (centre, radius) = class.sphere;
        sensors.objects.insert(
            e,
            SensorObject {
                at: tf.translation,
                sphere: (tf.transform_point(centre), radius * tf.scale.abs().max_element()),
                sight: (!class.is_lifeboat).then_some(class.sight * scan.map_or(1.0, |f| f.0)),
                // A lifeboat keeps its owner (#940) but is in no fleet and scans nothing.
                fleet: (!class.is_lifeboat).then_some(ship.side),
                shown: !health.destroyed && ms.is_none_or(|m| m.visible),
                // A fully cloaked ship is seen only by the sides in its list (`cloak::Cloak::known`).
                cloak: cloak.filter(|c| c.state == crate::cloak::State::Full).map(|c| c.knows.clone()),
                side: ship.side,
                scenery: false,
            },
        );
        if primary {
            sensors.primary = Some(e);
        }
    }
    for (e, tf, armed, health, base, obstacle, animal, rock, dock, vis) in &objects {
        let sphere = if let Some(base) = armed {
            let (centre, radius) = lib.classes[base.class].sphere;
            (tf.transform_point(centre), radius * tf.scale.abs().max_element())
        } else if let Some(obstacle) = obstacle {
            obstacle.sphere()
        } else {
            // shortcut: collider-free mod docks retain the previous dock-point bound until they supply collision geometry.
            let radius = animal
                .map(|a| a.radius)
                .or_else(|| rock.map(|r| r.radius))
                .unwrap_or_else(|| dock.map_or(0.0, |d| d.points.iter().map(|p| p.pos.length()).fold(0.0, f32::max) + 30.0));
            (tf.translation, radius)
        };
        sensors.objects.insert(
            e,
            SensorObject {
                at: tf.translation,
                sphere,
                sight: armed.map(|b| lib.classes[b.class].sight),
                fleet: None,
                // A rule hides a base or island by its render flag (`Visibility`), an animal by its own.
                shown: health.is_none_or(|h| !h.destroyed)
                    && animal.is_none_or(|a| a.visible)
                    && rock.is_none_or(|r| r.hp > 0.0)
                    && (animal.is_some() || vis != Some(&Visibility::Hidden)),
                cloak: None,
                side: base.map_or(crate::Side(u8::MAX), |b| b.side),
                scenery: animal.is_none(),
            },
        );
    }
    // The camera follows its focus, else the primary ship; a ship or animal focus only while the view shows it (`view::camera`).
    let followed = |f: &Entity| sensors.objects.get(f).is_some_and(|o| o.scenery || sensors.player_sees(*f, None));
    sensors.focus = focus.filter(followed).or(sensors.primary);
}

/// --script sight: exercise the shared contacts (what every view's radar draws) and sight.
fn sensor_smoke(world: &mut World) {
    let cfg = world.resource::<crate::Config>();
    if cfg.script != Some(crate::smoke::Script::Sight) || ![30, 45, 65, 85, 105, 125].contains(&cfg.frame) {
        return;
    }
    let frame = cfg.frame;
    let primary = world.query_filtered::<Entity, With<crate::PlayerShip>>().single(world).expect("sight smoke primary");
    // The fleet mate: the other ship not on the enemy side (frame 65 moves it to another owner, frame 85 back).
    let ally = world.query::<(Entity, &Ship)>().iter(world).find(|(e, s)| *e != primary && s.side != crate::Side::Enemy).expect("sight smoke requires --allies Ship_Navy_Cutter").0;
    // Sorted: query order changes when the smoke adds components (the cloak), and `enemy` must stay the same ship.
    let mut enemies: Vec<Entity> = world.query::<(Entity, &Ship)>().iter(world).filter(|(_, s)| s.side == crate::Side::Enemy).map(|(e, _)| e).collect();
    enemies.sort();
    let enemy = *enemies.first().expect("sight smoke requires an enemy");
    if frame != 30 {
        let seen = world.resource::<Sensors>().sees_now(enemy);
        let radar = !world.resource::<crate::panels::Contacts>().hostile.is_empty();
        let expected = matches!(frame, 65 | 125);
        assert_eq!(seen, expected, "sight smoke contact frame {frame}");
        // The radar only reaches ~153 units (panels.rs): the enemy shared by the far ally at frame 65 is past the rim.
        assert_eq!(radar, frame == 125, "sight smoke radar frame {frame}");
    }
    match frame {
        30 => {
            // Extra enemies (the default --enemies has two) go far out of every sight range, so only `enemy` is ever a contact.
            let parked = enemies.iter().skip(1).enumerate().map(|(i, e)| (*e, 10_000.0 + 1000.0 * i as f32));
            for (e, x) in [(primary, 0.0), (ally, 1000.0), (enemy, 2000.0)].into_iter().chain(parked) {
                world.get_mut::<Transform>(e).unwrap().translation = Vec3::X * x;
                let mut ship = world.get_mut::<Ship>(e).unwrap();
                ship.speed = 0.0;
                crate::helm::halt(&mut ship);
                world.entity_mut(e).insert(crate::ship::HoldPosition).remove::<crate::combat::GunStates>();
            }
        }
        45 => world.get_mut::<Transform>(enemy).unwrap().translation = Vec3::X * 1100.0,
        // An allied ship of another owner shares no sight.
        65 => {
            let unrelated = crate::Side(7);
            world.resource_mut::<crate::alliance::Alliances>().set(unrelated, crate::Side::Player, true);
            world.get_mut::<Ship>(ally).unwrap().side = unrelated;
        }
        85 => {
            world.get_mut::<Ship>(ally).unwrap().side = crate::Side::Player;
            // The rules' 'AI Can Override' FALSE: the cloak AI would drop a cloak on a ship whose guns the smoke removed (#418).
            let mut cloak = crate::cloak::Cloak::new(true);
            cloak.ai_modify = false;
            world.entity_mut(enemy).insert(cloak);
        }
        105 => {
            world.entity_mut(enemy).remove::<crate::cloak::Cloak>();
            world.get_mut::<Transform>(enemy).unwrap().translation = Vec3::X * 120.0;
        }
        125 => info!("sight ECS/UI smoke passed: range loss/reveal, fleet sharing, unrelated ally, cloak and radar"),
        _ => unreachable!(),
    }
    // The steps are a few frames apart, not the once-a-second re-test: show each step's result on the next frame.
    world.resource_mut::<Sensors>().retest_now = true;
}

/// The swim or wing-beat clip baked into an animal's model (tools/skin.py, docs/re/effects.md "Animal skeletons"), or every glTF
/// clip of a mod's scenery model (cranes, flags, beacons), all looped together.
#[derive(Component)]
pub struct Clip {
    pub clips: Vec<Handle<AnimationClip>>,
    /// The entity holding the clips' player and the graph nodes playing them, once the model has spawned.
    player: Option<(Entity, Vec<AnimationNodeIndex>)>,
    /// A whale's clip has been moved to the start phase its first tick drew (`Swim::draw`).
    phased: bool,
}
impl Clip {
    pub fn load(assets: &AssetServer, file: &str) -> Self {
        Clip { clips: vec![assets.load(GltfAssetLabel::Animation(0).from_asset(crate::data::model(file)))], player: None, phased: false }
    }
    /// Every clip in a scenery model, or None when it has none (all retail scenery: its clips are `data/animations.json`).
    pub fn scenery(assets: &AssetServer, file: &str) -> Option<Self> {
        let path = crate::data::model(file);
        let bytes = std::fs::read(crate::assets_dir().join(&path)).ok()?;
        let n = crate::data::glb_json(&bytes)?.0["animations"].as_array().map_or(0, Vec::len);
        (n > 0).then(|| Clip { clips: (0..n).map(|i| assets.load(GltfAssetLabel::Animation(i).from_asset(path.clone()))).collect(), player: None, phased: false })
    }
}

/// Starts an animal's clip once its model has spawned (the glTF loader puts the player on the skeleton root): looped, from a
/// phase of its own. A whale's clip is then moved to the phase its first tick drew (`clip_rates`); a dragon's phase comes from the
/// entity (PROVISIONAL: the original draws a random start in [0, duration)).
fn play_clips(
    mut commands: Commands,
    mut players: Query<(Entity, &mut AnimationPlayer), Added<AnimationPlayer>>,
    parents: Query<&ChildOf>,
    mut clips: Query<&mut Clip>,
    assets: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    for (e, mut player) in &mut players {
        let Some(owner) = parents.iter_ancestors(e).find(|a| clips.contains(*a)) else { continue };
        let mut clip = clips.get_mut(owner).unwrap();
        let (graph, nodes) = AnimationGraph::from_clips(clip.clips.iter().cloned());
        let phase = (owner.to_bits().wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f32 / (1u64 << 24) as f32;
        for (node, h) in nodes.iter().zip(&clip.clips) {
            let duration = assets.get(h).map_or(0.0, |c| c.duration());
            player.play(*node).repeat().seek_to(phase * duration);
        }
        commands.entity(e).insert(AnimationGraphHandle(graphs.add(graph)));
        clip.player = Some((e, nodes));
    }
}

/// The clip's rate (the original's rules): a dragon beats its wings at 0.2 x its speed, held between 0.8 and 1.3; a whale swims
/// at 1 while its physics runs (|throttle| at least 0.01) and holds its pose while it does not. A whale's clip starts from the phase
/// its first tick drew, a fraction of the clip's length.
fn clip_rates(mut animals: Query<(&mut Clip, &SpaceAnimal, Option<&swim::Swim>)>, mut players: Query<&mut AnimationPlayer>, assets: Res<Assets<AnimationClip>>) {
    for (mut clip, animal, whale) in &mut animals {
        let Some((e, nodes)) = clip.player.clone() else { continue };
        let Ok(mut player) = players.get_mut(e) else { continue };
        if let Some(phase) = whale.and_then(|w| w.phase).filter(|_| !clip.phased) {
            for (node, h) in nodes.iter().zip(&clip.clips) {
                let duration = assets.get(h).map_or(0.0, |c| c.duration());
                if let Some(active) = player.animation_mut(*node) {
                    active.seek_to(phase * duration);
                }
            }
            clip.phased = true;
        }
        let Some(active) = player.animation_mut(nodes[0]) else { continue };
        let rate = match whale {
            Some(w) => f32::from(u8::from(w.moving())),
            None => (0.2 * animal.velocity.length()).clamp(0.8, 1.3),
        };
        active.set_speed(rate);
    }
}

#[derive(Component)]
pub struct SpaceAnimal {
    pub home: String,
    pub owner: String,
    pub visible: bool,
    pub radius: f32,
    /// How it moves this tick (a whale's physics velocity while it swims, a dragon's drive): what guns lead it by.
    pub velocity: Vec3,
    /// 'Report spotting' (`environment.whale` / `.dragon` `report_spotting`, absent = true): whether the lookout announces it (#913).
    pub report: bool,
    call_in: f32,
    calls: usize,
}
impl SpaceAnimal {
    pub fn new(home: &str, radius: f32, id: u64, visible: bool) -> Self {
        SpaceAnimal { home: home.into(), owner: home.into(), visible, radius, velocity: Vec3::ZERO, report: true, call_in: 3.0 + (id % 7) as f32, calls: id as usize }
    }
    pub fn unit(&self, e: Entity, tf: &Transform) -> Unit {
        Unit {
            name: self.home.as_str().into(),
            owner: self.owner.as_str().into(),
            groups: vec![self.home.as_str().into()],
            visible: self.visible,
            ..Unit::new(e, -1, tf.translation)
        }
    }
}

/// On a ship's own running effect (and wake) while the local player's group does not see the ship: it keeps running, it is not drawn.
#[derive(Component)]
pub struct Unseen;

/// The original switches a ship's own effects off while the player's group does not see the ship and on again when it does:
/// engine exhausts, wakes, damage smoke, fires and the other effects the ship carries. The hull itself is still drawn, and one-shot
/// effects (hits, muzzle flashes) are not touched (docs/re/visibility.md section 5). A sunk ship keeps its effects (not read).
/// Not retail: the console's free camera (`cam free`) is a developer view of the whole battle, so it draws every ship's effects.
#[expect(clippy::type_complexity, reason = "Bevy query filters spelled out where they are used")]
pub fn mark_unseen_ship_effects(
    mut commands: Commands,
    sensors: Res<Sensors>,
    mission: Option<Res<BattleScript>>,
    dev: Option<Res<crate::rules::console::DevView>>,
    ships: Query<&crate::combat::Health, With<Ship>>,
    mut fx: Query<(Entity, &ChildOf, &mut Visibility, Has<Unseen>), (With<crate::fx::Fx>, Without<crate::combat::Transient>, Without<crate::wake::Wake>)>,
    mut wakes: Query<(Entity, &crate::wake::Wake, &mut Visibility, Has<Unseen>), Without<crate::fx::Fx>>,
) {
    let free_cam = dev.is_some_and(|d| d.free_cam);
    let unseen = |ship: Entity| !free_cam && ships.get(ship).is_ok_and(|h| !h.destroyed && !sensors.player_sees(ship, mission.as_deref()));
    let mut set = |e: Entity, vis: &mut Visibility, marked: bool, hide: bool| {
        let want = if hide { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
        match (marked, hide) {
            (false, true) => {
                commands.entity(e).insert(Unseen);
            }
            (true, false) => {
                commands.entity(e).remove::<Unseen>();
            }
            _ => {}
        }
    };
    for (e, parent, mut vis, marked) in &mut fx {
        if ships.contains(parent.parent()) {
            set(e, &mut vis, marked, unseen(parent.parent()));
        }
    }
    for (e, wake, mut vis, marked) in &mut wakes {
        set(e, &mut vis, marked, unseen(wake.ship()));
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Sensors>()
        .add_systems(
            PreUpdate,
            (sensor_smoke, refresh_sensors, advance_sightings)
                .chain()
                .after(crate::smoke::fleet_smoke)
                .before(crate::panels::hud_input)
                .run_if(in_state(crate::menu::Screen::Battle)),
        )
        .add_systems(FixedUpdate, refresh_sensors.in_set(crate::BattleSet::Sense).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(FixedUpdate, update.in_set(crate::battle::Step::Move).before(crate::combat::asteroid_motion).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(Update, (current_fx, flow_currents, mark_unseen_ship_effects).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(Update, (play_clips, clip_rates).chain());
}

/// An animal definition's 'Report spotting' (`report_spotting`): false means the lookout never announces it; absent (an import from
/// before #913, a mod) means true, as on every retail whale and dragon.
pub(crate) fn report_spotting(def: &Value) -> bool {
    def["report_spotting"].as_bool().unwrap_or(true)
}

/// The space whales and dragons a rule file names. They start visible, as every placed object does (#939); a map that hides them does
/// so with its own world-start rules (missions 1 and 2).
pub fn spawn(commands: &mut Commands, assets: &AssetServer, lib: &crate::combat::Library, data: &Value) {
    crate::dragons::spawn(commands, assets, lib, data);
    let env = &data["environment"];
    let whale = &env["whale"];
    let animals = env["animals"].as_array().cloned().unwrap_or_default();
    // An import from before skirmish maps exported their whale has none: no whales rather than a panic.
    let animals = if whale["scene"].is_string() { animals } else { vec![] };
    // The hull (an import from before #962 has none: the spec's rounded values) and the collision box, in Bevy axes.
    let hull = swim::Hull::from_json(&whale["physics"]);
    let (a, b) = (game_to_bevy(&whale["min"]), game_to_bevy(&whale["max"]));
    let bounds = [a.min(b), a.max(b)];
    let report = report_spotting(whale);
    for a in &animals {
        let home = a["group"].as_str().expect("animal group");
        let pos = game_to_bevy(&a["pos"]);
        let id = a["id"].as_u64().unwrap_or(0);
        let forward = crate::scenario::game_rotation(&a["rot"]) * Vec3::NEG_Z;
        let heading = crate::geom::heading_of(forward);
        commands.spawn((
            Scenario,
            SpaceAnimal { report, ..SpaceAnimal::new(home, (bounds[1] - bounds[0]).length() / 2.0, id, true) },
            swim::Swim::new(hull, bounds, heading),
            crate::data::scene(assets, &format!("{}.glb", whale["scene"].as_str().expect("whale scene"))),
            Clip::load(assets, &format!("{}.glb", whale["scene"].as_str().expect("whale scene"))),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(heading)),
            Visibility::Inherited,
        ));
    }
}

/// '*State Init* Setup Etherium Current': a stream along a mission path. Constants from `Terrain_Etherium_Current.wot`
/// (custom info Magnitude 25000, Radius 60). The push on an object is the path's segments within the radius, each weighted by how
/// close the object is, summed and normalised, times the magnitude (`push`); `field.rs` applies it to visible ships and torpedoes
/// through the field routine and turns the hull (docs/re/nebula-landmark.md "Etherium currents").
#[derive(Component)]
pub struct Current {
    path: Vec<Vec3>,
    /// Not retail: the mission rule `OP Etherium Current` names a current by its path, sets its strength (a multiple of `CURRENT_FORCE`) and
    /// its lane (`radius`, half the width), and switches it off. A retail current has no name, strength 1, `CURRENT_RADIUS` and is on.
    name: String,
    strength: f32,
    radius: f32,
    on: bool,
}
pub const CURRENT_FORCE: f32 = 25000.0;
pub const CURRENT_RADIUS: f32 = 60.0;
impl Current {
    /// Flows from the first authored point toward the last: in Mission 4 Nelson's fleet leaves "to the frontier" along the current
    /// on 'Nelson exit route', which runs the same way as 'Mucullough path'.
    pub fn new(path: Vec<Vec3>) -> Self {
        Current { path, name: String::new(), strength: 1.0, radius: CURRENT_RADIUS, on: true }
    }
    /// Not retail: the current the mission rule `OP Etherium Current` finds again by the name of its path.
    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Not retail: `strength` multiplies the force, `width` is the lane's full width (twice the radius) and `on` switches the push and the
    /// ribbon; `None` leaves that setting as it is.
    pub fn set(&mut self, strength: Option<f32>, width: Option<f32>, on: Option<bool>) {
        self.strength = strength.map_or(self.strength, |s| s.max(0.0));
        self.radius = width.map_or(self.radius, |w| (w / 2.0).max(0.0));
        self.on = on.unwrap_or(self.on);
    }
    pub fn is_on(&self) -> bool {
        self.on
    }
    /// The weighted flow at `p`: over every segment of the path (point i-1 to point i, its ends included) whose closest point is
    /// nearer than the radius (3-D), (point i - point i-1) x (1 - d / radius), summed; the vertical part dropped.
    pub fn flow(&self, p: Vec3) -> Vec3 {
        self.path
            .windows(2)
            .filter_map(|w| {
                let d = crate::geom::segment_distance(p, w[0], w[1]);
                (d < self.radius).then(|| (w[1] - w[0]) * (1.0 - d / self.radius))
            })
            .sum::<Vec3>()
            .with_y(0.0)
    }

    /// The push at `p`: the unit direction of the [`Current::flow`] and the force's size (Magnitude x the rules' strength); None
    /// where the current is off or the flow is zero.
    pub fn push(&self, p: Vec3) -> Option<(Vec3, f32)> {
        if !self.on {
            return None;
        }
        Some((self.flow(p).try_normalize()?, CURRENT_FORCE * self.strength))
    }

    /// The push at `p` as one force vector (zero where there is none).
    pub fn force(&self, p: Vec3) -> Vec3 {
        self.push(p).map_or(Vec3::ZERO, |(unit, magnitude)| unit * magnitude)
    }
}

#[derive(Component)]
pub struct CurrentRibbon(pub f32);

/// RiverPrimitive consumes a whole point path and width, not a particle emitter.
#[cfg(test)]
fn current_mesh(path: &[Vec3]) -> Mesh {
    current_mesh_of(path, CURRENT_RADIUS)
}

/// `current_mesh` for a lane of the given radius (`OP Etherium Current` sets one).
pub(crate) fn current_mesh_of(path: &[Vec3], radius: f32) -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};
    let mut positions = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    let mut distance = 0.0;
    for (i, p) in path.iter().enumerate() {
        let before = path[i.saturating_sub(1)];
        let after = path[(i + 1).min(path.len() - 1)];
        let direction = (after - before).with_y(0.0).normalize_or(Vec3::NEG_Z);
        let side = Vec3::new(-direction.z, 0.0, direction.x) * radius;
        distance += p.distance(before);
        positions.extend([(*p - side).to_array(), (*p + side).to_array()]);
        uv.extend([[0.0, distance / (radius * 4.0)], [1.0, distance / (radius * 4.0)]]);
        if i > 0 {
            let k = (2 * i) as u32;
            indices.extend([k - 2, k, k - 1, k - 1, k, k + 1]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; positions.len()]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// EtheriumRiver authors two textured river layers; UV speeds remain provisional.
fn current_fx(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<crate::fx::EffectMaterial>>,
    changed: Query<(Entity, &Current), Changed<Current>>,
    // Not retail: a current the mission rules changed (`OP Etherium Current`) gets its ribbons built again, hidden when it is off.
    ribbons: Query<(Entity, &ChildOf), With<CurrentRibbon>>,
) {
    use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
    for (e, c) in &changed {
        if c.path.len() < 2 {
            continue;
        }
        for (ribbon, _) in ribbons.iter().filter(|(_, parent)| parent.parent() == e) {
            commands.entity(ribbon).despawn();
        }
        let texture = assets
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_v: ImageAddressMode::Repeat, ..ImageSamplerDescriptor::linear() });
            })
            .load("fx/tex/current.png");
        let mesh = meshes.add(current_mesh_of(&c.path, c.radius));
        for (layer, speed) in [0.15, 0.25].into_iter().enumerate() {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(materials.add(crate::fx::additive_material(texture.clone()))),
                Transform::from_xyz(0.0, layer as f32 * 0.01, 0.0),
                CurrentRibbon(speed),
                bevy::camera::visibility::NoFrustumCulling,
                ChildOf(e),
            ));
        }
        commands.entity(e).insert((Transform::default(), if c.on { Visibility::Inherited } else { Visibility::Hidden }));
    }
}

fn flow_currents(time: Res<Time>, mut materials: ResMut<Assets<crate::fx::EffectMaterial>>, ribbons: Query<(&CurrentRibbon, &MeshMaterial3d<crate::fx::EffectMaterial>)>) {
    for (ribbon, handle) in &ribbons {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.base.uv_transform.translation.y = -(time.elapsed_secs() * ribbon.0).fract();
        }
    }
}

/// The whales, each tick in creation order: the draws of a new whale (its clip's phase and its bob's start); then, while it is shown,
/// its physics step (`swim::Swim::step`), its think when its 0.5 s clock is due (`swim::Swim::think`; the clock starts at its first shown
/// tick, as a dragon's), and its calls. A hidden whale neither moves nor thinks (PROVISIONAL, as before #962).
fn update(
    time: Res<Time>,
    active: Option<Res<crate::rules::BattleScript>>,
    mut rng: Option<ResMut<crate::combat::SimRng>>,
    spawn_order: Query<&crate::scenario::SpawnIndex>,
    mut animals: Query<(Entity, &mut SpaceAnimal, &mut swim::Swim, &mut Transform), (Without<Ship>, Without<crate::combat::Asteroid>)>,
    mut sfx: MessageWriter<crate::audio::Sfx>,
) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    // The mission's or the skirmish map's whale (#707: a skirmish map's whales used to wait for a mission and never swam).
    let def = active.as_ref().map_or(&Value::Null, |a| &a.environment()["whale"]);
    for (e, mut animal, mut swim, mut tf) in crate::scenario::in_spawn_order(&spawn_order, animals.iter_mut(), |a| a.0) {
        if swim.phase.is_none() {
            match rng.as_deref_mut() {
                Some(rng) => swim.draw(rng),
                None => swim.phase = Some(0.0),
            }
        }
        if !animal.visible {
            continue;
        }
        let mut pos = tf.translation;
        if swim.step(&mut pos, dt) {
            tf.translation = pos;
            tf.rotation = swim.rotation();
        }
        // Its number in the battle's animal creation count (`SpawnIndex`): the think's stagger.
        if swim.follow.due(now, crate::scenario::SpawnIndex::of(&spawn_order, e).0 as usize) {
            swim.think(&mut pos);
            tf.translation = pos;
        }
        animal.velocity = swim.velocity();
        animal.call_in -= dt;
        if animal.call_in <= 0.0 {
            if let Some(sounds) = def["sounds"].as_array().filter(|a| !a.is_empty()) {
                sfx.write(crate::audio::Sfx {
                    name: sounds[animal.calls % sounds.len()].as_str().unwrap().into(),
                    at: Some(tf.translation),
                    vol: 0.6,
                    max: def["sound_distance"].as_f64().unwrap_or(400.0) as f32,
                });
            }
            animal.calls += 1;
            let lo = def["sound_interval"][0].as_f64().unwrap_or(3.0) as f32;
            let hi = def["sound_interval"][1].as_f64().unwrap_or(10.0) as f32;
            animal.call_in = lo + (hi - lo) * ((animal.calls * 17) % 101) as f32 / 100.0;
        }
    }
}

impl Sensors {
    /// Nebula clear-line test, separate from sensing range; no unverified close-range bypass.
    pub fn can_see(&self, from: Vec3, to: Vec3) -> bool {
        !self.nebulae.iter().any(|n| n.occludes && crosses(&n.outline, Vec2::new(from.x, -from.z), Vec2::new(to.x, -to.z)))
    }
    /// The crew's hazard words ("nebula", "solar_storm") for the nebulae a point is inside.
    pub fn hazards_at(&self, at: Vec3) -> impl Iterator<Item = &'static str> + '_ {
        self.nebulae.iter().filter(move |n| n.outline.contains(Vec2::new(at.x, -at.z))).filter_map(|n| n.hazard)
    }
    /// The battle's nebulae from its script's environment and volumes.
    fn set_nebulae(&mut self, environment: &Value, volumes: &Value) {
        self.nebulae = environment["nebulae"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| SensorNebula {
                outline: crate::rules::Region::from_json(&volumes[n["Polygon Name"].as_str().unwrap_or("")]),
                occludes: crate::data::wot_flag(&n["Nebula Occlusion On/Off"]),
                hazard: if n["Solar Storm Effect Name"] == "SolarStorm" { Some("solar_storm") } else { (n["Nebula Cloud Effect Name"] == "Nebula").then_some("nebula") },
            })
            .collect();
    }
}
fn crosses(polygon: &crate::rules::Region, a: Vec2, b: Vec2) -> bool {
    let points = &polygon.0;
    if points.len() < 3 {
        return false;
    }
    if polygon.contains(a) != polygon.contains(b) {
        return true;
    }
    (0..points.len()).any(|i| {
        let (c, d) = (points[i], points[(i + 1) % points.len()]);
        let ab = b - a;
        let cd = d - c;
        let denominator = ab.perp_dot(cd);
        if denominator.abs() < 1e-6 {
            return false;
        }
        let t = (c - a).perp_dot(cd) / denominator;
        let u = (c - a).perp_dot(ab) / denominator;
        (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
    })
}

pub mod swim;
#[cfg(test)]
mod tests;

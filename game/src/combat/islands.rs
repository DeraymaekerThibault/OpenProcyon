//! Island and base guns and volcanoes (docs/re/volcanoes.md, #955): the island AI and the volcano AI, each on the 0.5 s think, and
//! their guns between thinks.
use super::gunnery::{AimTarget, Launch, aim_turret, band, burst_deviation, burst_turn, launch_shell, lob_velocity, muzzle_pose};
use super::*;
use crate::alliance::Party;
use crate::geom::{in_range, surface_distance, world_sphere};

/// An island's stance (#940, #955): what its think scans for. Set only by a map's `Setup Island` (never on a volcano).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandStance {
    /// Clears its target and every gun's, and scans nothing.
    Dummy,
    /// Takes only ships, islands and dragons that hold it as their target.
    Neutral,
    /// Takes ships and islands (the default).
    #[default]
    Aggressive,
    /// Any other text (the "AI STANCE" placeholder, Defensive, a typo): no scan, never a target, never fires.
    Unknown,
}

impl IslandStance {
    /// The stance a `Setup Island`'s 'AI Stance' text names: the three names exactly, anything else Unknown. (A missing field is the
    /// setup's business: it sets Aggressive.)
    pub fn parse(text: &str) -> Self {
        match text {
            "Stance_Aggressive" => Self::Aggressive,
            "Stance_Neutral" => Self::Neutral,
            "Stance_Dummy" => Self::Dummy,
            _ => Self::Unknown,
        }
    }
}

/// How a map's 'Setup Island' makes the island's guns shoot: `accuracy` is the factor F on the gun's burst spread (docs/re/volcanoes.md;
/// 0 = perfect aim) and `stance` what its think scans for. The default is what an island no setup action touches has: F 0, Aggressive.
/// A volcano reads only `accuracy`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct IslandGunnery {
    pub accuracy: f32,
    pub stance: IslandStance,
}

/// What one island or volcano AI keeps between thinks (every armed island has one).
#[derive(Component, Default)]
pub struct IslandMind {
    clock: Option<crate::ship::ThinkClock>,
    /// An island's held target (a ship, island or dragon).
    target: Option<Entity>,
    /// A friendly ship lay on the line to the target at the last think: the guns hold fire until the next.
    hold: bool,
    /// A volcano's last aim point (and the ship it was aimed at, if any).
    aim: Option<AimTarget>,
}

impl IslandMind {
    /// The island's held target.
    pub fn target(&self) -> Option<Entity> {
        self.target
    }
}

/// A body an island may take for its target (or a volcano aim at), as this tick's snapshot has it.
struct Body<'a> {
    entity: Entity,
    kind: Kind,
    party: Party,
    /// World bounding sphere (`Class::sphere`).
    sphere: (Vec3, f32),
    /// Its position (a volcano's candidate test and aim).
    at: Vec3,
    /// Where guns aim (a ship's centre; a base's aim point, else its position; a dragon's position), with its velocity for the lead.
    aim: AimTarget,
    /// The render flag: a rule has not hidden it.
    shown: bool,
    alive: bool,
    cloak: Option<&'a crate::cloak::Cloak>,
    /// What it holds as its own target (a ship's slot, a dragon's target; an island's is in the minds).
    holds: Option<Entity>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ship,
    Island,
    Dragon,
}

impl Body<'_> {
    /// Passes the scan filter of a scanner of side `side`: drawn, and not a fully cloaked ship the side does not know.
    fn seen_by(&self, side: Side) -> bool {
        self.shown && !self.cloak.is_some_and(|c| c.hidden_from(side))
    }
}

/// Chance a volcano with no ship in range lobs a shell at a ring point anyway, and that one with ships aims at the ship it picked.
const VOLCANO_IDLE_SHOT: f32 = 0.01;
const VOLCANO_SHIP_SHOT: f32 = 0.25;
/// A volcano's candidate range in its own bounding radii (centre distance).
const VOLCANO_REACH: f32 = 4.0;

/// A volcano's ring point (docs/re/volcanoes.md): a radius R + 3R x w, then a random direction whose horizontal part, times the
/// radius, is the offset from the centre; at height 0. Four draws.
fn ring_point(centre: Vec3, radius: f32, rng: &mut Rng) -> Vec3 {
    let r = radius + 3.0 * radius * rng.f();
    let v = rng.direction();
    // The direction's game (x, y) across the plane: Bevy x, -z.
    Vec3::new(centre.x + v.x * r, 0.0, centre.z - v.y * r)
}

/// The volcano's pick at one think from `ships` (the candidates, in creation order): none (and no shot) or the point every gun of its
/// first bank is told to fire at, with the ship it is aimed at.
fn volcano_pick(centre: Vec3, radius: f32, ships: &[(Entity, Vec3)], rng: &mut Rng) -> Option<(Vec3, Option<Entity>)> {
    if ships.is_empty() {
        return (rng.f() <= VOLCANO_IDLE_SHOT).then(|| (ring_point(centre, radius, rng), None));
    }
    let &(ship, at) = rng.pick(ships);
    Some(if rng.f() <= VOLCANO_SHIP_SHOT { (at.with_y(0.0), Some(ship)) } else { (ring_point(centre, radius, rng), None) })
}

/// Island gun towers and volcanoes (docs/re/volcanoes.md, #955). Every 0.5 s (`ship::ThinkClock`, staggered by the creation number
/// among its own kind) each AI thinks:
///
/// - an island or base by its stance: Dummy clears its target; with a live gun, Neutral and Aggressive scan their candidates hostile to
///   the owner, seen by it and alive for the nearest within the class's scan range (`Class::sight`, by surface distance, `geom::in_range`),
///   which replaces the held target (none found: the held one stays); then a held target that has turned friendly is dropped, and a
///   friendly ship on the line to it holds fire until the next think. Between thinks every gun shoots the held target on its own range,
///   arc and reload.
/// - a volcano (an island class: `SceneryKind::Island`) by its own rule, no stance and no relation test: a random ship within 4 times
///   its bounding radius by centre distance, aimed at a quarter of the time, else a ring point; with none, a ring point one think in a
///   hundred. Only the guns of its first bank fire, each by its own reload once on the point.
///
/// A dead island (#950) does nothing; a hidden one still thinks and fires.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: the island AIs read ships, islands and dragons and fire their guns")]
pub(super) fn base_fire(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    fxl: Res<FxLib>,
    look: Res<Look>,
    (mut rng, spawn_order): (ResMut<SimRng>, Query<&crate::scenario::SpawnIndex>),
    mut sfx: MessageWriter<Sfx>,
    mut fired: MessageWriter<Fired>,
    table: crate::alliance::Viewer,
    mut bases: Query<
        (Entity, &Transform, &crate::campaign::MissionBase, &ArmedBase, &Health, &mut GunStates, Option<&IslandGunnery>, Option<&Visibility>, &mut IslandMind),
        Without<GunPart>,
    >,
    ships: Query<(Entity, &Transform, &Ship, &Health, Option<&crate::campaign::MissionShip>, &crate::ship::TargetSlot, Option<&crate::cloak::Cloak>)>,
    dragons: Query<(Entity, &Transform, &crate::dragons::Dragon, &crate::environment::SpaceAnimal, &Health), (Without<Ship>, Without<GunPart>)>,
    mut parts: Query<&mut Transform, (With<GunPart>, Without<Ship>)>,
    globals: Query<&ChildOf, With<GunPart>>,
) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    let ship_bodies = ships.iter().map(|(entity, tf, ship, h, m, slot, cloak)| {
        let class = &lib.classes[ship.class];
        let position = tf.transform_point(class.centre);
        Body {
            entity,
            kind: Kind::Ship,
            party: Party::ship(ship, &lib),
            sphere: world_sphere(class.sphere, tf),
            at: tf.translation,
            aim: AimTarget { entity, position, velocity: tf.rotation * Vec3::NEG_Z * ship.speed },
            shown: m.is_none_or(|m| m.visible),
            alive: !h.destroyed,
            cloak,
            holds: slot.target(),
        }
    });
    let island_bodies = bases.iter().map(|(entity, tf, base, armed, h, _, _, v, mind)| {
        let class = &lib.classes[armed.class];
        let position = base_aim_point(class, h, None).map_or(tf.translation, |p| tf.transform_point(p));
        let aim = AimTarget { entity, position, velocity: Vec3::ZERO };
        Body {
            entity,
            kind: Kind::Island,
            party: base.side.into(),
            sphere: world_sphere(class.sphere, tf),
            at: tf.translation,
            aim,
            shown: v != Some(&Visibility::Hidden),
            alive: !h.destroyed,
            cloak: None,
            holds: mind.target,
        }
    });
    let dragon_bodies = dragons.iter().map(|(entity, tf, d, animal, h)| Body {
        entity,
        kind: Kind::Dragon,
        party: table.side_or_neutral(&animal.owner).into(),
        sphere: world_sphere(d.class(&lib).sphere, tf),
        at: tf.translation,
        aim: AimTarget { entity, position: tf.translation, velocity: animal.velocity },
        shown: animal.visible,
        alive: !h.destroyed,
        cloak: None,
        holds: d.target(),
    });
    // In creation order: the volcanoes draw from the battle's stream, and their candidates are picked by index.
    let bodies = crate::scenario::in_spawn_order(&spawn_order, ship_bodies.chain(island_bodies).chain(dragon_bodies), |b| b.entity);
    let body = |e: Entity| bodies.iter().find(|b| b.entity == e);
    let order = crate::scenario::in_spawn_order(&spawn_order, bases.iter().map(|b| b.0), |e| *e);
    // Each AI's creation number among its own kind (islands, volcanoes), for its start delay.
    let volcano = |class: usize| lib.classes[class].kind.kind == crate::scenario::SceneryKind::Island;
    let mut counts = [0usize; 2];
    let numbers: Vec<usize> = order
        .iter()
        .map(|e| {
            let kind = bases.get(*e).map_or(0, |b| usize::from(volcano(b.3.class)));
            counts[kind] += 1;
            counts[kind] - 1
        })
        .collect();
    for (&me, number) in order.iter().zip(numbers) {
        let Ok((_, &tf, base, armed, health, mut states, gunnery, _, mut mind)) = bases.get_mut(me) else { continue };
        if health.destroyed {
            continue;
        }
        let class = &lib.classes[armed.class];
        let gunnery = gunnery.copied().unwrap_or_default();
        let (side, is_volcano) = (base.side, volcano(armed.class));
        let us = Party::from(side);
        let alive_gun = class.mounts.iter().any(|m| m.parent.is_none_or(|p| health.sections[p] > 0.0));
        let thinks = mind.clock.get_or_insert_with(|| crate::ship::ThinkClock::new(now, number)).due(now).is_some();
        // A volcano's think that fires asks every gun of its first bank to fire at its new aim point.
        let mut ask = false;
        if thinks && is_volcano {
            // Ships of every owner (no relation or alive test), seen by its owner, within 4R of its centre.
            let radius = class.sphere.1;
            let near: Vec<(Entity, Vec3)> =
                bodies.iter().filter(|b| b.kind == Kind::Ship && b.seen_by(side) && b.at.distance(tf.translation) <= VOLCANO_REACH * radius).map(|b| (b.entity, b.at)).collect();
            if let Some((point, ship)) = volcano_pick(tf.translation, radius, &near, &mut rng) {
                mind.aim = Some(AimTarget { entity: ship.unwrap_or(Entity::PLACEHOLDER), position: point, velocity: Vec3::ZERO });
                ask = true;
            }
        } else if thinks {
            let (mut target, mut hold) = (mind.target, mind.hold);
            match gunnery.stance {
                IslandStance::Dummy => (target, hold) = (None, false),
                IslandStance::Unknown => {}
                _ if !alive_gun => {}
                stance => {
                    let me_sphere = world_sphere(class.sphere, &tf);
                    let found = bodies
                        .iter()
                        .filter(|b| b.entity != me)
                        .filter(|b| match stance {
                            IslandStance::Neutral => b.holds == Some(me),
                            _ => b.kind != Kind::Dragon,
                        })
                        .filter(|b| table.hostile(us, b.party) && b.seen_by(side) && b.alive && in_range(me_sphere, b.sphere, class.sight))
                        .map(|b| (b.entity, surface_distance(me_sphere, b.sphere)))
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if let Some((t, _)) = found {
                        target = Some(t);
                    }
                    // PROVISIONAL: a held target that is gone or dead is dropped (the original's check of a held target is not read).
                    target = target.filter(|t| body(*t).is_some_and(|b| b.alive));
                    if let Some(t) = target.and_then(body) {
                        if table.allied(us, t.party) {
                            (target, hold) = (None, false);
                        } else {
                            let friends = bodies.iter().filter(|b| b.kind == Kind::Ship && b.entity != t.entity && table.allied(us, b.party)).map(|b| b.sphere);
                            hold = crate::line_of_fire::friend_in_line(tf.translation, t.aim.position, friends);
                        }
                    }
                }
            }
            (mind.target, mind.hold) = (target, hold);
        }
        // The guns, every tick.
        let first = class.mounts.first().map(|m| m.bank);
        let held = if is_volcano {
            mind.aim
        } else {
            // PROVISIONAL: the guns do not aim at a held target that is hidden, fully cloaked from the owner or dead (not read).
            mind.target.filter(|_| !mind.hold && gunnery.stance != IslandStance::Unknown).and_then(body).filter(|b| b.alive && b.seen_by(side)).map(|b| b.aim)
        };
        for (mount, state) in class.mounts.iter().zip(states.0.iter_mut()) {
            state.cooldown -= dt;
            state.burst_timer -= dt;
            let gun = &lib.guns[&mount.gun];
            let (mount_rot, origin) = (tf.rotation * mount.rot, tf.transform_point(mount.pos));
            let dead = mount.parent.is_some_and(|p| health.sections[p] <= 0.0);
            // Mortar towers lob at the target (PROVISIONAL: mines/grav charges on bases are not seen in the data and stay idle).
            // Not retail: a repair gun is never fired (#257).
            let usable = (!is_indirect(&lib, &mount.gun) || gun.lob.is_some()) && !fires_repair(&lib, &mount.gun);
            // A volcano fires only the guns of its first bank.
            let mine = !is_volcano || Some(mount.bank) == first;
            let aim_at = held.filter(|_| mine && !dead && !gun.point_defense && usable);
            if is_volcano {
                if ask && mine {
                    // A repeated request restarts its time-out (docs/re/gunnery.md#fire-request-time-out).
                    state.request.clear();
                    state.request.ask();
                }
                state.request.step(dt, gun.lob.is_some());
            }
            let engaged = aim_turret(state, gun, mount, mount_rot, origin, aim_at, dt, &mut parts);
            let (Some((aim_dir, distance)), Some(aim_at)) = (engaged, aim_at) else {
                state.burst_left = 0;
                continue;
            };
            let asked = !is_volcano || state.request.pending();
            if state.burst_left == 0 && state.cooldown <= 0.0 && state.aligned && asked {
                state.burst_left = gun.burst;
                state.request.fired();
                let target = Some(aim_at.entity).filter(|e| *e != Entity::PLACEHOLDER);
                fired.write(Fired { shooter: me, target, bullet: gun.bullet.clone(), torpedo: gun.bullet_torpedo, mine: gun.bullet_mine });
                state.cooldown = gun.burst_cycle();
                state.burst_timer = 0.0;
                if !gun.dev_per_shot {
                    state.dev = burst_deviation(gun, distance, gunnery.accuracy, &mut rng);
                }
            }
            if state.burst_left > 0 && state.burst_timer <= 0.0 {
                state.burst_left -= 1;
                state.burst_timer = gun.burst_reload;
                if gun.dev_per_shot {
                    state.dev = burst_deviation(gun, distance, gunnery.accuracy, &mut rng);
                }
                for i in 0..state.muzzles.len() {
                    let muzzle = state.muzzles[i];
                    let turn = burst_turn(aim_dir, state.dev, &mut rng);
                    // The shell fights for the island's owner (a volcano's shells are never the local player's, whoever owns it).
                    let shot = Launch {
                        vel: gun.lob.and_then(|a| lob_velocity(aim_at.position - origin, a, gun.shell_gravity())).map(|v| turn * v),
                        aim: (is_indirect(&lib, &mount.gun) || gun.lob.is_some()).then_some(aim_at.position),
                        ricochet: band(gun, distance, gun.ricochet),
                        ours: !is_volcano && table.friendly(side),
                        ..default()
                    };
                    let target = Some(aim_at.entity).filter(|e| *e != Entity::PLACEHOLDER);
                    let muzzle_transform = muzzle_pose(muzzle, &tf, &parts, &globals);
                    launch_shell(&mut commands, &assets, &lib, &fxl, &look, &mut sfx, gun, muzzle, muzzle_transform, origin, turn * aim_dir, side, me, target, shot);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #955 Tests: a volcano with three ships aims at a ship about a quarter of its thinks, every ship picked about equally; with none
    /// about 1 % of thinks fire; ring points lie R..4R out, at height 0, and their horizontal part is never longer than the radius drawn.
    #[test]
    fn a_volcano_picks_a_ship_at_random_and_aims_at_it_a_quarter_of_the_time() {
        let mut rng = Rng::new(11);
        let (centre, radius) = (Vec3::new(100.0, 5.0, -40.0), 162.32);
        let ships: Vec<(Entity, Vec3)> = (0..3).map(|i| (Entity::from_raw_u32(i + 1).unwrap(), Vec3::new(i as f32 * 50.0, 0.0, 300.0))).collect();
        let mut picked = [0usize; 3];
        let thinks = 20000;
        for _ in 0..thinks {
            let (point, ship) = volcano_pick(centre, radius, &ships, &mut rng).expect("with ships, every think fires");
            assert_eq!(point.y, 0.0, "aim height 0");
            match ship {
                Some(s) => {
                    let i = ships.iter().position(|x| x.0 == s).unwrap();
                    assert_eq!(point, ships[i].1);
                    picked[i] += 1;
                }
                None => {
                    let d = Vec2::new(point.x - centre.x, point.z - centre.z).length();
                    assert!(d <= 4.0 * radius + 0.01, "ring point {d} within 4R");
                }
            }
        }
        let at_ship = picked.iter().sum::<usize>() as f32 / thinks as f32;
        assert!((at_ship - 0.25).abs() < 0.02, "aimed at a ship {at_ship} of thinks");
        for p in picked {
            assert!((p as f32 / picked.iter().sum::<usize>() as f32 - 1.0 / 3.0).abs() < 0.03, "every ship about equally: {picked:?}");
        }
        let idle = (0..thinks).filter(|_| volcano_pick(centre, radius, &[], &mut rng).is_some()).count() as f32 / thinks as f32;
        assert!((idle - 0.01).abs() < 0.004, "no ship: {idle} of thinks fire");
        let mut inside = false;
        for _ in 0..thinks {
            // The radius drawn is R..4R; the offset is the direction's horizontal part times it, so it may land inside R.
            let p = ring_point(centre, radius, &mut rng);
            let d = Vec2::new(p.x - centre.x, p.z - centre.z).length();
            assert!(d <= 4.0 * radius + 0.01 && p.y == 0.0);
            inside |= d < radius;
        }
        assert!(inside, "some ring points land inside R");
    }

    /// A gun that reaches 5000 and reloads in 0.2 s, with no muzzles (it launches nothing: its `Fired` messages show the shots).
    fn gun() -> crate::data::GunDef {
        crate::data::gun_def(&serde_json::json!({
            "BulletsPerBurst": 1, "BulletAffectedByGravity": false, "BulletTypeName_Primary": "Bullet_X",
            "EffectiveRange_Range": 1000.0, "LongRange_Range": 3000.0, "MaximumRange_Range": 5000.0,
            "EffectiveRange_AccuracyDeviation": 0.0, "LongRange_AccuracyDeviation": 0.0, "MaximumRange_AccuracyDeviation": 0.0,
            "MuzzleSpeed": 1000.0, "TimeBetweenBursts": 0.2, "DuringBurstReloadTime": 0.0, "HorizontalRotationSpeed": 100.0,
            "VerticalRotationSpeed": 100.0, "VerticalMinAngle": -1.5, "VerticalMaxAngle": 1.5,
            "visual": { "muzzles": [], "pivot": [0.0, 0.0, 0.0] },
        }))
    }

    /// A wooden section around the origin: what a gun aims at on an island target.
    fn section() -> crate::data::Section {
        crate::data::Section { label: "Rock".into(), hp: 100.0, min: Vec3::splat(-5.0), max: Vec3::splat(5.0), ..default() }
    }

    /// An island class `name` of kind `kind`, scan range `sight`, bounding radius `radius`, with `mounts` guns on banks 0, 1, ...
    /// (`same_bank`: all on bank 0).
    fn island(name: &str, kind: crate::scenario::SceneryKind, sight: f32, radius: f32, mounts: usize, same_bank: bool) -> Class {
        let mut c = Class::bare(name);
        c.kind = crate::scenario::ClassKind { kind, takes_owner: true, armed: true };
        (c.sight, c.sphere, c.sections) = (sight, (Vec3::ZERO, radius), vec![section()]);
        c.mounts = (0..mounts)
            .map(|i| crate::data::Mount { pos: Vec3::Y * 5.0, rot: Quat::IDENTITY, arc: std::f32::consts::TAU, gun: "G".into(), bank: if same_bank { 0 } else { i }, parent: None })
            .collect();
        c
    }

    const ISLE: usize = 0;
    const SHIP: usize = 1;
    const ROCK: usize = 2;
    const BIG_SHIP: usize = 3;
    const VOLCANO: usize = 4;
    const VOLCANO_PAIR: usize = 5;

    /// A world with `base_fire` alone, sides 0 and 1 hostile, and the classes above: a base (scan range 3000, radius 20), a ship
    /// (radius 5), an armed asteroid (scan range 500, radius 10), a ship of radius 7, a volcano of radius 162.32 with guns on three
    /// banks and one whose two guns share bank 0.
    fn app() -> App {
        use crate::scenario::SceneryKind;
        let mut app = App::new();
        let mut ship = Class::bare("Ship_Test");
        ship.sphere = (Vec3::ZERO, 5.0);
        let mut big = ship.clone();
        big.sphere.1 = 7.0;
        let classes = vec![
            island("Base_Test", SceneryKind::Base, 3000.0, 20.0, 1, false),
            ship,
            island("Asteroid_Test_Armed", SceneryKind::Base, 500.0, 10.0, 1, false),
            big,
            island("Island_Volcano_Test", SceneryKind::Island, 400.0, 162.32, 3, false),
            island("Island_Volcano_Pair", SceneryKind::Island, 400.0, 162.32, 2, true),
        ];
        let mut table = crate::alliance::Alliances::default();
        table.add_player("Zero", Side(0));
        table.add_player("One", Side(1));
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_resource::<Time>()
            .init_resource::<FxLib>()
            .insert_resource(Library { classes, guns: [("G".to_string(), gun())].into(), bullets: default(), names: default(), clips: default() })
            .insert_resource(SimRng::new(7))
            .insert_resource(table)
            .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
            .add_message::<Sfx>()
            .add_message::<Fired>()
            .add_systems(Update, base_fire);
        app
    }

    fn base(app: &mut App, class: usize, side: Side, at: Vec3, stance: IslandStance) -> Entity {
        let assets = app.world().resource::<AssetServer>().clone();
        let e = app.world_mut().spawn((Transform::from_translation(at), crate::campaign::MissionBase::new(1, side))).id();
        app.world_mut().resource_scope(|world, lib: Mut<Library>| {
            let states = spawn_guns(&mut world.commands(), &assets, &lib, e, class);
            world.entity_mut(e).insert((ArmedBase { class }, Health::new(&lib.classes[class]), states, IslandGunnery { accuracy: 0.0, stance }));
        });
        app.world_mut().flush();
        e
    }

    fn ship(app: &mut App, class: usize, side: Side, at: Vec3) -> Entity {
        let hp = Health::new(&app.world().resource::<Library>().classes[class]);
        app.world_mut().spawn((Transform::from_translation(at), Ship::new(class, side), hp)).id()
    }

    /// Runs `secs` of 0.05 s steps; the shots fired meanwhile, as (shooter, target).
    fn run(app: &mut App, secs: f32) -> Vec<(Entity, Option<Entity>)> {
        let mut shots = vec![];
        for _ in 0..(secs / 0.05).round() as usize {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
            app.update();
            shots.extend(app.world_mut().resource_mut::<Messages<Fired>>().drain().map(|f| (f.shooter, f.target)));
        }
        shots
    }

    fn target(app: &App, island: Entity) -> Option<Entity> {
        app.world().get::<IslandMind>(island).unwrap().target()
    }

    /// #955 Tests: an unknown stance ("Defensive") never fires; Dummy clears its target; Neutral fires only at what holds it as its
    /// target, a ship or an island.
    #[test]
    fn island_stances_pick_their_targets() {
        let mut app = app();
        let odd = base(&mut app, ISLE, Side(1), Vec3::ZERO, IslandStance::parse("Stance_Defensive"));
        let foe = ship(&mut app, SHIP, Side(0), Vec3::new(0.0, 0.0, -100.0));
        let shots = run(&mut app, 3.0);
        assert!(shots.is_empty() && target(&app, odd).is_none(), "an unknown stance never scans nor fires");
        app.world_mut().get_mut::<IslandGunnery>(odd).unwrap().stance = IslandStance::Aggressive;
        let shots = run(&mut app, 2.0);
        assert!(target(&app, odd) == Some(foe) && shots.contains(&(odd, Some(foe))), "control: Aggressive takes the ship and fires");
        app.world_mut().get_mut::<IslandGunnery>(odd).unwrap().stance = IslandStance::Dummy;
        run(&mut app, 1.0);
        assert_eq!(target(&app, odd), None, "Dummy clears the target");
        assert!(run(&mut app, 1.0).is_empty(), "and fires nothing");

        app.world_mut().get_mut::<IslandGunnery>(odd).unwrap().stance = IslandStance::Neutral;
        assert!(run(&mut app, 2.0).is_empty(), "Neutral: the ship does not hold it as its target");
        *app.world_mut().get_mut::<crate::ship::TargetSlot>(foe).unwrap() = crate::ship::TargetSlot::order(Some(odd), None);
        let shots = run(&mut app, 2.0);
        assert!(target(&app, odd) == Some(foe) && shots.contains(&(odd, Some(foe))), "Neutral answers a ship that targets it");

        // An island: an Aggressive base of side 0 takes the Neutral one (islands are its candidates), which then answers it.
        let mut app = super::tests::app();
        let neutral = base(&mut app, ISLE, Side(1), Vec3::ZERO, IslandStance::Neutral);
        let other = base(&mut app, ISLE, Side(0), Vec3::new(500.0, 0.0, 0.0), IslandStance::Aggressive);
        let shots = run(&mut app, 3.0);
        assert_eq!(target(&app, other), Some(neutral), "an Aggressive island takes a hostile island");
        assert_eq!(target(&app, neutral), Some(other), "a Neutral island answers an island that holds it");
        assert!(shots.contains(&(neutral, Some(other))) && shots.contains(&(other, Some(neutral))));
    }

    /// #954: a base a rule hid still thinks and fires; another island's scan skips it while it is hidden.
    #[test]
    fn a_hidden_base_still_fires_and_is_not_scanned() {
        let mut app = app();
        let hidden = base(&mut app, ISLE, Side(1), Vec3::ZERO, IslandStance::Aggressive);
        app.world_mut().entity_mut(hidden).insert(Visibility::Hidden);
        let foe = ship(&mut app, SHIP, Side(0), Vec3::new(0.0, 0.0, -100.0));
        let other = base(&mut app, ISLE, Side(0), Vec3::new(500.0, 0.0, 0.0), IslandStance::Aggressive);
        let shots = run(&mut app, 3.0);
        assert!(target(&app, hidden) == Some(foe) && shots.contains(&(hidden, Some(foe))), "the hidden base takes the ship and fires");
        assert_eq!(target(&app, other), None, "the other island does not take the hidden one");
        app.world_mut().entity_mut(hidden).insert(Visibility::Inherited);
        run(&mut app, 2.0);
        assert_eq!(target(&app, other), Some(hidden), "shown again, it is taken");
    }

    /// #955 Tests: a friendly ship on the line holds fire (the target stays held); a target that turns friendly is cleared.
    #[test]
    fn a_friend_in_line_holds_fire_and_a_target_turned_friendly_is_dropped() {
        let mut app = app();
        let isle = base(&mut app, ISLE, Side(1), Vec3::ZERO, IslandStance::Aggressive);
        let foe = ship(&mut app, SHIP, Side(0), Vec3::new(0.0, 0.0, -300.0));
        let friend = ship(&mut app, SHIP, Side(1), Vec3::new(0.0, 0.0, -150.0));
        let shots = run(&mut app, 3.0);
        assert!(shots.is_empty() && target(&app, isle) == Some(foe), "held, but a friend is on the line");
        app.world_mut().get_mut::<Transform>(friend).unwrap().translation.x = 100.0;
        assert!(run(&mut app, 2.0).contains(&(isle, Some(foe))), "the line is clear: it fires");
        let mut table = app.world_mut().resource_mut::<crate::alliance::Alliances>();
        table.set(Side(0), Side(1), true);
        table.set(Side(1), Side(0), true);
        run(&mut app, 1.0);
        assert_eq!(target(&app, isle), None, "a target turned friendly is cleared");
    }

    /// #955 Tests: a large armed asteroid (scan range 500, radius 10) takes a ship (radius 5) at surface distance 499, not at 501; a
    /// larger ship (radius 7) at the same centre distance is within range.
    #[test]
    fn the_scan_range_is_a_surface_distance() {
        for (class, surface, taken) in [(SHIP, 499.0, true), (SHIP, 501.0, false), (BIG_SHIP, 501.0 - 2.0, true)] {
            let mut app = app();
            let rock = base(&mut app, ROCK, Side(1), Vec3::ZERO, IslandStance::Aggressive);
            // Centre distance: surface + both radii (a radius-5 ship's, so the larger one sits 2 nearer its surface).
            let s = ship(&mut app, class, Side(0), Vec3::new(surface + 10.0 + 5.0, 0.0, 0.0));
            run(&mut app, 1.5);
            assert_eq!(target(&app, rock) == Some(s), taken, "class {class}, surface {surface}");
        }
    }

    /// #955 Tests: volcano 1's reach (R 162.32) is a centre distance, whatever the ship's radius: 649 is in, 650 is not, and a ship
    /// inside R counts. A fully cloaked ship next to it is never aimed at; a ship still cloaking is.
    #[test]
    fn a_volcano_reaches_4r_by_centre_distance_and_never_sees_a_fully_cloaked_ship() {
        // Many thinks: with a candidate every think fires (a quarter at the ship); without, about 1 in 100.
        let shots = |at: Vec3, cloak: Option<crate::cloak::Cloak>| {
            let mut app = app();
            let volcano = base(&mut app, VOLCANO, crate::alliance::NEUTRAL, Vec3::ZERO, IslandStance::Unknown);
            let s = ship(&mut app, BIG_SHIP, Side(0), at);
            if let Some(c) = cloak {
                app.world_mut().entity_mut(s).insert(c);
            }
            let shots = run(&mut app, 60.0);
            assert!(shots.iter().all(|f| f.0 == volcano));
            (shots.len(), shots.iter().filter(|f| f.1 == Some(s)).count())
        };
        let (all, at_ship) = shots(Vec3::new(649.0, 0.0, 0.0), None);
        assert!(all > 60 && at_ship > 15, "649: a candidate ({all} shots, {at_ship} at the ship)");
        let (all, at_ship) = shots(Vec3::new(650.0, 0.0, 0.0), None);
        assert!(all < 10 && at_ship == 0, "650: out of reach ({all} idle shots)");
        let (_, at_ship) = shots(Vec3::new(50.0, 0.0, 0.0), None);
        assert!(at_ship > 15, "inside R it counts");
        let (_, at_ship) = shots(Vec3::new(50.0, 0.0, 0.0), Some(crate::cloak::Cloak::new(true)));
        assert_eq!(at_ship, 0, "a fully cloaked ship is never aimed at (no player knows it)");
        let mut cloaking = crate::cloak::Cloak::new(false);
        assert!(cloaking.start(Side(0), &crate::alliance::Alliances::default()));
        let (_, at_ship) = shots(Vec3::new(50.0, 0.0, 0.0), Some(cloaking));
        assert!(at_ship > 15, "a ship still cloaking is");
    }

    /// #955 Tests: a volcano fires only the guns of its first bank: with mounts on three banks, only the first fires; two mounts on
    /// bank 0 both fire.
    #[test]
    fn a_volcano_fires_only_its_first_bank() {
        // Every think (a ship in reach) asks the first bank's guns once; each fires once per ask (it reloads in 0.2 s).
        let shots = |class: usize| {
            let mut app = app();
            base(&mut app, class, crate::alliance::NEUTRAL, Vec3::ZERO, IslandStance::Unknown);
            ship(&mut app, SHIP, Side(0), Vec3::new(300.0, 0.0, 0.0));
            run(&mut app, 10.0).len()
        };
        let (three_banks, pair) = (shots(VOLCANO), shots(VOLCANO_PAIR));
        assert!((17..=20).contains(&three_banks), "one gun fires per think: {three_banks} shots in 10 s");
        assert_eq!(pair, 2 * three_banks, "both guns of bank 0 fire");
    }

    #[test]
    fn island_stances_follow_the_original_table() {
        assert_eq!(IslandStance::parse("Stance_Aggressive"), IslandStance::Aggressive);
        assert_eq!(IslandStance::parse("Stance_Neutral"), IslandStance::Neutral);
        assert_eq!(IslandStance::parse("Stance_Dummy"), IslandStance::Dummy);
        for other in ["AI STANCE", "", "Stance_Defensive", "Stance_Persistent", "Stance_Agressive"] {
            assert_eq!(IslandStance::parse(other), IslandStance::Unknown, "{other}");
        }
        assert_eq!(IslandGunnery::default(), IslandGunnery { accuracy: 0.0, stance: IslandStance::Aggressive }, "no setup action: F 0, Aggressive");
    }
}

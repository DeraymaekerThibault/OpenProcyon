//! Area weapons: lob-shell detonations (star/nova mortars, gravity charges), the blast spheres and gravity wells they leave,
//! mission 9's dark-matter blast, and hull damage from hard collisions (rams).
//! Data: the bullets' custom-info fields (`Payload`, exported by tools/export_combat.py). PROVISIONAL behaviour is marked below.
use super::shells::Surface;
use super::*;

/// A bullet bursts at `at` (a landed lob shell, or a scripted blast with no shooter).
#[derive(Message)]
pub struct Detonate {
    pub bullet: String,
    pub at: Vec3,
    pub shooter: Option<Entity>,
    /// The shooter's owner (its side), for the difficulty factor (`combat::difficulty`) and the statistics; None for scripted blasts.
    pub owner: Option<Side>,
}

/// A shell spawned without a gun mount (a dragon's breath, a Nova mortar's secondaries): an ordinary shell of `bullet`.
#[derive(Message)]
pub struct Shoot {
    pub bullet: String,
    pub from: Vec3,
    pub vel: Vec3,
    pub side: Side,
    pub shooter: Entity,
    pub target: Option<Entity>,
    /// Downward acceleration on the shell (units/s^2).
    pub gravity: f32,
    /// A lob's aim point (it bursts coming down through its height).
    pub aim: Option<Vec3>,
    pub ricochet: f32,
    /// The line the shell carries (`Tether`), if any.
    pub tether: Option<Entity>,
}

pub fn shoot(mut commands: Commands, lib: Res<Library>, fxl: Res<FxLib>, assets: Res<AssetServer>, mut msgs: MessageReader<Shoot>) {
    for m in msgs.read() {
        let Some(b) = lib.bullets.get(&m.bullet) else { continue };
        let stf = Transform::from_translation(m.from).looking_to(m.vel, Vec3::Y);
        let shell = commands
            .spawn((
                Shell {
                    vel: m.vel,
                    age: 0.0,
                    lifetime: b.lifetime.min(30.0),
                    gravity: m.gravity,
                    bullet: m.bullet.clone(),
                    torpedo: b.torpedo,
                    side: m.side,
                    shooter: m.shooter,
                    target: m.target,
                    angular_velocity: 0.0,
                    payload: b.payload,
                    aim: m.aim,
                    pd: false,
                    hp: b.hitpoints,
                    harmless: false,
                    ricochet: m.ricochet,
                    mine_scan: Default::default(),
                    split: 0,
                },
                Transient,
                crate::Joining,
                stf,
                Visibility::default(),
            ))
            .id();
        if let Some(t) = m.tether {
            commands.entity(shell).insert(Tether(t));
        }
        // The bullet's own model, as `gunnery::launch_shell` gives a gun's shell (a Nova mortar's secondaries, a dragon's breath):
        // without it a mod's `glb` on `Bullet_NovaMortar_Secondary` is never drawn.
        if let Some(glb) = &b.glb {
            commands.entity(shell).insert(crate::data::scene(&assets, glb));
        }
        if let Some(n) = &b.bullet_fx {
            let started = fx::spawn_with(&mut commands, &fxl, n, Some(shell), Transform::default(), stf, false, fx::Origin { shell: Some(shell), ..default() });
            debug!(effect = %n, shell = ?shell, attached = started.is_some(), "shell flight effect");
        }
    }
}

/// A star-class blast (StarMortarCustomInfoFactory: MaxRadius over Duration): a ring spreading from
/// the burst at MaxRadius / Duration that strikes everything once as it passes its centre (`blasts`).
#[derive(Component)]
pub struct Blast {
    bullet: String,
    shooter: Option<Entity>,
    owner: Option<Side>,
    radius: f32,
    duration: f32,
    age: f32,
}

#[cfg(test)]
impl Blast {
    /// A fresh blast of `bullet` (test worlds).
    pub(super) fn new(bullet: &str, shooter: Option<Entity>, owner: Option<Side>, radius: f32, duration: f32) -> Self {
        Blast { bullet: bullet.into(), shooter, owner, radius, duration, age: 0.0 }
    }
}

/// A gravity charge's well (GravChargeCustomInfoFactory: Magnitude, Radius, Duration): for
/// `Duration` seconds every visible ship, rock and torpedo within `radius` (flat distance) is pulled straight toward its centre, with
/// no friend/foe filter. The pull itself is `field::forces`, which reads `force`.
#[derive(Component)]
pub struct GravWell {
    pub radius: f32,
    magnitude: f32,
    left: f32,
}

impl GravWell {
    /// A well of `radius` and `magnitude` that lasts `duration` seconds.
    pub fn new(radius: f32, magnitude: f32, duration: f32) -> Self {
        GravWell { radius, magnitude, left: duration }
    }
    /// Force at flat distance `d` from the centre, in Magnitude units: 0 at the centre and at the rim, `magnitude` at half the
    /// radius (profile 4 s² for s < 0.5, 4 (1 - s)² beyond, s = (radius - d) / radius).
    pub fn force(&self, d: f32) -> f32 {
        if d >= self.radius {
            return 0.0;
        }
        let s = (self.radius - d) / self.radius;
        self.magnitude * 4.0 * if s < 0.5 { s * s } else { (1.0 - s) * (1.0 - s) }
    }
}

pub fn detonate(
    mut commands: Commands,
    lib: Res<Library>,
    fxl: Res<FxLib>,
    mut msgs: MessageReader<Detonate>,
    mut sfx: MessageWriter<Sfx>,
    mut rng: ResMut<SimRng>,
    mission: Option<ResMut<crate::rules::BattleScript>>,
) {
    let mut mission = mission;
    for d in msgs.read() {
        let Some(b) = lib.bullets.get(&d.bullet) else { continue };
        if let Some(m) = mission.as_mut() {
            m.script.mortar_bursts.push(d.at);
        }
        sfx.write_batch(b.impact_sound("Wood", d.at, &mut rng));
        if let Some(n) = &b.hit_fx {
            let t = Transform::from_translation(d.at);
            fx::spawn(&mut commands, &fxl, n, None, t, t, true);
        }
        // A Nova splits in flight (its `cluster`, `shells::shells`); one that lands or strikes first is just spent. Not retail: a
        // combined payload leaves both (#257).
        if let Some(BlastDef { radius, duration }) = b.payload.blast {
            commands.spawn((
                Blast { bullet: d.bullet.clone(), shooter: d.shooter, owner: d.owner, radius, duration: duration.max(0.1), age: 0.0 },
                Transform::from_translation(d.at),
                Transient,
                crate::Scenario,
                crate::Joining,
            ));
        }
        if let Some(GravDef { radius, duration, magnitude }) = b.payload.grav {
            commands.spawn((GravWell::new(radius, magnitude, duration), Transform::from_translation(d.at), Transient, crate::Scenario, crate::Joining));
        }
    }
}

/// The children's velocities of a separation `sep` whose children start at velocity `v`: `sep.count` of them in its `shape`,
/// turned `angle` in yaw and pitch about the axes of `v` (up and right). The Nova mortar's square: one straight on, four turned 0.1
/// rad either way (PROVISIONAL: not rolled with the shell's spin). Not retail: the fan, the ring and other counts (#257).
pub(super) fn spread(v: Vec3, sep: &Separation) -> Vec<Vec3> {
    let right = v.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(v).normalize_or(Vec3::Y);
    let (n, a) = (sep.count as usize, sep.angle);
    (0..n)
        .map(|k| match sep.shape {
            // Child 0 straight on, then the corners (-,-), (+,-), (-,+), (+,+) of a square of `a`, of `2a`, ...
            Spread::Square if k > 0 => {
                let (ring, corner) = ((((k - 1) / 4) + 1) as f32, (k - 1) % 4);
                let (sx, sy) = ([-1.0, 1.0][corner % 2], [-1.0, 1.0][corner / 2]);
                (sx * ring * a, sy * ring * a)
            }
            Spread::Fan if n > 1 => (a * (2.0 * k as f32 / (n - 1) as f32 - 1.0), 0.0),
            Spread::Ring if k > 0 => {
                let turn = std::f32::consts::TAU * (k - 1) as f32 / (n - 1) as f32;
                (a * ops::cos(turn), a * ops::sin(turn))
            }
            _ => (0.0, 0.0),
        })
        .map(|(yaw, pitch)| Quat::from_axis_angle(up, yaw) * Quat::from_axis_angle(right, pitch) * v)
        .collect()
}

/// Whether separation `sep` goes off this step, for a shell at `p0` aimed at `aim`, of age `age` (before the step), that was
/// `rising` before this step's gravity and now climbs at `vy`.
pub(super) fn separates(sep: &Separation, rising: bool, vy: f32, age: f32, p0: Vec3, aim: Option<Vec3>) -> bool {
    match sep.at {
        // `rising`: climbing before the step, so a shell fired level never splits at the muzzle.
        SplitAt::Apex => rising && vy < 0.0,
        // Not retail: a time of flight, a distance from the aim point (#257).
        SplitAt::Time(t) => age >= t,
        SplitAt::Distance(d) => aim.is_some_and(|a| p0.distance(a) <= d),
    }
}

/// The children of separation `sep` of a shell at `p0` flying at `v` under `gravity`, aimed at `aim`: each one's start, velocity,
/// gravity and aim point. `target` is where the firing ship's target is, for the `target` and `lob` aims; without one (or with no
/// arc that reaches it) they fly on along the path. Not retail: every aim but the path, and the offset (#257). PROVISIONAL: the
/// lobbed children fly a 45-degree arc.
pub(super) fn children(sep: &Separation, p0: Vec3, v: Vec3, gravity: f32, aim: Option<Vec3>, target: Option<Vec3>) -> Vec<(Vec3, Vec3, f32, Option<Vec3>)> {
    let along = (v, gravity, aim);
    let (base, gravity, aim) = match (sep.aim, target) {
        (ClusterAim::Path, _) => along,
        (ClusterAim::Down, _) => (Vec3::NEG_Y * v.length(), gravity, aim),
        (ClusterAim::Target, Some(t)) => ((t - p0).normalize_or(v.normalize_or_zero()) * v.length(), 0.0, None),
        // A lob needs gravity (a shell fired straight has none): without it the children fly on.
        (ClusterAim::Lob, Some(_)) if gravity <= 0.0 => along,
        (ClusterAim::Lob, Some(t)) => gunnery::lob_velocity(t - p0, std::f32::consts::FRAC_PI_4, gravity).map_or(along, |l| (l, gravity, Some(t))),
        (ClusterAim::Target | ClusterAim::Lob, None) => along,
    };
    // No offset: the children start where the parent is (the Nova mortar's).
    let start = |w: Vec3| if sep.offset == 0.0 { p0 } else { p0 + w.normalize_or_zero() * sep.offset };
    spread(base, sep).into_iter().map(|w| (start(w), w, gravity, aim)).collect()
}

/// The objects that hold damage sections (#950: ships, islands and dragons) as a blast walks them.
pub(crate) type Bodies<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        Option<&'static Ship>,
        Option<&'static ArmedBase>,
        Option<&'static crate::campaign::MissionBase>,
        &'static mut Health,
        Option<&'static crate::campaign::MissionShip>,
        Option<&'static Visibility>,
        Option<&'static crate::dragons::Dragon>,
    ),
    (Or<(With<Ship>, With<ArmedBase>, With<crate::dragons::Dragon>)>, Without<crate::lifeboats::Lifeboat>, Without<Blast>, Without<Shell>),
>;

/// `bodies` in the order a hit that reaches several of them walks them: ships, then islands, then dragons, each in creation order. Every
/// struck section rolls on the battle generator, so the order is fixed (#369 section 3), not the query's, which moves whenever any system
/// adds or removes a component of one of them. Each kind is numbered by its own counter, so the kinds are never mixed in one sort.
fn walk_order(spawn_order: &Query<&crate::scenario::SpawnIndex>, bodies: &Bodies) -> Vec<Entity> {
    let kind = |b: &(Entity, bool, bool)| {
        if b.1 {
            0
        } else if b.2 {
            1
        } else {
            2
        }
    };
    let all: Vec<_> = bodies.iter().map(|b| (b.0, b.2.is_some(), b.3.is_some())).collect();
    (0..3).flat_map(|k| crate::scenario::in_spawn_order(spawn_order, all.iter().filter(|b| kind(b) == k).map(|b| b.0), |e| *e)).collect()
}

/// Spreads each blast and strikes what its ring passes: every ship, island and dragon section, rock and shell in flight is struck once, when
/// the ring (radius MaxRadius x age / Duration) reaches its centre, for the bullet's damage roll for the material times
/// max(0.1, 1 - distance / MaxRadius), through the one hit routine (`apply_hit`: the difficulty factor by owners, spill, core bleed);
/// no fires start. Nobody is spared, the shooter's own ships and islands included; star-class shells are immune. PROVISIONAL: the
/// push the blast gives what is inside it (the bullet's `Magnitude`) is not ported (its scale to ship motion is unmeasured); lifeboats
/// are not struck.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub fn blasts(
    spawn_order: Query<&crate::scenario::SpawnIndex>,
    mut commands: Commands,
    time: Res<Time>,
    lib: Res<Library>,
    fxl: Res<FxLib>,
    mut rng: ResMut<SimRng>,
    difficulty: super::DamageScale,
    (mut hits, mut destroyed, mut splashes, mut tally): (MessageWriter<Hit>, MessageWriter<Destroyed>, MessageWriter<super::Splashed>, crate::stats::Tallies),
    q: Query<(Entity, &mut Blast, &Transform), (Without<Ship>, Without<Shell>, Without<crate::Joining>)>,
    mut bodies: Bodies,
    mut rocks: Query<(Entity, &Transform, &mut Asteroid), (Without<Ship>, Without<Blast>)>,
    mut shells: Query<(Entity, &mut Shell, &Transform), (Without<Ship>, Without<Blast>)>,
) {
    let dt = time.delta_secs();
    let mut q = q;
    for (e, mut b, tf) in crate::scenario::in_spawn_order(&spawn_order, q.iter_mut(), |x| x.0) {
        let before = b.radius * (b.age / b.duration).min(1.0);
        b.age += dt;
        let now = b.radius * (b.age / b.duration).min(1.0);
        let (c, max) = (tf.translation, b.radius);
        let passed = |p: Vec3| {
            let r = p.distance(c);
            (r >= before && r < now && r < max).then(|| (1.0 - r / max).max(0.1))
        };
        let Some(bd) = lib.bullets.get(&b.bullet) else {
            crate::queue_removal(&mut commands, e);
            continue;
        };
        let by = b.shooter.unwrap_or(e);
        // The statistics credit the blast's owner (a scripted blast has none).
        let owner = b.owner;
        let order = walk_order(&spawn_order, &bodies);
        let mut walk = bodies.iter_many_mut(&order);
        while let Some(item) = walk.fetch_next() {
            let Ok((se, stf, ship, base, mb, mut hp, ms, vis, dragon)) = item else { continue };
            // An island or dragon a rule has hidden is not there (mission 11's armed asteroids until a speech line).
            if hp.destroyed || (ship.is_none() && vis == Some(&Visibility::Hidden)) {
                continue;
            }
            let Some(class) = super::body_class(&lib, ship, base, dragon) else { continue };
            // No dragon belongs to a human player: it takes the outgoing factor only.
            let victim = ship.map(|s| s.side).or(mb.map(|m| m.side)).map(|side| (se, side));
            let scale = difficulty.of(b.shooter.zip(owner), victim);
            let kind = ship.map_or(Profile::UNCREWED, Profile::ship);
            let mut struck = false;
            for k in 0..class.sections.len() {
                let sec = &class.sections[k];
                let Some(f) = passed(stf.transform_point((sec.min + sec.max) / 2.0)) else { continue };
                let f = f * scale;
                // No fires or criticals start from a blast: only the lower and upper values are carried.
                let damage = |s: &crate::data::Section| {
                    let [lo, hi, ..] = bd.damage[material_key(&s.material)];
                    [lo * f, hi * f, 0.0, 0.0, 0.0]
                };
                let hit = apply_hit(class, &mut hp, k, &damage, ms.map_or(0.0, |m| m.invuln), kind, &mut rng);
                tally.hit(owner, se, hit.core, hit.guns);
                if base.is_some() {
                    base_parts_burst(&mut commands, &fxl, class, stf, hit.fallen);
                }
                struck = true;
            }
            if struck {
                hits.write(Hit { shooter: by, victim: se, side: owner, gun: false });
                splashes.write(super::Splashed(se));
            }
        }
        for (re, rtf, mut rock) in crate::scenario::in_spawn_order(&spawn_order, rocks.iter_mut(), |x| x.0) {
            let Some(f) = passed(rtf.translation).filter(|_| rock.hp > 0.0) else { continue };
            let [lo, hi, ..] = bd.damage["Stone"];
            if let Some(d) = rock.strike(rng.range(lo, hi) * f, by, owner, re) {
                destroyed.write(d);
            }
            // Not retail: presentation only. The crack dressing reads the blast point the same way a gun hit names its rock.
            let toward = (c - rtf.translation).normalize_or(Vec3::Y);
            let at = rtf.translation + toward * rock.radius.max(0.2);
            let started = crate::fx::EffectStarted { entity: re, effect: 0, at, forward: toward, shell: None, host: Some(re), material: Some("Stone") };
            commands.queue(move |world: &mut World| {
                if let Some(mut messages) = world.get_resource_mut::<Messages<crate::fx::EffectStarted>>() {
                    messages.write(started);
                }
            });
        }
        for (pe, mut shell, ptf) in crate::scenario::in_spawn_order(&spawn_order, shells.iter_mut(), |x| x.0) {
            // A blast shell is not struck by blasts; a mine that also carries one is (#257).
            if shell.payload.blast.is_some() && shell.payload.mine.is_none() {
                continue;
            }
            let Some(f) = passed(ptf.translation) else { continue };
            let [lo, hi, ..] = bd.damage["Iron"];
            let alive = shell.hp > 0.0;
            shell.hp -= rng.range(lo, hi) * f;
            if shell.hp <= 0.0 {
                if alive {
                    tally.write(crate::stats::Tally::Kill { by: owner, kind: crate::stats::Kind::Shot, n: 1 });
                }
                if let Some(pd) = lib.bullets.get(&shell.bullet) {
                    hit_fx(&mut commands, &fxl, pd, ptf.translation, shell.vel, None, Surface::default());
                }
                crate::queue_removal(&mut commands, pe);
            }
        }
        if b.age >= b.duration {
            crate::queue_removal(&mut commands, e);
        }
    }
}

/// Wells expire after their duration; the pull is `field::forces`.
pub fn grav_wells(mut commands: Commands, time: Res<Time>, mut wells: Query<(Entity, &mut GravWell), Without<crate::Joining>>) {
    for (e, mut w) in &mut wells {
        w.left -= time.delta_secs();
        if w.left <= 0.0 {
            crate::queue_removal(&mut commands, e);
        }
    }
}

/// Environmental damage to one selected section using its material's weather potential.
#[derive(Message)]
pub struct Strike {
    pub victim: Entity,
    pub damage: std::collections::HashMap<String, [f32; 5]>,
    pub section: usize,
}

pub fn strikes(
    lib: Res<Library>,
    mut rng: ResMut<SimRng>,
    difficulty: super::DamageScale,
    mut msgs: MessageReader<Strike>,
    mut ships: Query<(&Ship, &mut Health, Option<&crate::campaign::MissionShip>)>,
    mut tally: crate::stats::Tallies,
) {
    for m in msgs.read() {
        let Ok((ship, mut hp, ms)) = ships.get_mut(m.victim) else { continue };
        if hp.destroyed {
            continue;
        }
        let class = &lib.classes[ship.class];
        let k = m.section;
        let Some(section) = class.sections.get(k).filter(|_| k < hp.sections.len()) else { continue };
        if !m.damage.contains_key(material_key(&section.material)) {
            continue;
        }
        // The hit carries no attacker, so only the human's own ships take the difficulty factor (as fires do).
        let f = difficulty.of(None, Some((m.victim, ship.side)));
        // A spill rolls on each neighbour's own material's weather potential.
        let damage = |s: &crate::data::Section| m.damage.get(material_key(&s.material)).map_or([0.0; 5], |d| scaled(*d, f));
        let hit = apply_hit(class, &mut hp, k, &damage, ms.map_or(0.0, |m| m.invuln), Profile::ship(ship), &mut rng);
        tally.hit(None, m.victim, hit.core, hit.guns);
    }
}

/// Contact damage (collision.rs `Ram`): one hit on the victim's section nearest the contact,
/// through the normal hit path. The difficulty factor follows who owns the two ships, not their side: a human-owned victim takes
/// the incoming factor, else a human-owned rammer gives the outgoing one, else x1 (a rock is a computer attacker; an allied
/// computer ship is not the human's). A ship's ram plays no `Damage_` sound (its collision sound is `collision::sail`'s); a rock's
/// touch plays the struck section's `Damage_` sound at the contact.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub fn ram_damage(
    lib: Res<Library>,
    mut rng: ResMut<SimRng>,
    difficulty: Res<crate::scenario::Difficulty>,
    mut msgs: MessageReader<crate::collision::Ram>,
    mut ships: Query<(&Ship, &Transform, &mut Health, Option<&crate::campaign::MissionShip>, Option<&crate::ship::FleetMember>)>,
    (fleets, players): (Option<Res<crate::ship::Fleets>>, Option<Res<crate::commands::Players>>),
    mut sfx: MessageWriter<crate::audio::Sfx>,
    (mut last, mut tally): (ResMut<super::LastDamager>, crate::stats::Tallies),
) {
    let factors = super::difficulty::Factors::new(difficulty.0, players.as_deref(), fleets.as_deref());
    let human = |s: &Ship, m: Option<&crate::ship::FleetMember>| factors.human(m, s.side);
    for r in msgs.read() {
        let rammer = ships.get(r.b).ok().map(|(s, _, _, _, m)| human(s, m));
        // A rammer's player is credited; a rock's touch has no player.
        let by = ships.get(r.b).ok().map(|(s, ..)| s.side);
        let Ok((ship, tf, mut hp, ms, member)) = ships.get_mut(r.a) else { continue };
        if hp.destroyed {
            continue;
        }
        let class = &lib.classes[ship.class];
        // A rock's touch has no owner: it rams like a computer ship.
        let scale = factors.scale(Some(rammer.unwrap_or(false)), human(ship, member));
        let Some(k) = crate::collision::nearest_section(class, tf, r.at).filter(|k| *k < hp.sections.len()) else { continue };
        let d = r.damage * scale;
        let hit = apply_hit(class, &mut hp, k, &|_| [d, d, 0.0, 0.0, 0.0], ms.map_or(0.0, |m| m.invuln), Profile::ship(ship), &mut rng);
        tally.hit(by, r.a, hit.core, hit.guns);
        if rammer.is_some() {
            last.0.insert(r.a, (r.b, by)); // a rock's touch has no owner to credit
        } else if let Some(pool) = class.sections.get(k).and_then(|s| super::shells::damage_pool(material_key(&s.material))) {
            // PROVISIONAL: the original's ship-rock routine plays the stone pool; which pool and how often is not read here.
            sfx.write(super::shells::damage_sfx(pool, r.at, &mut rng));
        }
    }
}

#[cfg(test)]
mod tests;

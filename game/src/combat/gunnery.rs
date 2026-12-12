//! Guns: mount hierarchy, turret aim and lead, burst/reload timing, ship and base fire, shell launch (docs/re/gunnery.md).
use super::*;
use crate::Nearest;
use crate::alliance::Party;
use bevy::math::ops;
use bevy::math::ops::FloatPow;

#[derive(Clone)]
pub(super) struct GunState {
    pub(super) gun: String,
    pub(super) root: Entity,
    pub(super) cooldown: f32,
    pub(super) burst_left: u32,
    pub(super) burst_timer: f32,
    pub(super) base: Entity,
    pub(super) barrel: Entity,
    pub(super) muzzles: Vec<Entity>,
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    pub(super) aligned: bool,
    pub(super) was_aligned: bool,     // `aligned` as it stood before this step's turning (same test)
    pub(super) lob_wait: Option<f32>, // a clicked lob order's remaining fixed delay, set on the first step the order is seen
    pub(super) in_range: bool,        // a target is within range and the mount's arc (weapon bar: green outline)
    pub(super) dev: f32,              // the burst's deviation angle, drawn when the burst starts (every shot for a `dev_per_shot` gun)
    /// A beam gun's cycle (`combat/beam.rs`); always idle for shell guns.
    pub(super) beam: super::beam::Phase,
    /// The player's panic order on this gun (`FireRequest`).
    pub(super) request: FireRequest,
    /// A computer captain's rock-fire request (`RockWatch`): the gun fires once at the rock, then is spent.
    pub(super) rock_ask: bool,
}

/// Seconds a pending fire request on a direct-fire gun survives without a shot, and on a lobbing gun (docs/re/gunnery.md#fire-request-time-out).
const REQUEST_LAPSE: f32 = 2.0;
const REQUEST_LAPSE_LOB: f32 = 5.0;

/// A gun's pending "fire when possible" request: it stays until the gun has fired once, or until more than 2 s (5 s for a lobbing
/// gun) have passed since it was made. A shot or a time-out ends it for good: the same order does not ask again.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct FireRequest {
    age: Option<f32>,
    ended: bool,
}
impl FireRequest {
    pub(super) fn pending(&self) -> bool {
        self.age.is_some()
    }
    /// The order reaches the gun (a request already pending or ended by this order is not restarted).
    pub(super) fn ask(&mut self) {
        if !self.ended && self.age.is_none() {
            self.age = Some(0.0);
        }
    }
    /// Time passes `dt`; the request ends once its age is more than the lapse for this gun.
    pub(super) fn step(&mut self, dt: f32, lob: bool) {
        if let Some(age) = self.age.as_mut() {
            *age += dt;
            if *age > if lob { REQUEST_LAPSE_LOB } else { REQUEST_LAPSE } {
                (self.age, self.ended) = (None, true);
            }
        }
    }
    /// The gun fired: the request is spent.
    pub(super) fn fired(&mut self) {
        (self.age, self.ended) = (None, true);
    }
    /// The order is gone: the next one asks again.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Seconds between a computer captain's looks for a rock on its course (docs/re/gunnery.md "Computer captains shoot rocks on their course").
const ROCK_PERIOD: f32 = 1.0;

/// A computer ship's rock-fire clock and its pick: `rock` is set from one look until the next, and while it is the ship's guns
/// fire at it and at nothing else.
pub(super) struct RockWatch {
    since: f32,
    rock: Option<AimTarget>,
}
impl Default for RockWatch {
    fn default() -> Self {
        RockWatch { since: ROCK_PERIOD, rock: None }
    }
}
/// Marks the entities of a gun's visual hierarchy (root, base, barrel, muzzle points).
#[derive(Component)]
pub struct GunPart;
#[derive(Component)]
pub struct GunStates(pub(super) Vec<GunState>);
impl GunStates {
    pub fn names(&self) -> Vec<String> {
        self.0.iter().map(|s| s.gun.clone()).collect()
    }

    pub fn gun(&self, index: usize) -> &str {
        &self.0[index].gun
    }

    pub fn replace(&mut self, commands: &mut Commands, assets: &AssetServer, lib: &Library, ship: Entity, mount: &crate::data::Mount, index: usize, gun: &str) {
        commands.entity(self.0[index].root).try_despawn();
        self.0[index] = spawn_gun(commands, assets, lib, ship, mount, gun);
    }

    /// Each mount's visual root (a child of the ship, placed at the mount) and the seconds before it may fire again (0: loaded).
    /// Presentation only (the render profile's deck crews, `render/deckhands.rs`).
    pub fn reloads(&self) -> impl Iterator<Item = (Entity, f32)> + '_ {
        self.0.iter().map(|g| (g.root, g.cooldown.max(0.0)))
    }

    /// Every beam gun that is charging or firing: its mount index, gun name, first muzzle and phase. Presentation only (the render
    /// profile's beams, `render/beams.rs`).
    pub fn beams(&self) -> impl Iterator<Item = (usize, &str, Entity, super::beam::Phase)> + '_ {
        self.0.iter().enumerate().filter(|(_, g)| g.beam != super::beam::Phase::Idle).filter_map(|(i, g)| Some((i, g.gun.as_str(), *g.muzzles.first()?, g.beam)))
    }

    /// A refit re-creates every mount: loaded, no burst in progress.
    pub fn rearm(&mut self) {
        for g in &mut self.0 {
            (g.cooldown, g.burst_left, g.burst_timer, g.beam) = (0.0, 0, 0.0, Default::default());
        }
    }
}
/// Spawns the visual hierarchy of every mount as children of `ship` and returns the gun state (PROVISIONAL: guns start loaded).
pub fn spawn_guns(commands: &mut Commands, assets: &AssetServer, lib: &Library, ship: Entity, class: usize) -> GunStates {
    GunStates(lib.classes[class].mounts.iter().map(|m| spawn_gun(commands, assets, lib, ship, m, &m.gun)).collect())
}

pub(super) fn spawn_gun(commands: &mut Commands, assets: &AssetServer, lib: &Library, ship: Entity, m: &crate::data::Mount, gun: &str) -> GunState {
    let scene = |glb: &str| crate::data::scene(assets, glb);
    let g = &lib.guns[gun];
    let root = commands.spawn((GunPart, Transform { translation: m.pos, rotation: m.rot, ..default() }, Visibility::default(), ChildOf(ship))).id();
    let base = commands.spawn((GunPart, Transform::default(), Visibility::default(), ChildOf(root))).id();
    // The retail pivot is sometimes the scene root (NovaMortar.msb for Gun_NovaMortar, the StarHammer and
    // Ice Fist mortar; Plasma2ndDeckMediumDestroyerSides.msb for Gun_IC_PlasmaMed2Deck_DestroyerSides).
    // Those imports name one GLB as both base and barrel. Draw it once, on the pitching barrel: an empty
    // base still yaws, and elevation no longer leaves a second copy flat on the deck. A separate base mesh
    // (StarMortarHeavy.msb) is unchanged.
    if let Some(b) = &g.base
        && g.barrel.as_ref() != Some(b)
    {
        commands.entity(base).insert(scene(b));
    }
    // The barrel pitches about its pivot, but its mesh and the muzzle points are authored in the base's frame (on 24 of 26 barrels
    // with a pivot the muzzles sit on the mesh only that way): inside the pivot node they are drawn at minus the pivot.
    let barrel = commands.spawn((GunPart, Transform::from_translation(g.pivot), Visibility::default(), ChildOf(base))).id();
    if let Some(b) = &g.barrel {
        commands.spawn((GunPart, scene(b), Transform::from_translation(-g.pivot), Visibility::default(), ChildOf(barrel)));
    }
    let muzzles = g.muzzles.iter().map(|p| commands.spawn((GunPart, Transform::from_translation(*p - g.pivot), Visibility::default(), ChildOf(barrel))).id()).collect();
    GunState {
        gun: gun.into(),
        root,
        cooldown: 0.0,
        burst_left: 0,
        burst_timer: 0.0,
        base,
        barrel,
        muzzles,
        yaw: 0.0,
        pitch: 0.0,
        aligned: false,
        was_aligned: false,
        lob_wait: None,
        in_range: false,
        dev: 0.0,
        beam: Default::default(),
        request: Default::default(),
        rock_ask: false,
    }
}

// Straight projectile intercept; a slow torpedo needs more than the generic one-step lead.
pub(super) fn intercept_time(d: Vec3, relative_velocity: Vec3, speed: f32) -> Option<f32> {
    let a = relative_velocity.length_squared() - speed * speed;
    let b = 2.0 * d.dot(relative_velocity);
    let c = d.length_squared();
    if c < 0.000001 {
        return Some(0.0);
    }
    if a.abs() < 0.000001 {
        let t = -c / b;
        return (t.is_finite() && t >= 0.0).then_some(t);
    }
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return None;
    }
    [(-b - discriminant.sqrt()) / (2.0 * a), (-b + discriminant.sqrt()) / (2.0 * a)].into_iter().filter(|t| t.is_finite() && *t >= 0.0).reduce(f32::min)
}

/// Aim point with lead. Shells and torpedoes leave the gun at their own speed in the world frame (retail: launch speed equals
/// MuzzleSpeed whatever the firing ship's motion), so the lead uses the target's velocity only.
pub(super) fn aim_offset(d: Vec3, target_velocity: Vec3, speed: f32, torpedo: bool) -> Vec3 {
    if torpedo {
        let d = d.with_y(0.0);
        let velocity = target_velocity.with_y(0.0);
        // No reachable straight intercept: aim at the target, not an arbitrarily distant extrapolation.
        return intercept_time(d, velocity, speed).map_or(d, |t| d + velocity * t);
    }
    d + target_velocity * (d.length() / speed)
}

/// Launch velocity: MuzzleSpeed along `dir` in the world frame; the firing ship's velocity is not added (measured on retail
/// cannon, carronade and gattling shells). Torpedoes launch level.
pub(super) fn launch_velocity(dir: Vec3, speed: f32, torpedo: bool) -> Vec3 {
    if torpedo { dir.with_y(0.0).normalize_or_zero() * speed } else { dir * speed }
}

/// The launch velocity of gun `g` at a target at offset `d` moving at `target_velocity`, led and on the low arc as its gunners aim,
/// without spread: what a harpoon gun gives its grappling harpoon.
pub fn launch_at(g: &GunDef, d: Vec3, target_velocity: Vec3) -> Vec3 {
    let off = aim_offset(d, target_velocity, g.muzzle, false);
    launch_velocity(aim(off, g.muzzle, g.shell_gravity()), g.muzzle, false)
}

/// Launch direction for speed `s` to reach offset `d` under gravity `g`: the low arc, or straight when `g` is 0.
pub(super) fn aim(d: Vec3, s: f32, g: f32) -> Vec3 {
    if g <= 0.0 {
        return d.normalize();
    }
    let (r, h) = (Vec2::new(d.x, d.z).length(), d.y);
    let disc = s.squared().squared() - g * (g * r * r + 2.0 * h * s * s);
    let theta = if disc < 0.0 { std::f32::consts::FRAC_PI_4 } else { ops::atan((s * s - disc.sqrt()) / (g * r)) };
    let flat = Vec3::new(d.x, 0.0, d.z).normalize_or_zero();
    flat * ops::cos(theta) + Vec3::Y * ops::sin(theta)
}

/// Launch velocity of a lobbing gun (fixed `angle` above the horizon) that lands on offset `d`: the speed is solved for the
/// angle, as measured on retail star mortar shells (speed ~ sqrt(g * range) at ~45 degrees). None when the point is above
/// the arc. PROVISIONAL: retail elevations scattered 44-50 degrees; whether MuzzleSpeed caps the speed is not observed.
pub(super) fn lob_velocity(d: Vec3, angle: f32, g: f32) -> Option<Vec3> {
    let r = Vec2::new(d.x, d.z).length();
    let rise = r * ops::tan(angle) - d.y;
    if r < 0.5 || rise <= 0.1 {
        return None;
    }
    let speed = (g * r * r / (2.0 * ops::cos(angle).squared() * rise)).sqrt();
    let flat = Vec3::new(d.x, 0.0, d.z) / r;
    Some((flat * ops::cos(angle) + Vec3::Y * ops::sin(angle)) * speed)
}

/// A ship a gun may shoot at, from this frame's snapshot.
#[derive(Clone, Copy)]
pub(super) struct Contact {
    pub(super) entity: Entity,
    /// Its owner and whether it is a lifeboat, for the relation test.
    pub(super) party: Party,
    /// Where shots go: the clicked section or the hull's aim point, in world space.
    pub(super) aim_point: Vec3,
    /// Alive, script-visible and (once filtered per shooter) in sight.
    pub(super) visible: bool,
    pub(super) is_player: bool,
    pub(super) velocity: Vec3,
}
impl Contact {
    pub(super) fn aim(&self) -> AimTarget {
        AimTarget { entity: self.entity, position: self.aim_point, velocity: self.velocity }
    }
}
/// What a gun aims at: a point, its velocity (for lead) and the entity (`Entity::PLACEHOLDER` for a ground point).
#[derive(Clone, Copy)]
pub(super) struct AimTarget {
    pub(super) entity: Entity,
    pub(super) position: Vec3,
    pub(super) velocity: Vec3,
}

/// The object `t` (a rock, an animal or a base, with the side it fights for) if the ship `shooter` may shoot it: a rock always,
/// anything else when the relation test makes it hostile to the shooter (`by_hand`: the human's own aim may also take a thing of no player).
pub(super) fn object_target(space: &[(AimTarget, Option<Side>)], table: &crate::alliance::Alliances, t: Entity, shooter: Party, by_hand: bool) -> Option<AimTarget> {
    space.iter().find(|o| o.0.entity == t && o.1.is_none_or(|s| table.targetable(shooter, s, by_hand))).map(|o| o.0)
}

/// The line-of-fire hold covers the attack routine's guns: point-defence and mine-laying guns are fired by their own routines.
pub(super) fn held_by_line(blocked: bool, gun: &crate::data::GunDef, mine: bool) -> bool {
    blocked && !gun.point_defense && !mine
}

/// Whether a beam gun holds this tick. Shell guns hold for two reasons before they fire (`cloak_held`: a cloaked ship whose gun cannot
/// fire cloaked, and a friendly ship or scenery on the line to the target); a beam obeys the same two. The cloak hold is every gun's
/// whose "can be fired while cloaked" flag is false, a beam's too. PROVISIONAL: the original's beam gun is not traced for the line hold,
/// so it is taken to follow the other guns.
pub(super) fn beam_held(cloak_held: bool, line_blocked: bool, gun: &crate::data::GunDef) -> bool {
    cloak_held || held_by_line(line_blocked, gun, false)
}

/// One tick of a beam gun's cycle. A held gun drops a charge or a beam that is under way (as a shell gun drops the rest of its burst)
/// and starts nothing; otherwise `beam::advance` runs the cycle (`ready`: loaded, aligned and on a target).
pub(super) fn beam_step(phase: &mut super::beam::Phase, def: &crate::data::BeamDef, dt: f32, ready: bool, held: bool, range: f32) -> super::beam::Step {
    if held {
        *phase = super::beam::Phase::Idle;
        return super::beam::Step::None;
    }
    super::beam::advance(phase, def, dt, ready, range)
}

/// Whether a click on its bank's icon fires this gun once (#703): direct-fire guns. A lob bank's click arms it instead (the next map
/// click is its shot, docs/re/gunnery.md#lob-targeting-cursor); point defence and mines keep their own routines.
pub(super) fn bank_click_fires(gun: &crate::data::GunDef, indirect: bool, mine: bool) -> bool {
    !indirect && !gun.point_defense && !mine
}

/// Panic fire skips lobbing, point-defence and mine-laying guns (they are left to their own routines); every other gun,
/// torpedo launchers included, fires. `mine` is whether the gun lays mines.
pub(super) fn panic_fires(gun: &crate::data::GunDef, mine: bool) -> bool {
    gun.lob.is_none() && !gun.point_defense && !mine
}

/// Panic fire: the nearest visible ship hostile to the gun's owner (`hostile`, of the contact's side) within this gun's maximum range
/// and mount arc. Each gun finds its own target. No human/computer test: with two humans, each one's panic fire uses its own ship's
/// hostility (#719). PROVISIONAL: the arc test (the original's finder was read testing range only), ships only (the original also
/// takes dragons).
pub(super) fn panic_target(contacts: &[Contact], tf: &Transform, mount: &crate::data::Mount, gun: &crate::data::GunDef, hostile: impl Fn(Party) -> bool) -> Option<AimTarget> {
    let origin = tf.transform_point(mount.pos);
    let to_mount = (tf.rotation * mount.rot).inverse();
    let in_arc = contacts.iter().filter(|c| hostile(c.party) && c.visible).filter(|c| {
        let offset = c.aim_point - origin;
        let local = to_mount * offset;
        Vec2::new(offset.x, offset.z).length() <= gun.range[2] && crate::geom::arc_covers(local, mount.arc)
    });
    crate::nearest(in_arc, origin, |c| c.aim_point).map(Contact::aim)
}

/// How often a computer ship picks new ground-fire points for its lob guns: the ship AI's think period, in seconds. PROVISIONAL.
const GROUND_THINK: f32 = 0.5;

/// A computer ship's lob-gun aim points, one per bank, renewed every `GROUND_THINK` seconds.
pub(super) struct GroundAim {
    since: f32,
    banks: Vec<(usize, Vec3)>,
}
impl Default for GroundAim {
    fn default() -> Self {
        GroundAim { since: GROUND_THINK, banks: Vec::new() }
    }
}

/// The ground point a computer ship's lob guns lead towards (flat distances, world units).
/// A base is aimed at as it stands. Any other target: its position plus its velocity times k seconds (k uniform in 5..10), plus a
/// flat random offset of up to that same lead distance. The point is used only when it lies farther than a distance drawn
/// uniformly from 50..70 from the shooter; otherwise None and the guns keep their old point.
pub(super) fn ground_point(own: Vec3, target: &AimTarget, base: bool, rng: &mut Rng) -> Option<Vec3> {
    let point = if base {
        target.position
    } else {
        let lead = target.velocity * rng.range(5.0, 10.0);
        let flat = rng.direction().with_y(0.0).normalize_or_zero();
        target.position + lead + flat * rng.range(0.0, lead.length())
    };
    let gate = rng.range(50.0, 70.0);
    (Vec2::new(point.x - own.x, point.z - own.z).length() > gate).then_some(point)
}

/// One aim point for a lob bank: the ground point moved by a fresh random flat offset of at most one unit, on the flight plane.
pub(super) fn bank_point(point: Vec3, rng: &mut Rng) -> Vec3 {
    let d = rng.direction();
    Vec3::new(point.x + d.x, 0.0, point.z + d.z)
}

/// Aims every mount at the chosen target (base yaw, barrel pitch at the gun's rotation speeds) and fires aligned, loaded guns
/// from the muzzle points.
pub(super) fn fire(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    fxl: Res<FxLib>,
    mut manual_fire: Query<&mut ManualFire>,
    look: Res<Look>,
    (mut rng, spawn_order, mut start): (ResMut<SimRng>, Query<&crate::scenario::SpawnIndex>, crate::scenario::BattleStart),
    mut sfx: MessageWriter<Sfx>,
    mut fired: MessageWriter<Fired>,
    objects: Query<
        (Entity, &Transform, Option<&crate::environment::SpaceAnimal>, Option<(&ArmedBase, &Health, &crate::campaign::MissionBase)>),
        (Or<(With<Asteroid>, With<crate::environment::SpaceAnimal>, With<ArmedBase>)>, Without<GunPart>),
    >,
    (campaign, table, mut cloaks): (Option<Res<crate::rules::BattleScript>>, crate::alliance::Viewer, Query<&mut crate::cloak::Cloak>),
    mut shooters: Query<(
        Entity,
        &Transform,
        &Ship,
        &mut GunStates,
        &Health,
        Option<&crate::campaign::MissionShip>,
        Has<crate::commands::Commander>,
        Option<&crate::ship::FleetPilot>,
        Option<&crate::crew_arms::CrewPosts>,
        Option<&crate::environment::ScanFactor>,
        // Not retail: an abandoned hull (`OP Abandon Ship`) cannot fire.
        Has<crate::lifeboats::Abandoned>,
    )>,
    others: Query<(
        Entity,
        &Transform,
        &Ship,
        &Health,
        Has<crate::commands::Commander>,
        Option<&crate::campaign::MissionShip>,
        Option<&crate::environment::ScanFactor>,
        Option<&crate::crew_arms::CrewPosts>,
    )>,
    mut parts: Query<&mut Transform, (With<GunPart>, Without<Ship>)>,
    (globals, threats, sensors, captains, mut mine_laying, mut ground, scenery, mut rock_watch): (
        Query<&ChildOf, With<GunPart>>,
        Query<(Entity, &Transform, &Shell), (Without<GunPart>, Without<Ship>)>,
        Res<crate::environment::Sensors>,
        Query<&crate::ship::TargetSlot>,
        Local<bevy::platform::collections::HashMap<Entity, MineLaying>>,
        Local<bevy::platform::collections::HashMap<Entity, GroundAim>>,
        Query<(Entity, &crate::collision::Obstacle, Option<&Visibility>, Option<&Asteroid>), (Without<Ship>, Without<GunPart>)>,
        Local<bevy::platform::collections::HashMap<Entity, RockWatch>>,
    ),
) {
    if start.is_new() {
        mine_laying.clear();
        ground.clear();
        rock_watch.clear();
    }
    let dt = time.delta_secs();
    // Point-defence targets: torpedoes and mines in flight, with their side.
    let incoming: Vec<(AimTarget, Side)> = threats
        .iter()
        .filter(|(_, _, shell)| shell.torpedo || matches!(shell.payload, Payload::Mine { .. }))
        .map(|(entity, transform, shell)| (AimTarget { entity, position: transform.translation, velocity: shell.vel }, shell.side))
        .collect();
    // 'NIS Toggle NIS mode Gun Accuracy': scripted broadsides fly true.
    let nis_aim = campaign.as_deref().is_some_and(|m| m.script.nis_accuracy);
    // Script visibility stays separate from observer-dependent detection.
    let contacts: Vec<Contact> = others
        .iter()
        .map(|(entity, transform, ship, health, is_player, mission_ship, ..)| Contact {
            entity,
            party: Party::ship(ship, &lib),
            aim_point: transform.transform_point(ship_aim_point(&lib.classes[ship.class], health, None)),
            visible: !health.destroyed && mission_ship.is_none_or(|m| m.visible),
            is_player,
            velocity: transform.rotation * Vec3::NEG_Z * ship.speed,
        })
        .collect();
    // Rocks, animals and bases with the side each fights for (none for a rock; a hidden animal is left out). Whether a ship may shoot
    // one is its own side's question (`rock`): a computer ship's foes are its owner's, not the human's.
    let space: Vec<(AimTarget, Option<Side>)> = objects
        .iter()
        .filter(|(_, _, a, b)| a.is_none_or(|a| a.visible) && b.is_none_or(|b| !b.1.destroyed))
        .filter_map(|(entity, transform, animal, base)| {
            let position = match base {
                Some((b, h, _)) => transform.transform_point(base_aim_point(&lib.classes[b.class], h, None)?),
                None => transform.translation,
            };
            let owner = animal.map(|a| table.side_or_neutral(&a.owner)).or_else(|| base.map(|(_, _, b)| b.side));
            Some((AimTarget { entity, position, velocity: animal.map_or(Vec3::ZERO, |a| a.velocity) }, owner))
        })
        .collect();
    let rock = |t: Entity, shooter: Party, by_hand: bool| object_target(&space, &table, t, shooter, by_hand);
    // The world point of a spot clicked on a ship or a base (in its frame), checked against its sections as the click was.
    let spot_aim = |t: Entity, p: Vec3| -> Option<Vec3> {
        if let Ok((_, tf, s, h, ..)) = others.get(t) {
            return Some(tf.transform_point(ship_aim_point(&lib.classes[s.class], h, Some(p))));
        }
        let (_, tf, _, base) = objects.get(t).ok()?;
        let (b, h, _) = base?;
        Some(tf.transform_point(base_aim_point(&lib.classes[b.class], h, Some(p))?))
    };
    // Bases of any side, for the computer captains that hunt a hostile base.
    let base_targets: Vec<(AimTarget, Side)> = objects
        .iter()
        .filter_map(|(entity, transform, _, base)| {
            let (b, h, mb) = base.filter(|b| !b.1.destroyed)?;
            let side = mb.side;
            let position = transform.transform_point(base_aim_point(&lib.classes[b.class], h, None)?);
            Some((AimTarget { entity, position, velocity: Vec3::ZERO }, side))
        })
        .collect();
    let mut seen: Vec<Contact> = Vec::with_capacity(contacts.len()); // reused: refilled per shooter
    let mut observers: Option<Vec<crate::cloak::Observer>> = None; // every ship as a lookout, built at the first cloaked torpedo
    // In spawn order: every shooter draws from the shared `Rng`, and the query's own order differs between launches and restarts.
    // Each ship's guns draw in mount order (the order of its `GunStates`).
    let order = crate::scenario::in_spawn_order(&spawn_order, shooters.iter().map(|s| s.0), |e| *e);
    let mut walk = shooters.iter_many_mut(&order);
    while let Some(item) = walk.fetch_next() {
        let Ok((me, tf, ship, mut states, health, mission, primary, pilot, posts, scan, abandoned)) = item else { continue };
        // A Dummy fires nothing, mines and point defence included (PROVISIONAL). A ship a rule has hidden still fires: the original tests
        // "hidden" only on a target, never on the shooter (#808).
        if health.destroyed || abandoned || mission.is_some_and(|m| m.stance == crate::rules::Stance::Dummy) {
            ground.remove(&me);
            continue;
        }
        // A fully cloaked ship is a gun target only for a side in its list (`cloak::Cloak::known`).
        let hidden = |c: &Contact| cloaks.get(c.entity).is_ok_and(|k| k.hidden_from(ship.side));
        seen.clear();
        seen.extend(contacts.iter().map(|c| Contact { visible: c.visible && !hidden(c) && sensors.in_sight(me, c.entity, campaign.as_deref()), ..*c }));
        let cloaked_now = cloaks.get(me).is_ok_and(|c| c.holds_fire());
        let class = &lib.classes[ship.class];
        // The shooter in the relation test.
        let us = Party::ship(ship, &lib);
        // A command ship's attack click (its ordered target) and manual fire orders.
        let own = if primary { captains.get(me).ok().and_then(crate::ship::TargetSlot::ordered).map(|o| o.0) } else { None };
        let fire = if primary { manual_fire.get(me).ok().copied().unwrap_or_default() } else { ManualFire::default() };
        // A human's command ship: only the clicked target (retail: direct-fire guns need an enemy click or panic fire). Every other
        // ship, a human's secondaries and allied computer fleets included, fires at its captain's target: the original gives a
        // human's secondaries the computer captain's pick (procyon-re `evidence/ai-captain/`, Q4), not a nearest-enemy rule.
        let ship_target = if pilot.is_some_and(|p| p.hold_fire) || mission.is_some_and(|m| m.hold_fire) {
            None
        } else if let Some(t) = pilot.filter(|_| !primary).and(captains.get(me).ok()).and_then(crate::ship::TargetSlot::ordered).map(|o| o.0) {
            seen.iter().find(|c| c.entity == t && table.hostile(c.party, us) && c.visible).map(Contact::aim).or_else(|| rock(t, us, false))
        } else if let (true, Some(r)) = (primary, own.and_then(|t| rock(t, us, true))) {
            Some(r) // selected space object (asteroid or whale)
        } else {
            match primary {
                true => seen.iter().find(|c| Some(c.entity) == own && table.targetable(us, c.party, true) && c.visible).map(Contact::aim),
                // Computer ships fire at their captain's target (ship::TargetSlot): a ship, a base or an animal hostile to their own
                // side, or a rock the script ordered attacked; without one, the player ship when it is hostile.
                // A ship target is aimed at the section its captain picked on choosing it (ship::TargetSlot), not the hull's centre.
                false => match captains.get(me).ok().and_then(crate::ship::TargetSlot::aim) {
                    Some((t, local)) => seen
                        .iter()
                        .find(|c| c.entity == t && c.visible && table.hostile(c.party, us))
                        .map(|c| AimTarget { position: local.and_then(|l| others.get(t).ok().map(|o| o.1.transform_point(l))).unwrap_or(c.aim_point), ..c.aim() })
                        .or_else(|| base_targets.iter().find(|b| b.0.entity == t && table.hostile(b.1, us)).map(|b| b.0))
                        .or_else(|| rock(t, us, false)),
                    None => seen.iter().find(|c| c.is_player && c.visible && table.hostile(c.party, us)).map(Contact::aim),
                },
            }
        };
        // A human's ship aims at the spot its own attack order names: its click, or the command ship's that fleet attack copied (the
        // original keeps the click point in the ship's slot for the life of the order).
        let spot = if primary || pilot.is_some() { captains.get(me).ok().and_then(crate::ship::TargetSlot::ordered) } else { None };
        let ship_target = ship_target.map(|t| match spot {
            Some((e, Some(p))) if e == t.entity => AimTarget { position: spot_aim(e, p).unwrap_or(t.position), ..t },
            _ => t,
        });
        let ship_target = ship_target.filter(|t| sensors.in_sight(me, t.entity, campaign.as_deref()));
        // A computer captain holds fire while a friendly ship or scenery is on the line to the aim point (docs/re/gunnery.md).
        let blocked = |t: &AimTarget| {
            let (start, end) = (tf.translation, t.position);
            let friends = others.iter().filter(|o| o.0 != me).filter_map(|(_, otf, os, ..)| {
                let oc = &lib.classes[os.class];
                table.allied(us, Party::ship(os, &lib)).then(|| (otf.transform_point(oc.sphere.0), oc.sphere.1))
            });
            crate::line_of_fire::friend_in_line(start, end, friends)
                || crate::line_of_fire::scenery_in_line(
                    start,
                    end,
                    class.radius,
                    scenery.iter().filter(|(_, _, v, _)| *v != Some(&Visibility::Hidden)).map(|(e, o, _, rock)| crate::line_of_fire::Scenery {
                        sphere: o.sphere(),
                        mesh: rock.is_none().then_some(o),
                        target: e == t.entity,
                    }),
                )
        };
        // A computer captain looks for a rock on its course once a second (docs/re/gunnery.md); the pick stands until the next look.
        let rock_busy = if primary || pilot.is_some_and(|p| p.hold_fire) || mission.is_some_and(|m| m.hold_fire) {
            None
        } else {
            let watch = rock_watch.entry(me).or_default();
            watch.since += dt;
            if watch.since >= ROCK_PERIOD {
                watch.since = 0.0;
                let course = crate::collision::avoid::Me {
                    pos: tf.translation,
                    heading: ship.heading,
                    speed: ship.speed,
                    bounds: class.collision_bounds,
                    radius: class.radius,
                    priority: 0.0,
                    lifeboat: false,
                    moved: 0.0,
                };
                let live =
                    scenery.iter().filter(|(_, _, v, _)| *v != Some(&Visibility::Hidden)).filter_map(|(e, o, _, rock)| rock.filter(|r| r.hp > 0.0).map(|r| (e, o, r.velocity)));
                let pick = crate::collision::avoid::rock_in_the_way(
                    &course,
                    (tf.transform_point(class.sphere.0), class.sphere.1),
                    class.sight * scan.map_or(1.0, |s| s.0),
                    live.clone().map(|(e, o, _)| (e, o)),
                );
                watch.rock =
                    pick.and_then(|e| live.clone().find(|r| r.0 == e)).map(|(e, o, velocity)| AimTarget { entity: e, position: o.sphere().0, velocity }).filter(|t| !blocked(t));
                for state in states.0.iter_mut() {
                    state.rock_ask = watch.rock.is_some();
                }
            }
            watch.rock
        };
        let line_blocked = rock_busy.is_none() && !primary && ship_target.is_some_and(|t| blocked(&t));
        let is_mine = |gun: &str| matches!(lib.bullets[&lib.guns[gun].bullet].payload, Payload::Mine { .. });
        let laying = states.0.iter().any(|s| is_mine(&s.gun)) && {
            let hostile = contacts.iter().any(|c| table.hostile(c.party, us) && c.visible && !hidden(c));
            let nearest = seen.iter().filter(|c| table.hostile(c.party, us) && c.visible).map(|c| c.aim_point.distance(tf.translation)).fold(f32::MAX, f32::min);
            mine_laying.entry(me).or_default().step(dt, hostile, ship.speed.abs(), nearest)
        };
        // Computer ships' lob guns aim at ground points (see `ground_point`), renewed at the AI's think rate; with no target the
        // points are dropped.
        let lob_banks: Vec<usize> = if primary || ship_target.is_none() {
            Vec::new()
        } else {
            let mut banks: Vec<usize> = class.mounts.iter().zip(states.0.iter()).filter(|(_, s)| lib.guns[&s.gun].lob.is_some() && !is_mine(&s.gun)).map(|(m, _)| m.bank).collect();
            banks.sort_unstable();
            banks.dedup();
            banks
        };
        match ship_target.filter(|_| !lob_banks.is_empty()) {
            None => {
                ground.remove(&me);
            }
            Some(t) => {
                let aim = ground.entry(me).or_default();
                aim.since += dt;
                if aim.since >= GROUND_THINK && !line_blocked {
                    aim.since = 0.0;
                    let base = objects.get(t.entity).is_ok_and(|o| o.3.is_some());
                    if let Some(point) = ground_point(tf.translation, &t, base, &mut rng) {
                        aim.banks = lob_banks.iter().map(|b| (*b, bank_point(point, &mut rng))).collect();
                    }
                }
            }
        }
        let ground_banks: Vec<(usize, Vec3)> = ground.get(&me).map(|g| g.banks.clone()).unwrap_or_default();
        let pending = if primary { fire.shot } else { None };
        let (mut shot_fired, mut shot_engaged) = (false, false);
        for (mount, state) in class.mounts.iter().zip(states.0.iter_mut()) {
            // The player's indirect guns only fire at a clicked ground point.
            let on_shot = pending.is_some_and(|s| s.0 == mount.bank);
            let gun = &lib.guns[&state.gun];
            // A clicked bank's single volley: its direct-fire guns (not lob, point-defence or mine guns).
            let once = primary && (fire.bank == Some(mount.bank) || fire.volley) && bank_click_fires(gun, is_indirect(&lib, &state.gun), is_mine(&state.gun));
            // Panic order or a bank click: each qualifying gun holds a request that a shot, or its time-out, ends.
            if primary && fire.panic {
                if panic_fires(gun, is_mine(&state.gun)) {
                    state.request.ask();
                    state.request.step(dt, gun.lob.is_some());
                }
            } else if once {
                state.request.ask();
                state.request.step(dt, gun.lob.is_some());
            } else {
                state.request.clear();
            }
            let gun_target = match (primary && is_indirect(&lib, &state.gun), pending) {
                // Mine guns never aim: while the ship lays mines they drop them along the mount's rest direction.
                _ if is_mine(&state.gun) => laying.then(|| AimTarget {
                    entity: Entity::PLACEHOLDER,
                    position: tf.transform_point(mount.pos) + tf.rotation * mount.rot * Vec3::NEG_Z * gun.range[2] / 2.0,
                    velocity: Vec3::ZERO,
                }),
                // Point defence: the nearest hostile torpedo or mine within its maximum range (retail: PD guns never fire at ships).
                _ if gun.point_defense => crate::nearest(
                    incoming.iter().filter(|(threat, side)| table.hostile(*side, us) && threat.position.distance(tf.transform_point(mount.pos)) <= gun.range[2]),
                    tf.translation,
                    |(threat, _)| threat.position,
                )
                .map(|(threat, _)| *threat),
                // A rock on the captain's course holds every gun that has not fired at it yet; the attack routine's own fire waits.
                _ if rock_busy.is_some() => rock_busy.filter(|_| state.rock_ask),
                // The first shot ends the request, not the gun's own target: the rest of its burst follows it (docs/re/gunnery.md).
                (false, _) if primary && fire.panic && (state.request.pending() || state.burst_left > 0) && panic_fires(gun, is_mine(&state.gun)) => {
                    panic_target(&seen, tf, mount, gun, |s| table.hostile(us, s)).or(ship_target)
                }
                (false, _) if !primary && gun.lob.is_some() => {
                    ground_banks.iter().find(|b| b.0 == mount.bank).map(|b| AimTarget { entity: Entity::PLACEHOLDER, position: b.1, velocity: Vec3::ZERO })
                }
                // Auto fire off (the original's way): a command ship's gun fires at its target only for a click (the rest of that burst follows).
                (false, _) if primary && !fire.auto && !(once && (state.request.pending() || state.burst_left > 0)) => None,
                (false, _) => ship_target,
                (true, Some((bank, point))) if bank == mount.bank => Some(AimTarget { entity: Entity::PLACEHOLDER, position: point, velocity: Vec3::ZERO }),
                _ => None,
            };
            // PROVISIONAL (owner retail recollection): torpedoes cannot target base towers.
            let gun_target = gun_target.filter(|t| !gun.bullet_torpedo || !objects.get(t.entity).is_ok_and(|o| o.3.is_some()));
            state.cooldown -= dt;
            state.burst_timer -= dt;
            let mount_rot = tf.rotation * mount.rot;
            let origin = tf.transform_point(mount.pos);
            let dead = mount.parent.is_some_and(|p| health.sections[p] <= 0.0);
            // A harpoon gun fires with its bank like any gun: its first bullet is an ordinary damaging harpoon; only grappling
            // switches it to its second, the grappling harpoon (docs/re/boarding.md "Harpoon guns"). A dead mount section rests its gun.
            let aim_at = gun_target.filter(|_| !dead);
            // Guns that cannot fire while cloaked are held from the first moment of cloaking until the decloak is over: the turret
            // neither tracks nor fires (torpedoes and the light Gattling are never held, and firing does not touch the cloak).
            let cloak_held = cloaked_now && !gun.cloak_fire;
            let engaged = aim_or_hold(state, gun, mount, mount_rot, origin, aim_at, dt, &mut parts, cloak_held);
            shot_engaged |= on_shot && engaged.is_some();
            // A beam gun charges, then holds its beam (combat/beam.rs burns what it touches); it fires no shells.
            if let Some(def) = &gun.beam {
                let ready = engaged.is_some() && state.cooldown <= 0.0 && state.aligned;
                if dead {
                    state.beam = super::beam::Phase::Idle;
                }
                // The cloak and line-of-fire holds of the shell guns below apply to a beam too.
                let held = beam_held(cloak_held, line_blocked, gun);
                match beam_step(&mut state.beam, def, dt, ready && !dead, held, gun.range[2]) {
                    super::beam::Step::Charge => {
                        shot_fired |= on_shot;
                        state.request.fired();
                        let target = gun_target.map(|t| t.entity).filter(|e| *e != Entity::PLACEHOLDER);
                        fired.write(Fired { shooter: me, target, bullet: gun.bullet.clone(), torpedo: gun.bullet_torpedo, mine: gun.bullet_family.is_mine() });
                        if let Some((n, vol, max)) = &gun.sound {
                            sfx.write(Sfx { name: n.clone(), at: Some(origin), vol: *vol, max: *max });
                        }
                    }
                    super::beam::Step::Fire => {
                        let muzzle = state.muzzles.first().copied();
                        if let (Some(n), Some(mz), Some(mg)) = (&gun.muzzle_fx, muzzle, muzzle.and_then(|m| muzzle_pose(m, tf, &parts, &globals))) {
                            let forward = mg.rotation() * Vec3::NEG_Z;
                            fx::spawn_with(
                                &mut commands,
                                &fxl,
                                n,
                                Some(mz),
                                Transform::default(),
                                mg.compute_transform(),
                                false,
                                fx::Origin { forward: Some(forward), ..default() },
                            );
                        }
                    }
                    super::beam::Step::Done => state.cooldown = gun.reload,
                    super::beam::Step::None => {}
                }
                continue;
            }
            let Some((aim_dir, distance)) = engaged else {
                state.burst_left = 0;
                continue;
            };
            // Line-of-fire hold: the guns keep tracking but the attack routine's guns do not fire; point defence and mine laying
            // have their own routines.
            if held_by_line(line_blocked, gun, is_mine(&state.gun)) {
                state.burst_left = 0;
                continue;
            }
            // Accuracy factor: 0 for a ship in warning-shot mode, 0.1 in a cinematic; else every ship, computer or not, uses 1 - 0.8 x the
            // gunnery of the gunner in the gun's own bank slot (+ the ship's leadership bonus), from its own crew and arms record
            // (`crew_arms::CrewArms`; an empty slot takes the stand-in, no crew at all is skill 0). PROVISIONAL: a captain or first mate
            // standing in as gunner gains the bonus like a gunner (their own posts never do; not read).
            let factor = || {
                if let Some(f) = mode_factor(mission.is_some_and(|ms| ms.warning_shots), nis_aim) {
                    return f;
                }
                let slot = crate::crew_arms::weapon_banks(&lib, class).iter().position(|(b, _)| *b == mount.bank);
                gunner_accuracy(posts.map_or(0.0, |p| p.gunner_skill(slot) + crate::crew_arms::leadership_bonus(crate::scenario::SpawnIndex::of(&spawn_order, me), p)))
            };
            // A clicked lob order shoots a fixed time after the click (docs/re/gunnery.md#lob-shells), not at first alignment.
            let lob_ready = if on_shot && gun.lob.is_some() {
                lob_order_ready(&mut state.lob_wait, state.was_aligned, dt)
            } else {
                state.lob_wait = None;
                true
            };
            if state.burst_left == 0 && state.cooldown <= 0.0 && state.aligned && lob_ready {
                state.burst_left = gun.burst;
                shot_fired |= on_shot;
                state.request.fired();
                state.rock_ask = false;
                if !gun.point_defense {
                    let target = gun_target.map(|t| t.entity).filter(|e| *e != Entity::PLACEHOLDER);
                    fired.write(Fired { shooter: me, target, bullet: gun.bullet.clone(), torpedo: gun.bullet_torpedo, mine: gun.bullet_family.is_mine() });
                }
                // Decoded: the gunner shortens only a torpedo launcher's wait (all other guns reload at their authored time).
                let cut = if gun.torpedo_launcher { gunner_reload_cut(posts, &lib, class, mount.bank) } else { 0.0 };
                state.cooldown = gun.burst_cycle_cut(cut);
                state.burst_timer = 0.0;
                if !gun.dev_per_shot {
                    state.dev = burst_deviation(gun, distance, factor(), &mut rng);
                }
            }
            if state.burst_left > 0 && state.burst_timer <= 0.0 {
                state.burst_left -= 1;
                state.burst_timer = gun.burst_reload;
                if gun.dev_per_shot {
                    state.dev = burst_deviation(gun, distance, factor(), &mut rng);
                }
                // Every muzzle of the mount launches a shell on each shot, each with its own turn (docs/re/gunnery.md#muzzles).
                for i in 0..state.muzzles.len() {
                    let muzzle = state.muzzles[i];
                    let turn = burst_turn(aim_dir, state.dev, &mut rng);
                    let dir = turn * aim_dir;
                    let side = ship.side;
                    let goal = gun_target.map(|t| t.position);
                    let shot = Launch {
                        vel: gun.lob.and_then(|a| lob_velocity(goal? - origin, a, gun.shell_gravity())).map(|v| turn * v),
                        aim: goal.filter(|_| is_indirect(&lib, &state.gun)),
                        pd: gun.point_defense,
                        harmless: mission.is_some_and(|ms| ms.warning_shots),
                        ricochet: band(gun, distance, gun.ricochet),
                        ours: table.friendly(ship.side),
                    };
                    launch_shell(
                        &mut commands,
                        &assets,
                        &lib,
                        &fxl,
                        &look,
                        &mut sfx,
                        gun,
                        muzzle,
                        muzzle_pose(muzzle, tf, &parts, &globals),
                        origin,
                        dir,
                        side,
                        me,
                        gun_target.map(|t| t.entity),
                        shot,
                    );
                }
                // A torpedo launcher's shot while its ship is fully cloaked: the other sides may learn of the ship. The lookouts' draws
                // come from the battle stream right after this gun's muzzle draws (`cloak::Cloak::torpedo_fired`); no other gun, the
                // light Gattling included, does this. PROVISIONAL: once per shot of the burst (the retail launchers fire one-shot bursts).
                if gun.torpedo_launcher
                    && let Ok(mut c) = cloaks.get_mut(me)
                    && c.state == crate::cloak::State::Full
                {
                    let watchers = observers.get_or_insert_with(|| {
                        crate::cloak::observers(crate::scenario::in_spawn_order(&spawn_order, others.iter(), |o| o.0).into_iter().map(|(e, otf, os, .., scan, posts)| {
                            let oc = &lib.classes[os.class];
                            let bonus = |p| crate::crew_arms::leadership_bonus(crate::scenario::SpawnIndex::of(&spawn_order, e), p);
                            let chance = posts.map_or(0.0, |p| p.spotting_chance(&crate::boarding::counts(&oc.name), bonus(p)));
                            crate::cloak::Observer::new(os.side, otf.translation, oc.sight * scan.map_or(1.0, |f| f.0), chance)
                        }))
                    });
                    c.torpedo_fired(ship.side, tf.translation, watchers, &table, || rng.f());
                }
            }
        }
        // The panic order is over once no gun still holds its request or is in the middle of the burst it fired.
        if primary
            && fire.panic
            && !states.0.iter().any(|s| s.request.pending() || s.burst_left > 0)
            && let Ok(mut f) = manual_fire.get_mut(me)
        {
            f.panic = false;
        }
        // A bank click's volley is over once no gun of the bank still holds its request or is in the middle of its burst; a click on
        // the enemy's, once no gun at all does.
        if primary
            && (fire.bank.is_some() || fire.volley)
            && let Ok(mut f) = manual_fire.get_mut(me)
        {
            let busy = |bank: Option<usize>| class.mounts.iter().zip(states.0.iter()).any(|(m, s)| bank.is_none_or(|b| m.bank == b) && (s.request.pending() || s.burst_left > 0));
            if fire.bank.is_some() && !busy(fire.bank) {
                f.bank = None;
            }
            if fire.volley && !busy(None) {
                f.volley = false;
            }
        }
        // One click, one shot: drop the point once fired, or when the bank cannot reach it.
        if pending.is_some()
            && (shot_fired || !shot_engaged)
            && let Ok(mut f) = manual_fire.get_mut(me)
        {
            f.shot = None;
        }
    }
}

/// The retail lay-mines routine of every ship with mine guns (docs/re/gunnery.md#mine-laying): while a hostile ship exists it
/// lays for 10 s, then waits; a new spell starts once the ship moves faster than 1 unit/s and 20 s have passed since the last
/// change, or at once when the nearest enemy in sight is within 50 units.
#[derive(Default, Clone, Copy)]
pub(super) struct MineLaying {
    on: bool,
    since: f32,
}
impl MineLaying {
    pub(super) fn step(&mut self, dt: f32, hostile: bool, speed: f32, nearest: f32) -> bool {
        self.since += dt;
        if hostile {
            let start = !self.on && ((speed > 1.0 && self.since > 20.0) || nearest < 50.0);
            if start || (self.on && self.since > 10.0) {
                (self.on, self.since) = (start, 0.0);
            }
        }
        self.on
    }
}

/// Per-shot extras of `launch_shell`: a solved lob velocity, the indirect aim point, point-defence and warning-shot flags.
#[derive(Default)]
pub(super) struct Launch {
    pub(super) vel: Option<Vec3>,
    pub(super) aim: Option<Vec3>,
    pub(super) pd: bool,
    pub(super) harmless: bool,
    pub(super) ricochet: f32,
    /// Fired from the local player's side of the alliance table (`alliance::Viewer`): drawn as friendly shells. Presentation only.
    pub(super) ours: bool,
}

/// A muzzle's world pose from the simulation's own transforms: the gun parts' local poses up to the ship or base (`root`, its pose this
/// tick). Not `GlobalTransform`: that is propagated once per frame from the drawn, interpolated pose, so a shell would start at a point
/// that depends on the frame rate and the frames' grouping of ticks, and two machines of a match would part ways (#369 phase 4).
fn muzzle_pose(muzzle: Entity, root: &Transform, parts: &Query<&mut Transform, (With<GunPart>, Without<Ship>)>, chain: &Query<&ChildOf, With<GunPart>>) -> Option<GlobalTransform> {
    let mut locals = vec![];
    let mut e = muzzle;
    loop {
        locals.push(*parts.get(e).ok()?);
        match chain.get(e) {
            Ok(up) if parts.contains(up.parent()) => e = up.parent(),
            _ => break,
        }
    }
    Some(locals.iter().rev().fold(GlobalTransform::from(*root), |g, t| g.mul_transform(*t)))
}

/// Spawns one shell of gun `g` from muzzle `mz` (its fire sound, muzzle flash and bullet effect included).
pub(super) fn launch_shell(
    commands: &mut Commands,
    assets: &AssetServer,
    lib: &Library,
    fxl: &FxLib,
    look: &Look,
    sfx: &mut MessageWriter<Sfx>,
    g: &GunDef,
    mz: Entity,
    mgt: Option<GlobalTransform>,
    origin: Vec3,
    dir: Vec3,
    side: Side,
    shooter: Entity,
    target: Option<Entity>,
    shot: Launch,
) {
    let from = mgt.map_or(origin, |t| t.translation());
    let b = &lib.bullets[&g.bullet];
    // PROVISIONAL: one fire sound per shell of a burst.
    if let Some((n, vol, max)) = &g.sound {
        sfx.write(Sfx { name: n.clone(), at: Some(from), vol: *vol, max: *max });
    }
    let mat = if shot.ours { look.shell.clone() } else { look.enemy_shell.clone() };
    let vel = shot.vel.unwrap_or_else(|| launch_velocity(dir, g.muzzle, g.bullet_torpedo));
    let stf = Transform::from_translation(from).looking_to(vel, Vec3::Y);
    let mine = matches!(b.payload, Payload::Mine { .. });
    let shell = commands
        .spawn((
            Shell {
                // A laid mine sits where it was dropped: the muzzle speed is kept on its physics, which its drift never reads.
                vel: if mine { Vec3::ZERO } else { vel },
                age: 0.0,
                lifetime: b.lifetime,
                // Mines do not fall.
                gravity: if mine { 0.0 } else { g.shell_gravity() },
                bullet: g.bullet.clone(),
                torpedo: b.torpedo,
                side,
                shooter,
                target,
                angular_velocity: 0.0,
                payload: b.payload,
                aim: shot.aim,
                pd: shot.pd,
                hp: b.hitpoints,
                harmless: shot.harmless,
                ricochet: shot.ricochet,
                mine_scan: Default::default(),
            },
            Transient,
            crate::Joining,
            stf,
        ))
        .id();
    if let Some((name, vol, max)) = &b.travel_snd {
        commands.entity(shell).insert(crate::audio::Travel { name: name.clone(), vol: *vol, max: *max });
    }
    if let Some(glb) = &b.glb {
        commands.entity(shell).insert(crate::data::scene(assets, glb));
    } else if b.bullet_fx.is_none() {
        // fx-only shells (Lancer sprite) get no placeholder mesh
        commands.entity(shell).insert((Mesh3d(look.mesh.clone()), MeshMaterial3d(mat)));
    }
    if let Some(n) = &b.bullet_fx {
        let started = fx::spawn_with(commands, fxl, n, Some(shell), Transform::default(), stf, false, fx::Origin { shell: Some(shell), ..default() });
        debug!(effect = %n, shell = ?shell, attached = started.is_some(), "shell flight effect");
    }
    if let (Some(n), Some(mg)) = (&g.muzzle_fx, mgt) {
        // a muzzle flash faces the shot fired from it, not its mount's axes
        fx::spawn_with(
            commands,
            fxl,
            n,
            Some(mz),
            Transform::default(),
            mg.compute_transform(),
            false,
            fx::Origin { forward: Some(stf.forward().as_vec3()), shell: Some(shell), ..default() },
        );
    }
}

/// Island gun towers: every mount of an armed base shoots the nearest visible ship its stance lets it pick (a volcano: any ship),
/// within the gun's range (turret model as in `fire`). PROVISIONAL: the base's 'attack' orders are not consulted.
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
    (campaign, table): (Option<Res<crate::rules::BattleScript>>, crate::alliance::Viewer),
    mut bases: Query<(Entity, &Transform, &crate::campaign::MissionBase, &ArmedBase, &Health, &mut GunStates, Option<&IslandGunnery>, Option<&Visibility>), Without<GunPart>>,
    ships: Query<(&Transform, &Ship, &Health, Option<&crate::campaign::MissionShip>, Entity, &crate::ship::TargetSlot)>,
    mut parts: Query<&mut Transform, (With<GunPart>, Without<Ship>)>,
    (globals, sensors): (Query<&ChildOf, With<GunPart>>, Res<crate::environment::Sensors>),
) {
    let dt = time.delta_secs();
    let order = crate::scenario::in_spawn_order(&spawn_order, bases.iter().map(|b| b.0), |e| *e);
    let mut walk = bases.iter_many_mut(&order);
    while let Some(item) = walk.fetch_next() {
        let Ok((me, tf, base, armed, health, mut states, island, visibility)) = item else { continue };
        // A base a rule has hidden (mission 11's armed asteroids until a speech line) does not fire. PROVISIONAL: the original's rule for a hidden island's guns is not read.
        // Nor does a dead one (#950: an island whose core is gone, `combat::deaths`).
        if visibility.is_some_and(|v| *v == Visibility::Hidden) || health.destroyed {
            continue;
        }
        let class = &lib.classes[armed.class];
        // A volcano (an armed island: its class kind, so a mod class that extends one counts too) aims at every visible ship, its own
        // rule: no relation test, so its owner, the alliances and its stance play no part (#940). Every other base scans by its
        // stance (`IslandGunnery`) for the ships the relation test makes hostile to its owner.
        let volcano = class.kind.kind == crate::scenario::SceneryKind::Island;
        let target = ships
            .iter()
            .filter(|(_, ship, h, m, _, slot)| {
                !h.destroyed
                    && m.is_none_or(|m| m.visible)
                    && (volcano
                        || (!island.is_some_and(|i| i.silent)
                            // PROVISIONAL: a Neutral island fires only at ships whose captain targets it.
                            && !island.is_some_and(|i| i.neutral && slot.target() != Some(me))
                            && table.hostile(base.side, Party::ship(ship, &lib))))
            })
            .map(|(transform, ship, _, _, entity, _)| {
                let position = transform.transform_point(lib.classes[ship.class].centre);
                AimTarget { entity, position, velocity: transform.rotation * Vec3::NEG_Z * ship.speed }
            })
            .filter(|t| sensors.in_sight(me, t.entity, campaign.as_deref()))
            .nearest_to(tf.translation, |a| a.position);
        // PROVISIONAL: a volcano fires one shell at a time, its mounts taking turns.
        let mut volcano_cycle = None;
        for (mount, state) in class.mounts.iter().zip(states.0.iter_mut()) {
            state.cooldown -= dt;
            state.burst_timer -= dt;
            let gun = &lib.guns[&mount.gun];
            let (mount_rot, origin) = (tf.rotation * mount.rot, tf.transform_point(mount.pos));
            let dead = mount.parent.is_some_and(|p| health.sections[p] <= 0.0);
            // Mortar towers lob at the ship (PROVISIONAL: mines/grav charges on bases are not seen in the data and stay idle).
            let usable = !is_indirect(&lib, &mount.gun) || gun.lob.is_some();
            let aim_at = target.filter(|_| !dead && !gun.point_defense && usable);
            let engaged = aim_turret(state, gun, mount, mount_rot, origin, aim_at, dt, &mut parts);
            let (Some((aim_dir, distance)), Some(aim_at)) = (engaged, target) else {
                state.burst_left = 0;
                continue;
            };
            if state.burst_left == 0 && state.cooldown <= 0.0 && state.aligned && volcano_cycle.is_none() {
                state.burst_left = gun.burst;
                fired.write(Fired { shooter: me, target: Some(aim_at.entity), bullet: gun.bullet.clone(), torpedo: gun.bullet_torpedo, mine: gun.bullet_family.is_mine() });
                state.cooldown = gun.burst_cycle();
                state.burst_timer = 0.0;
                volcano_cycle = volcano.then_some(state.cooldown);
                if !gun.dev_per_shot {
                    state.dev = burst_deviation(gun, distance, island.map_or(0.5, |i| i.accuracy), &mut rng);
                }
            }
            if state.burst_left > 0 && state.burst_timer <= 0.0 {
                state.burst_left -= 1;
                state.burst_timer = gun.burst_reload;
                if gun.dev_per_shot {
                    state.dev = burst_deviation(gun, distance, island.map_or(0.5, |i| i.accuracy), &mut rng);
                }
                for i in 0..state.muzzles.len() {
                    let muzzle = state.muzzles[i];
                    let turn = burst_turn(aim_dir, state.dev, &mut rng);
                    // The shell fights for the base's owner (a volcano's shells are never the local player's, whoever owns it).
                    let side = base.side;
                    let shot = Launch {
                        vel: gun.lob.and_then(|a| lob_velocity(aim_at.position - origin, a, gun.shell_gravity())).map(|v| turn * v),
                        aim: (is_indirect(&lib, &mount.gun) || gun.lob.is_some()).then_some(aim_at.position),
                        ricochet: band(gun, distance, gun.ricochet),
                        ours: !volcano && table.friendly(side),
                        ..default()
                    };
                    let muzzle_transform = muzzle_pose(muzzle, tf, &parts, &globals);
                    launch_shell(&mut commands, &assets, &lib, &fxl, &look, &mut sfx, gun, muzzle, muzzle_transform, origin, turn * aim_dir, side, me, Some(aim_at.entity), shot);
                }
            }
        }
        if let Some(c) = volcano_cycle {
            states.0.iter_mut().for_each(|st| st.cooldown = st.cooldown.max(c));
        }
    }
}

/// Delay of a clicked lob order when the mount already pointed at the point, and when it had to turn (seconds, fixed).
const LOB_AIMED_DELAY: f32 = 0.08;
const LOB_TURN_DELAY: f32 = 0.65;

/// Steps a lob order's delay: the first step the order is seen sets it (aimed already or not, by the alignment test before that
/// step's turning); true once it has run out.
fn lob_order_ready(wait: &mut Option<f32>, aimed: bool, dt: f32) -> bool {
    let left = wait.get_or_insert(if aimed { LOB_AIMED_DELAY } else { LOB_TURN_DELAY });
    *left -= dt;
    *left <= 0.0
}

/// Turns a turret toward `aim_at` (docs/re/gunnery.md): the base always turns toward the target at the gun's yaw speed, clamped to
/// the mount's half-arc, whatever the range; the barrel only elevates once the base is within 1 degree and the target is within
/// range. Lead as the original does: aim point += target velocity * (distance / muzzle speed), one step, no gravity term (torpedo
/// lead is straight interception, not the original's homing). With no target a direct-fire gun stays where it was. Returns the firing direction and distance while the target is in range and arc.
#[expect(clippy::too_many_arguments, reason = "one turret's aim: the gun, its mount and the target's motion, all per call")]
fn aim_turret(
    state: &mut GunState,
    gun: &GunDef,
    mount: &crate::data::Mount,
    mount_rot: Quat,
    origin: Vec3,
    aim_at: Option<AimTarget>,
    dt: f32,
    parts: &mut Query<&mut Transform, (With<GunPart>, Without<Ship>)>,
) -> Option<(Vec3, f32)> {
    let aim = turn_turret(&mut state.yaw, &mut state.pitch, gun, mount, mount_rot, origin, aim_at, dt);
    (state.was_aligned, state.aligned, state.in_range) = (aim.was_aligned, aim.aligned, aim.engaged.is_some());
    if let Ok(mut part) = parts.get_mut(state.base) {
        part.rotation = Quat::from_rotation_y(state.yaw);
    }
    if let Ok(mut part) = parts.get_mut(state.barrel) {
        part.rotation = Quat::from_rotation_x(state.pitch);
    }
    aim.engaged
}

/// One step of a turret's turning (`aim_turret` without the drawing): the firing direction and distance while the target is in range
/// and arc, and whether the gun is on target after the step and was before it.
struct TurretAim {
    engaged: Option<(Vec3, f32)>,
    aligned: bool,
    was_aligned: bool,
}

#[expect(clippy::too_many_arguments, reason = "aim_turret's arguments, the angles in place of the gun's state")]
fn turn_turret(yaw: &mut f32, pitch: &mut f32, gun: &GunDef, mount: &crate::data::Mount, mount_rot: Quat, origin: Vec3, aim_at: Option<AimTarget>, dt: f32) -> TurretAim {
    const TOLERANCE: f32 = std::f32::consts::PI / 180.0;
    let half_arc = mount.arc / 2.0; // already converted to radians when loading the mount
    let (mut want_yaw, mut want_pitch, mut engaged) = (0.0f32, Some(0.0f32), None);
    if let Some(aim_at) = aim_at {
        let to_target = aim_offset(aim_at.position - origin, aim_at.velocity, gun.muzzle, gun.bullet_torpedo);
        let dir = match gun.lob.and_then(|angle| lob_velocity(to_target, angle, gun.shell_gravity())) {
            Some(velocity) => velocity.normalize(),
            None => aim(to_target, gun.muzzle, gun.shell_gravity()),
        };
        let local = mount_rot.inverse() * dir;
        let target_yaw = crate::geom::heading_of(local);
        want_yaw = target_yaw.clamp(-half_arc, half_arc);
        let in_range = Vec2::new(to_target.x, to_target.z).length() <= gun.range[2];
        want_pitch = None; // hold elevation until the base is on target
        if (*yaw - want_yaw).abs() < TOLERANCE && in_range {
            want_pitch = Some(ops::asin(local.y.clamp(-1.0, 1.0)).clamp(gun.pitch_limits[0], gun.pitch_limits[1]));
        }
        if in_range && target_yaw.abs() <= half_arc {
            engaged = Some((dir, to_target.length()));
        }
    }
    // A direct-fire gun with no target never runs its tracking, so it stays where it was (also under hold
    // fire); a lob gun keeps tracking its stored ground point and returns to rest here.
    if aim_at.is_none() && gun.lob.is_none() {
        want_yaw = *yaw;
        want_pitch = None;
    }
    // The test that decides "already aimed" for a lob order: the same alignment test, taken before this step's turning.
    let was_aligned = engaged.is_some() && (*yaw - want_yaw).abs() < TOLERANCE && want_pitch.is_some_and(|p| (*pitch - p).abs() < TOLERANCE);
    let yaw_step = (want_yaw - *yaw).clamp(-gun.yaw_speed * dt, gun.yaw_speed * dt);
    *yaw = (*yaw + yaw_step).clamp(-half_arc.max(0.0), half_arc);
    if let Some(p) = want_pitch {
        *pitch += (p - *pitch).clamp(-gun.pitch_speed * dt, gun.pitch_speed * dt);
    }
    let aligned = engaged.is_some() && (*yaw - want_yaw).abs() < TOLERANCE && want_pitch.is_some_and(|p| (*pitch - p).abs() < TOLERANCE);
    TurretAim { engaged, aligned, was_aligned }
}

/// A gun with no drawn parts on a body that is no ship or base: a dragon's breath (#963, docs/re/dragons.md "Breath"). It keeps the
/// rules of `fire`'s guns: the turret turns at the gun's rates within its arc and elevation limits, fires once aligned with the target
/// in range and reloaded, with the burst's deviation band and the shell gravity of the gun's data, and only while a "fire as soon as you
/// can" request stands (it lapses after `REQUEST_LAPSE`, or with the shot). One shell per burst (the only such gun, the breath, has one).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BareGun {
    yaw: f32,
    pitch: f32,
    cooldown: f32,
    /// Seconds the standing fire request has waited; none once it fired or lapsed.
    request: Option<f32>,
}

/// A shell a `BareGun` fires: the mount's world position, the launch velocity and the ricochet factor of the range band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BareShot {
    pub from: Vec3,
    pub vel: Vec3,
    pub ricochet: f32,
}

impl BareGun {
    /// "Fire as soon as you can": a new request (each asks afresh).
    pub fn ask(&mut self) {
        self.request = Some(0.0);
    }
    /// Time passes `dt` without the gun running: the reload counts down and the fire request ages (it lapses after `REQUEST_LAPSE`).
    pub fn wait(&mut self, dt: f32) {
        self.cooldown -= dt;
        if let Some(age) = self.request.as_mut() {
            *age += dt;
            if *age > REQUEST_LAPSE {
                self.request = None;
            }
        }
    }
    /// The turret's (yaw, pitch) in the mount's frame.
    pub fn angles(&self) -> (f32, f32) {
        (self.yaw, self.pitch)
    }
    /// One tick of the gun on `body`: turns toward `target` (entity, aim point, velocity) and fires when it can. `accuracy` is the
    /// factor on the deviation band (docs/re/gunnery.md "Deviation").
    #[expect(clippy::too_many_arguments, reason = "one gun's tick: its data, mount, body, target, accuracy, step and the battle's stream")]
    pub fn step(
        &mut self,
        gun: &GunDef,
        mount: &crate::data::Mount,
        body: &Transform,
        target: Option<(Entity, Vec3, Vec3)>,
        accuracy: f32,
        dt: f32,
        rng: &mut Rng,
    ) -> Option<BareShot> {
        self.wait(dt);
        let (mount_rot, origin) = (body.rotation * mount.rot, body.transform_point(mount.pos));
        let aim_at = target.map(|(entity, position, velocity)| AimTarget { entity, position, velocity });
        let aim = turn_turret(&mut self.yaw, &mut self.pitch, gun, mount, mount_rot, origin, aim_at, dt);
        let (Some((dir, distance)), true, true, true) = (aim.engaged, aim.aligned, self.cooldown <= 0.0, self.request.is_some()) else { return None };
        (self.cooldown, self.request) = (gun.burst_cycle(), None);
        let deviation = burst_deviation(gun, distance, accuracy, rng);
        let turn = burst_turn(dir, deviation, rng);
        Some(BareShot { from: origin, vel: launch_velocity(turn * dir, gun.muzzle, false), ricochet: band(gun, distance, gun.ricochet) })
    }
}

/// One tick of a turret: `aim_turret`, unless the gun is held by the cloak (`held`), when it neither tracks nor fires: the turret keeps
/// its angles and the gun is neither in range nor aligned.
#[expect(clippy::too_many_arguments, reason = "aim_turret's arguments and the hold")]
pub(super) fn aim_or_hold(
    state: &mut GunState,
    gun: &GunDef,
    mount: &crate::data::Mount,
    mount_rot: Quat,
    origin: Vec3,
    aim_at: Option<AimTarget>,
    dt: f32,
    parts: &mut Query<&mut Transform, (With<GunPart>, Without<Ship>)>,
    held: bool,
) -> Option<(Vec3, f32)> {
    if held {
        (state.in_range, state.aligned, state.was_aligned) = (false, false, false);
        return None;
    }
    aim_turret(state, gun, mount, mount_rot, origin, aim_at, dt, parts)
}

/// The factor on a gun's burst spread from its gunner's skill (0..1, leadership bonus included): 1 - 0.8 x skill, so a
/// rating-10 gunner leaves a fifth of the spread and a rating-1 hand 0.92.
pub(super) fn gunner_accuracy(skill: f32) -> f32 {
    1.0 - 0.8 * skill.clamp(0.0, 1.0)
}

/// docs/re/gunnery.md: a ship in warning-shot mode fires with no deviation, before the cinematic factor 0.1 is considered;
/// `None` when neither mode is on and the crew's factor applies.
fn mode_factor(warning_shots: bool, nis: bool) -> Option<f32> {
    if warning_shots {
        Some(0.0)
    } else if nis {
        Some(0.1)
    } else {
        None
    }
}

/// A burst's deviation angle, drawn once per burst (once per shot for a gun with `dev_per_shot`): the range band's deviation * 0.5, uniform in +-that, times `accuracy`.
fn burst_deviation(gun: &GunDef, distance: f32, accuracy: f32, rng: &mut Rng) -> f32 {
    (rng.f() * 2.0 - 1.0) * band(gun, distance, gun.deviation) * 0.5 * accuracy
}

/// The value of a per-range-band gun field (effective, long, maximum) at `distance` from the gun's target.
fn band(gun: &GunDef, distance: f32, v: [f32; 3]) -> f32 {
    if distance <= gun.range[0] {
        v[0]
    } else if distance <= gun.range[1] {
        v[1]
    } else {
        v[2]
    }
}

/// One shot's turn off the aim: the burst's angle about two muzzle axes, each with a random sign.
fn burst_turn(aim_dir: Vec3, deviation: f32, rng: &mut Rng) -> Quat {
    let sign = |r: f32| if r < 0.5 { -1.0 } else { 1.0 };
    let right = aim_dir.cross(Vec3::Y).normalize_or(Vec3::X);
    Quat::from_axis_angle(Vec3::Y, sign(rng.f()) * deviation) * Quat::from_axis_angle(right, sign(rng.f()) * deviation)
}

/// Seconds the gunner of `bank` takes off TimeBetweenBursts: 10 x gunnery (0..1). Decoded (#719): only torpedo launchers use it (the
/// caller checks), on **every ship**, any owner: the wait is max(0, TimeBetweenBursts - 10 x the raw gunnery of the bank's gunner in
/// the ship's own crew), with no leadership bonus. The crew is the ship's posts (its crew and arms record, a placed computer ship's
/// generic crew included); an empty slot takes the stand-in (`CrewPosts::gunner_skill`), and a ship with no crew at all waits the full
/// time. Each gun reads the gunner of its own bank (the crew screen's gunner slots follow the weapon banks).
pub(super) fn gunner_reload_cut(posts: Option<&crate::crew_arms::CrewPosts>, lib: &Library, class: &Class, bank: usize) -> f32 {
    let slot = crate::crew_arms::weapon_banks(lib, class).iter().position(|(b, _)| *b == bank);
    10.0 * posts.map_or(0.0, |p| p.gunner_skill(slot))
}

#[cfg(test)]
mod deviation_tests {
    use super::*;

    fn gun(per_shot: bool) -> GunDef {
        crate::data::gun_def(&serde_json::json!({
            "BulletsPerBurst": 3, "BulletAffectedByGravity": false, "BulletTypeName_Primary": "Bullet_X",
            "EffectiveRange_Range": 100.0, "LongRange_Range": 200.0, "MaximumRange_Range": 300.0,
            "EffectiveRange_AccuracyDeviation": 0.2, "LongRange_AccuracyDeviation": 0.4, "MaximumRange_AccuracyDeviation": 0.8,
            "CalculateAccuracyDeviationDuringBurst": per_shot,
            "MuzzleSpeed": 100.0, "TimeBetweenBursts": 5.0, "DuringBurstReloadTime": 0.1, "HorizontalRotationSpeed": 1.0,
            "VerticalRotationSpeed": 1.0, "VerticalMinAngle": 0.0, "VerticalMaxAngle": 1.0,
            "visual": { "muzzles": [], "pivot": [0.0, 0.0, 0.0] },
        }))
    }

    /// #719, #939: the gunner shortens a torpedo launcher's wait on every ship, by its own crew: a placed ship's generic crew (Elite:
    /// gunnery 8), the captain standing in for an empty gunner slot, nothing for a ship with no crew at all. No campaign roster fallback.
    #[test]
    #[ignore = "needs imported assets"]
    fn every_ships_own_gunner_shortens_its_torpedo_wait() {
        let lib = crate::testutil::lib();
        let class = &lib.classes[lib.index("Ship_Procyon_Submersible")];
        let elite = crate::crew_arms::CrewArms::generic(crate::boarding::Skill::Elite).posts(class);
        assert!((gunner_reload_cut(Some(&elite), &lib, class, 0) - 8.0).abs() < 1e-4, "a computer ship's Elite generic gunner");
        assert_eq!(gunner_reload_cut(None, &lib, class, 0), 0.0, "no crew: the full time");
        let empty = crate::crew_arms::CrewPosts(Default::default());
        assert_eq!(gunner_reload_cut(Some(&empty), &lib, class, 0), 0.0, "an empty roster: skill 0, the full time");
        let mut captained = crate::crew_arms::CrewPosts(Default::default());
        captained.0[1].push("Crew_General_Procyon_Average".into());
        assert!((gunner_reload_cut(Some(&captained), &lib, class, 0) - 6.0).abs() < 1e-4, "the captain stands in for the empty gunner slot");
    }

    /// #719: panic fire takes the nearest ship hostile to the gun's owner, whoever plays it. A second human on `Side(1)`, allied with
    /// `Side(2)`: its guns pass over the nearer ally and fire at the first human's ship; the first human's guns take the nearer one.
    #[test]
    fn panic_fire_picks_the_nearest_ship_hostile_to_the_guns_owner() {
        let mut table = crate::alliance::Alliances::default();
        table.set(Side(1), Side(2), true);
        let contact = |n: u32, side: Side, z: f32| Contact {
            entity: Entity::from_raw_u32(n).unwrap(),
            party: side.into(),
            aim_point: Vec3::new(0.0, 0.0, -z),
            visible: true,
            is_player: false,
            velocity: Vec3::ZERO,
        };
        let contacts = [contact(1, Side(2), 50.0), contact(2, Side::Player, 120.0), contact(3, Side(1), 80.0)];
        let mount = crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: std::f32::consts::TAU, gun: String::new(), bank: 0, parent: None };
        let pick = |me: Side| panic_target(&contacts, &Transform::IDENTITY, &mount, &gun(false), |s| table.hostile(me, s)).map(|t| t.entity.index_u32());
        assert_eq!(pick(Side(1)), Some(2), "the second human skips its ally and its own ship");
        assert_eq!(pick(Side::Player), Some(1), "the first human: the nearest of its foes");
    }

    #[test]
    fn the_gun_flag_chooses_between_one_deviation_per_burst_and_one_per_shot() {
        assert!(gun(true).dev_per_shot);
        assert!(!gun(false).dev_per_shot);
    }

    #[test]
    fn a_warning_shot_flies_without_deviation_even_in_a_cinematic() {
        assert_eq!(mode_factor(true, false), Some(0.0));
        assert_eq!(mode_factor(true, true), Some(0.0));
        assert_eq!(mode_factor(false, true), Some(0.1));
        assert_eq!(mode_factor(false, false), None);
        let mut rng = Rng(5);
        assert!((0..50).all(|_| burst_deviation(&gun(false), 250.0, 0.0, &mut rng) == 0.0));
    }

    #[test]
    fn a_cinematic_deviation_is_a_tenth_of_the_band_half_angle_not_zero() {
        // Effective band 0.2: half 0.1, times the cinematic factor 0.1 -> at most 0.01 rad either way, and not always 0.
        let g = gun(false);
        let mut rng = Rng(5);
        let draws: Vec<f32> = (0..200).map(|_| burst_deviation(&g, 50.0, 0.1, &mut rng)).collect();
        assert!(draws.iter().all(|d| d.abs() <= 0.01 + 1e-6));
        assert!(draws.iter().any(|d| d.abs() > 0.005), "scaled, not removed");
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    fn gun(extra: serde_json::Value) -> GunDef {
        let mut g = serde_json::json!({
            "BulletsPerBurst": 1, "BulletAffectedByGravity": false, "BulletTypeName_Primary": "Bullet_X",
            "EffectiveRange_Range": 100.0, "LongRange_Range": 200.0, "MaximumRange_Range": 300.0,
            "EffectiveRange_AccuracyDeviation": 0.2, "LongRange_AccuracyDeviation": 0.4, "MaximumRange_AccuracyDeviation": 0.8,
            "MuzzleSpeed": 100.0, "TimeBetweenBursts": 5.0, "DuringBurstReloadTime": 0.1, "HorizontalRotationSpeed": 1.0,
            "VerticalRotationSpeed": 1.0, "VerticalMinAngle": 0.0, "VerticalMaxAngle": 1.0,
            "visual": { "muzzles": [], "pivot": [0.0, 0.0, 0.0] },
        });
        g.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        crate::data::gun_def(&g)
    }

    #[test]
    fn a_lob_order_shoots_after_its_fixed_delay() {
        let dt = 1.0 / 60.0;
        let fire_time = |aimed: bool| {
            let (mut wait, mut t) = (None, 0.0);
            loop {
                t += dt;
                if lob_order_ready(&mut wait, aimed, dt) {
                    return t;
                }
            }
        };
        let (aimed, turned) = (fire_time(true), fire_time(false));
        assert!(aimed >= 0.08 - 1e-4 && aimed < 0.08 + dt + 1e-4, "{aimed}");
        assert!(turned >= 0.65 - 1e-4 && turned < 0.65 + dt + 1e-4, "{turned}");
    }

    #[test]
    fn the_line_of_fire_hold_spares_point_defence_and_mine_guns() {
        let pd = gun(serde_json::json!({ "Is PointDefense Gun": true }));
        let plain = gun(serde_json::json!({}));
        assert!(held_by_line(true, &plain, false));
        assert!(!held_by_line(true, &pd, false));
        assert!(!held_by_line(true, &plain, true));
        assert!(!held_by_line(false, &plain, false));
    }

    #[test]
    fn a_fire_request_lapses_after_two_seconds_or_five_for_a_lob_gun() {
        for (lob, lapse) in [(false, 2.0), (true, 5.0)] {
            let mut r = FireRequest::default();
            r.ask();
            r.step(lapse, lob);
            assert!(r.pending(), "exactly {lapse} s is not yet more than the lapse");
            r.step(0.01, lob);
            assert!(!r.pending(), "more than {lapse} s lapses it");
            r.ask();
            assert!(!r.pending(), "the same order does not ask again");
            r.clear();
            r.ask();
            assert!(r.pending(), "a new order does");
        }
        let mut r = FireRequest::default();
        r.ask();
        r.step(1.0, false);
        r.fired();
        assert!(!r.pending(), "a shot ends it");
    }

    #[test]
    fn panic_skips_lob_point_defence_and_mine_guns_only() {
        assert!(panic_fires(&gun(serde_json::json!({})), false));
        assert!(panic_fires(&gun(serde_json::json!({ "Is TorpedoLauncher Gun": true })), false), "torpedo launchers fire in the second pass");
        assert!(!panic_fires(&gun(serde_json::json!({ "Is Lobbing Gun": true, "LobAngle": 0.785 })), false));
        assert!(!panic_fires(&gun(serde_json::json!({ "Is PointDefense Gun": true })), false));
        assert!(!panic_fires(&gun(serde_json::json!({})), true));
    }

    fn mover(velocity: Vec3) -> AimTarget {
        AimTarget { entity: Entity::PLACEHOLDER, position: Vec3::new(500.0, 3.0, 0.0), velocity }
    }

    #[test]
    fn a_ship_target_is_led_by_five_to_ten_seconds_with_a_spread_up_to_the_lead() {
        let v = Vec3::new(0.0, 0.0, 4.0);
        let mut rng = Rng(11);
        let mut far = 0.0f32;
        for _ in 0..300 {
            let p = ground_point(Vec3::ZERO, &mover(v), false, &mut rng).expect("500 units away is past any gate");
            let off = p - mover(v).position;
            // The lead is 20..40 along the course; the spread adds at most the same again (|v| x k, at most 40).
            assert!(off.length() <= 2.0 * 40.0 + 1e-3, "{off}");
            far = far.max(off.length());
        }
        assert!(far > 40.0, "the spread is not zero");
    }

    #[test]
    fn a_base_is_aimed_at_where_it_stands() {
        let mut rng = Rng(3);
        let t = mover(Vec3::ZERO);
        assert_eq!(ground_point(Vec3::ZERO, &t, true, &mut rng), Some(t.position));
    }

    #[test]
    fn no_ground_point_inside_the_fifty_to_seventy_gate() {
        let mut rng = Rng(5);
        let t = AimTarget { position: Vec3::new(49.0, 0.0, 0.0), ..mover(Vec3::ZERO) };
        assert!((0..50).all(|_| ground_point(Vec3::ZERO, &t, true, &mut rng).is_none()), "49 units is always inside the gate");
        let t = AimTarget { position: Vec3::new(71.0, 0.0, 0.0), ..t };
        assert!((0..50).all(|_| ground_point(Vec3::ZERO, &t, true, &mut rng).is_some()), "71 units is always outside it");
    }

    #[test]
    fn a_bank_point_is_on_the_flight_plane_within_one_unit_of_the_ground_point() {
        let mut rng = Rng(9);
        let g = Vec3::new(10.0, 7.0, -20.0);
        for _ in 0..100 {
            let p = bank_point(g, &mut rng);
            assert_eq!(p.y, 0.0);
            assert!(Vec2::new(p.x - g.x, p.z - g.z).length() <= 1.0 + 1e-5);
        }
    }
}

#[cfg(test)]
mod muzzle_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// A shell starts where the simulation has the muzzle this tick: the gun parts' chain on the ship's current pose, as transform
    /// propagation would place it, but without waiting for the frame's propagation (#369 phase 4: the desync it caused).
    #[test]
    fn the_muzzle_pose_is_the_chain_of_the_ships_tick_pose_not_the_last_propagation() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::transform::TransformPlugin));
        let w = app.world_mut();
        let ship = w.spawn((Ship::new(0, Side::Player), Transform::from_xyz(10.0, 0.0, 5.0).with_rotation(Quat::from_rotation_y(0.7)))).id();
        let root = w.spawn((GunPart, Transform::from_xyz(2.0, 1.0, 0.0).with_rotation(Quat::from_rotation_y(1.2)), ChildOf(ship))).id();
        let barrel = w.spawn((GunPart, Transform::from_xyz(0.0, 0.5, 1.0).with_rotation(Quat::from_rotation_x(0.3)), ChildOf(root))).id();
        let muzzle = w.spawn((GunPart, Transform::from_xyz(0.0, 0.0, 3.0), ChildOf(barrel))).id();
        app.update();
        let pose = |app: &mut App| {
            app.world_mut()
                .run_system_once(
                    move |ships: Query<&Transform, With<Ship>>, parts: Query<&mut Transform, (With<GunPart>, Without<Ship>)>, chain: Query<&ChildOf, With<GunPart>>| {
                        muzzle_pose(muzzle, ships.single().unwrap(), &parts, &chain).unwrap().translation()
                    },
                )
                .unwrap()
        };
        let propagated = app.world().get::<GlobalTransform>(muzzle).unwrap().translation();
        assert!(pose(&mut app).distance(propagated) < 1e-4, "{} vs {propagated}", pose(&mut app));
        // The tick moves the ship; propagation has not run yet.
        app.world_mut().get_mut::<Transform>(ship).unwrap().translation.x += 4.0;
        let stale = app.world().get::<GlobalTransform>(muzzle).unwrap().translation();
        assert!((pose(&mut app) - stale - Vec3::X * 4.0).length() < 1e-4, "follows the ship's tick pose");
    }
}

#[cfg(test)]
mod visual_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::world_serialization::WorldAssetRoot;

    fn gun(base: &str, barrel: &str) -> GunDef {
        crate::data::gun_def(&serde_json::json!({
            "BulletsPerBurst": 1, "BulletAffectedByGravity": true, "BulletTypeName_Primary": "Bullet_X",
            "EffectiveRange_Range": 100.0, "LongRange_Range": 200.0, "MaximumRange_Range": 400.0,
            "EffectiveRange_AccuracyDeviation": 0.1, "LongRange_AccuracyDeviation": 0.2, "MaximumRange_AccuracyDeviation": 0.3,
            "MuzzleSpeed": 25.0, "TimeBetweenBursts": 8.0, "DuringBurstReloadTime": 0.1,
            "HorizontalRotationSpeed": 4.0, "VerticalRotationSpeed": 4.0,
            "VerticalMinAngle": 0.0, "VerticalMaxAngle": 1.2,
            "Is Lobbing Gun": true, "LobAngle": 0.785,
            "visual": { "base": base, "barrel": barrel, "pivot": [0.0, 1.0, 0.0], "muzzles": [[0.0, 2.0, 0.0]] },
        }))
    }

    /// Spawn `gun`, then yaw it off the bow and elevate it the way a lob gun does once the base is on target.
    fn aimed(base: &str, barrel: &str) -> (App, Entity, Entity) {
        let mut app = crate::testutil::asset_app();
        let assets = app.world().resource::<AssetServer>().clone();
        let def = gun(base, barrel);
        let lib = Library { classes: vec![], guns: [("Gun_X".into(), def.clone())].into(), bullets: default(), names: default(), clips: default() };
        let ship = app.world_mut().spawn(Transform::default()).id();
        let mount = crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: std::f32::consts::TAU, gun: "Gun_X".into(), bank: 0, parent: None };
        let mut state = spawn_gun(&mut app.world_mut().commands(), &assets, &lib, ship, &mount, "Gun_X");
        let (base_e, barrel_e) = (state.base, state.barrel);
        app.update();
        app.world_mut()
            .run_system_once(move |mut parts: Query<&mut Transform, (With<GunPart>, Without<Ship>)>| {
                let at = |z: f32, x: f32| AimTarget { entity: Entity::PLACEHOLDER, position: Vec3::new(x, 0.0, z), velocity: Vec3::ZERO };
                // Ahead: the base is already on target, so the barrel elevates. Then off the bow: the empty base yaws and the pitch holds.
                aim_turret(&mut state, &def, &mount, Quat::IDENTITY, Vec3::ZERO, Some(at(-180.0, 0.0)), 1.0, &mut parts);
                aim_turret(&mut state, &def, &mount, Quat::IDENTITY, Vec3::ZERO, Some(at(0.0, 180.0)), 1.0, &mut parts);
            })
            .unwrap();
        app.update();
        (app, base_e, barrel_e)
    }

    fn scenes(world: &mut World) -> Vec<(Entity, Entity)> {
        let mut q = world.query::<(Entity, &ChildOf, &WorldAssetRoot)>();
        q.iter(world).map(|(e, p, _)| (e, p.parent())).collect()
    }

    #[test]
    fn a_shared_base_and_barrel_mesh_is_drawn_once_and_pitches() {
        // Gun_NovaMortar (NovaMortar.msb, the StarHammer and the Ice Fist) and
        // Gun_IC_PlasmaMed2Deck_DestroyerSides: the scene root is the pivot, so one GLB is named as both.
        let (mut app, base, barrel) = aimed("gun_NovaMortar.glb", "gun_NovaMortar.glb");
        let drawn = scenes(app.world_mut());
        assert_eq!(drawn.len(), 1, "one mesh, not a second copy on the base");
        let (mesh, parent) = drawn[0];
        assert_eq!(parent, barrel);
        assert!(app.world().get::<WorldAssetRoot>(base).is_none(), "the base stays empty");
        let base_rot = app.world().get::<Transform>(base).unwrap().rotation;
        let barrel_rot = app.world().get::<Transform>(barrel).unwrap().rotation;
        let mesh_rot = app.world().get::<GlobalTransform>(mesh).unwrap().rotation();
        assert!(base_rot.to_euler(EulerRot::YXZ).0.abs() > 1.0, "the empty base still yaws");
        assert!(barrel_rot.to_euler(EulerRot::XYZ).0 > 0.7, "the barrel elevates");
        assert!(mesh_rot.angle_between(base_rot * barrel_rot) < 1e-3, "that one mesh yaws with the base and pitches with the barrel");
    }

    #[test]
    fn a_two_layer_gun_keeps_its_base_and_its_barrel() {
        // StarMortarHeavy.msb: a pedestal and a separate pitching barrel.
        let (mut app, base, barrel) = aimed("gun_StarMortar_Base.glb", "gun_StarMortar_Barrel.glb");
        let drawn = scenes(app.world_mut());
        assert_eq!(drawn.len(), 2);
        assert!(drawn.contains(&(base, app.world().get::<ChildOf>(base).unwrap().parent())), "the pedestal is the base node");
        let barrel_mesh = drawn.iter().find(|(_, p)| *p == barrel).expect("the barrel mesh hangs under the pivot").0;
        let base_rot = app.world().get::<Transform>(base).unwrap().rotation;
        let barrel_rot = app.world().get::<Transform>(barrel).unwrap().rotation;
        let base_mesh = app.world().get::<GlobalTransform>(base).unwrap().rotation();
        let barrel_mesh_rot = app.world().get::<GlobalTransform>(barrel_mesh).unwrap().rotation();
        assert!(barrel_rot.to_euler(EulerRot::XYZ).0 > 0.7, "the barrel elevates");
        assert!(base_mesh.angle_between(base_rot) < 1e-3, "the pedestal yaws and stays on deck");
        assert!(barrel_mesh_rot.angle_between(base_rot * barrel_rot) < 1e-3, "the barrel mesh follows the pitch");
    }
}

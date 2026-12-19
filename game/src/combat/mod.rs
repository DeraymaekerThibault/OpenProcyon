//! Guns, shells, damage sections and the ship-class library. Data comes from the WOT/MDB/MSB files via
//! tools/export_combat.py. PROVISIONAL items are my interpretations, not measured original behaviour.

use bevy::math::ops;
use bevy::prelude::*;

use crate::audio::Sfx;
pub use crate::data::*;
use crate::fx::{self, FxLib};
use crate::{Ship, Side, assets_dir};

mod asteroid;
pub mod beam;
mod damage;
pub mod difficulty;
pub mod fuse;
pub mod gunnery;
mod hit_test;
#[cfg(test)]
mod island_tests;
mod islands;
pub mod lob;
mod minefield;
mod shells;
mod status;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod weapon_rules_tests;

pub use asteroid::*;
pub use damage::*;
pub use difficulty::DamageScale;
pub use fuse::{Fuse, FusedBanks};
pub use gunnery::*;
pub use hit_test::*;
use islands::base_fire;
pub use islands::{IslandGunnery, IslandMind, IslandStance};
pub use lob::{Detonate, Shoot, Strike};
pub use minefield::MapMine;
pub use shells::*;
pub use status::*;

/// Order matters: "Reinforced Wood" must match Reinforced before Wood.
pub const MATERIALS: [&str; 6] = ["Reinforced", "Wood", "Iron", "Cloth", "Stone", "Dragon"];

#[derive(Component)]
pub struct Health {
    pub sections: Vec<f32>,
    pub core: f32,
    pub destroyed: bool,
    /// A hit reached it since the last destroyed check (`deaths`): the check of a ship held at core 0 by a script floor waits for
    /// the next hit once the floor is gone (#950).
    pub struck: bool,
}
/// A base with gun towers (island): `class` is its `Base_*` entry in the library (mounts and sections); `Health` holds the section HP.
#[derive(Component)]
#[require(IslandMind)]
pub struct ArmedBase {
    pub class: usize,
}
/// docs/re/campaign.md: per section kind (survival, max velocity, manoeuvrability, mission), 1 - the current over the maximum hit
/// points summed over the sections of that kind; the core is left out. None for a kind the class has no section of.
pub fn vital_damage(sections: &[crate::data::Section], hp: &[f32]) -> [Option<f32>; 4] {
    let kind = |k: usize, s: &crate::data::Section| [s.vital, s.speed, s.turn, s.mission][k];
    std::array::from_fn(|k| {
        let (cur, max) = sections.iter().zip(hp).filter(|(s, _)| kind(k, s)).fold((0.0, 0.0), |(c, m), (s, h)| (c + h.max(0.0), m + s.hp));
        (max > 0.0).then(|| 1.0 - cur / max)
    })
}
/// What the rules' 'Vital Section has X damage' reads for a base (PROVISIONAL: mean damage of its vitalToMission sections).
pub fn base_mission_damage(class: &Class, hp: &Health) -> f32 {
    let v: Vec<f32> = class.sections.iter().zip(&hp.sections).filter(|(c, _)| c.mission).map(|(c, h)| 1.0 - h / c.hp.max(1.0)).collect();
    if v.is_empty() { 0.0 } else { (v.iter().sum::<f32>() / v.len() as f32).clamp(0.0, 1.0) }
}
/// Where the dev autopilot clicks on a base, in world space (None when every vital section is destroyed): of the live mission sections'
/// surface points (triangle centres) that `visible` passes, the one nearest its section's middle, so a near miss either way still lands on
/// it; with none visible, the roof (`hit_test::base_aim_point`), and the autopilot looks for a firing spot. Aiming at the roof sent mission
/// 6's cannons over its 40-unit gate, and the nearest point to the ship put mission 2's shells into the island in front of its towers.
/// At most `TESTS` points are tried, spread over the candidates from the middle outward.
pub fn live_tower_point(class: &Class, hp: &Health, tf: &Transform, visible: impl Fn(Vec3) -> bool) -> Option<Vec3> {
    const TESTS: usize = 64;
    let live: Vec<&crate::data::Section> = class.sections.iter().zip(&hp.sections).filter(|(s, h)| s.mission && **h > 0.0).map(|(s, _)| s).collect();
    let mut points: Vec<(f32, Vec3)> = live
        .iter()
        .flat_map(|s| {
            let mid = (s.min + s.max) * 0.5;
            s.tris.iter().map(move |[a, b, c]| {
                let p = (*a + *b + *c) / 3.0;
                (p.distance_squared(mid), p)
            })
        })
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let step = points.len().div_ceil(TESTS).max(1);
    points.iter().step_by(step).map(|(_, p)| tf.transform_point(*p)).find(|p| visible(*p)).or_else(|| hit_test::base_aim_point(class, hp, None).map(|p| tf.transform_point(p)))
}
/// A line a shell carries from its gun while it flies (a grappling harpoon's rope): the entity that owns the line.
#[derive(Component, Clone, Copy)]
pub struct Tether(pub Entity);
/// A shell carrying a `Tether` struck `victim`'s hull at `at` (world point, this tick's hull pose); the shell is spent.
#[derive(Message)]
pub struct Tethered {
    pub tether: Entity,
    pub victim: Entity,
    pub at: Vec3,
}
/// A shell struck `victim` (counted even when the victim is invulnerable); fed to the mission rules.
#[derive(Message)]
pub struct Hit {
    pub shooter: Entity,
    pub victim: Entity,
    /// The attacking player's side: the shell's or blast's owner (None: a blast with no owner).
    pub side: Option<Side>,
    /// A bullet or shell impact, not a blast: the rules' 'Group Under Attack' clock restarts on it.
    pub gun: bool,
}
/// A blast (mortar, mine, star burst) struck a section of `.0`: cloaked ships drop their cloak (cloak.rs).
#[derive(Message)]
pub struct Splashed(pub Entity);
/// An object crossed the death threshold: an asteroid (breakup and rules consume independent readers), a ship or an island with a vital
/// section (`deaths`, once, when it starts breaking up; `by` is the ship that last damaged it). The rules count it as a kill by `by`'s
/// owner.
#[derive(Message)]
pub struct Destroyed {
    pub by: Entity,
    pub victim: Entity,
    /// The player credited (the battle statistics): the side of the shell, blast or ship whose hit or touch began the destruction.
    pub side: Option<Side>,
}
/// A gun burst started at `target` (None never happens for ships; kept for asteroids/scenery later).
#[derive(Message)]
pub struct Fired {
    pub shooter: Entity,
    pub target: Option<Entity>,
    /// The burst's bullet type (crew callouts: torpedoes away, mortar fired).
    pub bullet: String,
    /// `bullet` is a torpedo / lays mines, read once at load (`GunDef::bullet_torpedo`, `bullet_mine`).
    pub torpedo: bool,
    pub mine: bool,
}
/// Exhaust effect on a ship. The ship's speed fraction is sent to it once a second as both the emitter rate and the
/// velocity-length multiplier; it goes out with the section it hangs on.
#[derive(Component, Default)]
pub struct Engine {
    section: Option<usize>,
    mult: f32,
    since: f32,
    started: bool,
    effect: String,
}

impl Engine {
    /// The speed fraction the exhaust was last sent (0..1).
    pub fn thrust(&self) -> f32 {
        self.mult
    }
    /// The exhaust's effect file name (jets such as `NavyEngine_Heavy`, or `SmokeStack_Smoke` on Procyon funnels).
    pub fn effect(&self) -> &str {
        &self.effect
    }
    /// A jet exhaust at a given thrust, for tests of the render profile's plumes.
    #[cfg(test)]
    pub(crate) fn jet(effect: &str, thrust: f32) -> Self {
        Self { effect: effect.into(), mult: thrust, ..default() }
    }
    /// Sets the thrust a plume reads, for tests.
    #[cfg(test)]
    pub(crate) fn set_thrust(&mut self, thrust: f32) {
        self.mult = thrust;
    }
}

/// Multiplies the emitter rate of the exhausts whose effect name contains `matching`: scale 1 = classic; a look that draws
/// its own jet flame (the render profile, render/trails.rs) thins those sprites while funnel smoke stays.
#[derive(Resource, Clone, PartialEq, Debug)]
pub struct ExhaustParticles {
    pub scale: f32,
    pub matching: String,
}
/// Marks entities that a restart must despawn.
#[derive(Component)]
pub struct Transient;
/// The indirect bank the local player has armed in the weapon panel (mortars, mines, gravity charges never auto-target: the next
/// ground click sends a `Lob` order for it). View input state; the simulation never reads it.
#[derive(Resource, Default)]
pub struct ArmedBank(pub Option<usize>);
/// A command ship's manual fire orders (#369 phase 2 C; every `commands::Commander` has one): a lobbed shot waiting for its bank
/// (`Lob` orders), the panic button, a clicked bank's single volley and auto fire. A command ship's target is its `ship::TargetSlot`,
/// which its player's attack click writes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct ManualFire {
    pub shot: Option<(usize, Vec3)>,
    /// Panic button: every gun picks its own nearest enemy it can engage (as in the original) until the player retargets.
    pub panic: bool,
    /// A click on a direct-fire bank's icon (#703): that bank fires once at the ship's target (the manual: "a bank icon fires only
    /// that bank", docs/re/hud.md). Each of its guns holds a fire request that its first shot or the request's time-out ends
    /// (docs/re/gunnery.md#fire-request-time-out); the order is over once none holds one and none is still in its burst.
    pub bank: Option<usize>,
    /// A click on an enemy (#703): every direct-fire bank fires once at the clicked spot on the ship (the manual: "Left-click a
    /// hostile ship or section; charged banks in range and arc fire", docs/re/hud.md). Held like a bank click's request, and ended
    /// the same way. This is how the original's human player fires: one volley per click, then nothing until the next one.
    pub volley: bool,
    /// Not retail: auto fire on (#703). The command ship's direct-fire guns then also fire at the clicked target on every reload;
    /// the original has no such mode (only computer-controlled ships fire every think). Off by default, so the guns fire only on a
    /// bank click, a click on an enemy or panic fire; point defence and mine laying keep their routines either way.
    pub auto: bool,
}
/// One step of a 64-bit xorshift, as a float in 0..1.
pub fn xorshift_unit(state: &mut u64) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 40) as f32 / (1u64 << 24) as f32
}

/// One xorshift stream. The simulation's streams live in `SimRng`; a `Rng` of its own is for drawn-only effects.
pub struct Rng(u64);

impl Default for Rng {
    fn default() -> Self {
        Self(SimRng::DEFAULT_SEED)
    }
}

/// The battle's random numbers, reseeded at every battle start (`scenario::reset_sim`), so one seed and the same input give the same
/// battle, a restart included. Seed: `--seed N` / `PROCYON_SEED`, else `DEFAULT_SEED`. It derefs to the battle stream, which every roll
/// that changes the battle takes (gun scatter, damage, fire, ricochet, boarding, lifeboats, asteroids, nebula weather; docs/re/tick.md "Random
/// numbers"); systems that kept a private generator before draw from their own named stream so they do not shift the battle rolls.
/// PROVISIONAL: the original seeds its battle generator from the map; this one is the same for every map unless given.
#[derive(Resource)]
pub struct SimRng {
    pub seed: u64,
    battle: Rng,
    /// A computer captain's choice of the quarter of the map it explores (`ship::Explore`).
    pub explore: Rng,
}

impl SimRng {
    /// The seed every battle used before seeds were settable, kept so the battle stream starts where it did.
    pub const DEFAULT_SEED: u64 = 0x9E3779B97F4A7C15;
    pub fn new(seed: u64) -> Self {
        // splitmix64 of (seed, stream number): independent, never-zero xorshift states.
        let stream = |n: u64| {
            let mut z = seed.wrapping_add(n.wrapping_mul(0x9E3779B97F4A7C15));
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
            (z ^ (z >> 31)) | 1
        };
        let battle = if seed == 0 { stream(0) } else { seed };
        rng_trace::reset(battle);
        Self { seed, battle: Rng(battle), explore: Rng(stream(3)) }
    }
    /// The two streams' states, for the desync check's hash (`commands::desync`).
    pub fn states(&self) -> [u64; 2] {
        [self.battle.0, self.explore.0]
    }
    /// The generator states, to compare two `SimRng`s.
    #[cfg(test)]
    pub fn clone_state(&self) -> (u64, u64, u64) {
        (self.seed, self.battle.0, self.explore.0)
    }
    /// The seed of the next battle: a network match's (`set_match_seed`), else `--seed N`, else `PROCYON_SEED`, else `DEFAULT_SEED`.
    pub fn configured_seed() -> u64 {
        if let Some(seed) = MATCH_SEED.lock().ok().and_then(|s| *s) {
            return seed;
        }
        Self::given_seed().unwrap_or(Self::DEFAULT_SEED)
    }
    /// The seed the run was given: `--seed N`, else `PROCYON_SEED`.
    pub fn given_seed() -> Option<u64> {
        crate::cli::value("--seed").or_else(|| std::env::var("PROCYON_SEED").ok()).and_then(|s| s.trim().parse().ok())
    }
    /// A network match's seed (#750: chosen by the host when its lobby opens, sent to every machine at the Launch): the run's own
    /// (`given_seed`, so tests and recordings stay repeatable), else a new one each match, so two matches of one setup do not roll
    /// alike. The single player battle keeps `DEFAULT_SEED` (PROVISIONAL, the original seeds from the map).
    pub fn new_match_seed() -> u64 {
        Self::given_seed().unwrap_or_else(|| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
            // splitmix64 of the clock, the process and a count of calls: two hosts on one clock tick, or two calls in one, still differ.
            static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut z = now ^ (u64::from(std::process::id()) << 32) ^ call.wrapping_mul(0xD6E8_FEB8_6659_FD93);
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        })
    }
}

/// The seed a network lobby's launch gave (`commands::net`): the host's, the same on every machine. Like `--seed`, until that
/// battle ends (`commands::net::lobby::forget_match`).
static MATCH_SEED: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// A network lobby launched with `seed` (`Some`): the battles take it (`SimRng::configured_seed`) until it is forgotten (`None`).
pub fn set_match_seed(seed: Option<u64>) {
    if let Ok(mut s) = MATCH_SEED.lock() {
        *s = seed;
    }
}

impl Default for SimRng {
    fn default() -> Self {
        Self::new(Self::DEFAULT_SEED)
    }
}

impl std::ops::Deref for SimRng {
    type Target = Rng;
    fn deref(&self) -> &Rng {
        &self.battle
    }
}
impl std::ops::DerefMut for SimRng {
    fn deref_mut(&mut self) -> &mut Rng {
        &mut self.battle
    }
}
/// How shells are drawn: an unlit sphere, gold for the player's side, red for the enemy's.
#[derive(Resource)]
pub struct Look {
    pub mesh: Handle<Mesh>,
    pub shell: Handle<StandardMaterial>,
    pub enemy_shell: Handle<StandardMaterial>,
}

/// `PROCYON_RNG_TRACE=<file>` (#792 diagnosis): every draw from the battle stream, one line each with the code that drew it, and a
/// `tick N` line at each state hash (`commands::desync`), so `diff` of two machines' files names the first draw one of them skipped
/// or added. The battle stream is told apart from the other streams by its state (the one the last battle draw left).
pub mod rng_trace {
    use std::io::Write;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    static BATTLE: AtomicU64 = AtomicU64::new(0);
    static OUT: Mutex<Option<std::io::BufWriter<std::fs::File>>> = Mutex::new(None);
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    fn on() -> bool {
        *ON.get_or_init(|| {
            let Ok(path) = std::env::var("PROCYON_RNG_TRACE") else { return false };
            let Ok(file) = std::fs::File::create(path) else { return false };
            *OUT.lock().unwrap() = Some(std::io::BufWriter::new(file));
            true
        })
    }
    pub fn reset(state: u64) {
        BATTLE.store(state, Ordering::Relaxed);
        line(format_args!("reset {state:016x}"));
    }
    pub fn draw(before: u64, after: u64, at: &std::panic::Location) {
        if on() && BATTLE.compare_exchange(before, after, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            line(format_args!("{}:{}", at.file(), at.line()));
        }
    }
    pub fn line(text: std::fmt::Arguments) {
        if on()
            && let Some(out) = OUT.lock().unwrap().as_mut()
        {
            let _ = writeln!(out, "{text}");
            let _ = out.flush();
        }
    }
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    /// A random unit vector: three draws (x, y, z) uniform in the cube, normalised.
    #[track_caller]
    pub fn direction(&mut self) -> Vec3 {
        Vec3::new(self.f() * 2.0 - 1.0, self.f() * 2.0 - 1.0, self.f() * 2.0 - 1.0).try_normalize().unwrap_or(Vec3::X)
    }
    #[track_caller]
    pub fn f(&mut self) -> f32 {
        let before = self.0;
        let v = xorshift_unit(&mut self.0);
        rng_trace::draw(before, self.0, std::panic::Location::caller());
        v
    }
    /// The draw's raw 32 bits, for a roll the original makes on the generator's integer value (a bit test, a value modulo a count).
    #[track_caller]
    pub fn bits(&mut self) -> u32 {
        let before = self.0;
        xorshift_unit(&mut self.0);
        rng_trace::draw(before, self.0, std::panic::Location::caller());
        (self.0 >> 32) as u32
    }
    /// Uniform in `lo..hi` (a damage or speed range).
    #[track_caller]
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + self.f() * (hi - lo)
    }
    /// 1..=n: one of the numbered variants of a sound (`Explosion_Med01` .. `08`).
    #[track_caller]
    pub fn variant(&mut self, n: u32) -> u32 {
        1 + (self.f() * n as f32) as u32 % n
    }
    /// A random entry of a non-empty pool.
    #[track_caller]
    pub fn pick<'a, T>(&mut self, pool: &'a [T]) -> &'a T {
        &pool[(self.f() * pool.len() as f32) as usize % pool.len()]
    }
}

impl crate::data::BulletDef {
    /// A random impact sound of this bullet on `material` at `at`, if it has any.
    pub fn impact_sound(&self, material: &str, at: Vec3, rng: &mut Rng) -> Option<crate::audio::Sfx> {
        let pool = self.impact_snd.get(material).filter(|p| !p.is_empty())?;
        Some(crate::audio::Sfx { name: rng.pick(pool).clone(), at: Some(at), vol: self.impact_vol, max: self.impact_max })
    }
}

/// The damage-table material (`MATERIALS`) a section's material string names; wood when none matches.
pub fn material_key(material: &str) -> &'static str {
    MATERIALS.iter().find(|m| material.contains(**m)).copied().unwrap_or("Wood")
}

/// The library `preload` built, for `plugin` to take.
static PRELOADED: std::sync::Mutex<Option<Library>> = std::sync::Mutex::new(None);

/// Loads the ship and weapon data of the asset root now and keeps it for `plugin`, so bad data in a mod ends the launch with a message
/// (the caller prints it and exits) instead of a panic while the app is built.
pub fn preload() -> Result<(), String> {
    let lib = Library::try_load(assets_dir())?;
    if let Ok(mut slot) = PRELOADED.lock() {
        *slot = Some(lib);
    }
    Ok(())
}

/// `f` of the data `preload` loaded (none before it, or once `plugin` has taken it): what a launch flag checks before the app is built.
pub fn with_preloaded<R>(f: impl FnOnce(&Library) -> R) -> Option<R> {
    PRELOADED.lock().ok()?.as_ref().map(f)
}

pub fn plugin(app: &mut App) {
    crate::scenario::number_spawns::<Ship>(app);
    crate::scenario::number_spawns::<Shell>(app);
    crate::scenario::number_spawns::<lob::Blast>(app);
    crate::scenario::number_spawns::<Asteroid>(app);
    crate::scenario::number_spawns::<ArmedBase>(app);
    // Space animals (whales, dragons) are spawned from the map's data in its order; a number gives them a `commands::NetId`.
    crate::scenario::number_spawns::<crate::environment::SpaceAnimal>(app);
    app.insert_resource(PRELOADED.lock().ok().and_then(|mut slot| slot.take()).unwrap_or_else(|| Library::load(assets_dir())))
        .init_resource::<ArmedBank>()
        .init_resource::<FusedBanks>()
        .init_resource::<LastDamager>()
        .add_message::<Hit>()
        .add_message::<Splashed>()
        .add_message::<Fired>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<Tethered>()
        .add_message::<Strike>()
        .add_message::<AsteroidSetup>()
        .init_resource::<crate::data::AsteroidDefs>()
        .init_resource::<SimRng>()
        .init_resource::<crate::scenario::Difficulty>()
        .add_systems(Startup, (setup, beam::setup_look))
        .add_systems(
            FixedUpdate,
            (
                (
                    minefield::arm,
                    fire,
                    beam::burn,
                    base_fire,
                    lob::shoot,
                    minefield::enlist,
                    shells,
                    minefield::think,
                    lob::detonate,
                    lob::blasts,
                    lob::grav_wells,
                    lob::ram_damage,
                    lob::strikes,
                )
                    .chain()
                    .in_set(crate::battle::Step::Guns),
                (asteroid_deaths, fires, status::tick_nets, crew_repair, sink_clock, note_damagers, deaths).chain().in_set(crate::battle::Step::Upkeep),
            ),
        )
        .add_systems(FixedUpdate, (asteroid_motion, crate::collision::update_asteroids).chain().in_set(crate::battle::Step::Move).run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(Update, (breakup, draw, engine_rate, damage_fx, debris, swap_meshes, beam::draw).chain())
        .add_systems(Update, asteroid_demo.run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(Update, fuse::fused_banks.before(crate::panels::hud_input));
}

impl Health {
    pub fn new(c: &Class) -> Self {
        Health { sections: c.sections.iter().map(|s| s.hp).collect(), core: c.core_hp, destroyed: false, struck: false }
    }
    /// Multiplies every section and the core by `f` (1 keeps them, 0.5 halves them).
    pub fn scale(&mut self, f: f32) {
        self.sections.iter_mut().for_each(|x| *x *= f);
        self.core *= f;
    }
}
pub fn spawn_engines(commands: &mut Commands, fxl: &FxLib, lib: &Library, ship: Entity, class: usize, world: Transform) {
    for (pos, rot, name, section) in &lib.classes[class].engines {
        let local = Transform { translation: *pos, rotation: *rot, ..default() };
        if let Some(e) = fx::spawn(commands, fxl, name, Some(ship), local, world * local, false) {
            commands.entity(e).insert(Engine { section: *section, effect: name.clone(), ..default() });
        }
    }
}

/// The engine keeper's update: once a second the ship's speed fraction (0..1) becomes both the
/// emitter-rate and the velocity-length multiplier of every exhaust; an exhaust exists only while that is above 0 and its
/// section stands, and the cloaking factor (1 - level) scales the rate. PROVISIONAL: the fraction is speed over Full (the original
/// multiplies two physics values).
fn engine_rate(
    time: Res<Time>,
    lib: Res<Library>,
    particles: Option<Res<ExhaustParticles>>,
    ships: Query<(&Ship, &Health, Option<&crate::cloak::Cloak>)>,
    mut q: Query<(&mut fx::Fx, &mut Engine, &ChildOf)>,
) {
    for (mut f, mut engine, parent) in &mut q {
        let Ok((ship, h, cloak)) = ships.get(parent.parent()) else { continue };
        engine.since += time.delta_secs();
        if !engine.started || engine.since > 1.0 {
            (engine.started, engine.since) = (true, 0.0);
            // A towed hull's engines are idle: it moves on the cable, not on thrust.
            engine.mult = if ship.towed { 0.0 } else { (ship.speed.abs() / crate::ship::full_speed(&lib.classes[ship.class])).clamp(0.0, 1.0) };
        }
        let section_lost = engine.section.is_some_and(|s| h.sections.get(s).is_some_and(|hp| *hp <= 0.0));
        // The flames fade with the hull as a ship cloaks (1 - level), gone at full cloak.
        let open = 1.0 - cloak.map_or(0.0, |c| c.level());
        f.emitting = !h.destroyed && !section_lost && engine.mult > 0.0 && open > 0.0;
        // PROVISIONAL: fitted against the reference jet as 2.6 when quads were half their size; halved with the quads fixed (#752).
        f.size_scale = 1.3;
        let thin = particles.as_ref().filter(|p| engine.effect.contains(&p.matching)).map_or(1.0, |p| p.scale);
        (f.rate_scale, f.vel_scale) = (engine.mult * open * thin, engine.mult);
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let lit = |c: Color, mats: &mut Assets<StandardMaterial>| mats.add(StandardMaterial { base_color: c, unlit: true, ..default() });
    commands.insert_resource(Look {
        mesh: meshes.add(Sphere::new(0.35)),
        shell: lit(Color::srgb(1.0, 0.8, 0.3), &mut mats),
        enemy_shell: lit(Color::srgb(1.0, 0.25, 0.25), &mut mats),
    });
}

/// A destroyed ship or island breaking up (docs/re/effects.md "Ship sinking and final destruction"): the class explosion plays at once;
/// 0.14 s later (`CLIP_DELAY`) every section goes down and the scene's break-apart clip starts moving the section meshes rigidly; on
/// each later tick a section whose `destructFx` start has passed is hidden, with its effect burst.
#[derive(Component)]
pub struct Sinking {
    elapsed: f32,
    /// Section mesh nodes: (node, section, rest pose, hidden); found on the first tick or frame of the break-up.
    nodes: Option<Vec<(Entity, usize, Transform, bool)>>,
    /// The 0.14 s step has happened (the death wipe and the falling debris on the layers, on the first tick past it).
    stepped: bool,
    /// The class explosion and the death sound have played.
    banged: bool,
}

/// Seconds between the kill and the start of the break-apart clip.
const CLIP_DELAY: f32 = 0.14;
/// The effect attached at the 0.14 s step to each section layer of the hull that is drawn (#964).
const LAYER_DEBRIS_FX: &str = "Falling_Debris";
/// The ship's break-apart clip.
fn breakup_clip<'a>(lib: &'a Library, class: &crate::data::Class) -> Option<&'a crate::clips::Clip> {
    lib.clips.get(class.scene.as_deref()?)?.iter().find(|(n, _)| n == "ANIMATION00").map(|(_, c)| c)
}

/// The section mesh nodes (normal and damaged) under a breaking-up object, with their rest poses.
fn section_nodes<'n>(class: &crate::data::Class, nodes: impl Iterator<Item = (Entity, &'n Name, &'n Transform)>) -> Vec<(Entity, usize, Transform, bool)> {
    nodes.filter_map(|(d, name, tf)| damage::section_of_node(class, name.as_str(), false).0.map(|i| (d, i, *tf, false))).collect()
}

impl Sinking {
    pub(crate) fn new() -> Self {
        Sinking { elapsed: 0.0, nodes: None, stepped: false, banged: false }
    }

    #[cfg(test)]
    pub(crate) fn advance(&mut self, seconds: f32) {
        self.elapsed += seconds;
    }

    /// What the dying hull's drive sees (docs/re/effects.md "Death drive"): from `CLIP_DELAY` after the kill every section is at 0 HP,
    /// so the speed and turning losses sit at their 0.9 cap and thrust, top speed and rudder torque are 0.1 of normal. Before that the
    /// ship still has the sections it died with. The stored `Health` is left alone: crew speech, damage looks and statistics keep
    /// reading what the hull really lost.
    pub fn drive_health(&self, h: &Health) -> Option<Health> {
        (self.elapsed >= CLIP_DELAY).then(|| Health { sections: vec![0.0; h.sections.len()], core: h.core, destroyed: true, struck: false })
    }
}

/// The class of an object that holds damage sections: a ship's, an island's or a dragon's (#950).
pub fn body_class<'a>(lib: &'a Library, ship: Option<&Ship>, base: Option<&ArmedBase>, dragon: Option<&crate::dragons::Dragon>) -> Option<&'a Class> {
    ship.map(|s| s.class).or(base.map(|b| b.class)).and_then(|c| lib.classes.get(c)).or_else(|| dragon.map(|d| d.class(lib)))
}

/// The ship that last damaged each ship: a shell, blast, mine or beam hit (`Hit`) or a ram (`lob::ram_damage`). It credits the kill
/// when the hull sinks. Fire and the collision with a rock add nothing, so they keep the earlier credit. PROVISIONAL: the original's
/// rule for the killing blow is not measured; the Game Summary's "Ships Sunk" (`stats.rs`) uses the same last-shooter rule.
#[derive(Resource, Default)]
pub struct LastDamager(pub std::collections::HashMap<Entity, (Entity, Option<Side>)>);

fn note_damagers(mut hits: MessageReader<Hit>, mut last: ResMut<LastDamager>) {
    for h in hits.read() {
        if h.shooter != h.victim {
            last.0.insert(h.victim, (h.shooter, h.side));
        }
    }
}

/// The destroyed check after the hits (#950), for ships and islands. Gameplay death is immediate (`destroyed`: not a target, no
/// collision, not alive for the rules); the hull keeps its speed and heading and is steered on by the computer (`collision::tick` drives
/// it while `Sinking`), while the presentation breaks it up for a few seconds, then removes it. A hull that starts sinking sends one
/// `Destroyed` credited to the ship that last damaged it, which the rules count as that player's kill ('Player Killed A Object', 'Team
/// has destroyed a ship') and the statistics as a kill by object kind. No credit for a hull the black hole swallowed (the original
/// credits the hole's owner; holes have no owner here), for a lifeboat, or when nothing ever damaged it (PROVISIONAL: lifeboats).
///
/// An island (base, volcano, armed asteroid) is checked when its core is exactly 0 (the hit routine clamps it there; several bases'
/// exported cores are meaningless negative values that nothing ever brings to 0): with a section vital to its survival (the large and
/// small armed asteroids) it starts the same destruction sequence and is credited and counted as a ship is; without one (bases,
/// volcanoes, the medium armed asteroids) it is only marked dead: out of the target scans and its guns silent, still drawn, nothing
/// shown. A ship is checked the same way, at a core of 0 with no script floor set (#950): a class with no vital section is only marked
/// dead. A rule's `Destroy Group/Unit` (`RuleDestroyed`) is nobody's kill.
pub(crate) fn deaths(
    mut commands: Commands,
    lib: Res<Library>,
    mut lost: MessageWriter<crate::lifeboats::ShipLost>,
    mut killed: MessageWriter<Destroyed>,
    mut last: ResMut<LastDamager>,
    mut ships: Query<(
        Entity,
        &Ship,
        &mut Health,
        Option<&crate::campaign::MissionShip>,
        (Has<crate::blackhole::Swallowed>, Has<crate::lifeboats::Lifeboat>, Has<RuleDestroyed>, Has<HeldAtZero>),
    )>,
    mut islands: Query<(Entity, &ArmedBase, &mut Health, Has<RuleDestroyed>), Without<Ship>>,
) {
    for (e, ship, mut hp, mission, (swallowed, boat, ruled, held)) in &mut ships {
        // The destroyed check (#950): core 0 and no script floor set. The original runs it after each hit, so a ship left at 0 under a
        // floor (`HeldAtZero`) dies at its next hit once the floor is gone (`Health::struck`), or at a rule's Destroy. The black hole's
        // core is no hit: a swallowed ship dies under a floor too, as it did before #950 (PROVISIONAL, its path is not read).
        let struck = hp.struck;
        if struck {
            hp.struck = false;
        }
        if hp.destroyed || hp.core > 0.0 {
            if held {
                commands.entity(e).remove::<HeldAtZero>();
            }
            continue;
        }
        if !swallowed && mission.is_some_and(|m| m.invuln > 0.0) {
            if !held {
                commands.entity(e).insert(HeldAtZero);
            }
            continue;
        }
        if held && !struck && !swallowed && !ruled {
            continue;
        }
        hp.destroyed = true;
        let class = &lib.classes[ship.class];
        // A hull with no vital section is only marked dead (out of the target scans, nothing shown): no shipped ship class reaches
        // it, since its core only falls through vital sections, but a rule's Destroy can (#950; PROVISIONAL, read, not measured).
        // A lifeboat (none vital either) still sinks and leaves, so a boat the black hole swallows or a rule destroys is gone for the
        // rules' lifeboat counts (PROVISIONAL: the original's handling of a dead boat is not read).
        if !boat && !class.sections.iter().any(|s| s.vital) {
            info!("{} marked dead", class.name);
            continue;
        }
        lost.write(crate::lifeboats::ShipLost(e));
        if let Some((by, side)) = last.0.remove(&e).filter(|_| !swallowed && !boat && !ruled) {
            killed.write(Destroyed { by, victim: e, side });
        }
        commands.entity(e).insert(Sinking::new());
        info!("{} destroyed", class.name);
    }
    for (e, base, mut hp, ruled) in &mut islands {
        if hp.destroyed || hp.core != 0.0 {
            continue;
        }
        hp.destroyed = true;
        let class = &lib.classes[base.class];
        // PROVISIONAL (#950: read, not measured in play): the marking and the breakup of an island.
        if !class.sections.iter().any(|s| s.vital) {
            info!("{} marked dead", class.name);
            continue;
        }
        if let Some((by, side)) = last.0.remove(&e).filter(|_| !ruled) {
            killed.write(Destroyed { by, victim: e, side });
        }
        commands.entity(e).insert(Sinking::new());
        info!("{} destroyed", class.name);
    }
}

/// A ship the destroyed check found at core 0 under a script floor: once the floor is gone it dies at its next hit, not before (#950).
#[derive(Component)]
pub struct HeldAtZero;

/// Set on a ship or island a rule's `Destroy Group/Unit` struck: its destruction is nobody's kill, even when a shell hits it between the
/// rule and the destroyed check (`deaths`).
#[derive(Component)]
pub struct RuleDestroyed;

/// The break-up's drawing between ticks: the class explosion and the death sound at the kill, and the clip's pose of the section nodes
/// and of what hangs on them (`Clip::carry`: a gun on its section's layer, a flag on the scene's root, as their nodes hang in the
/// original). What happens on the ticks (the 0.14 s step, the hidden sections and their bursts, the removal) is `sink_clock`'s.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
#[expect(clippy::type_complexity, reason = "a Bevy query: the guns and flags hung on the hull")]
fn breakup(
    mut commands: Commands,
    lib: Res<Library>,
    fxl: Res<FxLib>,
    mut rng: Local<Rng>,
    mut sfx: MessageWriter<Sfx>,
    children: Query<&Children>,
    mut ships: Query<(Entity, &Transform, Option<&Ship>, Option<&ArmedBase>, &mut Sinking, Option<&GunStates>)>,
    mut nodes: Query<(&Name, &mut Transform), Without<Sinking>>,
    mut hung: Query<(&mut Transform, Has<crate::flag::Flag>), (Without<Name>, Without<Sinking>, Or<(With<GunPart>, With<crate::flag::Flag>)>)>,
) {
    for (e, tf, ship, base, mut sinking, guns) in &mut ships {
        let Some(class) = body_class(&lib, ship, base, None) else { continue };
        if !sinking.banged {
            sinking.banged = true;
            // PROVISIONAL death sound pool; visual randomness must not perturb combat rolls.
            let at = tf.translation;
            sfx.write(Sfx { name: format!("Explosion_Heavy0{}", rng.variant(8)), at: Some(at), vol: 1.0, max: 8000.0 });
            if let Some(n) = &class.explosion_fx {
                let t = Transform::from_translation(at);
                fx::spawn(&mut commands, &fxl, n, None, t, t, true);
            }
        }
        if sinking.nodes.as_ref().is_none_or(Vec::is_empty) {
            sinking.nodes = Some(section_nodes(class, children.iter_descendants(e).filter_map(|d| nodes.get(d).ok().map(|(n, t)| (d, n, t)))));
        }
        let Some(clip) = breakup_clip(&lib, class) else { continue };
        let t = (sinking.elapsed - CLIP_DELAY).max(0.0);
        for &(node, i, rest, _) in sinking.nodes.iter().flatten() {
            if let Ok((_, mut ntf)) = nodes.get_mut(node)
                && let Some(pose) = clip.pose(&class.sections[i].layer, t, rest)
            {
                *ntf = pose;
            }
        }
        for (k, g) in guns.iter().flat_map(|g| g.0.iter().enumerate()) {
            let Some(m) = class.mounts.get(k) else { continue };
            let layer = m.parent.and_then(|i| class.sections.get(i)).map(|s| s.layer.as_str());
            if let Ok((mut gtf, _)) = hung.get_mut(g.root)
                && let Some(pose) = clip.carry(layer, t, Transform { translation: m.pos, rotation: m.rot, ..default() })
            {
                *gtf = pose;
            }
        }
        for c in children.get(e).ok().into_iter().flat_map(|c| c.to_vec()) {
            if let Ok((mut ftf, true)) = hung.get_mut(c)
                && let Some(pose) = clip.carry(None, t, Transform::IDENTITY)
            {
                *ftf = pose;
            }
        }
    }
}

/// The break-up on the tick (docs/re/effects.md "Ship sinking and final destruction"); its clock is the death drive's too
/// (`Sinking::drive_health`).
/// - The 0.14 s step, on the first tick past it: the death wipe (`damage::death_wipe`: sounds and debris pieces, no bursts) and a
///   `Falling_Debris` effect on each drawn section layer of the hull.
/// - Each later tick: a section whose `destructFx` start has passed (strictly) bursts its effect and its mesh is hidden; what hangs
///   under the node (the falling debris, a child layer) still draws. Sections without an effect (start 0) go on the first such tick.
/// - When more than the clip's length has passed (none without a clip: the first tick after the step) the hull's presentation goes
///   and the object is queued for removal at the start of the next tick.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
#[expect(clippy::type_complexity, reason = "a Bevy query: ships and islands both sink")]
fn sink_clock(
    mut commands: Commands,
    (lib, fxl, assets): (Res<Library>, Res<FxLib>, Res<AssetServer>),
    time: Res<Time>,
    mut rng: Local<Rng>,
    mut sfx: MessageWriter<Sfx>,
    children: Query<&Children>,
    mut ships: Query<(Entity, &Transform, Option<&Ship>, Option<&ArmedBase>, &mut Sinking, &mut Visibility, Option<&damage::DamageFx>)>,
    nodes: Query<(&Name, &Transform, &GlobalTransform, &Visibility), (Without<Sinking>, Without<Mesh3d>)>,
    mut meshes: Query<&mut Visibility, (With<Mesh3d>, Without<Sinking>)>,
) {
    for (e, tf, ship, base, mut sinking, mut vis, dfx) in &mut ships {
        sinking.elapsed += time.delta_secs();
        let Some(class) = body_class(&lib, ship, base, None) else { continue };
        // Looked for again while none is found: a hull killed before its scene has spawned.
        if sinking.nodes.as_ref().is_none_or(Vec::is_empty) {
            sinking.nodes = Some(section_nodes(class, children.iter_descendants(e).filter_map(|d| nodes.get(d).ok().map(|(n, t, ..)| (d, n, t)))));
        }
        let t = sinking.elapsed - CLIP_DELAY;
        if !sinking.stepped {
            if t < 0.0 {
                continue;
            }
            sinking.stepped = true;
            if let Some(dfx) = dfx {
                let vel = tf.rotation * Vec3::NEG_Z * ship.map_or(0.0, |s| s.speed);
                damage::death_wipe(&mut commands, (&assets, &fxl), &mut rng, &mut sfx, (tf, class, vel), dfx);
            }
            // PROVISIONAL: the layers that are no section's mesh, and a section's mesh that is not drawn (the intact one of a section
            // already lost, the damaged one of a standing section), get none (the original attaches it to every layer of the scene).
            for &(node, _, _, _) in sinking.nodes.iter().flatten() {
                if let Ok((_, _, gtf, nvis)) = nodes.get(node)
                    && *nvis != Visibility::Hidden
                {
                    fx::spawn(&mut commands, &fxl, LAYER_DEBRIS_FX, Some(node), Transform::IDENTITY, gtf.compute_transform(), false);
                }
            }
            continue;
        }
        for (node, i, _, hidden) in sinking.nodes.iter_mut().flatten() {
            let Some(d) = &class.sections[*i].destruct else { continue };
            if *hidden || t <= d.start {
                continue;
            }
            *hidden = true;
            for kid in children.get(*node).into_iter().flatten() {
                if let Ok(mut v) = meshes.get_mut(*kid) {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
            // One burst per section, from its undamaged mesh.
            if let Ok((name, _, gtf, _)) = nodes.get(*node)
                && !crate::data::derive::is_damage_layer(name.as_str())
                && let Some(fx_name) = &d.fx
            {
                let at = Transform::from_translation(gtf.transform_point(d.point));
                fx::spawn(&mut commands, &fxl, fx_name, None, at, at, true);
            }
        }
        if t <= breakup_clip(&lib, class).map_or(0.0, |c| c.duration) {
            continue;
        }
        *vis = Visibility::Hidden;
        // Its entire presentation goes too (including looping smoke).
        if let Ok(children) = children.get(e) {
            for child in children.iter() {
                commands.entity(child).try_despawn();
            }
        }
        commands.entity(e).remove::<Sinking>();
        crate::queue_removal(&mut commands, e);
    }
}

fn ring(g: &mut Gizmos, c: Vec3, r: f32, col: Color) {
    let n = 32;
    for k in 0..n {
        let (a, b) = (k as f32 / n as f32 * std::f32::consts::TAU, (k + 1) as f32 / n as f32 * std::f32::consts::TAU);
        g.line(c + Vec3::new(ops::cos(a), 0.0, ops::sin(a)) * r, c + Vec3::new(ops::cos(b), 0.0, ops::sin(b)) * r, col);
    }
}

/// A ring on the target (the HUD draws the HP; gun readiness is in the weapon panel).
fn draw(
    mut g: Gizmos,
    lib: Res<Library>,
    command: Query<&crate::ship::TargetSlot, With<crate::PlayerShip>>,
    ships: Query<(Entity, &Transform, &Ship, &Health)>,
    mission: Option<Res<crate::rules::BattleScript>>,
) {
    if crate::briefing::active(mission.as_deref()) {
        return;
    }
    let target = command.single().ok().and_then(crate::ship::TargetSlot::ordered).map(|o| o.0);
    for (e, tf, ship, h) in &ships {
        if h.destroyed {
            continue;
        }
        let class = &lib.classes[ship.class];
        if target == Some(e) {
            ring(&mut g, tf.translation, class.radius, Color::srgb(1.0, 0.2, 0.2));
        }
    }
}

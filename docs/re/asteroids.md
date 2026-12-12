# Asteroid motion and breakup

Source: the retail WOT/EFT files (read-only) and observed behaviour of the original game, described in our own words.

## Tumble is mission-controlled

Mission 1's `Setup Asteroid Belt` actions specify:

| Group | Translation speed | Tumble speed |
|---|---:|---:|
| Asteroid Belt | 0 m/s | 0.5–0.9 rad/s |
| Montressor Asteroids | 0 m/s | 0.5–0.75 rad/s |

Both use `NO PATH`. Stationary centres are therefore intentional, but stationary orientations are not. The ordinary WOT render `ROTATIONSPEED` is zero; reading that field alone misses the physics-driven tumble.

The asteroid move action samples a speed within each action's lower/upper interval for each asteroid in the named group. It uses random directions for translation and tumble. Directions come from three signed random components, normalised; this is not a fixed yaw-only spin. The tumble is a normalised axis plus an angular speed. The `SpaceObjectPhysics` update integrates translation and applies an axis-angle rotation increment. The multiplication order of the rotation update is not verified (PROVISIONAL).

The random stream is the engine's shared LCG (multiplier 1664525, increment 1013904223), not an independent random seed per rock.

## Path follow modes (all missions)

`Setup Asteroid Belt` carries a rule `Follow Mode`; the original enum is 0 `to end`, 1 `end to end`, 2 `loop`, 3 `teleport loop`.
The path is handed to each rock's AI controller; its update at the path end either stops (mode 0), wraps (2) or,
for mode 3, moves the object to the first path point and restarts. Retail data: missions 3, 5, 7, 8, 9 use `teleport loop` on open
conveyor-style paths (speeds 2-20 m/s), mission 4 uses `loop`, all others `to end`/no path. `Find Closest Point` picks each rock's
starting index (see "Find Closest Point" below). Implemented as `combat::PathMode`; before this only
`loop` wrapped, so rock belts in missions 3, 5, 7, 8, 9 stopped at the end of their path. `end to end` is implemented but unused by retail data.
`Meteor Storm` nebulae in missions 7/8 use the same `teleport loop` rule on their group (`Group to follow path` plus `Set Group Space Objects velocity` 25 m/s).
The remake moves each meteor emitter (not a meteor object) with the shared `combat::follow_path`, see `nebula.rs`; PROVISIONAL. Mission 3's Storm Shower is not moved yet.
Mission 3's `MontgomeryIslands` setup names a group with no members in the map, so it does nothing (also true in the data).
Skirmish maps move their belts too (see "Skirmish maps" below).

## Belt motion in detail (unchecked against play, 2026-12)
Source: the original's behaviour as read for issue #956 (the rule data names the inputs; timings and rules not yet measured in play).
- **Setup** (when the rule fires; group and path found by name, `NO PATH` gives no path): for each ordinary live rock of the group, in group
  order, eight draws: speed (lower + (upper - lower) x u, units per second, no scaling), tumble rate (same form, radians per second), a
  direction (3 draws) giving velocity = speed x direction, with the speed cap = speed, then a second direction (3 draws) as the tumble
  axis. Then each rock's own path is built and the follow mode stored, then the start points are chosen. Nebula emitters in the
  group get the path but no draws. The original draws from the world's shared generator; the remake has one battle stream and uses
  it in this order (the exact sequences cannot be compared).
- **Think clock**: the path controller is a slow AI think, not a per-tick routine. It runs once 0.5 s of game time has passed since
  its last think (16 ticks of 0.033 s, 0.528 s); the first think is staggered by 0.05 s x (n mod 10), n a world-wide counter taken in
  creation order by every rock-like AI. Arrival and teleport happen only on a think, so a rock overshoots a waypoint by up to
  speed x 0.53 s before it turns.
- **Order in a tick**: physics first (position += old velocity x dt; velocity += thrust x acceleration x dt; clamp to the speed cap),
  then the think, if due, rewrites the thrust: the normalised vector from the rock to its current waypoint. The acceleration is the
  object definition's `Acceleration` (150 Huge/Large, 100 Med/Darkmatter, 500 Small). There is no slowing on approach.
- **Arrival** is a side test, not a distance: a waypoint is reached when the rock has crossed the line through it (horizontal),
  perpendicular to the path at the two ends, the corner's angle bisector at an interior point.
- **Follow modes**: 0 `to end`: the last point is tested with an arrival radius of 0, so it is never reached: the rock keeps aiming at
  it and hovers. 1 `end to end`: faulty at its start end in the original (the index goes to -2 and the rock then stops steering); no
  shipped belt uses it. 2 `loop`: index back to 0, the rock flies straight back. 3 `teleport loop`: the rock is set to its own point 0,
  index 0; velocity and thrust are kept until the next think.
- **Each rock follows its own copy of the path**: point i moved horizontally by L x normal_i, and raised by the rock's own height. At
  the two ends the normal is the segment direction turned 90 degrees; at interior points it is the unit bisector of the two unit edge
  vectors (the true angle bisector, edge lengths do not matter), turned to face the same side as the end normals. L is the signed
  horizontal distance d from the rock to the infinite line through its nearest path point P (3-D distance, strict) and P's neighbour
  (the next point, the previous if P is last). Sign: with C the foot of the perpendicular from the rock on that line, A = compass
  bearing (clockwise from forward, 0 to 2 pi) of C - P (0 when C = P) and B = the same bearing of rock - P, L = -d when B > A, else
  +d. So the sign also depends on whether the rock lies ahead of P or behind it, and wraps for paths heading near bearing 0.
  Paths of fewer than 2 points are skipped. Collinear interior points have no bisector; the shipped belts have none (the smallest
  bend at an interior point of a shipped belt path is 0.19 degrees).
- **Find Closest Point**: for each path point, its horizontal bearing in degrees seen from the rock minus the bearing of the path's
  last point; eligible only if strictly between -90 and +90, with no wrap handling (350 against 10 gives -340: rejected). The nearest
  eligible point by 3-D distance wins; the index stays 0 if none. It is first tried from the group's centroid on the group's path;
  only if that finds a point is each rock tried on its own path.
- **Rocks never collide with each other**: the original has the routine for it but never enables it, so belt rocks pass through each
  other. Rock against island, base or armed rock: pushed out only; rock against wreck, whale or moon: pushed apart by mass only.
- **A ship that touches a belt rock drops it from the belt for good**: its waypoints are cleared and it flies away from the ship at
  0.25 x the centres' distance per second.
- **Gunfire**: every shell hit on a rock first draws one number for a ricochet: it ricochets when (gun factor - 100 + impact angle in
  degrees) x 0.01 is above the draw, so never with the retail guns (factor + angle <= 100). A hit then takes one roll of the bullet's
  Stone damage off a whole-number hit-point count; the rock is destroyed only on the positive to non-positive change. Sounds on every
  non-ricochet hit, killing or not: the shell's own impact sound (if within its range) and the stone-material damage sound set
  (`Damage_Stone`, the one stone ship sections use) at the impact point.
- Remake: `waypoints` (the shared controller: `PathFollower` with `due` and `think`, `offset_path`, `find_closest_point`, `crossed`)
  and `combat::asteroid` (`asteroid_motion`, `steer`, `physics`, `knock_off`), `combat::shells` (the rock hit), `collision::sail`.
  The think clock is the captains' (`ship::ThinkClock`), n the rock's spawn number (rocks and their fragments, counted together).
  A ship touching a rock clears its waypoints and sets its velocity and speed cap to 0.25 x the centre offset (3-D, rock minus ship),
  push away from the ship, so it keeps that speed; the contact drift is no longer used for rocks.
  PROVISIONAL: the first think comes one full period after the stagger, as for captains; the turn of the end normals is to port of
  travel (chosen so a rock beside the first segment keeps its side); the bearings ignore height (exact for paths at height 0, as the
  shipped belts are); a collinear interior point takes the port normal and the plain perpendicular crossing line; `end to end`
  mirrors the side test when travelling back instead of the original's fault; the shell's Stone roll is rounded to the nearest whole number
  (as for ship sections; contact and lob-blast damage stay unrounded), a warning shot does not damage a rock; the shell's Stone impact sounds stand for its sound on a rock; a ricochet off a rock plays no sound.
  The nebula's meteor emitters still use the old straight-leg follower (`combat::follow_path`).

## Authored strength and breakup

These are ordinary asteroid custom-info definitions, not armed asteroid ship-section definitions:

| Type | Hit points | Mass | Child objects on death | Effect |
|---|---:|---:|---|---|
| Huge | 100 | 60000 | 2 Large + 2 Med | `Explosion_Huge` |
| Large | 50 | 40000 | 2 Med | `ShipExplosion_Medium` |
| Med | 30 | 20000 | 3 Small | `ShipExplosion_Medium` |
| Small | 10 | 10000 | none | `ShipExplosion_Medium` |
| Darkmatter 1–4 | 300000 | 20000 | 3 Small | `ShipExplosion_Medium` |

Each WOT has ten ordered `WorldObject To Create Upon Death` slots. Empty slots are skipped. Large → medium → small is a real recursive breakup chain, not just decorative debris. Armed asteroids are a separate case: their custom info uses ship damage sections and must not be treated as the ordinary asteroid family.

Damage is subtracted and destruction happens only on the positive-HP to non-positive-HP transition. The death routine creates the configured child world objects in the same world, initializes their motion and tumble, triggers an effect and sound handling, then removes the parent.

### Fragment motion recovered so far

Known so far:

- Spawn slots use a fixed direction table: +X, −X, +Y, −Y, +Z, −Z in retail axes. The built-in asteroid definitions only populate the first four slots.
- Spawn offsets use a child collision-size field multiplied by **1.1** and the slot direction. The exact collision-field interpretation still needs checking before calling it the radius in runtime code.
- Fragments receive linear velocity and a speed cap initialized to its magnitude. Stationary-parent speed interval: **0.8 to 0.8 + (child mass / 60000) × 2.2**. The mass interpolates between constants 0.8 and 3.0; the resulting lower/upper interval is sampled randomly. For moving parents, a signed contribution depends on speed and direction angle; the complete coordinate transformation is not recovered reliably. The runtime's additive parent velocity is explicitly provisional.
- Children take the parent's owner. This confirms owner inheritance, not insertion into the original named rule group.
- Each child gets a new random tumble axis and a speed sampled from **0 to π/2 rad/s** .
- The physics flag set on a fragment turns its own acceleration off (a belt rock's acceleration is the hull's acceleration along a direction its path controller
  steers; with the flag set it is zero) and also disables the speed cap, which a belt rock keeps. The three maximum-float values are the unused steering
  direction. So a fragment coasts in a straight line at its starting velocity for ever, with no cap (unchecked against play, 2026-11).
  Remake: `combat/asteroid.rs` moves fragments by constant velocity (same).

## Destruction effects

`ShipExplosion_Medium.eft` is a distinct effect from the currently exported `Explosion_Medium`. Its three particle primitives are:

| Primitive | Initial particles | Delay | Duration | Texture |
|---|---:|---:|---:|---|
| Smoke edge | 7 | 0.2 s | 1.5 s | `ThickSmoke` |
| Flash | 1 | 0 s | 3 s | `TestparticleTextureBW` |
| Sparks | 15 | 0 s | 1 s | `SparkFlare` |

All three use additive ONE/ONE blending. Sparks use the velocity-oriented pseudo-billboard chunk. The smoke expands and fades; the flash rapidly expands then fades. These are authored effect timings, not asteroid lifetimes. `Explosion_Huge.eft` also has smoke/flash/sparks, with initial counts 5/1/20. Despite its name, its base sprite-size curves are smaller than `ShipExplosion_Medium`; caller scaling must be understood rather than guessed from the name.

Both effects are now exported into `assets/fx` and spawned through the existing `fx::spawn` path. Retail effect scaling and the exact destruction sound-pool selection remain unresolved; the runtime currently uses unit scale and the existing medium-explosion sound.

## Runtime implementation and checks

`tools/export_asteroids.py` exports ordinary WOT definitions to `assets/data/asteroids.json` and converts missing huge/darkmatter models without changing existing model paths. It validates positive finite strength/mass/radius, child references and termination of breakup chains. The campaign exporter preserves named asteroid membership as `group` on map objects; Mission 1's belt has 24 members and Montressor has 20, independent of polygon guesses.

`data.rs` loads/validates the definitions. `lib.rs` tags ordinary asteroids on every map; armed asteroids are excluded. `rules/` dispatches `Setup Asteroid Belt` by actual group, supplying translation/tumble intervals and path settings. `combat/asteroid.rs` owns motion, shooting, death and fragment creation. Death is emitted only on the positive-to-zero HP transition; already dead rocks are excluded from subsequent shell hits, so deferred despawning cannot repeat breakup/kill credit. Destroying a target clears it, and child rocks retain the named group provisionally so the belt attack order can select them.

`collision.rs` rebuilds changed asteroid obstacles before ship movement. Tumbling box obstacles use transformed 3D faces, and broad-phase bounds include all eight transformed corners. Child rocks gain collision at spawn and lose it on despawn. Ship contacts now use finite rock mass and relative velocity, with a separate required `collision::Drift` component for collision motion; substeps translate the collider along with the rock. Explicit rule setup clears contact drift, but path ticks preserve it, and breakup includes it in the provisional parent-velocity inheritance. The planar inelastic contact response is shared with ships, not a recovered retail asteroid formula; collision damage and torque remain unimplemented; the original has no rock/rock response (above). See [collision.md](collision.md).

Regression tests cover retail HP and asset dependencies, invalid/cyclic definitions, group membership/setup, tumble intervals without centre drift, path acceleration, crossing-line arrival, follow modes, ship-contact fly-away, one-shot death, recursive 2-medium → 6-small breakup/termination, target cleanup, effects, child colliders and rotated/translated collision bounds. `--script asteroid` skips the opening, frames a large belt rock at frame 90 and destroys it at frame 180. Runtime screenshot: `local/asteroid-breakup.png` (frame 195) shows the two children and flash/sparks; no ECS query conflict occurred.

Explicitly provisional: moving-parent fragment velocity, the collision-size field interpreted as spawn-offset radius, initial child orientation, inherited named group membership, effect scale/sound pool, retail rotation multiplication order and exact engine PRNG sequencing (the runtime reuses the battle stream). Full Mission 1 progression with the original lower HP and new collisions remains unverified; missions 2–13 remain first-pass, not validated gameplay.

## Skirmish maps
Skirmish map scripts move their belts the same way (`Setup Asteroid Belt`: route, speed and tumble ranges, `teleport loop` and the rest; Mousetrap's arc
belt of 53 rocks is the example). The skirmish rule runner treats every rock as a unit tagged with its script group by world-object id (the skirmish map data
carries no group names on the rocks) and forwards the belt setup to the same asteroid motion as the campaign. Mousetrap's 'Team Member Enters Volume' (a ship of the
team's players inside the volume) releases the Procyon supply convoy's hold. Not checked in play.

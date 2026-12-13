# Effects runtime: what the original does

Source: observed behaviour of the original game and its retail effect files (EFT), described in our own words.

Class names (namespace `Effects`): `GenericParticleSystem`, `ParticleSystem`, `Particle`, `Emitter`, `AngleEmitter`,
`ParticleSystemSourceEmitter`, movement infos (`Attractor`, `AttractorLine`, `Friction`, `Gravity`, `Expiration`, `HitGround`,
`Jitter`, `ParticleSystemSourceAttractor`) and render infos (`ColorFader`, `ParticleSize`, `PseudoBillBoard`, `SimpleTexture`, ...).

## Time
* Engine tick constant = **0.033 s (30 Hz)**. Per tick every particle does `pos += vel`, where `vel` is stored
  per tick. A new particle's velocity (units/second in the files) is multiplied by 0.033 as the last step of
  its initialisation.
* Movement infos run only when more than **0.1 s** has passed since their last run, with the elapsed
  time as `dt`.

Remake presentation: particles still simulate at 30 Hz, but position and visual-curve age are sampled forward by the unused
tick remainder when rendered. This removes visible 30 Hz stepping without changing the emission rate or movement-info cadence.
FX simulation/rendering runs after Bevy transform propagation, so attached effects use this frame's ship, gun, shell and camera
transforms. Catch-up ticks interpolate the emitter transform over the frame's movement instead of emitting all particles at
one endpoint. These are remake smoothing choices, not a claim about retail render interpolation.
Only primitives referenced by source emitters have their particle positions copied for spawning; ordinary engines/projectile
trails no longer copy all particle positions every tick. The initial 60-second aggregate growth test was too permissive:
allowing almost twice the particles missed linear growth from the docking marker. It is now tightened to 10% growth, with
a separate five-minute docking-marker bound and start-only/explicit-expiration regressions (see the profiling findings below).
Runtime smoke: `--script fxtest --shot-frame 180 --late-frame 0`, screenshot `local/mission1-effects-polish.png`.

## Mission 1 particle-growth profiling

A full runtime profile reproduced the reported slowdown: entity/mesh counts stayed roughly stable, but particle counts grew
with mission time. `Docking_Point` primitive 8 continuously emits a non-fading flare without an `ExpirationChunk`. Its rate
settles at four particles per tick. The remake's fallback gave each flare an infinite lifetime, so the two tender markers
added about 240 permanent particles per simulated second, even when out of sight (`LowDetailParticleRateMultiply = 1`).

The fallback now uses the primitive's authored `Duration` (20 s for that flare) only when it emits continuously and has neither
explicit expiry nor time-varying visual curves. Explicit expiration remains authoritative; start-only permanent particles,
including the invisible damage-smoke source pools, remain permanent. No global particle cap, engine brightness adjustment or
reduction of authored emission rates was introduced. **PROVISIONAL:** the original no-expiration lifetime is not fully known;
this is a bounded, data-derived fallback, not a claim of exact retail lifetime semantics. Retail initialization
clears the dead flag and timestamps a particle; explicit expiration marks it dead. Neither establishes the missing-expiry default.

Same-machine GPU runs (AMD Radeon 780M, vsync, Mission 1 autopilot, `--speed 16`, camera distance 60/pitch 0.5) near mission time
1075 s / the pirate-ending scene:

| Measurement | Before | After |
|---|---:|---:|
| Live particles | ~261,000 | ~8,000 |
| Rolling real frame time | ~45 ms (~22 FPS) | ~16.7 ms (~60 FPS, vsync ceiling) |
| FX mesh-building CPU time, 300-frame average | ~25 ms | ~0.42 ms |

Collision stayed about 1.1 ms and course rendering was small; they were not changed. CPU timers were temporary instrumentation
and removed after comparison. Logs: `local/profile-before.log`, `local/profile-after.log`. The baseline hit the five-minute
wall-clock timeout near the ending; the corrected run completed and wrote `local/profile-after-end.png`. Both used
`PROCYON_AUTOKILL=1`, so this validates sustained runtime load and ending presentation, not normal pirate-fight combat.
The new marker regression failed before the fix (4,472 particles at 30 s) and passes across five simulated minutes afterward.

`PROCYON_PROFILE=1` enables optional five-real-second logs of frame time, mission/objective, entity/ship/rock/effect/particle,
mesh-asset and audio-player counts; it also logs mission-end state changes. It is disabled by default and has no system timers.
For personal profiling runs, use a scratch `XDG_DATA_HOME` if campaign points must not touch the player's save.

## Comprehensive feedback follow-up: meshes and blending

`tools/export_effects.py` now converts both endpoints of authored `UseMorph` mesh primitives through the existing MDB→GLB exporter.
Six `RepairMesh_{Small,Medium,Large}_{Down,up}_Layer1` GLBs serve the five available solar/ironclad repair effects. The shared FX
renderer interpolates matching vertex topology using `MeshWeightInterpolator`, retains UVs/texture, and evaluates the EFT colour
and deploy/hold/retract timing. Ironclad weights intentionally peak below 1. Each mesh is a child of its existing FX root, so
lifetime and scenario cleanup also release its mesh/material handles. Other unsupported mesh effects are not newly implemented.
The shared converted-mesh reader moved to `data.rs`, with checked buffer/chunk bounds and finite/index validation.

Bevy's `AlphaMode::Add` multiplies RGB by texture/vertex alpha in `pbr_functions.wesl::premultiply_alpha`. The EFT additive mode is
ONE/ONE; the new shared material keeps unpremultiplied RGB and specializes the actual blend state to ONE/ONE. Nebula edge fade now
modulates RGB instead of relying on alpha; its authored tint is unchanged. Every ONE/ONE primitive uses that material, flares
included. The converted `flare` (and `cannonballpseudo00`) textures have an all-zero alpha channel; ONE/ONE ignores it, but
Bevy's premultiplying `AlphaMode::Add` drew them black, which hid the dock lights, repair sparkles, SOS beacon flare and debris
flares (PT-11). With the bounded flare lifetime above, the Docking_Point markers no longer overbrighten.

Wakes share the corrected material, bake their existing age/speed fade into RGB, drop the guessed 0.7 brightness multiplier, and
render a live stern endpoint between distance-sampled points to avoid trailing-end jumps. (Superseded: the wake now follows the decoded
Trail, see "Wakes and engine flames".)
GPU smoke reaches the docked repair phase and shows scaffolding (`local/feedback-scaffold.png`); the oblique torpedo arena and
Mission 1 training-fleet impacts exercise guidance/attached effects. Geometry, morph curves, malformed GLBs and export endpoint
regressions are included in `tools/check.sh` (98 Rust tests, 61 Python tests, six Python skips), including a live wake-head ECS test.

### Flight glow on a meshed shell (decoded, unchecked against play)
A shell's flight effect sits at the bullet's own origin and turns with it; it is not moved toward the camera. Bullet flight effects
are in the second particle pass: drawn after the solid meshes, ONE/ONE, depth-tested and not writing depth, so the part of the glow
behind the shell's own surface is hidden and the rest shows around it. Remake: the shared additive material, no offset (#711; the
glow's size is #752).

## Spawning (`GenericParticleSystem` update)
* Each tick: `count = trunc(rate(t) * detailFactor)`, where `t = now - start - delay` and `detailFactor = 1` at full detail
  (`D - D*L + L`, `L` = LowDetailParticleRateMultiply).
* So **the rate is particles per tick, not per second** (x30 per second). If the rate is below 1, one particle
  spawns with probability = rate (LCG random in [0,1) < p).
* `NumberParticlesAtStart` is added on the first tick.
* The start count joins the first tick's rate **before** the detail factor below, so a far effect also starts with fewer
  particles. Checked on the running original: a gravity charge well seen at detail 0.67 started its flash with 33 of 50 and its
  ring got 121 per rate key.
* Gravity charge well (`GravCharge_Medium_Impact`): its ring rate (180) is keys-only, so it emits 180 x detail on the ticks that
  enter each key (0.3, 0.8, 1.3 s), 540 at full detail in all, and those particles live for the whole 20 s (running original: 363
  at detail 0.67). An earlier per-primitive particle budget here assumed 180 every tick and is removed.

## Distance detail (per effect, spawn count)
* Each effect gets detail D = (1 - distance to camera / EffectsLowestDetailDistance) clamped to 0..1, times EffectsMaximumDetailPercentage
  (profile `.pft`, retail defaults 350 and 1.0; `EffectsAlwaysUseFullDetail` False). Spawn count = rate x (D - D*L + L), L = the primitive's
  `LowDetailParticleRateMultiply` (0.1 for the damage smoke). Far effects therefore emit down to 10%; the remake used full rate before.
  The same routine forces D = 0 for an effect that is off screen, so it emits at its low-detail rate. Remake: `fx::sim::effect_distance`,
  a sphere of radius 1 at the effect's origin against the camera's view (PROVISIONAL: the radius is the one recorded for the off-screen
  freeze in `gunnery.md`, assumed to be the same test). The freeze itself is not modelled.
* Rectangle2D render info: per particle it stores four floats evaluated at the particle's age (default -1, 1, 1, -1); the quad
  builder below reads them. The Damaged Section smoke texture is 32x128, matching its tall rectangle (about 1:4).

## Particle quad
(Static reading of the original, not yet checked on a running game; settles #752.) A particle's quad spans **-size .. +size** on
both axes, so it is **2 x size** wide and high, with or without a Rectangle2D:
* every quad starts from the corners (-1, 1), (-1, -1), (1, -1), (1, 1);
* a primitive with a Rectangle2D replaces them with its four curves (defaults -1, 1, 1, -1, the same square); a rotation turns them;
* the corners are turned into the view basis, then multiplied by the particle size: the size curve, or **0.08** when the primitive has
  none, times a distance factor when the primitive uses distance size scaling.
Remake: `fx::draw`. Distance size scaling (`DistanceSizeScaling`: min distance, max distance, the size multiply at the min
distance; 20 primitives, cannonball and carronade trails, ship-death chunks, crater smoke, ...) shrinks a particle near the camera:
the multiply at or inside the min distance, full size at or beyond the max. PROVISIONAL: linear in between (the curve is not read). Example: the Grav Charge's `GravCharge_Medium_Bullet` Core at size
1.0-1.5 is 2.0-3.0 units across, which covers the 2.88-long charge mesh.

## Particle initialisation
Position and velocity are sums of: position emitter, angle emitter, **source emitter** (adds only a *position*
taken from a particle of the source primitive; velocity untouched), optional world transform, then velocity x 0.033.

### Mission 2 SOS bottle-rocket beacon

Owner reached the first SOS message but could not see its beacon. All three textures (`flare`, `ring`,
`testparticletexturebw`) were present. The effect starts a fixed pool of nine particles, with zero continuous emission,
no explicit expiration and size/colour/rectangle curves repeating over 0–2.5 seconds. `tools/eft.py` discarded `LoopInfo`;
the runtime then expired the initial particles at the end of the first visual curve (2.5 seconds).

The exporter now retains active curve loops as `loop: {StartLoopingT, EndLoopingT, NumberLoops}`. The shared curve sampler
repeats that interval and resumes the curve after finite repetitions; the exact terminal count convention is provisional.
Start-only visual loops keep their fixed particles until primitive/event release, while explicit expiration and bounded
continuously emitted docking particles remain unchanged. Only `BottleRocket_Light_Impact.json` was regenerated, and stripping
its new loop metadata reproduced the previous committed data exactly; no installation/mod tuning was imported.

Gate: 191 Rust / 75 Python tests, seven skips. Tests cover active/disabled export loops, interval boundaries, finite-loop
completion, 60 seconds with exactly nine beacon particles and existing texture files, and both Mission 2's original
pickup rules (enter the volume, release effect, pickup sound and story flags, run once). Classic isolated smoke
`local/m2-sos-visible.png` shows the beacon near the player; startup NIS was removed only in the ignored scratch mod.
Pickup is automatic on sailing into its volume, not click-targeting. Full owner-path rescue/tow continuation remains unvalidated.
Other converted effects have not been regenerated to restore their previously discarded loops.

### Mission 2 meteor-shower direction correction

Owner playtesting found the shower travelling horizontally instead of falling like rain. `MeteorStorm` combines a near-horizontal
position cone (88–89 degrees around game +Z) with a target-emitter position above the storm and velocity along game -Z.
The runtime incorrectly replaced both target contributions with the position cone and used that cone for velocity.
`fx/sim.rs::spawn_particle` now adds the enabled target/angle contributions separately and honours each emitter's
use-position-for-velocity flag; otherwise the angle velocity uses its own authored cone. No asset values were changed.
Regressions sample all four MeteorStorm primitives: the two streak layers spawn above the emitter and fall vertically,
while the splash layers do not inherit cone velocity. A muzzle regression checks reused position versus independent angle velocity.
`tools/check.sh` passed (182 Rust / 72 Python, six skips). Classic runtime smoke relocated Mission 2's shower to the player
on Red Rover with an ignored scratch mod (`local/meteor-smoke-mod`); `local/meteor-vertical.png` shows vertical streaks.
This checks the effect, not Mission 2's full gameplay or other affected muzzle/repair effects against retail.

Follow-up: play-testing showed that the splash rings still faced the camera instead of lying flat. MeteorStorm's ring primitive
already contains a `Flat` render chunk, which the runtime ignored. The parser now retains it and the renderer uses the effect's
game XY plane (Bevy XZ) rather than camera axes; streak and spark primitives retain their authored modes. A regression checks
horizontal ring geometry across camera pitches. The full gate passed (183 Rust / 72 Python, six skips), and Classic smoke
`local/meteor-flat.png` shows flat splash rings. Other effects containing `Flat` also use this mode; their retail orientation
has not been independently compared.

Second follow-up: play-testing showed rain passing below the splash/ship plane. Independent authored spawn heights, randomized fall
speeds and 1.5-second lifetimes left the two streak layers ending at widely different heights. `MeteorStorm` now starts each
falling particle at `surface - vertical_velocity * lifetime`; splash particles start exactly at the storm's flight plane.
Horizontal spread, velocity, lifetime, flat orientation and fade curves stay authored. Drawing skips particles already expired
in the interpolated frame, preventing a last frame below the endpoint. This is provisional alignment from owner feedback, not
recovered retail meteor behavior; rings remain independently emitted, not one ring per falling particle.
Regression samples all four primitives at two surface heights and proves streaks reach the plane at expiry and splashes start
there. Gate passed (188 Rust / 74 Python, seven skips); Classic isolated smoke `local/meteor-flight-plane.png` shows the shower
above the ship's plane. Other effects retain their existing emitters and positions.

Third follow-up (owner: "white drops" beside the meteors): a scratch spawn of `MeteorStorm` showed them to be the grey rock disc
(`solar storm_front00`, the front texture of the two streak primitives) that the pseudo-billboard blend below drew on every streak.
It was weighted by cos^2 of the view/axis angle, so from the battle camera (pitch about 0.9 rad) falling meteors got 60 % disc and the
streak was dimmed to 40 %. The disc is as wide as the whole streak quad (4 units) while the rock head painted into the streak
texture is a quarter of that, so it read as a second, larger white drop on each meteor. The splash primitives are not involved:
the rings (primitive 2) are small white-to-blue flat rings, and the glow blobs (primitive 3) have their source-emitter index set
(2) but the source emitter *disabled*, so they are independent of the rings (they spawn on their own around the storm and are
pulled downward for 0.5 s). The first fix here (show the disc only near end-on) was a guess; the retail rule was then recovered
and replaces it, see "Pseudo-billboard blend" below. By that rule the disc is part of retail's look: at the battle camera it
carries |cos| of about 0.78 of the colour and the streak sin of about 0.62.

## Attractor (movement info slot 4)
`vel += unit(target - pos) * k * dt * 0.033` (in per-tick units; per second `vel += unit(target - pos) * k * dt`),
with `k = Const + WithDist/d + WithDistSquared/d^2`, `d = |target - pos|`, nothing when d = 0. The direction is **normalised**:
a constant k is a constant acceleration of |k| units/s^2 at any distance (an earlier reading used the raw offset, a spring force,
which sent the Star mortar glow off exponentially). The chunk's `PositionInterpolator3Chunk` is the **target point**, not an
acceleration. Its curves are evaluated at the age of the spawn batch every 0.1 s, and the movement runs once more than 0.1 s has
passed, i.e. every 4th tick (dt 0.132). Checked on the running original: Star mortar glow particles gain 2.64 and 3.56 units/s per
step at k -20 and -27, at radii from 3 to 90; the gravity well ring (k +5, radius 10-11, from rest) swings through the centre with
an 8 s period (constant pull: 4 x sqrt(2 x 10.5 / 5) = 8.2 s; a spring would give 2.8 s). Remake: `fx::sim::attraction`.

## Gravity / friction
Gravity: `vel += g * dt * 0.033`. Friction: scales velocity by a factor, zero once speed falls below a threshold.

## Pseudo-billboard
Two `SimpleTexture` entries: side and front (see "Visual refinements" below for how they are blended). Flag clear: a fixed axis from three curves (default (0,1,0) if all zero). Flag set: the axis is the particle's velocity
direction (`vel / 0.033`), (0,1,0) if the velocity is zero.

### Pseudo-billboard blend (side and front texture)
Decoded from the executable's particle draw path (static analysis). A primitive with two `SimpleTexture` entries (side first, front
second, the order of the file) is drawn in two passes, once per texture, each pass using that texture's draw list:
- **Side pass** (a pseudo-billboard or `Flat` primitive): the streak quad as authored (rectangle, size), with the particle's
  colour multiplied by sin(theta). All four channels are scaled, alpha included.
- **Front pass**: a camera-facing square, corners (+-1, +-1) in camera right/up times the size curve (so 2 x size wide; the
  rectangle and any 2D rotation are ignored), with the colour multiplied by |cos(theta)|.
- theta is the angle between the streak axis (the particle's velocity for "use velocity", else the fixed axis) and the line from
  the particle to the camera, both normalised, computed per particle and per frame in the side pass. The front pass reuses the
  value the side pass stored on the particle, so the two passes can differ by a frame. If the axis or the view vector is
  (near) zero, theta stays 0: the streak is drawn unscaled and the front square at full colour.
- The two weights are independent factors, not a cross-fade: at 45 degrees both textures draw at 71 % and, being ONE/ONE
  (additive), simply sum. Looking along the axis only the front square remains; looking from the side only the streak.
- A primitive with a single texture is drawn once, unscaled. A plain billboard (no pseudo-billboard, no flat) with two textures
  has no angle: it is drawn at full colour once for each texture (PROVISIONAL: that path was not read closely).
The nine two-texture primitives in the retail data are all pseudo-billboards (three cannonball sprites, the Gattling bullet, three
lancer sprites, two meteor streaks), so the Flat variant (same weights, flat axis) is not implemented.
Remake: `fx::pseudo_weights` and `render_fx`.


## Still open
Expiration/fade interplay (what keeps a particle without an Expiration chunk alive), the `0x24`-byte batch object
the system creates every 50 ticks, `HitGround`, `Jitter`, `AttractorLine`, and the world-space frame of attractor targets.

## Emitters
* Position/velocity emitter: `vec = normalize(Target - Radius * u) * (Length + e)`, `u` a uniform random point on the
  unit sphere, `e` uniform between 0 and `LengthError` (one-sided; negative errors go below). With Target = 0 the
  direction is uniformly random; with a Target the particles move toward it. (First read as `rand - Target`;
  wrong sign, found from the footage: engine exhaust went forward. The engine mount faces the stern and its
  velocity target is +Y, the shell-smoke position target is behind the shell.)
* Angle emitter: direction in a cone around the axis: polar angle uniform in [min, max], azimuth uniform in
  [0, 2pi]; magnitude `Length + e` as above.
* Random numbers: LCG `x = x * 0x19660d f35f`, float = mantissa bits | 1.0 - 1.0.

## Consequence for movement
The same engine tick (1/30 s) is probably the ship-physics step too, which may fix the provisional x0.1 thrust time
scale in `docs/re/movement.md` (not yet checked).

## Wakes and engine flames (unchecked against play, 2026-11)

Both are attached to a placement on the ship's mesh scene (`WakePlacement`, `EnginePortPlacement`; the node faces astern, yaw pi) and
are fed once per second by a keeper object: the ship's **speed fraction** (0..1, clamped) is sent to the effect as the
EMITTER_RATE_MULTIPLY and SPHERE_VELOCITY_EMITTER_LENGTH_MULTIPLY messages (the engine keeper also multiplies it by 1 minus the
cloaking fraction). The effect is created on the first update with a value above 0 and released when the section it hangs on is
destroyed. PROVISIONAL: the fraction is speed over Full (the original multiplies two physics values not yet named).

**Engine flame** (`NavyEngine_*`, one particle system): 2 particles per tick x the rate multiplier, life 1 s, size 0.4 (Medium) to
1.6 (ExtraHeavy), launched astern at `LengthInterpolator` (4 to 16 units/s) x the velocity multiplier, so the plume length follows
speed. Remake: `combat::engine_rate`, `fx::Fx::vel_scale`. Still provisional: `size_scale` 1.3 (fitted as 2.6 against the reference
footage while the remake drew quads half their size; to be checked again, 1 if the fit was also off).

**Wake** (`Wake_Light/Medium/Heavy`, one Trail primitive): `BackDrift` 0.11 / 0.13 / 0.15, `OutDrift` 0.02 / 0.04 / 0.05,
`InitialWidth` 30 / 40 / 50 (constructor defaults 0.15 / 0.05 / 3). Per engine tick, in world space:
* every 15 ticks a point is laid at the node: edges at the node position +- right x OutDrift x InitialWidth (so 3.2 wide for
  Medium), life 300 ticks. In between, the newest point is rewritten from the node every tick (the trail stays joined to the stern).
* each tick, for every point: life -1; the edges move +-right x OutDrift (so the strip widens 2 x OutDrift per tick) and both move
  astern by BackDrift x the speed multiplier (the multiplier at the time the point was laid); each edge also jitters by
  +-0.07 / +-0.07 / +-0.02. Alpha rises 1/60 per tick for 60 ticks, then falls 1/240 per tick; at multiplier exactly 0 all alphas
  are x0.9 per tick. The oldest point is dropped when its life ends. A multiplier of 0 stops laying points until every old one is
  gone.
* texture offset along the trail scrolls 0.01 per tick (against the flow for `TextureFlowBack`), wrapping at 0.5.
Ships with two `WakePlacement`s (Procyon Cruiser, Destroyer, Destroyer_FastTurn, Dreadnought and its Feather variant; all others have one or none) get one independent trail per placement.
Remake: `wake.rs` (`Trail`, logic tested). Replaces the by-eye wake (distance-sampled points, 14 s life). PROVISIONAL: how the
scroll offset and segment index enter the texture coordinates (the draw code was not found); the effect's draw order and height.

## Damage mesh swap (setup, on destruction)
A swappable damage section whose layer mesh is "<A>_<B>" gets the swap mesh "<A>Damage_<B>" (split at the first '_').
When the section is destroyed the layer's mesh is exchanged for it. Extra Damage_ layers beyond the section count (the
cutter has Damage_Layer7-10) are not referenced by this rule. A section with `swappable=0` in its WOT record keeps its mesh when
destroyed: Station Montgomery's island (a 10 HP section named "undamagable", whose damage mesh is nearly empty), the volcano and
pirate-asteroid rocks, lifeboats, barges and the Amelia escort. Destruction also spawns the section's debrisMeshScene
(remake: see "Section debris").

The exchange is done on the section's own mesh node (the node's alternate mesh replaces the current one); the section's children
(gun mounts and the flag hang on the layer node they sit on in the mesh scene) are not touched by it, and no code that hides them
was found. The damaged meshes carry their own wrecked cannons and mounts (cannon and mount materials appear in 100 of the 168
damaged meshes whose section carries guns), so keeping the real guns would draw them twice. Remake (`damage::swap_meshes`): the
guns of a destroyed section are hidden with its intact mesh, shown again when the section is revived. PROVISIONAL: that retail hides
them (rather than the wrecked mesh simply covering them) is inferred from the meshes. The flag is left as it is: nothing says it
goes with its section (it hangs on the stern layer).

## Ship sinking and final destruction

Retail (headless run, our Navy Cutter sunk by a computer Sloop, frames every ~0.18 s): there is no sinking dive. The hull blows
apart where it is: the class `Explosion Effect Name` (fireballs, white flash, smoke) plays at once, the sections fly off as separate
pieces (planks, the stern with its wings, the masts), each piece bursts in its own fireball within the next ~3 s, then only smoke
remains. The hull itself is not frozen: it keeps drifting on under the computer's helm (see "Death drive" below); the break-up
clip only moves the section meshes.

The timeline is data, in two parts. Each ship's mesh scene carries one clip `ANIMATION00` (2-20 s) that moves the section layers
rigidly (translation up to 17 units, rotation up to 8.5 rad; values are offsets from the rest pose). It starts 0.14 s after the
kill and plays once; the ship is removed 0.14 s + the clip length after the kill (Cutter 3.14 s). Each damage section's WOT association also
carries `destructFx = { effect start end ( a b c ) }`, e.g. the Cutter's bow `Final_Ship_Chunk 2.9 3.0`, stern `1.9 2.0`, upper mast
`0.9 1.0`, mid hulls `none 0 2`. On each tick after the 0.14 s step, a section whose `start` has passed (strictly) is hidden and its effect bursts
(`start` is the clip's end for that piece minus 0.1 s). The three numbers are **where the burst appears**, a point in the section's
own frame read in the order first, third, second (game x, y, z), not a velocity. The `end` is not used. A section is hidden by
not drawing its own mesh: what hangs under its node (a child layer, the falling debris below) still draws. Sections with `none`
and start 0 (the Cutter's mid hulls) are hidden on the first tick after the step; the pieces seen drifting away are the debris
pieces of "Death wipe", not the hull's nodes (#964). At the step every layer of the hull also gets a `Falling_Debris` effect,
attached to it. When more than the clip's length has passed since the step, the object is queued for removal; a scene without an
`ANIMATION00` clip counts as length 0, so it is removed on the first tick after the step, 0.14 s plus one tick after the kill.
No base scene has one (their `ENVIRONMENT` and crane clips play on until removal), nor do the sloops, gunboats, fishing boats, the
weapon barge, the armed asteroids and some lifeboats; a killed base takes this path: its sections go down at once without bursts,
the entries with a start of about zero burst on the next tick, then it goes. Dragons share the manager in the original, but are
never destroyed here (#980). A mast that broke off earlier in the fight keeps
tumbling away for 6+ s: see "Section debris" below.

### Death wipe (0.14 s after the kill)
The wipe is a normal section-lost hit on every section, so it does what losing a section does, for each section that is still
standing: the section-destroyed sound, the mesh swap, and its debris piece if the class gives that section one. It does **not** play
the section's explosion burst (that belongs to a section lost to a hit; the clip's own bursts come later). A section already at 0
does nothing, so a section that dropped its piece mid-fight does not drop a second one. Measured, one staged kill of a Navy
Man-O-War (game time 104.5 s): the five sections with a debris piece are the bow, the rudder piece and the three masts; the bow and
rudder were lost earlier and had dropped theirs, the three masts were still standing and three new pieces appeared one tick after
the wipe; a standing section without a piece (1100 HP, 197 left) gave none. The pieces ended 7.9 to 11.7 s later.
When the dying ship is the player's own flagship the original also speaks the "section lost" lines for each section kind; not built.
Remake: `combat::damage::death_wipe`, called once from `sink_clock` on the first tick past the 0.14 s; it works from each section's damage level
(not yet lost), not from the stored health, which stays as the hull died.

### Death drive (what a dead hull does until it is removed)
Measured on a Navy Cutter (sunk by gunfire and in black holes); the speed and turning caps are unchecked against play, and the choice of throttle and rudder is PROVISIONAL.
1. At the kill the ship leaves its fleet and is computer-run, also when a human steered it. Its captain is not stopped by death: it
   keeps thinking every 0.5 s and steering as in battle (an idle ship with no target explores at full throttle; the Cutter run showed
   throttle 1.0 and a hard rudder from the first think, 0.5 s after the kill).
2. 0.14 s after the kill (the moment the break-apart clip starts) every section is at 0 HP: each is hit for exactly the hit points it
   has left, in one tick (measured on the original: four deaths of a Man-O-War, 404-891 hit points of non-vital sections wiped in
   one 0.033 s tick, five ticks after the last change). See "Death wipe" below for what else that does. The speed and turning loss terms
   (dead share of the sections that carry the flag, capped at 0.9) are therefore both at the cap, so thrust, top speed and rudder
   torque are 0.1 of normal. A dead hull keeps 10 % of its drive; it does not stop.
3. Drift speed = throttle x 0.1 x MaxSpeed x engineer factor, reached through the normal drag law (rate thrust / (mass x
   MaxSpeed)) from the speed at death: a fast hull slows down to it, a hull at rest picks up to it. Cutter: 0.1 x 8.06 x 1.125 =
   0.906 u/s against 0.90 measured; Frigate about 0.65 against 0.1 x 5.83 (the engineer factor there is not closed).
   The yaw is the ordinary turning law with the 0.1 torque (about 3 deg/s on the Cutter).
4. From the destruction start the dying ship collides with nothing (ships, land, rocks); it also ignores the avoider.
5. It is removed when its destruct effects end (the end of the break-apart clip). The roll (about 3.5 deg/s, 7.9 deg at the end) is
   the clip's, not the physics'; it is not modelled by the helm (PROVISIONAL: the clip's root channel is not applied to the ship).

Implementation: `Health.destroyed` is set at once and every consumer keeps reading it (not a target, not alive for victory, rules,
fire, collision). A `Sinking` hull is still integrated by `collision::sail` (speed and heading are kept at the kill; the old stop
is gone), steered by `ship::ai` as a computer ship, and driven with a copy of its health whose sections are all 0 once 0.14 s have
passed (`Sinking::drive_health`; the stored health, crew speech and damage looks are untouched). PROVISIONAL: campaign missions
have no captain loop (`ai` returns early there), so a dead mission ship holds its last throttle, rudder and course.

Implementation (`combat/mod.rs`, `clips.rs`): death marks Health destroyed and reports ShipLost at once, plays the class explosion
and the death sound, then plays the clip on the section mesh nodes (normal and damaged variants) between ticks (`breakup`). The tick
(`sink_clock`) does the step (wipe, `Falling_Debris` on each section's drawn layer node), hides the section meshes and bursts
their effects as above, and at the end removes the presentation and queues the ship itself for removal (it goes at the start of the
next tick; the rules count it as a member of its group until then, #994). The exporter writes
`sections[].destruct` = {fx, start, end, point} (point in game axes, already reordered). Dev kills (K/J, `--script victory|defeat`)
zero the core and go through the same path. PROVISIONAL: the original attaches `Falling_Debris` to every layer of the scene; the
remake to the drawn mesh node of each section (the damaged one of a section lost earlier); the step does not swap the meshes of swappable sections (the original does, by the
wipe); the clip and the removal are timed from 0.14 s after the kill, not from the step's tick (at most one tick apart).

### Break-apart animation clips (mesh scene animations)
`data/animations.json` holds every clip (`tools/export_animations.py`). Values are offsets added to the node's rest position and rest
yaw/pitch/roll; the rotation is rebuilt from the summed angles (yaw about up, then pitch about starboard, then roll about forward).
Every pose of a mesh layer, the clip's included, is placed as its position minus its pivot turned by that rotation: a layer's mesh is
modelled around its pivot, so the layer turns about the point its position names. Norville's windmill: the blades are modelled about
a hub 13.2 units above the layer origin, the layer's rest yaw is -0.57 rad (blades facing out from the tower), and the clip is one
full pitch turn (-2 pi) about that yawed starboard axis every 16.7 s, the hub fixed. Every element is placed this way under its
parent's pose, so whatever hangs under an animated element follows its shift and turn (#964). Remake (`clips::Clip::pose`): a clip
lists, besides the elements it animates, every element above and below them with their rest values (`tools/export_animations.py`), and
a node is posed by how its element moves along that chain; the break-up also carries the hull's guns (on their section's layer) and
flags (on the root) with the clip (`Clip::carry`). 17 ship clips animate the scene's root: the whole hull sinks (Navy Frigate 20.8
units, StarHammer 65) and tilts while its layers break apart. PROVISIONAL: a mesh name used more than once in a scene (the Iron-clad
mines' wheels, Whocaresville, the Procyon base's cranes) is drawn once, posed as the last element of that name; scars and effects
already playing stay where the hull was (they hang on the ship, not on its nodes). No ship clip returns to its start (0 of 41). Other scenes: the animals' swim cycles are rotations of their bones
(whale up to 0.6 rad, manta 1.0, dragon 1.4 plus up to one unit of translation); base windmills (clip `ENVIRONMENT`, also some mine
and shipyard machinery) loop from spawn, one full turn (-2 pi) over 10-16.7 s (`clips::play_loops`); base cranes (`CRANES`, or `CRANES01`-`04` for the dock point of that number) run 10 s from their first frame while a ship sits docked at a matching point and stop on their end pose (`docking::play_cranes`). PROVISIONAL: that docking starts them is the owner's reading (the clips are matched to dock points by name); the exact start/stop moments in the dock routine are not measured. The smoothing value of a key picks the curve
(see "Animal skeletons").

### Animal skeletons (space dragon, whale)
The animals are single skinned meshes. Their mesh file keeps, after each face list, one influence map per bone (a list of
vertex index and weight pairs) and, after the texture table, a bone table: each bone's name and the inverse of its bind pose
as a 4x4 matrix (dragon 32 bones, whale 38 including one `NULL` bone the scene does not name). The mesh scene holds the bone
hierarchy with a rest position and yaw/pitch/roll per bone; a node's rotation is a turn about up (yaw), then about starboard
(pitch), then about forward (roll), which reproduces the stored bind matrices exactly for most dragon bones. The scene's rest
pose differs from the bind pose on the dragon's tail tip and wings (the rest pose is posed). Each animal scene has one clip
(dragon 1.67 s, a wing beat with tail, neck and leg motion and a 0.7-unit bob of the body); its keys start at zero on every
channel, so they are offsets from the rest values: position = rest + offset, and the offset angles are added to the rest yaw,
pitch and roll before the rotation is rebuilt. A channel's curve is picked by its segment's first key: 0 linear, 1 Hermite with the
stored tangents, 2 (nearly every key) Kochanek-Bartels from the key values with its tension/continuity/bias (almost always 0; the
incoming tangent is only the chord, so two-key channels are straight lines). The dragon's clip always loops from a random start
phase at 0.2 x its speed, held between 0.8 and 1.3; the whale's loops at 1 from a random phase but only while it moves (frozen
otherwise). Remake: `tools/skin.py` bakes the skeleton, weights and clip (sampled at 30 per second) into the animal's GLB;
`environment::play_clips` / `clip_rates` play it; a whale's phase is a draw from the battle's stream at its first tick and its clip
runs while its throttle is at least 0.01 (#962). PROVISIONAL: weights are normalised per vertex (stored values are small and do
not sum to one; most vertices have a single bone), at most four kept; the dragon's phase comes from its entity, not a draw; the manta
ray is not exported.

### Ambient effect points on scenery
A mesh scene node can carry a `PlayEffect` attribute; the world object that uses the scene lists it under the node's name with a
descriptor (a label) and an association, and **the association names the effect file the point plays**. All 38 points: fire stacks
(`FireStack`), smoke (`Island_Smoke`, `Crater_Smoke`), the dock buoy light (`bouy`), the lighthouse beam (`Lighthouse`, also on the
shipyard's three towers), the volcano fountains (`volcanoSparks`, on every `Volcano_Effect1-4` and `SmokeNode` spark point) and the
Dolinor fires (`FireOnShip`, not `FireStack`). `VolcanoSmoke` points are a separate attribute with no effect name and play `VolcanoSmoke`.
The point's position is the node's own position in the scene. Each point is exported with its `effect`
(`data/mesh_effects.json`) and placed at spawn by the scenery loader. Not measured: the effects' look against footage.

### Section debris
A section destroyed mid-fight swaps to its damaged mesh and, when its WOT association names a `debrisMeshScene`, drops that piece
(a torn-off mast, the bow, the engine block): the scene holds one `...Damage_LayerN` mesh in the hull's own model space, its node
position being the piece's pivot; `debrisFx` (Falling_Debris: three everlasting smoke systems) trails it. Retail frames show a
torn-off Cutter mast still drifting and turning 6+ s later. Remake (`combat::damage::spawn_debris`, `debris`): the piece starts in
place, keeps the ship's velocity at the moment it broke, sinks at 1.5 units/s, tumbles at 0.25-0.75 rad/s about a random
horizontal axis through its pivot, and is removed after 10 s (all PROVISIONAL: no retail numbers). The exporter writes the meshes
to `models/debris/` and `sections[].debris` = {model, pivot}.

### Section debris: life, motion, fade and end effect (unchecked against play, 2026-11, not yet measured in play)
One piece per destroyed section that names a `debrisMeshScene`, created at the section's node. All draws come from the battle
generator (so they shift later battle rolls, see tick.md), in this order.
- **Life** L = uniform(7.0, 12.5) s (the Ship_Debris WOT's `LifeTimeMin` / `LifeTimeMax`), one draw. The piece is removed at L.
- **Fade and end**: the mesh fades out over the 1.0 s that ends **1.2 s before L** (so it starts fading 2.2 s before L). At 1.2 s before L
  it is hidden, its one-shot attached effect starts and its explosion sound plays once at the section's
  position; the empty object stays until L. Nothing is hurt by it.
- **Velocity** (units per second): a **cloth** section drifts up and sideways, x = u + 0.9, y = u + 0.9, z = 1.1 u - 0.1 (z in
  [-0.1, 1.0)); every **other** material sinks, z = 1.5 u - 1.5 (0 to -1.5), with a horizontal part taken from a vector of the section's
  mesh node turned about the vertical by a uniform angle within +-15 degrees (what that vector is, is not resolved). The speed cap
  of the piece is the length of this velocity. Whether the piece is also thrust-driven (the WOT has Acceleration 3, Mass 20) or coasts
  at this velocity is not resolved.
- **Tumble**: rate 0.2 rad/s; axis = a random unit-ish vector, all three components 2u - 1 for cloth, (0, 2u - 1, 2u - 1) for the others.
- Draw count: non-cloth 5 (life, angle, two axis, sink), cloth 7 (life, three velocity, three axis).
Remake (`combat/damage.rs`): fixed life 10 s, constant fall 1.5, spin 0.25-0.75 rad/s about a horizontal axis, keeps the ship's velocity,
no fade, no end effect or sound, cloth does not rise. Build: medium, `combat/damage.rs` (`spawn_debris`, `debris`) plus a fade on the
piece's material and the effect and sound hooks at the end; the 5 / 7 draws only matter if the remake wants the original's roll order.

### Visual refinements that depart from retail (2026-10, requested by the owner)
- **Damage and debris smoke runs at its authored rate** (the 15 % thinning we had was dropped); the scene-wide budget below keeps a long fight in check.
- **Scene-wide particle budget** (`fx::SCENE_LIVE_BUDGET`, 15,000 live particles): above it every effect emits proportionally less. The worst single sources by authored rate are a Gattling tracer (about 600 live particles per bullet), docking points (2,400 each) and the gravity-charge well (540 at full detail). Not retail; PROVISIONAL size.
- **A debris piece's smoke trail stops after 3 s** (`DEBRIS_SMOKE_TIME`); smoke already out fades on its own.
- **Shell sprites use both of their textures.** A pseudo-billboard effect lists a side texture and a front texture (cannonballs, lancer shots, the Gattling
  tracer, meteors). Retail shows the side streak when seen from the side and a round glow when seen along the shell's flight line, which is what gives
  its shells a 3D feel; we drew only the side texture. The streak and the camera-facing front quad are now drawn together, weighted by sin and |cos| of the angle between
  the view line and the axis (the retail rule, see "Pseudo-billboard blend"). A cannonball is a glowing fireball with a flame tail, not an iron ball.
  To look at every shell type at once: `tools/shot.sh local/x.png --script shells --shot-frame 45 --dist 80 --pitch 89` (also `--yaw`; the log lists the order,
  two rows of up to twelve, left to right).

## Fire (ignite, update, fire-fighting)
- Ignite on a hit: if the bullet's Chance of Fire for the section material is > 0 and a uniform roll is <= it (and an
  extra check passes, unknown), a fire starts on the section with the bullet's Initial Fire Strength.
- Every 6 s: the ship's fire-fighting capacity is spent on the strongest burning fires first, subtracting from their
  intensity; a fire at 0 goes out, and what is left of the capacity moves on to the next strongest.
- Fire-fighting capacity = the sum, over the eight crew posts, of every member's Leadership (rating / 10). Members outside
  the captain and first-mate posts get the same captain/first-mate leadership bonuses as damage control (+0.1 / +0.05
  above a per-ship threshold), each member clamped to 0..1. A gunner, engineer or rigger post with nobody in it counts
  the first-mate post's members instead; other empty posts add nothing. A default Cutter (12 hands rated 1) gets 1.2. Each burning fire then damages its section by its
  intensity (a damage potential with lower = upper = intensity, no criticals), through the ordinary hit routine: on the human
  player's own ships it takes the incoming difficulty factor (Easy × 0.25, Normal × 0.5, Hard × 1), on other ships none (a fire
  has no attacker), and the result is rounded to whole hit points. Measured (2026-11-16, Normal, the player's Man-O-War): a fire
  that burnt 1.0 took nothing, eight times of eight; the stock crew's capacity of 3.5 held every fire at 1-2. Fires on a destroyed
  section die.
  A dead fire stops emitting after 3 s and is removed after 5 more. Burning fires then double in intensity.
- Nebula meteor, lightning and wind hits carry no attacker either, so on the human's own ships they take the difficulty factor like
  fires (Easy × 0.25, Normal × 0.5, Hard × 1) and on other ships none. Unchecked against play, not yet measured.
- Scripted damage ("Damage Group/Unit by X percent", a fraction 0.4-0.6 in missions 1 and 3 and `locusts`). Read from the original's
  code, not yet measured: every section in order takes one hit of round(its current hit points × fraction) through the ordinary
  hit routine (spill into the neighbours of a section left at 0, core bleed through dead vital sections, the human's ships taking
  the difficulty factor and computer ships none, allied ones included, since the hit carries no attacker). The core is never scaled directly, so a
  fraction below 1 leaves it whole and a ship dies only when its vital sections do. Sections are hit in order with their
  hit points re-read each time, so spill from one lowers what the next loses.
- Effect FireOnShip, its rate/length multipliers = intensity / 20 clamped to [0.1, 1].
- Measured (retail saves of our default-crewed Navy Cutter under fire, Easy, 2026-10): fires start at powers of two (1-64
  seen) and untouched ones double exactly every tick (4 -> 64 in four ticks); the strongest fire grew 11.2 -> 273.8 over five
  ticks, which fits 2 x (intensity - c) with c = 1.36 per tick (another fire lost 1.1 in one tick), against 1.2 from the
  crew rule above. Fires kill: that Cutter burnt to 0 HP on every section. A section can carry several fires at once
  (five on one section in one save).
- Remake (`combat::damage::fire_fighting`): the crew rule above, with the same crew slots as damage control (every ship its
  own crew: bought or generic, empty slots rating-1 hands at 0.1, leadership bonuses as in crew.md). As in retail, a section can carry several fires. Not retail: a fire's intensity stops at the largest finite number,
  so one doubling under a floor for over 12 minutes stays a number.
  Each burn goes through the one hit routine (`combat::shells::apply_hit`, #950): it spills when it leaves its section at 0, and a
  burn that would take a section under the script floor is dropped whole (#982; read, not yet checked in play). The tick does not
  look at what its burns did: a fire goes out only when the crew brings it to exactly 0 or its section is at 0. Under a floor no section
  reaches 0, so a fire whose burn is dropped burns on and doubles (less what the crew fights each tick); ignition is blocked only at a
  floor of 1.0, so fires still start under a partial one. Once the floor is lifted, or lowered far enough for the burn to fit above it,
  the next burn lands with the whole built-up intensity (difficulty-scaled), and if it takes the section to 0 the 0.4 spill runs from it.

## Black holes (Vortex primitive, spawn, point update; Trail)
Terrain_BlackHole_* WOTs name a render mesh, a radius, `Magnitude` (the pull, below), an ambient sound and a
`VortexEffectName` (BlackHoleRibbons_*). That effect = six ordinary particle systems (the vertical beams, glow, black
core: run by fx/) plus a `Vortex` primitive, implemented in `game/src/blackhole.rs`:
* Per 30 Hz tick a point spawns with probability SPAWN_PROBABILITY (detail clamp = 1) at a random angle, START_RADIUS from
  the centre, CENTER_Z_OFFSET below it. Each point owns a Wake_Hole Trail effect.
* Point tick: angle step += ANGLE_DELTA_CHANGE; radius -= RADIUS_DELTA; angle += step; xy = centre + r(cos, sin);
  dropping speed += Z_DELTA_DELTA_ADD x 0.001 (the load scales it) and the point sinks by the running sum, so z falls
  cubically (~50 units in a Small hole's life). Below KILL_RADIUS the point dies and its trail vanishes at once.
* Trail frame: forward = back toward the previous position; up = (toward centre xy, f x HIGHT_POINT + UP_CHANGE) with
  f = 1 - min(depth below centre, UP_CHANGE)/UP_CHANGE; right = forward x up.
* Trail segment every 15 ticks, life 300 ticks. Edges start at pos +- right*OutDrift*InitialWidth, then each tick move
  +-right*OutDrift and both +forward*BackDrift, plus per-edge random jitter (+-0.07, +-0.07, +-0.02). Alpha rises 1/60 per
  tick for 60 ticks, then falls 1/240 per tick. A trail is drawn only with more than two segments.
* Pull: the WOT CUSTOMINFO `Magnitude` is 9000 / 15000 / 25000 for Small / Med / Big (radius R = 145 / 260 / 625). Measured
  on the Small hole (Zemyatin Anomaly skirmishes, 2026-10; Navy Cutter twice, Frigate, Man-O-War; ship positions and speeds
  logged every engine tick of ~0.033 s):
  - **Law.** The hole accelerates a ship by a(d) = A × min((R − d) / D, 1) at distance d from the centre, for R/4 < d ≤ R;
    nothing outside the radius (a Cutter at 2.6 radii and a Man-O-War at 1.4 radii for 6 minutes did not move) and nothing
    inside R/4. The ramp D fits 36-38 units, about R/4 (the remake uses D = R/4). The pull points at the centre turned about
    15° to one side (clockwise seen from above): sideways / inward = 0.27 in every log, whatever the ship's heading.
  - **Ships under way too (measured 2026-11-16).** The pull acts on every ship, moving or not. A Cutter at Ahead Full, on a
    straight course that would have passed 80 units from the centre, was pushed toward the centre at 2.1-2.4 units/s once
    inside ~117 units (the same A / k as a resting Cutter's fall), crept at one tick's worth of pull further out (0.05 units/s
    at 132 units), and was destroyed at 36 units still under way. An earlier Man-O-War driven from 48 to 17 units seemed
    unaffected because its pull (about 1 units/s²) stays below the break-free threshold: it only adds a creep of 0.033 units/s
    to the ship's own 4.7.
  - **Weak pull only creeps.** The pull drives a velocity of its own beside the engine's, and speeds under 0.1 of it are snapped
    back to zero every tick, so a weak pull is cancelled each tick and the ship only creeps in at one tick's worth of it, about a × 0.033 units/s: Cutter 0.091 units/s at 23 units
    inside the edge, Frigate 0.040 and Man-O-War 0.033 at full depth (the Man-O-War the same at 105 and 48 units).
  - **Breaking free.** A ship that breaks free of the snap falls freely: its velocity follows v' = a − k v with the hull's
    own rate k = MaxThrust / (MaxSpeed × Mass) (Cutter 1.862/s), so it settles at A / k (Cutter 2.42 units/s, measured
    within 0.05 units over a 37 s fall). Inside R/4 the pull stops and the speed decays at the same rate. The break comes
    from the snap: one tick of pull must reach 0.1 units/s, a ≥ 0.1 / 0.033 ≈ 3.0 units/s² (both Cutter runs broke free ~21 s
    after stopping 122.5 units out, at 120.5 units where a ≈ 2.9-3.0 units/s²; a Frigate (a ≤ 1.26) resting 45 s and a
    Man-O-War (a ≤ 1.04) resting 200 s never did).
  - **Class.** Full-depth pull A: Cutter 4.50, Frigate 1.21-1.26, Man-O-War 0.99-1.04 units/s². The original's hull factor
    (read from its code, #643) is A = Magnitude × min(0.31546 × Y / Mass, 0.0005), Y the collision box's forward extent
    (MaxExtents.y: 6.5, 8.5, 14), applied in the hull's horizontal plane. It gives 4.50 (capped), 1.21 and 0.99 with no fitted
    number. So no hull is pulled harder than 0.0005 × Magnitude: 4.5, 7.5 and 12.5 units/s² on the Small, Medium and Big holes,
    and the cap binds for light hulls. That Y is MaxExtents.y is an inference from the three classes (PROVISIONAL). The earlier
    fit (1330 × full box length / Mass) matched the three classes but pulled light hulls far too hard.
  - **Kill.** A ship, under way or not, is destroyed the first tick it is at or inside R/4 (the pull ends at 36.5 ± 0.5); the
    measured lag of about 1.1 s (Cutter at 35.3 units, Frigate at 32.4) is the destruction sequence that follows, not a delay
    in the rule. The hull then breaks up where it is (the distances logged earlier, 33.6 and ~21 units, were where the wreck
    stopped).
  - **The rule (#961; unchecked against play).** Each tick, before ships and rocks take their own movement
    step, the hole walks every object in the world and acts on visible ships (hidden ones are skipped), rocks and torpedoes;
    nothing else (mines, ordinary shells, whales and dragons are untouched). It does not look at friend or foe, nor at whether
    a ship is under way, docked, sinking, towed or pinned. With d the 3-D distance to the centre: beyond R nothing; for
    R/4 < d < R a force Magnitude x min((1 - d/R) / 0.25, 1) (full inside 0.75 R, linear to 0 at R) along the unit vector to
    the centre turned 15 degrees about the vertical axis (clockwise seen from above, the same side for every object; the
    vertical part is lost in the horizontal projection below). At d ≤ R/4 (exactly a quarter for every hole) there is no pull:
    a ship's core hit points go to 0 that tick and every tick it stays inside (the destruction itself begins only once), the
    hole's owner the killer; a rock takes exactly all its hit points and is destroyed; a torpedo is not harmed. A destroyed
    ship stays in the world through its whole explosion clip and is removed the tick after, so a sinking hull keeps being
    pulled until then.
  - **The field routine** (shared with etherium currents and gravity charge wells, docs/re/nebula-landmark.md and
    docs/re/gunnery.md): the force is cut to its part in the hull's horizontal plane, scaled by a per-class response g and
    divided by mass. Ships (and whales and dragons, which no field touches) g = min(0.31546 x bow, 0.0005 x mass), so the
    acceleration is |F| x min(0.31546 x bow / mass, 0.0005) (the Class law above); torpedoes 0.6; rocks 0.1 with the rock's
    own definition mass (huge 60000, large 40000, medium 20000, small 10000, dark matter 20000), so a rock accelerates at most
    |F| x 0.1 / mass. The acceleration a feeds the object's field velocity v, separate from its engine velocity: per tick of
    dt = 1/30 s, v gains dt x (a - k v), the object moves dt x v, and a field speed under 0.1 is zeroed (k the hull's MaxThrust /
    (MaxSpeed x Mass)). A not-movable object (the rules' Set Movable off) gathers the force and steps the velocity
    but its position writes are dropped: a pinned ship below 3.0 units/s² is snapped to 0 every tick, above it the stored
    velocity carries it off the moment it is freed. A tow link only moves positions and never changes the pull.
  - Destruction by the hole credits no kill: the Game Summary showed the computer with 0 Ships Sunk, and our Damage Taken only
    counted the earlier gunfire. The original names the hole's owner as the killer; holes have no owner here.
  - Remake: the law is `blackhole::Pull` (`force`, `at`, `core`), the hull term `blackhole::hull_factor`; `field::forces`
    applies the hole, the current and the well and kills in the core, `field::integrate` runs the field velocity
    (`field::FieldVelocity`). A rock destroyed in the core sends `Destroyed` with the hole as the killer, so no player is
    credited. PROVISIONAL: a rock's drag rate k is not read (the remake uses 1/s, `field::ROCK_RATE`); no retail field gives a
    rock more than 0.4 units/s², far under the snap, so it never keeps a velocity. PROVISIONAL too: hidden rocks are left
    alone (as by collisions); hulls the helm does not steer (pinned, docked) take no yaw push from a current; a torpedo's field
    move is not swept for hits. The Star mortar blast pushes through the same routine in
    the original (12000 x the hull term for up to ~2.7 s; not built here). The vortex's KILL_RADIUS only ends its ribbon
    points. Computer captains keep out of the radius (movement.md).
  - Missions 4 and 11 strand ships at a hole's rim with 'Set Group/Unit Movable' FALSE until the player comes to tow them.
    Pinned, they stay put but are pulled (and a pinned ship in the core dies). The light `_Feather` hulls they use (Mass
    2000-4000) feel the capped pull. Mission 11's SS Harvester (Mass 2000, 11.6 units inside a Small hole's rim) gets 1.44
    units/s² there, under the 3.0 line, so it stores no pull speed (a retail save, 26 s in) and creeps when released.
    Mission 4's St. Christopher (Tender Feather, Mass 4000, MaxExtents.y 11, 8.9 units inside a Medium hole's rim) gets about
    1 units/s², creeps at about 0.034 units/s once released and breaks free about 26 units deep, roughly 280 s later; the core
    follows about 9 s after. A tow does not stop a falling ship (`docs/re/collision.md` "Tow constraint"), so the player must
    link the tow before the break-free. Unchecked in play: the tender's creep speed just after release.
* Unknown: strip UV mapping/blend (ours: additive, v = 0.5 per segment), the funnel mesh
  (not drawn: the reference video shows only the glow, beams and ribbons).

## Plank sprites (Splintering_Wood, Boarding_Fight)
These effects' particles carry a 2D rectangle but no size entry (planks 2x20 up to 6x20, boarding sprites 2x11). With no size curve the
size is 0.08 ("Particle quad"), so a 2x20 plank is 0.16 x 1.6 units (the remake's earlier guess, the rectangle x 0.1 at half size, gave
0.2 x 2.0).

## Keys-only rate curves (decoded)
A particle-rate curve flagged `UseValuesAtKeysOnly` (exported as `keys_only`) is not a per-tick rate: it returns its value only on the tick
where the sample time enters a new key interval (the first tick counts as entering key 0, a loop wrap back to key 0 counts), else 0. A one-key
curve is therefore a single burst at spawn. The flag is on the docking-point lights, damage smoke, volcano and island smoke, debris, splinters,
Gattling and carronade impacts and others. Docking lights are discrete flares (life 1 s, 8 directions, 1-4 flares per key, keys 0.5 s apart,
looping every 2 s, strobing inward); damage smoke puffs once at creation and every 3 s (Heavy 4 per 20 s, Light 5 per 25 s, Medium and
Destroyed 3 per 15 s), each living 10 s. Once a curve's repeats are used up, time carries on from the loop's end rather than restarting at
its start. Remake: `fx::Curve` (`keys_only`, `key_index`, `looped`), `PrimState::last_key`. PROVISIONAL: the blue docking dots stay alive while
the marker exists in the original (ours expire after the 20 s fallback life).

## Particle spin (Rotate2DChunk) - PROVISIONAL
`Rotate2DChunk` holds one curve, `RotationInterpolatorChunk`, on the energy net's flight, Arcturian fire, star mortar and volcano impacts, rock
chunks, the last ship chunks and the smokestack smoke. Its shapes read as a turn rate in degrees per second of the particle's age, not an angle:
Arcturian fire starts at 600 and eases to 0 over 0.3 s, rock chunks and smoke hold 10-50, and the energy net's two crossed streaks hold +200 and
-150 (a static angle would leave the net a single still streak, as #709 reports). The remake turns each quad in its own plane by the curve's
integral over the particle's age (`fx::Prim::spin`, `Curve::integral`). Not read: the sense of the turn, any start angle, and whether a loop on
this curve repeats.

## Strands to the previous particle (RenderToPrevParticleChunk) - PROVISIONAL
`RenderToPrevParticleChunk` with `PointToPrev` (only on `EnergyNetOnSail`) draws each particle as a band from the particle spawned before it
to itself, `size` wide and facing the camera; the first particle draws nothing (`fx::Prim::to_prev`). `EnergyNetOnSail` spawns 100 particles a
tick for its first 0.1 s on random vertices of the mesh it is given and pulses their size and colour once a second for 40 loops (about 40 s in a
42 s primitive), so the strands form a flickering net. The remake plays it on an energy-net hit, on the hull, with the vertices of the single cloth section whose box centre is
nearest the hit (`combat::shells::net_on_sails`), including a sail that is already destroyed (the leftover cloth mesh still takes
the strands). A hull hit also uses the nearest cloth section. No net is drawn only when the ship has no cloth section. The net's
speed effect still applies. A particle whose looped fade or size ends within its primitive's duration lives until it does. Not
read: whether the original spawns one net per hit, the band's exact width and the strand order.

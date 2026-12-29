# Ship movement: what the original original does (own-words notes)

Source: observed behaviour of the original game and its retail data files, described in our own words. Only the numbers and relationships below are used.

## Ship physics data
`ShipPhysics` reads, in order: CenterOfMass, Mass, MaxThrust, MaxSpeed, RotationalFriction, MaxAngularAcceleration
(matches `Ship_Navy_Cutter.wot` lines 323-328).

## Verified in the code (turning)
Angular state: ω (rate), α (acceleration). Each frame, with speed v = |velocity|, vmax = WOT MaxSpeed:
1. α = −rudder-term + bias, where the rudder term is `(1 − r) · (1 − 1/(0.1·v + 1)) · input · (other field) · (cached field)`.
   Torque grows with speed (zero at rest). The field meanings of `input`, `r`, the two others are NOT verified;
   the game assumes input = steering in [−1, 1], r = 0, cached = MaxAngularAcceleration.
2. Speed bands: v > 0.67·vmax → α × 1/3; v < 0.33·vmax → α × 5/3; otherwise × 1.
3. Quadratic rotational drag: α −= sign(ω) · ω² · RotationalFriction.
4. α clamped to ±60. Then ω += α·dt; heading += ω·dt.
Consequence for the cutter (full rudder) at the measured order speeds: about 12.8°/s at both Slow and Full; measured 13.6°/s (below).

## Linear motion
- Drag is linear (not quadratic) with rate `(MaxThrust/Mass)/MaxSpeed`; terminal speed = throttle × current max speed.
- Lateral/vertical velocity is damped separately (not measured): the ship's own velocity is split
  along its forward, starboard and up axes. Each tick the starboard part is reduced by 0.5 of itself and the up part by 0.3 of
  itself (an acceleration of -0.5 x part / tick length, resp. -0.3 x, added to the thrust and the forward drag); a part slower than
  0.01 units/s is left alone (the forward drag has the same 0.01 dead zone). Pushes from collisions, fields and currents are a
  separate velocity and are not damped by this. Not built here: a ship's velocity here always lies along its heading, so the only
  sideways part this would act on is the skid while turning (about speed x turn rate x tick length, ~0.05 units/s at 5 units/s
  and 0.3 rad/s), too small to matter yet.

## Measured on the running original (Navy Cutter, skirmish, no crew)
Sampled ~60 times a second from the running retail game (Steam/Proton) while issuing each order; the game itself updates
about every 0.034 s. Values are the cutter's; a Man-O-War checks them on a second class (below), the other classes are
assumed to scale the same way (PROVISIONAL). A Man-O-War run (2026-10) agrees: its approach after a click and "+" fits 4.687 = 1.125 x MaxSpeed (Emergency) with time constant 5.54 s
(WOT MaxSpeed x Mass / MaxThrust = 5.556), and All Stop snaps to 0 the tick its speed would fall below 1.0, as on the cutter.
A move click from All Stop with no key pressed runs the cutter at its Ahead Full (4.531).
- **Order speeds:** All Stop 0, Ahead Slow 2.266, Ahead Full 4.531, Emergency Speed 9.062 units/s, i.e. ½ / 1 / 2 × Full,
  and Full = 0.5625 × WOT MaxSpeed (Emergency = 1.125 × MaxSpeed). Emergency held its speed for the 15 s it was used.
- **Crew raise top speed and turning:** engineers scale Full, the helmsman scales rudder torque; see [crew.md](crew.md).
- **Time scale:** every order change approaches the new speed exponentially with time constant 0.53 s, matching the unscaled
  WOT rate above (0.537 s for the cutter). All Stop uses the same curve.
- **Coming to rest:** when the braking speed would drop through 1.0 it becomes 0 in one tick (1.05 → 0). Full to rest takes
  about 0.83 s. Whether a slow push (collision, tow) is also snapped is not observed; the remake snaps only braking.
- **Turning:** full rudder gives a steady 13.6°/s at both Slow and Full (turning circle about 19 units across at Full, 9.5 at
  Slow). The turn formula above predicts 12.8°/s; the measured rate needs its torque × 1.125 (the same factor as Emergency
  speed; its source is not identified, but it holds on two classes and three speeds, see the table). A click inside the
  turning circle makes the ship circle it, as in the remake.
- **Full-rudder turn rate, formula with torque × 1.125 vs measured** (Diablo Strait skirmish, no crew, steady state):

  | Ship | Order | Speed | Predicted | Measured |
  |---|---|---|---|---|
  | Cutter | Ahead Full | 4.525 | 13.62°/s | 13.62°/s |
  | Cutter | Emergency | 9.056 | 9.71°/s | 9.71°/s |
  | Man-O-War | Ahead Full | 2.341 | 4.16°/s | 4.16°/s |
  | Man-O-War | Emergency | 4.684 | 3.11°/s | 3.11°/s |

  Emergency turns slower because its speed falls in the top band (α × 1/3). The Man-O-War's Ahead Full is 2.341 (0.5625 ×
  MaxSpeed = 2.344), Emergency 4.684 (1.125 × MaxSpeed = 4.687).
- **Banking:** the hull rolls into the turn (starboard up in a port turn) up to 0.25 rad (14.3°) at 0.06 rad/s (about 4 s to full
  lean), holds it while the rudder is over and levels at the same rate. While a ship steers for a clicked point straight ahead
  its heading weaves: cutter ±2.2° (roll ±3.5°) with a 3.8 s period, Man-O-War ±0.45° with an 11.6 s period. Once it has
  passed its point and holds a course, the heading is dead steady on both (no weave in 30+ s). PROVISIONAL reading: the weave
  is the course controller hunting for the point, not a straight-course wobble. At Emergency Speed there is no roll; a stopped ship levels out (from play, PROVISIONAL). Remake: roll target = 0.25 × rudder, rate-limited, none at Emergency Speed or Stop; the weave comes from the held rudder (see "Computer helm").

## Other constants
0.33 / 1.0 / 5/3 / 1/3 (speed bands), 60.0 (α clamp), 0.1 (rudder-speed constant), 0.5 and 0.3 (lateral terms); 0.25 is the
measured bank limit above.

## Damage → movement (verified, ship update, counter)
- Damage sections carry four flags at.. (vitalToShip, vitalToMaxVelocity, vitalToManeuverability, vitalToMission); HP int at.
- Every frame: physics = min(destroyed / total vitalToMaxVelocity sections, 0.9); = same for vitalToManeuverability.
   is one of the four "(1 − x)" factors on max speed/thrust; is the `r` in the rudder term (1 − r) (read at).
  Player speech fires when the sail loss crosses 25/50/75/100%.
- The top-speed product and the thrust share one factor Q = (1 − sail loss) × (1 − energy-net loss) × (1 − nebula depth) × (1 − 0.6 × cloak level) ×
  script percentage × engineer factor (not measured as a whole). The two terms once listed as unknown are
  therefore known: the energy-net loss is 1 − the product of (1 − strength) over the ship's nets, the cloak term is 0.6 × the cloak level (0 uncloaked,
  ramping to 1 over the cloak time, so a fully cloaked ship has 0.4 of its speed), the script percentage is the clamped 0..1 value set by the
  mission action 'Set Ship Top Speed Percentage' (default 1), and the engineer factor is the crew rating factor (crew.md). The helm's turn
  multiplier is the navigator factor, applied to the rudder torque only. The 1.125 that appears in full speed (0.5 × 1.125) and in turning is
  the same crew factor for a ship with no crew: an empty post is filled by a rating-1 hand, 1.075 + 0.05 = 1.125. The drag rate is fixed from
  the hull (max thrust / mass / max speed) and is not scaled by Q, so Q changes the terminal speed and the acceleration, not the time constant.
  Remake: `Ship::max_speed` multiplies the same terms; the cloak term is stored in the net slot (`cloak.rs`), so a ship that is both cloaked and
  netted does not multiply both (PROVISIONAL: whether that state is reachable was not checked).

## Plane modes and which objects are free in 3-D (unchecked against play, 2026-11; not measured)
- A ship's physics has a restricted-plane switch, on by default. While on: the vertical part of the thrust direction is dropped before it is
  normalised, the vertical velocity is dropped before drag is built, the vertical damping term is zero, and after the step the height is forced
  to the plane height (0). Every ship therefore sails exactly in the plane. The switch is cleared only in the constructors of torpedoes, whales and
  dragons, which move freely in 3-D. Nothing clears it for a ship at run time. The remake's ships are planar everywhere (same); whales move by
  this physics free in height (`environment::swim`, #962); torpedoes and dragons are not moved by it here.
- A second switch, rotate-only, is set by the dock routine only while it turns a ship in place toward its return point (state 6 in
  docking-and-orders.md) and cleared in every other dock state; in the dock glide it removes the forward motion and leaves the turn.
  Remake: `docking.rs` `glide(.., turn_only, ..)`.

## Shell and beam steps (unchecked against play, 2026-11; not measured)
- A shell is launched along its forward axis at the launch speed. Each tick: vertical acceleration −= gravity; position += velocity × dt using the
  velocity from before the tick; then velocity += (accumulated outside accelerations + gravity) × dt and the accumulators clear. The shell's pose
  (looking along its velocity, vertical up axis, or the x axis when nearly vertical) is updated only while its speed is at least 0.01 units/s; a
  slower shell stays where it is but still accelerates. Normal shells never get that slow. Remake: `combat/shells.rs` integrates every tick with no
  dead zone (no effect on any normal shot).
- Black holes and other force fields reach shells only through the outside-acceleration accumulator; see effects.md (black holes) for which kinds a hole pulls.
- Laser-type bullets (their own physics class) move a straight line: position += speed × forward × dt, with no gravity, drag or speed bound; their
  speed is the length of the displacement they were given. Which bullet types use it was not found (the retail bullets read so far use the
  shell step). The remake has no such shot type.

## Core damage (verified, hit handler, core routine, sum)
- After a hit is applied, if the hit section is vital-to-ship and at 0 HP (the killing hit and every later hit on it), the core loses
  a fresh roll of the bullet's damage for that material x (sum of `vitalSectionCoreDamagePercent` over ALL destroyed vital sections) x 0.01,
  clamped at 0. There is no lump sum on destruction, so keep shooting a dead vital section to finish the ship (rounding unknown).
- Section damage roll = round(uniform(lo, hi)). Damage-smoke level from remaining HP fraction: >75% none,
  50-75 Light, 25-50 Medium, 0-25 Heavy, 0 Destroyed: identical to the remake's thresholds.

## One hit routine for ships, islands and dragons (#950; unchecked against play)
- Three kinds of object hold damage sections: ships, islands (every base, volcano and armed asteroid) and dragons. Plain rocks, whales,
  mines and shells keep their own simple hit points. Islands take their sections and core from their class files (the retail `Base_*`,
  `Island_Volcano_*` and `Asteroid_*_Armed` objects): the large armed asteroid has core 185 and its one section vital to survival, the
  small one core 50 and a vital section, the medium ones core 75 and no vital section; no base or volcano section is vital, and several
  of them have no authored core value at all (the exported number is meaningless and never matters, below).
- Every hit on any of them runs the same steps; only the crew's speech depends on the kind. (1) The difficulty factor, by owners only
  (below, "Player vs computer damage factor"): a shot carries its gun's owner, a base's guns their base's owner, with no exception for
  bases. (2) The section roll and the spill (collision.md), each section at most once per hit; a section at 0 takes nothing more; the
  script floor holds; criticals as below. A section that reaches 0 loses the guns mounted on it (gun kills) and, on an island, the dock
  points on it. (3) Core bleed through dead vital sections, so a kind without a vital section never bleeds. (4) The destroyed check
  when the core is 0: with a vital section the destruction sequence starts (the one ships use: every section to 0 after 0.14 s,
  breakup, removal, a kill counted by object kind); without one the object is only marked dead (out of target scans, nothing shown).
  Ignition follows, and only ships burn.
- What reaches it: shells, torpedoes and mines (no side test; only mines glance off allied objects) and lob blasts reach all three
  kinds; rams reach ships and dragons (land only pushes); nebula lightning, meteors, wind, fire and the black hole reach ships only; the
  rules' `Damage Group/Unit by X percent` and `Destroy Group/Unit` (core to 0, then the destroyed check) reach all three. No retail
  script aims the two rules at an island or a dragon.
- So a large or small armed asteroid breaks up and leaves once its vital section and its core are gone; bases, volcanoes and the
  medium asteroids never die as a whole, their parts fall one by one with their guns and docks.
- Remake (#950 step 1; PROVISIONAL, read and not measured): islands take every hit through the ships' routine (`combat::shells::apply_hit`: the factor by owners in
  `combat::difficulty`, spill, core bleed clamped at 0, no ignition roll) from shells (any side's, an island's own shots exempt for their
  first second as a ship's), lob blasts (one walk over ships then islands, each in creation order) and the rules' Damage and Destroy;
  `combat::deaths` runs the destroyed check on islands at a core of exactly 0 (a meaningless negative exported core never reaches it): a
  vital section starts the ships' breakup (`Sinking`) and a kill counted as `stats::Kind::Island`; none marks it dead (its guns stop,
  rules see it dead and remember it as a sunk ship, still drawn, its parts still stop shots). An island a rule has hidden takes no hit.
  #950 step 2: a dragon carries the sections and core of its class `Animal_SpaceDragon` (one Dragon Scale section of 500, core 0) and
  takes shells (found on its sphere, PROVISIONAL), lob blasts (walked with the islands, in creation order) and the rules' Damage
  through the same routine; no dragon belongs to a human player in retail, so only the shot's owner gives a factor. The destroyed check
  exempts it: at 0 it stays in the world, a target, and flees (docs/re/dragons.md); the rules' Destroy does nothing to it.
  #950 step 3, the ship-side rows: each spill level rolls afresh on the neighbour's own material, 0.4 of the roll per level, rounded to
  whole hit points (PROVISIONAL: the rounding, and the core bleed of a spilled vital section taking that share rather than another
  roll); the script floor drops a section's share, or a core bleed, whole when it would cross the floor (it no longer clamps), and
  fires go through the same routine (`combat::damage::fires`: a burn that would cross the floor does nothing and the fire burns on and
  doubles, so it lands whole once the floor lifts (or drops low enough for it), #982, read, not yet checked in play; a section burnt to 0 spills); a section with a critical list rolls (1 - E) x the bullet's chance for its material, E the struck ship's engineer factor
  (crew.md; islands and dragons 0), or takes a critical when it reaches 0, one system picked uniformly from the list
  (`HitOutcome::criticals`, which nothing in play reads yet); the destroyed check (`combat::deaths`) skips a ship under a floor (left at core 0, it dies at its first hit after the floor goes, `HeldAtZero`) and only
  marks dead a ship class with no vital section; the rules' Destroy on a ship sets its core to 0 and leaves the rest to that check (the
  destruction sequence, lifeboats included; no kill credited). Not yet: rams on dragons. Unchecked: the factor on base hits and the armed asteroid sinking are the two
  checks planned in play.

## Player vs computer damage factor (measured, retail headless skirmishes 2026-10-16, Easy re-measured 2026-10-29)
- 1-vs-1 skirmishes on The Diablo Strait (Navy Man-O-War vs one computer Pirate Barque or Carrack), one per difficulty
  level, section HP logged at 20 Hz on both ships. Drops match the bullet table scaled by side and the Single Player
  Difficulty Level (the retail default is Normal):

  | Difficulty | player shells on computer ships | computer shells on the player's |
  |---|---|---|
  | Easy | x 3 (gattling on cloth, table 5-7, dropped 15-20 seventeen times; medium cannon on cloth, table 14-15, dropped 43-44 four times; medium on reinforced, table 20-30, dropped 60 and 70) | x 0.25 (wood 3-13) |
  | Normal | x 2 (medium cannon on cloth, table 14-15, dropped 28-29 five times; heavy on reinforced 72-89) | x 0.5 (gattling on wood, table 4-7, dropped 2 or 3) |
  | Hard | x 1 (cloth 5-7 / 14-19, reinforced 28, 43) | x 1 (cannon on wood 30-48, cloth 15) |
- The scaling applies before rounding (Normal gattling drops of 2 and 3 come about 1:2, as round(0.5 x roll) gives).
- Easy out is x 3, not the inverse of x 0.25 in: the seventeen gattling drops on sails spread 15-20 (x 3 gives 15-21,
  x 4 would give 20-28). The earlier two Easy drops of 155 and 156 on reinforced wood fit two medium cannon hits landing in the same 50 ms sample.
- PROVISIONAL: computer-vs-computer and allied hits are not measured (the engine uses 1.0).
- Our base's guns on a computer ship hit at x 1 on Normal, not x 2: a Minelayer sunk by our Navy base alone (Border Dispute) lost
  43-54 (heavy) and 38 (medium) per cannon or mortar round on wood, 36-38 / 23-29 on reinforced wood, each one round at the table's
  value; x 2 would be 80-120. That base belongs to the map's own base player, not to the human's player (#950), so by owners it takes
  no factor: there is no exception for bases. The engine gives a base's shells its owner's factor (a human-owned base's x 2 on Normal).
  PROVISIONAL: a hostile base's guns on the player's ships keep the incoming factor (not measured).
  Whether the core bleed roll is scaled too is not measured (the engine scales it).
- Volcano meteors (The Diablo Strait) hit every section of a ship at once for 10-20 each; they are not shells.
- Damage control mends hulls only through engineers and sails through riggers (refit-resupply.md 3.4).

## Unchecked against play: difficulty switch, hulls with no vital section, last-hit clocks (2026-11, not yet measured in play)

- **The difficulty factor is skipped in networked games.** Every hit through the shared hit routine is scaled by the table above unless a
  game-setup flag is set; the flag is the networked-game flag (the same flag decides whether the mission rules run inside the world
  step; the reading of it as "multiplayer" is inferred from that use). Easy: x 0.25 when the struck ship's owner is the local player,
  else x 3 when the attacker is the local player; Normal: x 0.5 / x 2; Hard and any other level: none. A hit with no attacker
  (scripted hits, fires) never counts as the local player's, so it is scaled only when the victim is the local player's ship. The factor
  multiplies the whole damage table (low, high, spill values) before any roll.
  Remake (#692, 2026-11-28): one rule for every damage path, `combat/difficulty.rs` (shells, beams, blasts, fires, rams, strikes, the
  rules' Damage Group/Unit), on ships and islands alike (#950): by owner, not by alliance. The victim decides first (a human player's
  ship or island: incoming factor), else the attacker (a human player's ship or base: outgoing), else x 1; so an allied computer fleet hits and is hit at x 1, as in the
  original. "The local player" reads as "a human player" (`commands::Players`); with one human they are the same ship. A match with
  more than one human player takes no factor at all, following the original's networked rule (PROVISIONAL: until networked play
  exists, more than one human is the only kind of networked match). The level is battle setup: the command log's header records it and
  a replay plays at it, whatever the local option (`commands::RecordedLevel`).
- **A hull with no vital section is never sunk by damage.** After every hit, if the ship is not already dying and its core hit
  points are exactly 0: it counts the sections that are vital to the ship (alive or dead). One or more: the death sequence starts.
  None: the ship goes to an inert "disabled" state that nothing ever leaves (dragons are exempt even from that and just stay as
  they are). The core only falls through dead vital sections, so this needs a class with core 0 and no vital section. In the shipped
  classes none exists (22 have no vital section: bases, volcano islands, lifeboats; none has core 0), so it is unreachable in
  vanilla; a lifeboat hull can never be sunk by damage. Remake `combat/mod.rs` (`deaths`, #950): a ship class with no vital section
  is only marked dead at core 0 (out of the target scans, still drawn); in vanilla only a rule's Destroy can bring one there. A
  lifeboat still sinks and leaves (a boat the black hole swallows), and the black hole's core kills under a script floor too, as
  before (PROVISIONAL: neither path is read).
- **Last-hit clocks.** The damage keeper of each ship keeps ten clocks, one per hit kind, set to the game time at the ship's creation and
  again on every hit of that kind: 0 ram, 2 scripted percentage hit, 3 fire, 4 mortar blast, 5 shell, 6 lightning, 7 rock, 8 wind,
  9 meteor (1 is never passed). Only the ram clock is read anywhere found: ram damage is routed only when more than 3.5 s have passed
  on it, so a ship cannot be rammed for damage in its first 3.5 s. The other clocks have no reader. A lightning hit on the fleet's
  primary ship makes the crew speak (the lightning remark). Remake: the ram cooldown is `RAM_COOLDOWN` in `collision.rs`; the other
  clocks need nothing built. Whether the remake's ram clock also starts at the ship's creation is not checked.

### Provisional destroyed-section collision fix

Iron War's Navy torpedo boats have only 50 core HP, but their non-vital sail could continue intercepting shells after reaching zero HP: projectile collision used the original triangles regardless of section damage. The remake now skips destroyed non-vital sections for ship projectile collision, while retaining destroyed vital hull sections for the verified core-damage rule above. A clicked aim point inside a destroyed non-vital section's bounds falls back to the hull centre unless it also lies in vital-section bounds. Neither HP nor weapon damage was changed.

This is a provisional workaround, not recovered retail damaged-mesh collision: surviving spars/non-vital wreckage also become transparent to projectiles, and mouse picking still uses the original silhouette. Regression tests cover sail pass-through, retained vital collisions and aim fallback; tests and Iron War runtime acceptance are left to the owner.

## Critical hits (verified, section damage)
- Each hit on a section with a non-empty `criticals` list rolls once against the bullet's per-material `Chance of Critical Damage`;
  destroying the section always yields one. The system is picked uniformly from that section's list and its hit count increments.
- Hit counts are only read by the debug overlay; the gameplay effect is crew speech for the player's ship on section
  loss (by system type). No physics/gun effect found. Remake (#950): the roll and the pick are in the one hit routine
  (`combat::shells::apply_hit`, with the engineers' factor, crew.md); the counters and the overlay are not built.
  Speech (player's ship, section destroyed, once per list entry): Power Transformer Engines -> engine_hit (ENGINEER07/07B, whose subtitles speak of the engine transformers), Engines ->
  thrusters_hit (ENGINEER09, whose subtitle speaks of the thrusters; the subtitles settle the pairing, #913), both 50 %, Power
  Transformer Guns -> weapons_destroyed (50 %), Rudder Linkage -> rudder_destroyed, Munnitions -> ammo_hit; the other tags are
  silent. Cloth sections: destroyed -> sails_destroyed, hit -> sails_damaged; crossing 50 % HP on another section -> firstmate07,
  destroying one -> firstmate08. Every event has a 15 s minimum interval (weapons_destroyed 3-10 s, all_weapons_destroyed 40 s).
  Remake: `crew.rs` speaks the five mapped tags from the exported `criticals` list; engine_hit, thrusters_hit, weapons_destroyed and fire_weapon play with
  chance 0.5 (rolled once the 15 s interval allows); the firstmate lines are not modelled (PROVISIONAL).

## Path end behaviour (partial)
Ship path following defaults to "stop at end" (= 1, throttle clamp 0..1). Its state
(1 steer, 2 turn, 3 arrive) goes to 3 near the path end, where throttle ramps down, and it is 0 once the path is exhausted. So a retail
ship brakes to a halt at the last point of a `to end` path instead of sailing on.

Follow-up (waypoint test = clamped linear interpolation):
- Throttle starts at the current speed fraction (|v| / max speed, 0..1). Heading error to the current point above pi/16 → turn state:
  throttle held at that fraction, at least 0.1. Otherwise full throttle (1.0) while the path runs.
- "Arrive" (state 3) is entered when the distance to the last point is <= the stopping-distance helper, or the path is done.
   builds `0.5·f·t²` style terms that cancel (result ~0 up to float rounding), so in practice arrive starts only when the path ends.
  In arrive the throttle ramps 1.0 → 0.1 between 2R and R from the last point while the path is live, and is 0 once it is done; then clamped 0..1.
- The last point of a `to end` path counts as reached inside 2·R (R = the ship's collision-sphere radius, `sphere.radius` in ship.json:
  Navy Cutter 12, Navy Sloop 8.75, Man-O-War 17); every other point is taken by the crossing test ("Path following" below).
- Remake: scripted and mission-AI ships on a `to end` path (not looping) take the throttle rule from `ship::path_end`: aligned within
  pi/16 of the current point, full throttle; turned further off, the current speed fraction held (floor 0.1). The arrive ramp (1.0 at 2R
  falling to 0.1 at R) is built, but the stopping-distance helper returns its cancelling result (zero), so arrive starts only when the
  path ends: the last point is taken inside 2R (`class.sphere.1`) and the throttle goes to 0 (All Stop, the existing drag brakes the
  ship). Not built: any brake on computer-captain explore and attack courses (they are not `to end` paths: the attack routines carry
  their own measured throttle). A finished remake chase stops the same way (not retail-derived). The human's own move orders still
  coast on (`ship.rs`); the command ship is halted during the opening briefing (`briefing.rs`).

## Path following (#979; unchecked against play)
For a path of two points or more the follower tests only its current point, once per think:
- **Every point but the last of a `to end` path, the first included**: reached once the ship is on the far side of the line through the
  point across the path. At the first and the last point that line is perpendicular to the path's leg there; at a middle point it is the
  corner's bisector. The distance to the point does not matter. Loop, teleport-loop and back-and-forth paths take their last point this
  way too. It is the test the belt rocks use (docs/re/asteroids.md "Belt motion in detail").
- **The last point of a `to end` path**: reached within 2·R of it (R the collision-sphere radius, above).
- A reached point moves the follower on to the next; at the end of a `to end` path it stops advancing (the throttle: "Path end behaviour").
  With Find Closest Point off the follower starts at the first point.
- So a ship that starts just past its path's first point (mission 4's opening: the player's sloop 7.8 units beyond the first point of
  "player start path", facing along the first leg) takes it at once and sails on, with no circle back to touch it.
- Not covered: a path of a single point is reached by distance (the remake: within 3 units, PROVISIONAL; the original adds a 10° bearing
  check under a follower option not traced), and the throttle near and after the last point.
- Remake: one follower (`ship::reached`) for every ship course (script paths, the human's courses, fleet moves, the captains' explore
  courses) and for dragons (#951). PROVISIONAL exception: a computer captain's own courses (attack, explore) keep the earlier take (each point but
  the last within 3 s of travel, the last within 3 units), because the broadside circle measured on the original ("Computer captains")
  was matched with it (Carrack 45-50 units round an idle Cutter) and grows to 70-110 under the crossing test; the attack routine's courses are to be re-read with
  the follower. Dragons halt at their goal, so a point also counts within their arrival radius 2, and the last of a path to its end within
  3 (PROVISIONAL: 2R, about 50 for a dragon, would stop it that far short). Each course the remake gives is a path: a course started past its first point (Find Closest
  Point) tests its start point as a middle point. It runs every tick rather than once per think (PROVISIONAL; the crossing test does
  not depend on when it is asked). The collision avoider's detour is no path point: the avoider ends it itself (below).

## Computer captains (measured, 2026-10)
Headless retail skirmishes, one computer ship against our idle or fleeing Navy Cutter / Man-O-War, every ship logged at ~30 Hz.
- **Crew:** computer skirmish ships run in at exactly 1.267 × Emergency Speed (Carrack 8.71, Barque 11.08 units/s). A save of
  the battle explains it: the Carrack's engineer and navigator factors are 1.425, our uncrewed Cutter's 1.125, and
  1.425 / 1.125 = 1.267 ([crew.md](crew.md#saved-crew-factors)). A patrolling Assault Cutter sailed at 8.56 (0.98 × Emergency).
- **Approach:** at that crewed Emergency Speed, aiming off the bow toward a tangent of the circle it will fly (we sat 17° off its
  bow at 330 units, 48° at 100, 66° at 60).
- **Circling:** from ~48-64 units it turns onto a circle around the target and holds it, the target on one beam (±90°, the side it
  approached on: port in two runs, starboard in one). Carrack 54 units (Man-O-War target; 36-70 spread while the target moved),
  Barque 55.7 (51-58) around an idle Cutter, turning a steady 8°/s; an Assault Cutter ~95 (60-120, with a Barque); a Procyon
  Minelayer a perfect 109-113 for 10 minutes; a Procyon Frigate kept us on its beam (55-125°) on a fixed 6°/s turn while we moved,
  so its distance swung 43-131. Radii do not follow a gun range (Barque and Minelayer both carry the 110-range medium cannon). Speed while circling: 0.66 (Carrack 5.74) and 0.74 (Barque
  8.2) of the run-in speed. A Carrack around an idle Cutter (Zemyatin, Easy, saved three times while circling): circle centred on
  us, radius 50 → 46 → 45 over two minutes, us at 89-90° on its port beam, 6.47 units/s, 8.23°/s.
- **What makes the circle (save + observation):** the circling ship runs a broadside routine (saved side flag "attack right" =
  false for the port-beam Carrack). Each tick it lays a short path from itself to a point R beside the target (the line of sight
  turned 90° toward the chosen beam, R units out from the target) and on to a point R beyond the target, R being the mean of one
  range value over the ship's guns. Steering for a point that far out (R ≫ the circle) pulls the ship inward until it turns as
  hard as it can, so it ends on a circle about its own tightest turn at that speed, centred on the target; the radius then
  drifts slowly. The approach bearings above fit it: R = d × tan(bearing off the bow) gives 101, 111 and 135 units. The saved
  random attack distance (Carrack 247.7, unchanged across the three saves) is not the radius.
- **Circling speed:** the path's saved minimum throttle × the crewed top speed: Carrack 0.745 × 8.71 = 6.49, measured 6.47; the
  Carrack and Barque ratios above (0.66, 0.74) lie in the saves' 0.65-0.75 range.
- **Computer turn rate:** the circling Carrack's 8.23°/s at 6.47 needs rudder torque × 1.605 on top of the uncrewed formula,
  more than its navigator factor alone gives (× 1.267 relative to ours: 7.33°/s). The original's rules explain it (below,
  "Computer helm"): the computer's helm boosts rudder torque while the course point is more than 11.25° off the bow.
- **Assault Cutter (Zemyatin, idle Cutter target):** it did not circle: it swung back and forth across our bow at 6.3 units/s
  between 66 and 117 units for 90 s (turn reversing every ~10-20 s), then closed at Emergency and rammed our Cutter, which sank
  (the save's frontal-attack routine holds a move-away vector and timer). PROVISIONAL reading: frontal attack.
- **Hazards:** with our ship inside a black hole's radius, a Carrack circled at a steady 157-165 units from the hole's centre
  (radius 145) for 13 minutes instead of closing.
- **Storms:** on Red Rover (solar-storm nebulae) idle ships of ours lost 5,400-6,300 hull points that no player was credited with, and a
  circling Carrack broke off at Emergency Speed shortly before; the save's avoid list names nebulae. PROVISIONAL reading: the
  storm drifted over the idle ship and the computer captain kept out of it. Confirmed from the map data: Red Rover's script sends the group holding the storm round a looped route at 10 units/s (a rule at world start), and Storm Front's does the same; the group's name differs from the nebula's, so it is the group's member (the nebula's object) that ties them.
- **Boarding:** Barques (Red Rover, two runs) boarded and captured a Man-O-War that was manoeuvring and being fired at (though rarely
  hit): after circling at ~60 units they dropped to ~3.5 units/s and made grapple passes to 12-18 units, broke away at speed to 40-110
  units, and came back; on the third pass in one run they held 12 units for ~12 s (grappled, winched) and the ship was taken within
  ~3 minutes. A Barque circling an idle Cutter for 200 s and Carracks circling an idle Man-O-War for 2 minutes made no passes.
  The rule (harpoons fired at random once the target is in a harpoon's arc and reach, boarding at random once grappled):
  [boarding.md](boarding.md) §5.
- **Target choice:** a computer ship takes the nearest hostile object within its scan range as its target, and chooses again
  every 6 s (keeping a farther target until then) or at once when the target is gone. It circles and fires at that target, so
  in a fleet battle each computer ship goes for whichever of our ships is nearest (the full rule, unchecked against play, is below).
  Checked in a fleet battle (Zemyatin, our Man-O-War + Cutter vs a computer Assault Cutter + Barque, six saves over 28 s): both
  computer ships took our Cutter, the nearer of our two ships by 45 units, from 2.8 s on and kept it; no spreading over targets.
  Remake:
  `ship::TargetSlot` (steering and fire).
- **One target slot per ship** (PROVISIONAL: read in the original's captain logic by procyon-re, `evidence/ai-captain/`, not yet
  watched in play). Every ship, a human's command ship included, has one slot: a target, an aim point in the target's frame, and a
  flag "the captain may replace it".
  - The captain's own pick sets the flag; it is chosen again every 6 s with a fresh aim point (the section nearest our ship), the
    same target or not. An order clears the flag and is kept until the target is lost. The writers are an attack click, fleet
    attack (it copies the command ship's slot, aim point included, into each secondary's), the rules' attack, ram, grapple, board
    and dock actions, and the dock, tow, board and grapple orders. The last writer wins; there is no ranking.
  - The slot empties when the target turns friendly (a capture counts only when the new owner is allied to us), sinks, is destroyed
    or leaves the world, and on Stop. Losing sight of it, cease fire, rejoining formation, a move order and the end of an attack
    routine leave it. After a move order the ship goes back to its target when the path ends.
  - Asteroids never go into the slot: the asteroid routine aims at them on its own.
  - A human's secondaries pick targets as computer captains do (default stance, nearest hostile visible ship or dragon in scan
    range against the nearest hostile base, then a fleet mate's target), but never explore or go to repair on their own.
  - Promotion touches neither ship's slot: the old command ship keeps its click (still ordered) and fights it as a computer
    captain; the new one keeps its own target.
  - Remake: `ship::TargetSlot`; every ship but a human's command ship fires at its slot's target (`combat::gunnery`), a human's
    secondaries and allied computer fleets included. PROVISIONAL (#369): asteroids clicked by hand still use the command ship's
    slot, and the dock, tow, grapple and board orders do not write a command ship's slot.
- **Nothing in sight: map exploration.** Retail saves give every computer ship an explore-map routine with a quadrant index 0-3
  (random per ship). Observed: a Carrack on the Diablo Strait (half-size 1625) ran from (322, -1127) on course (0.27, 0.96) for
  200 s, straight at the (+x, +y) quadrant centre (812, 812) (bearing (0.245, 0.97)); an Assault Cutter on the Zemyatin Anomaly
  (half-size 1250, sight 400) shuttled at Emergency between the two upper quadrant centres (±625, 625), turning ~220 units short of
  each. Other ships came straight at us from 740-1900 units (a Barque, a Procyon Minelayer), so some captains know where the enemy is
  or head for it; what decides that is unknown.
- **Why some ships head straight for us (save, 2026-10-17):** on Border Dispute a computer Procyon Minelayer's saved target is
  the Navy base (Base_Grant, ~2000 units away, far beyond its 562.5 scan range) from the first second of the battle and still
  60 s later. So with a hostile base on the map the computer goes for the base (which sits near our start) instead of
  exploring; on maps without bases it explores. Whether that is "nearest hostile base regardless of range" or a map/player
  setting: checked on the other retail runs (2026-10): Diablo Strait and Zemyatin have no bases and the computer ships explored quadrant centres (Carrack to (812, 812), Assault Cutter between the upper centres), while on Red Rover (bases at both ends) a pirate Carrack started at the far end, ran straight south past our idle Man-O-War and on toward the Navy base (it was already ~200 units off its straight line at 62 s, likely island/ship avoidance). So the rule reads "base on the map: go for it, else explore" on all four maps seen; which base it picks with several hostile ones is not separated (every run had one hostile base). The skirmish map's bases belong to non-playable players named "navybase" / "procbase";
  the Navy base fired on the Procyon ship (r5) and not on our idle Cutter. Remake: a skirmish base fights for the side whose fleet
  type is its own, fires on ships of other sides and is a target for them ([skirmish-setup.md](skirmish-setup.md#bases)); the
  captain's choice between ships and bases is below.
- **Scan range = WOT sight × the lookout post's factor:** the Minelayer (sight 500, empty lookout) saves 562.5 = 500 × 1.125; the
  Carrack (lookout rated 7) 712.5 = 500 × 1.425 (crew factors: [crew.md](crew.md#saved-crew-factors)).
- **Other routines in the save** (per computer ship): target selection with an attack timer; a simple attack routine with a random
  attack distance (about 100-250 units) and attack side; broadside / frontal (with a move-away vector and timer) / rear attack
  routines; dock (5 s dock time), board (with a grapple flag), tow, lay-mines (lay 10 s, pause 20 s; [gunnery.md](gunnery.md#mine-laying)) and fire-on-asteroids routines;
  collision avoidance against ships, asteroids, black holes, torpedoes, mines, dragons, islands and nebulae; waypoint following with
  a random minimum throttle 0.65-0.75; a scan range = WOT sight × the crew factor.
- **Fire:** see [gunnery.md](gunnery.md) (computer guns fire without clicks; the human command ship's do not).
- Remake: see "Computer captains: decisions and attack" below (unchecked against play).
- **Helm (decoded):** the waypoint steering puts the rudder hard over when the heading error to the current point exceeds 20°
  and proportionally (error / 20°) inside it; a path point counts as reached within 2 × the ship's radius. Remake: `ship::HELM_FULL`
  for every ship.
- **Turning at speed (measured, Navy Cutter, no crew):** full rudder 13.6°/s at Ahead Full (4.53) and 9.70°/s at Emergency
  (9.06); speed does not drop in the turn. Our turn formula with its torque / 3 band above 0.67 × MaxSpeed predicts 9.70°/s, so
  the band holds. The computer's circling turn rates then need rudder torque × 1.72 (Barque) and × 1.87 (Carrack) under campaign-save
  navigator factors (1.31, 1.37) squared; the same-ship save above gives 1.605 = 1.267². Explained by the computer helm's torque
boost (below), not by the crew.

## Computer helm (unchecked against play, 2026-10-31)
- **Rudder:** the same law for the computer and the human: rudder = heading error to the course point / 20°, capped at full,
  no dead band. The computer sets it at each think (every 0.5 s) and holds it between thinks (16 steps); a ship steering for
  a clicked point does the same. The hold keeps such a ship hunting around the line to its point: the law alone lets the heading error
  die away, with the hold the swing stays (a Cutter's ±2° on a 3.8 s period; a Man-O-War's period comes out 11.4 s against 11.6 s
  measured). Remake: `ship::Helm`, one phase for every ship; a ship with no course re-arms it so a new course acts on the next step.
  Unchecked: how long a fresh player order waits for its first think, and the roll amplitude of the weave.
- **Torque boost (computer only):** while the error is at least 11.25°, the ship's maximum angular acceleration is raised by
  1 + 3 × (error − 11.25°) / (180° − 11.25°): × 1.16 at 20°, × 1.33 at 30°, × 1.6 at 45°, × 2.4 at 90°, × 4 at 180°. A human's
  command ship on an ordinary move order never gets it; its secondaries, computer-captained, do. So a circling computer ship turns
  faster than its crew factor says: the Carrack's 8.23°/s at a steady error of about 25° (× 1.25).
- **Crew:** the navigator factor scales the rudder once, linearly, for every ship ([crew.md](crew.md)); computer ships use their
  navigator factor as is (from their crew and arms record, [crew.md](crew.md)), not squared.
- **Throttle:** the boost step also asks for a low throttle (0.2 down to 0.1 with the error), but the ship's minimum throttle
  (0.65-0.75) overrides it. Computer ships get no order multiplier: speed = throttle × engineer factor × MaxSpeed.
- The yaw "bias" term of the turn physics is an accumulator for impacts (cleared every tick), not steering.
- Remake: `ship::helm_step` with `ai` for every ship that is not the human's (`collision::sail`). Simulated circles round an
  idle Cutter: Carrack 43-48 units (retail 45-50), Barque 53-58 (retail 51-58).

## Land ahead: computer ships slow and steer away (Border Dispute, 2026-10-31)
Position logs (about 30 Hz) of computer ships crossing Border Dispute's islands, checked against the islands' collision meshes as placed by the
importer: a Procyon Minelayer (7.5 units/s) and a Procyon Frigate (6.6) on their run-in to the Navy base, and a 12-ship, 27-minute recording.
- **Cruise:** a computer ship holds a constant bearing at its run-in speed. It does not route round islands in advance: it passed one island
  27 units off at full speed (the line cleared it) and slowed only for islands the line would touch.
- **Slowing:** with land on its line the speed falls with the centre-to-coast distance, Frigate: 5.7 units/s at 47 units, 3.6 at 21, 1.6 at 5 (0.86, 0.55,
  0.24 of cruise); the slowest any ship went was 1.3 units/s. It never stopped. Fit used by the remake: 0.2 + 0.8 x distance / 60, floor 0.2.
- **Steering:** the course turns away gradually (the Frigate: -50 to -137 degrees over about 15 s, left of the island), the hull runs 3-25 units from the
  coast (it scrapes at 3-9: the hull is about 6 wide), and the speed climbs back to cruise within a few units of clearance, while the island is still
  alongside. Then the original bearing is resumed. With its target hidden behind an island the Frigate crept round the coast at 25-30 units and
  re-aimed when the target came into view again.
- **After the island:** the speed settles at the path's minimum throttle (0.65 x 6.6 = 4.3 units/s for the Frigate; the saves hold 0.65-0.75).
- **Stops are not avoidance:** the 10-27 second stops of Navy computer ships at the map-centre island (Torpedo boats about 12 s, Fast Frigates 23-27 s,
  then a 180-degree turn) are the end of a patrol leg: those ships shuttle between the Procyon base standoff and the map centre.
- **Open:** concave coasts; why the Frigate looped (radius about 38-55) 120-250 units from our idle ship instead of circling it; the patrol legs.
- Remake: the collision avoider below (`collision/avoid.rs`) does all of this; no route planning round islands for computer captains.

## Collision avoidance (unchecked against play, 2026-10-31)
Static analysis of the original's AI, written as rules; it explains the island behaviour above with the same mechanism for ships.
- **One avoider for every computer-captained ship:** every AI-steered ship (attacks, ram, board, tow, dock, formation, explore) runs the same
  local avoider while it follows its course. The avoider runs only while the computer controls the ship: a ship whose captain is the human
  (each human's command ship only; a human's secondaries have computer captains, [fleet-controls.md](fleet-controls.md)) skips it on
  every routine except a dock order and a scripted path, so a move order the human clicks is sailed in straight lines into ships, rocks
  and land alike (unchecked against play, 2026-11-20). There is no route planner: a course is a list of points, and only the avoider bends it.
- **Obstacles:** ships, asteroids, black holes, torpedoes, mines, dragons, islands and nebulae (not currents, guns, shells or whales). Every ship counts,
  whatever its side or owner; only a lifeboat ignores other lifeboats. Friendly mines are skipped.
- **When:** twice a second per ship, spread over 0.05 s steps.
- **Looking ahead:** along the ship's present heading at its present speed for 10 s (less when the next course point is closer), one test per hull length
  of travel, starting at the present position (time 0, then one step, two steps, ...). Other ships are carried along their own heading at their own
  speed. Islands and bases are tested with the same box tree as the contact test ([collision.md](collision.md)): yes or no, each mesh layer in its
  own pose, the first layer that reports contact deciding; an object without a tree is tested against its single bounding box. Triangles are never
  used. So the avoider sees land at a pose only where the collision pass would also report contact and push the ship out, and the time-0 sample is
  clear unless the ship is in contact. The first sample with any contact decides, and of several obstacles there the nearest counts. One island
  object is one obstacle, whatever its layers. (Static reading, 2026-11-27; an earlier note here said triangles, which was wrong.)
- **Braking:** the throttle is capped from 0.1 to 1.0 as the gap grows from the ship's radius r to 4r. For land the gap is the distance along the
  course to the contact; for anything else it is the distance between the two spheres.
- **Turning away:** the present heading is turned in steps of the hull's angular width (2 x atan(half width / length)), up to half a circle each way;
  the smallest turn whose 10 s look-ahead is clear wins, a tie goes away from the destination. The ship sails to a point max(4r, look distance)
  ahead on that heading, then on to its course point. The detour is dropped once the straight line to the course point is clear for 17.5 s.
- **Right of way:** after the same obstacle six thinks in a row (about 3 s), each side's priority is its speed, plus 50 for a moving human-captained ship
  (a human's command ship, not its secondaries); anything that is not a ship has 0. If the obstacle's priority is at least the ship's
  own, the ship stops for 4 s, again while it persists. So computer ships, a human's secondaries included, give way to a human's moving
  command ship, the slower of two computer ships stops, and a moving ship never stops for land. A ship at exactly zero speed has priority 0, the same as land, so one at rest facing land stops and waits 4 s, again and again.
- **Inside a black hole or nebula:** straight out to 2r beyond its rim. **Wedged** (unchecked against play): when the same obstacle has been
  found on more than ten thinks in a row (about 5.5 s), the ship overlaps its bounding sphere (gap under 1 unit) and it barely moves, the
  avoider drops the detour and turns the ship in place toward the side of the smaller clear turn (a tie, or no clear side: the original's sign
  convention). "Barely moves" is the ship's last position change, squared, below 0.01 (under 0.1 units), whichever write came last in the
  tick: its own move, a push out of land, or the drift update at the start of a physics step (normally zero). It is not a speed test. The turn
  runs at a fixed sqrt(MaxAngularAcceleration / RotationalFriction) / 3 rad/s (a Carrack 5.7°/s), whatever the speed, rudder, crew or
  damage; meanwhile nothing else moves the ship (no nudge, no reverse) and its speed and throttle are kept, so the look-ahead still sweeps
  10 s x that speed along the turning bow. It ends only on the first think where a condition fails, nothing else (no timer, no full-turn
  limit, no teleport): a bow turned clear of the land releases it, and so does a push-out over 0.1 units, since the collision pass still runs
  on a wedged ship. The wedged test does not check which obstacle it met and leaves the same-obstacle count alone (only the normal path
  changes it), so a ship released while the count is still 11 or more is wedged again on its next think when it meets the same land and
  barely moves. Retail saves never caught a ship in it: a last resort, since a moving ship's look-ahead keeps it off land. At a standstill
  the look-ahead covers only obstacles the ship already touches. (Static reading, 2026-11-27.) Checked in play (2026-11-28, two computer
  ships wedged in a ring of rocks on a small island): a Carrack, its last position change under 0.1 for about 6 s, turned in place at a
  constant 5.66 deg/s with its position frozen and its speed (1.7 u/s) kept, passed headings that looked open, and was released after
  30.6 s and 173 deg, with no push-out over 0.1 while turning (the largest 0.055); the next tick it sailed off at its kept speed, and it
  was wedged again 10 s later. A Barque turning the other way (4.69 deg/s) was released on its next think after 2.5 deg. A ship pushed
  back 0.3-0.6 units every tick never counts as wedged: the same Barque ground against rocks at full speed for 150 s. So grinding on
  land, wedged or not, is the original's behaviour; not checked: whether the remake's look-ahead comes clear at the same heading.
- Fits play: computer ships keep clear of each other (both sides steer) but meet the human's command ship, which does not steer for them, and stop in
  front of it while it moves.
- Remake: `collision/avoid.rs`, run from `collision::sail` for every ship but a `commands::Commander` (every computer-captained ship) and for a
  `Commander` on its dock routine; it sets `Ship::avoid` (the speed fraction `ship::step` multiplies in) and puts the detour point in front of the course. PROVISIONAL (not ported yet):
  mines, torpedoes, dragons, black holes and nebulae as obstacles (black holes and storms are left to `ship::flee`), the sight-range limit.
  `collision::sail` records each ship's last position change for the wedged test. PROVISIONAL: the layer range the land test walks (all of an
  island's layers is inferred, not read). Before 2026-11-27 the remake's look-ahead tested islands by their triangles while the contact pass used
  the tree; where the two disagree (Island_Mega_05's shore on Border Dispute: the triangles reach past the tree) a computer Frigate saw land on
  every think, nothing pushed it, and it turned in place for the rest of the battle.

## Computer ships and a hostile base (Border Dispute, 2026-10-27; re-read 2026-10-31)

Footage and position logs of a 27-minute Border Dispute battle (us plus three Navy computer fleets against one Procyon computer fleet,
12 ships, Easy). The position log keeps a sunk ship's last position, so only each track up to its sinking counts (an earlier reading
took two sunk ships for parked ones). All the Navy computer ships sailed straight at the Procyon base from the first second. The
Torpedo boats then patrolled 340-405 units off the base centre (median ~375) at 7-11 units/s for over 20 minutes. The Frigate and
the Fast Frigates closed to 124-173 units, about their mean gun range (162-165), stayed inside 300 units for 1-4 minutes at a time
and sank there. The Procyon ships went to the middle of the map and to the front of their own base, not at our base.
Unchecked against play (below): against a base the attack range is the guns' mean long range, so a Navy Frigate (161.7) works at
124-173 units; there is no separate standoff.

Turning (same log, `COMPUTER_TURN`): re-running each steady turn through our turn model gives a torque factor of about 2.0 for an
uncrewed Submersible (11 turns) and 0.9-1.1 for crewed Fast Frigates (15 turns), 2.3 for a crewed Minelayer, 1.5-3.8 for a crewed
Frigate; Torpedo boats slow and weave in turns and do not fit. Crewed ships do not turn harder than uncrewed ones, so the
factor-squared reading above is not supported; the computer helm's torque boost ("Computer helm") explains the extra turning.
Run-in slow-down: four run-ins slowed 48-64 units from their target whatever the class (Carrack 48, Barque 49 and 60, Minelayer
64), i.e. 0.32-0.59 of the gun reach. Unchecked against play: the throttle drops to the ship's minimum whenever its next course point is
more than 11.25° off the bow, which the broadside aim point is once the ship nears its target.

## Computer captains: decisions and attack (unchecked against play, 2026-10-31)
Static analysis of the original's captain AI, written as rules. Nothing in it depends on the difficulty setting.
- **When a captain thinks (measured, 2026-11-16):** once 0.5 s has passed since its last think. With the 0.033 s step that is every
  16th step, 0.528 s (five ships, 85 thinks each, all 0.528 s). The clock restarts at each think, so no remainder carries over.
  A new captain first waits 0.05 s × (its spawn number mod 10), one count for all sides, and thinks one full period after that
  wait; between thinks a ship keeps the course, speed order and target of its last think. Guns decide every step.
- **What to do, in order:** with at least two damage sections at or below half their hit points, dock for repair
  ([docking-and-orders.md](docking-and-orders.md)); else choose a target and attack it; with no target, explore (Aggressive ships, which
  every skirmish computer ship is) or stop and hold. There is no fleeing or retreat.
- **Target:** kept for 6 s, then chosen again (at once when it sinks or turns friendly); a held target is followed anywhere. An Aggressive
  captain takes the nearer of the nearest hostile ship in its scan range and the nearest hostile base (within scan range on a map
  whose campaign flag `IsCampaign` is set, at any range otherwise). The scan is the ship's own (#954): its scan range only, no fleet
  mate's, by surface distance (centre distance less both bounding radii) at most the range, no nebula or other line test, skipping
  what a rule hid and a ship fully cloaked from its side ([visibility.md](visibility.md) §4). Failing both it adopts the held target of
  the first ship of its own player's fleet whose held target is hostile to that ship (any distance), dropped when it is friendly or
  sinking; holding nothing still, it walks the other players in index order and, for each one mutually allied with its player that
  has such a ship, adopts that target the same way: the walk does not stop, so the last such player's target is kept. Other stances only
  answer ships that target them. The 6 s re-choice applies only while the ship's "AI can override" flag is set (nearly all ships in
  the retail saved games have it). Remake (PROVISIONAL, read, not observed): one captain (`ship::ai`) runs skirmish and mission ships. The
  flag belongs to the target: the captain's own pick can be overridden, a target an order names (Attack, help-attack, Board, Grapple,
  Dock, Tow, the script's attack, ram, dock, tow, board and grapple actions, a chosen repair dock) cannot and is kept until lost.
  Aggressive takes the nearest hostile ship or dragon in scan range, else a base as above, else a friend's target, else explores (an
  order on a target that is gone or not hostile counts as none, and an ended path or a stopped ship's leftover points as no path), and
  with no working gun rams; Persistent, Defensive and Neutral only answer an attacker: a visible hostile in scan range that holds the
  ship as its current target (no shot needed; volcanoes, ground lobs and mines never count). A ship scans again only with no target,
  or every 6 s while its target can be overridden, and keeps its old target when that scan finds nothing. Defensive and Neutral stop
  with no target unless on a course or in formation, and a Dummy does nothing. A Persistent ship on a path fires from it and holds
  position when it ends. A player's Attack or "fire when possible" makes a ship Aggressive; a ship nothing gives a stance is
  Aggressive, and a stance name the parser does not know is a state of its own that picks nothing but obeys orders and paths. Every
  ship of the human's fleet but the one the human steers is captained, never explores and never docks on its own. Exploring draws its
  quarter point from the battle's seeded generator. Only NO PLAYER is no one (every player's ally), and a lifeboat is everyone's friend whoever owns it (#940); a volcano aims at
  every ship with no relation test.
  Cutscenes redirect only the human's input.
- **One order per ship (#288):** a ship holds a single current order (none, attack, follow a path, dock, board, tow, grapple, ram,
  move, ...); a player's command, a rule action and the computer captain each push a new one, which ends the old one: there is no
  precedence list. With no order a computer-run ship's captain chooses what to do. Remake (`helm::Order`, step 2b): moves, script paths,
  follow and attack/ram orders share the slot, so a script's attack order ends a path the ship was on (a loop no longer restarts) and a
  player's move ends a script's order. PROVISIONAL: a second attack order on an attacking ship adds its group (and a ram keeps ramming), as
  before; the original's names one target group. A hold ends only a move, course or follow order. The human's course for their command
  ship is an order too (step 2c). One helm system (`helm::steer`) turns the order, or with none the computer captain's choice at its
  think, into the course, heading goal, engine order and throttle. The captain's chooser only fills an empty order (step 2e): a ship
  on a script's path keeps to it whatever it holds as a target, and fires at that target from the path; it no longer breaks off to
  chase. A path to its end ends its order at the last point (PROVISIONAL: read as the end of the follow-path routine), and the chooser
  has the ship again at its next think. An attack or ram order's routine is the chooser's attack. The dock, tow, grapple and board
  orders share the slot too (step 2d): starting the routine pushes its order, the routine's end ends it, and a new order ends the
  routine the next time it runs. A dock not yet reached frees its point; a docked ship (or one leaving) releases its point and any
  link to the dockee and sails clear of the dockee on the new order (`Clear`: no collision with it until clear, at most 10 s;
  PROVISIONAL, not observed in the original: a repair not yet landed is lost). A rule's Clear leaves these four orders (PROVISIONAL). A tow
  approach ends with no link, and a grapple order before it fires. A board order lasts as long as the fight it ordered; a new order
  leaves the fight running, as Stop does. A computer captain's own fight (its grapple-and-board) comes with no order, and a fight holds
  the ship whatever its order. A computer ship's repair dock is its captain's choice, so it fills only an empty order: a ship under a
  script's order does not break off to repair. Enter's plotted course (no click) leaves a dock, tow, grapple or board order, as before.
  The routines and rules that steer outside the helm system (the dock, tow and grapple routines; the rules' teleport, opening NIS, Clear
  and abandon) write the course, heading goal, engine order and throttle only through the helm's movement interface (`helm::sail`,
  `steer_to`, `halt`, `stop`, ...), where and when they ran before (step 2f; no change in behaviour). Outside the helm only the player's
  commands, 'Set Group Throttle Percent', boarding's own routines, the waypoint follower and the collision avoider write them, besides
  dev and smoke scripts and a lifeboat's first course (the list: `STEERS_OK` in `tests/test_layers.py`).
- **Which attack:** the primary gun bank is the one whose live guns cost the most victory points. Its guns' directions and arc edges
  (counted counter-clockwise from the bow in quadrants; an arc over 180° covers all four) decide: only forward quadrants → **frontal**;
  both rear quadrants → **rear**; otherwise **broadside** on the side it covers (port if only port quadrants). No live gun → **ram**
  a ship (against a base it explores). Stock fits: Barque, Navy Frigate and Cutter broadside to port; Carrack and Procyon Minelayer
  to starboard; Procyon Frigate, torpedo boats and other bow-gun ships frontal; Assault Cutters rear.
- **Bank order:** banks count in the order their guns first appear in the ship's file; on equal victory points the first one wins.
  The original also has timers for switching to a second bank, but their condition can never hold, so a ship keeps its primary bank
  until its guns die.
- **Aim point:** broadside, frontal and rear courses are laid relative to the target's damage section nearest to the attacker,
  picked again every think (the first section on a tie). A ship's sections all count, dead or not; a base's only live ones, and
  with none left its centre. Ram steers at the target's centre, and the frontal range test uses the gap between the hulls.
- **Attack range R:** the mean over the ship's gun banks of each bank's first live gun's effective range (long range against a base).
- **Broadside:** every think the course runs to a point R abeam of the target (on the chosen side) and on to a point R beyond it.
  Aiming that far out keeps the rudder hard over and, past 11.25° off the bow, the throttle at the ship's minimum, so the ship ends on
  its own tightest turning circle round the target (the ~55-unit circles measured above), not at R.
- **Frontal:** straight at the target until the gap between the hulls is R, then turn the line of sight 90° toward the side the target bears on
  (to port when it is on the port bow, to starboard when on the starboard bow or dead ahead) and sail that fixed direction (R ahead)
  for up to 15 s or until out of range, then charge again (or break off again, with a new direction, if still inside R). The ship so
  turns toward its target and swings round it on that side. **Rear:** inside R run straight away to R, outside it come straight back. Its distance is
  measured from its own hull (centre minus its own radius) to the aim point on the target, the target's size not counted, so it
  holds the same distance from a small and a large target.
  **Ram:** straight at it, full throttle within 5° of the bow (the other attacks' window is 11.25°; a ram steers by its own 5° test, also under the ram order). Remake: `attack::throttle` takes the routine. PROVISIONAL: whether the follower's 11.25° rule still lifts a ram's throttle between 5° and 11.25° is unread (the remake gives the minimum there), as is the lower bound of the ram's angle test.
- **Stand-off attack (engine-added, not the original's).** The original has no beam gun. A ship whose primary gun bank would attack frontally
  but holds a mod's beam gun (`beam` block in `guns.json`: a charge, then a held beam that burns harder the longer it stays on one ship) uses
  `Routine::Standoff` instead: it keeps steering at the target, so the fixed bow gun tracks it, and slows to 0.25 of Ahead Full inside 0.9 R and
  to a crawl (0.12) inside 0.6 R (it needs way on to turn); only a target inside 0.35 R makes it break off, at right angles like a frontal
  attacker, until it is back out at 0.6 R or 15 s have passed. Every retail ship keeps the frontal attack above (the choice is made on the gun type).
  PROVISIONAL: the shares are tuned by eye; breaking off when under fire or when the gun is spent is not built (no such signal is read there).
  The dev autopilot (`--script mission`) fights a ship the same way when every gun of the primary is fixed forward: closes to 0.7 of the
  guns' effective range, holds the bow on the foe and backs out inside 0.28 of it (`autopilot.rs`, test driver only).
- **Frontal attack of a submerged submarine.** A submarine class (the one that can cloak) that is **fully** cloaked (cloak level exactly 1)
  uses two ranges instead of R: it charges until the gap between the hulls is **0.2 R**, and its break-off range is **0**. Reaching 0.2 R
  starts a break-off, but a break-off ends as soon as the gap is above 0, so in the same think it ends, no course is set and the
  charge course already held stands: the submarine presses in to 0.2 R and keeps its course and its fire there. Only if the hulls touch
  (gap 0 or less) does it sail the break-off, 0 x R from its own position, i.e. stop. An ordinary ship, or a submarine not fully
  submerged, uses R for both. Remake: `attack::course_to` in `ship/attack.rs` takes the two ranges (`frontal_ranges`) and returns no course when none is
  set (the ship keeps the one it held); the captain in `ship.rs` passes them when its cloak level is exactly 1, for mission
  ships too.
- **Throttle:** full while the next course point is within 11.25° of the bow, else the ship's own minimum, 0.65-0.75 of full (drawn
  per ship). That minimum is a floor under every slow-down but the collision avoider's, so nothing else slows an attacker near its
  course points.
- **Explore:** sail for the centre of a quadrant (a quarter of the map's extent out on each axis); within half the scan range of it,
  pick a quadrant at random (possibly the same).
- **Grapple and board** (every think, any attack): with a hostile ship in a free harpoon's line of fire, fire the harpoons with a 5 %
  chance; boarding starts with a 20 % chance per think once possible and with a boarding strength over 10.
- Remake: `ship::attack` (choice, R, courses, throttle) for the skirmish captains (`ship::ai`) and mission attack orders, with the
  target rule in `ship::ai`. PROVISIONAL: which per-section flag limits a base's aim sections (the remake takes its
  mission sections), the explore border margin and random draw. A measured Carrack held side A where its stock guns predict side B;
  computer skirmish ships carry swapped guns and that run's fit was not recorded, so it is unresolved. Simulated circles round an idle
  Cutter, aiming at its nearest section, with the computer helm: Carrack 43-48 units (retail 45-50), Barque 53-58 (retail 51-58).

## Border zone, the dormant simple attack, the scanner (unchecked against play, 2026-11; border zone #951)
- **Every ship and dragon has a border zone on its waypoint follower** (#951). Its shape is the polygon of `Set Group/Unit Border Zone`, or, when none is
  set, the world box with its buffer band (`world_min`..`world_max` in the map JSON, retail `World Size - Min` / `Max`; a map without them uses
  the square of `world_half`). `Clear Group/Unit Border Zone` returns to the world box; `Set Group/Unit Border Zone Return Point` sets a fixed
  return point. The zone exists on every map, not only in missions. Observable source for the box rather than the smaller `world_half` square
  (the world box shrunk by `World Buffer Size`): the retail missions hide ships that sail off the map with "leave the world" volumes that lie
  wholly in the buffer band, beyond `world_half` but inside the world box (mission 1 "FF Leave World" from 1722 with `world_half` 1500, mission 2
  "ameliainvis" from 1574, mission 5 "Fishing Boats Go Out Of World" from 1866 with 1775, mission 6 "Dragonsremoved from world" from 1629,
  mission 11 "Civ Galleon Goes Invisible" from 1948 with 1750, the tutorial's "AI Ships Off the World" from 2084 with 1925); their exit paths end
  there too. A default zone of `world_half` would make them unreachable. PROVISIONAL: the exact edge (the box itself, or something between it
  and `world_half`) is not measured.
- **Waypoints are clamped when they are given**, never followed up afterwards. While the ship is inside its zone and no fixed return point is set,
  it remembers its position as its last inside point. A new waypoint inside the zone is kept; one outside, given while the ship is inside, is moved
  to where the line from the ship toward it leaves the zone; any waypoint given while the ship is outside is replaced by the return point (the fixed
  one if set, else the last inside point). Nothing steers a ship that is already outside back in. Goals that go through it: move orders,
  the attack routines, boarding, docking, towing, exploring, lifeboat launch. Goals that do not: **a script's path (`Follow Path`)**, the collision
  avoider's detour, a fleet follower's formation slot and a dragon's flee. Each ship keeps these as separate followers with the restriction on or off,
  and the retail saved games write that setting per ship: on for its ordinary follower, off for the scripted-path and the avoidance one, in every ship
  of every save looked at. Mission 9 depends on it: its ironclads are given their retreat path while still held in their fight zone, which the same
  rule clears only afterwards; clamped, they stop at the zone's edge and the mission never goes on.
- **`Follow Path` by mover** (#951). If the group's first member belongs to a fleet with members, only the fleet's first member takes the
  path and the fleet follows its leader in formation. Otherwise each member takes it in its own mover: ships and dragons on the follower above
  (not clamped), space animals on their own follower, rocks on their path controller (with every follow mode); the closest start is chosen per
  mover (rocks from the group's centroid first, docs/re/asteroids.md). A ship's own setup path (`State Init Setup Ship`) never goes to its leader. Remake: `rules/systems/mission_ai.rs` `follow_path`. PROVISIONAL: this engine puts every ship of an owner in one fleet roster, so
  "a fleet with members" is read as a fleet whose members other than the leader hold formation (`Set FleetFormation Type` with hold, as
  mission 1's Big Ships do).
- **The human captain is held at a border.** At every captain think (0.5 s), for the fleet's human-captain ship that is outside its border zone, the throttle is set to zero;
  if it is the primary ship the helmsman's off-course line is spoken. Nothing steers the ship back: it coasts, and the player's throttle is zeroed again on the next think. A flag
  on the captain that could switch this off was never found set for ships. With the default zone this is what stops the human at the edge of the world.
- Remake: `border.rs` (`Zone::clamp` through `Ship::set_course`, `think` for the human's throttle; the helm line in `crew.rs`). PROVISIONAL: the
  default zone is unchecked in play (planned: order a ship beyond the world box and read its stored waypoint); a ship outside that was never inside
  and has no fixed point keeps the waypoint it was given (the original's start value of the last inside point is unknown); the not-retail
  `OP Follow Group` station is followed unclamped like a formation slot; the refused (red) order cursor for a point outside the zone is not drawn.
  Dragons share the follower and its zone (docs/re/dragons.md "Movement"); their flee to the return point skips the clamp.
- **Simple attack routine.** A stand-off attack (stand-off U(100, 250) for non-ship targets, or U(0.75 x mean effective range, mean long range) for ships, circling a random side, 1 % chance
  per update of re-drawing both) exists in the code but nothing selects it for a captain: no stance, order or chooser reaches it. Its only live effect is that creating a ship captain draws the
  follower's minimum throttle from U(0.65, 0.75) and its maximum as 1.0 (the remake's per-ship throttle draw). Nothing to build.
- **Scanner.** Targets are found by gathering world objects of the caller's categories into a candidate list, removing the scanner's own ship, then removing entries that fail each filter the
  caller chose, in place: dead (damage state not zero), a flag test, relation to the scanner's owner (hostile), whose target is the scanner's ship, owner/launcher hostility (torpedoes use the
  launcher's owner, other damageable things their target holder's), bearing inside a half angle, inside a region, within a distance; finally the nearest remaining one, accepted only inside the scanner range
  when the caller asks for the range check. Which filters each caller chooses is in the captain rows; the category numbers are not resolved.


# The simulation tick: order and timing

Source: checked on the running game where marked, otherwise unchecked against play; described in our own words. This page is the
order the battle simulation must follow. Individual rules (damage, movement, contact) live in their own pages and only assume this order.

## The clock

- One tick is **0.033 s** (a 32-bit float). The game clock is a 64-bit number that adds that float once per tick, so after n ticks it
  is exactly the sum of n copies of 0.033f in double precision (about 0.0329999998 per tick, not 0.033). *Measured:* 911 consecutive
  ticks of one battle, tick 80 to 686, every logged time equal to that sum with zero difference; no tick skipped.
- A tick counter advances with the clock. Nothing in the simulation uses wall time.
- Speed setting 1x, 2x or 5x means 1, 2 or 5 whole ticks per frame; the tick never changes size. Pause runs no ticks and the clock stands still.
  A single-step request while paused runs one frame (that many ticks).

## The frame

Real time feeds an accumulator: for each 0.033 s of real time one frame runs. At most **10 frames** run per call; if all 10 were
needed the backlog is dropped (the game then simply runs slower than real time). Order in a frame:

1. Queued player and system commands run once, before any tick of the frame.
2. The tick sequence below, repeated for the speed setting.
3. After the last tick of the frame: in single player, the **mission rules are evaluated once** (so at 2x and 5x they run a half
   or a fifth as often as ticks), skipped when the mission is frozen. This also happens while paused. In multiplayer the rules run
   inside the tick instead (step 4), every tick.

## One tick, in order

1. **Pre-tick:** cameras, the end-of-mission countdown (a mission end waits 10 game seconds before the next screen), ambient music.
   No effect on ships in normal play (the one thing that can destroy an object here is a debug-only "kill the picked object" request).
   Both countdowns are 10.0 game seconds: the next-screen one, when the mission is not frozen, shows the screen; when it is frozen, every object is queued
   for removal and removed at once first. The skirmish / mission-over one only acts while the UI shows the end screen's state.
2. The tick counter and the clock advance. Effect systems update.
3. Commands whose tick has come run (queue order; this is the lock-step order in multiplayer).
4. **New objects join:** everything created since the last tick is added now, in creation order, and may move in this same tick.
   Objects created during steps 6 and 7 wait for the next tick.
5. **Objects queued for removal are destroyed now** (died, left the map, were replaced). Removal is therefore always one tick after
   it was decided; in between, the object still takes part in step 8.
6. **Mission tick** (grapple and boarding upkeep, per-player clocks; multiplayer rules). Skipped when the mission is frozen.
   Boarding fights are resolved here, every tick, each fight on its own timer. Then the rope upkeep: grapple and tow links test whether they
   break and reel in. No position is written in this step.
7. **Physics, in three parts:**
   1. Field effects push first, each in its registration order: black hole, ether current, nebula, mortar and gravity wells, timed shells, grappled objects.
      One link keeper pulls the two ends of every link together every tick, weighted by mass for grapples. A docked ship is held to its dock by the
      same kind of link, not by its AI. Towing uses it too.
   2. Every moving object integrates one step of 0.033 s, in the order objects were registered (creation order until the first removal;
      removal moves the last object into the freed place). The dock's final glide, moving away and turning in place write position and
      heading here, as part of the ship's own movement; animals such as dragons move as ships (their AI only sets throttle and turn). A mover is re-placed in the scene and the spatial cells. If it ended
      outside the map box (x, y outside the map's limits, or z below -130) it is queued for removal (step 5 of the next tick).
   3. **One collision pass** over the positions after *all* objects have moved (`docs/re/collision.md`). Each overlapping pair
      responds at most once per tick, a response moves the objects at once and is not integrated again until the next tick.
8. **Per-object logic, in object order (creation order):** the object's decision part, then its own upkeep. For a ship the decision
   is the captain's think, which runs only when it is due (every 16 ticks, see below), then ship upkeep (fire, destruct sequence,
   effects, passive repair, refit timers). Guns think every tick. The dock routine's decisions (pick a point, approach, phases, the end of the dock time
   and release), the tow decision, a computer ship starting a boarding and the dragon's decisions (target, route) are decisions of this step. Repair while docked is
   healed by a per-tick upkeep that the dock decision arms. These run after movement and collision, and what they decide acts in the next tick's integration.
9. Sound.

### The think timer

Each AI object keeps the time of its last think. Every tick: while its start delay is still running the "last think" is held at the
current time; if the time since the last think is at least its period, it thinks and the last think becomes the current time (not
last think plus the period). Ships, islands, space objects, animals, mines, volcanoes and dragons have a period of 0.5 s;
guns have 0 and think every tick. Because 15 ticks make 0.495 s, **a 0.5 s period is 16 ticks (0.528 s)** in practice. Start delay =
0.05 s x (n mod 10) where n counts the objects of that class created so far in the battle (one counter per class for the whole world,
not per player). *Measured:* five captains, every think gap 0.528 s, 85 gaps each.

## What the remake does now

| Rule | Original | Remake |
|---|---|---|
| Game clock | double sum of 0.033f | fixed 33 ms steps (about 2e-10 s per tick apart; not changed) |
| Removal | queued, destroyed at the start of the next tick, still runs per-object logic once | same for shells, blasts, wells, asteroids and lifeboats. A sunk ship is flagged destroyed at once (everything that reads "destroyed" keeps working) and is queued for removal when its break-up ends, so it goes at the start of the next tick. The rules, the skirmish victory test and the end-of-battle test remember the ships they saw destroyed, so kill credit and the last-enemy victory still hold after the entity is gone; the removal is when the ship leaves its rule groups ("Group Destroyed", docs/re/campaign.md "Rule conditions") |
| New objects | join at the start of the next tick and move in it | same |
| Out of map | tested after integration, queued; floor z = -130 | same for asteroids and shells |
| Collision | one pass after all movement | same |
| Order inside a step | one order, from the object list and the routines' fixed order | every two tick systems that touch the same data have an order (`battle::Step`; `PROCYON_SCHEDULE_CHECK`, set by every tool run, fails a run that has an unordered pair). Commands: orders in queue order, then fleet bookkeeping, then the outfit of joining ships, then the cloak. Forces: black hole and gravity wells, then the nebula, then the link keeper (docked hold before the winch). Movement: whales, asteroids, dragons, then the ships and their collision pass (then the dock glide and the whales' contact). Decisions: dragons, then computer grapple-and-board (its roll before the captain's), then captains and mission AI, then the dock and tow routines. Upkeep: guns and shells, then damage, fires and deaths, then the docked repair last. PROVISIONAL: the remake runs each kind of object as a block, where the original interleaves objects in creation order (a dragon's think among the ships' thinks); where the original's order is not read, the order the remake ran in before is kept. Not ported yet: shell hits in the collision pass, the cloak routine and upkeep in the ship's think and upkeep |
| Decisions | after movement and collision | captains, mission AI and fleet following after movement and collision, before ship upkeep; also the dock routine, repair and tow decisions, computer boarding and dragon decisions. Orders (dock, tow, board, grapple) only record an order in the command step. Boarding fights and the rope break/reel test run in their own mission-tick step before the forces; the rope pull and the docked hold are forces; the dock glide and dragon flight are movement; the dock heal is ship upkeep |
| Think timer | ships 0.5 s = 16 ticks (0.528 s); start delay 0.05 s x (n mod 10); last think reset to now | computer captains' decisions (target, course, speed order) run on this timer with the same delay and reset, and hold between thinks. The helm still computes the rudder from the held course every tick instead of holding the rudder value itself (the turn boost keeps the simulated circles equal). Dragons think on the same timer, numbered among the dragons (docs/re/dragons.md "Think"; their guns run every tick). Docks, tow and boarding run every tick (provisional) |
| Mission rules (single player) | once per frame, after the last tick | same, also while paused |
| Mission rules (multiplayer) | inside every tick, before movement | the same in a match (more than one human player; PROVISIONAL until phase 4 has a network flag): the rules step once per tick after the commands and before the mission tick (`battle::schedule_rules`), on the tick's time, so every machine steps the script at the same ticks |
| Pause and speed (multiplayer) | not read | in a match the player cannot pause or change the speed: the pause button and key, the speed buttons, and the in-game menu's and end summary's pause do nothing, and the battle plays on under the in-game menu (`gametime::pausable`, `battle::battle_runs`). Restart, the console and the debug kill keys are off; an order always waits for a tick. PROVISIONAL: the original's multiplayer pause is not read. The developer clocks (`--speed`, `--fixed-step`, a replay's) stay |
| Orders (multiplayer) | queued, run at their tick in queue order | in a match an order runs 4 ticks (`lockstep::INPUT_DELAY`, PROVISIONAL: the original's delay is not read) after the tick it was given for, and a tick runs only once every other player's orders for it (its turn, possibly empty) have arrived. A tick that waits does not run at all; the game time of a waited pass is dropped, also from the tick's clock |
| Frame catch-up | 10 frames, then drop | same up to 5x; above 5x at most 0.1 s per call (speeds above 5x are the remake's own) |
| Contact rate constant | 0.033 | same (`TICK_SECS` in `lib.rs`, the one tick length in seconds for every per-tick rule) |
| Other per-tick rules | tick length 0.033 s | the black hole's one-tick pull on a resting ship, the grapple reel-in (0.1 per tick), the computer's harpoon and boarding chances per tick, and the effect, wake, nebula and black-hole visual ticks (particle motion and age, trail points) all use `TICK_SECS` instead of 1/30 s. Their visual ticks still run from frame time, so only their rate was corrected. Remaining 1/30 s: none in game rules; the 30 Hz sampling of skeleton animation clips is the importer's own choice |

## Random numbers

There are two generators, both the 32-bit linear one (state x 1664525 + 1013904223):

- The **battle generator** belongs to the world. It starts from a seed stored with the map, and every roll that changes the battle takes the next value: gun
  scatter, ricochet, damage, fire, lifeboats, boarding, asteroids, captains. A few draws that only look cosmetic also take from it (nebula lightning points,
  ship debris, the choice of a move acknowledgement), so leaving them out would shift every later battle roll.
- The **program generator** starts from the clock when the program starts and serves effects, particles, decals, wakes, camera, sounds and spoken lines,
  and also the composition of computer fleets (hulls, guns, style, names).

So a cosmetic draw never changes a battle roll except through the few listed above. The remake keeps a combat generator and a separate effects generator,
which is the same split; its generator and seeding differ, so the sequences are not the original's. *Read from code only.*

The remake reseeds its battle generator (`combat::SimRng`) at every battle start, a restart included, from `--seed N` / `PROCYON_SEED`
or a fixed default, and logs the seed (`battle seed ...`), so the same seed and input replay the same battle. The original's seed comes
from the map (PROVISIONAL: the remake uses one default for every map). Nebula weather rolls (lightning, meteors, the wind's torque kick) and cloak-spotting rolls (`cloak::Cloak::torpedo_fired`) draw from the battle generator, as in the original; boarding draws from the battle generator, as in the original, and its crew lines
(the take, and whether one plays: only for the local command ship) from a cosmetic generator on each machine (`boarding::say`, #699). Objects carry their
creation number within their kind (`scenario::SpawnIndex`, from 0 each battle), and systems whose rolls or tie-breaks depend on order
(shells, blasts, beams, crew repair, captains, cloak watchers, the shooters of `fire` and the island gun towers, the ship-against-rock and
ship-against-ship collision passes with their bump-sound rolls, the AI boarding rolls, lifeboat drift, asteroid set-up and break-up)
go in that order, a ship's guns in mount order; per-ship fixed draws (attack throttle, leadership,
explore quadrant) and the think timer's start delay come from it instead of entity ids. The break-up timer and the removal at its end
run on the tick, and the battle reads the difficulty as it stood at battle start (`scenario::Difficulty`); the effect-detail factor that scales
particle emission is a battle-start snapshot too (`fx::DetailScale`; PROVISIONAL: the original may apply a changed option at once). Per-entity state
that systems keep between ticks (captain think clocks and break-offs, collision avoiders and ram clocks, gun ground-aim state) is dropped at each
battle start (`scenario::BattleStart`). Still in query order: cosmetic entity-derived values.

## Unmeasured

- The out-of-map test is read from code only. *Measured:* removal one tick late (457 of 460 shells were queued in their last tick in the world and gone the next)
  and join-at-start (451 of 451 new shells joined in the next tick and had already moved one step there). That a queued object runs its own logic once more is not measured.
- Whether a decision made in step 8 differs observably from one made before the step: both see the previous tick's positions and act in the next integration, so the
  difference is only what else the decision sees (commands of the next tick; in single player at 1x, the rules). At most one tick.
  The remake now takes captain decisions after movement, and the docking, boarding and dragon routines are split by step. Still provisional: the dock
  routine and the dragon run every tick, not on the think timer.
- A dock ends up to 16 ticks after its dock time in the original, because the end test runs on the think; the remake ends it on the first tick past the time.
- The remake has no tow pull: the original's link keeper also pulls a towed ship; here a tow is only registered in the rules.
- Weather drift and spinning scenery update inside step 6 and are cosmetic.

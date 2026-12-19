# Dragons (Animal_SpaceDragon, `Dragon - *` rules)  -- DRAFT 2 (data plus a static decode of the AI)

Sources: retail `WorldObjects/Animal_SpaceDragon.wot`, `Gun_DragonBreath.wot`, `Bullet_DragonBreath.wot`, mission TWT files, rule JSON in
`assets/maps/mission0{6,7,8}/mission.json`. Mission 13 only has *Island_Dragon_01* scenery (no dragon creatures); its `BTL_Dragon02_FullFast` is just music.

## Where dragons are
The campaign exporter (`tools/export_campaign.py`) only exports `Ship_*` and `Animal_SpaceWhale` objects, so **dragons are missing from the mission JSON**.
They are `Animal_SpaceDragon` objects in the TWT (id, position incl. z 16..40, orientation, PlayerIndex -1), grouped by the TWT `Group` blocks:

| Mission | Group -> object ids (position x,y,z) |
|---|---|
| 6 | `SpaceDragons1` 256 (-1135,-80,17), 551 (-1129,-178,19); `SpaceDragon2` 473 (-1031,-210,19), 552 (-1048,-85,16); `SpaceDragonsNIS` 260 (-716,-91,19); `NewDragons` 593 (1233,459,28), 594 (1270,517,28) |
| 7 | `Dragons 1` 389 (-149,472,40); `Dragons 2` 390 (118,463,29); `Dragons 3` 405 (-135,-424,32); `Dragons 4` 406 (-117,-50,25) |
| 8 | `Dragons` 365 (-15,1026,33), 366 (215,495,29) |

PLAN item: extend the exporter to emit `environment.dragons` like `environment.animals`, with group names.

## Unit data (Animal_SpaceDragon.wot)
AI factory `DragonAI` (default sight range 500), physics `DragonPhysics`: mass 1000, max thrust 15000, **max speed 12**, rotational friction 20, max angular accel 6.
Render scene `AnimalSpaceDragon` (mesh `SpaceDragon_Layer1`), one mouth gun mount `MouthGunMount` -> `Gun_DragonBreath` (45, Bank00).
Single damage section: material `Dragon Scale`, **500 hit points**, not vital to anything; no core value (core 0 from the start). Collision: bounding render entity, response type Ship.
The importer exports the class like the island classes (`ships/Animal_SpaceDragon/ship.json`, #950): that section, core 0, the breath gun mount and the physics above.
Custom info: roar sounds `Animal_SpaceDragon_01..06` every 7..13 s random (range 700); reports spotting type `SPOTTER_DRAGONS` (crew line) ; selected indicator 0.4 of radius.

### Gun_DragonBreath
Heavy cannon scene mount, bullet `Bullet_DragonBreath`, muzzle speed 50, one shot per burst, **6 s between bursts**, gravity-affected projectile, h/v traverse 1.134 rad/s,
elevation +-60 deg (1.047 rad), ranges effective 150 / long 270 / max 350, accuracy deviation 0.052 / 0.070 / 0.087 rad, "can fire while cloaked" no, victory point cost 10, sound `Animal_SpaceDragon_Fireball`.
### Bullet_DragonBreath
Bullet lifetime 10 s, effects `ArcturianFire_Heavy_Bullet(_Impact)`, "Damage HitPoints 4". Per-material damage (chance crit / chance fire / initial fire strength / damage min-max):
Wood 0.14/0.99/4/30-40; Reinforced 0/0.8/3/20-35; Iron 0/0.1/1/5-10; Cloth (sails) 0.5/1.0/5/40-50; Stone 1/1/1/10-15; Dragon 0.5/0.5/0.5/10-15.
Impact sound `Animal_SpaceDragon_Impact`.

## Rules (all in `rules/` currently warned/ignored)
Actions: `Dragon - Set AI Stance` (group/unit, stance string), `Dragon - Set Damage Threshold` (group, float 0..1), plus generic ones that dragons rely on:
`Set Group/Unit Border Zone` (polygon), `Set Group/Unit Border Zone Return Point` (point set), `Set Group/Unit Owner`, `Set Group/Unit Visibility`, `SetCollidable`,
`Teleport Group/Unit`, `Group to follow path`, `GroupA to attack GroupB`, `Set alliance between PlayerA and PlayerB`. Mission 6 also names a dragon
group (`NewDragons`) in `Set Group/Unit Hold Position`, but that action holds ships only: a dragon is not held (#939; PROVISIONAL, not yet checked against play).
Conditions: `All Units from Group have entered trigger volume Once` (Group, Volume, Player Name, "Object that have already entered - Size"), `Is Group A attacking Group B`,
`Player has hit Group/Unit at least x Times`, `Group to Group Distance`, `Is Group In Volume`, `Exit Volume`.

Numeric parameters used (damage threshold): m6 0.75 (SpaceDragons1/2/NIS), 0.65 (NewDragons); m7 0.25 (Dragons 1/2), 0.85 when attacking pirates, 0.65 (3/4); m8 0.2.
Stances used: `Stance Persistant`, `Stance_Dummy`, `Stance_Aggressive`, `Stance_Neutral`, `Stance_Defensive`.


## Space animals: whales (unchecked against play, 2026-11; not measured; #962)
- **Hull** (`Animal_SpaceWhale.wot`, exported as `environment.whale.physics`): mass 2000, max thrust 30000, max speed 11.1, rotational friction
  20, max angular acceleration 30.5, Max Dive Pitch 0.5, Max Climb Pitch 0.7, Dive Time 2.5; box -2.5..2.5 across, -1..6 along, -3..3 high. The
  manta ray (mission 2) has the same rules with max speed 10.1, the same angular acceleration and Max Dive Pitch 0.2, no collision response and no
  shot contact. Both are free in height. A whale moves by the ship physics (movement.md) with these numbers: the rudder law turns it (yaw only),
  its thrust runs along its body's forward axis against the linear drag, so its steady speed is throttle x top speed.
- **Think**: every 0.5 s of game time, the first 0.5 s + 0.05 s x (n mod 10) after creation (n: its number among the battle's animals). If its path
  has points, the belt rocks' path controller (asteroids.md: arrival by crossing the line through the point, radius 0) runs; while the path is not
  finished it steers for the current point with the ship rudder law (rudder = heading error / 20 degrees, held to 1) and keeps that rudder until the
  next think. `to end` never reaches its last point: the whale keeps its throttle and circles it. `end to end` turns back; `loop` heads straight
  back to point 0; `teleport loop` marks the path finished and the next think puts the whale on point 0 and starts again. Waypoint heights are
  not steered to by the rudder.
- **Throttle and rest**: the throttle stays what a rule last set (0 at creation, so without a rule a whale never moves; every shipped map sets
  one). While |throttle| < 0.01 the whole physics step is skipped: no movement, no bob, and the swim clip stops. The clip loops from a random phase
  in [0, clip length), one draw from the battle's stream at creation.
- **Bob and trim** (per 0.033 s step while moving; they turn the body, so its thrust climbs or dives): N = trunc(Dive Time / 0.033) = 75; a counter
  k runs 0..N-1 from a random start (one draw at creation), the sign starts negative and flips each time k reaches N; pitch rate = sign x
  sin(k / N) x Max Dive Pitch, the body tilted by rate x step about its side axis. The trim takes the whale to the height of the point it last
  steered for: error = tan(dz / horizontal distance) - (tan(fz / horizontal part of f) - bob angle), tan of the plain ratios, f the body's forward
  unit vector; past 0.05 the body tilts 0.005 rad further toward it each step, unless that takes the trim past Max Climb Pitch.
  As read, the bob's pitch does not swing about zero (from k = 0 it runs between -0.57 and 0 rad) and the trim's error leaves the bob out, so a
  whale swims a little below or above its points' height; not checked against play. The bob and the trim are the second #290 reading,
  confirmed against `Swim::bob_step` / `trim_step` for #913.
- **Rules**: 'Setup Space Animal Flock' builds each member's waypoint list from the named path, every point moved by the member's offset from its
  group's centroid (all three axes, read when the rule runs), sets the follow mode and, with Find Closest Point, starts every member at the point
  nearest the centroid (3-D, first on ties). Its Velocity (a whole number) becomes the throttle: Velocity / top speed, held to 0..1;
  'Set Group Space Objects velocity' sets the same throttle. Missions: 12 on the 11.1 hull is full throttle, 8 is 0.72.
- **Contact and shots**: docs/re/collision.md "Dragons and whales in contact". A whale is never in a ship's or a dragon's avoid list.
- Remake: `environment::swim` (`Swim::step`, `think`, `flock`, `contact`), `environment::update`. PROVISIONAL: the two creation draws are made at
  the whale's first tick in creation order (phase, then k); a hidden whale neither moves nor thinks and its think clock starts at its first shown
  tick, as a dragon's; no crew factor on the turn (1.0); `Group to follow path` on whales builds the list as the flock rule does. Manta rays are not
  exported (not built), although the retail maps place them: Mission02 (19, beside its 4 whales), Mission03 (14), Mission04 (5),
  Mission11 (9), Mission13 (2), Basic_Tutorial (27), Tutorial (6) and Bayles Stand (8) (`Animal_SpaceMantaray` objects in the TWT files;
  #913). Their `Report spotting` is false (no sighting line; sound.md).

## Behaviour (decoded from the original's AI; implemented in `game/src/dragons.rs`)
**Damage.** Every bullet type has a `Dragon` material column, so any gun hurts it. Heavy/medium cannonballs and carronades do 20-60 per hit,
plasma 25-45, harpoon 50-80, lancers 5-16, gattling 5-7. Light cannonball, torpedo, mines, grav charge, energy net and dark matter carry 0.5 in
every field (an unset default: effectively harmless). Every hit goes through the hit routine ships and islands use (docs/re/movement.md "One hit routine", #950): round(roll in lo..hi)
x the difficulty factor by owners (a human's shot x3 / x2 / x1 on Easy / Normal / Hard; no dragon is a human player's; not measured on
a dragon), and lob blasts and the rules' `Damage Group/Unit by X percent` reach it too. **A dragon is never destroyed**: the destroyed
check exempts it, so at 0 it stays in the world (still a target) and keeps fleeing by its threshold; missions remove dragons with their
own rules. `Destroy Group/Unit` does nothing to it. Ramming hurts it like any ship (not built: dragons have no contact yet). Anything not allied to the dragon's player is hostile
(missions toggle the alliance: mission 7 after docking, mission 8 "Dragons Go Friendly"). A dragon with no owner (NO PLAYER, allied with everyone) finds
no target in its scan, and a lifeboat is never one (#940); every shipped dragon gets an owner from a `Set Group/Unit Owner` rule at world start.

**Think.** A dragon decides every 0.5 s of game time (the captains' clock, docs/re/tick.md), the first time 0.5 s + 0.05 s x (n mod 10)
after it is created (n: its number among the battle's dragons); its gun runs every tick. Dragons are in neither scan group, so they ignore
each other. Hull data: mass 1000, max thrust 15000, max speed 12, sight range 500, free in height. Remake: `dragons.rs` `think`.

**Stances.** The default is Aggressive; `Dragon - Set AI Stance` and the generic stance rule parse the same names. Dummy clears the target and
the gun's target and does nothing else (the remake also drops its attack or flee waypoint, so it keeps to its scripted path; PROVISIONAL). Aggressive scans for the nearest hostile ship. Persistent and Neutral scan only retaliation: the
candidates are ships whose own current target is this dragon (a computer ship's target, a human ship's attack order; cleared when it
cloaks fully), then the same filters. Any other name (Defensive included) never scans: such a dragon attacks only a target a rule's attack
order gives it. Island-class objects (bases, island scenery, volcanoes) that target the dragon count too in the original; an island takes
a dragon only in its Neutral scan, when the dragon holds the island (docs/re/volcanoes.md), and a dragon only ever holds a ship, so none
answers.

**Scan** (#963), its filters in order: drop the dragon itself; (Persistent/Neutral: keep only ships targeting it); keep the hostile ones
(neither a lifeboat, and not allied with the dragon's owner: `Alliances::alliance`; unallied and neutral count as hostile, so an unowned
dragon, NO PLAYER, allied with everyone, finds none); drop ones hidden from the dragon's player (a rule has hidden it, or a fully cloaked
ship the player does not know, `Cloak::hidden_from`); keep only live ones (not destroyed); take the nearest by surface distance = centre
distance minus both collision-sphere radii (a ship's class sphere; the dragon's 25.3, half its model's box diagonal, since its collision
data sets no sphere of its own), and only within the sight range (500). The scan overwrites the target every think; with no candidate the
old target stays. Nothing reacts to being hit. PROVISIONAL: a held target that is gone, destroyed, hidden or no longer hostile (an
alliance rule) is dropped (the original's check of a held target is not read).

**Routine**, picked every think: past its damage threshold the dragon flees whatever its stance (Dummy aside); otherwise it scans, and with a
target a Persistent dragon follows its scripted path (it never attacks) and any other stance runs the attack pass; with no target it keeps
its scripted path, else wanders (a new point 100..200 across in a random direction, four draws; not built: the remake holds still).

**Damage threshold.** `Set Damage Threshold` is the fraction of HP *lost*, over all its sections plus the core (#950): the dragon
breaks off while `threshold <= 1 - (sections + core) / (their class maxima)` (default 1.0; whole-number hit points, a float ratio; the
core is 0, so lost / 500). The test is redone every think: no latch, no healing, no memory, so a rule that raises the threshold puts a
fleeing dragon back in combat at once (mission 7: 0.25, later 0.85).

**Flee** (#963). With a return point (`Set Group/Unit Border Zone Return Point`) its waypoint is the return point plus an offset across
(the x, y of a random unit vector, three draws, times a length uniform in [0, 10), one draw; the vector's height is dropped without
renormalising) at height = its own height + the return point's, set again every think, so it loiters there and never arrives; no scan.
Without a return point it still scans, and the waypoint is 500 x the target's forward unit vector from the world origin (not from the
target), or the world origin with no target. No attack and no healing; the gun keeps whatever target and fire request it last had. The
first flee stops the follower clamping to the border zone, and nothing turns the clamp back on. Nothing despawns it: mission 6's drive-off
works because rules hide dragons that enter a removal volume.

**Movement (#951).** A dragon moves on the waypoint follower ships use, with its own flight (full speed 12 toward its goal, stopping within
the arrival radius 2): its scripted path (`Group to follow path`), the attack pass and the flee point are its waypoints. Its border zone is a
ship's (docs/re/movement.md "Border zone"): `Set/Clear Group/Unit Border Zone` and the return point act on it, and the attack
waypoints are clamped to it when given, until its first flee; its scripted path is not. Nothing steers a dragon outside its zone back except that every attack waypoint it is
then given becomes the return point (the fixed one, else its last inside point). Its path points are taken as a ship's (docs/re/movement.md
"Path following", #979): by crossing the line through each, the last of a path to its end within 3 (PROVISIONAL: it halts at its goal);
any point also within the arrival radius 2, where its flight halts (PROVISIONAL).
Remake: `dragons.rs` (`Dragon::set_path`, `think`).
PROVISIONAL: the attack and flee waypoints are kept apart from the scripted path, which resumes once they end (the original's list after an
attack is not read). Not built (its own row): the original's follower holds throttle 0.75..1, steers by yaw only and goes through the ships'
collision avoidance; the remake's flight is direct at full speed, level.

**Attack pass** (#963), run once per think while a target exists: the first think only starts it. Then it sets one waypoint at the target's
x, y with height = the dragon's own height + the target's; when the follower has arrived (within 2 across) it notes the time and sets one
waypoint 150 beyond the target's position along the target's forward axis (a 3D unit vector). It starts again from the first leg once 20 s
have passed since that or the surface distance to the target is 150 or more. Every think of this routine gives the gun the target and asks it
to fire as soon as it can (not Persistent, which never runs it). No stand-off: the dragon flies through the target. PROVISIONAL: the pass
starts afresh after a think that did not run it, and until its first leg the dragon keeps to its scripted path. PROVISIONAL: the breath
aims at the target's hull centre.

**Breath** (#963). The gun is the dragon's only gun, in bank 0, mounted 7.9 ahead of and 1 below the centre, pointing straight ahead (its
node pitched about 0.22 rad), firing arc 45 degrees. Its data (`Gun_DragonBreath`): muzzle speed 50, one shot per burst, 6 s between bursts,
turret 1.134 rad/s both ways, elevation +-60 degrees, ranges 150 / 270 / 350, deviation 0.052 / 0.070 / 0.087 rad, gravity-affected: shell
gravity is the gun rule of docs/re/gunnery.md, 50^2 / (sqrt 2 x 350) = 5.05 units/s^2. It acts only through the bank gate: each tick the
bank's guns run only if the first gun has no target, or its target lies in one of the bank's quadrants (those of the mount direction and of
the arc's two edges, in the dragon's frame; an arc over 180 degrees flags all four; from the bow 0 = [0, 90), 3 = [90, 180), 2 = [180, 270),
1 = [270, 360) degrees), so the breath gate passes a target in the front half-plane; otherwise the gun does not even turn (PROVISIONAL
in the remake: its reload and fire request still run out meanwhile). Within the gate
the usual gun rules apply (`combat::BareGun`): traverse limit, elevation limit, range, reload, the deviation band x the dragon's accuracy
factor 0.8, and the fire request lapses after 2 s or with the shot. A Persistent dragon never gives its gun a target, so it never breathes;
a Dummy clears the gun's target. The gun is the class mount's (`guns.json`), with what `environment.dragon.gun` gives in place of its values.
Cosmetic: the flight clip runs at clamp(0.2 x speed, 0.8, 1.3).

**PROVISIONAL / unknown.** Player click/auto-target rules on dragons; what objects of categories 9-10 are.

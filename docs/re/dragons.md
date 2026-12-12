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


## Space animals: flock speed and free motion (unchecked against play, 2026-11; not measured)
- The rule 'Setup Space Animal Flock' takes a Velocity value that is turned into a throttle fraction: Velocity / (the animal's current top speed = hull max
  speed x the shared speed factor), clamped to 0..1. So the Velocity is a requested speed in units per second, and the animal cannot exceed its top speed.
  Remake: `Fx::Velocity` sets the speed literally (the whale's top speed is not exported, so a Velocity above it would not be limited: Different when it exceeds it).
  Mission 1 uses 12.
- A flock animal in the remake steers round ship hulls and rocks near its path (engine-added, docs/re/collision.md "Whales steer round hulls and rocks"); the original only pushes it apart on contact.
- Whales, dragons and torpedoes are not held to the battle plane (see movement.md, plane modes); whales swim with a ship's physics step plus a pitch
  undulation (a sine of amplitude and period from the hull data, alternating sign, random start) that only tilts the model.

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

**Damage threshold.** `Set Damage Threshold` is the fraction of HP *lost*, over all its sections plus the core (#950): the dragon
breaks off while `1 - (sections + core) / (their class maxima) >= threshold` (default 1.0). The test is redone every tick: no latch, no healing, no memory, so a rule that raises the threshold puts a fleeing dragon back in combat
at once (mission 7: 0.25, later 0.85). While past it the dragon never attacks (Dummy aside). It flies at full speed (12) to the border-zone
return point plus a random planar offset under 10 units, re-drawn every tick, so it loiters there and never arrives; the border-zone clamp does not apply.
Nothing despawns it: mission 6's drive-off works because rules hide dragons that enter a removal volume.

**Stances.** The default is Aggressive. Dummy idles and drops its target. Defensive (and any unknown name) never scans: it wanders and attacks only a
target a rule gave it. Aggressive, Persistent and Neutral scan every tick for the nearest hostile live ship by surface distance within the sight range
(500), replacing the current target; with nothing in range the old target stays. Persistent keeps following its scripted path and never uses the attack
routine. Nothing reacts to being hit: a dragon does not turn on whoever shot it. With no target it follows a scripted path, else wanders (new waypoint
100-200 units away in a random direction).

**Movement (#951).** A dragon moves on the waypoint follower ships use, with its own flight (full speed 12 toward its goal, stopping within 2):
its scripted path (`Group to follow path`), the attack pass and the flee point are its waypoints, with the follower's arrival test. Its border
zone is a ship's (docs/re/movement.md "Border zone"): `Set/Clear Group/Unit Border Zone` and the return point act on it, the path and the
attack goal are clamped to it when given, and nothing steers a dragon outside its zone back except that every goal it is then given becomes the
return point (the fixed one, else its last inside point). The flee point alone is not clamped. Remake: `dragons.rs` (`Dragon::set_course`,
`think`). PROVISIONAL: the remake gives the attack and flee goals each tick and resumes the scripted path once they end (the original's
list after an attack is not read); wander is not built.

**Attack routine.** No stand-off: it flies to the target's current position (through it), then to a point 150 units beyond, and starts again after 20 s or
once the surface distance is 150 or more.

**PROVISIONAL / unknown.** Breath firing conditions (we fire when in range and facing); what the extra Persistent/Neutral target
filter and object categories 9-10 are; the flee goal when no return point is set; player click/auto-target rules; the direction of the point 150 beyond
(we use the target's heading); the ship radius in the surface distance (we assume 8).

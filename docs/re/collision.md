# Ship and scenery collision

Source: observed behaviour of the original game, WOT collision definitions and the converted meshes, described in our own words.

## Recovered

- Ship WOTs select `BoundingRenderEntity` detection and `Ship` response, with explicit `MinExtents` / `MaxExtents`. These are distinct from damage-section bounds and the large broad-phase sphere (which includes sails). Cutter's box in game axes is (-2.25, -7, -1.5) to (2.25, 6.5, 2); its sphere is radius 12 centred at (0, 0, 5.5).
- Islands and most bases select `OBBTree` detection and `Static Object` response, deriving their bounds from the render mesh. A ship touches the mesh's tree of oriented boxes, not its triangles and not one enormous sphere (see "Ships against land: the box tree" below); shells are tested against the triangles.
- Unarmed asteroids select `BoundingRenderEntity` / `Asteroid` with authored boxes; armed asteroids select `OBBTree` / `Static Object`.
- Dock buoys select `Null` detection/response; Base_Cresentia has no collision entity. Neither should block ships.
- External pushes on a ship are divided by its WOT mass and accumulated as acceleration, which the physics step integrates into velocity. This confirms inverse-mass impulse/force handling, not its caller's complete impulse formula.
- Helper uses a contact point's displacement from the transformed centre of mass and collision-box dimensions to accumulate angular acceleration, clamped to ±60. The exact torque/sign relationship is not recovered well enough to port.
- Debug strings include `Collision LOD Level Index` and `Valid Collision Triangle Indices`. The ship-against-land rule is now recovered and measured (below); the collision LOD for shells, restitution, sound trigger and damage calculation remain unresolved.

## Ships and rocks (unchecked against play, 2026-10-31)

- **Contact shapes:** ship against ship tests the two physics boxes (the WOT `MinExtents` / `MaxExtents`, no padding) once their
  collision spheres overlap, by separating axes (the box faces and the cross products of their edges); the axis of least
  penetration is the normal and the contact point is the centre of the touching corners.
- **Ship against ship**, checked every physics tick (0.033 s) while the hulls overlap: the two are pushed apart in proportion to the other's mass (the heavier one moves less; an idle ship is no exception). The contact normal is
  the box test's own 3-D axis, but the push is horizontal: the depth times |cos| of the angle between that axis and its horizontal
  part, applied along the horizontal part (a steep or vertical axis moves the hulls little or not at all; flat axes lose nothing).
  The same rule as for land below (confirmed there on retail; for ship pairs only flat normals
  are measured on retail). Neither ship's velocity
  changes: no bounce, restitution or friction. Each gets a yaw kick at the contact point: a force of 0.1 x its mass x the
  difference between its velocity and the pair's mass-weighted common velocity, per tick, over its box inertia (mass x (width² +
  length²) / 12, width and length twice the box's starboard and forward extents), at the contact point taken at deck height; the
  angular acceleration is capped at ±60. Its own mass cancels, so a Man-O-War barely turns and a Cutter swings.
- **Ram damage:** a ship takes 0.0004 x the *other* ship's mass x the closing speed, on its one section nearest the contact,
  through the normal hit path. At most once per
  3.5 s per ship (the clock starts when the ship is created, so there is no ram damage in a ship's first 3.5 s; only rams restart
  it), no speed threshold, no material or ram-bow factor. None between allies. Scaled by side and difficulty like
  shells (Easy: the human's ships x0.25, computer ships rammed by the human's x3; Normal x0.5 / x2; Hard x1). The factor follows who
  owns the struck ship (the human's fleet) and the rammer, not the side: an allied computer ship rammed by an enemy takes x1. Example: a Cutter
  rammed by an enemy Man-O-War at 9 units/s loses 144; the Man-O-War 14.4.
- **Ship against rock:** pushed apart by mass, the ship's speed and turn untouched; the rock is shoved away from the ship at
  0.25 x the offset between their centres per second. Every tick both take 0.0002 x the rock's mass x the closing speed (the
  human's own ship takes the difficulty factor like any hit, no cooldown, no ally test); the rock breaks at 0, and a rock the touch breaks counts as destroyed by that ship, so the ship's owner is credited exactly as for a shell kill (the kill count by object type, rule events).
- **Spill (every hit, shells too):** a hit that leaves its section at 0 hit points (already dead or not) passes 0.4 x its damage
  on to each of the section's neighbours (the WOT section's `adjacent` list), and on again from any neighbour left at 0, each
  section at most once per hit. Base parts (towers, defence rings) take shells through the same routine, so they spill too.
- **Contact effect:** each tick a touching pair has a 7 % chance of a contact effect, with no sound: a coin picks one of the two
  hulls, and its section nearest the contact throws wood splinters or metal sparks (effects `Ship_Collision_Wood` / `_Metal`;
  cloth, stone and the rest show nothing).
- **Sound:** played with the ram hit, so at most once per 3.5 s per ship (the same clock as the damage, started when the ship is
  created). Allies get the hit too: no damage, but it restarts their clock and sounds. Each ship's section nearest the contact plays
  its material's collision pool at the contact: `Ship_Collision_Wood01-05` (wood and reinforced wood) or `Ship_Collision_Metal01-05`
  (metal); cloth, stone and the rest are silent. The pool carries 200 units (full volume within 20). The second ship stays quiet
  when both struck sections are of the same material. No `Damage_*` sound on a ship's ram. Lifeboats pass through ships.
- Remake: the ram factor follows ownership (`ram_scale`); the contact effect and the ram's collision sound are in `collision::sail`. `collision::sail`, `combat::lob::ram_damage`, `combat::shells::apply_ship_hit` and `apply_base_hit` (spill). PROVISIONAL:
  a rock touch throws the ship's contact effect and plays the struck section's `Damage_` sound every touching tick (the original's
  ship-rock routine is not read for either); shells on bases take no difficulty factor
  (the original applies one on the same routine, but its value for bases is not measured).

## A shell's rejection list (unchecked against play; the reset timing measured on retail, 2026-11)

Every object carries a list of objects it ignores in collisions; either side's list can skip a pair for every kind of response. A
shell's list is created holding **only its firer**, so a shell cannot hit the ship that fired it, and nothing else is spared: there is
no side test for shells against ships, so shells strike allied hulls like enemy ones (friendly fire; the remake used to skip every
ship of the shooter's side). The list is checked on every tick of the shell and **emptied on the first tick whose time since
creation (or since the last reset) is 1.0 s or more**: with 0.033 s ticks that is the 31st tick, 1.023 s, and every 31 ticks after
(226 consecutive gaps of 1.023 s measured). From then on the firer is struck like any other object, so a lob that falls back on its own
ship after a second hits it.
A shell that hits something it does not ricochet from is put on a list that rejects everything ("spent"); the next reset also revives
it. Remake: `combat::shells::firer_exempt` (the firer is exempt while the shell's age is under 1.0 s, for ships, islands and bases and
animals; the first reset leaves the list empty for good, so no timer beyond the age is needed). PROVISIONAL / not built: the "spent"
revival (a shell that ricochets off a rock, wreck or whale stays inert until the next reset; the remake consumes it or lets it pass),
gravity charges below the water, the forced bounce of mines off allied hulls (the remake's mines still ignore their own side's
ships), and the side test the remake keeps for bases (whether a shell can strike a base of its own side was not separated from the
neutral-island handling). Which tick of the original's step a shell is born in relative to its first reset was not measured; the remake
counts ticks from the one after the shot.

## Dragons and whales in contact (unchecked against play, 2026-11; not measured)
- A dragon has the ship collision type, so it uses exactly the ship rules: push by mass and torque against ships and other dragons (a 4000-mass ship
  against the 1000-mass dragon moves the dragon 80 percent of the overlap), ram damage both ways (0.0004 x the other's mass x closing speed, the
  alliance test zeroing both), the ship-rock rules against rocks, push-out from islands and bases, push-apart against whales and wrecks, no response
  against lifeboats. The ship-class "lifeboat" flag is never read for a dragon. A hidden or non-collidable dragon passes through everything.
  Remake: `dragons.rs` gives dragons no contact with ships (shells only): Missing. Needs the dragon's box from its render model and its mass (1000).
- A whale has the space-object type: against ships, rocks, wrecks and other space objects the only response is a mass-weighted push apart (each moves
  along the contact normal by the depth times the other's share of the total mass); no velocity change, no damage, no sound. Ramming a whale
  does nothing but push. Shells that hit a whale are consumed (or deflected and then inert) without damage, since only rocks take hit points from
  shells. Islands push a whale out. Remake: shells match. Ships do not push a whale; the whale steers round them instead (Different, engine-added, below). The whale's mass was not read.

## Whales steer round hulls and rocks (engine-added; not the original's behaviour)
Retail does nothing but push a whale apart from what it touches (above), and the whale's own path following ignores the contact. The remake
does not push a whale with a ship (no mass for it was read); a flock animal on its path instead looks 2.5 s of swimming ahead (three samples) and
turns away from a ship's collision box or a rock that its body (the exported box's half diagonal plus 1.5 u of margin) would hit, in proportion to how
deep the body is inside that clearance, then heads for its next path point again, so it rejoins the path by itself without a recorded detour. It never
slows. A body that clears it by the margin changes nothing (a ship can pass between two whales that leave the room), and a body at another height does
not count (whales are not held to the water plane: mission 2 flies them 36 above the ships). A hull that sails onto a whale pushes only the whale
out. Dragons and every other animal are untouched. Code: `environment/avoid.rs`. PROVISIONAL: the look-ahead, the margin and the turn gain are
tuned by eye; they are not read from the original.

## Teleport and overlap (engine-added; not the original's behaviour)
'Teleport Group/Unit' sets the position (the first point of the set) and nothing else in the original, so a group lands stacked and ships
teleported to nearby points interpenetrate. The remake (`rules/systems/teleport.rs`, `collision/spot.rs`): the members keep their layout round the
point (a single ship lands on it), a ship that would land inside another hull (a 1 u gap included, the same box test as ship contact) goes to the nearest
free spot found in widening rings round the wanted one, and every teleported ship is left at a full stop (speed, turn rate, rudder and the contact drift
zero). The human's ship also drops its throttle, sail order, course and destination; a computer ship keeps its order, so a tug told to follow a path
afterwards still goes. Wrecks and animals are moved as before, with no layout or nudge. A teleported tow keeps its cable.

## What 'collidable' does to the rejection list (unchecked against play, 2026-11)
The mission action 'Set Collidable' and the visibility action both rewrite each object's rejection list, not a flag: false makes it an empty
inclusion list (collides with nothing), true makes it an empty exclusion list (collides with everything). Making an object collidable therefore
also removes every other entry it held: a shell's firer exemption, a lifeboat's parent ship, the 'ignore this one' entry the mission 9 longboat
teleport adds. Setting an object invisible has the same effect on collision. Remake: `Ghost` is a plain flag, so there are no entries to wipe
(no visible effect unless a script switches collidable on for a live shell, a lifeboat or the mission 9 longboat). Hiding a ship sets
`Ghost` and showing it clears it, so a shown ship collides again even after an earlier 'Set Collidable' FALSE, as in the original
(the hide action read, 2026-12). Hidden bases and animals already drop out of contact through their own visibility.

## Land and bases (unchecked against play, 2026-10-31)

Contact with an island or a base pushes the ship's hull straight out along the horizontal normal, and nothing else: its speed,
throttle and turn are untouched, it takes no damage and makes no sound. A ship pressing into a shore therefore keeps its (avoider-
capped) speed and slides along it; one wedged bow-first is freed by the avoider's turn in place ([movement.md](movement.md)).
Remake: `collision::sail` (the old impulse response for land is gone; ships and rocks keep it until their rules are ported).

## Ships against land: the box tree (measured on retail, 2026-11-17)

Replaces the triangle test as the rule for a ship touching an island or base. Checked against 16 runs of the original (2 islands, 2 ships,
2443 logged ticks): 2441 ticks reproduced to within 0.05 u (median 0.000, 95th percentile 0.01), including a ship that bounced in a
cycle for 150 ticks. Nothing in it is fitted.

**The tree.** Every mesh layer of an island or base carries, in its mesh file, a binary tree of oriented boxes. Each node has: a centre,
three perpendicular unit axes, three half extents along them, its level (the root is 0), up to two children, and (leaves) a list of
triangle indices. The root box encloses the whole layer; a child box encloses part of its parent. Island 8 of the Diablo Strait has 47 boxes
on levels 0 to 5, 24 of them leaves (8 on level 4, 16 on level 5) with half extents of 15 to 22 u around a 139 u wide island; island 6 has
the same depth. The deepest level the contact test is allowed to use is 6, so on these islands the leaves are the contact surface.

**Where the tree is.** The tree lives in the mesh's own frame. The mesh layer sits at the island object's position plus an offset of
(scene node position - scene node pivot) in the island's frame. Island 8: node position z +0.45, pivot z -6.6, so the whole tree is 7.05 u
above the object's origin (the fit to the measurements gives 7.05 to within 0.02, and the arithmetic gives exactly 7.05). Island 6: node 0, pivot 0, no offset. Of the retail
scenes' 80 island layers and 250 base layers, 15 and 49 have a non-zero offset (none of the 12 asteroid layers). Islands tested had no rotation. Static reading (2026-11-27, not measured): each layer is tested in its scene node's world pose, the
same composed pose the renderer draws, so the object's rotation applies to the tree as to the render; the contact pass adds the layers'
pushes, the avoider stops at the first layer with contact; both stop at level 6 (Island_Mega_05's trees end at level 5). A leaf's triangle
list indexes the collision-detail mesh (model 1: 274/330/418/336 faces in Island_Mega_05's four layers, the 1358 of `collision.json`);
ships never read these lists, and a leaf's listed triangles are often not inside that leaf's box, so what the lists mean is unresolved.

**The ship's box.** The ship's physics box (its `MinExtents` / `MaxExtents`, game axes: x starboard, y bow, z up) at the ship's position and
heading, centred at the middle of the extents. Man-O-War (-3, -17, -3) to (3, 14, 6); Cutter (-2.25, -7, -1.5) to (2.25, 6.5, 2). The ship's
height above the water is 0 and it does not tilt in these runs.

**One test per tick** (after every object has moved):
1. For a node, test the two boxes on 15 axes: the node's three axes, the ship's three, and the nine cross products of one of each. A cross
   product whose squared length is below 0.1 (the two edges nearly parallel) is skipped; the others are normalised. On each axis the gap is
   |centre difference . axis| minus both boxes' extents along it. A gap above 0 on any axis means no contact for this node and its subtree.
   Otherwise the node's own result is the axis with the largest (shallowest) gap; its depth is minus that gap, and the axis points from the
   box towards the ship.
2. A leaf, or a node on level 6, that overlaps reports its own result. An inner node that overlaps tests both children and reports nothing
   when neither child reports a contact. When one child reports: that child's result replaces the node's own if it is shallower, otherwise the
   node's own stands. When both report: the two vectors (depth x axis) are added; the sum, with depth equal to its length, replaces the node's
   own result if it is shallower, otherwise the node's own stands.
3. The contact is the root's result (a layer with several mesh entries adds their depth x axis vectors; only single-entry islands were
   measured). Its normal is the unit direction, its depth the length.
4. Response: the ship is moved by depth x |cos| along the horizontal part of the normal (normalised), away from the island, where cos is the
   angle between that horizontal direction and the full normal. The island does not move. Speed, heading and angular velocity are untouched
   (as above). This runs once per tick while a contact is reported; it is not iterated within a tick and not damped, so a ship that one push
   throws into another box is pushed back next tick and can bounce from side to side (island 6: a cycle of about 15 u that the original and this rule traced identically for 150 ticks).

**Why it matters.** Leaf boxes reach well beyond the shore, and the push has a large vertical component for a ship level with a tall box.
A ship started with its centre on the coast of island 8 ended 17.6 and 24.5 u from the coast beam-on and 19.1 u bow-on; a triangle contact
gives about 3 and 14 u (half the beam, the bow length). One-tick pushes from slightly overlapping starts, Man-O-War on island 8 (heading
as the unit vector): start (-467.6, -1262.5) facing (-0.159, 0.987) ends at (-463.160, -1256.323); Cutter start (-537.6, -1278.9) facing
(0.160, -0.987) ends at (-541.17, -1271.78); island 6, Man-O-War start (318.3, -184.4) facing (-0.447, 0.894) ends at (322.87, -178.26).
These are test vectors for the rule; they need the imported island meshes.

**Remake status.** Built: `collision/tree.rs` (the rule as pure functions), the layer offset applied to the rendered mesh, the shell triangles and the tree, and the tree exported per mesh layer by `tools/export_collision.py`. Ships touch islands and bases by the tree, and the collision avoider's look-ahead tests them by the tree too (yes or no, as the original:
[movement.md](movement.md)); the course preview and shells still use triangles. PROVISIONAL: what the original's course preview tests is not read. The push runs once per physics substep rather than once per 1/30 s tick. The 12 test vectors above reproduce to 0.01 u iterating the push once per tick; four of them also through the game's own scheduler.

**What differed before.** The remake tested ship boxes against the layer's triangles clipped to the ship's height and applied no node pivot to
island meshes, so ships held a few units off the shore where the original holds 15 to 25 and islands with a pivot offset sat lower than
the original's (by 7.05 u on island 8). Not measured: rotated islands, bases and other multi-layer scenery, armed asteroids (same
detection, different shape), a ship that is tilted or not at the water level, ships starting completely inside an island.

## Measured on retail (2026-10, one glancing ram between our own ships)

Unchecked against play: ships of one alliance never damage each other by contact, so the damage below was not the ram; it
matches the Diablo Strait volcano meteors, which hit every section at once.

Headless Diablo Strait skirmish on Easy, our Navy Cutter driven past our own idle Man-O-War; both ships logged at 30 Hz and saved
before and after (section HP from the saves).
- **Not a contact either:** the Cutter (9.07 units/s, Emergency) passed the Man-O-War's port side 12.7-12.9 units from its centre
  line, slowing to 6.2 units/s and turning ~30°. Replayed against the physics boxes the two never overlapped (closest 2.5 units
  apart): the slow-down and turn were the Cutter's collision avoider, not contact.
- **Damage:** both ships lost hit points on every section during the run (Cutter −75, Man-O-War −86): meteors, not the contact.
- A head-on Emergency ram missed (passed 24 units off) and did nothing.

## Implementation

`tools/export_collision.py` exports `assets/data/collision.json` keyed by retail entity type. Scenery/asteroid boxes come directly from the collision definition, mapped to Bevy axes. Ship boxes reuse the existing `data/ships/<id>.json` physics `MinExtents` / `MaxExtents`, so inherited mods keep their collision shape; custom ships without those fields provisionally use section bounds. Static objects use indexed triangles from each layer's **collision detail level** (the `Collision LOD Level Index` of `MeshDetailSettings`, level 1 for most hulls and islands: the lower-detail model; the export converts each layer at that level), and a ship section's `geometry.json` triangles use it too (its box still spans the full-detail model). No raw WOT/MDB or executable is committed. Regenerate after mesh/exporter changes:

```sh
set -a; source .env; set +a
python3 -m tools.export_collision "$PROCYON_GAME_ROOT" assets
```

`game/src/collision.rs` owns movement/contact scheduling; `main.rs::step` remains the free-motion step. Contacts use oriented ship boxes, vertical overlap, and separating axes in the sailing plane. Mesh triangles are clipped to the ship's vertical slab before projection; high scenery does not block a ship below it. Scenario creation builds static world-space obstacle bounds/triangles once; moving/tumbling asteroid shapes are rebuilt before ship movement. Asteroid boxes use transformed 3D faces, with all eight corners included in the bounds (see [asteroids.md](asteroids.md)). Destroyed ships and hidden scenery do not collide.

Adaptive substeps limit translation to roughly half a unit (and time to 1/60 s), followed by contact separation and a normal impulse weighted by inverse WOT mass. Lateral contact velocity is retained separately from engine speed. Tests cover rotated boxes, walls, vertical clearance, momentum, non-approaching contacts, and ECS ships driving into one another/a wall. Mission 1 screenshot startup also exercises the resource/query wiring.

## Owner feedback / next validation

The owner reports that collisions do not account for weight as in the original. The current ship/ship solver does use inverse
WOT mass for both separation and linear impulse, but that does not establish faithful collision behaviour. Reproduce light/heavy
ship contacts at equal closing speeds, glancing contacts and ship/asteroid contacts; inspect linear transfer, angular response and
post-contact motion. The first implementation batch replaces immovable ordinary asteroids with finite-mass contact response
using their authored mass and relative velocity. The comprehensive follow-up adds contact-point velocity and lever-arm torque,
including angular effective mass in the impulse denominator, for ships and ordinary asteroids. Box inertia and the single-point
support-interval contact manifold are provisional. Coplanar mesh triangles are combined so centred hits do not acquire artificial
turning from one half of a triangulated face. This addresses concrete gaps, not proof of exact retail weight/handling.

Ordinary rocks now carry the same `Drift` component used for ship contact motion, separately from their rule/path-controlled velocity.
The planar inelastic impulse and separation are shared with the existing mass-weighted ship solver. Rock transforms and collider
points/triangle bounds translate together during substeps; collision movement does not rebuild or clone the mesh. A subsequent
`Setup Asteroid Belt` replaces the prior contact velocity; ordinary path ticks do not erase it. Breakup includes contact drift in
the parent's provisional inherited fragment velocity. Armed asteroid scenery remains static, as specified by its response type.

Regression coverage: the old solver failed the light-rock test by stopping the ship without moving the rock. New tests check
light/heavy rocks, relative velocity/equal opposing momentum, momentum conservation, next-frame motion, translated tumbling faces,
retail cutter/torpedo/tug mass ratios, rule-setup drift reset, and drift inheritance through breakup. Static walls/islands retain
zero inverse mass. This is still a provisional inelastic planar response, not a recovered retail asteroid response formula.

Validation: `tools/check.sh` passed (91 Rust tests, Python suite with six skips). The `--script asteroid` runtime smoke produced
`local/collision-weight-breakup.png` without ECS query conflicts. A full Mission 1 autopilot run (`--speed 16`, autokill enabled,
scratch `XDG_DATA_HOME`) completed and wrote `local/collision-weight-end.png`; frame time stayed about 16.7 ms near the ending.
This checks mission progression and runtime wiring, not manual combat or retail collision feel. Log: `local/collision-weight-mission.log`.

## Tow constraint

The rule interpreter owns tow relationships; the movement substep owns the physics. A link is a rope whose length is the distance
between the two hull centres when it forms. Each tick both hulls first run their own step, nothing in which reads the link: the
towee has no engine order, so its own forward drag brakes it and its sideways speed is damped as for any ship. Then the rope acts on
positions only: when the centres are further apart than the length, the stretch is removed along the line of centres, 25 % on the
tower and 75 % on the towee (all on the tower when the towee is pinned). Speeds are not changed by the rope. The tower's thrust
works on both hulls (divided by its own mass plus the towee's) while its drag stays that of its own mass, so its top speed under tow is
its own times mass / (mass + towee mass). Two equal hulls therefore settle at half the tower's speed, with the towee trailing it.
The rope also turns the towee about its tow point so it trails the rope: PROVISIONAL, the original's torque constants are not decoded
(the angular part of the 75 % move is used). Broken links discard their length; missing or destroyed partners exert no force.

## Explicitly provisional / unfinished

- Inelastic response (zero restitution), positional separation, lateral damping, and the planar solver are stand-ins, not a recovered retail response. Contact torque is implemented with provisional box inertia; impact damage and collision sound are not.
- Ordinary asteroid contacts are now finite-mass, but their retail restitution/torque response still needs tracing. The original never resolves rock/rock contacts (belt rocks pass through each other, docs/re/asteroids.md); rock/static push-out is not ported. Existing path motion occurs before the ship substeps, so fast moving belts still lack continuous collision detection. Whales/mines are not movement colliders in this pass.
- Docking ignores only the assigned dockee during approach/docked/departure so repairs are not broken; the original collision rejection-list rules are unknown.
  A ship waiting for a taken point (dock state 1, [docking-and-orders.md](docking-and-orders.md)) still collides with its dockee, as
  in the original: docking never adds to the collision rejection list (only shell fire, lifeboat creation and the Mission 9 teleport
  rule do), the dock routines leave the avoider's exclusion list empty, and the waiting state is an ordinary physics body, not the
  dock glide (static reading, 2026-11-27). Inside 80 units of the point (centre to point, 3D, not a hull gap) the ship only stops:
  course cleared, rudder and throttle 0, avoider reset and not run, no reverse, no hold distance, no hull clearance. It coasts on
  toward the point until drag stops it, so it can come to rest against a base's hull, pushed out every tick (Border Dispute, seed 2:
  a computer ManOWar waiting 16 s at the centre base). The battle report leaves that contact out of a ship's scenery contact
  (`smoke/report.rs` `on_scenery`). Measured in play (2026-11-28, #698; a Frigate waiting while a FastFrigate held the single point of a
  Navy base on Border Dispute): throttle 0 at 80 from the point (8.1 u/s), a coast at throttle 0 (8.1 -> 6.8 after 1 s -> 4.5 after
  3 s -> 2.3 after 6 s -> 1.2 after 9 s), a dead stop just under 1 u/s, and rest 46.3 from the point, 170 from the base's centre, clear of
  the hull; no push-out during the coast. That is the hull's own drag (thrust / mass / top speed, 0.214/s for a Frigate) and the stop
  below 1 u/s, nothing more: the remake's waiting Frigate rests 46.9 from the point
  (`docking::tests::a_waiting_frigate_cuts_at_eighty_and_coasts_to_rest_as_in_retail`). Not measured: a ManOWar. Its drag is lower
  (0.16-0.18/s), so it coasts further, and its hull is longer, so resting against the base is plausible for it in the original too.
- Obstacle avoidance for AI ships: the original's avoider, see [movement.md](movement.md#collision-avoidance-read-from-the-originals-code-2026-10-31).
- Course preview (`course.rs`) is clipped at the first pose whose box touches visible scenery (`collision::clear_prefix`). It still uses free motion (no drift, no steer-away) and 0.1 s samples, so very thin walls can be stepped over in the preview.
- This is discrete contact, not continuous collision detection. Extreme modded speeds/very thin modded boxes and ships spawned completely inside a closed island are not validated. Large fleet/contact stress tests and all 13 missions' changed routes still need playtesting.

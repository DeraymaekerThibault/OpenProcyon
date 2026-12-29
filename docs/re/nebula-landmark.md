# Nebulae and the Clarke landmark

Sources: `World/SinglePlayer/Mission*.twt` and `World/*.twt` (rule `*State Init* Setup Nebula`, point sets, polygons), `WorldObjects/Terrain_Nebula.wot`,
`Effects/Nebula.eft`, `BD_Meshes/OvalNebula_Layer1.mdb`, observed behaviour of the original game and the retail
`SavedGames/*.twt`. Already in the repo: `tools/export_nebulae.py` (per-map `nebulae`), `assets/fx/Nebula.json`, `assets/models/scenery/OvalNebula.glb`,
`game/src/nebula.rs` (mesh-shifting renderer), `game/src/nebula/weather.rs` (what a nebula does to ships), `game/src/environment.rs` (sensor occlusion). Uncertain parts are PROVISIONAL.

## 1. How a nebula is defined

A nebula is **not** a placed mesh. Each map/mission contains:

1. A world object `Terrain_Nebula` (a `Terrain_Nebula.wot` entity: no render entity, null collision, a unit bounding sphere, and a
   nebula custom-info block). The WOT only holds: minimum lightning spawn distance from ships 50, minimum bolt length 100,
   max lightning spawn z amplitude 200, meteor hit chance modifier 80, three damage-potential tables (lightning, wind, meteor: per hull type
   chance of critical/fire, initial fire strength, damage bounds) and the three ambience sounds (`Ambience_Nebula`, `Ambience_SolarStorm_Loop`,
   `MeteorStorm_Inside`).
2. A rule action `*State Init* Setup Nebula` that binds the object id to a named configuration. Its fields (all exported verbatim to
   `assets/maps/<id>.json` -> `nebulae[]`): `New Nebula Name`, `Polygon Name` (a TWT *volume*: a 2-D polygon in game x,y), `Nebula Cloud Effect
   Name` (`Nebula` or `EFFECT` = none), `Nebula Cloud Point Set Name`, `Solar Storm Effect Name` / `Point Set`, `Meteor Shower Effect Name` / `Point Set`,
   `Lightning On/Off` + `Lightning Blast Recharge Time`, `Meteors On/Off` + `Meteor Strike Recharge Time`, `Rotational Winds On/Off` + `Wind Magnitude` +
   `Solar Storm Wind Damage Frequency`, `Nebula Cloud Energy Drain On/Off`, `Nebula Occlusion On/Off`, `Ambient sound max distance`.
   Other actions: `Make Nebula into a Meteor Shower`, `Set All Nebulas To Trap Objects`, `Set All Nebulas Fadeout Distance`; condition
   `Unit Is Within Any Nebula`.
3. A **point set** (`Nebula Cloud Point Set Name`): a list of `(position, magnitude)`. Each point spawns one cloud instance; **magnitude is the
   drawn cloud's radius in world units** (the gameplay radius comes from the polygon, section 3; PROVISIONAL, matches the original's use as the effect's radius variable `SET_MESH_RENDER_INFO_RADIUS`). Clarke has one point:
   centre (-0.42, -65.94, 4.0), magnitude 381.0, polygon `Clarke`, effect `Nebula`, energy drain TRUE, occlusion TRUE, lightning/meteors/winds off,
   sound `Ambience_Nebula` with 300 max distance.

Other missions using the same cloud effect: 4 (Calyan Nebula), 5, 7 (also solar storm + meteor storms), 8 (+ meteor storms), 9 (Big Nebula),
11 (two) and the skirmish maps Border Dispute (Boranaz) and Convoy Raid (darkwhorl). Solar storms (missions 3, 7) use the `SolarStorm` effect on the
`GeoSolar_Layer1` mesh; meteor storms use `MeteorStorm.eft`. `GeoNebula_Layer1.mdb` exists but no effect references it.

## 2. How it is drawn (retail)

`Effects/Nebula.eft` is one `GenericParticleSystem` primitive, "everlasting", with exactly one particle that is a *mesh particle*:
- Mesh `OvalNebula_Layer1` (387 vertices, bounding box +-(1, 0.7, 0.99), a squashed ovoid; texture `Nebula_alpha` -> our GLB material `Nebula_alpha.tga`).
  The effect variable `SET_MESH_RENDER_INFO_RADIUS` scales the unit mesh to the point-set magnitude.
- `USE_SHIFTING` true: the mesh vertices wander every tick. Parameters in the EFT (`CHUNK_DATA_SHIFT_*`, ...: noise 0.1, normal noise 0.8,
  attract 0.9, difference pull 0.1, constrain 3.5, scale limits 1.0..1.15, come-back distance/multiplier, neighbour distance, size multiply 100,
  texture spin 0.3). The original scales the "noise" family by 0.001 on load (0.001). The update is already
  reproduced in `nebula.rs` ("breathing" scale per vertex pulled toward a random neighbour, small random offsets with a come-back phase, UV spin).
- `FADE_EDGES` true: a boolean stored in the render info and passed on to the mesh draw call. The
  actual shading rule (almost certainly alpha by normal-vs-view angle) was not recovered. PROVISIONAL: `nebula.rs` uses |dot(view, radial)|.
- Colour fader: RGB loops over 0..3.7 s (R 0.8->0.9->1.0->0.8, G 1.0->0.9->0.7->1.0, B 1.0->1.0->0.9->1.0), alpha constant 0.5.
- Blend: source ONE, destination ONE (pure additive), render pass 1 (a late/transparent pass; with unlit additive the texture gives the purple-white
  look seen in the reference video).
- Ambient loop: `Ambience_Nebula`, silent beyond `Ambient sound max distance` (provisional falloff).

The reference footage shows a large purple-white luminous cloud at Clarke, which is exactly this additive, textured, shifting ovoid.

## 3. Gameplay behaviour recovered from the original

Remake: `game/src/nebula/weather.rs` (lists, slow-down, trapping, weather, wind); the setup's centre, radius and inside test are
`nebula::Nebula` (`contains`, `polygon_holds`). Every roll below takes the next value of the battle generator (docs/re/tick.md).

- **Setup**: `*State Init* Setup Nebula` is applied once at map load (the shipped scripts hold it in the initial rule and in the
  environment block). It binds a polygon and builds three cloud records (cloud, solar storm, meteor shower; the kind comes from which
  effect name is set) and stores: drain flag, occlusion flag, lightning on + recharge, meteors on + recharge, winds on, wind strength
  = authored `Wind Magnitude` x 1000, wind-damage period. Every nebula has an inside list and a left list. Remake: built from the
  exported `map.json` `nebulae` entry when the battle starts; the rule action itself does nothing at run time.
- **Centre and radius**: centre = the centre of the polygon's bounding box (x, y) at the nebula's own height; radius = the largest
  distance of a vertex from it. (The point-set magnitude is only the drawn cloud's size.) The nebula's own height is its object's
  height (`map.json` `pos`, 0 without it); every retail nebula object sits at z = 0 (the World and SinglePlayer `.twt` placements, #976).
- **Membership**: whenever more than 1.5 s of game time has passed since the last refresh, a nebula rebuilds its inside list from
  ships and from bases/islands only (mines, shells, rocks, dragons and other nebulae are never listed). The previous inside list is
  first copied to the left list and the inside list emptied; an object found inside is appended to the inside list and erased from
  the left list; whatever stays on the left list is outside. Inside = 3-D distance to the centre under the radius AND (x, y) inside
  the polygon. Polygon test: rejected first when the point is farther than 10 x the longest polygon edge from the vertices; then a ray
  crossing count (retried at another angle when the ray runs near-parallel to an edge), odd = inside. Remake: ships in creation
  order, then bases and armed islands (`combat::ArmedBase`); unarmed islands are not listed, nor destroyed ships or ships the rules
  hide (PROVISIONAL). The crossing count is `Region::contains` (half-open, needs no retry). PROVISIONAL: "from any vertex" is read as
  "from every vertex", and the clock starts at the battle start, so the first refresh comes after 1.5 s (46 ticks at 30 Hz).
- **'Unit is Within any Nebula'** takes the FIRST unit of the group and is true when its id is on the inside list of any nebula; no
  polygon test of its own. So it turns true at the first refresh after the unit enters (up to 1.5 s later) and stays true while a
  trapping nebula holds it. Mission 3's storm cutscene ("Start NIS 2") starts once the travelling storm has caught the ship: with the
  ship waiting at (600, -1050) the storm (50 units/s along its path from its own position) covers it 20.3 s after the trigger.
- **Slow-down** (only while the nebula's drain flag is set): each tick every ship on the inside list gets factor = clamp(1 - 3-D
  distance to the centre / radius, 0, 1); ships on the left list get 0. The factor (saved as the ship field `Nebula Slow Down Factor`;
  observed saves 0.25-0.56) is one of the four (1 - x) multipliers on both thrust and top speed (docs/re/movement.md). Hulls whose
  engine type is Dark Matter are skipped; Solar Sail hulls are slowed. Remake: `Ship::sail_energy` = 1 - factor; a ship keeps the last
  factor a nebula gave it; the exemption reads the ship's `engine` (`"Dark Matter"`), and the remake-only `fuel` flag is retired.
- **Trapping** ('Set All Nebulas To Trap Objects') sets a per-nebula flag on every nebula. While set, each refresh appends the whole
  left list back to the inside list and empties it, so every object that was ever inside stays; every listed object with a physics
  body is moved each tick by the nebula's own displacement since the last tick (zero for a nebula that does not move); the wind swirls
  by 36 degrees instead of 60. Remake: the carry applies while the flag is set (the rule text puts it under trapping), to ships only
  (PROVISIONAL: bases do not move).
- **Lightning** (lightning on): when more than the authored recharge period has passed (no floor; shipped 0.05 s in mission 3, 2 or
  20 s), one draw; a bolt when bit 2 of its raw 32-bit value is set (one pulse in two). Point sampler: per try one draw per polygon
  vertex (the weights) and one for the height; the point is the weighted mean of the vertices, its height uniform within 200 of the
  nebula's (the WOT's spawn z amplitude, an offset along the nebula's up axis per bolt end, #290, #913; the remake's nebulae are not
  tilted, so that is the world's up). A point is retried while within 50 units of any object on the inside list, at most 50 tries (the 50th is used anyway). The
  second point is sampled the same way, again up to 50 times while closer than 100 to the first; the last try is used even if short.
  The segment is tested against the triangles of the ships on the inside list; the hit nearest the first point takes lightning damage
  on its nearest section. The bolt effect plays whether or not it hits. Remake: the hit is `combat::ship_segment_hit`; a missing bolt
  plays its effect at the segment's middle (PROVISIONAL). Not retail: the sheet-lightning flicker and sound inside a storm, kept as
  presentation (cosmetic draws, no battle roll).
- **Meteors** (meteors on): when more than the authored recharge period has passed (no floor; shipped 0.05 to 4 s), each ship on the
  inside list (ships only, not bases) takes one draw u and is hit when u < 2 x R / 80 (the WOT modifier); one more draw picks the
  section (the generator's value as a signed integer, modulo the section count, absolute value; any section, dead or alive), which
  takes the meteor damage table of its material through the normal hit routine. A ship of R 20 is hit one pulse in two; the Navy
  Frigate (R 18.038) 45.1 %: in mission 2's storms (period 0.4 s, a pulse every 13 ticks) about 1.04 hits a second.
  **R is the ship's render bounding sphere**, not its authored collision sphere (`sphere`) nor the remake's `class.radius`. It is
  built from the ship scene's mesh layers in scene order: each layer's sphere is its vertices' axis-aligned box (centre = box centre,
  radius = half the diagonal), moved by the layer node's position minus its pivot (no shipped ship layer is turned); the spheres are
  merged one at a time: the larger is the base (r_big, c_big), the other (r_small, c_small), d = |c_small - c_big|; if
  d + r_small > r_big the radius becomes (d + r_small + r_big) / 2 and the centre moves from c_big toward c_small by the growth,
  otherwise the base is kept. Checked against the original for seven classes (#977): Navy Cutter 16.427, Navy Man-O-War 21.549,
  Navy Heavy Escort 17.490 (its pivots change the result), Pirate Assault Cutter 19.520, Pirate Barque 15.842, Pirate Schooner
  10.998, Pirate Gunboat 9.628. By the same rule: Navy Sloop 12.957, Frigate 18.038, Fast Frigate 17.219, Minelayer 20.946, Tender
  20.210, StarHammer 23.942, Assault Cutter 20.265, Pirate Galleon 19.824, Procyon Frigate 23.259, Procyon Man-O-War 30.915.
  Remake: the importer writes it as `ship.json` `render_radius` (`tools/export_combat.py` `render_radius`); a mod that leaves it
  out gets it from its model's mesh nodes in node order (`data::ships::model_render_radius`).
- **Wind damage**: on its own authored period (the same clock: it fires when more than the period has passed, so a period of 0
  fires every tick), every ship on the inside list farther than 0.05 x radius from the centre (3-D) has every cloth section hit once
  with the wind table (only cloth: the table's wood and iron rows are never used). No sphere or polygon test beyond list membership.
  Checked against the original (#977): at Normal a Man-O-War's sails lose 3 hit points a hit, every 1.023 s (31 ticks) at period
  1.0 and every tick at period 0. Missions 7 and 8 author their wind storms ("Meteor Storm 1-4") with winds on and period 0, so a
  200 hit point sail there is gone in about 2 s.
- **No furl rule**: mission 2's briefing line about furling the sails is flavour. No command furls sails and no weather rule reads
  throttle or sail state; sails suffer most in a meteor storm only because cloth has the largest meteor table entry.
- **Wind force** (winds on), each tick, for each listed ship inside the sphere and polygon and beyond 5 % of the radius: the vector to
  the centre is turned about the vertical by 36 (trapping) or 60 degrees, normalised and scaled by the wind strength (authored x 1000,
  shipped 12 to 100), and the nebula object's own velocity divided by the tick (1/30 s) is added (zero for a nebula that does not
  move): F = strength x turned unit vector + nebula velocity / tick. F goes through the shared field routine (docs/re/effects.md
  "Black holes"): horizontal acceleration |F| x g / mass along its horizontal part. A torque kick follows: 8 x F x u (one draw per
  ship per tick) applied 10 units from the ship toward the centre through the force-at-point routine (turn acceleration = lever x
  force / (mass x (width² + length²) / 12), limited to ±60). Remake: `weather::wind`, between `field::forces` and `field::integrate`,
  with `field::ship_response` and `field::yaw_push`. PROVISIONAL: the sense of the turn (counter-clockwise seen from above) is not
  checked; the vector to the centre is taken in world axes (the original builds it in the nebula's own frame, the same for the
  unrotated shipped nebulae); ships the helm does not steer (pinned or docked) take no turn, as with the current's yaw push.
  The issue (#957) writes the ship's response as min(0.31546 x hull box height, 0.0005 x mass), the effects.md routine as the box's
  forward extent; the remake uses the one shared routine (forward extent) until the term is checked.
- **Camera effect**: the world saves `DATA_NEBULA_CAMERA_EFFECT`, `..._FADE_IN_TIMER`, `..._SPIN_TIMER`, `DATA_NEXT_NEBULA_CAMERA_EFFECT`:
  when the camera is inside a nebula the original fades in a full-screen/spinning overlay (unchecked against play, 2026-11; not measured; textures not read).
  The camera counts as inside a cloud when its squared distance to a cloud point is under ((50 + radius) x 1.03)² (not the polygon); the nearest such cloud wins.
  Overlay kind 1 for a nebula cloud, 2 for the other weather kind, 0 outside. A change of kind fades the old overlay out over 0.5 s, then the new one in
  over 0.5 s (a first entry fades in at once). The overlay is one or two scrolling cloud textures over the whole view; two drift vectors do the 'spin':
  each tick position += velocity, velocity += -0.003 (first) or -0.005 (second) x the unit vector of the position. Presentation only; not built.
- **Computer captains**: every nebula object (cloud, storm or meteor) is a sphere obstacle for the collision avoider; a nebula object
  has no collision shape, so it is the default unit bounding sphere: radius 1 around the nebula object's own position (not the polygon
  centre). Remake: `nebula::avoid_spheres` feeds `ship::flee`, the sphere at the `map.json` nebula's `pos` (the object's placement,
  #976; moved with the nebula); a nebula without `pos` (an older import, a mod) uses the polygon's centre. On most retail nebulae
  the two points are within about 90 units; on three they are far apart: Border Dispute's Boranaz Nebula (object at the origin,
  about 1540), Red Rover (about 380) and Storm Front (about 330). `Nebula Occlusion` blocks sensors/line of sight through the polygon
  (`environment.rs`).
- Damage tables: lightning, wind and meteor strikes use the separate `Terrain_Nebula.wot` potentials exported to `data/nebula.json`,
  applied through the shared damage pipeline. For cloth, wind is 5-7 damage versus lightning's 15-40; for wood, meteors are 5-10.
  The mission 3 `storm-m3-damage` smoke uses the 45 % hull floor (`Invulnerable Percent` 0.45) from its retail trigger rule.
  Weather kills: the nebula has no owner here, so nobody is credited.

## 4. Status in the remake / discrepancies found

- Clarke is already drawn: `game/src/nebula.rs` (`spawn` per map `nebulae`, additive unlit mesh with the vertex-shifting sim). `docs/re/campaign.md`
  ("Clarke and space whales") still describes the older static `environment.rs` rendering; it is
  stale.
- **Bug**: `game/src/main.rs` lines 408-409 call `nebula::spawn(...)` twice in a row, so every cloud is drawn twice (doubled additive brightness,
  double simulation). Remove one call.
- Cloud size/placement is data-driven and correct for Clarke; the look (brightness, fade) still needs a side-by-side with the reference video frame
  at 8:25-9:23 (Mission 1 reference footage). Radius = magnitude and FADE_EDGES are PROVISIONAL.

## Etherium currents

`*State Init* Setup Etherium Current` binds a mission path (missions 3, 4, 10).
Force (#961, unchecked against play), with `Terrain_Etherium_Current.wot` Magnitude 25000 and Radius 60: each
tick, for each visible ship or torpedo, over every segment of the path (point i-1 to point i, its ends included) find the
closest point of the segment to the object; if it is closer than the radius, add (point i - point i-1) x (1 - d / 60) to a sum.
The vertical part of the sum is dropped; a zero sum means nothing. Otherwise the sum is normalised and the force is Magnitude x
that unit vector, through the field routine of docs/re/effects.md "Black holes" (horizontal part, response g over mass, the
separate field velocity and its 0.1 snap): a = 25000 x min(0.31546 x bow / mass, 0.0005) for a ship, at most 12.5, and
25000 x 0.6 / mass for a torpedo. Then a yaw push on the hull: a force of 0.1 x 25000 x |cos| of the angle between the push and
the hull's forward axis, in the push direction, applied 10 units ahead of the hull's centre; the turn acceleration is lever x
force x sin(angle) / (mass x (width² + length²) / 12), a rigid-box torque whose sign is that of the 2-D cross product (the bow
turns toward the push), added to the tick's turn acceleration and limited to ±60, the same routine and limit as ship contacts.
Remake: `environment::Current` (`flow`, `push`), applied by `field::forces` (the yaw push `field::yaw_push`, box and limit
`collision::turn_accel`). The mission rule `OP Etherium Current` (not retail) still scales the magnitude, sets the lane's
radius and switches the current off. PROVISIONAL: torpedoes get no yaw push here (the remake has no box for a torpedo); the
distance is the 3-D one, so a path authored high above the sea reaches less far. The visual was incorrectly treated as
particles, so nothing rendered.
`EtheriumRiver.eft` has two `River` primitives accepting `SET_POINTS` and `SET_WIDTH`, with the retail `Current` texture.
The original's river effect takes the path points, builds lateral pairs around the path using the supplied width and
advances varying texture offsets. The remake now draws two continuous additive textured strips on the path in `environment.rs`,
with repeating UVs scrolling downstream. Currents flow from the first authored path point toward the last: in Mission 4, Nelson's fleet
leaves "to the frontier" on 'Nelson exit route', which runs inside 'Mucullough path' in the same order (an earlier reversal based on a
Mission 3 playtest was wrong). Missions 3 and 10 follow the same convention. Width = twice the force radius and the UV repeat/speeds remain provisional;
exact retail spline sampling, oscillation and blending are not recovered. No particle emitter is spawned per path point.
The `current-m3` smoke confirms both mesh layers and changing UV offsets; `local/mission03-current.png` is the Classic visual check.
One mission 10 setup references absent path `ebend`; it remains empty rather than inventing a route.

## Implementation plan

1. `game/src/main.rs`: delete the duplicate `nebula::spawn` call (1 line). Add a regression test (cargo test in `nebula.rs`/`main.rs`) that the number of
   `Cloud` entities after setup equals the number of cloud points in the map JSON.
2. `game/src/environment.rs`: replace the time-based energy drain with the retail *depth factor*: inside = 3-D distance < magnitude AND (x,y) in the polygon
   (`volumes[Polygon Name]`); `factor = clamp(1 - d/r, 0, 1)`; use it as the sail-power/speed reduction (keep it separate from permanent damage; keep a
   clearly named PROVISIONAL constant for how it scales speed). Optional `IsTrapping` (`Set All Nebulas To Trap Objects` action) and a rule hook for
   `Unit Is Within Any Nebula` using the same membership test (shared with the sensor occlusion). Tests: membership, factor monotonic with depth, polygon
   edge case; keep the existing energy/occlusion tests adapting to the new function.
3. `game/src/nebula.rs`: move the FADE_EDGES alpha into a vertex-colour system parameter, then compare to a reference frame and tune only that
   one function; add the camera-inside overlay (full-screen tinted quad that fades in with the `NEBULA_CAMERA_EFFECT` timers) as a separate small
   system once a reference frame is available. No exporter change is needed (all data is already exported).
4. Later: lightning/meteors/winds for missions 2, 3, 7, 8 using `Terrain_Nebula.wot` damage tables (needs `tools/export_nebulae.py` to export those
   tables), AI path avoidance (`TYPEAVOID Nebula`).
5. Docs: update `docs/re/campaign.md` Clarke section to point here after the code lands.

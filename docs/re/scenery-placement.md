# Island/base placement: height and orientation

## Status

**Implemented:** retail matrix convention and full scenery orientation; scenery placed by its scene's root node offset (section 2,
replacing the earlier first-dock height workaround); every scene node posed with its rest rotation under its whole parent chain (#964,
"Ship models"). **Still provisional:** which point of a point node (dock, gun) the original uses, and a mesh name used twice in a scene.

Evidence comes from the current exporters/runtime, the owner's retail WOT/MSB files read-only, all exported `assets/maps/*/map.json`, and observed behaviour of the original game, described in our own words. No new side-by-side retail comparison was made.

## 1. Orientation: two confirmed faults, now corrected

The map exporter preserves all nine `Orientation Matrix33` values and all position coordinates. Previously the runtime:

- Used only `atan2(rot[3], rot[0])` for ordinary scenery, discarding pitch/roll; only wrecks used a full matrix.
- Interpreted the serialized matrix as row-major. This reversed upright scenery yaw and also affected campaign ship/animal headings.

### Retail convention is now established

The original multiplies a vector by a stored matrix taking output X from stored elements 0, 3, 6; Y from 1, 4, 7; Z from 2, 5, 8. Island occlusion polygons are placed with that orientation plus the object position.

Serialization resolves the previous uncertainty:

- The Matrix33 text reader takes nine sequential floats and stores them **without transposition**.
- The writer emits stored elements 0 through 8 in that same order.

Thus TWT contains **retail matrix columns**, not rows. `scenario::game_rotation` now constructs those columns and converts axes with `C M Cᵀ`, where `C(x,y,z) = (x,z,-y)`. All scenery uses the full rotation, shared by mesh roots, guns/docks and collision construction. Campaign ship, whale and dragon yaw is derived from the correctly transformed forward axis; living units retain their existing planar motion model. The campaign stand-in ship's synthesized matrix was updated too.

### Affected authored tilts

Catalogue scan: **637 Base_/Island placements, 76 distinct types, seven non-yaw placements** (threshold 0.0001). The tutorial pair duplicates content:

| Map | Object type / ID | Previously lost orientation |
|---|---|---|
| `basic_tutorial`, `tutorial` | `Island04` / 51 | Small tilt; map Z=5 |
| `mission03` | `Island14` / 22 | Tilt; map Z approximately -5.002565 |
| `mission13` | `Island_Rocky_04` / 17 | Large tilt (`rot[8]=0.559193`) |
| `mission13` | `Island_Rocky_05` / 157 | Near-inverted (`rot[8]=-0.99749`) |
| `storm_front` | `Island_Rocky_07` / 21, 24 | Near-sideways (`rot[8]=-0.017452`) |

The correction also changes yaw on otherwise upright scenery and campaign units. Mission approaches and NIS compositions therefore need renewed owner playtesting; old screenshots are not a parity reference for the corrected convention.

## 2. Height and place: the scene's root node

The original places a scene's root node like every other node: at its position minus its pivot (the rule of "Ship models" below,
applied to the root too). Everything the importer writes for a scene (meshes, docks, guns, boarding and effect points, collision)
is in the frame under the root, so the whole object moves by the root's offset. `tools/export_scenery.py` writes, per world object
type, `scene_origin` = root pivot minus root position (game axes) to `data/scenery.json`, and `scenario::scenery_transform` places a
map object at

```
placed translation = converted TWT position - placed rotation * scene origin
scene origin = the object's own scene_origin (map.json), else its type's (data/scenery.json), else 0
```

No retail scene's root is rotated; a rotation would not be applied (the exporter logs one).

**Evidence (retail data, read by the importer).** The root offsets reproduce, independently, the per-base corrections the earlier
first-dock workaround had found by playtest: AbandonedCamp +17.2, SmugglersCamp -27, Safetytown -2, Whocaresville -4.5, Depot -1,
MiningCamp -1.75, Procyon1 -1, Grant -0.8, Dolinor +1 (the root's z, against the first dock's height). Mission 4's `Island_Mega_01`
(no docks, so the workaround never moved it) is placed at altitude 80 with a root pivot of 57: it sits at 23, where the RLS Yorkshire
is run aground on it; the tutorial places the same island at exactly 57. Several roots are horizontal too, and the map-authored ships
next to those bases confirm them: Bayles Stand's RLS Flyer is 44 from Montgomery's dock without the root offset and 4.9 with it;
Mission 3's player ship 66 and 25 from it; Mission 5's Waystation Grant player 114 and 50 from Grant's dock. Grant's mesh spans x
-141..263 about its origin, centred by its root's -75.

| Type | `scene_origin` (x, y, z) | First dock after it (z) |
|---|---|---:|
| `Base_AbandonedCamp` | (0, 0, -17.2) | 0 |
| `Base_SmugglersCamp` | (0, 0, 27) | 0 |
| `Base_Safetytown` | (0, 0, 2) | 0 |
| `Base_ShipyardFreemason` | (0, -1.4, 59.55) | -0.25 |
| `Base_PortIvy` | (-60, 0, 57.5) | -0.58 |
| `Base_Grant` | (75.1, 0, 0.8) | 0 |
| `Base_Dolinor` | (-47, 25, -1) | 0 |
| `Base_Montgomery` | (5.4, -42.9, 0) | 1.39 |
| `Base_Whocaresville` | (-15, 0, 4.5) | 0 |
| `Base_PirateStockade` | (0, 0, 3.75) | -2.5 |
| `Island_Mega_01` | (0, 0, 57) | no docks |
| `Island07` | (-23.75, -10.25, 17.25) | no docks |
| `Terrain_BlackHole_Big` / `_Med` / `_Small` | (0, 0, 32.5) / 18 / 9 | no docks |

PROVISIONAL: the few bases whose first dock now sits 0.25 to 2.5 off the flight plane (Stockade, Montgomery, PortIvy, Shipyard,
Pirate 0.1, Regina 0.65) are taken as the original's own placement, not corrected. Docking reaches them from the flight plane.
A live ship is placed by its own transform; its model carries its root's offset instead (see "Ship models").

**Points move with their mesh layer.** Each mesh layer is placed at its scene node's position minus its pivot (the layer offset,
read and measured for collision, see [collision.md](collision.md)). A dock or gun point stored in that layer's frame moves by the same
offset; a point under the scene's root node does not move. Before this, the mesh moved but its docks did not, and the first-dock
workaround then lowered the whole island a second time. Border Dispute's central island (`Island_Large01`, layer offset z -29.25,
dock at 29.25 in the layer's frame) sat 58.5 below its map altitude instead of 29.25; Sloggoville and Safetytown sank by about 5 and 7.
With the dock moved, `Island_Large01` and Sloggoville have their first dock at 0, so the workaround no longer shifts them.
Assumed, not read from the original: that the original's dock is at the flight plane (it is where the layer rule puts it).
Boarding points of bases and islands follow the same rule (the node's own position moved with its layer). They used to come from
the ship rule (scene chain minus the first section's position), which left them 6 to 25 off the model and on several bases about 14
to 20 below the flight plane, out of the 15-unit boarding range of a ship alongside. Ambient effect points (fire, smoke, lighthouse beams) follow it too; of the shipped
scenes only the lighthouse's beam moves (8.6 down, from above the tower's top into the lamp). Flag points on bases and islands are
not used: only ships fly flags in the remake.

Since #964 every node is posed under its whole parent chain with its rest rotation (`mdb_to_glb.scene_poses`, "Ship models"), not only
its immediate layer's offset: a crane arm's sub-layers (Grant, Montgomery, Pirate, Procania, Procyons, Shipyard, the Pirate multiplayer
bases) now sit on the arm instead of near the base's origin, turned layers (cranes, windmills, the Iron-clad mines' wheels) are drawn
turned, and their collision boxes turn with them. Norville's windmill is 6.5 lower: its tower layer's offset now carries it. A point
node (dock, gun, boarding or effect point) sits at its own position in its parent's frame. PROVISIONAL: the node's origin (position
minus pivot) would put four base docks with a pivot (Depot, Dolinor's two, Pirate Stockade) 1 to 5 units off the flight plane; their
position puts them on it, and no other point has a pivot except one Navy tow pair. A mesh layer that is the scene's only node (the
black holes) is the root: it is placed once, by `scene_origin`; it was placed twice before (32.5, 18 and 9 too low).

## Ship models

When the original builds a model, it places every scene node, mesh layers included, at its position minus its pivot turned by its
rest rotation (yaw about up, then pitch about starboard, then roll about forward) in its parent's frame, and everything under a node
moves with it (#964). This is the rule animated layers use, applied to every node at rest. Checked against one retail frame: a Navy
Tug sits wholly above its selection compass.

Ships use it like scenery: the model (`mdb_to_glb --offsets`), its hardpoints, its section hit meshes and its debris pieces are all in
the model frame, which is the frame of the ship's own data (physics box, bounding sphere, tow and flag points under the root). A
destroyed section's `...Damage_LayerN` mesh takes the place of the layer it replaces.

| Ship | Layer offset (x, y, z) |
|---|---|
| Navy Tug | (0.06, -0.11, 4.61) |
| Navy Cutter | (0, -0.48, -1.78) |
| Navy Fast Frigate | (0, -0.94, -1.30) |
| Navy Tender | (0, 2.09, -0.34) |
| Procyon Barge | (0, 7.65, 0) |
| Civilian Merchant | (0, 0, -2.87) |

Before, ship models kept each layer in its mesh's own frame and moved the points by the first section's position instead: the Tug's hull
sat 4.61 below its tow, flag and boarding points and its physics box, so the selection compass cut through it, and the Cutter's whole
model sat 1.78 above its data. No ship layer has a rest rotation except the Procyon Refueling Station's four chained layers, which are
drawn turned since #964; many plain nodes have one (gun mounts mounted upside down or on their side), which only the model's empty
nodes carry: guns keep their own `yaw` and `rot` in `ship.json`, plus their parents' heading (none on retail ships).

The scene's root node is posed like any other and sits under the ship's own transform, so the whole drawn ship, its guns, hit meshes,
engine, wake, flag, tow, dock and boarding points move by the root's position minus its pivot against the ship's own data (physics box,
bounding sphere), which stays (#964; `mdb_to_glb --with-root`, `export_combat`). 19 ship classes (17 scenes) have a root offset:

| Ship | Root offset (x, y, z) |
|---|---|
| Weapon Barge (`Ship_WeaponBarge`, the tutorial's) | (0, 13.62, -1.98) |
| Navy Legacy | (0, 2.35, -0.815) |
| Procyon Destroyer (and Fast Turn) | (0, 0, 1.92) |
| Navy Minelayer | (0, 1.71, 0) |
| Navy Assault Cutter | (0, -1.425, -0.875) |
| Procyon Tender | (0, 0, -1.2) |
| Navy Weapon Barge | (0, 0, 0.99) |
| Pirate Carrack | (0, 0, -0.82) |
| Pirate Assault Cutter | (0, -0.795, -0.7) |
| Pirate Weapon Barge | (0, 0, -0.75) |
| Procyon Barge | (0, 0, -0.55) |
| Procyon Sloop | (0, 0, 0.41) |
| Civilian, Pirate, Procyon Lifeboat | (0, 0, 0.233 / 0.225 / 0.13) |
| Procyon Dreadnought (and Feather), Cruiser | (0.06, 0, 0), (0.025, 0, 0) |

A debris piece is drawn in its hull's model frame, the hull's root offset included. PROVISIONAL: the piece's own scene root (most have
one, e.g. the Navy Frigate's pieces z -1.36) is not applied: where the original places a piece's scene against its hull is not read,
and this keeps the piece where its layer was drawn. A piece shared by hulls with different root offsets (the Navy and Pirate
Assault Cutters' mast) is written once per hull under a moved root (`models/debris/<piece>_<hull scene>.glb`).

## Mesh colours and translucency
(Static reading of the original, not yet checked on a running game; #124.) All world meshes share one render setup:
- **Vertex colours** are used. Each MDB vertex's colour bytes run R, G, B, A (the little-endian u32 is 0xAABBGGRR) and become the
  vertex's diffuse colour; lighting is on, with ambient, diffuse and specular from the vertex colour and emissive from the material
  (black in every file). Pixel = texture x lit vertex colour x a per-object tint, colour and alpha alike. 729 of 1395 MDBs have tinted
  vertices: mostly the `...Damage_LayerN` and wreck meshes, whose dark tint is their burn. Unchecked: the setup also names a
  hemispherical-lighting shader (two sky colours mixed by the normal) as its first choice; which path runs in practice is not settled.
- **Material colours** (four RGBA colours per material: diffuse, ambient, specular, emissive) have no visible effect on world meshes,
  so the grey of the 276 `NULL` materials and the green of the tug and wrecked carrack do not show.
- **Texture addressing**: after its colours a material record holds the U and V addressing, 0 wrap, 1 mirror, 2 clamp (751 materials
  clamp, 48 mirror, the rest wrap).
- **Translucent meshes**: the byte just before the record stream's tag table at the end of an MDB is 1 in 53 files (nebulae, the
  selection compasses, wreck layers, camp and depot layers). Such a mesh is left out of the opaque pass and drawn after the opaque
  world, sorted farthest first, alpha blended with depth writes still on. Fading meshes (object alpha below 1) come after that.
- **Sails** are opaque: mesh alpha = texture alpha x vertex alpha (always 255) x the object's fade, and no sail texture uses DXT1's
  transparent texel.

Remake (`tools/mdb.py`, `tools/mdb_to_glb.py`): `COLOR_0` (linear RGBA, so the product with the texture equals the original's
gamma-space multiply) on meshes with a tinted vertex; glTF samplers for clamp and mirror; a translucent mesh's materials with
see-through texels are blended (its opaque texels look the same with depth writes on, and Bevy's blended pass writes no depth, so
they stay opaque); the 0.75 sail opacity is gone. Lighting is Bevy's PBR on the textured, vertex-coloured base colour.

## Validation and remaining acceptance

- Default `tools/check.sh` passes: matrix/scenery regressions, all shipped dock-datum tests, Mission 2 abandoned-island approach and Coventry/Norville dock/repair tests pass. The retail-enabled Python gate exposes an unrelated unchanged critical-chance assertion; see [visibility.md](visibility.md) for the exact validation limits.
- The matrix regression checks all three transformed retail axes for every object in Storm Front, Mission 13, Mission 3 and the basic tutorial, including sideways/inverted orientations. This checks handedness and full rotation, not just self-consistency of yaw.
- Focused Storm Front runtime screenshot: `local/scenery-rotation.png`. Ignored scratch mod `local/scenery-smoke` moves the starting ship near island 21 and removes nebula drawing to inspect scenery. The isolated run completed; an earlier unmodified-nebula attempt captured a frame but timed out before normal screenshot-driver exit. This is a rendering smoke, **not a retail visual comparison**.
- Shared sight ECS/HUD smoke completes in both presentations; see [visibility.md](visibility.md).

**Next:** playtest the maps the root rule moves (missions 1-5, 8, 11, the tutorial, the skirmish maps with those bases, a black hole map). Keep meshes, guns, dock/boarding/flag/effect points and collision in one frame; any introduced GLB node transforms must also reach collision extraction.

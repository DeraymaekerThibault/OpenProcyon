# Game data format (what you edit)

Everything the game simulates lives in plain JSON under `assets/`, pretty-printed so it diffs and edits by hand. `tools/build_assets.sh`
regenerates it from a retail install and ends with `tools/pack_data.py`, `tools/format_json.py` and `tools/pack_layout.py` (regroups per-type exports into the ship/map folders); hand edits are lost when you regenerate,
so put changes in a mod (`docs/modding.md`). The authored HUD layout `data/hud/bar.json` is an exception; regeneration consumes it rather than replacing it.

Short form first (paths by area), the full description of every path under "Details by path" below.

**Import**

| Path | What it is |
|---|---|
| `import.json` | Written by the import screen: the game version and install folder of the last import |
| `importer.json` | Written by the importer: layout version of the files (`format`); the game ignores it |

**Ships**

| Path | What it is |
|---|---|
| `ships/<Id>/` | One folder per ship; the folder name is the ship id |
| `ships/<Id>/ship.json` | Ship stats, sections, guns, engines, crew and sound/FX names (keys below) |
| `ships/<Id>/geometry.json` | Generated per-section hit meshes; do not edit |
| `ships/<Id>/model.glb` | Hull mesh with its hardpoint nodes |
| `models/scenery/SpaceDragon.glb`, `SpaceWhale.glb` | The two animals: skinned mesh plus looping clip |
| `ships/<Id>/names.json`, `docks.json` | Optional: ship-name pool for open maps; dock points |
| `textures/<retail texture name>.png` | Mods only (not in an import; not retail): replaces the retail texture of that name (file name without `.tga`, any case) inside every `ships/` and `models/` model that uses it, any resolution. Never placed in the overlay; the models that use it are rewritten there. `textures/surface/` is a different thing (baked surface maps) |

**Weapons and AI**

| Path | What it is |
|---|---|
| `data/weapons/guns.json` | Every gun: range, rate, accuracy, arcs, meshes, sounds, optional cost/race/mount |
| `data/ai/weapons.json` | Optional, mods: the guns computer captains may fit |
| `data/weapons/bullets.json` | Every projectile: lifetime, FX, impact sounds, damage per material |
| `data/boarding.json` | Boarding points per type and crew maxima per ship (mods merge it key by key) |
| `data/crew.json` | All 297 crew members: race, species, name, points, skills, portrait |

**Maps and missions**

| Path | What it is |
|---|---|
| `maps/<id>/` | One folder per map or mission |
| `maps/<id>/map.json` | Sky, music, players, ships, scenery, lighting |
| `maps/<id>/backdrop.png` | The map picture for the lobby and star map |
| `maps/<id>/script.json` | Skirmish maps only: the map's own rule script |
| `maps/<id>/mission.json` | Campaign maps only: pools, journal, ships, paths, tasks, rules |
| `maps/<id>/media.json` | Speech, messages and ship names of a mission (required for missions) |
| `maps/<id>/speech/*.ogg` | Dialogue only that mission uses |

**World data**

| Path | What it is |
|---|---|
| `data/docks.json` | Dock points of bases and islands |
| `data/scenery.json` | Scene origins of map object types (where the model sits on its `pos`) |
| `data/crew_nodes.json` | Optional, mods only: crew places of map scenery by type |
| `data/lights.json` | Optional, mods only: point lights of map scenery by type |
| `data/mesh_detail.json` | Per-mesh detail levels, no-draw distance, collision LOD |
| `data/animations.json` | Mesh scene animation clips |
| `data/mesh_effects.json` | Ambient effect points of mesh scenes (fires, smoke, volcanoes) |
| `data/island_sounds.json` | Islands with an ambient loop and how far it carries |
| `data/nebula.json` | Weather damage potentials (lightning, wind, meteor) |
| `data/asteroids.json` | Ordinary asteroid types: scene, hp, mass, radius, children, effect |
| `data/collision.json` | Scenery collision shapes by entity type (Bevy axes) |

**Sound**

| Path | What it is |
|---|---|
| `sound/<kind>/*.ogg` | Sound files by kind, referenced by bare name |

**HUD and UI**

| Path | What it is |
|---|---|
| `data/hud/bar.json` | Authored HUD bar part order and backdrops (not overwritten by import) |
| `data/hud/slices.json` | The 9-slice groups |
| `data/hud/speed.json` | Optional, mod-only: turns on game-speed buttons |
| `data/camera.json` | Optional, mod-only: turns on the free camera |
| `hud/hud.json` | Layout offsets, timings and font names of the retail HUD |
| `hud/sprites/<component>/<skin>/<state>.png` | The art of one component, art set and cursor state |
| `hud/sprites/<component>/<skin>.json` | Sizes and trims of one component's sprites |
| `hud/bar/<skin>.png`, `hud/bar/<skin>.json` | The composed static main bar and its part boxes |
| `hud/scales.json` | HD factor of the 9-slice strips |
| `menu/shipscreen.png` | Exported but unused |
| `menu/journal_bg.png` | The journal's open-book picture |
| `hud/tex/*.png` | Waypoint line art and the 9-slice strips |

### Details by path

**Import**

- `import.json`: written by the game's import screen after a successful import: `version` (the game version that imported) and `game` (the install folder). A player's per-user folder (`%APPDATA%\openprocyon\assets`, `~/.local/share/openprocyon/assets`) is only used when `version` is the running game's; otherwise the import screen opens and converts the game again, into `assets.importing` beside it, replacing `assets` only when it succeeds. `PROCYON_ASSETS` and the checkout's `assets/` are used without it (`game/src/setup.rs`)
- `importer.json`: written by the importer: `format`, the layout version of the files it writes (raised when a file's meaning or location changes). The game does not read it. All exported JSON is written the same way (indent 2, number lists on one line, final newline; `tools/jsonio.py`)

**Ships**

- `ships/<Id>/`: **one folder per ship**; the folder name is the ship id and every `ships/*/ship.json` is loaded (sorted by id). Mods add a folder.
- `ships/<Id>/ship.json`: stats: `physics` (flat `Mass`, `MaxThrust`, `MaxSpeed`, ...), `core_hp`, `sections` and `guns` keyed by label (on bases and islands, a label several mounts share takes `_<bank>`, and one that shares its bank too a further `_2`, `_3`: volcano 4's second mount, #955), `engines`, `wakes`, `flags`, sounds/FX names, `sight` (AI `Default SightRange`), `repair_fx`, lifeboat metadata (`lifeboats` = boats left when destroyed with Create Lifeboats set, `is_lifeboat` = the class flag, `response` = collision response type, `sphere` = `{center, radius, authored}` bounding sphere in game axes; mods that omit them get 0 / false / derived bounds), `render_radius` (the render bounding radius the meteor hit chance reads, #977; optional: an import without it, or a mod, gets it from the model), `skirmish` (true = offered on the fleet screen; the importer copies retail's "Available in Multiplayer?" flag; an `extends` inherits it). Each section may carry `destruct` (`{fx, start, end, point}`: its part of the final breakup, effect or null, seconds, burst point in the section's frame in game axes; WOT `destructFx`), `debris` (`{model, pivot}`: the GLB of the piece that breaks off when the section is destroyed, in the hull's model space, and its pivot in game axes; WOT `debrisMeshScene`) `debris_fx` and `adjacent` (layer names of the neighbouring sections a destroyed section passes 0.4 of a hit on to; WOT `adjacent`); all optional. `geometry` and `model` name the ship folder whose `geometry.json` / `model.glb` to use (variants such as `_Feather` or `_NIS` share their base hull); `scene` is the retail mesh name
- `ships/Animal_SpaceDragon/`: the dragon's class (#950; an optional addition to format 1), exported like the island classes
  (`tools/export_bases.py`): `core_hp` 0 (the class defines no core), one section (`Dragon Scale`, 500, vital to nothing), the breath
  gun's mount (`Gun_DragonBreath`, added to `data/weapons/guns.json`) and its `physics`; no `model.glb` (a dragon is drawn from
  `environment.dragon.scene`). A dragon's hit points come from it; an import without it gives dragons the same section and core. A mod
  may change it like any class; it is never offered on the fleet screen (`skirmish` false)
- `ships/<Id>/geometry.json`: generated per-section hit meshes keyed by layer; do not edit. A mod's ship may omit it: the loader then builds the hit meshes from `model.glb` (docs/modding.md "A ship from a model")
- `ships/<Id>/model.glb`: hull mesh (only in the folder that owns it); its hardpoint nodes (`extras.kind`: `GunPlacement`, `EnginePortPlacement`, `WakePlacement`, `FlagAttachmentPoint`, `BoardingEffectPoint`, `ToweePoint`, `TowerPoint`, `TorpedoHomingPoint`) are what a mod ship's `ship.json` may leave out
- `models/scenery/SpaceDragon.glb`, `SpaceWhale.glb`: the animals: one mesh skinned to the scene skeleton (`JOINTS_0`/`WEIGHTS_0`, a skin) and its looping clip as glTF animation 0 (`tools/skin.py`, docs/re/effects.md "Animal skeletons"). Older imports without the skin still load, unanimated
- `ships/<Id>/names.json`, `docks.json`: optional: pool of English ship names open maps pick from; dock points (`tools/export_docks.py`)

**Weapons and AI**

- `data/weapons/guns.json`: every gun: range, rate of fire, accuracy, arcs, turret meshes, sounds; optional `Victory Point Cost` (non-negative integer, per gun), `Exclusion Race` (`None` or a race), and `Mount Type` (e.g. `Medium Mount`, `Heavy  Mount`, `Non-Selectable Special Mount`, whitespace normalised on load), and `EffectiveRange_RicochetFactor` / `LongRange_RicochetFactor` / `MaximumRange_RicochetFactor` (numbers, 0 when absent; `docs/re/gunnery.md` Ricochet); ships reference them by name (`guns.<mount>.gun`). Missing cost disables purchasing rather than inventing a price
- `data/ai/weapons.json`: optional, mod-supplied: the guns computer captains may fit when a computer fleet is built, `{"Gun_Name": true|false}` (merged key by key across mods like `guns.json`), applied to the guns retail computers were seen to fit (light/medium/heavy carronades, light Gattling, light/medium/heavy plasma, light/medium/heavy cannons, heavy Arcturian fire, star mortar; PROVISIONAL, `docs/re/skirmish-setup.md`): `true` adds a gun, `false` removes it, unnamed guns stay
- `data/weapons/bullets.json`: every projectile: lifetime, FX, impact sounds, damage per material; torpedoes also carry optional `physics` (`Mass`, `MaxThrust`, `MaxSpeed`, `RotationalFriction`, `MaxAngularAcceleration`) for guided flight
- `data/boarding.json`: per Ship_/Base_/Island_ type: `points` (BoardingEffectPoint nodes, game frame) and, for ships, `crew` (WOT `Max number of` Gunners, Captains, First Mates, Navigators, Engineers, Riggers, Fighters, Lookouts); `tools/export_boarding.py`, see `docs/re/boarding.md`
- `data/crew.json`: all 297 crew members: race, species, name, points, active skills, portrait; campaign recruitment uses `points`, assigned skills feed gunnery/repair/boarding (portrait UI remains open)

**Maps and missions**

- `maps/<id>/`: **one folder per map or mission**: the 14 skirmish maps, `mission01`..`mission13`, `tutorial`, `basic_tutorial`
- `maps/<id>/map.json`: sky, music (the track the map's world-start rule plays; the battle starts music only from the rules, #939, except on a skirmish map with no `script.json`, which plays this track), players with fleet type and team, `teams`, pre-placed `ships` on historical maps (optional `"primary": true` = the map's Setup Ship rule makes it that player's command ship), start positions, scenery (named asteroid `group` on campaign maps; placed at `pos` minus its rotated `scene_origin`, the type's from `data/scenery.json` unless the object gives its own (game axes), keeping meshes, guns, docks and colliders aligned), `world_half`; `world_min` / `world_max` (the world box's corners, buffer band included, game axes `[x, y, z]`, retail `World Size - Min` / `Max`: a ship's default border zone, #951; optional, added after format 1 was frozen: a map without both uses the square of `world_half`, which stays the playable square for everything else), `backdrop` (retail name); `mines` (`[{type, id, pos}]`: star mines the map places before the battle, Border Dispute and Red Rover; the map script hands each field to a player; optional; engine-added: a mission's `map.json` may list them too, placed the same way on every map since #939 step 9; no retail mission's does); `skirmish` (no longer read since #939: the importer still writes `true` on the retail skirmish maps and the key still parses, mod format 1 being frozen; the skirmish and network game map lists show every map that is not a campaign map and has no `mission.json`, split by `assemble` into the Open and Historical lists, as the original filters its lists by the map's flags); `campaign` (the map's campaign flag, retail `IsCampaign`: the importer writes `true` for the 13 missions and both tutorials and leaves the key out of the skirmish maps; on a campaign map computer ships look for targets and repair docks only within scan range, a tender gives the full refit, the change-command-ship key does nothing, a ship captured by boarding leaves its named groups but "Player0 Group", and launching a mission writes the mission-start save; optional, added after format 1 was frozen: absent means `true` for a map with a `mission.json` and `false` otherwise, so older imports and custom missions keep the rules they had); `lighting` (ambient, floor and roof colours, roof light direction; the game uses the roof light as the sun and the floor colour as ambient, PROVISIONAL), `alliance_change`, `alliances` (allied player pairs by name, `[[a, b], ...]` as in `mission.json`; every other pair starts hostile; the lobby's teams decide the pairs of players in the battle; optional, absent in older imports), `islands_make_sounds`, player `color`; player `name` (the player in the map's `script.json` rules, and in format 1 the Game Summary's name of a fleet that has no lobby name: a lobby row shows the typed name or the computer label first); `objects[].rot` is nine numbers (a 3x3 matrix, second triple = forward). In a file that `extends` another, the lists `objects`, `ships`, `mines` (by `id`), `nebulae` and `players` (by `name`) merge by key instead of replacing (`docs/modding.md` "Changing one entry of a list"). A custom mission's `map.json` is read for `name`, `description`, `sky`, `lighting`, `world_half`, `world_min`, `world_max`, `backdrop` (any string: the picture is `maps/<id>/backdrop.png`), `objects`, `nebulae`, `mines` and `campaign` only; its `music` and `players` are not used (`docs/missions.md` section 2)
- `maps/<id>/backdrop.png`: the map picture used by the lobby and the star map
- The keys of `map.json` above are described by `map.schema.json` (`--dump-schemas`, `docs/modding.md` "JSON schemas"), generated from `data::MapDoc`, the typed view of the file: every key optional, unknown keys allowed, a value of the wrong type counts as absent (as before). PROVISIONAL shapes in it: `backdrop` (`true` or a name), `teams[].lock`, `islands_make_sounds`, `name_id` / `desc_id` (exported, not read), and `victory`, a copy of the script's end rules the importer writes and the engine no longer reads (#939 step 8; it still parses). Readers on `MapDoc`: the custom mission list (`name`, `description`), the skirmish list (`campaign`, `name`, `assemble`, playable `players`), `--check-mission`'s `world_half` and `backdrop` checks; the others still read the JSON value.
- `maps/<id>/script.json`: skirmish maps only: the map's own rule script (convoys, timers, team points, ...) in the `mission.json` layout below; the game runs it with the campaign rules interpreter during a skirmish and applies its actions with the same code. Its presence does not make the map a mission. Its end rules (`End Game`, `Team X Wins`, `Remaining Team Wins` and the end conditions) decide the game, as a mission's do. Engine-added (not retail): the top-level `"victory": "objectives"` (`"script"` is the older spelling) lets per-team `tasks` (`team`) decide it too (`docs/modding.md`, "Skirmish map scripts")
- What a new `map.json` object needs, as the spawner reads it (`scenario::spawn`, checked for format 1): `type` and `scene` (the model, `models/**/<scene>.glb`); `pos` (game axes; a missing number is 0); `rot` (a missing `rot`, or a missing number in it, reads as the identity, so an identity `rot` and no `rot` place the model alike, upright with its own forward along +y). z = 0 is the plane the ships sail in: every retail start point and most retail objects (1058 of 1723) sit there, the rest are raised or sunk for their look; z is free, nothing snaps it. `pos` is where the type's `scene_origin` (`data/scenery.json`, or the object's own; none: the model's origin) goes, and the model, its collision and its dock points move with it. The `type` is a free name: the engine finds a type's collision (`data/collision.json`), docks (`data/docks.json`), crew places, lights, `scene_origin`, island sound and asteroid behaviour by it, and the model only by `scene`. A type named after its own model is fine; a type named like a retail type gets that type's entries (its collision, docks, ...) unless the mod's own tables replace them. A skirmish map's nebula is drawn and acts on ships from its `map.json` `nebulae` entry alone (cloud and storm effects, storm damage and lightning, meteors, the rule condition `Unit is Within any Nebula`). Sensor occlusion and the crew's nebula and storm callouts read the script's record instead: a `script.json` `environment.nebulae` entry and its `volumes` polygon, as every retail skirmish map with a nebula has (`docs/missions.md` section 8; `--check-mod` warns when the three disagree)
- `maps/<id>/mission.json`: campaign maps only: `crew_pool`/`arms_pool` (the lists the Crew/Arms screens offer), `play_end_movie`, `journal_music`, `journal` (`title_id` and pages of `text_id`, `speech`, `picture`; the media file has the texts and durations); single-player ships, points, paths, volumes, tasks and rules; `groups` (TWT named groups: name -> world object ids), `players` and `alliances` (allied player pairs; every other pair starts hostile); `environment` adds animal placements/groups, nebula setup, point sets and whale settings (`whale.physics`: the hull, `Mass`, `MaxThrust`, `MaxSpeed`, `RotationalFriction`, `MaxAngularAcceleration`, `Max Dive Pitch`, `Max Climb Pitch`, `Dive Time`; an import without it uses the spec's rounded values (docs/re/dragons.md)); `whale.report_spotting` / `dragon.report_spotting` (retail `Report spotting`: `false` = the lookout never announces that animal; optional, added after format 1 was frozen (#913): absent means `true`; the importer writes it only when false, which no retail whale or dragon is; a skirmish `script.json`'s `environment` reads it the same way)). See `docs/re/campaign.md`; the guide for writing your own, with the keys a custom mission reads (`ships[]` `id`/`type`/`group`/`name`/`primary`/`pos`/`rot`, `player_start`, `landmarks` and the retail-only fields are not read), is `docs/missions.md`
- `maps/<id>/media.json`: campaign maps and custom missions (required: the game stops at the start without it); a skirmish map may carry one too (engine-added, optional: its script's speech lines, messages and ship names): `speech` (`{EVENT: {text, duration, file, face, color, head}}`: subtitle, seconds held (the engine adds 0.3 s; no `duration` = text only), sound file name, talking-head sprite, subtitle tint, which talking head says it (`0` the floating head at the top left; `1` the docked portal on the main bar, or the floating head at the bottom right while the cutscene bars are up; read since #913, absent means `1`); each retail event's `file`, `face` and `head` come from the TWT speech list; the retail export also writes `speaker`, which is ignored), `messages` (end-of-mission texts by id) and `ship_names`; audio files are copied only for playable missions (`PLAYABLE` in `tools/export_campaign_media.py`). Details and a minimal file: `docs/missions.md` section 5
- `maps/<id>/speech/*.ogg`: dialogue only that mission uses

**World data**

- `data/scenery.json`: `{type: {scene_origin: [x, y, z]}}` for the map object types (bases, islands, wrecks, black holes) whose retail scene root node is not at the scene's origin: the root's pivot minus its position, game axes; the model point that sits at a map object's `pos` (`tools/export_scenery.py`, `docs/re/scenery-placement.md` section 2)
- `data/docks.json`: dock points of bases and islands (ships keep theirs in `ships/<id>/docks.json`): `pos` local game frame, `yaw` radians about z, `tender` (WOT `Is Tender`: dockable by default) (`tools/export_docks.py`)
- `data/crew_nodes.json`: optional, a mod's (engine extension, no retail counterpart): `{"<scenery type>": [{"name": "Crew_Walk_A_0", "pos": [x, y, z], "rot": [..]}]}`, the deck-crew places a scenery model would carry as `Crew_*` nodes (grammar in `docs/modding.md` "A ship from a model"); `pos`/`rot` in the scenery's own frame, game axes, as a gun's; same-named model nodes are replaced, others added; mods merge it key by key
- `data/lights.json`: optional, a mod's (engine extension, no retail counterpart): `{"<scenery type>": [{"pos": [x, y, z], "color": [r, g, b], "lumens", "range", "radius", "flicker", "view"}]}`, point lights on map scenery; `pos` in the scenery's own frame, game axes, as a gun's; only `pos` is required (keys and defaults in `docs/modding.md` "Lights on scenery and ships"); mods merge it key by key
- `data/mesh_detail.json`: per-mesh detail settings: `levels` ([max camera distance, detail fraction]), `no_draw` distance, `collision_lod` (level whose triangles retail collides with); the empty name is the default (`tools/export_mesh_detail.py`)
- `data/animations.json`: mesh scene animation clips: `{scene: [{name, duration, motions: [{node, target, channels}]}]}`, six channels per motion (x, y, z, yaw, pitch, roll in radians; empty for an element the clip does not animate), and each element's rest values: `parent` (the parent's `node`, -1 for the root), `pos`, `pivot` and `rot` (yaw, pitch, roll); a clip lists the elements it animates and every element above and below them (#964), keyframe `[time, value, smoothing, tension, continuity, bias, in tangent, out tangent]` (`tools/export_animations.py`, `tools/msb.py parse_scene`). The animals' clips are also baked into their GLBs (below)
- `data/mesh_effects.json`: ambient effect points of mesh scenes (fire stacks, smoke, lighthouse, volcano fountains): `kind` PlayEffect/VolcanoSmoke, node `name`, `descriptor`, `effect` (the effect file the world object's attribute names; null for VolcanoSmoke), `pos` (`tools/export_mesh_effects.py`). The effect files are in `fx/`. Every point is placed by the game
- `data/island_sounds.json`: islands with an ambient loop (the volcanoes): `sound` name (in `sound/ambience/`), `distance` it carries (`tools/export_island_sounds.py`). The game plays the loop from the island, fading with the camera distance (volume PROVISIONAL)
- `data/nebula.json`: weather damage potentials from `Terrain_Nebula.wot`: `lightning`, `wind`, `meteor`, each mapping material names to `[lower, upper, critical chance, fire chance, initial fire strength]`; separate from weapon bullets (`tools/export_nebulae.py`); each `maps/<id>/map.json` `nebulae` entry also has `groups`: the script groups that hold the nebula's world object (rules move a storm by its group's name, which can differ from the nebula's own name; additive field), and `pos`: the nebula object's map position (game axes), where the computer captains' unit avoidance sphere sits (optional, added after format 1 was frozen, #976: an older import or a mod without it uses the centre of the polygon's bounding box)
- `data/asteroids.json`: ordinary asteroid type definitions: `scene`, `hp`, `mass`, `radius`, `acceleration` (m/s^2, the push on a belt rock), ten ordered `children` slots (empty = unused), `effect`; armed asteroids are excluded (`tools/export_asteroids.py`)
- `data/collision.json`: generated scenery collision shapes by entity type: `detection`, `response`, `min`/`max`, optional indexed `vertices`/`indices` in **Bevy axes**. Compact JSON; a mod adds an entry per new type (merged, `docs/modding.md`): `vertices`/`indices` are the triangles shells and line of fire hit, `layers` (`[{offset, nodes: [{c, a, h, l, k}]}]`: centre, three axes, half sizes, level, child indices; node 0 the root) the box tree ships are pushed out of, levels past 6 are not descended. Ships reuse physics `MinExtents`/`MaxExtents` instead (`tools/export_collision.py`, `docs/re/collision.md`). For a mod's own scenery `--scenery-collision <model.glb>` (`authoring::scenery_collision`) writes the entry from the model: `min`/`max`/`vertices`/`indices` only; a type without `layers` is touched by its triangles

**Sound**

- `sound/<kind>/*.ogg`: `weapons`, `impacts` (damage, explosions, collisions), `ships` (engines, cloak, rebuild), `ambience` (animals, storms), `music`, `ui` (HUD, front end), `speech` (dialogue shared by several missions). Referenced by bare name from the JSON; the loader finds a file by name wherever it sits (`audio::sound`), so names must be unique

**HUD and UI**

- `data/hud/bar.json`: authored HUD bar part order and optional decorative backdrops; input of `tools/compose_bar.py` at import (the game reads only `hud/bar/`); not overwritten by retail export
- `data/hud/slices.json`: the 9-slice groups: `{"<group>": {"left", "center"?, "right", "states"?, "caps"?}}` (component names, cursor states, end widths in reference px); input of `tools/make_slices.py` and read by the game for the caps. A mod adds a group by overlaying it (see `docs/modding.md`)
- `data/hud/speed.json`: optional, mod-only (`mods/game-speed`): `{"max": 16}` turns on the not-retail game-speed buttons; absent, the HUD has none
- `data/camera.json`: optional, mod-only (`mods/free-camera`): `{"pitch": [0.05, 1.5]}` turns on the not-retail free camera (right-drag tilts between those pitches); absent, the camera is the retail one, whose tilt follows the zoom (`docs/re/camera.md`)
- `hud/hud.json`: the retail `hud.hdt` components without their art: layout offsets (`TopLeft X/Y`, gauge and frame offsets), timings, font names. The game reads offsets and numbers from here
- `hud/sprites/<component>/<skin>/<state>.png`: the art of one component in one art set (`Navy`, `Pirate`, `Procyon`) and cursor state (`NoCursor`, `CursorOver`, `CursorDown`, `Disabled`), with the fully transparent rows and columns cut off all four sides. A state that is drawn exactly like `NoCursor` has no file; the game uses `NoCursor`. Replace a file at any resolution (see "UI art" in `docs/modding.md`)
- `hud/sprites/<component>/<skin>.json`: `{"TopLeft X": .., "TopLeft Y": .., "states": {"NoCursor": {"size": [w, h], "trim": [left, top, right, bottom]}, ..}}`: `size` is the untrimmed reference size (the hud.hdt rectangle, which layout always uses) and `trim` the reference pixels cut off each edge, so the PNG is `size - trim` reference pixels of art; a sprite with no visible pixel is a 1x1 transparent file with `trim` covering the rest. `TopLeft` is a copy for reference (the game reads `hud/hud.json`). Written by `tools/export_hud.py` (layout in `tools/hud_sprites.py`)
- `hud/bar/<skin>.png`, `hud/bar/<skin>.json`: the static main bar of one art set, composed at import by `tools/compose_bar.py` from the `hud/sprites/` art and `data/hud/bar.json`: one image with every part's idle art butted exactly, and `{"width", "height", "parts": [{"sprite", "x", "width", "height"}]}` in reference pixels (the part boxes the game puts buttons, gauge fills and hover art on; the order is the order of `bar.json`). The game draws only these two files for the bar; a mod can ship a redesigned pair
- `hud/scales.json`: HD factor of the 9-slice strips only (`hud/tex/slice_*.png`); sprites need none, their scale is their PNG size over their reference size
- `menu/shipscreen.png`: exported for compatibility but unused: the Ships / Crew / Arms panels are drawn by the engine over `menu/gamelobby.png`
- `menu/journal_bg.png`: the mission journal's open book, 800x640 (its top 800x600 is the front-end canvas, its pages under `hud.hdt`'s
  `Journal_Picture_Area` and `Journal_Text_Area`), stitched from the retail `BD_GUITextures/Journal_BG_<col>_<row>.tga` tiles like the other
  `menu/*.png` pictures (`tools/export_maps.py`; #913 follow-up). Optional: an import from before it has none, and the retail layout then
  draws the journal's black glass box (`journal.book`, `{journal.backdrop}` in `docs/hud-layout.md`). A mod may replace it
- `hud/tex/*.png`: waypoint line art and the 9-slice strips `slice_<group>_<skin>_<state>.png` of `data/hud/slices.json` (`tools/make_slices.py`). The 240 retail UI atlases are no longer written

Axes in the files are the game's (x starboard, y forward, z up); the loader converts to Bevy's. Numbers keep the retail units; values marked
PROVISIONAL in `docs/` are guesses. The campaign economy (points, availability, purchased crew, ship outfits and replay debt) is stored separately at `$XDG_DATA_HOME/openprocyon/campaign-points.json` (or `~/.local/share/openprocyon/campaign-points.json` when unset); it is user data, not an asset or mod.

**Skirmish profiles** (the fleet screen's Load / Save Fleet, Crew and Arms) are JSON files `{"ships": [{"class", "crew", "arms"}]}` in `<data dir>/openprocyon/profiles/{fleets,crews,arms}/<name>.json`: `class` is the hull's class name, `crew` the eight post lists (boarding role order) of named crew IDs, `arms` the guns swapped in by bank number. A fleet file holds only the hulls (`class`; they load with stock guns and no crew, and older files' `crew`/`arms` are ignored); a crew file only `crew` and an arms file only `arms` for one ship, loadable onto any ship of that hull class. User data, not mod files.

**Campaign saves** are small JSON files `{name, mission, points, crew, arms, outfit, replay_debt}` (older files without the last two fields remain supported): shipped mission-start saves `assets/saves/missionNN.json` (13, read-only; `tools/export_saves.py` copies the counters from the retail `SavedGames/Mission NN.twt`; mission 13 has no retail snapshot and reuses mission 12's, PROVISIONAL) and the player's own in `<data dir>/openprocyon/saves/<name>.json` (written by the in-game Save page; `QuickSave.json` is F3/F4). Loading restores the counters/outfits and restarts that mission; running rule/ship state is not saved. `outfit` has `hired` (purchased crew IDs) and `ships` keyed by hull type + script name (world object ID if unnamed). Each ship has eight `crew` lists in the boarding role order and `banks` mapping bank number to gun ID. `replay_debt` offsets replayed mission rewards when a checkpoint carries purchases funded by those rewards. The automatic economy file accepts the old bare-number format and now writes an object with `points`, `crew`, `arms`, `outfit`, `replay_debt`. These remain user data, not mod files.

**Engine-added mission fields (not retail; optional, `mission.json`/`script.json`).** Rule `conditions`/`actions` records with a `Type` starting `OP ` (`OP Any Of` `{Conditions: [..]}`, `OP Not` `{Condition: {..}}`, `OP Counter Condition` `{Counter Name, Equivalence, Value}`, `OP Wait` `{Seconds}`, `OP Wait Until Speech Done` `{Speech Event Name}`, `OP Set Counter` / `OP Add To Counter` `{Counter Name, Value}`, `OP Set Rule Active` `{Rule Name, Boolean}`, and the ship and world Types `OP Board Ship`, `OP Abandon Ship`, `OP Teleport`, `OP Follow Group`, `OP Place Mines`, `OP Etherium Current`, `OP Group Is Cloaked`, `OP Group Speed`, `OP Task State` and the campaign counters, whose fields are in `docs/rule-types.md`); the rule field `"Is Active"` (retail writes `true` on every rule; `false` now means "not evaluated"); `tasks[]` keys `complete_when` / `fail_when` (lists of condition records, ANDed) and `required` (bool, default false), plus `team` (a team `name_id`: the task decides for that team; a required task of no team decides for the human players); and the top-level `"victory": "objectives"` (`"script"` is the older spelling) with optional `victory_message` / `defeat_message` (media `messages` ids). Their meaning is in "Mission rule extensions" in `docs/modding.md`.

## Format 1 (the v0.3 freeze)

From the v0.3 release the mod files below keep their meaning (decision on OpenProcyon-editor#28, 2026-12-05). Format 1 is the
schemas `openprocyon --dump-schemas` writes at the v0.3 tag plus the rule vocabulary of `--dump-rule-schema`, committed then as
`schemas/format1/` (`make schemas` writes the folder; only our own schema text, no game data).

- **In format 1:** `mod.json`; `ships/<Id>/ship.json`; `data/weapons/guns.json` and `bullets.json`; `menu/strings.json`;
  `maps/<id>/map.json`, `mission.json`, `script.json` and `media.json`; `data/collision.json`, `data/docks.json` and
  `data/crew_nodes.json`.
- **Not in format 1** (free to change, with a note in the release): render and graphics files (`data/render/*.json`, the render
  profile, shaders), HUD layouts (`data/hud/*`), `data/lights.json`, `data/scenery.json`, and the importer's own output
  (`importer.json` `format`): imported assets are not a mod. The retail exporter's mission keys `source`, `unresolved_scenery` and
  `unresolved_ships` are not part of the mission format: the importer still writes them, a mod's file should not (`--check-mod` warns).
- **What frozen means:** a key keeps its name, its type and its meaning (units, axes, what 0 means, the default when it is missing).
  A new optional key whose absence means the old behaviour, or a new value in an open list (a rule Type, a template), is allowed
  without a new format. Any other change is format 2: the engine then reads format 1 and upgrades every file of a mod as it loads it,
  with a test on a format-1 file. The merge rules are frozen too: `extends`, `set`, `merge`, `unset` (an optional addition: absent, nothing changes), and the keyed lists (map `objects`,
  `ships` and `mines` by `id`, mission tasks by `Name`, rules by `name`).
- **One version per mod:** `mod.json` `format` is the only version that counts (missing means 1). A file has no `format` of its own:
  one still loads, the key is not read, and `--check-mod` warns.
- **Tool outputs are versioned, not frozen:** `--check-mod --json` and the `--rule-report` file carry a `version` (the layout of that
  output, `authoring::CHECK_MOD_VERSION` / `RULE_REPORT_VERSION`, now 1), raised when a field is renamed, removed or changes meaning.
  A tool refuses a version it does not know. The `--lobby` string is a test aid and stays free.

## ship.json keys

The keys of `ships/<Id>/ship.json` the loader reads (`game/src/data/ships.rs`). "Required" means the file fails to load without it, with a
message naming the file; "default" is what a missing key gives. The importer writes all of them; a mod's ship needs only the required
ones and whatever it changes (a ship from a model: `docs/modding.md` "A ship from a model").

*Source* says where a key comes from: `retail` keys carry a value the importer reads from the original's ship data (the WOT
fields keep their retail names inside `physics`, `Mass`, `MaxThrust`, ...; the outer keys are this engine's snake_case names for
them), `engine` keys have no retail counterpart and exist for mods (`ENGINE_SHIP_KEYS` in `game/src/data.rs`). The full list of
engine extensions, with what switches each on, is "Engine extensions (not retail)" in `docs/modding.md`.

Gun entries in `data/weapons/guns.json` are retail apart from five engine keys (`ENGINE_GUN_KEYS` in `game/src/data.rs`; all are
in "A new weapon" in `docs/modding.md`): `beam` (a beam gun), and, optional additions to format 1 whose absence gives what a gun
showed before (#257), `icon` (a HUD sprite; default from the gun's name), `display_name` (the Arms screen's name; default the name
without `Gun_`), `lob_cursor` (two HUD sprites) and `lob_marker` (two models; both default from the gun's bullet). A gun or bullet
entry may also carry the merge keys `extends` (another entry of the same file, laid under this one when the merged table is read),
`set` and `unset`; they are dropped before the entry is read, like a file's (an optional addition to format 1: without them nothing
changes). Bullet entries in `data/weapons/bullets.json` are retail apart from four engine keys (`ENGINE_BULLET_KEYS`), optional additions to
format 1 (#257): `cluster`, a list of separations, the shell splitting in flight into other bullets ("Cluster bullets" in
`docs/modding.md`), `detonate` (default `false`): the player may set the shell off in flight by clicking its bank's icon ("Manual
detonation" there; a `cluster` entry's `manual` does the same for one separation), `gravity` (`radius`, `duration`, `magnitude`): a
gravity well where the shell bursts, and `repair` (`{material: [lower, upper]}`): hit points the shell restores to a friendly ship
it strikes ("Combined payloads and repair shells" there). Without `cluster` a `kind` `NovaMortar` bullet
splits as the original's does and any other bullet does not, without `detonate` no shell can be set off, and without `gravity` and
`repair` a bullet's payload is what it was. Every payload block of a bullet now acts (`mine`, `blast`, `gravity`, `net`): a `blast`
block was ignored beside `mine` before and is now read; no retail bullet has more than one block, so each resolves as before. The blocks `beam` (a gun), `blast`, `mine` and `travel_snd` (a bullet) are typed in the schemas (#257): each key has a
title and a default. Only the schemas change: the loader reads every value as before. Behaviour comes from keys; for an entry with no parent that leaves a key out, the default is the name rule of before
(PROVISIONAL, `docs/modding.md` "A new weapon"). An entry that `extends` another gets that entry's behaviour, whatever its own name:
its name-rule defaults (and its `icon`) come from the name at the root of its chain, never its own; its `display_name` stays its own.

| Key | Source | Type | Required | Default when missing |
|---|---|---|---|---|
| `extends` | engine | ship id | no | none; deep-merged over that ship's file at overlay time, then dropped |
| `race` | retail | string | no | empty |
| `engine` | retail | string | no | `"Solar Sail"`; `"Dark Matter"` makes a Procyon hull an ironclad to the lookout, and a draining nebula never slows it |
| `skirmish` | retail | bool | no | `false`: the ship is not offered on the fleet screen |
| `points` | retail | integer | no | `0` (fleet cost) |
| `display_name`, `icon` | retail | string | no | the id without `Ship_` (`_` as spaces), an icon named from the id |
| `model`, `geometry` | engine | string | no | the ship's own folder (`model.glb`, `geometry.json`); another ship's id takes that ship's file. A class that `extends` another and has neither the key nor the file can get the parent's in the merged file (the rules: docs/modding.md, `ships/<Id>/ship.json` extending another class) |
| `scene` | retail | string | no | none |
| `core_hp` | retail | number | no | with a model: a quarter of the hull sections' HP, at least 50; without one: 100 |
| `physics` | retail | object | no | `Mass` 4000, `MaxThrust` 60000, `MaxSpeed` 8, `RotationalFriction` 20, `MaxAngularAcceleration` 3 (PROVISIONAL, about a Navy Cutter's); `MinExtents`, `MaxExtents`, `CenterOfMass` default to the model |
| `sections` | retail | object by label | no | built from the model's layers; each section needs `layer`, `material`, `hp`, `core_pct`, `vital_ship`, `vital_speed`, `vital_turn`; optional `vital_mission` (`false`), `swappable` (`true`), `adjacent` and `criticals` (empty), `destruct`, `debris`, `debris_fx` |
| `guns` | retail | object by mount | no | none; each mount needs `gun` (a key of `guns.json`) and `arc_deg` (no default: every retail mount has its own arc, so there is no value a new one should start from); `pos`/`rot` default to the model's hardpoint node of that name, `bank` to the nearest weapon-panel slot, `parent_layer` none |
| `engines`, `wakes`, `flags` | retail | arrays | no | from the model's `EnginePortPlacement`, `WakePlacement`, `FlagAttachmentPoint` nodes; a listed wake without `fx` gets the size's wake effect, as an engine without `fx` gets its race and size's |
| `explosion_fx`, `repair_fx` | retail | string | no | by race and size |
| `engine_snd` | retail | array of names | no | by race and size |
| `sight` | retail | number | no | `400` (AI sight range) |
| `ring` | retail | number | no | `0.65` |
| `cloakable` | retail | bool | no | `true` only for ids containing `Submersible` |
| `fuel` | engine | bool | no | retired: read and ignored (a nebula's drain spares the `"Dark Matter"` hulls, as the original does) |
| `crew_nodes` | engine | array of `{name, pos, rot?}` | no | none; crew places for deck crews, added to the model's `Crew_*` nodes (a node of the same name replaces the model's); `name` is a `Crew_<Kind>_...` node name, `pos`/`rot` as a gun's, ship frame |
| `lights` | engine | array of `{pos, color?, lumens?, range?, radius?, flicker?, view?, section?}` | no | none; point lights on the ship (lanterns, lit windows), `pos` as a gun's, ship frame; `section` names a section's `layer`, and the light goes out when that section is destroyed (`docs/modding.md` "Lights on scenery and ships") |
| `tow` | engine | `{"tower": [x, y, z], "towee": [x, y, z]}` | no | the model's `TowerPoint` / `ToweePoint` nodes, else the hull ends; where the tow line is held (tower) and fastened (towee), ship frame, game axes as a gun's `pos`; wins over the nodes when present |
| `homing` | engine | `[x, y, z]` | no | the model's `TorpedoHomingPoint` node, else the vital hull's centre; where homing torpedoes aim, ship frame, game axes; wins over the node when present |
| `kind`, `takes_owner`, `armed` | engine | `"base"` / `"island"` / `"asteroid"` / `"wreck"` / `"other"`; bool; bool | no | what a map object of this class is (`scenario::ClassKind`): its scenery kind, whether it belongs to the player its `player` names (`false`: it ignores `player` and has no owner unless a Setup Island rule names one; an armed `island` is nobody's either way, PROVISIONAL), whether it fires its `guns`. Each missing key comes from the class `extends` names (the overlay writes that class's value into the merged file where it differs from what the id says), else from the id (PROVISIONAL name rule: `Base_...` a base that takes an owner and is armed; `Island_...` an armed island, nobody's; `Island...` an island; `Asteroid...` an asteroid, owned and armed with `Asteroid_..._Armed`; `..._Wrecked` a wreck); `--check-mod` warns when a key contradicts what the id says |
| `boarding` | engine | array of `[x, y, z]` | no | the model's `BoardingEffectPoint` nodes; where boarders cross, ship frame, game axes (the fight's effect plays there; a base or island is boarded within reach of one); replaces the nodes when present; a type `data/boarding.json` lists keeps the table's points |
| `crew_posts` | retail | object | no | one gunner per two guns, a captain, mate, navigator, engineer, a rigger per sail, a fighter or two |
| `lifeboats` | retail | integer | no | `0` |
| `is_lifeboat` | retail | bool | no | `false` |
| `sphere` | retail | `{center, radius, pick_distance}` (`pick_distance`: retail's "Distance to Start Sphere Picking", optional; the camera distance at which the ship's own sails are solid) | no | from the model; `pick_distance` 2.5 radii |
| `render_radius` | retail | number | no | from the model's mesh nodes in node order (the importer uses the scene's order); the render bounding radius the meteor hit chance reads: each mesh layer's box sphere at its node position minus its pivot, merged one layer at a time (`docs/re/nebula-landmark.md` "Meteors"); optional, added after format 1 was frozen (#977) |

## Where a missing key comes from

The published ship schema (`authoring::schemas`, `--dump-schemas`) marks each key the engine fills in when `ship.json` leaves it out with
`"x-default-from"`, on the key and, where the engine fills a part of an entry, on that part (`guns` `pos`, `rot`, `bank`, `parent_layer`;
`engines` `pos`, `rot`, `fx`, `parent_layer`; `physics` `MinExtents`, ...). One table in `game/src/data/ships.rs` (`SHIP_FILLS`) says
which, and a test keeps the schema equal to it. The guns schema uses the same annotation for the gun keys the loader derives
when they are left out (`Can Be Fired While Cloaked`, `lob_cursor` and `lob_marker` from the bullet, `icon` and `display_name` from the
gun's name; the table `GUN_FILLS` in `game/src/data/weapons.rs`), and such a key carries no `default`; every other missing gun or bullet key is a fixed value, published
as the key's `default` from the constant the loader uses (ricochet factors 0, `SoundVolume` 1, `SoundMaxDistance` 600, `LobAngle`
0.785, a bullet's `hitpoints` 1, the four gun flags `false`), or is needed and has no default. Every property of the ship, guns and bullets schemas also has `"x-origin"`, the *Source*
column above: `retail` or `engine`. The entry of the guns and bullets schemas carries `"x-required-new"`, a list of the fields a new entry must set (dotted: `visual.pivot`); it is an annotation, not JSON Schema `required`, because the entries of a mod are merged key by key and a change to a retail entry needs none. The ship schema has the same list on its root (PROVISIONAL, `SHIP_REQUIRED_NEW` in `game/src/data/ships.rs`): `race`, `core_hp`, `points`, `physics.*`, for a ship that extends nothing.
Each key of that list also carries a `default` or `x-default-from` (`race` is empty, `points` 0, `core_hp` from the model, `physics` the Navy Cutter's), and both are true: the
default is what the loader uses for any ship that leaves the key out, so the game still loads it, while `--check-mod` reports each
key of the list a new ship leaves out as an error. A form shows such a key as required on a new ship, with the default as what the
game would use instead, not as a value to rely on.

| `x-default-from` | Meaning | Keys |
|---|---|---|
| `model` | derived from the ship's `model.glb` (layers, hardpoint nodes, geometry) | `core_hp`, `sections`, `engines`, `wakes`, `flags`, `sphere`, `render_radius`, `physics` extents and centre of mass, a gun's or engine's `pos`, `rot`, `parent_layer` |
| `race_and_size` | a choice by the hull's race and size | `crew_posts`, `explosion_fx`, `repair_fx`, `engine_snd`, an engine's `fx`, a wake's `fx` (by size only) |
| `navy_cutter` | the PROVISIONAL Navy Cutter numbers | `physics` (`Mass`, `MaxThrust`, `MaxSpeed`, `RotationalFriction`, `MaxAngularAcceleration`) |
| `hull` | the model's node, else the hull's ends or vital centre | `tow`, `homing` |
| `weapon_panel` | the weapon-panel slot nearest the gun on the generated outline | a gun's `bank` |
| `ship_id` | the ship's id (its folder name): the shown name made from it, the HUD icon art named after it, cloaking only for an id containing `Submersible` | `display_name`, `icon`, `cloakable` |
| `bullet` | the gun's own bullet (`BulletTypeName_Primary`): `true` for a bullet named like the retail torpedo (`Bullet_Torpedo...`) or `Bullet_Gattling`; the retail lob cursor and marker of its payload (a gravity charge's, a Nova mortar's, a star mortar's for any other `blast`; none otherwise) | `guns.json` `Can Be Fired While Cloaked`, `lob_cursor`, `lob_marker` |
| `gun_name` | the gun's name (its key in `guns.json`): the icon of the weapon it names (sized by `Heavy` / `Light` and `Dual`), the shown name without `Gun_`; an entry that `extends` another takes the icon from the name at the root of its chain | `guns.json` `icon`, `display_name` |

## Fields that name another thing

Every published schema (`authoring::schemas`, `--dump-schemas`) marks a string whose value names another thing with `"x-ref"`, the kind
of thing it names, so a form can offer a picker instead of a free text box (#932). The marker sits on the string itself: for a list or
a table of names (`engine_snd`, `impact_snd`, `ricochet_snd`) it is on the list's `items` or the table's `additionalProperties`. It is
an annotation only: the loader, the merge and `--check-mod` read the value as before, and a value the picker does not offer (a name a
later mod adds, an empty value or `None` where the field allows one) stays valid. The rule schema (`--dump-rule-schema`) gives the
same marker to its kinds `message`, `speech_event`, `ship_name` and `team`. The list of kinds is `authoring::REF_KINDS`; a test keeps every
marker in it.

| `x-ref` | Names | Fields |
|---|---|---|
| `ship_class` | a ship class: a folder of `ships/` | `ship.json` `extends`, `model`, `geometry`; `map.json` `ships[].type`; `mission.json` `ships[].type` |
| `scenery_type` | a scenery type, a map object's class (`authoring::scenery_types`) | `map.json` `objects[].type` |
| `gun` | a key of `data/weapons/guns.json` | `ship.json` `guns.*.gun`; a gun entry's `extends` |
| `bullet` | a key of `data/weapons/bullets.json` | a gun's `BulletTypeName_Primary` and `_Secondary` (`NoBulletType`: none); a bullet entry's `extends`, a bullet's `cluster[].bullet`; `map.json` `mines[].type` |
| `effect` | an effect: `fx/<name>.json` | `ship.json` `explosion_fx`, `repair_fx`, a section's `destruct.fx` and `debris_fx`, an engine's and a wake's `fx`; a gun's `MuzzleFlashEffect`; a bullet's `hit_fx`, `bullet_fx`, `cluster[].effect`; `map.json` a nebula's `cloud`, `storm` and `meteors` `effect` (`EFFECT`: none) |
| `sound` | a sound: `<name>.ogg` in a sound folder of the game or a mod (for a speech line also `maps/<id>/speech/`) | `ship.json` `engine_snd`; a gun's `SoundName`; a bullet's `impact_snd`, `ricochet_snd`, the first value of `travel_snd`, `cluster[].sound`; `map.json` `music`; `mission.json` `journal_music`, `handoff_music`; `media.json` `speech.*.file` |
| `model` | a model under `models/` (any folder), by its file name; a field whose values end in `.glb` writes the extension | `ship.json` `scene`, a section's `debris.model`; a gun's `visual.base`, `visual.barrel`, `lob_marker`; a bullet's `glb`; `map.json` `objects[].scene` |
| `sky` | a sky, as `map.json` `sky` describes it | `map.json` `sky` |
| `sprite` | a HUD sprite: a folder of `hud/sprites/` | `media.json` `speech.*.face` (a talking head); a gun's `icon`, `lob_cursor` |
| `ship_icon` | a ship's HUD icon: a folder `ShipBar_ShipIcon_<art>` of `hud/sprites/`, written whole; the weapon bar uses `WeaponBar_ShipIcon_<art>` of the same art | `ship.json` `icon` |
| `race` | a race by name: `Navy`, `Pirate`, `Procyon`, `Civilian` (empty or `None`: none) | `ship.json` `race`; a gun's `Exclusion Race` |
| `fleet_type` | a fleet type by number: 0 Navy, 2 Pirate, 3 Procyon, 4 open (other numbers unverified, PROVISIONAL) | `map.json` `players[].race`, `teams[].race` |
| `string_id` | a key of the game's strings (`IDGS_...`, or a mod's own, `authoring::mod_string_id`) | `ship.json` `display_name`; `map.json` `name_id`, `desc_id`, `teams[].name_id`, `victory[].end.winner` and `.loser`; `mission.json` `tasks[].TextStringID` |
| `map` | a map: a folder of `maps/` | the `extends` of `map.json`, `mission.json`, `script.json`, `media.json` |
| `team` | a team of the skirmish map: a `teams[].name_id` | `map.json` `victory[].winner`, a victory condition's `Team Name`; `mission.json` (a skirmish `script.json`) `tasks[].team`; the rule kind `team` |
| `message` | an entry of the mission's `media.json` `messages` | `mission.json` `victory_message`, `defeat_message`; the rule kind `message` |
| `speech` | an entry of the mission's `media.json` `speech` | the rule kind `speech_event` |
| `ship_name` | an entry of the mission's `media.json` `ship_names` | the rule kind `ship_name` |

Not marked yet: the keys of
the tables keyed by scenery type (`data/collision.json`, `docks.json`, `lights.json`), the rule fields of kind `text` that hold a file
or effect name, the untyped mission blocks (`journal`, `opening_speech`, the whale and dragon definitions), the names a mission
defines itself (players, groups: the rule schema's kinds cover them), and `map.json` `backdrop` (a switch: the picture is always
`maps/<id>/backdrop.png`).

## Silently ignored

The loader never rejects a key it does not know, and nothing is logged for it, so a typo is indistinguishable from a feature that does
nothing. Check the spelling against the tables above when a change has no effect:

- **Unknown keys** in `ship.json`, in its `sections`, `guns`, `engines`, `wakes` and `flags` entries, and in `physics` (`Mass`, not `mass`):
  the key is dropped.
- **A misspelt key** (`sigth`, `Maxspeed`) is an unknown key, so it is dropped, while a known key with a value of the wrong type is an
  error that stops the game at launch naming the file.
- **`mod.json`**: unknown keys are ignored; `game_version`, `requires` and `format` are read and only warn; a `format` in any other file is not read (format 1 has one version per mod) (`docs/modding.md` "Sharing a mod"). A `$schema` key is ignored in every file (`docs/modding.md` "JSON schemas").
- **Object files that are not valid JSON objects** in a merged path (`docs/modding.md` rule table) are not ignored; they replace the
  table below them.

PROVISIONAL: the list describes how the loader behaves in this checkout, not a promise; keys that hold a malformed
value in the optional theme and render files (`data/hud/theme.json`, `data/render/look.json`) keep their default instead, also
without a message.

## Example: a faster cutter with a heavier gun
A mod's `ships/Ship_Navy_Cutter_Fast/ship.json`:
```json
{ "extends": "Ship_Navy_Cutter", "entity": "Ship_Navy_Cutter_Fast", "physics": { "MaxSpeed": 22.0 } }
```
and a new weapon is a key in a mod's own `data/weapons/guns.json` (object files are merged key by key across mods).

## Not exported yet
Wrecked hulls, `Ship_Debris` and two ships without meshes (`Ship_Pirate_Silver`, `Ship_Procyon_RefuelingStation`); three scenery meshes
(`AsteroidXlarge`, `IslandDragon1`, `IslandDragon7`) that have no layers in the retail MSB (listed under `unresolved_scenery` in each mission);
base/asteroid turrets (`Gun_*` not used by any ship); fleet profile (`.ckb`) files; the other-language string tables.

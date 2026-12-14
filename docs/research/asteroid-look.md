# Asteroid look

How ordinary asteroids are drawn today, what a graphics mod already does to them, and which visual changes are worth making. This is presentation only. Nothing here is a claim about a rule of the original's battle, and none of the prototypes change collision, spawning or the transforms the simulation reads.

The `asteroids` block (`game/src/render/asteroids.rs`, `docs/modding.md`) is what came out of this note. Not retail. A custom shader was tried first and then removed; the block now only adjusts the material the rock already wears.

## What an asteroid is in the engine

An ordinary rock is a map object whose type is in `assets/data/asteroids.json` (exported by `tools/export_asteroids.py` from the retail world-object definitions; armed rocks are left out of that file and stay ships). `scenario/spawn.rs` `spawn_map_objects` places every map object as a glTF scene (`data::scene`, the object's `scene` plus `.glb`) with `scenery_transform` (position and rotation only, no scale) and, when the type is in the asteroid table, a `combat::Asteroid` on that same entity.

The mesh, the material and the colour texture are the converted scene. The importer writes one glTF material per retail material, with the colour texture and the lighting of a standard lit material. There is no asteroid-specific material, normal map or shader in the classic picture. Dark-matter rocks are ordinary asteroids (their own scenes). A breakup (`combat/asteroid.rs`) spawns the child types from the same table, each a new entity with its own scene and its own `Asteroid`, so fragments are the same kind of mesh.

Armed asteroids (`Asteroid_*_Armed`, mission 11's belt and the convoy map) are island objects with guns and hit points. They are spawned as scenery and bases, not as `Asteroid`. This note's prototypes do not claim them.

Meteor "debris" is not a mesh. `nebula.rs` moves emitters along a path; the streaks are effect particles. A look change for those is a change to effects, not to rocks.

## Motion, and what must stay put

`docs/re/asteroids.md` is the behaviour. Short version for the picture:

- Mission 1's two belts are stationary and tumbling. Asteroid Belt: 24 rocks, tumble 0.5–0.9 rad/s. Montressor Asteroids: 20 rocks, tumble 0.5–0.75 rad/s. The tumble is a random axis plus a rate, applied to the entity's rotation by `combat/asteroid.rs` `asteroid_motion`.
- Other belts move. Missions 3, 5, 7, 8 and 9 use a teleporting loop; mission 4 loops; Mousetrap's skirmish belt is 53 rocks on an arc, also a teleporting loop.
- Rocks do not collide with each other. A ship that touches one knocks it off the belt. Shells damage hit points. None of that reads the drawn mesh. Collision is a transformed box rebuilt from the entity transform (`collision.rs` `update_asteroids`).

`interpolate.rs` draws the transform between the 33 ms ticks. `FixedUpdate` still sees the simulation pose. A visual change that writes the asteroid entity's `Transform` would move the collider and the point the guns aim at. The scale tweak multiplies the mesh child's local scale only, and leaves that entity alone. There is no vertex bulge: a bulge was tried, and its silhouette disagreed with the box you hit and with the shadow map.

## Lighting and the remaster profile

Classic lighting is the map's sun and ambient on Bevy's standard material. No per-rock light, no fog on the rocks, no ambient-occlusion pass unless a profile asks.

`mods/remaster/data/render/look.json` is the graphics mod. It does not have a rock of its own. Rocks are swept up by the blocks that style every lit mesh:

- `surfaces` matches the material name. The rock rule (names containing `rock`, `asteroid`, `crater`, `cliff`, …) sets roughness 0.95, bump 0.77, cavity 0.23, gloss 0.1. `shaders/surface.wesl` builds a normal and a crevice shade from the colour texture's brightness, and adds a pale rim (`rim` `[0.65, 0.75, 1]`, strength 0.22). The first matching rule wins, so that rock rule is what a material named like a crater or an asteroid gets.
- `camera`: bloom 0.09 past a threshold of 1, so only pixels brighter than 1 bloom. Contact shadows on. SSAO off (the profile notes it crashes with some effect meshes).
- `sun`: shadows on, distance 800, colour a warm white, intensity 0.4. Cascades default to 4. A measured busy port at 1080p went from about 10.8 ms to 9.2 ms when cascades went from 4 to 2 (`render/mod.rs`). That is the expensive part of the remaster picture, not the rocks.
- `sky` / `sky_light` 150: the baked sky lights the scene, including rock faces that face away from the sun. A cool rim on a rock reads against that sky.
- `ambient` 0.55 with a blue floor, so shadows are not black.

Sails, plumes, black holes, nebulae and currents are the pattern for a block that needs its own shader: a key in `look.json`, absent means classic, the mod ships the fragment shader, and the engine ships a vertex stage only when the mesh itself has to move (`sails`). Rewriting sail materials every frame cost 4.6 ms on a busy port. The asteroid block does not follow that pattern any more. It copies the material the rock already has, once, and changes numbers on the copy.

`camera.ssao` and the surfaces cavity are the ambient occlusion the engine already has. A distance fog would be a property of the camera, and it would veil ships and islands as well as rocks. Neither is an asteroid feature.

## Performance budget

A steady 60 fps wants a frame near 16.7 ms (`docs/development.md`, "Measuring a look"). `PROCYON_PROFILE=1` prints `frame_ms`, `p99_ms` and the pass list. Compare two runs of the same scene on the same machine, one with the mod and one without.

What the rock fields actually are:

| Place | Rocks | Motion |
|---|---:|---|
| Mission 1, Asteroid Belt | 24 | tumble only |
| Mission 1, Montressor Asteroids | 20 | tumble only |
| Mousetrap | 53 | along an arc |
| Mission 11 armed belt | 32 | not ordinary rocks; not claimed by the new block |

Breakup multiplies that locally (a large rock becomes two medium, each of those three small) and then the parent is gone. Tens of meshes, not thousands. They already batch by material. An extra material *type* is cheap next to the shadow cascades, as long as it is one material per retail texture and it is not rebuilt each frame. Bindless surfaces exist because hundreds of distinct materials were 12 ms a frame; a handful of rock textures are not that.

Copying the material a rock already wears, and writing a tint or a UV scale onto that copy, is the cheap end. A custom fragment shader was the expensive end in practice: it replaced the lighting and came out darker than Classic. New particle halos, one system per rock, are the other expensive end: they add entities, overdraw and transparent sorting on top of a field the player is inside. Instancing and LOD would matter if the fields were much denser than the retail ones. They are not.

## Ranked options

Payoff is how much a field of repeated, tumbling, low-detail colour meshes changes. Cost is frame time on top of the remaster picture. Risk is a wrong picture, a desync with the collider, or a change that leaks into the simulation. Rows 1 to 4 were built as a custom shader and then removed; the section after the table says why, and which stock-material knobs replaced them.

| Rank | Option | Cost | Risk | Payoff | Decision |
|---|---|---|---|---|---|
| 1 | Object-space grain: procedural roughness, normal and albedo, in the mesh's own space, seeded per rock | A few noise evaluations per rock pixel on draws that already happen. Fades when the cells are smaller than a pixel. No new draw, no new light | The custom shader that drew it was about 25% darker and flatter than Classic, and the grain did not read at the mission 1 camera | High on a shader that matches Classic's brightness. It did not | **Removed** with the custom shader. The stock stand-in is `tile` (finer colour-texture UVs, which `surfaces` also uses for its normal) and `detail` (a stronger copy of that bump) |
| 2 | Per-rock tint and a small scale | One multiply of the material colour, and the mesh child's local scale. Both are data the stock vertex and fragment shaders already read | The collider follows the asteroid entity, not the mesh child, so the scale stays visual. `vary` is clamped to 0.2 | High on a belt of one mesh, which is what these fields are | **Kept**, on the existing material: `brightness`, `tint`, `vary`. The remaster uses brightness 1.35, tint 0.14, vary 0.12 |
| 3 | Vertex bulge so the silhouette is not the authored mesh | A few noise samples per vertex, in the main pass and the shadow prepass (the shadow has to use the same shape) | The shadow and depth prepasses did run that shader, with the material bound. Their polygon depth bias is 0, and the sun's sample bias is 0.02 plus 1.8 texels along the shading normal. A bulge of a few tenths still self-shadowed (hard black facets, a sawtooth on the edge) | High up close, when it does not self-shadow. It did | **Removed.** No vertex displacement |
| 4 | Emissive seams and a cool rim | A threshold on a second noise sample, plus a fresnel, added after lighting | The seams lived in the custom shader, so they inherited its dark flatten and did not read at the mission 1 camera | Medium. A thin seam would catch the remaster's bloom; the silhouette lift is the part `surfaces` can already do | **Removed** as a second shader. **Kept** as stock terms: `shine` (roughness down, reflectance up), `glow` (a small emissive), `rim` (extra strength on the fresnel `surface.wesl` already adds) |
| 5 | Dust halo and chip debris around each rock | New particles or an extra shell mesh per rock. Mousetrap is 53 rocks before any breakup | Medium. Overdraw in the middle of a field, and more entities in the profile counters. Easy to look like a gameplay object | Medium. A fresnel rim already lifts the silhouette, which is the cheap part of a halo | Not built. The bursts block already throws sparks on impacts generally; a rock-only halo can be a later block if a field still looks bare |
| 6 | Chips and scorch where a shell hits | A listener on the existing hit, spawning a decal. Must not change damage | Medium. The hit path is simulation-adjacent; a mistake there is not visual | Medium, and only while the player is shooting | Not built. `bursts` already has impact sparks and `surface_debris` for ship materials. A rock chip would be that pattern, not a new mesh |
| 7 | Extra tumble | Free if it were the transform; a shader rotation would be a second spin | High. The collider follows the transform. A visual-only spin puts the outline where the shot does not land. The retail tumble is already 0.5 rad/s and up on the belts that look static | None on top of what the simulation already draws | Not built. `interpolate.rs` already smooths the existing tumble between ticks |
| 8 | LOD and instancing for denser fields | A second mesh path, or a custom instance buffer. High engineering cost for the render code that already batches by material | Medium. A different mesh at a distance is another way to disagree with the collider, and it is easy to break the batching the surfaces pass just gained | Low at retail counts (tens of rocks) | Not built. Revisit only if a mod places hundreds |
| 9 | Ambient occlusion as an asteroid feature | SSAO is a camera pass over the whole scene. Cavity shading is already in `surfaces` | The remaster leaves `camera.ssao` false because it crashes with some effect meshes | The crevice term already darkens cracks. SSAO would be global, not a rock look | Not built. The grain's pits darken the albedo, which is the local version |
| 10 | Distance fog | A camera setting. It veils every object | Low technically, wrong scope: it is not an asteroid change, and the sky dome already has a haze on its gas layers | Low for the rocks specifically | Not built |

Authored normal maps were set aside. The mod cannot ship textures made from the game's art, and a hand-painted set would be a content drop rather than a profile key. The grain is generated in the shader.

## What was built

The first cut was a custom material (`shaders/asteroid.wesl`, with engine vertex stages) that took the rock off `surfaces` and lit it itself: object-space grain, a per-rock tint, a vertex bulge, emissive seams and an extra rim. That shader is deleted.

It lost on the Dev PC, three ways:

- The rocks came out about 25% darker and flatter than Classic. The shader replaced the lighting path instead of sitting on it, and the crevice and normal work on top of that did not earn the brightness back.
- With the bulge at 0 the picture was clean, but the grain, seams, glints, rim and size variation were not readable at the mission 1 camera (`--script asteroid`, the belt rock framed from about 95).
- A non-zero bulge self-shadowed. The shadow caster and the depth prepass did run the custom vertex shader, and the material was bound (`PREPASS_READS_MATERIAL`), so the shadow map was not the stock un-bulged mesh. The prepass polygon depth bias is 0 constant and 0 slope. The sun then samples with a depth bias of 0.02 and a normal bias of 1.8 texels along the shading normal, which the shader kept smoother than the bulged triangles. Faces fell into their own shadow (hard dark facets, then a sawtooth along the edge). Tuning the bulge did not remove it.

Rocks now keep the existing `surfaces` material when that block is on, and the classic standard material otherwise. The same lighting and shadow path draws them. The `asteroids` block copies that material per rock and writes numbers the stock shaders already consume. See `docs/modding.md` for the keys and `mods/remaster/data/render/look.json` for the remaster values.

- `brightness` and `tint` multiply `base_color`. Tint stays warm-neutral (red at or above the brightness, blue below it). The remaster brightness is 1.28: the surfaces rock rule still multiplies by `1 - 0.23 * crevice`, and 1.06 left mission 1 darker than Classic (mean about 82,58,45 against 107,81,66). Glow and rim stay 0, which is what read as a glow at 1.35. `shine` is 0.04.
- `vary` multiplies the mesh child's local scale. The remaster leaves it at 0 so the drawn size stays on the collider. The asteroid entity's transform is not written.
- `tile` scales the colour-texture UVs (1 in the remaster, so the mesh's own planar UV is one repeat across the rock). `detail` multiplies the bump already on the surface uniform (1.15).
- `mesh` replaces the visible mesh child with one of eight shared procedural rocks (see below). Island scenery is not an asteroid and is not swapped.

Only a textured, lit, opaque or masked mesh on an ordinary `combat::Asteroid` (a belt rock or a breakup fragment) is copied. Island scenery, including the rocky islands on Mousetrap, is not an asteroid and stays on the shared `surfaces` material. A fragment whose material is blended or unlit is left classic; the spawn still tags it as an asteroid. A neutral block does not copy the material. There is no vertex displacement.

## Procedural meshes

Mission 1 at `86f5184` still looked too bright, as if the rocks were glowing. The remaster brightness, glow and rim were the cause. Those are back near Classic (brightness 1.06, glow 0, rim 0, a warm tint of 0.05). The owner then asked for the rock meshes themselves to be replaced with procedural ones, still on the surfaces material.

`mesh.enable` (default false; on in the remaster, Not retail) builds `variants` icospheres once at load (`asteroid_mesh.rs`). Each is cut by six fracture planes, ridged noise (`lumpiness`) and craters (`craters`, `crater_depth`), then scaled so its bounds are the cube `[-1, 1]³`. Subdivision 4 is 500 triangles, 5 is 720, 7 is 1280 and 9 is 2000 (20 faces times `(subdiv + 1)` squared). The remaster uses 5 (720 triangles, under 1280). The key clamps to 4..=9. Each triangle keeps its own planar UV on the face's strongest axis, so the mapping stays seam-free. Normals are averaged across corners that share a position when the faces meet at less than `crease` degrees (55 in the remaster); steeper fracture edges stay sharp. The fracture itself eases onto the plane instead of cutting a knife edge, and the ridged noise is a small share of the bulge. That replaces the icosphere's spherical UV, which stretched the colour texture into diagonal streaks. Tangents match that projection. The surfaces shader still lights them; there is no new shader and no vertex displacement in the shadow pass. On mission 1 the procedural rocks were also darker than Classic because that spherical shading averages the sun, the cavity term darkens the albedo, and the stretched UVs smeared the texture. Brightness 1.28 with glow and rim at 0 is the compensation; the flat faces are what brings the contrast back.

A rock's variant is `hash(seed, map id)`. A breakup fragment keeps its parent's id. With `shards` on it is drawn as a plane-slice of that parent's rock, then fitted to the fragment's own mesh bounds, so the pieces read as coming off it. Fragment count, colliders, motion, damage and timing are the retail ones; `BreakShard` is only a label for the drawing. With `debris` above 0, each break throws that many non-colliding chunks, 6–12% of the parent's size, wearing the parent's rock material, plus one dust puff that grows in after the flash. They drift, spin, shrink out and despawn after `debris_seconds` (4 in the remaster). The cut face of a shard is a filled cap with the same planar UVs and tangents as the shell, a jittered grid of interior vertices (at most 36) stepped across a few tilted planes, lighter when `fracture_tint` is set (remaster 0.08) and the same colour as the outside when it is 0. Both keys default off and are on in the remaster. The child's local transform is composed with the map from the unit cube onto the original mesh's bounds, so the visible box matches the mesh the collider was authored against. The asteroid entity's transform is not written. A mesh that sits on the asteroid entity itself is baked into that mesh's vertices instead, because that transform is the collider. A fragment mesh that is untextured, unlit or blended is not a paintable rock, so the swap never touched it and the retail face stayed; those faces are now hidden. The chips copy the parent's lit rock material, found anywhere under that entity, and there is no unlit grey fallback. The puff is one soft alpha billboard, about half the parent and set above the cut so it shows once the flash thins, and it does not cast a shadow. The cap is the clipped rim, ear-clipped so a concave opening is filled rather than bridged by its convex hull. A blended, unlit or untextured mesh under the fragment is hidden. The death effect is not: its flash is the retail one. The survey logs one line per fragment: `asteroid breakup: slot=<n> shard=<yes|no> where=<child|root|hidden|unseen> caps=<n> material=<surface|standard|untextured|none> debris=<n> debris_material=<surface|standard|none|unknown> meshes=<n> skipped=<reason:alpha[:name];...> effects=<n>`. `skipped=none` when every mesh under the fragment was the lit rock. Once per break it also logs every mesh inside the parent's bounds: `asteroid breakup survey: slot=<n> count=<n> <entity>:<fragment|parent|debris|puff|effect|other>:<alpha>:<name>`. `break_speed` (default 1; the remaster leaves it at 1 so the drawn pieces stay on the colliders) draws the fragment meshes at that share of the distance and tumble from the break; the entity transform stays the simulation. Chip and puff lifetime is `debris_seconds / break_speed` (remaster 4 s, since the speed scale is 1). `puff_scale` and `puff_opacity` (remaster 0.4) shrink and fade the dust. `explosion_scale` and `explosion_opacity` (remaster 0.5) do the same to the classic explosion at that break only. `fracture_roughness` (remaster 0.12) and `fracture_scale` (1.6) displace a jittered 6×6 grid of interior cap vertices (at most 36), not a fan from one centre. The rim vertices stay on the shell's cut, displacement fades to 0 there, and the interior steps across three tilted planes with a short riser plus finer grit. Tread normals are smoothed; a real step and the rim stay creased. The cap is still part of the rock mesh, so it casts with the shell rather than with its own depth bias. `fracture_tint` (default 0, remaster 0.08) lifts that fresh face above the weathered outside. `fracture_glow` (1.4), `fracture_glow_color` and `fracture_cool_seconds` (6) draw a hot rim on that cap that fades, blended and lifted off the surface so it does not stipple. `crack_glow` (0.7) with `crack_onset` (0.2) draws emissive cracks from hit points, read only. `spark_count` (6) and `scorch_dark` (0.5) answer an existing hit with sparks and a mark in the rock's frame. `trail_alpha` (0.14) leaves a small mote behind a fragment. `glint_chance` (0.15) and `glint_glow` (0.5) give some rocks a small soft sparkle that only flashes on the lit side. All of these default off.

The shapes are shared. A field of 24 or 53 rocks draws a handful of meshes, not one per rock. Frame cost is the build at load (eight meshes of 720 triangles, the remaster's subdivision 5) and then the same surfaces draw as before.

Frame cost of the material tweaks, from the draw path rather than a profiled run: no new shader, no new entities, no new lights. One material copy per rock only when a colour key is on, still on the bindless surfaces batch. Measure with `PROCYON_PROFILE=1` before treating that as a number.

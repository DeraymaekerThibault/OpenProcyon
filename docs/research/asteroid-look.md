# Asteroid look

How ordinary asteroids are drawn today, what a graphics mod already does to them, and which visual changes are worth making. This is presentation only. Nothing here is a claim about a rule of the original's battle, and none of the prototypes change collision, spawning or the transforms the simulation reads.

The prototypes that came out of this note live in the render profile's `asteroids` block (`game/src/render/asteroids.rs`, `docs/modding.md`). Not retail.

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

`interpolate.rs` draws the transform between the 33 ms ticks. `FixedUpdate` still sees the simulation pose. A visual change that writes `Transform` would move the collider and the point the guns aim at. The prototypes do not write it. Scale and bulge are in the vertex shader, so the shadow can follow them while the box stays the authored one. Keep `displace` and `vary` small for that reason: a large bulge is a rock you can see past the surface you hit.

## Lighting and the remaster profile

Classic lighting is the map's sun and ambient on Bevy's standard material. No per-rock light, no fog on the rocks, no ambient-occlusion pass unless a profile asks.

`mods/remaster/data/render/look.json` is the graphics mod. It does not have a rock of its own. Rocks are swept up by the blocks that style every lit mesh:

- `surfaces` matches the material name. The rock rule (names containing `rock`, `asteroid`, `crater`, `cliff`, …) sets roughness 0.95, bump 0.77, cavity 0.23, gloss 0.1. `shaders/surface.wesl` builds a normal and a crevice shade from the colour texture's brightness, and adds a pale rim (`rim` `[0.65, 0.75, 1]`, strength 0.22). The first matching rule wins, so that rock rule is what a material named like a crater or an asteroid gets.
- `camera`: bloom 0.09 past a threshold of 1, so only pixels brighter than 1 bloom. Contact shadows on. SSAO off (the profile notes it crashes with some effect meshes).
- `sun`: shadows on, distance 800, colour a warm white, intensity 0.4. Cascades default to 4. A measured busy port at 1080p went from about 10.8 ms to 9.2 ms when cascades went from 4 to 2 (`render/mod.rs`). That is the expensive part of the remaster picture, not the rocks.
- `sky` / `sky_light` 150: the baked sky lights the scene, including rock faces that face away from the sun. A cool rim on a rock reads against that sky.
- `ambient` 0.55 with a blue floor, so shadows are not black.

Sails, plumes, black holes, nebulae and currents are the pattern for a new block: a key in `look.json`, absent means classic, the mod ships the fragment shader, the engine ships a vertex stage only when the mesh itself has to move (`sails`, and now asteroids), and the uniform is not rewritten every frame. Rewriting sail materials every frame cost 4.6 ms on a busy port. The asteroid material is built once; the per-rock seed is a `MeshTag`.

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

So a fragment-shader grain and a vertex bulge on the existing draws are the cheap end. New particle halos, one system per rock, are the expensive end: they add entities, overdraw and transparent sorting on top of a field the player is inside. Instancing and LOD would matter if the fields were much denser than the retail ones. They are not.

## Ranked options

Payoff is how much a field of repeated, tumbling, low-detail colour meshes changes. Cost is frame time on top of the remaster picture. Risk is a wrong picture, a desync with the collider, or a change that leaks into the simulation.

| Rank | Option | Cost | Risk | Payoff | Decision |
|---|---|---|---|---|---|
| 1 | Object-space grain: procedural roughness, normal and albedo, in the mesh's own space, seeded per rock | A few noise evaluations per rock pixel on draws that already happen. Fades when the cells are smaller than a pixel. No new draw, no new light | Low. Off unless `detail` > 0. Does not move the collider | High. The colour textures are small and shared; this is the difference between copies of one rock and a field | **Built** as `detail` and `grain`. 3D value noise rather than triplanar 2D noise: a closed rock has no projection plane, and one 3D sample replaces three planar ones with no blend seam. Triplanar would be the tool for a 2D texture that has to wrap a rock without UVs |
| 2 | Per-rock tint and a small scale | One multiply in the fragment shader, one in the vertex shader | Low if the scale stays inside about ±10%. The collider does not scale with it, so a large `vary` is a rock whose outline lies outside the box you hit | High on a belt of one mesh, which is what these fields are | **Built** as `tint` and `vary`. `vary` is clamped to 0.2; the remaster uses 0.06 |
| 3 | Vertex bulge so the silhouette is not the authored mesh | A few noise samples per vertex, in the main pass and the shadow prepass (the shadow has to use the same shape) | The shadow and depth prepasses do run that shader, with the material bound. Their polygon depth bias is 0, and the sun's sample bias is 0.02 plus 1.8 texels along the shading normal, which is kept smoother than the bulged triangles. A bulge of a few tenths still self-shadows (dark facets, sawtooth on the edge) | High up close, when it does not self-shadow | **Built** as `displace`, clamped to 1.5. **Off in the remaster** (0). A cautious trial is about 0.08, not 0.4 |
| 4 | Emissive seams and a cool rim | A threshold on a second noise sample, plus a fresnel, added after lighting so they glow in shadow and can pass the bloom threshold | Low. Too strong a `veins` looks painted on; the default is 0 | Medium-high. Bloom is already on in the remaster, so a thin seam brighter than 1 catches it. The rim separates the rock from a dark sky; `surfaces` already has a mild rim, and this one is extra and per-block | **Built** as `veins`, `vein_color`, `rim`, `rim_color`. The vein brightness pulses with the frame clock. The mesh does not |
| 5 | Dust halo and chip debris around each rock | New particles or an extra shell mesh per rock. Mousetrap is 53 rocks before any breakup | Medium. Overdraw in the middle of a field, and more entities in the profile counters. Easy to look like a gameplay object | Medium. A fresnel rim already lifts the silhouette, which is the cheap part of a halo | Not built. The bursts block already throws sparks on impacts generally; a rock-only halo can be a later block if a field still looks bare |
| 6 | Chips and scorch where a shell hits | A listener on the existing hit, spawning a decal. Must not change damage | Medium. The hit path is simulation-adjacent; a mistake there is not visual | Medium, and only while the player is shooting | Not built. `bursts` already has impact sparks and `surface_debris` for ship materials. A rock chip would be that pattern, not a new mesh |
| 7 | Extra tumble | Free if it were the transform; a shader rotation would be a second spin | High. The collider follows the transform. A visual-only spin puts the outline where the shot does not land. The retail tumble is already 0.5 rad/s and up on the belts that look static | None on top of what the simulation already draws | Not built. `interpolate.rs` already smooths the existing tumble between ticks |
| 8 | LOD and instancing for denser fields | A second mesh path, or a custom instance buffer. High engineering cost for the render code that already batches by material | Medium. A different mesh at a distance is another way to disagree with the collider, and it is easy to break the batching the surfaces pass just gained | Low at retail counts (tens of rocks) | Not built. Revisit only if a mod places hundreds |
| 9 | Ambient occlusion as an asteroid feature | SSAO is a camera pass over the whole scene. Cavity shading is already in `surfaces` | The remaster leaves `camera.ssao` false because it crashes with some effect meshes | The crevice term already darkens cracks. SSAO would be global, not a rock look | Not built. The grain's pits darken the albedo, which is the local version |
| 10 | Distance fog | A camera setting. It veils every object | Low technically, wrong scope: it is not an asteroid change, and the sky dome already has a haze on its gas layers | Low for the rocks specifically | Not built |

Authored normal maps were set aside. The mod cannot ship textures made from the game's art, and a hand-painted set would be a content drop rather than a profile key. The grain is generated in the shader.

## What was built

One block, four ideas, all off at 0. See `docs/modding.md` (`asteroids`) for the keys and `mods/remaster/data/render/look.json` for the values the remaster turns on. The vertex stages are `game/src/render/asteroid_vertex.wesl`, `asteroid_prepass.wesl` and `asteroid_shape.wesl`. The mod ships `mods/remaster/shaders/asteroid.wesl`.

While the block is active it takes the rock's mesh instead of `surfaces`, and copies that block's roughness, bump, cavity, gloss and rim into the new material so the remaster's existing rock shade stays underneath the grain. Only a mesh on an ordinary `combat::Asteroid` (a belt rock or a breakup fragment) is claimed, and only when that material is textured, lit, and opaque or masked. Island scenery, including the big rocky islands on Mousetrap, is not an asteroid and stays on `surfaces`. A fragment whose material is blended, unlit, or untextured is not claimed either; the spawn still tags it as an asteroid. A baked surface map, if the player has made one, is not read for those meshes; the relief comes from the colour texture, as `surface.wesl` does when no map is present. An all-zero `asteroids` block does not take the mesh, so the picture stays on `surfaces` (or on the classic material when there is no profile).

Frame cost, estimated from the draw path rather than from a profiled run: no new entities, no new lights, one material per rock texture, built once. The grain is on the order of ten noise samples per covered pixel, the bulge a handful of samples per vertex in the main pass and the shadow pass. Against the remaster's shadow cascades (several milliseconds on a busy port) a field of about 50 rocks should sit well under a millisecond. Measure with `PROCYON_PROFILE=1` before treating that as a number.

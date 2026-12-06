## Summary

Adds Options > Graphics, in the main menu and in the in-game Esc menu, so the Remaster look can be switched on without opening Mods and its cost can be turned down without editing the render profile.

The Remaster profile's blocks are sorted into five groups (Lighting & shadows, Volumes, Particles & smoke, Crew, sails, deck life, Screen effects). Each group is Low, Medium or High. Quality sets all five at once and shows Custom when they differ. The choice is saved in `settings.json` and merged over the profile when the profile is read. Remaster is off unless the player turns it on: with no `graphics` entry the game starts in the classic look, and an older `mods.json` that had the mod ticked is brought into line on that start. Once Remaster is on, High leaves the profile exactly as authored. A block the profile does not have is never added.

Group and Remaster changes apply after restart. The page says so. That apply point is one constant (`render::graphics::APPLY`).

With Remaster on, Control Options' **Remaster / Classic** (L, unless rebound) swaps the picture in the running battle. The key does nothing while Remaster is off. It is not a dev-only cheat.

The key swaps the whole Remaster picture that is already on screen: sail, hull and volume materials and the sail and current meshes (both handles are kept), wakes back to the retail ribbon, engine plumes hidden and the retail exhaust sprites restored, and the profile-only entities hidden rather than despawned (volumetric nebulae and black holes, deckhands, sky dome, tracers, bursts, beams, bolts, effect lights). The camera post stack, HDR and the sun still swap. Flipping back puts the same handles and visibility on again.

What it still cannot do live: shells and flight effects whose emission was already thinned keep that thinner rate until they end (new ones follow the look in force), and the sun's illuminance is not scaled a second time. Quality groups are not on this key; they still apply after restart.

Comfort (camera shake, colour fringing, vignette, bloom, full-screen flashes) is not in this change. The options list is where that page goes.

Fixes #800

## What each group changes

| Group | Blocks | Medium | Low |
|---|---|---|---|
| Lighting & shadows | `sun`, `placed_lights`, `lights`, `sky_light`, `ambient`, `ambient_floor`, `surfaces` | half the shadow distance, 2 cascades, 1024 shadow map; placed budget and clusters halved; effect-light shadows off | sun shadows off; budget and clusters quartered; effect-light shadows off; sky light off |
| Volumes | `nebulae`, `black_holes`, `sky`, `currents` | nebula steps about 60%, at most one light step; black-hole volume steps halved (at least 8); two sky gas layers | 4 nebula steps, no light steps; volume steps 8; one sky gas layer |
| Particles & smoke | `smoke`, `bursts`, `tracers`, `engines`, `wakes`, `beams`, `lit_smoke`, `fx_gain`, `shell_gain`, `hide_effects` | softness, counts, particle shares and beam motes at about 60%; two wake ribbons | softness 0, lit smoke off, counts and shares at about 35%; one wake ribbon |
| Crew, sails, deck life | `deckhands`, `sails`, `flags` | crew caps halved, range and detail distance at 75% | caps quartered, range and detail distance halved |
| Screen effects | `camera` | contact shadows off | contact shadows and ambient occlusion off |

`ambient`, `ambient_floor`, `surfaces`, `currents`, `fx_gain`, `shell_gain`, `hide_effects`, `sails` and `flags` are in a group so a new block cannot be forgotten, and they are not rewritten: they have no cheaper step that is still the same effect. Bloom, vignette, colour fringing and camera shake are not rewritten either.

## Test plan

- [ ] `cargo fmt` and `cargo clippy -- -D warnings` in `game/`
- [ ] `cargo test` (asset tests may be skipped where the import is not present)
- [ ] `ruff check` on `tools/package_release.py`
- [ ] Unit: every top-level key of `mods/remaster/data/render/look.json` has a group, and a key without one fails the test
- [ ] Unit: High and a missing `graphics` entry do not change the profile; Low and Medium change only cost keys; a profile that lacks a block does not gain it
- [ ] Unit: Low and Medium on the Remaster profile parse to the expected `Look`
- [ ] Unit: graphics settings round-trip through `settings.json`, and the default is not written. No `remaster` key is classic, and that turns the Remaster mod off
- [ ] Unit: the compare key leaves ship transform, orders and hit points identical to a run that never flipped, and does nothing while Remaster is off
- [ ] In game: main menu > Options > Graphics, and Esc > Options > Graphics. Change a group, restart, and confirm the note. With Remaster on, L swaps the picture; with it off, L does nothing

Co-authored with Grok

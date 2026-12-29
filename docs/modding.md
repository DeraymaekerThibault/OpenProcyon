# Modding

A mod is a folder of files that the game lays over the player's imported assets at launch: data (JSON), models (glTF `.glb`),
images (PNG) and sounds (OGG). No code and no patching: ships, guns, maps, custom missions and campaigns, sounds, UI art, fonts
and the graphics look are all files. When something needs the engine to change, see "Sharing a mod" below.

## Your first mod in 5 minutes

You need a source checkout with the game imported (`make assets`, see the README). Make Silver's Man-o'-War cheaper in skirmish:

1. Copy the example: `cp -r mods/silver-skirmish local/my-mod` (`local/` is git-ignored scratch).
2. Open `local/my-mod/ships/Ship_Pirate_Silver/ship.json` and change `"points": 255` to `"points": 100`.
3. In `local/my-mod/mod.json` change `id` to `my-mod` and `name` to your own (the folder name is the id; the example mods need
   `id`, `name`, `version`, `category`, `description`).
4. Run it from the checkout root: `make run ARGS='--mod local/my-mod'`. Open Skirmish, set your row's fleet type to Pirate in the
   lobby (Silver's ship is a Pirate hull, and the fleet screen lists only your fleet type's ships), then open the fleet screen:
   it is listed under Available Ships as "Pirate Man-O-War" at its new cost, 100.
5. To see exactly what the game got, open `local/overlay/ships/Ship_Pirate_Silver/ship.json` (one line of JSON): the
   overlay holds the base files with your files laid over them, rebuilt at every launch. Restart after every edit.

Three things to know before you go further:

- `"extends": "<Id>"` copies that ship and changes only the keys you give. The same id as the folder changes that ship in place; a
  new id (a new folder) adds a ship beside it.
- A key the game does not know is ignored without a word: a typo such as `"sigth"` does nothing. Compare the spelling with
  [data-format.md](data-format.md#shipjson-keys).
- Nothing changes? Check the folder nesting (`my-mod/mod.json`, not `my-mod/my-mod/mod.json`), that you restarted, and
  ["Troubleshooting"](#troubleshooting).

The longer walk-through below ("Your first mod") builds a mod from scratch.

## Where things live

| Doc | What it holds |
|---|---|
| `docs/modding.md` (this page) | making, testing, installing and sharing mods: the overlay, ships, weapons, sounds, strings, UI art, the render profile |
| `docs/missions.md` | the guide to writing a custom mission (folder layout, `map.json` / `mission.json` / `media.json` keys, a worked example, the test loop) |
| [`docs/rule-types.md`](rule-types.md) | the reference for every mission rule Type: its fields, defaults and what it does (the field tables are generated from `--dump-rule-schema` by `tools/gen_rule_types.py`) |
| `docs/data-format.md` | the layout of the imported `assets/` folder and its JSON files: what a mod file replaces or extends |
| `docs/development.md` | for engine contributors: the daily loop, checks, smoke tests, module ownership |
| `docs/wot-format.md` | notes on the retail property files the importer reads |
| `docs/examples/` | tested example data (`gate-ambush.mission.json`, the mission the guide walks through) |
| `docs/re/*.md` | specifications of the original game's behaviour (rules, numbers, formulas) written from data files, the manual and play, one file per system; read them to learn what a rule does, not to copy |
| `mods/` | the example mods the project maintains: `canister-shot`, `faction-colors`, `free-camera`, `game-speed`, `remaster`, `silver-skirmish` |

## Your first mod

A Pirate Man-o'-War in skirmish at 255 points, with its own name (`mods/silver-skirmish` is a working copy):

```
my-mod/
  mod.json                                  {"name": "Silver in skirmish", "version": "1.0", "category": "Ships",
                                             "description": "Silver's ship as a skirmish Man-o'-War."}
  ships/Ship_Pirate_Silver/ship.json        {"extends": "Ship_Pirate_Silver", "skirmish": true, "points": 255,
                                             "display_name": "MY_SILVER_NAME"}
  menu/strings.json                         {"MY_SILVER_NAME": "Silver's Man-o'-War"}
```

Paths inside the folder mirror the imported `assets/` folder (its layout: [data-format.md](data-format.md)). `extends` copies a
ship and changes only the keys you give: the parent is the ship folder named by `extends`, and a ship that extends its own id
(as above) changes that ship in place, while a new id adds a copy beside it. Try it with `./openprocyon --mod /path/to/my-mod`
(from a source checkout: `make run ARGS='--mod /path/to/my-mod'`; repeatable, later mods win), or install it as a player does
(below). The overlay is built at launch, so restart after every change; ["Testing a mod"](#testing-a-mod) lists the quick ways to
see the result and ["Troubleshooting"](#troubleshooting) what to check when nothing changes. More examples in `mods/`:
`canister-shot` (a gun whose shell splits in flight, ["Cluster bullets"](#a-new-weapon)), `faction-colors` (JSON only: recoloured effects and a wake tint), `free-camera`, `game-speed`, `remaster` (a whole graphics look),
`silver-skirmish` (this page's example, which also names an existing hull icon). A ship of your own needs only a model and a short
`ship.json` (["A ship from a model"](#a-ship-from-a-model)); a weapon of your own is a gun entry and a bullet entry
(["A new weapon"](#a-new-weapon)).

## Sharing a mod

- **Your mod is yours.** Keep it in your own repository or a zip; players drop it into their mods folder. The OpenProcyon
  repository does not take in third-party mods: `mods/` holds only the examples the project maintains.
- **Nothing from the original game.** Do not ship retail files or anything converted from them (models, textures, sounds,
  strings, maps), not even edited or upscaled. Every player has their own import, so a mod may *use* retail content by
  reference: `extends` a retail ship, name a retail sound or effect, or map a retail texture onto your model with a
  `retail:<texture>` material (see "A ship from a model"). What you ship must be your own work or under a licence that allows
  redistribution; put a `LICENSE` file in the folder.
- **Say which engine you need.** The engine is pre-1.0: file layouts can still change and a mod may need small fixes after an
  update. Give the OpenProcyon version (or later) you tested with, in `mod.json` `game_version` (the engine warns when it is older than that).
- **You support your mod.** The project maintains the engine and the examples in `mods/`, nothing else. Questions and bugs
  about a mod go to its author. Report a problem to OpenProcyon only when it also happens with no third-party mods switched on,
  or when a few files of your own show it. This guide is the help there is for making mods: there is no promise of an answer to
  questions about a particular mod.
- **Engine changes go upstream.** If a mod needs something files cannot express, open an issue describing it, or a pull request
  ([CONTRIBUTING.md](../CONTRIBUTING.md)). Generic features that help every mod are welcome; a feature only one mod uses is better
  done in that mod.

## Installing and switching on

Unzip a mod into `<user data dir>/mods/` (`~/.local/share/openprocyon/mods` on Linux, `%APPDATA%\openprocyon\mods` on Windows;
`$XDG_DATA_HOME/openprocyon/mods` when that variable is set), so that the mod's own `mod.json` sits at
`mods/<folder>/mod.json`, not one folder deeper (a zip that unpacks to `name/name/` leaves the mod listed but empty). Then switch it
on with the Mods button in the corner of the main menu: a sortable list (the Category pull-down filters; click a
row for its details; tick its box, double-click it or use Switch on / Switch off). The choice is stored in `mods.json` beside that
folder (`{"enabled": ["id", ...], "disabled": ["id", ...]}`). The order of `enabled` is the load order, later wins: a switched-on
mod's panel shows its place ("Load order: 2 of 3") with Earlier / Later buttons. When two switched-on mods replace the same files
(merged files and `extends` files combine and the files at the top of the folder, such as `LICENSE`, are no asset, so they do not
count; a texture override counts by the texture it replaces), both get the attention mark, and the panel names the other mod
and which of the two has its copies used.
Ids in `mods.json` that no folder has are ignored. A user mod stays off until switched on; dropping a folder in never switches
anything on. A user mod replaces a bundled one with the same `id` (of two user folders with one `id`, the first found is kept).

Mods that ship with the game live in `mods/` (the checkout's, or next to the executable in a download) and are off until ticked,
except those marked `"default": true` (`free-camera`, `game-speed`), which are on until the player switches them off.

Layers, bottom to top: the imported assets, `content/` (what ships with the code), the switched-on mods in `mods.json` order, then
the `--mod` folders in command-line order. A `--mod` folder needs no switching on and does not appear in the Mods screen.

The Mods screen's **Effect** line says whether a mod `changes gameplay` or is `looks only`. It is computed, not declared: when the
screen first opens, the game lays each installed mod over the imported assets alone (only the folders the simulation reads:
`ships/`, `data/`, the maps' JSON, `fx/MeteorStorm.json`) and compares the simulation data digest of a network match with the
base's (`commands/net/digest.rs`, about a second a mod, in the background; the log prints each result with the items a gameplay
mod changes). Only a gameplay mod must be on both machines of a network match, at the same version. A mod whose data does not
load on the base alone (one that needs another mod) shows `not checked`. A mod's own `category` is only its filter in the list.

`mod.json` is optional for the loader (a folder without one, or with one that is not valid JSON, is listed under its folder name
in the category "Other"), but write one: the project's own `tests/test_bundled_mods.py` requires `id` (equal to the folder name),
`name`, `version`, `category` and `description` of every mod in `mods/`. `mod.json` itself is not copied into the overlay; the game
prints `mod <name> <version> <description>` to the console when it lays each mod over the assets.

| Key | Meaning |
|---|---|
| `id` | default: the folder name |
| `name`, `version`, `description` | shown in the Mods screen (`name` defaults to the id) |
| `category` | the Mods screen's filter (default "Other") |
| `missions` | the order of a mod campaign's missions (see the custom-mission row below) |
| `default` | bundled mods only: on until switched off; ignored in user mods |
| `format` | the mod file-format version, an integer; the engine reads format 1 (current), and a missing key means 1. A larger number logs a warning that some of the mod may be ignored. It is the only version of the mod's files: a `map.json`, `mission.json`, `script.json` or `media.json` has none of its own (`docs/data-format.md` "Format 1") |
| `game_version` | the oldest engine version the mod was made for, `"x.y.z"` (compared with `--version`). A newer requirement logs `warning: mod "<id>" asks for OpenProcyon x.y.z or newer; this is ...` at launch; the mod still loads |
| `requires` | ids of other mods this one needs, `["base-pack"]`. One that is not installed, or installed but switched off, logs a warning naming both mods; the mod still loads (a `--mod` folder counts as installed). The Mods screen's model (`ModList::warnings`) carries the same text |
| `$schema` | editor hint, ignored (see "JSON schemas") |

Keys the loader does not know are ignored, and a known key of the wrong type counts as absent.

### JSON schemas

`openprocyon --dump-schemas <dir>` writes JSON Schemas (draft 2020-12) for the files a mod writes: `ship.schema.json` (`ships/<Id>/ship.json`),
`guns.schema.json` and `bullets.schema.json` (`data/weapons/*.json`), `crew_nodes.schema.json` (`data/crew_nodes.json`), `lights.schema.json` (`data/lights.json`),
`mod.schema.json` (`mod.json`), `map.schema.json` (`maps/<id>/map.json`: sky, lighting, `world_half`, players, scenery, nebulae, mines, skirmish end rules), and `mission.schema.json`, `script.schema.json` and `media.schema.json` (the story, a skirmish map's rule script and the words: top-level keys and the ship, task, rule, point, point set, map text, animal and speech entries; PROVISIONAL, see below), and `collision.schema.json` and `docks.schema.json` (`data/collision.json`, `data/docks.json`: scenery collision shapes and dock points by type). It needs no game assets and exits 0. They are generated from the types the loader reads, so key names,
types and the field descriptions in the editor's hover are what the game really takes; tools linking the engine get the same from
`openprocyon::authoring::schemas()`. Unknown keys stay allowed (the loader ignores them), so a misspelt key is not an error in the editor but
is not offered either (`--check-mod` warns about it, with the nearest known key). In the ship, guns and bullets schemas every property carries `"x-origin"` (`"retail"`, or `"engine"` for a key the engine adds: `ENGINE_SHIP_KEYS` / `ENGINE_GUN_KEYS`), and a ship key (or the gun key `Can Be Fired While Cloaked`) the engine fills in when it is left out carries `"x-default-from"` (vocabulary: `docs/data-format.md` "Where a missing key comes from"); the entry of the guns and bullets schemas also carries `"x-required-new"`. Every key of `ship.json` (and of its parts: `physics`, a section, a gun mount, an engine, a crew place, a light, ...), of a gun or bullet entry and of `mod.json` has a short `"title"`, the label a form shows for it, next to the key (never only on the type a `$ref` names; a ship's or entry's `extends` reads "Based on"); the prose a player reads (`mod.json` and `map.json` `description`, a mission task's and a speech line's `text`) carries `"x-multiline": true`, the hint for a multi-line text box. A string that names another thing (a ship class, a gun, a sound, a string id, a `media.json` message, ...) carries `"x-ref"` with the kind it names, the hint for a picker (vocabulary: `docs/data-format.md` "Fields that name another thing"). The keys of `ship.json` and of a gun or bullet entry are sorted into form sections: each key names its own in `"x-group"`, and the root (the ship's, or the entry's) lists them in order in `"x-groups"` (ship: Basics, Combat, Movement, Look and sound, Advanced; gun: Basics, Firing, Range and accuracy, Aiming, Look and sound; bullet: Basics, Flight, Payload, Look and sound). Presentation only: a group says nothing about a value. No key is marked required: a mod file is merged over its parent (`extends`, or the retail entry of the same name) before
the game reads it, so a ship that only says `{"extends": "Ship_X", "points": 100}` or a gun entry that changes a few keys of a retail gun is
valid. What the game demands of the merged result is still checked by the loader (and `--check-mod`, see "Testing a mod"), not by the editor.
What a *new* gun or bullet must set is listed apart, as the annotation `"x-required-new"` on the entry of `guns.schema.json` /
`bullets.schema.json` (dotted fields such as `visual.pivot`; validators ignore it, and a test keeps it equal to what the loader needs).
`--check-mod` uses it: a new entry gets every missing field
listed at once, each at its own place (`data/weapons/guns.json`, `/Gun_X/visual/pivot`), and a change to a retail entry gets nothing.
The ship schema carries the same annotation on its root, `"x-required-new"`, PROVISIONAL:
`race` (not empty), `core_hp`, `points` and the five `physics` numbers (`Mass`, `MaxThrust`, `MaxSpeed`, `RotationalFriction`,
`MaxAngularAcceleration`). The loader would fill each of them silently (no race, the model's core HP, 0 points, the Navy Cutter's physics),
so `--check-mod` asks a *new* ship (one with no `extends` and no retail ship of that id) to state them, each missing one as its own error
(`/physics/Mass`); an empty `race` is an error, since the race picks the crew faces and voices, outfits, sails and trails. A ship that
`extends` another one, or changes a retail ship, inherits them and gets none of these errors. Needs the imported assets, like the guns and bullets.

In VS Code, either name the schema in the file (the loader ignores a `$schema` key):

```json
{ "$schema": "../../schemas/ship.schema.json", "extends": "Ship_Navy_Cutter" }
```

or map files to schemas once in `.vscode/settings.json`:

```json
{ "json.schemas": [
  { "fileMatch": ["ships/*/ship.json"], "url": "./schemas/ship.schema.json" },
  { "fileMatch": ["data/weapons/guns.json"], "url": "./schemas/guns.schema.json" },
  { "fileMatch": ["data/weapons/bullets.json"], "url": "./schemas/bullets.schema.json" },
  { "fileMatch": ["data/crew_nodes.json"], "url": "./schemas/crew_nodes.schema.json" },
  { "fileMatch": ["data/lights.json"], "url": "./schemas/lights.schema.json" },
  { "fileMatch": ["mod.json"], "url": "./schemas/mod.schema.json" },
  { "fileMatch": ["maps/*/map.json"], "url": "./schemas/map.schema.json" },
  { "fileMatch": ["data/collision.json"], "url": "./schemas/collision.schema.json" },
  { "fileMatch": ["data/docks.json"], "url": "./schemas/docks.schema.json" }
] }
```

`$schema` is ignored in `ship.json`, `mod.json`, `map.json`, `mission.json`, `script.json`, `media.json`, `guns.json`, `bullets.json`, `data/crew_nodes.json`, `data/lights.json`, `data/collision.json` and `data/docks.json`. `map.schema.json` documents the keys the engine already read from `map.json` (their names, types and defaults are unchanged); a value of the wrong type still counts as absent in the game, the schema is what an editor should offer. `--check-mod` warns about unknown `map.json` keys. `mission.schema.json`, `script.schema.json` (the same layout) and `media.schema.json` list the keys of those files from `data::MissionDoc` and `data::MediaDoc` (PROVISIONAL: the typed views are built like `MapDoc`, but the interpreter and the other readers still read the JSON as written, so a key the game starts to read must be added to the type too; they also list the retail exporter's keys the engine does not read, marked so, except `source`, `unresolved_scenery` and `unresolved_ships`, which are not part of format 1; none has a `format` key: the mod's `mod.json` `format` is the version). The entries of `conditions`, `actions`, `complete_when` and `fail_when` are not in them: their vocabulary is `--dump-rule-schema` (mission rules) in "Authoring missions". `--check-mod` warns about unknown keys of these files, and of `data/collision.json` and `data/docks.json`; `authoring::unknown_key_findings(schema, doc, file)` does that for a tool.


## Testing a mod

| Goal | How |
|---|---|
| load a mod without installing it | `--mod <folder>` (repeatable; a relative path is relative to where you start the game, `tools/shot.sh` makes it absolute against your directory first; a folder that does not exist, or a file, stops the launch with an error naming the path; no need to switch it on; later `--mod`s win). A ship or weapon file the game cannot load stops the launch with the loader's message, which names the mod's own file. From a checkout: `make run ARGS='--mod mods/x'` |
| play-test only this mod | `--only-mod` together with one or more `--mod <folder>`: the player's installed mods are not loaded at all (`mods.json` is neither read nor written), only the `--mod` folders, in order. The engine's own `content/` overlay still applies. `--only-mod` without a `--mod` stops the launch with an error. |
| start a battle at once | `--map <id>` (a skirmish map such as `red_rover`, or your mod's map), `--mission N`, with `--ship Ship_Id` (your own ship; on a mission it replaces the mission's command ship, `docs/missions.md` "The human's ship"), `--allies A,B`, `--enemies A,B` (`none` for no enemies) and `--speed N` (fast-forward); `--menu skirmish` (or `mods`) opens that screen; `--lobby "map=border_dispute;points=1000;limit=10;slots=human,7*computer"` sets the skirmish lobby up (see `docs/development.md`) |
| try one gun | `./openprocyon --mod <folder> --try-weapon <gun id> [--ship Ship_Id] [--enemies A,B]` (not retail; the editor's "Try this weapon" runs it) starts a test battle with no map: the gun (a key of the merged `data/weapons/guns.json`, so a mod's own gun, an `extends` variant and its bullet's cluster children work) on every mount of your ship (`--ship`, else `Ship_Navy_Cutter`), whatever the mount type, and one target, a `Ship_Pirate_Schooner` (`--enemies` for others), 70 units to starboard (more targets go ahead, to port, astern, then farther out). A target never fires and never moves; your ship starts with auto fire on (`A` switches it off) and an attack order on the first one, so direct-fire guns fire on every reload (a lobbing or mine-laying gun fires as in a battle: arm its bank and click the sea; a point-defence gun fires only at torpedoes and mines, and a repair shell heals only friendly ships, so neither shows anything here). An unknown gun, ship or target class stops the launch with the message and exit code 2, as does `--try-weapon` with `--map`, `--mission`, `--lobby`, `--menu`, a network flag (`--host`, `--join`, `--join-code`, `--invite`) or `--allies`. Add `--shot out.png --shot-frame 300` for a picture. PROVISIONAL: the arena, the target and where it sits are the engine's choice |
| a picture | `./openprocyon --mod x --map red_rover --ship Ship_Id --shot out.png --shot-frame 300 [--dist D --yaw Y --pitch P]` writes a 1280x720 PNG and exits; a list `--shot-frame 100,300` writes `out_100.png`, `out_300.png`. `--shot` implies `--fixed-step`: every frame is one 33 ms tick at 1x whatever the frame rate, the cosmetic draws (ship names, stars) use a fixed seed, and the battle seed is the default one, so the same command gives the same picture on every run (`PROCYON_FIXED_STEP=0` switches the fixed step off; `--seed N` / `PROCYON_SEED=N` pick another battle seed and still apply). In a checkout `tools/shot.sh local/x.png` does the same through cargo and checks the picture is not black (`--script damage`, `fxtest`, `victory`, ... stage a situation; the names are listed in `game/src/smoke/mod.rs`) |
| what the merged files look like | open them in `local/overlay/` (above) |
| the engine version | `--version` prints `OpenProcyon <version>` and exits, with no window or assets (compare with a mod's `game_version`) |
| the flags | `--help` (or `-h`) prints the supported flags and exits 0, with no window or assets |
| the whole mod | `--check-mod <folder> [--json]` lays the mod (and the mods its `mod.json` `requires`, when installed) over the imported assets in a scratch folder and reports without opening a window. **Errors**: a file the loader skipped (not JSON, `extends` an unknown file, a bad `set` pointer, a keyed-list `merge` mistake, a texture that is no PNG) with the loader's own message; `mod.json` keys of the wrong type or a `game_version` that is no version; a section whose `layer` is not in the model; a mount with no `gun` or no `arc_deg` (at the mount); a mount with no `pos`/`rot` and no hardpoint node of its name; a `gun` that is not in `guns.json`; a mount's `bank` with no number the game can read (it takes it as bank 0) or that is no string; a gun's `BulletTypeName_Primary` that is not in `bullets.json`; a gun or bullet entry whose `extends` names no entry of its file (or goes round in a circle); a ship the game cannot load for any other reason (the loader's message); `data/weapons` tables the game cannot load; a `data/lights.json` entry the game leaves out (no `pos`, a negative number, a `range` outside 0..400, a `section`); a mission with errors (as `--check-mission`, including ship `type`s, sounds and the backdrop); a skirmish map (any map without `"campaign": true` and without a `mission.json`) the lobby cannot start: no players, no `playable` player, no opponent (a second playable player on another team than the first's, or on none), a playable player of a historical map (`assemble` false) whom no placed ship names, a team without `race` on an open map whose teams are not free (the lobby's own rules, `authoring::lobby_check`); a player's `team` that is no index of `teams`; the `player` of a base or armed asteroid that is no index of the owners (the map's `players`, or the `players` of its `mission.json`); a mine `type` that is not in `bullets.json`. **Warnings**: a key no schema knows (`ship.json` and its nested objects, `guns.json`, `bullets.json`, `crew_nodes`, `data/lights.json`, `data/collision.json`, `data/docks.json`, `mod.json`, `map.json`, `mission.json`, `script.json`, `media.json`; with the nearest known key), `game_version` newer than this engine, `format` newer than 1, a `format` key in a map's own files (the mod's `mod.json` `format` is the only version; the file still loads), a `requires` mod that is not installed, a `missions` id with no folder; an `adjacent` or `parent_layer` that is no section's layer; a damaged-variant layer (`<A>Damage_<B>`) no swappable section's layer matches (it is never shown); a hardpoint node that counts as a gun mount only because its name contains `mount`, `lancer` or `turret` (give the node a `kind`); a `bank` the game reads but not written `Bank` and digits (`3` for `Bank03`); a bank whose mounts name different guns (the original gives a bank one gun and the Arms screen swaps it whole; PROVISIONAL); a ship flagged `skirmish` whose `race` is no fleet race (Navy, Pirate, Procyon: the fleet screen never offers it); a `display_name` with no text in the merged `menu/strings.json` (the menus show the ship's id instead); a base (or armed asteroid) on a map whose type is no ship class or a class without `guns` (it stays plain scenery: it never fires and cannot be boarded), or that has no `id` (PROVISIONAL); an effect (`fx/<name>.json`) or sound that does not exist; a texture override no model uses; in missions: a group, path, volume or objective point nothing uses, a repeated rule name, a keyed `$remove` of an entry the list has not, a ship, scenery object or mine outside `world_half`, scenery whose `scene` model is not under `models/`, a world object `id` used twice among `map.json` `objects`, `ships` and `mines` and the mission's `ships`, animals and dragons (the finding is at the later entry and names the earlier one by file and JSON pointer; also for a map with no rules file; PROVISIONAL, a warning because no retail file could be read), a nebula whose `map.json` entry, mission `environment.nebulae` record and `volumes` polygon disagree (`docs/missions.md` section 8; PROVISIONAL). Without imported assets only what the mod's own files show is checked and one warning line says what was skipped. Plain output is `<file>: <level>: <path>: <message>` per finding, then `<mod>: N errors, M warnings`; `--json` prints `{"version", "mod", "engine", "errors", "warnings", "inherited", "findings": [...]}` (`version`: the layout of this output, `authoring::CHECK_MOD_VERSION`, now 1; raised when a field is renamed, removed or changes meaning, so a tool refuses one it does not know) with the fields of `authoring::Finding` (`level`, `file`, `path`, `pointer` (the same place as a JSON pointer, `/guns/Gun_A/arc_deg`, unambiguous where `path` is not: a key may hold `.` or `[`), `rule`, `rule_index`, `rule_name`, `list`, `item`, `nested`, `at`, `field`, `message`, `suggestion`, `inherited`; indices count from 0). **Inherited warnings**: when the mod changes a retail map or mission, the warnings the base game's own files already have for it (the same map without the mod) are not the mod's. With imported assets, `--check-mod` runs the map checks on the base's `maps/<id>` too and marks each mod warning that matches one of those (same file, same JSON path or same rule name and field, same message; rule indices are not compared since they shift) as `inherited`. Errors are never inherited, and a map whose merged files equal the base's is skipped. Plain output prints only the mod's own findings, then `N warnings come from the base game's own files (not this mod); --verbose to list`; `--verbose` lists them. Inherited warnings are not in the `errors` / `warnings` counts or the exit code; `--json` still lists them in `findings` with `"inherited": true` and counts them in a top-level `inherited`. Without imported assets nothing is inherited. Exit 1 when there are errors, else 0 (2: no folder given). `authoring::check_mod(dir, base)` is the same as a library call (its `Finding`s carry `inherited`, `false` by default) |
| mission mistakes | `--check-mission <map id> --mod <dir>`, `--rule-trace`, `--why "<rule>"`, `--fire-rule`, the developer console (`~`); `--dump-rule-schema` needs no assets (all in "Authoring missions" and `docs/missions.md`) |
| numbers | `PROCYON_TRACE=<file.csv>` writes every ship's position, velocity, heading and section hit points (and, in `<file>.shells.csv`, every shell) once per simulation step: compare a gun's range or a ship's speed with what you meant. `PROCYON_PROFILE=1` logs frame times, for the cost of a look (`docs/development.md`) |
| logs | the console shows everything; the same text is written to `<user data dir>/logs/openprocyon.log` (the run before is `openprocyon.previous.log`), starting with the version and your arguments and ending with any panic. The overlay's `mod <name> <version> <description>` line and the retail-texture warning are plain console output and may not be in the log file |

Tools that link the engine as a library (an editor, a checker) use `openprocyon::authoring` instead of the game's internals: it finds the
imported assets without side effects, builds a mod overlay into a folder of the tool's own (the game's `local/overlay` is not touched, so
several instances can run at once), and returns the rule schema, the JSON Schemas of the mod files (`schemas()`), the mission checker's findings as values (`check_mission`; `check_mission_in` with a `MissionLookups` of an asset tree is `--check-mission` itself on documents held in memory, ship classes, sounds and pictures looked up as the game looks them up), the whole-mod check (`check_mod`, or `check_mod_in` into a folder the tool keeps, so checking again after an edit is quick), the names each kind of rule field accepts (`accepted_names`, next to `defined_names`; a `group` field also takes players and the groups of placed ships), a writer for the engine's JSON layout (`to_json_string`: the exact text `tools/jsonio.py` writes, so a saved file differs from the importer's only where its data does), the unknown-key warnings of any document (`unknown_key_findings`), how a mod file combines with the files below it (`merge_rule`, `extends_parent`, `MERGED`), and the files' axes and `rot` triples as the loader reads them (`game_to_bevy`, `bevy_to_game`, `mount_rotation`); a model's `Crew_*` nodes are `CrewNode` points of `read_model` (a model's layers and hardpoints, `Facts`). Items of other modules the editor needs are re-exported there too (the mod format and installed mods, the user data folder, the default ship, the import check). What a user should read comes back as one type, `Finding` (the checkers' findings): a call that can fail returns `Result<_, Finding>` (level `Error`, `file` the file of the tree it is about, empty when none, and the whole text in `message`; `String::from(finding)` is that message), and a list read from several files (`scenery_types`, `ref_ids`) returns what reads plus a `Finding` for each file that is there but does not read.

Plain answers on the files, so an editor restates none of the engine's rules: `class_kind(root, id, ship)` (a `ClassKind`: what a
map object of a ship class is, its `SceneryKind`, whether it takes an owner from `player`, whether it is armed when it has guns; the
class's own `kind` / `takes_owner` / `armed`, else the class it `extends`, else its name; for a `ship.json` value the tool holds,
saved or not, `extends` and all; a merged value without `extends` gives the same answer when the overlay's merge made it, the
overlay's file, `read_merged`, `resolve_doc` or `extend`, since the merge writes the inherited kind keys into it; a type with no
ship class gets the name rule alone, PROVISIONAL, from the retail naming); `scenery_types(root)` (every scenery type a folder's maps and per-class
tables name and every ship class that is scenery, with its kind, scenes, the `scene` its class is drawn with, uses, the per-class
tables it has an entry in, its whole resolved `class_kind` and whether it is armed (has guns and an armed kind); `is_armed(root, type, class)` is that last answer for a `ship.json` value the tool
holds, saved or not); `class_tables()` (the per-class tables, below);
`gun_mount(entry)` (a gun's `Mount Type` normalised, its class Heavy / Medium / Light / Fixed, and whether the Arms screen can swap
it: not `Non-Selectable`, not point defence); `lobby_check_folder(map, mission)` (whether a map is a campaign map, given whether its folder has a `mission.json`, whether the skirmish lobby lists it, its rows, whether an
opponent can be opened, the historical map's rows without ships, and every reason a listed map cannot start, located; the rules
`--check-mod` reports; `lobby_check(map)` is it for a folder without a `mission.json`); `Race` (the fleet types: `twt()` / `from_twt(n)` for a map's `race` number, `class_name()` /
`from_class(name)` for a ship's `race`, `Race::PLAYABLE` the fleet races; `ship.json` `race` has no `enum` in the schema, since the
retail ships also use `Civilian` and an empty race and the readers fall back for any other); `shown_ship_name(id, display_name,
strings)` (the name the menus show); `mod_string_id(mod_id, key)` and `RETAIL_STRING_PREFIX` (below, "Strings and names");
`merge_rule(rel, doc)` and `MERGED` (how a mod file combines with the files below it).

The keyed-list merge and the map placement rules are `authoring` calls too, so an editor never restates them: `keyed_lists(rel)` returns the `(pointer, key field)` pairs of the lists of that file which merge by key (the table "Changing one entry of a list" describes; empty for other files), `extend(root, rel, parent, diff)` is the whole `extends` merge the loader runs (keyed lists, `merge`, `$remove`, then `set`, then a ship class's inherited kind keys and `model` / `geometry` keys, then `unset`; `root` is the tree the file is laid over, where a class's folder files are looked up; returns the merged document and the warnings, or the loader's error message) and `merge_keyed(base, pointer, field, entries)` is its keyed step alone. `scenery_transform(object, rotation, docks)` and `game_rotation(rot)` turn a map object's `pos` and `rot` into the world transform the spawner uses (the first-dock anchoring is PROVISIONAL), and `Formation` / `formation_slots(kind, radii)` give the fleet formation slots.

`visit_fields(mission, f)` and `visit_fields_mut(mission, f)` are the checker's own walk over a mission's rules (conditions, actions, nested `OP Any Of` / `OP Not` conditions) and the `complete_when` / `fail_when` lists of its tasks: `f` gets a `FieldVisit` per string field of a known Type, with the field's JSON `pointer` (`/rules/3/actions/0/Group Name`), its `kind()` as the rule schema names it (`group`, `volume`, `point`, `point_set`, `speech_event`, `rule`, `flag`, ... or a plain `text`, `number`, `bool`, `enum`), `field()`, `item_type()`, `role()` (`condition` or `action`) and `text`; `visit_fields_mut` also lets `f` change a copy of the text, written back after the walk (a rename). A `group` field's text is `Group` or `Group,Unit`: `split_group(text)` splits it as the interpreter does. Definitions (`volumes`, `groups`, ...) are not walked: renaming one is the tool's own edit.

Three more calls of `authoring` give a tool what it would otherwise restate. `resolved_ship(root, id)` returns a ship as the loader sees
it: speed, thrust, mass, core and section hit points, the gun mounts and every hardpoint in game axes (guns, engines, wakes, flags,
tow ends, homing point, boarding points, crew nodes), each value with its source: a JSON pointer into `ship.json`, a model node, or a
fallback rule (marked PROVISIONAL where the engine guessed). It is built from the merged document the loader hands back, so which of
`ship.json` and the model wins is decided once, in the loader. `effective_banks(root, id, ship)` gives each mount's label and bank for a `ship.json` value the tool holds (saved or not,
`extends` resolved as `class_kind` does): the bank it names, else the weapon-panel slot the loader derives (the same code; it reads
the model, draws nothing). `panel_banks(root, id, ship)` groups them as the weapon panel does (in the order of each bank's first mount
that is not point defence; banks of point-defence guns only are left out), each bank with all its mounts: the mounts a swap of the
bank changes (fixed banks, torpedoes and mines, are listed though the Arms screen offers them no other gun). `swap_candidates(guns, stock, race)` lists the guns the Arms screen offers in place of a stock gun on a ship of a race (the
game's own test: the same `Mount Type`, not point defence, not excluded for the race; what the skirmish screen lists, the campaign's also needs a price). `skies(root)`, `map_sky(map)` and
`scene_models(root)` are the skies a map's `sky` can name, the sky the battle draws for it (the `_LayerN` ending dropped) and the
models a map object's `scene` can name; `scenery_models(root)` the ones that can become a new scenery type of their own name (all but
the skies, HUD markers, guns, ship and base debris and the `_Layer` parts of guns, shells and effects; a file name with `_Layer` or `Broken` is left out in
any folder; PROVISIONAL); `next_dock_label(docks, type)` and `dock_number(label)` number dock points as the crane clips
do; `game_rot(rotation)` writes a map object's `rot` (the inverse of `game_rotation`); `ref_ids(root, kind)` lists what a field
marked `x-ref: <kind>` may name (none for `race`, `fleet_type`, `team` and the mission's own `message` / `speech` / `ship_name`);
`is_retail_mission(id)`, `MOD_FOLDERS` and `bundled_mods_dir_for(bin, cwd)` are the retail mission ids, the top folders of a mod and
the bundled mods folder a game binary reads.

`class_models(root, id, ship)` gives the model a ship class is drawn with and the one its layers and hardpoints are derived from, for
a `ship.json` value the tool holds (saved or not, `extends` and all, resolved as `class_kind` resolves it): its own `model.glb` (or its parent's, above), or for a base without one the scenery model its `scene` names
(see "A ship from a model"), decided as the loader decides it.
`class_geometry(root, id, ship)` gives the hit layers and model hardpoints the loader builds that class from, in the shape
`data::derive::read` gives for a model (`Facts`): the layers of its `geometry.json` (its own folder's or the one `geometry` names, or for a class that `extends` another and has neither, the nearest ancestor's;
the game's bases, islands and asteroids have one), sorted by name, each with its box and triangles in game axes, or for a class without
one its model's layers; the points are the hardpoint nodes of the model its points come from (for a class with neither `model.glb` nor `geometry.json`, the scenery
model it is drawn with), none when that model is missing (the retail bases write their mounts' `pos` and `rot` in `ship.json`). Both answers come from the loader's own code.
`class_role(root, id, ship)` says whether a class is a ship (`ClassRole::Ship`) or the class of a static object a map places by its
`type` (`ClassRole::Scenery(kind)`). The spawner and the mission setup decide what a map object of a class does by its `class_kind`
(its `kind` key, else the class it extends, else its name: `Base_...`, `Island...`, `Asteroid...`, `..._Wrecked`; PROVISIONAL), so
that comes first and gives the kind; a class of kind `other` is `Scenery(Other)` when the loader draws it with the scenery model its
`scene` names because it has no `model.glb` of its own, and a ship otherwise. On the retail data both rules agree wherever the scenery model
was imported.

`weapon_users_among(root, read, classes, maps, table, name)` lists every place of a merged root that names a gun (`WeaponTable::Guns`) or bullet
(`WeaponTable::Bullets`), each with its kind, owner, file and JSON pointer: a ship class's mount (`guns.<mount>.gun`), a gun that
fires it (`BULLET_KEYS`: `BulletTypeName_Primary` and `BulletTypeName_Secondary`, after the gun's `extends` is resolved), a map's mine
(`mines[].type`), an `OP Place Mines` action of a map's `mission.json` or `script.json` (its `Bullet`, or the field's default when it
has none), an entry of the same table that `extends` it, and a `data/ai/weapons.json` key. What deleting or renaming the entry would
break. It takes unsaved files from `read` first (`|_| None` reads every file from `root`) and also looks at the ship classes and maps
whose ids it is given, so a new class or map the tool has not saved yet (its files come from `read`) is covered.

Restart the game after every change: the overlay, the merged tables, the string table, the sound index and the render profile are
all read once at launch.

## What a mod can change

At launch `game/src/modding.rs` builds the overlay, a folder `local/overlay/` beside the imported assets (`<assets>/../local/overlay`:
in a checkout `local/overlay/`, for a player `<user data dir>/local/overlay`). It holds links to the base files (hard links on
Windows, copies when the overlay is on another volume, symlinks elsewhere) with the mod files on top. Each launch lays the mods on
again; the base links of the last launch are kept when the imported files have not changed (same names, sizes and times; a file
`.openprocyon-overlay-state` in the overlay records this and the files the mods placed), else the folder is emptied and rebuilt, as it
is when a file of the last build cannot be undone. Two game instances never build the same overlay at once: the second waits on
`.openprocyon-overlay-lock` in it. The game, Bevy's asset server included, reads only that tree, so open a file there to see exactly what the game got
after merging (merged JSON is written compact). Mods are laid on in order, `content/` first, and for each mod the files that
carry `"extends"` go last, so they see the mod's own other files. Mod files must be plain files: an entry of a mod folder that is a
link (a symlink, or a junction on Windows) is skipped and reported (`a link; mod files must be plain files`); the mod folder
itself may be a link.

How a file combines with the one below it depends on its path:

| Path | Rule |
|---|---|
| `data/weapons/guns.json`, `data/weapons/bullets.json`, `data/ai/weapons.json`, `data/collision.json`, `data/docks.json`, `data/scenery.json`, `data/crew_nodes.json`, `data/boarding.json`, `data/lights.json`, `menu/strings.json`, `hud/scales.json`, `data/render/skies.json`, `data/render/nebulae.json` | **merged**, deep: objects combine key by key, so a new key is added and an existing one changes only the keys you give; arrays and scalars replace. A file that is not valid JSON is skipped with an error line (the table stays as without it); one that is valid JSON but not an object does not just get ignored: the merge replaces the whole table below it with that value and the game then fails or shows blank text (see "Troubleshooting") |
| a `.json` file containing `"extends"` | merged over its parent (below); the `extends` key is dropped |
| `textures/<retail texture name>.png` | **not placed**: replaces that retail texture by name inside every model that uses it (below); the later mod wins for one name |
| any other file (every other JSON such as `data/render/look.json`, `data/hud/theme.json`, `data/hud/slices.json`, `data/fx/wake_tint.json`, images, models, sounds, shaders) | **replaced** whole; with two mods the later one wins and the earlier one's file is gone |

`extends` names the parent: for `ships/<Id>/ship.json` and `maps/<Id>/map.json` (and the other files at that depth) it is another
ship or map id, for any other file such as `fx/<Name>.json` it is a sibling file `<parent>.json` in the same folder. It is one name,
never a path: a value with `/`, `\`, `:` or that is `..` skips the file (`extends takes the name of ...`). The parent is read
from the overlay as built so far, so it may come from the imported assets or from an earlier mod or the same mod. An unknown parent
does not stop the game: the file is skipped (the base file, if any, stays; a new ship is then missing) and the launch log lists it under
the mod's `skipped` lines (`<file>: extends unknown '<parent>' (no ...)`); `--check-mod` reports it as an error.

| Mod file | Effect |
|---|---|
| any file with a base path (`hud/sprites/MainBar_PanicButton/Navy/NoCursor.png`, `ships/Ship_X/model.glb`, `fonts/Sans.otf`, `sound/<kind>/*.ogg`) | replaces the base file: texture packs, upscaled art, new fonts, sounds. A replaced retail `model.glb` keeps that ship's retail `geometry.json` (hit meshes) and sections, so a ship that looks different but hits the same |
| `textures/<retail texture name>.png` | replaces that retail texture in every `ships/` and `models/` model of the overlay that uses it, with no model shipped (see "Replacing a retail texture by name") |
| `ships/<Id>/ship.json` containing `"extends": "Ship_Navy_Cutter"` | deep-merged over that ship: object keys override one by one, arrays and scalars replace (except the keyed lists of a map or mission, below); a new ship is a few lines (see `mods/silver-skirmish`) |
| `ships/<Id>/ship.json` extending another class (not its own id) | the class is what its parent is (not retail): the merged file gets the parent's `kind`, `takes_owner` and `armed` (`docs/data-format.md` "ship.json keys") for each it neither sets nor `unset`s and that its own id reads otherwise, so `{"extends": "Asteroid_Large_Armed"}` under any name is an owned, armed asteroid. And once every mod is laid, for each table of `authoring::class_tables()` (`data/collision.json`, `docks.json`, `scenery.json`, `crew_nodes.json`, `boarding.json`, `lights.json`) the class with no entry of its own gets the entry of the nearest class up its `extends` chain that has one, so it collides, docks and is boarded like its parent with no table entry of its own. Give the class its own entry to change one; a `null` entry is its own too (no entry, nothing inherited; the game reads it as no entry in every one of these tables). The class's `model.glb` and `geometry.json` follow `extends` too: its own folder's file, else the nearest ancestor's. A class that writes no `model` key and has no `model.glb` and no `scene` of its own (one other than its parent's) gets `"model": "<parent>"` in the merged file when the parent's folder has one, and a class drawn with its parent's model with no `geometry` key and no `geometry.json` of its own gets `"geometry": "<parent>"` when the parent's folder has one; a key the parent's merged file has (its own, or one it got this way) comes down with the merge, so a chain needs nothing more and `{"extends": "Base_Pirate"}` under any name loads. A key the class writes itself wins; a file in its own folder wins over a key it would inherit (the key is dropped), a class with its own `model.glb` (or a `scene` of its own, so a base made from a ship class is still drawn as scenery) derives its layers from what it is drawn with, and `"unset": ["/geometry"]` (or `/model`) makes a class read its own folder. PROVISIONAL: a ship copy that changes only its fleet screen `scene` is drawn with no model of its parent's either; write `"model": "<parent>"`. Within one mod the class's `ship.json` is laid after the mod's other files, so the mod's own files are always seen. The files are looked up in the overlay as it stands when the class's `ship.json` is laid, so a `geometry.json` or `model.glb` a later mod puts in the class's folder is not seen while the class keeps a key it got this way (PROVISIONAL); that mod can lay the class's file again with `{"extends": "<Id>", "unset": ["/model", "/geometry"]}`. The other folder files (`ships/<Id>/docks.json`, `names.json`) are not inherited |
| an `extends` file may also carry `"set": {"/engines/0/fx": "X"}` (JSON pointers, applied after the merge, keyed lists included) to change one value inside an array, which a merge cannot do; a pointer that does not exist skips the file like an unknown parent (`<file>: sets '<pointer>', which does not exist` in the mod's `skipped` lines). `mods/faction-colors` uses it to point a ship's four engines at recoloured effect copies |
| an `extends` file may also carry `"unset": ["/tow", "/guns/Mount_2"]` (JSON pointers of object keys, applied after `set`) to drop a key the file would otherwise inherit, which neither the merge nor `set` can do (a merge or a `set` to `null` leaves the key there, holding `null`). A pointer with nothing to remove (the parent no longer has the key, or it names a list entry: lists replace whole, and keyed lists use `$remove`) is a warning in the mod's report and the file still loads. A gun or bullet entry with `extends` takes it too (`{"Gun_Quiet": {"extends": "Gun_X", "unset": ["/SoundName"]}}`); there a pointer with nothing to remove is not reported. An optional addition to format 1: without it nothing changes, and an `unset` that is not a list of strings stays plain data, as before; dropped from the result like `set` |
| `data/collision.json` | merged key by key: a new scenery type's collision (an entry per `type` a map's `objects` name, layout in `docs/data-format.md`), so a mod's own island or rock blocks ships and shells. Without an entry the model is drawn but nothing collides with it. `openprocyon --scenery-collision <model.glb> [file]` (or `authoring::scenery_collision` in a tool) makes the entry from the model: its triangles where the model is drawn, every mesh but the damaged stand-ins, or only the meshes whose node name starts with `Collision` when it has any (a simpler shape of your own; PROVISIONAL naming). No box tree is written: ships touch the triangles |
| `data/scenery.json` | merged key by key: `{"<scenery type>": {"scene_origin": [x, y, z]}}`, the point of your model that sits at a map object's `pos` (game axes); leave your type out when that is the model's origin |
| `data/docks.json` | merged key by key: `{"<scenery type>": {"points": [{"label", "pos", "yaw"}], "tender": true}}` (layout in `docs/data-format.md`), so a mod's own base or island gets dock points; scenery no rule owns is dockable by the player's side like a retail island |
| `data/crew_nodes.json` | merged key by key: `{"<scenery type>": [{"name": "Crew_Walk_A_0", "pos": [x, y, z], "rot": [..]}]}`, the crew places of map scenery (a town's lanes, posts and work places) with no model change; same entries and rules as a ship's `crew_nodes` ("A ship from a model"). A type's list is an array, so a later mod's list for a type replaces an earlier one. Drawn only by a render profile's `deckhands` block |
| `data/lights.json` | merged key by key: `{"<scenery type>": [{"pos": [x, y, z], "color": [1, 0.6, 0.3], "lumens": 60000, "range": 25, "flicker": 0.2}]}`, point lights on map scenery (a town's lamp posts, lanterns, lit windows), in the scenery's own frame, game axes; same entries as a ship's `lights` ("Lights on scenery and ships") except `section`. A type's list is an array, so a later mod's list for a type replaces an earlier one. Lit only by a render profile with a `placed_lights` block (the bundled `remaster` has one) |
| `data/render/nebulae.json` | merged key by key: `{"rules": [...], "bolt": {...}}`, the storm and nebula looks a content mod wants on its own maps (same keys as the `nebulae` block of `look.json`). Its `rules` go in front of the profile's (first match wins), its other keys merge over the profile's `nebulae`; a rule matches by effect name only, so it applies on every map while the mod is on. Without a profile with a `nebulae` block it does nothing |
| `data/render/skies.json` | merged key by key: `{"<sky>": {...any `sky` key of `look.json`...}}`, the layers, base and stars of a sky a content mod bakes itself (`models/sky/<sky>_cube.png`). Added under the active render profile's `sky.skies` (the profile's own entry for a sky wins); without a profile with a `sky` block it does nothing, so a mission mod never switches the look on |
| `models/scenery/<Scene>.glb` with glTF animations | every clip in the file loops from spawn, all together (cranes, flags, beacons: node animation, the player on the model's root). Retail scenery has none; its windmills play `data/animations.json` |
| `menu/strings.json` | merged key by key with the retail string table: new ids for names a mod's ships and screens use (e.g. a ship's `display_name`); see "Strings and names" |
| `fx/<Name>.json` | a new effect file is loaded without being listed anywhere (the effect's name is its file name, which a gun's `MuzzleFlashEffect`, a bullet's `hit_fx` / `bullet_fx` or a ship's engine `fx` then names); `extends` (the sibling file `<parent>.json`) + `set` recolours a copy of a retail effect, as `mods/faction-colors` does |
| `data/hud/speed.json` (`{"max": 16}`) | turns on the game-speed control (not retail), stepping 1x to `max` (default 16); absent: no speed control, as in retail. `--speed N` on the command line works either way. The buttons beside the command bar are drawn by the mod's `data/hud/layout.json`, an edit of the retail layout's main bar (`bar`) |
| `data/hud/layout.json` | redraws the battle HUD, the star map, the ship labels, the indicator under the ship and the course line from widgets and bindings (not retail; [docs/hud-layout.md](hud-layout.md)); each part the file has replaces its classic part. `--check-mod` checks its names |
| `data/camera.json` (`{"pitch": [0.05, 1.5]}`) | the free battle camera (not retail): right-drag up and down tilts it between the two pitches (radians), the wheel and zoom keys move it 10 to 300 units out without easing; absent: the retail camera, whose tilt follows the zoom (`docs/re/camera.md`) |
| `data/fx/wake_tint.json` (`{"Navy": [r, g, b], "Pirate": ..., "Procyon": ..., "Civilian": ...}`) | multiplies the wake texture per fleet type (multiplied in linear light, values may exceed 1); absent: retail colours |
| `models/sky/<sky>_cube.png` (six square cube faces stacked vertically, +X -X +Y -Y +Z -Z in Bevy's cube-map frame) | drawn as the battle camera's skybox instead of that retail sky's sphere (not retail); a render profile's `sky` block also reads `<sky>_stars.png` (the stars on their own) and `<sky>_clouds.png` (painted clouds, straight alpha) when the mod has them, and `data/render/skies.json` (below) tunes the layers per sky; with a render profile's `sky_light` it also lights the scene. A sky made from the player's own imported sky is derived from game content: keep it local, never ship it |
| a new `ships/<Id>/` folder (`ship.json` and a `model.glb`, see "A ship from a model"; or `geometry`/`model` pointing at another ship), a new `maps/<id>/` folder (`map.json`, `backdrop.png`; listed in the skirmish menu unless it has `"campaign": true` or a `mission.json`), `models/<any folder>/*.glb`, `sound/<any folder>/*.ogg` | new content (schema in `docs/data-format.md`) |
| a new `maps/<id>/` folder with a `mission.json` and a `media.json` (both required: the game stops at launch with `missing maps/<id>/media.json` without it; this is the campaign's layout) | a custom mission: listed under Single Player > Custom Missions (the button in the corner, not retail) with its `map.json` `name` and `description`, and started with Play or a double-click (`--map <id>` also works). Each mod is one campaign named after its `mod.json` `name`: its missions play in the order of `mod.json` `"missions": ["<id>", ...]` (missions it does not list follow, by id), and winning one offers the next (N, as in the retail campaign). Ids `mission01`..`mission13`, `tutorial` and `basic_tutorial` are not listed: a mod's copy replaces that retail mission. Victory points of custom missions do not count toward the retail campaign total. Dialogue: each `media.json` `speech` entry gives the subtitle `text`, `duration`, `file`, talking-head `face`, colour and `head` (which talking head: `docs/missions.md` section 5; `speaker` is not read), and the sound is `maps/<id>/speech/<file>.ogg` (found by name, any case, so speech file names must be unique across all sound folders). The engine holds a line for `duration` plus 0.3 s, so set `duration` to the audio's length; an entry without `duration` is subtitle text only, with no sound. In a mission's `map.json`, `music` is not read (the mission's `Play Music Track` rule chooses the music) and `backdrop` is only a flag: the picture is `maps/<id>/backdrop.png`. The `mission.json` layout (ships, paths, volumes, tasks, rules) is in `docs/data-format.md` and `docs/re/campaign.md`; read the imported retail missions as examples, but write your own: a copied or edited retail mission is game content. To test a late part of a mission without playing the start, launch it with `--fire-rule "<rule name>"` (repeatable; `--map <id>`): once the world-initialise rules have run, the actions of each named rule run in the order given as if its conditions had held, and a run-once rule does not fire again. An unknown name is a warning listing the rule names. `--start-at x,y` also moves the primary ship there (game units), since a rule does not. Both work for a skirmish map's `script.json` as well (`--map <id>` of a map without `mission.json`); a map with no script ignores them and says so in the log. A debug aid for authors, not retail behaviour. To find mistakes before playing, see "Authoring missions" below (`--check-mission` also checks that a ship `type` exists and that the `.ogg` files and the backdrop are there). The same can be done while playing with the developer console (the backquote key or F12): see "The developer console" below. |

Limits (provisional):

- The fleet screen lists, per fleet type (`race` Navy/Pirate/Procyon), every ship whose `ship.json` has `"skirmish": true` (the importer copies retail's "Available in Multiplayer?" flag; a mod can set it on any ship) and gives it `points`.
- Weapons and bullets are shared files, `data/weapons/guns.json` and `bullets.json`, merged key by key across mods, so adding a gun is one entry in each ("A new weapon" below). A ship names a gun, it never contains one.
- Computer captains fit only the guns retail computers were seen to fit (carronades, light Gattling, plasma, cannons, the heavy Arcturian fire launcher, star mortar; `RETAIL_COMPUTER_GUNS` in `game/src/menu/skirmish.rs`) unless a mod ships `data/ai/weapons.json` (`{"Gun_Name": true|false}`, merged the same way) to restrict or extend what they may pick: starting from that retail list, a gun marked `true` is added and one marked `false` removed; guns the file does not name keep their place (a value that is no `true`/`false` is ignored).
- A mod may ship sounds of its own under `sound/`, found by name ("Sounds and music" below).
- The full layout of every file is in `docs/data-format.md`.

### Changing one entry of a list

A list of a map or mission whose entries have a stable key is not replaced by an `extends` file but merged by that key, so a mod can
move one island, add a ship or drop a rule without copying the whole list (retail data cannot be shipped). The keyed lists are:
`maps/<id>/map.json` `objects`, `ships` and `mines` by `id`, `nebulae` and `players` by `name`; `maps/<id>/mission.json` `ships` by
`id`, `rules` by `name`, `points` and `tasks` by `Name`; a skirmish `script.json` `rules` by `name`. Every other list (a rule's `actions`, a ship's
`engines`, any list of another file) replaces whole, as before. This is a change from earlier versions, where these lists were
replaced whole; there is nothing to migrate. `tasks` joined the table later (PROVISIONAL): the interpreter already finds a task by its `Name`, so the name is the key.

Entries of the base list that no key can name stay where they are and are never matched: an entry without the key (objects and
mines without an `id` are valid), and entries that share a key (retail `mission01` repeats a rule name). An entry of yours with such
a shared key is left out with a warning (`... is on more than one entry of the list being extended`); `"merge": {"/rules": false}`
replaces the list whole instead.

- An entry whose key the base list has is deep-merged into that entry: objects combine key by key, anything else (lists inside it
  included) replaces. Entries you do not mention keep their place and order.
- An entry with a new key is appended, in the order you wrote it.
- `{"id": 7, "$remove": true}` removes the entry (PROVISIONAL spelling, the maintainer confirms it). Removing a key the list has not is a
  warning, not an error.
- `set` runs after this, so its pointers count the list as merged.
- `"merge": {"/objects": false}` makes a keyed list replace whole after all; `"merge": {"/crew_nodes": "name"}` keys any other list
  of an `extends` file (PROVISIONAL; also lists of other files). `merge` is dropped from the result like `set`.

Why a sibling `merge` key and a `$remove` entry: they follow the `extends` / `set` style (one reserved key next to the data, one
reserved marker inside an entry) and need no second file or special array syntax.

Worked example on a made-up map `maps/lagoon/map.json`, whose base has objects `{"id": 1, "type": "Rock", "pos": [0,0,0]}`,
`{"id": 2, "type": "Reef", ...}` and `{"id": 3, "type": "Buoy", ...}`:

```json
{
  "extends": "lagoon",
  "objects": [
    {"id": 2, "pos": [6, 6, 0]},
    {"id": 3, "$remove": true},
    {"id": 9, "type": "Wreck", "pos": [20, 4, 0]}
  ]
}
```

Result: object 1 unchanged, object 2 moved (its `type` kept), object 3 gone, object 9 added at the end. Errors, which skip the file
(`--check-mod` reports them with the file and the pointer, `merges '/objects': ...`): an entry of yours that is not an object or has
no key, a key field that no entry of the base list has (a typo, as a rule), a value that is not a list.

## Engine extensions (not retail)

This is the one list of what OpenProcyon adds to the original. Everything else aims to behave as the retail game does. Every item
here is marked in the code with a comment that starts `Not retail:` on the module or item that owns it (`game/src/rules/eval/`
marks its additions with `Origin::Engine` instead), and `tests/test_extensions.py` checks that this table and those markers agree:
a file listed here must carry the marker, and a file that carries it must be listed here. A new extension adds a row and the
marker in the same change.

*Gate* is what switches it on: a file in the overlay (a mod, or `content/`), a key in a data file, or "always" for additions that
need no data. *Changes* is `simulation` when it can change what happens in a battle (who hits, moves, wins), `presentation` when it
changes only what is drawn or heard, and `control` when it adds a way for the player to act (keys, menus, the clock) without new
rules. Data keys the engine adds are also listed per file: ship and gun keys in `docs/data-format.md` ("ship.json keys", the
`Source` column; `ENGINE_SHIP_KEYS` / `ENGINE_GUN_KEYS` in `game/src/data.rs`), mission keys in "Mission rule extensions" below.

| Extension | Gate | Changes | Code |
|---|---|---|---|
| Beam guns: charge, then a held beam that burns ships | a `beam` block on a gun in `data/weapons/guns.json` | simulation | `game/src/combat/beam.rs`, `game/src/data.rs`, `game/src/data/weapons.rs` |
| Cluster bullets: a shell that splits in flight, as often as the data says, into any bullet (the original's only split is the Nova mortar's, which now runs on the same data) | a `cluster` list on a bullet in `data/weapons/bullets.json` | simulation | `game/src/combat/lob.rs`, `game/src/data.rs`, `game/src/data/weapons.rs` |
| Combined payloads and repair shells: a bullet carries several of mine, blast, gravity well and net; a repair shell heals friendly ships (#257) | `gravity` or `repair` on a bullet, or more than one payload block, in `data/weapons/bullets.json` | simulation | `game/src/data.rs`, `game/src/data/weapons.rs`, `game/src/combat/shells.rs`, `game/src/combat/lob.rs`, `game/src/combat/status.rs`, `game/src/combat/gunnery.rs`, `game/src/combat/islands.rs` |
| Manual detonation: the player sets a shell off in flight by clicking its bank's icon, which pulses while it can (#257) | `detonate` on a bullet, or `manual` on a `cluster` entry, in `data/weapons/bullets.json` | simulation | `game/src/combat/fuse.rs`, `game/src/combat/shells.rs`, `game/src/commands.rs`, `game/src/panels.rs`, `game/src/hud_layout.rs`, `content/data/hud/retail.json` |
| A gun's icon, shown name and lob cursor and marker as keys (without them: from the gun's name and its bullet, as before) | the keys `icon`, `display_name`, `lob_cursor`, `lob_marker` on a gun in `data/weapons/guns.json` | presentation | `game/src/data.rs`, `game/src/data/weapons.rs` |
| Mission rule extensions (`OP ` Types, `Is Active`, self-completing tasks, `victory`) | the keys in `mission.json` / `script.json` | simulation | `game/src/rules/eval/schema.rs`, `game/src/rules/check.rs` |
| Mission rules that act on ships and the world (`OP Board Ship`, `OP Abandon Ship`, `OP Teleport`, `OP Spawn Ship`, `OP Follow Group`, `OP Place Mines`, `OP Etherium Current`, the campaign counters) | the `OP ` Types in a rule, and a custom mission's `mines` in `map.json` | simulation | `game/src/boarding.rs`, `game/src/boarding/order.rs`, `game/src/boarding/fight.rs`, `game/src/lifeboats.rs`, `game/src/combat/gunnery.rs`, `game/src/environment.rs`, `game/src/campaign.rs`, `game/src/helm.rs`, `game/src/helm/steer.rs`, `game/src/scenario/spawn.rs`, `game/src/rules/systems.rs`, `game/src/rules/systems/apply.rs`, `game/src/rules/systems/mission_ai.rs` |
| `OP Fade` (the picture fades to black and back) | the `OP Fade` Type in a mission rule | presentation | `game/src/rules/systems/presentation.rs`, `game/src/layout/messages.rs` |
| Sheet lightning: a flicker and a distant crack inside a storm with lightning, beside the retail bolts (cosmetic draws, no battle roll) | a nebula `storm` with `"lightning": true` | presentation | `game/src/nebula/weather.rs` |
| Skirmish map scripts and their speech | `maps/<id>/script.json`, `maps/<id>/media.json` | simulation | `game/src/rules/battle_script.rs`, `game/src/layout/messages.rs` |
| Custom missions a mod adds, and the Single Player > Custom Missions page (missions grouped under a folding heading per campaign, # and Map columns, a scrollbar, a count) | a mod's `maps/<id>/mission.json` + `media.json` (the button is always there) | control | `game/src/campaign.rs`, `game/src/menu.rs`, `game/src/menu/missions.rs`, `game/src/classic/menu.rs` |
| Debug launch options `--fire-rule`, `--start-at` | the command line | control | `game/src/campaign.rs` |
| Launch option `--try-weapon`: a test battle to try one gun on every mount of a ship, against targets that do not fire back (#1039) | the command line | control | `game/src/scenario/try_weapon.rs` |
| Developer console | always (`~` or F12; in a release build Display Options > Developer Console or `--console`) | control (it runs rule actions) | `game/src/rules/console.rs`, `game/src/bindings.rs`, `game/src/menu/settings.rs` |
| Game-speed buttons | `data/hud/speed.json` (the bundled `game-speed` mod, on by default) and the mod's `data/hud/layout.json` | control | `game/src/panels.rs`, `mods/game-speed/data/hud/layout.json` |
| Data-drawn HUD layouts | `data/hud/layout.json` | presentation | `game/src/hud_layout.rs`, `game/src/layout/` |
| Pause key | always | control | `game/src/view.rs` |
| Replace a retail texture by name (`textures/<name>.png` swapped into every model that uses it) | `textures/<name>.png` in a mod | presentation | `game/src/retail_tex.rs`, `game/src/modding.rs` |
| What a ship class is as map scenery as data (`kind`, `takes_owner`, `armed` in `ship.json`), and a class that `extends` another inheriting that and its entries in the per-class tables (`data/collision.json`, `docks.json`, `scenery.json`, `crew_nodes.json`, `boarding.json`, `lights.json`) | the keys in `ship.json`, or a `ship.json` with `extends` | simulation | `game/src/scenario/spawn.rs`, `game/src/data/ships.rs`, `game/src/modding.rs` |
| Tow, homing and boarding points in `ship.json` (`tow`, `homing`, `boarding`) | a `tow` / `homing` / `boarding` key in `ship.json` | simulation | `game/src/data/ships.rs` |
| Point lights on scenery and ships (lanterns that light the deck and the town around them) | a `lights` key in `ship.json`, or `data/lights.json`, lit by a render profile's `placed_lights` block | presentation | `game/src/data/lamps.rs`, `game/src/lamps.rs` |
| Crew places in JSON (deck crews and townsfolk without editing a model) | a `crew_nodes` key in `ship.json`, or `data/crew_nodes.json` | presentation | `game/src/data/crew_nodes.rs`, `game/src/render/deckhands.rs` |
| Number keys: primary ship on 1, secondaries on 2..9, 0, `\` | always | control | `game/src/bindings.rs` |
| Auto fire *on* (#703): the command ship's direct-fire guns also fire at the clicked target on every reload (the original fires one volley per click or bank click); the weapon panel says so | always (A, rebindable as "Auto Fire On / Off"; off by default) | control | `game/src/combat/mod.rs`, `game/src/commands.rs`, `game/src/bindings.rs`, `game/src/panels.rs`, `content/data/hud/retail.json` |
| Mods page (mods grouped under a folding heading per category, an Effect column from the gameplay check, a search typed on the page, a Needs attention box and a mark on the rows that need it, what a gameplay mod changes) and its main-menu button (with how many mods are on), the HD skies bake | always | control | `game/src/menu/mods.rs`, `game/src/classic/menu.rs` |
| Game list additions: the player's name box, the address box for virtual LANs, the status column, why a game ended, a scrollbar past seven games, a line counting the games | always | control | `game/src/menu/net_menu.rs`, `game/src/classic/menu.rs` |
| Network lobby notices where the original's chat was, the gameplay mods line of its information panel, and a Ready column | always | control | `game/src/menu/net_rules.rs`, `game/src/classic/menu.rs` |
| The engine's version in the main menu's bottom-left corner | always | presentation | `game/src/classic/menu.rs` |
| Control Options: a line saying which control a rebinding moved to the old key | always | control | `game/src/menu.rs`, `game/src/classic/menu.rs` |
| Ships screen: a bar of the victory limit the fleet spends, how many more points a dimmed hull needs, each fleet ship's cost under its slot | always | presentation | `game/src/classic/menu.rs` |
| Arms screen: range, damage and cost columns on the weapon list, the selected bank's number, mount size and gun under the help box, a Fit All button for what a shift-click does, Reload and Mount lines in the weapon's info panel | always (Fit All: skirmish) | control | `game/src/crew_arms/view.rs`, `game/src/classic/crew_arms.rs`, `game/src/classic/widgets.rs` |
| Crew screen rows for any crew size: a post past seven seats wraps, extra single-post seats and gunners beyond the banks join the rows, portraits shrink to fit; a post of several seats shows how many hold named crew; the stat bars show their value; a Best post line in the crew member's info panel | always (ships whose posts fit the retail rows keep them) | presentation | `game/src/classic/crew_arms.rs`, `game/src/crew_arms/view.rs`, `game/src/crew_arms/posts.rs` |
| Drawn Prev / Next arrows and drop-down arrows in the menus, in place of the retail sprites; wrapped text that does not fit its box ends in "..." | always | presentation | `game/src/classic/widgets.rs` |
| Load Campaign list in columns (mission, victory points, how long ago it was saved) with a scrollbar, a Saved heading that flips newest / oldest first, a box with the picked save's mission, points and age, and a main-menu Continue button for the newest save (with its mission and points) | always | control | `game/src/campaign.rs`, `game/src/menu/saves.rs`, `game/src/menu.rs`, `game/src/classic/menu.rs` |
| Game Summary: a line under each player with the ships they sank by class, ships they captured by boarding, lifeboats picked up and dockings | always | presentation | `game/src/stats.rs`, `game/src/lifeboats.rs`, `game/src/classic/menu.rs` |
| Why under a network dialog (each item that differs, why the connection was lost) | always | control | `game/src/classic/net_dialog.rs` |
| Reports of failed matches and crashes, sent to the relay only when the player says so (#833 phase C, `docs/relay-data.md`) | a relay set | control | `game/src/report.rs`, `game/src/classic/report.rs` |
| Update check: one request to GitHub's release list at start, and a line when a newer release exists (#894; no personal data is sent: a User-Agent naming the program, and GitHub sees the address as for any request) | a release whose `release.json` names `updates` (`tools/package_release.py` writes it), with Check for Updates on (Options > Display Options) and `PROCYON_UPDATE_CHECK` not `0`; never in a scripted run | control | `game/src/update.rs`, `game/src/menu/settings.rs`, `game/src/classic/menu.rs` |
| Free camera | `data/camera.json` (the bundled `free-camera` mod, on by default) | presentation | `game/src/view.rs` |
| Cube-map skies | `models/sky/<sky>_cube.png` | presentation | `game/src/view.rs` |
| Wake tint per fleet type | `data/fx/wake_tint.json` | presentation | `game/src/wake.rs` |
| Render profile: sails, plumes, wakes, tracers, bursts, surfaces, deck crews, beams, skies, nebulae, currents, black holes, lights | `data/render/look.json` plus the mod's shaders | presentation | `game/src/render/` |
| Vsync and anti-aliasing options | always (Display Options) | presentation | `game/src/menu/settings.rs` |
| Graphics options: a Look row (Classic, or any installed mod that ships a render profile) and quality groups over that profile | always (Options > Graphics, and Esc > Options in a battle). The look is `mods.json`; quality is `settings.json` `graphics`, and High writes nothing | presentation | `game/src/render/graphics.rs`, `game/src/menu/settings.rs`, `game/src/menu/mods.rs` |
| Comfort toggles: camera shake, colour fringing, vignette, bloom, screen flashes | always (Options > Comfort, and Esc > Options in a battle). All on is not written. Off sets those fields of the loaded look to zero from the next battle | presentation | `game/src/render/comfort.rs`, `game/src/menu/settings.rs` |
| Scene-wide particle budget | always | presentation | `game/src/fx/sim.rs` |
| A drawing seed and age on each particle's quads, for a render profile's smoke shader | always (read only by the `smoke` block) | presentation | `game/src/fx/mod.rs` |
| Debris smoke that stops after a few seconds | always | presentation | `game/src/combat/damage.rs` |
| Flags hung on the nearest staff | always | presentation | `game/src/flag.rs` |
| Loading cover over a battle that is still loading | always (the retail layout's `loading` message) | presentation | `game/src/loading.rs`, `game/src/layout/messages.rs` |

`game/src/render/` stands for its modules: each one that is part of the render profile starts `Not retail:` (shared helpers such
as `batch.rs`, which the retail effects use too, do not). The mission rule extensions are described in "Mission rule extensions"
and "Skirmish map scripts" below, the render profile in "Graphics mods", the console in "The developer console".

## Authoring missions

The step-by-step guide is `docs/missions.md`; this section is the reference for the checking and tracing flags, and `docs/rule-types.md` lists every condition and action Type with its fields.

The rule interpreter is forgiving: a misspelled group has no members, so a "Group Destroyed" condition never holds; a missing field
reads as "" or 0; an unknown volume is an empty region; a JSON `true` reads as FALSE (booleans are the strings `"TRUE"` / `"FALSE"`).
Three launch options make those mistakes loud. None of them is retail behaviour and none changes how a mission plays.

| flag | what it does |
| --- | --- |
| `--check-mission <map id>` | Loads `maps/<id>/` (`mission.json`, or a skirmish map's `script.json`, plus `map.json` and `media.json`; add `--mod <dir>` as in a normal launch) and checks every rule against the rule schema and the mission's own definitions, without starting the game. It prints one line per problem with the rule, the condition or action and the field, and exits 1 if there are errors. Errors: an unknown Type, an unknown or missing field, a group, player, volume, path, objective task or point, point set or map text the mission does not define, a flag or timer that is read but never set or started, a boolean that is not `"TRUE"`/`"FALSE"` (a JSON `true` or `false` is rejected: booleans in rules are always the strings), a number that is not a number or is outside its range (damage, throttle and volume fields are fractions 0..1, not percentages), a value outside an enum such as `Equivalence`. Warnings: a speech event, end message or ship name with no `media.json` entry, an empty or memberless group, a rule with no actions, a repeated rule name, a unit name no ship has. Errors also for a ship `type` with no `ships/<type>/ship.json`, a `Play Music Track` / `Play Special Effect` file or a speech event's `.ogg` that is in no sound folder, and a `map.json` backdrop without `backdrop.png` (skipped without imported assets). A mission whose `mission.json` or `media.json` is missing or invalid logs one error naming the file and the mod, and the game returns to the main menu. `--check-mission all` checks every map the game can see. When a mission from a mod (or a mod's copy of a retail mission) loads in a normal launch, the same check runs and its lines are logged, each prefixed with `mod <name>:`; retail missions are not re-checked. The retail missions pass with warnings only (the original's own typos, such as mission 10's etherium path `ebend`). A line names the map folder and file, then the rule, the condition or action and the field: `mission03/mission.json: ERROR: rule "Convoy Arrives": condition #1 'Enter Volume', field "Volume Name": unknown volume 'Harbor Mouth' (did you mean 'Harbour Mouth'?); it is an empty region that nothing is ever inside` |
| `--dump-rule-schema [path]` | Writes the rule vocabulary as JSON (to `path`, or stdout) and exits; it needs no game assets. Every condition and action Type is listed with `role` (`condition` / `action`), `origin` (`retail`, or `engine` for Types this engine adds), `handler` (always `interpreter`: every Type is run by the rule interpreter; the field is kept for older readers), `area` (the heading of `docs/rule-types.md` it is under; the top-level `areas` lists them in order, from `tools/rule_types_notes.json`) and its `fields`: `name`, `kind` (`group`, `player`, `path`, `volume`, `task`, `point`, `timer`, `flag`, `speech_event`, `point_set`, `map_text`, `message`, `team`, `ship_name`, `bool`, `number`, `enum` with its `values`, `text`), `default` (what the interpreter reads when the field is missing), `required`, `used` (false for fields the retail editor exports and the engine ignores), `range` and `soft`. A top-level `kinds` list gives the editor placeholders (`NO PATH`, `NO PLAYER`, ...) that mean "nothing chosen", and for `message`, `speech_event`, `ship_name` and `team`, which name an entry of `media.json` or a team of the map, the `x-ref` the published schemas use for the same target (`message`, `speech`, `ship_name`, `team`; docs/data-format.md "Fields that name another thing"). The top-level `rule` and `task` objects list the keys of a rule (`name`, `Run Once`, `Is Active`, `conditions`, `actions`) and of an objective task (`Name`, `text`, `Active`, `required`, `team`, `complete_when`, `fail_when`) as `keys`: `name`, `json` (`string`, `boolean` or `array`), `default`, `origin`, `note`, `also` (other spellings read) and `items` (`condition` or `action`, for the lists). These are **JSON** booleans, unlike the `"TRUE"` / `"FALSE"` strings of a Type's `bool` fields. Use it to lint or generate missions instead of scraping the source. Tools linking the engine get each finding of `--check-mission` as data (`authoring::Finding`: the rule's index and name, the list (`conditions`/`actions`), the item index, the field, the level, the message and the suggested name as its own `suggestion`) and `authoring::defined_names` lists what a mission defines per kind of rule field (groups, volumes, flags, ...). `authoring::accepted_names` lists, per kind, exactly the names a field of that kind accepts (the checker's own test: a `group` field takes TWT groups, players and the groups of placed ships and of the environment, not a unit's own name). The table is `game/src/rules/eval/schema.rs`; a unit test fails when it and the interpreter's match arms disagree |
| `--rule-trace`, `--why "<rule name>"` | While the mission plays, log why rules have not fired: `--rule-trace` (or `PROCYON_RULE_TRACE=1`) for every rule that has not fired, `--why` (repeatable) for the named rule only (a name that is part of a rule's name picks every rule containing it). Each line lists the conditions that are false and what the world says about the names they read (group size and living members, flag value, timer reading, speech played or not, volume vertices). A rule is reported when it first waits and again only when the set of false conditions changes, so the log stays short. A `--why` name that matches no rule is a warning listing the rule names |
| `--rule-report <file>` | Writes a JSON report of what the mission's rules did, to `<file>` (the folder is created, a file already there is replaced). It is written when the rules end the mission (3 s later, so the end rules run), when you leave the battle (F10 or the in-game menu), when the game closes, and when an unattended `PROCYON_AUTOPLAY` run stops; each write replaces the last, so the file holds the final state. Shape: `{"version": 1, "mission": "<map id>", "outcome": "victory" \| "defeat" \| "quit", "play_time": <mission seconds>, "rules": [{"name", "fired", "runs", "first_run", "last_run", "active"}, ...]}`, one entry per rule in script order: `fired` is true once its actions ran, `runs` counts the runs (a run-once rule that fired has 1; a repeating one any number), `first_run` / `last_run` are mission seconds (left out for a rule that never ran) and `active` is its `Is Active` state at the end (`OP Set Rule Active`). `outcome` is `quit` when no rule ended the mission (you left, or an autoplay run hit its time limit or got stuck). Mission 1's opening NIS rules are played by the briefing and report as not fired. The counts are the interpreter's own, the ones behind the autoplay log line's `never_fired`. `version` is the layout of the file (`authoring::RULE_REPORT_VERSION`, now 1; a file without it has layout 1), raised when a field is renamed, removed or changes meaning; a tool refuses a version it does not know. Tools read the file with `openprocyon::authoring::RuleReport`. Example: `{"mission": "gate_ambush", "outcome": "victory", "play_time": 212.4, "rules": [{"name": "Start", "fired": true, "runs": 1, "first_run": 0.5, "last_run": 0.5, "active": true}, {"name": "Reinforcements", "fired": false, "runs": 0, "active": true}]}` |

At the start of every mission the interpreter also warns, once per rule and name, about a group, volume, path or point set a rule
names that the mission does not define (`mission rules: rule 'X': group 'Fleat' in field 'Group Name' of 'Group Destroyed' names no group, player or unit of the mission`).

A tool that lays speech or sound out against mission time can ask the engine how long a sound plays: `openprocyon::authoring::sound_duration(path)` returns the length in seconds of an Ogg Vorbis file (what the game plays), decoded with the same decoder the game uses. Vorbis states no length, so the file is decoded to its end and the samples counted: the result is the stream's length plus at most one decoder block (under 0.1 s for the game's sounds), and a long music track takes a moment. A file that cannot be read or played is an `Err` naming it. It needs no window, audio device or assets.

## Mission templates (engine-added, not retail)

A template is a data file that writes ordinary rules (and tasks) with a few names filled in, so authors and scripts start a mission from a working piece instead of an empty list. They are `content/templates/*.json`, hand-written for this project, compiled into the engine (a mod cannot add one yet: PROVISIONAL). `authoring::templates()` lists them, `authoring::expand_template(&template, &params)` fills one in. Nothing remembers a template after it is expanded: the result is plain rules and tasks to put into `mission.json`, and the editor's "Templates" menu does exactly that as one undo step.

| key | meaning |
| --- | --- |
| `id`, `title`, `description` | the file name without `.json`, and what a picker shows |
| `kind` | `block` (a piece to put into a mission) or `mission` (a whole objective) |
| `parameters` | `name`, `kind`, `label`, optional `default` (text). `kind` is `text`, `number` or a rule-schema kind the mission defines (`group`, `volume`, `point`, `point_set`, `speech_event`, `rule`), which a tool offers as a picker. A parameter without `default` is required |
| `rules`, `tasks` | entries of `mission.json` `rules` / `tasks` in which a string value may hold `{parameter}`. A string that is exactly the placeholder of a `number` parameter becomes a JSON number. Object keys are never substituted, and an inserted value is not expanded again |
| `mission` | keys the mission document needs (`"victory": "objectives"` for the templates that use tasks), to be written only where the mission has no such key |

Expanding errors on a parameter the template does not declare, a required one left empty, a `number` that is not a number, and a placeholder that is not a parameter. The caller refuses or renames a rule or task whose name the mission already has (`--check-mission` warns about a repeated rule name). The templates:

| id | writes |
| --- | --- |
| `dialogue` (block) | one rule: three `Play speech event` lines, each followed by `OP Wait Until Speech Done`; starts with the mission |
| `cutscene` (block) | one rule: `NIS Start`, the camera on a group, `OP Teleport` of a group to a point set, `OP Wait`, `NIS End`; starts with the mission |
| `failsafe` (block) | a rule that starts a timer, and a rule that, when the timer runs out or a group is destroyed (`OP Any Of`) and that group is not in an area (`OP Not`), switches one rule off and one on (`OP Set Rule Active`) |
| `reach-point` | a required task done by a group entering an area, and the rule that starts it and shows the objective point |
| `ambush-on-arrival` | rule 2 and 3 and the second task of `docs/examples/gate-ambush.mission.json` (a unit test compares them) |
| `escort-to-gate` | a required task done when all of the escorted group is in an area, failed when it is destroyed; the group is made mission essential. No movement order is written (PROVISIONAL) |
| `sink-group` | a required task done when a group is destroyed, failed when the player's group is |
| `survive` | a required task done when a timer started with the mission passes a number of seconds, failed when the player's group is destroyed |

**Endings.** A template is an ending when it writes `"victory": "objectives"` and a `required` task, so the mission is lost when its task fails and won when its task and every other required task are done: `Template::is_ending()` (today every `mission` template). `Template::needs()` lists the kinds of names the mission must define before it can be filled in (its parameters' kinds other than `text` and `number`, in order: `["group"]` for `sink-group`, `["group", "volume", "point"]` for `reach-point`), and `Template::needs_geometry()` says whether one of them is a place drawn on the map (`volume`, `point`, `point_set`). The endings that need no geometry (`sink-group`, `survive`) are the ones a new mission with only players and ships can take; a unit test fills each into such a mission and checks it clean. `Group Destroyed` needs members: on a group or player with no ships it never holds, so such an ending on a mission with no ships yet waits rather than ending the mission at once.

The default names and texts are placeholders to edit, not retail text.

## Mission rule extensions (engine-added, not retail)

A custom `mission.json` can use a few additions to the retail rule vocabulary. **None of this is in the retail game**: every new Type starts with `OP ` (so it can never clash with a retail name), every new key is optional, and a mission that uses none of it plays exactly as before. The retail rule format is unchanged: a rule is `{"name", "Run Once", "Is Active", "conditions": [...], "actions": [...]}`, its conditions are ANDed, its actions run in order. Boolean fields of the new Types are the retail strings `"TRUE"` / `"FALSE"` (a JSON `true` reads as FALSE, `--check-mission` reports it); only the rule field `"Is Active"` and the task key `required` take JSON booleans.

**Conditions**

| Type | Fields | Meaning |
|---|---|---|
| `OP Any Of` | `Conditions`: list of condition objects | true if any of them is true (an empty list is false). Every member is evaluated each pass (a rule's own list stops at its first false condition), so edge conditions inside (`Enter Volume`, event quotas) keep their state up to date |
| `OP Not` | `Condition`: one condition object | true when the inner condition is false. It inverts that frame's answer: an edge condition (`Enter Volume`, `Exit Volume`, a kill or capture quota in a repeating rule) is true for one frame only, so `OP Not` of it is false on that frame and true on every other. Use `OP Not` of a level condition (`Is Group In Volume`, a flag) when you want "not inside". An event the inner condition would report is never consumed. Missing `Condition`: warning, false |
| `OP Counter Condition` | `Counter Name`, `Equivalence` (`Greater Than`, `Less Than`, `Equal To`, as `Timer Condition`), `Value` | compares a counter; a counter that was never set reads 0 |
| `OP Group Is Cloaked` | `Group Name`, `Boolean` (default TRUE) | TRUE: every live member is fully cloaked; FALSE: none is. A ship that is cloaking or decloaking is not cloaked; a group with no live member holds neither way |
| `OP Group Speed` | `Group Name`, `Which` (`Fastest` or `Slowest`), `Equivalence`, `Speed` | the fastest or slowest live ship's own speed in units per second, along its heading (a current's or a collision's push is not counted), against `Speed`; only ships have one. "The whole group has stopped" is `Fastest` `Less Than` a small number |
| `OP Task State` | `Objective Task`, `State` (`Active`, `Complete`, `Failed`) | `Active` is shown and neither complete nor failed; the flags are however they were set (rules or `complete_when` / `fail_when`) |
| `OP Campaign Counter Condition` | `Counter Name`, `Equivalence`, `Value` | as `OP Counter Condition`, on a campaign counter (below) |

Both combinators nest (`OP Not` inside `OP Any Of` and so on). "And" is what a rule's condition list already is.

**Actions**

| Type | Fields | Meaning |
|---|---|---|
| `OP Set Counter` / `OP Add To Counter` | `Counter Name`, `Value` (number, may be negative) | counters are named numbers local to the mission, 0 until set |
| `OP Wait` | `Seconds` | pause this rule's action list; the actions after it run `Seconds` later |
| `OP Wait Until Speech Done` | `Speech Event Name` (empty: the whole speech queue) | pause until that speech event is neither queued nor playing; with an empty name, until nothing is queued or playing. Waiting for an event that is not pending ends at once, so put it after the `Play speech event` it waits for |
| `OP Set Rule Active` | `Rule Name`, `Boolean` | activates or deactivates every rule of that name (a warning if none exists) |
| `OP Set Campaign Counter` / `OP Add To Campaign Counter` | `Counter Name`, `Value` | a counter the next mission of the same mod campaign starts with (below) |
| `OP Board Ship` | `Group Name`, `Target Group` | each ship of the group boards the nearest live ship of the target group, by the order a player gives (below) |
| `OP Abandon Ship` | `Group Name` | the crews launch their lifeboats and the hulls stay afloat, disabled (below) |
| `OP Teleport` | `Group/Unit Name`, `Point Set Name`, `Point Index` (optional, default 0), `Heading` (optional, degrees) | `Teleport Group/Unit` with a chosen point, a heading, no stacking and no speed left (below) |
| `OP Spawn Ship` | `Ship Type`, `Player/Owner`, `Point Set Name`, `Point Index` (optional, default 0), `Heading` (optional, degrees), `Unit Name` (optional) | a new ship of a library class for a player, at a point (below) |
| `OP Follow Group` | `Group Name`, `Target Group`, `Station` (`Astern`, `Ahead`, `Abeam Starboard`, `Abeam Port`), `Distance` | the ships keep station on a ship of the target group (below) |
| `OP Place Mines` | `Point Set Name`, `Bullet` (optional, default `Bullet_StarMine_Med`), `Player/Owner` (optional) | lays a mine at every point of the set (below) |
| `OP Etherium Current` | `Etherium Path`, `Strength`, `Width`, `Boolean` (all optional) | sets up, changes or switches off an etherium current (below) |
| `OP Fade` | `Seconds` | fades the picture to black and back (below) |

*Ship orders and the world (engine-added).* All of these are applied by the code that owns the behaviour, with the message or state a player's own order uses, and a mission that does not use them plays as before. A name that matches no ship does nothing (`--check-mission` and the start-of-mission audit say so as for any group).

- **`OP Board Ship`** makes each ship of `Group Name` take the Grapple and Board orders of the right-click menu against the nearest live ship of `Target Group` (bases and islands are not targets). The boarder sails into harpoon range, fires its harpoon, and once the hook holds the boarding starts: the same odds, winch pull, capture (the owner changes, `Team has captured a ship from Group/Unit` counts it) and release as a player's boarding. **No harpoon:** a ship with no live harpoon mount cannot grapple, so nothing happens; the log says "cannot board". The same when the target is not hostile to the boarder (an alliance, or an owner not in `players`) or the target has `Set Group/Unit Boardable` FALSE (the order then waits as long as the grapple holds, and boards when it is set TRUE). **Out of range:** the grapple order steers the ship toward the target until it is within harpoon range (100 units hull to hull), so a boarder that can move gets there; one that cannot (pinned, towed) never does. The order is dropped when either ship is destroyed, the grapple is lost, the fight has started, or the target stops being an enemy while the hook holds (someone else captured it, an alliance changed). A ship that was abandoned (`OP Abandon Ship`) takes no board order and loses one it had. The player's own ship takes the same order. The boarding fight itself, including its odds, is unchanged (`docs/re/boarding.md`).
- **`OP Abandon Ship`** sends the group's ships through the lifeboat code a death by damage uses: the boats, their drift and their pickup are the same, and the ship's Create Lifeboats flag (`Set Lifeboat Creation State` TRUE; a class that carries no boats leaves none) decides whether there are boats. The hull stays afloat and alive for the rules (`Group Destroyed` is false) but disabled: its throttle cap is held at 0 so it cannot move (a tow still moves it), it takes no orders from its captain and no gun fires, and a later destruction leaves no second set of boats. Its beams stop at once, and it collects no lifeboat, its own or anyone's (the boats it launched drift off as after a death). It can be boarded and towed. Nothing reverses it. PROVISIONAL: the boarding crew strength is not reduced, so boarding an abandoned hull is a fight as before.
- **`OP Teleport`** places the group's ships at the point `Point Index` of the point set (0 is the first; an index that is negative, not whole or past the end of the set moves nothing and warns once, and `--check-mission` reports it). The group's centre goes to the point and each member keeps its current offset from the centre, so a group of two does not stack. `Heading` is in degrees in game axes as a compass bearing: 0 faces +y (up the map), 90 faces +x, the same sense as "clockwise from north" in `docs/missions.md` section 2. With it every ship takes that heading and the layout turns with the group's first ship (rotated about the centre by the change of its heading); without it every ship keeps its heading and the layout is not rotated. Speed, turn rate and the push of a contact or a current are cleared, and as with `Teleport Group/Unit` the course (waypoints) is dropped. Animals and scenery move too, without heading. `Teleport Group/Unit` is unchanged.
- **`OP Spawn Ship`** places a new ship of the class `Ship Type` (a `Ship_` class from the ship library, as `ships` in `mission.json` names it) at the point `Point Index` of the point set (0 by default; a bad index places nothing and warns, as for `OP Teleport`), facing `Heading` (degrees, the compass bearing of `OP Teleport`; default 0, up the map). It goes through the spawn a map's ships use: the class's guns, hit points and dock points, a place in the fleet of `Player/Owner` and that player's side in the alliance table, and a computer player's crew factor unless the owner is the human's player. `Unit Name` is its unit name for the rules (`Group,Unit`); without one it is `Spawned N`. Rules address it by its owner (`Group Destroyed Pirates` waits for it too) or by its unit name, never by a world object id or a `groups` entry, and the actions after it in the same rule do not see it yet. It has no orders: its captain AI fights as its player's other ships do until a rule orders it. An unknown class places nothing (the log says so). It is placed where the point is, even inside another hull. Missions can bring in reinforcements with it instead of placing hidden ships up front. The developer console's `spawn` is a thin wrapper of it.
- **`OP Follow Group`** gives each ship of `Group Name` a standing order to keep `Station` at `Distance` units from the centre of a ship of `Target Group`, in the leader's frame: `Astern` behind it, `Ahead` in front, `Abeam Starboard` / `Abeam Port` beside it. The follower chooses the nearest ship of the group when it first needs one and keeps that one until it is destroyed; it runs at full speed until near its station and then matches the leader's speed (the fleet followers' rule, `ship.rs`), keeps clear of the leader's hull, and still fires at its target. The order ends with `Clear all AI commands`, `Group to follow path`, `GroupA to attack GroupB`, `GroupA to Ram GroupB` or `Set Group/Unit Hold Position` TRUE, or a new `OP Follow Group`; there is no separate stop. With no live ship in the target group the follower stops and resumes when one appears. Ships given the same station and distance on the same group line up one behind the other along the station's direction (each a hull and 10 units further out, in spawn order) instead of sharing one slot. A ship is never told to follow a group it is itself in (the action skips those ships and warns); two different groups told to follow each other chase each other's stations, so do not write that. The mission AI carries it out, on every map that has a script. The human's own ship does not follow. PROVISIONAL: the station is where the leader is now plus the offset, with no lead for its turns, so a following ship swings wide on a leader that turns hard.
- **`OP Place Mines`** lays one mine of `Bullet` at each point of `Point Set Name` when it runs, the kind a map places before the battle (homing mines that hit ships; only point-defence guns clear them). With `Player/Owner` they fight for that player's side (hostile to the human's side when that player is, by the mission's alliance table); without it they belong to no player and damage no ship (PROVISIONAL, the least certain of these rules). The no-owner owner (`NO PLAYER`, or none) is allied with every player: its ships and mines are nobody's target, a mine bounces off every hull, and only the human's own aim can still fire at its ships. An owner that names no player of the battle (not in `players`, for instance) fights alone, hostile to everyone (PROVISIONAL). A bullet that does not exist lays none and the log says so. Mines a custom mission's `map.json` lists under `mines` (`[{"type": "Bullet_StarMine_Med", "id": 7, "pos": [x, y, z]}]`) are placed at the start, give each an `id` so groups can name it, and `Set Group/Unit Owner` hands one to a player as in a skirmish. **In a mission a mine answers only to an explicit group** (its `id` in `groups`), never to its owner's name: `Group Destroyed Pirates` holds once the Pirates' ships are gone although their mines rest, `Group has X members Pirates` counts ships, and an owner-wide order (destroy, teleport, set owner) does not reach the mines. Mines laid by `OP Place Mines` have no id, so no rule addresses them afterwards. (A skirmish map's script keeps its existing behaviour: there a mine also answers to its owner's name.) Every map's `mines` are placed the same way (#939 step 9); no retail mission's `map.json` lists any.
- **`OP Etherium Current`** is a setup and control action for a current along a mission path (`paths`). It finds the current by the name of that path (a current the retail `*State Init* Setup Etherium Current` made counts) and makes one when none runs there. `Strength` multiplies the retail push (default 1; the push is a force divided by the ship's mass, so a light ship gains much more speed than a heavy one), `Width` is the lane's full width in units (default 120), `Boolean` FALSE switches the push and the drawn ribbon off, TRUE on. A setting that is left out stays as it is. Without this action currents behave exactly as before.
- **`OP Fade`** darkens the whole picture to black and back over `Seconds` in all, half each way, so the screen is black at the middle (time a `Teleport` or a scene change there with an `OP Wait` of half the time). It is drawing only: nothing in the simulation reads it, a new fade replaces one that is running, and it follows the mission clock (it holds while the game is paused). The cover lies over the world, the HUD and the cutscene bars but under the mission's texts: the cutscene speech banner, the gameplay subtitle and the end text stay readable, so a fade can be spoken over. A mission that ends during a fade shows its end text on a clear picture. Campaign missions only (`--check-mission` reports it in a skirmish script).
- **Campaign counters.** `OP Set Campaign Counter`, `OP Add To Campaign Counter` and `OP Campaign Counter Condition` are the counters of `OP Set Counter` that outlive the mission. A custom mission starts with the values the mission before it in the same mod campaign (the order of `mod.json` `missions`) had when it was won; a mission that is lost or restarted hands on nothing, so a replay starts from the same values as the first try, and the first mission of a campaign, or one started on its own from the Custom Missions list after an unplayed predecessor, starts with none. They live in memory for the session: they are not written to a save or to disk, and quitting the game forgets them (PROVISIONAL: saving them is future work). Retail missions and skirmish scripts have them too, but nothing is handed on from or to them. `--check-mission` does not report a campaign counter that is read and never set in the mission, because an earlier mission may have set it.

*Optional fields.* On these Types an optional field written as the empty string `""` is the same as leaving it out (`Heading`, `Point Index`, `Strength`, `Width`, the optional `Boolean`s): the interpreter and `--check-mission` both read it so.

*Sequences.* When a rule fires, its actions run until the first wait that is not over yet; the interpreter keeps a cursor for the rule, and the remaining actions run in the step the wait ends (rules are evaluated after the resumed actions, so a flag set by the tail is seen by later rules in the same step). A cutscene is therefore one rule: `NIS Start`, `OP Wait`, `Teleport Group/Unit`, `OP Wait`, `NIS End`. Time waits stand still while the opening-briefing pause holds the timers, and speech waits follow the speech queue, which is paused then as well. If a repeating rule's conditions hold again while its sequence is still waiting, that firing is skipped: sequences never overlap and nothing is queued (an event condition keeps its pending event, so it is reported once the sequence has finished; a level condition simply fires again after it). A run-once rule has already fired and is not affected. A rule that is deactivated (`OP Set Rule Active` false, by itself or another rule) while its sequence waits stops: the rest of its actions never run, so a deactivated cutscene does not finish.

*Rule activation.* The rule field `"Is Active"` is honoured: `false` (or `"FALSE"`) means the rule is not evaluated at all, so none of its conditions advance their edge state either, until `OP Set Rule Active` turns it on. A rule without the field is active; every retail rule says `true`. Activating a run-once rule that has already fired does not make it fire again.

**Self-completing objectives.** In `mission.json` `tasks`, a task may carry `complete_when` and `fail_when` (lists of condition objects, ANDed; any condition Type, `OP ...` included) and `required` (bool, default false). While a task is active and neither complete nor failed, the engine marks it failed when `fail_when` holds, otherwise complete when `complete_when` holds (failing wins if both hold in the same step); a decided task stays decided. Condition state advances only while the task is active. The task's active state is still set by `Set Objective Task Active State`, or `"Active": true` in the task. A task without these keys is driven by rules as before. The optional mission-level key `"victory": "objectives"` then ends the mission: lost ("Mission failed") as soon as any `required` task has failed, won once every `required` task is complete (a required task that was never activated keeps the mission going, and a mission with no required task never ends this way). The end text is "Mission complete." / "Mission failed" unless the mission names media `messages` ids in the optional `victory_message` / `defeat_message` (as `End Game` names its loser message). Rules such as `Goto Next Level` and `End Game` keep working next to it.

*Checking and tracing.* `--check-mission` knows all of this (see "Authoring missions"): it checks the conditions nested in `OP Any Of` / `OP Not` like top-level ones (a flag or timer that is never set inside a combinator is a warning, not an error), reports a counter that is read but never set, an `OP Set Rule Active` that names no rule of the mission (an error), a task's `complete_when` / `fail_when` / `required`, and the mission keys `victory`, `victory_message` and `defeat_message`. `--dump-rule-schema` lists the `OP ` Types with `"origin": "engine"`. `--rule-trace` / `--why "<rule>"` also say when a rule is inactive (not evaluated) or busy (its sequence is waiting, so a new firing is skipped), and explain the nested conditions and counters.

## Skirmish map scripts (engine-added, not retail)

A skirmish map may carry `maps/<id>/script.json`: the same rule list as a mission's `mission.json` (`docs/data-format.md`), run by the same interpreter, so its rules can use the whole rule vocabulary (`docs/rule-types.md`) and the `OP ` Types above. This section is about what differs from a mission. A map without any of the keys below plays exactly as before, and the 14 retail skirmish maps are unchanged.

*What works.* Every action is applied by the code the campaign uses, so `Group to follow path`, `Set Group/Unit Owner`, `Teleport Group/Unit`, `Destroy Group/Unit`, `Set Group/Unit Vulnerability`, `Set Ship Name`, `Dock Ships`, `Tow Ship`, cloaks, hold position, stances, effects and the rest do the same in both. The scripted-captain layer (the mission AI: `GroupA to attack GroupB`, `GroupA to Ram GroupB`, `OP Follow Group`, border zones and their return points, path ends and looping paths) runs whenever a script does, as in the original. Group specs (`Group`, `Group,Unit`) resolve against the map's `groups`, the players and the names of placed ships. `Set Group/Unit Owner` moves a ship, and a base in a named map group (its guns included, from its next update), to the side its new owner fights for, as in a mission; a rule's hand-over does not count as a capture for the end rules (PROVISIONAL); `Set Group/Unit Hold Position` is the captain's hold. The script runs in the campaign's rule update: its units are the map's ships (with their damage and vital sections), bases, space animals and dragons, moving asteroids and placed mines, it sees hit, fire, capture and nebula events, and its timers stop while the in-game menu is open. Every Type acts on every map, as in the original: the cutscene camera (`NIS ...`), the HUD overlay, `Set Current Objective Point`, `Set Fleet Primary Ship`, `Set Group/Unit AI Captain` and the tutorial and mission 9 hooks work in a `script.json` as in a mission, the end actions included. Not built: the in-battle Crew & Arms screen exists only in a campaign run, so `Open Crew and Arms Screens` is logged and ignored elsewhere. The map's music is its rules': `Play Music Track` in its world-start rule starts it (every retail map has one), and the engine starts none of its own (a map without a script plays its `map.json` `music`). Team conditions find the team by name in the map's `teams` and count the map players carrying its index; a team the map does not list never counts (`--check-mission` warns about one). The rules step reads only the battle's state and its own timers (no wall clock, no randomness), so a script behaves the same on every machine.

*Who decides the game.* A map's end rules are rules of its script, on every map, as in the original (#939 step 8): `map.json` `victory` is no longer read (the importer still writes it; the key still parses), and `"victory": "script"` means the same as `"objectives"`. The end conditions (`No Human Controlled Ships Remain`, `No Team Has Ships`, `Skirmish Game Complete`, `Team Game Complete`, `Team X has no ships`) and the end actions are those of `docs/rule-types.md` "Teams and the end of a battle":

- `Team X Wins` (`Team Name`: a `map.json` `teams` `name_id`) names the winners; `Remaining Team Wins` lets the survivors win when they fight together (allied, or on one team), with everyone allied with them; `Goto Next Level` makes the human players and their allies the winners; `End Game` alone lets the survivors win (in a mission it is a defeat). `End Game` supplies the end messages, `Winner - Custom Message String ID` and `Loser - Custom Message String ID` (a game string id starting `IDGS_`, or an id of `media.json` `messages`; a placeholder such as `GAME STRING` means the default line), and `Show Stats Screen` FALSE skips the Game Summary. The first rule that speaks in a step decides; the battle ends on the next once-a-second pass.
- The self-completing objectives (`complete_when` / `fail_when` / `required` in `tasks`) work per team: a task names its `team` (a team `name_id`). A team with a failed required task loses and the other teams win; the first team whose required tasks are all complete wins. Required tasks without a `team` decide for the human players: all complete wins, one failed loses. `victory_message` / `defeat_message` name the end messages.
- A battle with no script (the test arena) keeps the plain outcome: won when no enemy ship is left, lost when the player's ship is gone.
- The Game Summary shows each player's own result from the one winners list: Victory when they are among the winners, Defeat otherwise, with the message of their side. On a campaign map it shows the victory points earned and the campaign total instead of the Victory / Defeat header.

*Speech and messages.* An optional `maps/<id>/media.json` (the mission layout: `speech`, `messages`, `ship_names`; `docs/missions.md` section 5) gives the script its lines. `Play speech event` plays the sound `maps/<id>/speech/<file>.ogg` and shows the subtitle above the bottom bar (the cutscene banner and talking head stay with missions); `Set Ship Name` reads `ship_names`. Without a `media.json` a speech event does nothing, as before. `--check-mission` checks references against it when it exists.

*Example.* Two convoys race; the first team to deliver wins:

```json
{
  "victory": "script",
  "rules": [
    {"name": "Navy delivers", "Run Once": true,
     "conditions": [{"Type": "Enter Volume", "Group Name": "Navy Convoy", "Volume Name": "Harbour"}],
     "actions": [{"Type": "Play speech event", "Speech Event Name": "NAVY_WINS"},
                 {"Type": "Team X Wins", "Team Name": "IDGS_TPTEAMNAMES_NAVY"},
                 {"Type": "End Game", "Winner - Custom Message String ID": "IDGS_TPINGAMEMESSAGE_GAME_WON",
                  "Loser - Custom Message String ID": "IDGS_TPINGAMEMESSAGE_GAME_GENERAL_NAVYDEFEAT"}]}
  ]
}
```

## Writing a mission

`docs/missions.md` is the guide to writing a custom mission: the folder layout, every key of `map.json`, `mission.json` and
`media.json`, the worked example `docs/examples/gate-ambush.mission.json` rule by rule, storms, scenery, behaviours that surprise,
the test loop (`--check-mission`, the console, the autopilot) and a checklist before you share it.

## The developer console

The console key (the backquote key `~` by default, rebindable as "Open Developer Console" in the Controls screen; F12 always works) opens a console in every singleplayer battle: a campaign mission, a tutorial, a skirmish map (with or without a `script.json`) and a battle
started from the skirmish lobby. It is a development aid, not retail behaviour. It is on in debug builds; in a release build turn on Display Options > Developer Console, or start the game with
`--console` or `PROCYON_CONSOLE=1`. While it is open the battle is paused and the game sees no keyboard or mouse. A command either
builds a rule action or condition and runs it through the same interpreter as the mission's rules, or reads the mission's state, so
every action a mission can use is available (`act {json}`). `help` lists the commands; `help <command>` gives usage and an example,
and says where it runs.

What a command needs decides where it runs, not the kind of battle (`rules/console.rs`, `Command::needs`):

| needs | commands | runs in |
|---|---|---|
| nothing | `help`, `fps`, `hud`, `cam free`, `schema` | every battle |
| the battle's ships | `god`, `repair`, `kill`, `reveal`, `tp <x> <y> [z]`, `damage`, `ships`, `inspect`, `where`, `mark`, `restart`, `cam player`, `win`, `lose`, `cond`, and `act` of a Type that only changes ships (`Destroy Group/Unit`, `Teleport Group/Unit`, ...) | every singleplayer battle, with or without rules |
| a rules script | `tp <point set>`, `fire`, `why`, `rules`, `flags`, `timers`, `tasks`, `counters`, `set`, `timer`, `task`, `counter`, `skip`, `say`, `attack`, `stance`, `ally`, `hostile`, `tow`, `untow`, `list`, `find`, `show`, `hide`, `nis end`, `primary`, `music`, `cam follow`, and any other `act` | a campaign mission, or a skirmish map with a `script.json` |

A command the battle cannot serve changes nothing and says what it needs ("flags: needs rules (this battle runs no rules script: its map
has no script.json)"). In a battle with rules `win` and `lose` end it through them ('Goto Next Level', 'End Game'), as a
rule would; in a battle with no script they end it as the human side's victory or defeat. In a battle whose ships carry no mission state (a map without a script, a
lobby battle) the first ship command gives each ship that state, named after its banner and owned by its fleet; nothing else about the
ship changes. Attack, stance, ownership and tow orders are the rules' own and may do less in a skirmish than in a mission (PROVISIONAL:
only ships the rules' AI steers react to them).

Tab completes the command, then its arguments: rule, group, point set, flag, timer, task, counter, volume, path and speech names
from the mission, the rule schema's Types, and inside `act {json}` the Type, the field names and a field's values. Tab again cycles
through several matches. A name the mission does not have is refused with the closest one ("no group 'Raider'; did you mean
'Raiders'?"). A name with spaces goes in "quotes"; Tab adds them. A unit is written `Group,Unit`.

The output keeps the last 2000 lines. PageUp / PageDown or the mouse wheel read back through it, Ctrl+Home / Ctrl+End jump to the top and bottom, and the panel says how many lines lie above or below. New output moves the view only if you were at the bottom; pressing Enter returns to it.

Using a command that changes the game marks the battle as cheated: "CHEATS USED" shows on screen and its victory points are not
added to the campaign total. Commands marked * below do that; queries and view-only commands do not.

| group | commands |
|---|---|
| Cheats | `god [on\|off]`* (the player's fleet takes no damage), `repair [group]`*, `kill`* (the current target), `reveal`* (shows hidden units), `tp <x> <y> [z]` or `tp <point set>`* |
| Mission state | `fire <rule>`* (run a rule's actions now, as `--fire-rule`; part of the name is enough), `why <rule>` (which conditions hold, and whether it is inactive or waiting in an `OP Wait`), `flags`, `timers`, `tasks`, `counters`, `set <flag> [on\|off]`*, `timer <name> start\|stop`*, `task <name> active\|complete\|failed [on\|off]`*, `counter <name> <value>`* |
| Mission flow | `rules [text]` (every rule: fired, ran, never fired, inactive, waiting), `skip`* (end the speech line playing), `nis end`*, `win`*, `lose`*, `restart` |
| Ships | `ships [text]`, `inspect` (the current target: orders, tow), `primary <group>`*, `damage <0..1> [group]`*, `attack <group> <group>`*, `stance <group> <stance>`*, `ally` / `hostile <player> <player>`*, `tow` / `untow <group> <group>`* |
| Finding names | `list groups\|paths\|volumes\|points\|tasks\|timers\|flags\|counters\|players\|speech\|objects [text]` (groups show their member ids and names, objects their id, type and position, speech the event id and the start of its subtitle), `find <text>` (searches all of them, and ships and rules, and marks each hit with its kind) |
| Authoring | `where` (the player's position in game units), `mark <name>` (appends `{"name", "pos"}` to `console_marks.txt` in the user data folder, ready to paste into a mission), `show volumes\|paths\|points [name]` and `hide ...` (draw them in the world, labelled) |
| Camera and sound | `cam free\|player\|follow <group>` (free camera: arrows move, PageUp / PageDown rise and sink, right-drag looks, Shift is faster), `hud on\|off`, `fps [on\|off]` (a frame-rate counter in the top-right corner: smoothed rate, frame time, the worst frame of the last second, and the game speed when it is not 1; it stays with `hud off`, no argument toggles, and the choice is saved in `settings.json`), `say <speech event>`*, `music <track>` |
| Raw rule access | `act <json>`* and `cond <json>` (checked against the rule schema; JSON `true` / `false` are accepted), `schema <text>` (the fields of a Type) |

## A ship from a model

A ship needs no retail ship to extend: a folder `ships/<Id>/` with a `model.glb` and a small `ship.json` is a complete ship. The
engine reads the model and derives what the file leaves out, so the ship behaves like a retail one (hits, damage sections, wake,
engines, crew, boarding, and the command-bar and weapon-panel art). Whatever `ship.json` states wins over what is derived; every derived
value is PROVISIONAL (the retail files state each one, the engine only needs a sensible value).

**Layers.** Every mesh node of the model is a layer. With no `geometry.json` (and no `"geometry"` naming another ship), the hit mesh of
each layer comes from the model's own triangles. With no `sections`, each intact layer becomes one damage section: hull (150 HP, vital to
the ship, an equal share of the core) or, when its node name contains `sail`, `mast`, `cloth` or `canvas`, cloth (70 HP, vital to speed,
no core share). Layers that touch (boxes within 0.3 of each other; hulls with hulls, cloth with cloth) pass hits on to each other. Name a damaged variant `<A>Damage_<B>` for layer
`<A>_<B>` to have it swapped in when the section is destroyed, as the retail hulls do; a destroyed section with none just disappears. A
`sections` object in `ship.json` replaces the derived ones (the retail schema, `docs/data-format.md`); its `layer` names the mesh node.

**Hardpoints.** Empty nodes mark where things go, in the ship's own frame (glTF axes: x starboard, y up, z aft; the exporter and
Blender's glTF export both write this). Give the node an extra `kind` (Blender: a custom property on the empty), or just name it so the
engine can tell:

| `kind` | name contains | derives |
|---|---|---|
| `GunPlacement` | `mount`, `lancer`, `turret` | a mount, joined to the `guns` entry of the **same name**; `ship.json` says which `gun` and its `arc_deg` |
| `EnginePortPlacement` | `engine` | an engine plume (`<Race>Engine_<Light/Medium/Heavy/ExtraHeavy>` for hulls shorter than 14 / 22 / 32 units, else the last; `NavyEngine`, `PirateEngine`, `ProcEngine`, `CivillianEngine` (sic)) |
| `WakePlacement` | `wake` | a wake (`Wake_Light/Medium/Heavy` for hulls shorter than 14 / 28 units, else Heavy); with none, one at the stern's waterline |
| `FlagAttachmentPoint` | `flag` | the flag pole's ends (names with `top` and `bottom`) |
| `BoardingEffectPoint` | `boarding` | where boarders cross (or list them in `ship.json` `boarding`, below) |
| `ToweePoint`, `TowerPoint`, `TorpedoHomingPoint` | `tow` (front/back), `homing` | tow and homing points |
| (none) | `Crew_Walk_<lane>_<k>`, `Crew_Gun_*`, `Crew_Post_*`, `Crew_Work_*`, `Crew_Climb_<shroud>_a`/`_b`, `Crew_Count_<n>`, `Crew_Race_<race>` (the whole name) | where deck crews and townsfolk walk, man guns, stand, work (and carry loads between work places) and climb, how many there are, and (scenery only) whose outfits the townsfolk wear (drawn only by a render profile's `deckhands` block, see below); the same nodes may instead be listed in JSON: `crew_nodes` in `ship.json`, `data/crew_nodes.json` for scenery, see below) |

A node's heading about up is its rotation about glTF y (or the extra `rot_raw[0]`): 0 faces forward, a quarter turn to port is +90
degrees. A gun entry may still give `pos`, `rot`, `parent_layer` itself; `parent_layer` otherwise is the nearest hull layer.

**A base from its scenery model.** An armed base, tower or island is a map object whose `type` is also a ship class: `ships/<type>/`.
It is drawn by the map with the scenery model its map object's `scene` names, so its class needs no `model.glb` of its own. When the
class folder has neither `model.glb` nor `geometry.json` (and no `geometry` key), the class's own `scene` key names the model it takes
its layers and hardpoints from: `<scene>.glb` anywhere under `models/`, the lookup a map object's `scene` goes through. Give it the same
`scene` as the map object. A new base is then `ships/<type>/ship.json` with `scene`, `race`, `core_hp`, `points`, `physics`,
`sections` (their `layer`s are the scenery model's mesh nodes) and `guns` (placed on the model's `GunPlacement` nodes, or with
`pos`/`rot`), plus the type's entries in `data/collision.json` and `data/docks.json`. Everything else is derived as for a ship. A class
with its own `geometry.json` (every retail base and volcano) reads only its own folder; a class that only `extends` one of them reads
its parent's (the merged file gets `"geometry": "<parent>"`). PROVISIONAL: the derived values are a ship's,
not a base's; state what matters.

**Crew places in JSON.** The `Crew_*` nodes need not be in the model. A ship's `crew_nodes` key lists them as
`{"name": "Crew_Walk_P_0", "pos": [x, y, z], "rot": [..]}` (`rot` optional; `pos` and `rot` are the ship's own frame and the
convention of a gun's `pos` and `rot`, game axes: x starboard, y forward, z up), and `data/crew_nodes.json` does the same for map
scenery by type. `name` is exactly the node-name grammar above, so a typo is an error naming the file and the entry
(`ships/<Id>/ship.json: crew_nodes[2].name`). The JSON nodes are added to the model's; a JSON node with the name of a model node
replaces it, so a mod can move one place. Through `extends` it works on a retail hull, with no GLB at all:
`{"extends": "Ship_Navy_Cutter", "crew_nodes": [{"name": "Crew_Walk_P_0", "pos": [0, -2, 1.2]}, {"name": "Crew_Walk_P_1", "pos": [0, 3, 1.2]}]}`
(the list is an array, so it replaces a parent's own `crew_nodes`). Only a render profile's `deckhands` block draws crews; this
changes nothing in a battle. `Crew_Count_<n>` and `Crew_Race_<race>` take a `pos` too, which is not used.

**Lights on scenery and ships** (not retail). The original lights a battle with the map's sun and ambient colour only; its lanterns
and windows are glowing textures that light nothing. A ship's `lights` key and `data/lights.json` (scenery by type) place point
lights that do light the geometry around them. They are part of the look: only a render profile with a `placed_lights` block
(see "Graphics mods"; the bundled `remaster` has one) spawns them, so they switch on and off with the graphics mod, and the
classic look stays as retail. Each entry:

| Key | Default | Meaning |
|---|---|---|
| `pos` | required | where the light is, in the model's own frame, game axes (x starboard, y forward, z up), the convention of a gun's `pos` |
| `color` | `[1, 0.6, 0.3]` | linear RGB, each usually 0..1 |
| `lumens` | 60000 | intensity in lumens, the unit of the render profile's effect lights (`lights` in "Graphics mods") |
| `range` | 25 | world units past which the light is cut off; more than 0, at most 400 |
| `radius` | 0 | apparent size of the source (broader highlights) |
| `flicker` | 0 | share of the intensity that flickers like a flame, 0..1 |
| `view` | 350 | camera distance past which the light is off (it fades out over the last fifth of it), so lights far from the camera cost nothing |
| `section` | none | ships only: the `layer` of the section it sits on (case ignored); the light goes out when that section is destroyed |

A ship's lights are part of the ship: they move with it, go out with their `section`, and all go out when the ship is destroyed. A
light without `section` burns until then. A `section` that is no section's layer is an error naming the entry
(`ships/<Id>/ship.json: lights[3].section`), like a bad crew node. Through `extends` a retail hull gets lanterns with no model change:

```json
{ "extends": "Ship_Navy_Cutter", "lights": [
    { "pos": [0, -6.5, 1.8], "color": [1, 0.55, 0.25], "lumens": 40000, "range": 12, "flicker": 0.25, "section": "NavyCutterShip_Layer2" },
    { "pos": [0, 6, 1.5], "range": 10, "section": "NavyCutterShip_Layer1" } ] }
```

Scenery, `data/lights.json`, keyed by the `type` a map's `objects` name:

```json
{ "Town_HollowCrown": [
    { "pos": [12, 40, 6], "lumens": 80000, "range": 30 },
    { "pos": [-8, 22, 4.5], "color": [1, 0.7, 0.4], "flicker": 0.3 } ] }
```

Cost: the lights cast no shadows and stop at their `range`. A light farther from the camera than its `view` is off, and so is one
whose sphere of reach lies wholly outside the camera's view (it lights nothing on screen). Of the lights in view, at most the profile's
`placed_lights.budget` (default 128, PROVISIONAL) are lit at once, the ones whose reach comes nearest the camera; the farthest of those
fade out as they near the cut, and the rest are hidden, so a town with hundreds of lamps costs what 128 cost. With `placed_lights.clusters` the rest are not dark: the share of their light the cut takes goes to their cell of a world grid (`cell` units a side), and the cells that weigh most on screen (strength over squared distance) are each lit by one stand-in light, so the town costs what 128 lamps and the stand-ins cost and still reads as lit far from the camera. A light's share of the
budget eases over a quarter of a second (PROVISIONAL), so turning the camera does not switch visible lights in one frame. The budget
counts placed lights only: the profile's effect `lights` come on top. A long `range` costs more than many short ones: a light is shaded on
every pixel its sphere covers. Lights in a model's GLB (glTF `KHR_lights_punctual`) are not read for this; list them in JSON.

**What `ship.json` can leave out.** `physics` (keys `Mass`, `MaxThrust`, `MaxSpeed`, `RotationalFriction`, `MaxAngularAcceleration`; defaults about a Navy Cutter's: 4000, 60000, 8, 20, 3), `core_hp` (a
quarter of the hull sections' HP, at least 50), `sections`, `engines`, `wakes`, `flags`, `explosion_fx`, `engine_snd`, `repair_fx` (by
race and size), `crew_posts` (one gunner per two guns, a captain, mate, navigator, engineer, a rigger per sail, a fighter or two),
`sphere`, extents, `icon`. Other optional keys the loader reads: `sight` (default 400), `ring` (0.65), `cloakable` (true only for ids containing `Submersible`), `fuel` (retired: read and ignored; a draining nebula spares `"engine": "Dark Matter"` hulls), `lifeboats`, `is_lifeboat`, `model` and `geometry` (another ship's folder to take `model.glb` / `geometry.json` from), `names.json` (a list of names open skirmish maps pick from). Unknown keys are ignored. `race` picks the engines, sounds and HUD skin; `display_name` is a string id the mod adds in
`menu/strings.json`; `points` and `"skirmish": true` list the ship on the fleet screen. Crew and boarding points of a ship that
`data/boarding.json` does not list come from `crew_posts` and the model (its `BoardingEffectPoint` nodes), or from `ship.json`
`boarding`, a list of `[x, y, z]` in the ship's own frame, game axes, which replaces the nodes. `data/boarding.json` itself merges key
by key (`{"<type>": {"points": [[x, y, z], ...], "crew": [8 numbers]}}`): a mod's copy adds types or changes the keys it gives of a
listed one (a `points` list replaces that type's list), and the retail types it does not name stay. A ship is boarded from harpoon reach
whatever its points: they only place the fight's effect. A base or island is boarded only within reach of one of its points, so a
new base needs them (in its scenery model or in `boarding`). A type the table lists keeps the table's points (`--check-mod` warns)
and its crew: an entry without `points` leaves it no points and one without `crew` no crew, whatever `ship.json` gives, so a
ship a mod adds to the table gives both keys.

**Retail textures in a mod model.** A mod may not ship game art, but its models can use the player's own: name a glTF material
`retail:<texture>` (the retail texture's file name without `.tga`: `retail:o_main_body`, `retail:proc_front_tri_sail`; the names are the
materials of the imported `ships/*/model.glb`). When the overlay is built, each such material is given that texture from the import
and renamed to the retail name (`o_main_body.tga`), so the engine's name rules (a name containing `sail` is a sail, render-profile
`surfaces` rules) work as for a retail model. The model needs UV coordinates; repeat the texture as you like (the sampler repeats), and
give the material a flat `baseColorFactor` as a fallback look. The baked model exists only in the overlay (`local/overlay`, git-ignored),
so nothing converted from the game is committed; a name the import does not have leaves that material untextured and logs a warning.
Applies to `ships/` and `models/` GLBs of a mod.

**Replacing a retail texture by name.** A texture pack ships only its pictures: a file `textures/<retail texture name>.png` in a
mod (the retail texture's file name without `.tga`, any letter case: `textures/O_Main_Body.png`; `textures/proc_pon_main.tga.png` works
too) replaces that texture in every model of the overlay that uses it: retail ships, scenery and the mod's own models, including a
`retail:<texture>` material. The PNG may be any size; its bytes are embedded as they are. The material names are those of the imported
`ships/*/model.glb` (a name containing `.tga` there is the key; `textures/surface/` is a different thing, see "Graphics mods"). When the overlay is
built, only the models that use an overridden texture are rewritten (in `local/overlay`, git-ignored, so nothing converted from the game
or the pack is committed twice); every other model stays a link, so a mod without `textures/` costs nothing and one with it costs a
small read of each model's header. With two mods the later one wins for the same name. A name no model uses is a warning in the mod
report (`no model uses 1 texture override(s)`, with the file name; usually a typo), never an error. A file that is not a PNG is skipped
with a reason. A picture with an alpha channel makes the material a cut-out. Not retail.

**UI art.** A ship with no `hud/sprites/ShipBar_ShipIcon_<art>` and `WeaponBar_ShipIcon_<art>` (`<art>` = its `icon` without the prefix, else
its id without `Ship_`) gets them made from the model when the overlay is built: a solid pale side silhouette for the command bar and
fleet cells, and a thin top-down hull outline for the weapon panel, drawn like the retail ones (`game/src/shipart.rs`). Ship your own PNGs
(`hud/sprites/...`, see "UI art and fonts") to replace either. A gun with no `bank` takes the weapon-panel slot nearest to its place on the outline
(the panel has 80 fixed slots), one bank per gun; name the same `Bank<NN>` on several guns to have them fire together.

**If it will not load.** Every ship folder is read at launch, so one bad ship stops the game before the menu, with a message that
names the file (it is also the last thing in the log, see "Testing a mod"):
`ships/<Id>/ship.json: <parse error with line and column>`; `sections.<label>.layer references missing layer "<name>" in
ships/<Id>/model.glb (derived)` (the `layer` is the mesh node's name); `guns.<mount>.gun references unknown weapon "<gun>"`
(the gun is not in the merged `guns.json`); `guns.<mount> has no pos/rot and the model has no hardpoint node named "<mount>"`
(name an empty node like the mount, case does not matter, or give `pos` and `rot`). A model with no mesh nodes gives a ship with
no sections.

## A new weapon

A gun is an entry in `data/weapons/guns.json`, the shell it fires an entry in `data/weapons/bullets.json`, and a ship mounts it in
its `guns` object. Both files are merged key by key, so the mod's files hold only your entries. Do not copy a retail entry: read
one in your imported `assets/data/weapons/` to learn what a field means, then write your own numbers. The names and numbers
below are an illustration (PROVISIONAL: tune them in play). To see a gun fire without building a map or a ship: `./openprocyon --mod <folder>
--try-weapon <gun id>` ("Testing a mod").

`data/weapons/guns.json`:

```json
{
  "Gun_Spark_Light": {
    "MuzzleSpeed": 160.0,
    "TimeBetweenBursts": 4.0,
    "BulletsPerBurst": 1,
    "DuringBurstReloadTime": 0.0,
    "EffectiveRange_Range": 120.0, "LongRange_Range": 180.0, "MaximumRange_Range": 240.0,
    "EffectiveRange_AccuracyDeviation": 0.01, "LongRange_AccuracyDeviation": 0.02, "MaximumRange_AccuracyDeviation": 0.04,
    "BulletAffectedByGravity": false,
    "HorizontalRotationSpeed": 1.2, "VerticalRotationSpeed": 1.0, "VerticalMinAngle": -0.1, "VerticalMaxAngle": 0.5,
    "BulletTypeName_Primary": "Bullet_Spark",
    "MuzzleFlashEffect": "PlasmaCannon_Heavy_Muzzle",
    "SoundName": "Weapon_Spark_Fire", "SoundVolume": 1.0, "SoundMaxDistance": 600.0,
    "Mount Type": "Medium Mount", "Victory Point Cost": 6,
    "visual": {"base": "gun_Spark_Base.glb", "barrel": "gun_Spark_Barrel.glb", "pivot": [0.0, 0.3, 0.3], "muzzles": [[0.0, 1.5, 0.3]]}
  }
}
```

`data/weapons/bullets.json`:

```json
{
  "Bullet_Spark": {
    "lifetime": 6.0, "hitpoints": 1,
    "hit_fx": "Lancer_Medium_Impact",
    "impact_snd": {"Wood": ["Weapon_Spark_Hit"]}, "impact_vol": 0.8, "impact_max": 400.0,
    "damage": {"Wood": [8, 12, 0, 0, 0], "Reinforced": [6, 9, 0, 0, 0], "Iron": [4, 6, 0, 0, 0],
               "Cloth": [8, 12, 0, 0, 0], "Stone": [2, 3, 0, 0, 0], "Dragon": [6, 9, 0, 0, 0]}
  }
}
```

and in `ships/<Id>/ship.json` (`Forward_Mount` is an empty node of that name in `model.glb`, or the entry has `pos` and `rot`):

```json
{"guns": {"Forward_Mount": {"gun": "Gun_Spark_Light", "arc_deg": 40}}}
```

**A variant of a gun or bullet.** An entry may say `"extends": "<other entry>"` to start from another entry of the same file (a
retail one or a mod's) and give only what differs: `{"Gun_Spark_Long": {"extends": "Gun_Spark_Light", "MaximumRange_Range": 320.0}}`.
The merge is the one an `extends` file gets (objects key by key, arrays and values replace, then the entry's own `set` pointers, such
as `"/visual/muzzles/0"`, then its `unset` pointers; `extends`, `set` and `unset` are dropped). It runs when the game reads the merged table, after every mod's file is
merged in, so the parent may come from any layer and a later mod's change to the parent reaches the variant too; chains work. A
variant behaves as its parent whatever its own name: "based on the Nova mortar" is a Nova mortar, lob, cursor and icon included.
Where an entry with no parent leaves a key out, its name decides as it always has (the name rules below, PROVISIONAL); a variant
takes those from the name at the root of its chain, never its own, and only its shown name (`display_name`) is its own. An unknown parent, or
a circle, stops the game at launch (`data/weapons/guns.json: entry "Gun_X" extends unknown entry 'Gun_Y'`); `--check-mod` reports it
at the entry's `extends`, and `authoring::read_resolved` (a file) or `authoring::resolve_doc` (an unsaved document) reads the table as the game does (PROVISIONAL spelling, like `set`).

`PlasmaCannon_Heavy_Muzzle` and `Lancer_Medium_Impact` are retail effect names, used by reference (an effect is a file `fx/<name>.json`,
yours or the import's). `gun_Spark_Base.glb` and `gun_Spark_Barrel.glb` are your own models, shipped as `models/weapons/<name>.glb`;
`Weapon_Spark_Fire` and `Weapon_Spark_Hit` are your sounds (see "Sounds and music").

**Gun keys.** These must be present, or the game stops at launch with an error naming `data/weapons/guns.json`, the gun and the
missing key (`--check-mod` reports each missing key at its place): `MuzzleSpeed`, `TimeBetweenBursts`
(seconds between bursts), `BulletsPerBurst`, `DuringBurstReloadTime` (between the shots of a burst), the three `*_Range` and three
`*_AccuracyDeviation` keys (effective, long and maximum range band; deviation in radians), `BulletAffectedByGravity` (a JSON
`true` / `false`; true makes the shell drop, with a gravity computed from `MuzzleSpeed` and the maximum range), the four turret keys
(`HorizontalRotationSpeed`, `VerticalRotationSpeed` in rad/s, `VerticalMinAngle`, `VerticalMaxAngle` in rad), `BulletTypeName_Primary`
(a key of `bullets.json`), and `visual.pivot` and `visual.muzzles` (a list of points; a shell leaves each muzzle). Optional:
`BulletTypeName_Secondary` (a key of `bullets.json`: the grappling harpoon; a gun with one is a harpoon gun, which fires it for a
Grapple; `NoBulletType`: none; without the key, a gun whose name contains `Harpoon` is one), `MuzzleFlashEffect`, `SoundName` /
`SoundVolume` (default 1) / `SoundMaxDistance` (600), `Is PointDefense Gun`, `Is TorpedoLauncher Gun`, `Is Lobbing Gun` with
`LobAngle` (a fixed high arc; the player arms the bank and clicks the sea to fire it, as for a gun whose bullet lays mines; without
the key, a gun whose name contains `Mortar`, `Mine` or `GravCharge` arms the same way but fires on its usual arc),
`Can Be Fired While Cloaked` (default: `true` when the bullet's name starts with `Bullet_Torpedo` or is `Bullet_Gattling`),
`CalculateAccuracyDeviationDuringBurst`, the three `*_RicochetFactor` keys, and `visual.base` / `visual.barrel` (GLB file names,
found by name anywhere under `models/`, so keep them unique). `pivot` is where the barrel pitches and `muzzles` are the shell origins,
in game axes (x starboard, y forward, z up) in the base's frame; the barrel mesh is authored in the same frame, not about the pivot.
A retail gun's `visual` block in your import is a worked example. What is drawn for a gun with neither `base` nor `barrel` is not
tried (PROVISIONAL).

Four optional keys (not retail) say how a gun looks on the HUD; without them it gets what its name and bullet give, as the retail
guns do. `icon`: the weapon-bar and Arms-screen icon, a HUD sprite (`hud/sprites/<name>/`), default the art of the weapon the gun's
name contains (`Gun_Lancer_Heavy` shows `WeaponBar_GunIcon_Lancer_Heavy`, an unknown name a cannon's). `display_name`: the name on
the Arms screen, default the gun's name without `Gun_`, `_` read as spaces. `lob_cursor`: the pointer over the sea while the bank is
armed, two HUD sprites, `[with a firing solution, without]`; `lob_marker`: the model laid on the sea where it will fire, two model
file names the same way, with their `.glb` (found by name under `models/`). Both default to the retail art of the bullet's payload (a
gravity charge's, a Nova mortar's, a star mortar's for any other `blast`; for a bullet without such a payload, what its name says by
the same words, the name rule); a gun with no lob cursor arms with the usual pointer, and
one with no marker lays none. A cursor sprite of your own is drawn at its size, centred on the pointer (PROVISIONAL); one the art set
lacks shows the plain pointer. A value of the wrong shape (a string where a pair is needed) stops the game at launch with an error
naming the gun. `{"lob_cursor": ["Cursor_Spark", "Cursor_Spark_NoSolution"], "lob_marker": ["Spark_Target.glb",
"Spark_Target_NoSolution.glb"]}` with your own `hud/sprites/Cursor_Spark/...` and models.

**Bullet keys.** Required: `lifetime` (seconds; a shell older than this is removed), `impact_vol`, `impact_max` (the impact sounds'
volume and maximum distance), `impact_snd` (an object, may be `{}`) and `damage`. `damage` is keyed by the six materials `Wood`,
`Reinforced`, `Iron`, `Cloth`, `Stone`, `Dragon`, each a list of five numbers; the engine reads the first two as the low and high of
the roll per hit, the third as the chance of a critical, the fourth as the chance to start a fire and the fifth as the fire's
starting strength; a material you leave out takes 0 damage. A
section's material string picks its key by the first of those words it contains (else `Wood`). Optional: `hitpoints`, `hit_fx` (the
impact effect), `bullet_fx` (an effect that rides the shell; with neither `bullet_fx` nor `glb` the shell is a small placeholder
sphere), `glb` (the shell's model, a name under `models/`), `impact_snd` lists per material (one is picked at random),
`ricochet_snd` (`{material: sound}`), `travel_snd` (`[sound, volume, max distance]`, a loop while the shell flies), `decal`
(`Small`, `Medium`, `Large`), `physics` (a guided shell: a bullet with it is a torpedo, so it is launched level and leads its
target, point defence shoots at it, currents push it and it goes off at the end of its lifetime; without it, a bullet whose name
starts with `Bullet_Torpedo` is a torpedo that flies straight) and the payload keys `blast` (`radius`, `duration`, and for a gravity
charge `magnitude`, default 40000; a missing number is 0), `mine` (`sight`, `speed`, a missing number 0; point
defence shoots at a mine too, and the gun that fires it lays mines; without it, the crew still says nothing when a bullet whose name
contains `Mine` is fired), `net` and `kind` (`NovaMortar`, `GravCharge`); read the retail bullets that use them. A bullet may
carry several ("Combined payloads and repair shells" below). These name rules
(PROVISIONAL) apply only to an entry with no parent that leaves the key out, so give the key and the name does not matter.

**Cluster bullets (not retail).** A bullet with a `cluster` list splits in flight: each entry is one separation, which goes off
once, so a bullet may split several times with different settings (one child per entry gives each child its own). Missing or `[]`:
no split; a `kind` `NovaMortar` bullet without the key splits as the original's Nova mortar does (one entry: at the top of the arc
into five `Bullet_NovaMortar_Secondary`, `square` at 0.1 rad), so `"cluster": []` stops a Nova mortar splitting. Each entry:
`bullet` (required: the children, any bullet, so a child may carry its own `blast`, `net`, gravity well or `cluster`; a bullet that
splits into itself through its children stops the game at launch), `count` (default 1, at most 64), `angle` (radians, default 0) and `shape`
(`square`, the default: the first child straight on, the next four at the corners `angle` off in yaw and pitch, the next four at
twice that; `fan`: level, evenly from `angle` to one side to `angle` to the other; `ring`: the first straight on, the rest evenly
round a ring `angle` off), `offset` (how far from the parent each child appears, along its own direction; default 0), `at`
(`"apex"`, the default: the step a climbing shell starts to fall, so never for one fired level or down; `{"time": s}`: once it has flown `s` seconds; `{"distance": d}`: once it
is within `d` of the point a lobbed shell was aimed at, never for a shell fired straight), `keep_parent` (default `false`: the parent
is gone; `true`: it flies on and may split again), `effect` and `sound` (default the original's, `Lancer_Muzzle_Flash` and
`Weapon_Novamortar_Detonate`; `""` for none; the sound plays once per separation, with `sound_volume` 1 and `sound_range` 900 by
default), `aim` (`path`, the default: on along the parent's path; `down`: straight down at the parent's speed; `target`: in a
straight line at the firing ship's target, at the parent's speed and with no gravity; `lob`: on a 45-degree arc to the firing
ship's target, bursting at its height, for a shell under gravity only; the target is the one the firing ship holds when the shell
splits, a hostile ship or island the battle shows; without one, or with no arc that reaches it, `target` and `lob` fly on along the path)
and `manual` (default `false`; `true`: the player may also set this separation off early, see "Manual detonation" below). The children keep the parent's side, firer, ricochet factor and gravity, and (unless they aim at
the target) its aim point, so lobbed children burst where a lob shell would. A value of the wrong type stops the game at launch with
an error naming the bullet. Every rule here but the Nova mortar's is the engine's own (PROVISIONAL). A canister shot:

```json
{"Bullet_Canister": {"extends": "Bullet_CannonBall_Heavy",
  "cluster": [{"bullet": "Bullet_CannonBall_Light", "count": 7, "shape": "fan", "angle": 0.15, "at": {"time": 0.3}, "sound": ""}]}}
```

**Combined payloads and repair shells (not retail, #257).** Every payload block of a bullet acts, so one bullet may carry several:
`mine` (it drifts toward ships and bursts on contact), `blast` (a blast sphere where it bursts), `gravity` (a gravity well where it
bursts: `radius` and `duration` required, `magnitude` default 40000, as a gravity charge's) and `net` (on a direct hit). Each acts
as it does alone: a mine with a `blast` strikes the hull it meets, then bursts with a blast sphere there (and blasts still wear it
down, as any mine); a shell with a `blast` and a `gravity` well leaves both where it bursts. A shell whose only payload is a gravity
well bursts on a hull without a direct hit, as a gravity charge does; with a `blast` or a `mine` too, it strikes first, then
bursts. The original's data still reads as before: with `kind` `GravCharge` and no `gravity`, the `blast` block is the gravity
well; with `kind` `NovaMortar` it is not read; with `gravity` it is a blast whatever the `kind`; a bullet with `mine` ignores its
`kind`. Before, a `blast` beside a `mine` was ignored.
`repair` makes a healing shell: `{material: [lower, upper]}` keyed by the six materials of `damage` (another key stops the
load), one roll (rounded) restored to the struck section
of a ship of its own side or an ally's, never above the section's maximum; a destroyed section stays down and the core is not mended
(as the crew's repairs). On any ship it does no damage: on a hostile hull it is spent with its impact sound and effect and does
nothing else, and on a friendly one it heals and is spent the same way (no net, no burst on a hull). Elsewhere (land, islands,
rocks) it acts as its other keys say, its `damage` included. A computer captain never fires a gun whose bullet repairs, nor does an
island tower; the player fires one as any gun. A beam gun's repair bullet does no damage (a beam passes through friendly ships). A value of the wrong type stops the game at launch with an error naming the bullet.
Every rule here is the engine's own (PROVISIONAL). A mine that bursts into a blast, and a mending shot:

```json
{"Bullet_BlastMine": {"extends": "Bullet_StarMine_Med", "blast": {"radius": 40, "duration": 1}},
 "Bullet_Mend": {"extends": "Bullet_CannonBall_Light", "repair": {"Wood": [5, 10], "Reinforced": [3, 6], "Cloth": [5, 10]}}}
```

**Manual detonation (not retail).** The player may set a shell off while it flies by clicking the icon of the bank that fired it, if
its bullet has `"detonate": true` (the shell bursts where it is, as a lobbed shell landing: its impact sound and `hit_fx`, then its
`blast` or gravity well; a plain shell does no damage) or a `cluster` entry with `"manual": true` (that separation goes off at once,
and still goes off at its own `at` if the player does not). A click sets off every shell in flight that a gun of that bank of the
player's command ship fired and that still has something to set off; while the bank has one, its icon pulses (`item.detonate` in
the HUD layout) and a click on it does only that, not its usual single volley or arming; otherwise the click is the usual one. A
separation's children and an island's shells cannot be set off, and computer captains never do it. The click is an order like the
others: it reaches every machine of a network match and goes into a recording (`Detonate`). Every rule here is the engine's own
(PROVISIONAL). A Nova mortar the player bursts by hand:

```json
{"Bullet_NovaMortar_Manual": {"extends": "Bullet_NovaMortar",
  "cluster": [{"bullet": "Bullet_NovaMortar_Secondary", "count": 5, "angle": 0.1, "manual": true}]}}
```

**Mounting and buying.** A ship's `guns.<mount>` has `gun` (a key of the merged `guns.json`); `arc_deg` (the width of the firing arc
centred on the mount's heading: the engine allows the gun to fire up to half of it to either side; gun arcs are PROVISIONAL);
`bank` (`Bank00` and on, the weapon-panel slot: guns with the same bank fire together and are swapped together; with none each gun
takes the free slot nearest its place on the outline); and `pos`, `rot` (`[heading in radians, 0, 0]`) and `parent_layer`, which the
model's node supplies when left out. On the Arms screen a bank can be swapped to your gun when the gun has a `Victory Point Cost`
(without one it cannot be bought), its `Mount Type` is the same string as the stock gun's on every mount of the bank (a stock gun
whose type starts with `Non-Selectable` cannot be swapped at all; when either gun has no `Mount Type`, the two names must match once a
`_Light`, `_Med`, `_Medium` or `_Heavy` ending is dropped, PROVISIONAL) and its `Exclusion Race` is not the ship's race (`None` or
absent: any); a gun marked `Is PointDefense Gun` is never offered, and a bank of point-defence guns cannot be swapped. Computer
captains fit it only when `data/ai/weapons.json` says `{"Gun_Spark_Light": true}`; the retail guns they fit stay as they are (see
"What a mod can change").

**Beam guns (not retail).** A gun with a `beam` block charges and then holds a beam instead of firing shells:
`{"charge": s, "duration": s, "tick": s, "ramp": per s, "max_power": x, "width": units, "color": [r, g, b]}` (defaults 1.5, 3, 0.25, 0,
1, 0.4 and [0.5, 1.5, 2.0]; every key optional, `color` three numbers). It charges for `charge` seconds with a glow at its first muzzle, then holds a beam
along its barrel for `duration` seconds and reloads for `TimeBetweenBursts`. The beam burns the first enemy ship it crosses once per
`tick` with the bullet's damage table (so one tick's damage; give the bullet `lifetime` 0), times a power of 1 + `ramp` x the
seconds it has stayed on that ship (at most `max_power`); `SoundName` plays once when the charge starts, so one sound can carry
the charge and the beam. It passes through bases, rocks and scenery (PROVISIONAL). For a beam gun `MuzzleSpeed` only sets the
turret's lead (use a large value), and `EffectiveRange_Range` is where computer captains with a bow gun turn away.
A beam that is on a ship lights the hull where it bites, brighter as the power ramps up. The classic look is a core and a halo; a
render profile with a `beams` block draws the beam as light instead ("Graphics mods: the render profile", `beams`).

## UI art and fonts
UI text is vector, laid out with the retail font advances (`hud/fonts/<name>.json` holds metrics only, no glyph sheets). Slots: BlackChancery* uses `fonts/Chancery.otf`, names containing Bold use `fonts/SansBold.otf`, every other Univers/Immi face uses `fonts/Sans.otf`; a mod replaces a slot by dropping a file at that path (`content/fonts/`: Chancery = URW Z003 for the BlackChancery slots, Nimbus Sans for Univers/Immi; both URW base35 fonts, AGPL with font exception, so they ship with the code).
Every UI sprite is its own PNG, `hud/sprites/<component>/<skin>/<state>.png` (`<component>` is the retail `hud.hdt` name such as `MainBar_PanicButton`, `<skin>` is
`Navy`, `Pirate` or `Procyon`, `<state>` is `NoCursor`, `CursorOver`, `CursorDown`), without its fully transparent border and with the colour under transparent pixels
cleaned (so scaling never pulls a halo in). `hud/sprites/<component>/<skin>.json` says how big the untrimmed sprite is and how much was trimmed (`docs/data-format.md`).

### HD UI art
Layout is always in retail reference pixels. **To replace a sprite, ship `hud/sprites/<component>/<skin>/<state>.png` at any size**: the game draws the whole image
where the retail one was, and a sprite's scale is its PNG size divided by the size of its trimmed retail art, so a 2x, 4x or odd-sized replacement needs no other
file. Keep the art inside the trimmed rectangle (a pixel-exact redraw of the retail picture at N times the size); art that should reach further needs the
`<skin>.json` replaced too (`size`, `trim`; a JSON file replaces the base one whole). A state with no file of its own (`CursorOver` on most buttons) uses
`NoCursor`; to give one its own art, add the file and a matching entry under `states` in `<skin>.json`. Each sprite is replaced on its own, so a pack can redo
only the bar. Offsets and numbers stay in `hud/hud.json`; a mod that ships it replaces the whole file, so leave it alone unless the layout should move.

The main bar is one image per faction, `hud/bar/<skin>.png` with `hud/bar/<skin>.json` listing the part boxes (see `docs/data-format.md`); the importer composes
it from the sprites above (`tools/compose_bar.py`), so a pack that only redoes some part art needs no extra step beyond re-running the import. To redesign the
bar, ship both files of a skin in the mod: draw the whole bar in the PNG (any resolution; its json is in reference pixels) and give each part's `x`, `width`
and `height` where its button, gauge or ship icon sits. The part names are the sprite names of `data/hud/bar.json`; parts the game drives (the buttons' hover and
pressed art, gauge fills, the ship portrait) are placed on those boxes.

The old way, replacing a whole atlas `hud/tex/<sheet>.png` at 2x and declaring it in `hud/scales.json`, is gone: the atlases are not exported or read any more.
The front-end chrome (panels, text buttons, pull-downs, check boxes, scrollbars, sliders, slot and stat-bar frames, framed windows) is not art any more: it is drawn from
`data/hud/theme.json` (see "Front-end theme" below). Bitmap replacement applies to the pictorial sprites (portraits, ship and weapon icons, flags, the logo, the scenery backdrops,
the ornate in-game window and dialog frames) and to the battle HUD. The stretchy strips of the battle HUD (the tooltip plate, the
ship-name ribbon) are single 9-slice nodes built from `hud/tex/slice_<group>_<skin>_<state>.png`. The groups are data, `data/hud/slices.json`:

```json
{"plate": {"left": "MyPlate_Left", "center": "MyPlate_Center", "right": "MyPlate_Right",
           "states": ["NoCursor", "CursorOver"], "caps": [12, 12]}}
```

`left`, `center` and `right` are component names (the sprites under `hud/sprites/`); `center` may be left out (two pieces are butted); `states`
defaults to `["NoCursor"]`; `caps` are the reference pixels of each end that must not stretch, default the widths of `left` and `right`. The game
reads the caps from this file; `python3 -m tools.make_slices <assets dir> [slices.json [out dir]]` joins the pieces into the strip PNGs (the importer runs
it for the file in `content/`). So a mod that adds a group overlays `data/hud/slices.json` and ships the strip PNGs it names (for HD, a `hud/scales.json`
entry named like the file, e.g. `{"slice_tooltip_navy_nocursor": 2}`, merged across mods, which is the only use of `scales.json` left). Code that draws
a group asks for it by name, so a new group only changes art that already uses one of the names above, or a mod's own screens.

**Front-end theme** (`data/hud/theme.json`, shipped in `content/`): the palette and geometry of the chrome the engine draws itself instead of stretching art, currently the
gold-rimmed panels and dark list boxes of the Ships / Crew / Arms screens (the picture `menu/shipscreen.png` is no longer drawn there; `menu/gamelobby.png` is the scenery
under them). Colours are `#RRGGBB` (`panel_fill`, `box_fill`, `band_fill`, `edge`, `rim`, `rim_light`), lengths are 800x600 reference px (`rim_width`, `edge_width`,
`panel_radius`, `box_radius`, `shadow_blur`), `panel_alpha` and `shadow_alpha` are 0..1. A mod overlays the file; a key it leaves out keeps the shipped value. All values
are PROVISIONAL (measured on the retail Navy art). `button` (text buttons, drawn as pills) and `pulldown` (pull-down boxes) each name the five states `idle`,
`hover`, `pressed`, `selected` and `disabled`; a state is `{"fill": [five colours], "rim": [two colours]}` (`#RRGGBB` or `#RRGGBBAA`): the fill is a vertical gradient (top edge, lit peak, dark body, bottom
reflection, bottom edge; round buttons use the lit peak and the dark body as a sphere highlight), the rim colours are a disabled button's grey gold or a pull-down's top and bottom
glow. `rim_width` is the gold of a button's rim in reference px. Rims are tubes: a dark `rim_outline`, gold (`rim` on the sides, `rim_light` on top, a `rim_core` line down its middle), a dark
`rim_keyline` and a hard `rim_shadow` band under the bottom edge; `rim_width` at the top level is the gold of the big panels. Fills are recessed by an `inset_shadow` (`inset_size` px in
panels, `box_inset_size` in boxes) and boxes carry a soft `glow` (`glow_size` px) along their inside edge. Scrollbar and slider tracks use `track_fill` (top, bottom) and thumbs and
knobs `thumb` (left, right) for a cylinder gloss; the check-box tick is `tick` with a white core. Framed windows (map list, summary table, lobby players, Arms help box) use `window_fill` and `window_rim` (with a glow of the rim colour), `heading` is the band across a table's top and `picked` the bar behind the chosen list row; the ornate in-game menu window and dialog frame stay bitmap pictures. Check boxes use `box_fill` and `rim_light`; scrollbar and slider tracks use `box_fill` and `edge`, their thumbs, knobs and round step buttons the `button` looks, and the slot, ship-icon and stat-bar frames `box_fill`, the rim colours and `slot_radius`. The retail text-button, pull-down and scrollbar strips are no longer built or drawn.

**Front-end backdrops** (`menu/gamelobby.png`, `menu/shipscreen.png`, the `menu/frontendscreen<N>.png` scene and `menu/frontendmap.png` overlay) fill the whole
window: the 800x600 canvas that every retail screen is laid out on stays centred on top at its own scale, while the picture is scaled up until it covers its frame
and cropped about the centre (the scene and the overlay cover the band between the grid strips, which run on to the window edges). A mod ships a wider backdrop
under the same file name at any aspect ratio (2560x1080 for 21:9, say) and it fills a wide window without code; the picture shows whole, whereas the retail
files carry spare rows below their picture, which the engine leaves out (the visible height is `min(height, width x 0.75)`, for the scene `min(height, width x 394/800)`).

## Sounds and music

Sounds are Ogg Vorbis (`.ogg`; no other format is built in). The game finds a sound by **name**, not by path: the name is the file
name without extension, compared in lower case, and the file may sit anywhere under `sound/` (or, for dialogue, under
`maps/<id>/speech/`). So `"SoundName": "Weapon_Spark_Fire"` is `sound/weapons/weapon_spark_fire.ogg` (or `sound/mine/spark.ogg`
renamed to match). The index is built once at launch from the overlay. A name no file has falls back to `sound/<name>.ogg`, which
the asset loader fails to load (a message in the log); nothing plays.

- **Add a sound**: ship `sound/<folder>/<name>.ogg` with a name no retail sound has (names must be unique across the whole tree).
- **Replace a sound**: ship a file at the same path as the base one (`sound/weapons/...`), so there is still one file of that name.
  A file of the same name in a different folder makes two candidates and which one wins is not defined.
- **Where names are written**:

| Sound | Named in |
|---|---|
| a gun's shot | the gun's `SoundName` (+ `SoundVolume`, `SoundMaxDistance`); one sound per shell of a burst |
| a shell's impact | the bullet's `impact_snd` (`{material: [names]}`, one picked at random), `impact_vol`, `impact_max`; ricochets `ricochet_snd`; a flight loop `travel_snd` |
| a ship's engine | the ship's `engine_snd`: three names, for the Half, Full and Emergency orders (a ship from a model gets `Engine_Navy_*`, `Engine_Pirate_*` or `Engine_Proc_*` by race); a loop, silent at All Stop |
| ship and scenery damage | built-in pools by name: `Explosion_Heavy01`..`08` (a ship or base destroyed), `Explosion_Med01` (a section lost), `Damage_Wood01`..`05`, `Damage_Metal*`, `Damage_Sail*`, `Damage_Stone*` (storms, meteors, rocks, a death sequence), `Ship_Collision_Wood01`..`05`, `Ship_Collision_Metal*` (ships touching). Replace the files to change them. Which event uses which pool is PROVISIONAL (`docs/re/sound.md`) |
| music | the map's rules: `Play Music Track` (in every retail map's world-start rule) starts a track by name, looped unless it is a `TRANS_` sting; the battle starts no music of its own; a skirmish map without a `script.json` plays its `map.json` `music` track instead; the main menu plays `FrontEndMusic` |
| speech | `maps/<id>/speech/<file>.ogg`, named by the mission's `media.json` |
| interface sounds | by name in `sound/ui/` (`HUD_*`); replace the file |
| the helmsman's lines | `voice/<file>.ogg`, chosen by `content/voice/events.json` (a mod's own table without `thrusters_hit`, #913, gives the thrusters the `engine_hit` line); replace a file at the same path |

How loud a sound is: the player's volume sliders times the `*Volume` of the data; a positional sound plays at full volume within
25 units of the camera and falls off with distance (halving per doubling, silent past its maximum distance; PROVISIONAL, as are
the engine-loop level 0.25 and the music level). A sound with no position (interface, music) ignores distance. Use
`SoundMaxDistance` / `impact_max` (a few hundred units for a gun, thousands for a big explosion) to make a sound carry further.
To hear one quickly: the developer console's `music <track>` and `say <speech event>` (see "The developer console"), or fire the
gun with `--try-weapon <gun id>` (see "Testing a mod").

## Strings and names

`menu/strings.json` is one flat object, string id to text (`{"IDGS_MY_SHIP": "Silver's Man-o'-War"}`). A mod's file is merged into
the retail table key by key, so ship only your own ids and use a prefix no retail id has: every retail id starts with `IDGS_`
(`authoring::RETAIL_STRING_PREFIX`), and `authoring::mod_string_id("my-mod", "silver")` makes `MOD_MY_MOD_SILVER`, which names the
mod so two mods' ids do not meet. Where an id is read: a ship's
`display_name` (the name the front-end menus show: fleet and ship screens). A `display_name` with no entry, or a ship with
none, shows the folder name with `Ship_` removed and `_` made a space (`Ship_Pirate_Silver` -> `Pirate Silver`); other screens read
retail ids and show nothing for an id the table lacks. The table is read once at launch. Only the one table (the language the
import made) is used: there is no per-language switching. A name pool for open skirmish maps is `ships/<Id>/names.json`, a plain
list of strings. Mission texts (briefing, speech subtitles, end messages) live in the mission's own `media.json`, see `docs/missions.md`.

## Graphics mods: the render profile (not retail)
Graphics upgrades are mods, never engine forks. The engine (`game/src/render/`) provides building blocks; a mod switches
them on and tunes them with one file, `data/render/look.json`, and ships the shaders most of them draw with
(`shaders/sail.wesl`, `plume.wesl`, `wake.wesl`, `tracer.wesl`, `surface.wesl`, `burst.wesl`, `smoke.wesl`, `sky.wesl`,
`blackhole.wesl`, `ribbon.wesl`, `nebula.wesl`, `puff.wesl`, `volume.wesl`, `bolt.wesl`, `current.wesl`, `deckhands.wesl`, and any a `materials`
rule names; the engine ships none, and a block whose shader is missing stays off with a warning in the log). The shaders of
`mods/remaster/shaders/` are a working set to start from. A shader may import another file of the mod's own `shaders/` folder by
a relative path (`import super::noise::{hash2, noise};` takes `shaders/noise.wesl`, which the remaster's shaders share). Without `look.json` every part renders as classic, and a profile only
changes drawing, never rules. Every key is optional; an absent block leaves that feature classic. `look.json` replaces as a whole
file (it is not merged), so with two graphics mods the later one's profile is the only one, and a syntax error in it silently leaves
the classic look; `data/render/skies.json` and `nebulae.json` are the two parts a content mod can add without owning the profile.

### Player graphics options

Options > Graphics (and Esc > Options > Graphics during a battle) is the player's control of this profile. The page says "Applies from the next battle."

**Look** is Classic, or one installed mod that ships `data/render/look.json` (the bundled Remaster look, and any third-party graphics mod, with nothing extra to declare). It reads and writes the mod list (`mods.json`), the same choice as the Mods screen. Classic means every such mod is off. Picking a mod switches that one on and the other graphics mods off, so the list matches the profile that loads: with two graphics mods enabled, the later one's `look.json` is the only one. The overlay is built at launch, so a different look is drawn the next time the game starts. There is no `graphics.remaster` key. An older settings file that has one is ignored.

**Quality** is Low, Medium or High for all five groups at once, or each group on its own (the page shows Custom when they differ). It is saved under `graphics` in `settings.json`. High writes no keys, so a missing `graphics` entry leaves the loaded profile as authored. The groups are merged over that profile when a battle starts, including a restart of the same battle. They only turn cost down: a block the profile does not have is never added. With Classic the quality rows are greyed out ("Classic look: nothing to turn down."), because there is no profile to change. Restore defaults sets Classic and High.

| Row | What it does |
|---|---|
| Look | Classic, or the name of an installed mod that ships `data/render/look.json`. Writes `mods.json` only. |
| Quality | Low, Medium or High sets all five groups at once. Custom is shown when the groups differ. High writes no keys. |
| Lighting & shadows | `sun` (Medium: half the shadow distance, 2 cascades, a 1024 shadow map; Low: shadows off), `placed_lights` budget and clusters (half / quarter), `lights` entries that cast shadows (those shadows off), and at Low `sky_light` off. `ambient`, `ambient_floor` and `surfaces` stay as authored. |
| Volumes | `nebulae` rules: Medium keeps about 60% of the ray steps and at most one light step; Low uses 4 steps and no light steps. `black_holes` `volume.steps` is halved (at least 8) or set to 8. `sky.near`, when it is a list, keeps two layers at Medium and one at Low. `currents` stays as authored. |
| Particles & smoke | `smoke.soft` halved or 0; at Low `lit_smoke` off; `bursts` `count`s at 60% or 35%; `tracers.particles` and `engines.particles` halved or quartered; `wakes.planes` keeps two ribbons or one; `beams` `motes`, `arcs` and `sparks` at 60% or 35%. `fx_gain`, `shell_gain` and `hide_effects` stay as authored. |
| Crew, sails, deck life | `deckhands` `per_ship` and `per_scenery` halved or quartered, `range` and `lod_distance` at 75% or half. `sails` and `flags` stay as authored. |
| Screen effects | `camera.contact_shadows` off at Medium and Low; `camera.ssao` off at Low. Bloom, vignette and colour fringing are not touched. |

A block the profile does not have is left absent: a preset never switches a block on, and it never writes a key outside the ones above.

### Comfort options

Not retail. Options > Comfort (and Esc > Options > Comfort during a battle) sits beside Graphics. It is five toggles, each on until the player turns it off: camera shake, colour fringing, vignette, bloom, and screen flashes. The choice is saved as `comfort` in `settings.json` (`shake`, `fringe`, `vignette`, `bloom`, `flashes`). A missing key is on, and the default (every toggle on) is not written, so a file with no `comfort` object leaves the picture as authored. Restore defaults puts every toggle back on and drops `comfort` from the file.

A change applies when the next battle starts, including a restart of the battle, not on the click. After the look is parsed, each toggle that is off sets the matching fields to zero. Those fields are the engine's, so this works for every graphics mod, including a third-party one, with nothing for the mod to declare. A profile that does not have the block is unchanged (there is no field to zero). Quality groups do not write these fields.

| Toggle | Fields set to zero |
|---|---|
| Camera shake | each burst rule's `shake` (the camera jolt). A jolt already in progress is cleared. |
| Colour fringing | `camera.aberration`, `camera.aberration_pulse` |
| Vignette | `camera.vignette` |
| Bloom | `camera.bloom` (not `bloom_threshold`, saturation, or contrast) |
| Screen flashes | the sky flash strength, each sky event's strength, the same strengths on a per-sky copy, each nebula rule's `flash`, and the storm bolt's `brightness`. Colours, lengths, and a local muzzle or impact flash stay. |

With the classic look the page still shows, with the note "Classic look". The toggles are saved either way; there is no profile to change until a graphics look is loaded.

Display > Effect Detail still scales retail particle emission on its own. It is not one of these groups.

Every block that picks a rule by a retail name (effect, bullet type or material) matches the same way: `match` (and `skip`,
`plain`, `also_matches`, `hide_effects`) is one name fragment or a list of them, a name matches when it contains any of them,
letter case ignored, and the first rule that matches wins. Exceptions, compared whole: `impact_materials` keys and `fan.races`.

| Key | Effect |
|---|---|
| `camera` | HDR camera: `bloom` (intensity, default 0.15), `bloom_threshold` (only light brighter than this blooms; 0 = Bevy's natural bloom, which hazes the image), `tonemapping` (`tony_mc_mapface`, `agx`, `aces`, `blender_filmic`, `reinhard_luminance`), `saturation`, `contrast`, `exposure` (stops), `ssao` (crashes with some effects meshes, keep false; the player's MSAA option falls back to SMAA with it; anti-aliasing itself is a player option in Display Options, not part of the profile), `vignette` (corner darkening), `aberration` and `aberration_pulse` (colour fringing at rest, and added by a blast's camera jolt), `contact_shadows` (screen-space sun shadows where parts touch; adds a depth prepass) |
| `sky` | a dome over the baked sky (needs `models/sky/<sky>_cube.png` and `shaders/sky.wesl`): `near` (one layer object or an array of at most 3 layers: `distance`, `opacity` 0..1, `threshold` and `softness` of the brightness kept, `drift` the map-wide current in world units a second, game axes, `scale` noise patches across the layer (0 = the plain copy of the sky), `tint`, `source`, `haze`), sparse soft copies of the sky's gas that slide against it as the camera moves (parallax; a far and a near layer give two speeds), broken into wisps by slowly churning noise. `source` is `"sky"` (default: the gas of the baked sky) or `"clouds"`: the layer then reads the painted clouds cube `models/sky/<sky>_clouds.png` (beside `_cube.png`, same six stacked faces and direction mapping, 8-bit sRGB RGBA with straight alpha: rgb the lit cloud colour in the cube's brightness convention, alpha the coverage) instead: coverage is alpha times `opacity`, colour is rgb times `tint`, `threshold` and `softness` act on alpha (both default 0 for clouds: alpha passes unchanged), `scale` noise eats the thin edges and leaves dense cores, each layer index looks the painting up through its own turn, and the coverage of cloud layers hides the stars behind them (gas layers never do). A cloud layer on a sky with no clouds cube draws nothing. `haze` (0..1, default 0) is aerial perspective: that share of the layer's colour sinks into the backdrop in its direction (and loses contrast), so a far layer is paler than a near one. Cost per cloud layer: one cube read plus the noise reads. `base` (`flow` radians, `cycle` seconds, `breath` depth, `period` seconds, `tint`, `brightness` multiplier, default 1) also redraws the far sky at alpha 1 from two lookups that flow along noise and cross-fade, with a slow breath in the bright cores; `brightness` leaves the separate star layer and scene lights unchanged. `flash` (`color`, `strength`, `seconds`, `reach`) is how a storm's lightning (`nebula::StormFlash`) lights the gas in its direction, at half strength `reach` world units from the camera and zero at twice that distance (default 1200, 0 = no falloff); `events` (`[{match, color, strength, seconds}]`, fragments of an effect's name) warms the gas on the side of a big explosion; `shooting_star` (`every`, `brightness`) and `sheet_lightning` (`every`, `strength`, `color`) come from the shader's own clock. `skies` (`{"skybox_05": {...any of the keys above...}}`) merges per-sky accents over the defaults, by the baked cube's base name. `stars` (`brightness`, `twinkle` depth 0..1 for the bright ones, `speed` twinkles a second, `gain` decoding the 16-bit bake, 16 like the baker's) draws a separate stars cube (`models/sky/<sky>_stars.png`, baked with `--split-stars`; the stars are then left out of `_cube.png`), each star twinkling on its own phase, the brightest above 1 so they bloom; events never light the stars. Replaces the retired `sky_drift`, a rigid turn of the whole sky that read as the camera rolling |
| `sky_light`, `ambient`, `ambient_floor` | image-based light (cd/m²) computed once from a mod's cube-map sky (`models/sky/<sky>_cube.png`), the multiplier on the flat ambient light (default 1), and an optional minimum for each channel of the map's flat ambient colour (linear RGB, 0..1). Both ambient settings also apply without a baked sky |
| `sun` | `shadows`, `shadow_distance` (cascades out to this many units), `cascades` (1..4, default 4: each draws every shadow caster in its reach again, so the shadow pass costs about its share per cascade), `shadow_map` (texels across each cascade, a power of two, default 2048), `filter` (`"hardware"`: one 2x2 sample instead of the default 9-sample Gaussian), `color` (multiplies the map's sun colour), `intensity` (multiplies its strength) |
| `fx_gain`, `shell_gain` | multiply ONE/ONE effect colour and the shells' spheres, so they pass 1 and bloom |
| `lit_smoke` | blended particles (smoke, dust) take the scene's lights: explosions light their own smoke |
| `lights` | point lights on effects: `match` (fragments of the effect file name; the older key `effects` is still read) and optional `also_matches` (fragments the name must also contain one of, e.g. `Plasma` and `_Impact`; first entry that matches wins), `color`, `lumens`, `range`, `radius` (apparent source radius in world units for broader specular highlights; default 0, independent of `range`), `seconds` (quadratic fade; 0 = steady while the effect lives), `flicker` (share), `cone` (full angle in degrees: a spot light facing along the effect's forward instead of a point light shining all round; 0 = point), `offset` (units along that forward: down the shot for a muzzle or out from the surface for a hit with a known normal), `shadows` (casts shadows; a point light renders the scene six times, so use it rarely). Effect lights are otherwise not occluded: a point light on a gun also lights the deck and hull behind it |
| `placed_lights` | switches on the point lights mods place on scenery and ships (`data/lights.json`, a ship's `lights`; "Lights on scenery and ships"); `budget` is how many of those in the camera's view may be lit at once, the ones nearest the camera (default 128); `clusters` (default 0) lights the rest by cells of `cell` world units (default 30): what the budget takes from the lights of a cell goes to one stand-in light at their light-weighted centre with their summed strength, and the `clusters` cells that weigh most on screen get one, easing in and out, so a town of hundreds of lamps stays lit as the camera pans instead of lamps switching on and off at the cut. Absent: none are spawned, as classic |
| `deckhands` | crews on the decks of ships (and townsfolk on map scenery) whose model marks their places with empty nodes (`Crew_Walk_<lane>_<k>` lanes, joined in order and wherever two points are within 2.3 units; `Crew_Gun_*` places by a deck mount, facing it; `Crew_Post_*` officers and lookouts; `Crew_Work_*` a figure working on the spot, loading or hauling by turns and now and then carrying a load to the nearest other work place; `Crew_Climb_<shroud>_a`/`_b` the foot and top of a shroud; `Crew_Count_<n>` the figures the model wants in all; `Crew_Race_<race>` on map scenery, the race whose outfits its townsfolk wear (`Pirate` for a pirate port; without it `Civilian`; ignored on a ship, whose crew wears its class's race); the node's heading is the way the figure faces). The figures and their moves come from the mod's `data/render/deckhand.json` (bake format version 2, written by the expansion's `tools/build_deckhand.py`), `deckhand.bin` (a bone-transform texture: a quaternion and a translation per bone per frame, so a second figure on the same skeleton adds no texture and any figure can play any clip) and `deckhand_mesh.bin` (each figure's rest-pose mesh, one per level of detail: position, normal, bone and colour slot per vertex); the GPU poses every vertex, one material serves all figures and `shaders/deckhands.wesl` shades them. The header lists `rigs` (a skeleton: bone count and its first texel column), `figures` (a name, a rig, bounds, and its meshes by level of detail, the first full and the last the far one: the baker makes it from one box per bone), `parts` (the eight colour slots: `skin`, `coat`, `trousers`, `shoes`, `hat`, `trim`, `metal`, `hair`) and `clips`, found by name: `idle`, `walk`, `run`, `haul`, `load`, `climb`, `cheer`, `fall` are required, `talk` and `carry` optional (they play `idle` and `walk` when missing), at most 16 clips in all. Gun crews load while their mount reloads, the rest wander (running for 10 s after a gun fires; walking to the right of their lane and stopping a little short of their walk point at a random spot; a wanderer that stops by another idle one turns to it and talks), riggers climb the shrouds when the sails fold or open, figures fall as the hull's core HP drops (30% stay to the end), sink away a second before they are removed, and the player's side cheers a victory. How many a ship carries grows with its deck (the collision box's length times beam, `(area / 16.5)^1.52`: 1-2 on a fishing boat, about 7 on a cutter, 19 on a frigate, 40 on a Man-o'-War, `per_ship` on a first rate; gun places, posts and work places are always manned, a ship with shrouds keeps one wanderer per shroud to go aloft, the rest wander) unless its model has a `Crew_Count_<n>`. Scenery figures wear the `Civilian` outfits, one wanders per three walk points (or `Crew_Count_<n>` in all; at most `per_scenery`), and they only wander, stand, work and cheer. `per_ship` (most figures on a ship, a ceiling; default 60), `per_scenery` (most on one piece of scenery; default 150), `range` (camera distance beyond which they are not drawn, default 160; a crew further than that and a 30 unit fade is not simulated either), `lod_distance` (camera distance beyond which a figure wears its far mesh, with a 10% margin either way; default 45), `outfits` (`race`, `officer` for the posts, `figure` the figure that wears it, by the bake's name, the first when absent, and the colour slots `skin`, `coat`, `trousers`, `shoes`, `hat`, `trim`, `metal`, `hair` as linear RGB; at most 32). Each figure is drawn between 94% and 106% of the baked height (1.0 is about a metre and three quarters). No shadows. PROVISIONAL: a prototype; the lane offsets, stopping spots, chat and sink times and the LOD distance are eyeballed |
| `sails` | glTF materials whose name contains one of `match` (default `["sail"]`) get `shaders/sail.wesl`: `glow` RGB (0 for names in `plain`), `speed`, `cells` (pattern cells across the sail), `params` (four numbers for the shader, also settable one by one as `line`, `wave`, `steady`, `fill`), `backlit`, `transmission`, `opaque` (solid, casts shadows), `billow` (bellies out between its edges, more with speed), `furl` (share of each sail's height folded up to its top edge, the yard, over 1.5 s while its ship is ordered to All Stop; 0 = never). A cut sail (`billow` or `furl` above 0) keeps the welded shading normal across adjacent triangles of one layer, with the front and back layers facing opposite ways; the billow and the pleats still tilt that normal. Shared edges of a layer are cut alike and move as one, so a crease does not open into a gap; the outline and the hub stay. `fan` (`races` (default `["navy"]`) and `match` (material name fragments): those sails fold like a hand fan instead. A fan is a half disc of wedges meeting at a hub (found where many triangles meet; pieces under 40 vertices, the jibs, keep the roller fold). It shuts by the `furl` share (0.9: a slim bundle, since a fan shut all the way has no width): a main sail (middle rib pointing up) swings in from both sides and up onto its mast, every rib keeping its length, and its hub slides off the yard onto the mast, so the folded sail lies against it. The mast is the most upright long spar on the ship's centre line beside the fans, found in the other parts of the sail's model node. A fan under the hull folds down along the same line, and a side sail closes flat to a level line. The cloth between the ribs pleats out of the sail's plane as it shuts (`pleats` ribs, `depth` a share of the sail's size). Needs `furl`. Not retail: `colors` is a glow colour per ship race (a race with no entry keeps `glow`); `glow_strength` (default 0) replaces the bolt pattern with a thin additive line on the honeycomb's edge, brighter as a crest passes and gone between crests, a gathered sail keeping a twentieth of it; `glow_vary` (default 0) is how far each sail's strength may differ, as a share; `line_width` is how far into a cell that line reaches. Beside a `params` array, `wave` is the cells from one crest to the next (without that array `wave` stays the number above, and the crest spacing stays the shader's 5)) |
| `black_holes` | a disc of the hole's pull radius in its plane, drawn with `shaders/blackhole.wesl` (without `replace` over the retail ribbons, which become the infalling streams). Every size is a share of the pull radius, so all three hole sizes scale: `horizon` (default 0.25, exactly `Pull::core()`'s share: the black area is the kill zone), `ring` (thickness of the bright ring on the horizon's edge, never thinner than a pixel and a half), `lensing` (how hard the sky is bent toward the centre, 1 = a radian at the core's edge; drawn by the `sky` dome, which bends the far sky, its gas layers and its stars around each hole and blacks out a round shadow just past the core, always behind the ships; without the dome nothing bends), `disc` (`color` the cooler outer colour, `inner` and `outer` radii, `spin` turns a second clockwise seen from above like the pull, `brightness` past 1 to bloom), `replace` (default false: hide the retail glow, beam and particle layers, `BlackHoleRibbons_*`, so only the profile draws the hole, and draw the hole's own vortex strips, the retail geometry whose spiral motion stays, as thin, hot, streaking threads with `shaders/ribbon.wesl`: bright toward the core, cooling and fading outward, gone at the kill core; `ribbons` scales their brightness and `ribbon_color` sets their cooler colour (default `[1, 0.38, 0.12]`). The hole keeps pulling and its trail sim keeps running, only the drawing changes), `glow` (warm halo), `drop` (how far under the hole's plane the disc lies, so hulls draw over it), `funnel` (`depth` a share of the radius, default 0 = the flat disc; `throat` share, default 0.06; `rim` the outer water's colour): with a depth the hole is drawn as a whirlpool, a funnel sinking under the plane the ships sail (a 1 / r gravity well: nearly flat at the pull radius, plunging toward the core), its water (gas of the baked noise the clouds are made of, looked up along log spirals so its wisps wind into the core as arms: thin and torn at the rim, a closed glowing sheet toward the lip) swirling clockwise from faint violet at the rim through pink and orange to a bright gold lip at the kill core, past which the throat falls into black; the hole's vortex strips sink along it into the throat, and the bent sky and the round shadow are centred at the bottom of the throat and shrink to the throat's size, so the plane itself never bends. The disc is thin and crisp: a hard hot white-gold inner edge cooling to orange and red, fine log-spiral arms, a sharp photon ring on the horizon, Doppler-brighter on the side moving toward the camera (the lensed far side of the disc arching over the shadow is not drawn). It only adds light (its alpha blacks out the core alone), flashes for a second when the hole swallows a ship, and changes nothing about the pull |
| `nebulae` | nebula clouds and solar storms (the retail additive shell stays as the envelope: its texture, shifting vertices, colour loop and edge fade) get `shaders/nebula.wesl`, which also marches a short ray through the cloud's ellipsoid and adds churning, domain-warped gas to it: `bolt` (`{color, core, max_length, width, glow, brightness, seconds, segments, jitter, branches, arcs}`, draws each storm bolt itself, with `shaders/bolt.wesl`: the storm-wide random segment `nebula::StormFlash` now carries (`from`, `to`, `hit`; a bolt that finds no ship is announced too, PROVISIONAL, dimmer, and silent) as a jagged, branching camera-facing ribbon, a white-hot thread of `width` world units in a glow `glow` times as wide, `brightness` past 1 to bloom, flickering out over `seconds`; `max_length` caps the visible span in world units, centred on a miss or ending at the ship on a hit (0 = full segment, the default); the volume is lit along the displayed segment; `arcs` (`{rate, length, reach, width, brightness, seconds, branches, max}`, optional, absent or `rate` 0 draws none: small arcs crackling inside each solar storm between the big bolts. `rate` is new arcs a second for each storm, `length` the arc as a share of the cloud's radius, `reach` how far from the centre an arc may start, a share of the radius, so it stays in the gas, `width` and `brightness` shares of the bolt's, applied once (an arc holds that brightness and fades in the last third of `seconds`, so a short one is not already dim), `seconds` how long one lasts, `branches` side branches 0..3, `max` the most alive at once over all storms. They use the same ribbon as the bolts and never flash the sky, play a sound or light the gas)), `replace` (block or per rule, default false: hide the retail shell, and for a `SolarStorm` rule (with `bolt` present) the retail `Lightning` sprite, so only the profile draws the cloud; the cloud sim, storm timers, damage and sounds are untouched), `rules` (`[{match, replace, absorption, dust, max_opacity, light_steps, sun, density, steps, scale, churn, color_low, color_high, shell, inside, flash, flash_reach, rim, wisps, detail, fine_scale, filament_color, filament_width, filament_flicker}]`, a fragment of the cloud's effect name (`Nebula`, `SolarStorm`), first match wins; `density` strength, the dense cores past 1 bloom; `steps` 4..64; `scale` noise patches across the cloud; `churn` noise units a second; `color_low`/`color_high` thin and dense gas; `shell` share of the retail shell kept; `inside` share of the gas drawn when the camera is inside the cloud, where the far wall marches from the camera; `flash` and `flash_reach` (share of the radius) how a bolt of storm lightning, `nebula::StormFlash`, lights the gas around it from inside for 0.3 s; the flash fades as the camera moves away from the displayed bolt, from full brightness at `flash_reach` times the cloud radius to zero at three times that distance). Without `replace` the gas only adds light (ONE/ONE), so it can never hide a ship, and a cloud no rule matches keeps its retail material. With `replace` the cloud is a volume (`shaders/volume.wesl`, needs the camera's depth prepass, which the profile turns on): the cloud's proxy box is drawn on its back faces (so also from inside) and its ray march keeps emission and absorption, composited premultiplied, ending at the scene's depth so a ship or island inside the gas is only veiled by the gas in front of it. `absorption` is the optical depth across a radius at full density, `dust` the strength of dark lanes (extinction without light), `max_opacity` the most one cloud covers (0.6; 60 % of that where the ray ends on a hull), `light_steps` (0..3) steps toward the sun for the self-shadow, `sun` the sun's strength on the gas; `core_glow` (0..12, default 0) adds HDR light only inside dense pockets without raising the opacity cap. Dust still absorbs it, and it is reduced inside the cloud and in front of ships and islands. `density` is then the baseline emission, `color_low`/`color_high` the thin and dense gas, tinted by the retail colour loop; `inside` scales the gas with the camera inside. `color_alt` and `variation` (0..1) let the gas drift into a second hue in large patches, so a cloud is not one flat colour. For a solar storm, `swirl` (turns a second near the centre, slower outward; two phases are blended so the gas never winds up) wheels the gas round the centre like a cyclone, `filaments` is the brightness of hot plasma seams along the edges of the billows, and `flicker` of lightning flickering deep inside it a few times a second, so it reads as a storm, not a quiet cloud. `rim` (0.05..0.95, default 0.5) is the share of the radius where the gas starts to thin toward its edge (lower is a longer, softer fade; 0.5 is the fade the shader used to hardcode). `wisps` (0..1, default 0) is how much the noise eats that rim into streamers: it only removes gas, so the cloud never draws past its ellipsoid. `detail` (0..1, default 0) adds a finer octave of the same noise to the density, grain in the billows, and `fine_scale` (1..8, default 2.6) is how much finer that octave is than `scale`; the filaments read that same sample, so the two cost one extra noise read together, and the sun's self-shadow skips it. `filament_color` (default the dense gas tinted warm, as before) is added on the core of that warm seam only: it does not replace the plasma or `color_low`, `color_high` or `color_alt`. `filament_width` (2..24, default 7, higher is thinner) how thin the seams are, and `filament_flicker` (0..1, default 0) how much they pulse in brightness a few times a second, each patch of the noise on its own phase (the pulse stays on the patch; it does not travel across the cloud). `fill` (0..0.5, default 0) is how much gas the heart of a cloud always holds whatever the noise says there (added to the noise at the centre, fading to nothing at the rim, and the dust keeps out of that heart; with the camera inside the cloud less of it is drawn, so a ship in the heart stays readable): without it the noise leaves holes in a cloud, and each cloud looks up its own part of the noise so they are not copies of each other. The shell's breathing (`Cloud::breath()`) sets the ellipsoid, the mission's fadeout distance fades it. The noise is baked once at startup into a 64³ tiling texture |
| `currents` | the two scrolling strips of an Etherium current (retail mesh, UVs and scroll kept: u across, v along the path from its first point to its last, which is the way the force pushes) get `shaders/current.wesl`: a river of glowing gas in the manner of the `nebulae` volumes and made of the same baked noise, its wisps drawn out along the flow and running downstream in a few layers at different heights (so the river has depth), soft edges, slow pulses that run down the current so its direction reads at a glance, a few glints riding downstream faster than the gas, and dense gas past 1 that blooms: `brightness`, `streaks` (wisps across the strip), `sparkle` (the glints), `core` (extra light in dense gas), `texture` (share of the retail texture kept), `color` (thin gas), `color_high` (dense gas; default `color` half way to white), `fill` (0..0.5, default 0.1: gas the middle of the current always holds whatever the noise says, so the river never breaks), `pulse`. The strip is drawn from a denser copy of the retail mesh (same footprint, UVs and flow) that rolls in swells running downstream, only up and down, its crests catching the sun (engine choices, no retail current rolls): `wave_height` (crest above the mean in world units, default 6; 0 = flat), `wave_length` (between the main swell's crests, default 110), `wave_speed` (units a second downstream, default 18), `crest` (how much the slopes facing the sun brighten and the far ones dim, default 0.8). Added light only (ONE/ONE) |
| `hide_effects` | fragments of retail effect file names (`["Explosion_", "MeteorStorm"]`): those effects are not drawn, so a mod can draw its own instead of stacking on the retail look. Drawing only: the effect keeps running (particles, timers, lights, sounds, and whatever the `lights` and `bursts` blocks hang on it through `fx::EffectStarted`). `black_holes.replace` and a replacing `SolarStorm` rule hide their own effects without it |
| `flags` | `flag::Cloth`: `flutter` (ripples across the flag), `lit`, `wind` (follows the ship's speed) |
| `engines` | a plume per jet (an exhaust whose effect name contains `effects`, default `Engine`; Procyon funnels are `SmokeStack_Smoke`) drawn with `shaders/plume.wesl`: `layers` (`[{width, length, inner}]`, shares of `width`/`length`, which are shares of the ship's length), `brightness`, `core` and per-race `colors` (`default` otherwise), `particles` (share of the retail flame sprites kept, jets only) |
| `wakes` | the retail wake drawn as one ribbon per `planes` tilt (degrees, default `[0, 60, -60]`; `[0]` = the retail ribbon) with `shaders/wake.wesl`: `height` (squashes tilted ribbons), `brightness`, `hot`, `core`; the faction tint comes from `data/fx/wake_tint.json` |
| `tracers` | a streak of light behind every shell in flight and a glowing head, facing the camera, drawn with `shaders/tracer.wesl`; the streak shrinks into the shell's last point once it is gone: `bullets` (`[{match, color, width, seconds, head, stretch, smoke}]`; `stretch` draws the head longer along the flight, `smoke` (`{color, width, widen, seconds, rise}`) is a ribbon of smoke the shell leaves hanging in the world along its path: `width` at the shell, `widen` times wider at its oldest end, lasting `seconds`, drifting up `rise` units per second; it needs the `bursts` block for its material; first whose `match` (a name or a list of names) is in the bullet type's name wins, unset keys from `default`; width and head 0 = none), `core`, `brightness`, `particles` (share of the retail flight effects' particles kept) |
| `beams` | beam guns (the `beam` block of a gun, "A new weapon" above) drawn as light on camera-facing quads with `shaders/beam.wesl` instead of the classic cylinders: while charging, a flare swelling at the muzzle, rings closing on it, motes spiralling in and arcs crackling, all quickening as the charge fills; while firing, a ribbon along the beam (a white-hot thread in a sheath of the gun's `beam.color`, heat streaming out along it, two strands winding round it) that flares wide for an instant as it lights, with a flare and arcs at the muzzle and, where it is on a ship, a flare, arcs and a spray of sparks at the hull; the beam fattens and whitens as its damage ramps up: `core` (the thread's colour), `brightness`, `glow` (the ribbon's width in beam widths, default 6), `motes` (18), `arcs` (4), `sparks` (14). The muzzle and impact lights are classic's and stay |
| `surfaces` | textured, lit, non-blended glTF materials (not sails) get `shaders/surface.wesl`, which derives relief from the colour texture while drawing, or reads it from the material's baked surface map when an enabled mod has one (see "Baked surfaces" below): `rules` (`[{match: [...], roughness, metallic, reflectance, bump, cavity, gloss}]` against the material name, first match wins, unset keys from `default`), `skip` (names left retail), `rim` and `rim_strength` (light along the silhouettes). Order matters: the first match wins, so put the specific rule first (the remaster mod lists precious metals, then names that say metal outright so `metal` beats `bow` or `hull`, then wood so `deck` beats `engine`, then metal, rock, and the loose wood words `box`, `crate`, `rail` after rock so `crater` is rock). `python -m tools.list_materials` lists every material of your import by the rule that wins (local use only) A cloaking ship's meshes (and sails) wear their retail material while faded |
| `smoke` | the smoke of every effect, retail or a mod's, drawn as soft, lit, curling puffs with `shaders/puff.wesl`: particles drawn alpha-blended with a texture whose name matches `match` (default `["smoke", "puff"]`: `ThickSmoke.tga`, `SChunkSmoke.tga`, a mod's `ferrum_puff_a.png`) keep their retail motion, size, colour and fade, and only their material changes, so nothing is added to simulate or draw (one shader per smoke texture). `edge` (0..1, default 0.5: how much of the puff's edge noise eats, more as it ages, differently per particle), `light` (0..1, default 0.8: how much the sun and the sky shade it as a ball; 0 = the flat retail colour), `soft` (world units, default 2: the puff fades over this distance where it meets a hull or an island instead of a straight cut; turns on the depth prepass; 0 = off), `curl` (noise units a second, default 0.15). Additive (ONE/ONE) smoke such as `Island_Smoke` and multiplied particles stay retail. The shader reads `uv_b`: x the particle's seed (0..1), y its age as a share of its life |
| `materials` | the generic block for any other kind of restyled material: `rules` (`[{match: [...], shader, params, params2, roughness, metallic, reflectance, opaque, shadows}]`): a glTF material whose name contains one of `match` (not listed in `skip`; first rule wins; any retail material, textured or not, not sails or surfaces, which a rule claims first) gets the rule's `shader` (a path in the mod, e.g. `shaders/hull.wesl`; a rule whose file is missing stays off with a warning). `params` and `params2` are four numbers each for the shader (missing ones 0); `roughness`, `metallic` and `reflectance` override the retail StandardMaterial's (unset = retail); `opaque` makes it solid; `shadows` (default true) lets it cast shadows. One material per retail material, rule and ship, so a ship's meshes still batch. A cloaking ship's meshes wear their retail material while faded |
| `bursts` | particles thrown when a retail effect starts whose name contains a rule's `match` (`effects`, first match wins): parts `flash`, `sparks`, `embers`, `fireball`, `ring` (flat shockwave), `smoke`, `splinters`, `fibers`, each `{count, color, size, seconds, speed, spread (degrees about the effect's forward; a muzzle's is its shot's), drag, rise}`; `every` (seconds between throws while the effect emits at full rate, e.g. fires and funnel smoke; a weaker emission rate (a dying fire, a funnel at low speed) throws more sparsely, down to a fifth as often), `flame` (`{width, height, brightness}`; width and height in world units): replaces the retail drawing with a continuous, animated flame anchored to the effect, scales with its emission rate, raises the rule's smoke origin above the base, and extinguishes the flame and its light when emission stops. Omit `flame` to keep the retail drawing. `shake` (camera jolt). `scorch` (a part: glow where a shell scars a hull), `motes` (a part: `count` specks of dust within `speed` units of the camera). Glows draw with `shaders/burst.wesl`; smoke, splinters and fibers use the alpha-blended `shaders/smoke.wesl` batch. For an effect rule with `surface_debris: true`, `impact_materials` (`[{match: ["Wood", "Reinforced"], splinters: {...}, smoke: {...}}, …]`) replaces just the rule's sparks, embers, smoke, splinters and fibers when a shell supplies a matching ship/base section material. Matching is case-insensitive and exact on the combat material key (`Wood`, `Reinforced`, `Iron`, `Cloth`, etc.); first match wins. A match also hides the retail impact sprite rather than layering it over the profile's flash. The rule's flash and other non-debris parts stay; impacts with no matching material keep the original effect and rule |

### HD skies (`tools/bake_sky.py`)
`python -m tools.bake_sky [--size 2048] [--jobs N] [--split-stars] [skybox_07 ...]` rebakes each imported battle sky as a high-resolution cube map
(`models/sky/<sky>_cube.png`) into the local mod `<user data dir>/mods/hd-skies`, which is then switched on in the Mods screen.
The result is derived from the player's own game copy, so it is made on their machine and never committed or shipped. Without it
the game draws the retail sky sphere. Needs NumPy and Pillow, or nothing in the release download: there the baker runs inside
the frozen importer (`openprocyon-import --bake-skies [the same options]`), and the Mods screen's "Bake HD skies" button (on the
HD skies and Remaster look panels) runs it with the default options (plus `--split-stars` while the Remaster look is on), shows its `[n/total] ... (p%)` progress and switches the
mod on when it is done. Each PNG is written beside its target and renamed over it, and `mod.json` comes last, so a stopped bake
leaves no cut-off files and no half-made mod in the list. The `sky` block (above) adds a layer of gas in front of it; with `--split-stars` the baker makes the sky in layers, like Shakedown's own: `<sky>_cube.png` is then the calm backdrop alone, the filamented gas is a painted clouds cube (`<sky>_clouds.png`, alpha = density) and the stars their own 16-bit cube (`<sky>_stars.png`), with `data/render/skies.json` showing the clouds as two parallax layers (a profile without a `sky` block shows only the backdrop).

### Baked surfaces (`tools/bake_surfaces.py`)
`python -m tools.bake_surfaces` (release download: `openprocyon-import --bake-surfaces`) bakes a surface map for every textured
retail material into the local mod `<user data dir>/mods/baked-surfaces` (switch it on in the Mods screen like any mod): `textures/surface/<material name without .tga, lowercase>.png`,
linear RGBA at the texture's size: R and G the height slope along u and v (per texel, times 3, 0.5 = flat), B crevice depth, A
height (the texture's luma). The relief is filtered and taken at several scales, which the shader cannot afford per pixel, and
the shader samples one map instead of five colour texels. Roughness and metal stay per material in the `surfaces` rules, and
`bump`, `cavity` and `gloss` scale the map as they scale the derived relief. Like the HD skies the maps are derived from the
player's copy, so they are made on their machine and never committed or shipped; a material without a map keeps the derived relief.

### Effect events
The blocks that decorate retail effects (`lights`, `bursts`, and `tracers` for thinning flight effects) learn that one started
from a single message, `fx::EffectStarted`, not by watching components appear. It is presentation input only: the simulation
never reads it, and existing messages (`Hit`, `Destroyed`, `Scar`, `Shoot`, `Detonate`) are unchanged. `fx::spawn` queues it as a
command, so it is written on the tick that starts the effect and read in `Update` (messages are retained across frames without a
tick; see [development.md](development.md) "Battle clock").

| Field | Meaning |
|---|---|
| `entity` | the effect (it may already be gone by the time a short one is read) |
| `effect` | the effect's `FxLib` index, as `Fx::effect()` |
| `at` | world position it starts at |
| `forward` | the effect node's own forward, except: a muzzle flash gets its shot's direction (`combat/gunnery.rs`), an impact the surface normal where the hit found one (`combat/shells.rs` `hit_fx`: ships and bases; rocks, dragons and the ground keep the node's, which faces back along the flight) |
| `shell` | the shell a muzzle flash fires, or the one a flight effect rides on (that effect is the shell's child) |
| `host` | the ship or base an impact struck |

A caller that knows more than the pose uses `fx::spawn_with(…, fx::Origin { forward, shell, host })`; everything else calls
`fx::spawn` and sends the node's forward. A new block that needs "a shell hit a hull at X with normal N" reads this message
instead of adding another query.

### Shaders
The shaders are fragment shaders in Bevy's WESL. Each gets the mesh's `VertexOutput` (world position and normal,
UV, vertex colour) and one uniform at `@group(constants::MATERIAL_BIND_GROUP) @binding(100)`, whose layout is a Rust
struct the engine fills; the field order and types must match. A replacement keeps the uniform and may use its fields as it
likes.

Every one of these materials except the surfaces' also binds the frame data at `@binding(99)`, a storage buffer the engine writes once a frame
(`game/src/render/frame.rs`): a shader reads it after `import openprocyon::render::frame::frame;` (the module ships inside the
engine, `game/src/render/frame.wesl`, which documents the fields). It holds `clock` (real seconds never wrapped, battle seconds,
both frame deltas), `sun` (the direction the sunlight travels, illuminance in 10000 lux) and `sun_color` (w: the flat ambient
light), `camera` (the battle camera's position), the storm's last bolt (`bolt_at`, w the real seconds since it; `bolt_from`, w 1
when it struck a ship; `bolt_to`; both ends are of the displayed segment) and the black holes (`holes_info`: count and the profile's lensing; `holes[4]`: where the sky
bends round each, w its shadow's radius; `hole_reach[4]`: pull radius, kill core). Use it instead of adding a clock, the sun or
the camera to a block's uniform: a material whose uniform holds none of them is never written again after it is made.

| Shader | Drawn as | Uniform (`game/src/render/`) | Engine-provided values |
|---|---|---|---|
| `sail.wesl` | the sail's StandardMaterial extended: call `pbr_input_from_standard_material` and `apply_pbr_lighting`, then add light | `SailGlowUniform` in `sails.rs`: `color`, `params`, `sun` (w `backlit`), `energy` (Not retail: x `line_width`, y cells from one energy crest to the next, z `furl`, w 1 when that line replaces the bolts), the same for every sail of a texture and one glow colour; the sail's own numbers are at its row, `mesh_functions::get_tag(in.instance_index)`: `@binding(102)` the sail state, `array<vec4<f32>>` with a row for every sail (x the ship's smoothed speed share, y the sail's clock), and `@binding(103)` the sail table, two rows a sail (`2 row`: x its phase, w its energy strength, 0 unless `glow_strength` is set; `2 row + 1`: xy pattern cells per UV unit) | a per-sail phase, pattern cells per UV unit, and in the sail state the speed share and clock; the sun's direction is the frame data's. Sails of one retail texture and one glow colour share one material and are told apart by their row (their `MeshTag`), so they draw as one batch in every pass, the shadow cascades included; what moves is in the shared sail state, so the material never changes after it is made. The engine ships the sail's vertex stages itself (`game/src/render/sail_vertex.wesl`, `sail_prepass.wesl`, `sail_fold.wesl`): they belly and fold the cut mesh on the GPU from the fold data the mesh carries (eight `vec4` vertex attributes at shader locations 8 to 15). A cut sail (`billow` or `furl` on) keeps the welded shading normal across a layer (the back layer facing the other way) and cuts shared edges alike. It also has `uv_b` (guard with `@if(VERTEX_UVS_B)`): x 0 where its light gathers (a fan's hub, else the sail's bottom edge) .. 1 at the rim or top, y 0..1 across (a fan's span, else the sail's width) |
| `plume.wesl` | additive (ONE/ONE: write unpremultiplied light, alpha ignored) on a unit cone, u around, v from nozzle (0) to tail (1); depth-tested, never written | `PlumeUniform` in `trails.rs`: `core`, `edge` (w = 1 on the inner layer), `params` (brightness, thrust, world length, seed) | thrust and the cone's world length at that thrust, without its flicker (both written only when the thrust moves), seed; the clock is the frame data's |
| `wake.wesl` | additive on each ribbon, u across, v along (newest at the ship), vertex colour = retail fade; depth-tested, never written | `WakeUniform` in `trails.rs`: `tint`, `hot`, `params` (length, unused, core) | the ribbon's length (written only when it changes); the clock is the frame data's |
| `tracer.wesl` | additive on one mesh holding every tracer: streaks with u 0..1 across and v the point's age over `seconds` (0 at the shell), heads as quads stretched along the flight with u 2..3 along it (3 at the front) and v 0..1 across; vertex colour rgb = the bullet's colour, a = what is left of a gone shell's streak; both carry the shell's seed (0..63, the same all its flight) in uv.y = seed * 2 + v | `TracerUniform` in `tracers.rs`: `core` (a = brightness), `params` (unused) | none: the clock is the frame data's |
| `beam.wesl` | additive on one mesh holding every beam gun's quads, five kinds told apart by the whole part of u / 2 (u = 2 x kind + 0..1): 0 the beam (u across, v the distance from the muzzle in beam widths), 1 a flare, 2 a ring, 3 a mote or spark (u and v 0..1 over the quad), 4 an arc (u across, v 0..1 along); vertex colour rgb = the gun's `beam.color`, a = how bright the quad is now | `BeamUniform` in `beams.rs`: `core` (a = brightness), `params` (x = the thread's share of the ribbon's half width) | none: the clock is the frame data's |
| `surface.wesl` | the retail StandardMaterial extended (roughness, metallic, reflectance already set from the rule): call `pbr_input_from_standard_material`, change `N`, colour and roughness, then `apply_pbr_lighting`; read `base_color_texture` for relief, or the baked map | `SurfaceUniform` in `surfaces.rs`: `params` (bump, cavity, gloss, 1 when baked), `rim` (colour, strength), and the baked surface map with its sampler. The material is bindless like the StandardMaterial it extends, so all surfaces draw as one batch: the shader reads its row through the mesh's material slot (index table at `@binding(100)`: uniform, map, sampler; uniforms as one array at `@binding(101)`; textures and samplers from Bevy's `bindless_textures_2d` and `bindless_samplers_filtering`, the colour texture included), and under `@if(!BINDLESS)` (hardware without bindless) from plain bindings 50, 51 and 52. Start from the remaster mod's `surface.wesl`, which has both. No frame data | none |
| `burst.wesl` | additive on one mesh of every glowing particle: uv.x = kind × 4 + u, uv.y = seed × 2 + v (u, v 0..1 across the quad; kinds 0 flash, 1 spark (u tail to head), 2 ember, 3 fireball, 4 ring (flat), 5 scorch, 6 dust, 8 anchored flame (v base to tip)); vertex colour rgb = colour (flame: brightness), a = age share of its life (dust: its fade; flame: unused) | `BurstUniform` in `bursts.rs`: `params` (unused) | none: the clock is the frame data's |
| `smoke.wesl` | alpha-blended quads sorted far to near, same vertex layout (kind 7 puffs, 9 splinters, 10 fibers; u runs along the long axis of a fragment), and the shells' smoke ribbons in a mesh of their own (kind 11; u 0..1 across the strip, colour a the point's age as a share of its life) | `SmokeUniform` in `bursts.rs`: `shade` (ambient colour) | the ambient light; the sun, its colour and the clock are the frame data's |
| `sky.wesl` | premultiplied-blended on an inverted unit sphere around the camera (behind the world by depth test), the baked sky cube bound at 101 (sampler 102), the stars cube at 103 (sampler 104; black when the sky has none), the painted clouds cube at 107 (sampler 108; none when the sky has none, and its cloud layers are then given opacity 0) and the baked tiling noise volume at 105 (sampler 106; `volnoise.rs`, the same one `volume.wesl` reads) | `SkyUniform` in `sky.rs`: `stars` (brightness, twinkle, speed, gain), `info` (layer count, base on), `base`, `base_tint`, `flash` (rgb colour times strength, w seconds) and `flash_reach` (x), `warm` and `warm_dir` (an explosion's colour times what is left, and its direction from the camera; written only while one fades), `shoot`, `sheet`, `sheet_color`, `layers[3]` (`a` opacity, threshold, softness, distance; `b` noise scale and tint; `c` the current; `d` x 1 for a clouds layer, y haze) | the camera position (`view`); the clock, the bolt the flash comes from and the black holes are the frame data's |
| `blackhole.wesl` | premultiplied-blended on one flat circle per hole, or the whirlpool's funnel with `funnel.depth` (depth-tested, never written); the baked noise volume at binding 101 and its sampler at 102 (`volnoise.rs`: r gas, g warp) | `HoleUniform` in `holes.rs`: `centre` (xyz, w the pull radius), `shape` (horizon, core, ring thickness; world units), `disc` (inner, outer, spin, brightness), `color`, `params` (swallow flash, glow), `funnel` (depth, throat radius, drop; world units), `rim` (rgb) | the camera position (`view`); the clock is the frame data's |
| `nebula.wesl` | additive (ONE/ONE: write unpremultiplied light) on the cloud's retail shell, vertex colour = the retail colour loop times the edge fade | `NebulaUniform` in `nebulae.rs`: `centre` (xyz, w the radius), `axes` (the ellipsoid's half-size as shares of the radius, w steps), `look` (density, scale, churn, shell), `low` (rgb, w the share drawn with the camera inside), `high` (rgb, w a bolt's brightness), `flash` (xyz where the last bolt struck, w how much of its light is left), `params` (unused: the clock is the frame data's; a bolt's reach) | the camera position (`view`); written only when it changes (the clock is the frame data's) |
| `volume.wesl` | premultiplied over the scene on a back-face proxy box with no depth test (it ends its own rays at the depth prepass), for a `nebulae` rule with `replace` | `VolumeUniform` in `nebulae.rs`: `centre` (xyz, w the radius), `axes` (half-size shares with the breath applied, w steps), `look` (emission, noise scale, churn, absorption), `low` (rgb thin gas, w `max_opacity`), `high` (rgb dense gas, w dust), `tint` (rgb the retail colour loop, w light steps), `sun` (xyz toward the sun, w strength), `sun_color` (rgb, w the share kept inside), `flash`, `flash_to` (xyz the bolt's other end, w `fill`), `params` (the cloud's own place in the noise, 0..1, fixed for its life; a bolt's reach and brightness, fade; the clock is the frame data's), `storm` (swirl, filaments, flicker, variation), `alt` (rgb the second hue, w core glow); the baked noise volume at binding 101 and its sampler at 102 (`volnoise.rs`: r gas, g warp, b dust) | the camera position and depth prepass |
| `bolt.wesl` | additive (ONE/ONE: write unpremultiplied light) on the camera-facing bolt ribbon, u across, vertex colour rgb the glow and a how bright the bolt is now | `BoltUniform` in `bolts.rs`: `core` (rgb the thread, w brightness), `params` (x the thread's share of the ribbon) | |
| `ribbon.wesl` | additive (ONE/ONE) on the black hole's own vortex strips (blackhole.rs), for `black_holes.replace`; vertex colour a the trail's fade, u across, v along | `RibbonUniform` in `holes.rs`: `centre` (xyz, w the pull radius), `shape` (x the kill core, y brightness, z the funnel's depth, w its throat; world units), `color` (rgb the cooler colour); also the vertex stage, which sinks the strips along the funnel | the clock is the frame data's |
| `current.wesl` | vertex and fragment stages. The vertex stage lifts the denser strip (`refine` in `currents.rs`; its tangent is the flow's direction, and the stage writes the lift into `world_tangent.w` for the fragment to find the level strip) into the swells, with normals from them. Additive (ONE/ONE) on each strip, u 0..1 across, v along the flow (increasing downstream); the shader scrolls the retail texture itself (v minus the battle clock times the strip's speed, as the retail game does) before `pbr_input_from_standard_material` | `CurrentUniform` in `currents.rs`: `look` (brightness, streaks, sparkle, core), `color` (rgb, w the retail texture's share), `params` (the strip's scroll speed in texture heights a second, pulse, fill, w world units per texture height along the strip), `high` (rgb dense gas, w the strip's width), `wave` (height, length, speed, crest); the baked noise volume at binding 101 and its sampler at 102 (`volnoise.rs`: r gas, g warp) | the clock is the frame data's |
| any `shader` of a `materials` rule | the retail StandardMaterial extended, like `surface.wesl`: call `pbr_input_from_standard_material`, change what you like (colour, normal, roughness, emission), then `apply_pbr_lighting`; the prepass and shadows keep Bevy's shaders. Every rule shares one uniform | `RuleUniform` in `rules.rs`: `params`, `params2` (the rule's numbers), `clock` (x elapsed seconds, y frame delta), `sun` (xyz the direction the light travels, w illuminance in units of 10000 lux), `ship` (x the owning ship's smoothed share of full speed, y its heading in radians, z a 0..1 seed per ship; all 0 for a mesh of no ship) | the clock, the sun, the ship's speed, heading and seed |

To make a graphics mod: start from an empty `data/render/look.json`, add the blocks you want, and put the shaders of the
`sails`, `engines`, `wakes`, `tracers`, `surfaces`, `bursts`, `sky` and `materials` blocks in the mod's `shaders/` folder. Run with `--mod <folder>`;
the profile is read at launch, so restart after edits. A new kind of material (a shader for hulls, rock or water, say) is a
`materials` rule and a shader file in the mod, not a Rust block: only something a rule cannot express (a mesh the engine must
build or move, as for sails) needs a building block in `game/src/render/` first; then keep classic unchanged without the
profile key and document its uniform here. `sails` and `surfaces` stay as they are; a `materials` rule claims a material
before they look at it.

## Troubleshooting

| What you see | Look at |
|---|---|
| the mod is not in the Mods list | the folder must be directly inside `<user data dir>/mods/` (or `mods/` of the game); a folder is listed even without `mod.json`, but a second folder with the same `id` is skipped. Run with `--mod <folder>` instead to rule the list out |
| it is listed but nothing changes | it is not switched on (dropping a folder in never switches it on); or the files sit one folder too deep (`mods/name/name/mod.json`); or a path does not mirror the base (`ships/<Id>/ship.json`, `data/weapons/guns.json`: compare with your `assets/`); or you did not restart; or a later mod replaces the same file (replaced, not merged: `look.json`, `theme.json`, `slices.json`, images, models) |
| `--mod` does nothing and no `mod <name> ...` line appears | the path is wrong: a folder that does not exist is silently ignored (no error), and a `mod.json` is needed for the line to print |
| the mod's `skipped` lines at launch say `extends unknown '<parent>'` or `sets '<pointer>', which does not exist` (the file is left out; a new ship is missing) | the parent ship or sibling file is not in the overlay under that name; the `set` pointer (`/engines/0/fx`) names an array slot or key the merged file lacks |
| the game stops at launch with a ship message | see "If it will not load" under "A ship from a model" |
| the game stops at launch with a message naming `data/weapons/guns.json` or `bullets.json`, an entry and a key | a required key of a gun or bullet is missing or has the wrong type (lists under "A new weapon"). A mod's `guns.json` / `bullets.json` that is not valid JSON is skipped with an error line (the table stays as without it); one that is valid JSON but not an object (an array, say) replaces the whole merged table |
| every menu text is blank | your `menu/strings.json` is valid JSON but not an object: it replaces the whole string table (a copy that is not valid JSON is skipped instead, with an error line) |
| a JSON file seems ignored, with no message | optional files read with a forgiving loader ignore a syntax error silently: `data/render/look.json` (the whole profile stays classic), `data/hud/theme.json`, `data/hud/speed.json`, `data/fx/wake_tint.json`, `mod.json`. Validate the file with a JSON checker first. Inside `theme.json` a malformed colour (`#RRGGBB` or `#RRGGBBAA` only) leaves that value as shipped |
| a graphics block does nothing | the log has `render profile: `<block>` needs shaders/<name>.wesl in the mod; left off` when the shader file is missing; `sky`, `nebulae` and `black_holes` effects also need their own parts (cube PNGs, `shaders/sky.wesl`); `data/render/skies.json` and `nebulae.json` do nothing without the matching block in a profile |
| a model is untextured | the glTF material has no texture of its own and no `retail:<texture>` name, or the name is not in the import (the console says `mod model: retail texture ... is not in the import; the material stays untextured`); give the material a flat `baseColorFactor` and UV coordinates |
| a ship is on the fleet screen with the wrong name | its `display_name` id is not in the string table (shown: the prettified folder name) |
| the ship is not on the fleet screen | `"skirmish": true`, a `race` of Navy, Pirate or Procyon and `points` are needed |
| a gun never fires | the mount's `arc_deg` and heading (a firing arc of a few degrees), `parent_layer`/`pos` of the mount, the `*_Range` values (ranges are game units), and the gun's name in the ship's `guns` |
| silence | the file is not Ogg Vorbis, the name differs from the file name, two files share a name, `SoundName` is `""`, or `SoundMaxDistance` is shorter than the camera distance |
| a mod's map or mission is missing | see `docs/missions.md` |
| the lobby says `This map has no playable player.` | the map's `players` has no entry with `"playable": true`, so the lobby has no row to start; with `--map <id>` a map with no `players` at all is not started: the log says `map "<id>" has no players ...; back to the main menu` and the main menu opens |

If none of this explains it: open `<user data dir>/logs/openprocyon.log`, read from the bottom up for the first `WARN`, `ERROR`
or panic line, then reduce the mod to the one file that shows it before asking anyone.

# OpenProcyon

An unofficial, open-source engine for *Treasure Planet: Battle at Procyon* (2002), aiming to recreate the original game
faithfully on modern systems.

**You need your own copy of the original game.** OpenProcyon contains no game content: an importer converts the files from
your installation into a local asset folder, and the engine runs on those. This project is not affiliated with or endorsed by
Disney or the original developers.

## Status

Early development. v0.3 plays skirmish battles on the retail maps against the computer or over the network (LAN, or the internet
through a relay server: no port forwarding), and freezes the mod format (format 1). The mod and mission editor is a separate project,
OpenProcyon-editor (v0.1). All 13 campaign missions load; missions 2-13 are first-pass. Status per rule of the original: the project board "OpenProcyon fidelity: every rule of the original".

## Download and play

No Rust or Python needed. Download the build for your system (Windows or Linux x86_64) from the
[Releases page](https://github.com/DeraymaekerThibault/OpenProcyon/releases), unpack it into an empty folder
and double-click `openprocyon` (`openprocyon.exe` on Windows). The first time, it shows an "Import your game" screen: it finds
a Steam or disc install by itself (or type, paste or drop the game folder on the window), converts your copy once (read-only; a minute
or two) into `%APPDATA%\openprocyon\assets` (Linux: `~/.local/share/openprocyon/assets`), then the game starts.

From a terminal the same steps are:

```sh
./openprocyon-import --game "/path/to/Treasure Planet Battle at Procyon"   # convert once
./openprocyon
./openprocyon --mission 1     # straight into Mission 1
```

The download holds the engine, the files in `content/` (licences in `content/README.md`) and the importer; no game content.
`PLAY.txt` in the download repeats these steps.

## Getting started (from source)

Requirements: Rust 1.97.1 or newer, Python 3 with `pip install -r requirements.txt` (Pillow, NumPy), and on Linux the usual
Bevy system packages (ALSA, udev, Wayland/X11, Vulkan).

```sh
# 1. Convert your copy of the game (read-only; takes a minute or two). Works without bash, e.g. from PowerShell.
python3 -m tools.import_assets --game "/path/to/Treasure Planet Battle at Procyon"
# 2. Play
make run                      # main menu
make run ARGS='--mission 1'   # straight into Mission 1
```

The import goes to `assets/` in this checkout. Pass `--out <dir>` to put it elsewhere; the game also looks in
`~/.local/share/openprocyon/assets` (Windows: `%APPDATA%\openprocyon\assets`) or `PROCYON_ASSETS`.
Installs with community mods can be imported too.

Options > Graphics (also Esc > Options in a battle) chooses the look and how heavy it is.
Look is Classic, or any installed mod that ships a render profile (the bundled Remaster look, or one you added).
That choice is the mod list, the same one as the Mods screen, and a different look is drawn the next time the game starts.
Quality Low, Medium or High sets every group at once; each group can be set on its own, and the page then shows Custom.
Lighting and shadows, volumes (nebulae, black holes, sky gas), particles and smoke, crew and sails, and screen effects
(contact shadows and ambient occlusion) are the five groups. They apply to whichever look is loaded. High leaves that
profile as it was made. With Classic the quality rows are greyed out, because there is nothing to turn down.
A change of quality applies from the next battle, including a restart of the one you are in.
Options > Comfort, beside Graphics, is camera shake, colour fringing, vignette, bloom and screen flashes.
Each starts on. Turning one off clears that effect from the next battle. With nothing saved, the picture stays as authored.
With the classic look the page says "Classic look". What each row changes is in
[docs/modding.md](docs/modding.md) under "Graphics mods".

## How to help

You don't need to write code. Playing the original and reporting exact behaviour (speeds, ranges, timings, what the computer
captains do) settles the guesses still marked `PROVISIONAL`, and missions 2-13 need play-testing. See
[CONTRIBUTING.md](CONTRIBUTING.md) for what to report and how.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) first: it is the guide for human contributors and AI coding assistants alike, and its hard rules
(no game content, no decompiled code or executable addresses, behaviour described in your own words) are not negotiable.
`tools/check.sh` must pass before every push. Architecture and module ownership: [docs/development.md](docs/development.md).

## Modding

Ships, guns, maps, custom missions and campaigns, sounds, UI art and the graphics look are mods: folders of JSON, glTF, PNG and
OGG files, kept in your own repository and dropped into the game's mods folder. Start with [docs/modding.md](docs/modding.md); to write a mission, [docs/missions.md](docs/missions.md).

## Credits

Crew voice-line grouping derived from the community CL ModPack's voice-line layout (event and file names only).
Fonts: URW base35 (Z003, Nimbus Sans), AGPL with font exception.

## License

OpenProcyon's code and own files are licensed under the GNU General Public License v3.0 or later ([LICENSE](LICENSE)).
Third-party files in `content/` keep their own licences, listed in `content/README.md`. The licence covers this project's
work only, never the original game or anything imported from it.

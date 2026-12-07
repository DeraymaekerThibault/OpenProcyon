# OpenProcyon

An unofficial, open-source engine for *Treasure Planet: Battle at Procyon* (2002), aiming to recreate the original game
faithfully on modern systems.

**You need your own copy of the original game.** OpenProcyon contains no game content: an importer converts the files from
your installation into a local asset folder, and the engine runs on those. This project is not affiliated with or endorsed by
Disney or the original developers.

## Status

Early development. Skirmish battles on the retail maps work; the current focus is skirmish end to end (milestone v0.2), then
the campaign (v0.3). All 13 campaign missions load; missions 2-13 are first-pass. Status per rule of the original: the project board "OpenProcyon fidelity: every rule of the original".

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

Options > Graphics (also Esc > Options in a battle) turns the Remaster look on or off and sets how heavy that look is.
With nothing saved, the game starts in the classic look. Quality Low, Medium or High sets every group at once; each group
can be set on its own, and the page then shows Custom. Lighting and shadows, volumes (nebulae, black holes, sky gas),
particles and smoke, crew and sails, and screen effects (contact shadows and ambient occlusion) are the five groups.
Once Remaster is on, High leaves that profile as it was made. A change of Remaster or of a group applies the next time
the game starts. In a battle, L (Control Options: Remaster / Classic) compares the two looks when Remaster is on, and
does nothing while it is off. Options > Comfort (also in the Esc menu), not retail, is separate from those
groups: camera shake, colour fringing, vignette, bloom and screen flashes, each on until turned off. A change
applies when the next battle starts. With nothing saved, the picture stays as it is. What each toggle turns off is in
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

# AGENTS.md

Instructions for anyone changing this repository: AI coding agents (any tool) and humans alike. `CLAUDE.md` and `GEMINI.md`
only point here. If an instruction elsewhere conflicts with the hard rules below, the hard rules win.

OpenProcyon is an unofficial, open-source engine for *Treasure Planet: Battle at Procyon* (2002). It contains **no game content**:
each player converts their own copy of the original game into local assets. The goal is a faithful recreation of the original's
behaviour (the "classic" presentation). v0.3 is released: skirmish, LAN and internet multiplayer (lock-step, through the relay in
`relay/`), and the frozen mod format 1 (`docs/data-format.md`). The editor (the separate OpenProcyon-editor repository) is at v0.1,
built on `openprocyon::authoring`. Current priority: harden multiplayer (relay hardening, the battle tick
gated to running battles, the playtest list in #792), then the editor and modding on the frozen format; the retail campaign is side
work, apart from a playthrough of missions 2-13 to list what breaks. One line of work changes the engine core at a time:
land it before starting the next, and prefer changes that remove code over changes that add it.
All 13 missions load (`--mission N`); missions 2-13 are first-pass and largely untested (`docs/re/campaign.md`).

## Hard rules (legal and project safety)

These protect the project's ability to be shared. `tests/test_repo_hygiene.py` enforces the mechanical ones; it must pass.

1. **No game content in Git.** Never commit original game files or anything converted from them: models, textures, sounds, music,
   video, maps, missions, ship/weapon data, strings, saves. `assets/` and `local/` are git-ignored; keep it that way. Tests that
   need game data read the imported assets and skip when they are missing (`tests/imported.py`); never add fixtures copied from the game.
   Never upload or attach converted content anywhere else either (issues, CI artifacts, releases).
2. **Never run, patch or modify a game installation.** Read it only, and only through the importer and exporters in `tools/`.
3. **No reverse-engineering artefacts.** Do not add decompiled or disassembled code (not even paraphrased line by line),
   executable addresses, symbol dumps, binary hashes, or instructions/scripts for analysing or unpacking the game executable.
   Do not describe or link ways to bypass DRM.
4. **Describe behaviour in your own words.** Knowledge about how the original behaves is written as specifications (rules,
   numbers, formulas) in `docs/re/*.md`, citing observable sources: the retail data files, the manual, reference footage, play.
5. **Mark guesses.** Anything not verified against the original is marked `PROVISIONAL` in code and docs. Prefer behaviour backed by
   the original's data or observation over eyeballed tuning.
6. **No trademarks or official art as project identity.** No Disney logos, key art or official branding in the repo, the UI chrome
   we ship, or the project's name/icons. Saying the engine is "for *Treasure Planet: Battle at Procyon*" is fine.
7. **Only compatible third-party files.** Anything added to `content/` or the code must be ours or under a licence that allows
   redistribution; record the licence next to the file.
8. **No secrets or personal paths** in tracked files (install paths go in the untracked `.env`).

Ask a maintainer before: adding dependencies, changing data formats or asset paths (mods and saves depend on them), adding
files to `content/`, or anything that publishes (pushing tags, releases).

## How it works

- `tools/` Python parsers/exporters for the retail formats (WOT, MDB, MSB, EFT, HDT, FFT, TWT, TST) and the importer
  `python3 -m tools.import_assets --game <install> [--out <dir>]` (`tools/build_assets.sh` wraps it), which writes JSON/GLB/PNG/OGG assets. Default output: `assets/` in the
  checkout; the game also finds `$XDG_DATA_HOME/openprocyon/assets` (Windows `%APPDATA%\openprocyon\assets`) or `PROCYON_ASSETS`.
  `python3 -m tools.compare_assets A B` compares two imports by meaning (JSON values, image pixels).
- `content/` files that ship with the code: fonts (URW base35), hand-written data (`data/hud/bar.json`), the crew voice event
  table. The game overlays `content/` on the imported assets like a mod (`assets_dir()` in `game/src/lib.rs`).
- `game/` Rust + Bevy 0.20. `lib.rs` is the `openprocyon` library: wiring and `run(view)`. `main.rs` runs it with the classic view.
  Shared modules own state, input, rules and simulation: `ship.rs`/`scenario.rs`/`view.rs` (ships + AI, battle lifecycle,
  camera/input), `data.rs` (JSON loading), `combat/`, `fx/`, `docking.rs`, `options_menu.rs`, `boarding.rs`, `sprites.rs`,
  `panels.rs` (HUD contract/input), `menu.rs` (front-end model), `campaign.rs` + `rules/` (data-driven mission rule
  interpreter), `briefing.rs`, `audio.rs`, ... Module ownership: `docs/development.md`.
- `game/src/classic/` the retail presentation. Views only draw; state, input and rules stay in shared modules. Shared code never
  imports a view or builds UI widgets (`tests/test_layers.py`; the compiler enforces the first too, since views live in the binary). Other presentations
  belong in their own crates that depend on the `openprocyon` library.
- `mods/` the example mods the project maintains (`--mod <dir>`, `docs/modding.md`); third-party mods live in their own repositories, not here. `docs/data-format.md` describes the asset layout.
- Game axes: x = starboard, y = forward, z = up; GLB uses (x, z, -y) with winding (a, c, b).

## Setup and running

- Rust >= 1.97.1; Python 3 with `requirements-dev.txt` (Pillow, NumPy, and ruff for the checks) in a `.venv`. Linux needs the usual Bevy packages
  (ALSA, udev, Wayland/X11, Vulkan).
- Import once: `make assets ARGS='--game "/path/to/Treasure Planet Battle at Procyon"'` (or put `PROCYON_GAME_ROOT` in `.env`).
  Re-import after changing an exporter. Installs with community mods import too; vanilla must always work.
- Run: `make run [ARGS='--mission 1']`. Interactive runs open the main menu; `--map <id>` / `--mission N` start a battle.
- Screenshots: `tools/shot.sh local/x.png --shot-frame N[,M,...] [--script fxtest|victory|defeat|restart|course|target|damage|dock|...]
  [--map red_rover] [--menu skirmish] [--dist D --yaw Y --pitch P]`. One frame writes `local/x.png`; a list writes `local/x_N.png`, `local/x_M.png`
  in one run. Pictures are 1280x720 on every backend and the run ends right after the last one (about 8 s for frame 300; `--late-frame N`
  adds a `_late` picture). The script prints what it saved and fails on a missing or black picture; in a fresh worktree it uses the main
  checkout's `assets/`. How every tool launches the game (`tools/rungame.py`) is `PROCYON_RUN`: `window` (desktop, GPU), `software` (Xvfb +
  Mesa software Vulkan, slow); unset/`auto` = `window` with a display, else `software`. Linux runs
  always use X11/XWayland. Each run prints a `run:` line (mode, adapter, backend, frames, fps): never compare timings across modes.

## Workflow

- `tools/check.sh` (`make check`) is the single validation gate: ruff format/lint (`ruff.toml`), rustfmt, clippy `-D warnings`, Rust tests
  (asset-free tests always run; ignored asset tests also run when assets are imported), Python tests including the hygiene rules. `make fmt` formats both languages.
  It has tiers, all inside the one script (do not add parallel wrappers): iterate with `tools/check.sh --quick` (ruff and hygiene, plus
  clippy or the Python tests for what changed) on every commit, run `tools/check.sh` before every push, and `tools/check.sh --full` (adds
  the startup smoke and the battle check) once before a PR is merged. Rebase onto main only right before merging, not after every change on main.
  In a fresh cloud container a cold build takes 10-15 minutes: start `cargo test --manifest-path game/Cargo.toml --no-run` in the
  background first, and keep one session per line of work instead of one per small task. One Rust test: `cargo test --manifest-path game/Cargo.toml --lib <module::path>`.
  Smokes for what you changed: `make smoke WHAT=changed` (`tools/smokes.sh --changed`). Never build `--release` except for a release;
  never `cargo clean` without `--workspace`. Claude Code users: `.claude/skills/procyon-loop` maps these to commands, `.claude/skills/procyon-orchestrate` drives issues end to end with sub-agents (one PR per step), `.claude/settings.json` formats edited files; opt-in hooks are in `.claude/settings.local.example.json`.
  Each step prints one line with its log in `local/check/`; trust only the final `GATE OK` line. `GATE PARTIAL` means assets were missing and tests were skipped.
- Where the engine stands against the original is tracked in one place: the project board "OpenProcyon fidelity: every rule of the
  original" (one row per rule of the original's battle simulation, with its stage: unknown, read, confirmed, specced, built, tested,
  and whether it differs here). Fidelity work starts from the board. Do not create another overview: no new tracking issue,
  scorecard, roadmap or status file. Open an issue when work on a row is picked up, not for every finding.
- An issue's body is its current plan: read the body first, and when work changes the plan, edit the body (GitHub keeps its
  history). Comments are discussion and progress notes, not the plan; fold a decision made in a comment into the body.
- Know a system's rules before fixing in it: a fix built on a rule or an order that later turns out wrong is redone. A difference
  that is confirmed, small and independent of unknown rules may be fixed at once. Never tune a number to make a battle come out alike.
- Whole-battle comparison (issues labelled `parity`) is a smoke test that finds rules nobody knew to look for;
  a difference it shows becomes a row on the board, not more runs. `PROCYON_TRACE` (`docs/development.md`) produces this engine's column.
- Non-trivial changes need a regression test; ECS/UI changes also need a runtime smoke test (a `--script` or screenshot run).
- Refactors that should not change behaviour: check a simulation refactor with `tools/tracediff.py` (same seed, `--fixed-step`, before and after) and a drawing change with `tools/visdiff.py` (`docs/development.md`).
- Add behaviour to the module that owns it (`docs/development.md`), not a parallel implementation. Keep asset paths and JSON
  layouts stable; mods reference them.
- Exporter changes: re-import into a scratch folder and compare with `python3 -m tools.compare_assets` before trusting the result.
- Known PROVISIONAL areas: ship linear motion and engine-order mapping, gun arcs, damage-smoke emitter geometry, wake parameters,
  HUD part order, sound falloff/levels and the event to sound-pool mapping.
- `local/` is git-ignored scratch for screenshots, logs and notes.
- Worktrees: only when the user asks for one; otherwise work in the checkout you were started in. `tools/worktree.sh new <branch>` makes one with a copy of the main checkout's build (only this crate compiles),
  `tools/worktree.sh rm <path>` removes it with its build, `tools/worktree.sh gc [-n]` caps build disk use. Assets come from the
  main checkout's import; never copy `assets/`.

"""Package a player download: the release game binary, content/, mods/ and the importer frozen by PyInstaller. No game content.
usage: python -m tools.package_release NAME [--relay HOST:PORT]   (after `cargo build --release` in game/; needs requirements-release.txt)
Writes dist/NAME/ (the folder players unpack) and, outside Windows, dist/NAME.tar.gz (keeps the executable bits).
--relay: the relay the game list and internet games use unless the player sets another in Options, written to release.json beside
the game (#833 phase D; release.yml gives the project's). Without it the package has no default relay.
release.json always names the repository whose releases the game's update check asks about (`updates`, #894: REPO_URL's).
Used by .github/workflows/release.yml; runs the same locally."""

import importlib.metadata
import json
import shutil
import subprocess
import sys
import tarfile
from pathlib import Path

import tomllib

from tools import import_assets
from tools.paths import REPO

SUFFIX = ".exe" if sys.platform == "win32" else ""
# Files the frozen importer reads from the checkout (tools resolve them next to their own module, see export_voices).
IMPORTER_DATA = [
    "content/voice/events.json",
    "content/data/hud/bar.json",
    "content/data/hud/slices.json",
]

# The one place that names the project repository (the text of PLAY.txt).
REPO_URL = "https://github.com/DeraymaekerThibault/OpenProcyon"
# The same repository as the update check names it (`owner/name`, `update::RELEASE_KEY` in release.json).
UPDATES = REPO_URL.removeprefix("https://github.com/")
PLAY = """OpenProcyon: an unofficial, open-source engine for Treasure Planet: Battle at Procyon (2002).
This download contains no game content: you need your own copy of the original game.

1. Start {game} (double-click it). The first time, it finds your install (Steam or disc install, or type, paste or drop
   the game folder) and converts it once (read-only, a minute or two) into {assets}, then the game starts.
2. Or convert from a terminal in this folder:
     {importer} --game "<path to Treasure Planet Battle at Procyon>"
   (it writes the per-user folder the game reads, so the game starts without converting again). Pass --out <dir> to put
   the assets elsewhere and set PROCYON_ASSETS to that folder.
   Then run {game} (add --mission 1 to go straight into Mission 1).
3. Optional HD skies: in Mods, pick "Remaster look" and press "Bake HD skies" (a few minutes, once). They are made from your
   own game files, so they cannot be part of the download. From a terminal: {importer} --bake-skies
4. Graphics (Options > Graphics, or Esc > Options during a battle) turns the Remaster look on or off and sets how heavy it is.
   Quality Low, Medium or High sets every group at once. The groups, each Low, Medium or High on its own:
     Lighting and shadows — sun shadows, lights placed on ships and towns, lights on explosions, and the sky's light.
     Volumes — nebula and black-hole detail, and the layers of gas in the sky.
     Particles and smoke — smoke, blasts, shell trails, engine plumes, wakes and beam effects.
     Crew, sails and deck — how many crew are drawn, and how far away.
     Screen effects — contact shadows and ambient occlusion.
   With nothing saved, the game starts in the classic look. Once Remaster is on, High leaves that look as it was made.
   A change of Remaster or of a group applies the next time the game starts. In a battle, L compares Remaster and Classic
   while Remaster is on (Control Options lists the key; it does nothing while Remaster is off).

Updates: at start the game asks GitHub once whether a newer release exists, and the main menu says so when there is
one. The request carries no personal data: it names the program only as "OpenProcyon" (GitHub sees your
address, as for any web request). To turn it off: Check for Updates in Options > Display Options (the game then
asks nothing), or set PROCYON_UPDATE_CHECK=0.

OpenProcyon is free software under the GNU GPL v3.0 or later (LICENSE); source code:
{repo}
content/README.md lists the licences of the files in content/ (fonts, hand-written data);
THIRD-PARTY-NOTICES.txt those of the libraries inside the game and the importer.
Not affiliated with or endorsed by Disney or the original developers.
"""

# The part of PLAY.txt about the default relay (only in a package that has one).
INTERNET = """
Internet games: the game list and internet games contact the project's relay, {relay}. What it keeps and for how long:
{repo}/blob/main/docs/relay-data.md
To stay on the local network, empty Relay in Options > Display Options; the game then contacts no relay.
"""
# Where the game reads the default relay, beside its program (`commands::net::RELEASE_FILE`).
RELEASE_FILE = "release.json"


LICENCE_NAMES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE")
# What the frozen importer bundles besides the Python runtime (PyInstaller's bootloader is GPL with a linking exception).
BUNDLED_PYTHON = ["numpy", "pillow", "pyinstaller"]


def licence_files(folder):
    return sorted(
        p
        for p in folder.iterdir()
        if p.is_file() and p.name.upper().startswith(LICENCE_NAMES)
    )


def third_party_notices():
    """THIRD-PARTY-NOTICES.txt: the licence texts of every Rust crate the game links on this platform and of the Python
    runtime and packages inside the importer. Identical texts are written once, under the list of packages that use them."""
    meta = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version=1", "--locked"],
            cwd=REPO / "game",
            capture_output=True,
            check=True,
            text=True,
        ).stdout
    )
    # cargo tree resolves the dependencies for the host platform, i.e. the platform being packaged.
    tree = subprocess.run(
        [
            "cargo",
            "tree",
            "-e",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--locked",
        ],
        cwd=REPO / "game",
        capture_output=True,
        check=True,
        text=True,
    ).stdout
    linked = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    packages = []  # (label, licence expression, licence files)
    for p in meta["packages"]:
        if (p["name"], f"v{p['version']}") not in linked or p["name"] == "openprocyon":
            continue
        authors = ", ".join(p["authors"]) or p.get("repository") or "see the crate"
        files = licence_files(Path(p["manifest_path"]).parent)
        packages.append(
            (f"{p['name']} {p['version']} ({authors})", p["license"] or "", files)
        )
    runtime = licence_files(Path(sys.base_prefix)) + sorted(
        Path(sys.base_prefix).glob("lib*/python3*/LICENSE*")
    )
    packages.append((f"Python {sys.version.split()[0]}", "PSF-2.0", runtime))
    for name in BUNDLED_PYTHON:
        d = importlib.metadata.distribution(name)
        # Only the dist-info's own licence files: numpy and Pillow list the libraries their wheels bundle in them.
        files = [
            Path(d.locate_file(f))
            for f in d.files or []
            if ".dist-info" in f.parts[0] and f.name.upper().startswith(LICENCE_NAMES)
        ]
        packages.append(
            (
                f"{d.metadata['Name']} {d.version}",
                d.metadata.get("License-Expression") or d.metadata.get("License") or "",
                files,
            )
        )
    texts = {}  # text with whitespace collapsed -> (text, labels of the packages that ship it)
    lines = [
        "OpenProcyon links or bundles the following third-party software. Their licences follow, each text once, after the",
        "packages that ship it.",
        "",
    ]
    for label, expr, files in sorted(packages, key=lambda p: p[0].lower()):
        lines.append(f"{label}: {expr}")
        for f in files:
            text = f.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(" ".join(text.split()), (text, []))[1].append(label)
        if not files:
            # PROVISIONAL: crates without a licence file get only their SPDX expression; add the standard texts if a licence asks for more.
            lines.append(
                "  (no licence file in the package; licence by its SPDX expression above)"
            )
    for text, labels in texts.values():
        lines += ["", "=" * 100, "Used by: " + "; ".join(labels), "-" * 100, text]
    return "\n".join(lines) + "\n"


def game_version():
    """The version in game/Cargo.toml: what the game stamps its own imports with (`CARGO_PKG_VERSION`)."""
    with (REPO / "game/Cargo.toml").open("rb") as f:
        return tomllib.load(f)["package"]["version"]


def freeze_importer(work):
    """openprocyon-import: tools.import_assets with every tools module it runs in-process, plus the content/ files they read."""
    data = [f"--add-data={REPO / f}:{Path(f).parent.as_posix()}" for f in IMPORTER_DATA]
    # The importer stamps the folders it writes with the game's version (import.json), so the game does not convert them again.
    work.mkdir(parents=True, exist_ok=True)
    version = work / import_assets.VERSION_FILE
    version.write_text(game_version(), encoding="utf-8")
    data.append(f"--add-data={version}:.")
    subprocess.run(
        [
            sys.executable,
            "-m",
            "PyInstaller",
            "--noconfirm",
            "--onefile",
            "--console",
            "--name=openprocyon-import",
            f"--paths={REPO}",
            # The steps are started by module name (runpy), so PyInstaller cannot find them by following imports.
            "--collect-submodules=tools",
            f"--distpath={work / 'dist'}",
            f"--workpath={work / 'build'}",
            f"--specpath={work}",
            *data,
            str(REPO / "tools/import_assets.py"),
        ],
        check=True,
        cwd=REPO,
    )
    return work / "dist" / f"openprocyon-import{SUFFIX}"


def release_json(relay):
    """release.json's text: the default relay (when given) and the repository the update check asks about."""
    doc = {"relay": relay} if relay else {}
    doc["updates"] = UPDATES
    return json.dumps(doc, indent=2) + "\n"


def main(argv):
    relay = None
    if len(argv) == 3 and argv[1] == "--relay" and argv[2].strip():
        relay = argv[2].strip()
    elif len(argv) != 1:
        sys.exit(__doc__)
    name = argv[0]
    game = REPO / "game/target/release" / f"openprocyon{SUFFIX}"
    if not game.is_file():
        sys.exit(f"build the game first (cargo build --release in game/): no {game}")
    dist = REPO / "dist"
    out = dist / name
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    importer = freeze_importer(dist / "pyinstaller")
    shutil.copy2(game, out)
    shutil.copy2(importer, out)
    shutil.copy2(REPO / "LICENSE", out)
    (out / "THIRD-PARTY-NOTICES.txt").write_text(
        third_party_notices(), encoding="utf-8"
    )
    # content/ ships with the code; its README records each file's licence and travels with it.
    shutil.copytree(REPO / "content", out / "content")
    # The bundled mods (JSON diffs of our own, no game content) are listed in the Mods screen, off until the player ticks them.
    shutil.copytree(REPO / "mods", out / "mods")
    windows = sys.platform == "win32"
    (out / RELEASE_FILE).write_text(release_json(relay), encoding="utf-8")
    internet = INTERNET.format(relay=relay, repo=REPO_URL) if relay else ""
    (out / "PLAY.txt").write_text(
        PLAY.format(
            repo=REPO_URL,
            importer=r".\openprocyon-import" if windows else "./openprocyon-import",
            game="openprocyon" if windows else "./openprocyon",
            assets=r"%APPDATA%\openprocyon\assets"
            if windows
            else "~/.local/share/openprocyon/assets",
        )
        + internet,
        newline="\r\n" if windows else "\n",
        encoding="utf-8",
    )
    if not windows:
        with tarfile.open(dist / f"{name}.tar.gz", "w:gz") as tar:
            tar.add(out, arcname=name)
    print(f"packaged {out}")


if __name__ == "__main__":
    main(sys.argv[1:])

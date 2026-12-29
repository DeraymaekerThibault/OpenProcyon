"""Battle check: play short battles and fail when one stops behaving like a battle.
usage: python3 -m tools.battle_check [NAME ...] [--speed N] [--profile fast|release] [--jobs N] [--twice | --replay]   (default: every scenario below)
Two kinds of scenario: a map with the --ship/--allies/--enemies fleet shortcut, and a lobby scenario (`--lobby <spec>`,
game/src/menu/lobby_scenario.rs) that sets the skirmish lobby up like a player (slots, victory points, fleet limit) and presses
Launch. The shortcut never plays an allied computer slot or a full lobby; only lobby scenarios do.
A third kind, a mission scenario (`mission(...)`), starts a campaign mission at a later beat (`--fire-rule`, `--start-at`).
Each scenario runs the game (Cargo profile `fast` unless --profile) with PROCYON_REPORT (game/src/smoke/report.rs), which logs
one `battle report {json}` line when one side is gone or the time is up. The expectations below are whole-battle invariants (the computer engages and
fires, nothing panics): they catch regressions where one feature quietly changes another (armed volcanoes taken for bases,
map-script tags hiding the captain's target). Every run is fixed-step with the seed 1, so a failure reproduces exactly; only
`--replay` plays the normal clock, and it judges only that the replay gives the same report. Runs take ~10-40 s each; logs go to local/battle_check/<name>.log.
Needs imported assets; the run mode (window or software) comes from PROCYON_RUN (tools/rungame.py)."""

import argparse
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
from typing import NamedTuple

from tools import gamelog
from tools.paths import REPO
from tools.rungame import (
    build_game,
    game_env,
    launch_plan,
    run_logged,
    silent_data_home,
)

REPORT = re.compile(r"battle report (\{.*\})")
FLEETS = ["--ship", "Ship_Navy_Cutter", "--allies", "Ship_Navy_Cutter",
          "--enemies", "Ship_Pirate_Barque,Ship_Pirate_Sloop"]  # fmt: skip
# Grinding on scenery is reported, not judged: the original does it too (#697, docs/re/movement.md "Wedged"). A wedged computer ship
# turns in place until its look-ahead is clear (30 s and 173 degrees in one retail run), and a ship pushed back over 0.1 units every
# tick never counts as wedged and grinds on at full speed (150 s in another). The longest computer contact is in the summary line.
# Frames over 50 ms a battle may have (after the first second) before it counts as stuttering; healthy runs have 0-1.
STUTTER = 10

# Whole-run sanity limits, checked in every scenario. PROVISIONAL: generous until real runs show the healthy ranges.
# Furthest any ship may get from the origin along one axis (game units) and the most entities a battle may hold at once.
BOUNDS = 50000
ENTITY_CAP = 50000

MIXED = ["--ship", "Ship_Navy_Frigate", "--allies", "Ship_Navy_Cutter,Ship_Navy_Frigate",
         "--enemies", "Ship_Pirate_Barque,Ship_Pirate_Sloop,Ship_Pirate_Barque"]  # fmt: skip

# Share of a victory-point budget a computer fleet should spend. PROVISIONAL: the retail figure is being measured.
SPEND = 0.6
# Seconds in which every side should have fired. PROVISIONAL: not measured on the retail maps; tighten after the first real runs.
FIRE_BY = 240
# PROVISIONAL: a longer limit for one scenario. side5 heads for the nearest hostile base at about 2400 units, at 3-9 units/s; it first
# fires at 279 s (seed 1). The old 240 s dates from before the one captain.
# m1_pirates: the small ships sail about 2000 units to the pirate and fire first at 314 s (seed 1).
FIRE_BY_FOR = {"border_dispute_full": 360, "m1_pirates": 360}


class Scenario(NamedTuple):
    name: str
    args: list  # game command line (without --speed)
    seconds: int  # game seconds to watch
    expect: set


def shortcut(name, map_id, seconds, expect, fleets=FLEETS):
    """A map with the fixed --ship/--allies/--enemies fleets (the human's own fleet; no lobby)."""
    return Scenario(name, ["--map", map_id, *fleets], seconds, expect)


def lobby(name, spec, seconds, expect):
    """A skirmish lobby setup played through the lobby's own model and Launch path."""
    return Scenario(name, ["--lobby", spec], seconds, expect)


def mission(name, number, rules, at, seconds, expect):
    """A campaign mission started at a later beat: `rules` fire in order once the world-initialise rules have run (`--fire-rule`),
    and the human's ship starts at game position `at` (`--start-at`)."""
    fire = [a for rule in rules for a in ("--fire-rule", rule)]
    return Scenario(
        name,
        ["--mission", str(number), *fire, "--start-at", f"{at[0]},{at[1]}"],
        seconds,
        expect,
    )


# Expectations. "fight": both sides fire and hit, the computer's first burst within 60 s. "engage": the same for side1 only
# (the human fleet receives no orders, so its firing is not guaranteed). "patrol": every computer-commanded ship
# (allied computer fleets included, the human's own fleet excluded) that is still afloat sails at least 300 units. "fire": every side fires within FIRE_BY
# s, and on a side with computer ships one of them fires. "budget": every computer fleet spends most of its victory points.
# "fires:<side>": that side fires within FIRE_BY and hits (a mission scenario names the sides its fight is between).
# "all-fire:<side>": every ship of that side fires at least once (lifeboats, which have no guns, aside).
# "resolve": the battle ends (one side left) or a ship sinks within the time. "as-player": with --replay, a second replay plays
# player 1 live (`--as-player 1 --script commands`, the others from the log) and must give the same report (#369 phase 2 E).
# "lockstep": with --replay, another replay hands every player's orders out as lock-step turns, late and in bursts (`--lockstep 8`),
# so the tick keeps waiting for them; it must give the same report (#369 phase 3 G).
# "network": a network match instead of one run (#369 phase 4): two processes on localhost, a host (`--host`, player 0, its network
# lobby filled in from the lobby setup, seed 1) and a joining machine (`--join`, row 1 of that lobby, ready at once), which gets the
# rows and the seed from the host's launch (#750 phase 2 F), fixed-step with `--script commands` on both (each machine gives
# only its own player's orders). It fails on a desync (either machine), a refused or broken match, a hang (no report) or two reports
# that differ. The battle's rules are not judged (the other scenarios do that); skipped with --twice and --replay.
# "leave" (with "network"): a third machine (`--join`, row 2) plays the first third of the battle and quits; the host hands its
# player to the computer (#750 phase 5 L) and the other two machines play on and must give the same report.
# "relay" (with "network"): the match goes through a relay server on localhost (#833 phase A; relay/, built and started here):
# the host lists its game there (`--host --relay`), and the joining machine joins by the game code the host's log prints
# (`--join-code --relay`).
# "menus" (with "relay"): no lobby setup; both machines play the network menus as a player clicks them (`--script net-play-host`
# / `net-play-join`, menu/script_hooks.rs) with a relay set (#833 phase B): the host's Create Network Game hosts on the relay (its
# default with a relay), the joining machine finds that game as an internet row of the game list (from the relay's `list`), joins
# it and readies, and the host launches. Passes once both machines log that the match started.
# BATTLE_CHECK_TRACE=1: each machine of a network match also writes its trace, command log and hash dump beside its log
# (<name>.<role>.trace.csv, .commands.jsonl, .sync.csv, .rng.txt: every battle-stream draw by its code line), for finding where two machines first differ (tools/tracediff.py, diff).
# PROVISIONAL.
# Every scenario also checks for panics, non-finite or far-off positions, runaway entity counts and stutter ("no-stutter" skips the last, only with an open issue).
SCENARIOS = [
    # A historical map plays its own placed fleets (the lobby's): its end rules name them (Ambush ends when the RLS Mercy is gone).
    # Since #939 step 9 `--map` on a historical map places them too and ignores the command-line fleets, so these run as lobby setups.
    lobby(
        "ambush",
        "map=ambush;points=1000;limit=10;slots=human,3*computer",
        120,
        {"engage"},
    ),  # 22 islands
    lobby("bayles_stand", "map=bayles_stand;slots=human,computer", 120, {"engage"}),
    shortcut(
        "diablo_strait", "diablo_straight", 120, {"patrol"}
    ),  # armed volcanoes, starts 861 apart
    shortcut("border_dispute", "border_dispute", 120, {"patrol"}),  # armed bases
    # The owner's game: Border Dispute, 1000 points, 10 ships, every other slot a computer. Allied computers share the human's
    # side; before they hunted like any computer they sat still (the shortcut above cannot see that).
    # PROVISIONAL: "budget" is left out until computer fleets at large budgets are fixed (it would fail today); it is reported anyway.
    lobby(
        "border_dispute_full",
        "map=border_dispute;points=1000;limit=10;slots=human,7*computer",
        300,
        {"patrol", "fire", "budget", "resolve"},
    ),
    # More maps and mixed fleets (only the whole-run invariants and the computer's engagement are judged). PROVISIONAL: red_rover and the
    # mixed fleets have not been watched for long; loosen "engage" if the first real runs say so.
    shortcut("red_rover", "red_rover", 120, {"engage"}),
    shortcut("mixed_fleets", "red_rover", 120, set(), fleets=MIXED),
    # Two humans (#369 phase 2 E): the second human row is a person on its own side, ordered by `--script commands` as a peer's
    # orders would arrive. With --replay: record, replay from the log, then replay with player 1 live; all three reports equal.
    lobby(
        "two_humans",
        "map=border_dispute;points=1000;limit=10;slots=human,human,2*computer",
        150,
        {"patrol", "as-player", "lockstep"},
    ),
    lobby(
        "net_match",
        "map=border_dispute;points=1000;limit=10;slots=human,human,2*computer",
        90,
        {"network"},
    ),
    # Two humans whose fleets meet: the_maw's first two rows start 360 apart on opposite teams, so the ships close and
    # collide within the first minute (#792: the round 5 desync showed only once fleets met; border_dispute's never do).
    lobby(
        "net_contact",
        "map=the_maw;points=1000;limit=10;slots=human,human,closed",
        90,
        {"network"},
    ),
    lobby(
        "net_leave",
        "map=border_dispute;points=1000;limit=10;slots=human,human,human,computer",
        90,
        {"network", "leave"},
    ),
    lobby(
        "net_relay",
        "map=border_dispute;points=1000;limit=10;slots=human,human,2*computer",
        60,
        {"network", "relay"},
    ),
    # The campaign's mission AI (#288): Mission 1's pirate fight. The rules fired are the beats before it, in the mission's order (the
    # archipelago and nebula beats are passed over: the first one sets the flag that keeps them from starting, the second clears the
    # orders and alliances they would leave), up to the small ships' attack order, which the mission gives once they reach the tender in
    # distress (fired here at once, so they sail across the map to it instead of 2000 units at half throttle). The human's ship starts in the
    # trigger volume and takes no orders. side1 is the small ships (Small Ships (Red Team)), side4 the pirate schooner; the Navy
    # tenders (side3) hold fire and the big ships (side2) have no orders. The human's ship and the small ships are vulnerable. The
    # small ships keep their Diamond formation on Amelia's ship and attack from it, every one of them firing (#288). With seed 1 the
    # schooner sinks at 378 s and the mission is won at 402 s; "resolve" asks only that the battle ends or a ship sinks.
    mission(
        "m1_pirates",
        1,
        [
            "Small Ships To Start Around Archipelago",
            "Battle @ Top Of Nebula Over [Clear & Set AI] (Timer > 125 sec)",
            "Player Reaches Tender (Speech Event) (Reset Vulnerability)  XXXMUSICXXX",
            "Small Ships Start Towards Tender (Timer 77 sec.)",
            "Visible--Tender in Distress",
            "Visible--Pirates",
            "Player Triggers Pirate Schooner (Small Ships Head to Tender)",
            "Small Ships Go To Full Throttle & Attack Pirates",
        ],
        (842, -261),
        480,
        {"fires:side1", "all-fire:side1", "fires:side4", "resolve"},
    ),
    Scenario("net_menu_relay", [], 30, {"network", "relay", "menus"}),
    # "report" (with "menus"): the joining machine's state hash is made to differ (`PROCYON_DESYNC_AT`), the match stops on a desync,
    # and each machine sends the report it is offered (`PROCYON_SEND_REPORT`) to the relay, which keeps reports here (#833 phase C).
    Scenario("net_report_desync", [], 30, {"network", "relay", "menus", "report"}),
]
# The game's warnings that a mission scenario did not start where it says (rules/eval.rs, scenario/spawn.rs): a beat the mission does
# not have (the name is logged with Rust's {:?}, quotes escaped), no primary ship for --start-at, a map with no script to fire.
START_WARNING = re.compile(
    r'--fire-rule "(?:[^"\\]|\\.)*": no such rule|--start-at: the mission has no primary ship to place'
    r"|--fire-rule / --start-at: map '[^']*' has no script\.json"
)
MENU_STARTED = re.compile(r"net-play-(?:host|join): the match started")
RELAY_JOINED = re.compile(r"the relay joined this machine to game [A-Z0-9]{4,6}")
REPORT_STORED = re.compile(r"report: the relay stored it as (\S+)")
RELAY_CODE = re.compile(r"hosting through the relay at \S+: game code ([A-Z0-9]{4,6})")
HANDOVER = re.compile(r"the computer plays player 2 from now on")
MATCH_END = re.compile(
    r"desync at tick \d+|the match (?:cannot start|ends at tick \d+): .*"
)


def free_port():
    """A localhost TCP port nothing listens on now (the host binds it a moment later)."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class LocalRelay:
    """The relay server (relay/, its own std-only crate) on a free localhost port while the `with` block runs."""

    def __init__(self, reports=False):
        self.reports = reports

    def __enter__(self):
        subprocess.run(
            [
                "cargo",
                "build",
                "--quiet",
                "--manifest-path",
                str(REPO / "relay" / "Cargo.toml"),
            ],
            check=True,
        )
        server = (
            REPO
            / "relay"
            / "target"
            / "debug"
            / ("openprocyon-relay" + (".exe" if os.name == "nt" else ""))
        )
        self.dir = tempfile.TemporaryDirectory()
        conf = Path(self.dir.name) / "relay.conf"
        self.report_dir = Path(self.dir.name) / "reports"
        conf.write_text(
            "listen = 127.0.0.1:0\n"
            + (f"report_dir = {self.report_dir}\n" if self.reports else ""),
            encoding="utf-8",
        )
        self.log = Path(self.dir.name) / "relay.out"
        self.out = self.log.open("w", encoding="utf-8")
        self.proc = subprocess.Popen(
            [str(server), "--config", str(conf)],
            stdout=self.out,
            stderr=subprocess.STDOUT,
        )
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            m = re.search(r"listening on (\S+)", self.log.read_text(encoding="utf-8"))
            if m:
                self.addr = m.group(1)
                return self
            time.sleep(0.1)
        self.__exit__()
        raise RuntimeError("the relay did not start")

    def __exit__(self, *exc):
        self.proc.kill()
        self.proc.wait()
        self.out.close()
        self.dir.cleanup()


def wait_for_code(log, host, seconds=120):
    """The game code the host's log prints once the relay listed its game (none if the host ended or took too long)."""
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline and not host.done():
        if log.exists():
            m = RELAY_CODE.search(log.read_text(encoding="utf-8", errors="replace"))
            if m:
                return m.group(1)
        time.sleep(0.2)
    return None


def match_outcome(texts, leaver=None):
    """(passed, summary) for the host's and the joining machine's logs of one network match; `leaver`: the log of a third machine
    that quit early, whose player the computer must take over on both."""
    if leaver is not None:
        if "panicked at" in leaver:
            return False, "PANIC on the machine that leaves"
        for role, text in zip(("host", "joining machine"), texts, strict=True):
            if not HANDOVER.search(text):
                return (
                    False,
                    f"the {role} never handed the leaving player to the computer",
                )
    for role, text in zip(("host", "joining machine"), texts, strict=True):
        if "panicked at" in text:
            return False, f"PANIC on the {role}"
        m = MATCH_END.search(text)
        if m:
            return False, f"the {role}: {m.group(0)}"
        if not REPORT.search(text):
            return (
                False,
                f"the {role} gave no battle report (crash, hang or wall-clock timeout)",
            )
    return same_run(
        *texts,
        replayable,
        "both machines gave the same report",
        "the two machines gave different reports",
    )


def replay_args(game_args):
    """The arguments a replay of a run with `game_args` takes: the same, without `--lobby <spec>` (the log holds the setup)."""
    out, it = [], iter(game_args)
    for a in it:
        if a == "--lobby":
            next(it, None)
        else:
            out.append(a)
    return out


def computer(ship):
    """A computer captain commands the ship. Older reports only had the side: everything off the player's side."""
    return ship.get("computer", ship["side"] != "player")


def sanity(s):
    """The failed whole-run invariants of a report's `sanity` block (absent in older reports: nothing to judge)."""
    fails = []
    if s.get("non_finite", 0):
        fails.append(
            f"{s['non_finite']} ship positions were not finite (NaN or infinity)"
        )
    if s.get("farthest", 0) > BOUNDS:
        fails.append(
            f"a ship got {s['farthest']:.0f} units from the origin (limit {BOUNDS})"
        )
    if s.get("entities", 0) > ENTITY_CAP:
        fails.append(f"{s['entities']} entities alive at once (limit {ENTITY_CAP})")
    return fails


def comparable(report):
    """A report without what differs between runs of one seed: the real frame times."""
    return {k: v for k, v in report.items() if k != "frame_ms"}


def replayable(report):
    """A report without what a replay does not reproduce: frame times, and the entity peak, which counts presentation (sounds end
    with their playback, not on a tick)."""
    out = comparable(report)
    out["sanity"] = {k: v for k, v in out.get("sanity", {}).items() if k != "entities"}
    return out


def same_run(
    log_a,
    log_b,
    keep=comparable,
    what="same report twice",
    differ="the same seed gave different reports",
):
    """(same, why) for two logs of one seeded scenario (two fixed-step runs, or a run and its replay): the battle reports must match."""
    reports = [REPORT.search(log) for log in (log_a, log_b)]
    if not all(reports):
        return False, "a repeat produced no battle report"
    a, b = (keep(json.loads(m[1])) for m in reports)
    if a == b:
        return True, what
    keys = sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k))
    return False, f"{differ} ({', '.join(keys)})"


def evaluate(report, expect, fire_by=FIRE_BY):
    """The failed expectations of one battle report (empty when it passes)."""
    fails = []
    sides = report["sides"]
    if "fight" in expect or "engage" in expect:
        for name in ("player", "side1") if "fight" in expect else ("side1",):
            line = sides.get(name, {})
            if not line.get("bursts"):
                fails.append(f"{name} never fired")
            elif not line.get("hits"):
                fails.append(f"{name} never hit")
        first = sides.get("side1", {}).get("first_burst")
        if first is not None and first > 60:
            fails.append(f"the computer first fired at {first:.0f} s")
    if "fire" in expect:
        for name, line in sides.items():
            first = line.get("first_burst")
            if first is None:
                fails.append(f"{name} never fired")
            elif first > fire_by:
                fails.append(f"{name} first fired at {first:.0f} s")
            elif not any(
                s.get("bursts")
                for s in report["ships"]
                if s["side"] == name and computer(s)
            ) and any(computer(s) for s in report["ships"] if s["side"] == name):
                fails.append(f"no computer ship of {name} fired")
    for name in sorted(e.split(":", 1)[1] for e in expect if e.startswith("fires:")):
        line = sides.get(name, {})
        first = line.get("first_burst")
        if first is None:
            fails.append(f"{name} never fired")
        elif first > fire_by:
            fails.append(f"{name} first fired at {first:.0f} s")
        elif not line.get("hits"):
            fails.append(f"{name} never hit")
    for name in sorted(e.split(":", 1)[1] for e in expect if e.startswith("all-fire:")):
        fails += [
            f"{s['class']} ({name}) never fired"
            for s in report["ships"]
            if s["side"] == name
            and not s.get("bursts")
            and "Lifeboat" not in s["class"]
        ]
    if "patrol" in expect:
        fails += [
            f"{s['class']} ({s['side']}) sailed only {s['sailed']:.0f} units"
            for s in report["ships"]
            if computer(s) and not s.get("sunk") and s["sailed"] < 300
        ]
    if "budget" in expect:
        for f in report.get("fleets", []):
            if not f["human"] and f["spent"] < SPEND * f["budget"]:
                fails.append(
                    f"{f['side']} computer fleet (player {f['player']}) spent {f['spent']} of {f['budget']} points"
                )
    if (
        "resolve" in expect
        and not report.get("ended", True)
        and not any(s.get("sunk") for s in report["ships"])
    ):
        fails.append(f"nothing sank and no side was beaten in {report['time']:.0f} s")
    fails += sanity(report.get("sanity", {}))
    frames = report.get("frame_ms", {})
    if "no-stutter" not in expect and frames.get("over_50", 0) > STUTTER:
        fails.append(
            f"stutter: {frames['over_50']} frames over 50 ms (worst {frames['worst']:.0f} ms)"
        )
    return fails


def start_problem(log):
    """Why a mission scenario did not start at its beat: a renamed or mistyped beat, a missing primary ship or script would start the
    battle somewhere else without failing anything else."""
    return f"the start did not happen as asked: {START_WARNING.search(log)[0]}"


def recorded(log):
    """(passed, summary) for the recorded run of `--replay`: it ran and its report is sane. The battle's rules are not judged here: a
    normal-clock run is a different battle every time, so a rule failure in it could not be reproduced. The default mode judges them
    on fixed-step, seeded battles, which repeat exactly; this mode only asks that the replay gives the same report."""
    if "panicked at" in log:
        return False, "PANIC"
    if START_WARNING.search(log):
        return False, start_problem(log)
    m = REPORT.search(log)
    if not m:
        return False, "no battle report (crash or wall-clock timeout)"
    fails = sanity(json.loads(m[1]).get("sanity", {}))
    return not fails, "; ".join(fails) or "recorded"


def longest_contact(report):
    """' longest scenery contact ...' for the summary line, or '' when no computer ship touched scenery."""
    ships = [s for s in report["ships"] if computer(s) and s["worst_contact"] > 0]
    if not ships:
        return ""
    s = max(ships, key=lambda s: s["worst_contact"])
    return f"; longest scenery contact {s['worst_contact']:.1f} s ({s['class']}, {s['side']})"


def outcome(log, expect, fire_by=FIRE_BY):
    """(passed, summary) for one run's log text."""
    if "panicked at" in log:
        return False, "PANIC"
    if START_WARNING.search(log):
        return False, start_problem(log)
    m = REPORT.search(log)
    if not m:
        return False, "no battle report (crash or wall-clock timeout)"
    report = json.loads(m[1])
    fails = evaluate(report, expect, fire_by)
    sides = " ".join(
        f"{k}: {v['bursts']} bursts {v['hits']} hits"
        for k, v in report["sides"].items()
    )
    fleets = [f for f in report.get("fleets", []) if not f["human"]]
    if fleets:
        sides += f"; computer fleets spent {sum(f['spent'] for f in fleets)}/{sum(f['budget'] for f in fleets)} points"
    return not fails, "; ".join(
        fails
    ) or f"ok at {report['time']:.0f} s ({sides}){longest_contact(report)}"


def deterministic(on):
    """(extra game arguments, extra environment) of a reproducible run: fixed step and the seed 1."""
    return (["--fixed-step", "--seed", "1"], {}) if on else ([], {})


def menus_outcome(texts):
    """(passed, summary) for the host's and the joining machine's logs of a match played from the menus through a relay."""
    for role, text in zip(("host", "joining machine"), texts, strict=True):
        if "panicked at" in text:
            return False, f"PANIC on the {role}"
        if not MENU_STARTED.search(text):
            return False, f"the {role} never started the match from the menus"
    if not RELAY_CODE.search(texts[0]):
        return False, "the host did not host on the relay"
    if not RELAY_JOINED.search(texts[1]):
        return False, "the joining machine did not join through the relay"
    return True, "hosted on the relay, found in the game list, joined and launched"


def reports_outcome(texts, stored):
    """(passed, summary) for a match from the menus that a forced desync stopped: both machines found the desync and sent their
    reports, which the relay keeps as two files of one game code, one per player, each with that machine's desync snapshot
    (`stored`: each report file's name and text)."""
    for role, text in zip(("host", "joining machine"), texts, strict=True):
        if "panicked at" in text:
            return False, f"PANIC on the {role}"
        if not MENU_STARTED.search(text):
            return False, f"the {role} never started the match from the menus"
        if not re.search(r"desync at tick \d+", text):
            return False, f"the {role} did not stop on the desync"
        if not REPORT_STORED.search(text):
            return False, f"the {role} did not send its report"
    # <time>-<code>-p<player>-<8 hex>.report
    labels = sorted(n.split("-", 1)[1].rsplit("-", 1)[0] for n in stored)
    for n, text in stored.items():
        if not re.search(r"^===== desync-\d+-p\d\.csv =====$", text, re.MULTILINE):
            return False, f"the report {n} holds no desync snapshot"
    codes = {label.split("-p")[0] for label in labels}
    players = [label.split("-p")[1] for label in labels]
    if len(stored) != 2 or len(codes) != 1 or players != ["0", "1"]:
        return (
            False,
            f"the relay keeps {sorted(stored)}, not one report of each player of one game",
        )
    return True, f"desync found on both, two reports of game {codes.pop()} kept"


def main():
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument("names", nargs="*", help="scenarios to run (default: all)")
    ap.add_argument("--speed", type=float, default=16)
    ap.add_argument(
        "--profile",
        default="fast",
        help="Cargo profile to build the game with (default fast; release to time what players get)",
    )
    ap.add_argument(
        "--jobs",
        type=int,
        default=0,
        help="scenarios to play at once, each with its own display (default: half the cores; 1 to judge stutter)",
    )
    ap.add_argument(
        "--twice",
        action="store_true",
        help="play each scenario twice, fixed-step with seed 1, and fail when the two reports differ",
    )
    ap.add_argument(
        "--replay",
        action="store_true",
        help="play each scenario on the normal clock with `--script commands` recording a command log (PROCYON_COMMANDS), "
        "replay the log (`--replay`; a lobby scenario from the log alone, a network one from the host's), and fail when the two reports differ (the battle's "
        "rules are not judged in this mode)",
    )
    args = ap.parse_args()
    chosen = [s for s in SCENARIOS if not args.names or s.name in args.names]
    if not chosen:
        sys.exit(
            f"no scenario named {args.names}; known: {[s.name for s in SCENARIOS]}"
        )
    game = build_game(args.profile)
    out = REPO / "local/battle_check"
    out.mkdir(parents=True, exist_ok=True)
    # Software Vulkan is CPU-bound: half the cores is the most that pays off.
    jobs = max(1, min(args.jobs or (os.cpu_count() or 2) // 2, len(chosen)))
    try:
        launch = launch_plan(jobs=jobs)
    except ValueError as e:
        sys.exit(f"battle_check: {e}")
    print(f"battle_check: run mode {launch.mode} (PROCYON_RUN)")
    if jobs > 1:
        print(
            f"battle_check: {jobs} jobs; stutter is not judged (load-sensitive: use --jobs 1 for that)"
        )

    def run(scenario):
        """Plays one scenario in its own display and scratch XDG_DATA_HOME; returns (passed, line)."""
        name, game_args, seconds, expect = scenario
        if jobs > 1 or args.twice or args.replay:
            expect = expect | {"no-stutter"}
        start = time.monotonic()
        log = out / f"{name}.log"
        if "network" in expect:
            if args.twice or (args.replay and "menus" in expect):
                return (
                    True,
                    f"skip {name:<16} (a network match; not with --twice, from the menus not with --replay)",
                )
            if "menus" in expect:
                report = "report" in expect
                with LocalRelay(reports=report) as relay:
                    texts = play_menus(name, seconds, relay.addr, report)
                    stored = {
                        p.name: p.read_text(encoding="utf-8", errors="replace")
                        for p in relay.report_dir.glob("*.report")
                    }
                passed, summary = (
                    reports_outcome(texts, stored) if report else menus_outcome(texts)
                )
                line = f"{'ok  ' if passed else 'FAIL'} {name:<16} {time.monotonic() - start:3.0f}s {summary}"
                if not passed:
                    line += f"\n    rerun: python3 -m tools.battle_check {name}   (logs: {out / name}.host.log, .join.log)"
                return passed, line
            if "relay" in expect:
                with LocalRelay() as relay:
                    texts = play_match(name, game_args, seconds, relay=relay.addr)
            else:
                texts = play_match(name, game_args, seconds, "leave" in expect)
            passed, summary = match_outcome(
                texts[:2], texts[2] if "leave" in expect else None
            )
            if passed and args.replay:
                # The host's recording alone: it has to hold the match's seed, which no argument gave (#1064).
                passed, summary = replay(
                    name, game_args, seconds, texts[0], out / f"{name}.host.log"
                )
            line = f"{'ok  ' if passed else 'FAIL'} {name:<16} {time.monotonic() - start:3.0f}s {summary}"
            if not passed:
                line += f"\n    rerun: python3 -m tools.battle_check {name}   (logs: {out / name}.host.log, .join.log)"
            return passed, line
        # Fixed-step and seeded, so a failure reproduces with the rerun line below (#536: a seed plays the same battle every run).
        extra, env_extra = deterministic(True)
        if args.replay:
            extra, env_extra = (
                ["--script", "commands"],
                {"PROCYON_COMMANDS": str(log.with_suffix(".commands.jsonl"))},
            )
        text = play(name, game_args, seconds, log, extra, env_extra)
        passed, summary = (
            recorded(text)
            if args.replay
            else outcome(text, expect, FIRE_BY_FOR.get(name, FIRE_BY))
        )
        if passed and args.replay:
            passed, summary = replay(name, game_args, seconds, text, log)
        if passed and args.replay and "as-player" in expect:
            passed, summary = replay(
                name,
                game_args,
                seconds,
                text,
                log,
                ["--as-player", "1", "--script", "commands"],
                "as-player",
            )
        if passed and args.replay and "lockstep" in expect:
            passed, summary = replay(
                name, game_args, seconds, text, log, ["--lockstep", "8"], "lockstep"
            )
        if passed and args.twice:
            passed, summary = same_run(
                text,
                play(
                    name,
                    game_args,
                    seconds,
                    out / f"{name}.repeat.log",
                    *deterministic(True),
                ),
            )
        line = f"{'ok  ' if passed else 'FAIL'} {name:<16} {time.monotonic() - start:3.0f}s {summary}"
        if not passed:
            line += f"\n    rerun: python3 -m tools.battle_check {name} --jobs 1   (log: {log})"
            line += "".join(
                "\n    " + ln for ln in text.splitlines()[-10:] if ln.strip()
            )
        return passed, line

    def replay(name, game_args, seconds, text, log, live=(), tag="replay"):
        """(same, why) for the recorded run `text` (log `log`) and a replay of its command log. A lobby scenario replays from the
        log alone (`--replay <file>`, no `--lobby`): the log's header holds the lobby's whole setup. `live`: more arguments, such as
        `--as-player 1 --script commands` (that player's orders come live, the others' from the log); `tag` names its log."""
        commands = log.with_suffix(".commands.jsonl")
        if not commands.exists():
            return False, f"the run wrote no command log ({commands})"
        again = play(
            name,
            replay_args(game_args),
            seconds,
            out / f"{name}.{tag}.log",
            ["--replay", str(commands), *live],
            {},
        )
        what = "the replay" if not live else f"the replay with {' '.join(live)}"
        # The desync check (#369 phase 3 H) stops a replay at the first state hash that differs from the recording's.
        desync = re.search(r"desync at tick \d+", again)
        if desync:
            return (
                False,
                f"{what} stopped: {desync.group(0)} (log: {out / f'{name}.{tag}.log'})",
            )
        return same_run(
            text,
            again,
            replayable,
            f"{what} gave the same report",
            f"{what} gave a different report",
        )

    def play_match(name, game_args, seconds, leave=False, relay=None):
        """Plays one network match: the host and the joining machine at once, each in its own scratch folder; returns both logs
        (`leave`: and a third machine's, which quits after a third of the battle; `relay`: through the relay at that address, the
        joining machine started once the host's log names the game code)."""
        port = free_port()
        base = [*deterministic(True)[0], "--script", "commands"]
        # The joining machine starts without --lobby and --seed: the host's lobby launches with them (#750 phase 2 F).
        unseeded = [
            a
            for i, a in enumerate(base)
            if a != "--seed" and base[i - 1 : i] != ["--seed"]
        ]
        # With a leaver, the host is not given a seed either: it picks a new one for the match, as from the menus, and sends it with
        # the Launch (#750), so that path is played too. The machines are compared with each other, so any seed will do; the host's
        # log names it ("launches the match (seed N)").
        # So is a match that is replayed: its recording alone has to give the seed.
        host = unseeded if leave or args.replay else base
        roles = [
            ("host", game_args, [*host, "--host", str(port), "--as-player", "0"]),
            (
                "join",
                replay_args(game_args),
                [*unseeded, "--join", f"127.0.0.1:{port}", "--as-player", "1"],
            ),
        ]
        if leave:
            roles.append(
                (
                    "leave",
                    replay_args(game_args),
                    [*unseeded, "--join", f"127.0.0.1:{port}", "--as-player", "2"],
                )
            )
        if relay:
            roles[0][2].extend(["--relay", relay])

        def submit(pool, role, role_args, extra):
            return pool.submit(
                play,
                name,
                role_args,
                seconds // 3 if role == "leave" else seconds,
                out / f"{name}.{role}.log",
                extra,
                {
                    "PROCYON_TRACE": str(out / f"{name}.{role}.trace.csv"),
                    "PROCYON_COMMANDS": str(out / f"{name}.{role}.commands.jsonl"),
                    "PROCYON_SYNC_DUMP": str(out / f"{name}.{role}.sync.csv"),
                    "PROCYON_RNG_TRACE": str(out / f"{name}.{role}.rng.txt"),
                }
                if os.environ.get("BATTLE_CHECK_TRACE")
                else {"PROCYON_COMMANDS": str(out / f"{name}.{role}.commands.jsonl")}
                if args.replay
                else {},
            )

        with ThreadPoolExecutor(len(roles)) as pool:
            if not relay:
                futures = [submit(pool, *role) for role in roles]
                return [f.result() for f in futures]
            host_log = out / f"{name}.host.log"
            host_log.unlink(missing_ok=True)
            hosting = submit(pool, *roles[0])
            code = wait_for_code(host_log, hosting)
            if code is None:
                return [hosting.result(), "the host's log names no relay game code"]
            role, role_args, extra = roles[1]
            extra = [
                a for a in extra if not a.startswith("127.0.0.1:") and a != "--join"
            ]
            joining = submit(
                pool, role, role_args, [*extra, "--join-code", code, "--relay", relay]
            )
            return [hosting.result(), joining.result()]

    def play_menus(name, seconds, relay, report=False):
        """Plays the network menus on two machines at once through the relay at `relay` (the "menus" expectation); returns both logs.
        `report`: the joining machine's hash differs from tick 60 on, and both send the report they are offered."""

        def env(role):
            if not report:
                return {}
            return {"PROCYON_SEND_REPORT": "1"} | (
                {"PROCYON_DESYNC_AT": "60"} if role == "join" else {}
            )

        with ThreadPoolExecutor(2) as pool:
            futures = [
                pool.submit(
                    play,
                    name,
                    [],
                    seconds,
                    out / f"{name}.{role}.log",
                    ["--script", f"net-play-{role}", "--relay", relay],
                    env(role),
                )
                for role in ("host", "join")
            ]
            return [f.result() for f in futures]

    def play(name, game_args, seconds, log, extra, env_extra):
        """Plays one scenario in its own display and scratch XDG_DATA_HOME; returns the log text."""
        with tempfile.TemporaryDirectory() as xdg:
            # A scratch XDG_DATA_HOME (default bindings, no saves, silent) and X11, as tools/autoplay.py.
            silent_data_home(xdg)
            env = game_env(
                xdg,
                launch,
                **{
                    "PROCYON_OVERLAY": str(Path(xdg) / "overlay"),
                    "PROCYON_REPORT": str(seconds),
                    **env_extra,
                },
            )
            cmd = [
                *launch.prefix,
                str(game),
                *game_args,
                "--speed",
                str(args.speed),
                *extra,
            ]
            # Wall-clock cap for a hung run (below ~10 fps the game runs slower than asked; a fixed-step run needs one frame per tick); a timeout reports no battle.
            run_logged(cmd, log, env, seconds * (4 if extra else 1) + 120, launch.mode)
        return gamelog.read(
            log,
            r"panicked at|battle report|desync at tick|the match (?:cannot start|ends)"
            r"|net-play-\w+: the match started|hosting through the relay|the relay joined this machine"
            r"|report: |--fire-rule|--start-at",
        )

    start = time.monotonic()
    with ThreadPoolExecutor(jobs) as pool:
        # Results print in the order the runs finish.
        futures = [pool.submit(run, s) for s in chosen]
        results = []
        for f in as_completed(futures):
            results.append(f.result())
            print(results[-1][1], flush=True)
    failed = sum(not passed for passed, _ in results)
    print(
        f"battle_check: {len(results) - failed} ok, {failed} FAIL in {time.monotonic() - start:.0f}s (jobs {jobs})"
    )
    if failed:
        sys.exit(f"{failed} battle scenario(s) failed; logs: {out}")


if __name__ == "__main__":
    main()

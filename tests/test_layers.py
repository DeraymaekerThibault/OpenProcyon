"""Presentation layers stay separate (docs/development.md "Layers"): shared code never reaches into a view, views never into each other."""

import re
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / "game" / "src"
# The binary's views; other presentations live in their own crates.
VIEWS = ("classic", "layout")


def uses(path: Path, view: str) -> bool:
    # `crate::classic`, `classic::plugin`, `use crate::classic::{...}` ...; comments are ignored.
    code = "\n".join(line.split("//")[0] for line in path.read_text().splitlines())
    return re.search(rf"\b{view}::", code) is not None


# Building UI widgets is drawing: shared code may only tag, fill and show widgets a view spawned. Allowed: the retail-art
# helpers every view uses (sprites.rs) and the F1 debug text (lib.rs).
WIDGETS = re.compile(
    r"\bNode \{|\bImageNode::new|\bText::new|\bBackgroundColor\(|\bTextFont \{|\bText2d\b"
)
DRAWS_OK = {Path("sprites.rs"), Path("lib.rs")}


def code_without_tests(path: Path) -> str:
    """Code without comments and without `#[cfg(test)] mod ... { }` blocks (tests may build widgets to drive systems)."""
    code = "\n".join(line.split("//")[0] for line in path.read_text().splitlines())
    while (
        start := re.search(r"#\[cfg\(test\)\]\n(pub )?mod \w+ \{", code)
    ) is not None:
        start = start.start()
        depth, i = 0, code.index("{", start)
        while True:
            depth += {"{": 1, "}": -1}.get(code[i], 0)
            if depth == 0:
                break
            i += 1
        code = code[:start] + code[i + 1 :]
    return code


# Simulation modules (#369 phase 2): what they decide is the same on every machine of a lock-step match, so they never read the
# local player's view state: the view's ship marker (`PlayerShip`), the local fleet and selection (`Fleets.local`/`selected`) or the
# old global target (`combat::Target`), or the alliance table seen from the local player's side (`alliance::Viewer`, phase 3 A).
# A human's ship is `commands::Commander`, a human player is `commands::Players`.
SIMULATION = (
    "ship.rs", "ship/", "combat/", "collision.rs", "collision/", "docking.rs", "boarding.rs", "boarding/",
    "scenario/outcome.rs", "rules/", "cloak.rs", "dragons.rs", "lifeboats.rs", "blackhole.rs", "nebula.rs", "victory.rs",
    "environment.rs", "crew_arms.rs", "crew_arms/", "alliance.rs", "commands.rs",
)  # fmt: skip
VIEW_STATE = re.compile(
    r"\bPlayerShip\b|\bcombat::Target\b|\bfleets\b[^;\n]{0,40}?\.(?:local|selected)\b|\bViewer\b"
)
# The functions in those modules that may: the local player's input, the view's own systems, dev and smoke hooks acting as the
# local player, the marker's own bookkeeping, and the no-table fallbacks of unit-test worlds. (file, function): why.
VIEW_STATE_OK = {
    ("alliance.rs", "update"): "the alliance roster panel's rows (view)",
    ("boarding.rs", "dev_board"): "dev hook --script board",
    (
        "boarding.rs",
        "status",
    ): "the boarding menu's state for the local player's ship (view)",
    (
        "boarding/fight.rs",
        "handle_messages",
    ): "the local ship's crew line (cosmetic generator)",
    ("boarding/fight.rs", "fights"): "the local ship's crew lines (cosmetic generator)",
    (
        "boarding/grapple.rs",
        "hook_flight",
    ): "the local ship's 'grappled' line (cosmetic generator)",
    ("boarding/grapple.rs", "cancel_grapple_order"): "the local player's Backspace",
    ("cloak.rs", "cloak_smoke"): "smoke hook",
    ("cloak.rs", "fade"): "the hull's fade for the local player's side (view)",
    (
        "combat/gunnery.rs",
        "fire",
    ): "the shell's friendly/enemy look (presentation only)",
    (
        "combat/islands.rs",
        "base_fire",
    ): "the shell's friendly/enemy look (presentation only)",
    ("docking.rs", "markers"): "the dock points' marker effect (view)",
    ("docking.rs", "Dockees"): "click picking of the local player's dock (input)",
    ("docking.rs", "hostile_base"): "click picking of the local player's dock (input)",
    ("docking.rs", "viewer"): "click picking of the local player's dock (input)",
    ("combat/asteroid.rs", "asteroid_demo"): "dev hook",
    (
        "combat/fuse.rs",
        "fused_banks",
    ): "the banks whose icon pulses and sets shells off for the local player (HUD state, #257)",
    ("combat/mod.rs", "draw"): "the view's target marker",
    ("commands.rs", "commander_set"): "the marker follows the local Commander",
    ("commands.rs", "commander_removed"): "the marker follows the local Commander",
    ("crew_arms.rs", "screen"): "the campaign crew screen (view)",
    ("docking.rs", "cancel_input"): "the local player's Backspace",
    ("environment.rs", "sensor_smoke"): "smoke hook",
    (
        "environment.rs",
        "refresh_sensors",
    ): "the primary for the player's view (sees_now); the sight test itself takes its observer",
    (
        "rules/systems/dev_console.rs",
        "run",
    ): "the developer console acts as the local player",
    ("ship.rs", "is_human_ship"): "the fallback of a world without a players table",
    ("ship.rs", "promote"): "only the local player's selection follows a P",
    ("ship.rs", "reconcile_fleets"): "the local selection stays on a live ship",
}


def view_state_reads(path: Path):
    """(function, text) of each view-state read in `path` outside tests, `use` lines and the marker's own definition."""
    code = code_without_tests(path)
    code = re.sub(r"^\s*use [^;]*;", "", code, flags=re.MULTILINE)
    code = re.sub(r"pub struct PlayerShip;", "", code)
    code = re.sub(r"pub struct Viewer\b|\bimpl\b[^{\n]*\bViewer\b", "", code)
    for m in VIEW_STATE.finditer(code):
        fns = re.findall(r"\b(?:fn|struct) (\w+)", code[: m.start()])
        yield (fns[-1] if fns else "-"), m[0]


# One helm per ship (#288): a ship's course, heading goal, engine order and throttle (`Ship::waypoints`, `goal`, `order`, `throttle`) are
# written by the helm (helm.rs, helm/: `steer`, and the movement interface the routines and the rules call) and only these others.
# file (or folder/): why.
STEERING = re.compile(
    r"\.(?:waypoints|goal|order|throttle)\b[^;=\n]*\)\s*=(?![=>])"  # in a tuple: (ship.goal, ship.order) = ...
    r"|\.waypoints\.(?:clear|push|insert|remove|retain|truncate|drain|extend|pop)\("
    r"|\.(?:set_course|add_waypoint)\("
    r"|(?<!mission)\.(?:waypoints|goal|order|throttle)\s*(?:\[[^\]]*\]\s*)?[-+*/]?=(?![=>])"  # a write: =, indexed or compound
    r"|&mut [\w.]*\.(?:waypoints|goal|order|throttle)\b"  # handed out: mem::take(&mut ship.waypoints)
    r"|\.(?:waypoints|goal|order|throttle)\.(?:take|replace|last_mut|first_mut|iter_mut|dedup|splice|swap|sort)\w*\("
)
STEERS_OK = {
    "helm.rs": "the helm and its movement interface",
    "helm/": "the helm",
    "ship.rs": "the ship's own course setters, the fleet's formation commands, a promoted ship's speed, the follower's station",
    "commands.rs": "the player's speed buttons",
    "collision.rs": "the waypoint follower's arrival and the collision avoider's detour",
    "boarding/fight.rs": "boarding's own routines",
    "lifeboats.rs": "a new boat's drift course",
    "dragons.rs": "a dragon's own follower (no ship)",
    "environment/swim.rs": "a whale's own throttle (no ship)",
    "scenario/script.rs": "dev scripts acting as the player",
    "smoke/": "smoke scripts acting as the player",
}


def is_test_file(rel: str) -> bool:
    name = rel.rsplit("/", 1)[-1]
    return name == "tests.rs" or name.endswith("_tests.rs") or name.startswith("tests_")


class Layers(unittest.TestCase):
    def test_only_the_helm_steers(self):
        for path in sorted(SRC.rglob("*.rs")):
            rel = path.relative_to(SRC).as_posix()
            if is_test_file(rel) or any(
                rel == s or (s.endswith("/") and rel.startswith(s)) for s in STEERS_OK
            ):
                continue
            found = STEERING.search(code_without_tests(path))
            self.assertIsNone(
                found,
                f"{rel} writes a ship's steering ({found and found[0]}): go through the helm (helm.rs) or list it in STEERS_OK",
            )

    def test_the_steering_guard_finds_a_write(self):
        code = (
            "ship.order = EngineOrder::Stop;\nif s.order == o.order => {}\nms.mission.throttle = x;\nsh.waypoints.clear();\n"
            "(ship.goal, ship.order) = (None, o);\nassert_eq!(f(s.order), o);\n"
            "let c = std::mem::take(&mut s.ship.waypoints);\nship.waypoints[0] = p;\nship.goal.take();\nship.throttle -= 0.1;\n"
        )
        self.assertEqual(
            [m[0] for m in STEERING.finditer(code)],
            [
                ".order =",
                ".waypoints.clear(",
                ".goal, ship.order) =",
                "&mut s.ship.waypoints",
                ".waypoints[0] =",
                ".goal.take(",
                ".throttle -=",
            ],
        )

    def test_simulation_does_not_read_the_local_players_view_state(self):
        for path in sorted(SRC.rglob("*.rs")):
            rel = path.relative_to(SRC).as_posix()
            if rel.endswith("tests.rs") or not any(
                rel == s or (s.endswith("/") and rel.startswith(s)) for s in SIMULATION
            ):
                continue
            for fn, text in view_state_reads(path):
                self.assertIn(
                    (rel, fn),
                    VIEW_STATE_OK,
                    f"{rel} `{fn}` reads {text!r}: simulation keys on commands::Commander / Players, not the local view",
                )

    def test_the_view_state_guard_finds_a_read(self):
        code = "fn decide(q: Query<&Ship, With<PlayerShip>>) {}\nfn other(fleets: Res<Fleets>) { let o = fleets.local.clone(); }"
        found = [
            re.findall(r"\bfn (\w+)", code[: m.start()])[-1]
            for m in VIEW_STATE.finditer(code)
        ]
        self.assertEqual(found, ["decide", "other"])

    def test_shared_code_does_not_build_widgets(self):
        for path in SRC.rglob("*.rs"):
            rel = path.relative_to(SRC)
            if rel.parts[0] in VIEWS or rel == Path("main.rs") or rel in DRAWS_OK:
                continue
            found = WIDGETS.search(code_without_tests(path))
            self.assertIsNone(
                found,
                f"{rel} builds a UI widget ({found and found[0]}); spawn it in a view",
            )

    def test_shared_code_does_not_use_a_view(self):
        for path in SRC.rglob("*.rs"):
            rel = path.relative_to(SRC)
            if rel.parts[0] in VIEWS or rel == Path(
                "main.rs"
            ):  # main.rs picks the view
                continue
            for view in VIEWS:
                self.assertFalse(uses(path, view), f"{rel} uses {view}/")

    def test_views_do_not_use_each_other(self):
        for view in VIEWS:
            for other in VIEWS:
                if other == view:
                    continue
                for path in (SRC / view).rglob("*.rs"):
                    self.assertFalse(
                        uses(path, other), f"{path.relative_to(SRC)} uses {other}/"
                    )


if __name__ == "__main__":
    unittest.main()

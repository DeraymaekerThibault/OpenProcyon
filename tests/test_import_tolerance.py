"""Importer must not abort on incomplete installs or malformed mod files. All inputs are synthetic."""

import json
import struct
import tempfile
import unittest
from collections import defaultdict
from pathlib import Path
from unittest import mock

from tools import (
    export_asteroids,
    export_bases,
    export_collision,
    export_combat,
    export_saves,
    importlog,
)
from tools.export_campaign import parse_mission
from tools.gamefs import ci_files
from tools.mdb import MdbError
from tools.mdb import parse as parse_mdb
from tools.mdb_to_glb import convert
from tools.wot import parse_text

RULES = "00000001 World Rules\n{\n}\n"


def sized(b):
    return struct.pack("<I", len(b)) + b


def mdb_bytes():
    """A one-triangle MDB with one texture."""
    verts = b"".join(
        sized(struct.pack("<7fI", *p, 0, 0, 0, 0, 0xFFFFFFFF))
        for p in ((0, 0, 0), (1, 0, 0), (0, 1, 0))
    )
    model = struct.pack("<II", 0, 3) + verts
    model += struct.pack("<I", 1) + sized(struct.pack("<4H", 0, 1, 2, 0))
    model += struct.pack("<I", 0)
    tex = struct.pack("<I", 5) + b"a.tga" + bytes(67)
    return (
        struct.pack("<4I", 0, 0, 0, 1)
        + sized(model)
        + struct.pack("<I", 1)
        + sized(tex)
    )


# Mods ship placeholder layers of a few hundred bytes whose header claims far more.
TRUNCATED = struct.pack("<5I", 0, 0, 0, 1, 100)


def glb_mesh_names(glb):
    (n,) = struct.unpack_from("<I", glb, 12)
    return [m["name"] for m in json.loads(glb[20 : 20 + n])["meshes"]]


class ImportTolerance(unittest.TestCase):
    def test_missing_directory_is_empty(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(ci_files(Path(d) / "SavedGames", "*.twt"), [])

    def saves(self, files):
        with tempfile.TemporaryDirectory() as d:
            root, out = Path(d) / "game", Path(d) / "out"
            for name in files:
                (root / "SavedGames").mkdir(parents=True, exist_ok=True)
                (root / "SavedGames" / name).write_text("")
            root.mkdir(exist_ok=True)
            export_saves.main(root, out)
            return sorted(p.name for p in (out / "saves").iterdir())

    def test_saves_without_any_snapshot(self):
        self.assertIn("mission13.json", self.saves([]))

    def test_saves_without_mission_12(self):
        self.assertIn("mission13.json", self.saves(["Mission 05.twt"]))

    def test_nine_digit_block_header(self):
        _, diagnostics = parse_text("000000059 Group\n{\n}\n", "x.twt")
        self.assertEqual(diagnostics, [])

    def test_stray_closing_brace_is_tolerated(self):
        parse_mission(RULES + "}\n}\n")

    def test_truncated_mdb_raises_mdb_error(self):
        with self.assertRaises(MdbError):
            parse_mdb(struct.pack("<5I", 0, 0, 0, 1, 100))

    def test_gun_with_unreadable_model_leaves_no_definition(self):
        # Two mounts of one gun whose model fails: the second must not reuse a half-built (visual-less) definition.
        mounts = [("m", "A", "Gun_X,90,Port"), ("m", "B", "Gun_X,90,Port")]
        with mock.patch.multiple(
            export_combat,
            load=mock.DEFAULT,
            scene_name=mock.Mock(return_value="S"),
            hardpoints=mock.Mock(return_value=[]),
            parse_scene_file=mock.Mock(return_value=[]),
            ci_file=mock.DEFAULT,
            associations=lambda _, kind: mounts if kind == "GunPlacement" else [],
            flat=lambda _: defaultdict(float, {"BulletTypeName_Primary": "B"}),
            gun_visual=mock.Mock(side_effect=MdbError("truncated")),
            base_safe_physics=mock.Mock(return_value={}),
            lifeboat_fields=mock.Mock(return_value={}),
            render_radius=mock.Mock(return_value=None),
        ):
            j = export_combat.export("root", "Ship_X", "out")
        self.assertEqual(j["gun_defs"], {})
        self.assertEqual(j["guns"], [])
        self.assertEqual(len(j["skipped_guns"]), 2)

    def test_render_only_base_is_scenery_not_a_failed_export(self):
        # Base_Cresentia (#557): no guns and no damage sections, drawn from its scene GLB. It must not reach the class export,
        # whose sphere fallback needs sections, nor show as a skipped file. A gunless base with a section is still exported.
        kinds = {"Base_Scenery": [], "Base_Gate": ["DamageSection"]}
        with tempfile.TemporaryDirectory() as d:
            wdir = Path(d) / "data/weapons"
            wdir.mkdir(parents=True)
            for f in ("guns.json", "bullets.json"):
                (wdir / f).write_text("{}")
            exported = mock.Mock(
                return_value=dict(guns=[], sections=[], gun_defs={}, bullets={})
            )
            importlog.start()
            with mock.patch.multiple(
                export_bases,
                ci_files=lambda _, p: [
                    Path(f"{n}.wot") for n in kinds if p == "Base_*.wot"
                ],
                load=lambda _, name: kinds[name],
                associations=lambda nodes, kind: [kind] if kind in nodes else [],
                export=exported,
            ):
                export_bases.export_bases("root", d)
        self.assertEqual([c.args[1] for c in exported.call_args_list], ["Base_Gate"])
        self.assertEqual(importlog.count(importlog.SKIPPED), 0)

    def layers(self, files):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root = Path(d.name)
        (root / "BD_Meshes").mkdir()
        for name, data in files.items():
            (root / "BD_Meshes" / name).write_bytes(data)
        importlog.start()
        return root

    def test_truncated_layer_is_left_out_of_the_model(self):
        root = self.layers({"S_Layer0.mdb": mdb_bytes(), "S_Layer1.mdb": TRUNCATED})
        self.assertEqual(glb_mesh_names(convert(root, "S")), ["S_Layer0"])
        self.assertEqual(importlog.count(importlog.DEGRADED), 1)

    def test_model_without_a_readable_layer_fails(self):
        root = self.layers({"S_Layer0.mdb": TRUNCATED})
        with self.assertRaises(MdbError):
            convert(root, "S")

    def test_unreadable_box_tree_leaves_the_layer_out(self):
        root = self.layers({"S_Layer0.mdb": TRUNCATED})
        self.assertEqual(export_collision.layers(root, "S"), [])
        self.assertEqual(importlog.count(importlog.DEGRADED), 1)

    def test_unreadable_asteroid_is_skipped_and_unlinked(self):
        defs = {
            "Asteroid_Big": dict(scene="Big", children=["Asteroid_Gold"] + [""] * 9),
            "Asteroid_Gold": dict(scene="Gold", children=[""] * 10),
        }
        with tempfile.TemporaryDirectory() as d:
            root, out = Path(d) / "game", Path(d) / "out"
            (root / "WorldObjects").mkdir(parents=True)
            for name in defs:
                (root / "WorldObjects" / f"{name}.wot").write_text(name)
            importlog.start()

            def scene(_, name):
                if name == "Gold":
                    raise ValueError("MSB: expected tag 'ID'")
                return b"glb"

            with mock.patch.multiple(
                export_asteroids,
                definition=lambda text: defs[text],
                convert_scene=scene,
            ):
                export_asteroids.export(root, out)
            got = json.loads((out / "data/asteroids.json").read_text())
        self.assertEqual(list(got), ["Asteroid_Big"])
        self.assertEqual(got["Asteroid_Big"]["children"][0], "")
        self.assertEqual(importlog.count(importlog.SKIPPED), 1)


if __name__ == "__main__":
    unittest.main()

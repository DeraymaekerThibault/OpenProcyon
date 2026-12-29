import os
import struct
import tempfile
import unittest
from pathlib import Path

from tools.msb import parse


def s(text):
    return struct.pack("<I", len(text)) + text.encode()


def node(nid, parent, name, floats, kind="", label=""):
    b = struct.pack("<IIIiII", 2, nid, 5, parent, 6, 0) + struct.pack("<I", 1) + s(name)
    b += struct.pack("<I3I", 7, 0, 0, 0)
    b += b"".join(struct.pack("<If", 8, f) for f in floats)
    b += struct.pack("<II", 9, 1)
    if kind:
        b += (
            struct.pack("<II", 10, 5)
            + struct.pack("<I", 11)
            + s(kind)
            + struct.pack("<I", 12)
            + s(label)
        )
    return b


class MsbTests(unittest.TestCase):
    def test_nodes_and_noise(self):
        data = (
            b"\xaa" * 20
            + node(1, -1, "root", [0] * 6)
            + b"\x00" * 8
            + node(2, 1, "m", [1, 2, 3, 1.5, 0, 0], "GunPlacement", "Port_X")
        )
        a, b = parse(data)
        self.assertEqual((a.id, a.parent, a.kind), (1, -1, ""))
        self.assertEqual(
            (b.id, b.parent, b.pos, b.kind, b.label),
            (2, 1, (1.0, 2.0, 3.0), "GunPlacement", "Port_X"),
        )
        self.assertAlmostEqual(b.rot[0], 1.5)


class NestedChild(unittest.TestCase):
    def test_child_nested_in_the_kind_block_is_its_own_node(self):
        # Vanilla AsteroidXlarge: the root's 0a/0b block holds the layer node instead of a kind string.
        child = node(2, 1, "ASTEROIDS_XLarge_Layer1", [0] * 6)
        block = (
            struct.pack("<II", 10, 5)
            + struct.pack("<I", 11)
            + s(child.decode("latin-1"))
            + struct.pack("<I", 12)
            + s("")
        )
        root = node(1, -1, "XLargeAsteroid_NULL", [0] * 6) + block
        names = [(n.name, n.kind) for n in parse(root)]
        self.assertEqual(
            names, [("XLargeAsteroid_NULL", ""), ("ASTEROIDS_XLarge_Layer1", "")]
        )


class SceneLayers(unittest.TestCase):
    def test_layers_named_by_the_scene_when_the_prefix_differs(self):
        # Vanilla Silver: scene PirateSilverShip, meshes JohnSilverShip_Layer*.mdb (Damage variants are added later by convert).
        from tools.mdb_to_glb import scene_layers

        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "BD_MeshScenes").mkdir()
            (root / "BD_Meshes").mkdir()
            names = [
                "JohnSilverShip_Layer10",
                "JohnSilverShip_Layer2",
                "JohnSilverShipDamage_Layer2",
                "JohnSilverShip_Layer2",
                "Gun_Null",
            ]
            msb = b"".join(node(i + 1, -1, n, [0] * 6) for i, n in enumerate(names))
            (root / "BD_MeshScenes/PirateSilverShip.msb").write_bytes(msb)
            for n in (
                "JohnSilverShip_Layer2",
                "JohnSilverShip_Layer10",
                "JohnSilverShipDamage_Layer2",
            ):
                (root / "BD_Meshes" / f"{n}.mdb").write_bytes(b"")
            got = [p.name for p in scene_layers(root, "PirateSilverShip")]
        self.assertEqual(
            got, ["JohnSilverShip_Layer2.mdb", "JohnSilverShip_Layer10.mdb"]
        )


class ModelFrame(unittest.TestCase):
    def test_a_layer_sits_at_its_position_minus_its_pivot_and_carries_its_children(
        self,
    ):
        # The Navy Tug's numbers: every hull layer has pivot z -4.61, so the hull and the gun on it rise 4.61; the tow point
        # under the root keeps its own position.
        from tools.mdb_to_glb import place, scene_poses
        from tools.msb import Node

        nodes = [
            Node(0, -1, "Navy Tug MASTER NULL", (0, 0, 0), (0, 0, 0)),
            Node(
                17,
                0,
                "NavyTugShip_Layer1",
                (0.06, 0, 0),
                (0, 0, 0),
                "DamageSection",
                "bow",
                (0, 0.11, -4.61),
            ),
            Node(
                13,
                17,
                "Forward_Medmount",
                (-0.06, 4.21, -1.64),
                (0, 0, 0),
                "GunPlacement",
            ),
            Node(1, 0, "front_tow", (0, 4.35, 1.45), (0, 0, 0), "ToweePoint"),
        ]
        at = scene_poses(nodes)
        for got, want in (
            (at[0].t, (0, 0, 0)),
            (at[17].t, (0.06, -0.11, 4.61)),
            (place(at, nodes[2]), (0, 4.10, 2.97)),
            (place(at, nodes[3]), (0, 4.35, 1.45)),
        ):
            for a, b in zip(got, want, strict=True):
                self.assertAlmostEqual(a, b, places=6)

    def test_a_turned_layer_sits_at_its_position_minus_its_turned_pivot(self):
        # #964: a layer with pivot (2, 0, 0) and rest yaw 90 degrees sits at its position minus the turned pivot (yaw turns
        # starboard to forward), and a child follows its shift and turn. With `root`, the scene root's own offset moves it all.
        import math

        from tools.mdb_to_glb import place, scene_poses
        from tools.msb import Node

        nodes = [
            Node(0, -1, "root", (0, 0, 0), (0, 0, 0), pivot=(0, 1.5, -1.0)),
            Node(1, 0, "Arm_Layer1", (5, 0, 0), (math.pi / 2, 0, 0), pivot=(2, 0, 0)),
            Node(2, 1, "Tip", (1, 0, 0), (0, 0, 0), "GunPlacement"),
        ]
        for root, shift in ((False, (0, 0, 0)), (True, (0, -1.5, 1.0))):
            at = scene_poses(nodes, root)
            for got, want in (
                (at[1].t, (5, -2, 0)),
                (at[1].apply((2, 0, 0)), (5, 0, 0)),  # the pivot sits on the position
                (place(at, nodes[2]), (5, -1, 0)),
            ):
                want = tuple(w + s for w, s in zip(want, shift, strict=True))
                for a, b in zip(got, want, strict=True):
                    self.assertAlmostEqual(a, b, places=6, msg=(root, got))
            for a, b in zip(at[2].turn((1, 0, 0)), (0, 1, 0), strict=True):
                self.assertAlmostEqual(a, b, places=6)  # the child is turned with it
            self.assertAlmostEqual(at[2].yaw(), math.pi / 2, places=6)


@unittest.skipUnless(os.environ.get("PROCYON_GAME_ROOT"), "needs PROCYON_GAME_ROOT")
class LocalMsbTests(unittest.TestCase):
    def test_cutter_hardpoints(self):
        from pathlib import Path

        from tools.mdb_to_glb import hardpoints

        hp = hardpoints(os.environ["PROCYON_GAME_ROOT"], "NavyCutterShip")
        from tools.msb import parse as P

        ids = [
            n.id
            for n in P(
                (
                    Path(os.environ["PROCYON_GAME_ROOT"])
                    / "BD_MeshScenes/NavyCutterShip.msb"
                ).read_bytes()
            )
        ]
        self.assertEqual(ids, list(range(26)))
        self.assertEqual(sum(n.kind == "GunPlacement" for n, _ in hp), 10)
        mid = next(p for n, p in hp if n.label == "Port_Medmount1")
        self.assertLess(mid[0], 0)  # port is -x

    def test_tug_hull_points_rise_with_its_layers_pivot(self):
        from tools.mdb_to_glb import hardpoints

        hp = {
            n.name: p
            for n, p in hardpoints(os.environ["PROCYON_GAME_ROOT"], "NavyTugShip")
        }
        self.assertAlmostEqual(
            hp["Forward_Medmount"][2], -1.64 + 4.61, places=2
        )  # on Layer1: moves with the hull
        self.assertAlmostEqual(
            hp["front_tow"][2], 1.45, places=2
        )  # under the root: its own position


if __name__ == "__main__":
    unittest.main()

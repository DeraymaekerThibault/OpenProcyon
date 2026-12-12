import json
import os
import struct
import unittest

from tools.mdb import MdbError, parse


def rec(payload):
    return struct.pack("<I", len(payload)) + payload


def synthetic(bad_index=False, color=0xFFFFFFFF, address=(0, 0), flag=None):
    """One model of three vertices (the first coloured `color`), one material; `flag` adds the record stream's tag table with
    the translucency byte before it."""
    verts = b"".join(
        rec(
            struct.pack("<8f", x, 0, 0, 0, 0, 0, 0, 0)[:28]
            + struct.pack("<I", color if x == 0 else 0xFFFFFFFF)
        )
        for x in (0, 1, 2)
    )
    faces = rec(struct.pack("<4H", 0, 1, 9 if bad_index else 2, 0))
    model = (
        struct.pack("<II", 7, 3)
        + verts
        + struct.pack("<I", 1)
        + faces
        + struct.pack("<I", 0)
    )
    name = b"wood.tga\0"
    mat = rec(
        struct.pack("<I", len(name)) + name + b"\0" * 64 + struct.pack("<2I", *address)
    )
    tail = (
        b"" if flag is None else bytes([flag]) + struct.pack("<II", 1, 8) + b"MeshData"
    )
    return (
        struct.pack("<4I", 0, 0, 0, 1) + rec(model) + struct.pack("<I", 1) + mat + tail
    )


class MdbTests(unittest.TestCase):
    def test_synthetic(self):
        m = parse(synthetic())
        self.assertEqual(m.textures, ["wood.tga"])
        self.assertEqual(m.models[0].id, 7)
        self.assertEqual([v.pos[0] for v in m.models[0].vertices], [0, 1, 2])
        self.assertEqual(m.models[0].faces, [(0, 1, 2, 0)])

    def test_vertex_colour_addressing_and_translucency(self):
        from tools.mdb import vertex_rgba

        m = parse(synthetic(color=0xFF102030, address=(2, 1), flag=1))
        self.assertEqual(
            vertex_rgba(m.models[0].vertices[0].color),
            (0x30, 0x20, 0x10, 0xFF),
            "bytes R, G, B, A",
        )
        self.assertEqual(m.address, [(2, 1)], "U clamp, V mirror")
        self.assertTrue(m.translucent)
        self.assertFalse(parse(synthetic(flag=0)).translucent)
        self.assertFalse(parse(synthetic()).translucent, "no tag table: opaque")

    def test_glb_carries_vertex_colours_samplers_and_blending(self):
        import tempfile
        from pathlib import Path

        from PIL import Image

        from tools.mdb_to_glb import convert, srgb_to_linear

        def glb_json(raw, alpha):
            with tempfile.TemporaryDirectory() as d:
                (Path(d) / "BD_Meshes").mkdir()
                (Path(d) / "BD_Textures").mkdir()
                (Path(d) / "BD_Meshes" / "Thing_Layer1.mdb").write_bytes(raw)
                Image.new("RGBA", (4, 4), (200, 200, 200, alpha)).save(
                    Path(d) / "BD_Textures" / "wood.dds"
                )
                glb = convert(d, "Thing")
            n = struct.unpack_from("<I", glb, 12)[0]
            return json.loads(glb[20 : 20 + n]), glb[20 + n + 8 :]

        g, blob = glb_json(synthetic(color=0xFF102030, address=(2, 1), flag=1), 128)
        prim = g["meshes"][0]["primitives"][0]
        acc = g["accessors"][prim["attributes"]["COLOR_0"]]
        view = g["bufferViews"][acc["bufferView"]]
        first = struct.unpack_from("<4f", blob, view["byteOffset"])
        expected = (
            srgb_to_linear(0x30 / 255),
            srgb_to_linear(0x20 / 255),
            srgb_to_linear(0x10 / 255),
            1.0,
        )
        self.assertEqual(
            [round(x, 5) for x in first], [round(x, 5) for x in expected], "linear RGBA"
        )
        mat = g["materials"][prim["material"]]
        texture = g["textures"][
            mat["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        ]
        self.assertEqual(
            g["samplers"][texture["sampler"]], {"wrapS": 33071, "wrapT": 33648}
        )
        self.assertEqual(
            mat["alphaMode"], "BLEND", "translucent mesh, see-through texels"
        )
        g, _ = glb_json(synthetic(flag=1), 255)
        prim = g["meshes"][0]["primitives"][0]
        self.assertNotIn(
            "COLOR_0", prim["attributes"], "all white: no colour attribute"
        )
        self.assertNotIn(
            "alphaMode",
            g["materials"][prim["material"]],
            "an opaque texture draws opaque, translucent mesh or not",
        )
        self.assertNotIn("samplers", g, "wrap is glTF's default")
        g, _ = glb_json(synthetic(), 128)
        self.assertEqual(
            g["materials"][0]["alphaMode"],
            "MASK",
            "see-through texels on an opaque mesh: alpha test",
        )

    def test_rejects_bad_index_and_truncation(self):
        with self.assertRaises(MdbError):
            parse(synthetic(bad_index=True))
        with self.assertRaises(MdbError):
            parse(synthetic()[:-5])

    def test_packed_normal(self):
        import math

        from tools.mdb import Vertex, normal

        def n(az, el):
            return [
                round(c, 6) + 0.0
                for c in normal(Vertex((0, 0, 0), (0, 0), (az, el), 0))
            ]

        self.assertEqual(n(0, 0), [0, 1, 0])
        self.assertEqual(n(math.pi / 2, 0), [-1, 0, 0])
        self.assertEqual(n(0, math.pi / 2), [0, 0, 1])


@unittest.skipUnless(os.environ.get("PROCYON_GAME_ROOT"), "needs PROCYON_GAME_ROOT")
class LocalMdbTests(unittest.TestCase):
    def test_cutter_glb(self):
        from tools.mdb_to_glb import convert

        glb = convert(os.environ["PROCYON_GAME_ROOT"], "NavyCutterShip")
        n = struct.unpack_from("<I", glb, 12)[0]
        g = json.loads(glb[20 : 20 + n])
        self.assertEqual(
            len(g["meshes"]), 12
        )  # 6 layers + their retail-named Damage_ swap meshes
        self.assertEqual(len(g["images"]), 31)
        self.assertTrue(
            all(
                "NORMAL" in p["attributes"]
                for m in g["meshes"]
                for p in m["primitives"]
            )
        )


if __name__ == "__main__":
    unittest.main()

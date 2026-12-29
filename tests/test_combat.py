import os
import tempfile
import unittest


class DestructRecordTests(unittest.TestCase):
    def test_parses_effect_times_and_burst_point(self):
        from tools.export_combat import destruct_record

        self.assertEqual(
            destruct_record("{ Some_Chunk 1.5 1.6 ( 1.0 -2.0 3.0 ) }"),
            dict(fx="Some_Chunk", start=1.5, end=1.6, point=[1.0, 3.0, -2.0]),
        )
        self.assertIsNone(destruct_record("{ none 0 2 ( 1 2 3 ) }")["fx"])
        self.assertIsNone(destruct_record(None))
        self.assertIsNone(destruct_record("{ broken }"))


class RenderRadiusTests(unittest.TestCase):
    """The meteor radius (#977): mesh layer spheres merged one at a time."""

    def test_merge_grows_toward_the_smaller_sphere_or_keeps_the_larger(self):
        from tools.export_combat import merge_spheres

        self.assertEqual(
            merge_spheres(([0.0, 0.0, 0.0], 5.0), ([6.0, 0.0, 0.0], 3.0)),
            ([2.0, 0.0, 0.0], 7.0),
        )
        self.assertEqual(
            merge_spheres(([6.0, 0.0, 0.0], 3.0), ([0.0, 0.0, 0.0], 5.0)),
            ([2.0, 0.0, 0.0], 7.0),
        )
        inside = ([1.0, 0.0, 0.0], 2.0)
        self.assertEqual(merge_spheres(([0.0, 0.0, 0.0], 5.0), inside)[1], 5.0)

    def test_a_layer_sits_at_its_position_minus_its_pivot(self):
        from tools.export_combat import layer_sphere

        centre, r = layer_sphere(
            [(-1.0, -2.0, -0.65), (1.0, 2.0, -0.65), (0.0, 0.0, 1.35)],
            (0.0, 0.0, 0.65),
            (0.0, 0.0, 0.65),
        )
        self.assertEqual(centre, [0.0, 0.0, 0.35])
        self.assertAlmostEqual(r, (4 + 16 + 4) ** 0.5 / 2)
        self.assertEqual(
            layer_sphere([(0.0, 0.0, 0.0)], (0.0, 0.0, 0.65), (0.0, 0.0, 0.65))[0],
            [0.0, 0.0, 0.0],
        )


@unittest.skipUnless(os.environ.get("PROCYON_GAME_ROOT"), "needs PROCYON_GAME_ROOT")
class LocalCombatExportTests(unittest.TestCase):
    def test_base_mounts_stay_on_their_own_towers(self):
        from tools.export_combat import export

        with tempfile.TemporaryDirectory() as tmp:
            j = export(os.environ["PROCYON_GAME_ROOT"], "Base_SmugglersCamp", tmp)
        sections = {s["layer"]: s for s in j["sections"]}
        for gun in j["guns"]:
            lo, hi = sections[gun["parent_layer"]]["aabb"]
            self.assertTrue(lo[0] <= gun["pos"][0] <= hi[0])
            self.assertTrue(lo[1] <= gun["pos"][1] <= hi[1])
            self.assertLess(abs(gun["pos"][2] - hi[2]), 1.0)

    def test_mesh_layers_under_a_gun_part_are_drawn_with_it(self):
        # #709: the energy net's launcher hangs under its barrel and was left out, leaving only the mount
        import json
        import struct

        from tools.export_combat import gun_visual
        from tools.models import model_path

        with tempfile.TemporaryDirectory() as tmp:
            v = gun_visual(os.environ["PROCYON_GAME_ROOT"], "Gun_EnergyNet_Med", tmp)
            data = model_path(tmp, v["barrel"]).read_bytes()
        (length,) = struct.unpack_from("<I", data, 12)
        meshes = json.loads(data[20 : 20 + length])["meshes"]
        self.assertEqual(len(meshes), 2, "barrel and launcher")

    def test_rendered_bullets_carry_their_mesh(self):
        # #711: every bullet the original draws as a mesh gets its model, not only torpedoes and mines; effect-only bullets get none
        from tools.export_combat import bullet_record

        root = os.environ["PROCYON_GAME_ROOT"]
        with tempfile.TemporaryDirectory() as tmp:
            for name in (
                "Bullet_Plasma_Med",
                "Bullet_GravCharge",
                "Bullet_StarMortar",
                "Bullet_Torpedo",
                "Bullet_StarMine_Med",
            ):
                rec = bullet_record(root, name, tmp)
                self.assertTrue(rec.get("glb", "").endswith(".glb"), name)
                self.assertEqual("physics" in rec, name == "Bullet_Torpedo", name)
            self.assertNotIn("glb", bullet_record(root, "Bullet_CannonBall_Med", tmp))
            self.assertNotIn("glb", bullet_record(root, "Bullet_EnergyNet", tmp))

    def test_gravity_charge_mesh_takes_its_scene_yaw(self):
        # The charge's MSB node is yaw -pi/2 about up, so the authored starboard-long mesh lines up with flight.
        import json
        import math
        import struct
        from pathlib import Path

        from tools.export_combat import bullet_record
        from tools.models import model_path

        def glb_nodes(path):
            data = Path(path).read_bytes()
            off = 12
            while off + 8 <= len(data):
                clen, ctype = struct.unpack_from("<I4s", data, off)
                off += 8
                chunk = data[off : off + clen]
                off += clen
                if ctype == b"JSON":
                    return json.loads(chunk)["nodes"]
            self.fail(f"no JSON chunk in {path}")

        root = os.environ["PROCYON_GAME_ROOT"]
        with tempfile.TemporaryDirectory() as tmp:
            grav = bullet_record(root, "Bullet_GravCharge", tmp)
            torp = bullet_record(root, "Bullet_Torpedo", tmp)
            gnodes = glb_nodes(model_path(tmp, grav["glb"]))
            tnodes = glb_nodes(model_path(tmp, torp["glb"]))
        mesh = next(n for n in gnodes if n.get("mesh") is not None)
        yaw = -math.pi / 2
        expect = [0.0, math.sin(yaw / 2), 0.0, math.cos(yaw / 2)]
        rot = mesh.get("rotation", [0, 0, 0, 1])
        self.assertTrue(
            all(abs(a - b) < 1e-5 for a, b in zip(rot, expect, strict=True)), rot
        )
        tmesh = next(n for n in tnodes if n.get("mesh") is not None)
        self.assertNotIn("rotation", tmesh)

    def test_cutter(self):
        from tools.export_combat import export

        j = export(
            os.environ["PROCYON_GAME_ROOT"], "Ship_Navy_Cutter", tempfile.mkdtemp()
        )
        self.assertEqual(len(j["guns"]), 10)
        self.assertEqual(len(j["sections"]), 6)
        self.assertEqual(j["core_hp"], 200.0)
        self.assertEqual(j["scene"], "NavyCutterShip")
        chunks = [s["destruct"] for s in j["sections"]]
        self.assertTrue(all(c and c["end"] >= c["start"] for c in chunks))
        self.assertTrue(
            any(c["fx"] for c in chunks) and any(not c["fx"] for c in chunks)
        )
        debris = {s["label"]: s["debris"] for s in j["sections"]}
        self.assertIsNone(debris["Port_Mid_Hull_wood"], "mid hulls break off nothing")
        self.assertTrue(debris["Mast_2_cloth"]["model"].endswith(".glb"))
        self.assertGreater(
            debris["Mast_2_cloth"]["pivot"][2], 10.0, "the mast piece pivots high"
        )
        self.assertEqual(j["physics"]["MaxSpeed"]["value"], 8.055555)
        # mounts on a hull layer record which section carries them; the rear mount sits on the stern
        rear = next(g for g in j["guns"] if g["label"] == "Rear_LightMount")
        self.assertEqual(rear["parent_layer"], "NavyCutterShip_Layer2")
        self.assertEqual({g["gun"] for g in j["guns"]}, set(j["gun_defs"]))
        for s in j["sections"]:
            self.assertGreater(len(s["tris"]), 0)
            self.assertEqual(len(s["tris"]) % 9, 0)
        for b in j[
            "bullets"
        ].values():  # per-material damage must satisfy lower <= upper
            for lo, hi, crit, _fire, _strength in b["damage"].values():
                self.assertLessEqual(lo, hi)
                self.assertTrue(0 <= crit <= 1)
        # sounds: engine loops per order, gun fire, per-material impact pools (empty WOT slots dropped)
        self.assertEqual(
            j["engine_snd"],
            ["Engine_NAVY_MED", "Engine_NAVY_FULL", "Engine_NAVY_EMERGFULL"],
        )
        self.assertEqual(
            j["ring"], 0.65
        )  # Navy Cutter: selection ring = 65 % of the ship's radius
        self.assertEqual(
            j["gun_defs"]["Gun_CannonBall_Med"]["SoundName"], "Weapon_Cannon_FireMed"
        )
        med = j["bullets"]["Bullet_CannonBall_Med"]
        self.assertEqual(
            set(med["impact_snd"]),
            {"Wood", "Reinforced", "Iron", "Cloth", "Stone", "Dragon"},
        )
        self.assertEqual(
            med["impact_snd"]["Iron"],
            [f"Weapon_Cannon_Impact_MetalMed0{i}" for i in (1, 2, 3)],
        )


class GunVisualTests(unittest.TestCase):
    """The vertical pivot is usually a child of the root. When the pivot is the root, one mesh is the barrel."""

    def visual(self, nodes):
        from pathlib import Path
        from unittest import mock

        from tools.export_combat import gun_visual

        wot = [{"kind": "property", "name": "Mesh Scene Name", "value": "Scene"}]

        def ci_file(_folder, name):
            return Path(name)

        def ci_files(_folder, name):
            return [Path(name)]

        with (
            tempfile.TemporaryDirectory() as tmp,
            mock.patch("tools.export_combat.load", return_value=wot),
            mock.patch("tools.export_combat.parse_scene_file", return_value=nodes),
            mock.patch("tools.export_combat.ci_file", side_effect=ci_file),
            mock.patch("tools.export_combat.ci_files", side_effect=ci_files),
            mock.patch("tools.export_combat.convert", return_value=b"glb") as convert,
        ):
            return gun_visual("/game", "Gun_X", tmp), convert

    def test_a_root_pivot_is_the_barrel_only(self):
        # NovaMortar.msb: the root is the pivot (Gun_NovaMortar). A layer hung under it stays on that one barrel.
        from pathlib import Path

        from tools.msb import Node

        root = Node(
            1,
            -1,
            "NovaMortar",
            (0.0, 1.5, 0.2),
            (0.0, 0.0, 0.0),
            "GunVerticalPivotPlacement",
            "",
        )
        muzzle = Node(
            2, 1, "Muzzle", (0.0, 3.0, 0.2), (0.0, 0.0, 0.0), "GunMuzzlePlacement", ""
        )
        hose = Node(3, 1, "Hose", (0.0, 0.0, 0.0), (0.0, 0.0, 0.0), "", "")
        visual, convert = self.visual([root, muzzle, hose])
        self.assertNotIn("base", visual)
        self.assertEqual(visual["barrel"], "gun_NovaMortar.glb")
        self.assertEqual(visual["pivot"], [0.0, 1.5, 0.2])
        self.assertEqual(visual["muzzles"], [[0.0, 3.0, 0.2]])
        self.assertEqual(convert.call_count, 1)
        self.assertEqual(
            convert.call_args.kwargs["files"],
            [Path("NovaMortar.mdb"), Path("Hose.mdb")],
        )

    def test_a_child_pivot_keeps_the_base_and_the_barrel(self):
        # StarMortarHeavy.msb: pedestal root, pitching barrel as a child.
        from tools.msb import Node

        base = Node(1, -1, "StarMortar_Base", (0.0, 0.0, 0.0), (0.0, 0.0, 0.0), "", "")
        barrel = Node(
            2,
            1,
            "StarMortar_Barrel",
            (0.0, 0.4, 0.0),
            (0.0, 0.0, 0.0),
            "GunVerticalPivotPlacement",
            "",
        )
        visual, convert = self.visual([base, barrel])
        self.assertEqual(visual["base"], "gun_StarMortar_Base.glb")
        self.assertEqual(visual["barrel"], "gun_StarMortar_Barrel.glb")
        self.assertEqual(visual["pivot"], [0.0, 0.4, 0.0])
        self.assertEqual(convert.call_count, 2)

    def test_a_scene_with_no_pivot_is_a_base_only(self):
        from tools.msb import Node

        base = Node(1, -1, "Fixed", (0.0, 0.0, 0.0), (0.0, 0.0, 0.0), "", "")
        visual, convert = self.visual([base])
        self.assertEqual(visual["base"], "gun_Fixed.glb")
        self.assertNotIn("barrel", visual)
        self.assertEqual(visual["pivot"], [0.0, 0.0, 0.0])
        self.assertEqual(convert.call_count, 1)


@unittest.skipUnless(os.environ.get("PROCYON_GAME_ROOT"), "needs PROCYON_GAME_ROOT")
class CaseInsensitiveAssetTests(unittest.TestCase):
    def test_fastfrigate_mixed_case_scene(self):
        # WOT says NavyFastfrigateShip, files are NavyFastFrigateShip_*: Windows-era case mismatch
        from tools.export_combat import export

        j = export(
            os.environ["PROCYON_GAME_ROOT"], "Ship_Navy_FastFrigate", tempfile.mkdtemp()
        )
        self.assertGreater(len(j["sections"]), 0)


if __name__ == "__main__":
    unittest.main()

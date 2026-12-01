import json
import unittest

from imported import ASSETS, needs_assets


class SceneryExportTests(unittest.TestCase):
    @needs_assets
    def test_scene_origins_are_the_scene_roots(self):
        s = json.loads((ASSETS / "data/scenery.json").read_text())
        origin = {k: v["scene_origin"] for k, v in s.items()}
        # Mission 4's island hangs 57 below its map altitude; the Mission 2 bases sit as their docks did before (#642)
        self.assertEqual(origin["Island_Mega_01"], [0.0, 0.0, 57.0])
        self.assertAlmostEqual(origin["Base_AbandonedCamp"][2], -17.2, places=2)
        self.assertEqual(origin["Base_SmugglersCamp"], [0.0, 0.0, 27.0])
        self.assertEqual(origin["Base_Safetytown"], [0.0, 0.0, 2.0])
        # horizontal roots, and no entry where the root is at the origin
        self.assertEqual(origin["Base_Grant"][1:], [0.0, 0.8])
        self.assertNotIn("Island_Large01", origin)
        self.assertTrue(all(any(v) for v in origin.values()))


if __name__ == "__main__":
    unittest.main()

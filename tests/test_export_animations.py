"""What a clip in animations.json carries (synthetic scenes, no game data)."""

import unittest

from tools.export_animations import rounded


def el(i, parent, name, rot=(0.0, 0.0, 0.0)):
    return {
        "id": i,
        "parent": parent,
        "name": name,
        "pos": [float(i), 0.0, 0.0],
        "pivot": [0.0, 0.0, 1.0],
        "rot": list(rot),
    }


class ClipElements(unittest.TestCase):
    def test_a_clip_lists_its_elements_and_all_above_and_below_them(self):
        # root - arm (animated) - hand - finger; root - mast (not animated, not on the arm's chain): left out
        elements = {
            e["id"]: e
            for e in (
                el(0, -1, "root"),
                el(1, 0, "Arm_Layer1", (0.5, 0.0, 0.0)),
                el(2, 1, "Hand_Layer2"),
                el(3, 2, "Finger"),
                el(4, 0, "Mast_Layer3"),
            )
        }
        keys = [[0.0, 1.0, 0, 0, 0, 0, 0, 0], [1.0, 2.0, 0, 0, 0, 0, 0, 0]]
        clip = {
            "name": "CRANES",
            "duration": 1.0,
            "motions": [{"node": 1, "channels": [keys, [], [], [], [], []]}],
        }
        out = rounded(clip, elements)
        self.assertEqual([m["node"] for m in out["motions"]], [1, 0, 2, 3])
        arm, root, hand, finger = out["motions"]
        self.assertEqual(
            (arm["target"], arm["parent"], arm["rot"], arm["pivot"]),
            ("Arm_Layer1", 0, [0.5, 0.0, 0.0], [0.0, 0.0, 1.0]),
        )
        self.assertEqual(arm["channels"][0], keys)
        self.assertEqual((root["parent"], hand["parent"], finger["parent"]), (-1, 1, 2))
        self.assertEqual(finger["pos"], [3.0, 0.0, 0.0])
        for m in (root, hand, finger):
            self.assertEqual(m["channels"], [[]] * 6, m["target"])


if __name__ == "__main__":
    unittest.main()

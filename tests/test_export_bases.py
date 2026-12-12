"""tools.export_bases: the gun keys of a base's mounts."""

import unittest

from tools.export_bases import gun_keys


class GunKeysTest(unittest.TestCase):
    def test_every_mount_keeps_a_key_of_its_own(self):
        guns = [
            {"label": "Tower", "bank": "Bank00"},
            {"label": "default", "bank": "Bank00"},
            {"label": "default", "bank": "Bank01"},
            {"label": "default", "bank": "Bank00"},
            {"label": "default", "bank": "Bank00"},
        ]
        self.assertEqual(
            gun_keys(guns),
            [
                "Tower",
                "default_Bank00",
                "default_Bank01",
                "default_Bank00_2",
                "default_Bank00_3",
            ],
        )


if __name__ == "__main__":
    unittest.main()

import unittest

import numpy as np
from PIL import Image

from tools.export_waypoint_art import unmix


class WaypointArtTests(unittest.TestCase):
    def test_the_off_white_background_is_transparent_and_the_art_keeps_its_colour(self):
        # DXT1 white is 251, not 255 (#705): a square of it with a green mark and a half-mixed edge pixel
        a = np.full((8, 8, 3), 251, np.uint8)
        a[2:4, 2:4] = (0, 160, 0)
        a[5, 5] = (126, 206, 126)  # green mixed half and half with the white
        a[6, 6] = (255, 255, 255)  # lighter than the background
        out = np.array(unmix(Image.fromarray(a, "RGB")))
        self.assertEqual(out[0, 0, 3], 0)
        self.assertEqual(out[6, 6, 3], 0)
        self.assertEqual(tuple(out[2, 2]), (0, 160, 0, 255))
        self.assertTrue(120 <= out[5, 5, 3] <= 135, out[5, 5])
        self.assertTrue(out[5, 5, 1] > 150 and out[5, 5, 0] < 10, out[5, 5])


if __name__ == "__main__":
    unittest.main()

"""Waypoint art from BD_Textures (DDS): HUD_Waypointline2 (course dash, additive, black = transparent) and the HUD_Waypoint_* stars
(DXT1 on white: white becomes transparent, edge pixels are un-mixed from the white so no halo remains; see `unmix`).
usage: python3 tools/export_waypoint_art.py <game root> <assets dir>"""

from pathlib import Path

import numpy as np
from PIL import Image

from tools import cli
from tools.gamefs import ci_files


def unmix(im):
    """Art drawn on white -> the art on transparent. The white is the image's most common lightest-channel level, not 255: the DXT1
    stars store their white as about 251, which kept the whole square at alpha 4 in a strong tint, a dark rectangle once blended
    over a dark scene (#705). That level and anything lighter become transparent; darker pixels are un-mixed from it."""
    a = np.array(im.convert("RGBA")).astype(np.float32)
    lo = a[..., :3].min(axis=2)
    levels, counts = np.unique(lo, return_counts=True)
    # the background covers most of the image
    white = max(float(levels[counts.argmax()]), 1.0)
    k = np.clip((white - lo) / white, 0.0, 1.0)
    safe = np.maximum(k, 1.0 / 255.0)[..., None]
    a[..., :3] = np.clip((a[..., :3] - (1.0 - safe) * white) / safe, 0, 255)
    a[..., 3] = np.round(k * 255.0)
    return Image.fromarray(a.astype(np.uint8), "RGBA")


def export(root, out):
    for f in ci_files(Path(root) / "BD_Textures", "HUD_Waypoint*.dds"):
        name = f.stem.lower()
        im = Image.open(f).convert("RGBA")
        if name != "hud_waypointline2":
            im = unmix(im)
        im.save(f"{out}/hud/tex/{name}.png")


if __name__ == "__main__":
    export(*cli.args(__doc__, 2))

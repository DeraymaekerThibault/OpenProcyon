"""Mesh scene animation clips: assets/data/animations.json = {scene: [{name, duration, motions: [{node, target, parent, pos, pivot,
rot, channels}]}]}.
`target` is the element's name (mesh layer, node or bone); `channels` are six keyframe lists in the order x, y, z position and yaw,
pitch, roll (radians); a keyframe is [time, value, smoothing, tension, continuity, bias, in tangent, out tangent]. `parent` (the parent's
`node` id, -1 for the root), `pos`, `pivot` and `rot` (yaw, pitch, roll) are the element's rest values: a clip frame adds the channels
to `pos` and `rot`, and the element sits at that position minus its pivot turned by that rotation, in its parent's frame
(docs/re/effects.md). A clip lists the elements it animates, then, with empty channels, every element above them (their rest poses
carry them) and every element below them (they follow): enough to rebuild each one's pose along its parent chain.
Retail: 61 scenes, 65 clips. Ships carry one break-apart clip (ANIMATION00, 2-20 s, plays once), bases a looping windmill spin
(ENVIRONMENT) or crane motion (CRANES), the three animals a swim cycle on their bones. usage: python -m tools.export_animations
<game_root> <assets_dir>"""

import struct
from pathlib import Path

from tools import cli
from tools.gamefs import ci_files
from tools.jsonio import write
from tools.msb import parse_scene


def r5(values):
    return [round(v, 5) if isinstance(v, float) else v for v in values]


def rounded(clip, elements):
    """One clip with the rest values of every element its motions need (`elements`: {id: element})."""
    channels = {m["node"]: m["channels"] for m in clip["motions"]}
    kids = {}
    for e in elements.values():
        kids.setdefault(e["parent"], []).append(e["id"])
    needed = set()
    for i in channels:
        j = i
        while j in elements and j not in needed:  # the element and everything above it
            needed.add(j)
            j = elements[j]["parent"]
        below = list(kids.get(i, []))
        while below:  # everything below it
            j = below.pop()
            if j not in needed:
                needed.add(j)
                below += kids.get(j, [])
    order = list(channels) + sorted(needed - set(channels))
    return dict(
        name=clip["name"],
        duration=round(clip["duration"], 5),
        motions=[
            dict(
                node=i,
                target=elements[i]["name"] if i in elements else None,
                **(
                    dict(
                        parent=elements[i]["parent"],
                        pos=r5(elements[i]["pos"]),
                        pivot=r5(elements[i]["pivot"]),
                        rot=r5(elements[i]["rot"]),
                    )
                    if i in elements
                    else {}
                ),
                channels=[
                    [r5(key) for key in channel]
                    for channel in channels.get(i, [[]] * 6)
                ],
            )
            for i in order
        ],
    )


def export(root, out):
    scenes = {}
    for msb in ci_files(Path(root) / "BD_MeshScenes", "*.msb"):
        try:
            scene = parse_scene(msb.read_bytes())
        except (ValueError, struct.error) as e:
            print(
                f"{msb.name}: skipped ({e})"
            )  # unreadable (modded) scene: no animations
            continue
        if scene["animations"]:
            elements = {
                e["id"]: e for g in ("nodes", "meshes", "bones") for e in scene[g]
            }
            scenes[msb.stem] = [rounded(c, elements) for c in scene["animations"]]
    (Path(out) / "data").mkdir(exist_ok=True)
    write(Path(out) / "data/animations.json", scenes)
    print(
        "animations:", sum(map(len, scenes.values())), "clips in", len(scenes), "scenes"
    )


if __name__ == "__main__":
    export(*cli.args(__doc__, 2))

"""Scene origins: assets/data/scenery.json = {world object: {scene_origin: [x, y, z]}}, for the world objects whose mesh scene's root
node is not at the scene's origin.

The original places a scene's root node like every other node: at its position minus its pivot (docs/re/scenery-placement.md
section 2). Everything the importer writes for a scene (meshes, docks, guns, boarding and effect points, collision) is in the frame
under that root, so the whole object moves by the root's offset. `scene_origin` is the point of that frame that sits at a map
object's `pos`: the root's pivot minus its position (game axes, x starboard / y forward / z up). The game places map objects
(`scenario::scenery_transform`) at `pos - rotation * scene_origin`, as a map's own `scene_origin` override does. Objects whose root
sits at the origin are left out. The root's rotation is not applied (zero on every retail scene; a scene with one is logged).
usage: python -m tools.export_scenery <game_root> <assets_dir>"""

from pathlib import Path

from tools import cli, importlog
from tools.export_combat import load, scene_name
from tools.gamefs import ci_files
from tools.jsonio import write
from tools.msb import parse_scene_file

# The world objects a map places (`objects` of map.json): islands and bases, wrecks and other ships, black holes, asteroids.
MAP_OBJECTS = ("Base_", "Island", "Ship_", "Terrain_", "Asteroid")


def scene_origin(root, scene):
    """The root node's pivot minus its position, or None when the scene has no single root."""
    roots = [n for n in parse_scene_file(root, scene) if n.parent < 0]
    if len(roots) != 1:
        return None
    r = roots[0]
    if any(abs(a) > 1e-6 for a in r.rot):
        importlog.skipped(
            f"BD_MeshScenes/{scene}.msb",
            "root node is rotated; its rotation is not applied",
        )
    return [round(p - q, 3) for p, q in zip(r.pivot, r.pos, strict=True)]


def export(root, out):
    root, out = Path(root), Path(out)
    scenery = {}
    for wot in ci_files(root / "WorldObjects", "*.wot"):
        if not wot.stem.startswith(MAP_OBJECTS):
            continue
        try:
            origin = scene_origin(root, scene_name(load(root, wot.stem)))
        except (KeyError, ValueError, FileNotFoundError) as e:
            # objects without a mesh scene (effects, triggers) and modded installs' broken files
            importlog.skipped(f"WorldObjects/{wot.name}", f"{type(e).__name__}: {e}")
            continue
        if origin and any(origin):
            scenery[wot.stem] = dict(scene_origin=origin)
    (out / "data").mkdir(exist_ok=True)
    write(out / "data/scenery.json", dict(sorted(scenery.items())))
    print("scenery:", len(scenery), "world objects with a scene origin")


if __name__ == "__main__":
    export(*cli.args(__doc__, 2))

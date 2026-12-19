"""Boarding data: assets/data/boarding.json = {entity: {points: [[x, y, z]], crew: [8 counts]}}.
`points` are the MSB nodes of kind 'BoardingEffectPoint' (object-local game frame) of every Ship_/Base_/Island_ that has them: where the
boarding fight effect plays and, for bases, what the boarder must be near. Each point is the node's place in the model frame
(`mdb_to_glb.scene_poses`, under its parents); a ship's frame includes its scene root's offset (`hardpoints`), as its model does. `crew` (ships only) are the WOT 'Max number of ...' crew counts
in the original's role order Gunners, Captains, First Mates, Navigators, Engineers, Riggers, Fighters, Lookouts (docs/re/boarding.md).
usage: python -m tools.export_boarding <game_root> <assets_dir>"""

from pathlib import Path

from tools import cli, importlog
from tools.export_combat import flat, load, placed_objects, scene_name
from tools.jsonio import write
from tools.mdb_to_glb import hardpoints, place, scene_poses
from tools.msb import parse_scene_file

ROLES = (
    "Gunners",
    "Captains",
    "First Mates",
    "Navigators",
    "Engineers",
    "Riggers",
    "Fighters",
    "Lookouts",
)


def scenery_points(root, scene):
    """Boarding points of a base or island, in the frame its placed meshes and docks share."""
    nodes = parse_scene_file(root, scene)
    poses = scene_poses(nodes)
    return [place(poses, n) for n in nodes if n.kind == "BoardingEffectPoint"]


def export(root, out):
    data = {}
    for name in placed_objects(root):
        try:
            nodes = load(root, name)
            scene = scene_name(nodes)
            points = [
                [round(c, 3) for c in p]
                for p in (
                    scenery_points(root, scene)
                    if name.startswith(("Base_", "Island_"))
                    else [
                        p
                        for n, p in hardpoints(
                            root, scene, with_root=name.startswith("Ship_")
                        )
                        if n.kind == "BoardingEffectPoint"
                    ]
                )
            ]
        except (KeyError, ValueError, FileNotFoundError, StopIteration) as e:
            importlog.skipped(f"WorldObjects/{name}.wot", f"{type(e).__name__}: {e}")
            continue
        entry = {"points": points}
        if name.startswith("Ship_"):
            f = flat(nodes)
            entry["crew"] = [int(f.get(f"Max number of {r}", 0)) for r in ROLES]
        if points or "crew" in entry:
            data[name] = entry
    (Path(out) / "data").mkdir(exist_ok=True)
    write(Path(out) / "data/boarding.json", data)
    print("boarding:", len(data), "entities")


if __name__ == "__main__":
    export(*cli.args(__doc__, 2))

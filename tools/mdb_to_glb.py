"""Convert one ship's BD_Meshes/<Name>_Layer*.mdb files into a single textured GLB.

usage: python -m tools.mdb_to_glb <game_root> <ShipSceneName> <out.glb> [--model N]
Layers are assumed to share one ship-space frame (checked visually for the Navy Cutter only).
Game frame is x=starboard, y=bow, z=up (from Port_/Starboard_ mount names); axis map is the rotation
(x, y, z) -> (x, z, -y) into glTF y-up. Triangles are written (a, c, b) because the stored order
is clockwise seen from outside. Smooth vertex normals come from the packed angles in each vertex (mdb.normal).
Hardpoints from BD_MeshScenes/<Scene>.msb become empty nodes under "hardpoints" with extras
{kind, label}; yaw is applied about up. shortcut: parent rotations are ignored (all zero in the cutter).
"""

import argparse
import io
import json
import math
import re
import struct
import sys
from pathlib import Path
from typing import NamedTuple

from PIL import Image

from tools import importlog
from tools.gamefs import ci_file, ci_files
from tools.mdb import MdbError, normal, parse, vertex_rgba
from tools.msb import parse as parse_msb
from tools.msb import parse_scene_file
from tools.skin import build as build_skin


def to_gltf(p):
    return (p[0], p[2], -p[1])


class Pose(NamedTuple):
    """A scene node's placement in its model frame: rotation `q` (quaternion x, y, z, w) then translation `t`, game axes."""

    q: tuple = (0.0, 0.0, 0.0, 1.0)
    t: tuple = (0.0, 0.0, 0.0)

    def turn(self, p):
        """`p` rotated by `q` (exactly `p` when `q` is the identity)."""
        x, y, z, w = self.q
        cx, cy, cz = y * p[2] - z * p[1], z * p[0] - x * p[2], x * p[1] - y * p[0]
        return (
            p[0] + 2 * (w * cx + y * cz - z * cy),
            p[1] + 2 * (w * cy + z * cx - x * cz),
            p[2] + 2 * (w * cz + x * cy - y * cx),
        )

    def apply(self, p):
        return tuple(a + b for a, b in zip(self.turn(p), self.t, strict=True))

    def __mul__(self, inner):
        """This pose after `inner`: `inner` placed in this pose's frame."""
        return Pose(qmul(self.q, inner.q), self.apply(inner.t))

    def yaw(self):
        """The heading of the rotated forward axis about up (0 forward, positive to port)."""
        f = self.turn((0.0, 1.0, 0.0))
        return math.atan2(-f[0], f[1])

    def gltf_rotation(self):
        """`q` in glTF axes (x, z, -y)."""
        return [self.q[0], self.q[2], -self.q[1], self.q[3]]


IDENTITY = Pose()


def qmul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    )


def rest_turn(rot):
    """A node's rest rotation from its yaw, pitch, roll: yaw about up, then pitch about starboard, then roll about forward."""

    def about(axis, a):
        v = [0.0, 0.0, 0.0]
        v[axis] = math.sin(a / 2)
        return (*v, math.cos(a / 2))

    yaw, pitch, roll = (*rot, 0.0, 0.0, 0.0)[:3]
    return qmul(qmul(about(2, yaw), about(0, pitch)), about(1, roll))


def rest_pose(n):
    """A node in its parent's frame: turned by its rest angles, at its position minus its turned pivot."""
    q = Pose(rest_turn(n.rot))
    return Pose(q.q, tuple(a - b for a, b in zip(n.pos, q.turn(n.pivot), strict=True)))


def scene_poses(nodes, root=False, base=IDENTITY):
    """{node id: `Pose` in the model frame}: every node at its parent's pose times its own rest pose (`rest_pose`; the original's
    scene build, docs/re/scenery-placement.md "Ship models"). The model frame is the frame under the scene's root node, or with
    `root` the root's own frame (the root posed like any other node: ships), then `base` (a debris piece in its hull's frame)."""
    by_id = {n.id: n for n in nodes}
    poses = {}

    def pose_of(n, depth=0):
        if n.id not in poses:
            if (
                n.parent not in by_id or depth > 32
            ):  # 32: `clips::Clip::world`'s limit (a cycle or a deep mod scene)
                poses[n.id] = base * rest_pose(n) if root else base
            else:
                poses[n.id] = pose_of(by_id[n.parent], depth + 1) * rest_pose(n)
        return poses[n.id]

    for n in nodes:
        pose_of(n)
    return poses


def place(poses, n):
    """Where a point node (gun, dock, boarding or effect point) sits in the model frame: its position in its parent's frame, the
    point its pivot lands on. PROVISIONAL: which point of a node the original uses is not read; with the node's origin (its position
    minus its pivot) four base docks (Depot, Dolinor, Pirate Stockade) would sit 1 to 5 units off the flight plane, with its position
    they sit on it, and on every other node the two are the same (no pivot)."""
    return poses[n.id].apply(n.pivot)


def scene_nodes(root, scene):
    """The scene's nodes (`tools.msb.parse`); empty when it has no MSB."""
    try:
        path = ci_file(Path(root) / "BD_MeshScenes", f"{scene}.msb")
    except FileNotFoundError:
        return []
    return parse_msb(path.read_bytes())


def hardpoints(root, scene, with_root=False):
    """The scene's nodes other than its mesh layers, each with its place in the model frame (`scene_poses`)."""
    nodes = scene_nodes(root, scene)
    at = scene_poses(nodes, with_root)
    return [(n, place(at, n)) for n in nodes if n.kind != "DamageSection"]


def parent_yaw(poses, n):
    """`n`'s yaw plus the heading its parents turn it by (0 under unrotated parents). PROVISIONAL: a parent's pitch and roll are
    left out (a dock or gun keeps a heading in the flight plane); no retail dock or gun hangs under a pitched or rolled node."""
    parent = poses.get(n.parent)
    return n.rot[0] + (parent.yaw() if parent and parent.q != IDENTITY.q else 0.0)


def scene_layers(root, scene):
    """Layer MDBs named by the scene's MSB nodes, for scenes whose meshes have another prefix
    (vanilla PirateSilverShip uses JohnSilverShip_Layer*, ProcyonDMRefulingStationShip ProcyonDMRefulingbaseShip_Layer*).
    """
    try:
        nodes = parse_scene_file(root, scene)
    except FileNotFoundError:
        return []
    names = dict.fromkeys(
        n.name
        for n in nodes
        if re.search(r"(?<!Damage)_Layer\d+$", n.name, re.IGNORECASE)
    )
    found = [
        f for name in names for f in ci_files(Path(root) / "BD_Meshes", name + ".mdb")
    ]
    return sorted(
        found,
        key=lambda p: int(re.search(r"Layer(\d+)", p.name, re.IGNORECASE).group(1)),
    )


# glTF sampler wrap modes for the MDB texture addressing 0 wrap, 1 mirror, 2 clamp.
WRAP = {0: 10497, 1: 33648, 2: 33071}


def srgb_to_linear(c):
    """One 0..1 colour channel stored for gamma-space blending, as glTF's linear COLOR_0: the product with the texture is then the
    same as the original's multiply in gamma space."""
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def vertex_colors(vertices):
    """COLOR_0 as linear RGBA floats, or None when every vertex is white (the colour changes nothing)."""
    rgba = [vertex_rgba(v.color) for v in vertices]
    if all(c == (255, 255, 255, 255) for c in rgba):
        return None
    return b"".join(
        struct.pack("<4f", *(srgb_to_linear(x / 255) for x in c[:3]), c[3] / 255)
        for c in rgba
    )


def pad4(b, fill=b"\0"):
    return b + fill * (-len(b) % 4)


def layer_offsets(root, scene, with_root=False, base=IDENTITY):
    """The pose of each node of a scene in its model frame (`scene_poses`), by lower-case name: where a mesh layer's vertices go.
    Empty when the scene has no MSB."""
    nodes = scene_nodes(root, scene)
    poses = scene_poses(nodes, with_root, base)
    return {n.name.lower(): poses[n.id] for n in nodes}


def scene_files(root, scene):
    """The scene's own layer MDBs, in layer order (no damage variants)."""
    root = Path(root)
    files = sorted(
        ci_files(root / "BD_Meshes", f"{scene}_Layer*.mdb"),
        key=lambda p: int(re.search(r"Layer(\d+)", p.name, re.IGNORECASE).group(1)),
    )
    return files or scene_layers(root, scene)


def convert(
    root,
    scene,
    model=0,
    files=None,
    skin=None,
    offsets=False,
    yaw=0.0,
    with_root=False,
    base=IDENTITY,
):
    """offsets: place each layer at its MSB node's pose (`scene_poses`: position minus turned pivot, rest rotation, under its
    parents), as a node translation and rotation (the original's rest pose: ships, their debris, islands and bases; without it a
    layer stays in its MDB vertex frame).
    with_root: the model frame is the scene root's own frame (ships: the root's offset moves the whole model, docs/re/
    scenery-placement.md "Ship models"); without it the frame under the root (scenery: `scene_origin` places the root).
    base: a pose put before the whole model (a debris piece in its hull's model frame).
    files: explicit MDB paths (e.g. one gun layer); default is every <scene>_Layer*.mdb plus MSB hardpoints.
    model: the detail level (index into the MDB's models), or a function of the layer's file stem.
    skin: the MSB scene holding the skeleton and clip of a skinned animal mesh (tools/skin.py).
    yaw: the mesh node's yaw (MSB rot[0], radians) about up, applied as a glTF y-rotation so a bullet whose mesh is authored along starboard lines up with flight (-Z)."""
    root = Path(root)
    explicit = files is not None
    files = files if explicit else scene_files(root, scene)
    shifts = layer_offsets(root, scene, with_root, base) if offsets else {}
    if not files:
        raise FileNotFoundError(f"no {scene}_Layer*.mdb under {root / 'BD_Meshes'}")
    if not explicit:
        # Retail: a swappable section's mesh "<A>_<B>" swaps to "<A>Damage_<B>" when destroyed.
        # Nodes named *Damage_Layer* are hidden by the game until then.
        for f in list(files):
            a, b = f.stem.split("_", 1)
            files += ci_files(root / "BD_Meshes", f"{a}Damage_{b}.mdb")
    blob, views, accessors, images, textures, materials, meshes, nodes = (
        bytearray(),
        [],
        [],
        [],
        [],
        [],
        [],
        [],
    )
    samplers, sampler_index, image_index = [], {}, {}
    skins, animations, extra_roots = [], [], []
    mat_index = {}

    def add_view(data, target=None):
        blob.extend(b"\0" * (-len(blob) % 4))
        v = {"buffer": 0, "byteOffset": len(blob), "byteLength": len(data)}
        if target:
            v["target"] = target
        blob.extend(data)
        views.append(v)
        return len(views) - 1

    def sampler(address):
        """The glTF sampler of an MDB material's (U, V) addressing; None for wrap on both, glTF's default."""
        if address == (0, 0):
            return None
        if address not in sampler_index:
            u, v = (WRAP.get(a, WRAP[0]) for a in address)
            samplers.append({"wrapS": u, "wrapT": v})
            sampler_index[address] = len(samplers) - 1
        return sampler_index[address]

    def image(path):
        """The PNG of a texture, once per file; (image index, whether any texel is not fully opaque)."""
        if path not in image_index:
            im = Image.open(path).convert("RGBA")
            buf = io.BytesIO()
            im.save(buf, "PNG")
            images.append(
                {"bufferView": add_view(buf.getvalue()), "mimeType": "image/png"}
            )
            image_index[path] = (
                len(images) - 1,
                im.getchannel("A").getextrema()[0] < 255,
            )
        return image_index[path]

    def material(name, address=(0, 0), translucent=False):
        """A material per texture, addressing and translucency. Mesh colours come from the vertices (COLOR_0) under the lighting;
        the MDB material's own colours have no visible effect in the original and are not used. A texture with transparent texels
        is alpha-tested, or blended (drawn sorted after the opaque world) when the mesh is translucent."""
        key = (name, address, translucent)
        if key in mat_index:
            return mat_index[key]
        found = ci_files(root / "BD_Textures", name.rsplit(".", 1)[0] + ".dds")
        path = found[0] if found else root / "BD_Textures" / "missing.dds"
        mat = {
            "name": name,
            "doubleSided": True,
            "pbrMetallicRoughness": {"metallicFactor": 0, "roughnessFactor": 1},
        }
        if path.exists():
            source, cutout = image(path)
            texture = {"source": source}
            if (s := sampler(address)) is not None:
                texture["sampler"] = s
            if texture not in textures:
                textures.append(texture)
            mat["pbrMetallicRoughness"]["baseColorTexture"] = {
                "index": textures.index(texture)
            }
            if cutout:
                # A translucent mesh blends; the original keeps depth writes on, so its opaque texels draw as if opaque, and
                # only a texture with transparent texels needs the blended pass.
                mat["alphaMode"] = "BLEND" if translucent else "MASK"
        else:
            print(f"warning: missing texture {path.name}", file=sys.stderr)
        if scene.lower().startswith(("skybox", "selection_indicator")):
            mat["extensions"] = {"KHR_materials_unlit": {}}
            if scene.lower().startswith("skybox"):
                mat.pop("alphaMode", None)
            elif "alphaMode" in mat:
                mat["alphaMode"] = "BLEND"
        materials.append(mat)
        mat_index[key] = len(materials) - 1
        return mat_index[key]

    read = 0
    for f in files:
        raw = f.read_bytes()
        try:
            mdb = parse(raw)
        except MdbError as e:
            if explicit:
                raise
            # Mods ship truncated placeholder layers (a few hundred bytes, the header claiming far more): the model keeps its
            # other layers.
            importlog.degraded(
                f"BD_Meshes/{f.name}", f"unreadable ({e}); layer left out"
            )
            continue
        read += 1
        level = model(f.stem) if callable(model) else model
        m = mdb.models[min(level, len(mdb.models) - 1)]
        pos = b"".join(struct.pack("<3f", *to_gltf(v.pos)) for v in m.vertices)
        # Sky spheres keep their authored UVs too: the original draws them unchanged around the camera (docs/re/sky.md), dark poles included.
        uv = b"".join(struct.pack("<2f", *v.uv) for v in m.vertices)
        xs = list(zip(*[to_gltf(v.pos) for v in m.vertices], strict=True))
        accessors.append(
            {
                "bufferView": add_view(pos, 34962),
                "componentType": 5126,
                "count": len(m.vertices),
                "type": "VEC3",
                "min": [min(a) for a in xs],
                "max": [max(a) for a in xs],
            }
        )
        pa = len(accessors) - 1
        accessors.append(
            {
                "bufferView": add_view(uv, 34962),
                "componentType": 5126,
                "count": len(m.vertices),
                "type": "VEC2",
            }
        )
        ua = len(accessors) - 1
        nrm = b"".join(struct.pack("<3f", *to_gltf(normal(v))) for v in m.vertices)
        accessors.append(
            {
                "bufferView": add_view(nrm, 34962),
                "componentType": 5126,
                "count": len(m.vertices),
                "type": "VEC3",
            }
        )
        na = len(accessors) - 1
        attributes = {"POSITION": pa, "NORMAL": na, "TEXCOORD_0": ua}
        if (colors := vertex_colors(m.vertices)) is not None:
            accessors.append(
                {
                    "bufferView": add_view(colors, 34962),
                    "componentType": 5126,
                    "count": len(m.vertices),
                    "type": "VEC4",
                }
            )
            attributes["COLOR_0"] = len(accessors) - 1
        by_mat = {}
        for a, b, c, mi in m.faces:
            by_mat.setdefault(mi, []).extend((a, c, b))
        prims = []
        for mi, idx in sorted(by_mat.items()):
            if mi >= len(mdb.textures):
                raise ValueError(
                    f"{f.name}: material index {mi} >= {len(mdb.textures)}"
                )
            accessors.append(
                {
                    "bufferView": add_view(struct.pack(f"<{len(idx)}H", *idx), 34963),
                    "componentType": 5123,
                    "count": len(idx),
                    "type": "SCALAR",
                }
            )
            address = mdb.address[mi] if mi < len(mdb.address) else (0, 0)
            prims.append(
                {
                    "attributes": dict(attributes),
                    "indices": len(accessors) - 1,
                    "material": material(mdb.textures[mi], address, mdb.translucent),
                    "mode": 4,
                }
            )
        meshes.append({"name": f.stem, "primitives": prims})
        mesh_node = len(nodes)
        nodes.append({"name": f.stem, "mesh": len(meshes) - 1})
        if abs(yaw) > 1e-6:
            h = math.sin(yaw / 2), math.cos(yaw / 2)
            nodes[-1]["rotation"] = [0, h[0], 0, h[1]]
        # A destroyed section's "<A>Damage_<B>" mesh replaces "<A>_<B>" on the same scene node, so it takes that node's place.
        shift = shifts.get(f.stem.lower()) or shifts.get(
            f.stem.lower().replace("damage_", "_", 1)
        )
        if shift and any(shift.t):
            nodes[-1]["translation"] = list(to_gltf(shift.t))
        if shift and shift.q != IDENTITY.q:
            nodes[-1]["rotation"] = shift.gltf_rotation()
        skinned = skin and build_skin(
            root, skin, raw, len(m.vertices), add_view, accessors, nodes
        )
        if skinned:
            attrs, sk, anims, skeleton = skinned
            for prim in prims:
                prim["attributes"].update(attrs)
            nodes[mesh_node]["skin"] = len(skins)
            skins.append(sk)
            animations += anims
            extra_roots.append(skeleton)

    if not read:
        raise MdbError(f"no readable layer of {scene}")
    first_hp = len(nodes)
    scene_nodes_ = [] if explicit else scene_nodes(root, scene)
    poses = scene_poses(scene_nodes_, with_root, base)
    for n in scene_nodes_:
        if n.kind == "DamageSection":
            continue
        nodes.append(
            {
                "name": n.label or n.name,
                "translation": list(to_gltf(place(poses, n))),
                "rotation": poses[n.id].gltf_rotation(),
                "extras": {"kind": n.kind, "node": n.name, "rot_raw": list(n.rot)},
            }
        )
    hp = [i for i in range(first_hp, len(nodes)) if "extras" in nodes[i]]
    nodes.append({"name": "hardpoints", "children": hp})
    gltf = {
        "asset": {"version": "2.0", "generator": "tools.mdb_to_glb"},
        "scene": 0,
        "extensionsUsed": (
            ["KHR_materials_unlit"]
            if scene.lower().startswith(("skybox", "selection_indicator"))
            else []
        ),
        "scenes": [
            {
                "nodes": [
                    *(i for i, n in enumerate(nodes[:first_hp]) if "mesh" in n),
                    *extra_roots,
                    len(nodes) - 1,
                ]
            }
        ],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "textures": textures,
        **({"samplers": samplers} if samplers else {}),
        "images": images,
        "accessors": accessors,
        **({"skins": skins} if skins else {}),
        **({"animations": animations} if animations else {}),
        "bufferViews": views,
        "buffers": [{"byteLength": len(blob)}],
    }
    js = pad4(json.dumps(gltf, separators=(",", ":")).encode(), b" ")
    bin_ = pad4(bytes(blob))
    total = 12 + 8 + len(js) + 8 + len(bin_)
    return (
        struct.pack("<4sII", b"glTF", 2, total)
        + struct.pack("<I4s", len(js), b"JSON")
        + js
        + struct.pack("<I4s", len(bin_), b"BIN\0")
        + bin_
    )


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__.split("usage:")[0])
    ap.add_argument("root")
    ap.add_argument("scene")
    ap.add_argument("out")
    ap.add_argument("--model", type=int, default=0)
    ap.add_argument(
        "--offsets",
        action="store_true",
        help="place layers at their scene node's pose (ships)",
    )
    ap.add_argument(
        "--with-root",
        action="store_true",
        help="pose the scene's root node too (ships; scenery is placed by its scene_origin)",
    )
    a = ap.parse_args()
    Path(a.out).write_bytes(
        convert(a.root, a.scene, a.model, offsets=a.offsets, with_root=a.with_root)
    )
    print(f"wrote {a.out}")

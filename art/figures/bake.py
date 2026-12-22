"""Turns a figure script into what the game loads.

    python bake.py NAME            all of it
    python bake.py NAME prepare    build, unwrap, and save a working file
    python bake.py NAME PASS       bake one of color, mask, surface, normal
    python bake.py NAME export     write data/figures/NAME.*

Needs Blender's Python module (bpy 5.3) and Pillow. The passes only read the
working file, so they can run side by side.
"""
import importlib
import math
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
os.chdir(HERE)
sys.path.insert(0, HERE)

import bpy  # first: it brings the other two
import bmesh
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
from PIL import Image

import kit

SAMPLES = int(os.environ.get("BAKE_SAMPLES", 12))
WORK = os.environ.get("BAKE_WORK", os.path.join(HERE, "work"))
OUT = os.path.join(HERE, "..", "..", "data", "figures")
PASSES = ("color", "mask", "surface", "normal")
#: How much of each mesh is kept at each distance, nearest first, and whether
#: rivets and the like are.
DETAIL = [(1.0, True), (0.42, False), (0.12, False)]


def meshes():
    return [o for o in bpy.data.objects if o.type == "MESH"]


def firsts():
    """One object for each mesh: the one its texture is painted from."""
    seen = {}
    for o in meshes():
        seen.setdefault(o.data.name, o)
    return list(seen.values())


def remake(change):
    """Gives each mesh what its first object looks like after `change`, which
    adds modifiers to it. Shared meshes stay shared."""
    chosen = firsts()
    for o in chosen:
        change(o)
    graph = bpy.context.evaluated_depsgraph_get()
    new = {}
    for o in chosen:
        new[o.data.name] = bpy.data.meshes.new_from_object(
            o.evaluated_get(graph), preserve_all_data_layers=True, depsgraph=graph
        )
    for o in meshes():
        o.data = new[o.data.name]
        o.modifiers.clear()


def settle():
    """Applies the modifiers and cuts everything into triangles."""

    def change(o):
        o.modifiers.new("t", "TRIANGULATE").keep_custom_normals = True

    remake(change)


def cull_hidden():
    """Deletes faces nothing can see, such as box bottoms, to save texture.
    Only parts on the same bone hide each other: others move apart."""
    rng = random.Random(1)
    by_bone = {}
    for o in meshes():
        by_bone.setdefault(o["bone"], []).append(o)
    removed = total = 0
    for group in by_bone.values():
        points, faces = [], []
        for o in group:
            base = len(points)
            points += [o.matrix_world @ v.co for v in o.data.vertices]
            faces += [[base + i for i in p.vertices] for p in o.data.polygons]
        tree = BVHTree.FromPolygons(points, faces)
        for o in group:
            if o.data.users > 1:
                continue
            turn = o.matrix_world.to_3x3()
            hidden = set()
            for p in o.data.polygons:
                total += 1
                normal = (turn @ p.normal).normalized()
                corners = [o.matrix_world @ o.data.vertices[i].co for i in p.vertices]
                middle = sum(corners, Vector()) / 3
                seen = False
                for k in range(60):
                    a = corners[k % 3].lerp(middle, 0.15 + 0.85 * rng.random()) + normal * 0.002
                    d = Vector((rng.gauss(0, 1), rng.gauss(0, 1), rng.gauss(0, 1))).normalized() + normal * 1.02
                    if tree.ray_cast(a, d.normalized(), 20.0)[0] is None:
                        seen = True
                        break
                if not seen:
                    hidden.add(p.index)
            removed += len(hidden)
            if hidden and len(hidden) < len(o.data.polygons):
                bm = bmesh.new()
                bm.from_mesh(o.data)
                bm.faces.ensure_lookup_table()
                bmesh.ops.delete(bm, geom=[bm.faces[i] for i in hidden], context="FACES")
                bm.to_mesh(o.data)
                bm.free()
            elif hidden:
                bpy.data.objects.remove(o)
    print(f"hidden faces: {removed} of {total}")


def unwrap():
    objects = firsts()
    bpy.ops.object.select_all(action="DESELECT")
    for o in objects:
        if not o.data.uv_layers:
            o.data.uv_layers.new()
        # Joining objects to bake them matches these by name, and text brings its own.
        o.data.uv_layers[0].name = "uv"
        o.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(60), island_margin=0.0, scale_to_bounds=False)
    bpy.ops.uv.select_all(action="SELECT")
    bpy.ops.uv.average_islands_scale()
    bpy.ops.uv.pack_islands(rotate=True, margin=3.0 / SIZE, margin_method="FRACTION", shape_method="AABB")
    bpy.ops.object.mode_set(mode="OBJECT")
    area = 0.0
    for o in objects:
        uv = o.data.uv_layers.active.data
        for p in o.data.polygons:
            a, b, c = (uv[i].uv for i in p.loop_indices)
            area += abs((b - a).cross(c - a)) / 2
    print(f"texture used: {area:.0%}")


def prepare(name):
    figure = importlib.import_module(name)
    kit.reset()
    figure.build()
    settle()
    cull_hidden()
    unwrap()
    scene = bpy.context.scene
    scene["bones"] = [f"{n}|{p}|{at.x}|{at.y}|{at.z}|{r or 0}" for n, p, at, r in kit.BONES]
    scene["points"] = [f"{n}|{b}|{p.x}|{p.y}|{p.z}" for n, (b, p) in kit.POINTS.items()]
    os.makedirs(WORK, exist_ok=True)
    # One working file a pass: the shaders are wired differently in each.
    for channel in PASSES:
        kit.show(channel)
        bpy.ops.wm.save_as_mainfile(filepath=work(name, f"{channel}.blend"), copy=True)
    print("triangles:", sum(len(o.data.polygons) for o in meshes()))


def work(name, rest):
    return os.path.join(WORK, f"{name}.{rest}")


def bake(name, channel):
    bpy.ops.wm.open_mainfile(filepath=work(name, f"{channel}.blend"))
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = SAMPLES if channel != "normal" else 4
    scene.cycles.use_denoising = False
    image = bpy.data.images.new("target", SIZE, SIZE, alpha=False, float_buffer=True)
    image.colorspace_settings.name = "Non-Color"
    for m in bpy.data.materials:
        if m.node_tree:
            node = m.node_tree.nodes.new("ShaderNodeTexImage")
            node.image = image
            m.node_tree.nodes.active = node
    bpy.ops.object.select_all(action="DESELECT")
    painted = firsts()
    for o in painted:
        o.data = o.data.copy()
        o.select_set(True)
    bpy.context.view_layer.objects.active = painted[0]
    # Blender sets the scene up again for every object it bakes, so make it one.
    bpy.ops.object.join()
    scene.render.bake.margin = 8
    scene.render.bake.use_clear = True
    bpy.ops.object.bake(type="NORMAL" if channel == "normal" else "EMIT")
    pixels = np.empty(SIZE * SIZE * 4, np.float32)
    image.pixels.foreach_get(pixels)
    np.save(work(name, f"{channel}.npy"), pixels.reshape(SIZE, SIZE, 4)[::-1, :, :3])


# ---- Export ----


def to_game(v):
    """Blender's +x forward, +z up to the game's +z forward, +y up."""
    return v[..., [1, 2, 0]]


def corners(objects, scale, bones):
    """Every corner of every triangle, as one row of numbers each."""
    rows = []
    for o in objects:
        mesh = o.data
        n = len(mesh.loops)
        mesh.calc_tangents(uvmap=mesh.uv_layers.active.name)
        get = lambda source, key, width: _read(source, key, len(source), width)
        points = get(mesh.vertices, "co", 3)[_read(mesh.loops, "vertex_index", n, 1, np.int32)[:, 0]]
        normal, tangent = get(mesh.loops, "normal", 3), get(mesh.loops, "tangent", 3)
        sign, uv = get(mesh.loops, "bitangent_sign", 1), get(mesh.uv_layers.active.data, "uv", 2)
        place = np.array(o.matrix_world)
        turn = np.linalg.inv(place[:3, :3]).T
        world = points @ place[:3, :3].T + place[:3, 3]
        unit = lambda v: v / np.maximum(np.linalg.norm(v, axis=1, keepdims=True), 1e-9)
        normal, tangent = unit(normal @ turn.T), unit(tangent @ place[:3, :3].T)
        slide, slid = np.zeros_like(world), normal
        if "step" in o:
            step = np.array(list(o["step"])).reshape(4, 4)
            slide = world @ step[:3, :3].T + step[:3, 3] - world
            slid = normal @ step[:3, :3].T
        which = np.zeros((n, 8), np.float32)
        if "skin" in o:
            which[:, :4], which[:, 4:] = weights(world, o["skin"], bones)
        else:
            which[:, 0], which[:, 4] = bones.index(o["bone"]), 255
        parts = [to_game(world) * scale, to_game(normal), to_game(tangent), sign, uv * [1, -1] + [0, 1], which, to_game(slide) * scale, to_game(slid)]
        rows.append(np.hstack(parts))
    rows = np.vstack(rows).astype(np.float32)
    # Thinning leaves slivers that face nowhere. They would draw as black specks.
    faces = np.linalg.norm(rows[:, 3:6], axis=1).reshape(-1, 3).min(1) > 0.5
    return rows[np.repeat(faces, 3)]


def weights(points, skin, bones):
    """The four bones each point follows most, and how much, of 255 in all.
    Halfway round a joint it follows both sides equally."""
    pull = np.empty((len(points), len(skin)))
    for i, line in enumerate(skin):
        fields = line.split("|")
        a, b, r = np.array(fields[1:4], float), np.array(fields[4:7], float), float(fields[7])
        t = np.clip((points - a) @ (b - a) / ((b - a) @ (b - a)), 0, 1)
        pull[:, i] = (np.linalg.norm(points - a - t[:, None] * (b - a), axis=1) / r + 0.05) ** -7
    best = np.argsort(-pull, axis=1)[:, :4]
    best = np.pad(best, ((0, 0), (0, max(0, 4 - best.shape[1]))))
    share = np.take_along_axis(pull, best, 1)
    share[:, len(skin) :] = 0
    share = np.floor(share / share.sum(1, keepdims=True) * 255)
    share[:, 0] += 255 - share.sum(1)
    names = np.array([bones.index(line.split("|")[0]) for line in skin])
    return names[best], share


def _read(source, key, count, width, kind=np.float32):
    out = np.empty(count * width, kind)
    source.foreach_get(key, out)
    return out.reshape(count, width)


VERTEX = np.dtype(
    [
        ("position", "<f4", 3),
        ("normal", "<i2", 4),
        ("tangent", "<i2", 4),
        ("uv", "<u2", 2),
        ("bones", "u1", 4),
        ("weights", "u1", 4),
        ("slide", "<f2", 4),
        ("slide_normal", "i1", 4),
    ]
)


def packed(rows):
    """Shares equal corners, and squeezes them into the renderer's layout."""
    _, first, which = np.unique(np.round(rows, 5), axis=0, return_index=True, return_inverse=True)
    rows, which = rows[first], which.reshape(-1)
    # Number vertices in the order triangles use them, which GPUs like.
    order, renumber = np.full(len(rows), -1), 0
    _, where = np.unique(which, return_index=True)
    order = np.argsort(np.argsort(where))
    vertices = np.zeros(len(rows), VERTEX)
    short = lambda v: np.round(np.clip(v, -1, 1) * 32767)
    vertices["position"] = rows[:, 0:3]
    vertices["normal"][:, :3] = short(rows[:, 3:6])
    vertices["tangent"][:, :3] = short(rows[:, 6:9])
    vertices["tangent"][:, 3] = short(rows[:, 9])
    vertices["uv"] = np.round(np.clip(rows[:, 10:12], 0, 1) * 65535)
    vertices["bones"], vertices["weights"] = rows[:, 12:16], rows[:, 16:20]
    vertices["slide"][:, :3] = rows[:, 20:23]
    vertices["slide_normal"][:, :3] = np.round(rows[:, 23:26] * 127)
    out = np.zeros_like(vertices)
    out[order] = vertices
    return out, order[which].astype("<u4")


def lighter(keep):
    """Swaps every mesh for one with a share `keep` of its triangles."""

    def change(o):
        m = o.modifiers.new("d", "DECIMATE")
        m.ratio = max(keep, min(1.0, 10 / len(o.data.polygons)))
        m.use_collapse_triangulate = True

    remake(change)


def export(name):
    figure = importlib.import_module(name)
    bpy.ops.wm.open_mainfile(filepath=work(name, "normal.blend"))
    scene = bpy.context.scene
    lines = [b.split("|") for b in scene["bones"]]
    bones = ["root"] + [b[0] for b in lines]
    scale = figure.SCALE
    spot = lambda v: "({:.4f}, {:.4f}, {:.4f})".format(*(to_game(np.array([float(x) for x in v])) * scale))
    os.makedirs(OUT, exist_ok=True)
    blob, details, start, before = b"", [], 0, 1.0
    for keep, all_parts in DETAIL:
        if not all_parts:
            for o in meshes():
                if o["small"]:
                    bpy.data.objects.remove(o)
        if keep < 1.0:
            lighter(keep / before)
            before = keep
        vertices, indices = packed(corners(meshes(), scale, bones))
        if not details:  # thinning out the others leaves a few slivers off the paint
            missed = unpainted(name, vertices, indices)
            assert missed * 1000 < len(indices) // 3, f"{missed} triangles have no paint"
        blob += vertices.tobytes() + indices.tobytes()
        details.append(f"        (vertices: {len(vertices)}, indices: {len(indices)}),")
        print(f"detail {keep}: {len(indices) // 3} triangles, {len(vertices)} vertices")
    with open(os.path.join(OUT, f"{name}.mesh"), "wb") as f:
        f.write(blob)
    text = ["// Written by art/figures/bake.py; edit the figure's script instead.", "(", "    bones: ["]
    text.append('        (name: "root", parent: None, at: (0.0, 0.0, 0.0), roll: None),')
    for n, parent, x, y, z, roll in lines:
        r = float(roll) * scale
        roll = f"Some({r:.4f})" if r else "None"
        text.append(f'        (name: "{n}", parent: Some({bones.index(parent)}), at: {spot((x, y, z))}, roll: {roll}),')
    text += ["    ],", "    details: ["] + details + ["    ],", "    points: {"]
    for p in scene["points"]:
        n, b, x, y, z = p.split("|")
        text.append(f'        "{n}": (bone: {bones.index(b)}, at: {spot((x, y, z))}),')
    link = getattr(figure, "LINK", None)
    text += ["    },", f"    link: {f'Some({link * scale:.5f})' if link else None},", ")", ""]
    with open(os.path.join(OUT, f"{name}.ron"), "w") as f:
        f.write("\n".join(text))
    pictures(name)


def unpainted(name, vertices, indices):
    """How many triangles the baker left out: nothing it paints is wholly black."""
    middle = vertices["uv"][indices.reshape(-1, 3)].mean(1) / 65535 * SIZE
    x, y = np.clip(middle, 0, SIZE - 1).astype(int).T
    return int((np.load(work(name, "color.npy"))[y, x].max(1) == 0).sum())


def pictures(name):
    load = lambda channel: np.clip(np.load(work(name, f"{channel}.npy")), 0, 1)
    color, mask, surface, normal = (load(c) for c in PASSES)
    curve = np.where(color <= 0.0031308, color * 12.92, 1.055 * np.maximum(color, 1e-9) ** (1 / 2.4) - 0.055)
    whole = lambda a: np.round(np.clip(a, 0, 1) * 255).astype(np.uint8)
    save = lambda a, what, **how: Image.fromarray(a).save(os.path.join(OUT, f"{name}_{what}.webp"), method=6, **how)
    # Opacity holds how much is the owner's paint; "exact" keeps colour where that is none.
    save(whole(np.dstack([curve, mask[..., 0]])), "color", quality=90, exact=True)
    # Two axes of the bump; the third follows from them, so its place holds glow.
    save(whole(np.dstack([normal[..., 0], normal[..., 1], mask[..., 1]])), "normal", lossless=True)
    save(whole(surface), "surface", quality=88, use_sharp_yuv=True)


if __name__ == "__main__":
    name, step = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "all"
    SIZE = int(os.environ.get("BAKE_SIZE", importlib.import_module(name).TEXTURE))
    if step == "all":
        run = lambda s: subprocess.Popen([sys.executable, __file__, name, s])
        assert run("prepare").wait() == 0
        assert not any([p.wait() for p in [run(s) for s in PASSES]])
        assert run("export").wait() == 0
    elif step == "prepare":
        prepare(name)
    elif step == "export":
        export(name)
    else:
        bake(name, step)

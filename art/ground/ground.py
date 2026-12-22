"""Makes the ground's materials: turf, mud, gravel and rock.

    python ground.py turf      one of them
    python ground.py           all four

Each is a square of real shapes (blades of grass, stones, churned earth) seen
from straight above, which repeats without a seam. Writes `data/ground/NAME_*`:

    color    colour, with height as opacity
    surface  the bumps' x and y, roughness, openness

Needs Blender's Python module (bpy 5.3), SciPy and Pillow.
"""

import math
import os
import sys
import tempfile

import bpy
import numpy as np
from PIL import Image
from scipy.spatial import cKDTree

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../data/ground")
#: Metres a square covers, texels along it, and corners along its ground.
SIDE, TEXELS, GRID = 4.0, 1024, 768
SAMPLES = 24


# ---- Shapes, as arrays ----


def noise(rng, waves, falloff=1.0, stretch=(1.0, 1.0)):
    """A repeating bumpy field over the square, spread evenly about 0 with a
    deviation of 1. `waves` is the range of bumps along a side."""
    f = np.fft.fftfreq(GRID, 1 / GRID)
    k = np.hypot(f[:, None] / stretch[1], f[None, :] / stretch[0])
    low, high = waves
    band = np.where((k >= low) & (k <= high), np.maximum(k, 1e-9) ** -(1 + falloff), 0)
    field = np.fft.ifft2(np.fft.fft2(rng.normal(size=(GRID, GRID))) * band).real
    return field / field.std()


def look_up(field, at):
    """`field` at points of the square, wrapping round."""
    i = np.floor(at / SIDE * GRID).astype(int) % GRID
    return field[i[:, 1], i[:, 0]]


def cells(rng, count, stretch=(1.0, 1.0)):
    """Splits the square into `count` cells: which each corner is in, how far it
    is from the cell's edge, and from its middle along x and y."""
    size = SIDE * np.array(stretch)
    seeds = rng.random((count, 2)) * size
    at = np.stack(np.meshgrid(*[np.arange(GRID) / GRID] * 2), -1).reshape(-1, 2)
    d, i = cKDTree(seeds, boxsize=size).query(at * size, k=2)
    a, b = seeds[i[:, 0]], seeds[i[:, 1]]
    wrap = lambda v: v - size * np.round(v / size)
    edge = (d[:, 1] ** 2 - d[:, 0] ** 2) / (2 * np.linalg.norm(wrap(a - b), axis=1))
    off = wrap(at * size - a)
    shape = lambda v: v.reshape(GRID, GRID)
    return shape(i[:, 0]), shape(edge), shape(off[:, 0]), shape(off[:, 1])


def mix(a, b, t):
    return a + (b - a) * np.clip(t, 0, 1)[..., None]


def rgb(code):
    c = np.array([int(code[i : i + 2], 16) for i in (1, 3, 5)]) / 255
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def ramp(low, high, x):
    t = np.clip((x - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def add(points, faces, color, rough):
    """Puts a mesh in the scene nine times over, so the square's edges meet."""
    mesh = bpy.data.meshes.new("part")
    mesh.vertices.add(len(points))
    mesh.vertices.foreach_set("co", points.astype(np.float32).ravel())
    n = faces.shape[1]
    mesh.loops.add(faces.size)
    mesh.loops.foreach_set("vertex_index", faces.astype(np.int32).ravel())
    mesh.polygons.add(len(faces))
    mesh.polygons.foreach_set("loop_start", np.arange(len(faces), dtype=np.int32) * n)
    mesh.update()
    mesh.shade_smooth()
    paint = mesh.attributes.new("paint", "FLOAT_COLOR", "POINT")
    paint.data.foreach_set("color", np.column_stack([color, rough]).astype(np.float32).ravel())
    mesh.materials.append(bpy.data.materials["ground"])
    for i in (-1, 0, 1):
        for j in (-1, 0, 1):
            o = bpy.data.objects.new("part", mesh)
            o.location = (i * SIDE, j * SIDE, 0)
            bpy.context.scene.collection.objects.link(o)


def add_ground(height, color, rough):
    line = np.arange(GRID + 1)
    x, y = np.meshgrid(line * SIDE / GRID, line * SIDE / GRID)
    wrap = lambda a: a[line % GRID][:, line % GRID]
    i = (np.arange(GRID)[:, None] * (GRID + 1) + np.arange(GRID)).ravel()
    faces = np.column_stack([i, i + 1, i + GRID + 2, i + GRID + 1])
    points = np.column_stack([x.ravel(), y.ravel(), wrap(height).ravel()])
    add(points, faces, wrap(color).reshape(-1, 3), wrap(rough).ravel())


def add_blades(at, z, length, width, way, lean, color, rough=0.8):
    """Blades of grass rooted at `at`, each arching over the way it leans."""
    n, joints = len(at), 5
    t = np.linspace(0, 1, joints)[None, :, None]
    ahead = np.column_stack([np.cos(way), np.sin(way)])[:, None, :]
    side = np.column_stack([-np.sin(way), np.cos(way)])[:, None, :]
    length, lean = length[:, None, None], lean[:, None, None]
    out = length * np.sin(lean * (0.35 + 0.65 * t)) * t
    up = length * np.cos(lean * (0.35 + 0.65 * t)) * t
    half = width[:, None, None] * (1 - t**2 * 0.92) / 2
    edges = []
    for s in (-1, 1):
        flat = at[:, None, :] + ahead * out + side * half * s
        # A fold down the middle would cost another row; a tilt catches light nearly as well.
        edges.append(np.concatenate([flat, z[:, None, None] + up + half * s * 0.5], -1))
    points = np.stack(edges, 2).reshape(-1, 3)
    k = (np.arange(n)[:, None] * joints * 2 + np.arange(joints - 1) * 2).ravel()
    faces = np.column_stack([k, k + 1, k + 3, k + 2])
    shade = (0.45 + 0.65 * np.linspace(0, 1, joints))[None, :, None, None]
    colors = np.broadcast_to(color[:, None, None, :] * shade, (n, joints, 2, 3)).reshape(-1, 3)
    add(points, faces, colors, np.full(len(points), rough))


def ball(detail):
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=detail)
    o = bpy.context.object
    points = np.array([v.co for v in o.data.vertices])
    faces = np.array([p.vertices for p in o.data.polygons])
    bpy.data.objects.remove(o)
    return points, faces


def add_stones(rng, at, z, size, color, rough=0.8, detail=4):
    """Stones broken by a few flat cuts each, half sunk in the ground."""
    base, faces = ball(detail)
    points, colors = [], []
    for p, h, s, c in zip(at, z, size, color):
        v = base.copy()
        for _ in range(11):
            cut = rng.normal(size=3)
            cut /= np.linalg.norm(cut)
            over = np.maximum(v @ cut - rng.uniform(0.55, 0.9), 0)
            v -= over[:, None] * cut * 0.94
        lumps = sum(np.sin(v @ rng.normal(size=3) * f + rng.uniform(0, 6)) / f for f in (3, 5, 9, 14))
        v *= (1 + 0.05 * lumps)[:, None]
        a = rng.uniform(0, 2 * math.pi)
        turn = np.array([[math.cos(a), -math.sin(a), 0], [math.sin(a), math.cos(a), 0], [0, 0, 1]])
        v = v * [s * rng.uniform(0.8, 1.25), s * rng.uniform(0.65, 1.0), s * rng.uniform(0.45, 0.75)] @ turn.T
        points.append(v + [*p, h + s * 0.12])
        # Earth clings to the lower half.
        clean = ramp(-0.1, 0.45, base[:, 2] + 0.12 * lumps)
        colors.append(mix(np.broadcast_to(rgb("#463b2b"), v.shape), c * (1 + 0.10 * lumps)[:, None], clean))
    n = np.arange(len(points))[:, None, None] * len(base)
    add(np.vstack(points), (faces[None] + n).reshape(-1, 3), np.vstack(colors), np.full(len(points) * len(base), rough))


# ---- Materials ----


def earth(rng, height):
    """Bare soil's colour for a bumpy `height`: darker in the hollows. Nothing
    in it is so broad that the eye would catch the square repeating."""
    patches = noise(rng, (7, 40), 0.4)
    grit = noise(rng, (60, 380), -0.4)
    color = mix(np.broadcast_to(rgb("#382f21"), (GRID, GRID, 3)), rgb("#6b5e45"), 0.5 + 0.2 * height + 0.16 * patches)
    return color * (1 + 0.13 * grit)[..., None]


def scattered(rng, count, sizes):
    """Places and sizes for `count` things, most of them small."""
    low, high = sizes
    return rng.random((count, 2)) * SIDE, low * (high / low) ** (rng.random(count) ** 2.2)


STONES = ["#8a8075", "#75695c", "#9a8f80", "#6b6660", "#85725e"]


def stone_colors(rng, count):
    return np.array([rgb(STONES[i]) for i in rng.integers(len(STONES), size=count)]) * rng.uniform(0.7, 1.15, (count, 1))


def turf(rng):
    h = noise(rng, (2, 200), 0.7)
    add_ground(h * 0.012, earth(rng, h) * 0.75, np.full((GRID, GRID), 0.95))
    health, thick = noise(rng, (5, 30), 0.3), noise(rng, (6, 40), 0.3)

    def grass(count, length, lean, dry, tufts):
        root = rng.random((tufts, 2)) * SIDE
        which = rng.integers(tufts, size=count)
        at = (root[which] + rng.normal(size=(count, 2)) * 0.035) % SIDE
        keep = look_up(thick, at) + rng.normal(size=count) * 0.5 > -1.15
        at, which = at[keep], which[keep]
        n = len(at)
        good = look_up(health, at) * 0.5 + rng.normal(size=n) * 0.45 - dry
        green = mix(np.broadcast_to(rgb("#56602c"), (n, 3)), rgb("#7d8440"), rng.random(n))
        straw = mix(np.broadcast_to(rgb("#9b8a58"), (n, 3)), rgb("#c2b07c"), rng.random(n))
        color = mix(straw, green, ramp(-0.5, 0.5, good)) * rng.uniform(0.75, 1.15, (n, 1))
        way = rng.random(tufts)[which] * 2 * math.pi + rng.normal(size=n) * 1.1
        z = look_up(h, at) * 0.012
        add_blades(at, z, rng.uniform(*length, n), rng.uniform(0.004, 0.009, n), way, rng.uniform(*lean, n), color)

    # Last year's grass lies flat beneath this year's.
    grass(16000, (0.06, 0.15), (1.40, 1.55), 1.1, 5000)
    grass(52000, (0.05, 0.13), (0.45, 1.35), 0.0, 6500)


def mud(rng):
    # Clods and hollows, pressed about by boots and wheels.
    big, mid = noise(rng, (4, 12), 0.4), noise(rng, (8, 40), 0.5)
    lumps = 1 - np.abs(noise(rng, (14, 70), 0.5)) * 0.8
    fine = noise(rng, (50, 380), 0.2)
    h = 0.55 * big + 0.42 * mid + 0.40 * lumps
    level = np.quantile(h, 0.20)
    # Water finds its level in the hollows and leaves it smooth.
    wet = ramp(0.55, 0.0, h - level)
    h = np.maximum(h, level) + 0.07 * fine * (1 - wet)
    color = mix(earth(rng, h - h.mean()), rgb("#27211a"), wet * 0.85)
    add_ground(h * 0.030, color, 0.93 - 0.55 * wet)
    at, size = scattered(rng, 420, (0.008, 0.035))
    add_stones(rng, at, look_up(h, at) * 0.030, size, stone_colors(rng, 420) * 0.8, detail=3)


def gravel(rng):
    h = noise(rng, (6, 300), 0.5)
    add_ground(h * 0.012, earth(rng, h), np.full((GRID, GRID), 0.93))
    for count, sizes, detail in ((5200, (0.008, 0.022), 2), (1500, (0.02, 0.055), 3), (90, (0.06, 0.15), 5)):
        at, size = scattered(rng, count, sizes)
        add_stones(rng, at, look_up(h, at) * 0.012 - size * 0.1, size, stone_colors(rng, count), detail=detail)


def ledges(rng, beds, joints):
    """Splits a cliff into `beds` level layers, each cut across in about
    `joints` places: which block each corner is in, and how far it is from the
    block's edge."""
    y, x = np.meshgrid(*[np.arange(GRID) / GRID] * 2, indexing="ij")
    # Nothing in nature is ruled straight.
    y = (y + 0.012 * noise(rng, (2, 12), 0.8) + 0.0025 * noise(rng, (12, 90), 0.5)) % 1
    x = (x + 0.010 * noise(rng, (3, 40), 0.6)) % 1

    def split(at, count):
        cuts = np.sort((np.arange(count) + rng.uniform(-0.38, 0.38, count)) / count)
        i = np.searchsorted(cuts, at) % count
        gap = lambda c: np.abs((at - c + 0.5) % 1 - 0.5) * SIDE
        return i, np.minimum(gap(cuts[i]), gap(cuts[i - 1]))

    bed, edge = split(y, beds)
    block = np.zeros_like(bed)
    for k in range(beds):
        i, gap = split(x, joints + rng.integers(-1, 2))
        here = bed == k
        block[here], edge[here] = k * 64 + i[here], np.minimum(edge, gap * 1.3)[here]
    return block, edge


def rock(rng):
    """Beds of split stone, seen square on: x runs along the cliff and y up it."""
    h, shade, split = (np.zeros((GRID, GRID)) for _ in range(3))
    for beds, joints, tall in ((8, 3, 0.20), (27, 6, 0.07)):
        block, edge = ledges(rng, beds, joints)
        out = rng.random(beds * 64)[block]
        h += tall * (out - 0.45 * np.exp(-edge / 0.035))
        shade += rng.normal(size=beds * 64)[block] * 0.45
        split = np.maximum(split, ramp(0.018, 0.0, edge) * (0.4 + out * 0.4))
    which, edge, x, y = cells(rng, 1500, (0.8, 1.25))
    lean = rng.uniform(-0.35, 0.35, (1500, 2))[which]
    h += lean[..., 0] * x + lean[..., 1] * y
    rough, worn = noise(rng, (20, 380), 0.3), noise(rng, (3, 60), 0.6)
    h += 0.004 * rough + 0.015 * worn
    streaks = noise(rng, (3, 70), 0.3, stretch=(1.0, 0.12))
    color = mix(np.broadcast_to(rgb("#4d463c"), (GRID, GRID, 3)), rgb("#8b7f6b"), 0.42 + 0.20 * shade + 0.10 * worn + 0.08 * streaks)
    color = mix(color, rgb("#26211b"), split * 0.8)
    # Moss and dust settle on whatever sticks out.
    color = mix(color, rgb("#5d5a3a"), ramp(0.6, 2.2, worn + 0.4 * rough) * 0.45) * (1 + 0.07 * rough)[..., None]
    add_ground(h, color, np.full((GRID, GRID), 0.85))


MATERIALS = {"turf": turf, "mud": mud, "gravel": gravel, "rock": rock}


# ---- Photographs ----


def studio():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    camera.data.type, camera.data.ortho_scale = "ORTHO", SIDE
    camera.location = (SIDE / 2, SIDE / 2, 5)
    scene.collection.objects.link(camera)
    scene.camera = camera
    scene.render.engine = "CYCLES"
    scene.cycles.samples, scene.cycles.use_denoising = SAMPLES, False
    scene.cycles.max_bounces = 0
    scene.render.resolution_x = scene.render.resolution_y = TEXELS
    scene.view_settings.view_transform = "Raw"
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    material = bpy.data.materials.new("ground")
    material.use_nodes = True
    tree = material.node_tree
    tree.nodes.clear()
    new, link = tree.nodes.new, tree.links.new
    glow, end = new("ShaderNodeEmission"), new("ShaderNodeOutputMaterial")
    link(glow.outputs[0], end.inputs[0])
    paint = new("ShaderNodeAttribute")
    paint.attribute_name = "paint"
    where, split, rest = new("ShaderNodeNewGeometry"), new("ShaderNodeSeparateXYZ"), new("ShaderNodeCombineXYZ")
    link(where.outputs["Position"], split.inputs[0])
    open_ = new("ShaderNodeAmbientOcclusion")
    open_.inputs["Distance"].default_value = 0.12
    open_.samples = 8
    link(split.outputs["Z"], rest.inputs[0])
    link(paint.outputs["Alpha"], rest.inputs[1])
    link(open_.outputs["AO"], rest.inputs[2])
    views = {"color": paint.outputs["Color"], "normal": where.outputs["Normal"], "rest": rest.outputs[0]}
    return lambda view: link(views[view], glow.inputs[0])


def photograph(show, view):
    show(view)
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, "view.exr")
        bpy.context.scene.render.filepath = path
        bpy.ops.render.render(write_still=True)
        image = bpy.data.images.load(path)
        image.colorspace_settings.name = "Non-Color"
        pixels = np.empty(TEXELS * TEXELS * 4, np.float32)
        image.pixels.foreach_get(pixels)
        bpy.data.images.remove(image)
    return pixels.reshape(TEXELS, TEXELS, 4)[::-1, :, :3]


def make(name):
    show = studio()
    MATERIALS[name](np.random.default_rng(1919))
    color, normal, rest = (photograph(show, v) for v in ("color", "normal", "rest"))
    height, rough, openness = rest[..., 0], rest[..., 1], rest[..., 2]
    low, high = np.quantile(height, [0.002, 0.998])
    height = (height - low) / (high - low)
    print(f"{name}: {(high - low) * 100:.1f} cm deep, colour {color.mean((0, 1)).round(3)}")
    # A photograph's y runs down the picture, and so does the game's v.
    normal = normal / np.maximum(np.linalg.norm(normal, axis=2, keepdims=True), 1e-6)
    curve = np.where(color <= 0.0031308, color * 12.92, 1.055 * np.maximum(color, 1e-9) ** (1 / 2.4) - 0.055)
    whole = lambda *a: np.round(np.clip(np.dstack(a), 0, 1) * 255).astype(np.uint8)
    os.makedirs(OUT, exist_ok=True)
    save = lambda a, what, **how: Image.fromarray(a).save(os.path.join(OUT, f"{name}_{what}.webp"), method=6, **how)
    save(whole(curve, height), "color", quality=88, exact=True)
    save(whole(normal[..., 0] / 2 + 0.5, -normal[..., 1] / 2 + 0.5, rough, openness), "surface", lossless=True, exact=True)


if __name__ == "__main__":
    for name in sys.argv[1:] or MATERIALS:
        make(name)

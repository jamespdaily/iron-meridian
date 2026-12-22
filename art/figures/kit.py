"""Shapes and paints that figures are built from, in Blender.

Figures are built facing +x with +z up, in metres. Every object carries the
name of the bone that moves it; objects that share a mesh share its texture.
"""
import math
from contextlib import contextmanager

import bpy  # first: it brings the other two
import bmesh
from mathutils import Euler, Matrix, Vector

PI = math.pi
_places = [Matrix()]
_bone = ["root"]
_small = [False]
MATERIALS = {}
#: (name, parent, position, roll radius or None)
BONES = []
#: Named spots the game needs, such as a muzzle: name -> (bone, position).
POINTS = {}


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    _places[:], _bone[:], _small[:] = [Matrix()], ["root"], [False]
    MATERIALS.clear(), BONES.clear(), POINTS.clear()


@contextmanager
def at(x=0, y=0, z=0, rx=0, ry=0, rz=0):
    """Builds what is inside moved and turned."""
    turn = Euler((rx, ry, rz)).to_matrix().to_4x4()
    _places.append(_places[-1] @ Matrix.Translation((x, y, z)) @ turn)
    try:
        yield
    finally:
        _places.pop()


@contextmanager
def along(a, b):
    """Builds what is inside with +z running from `a` towards `b`."""
    a, b = Vector(a), Vector(b)
    turn = (b - a).to_track_quat("Z", "Y").to_matrix().to_4x4()
    _places.append(_places[-1] @ Matrix.Translation(a) @ turn)
    try:
        yield (b - a).length
    finally:
        _places.pop()


@contextmanager
def bone(name, parent="root", roll=None):
    """Hangs what is inside on a new bone at the current place."""
    BONES.append((name, parent, _places[-1].translation.copy(), roll))
    _bone.append(name)
    try:
        yield
    finally:
        _bone.pop()


@contextmanager
def small():
    """Marks what is inside as too small to draw from far away."""
    _small.append(True)
    try:
        yield
    finally:
        _small.pop()


@contextmanager
def hang(name):
    """Hangs what is inside on a bone that is already there."""
    _bone.append(name)
    try:
        yield
    finally:
        _bone.pop()


def point(name, x=0, y=0, z=0):
    POINTS[name] = (_bone[-1], _places[-1] @ Vector((x, y, z)))


# ---- Shapes ----


def place(mesh, material=None, bevel=0.0, segments=2, smooth_angle=40):
    if material is not None and not mesh.materials:
        mesh.materials.append(MATERIALS[material])
    obj = bpy.data.objects.new(material or mesh.name, mesh)
    obj.matrix_world = _places[-1]
    obj["bone"] = _bone[-1]
    obj["small"] = _small[-1]
    bpy.context.scene.collection.objects.link(obj)
    mesh.shade_smooth()
    if bevel:
        m = obj.modifiers.new("bevel", "BEVEL")
        m.width, m.segments, m.limit_method = bevel, segments, "ANGLE"
        m.angle_limit, m.harden_normals = math.radians(30), True
    elif smooth_angle:
        mesh.set_sharp_from_angle(angle=math.radians(smooth_angle))
    return obj


def again(obj, x=0, y=0, z=0, rx=0, ry=0, rz=0):
    """Another copy of `obj` at a new place, sharing its mesh and texture."""
    with at(x, y, z, rx, ry, rz):
        copy = bpy.data.objects.new(obj.name, obj.data)
        copy.matrix_world = _places[-1]
        copy["bone"], copy["small"] = _bone[-1], _small[-1]
        bpy.context.scene.collection.objects.link(copy)
        for m in obj.modifiers:
            c = copy.modifiers.new(m.name, m.type)
            for key in ("width", "segments", "limit_method", "angle_limit", "harden_normals"):
                setattr(c, key, getattr(m, key))
        return copy


def shape(build):
    bm = bmesh.new()
    build(bm)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    mesh = bpy.data.meshes.new("shape")
    bm.to_mesh(mesh)
    bm.free()
    return mesh


def box(size, centre, material, bevel=0.015, turn=(0, 0, 0), taper=(1, 1), segments=2):
    """`taper` shrinks the top along x and y."""
    sx, sy, sz = size

    def build(bm):
        for v in bmesh.ops.create_cube(bm, size=1)["verts"]:
            tx, ty = taper if v.co.z > 0 else (1, 1)
            v.co = Vector((v.co.x * sx * tx, v.co.y * sy * ty, v.co.z * sz))

    with at(*centre, *turn):
        return place(shape(build), material, min(bevel, 0.45 * min(size)), segments)


def plate(points, width, centre, material, bevel=0.02, plane="xz", turn=(0, 0, 0), segments=2):
    """An outline given thickness `width`: side view ("xz"), plan ("xy") or front ("yz")."""
    lay = {
        "xz": lambda p, s: (p[0], s, p[1]),
        "xy": lambda p, s: (p[0], p[1], s),
        "yz": lambda p, s: (s, p[0], p[1]),
    }[plane]

    def build(bm):
        near = [bm.verts.new(lay(p, -width / 2)) for p in points]
        far = [bm.verts.new(lay(p, width / 2)) for p in points]
        bm.faces.new(near)
        bm.faces.new(far[::-1])
        for i in range(len(points)):
            j = (i + 1) % len(points)
            bm.faces.new((near[j], near[i], far[i], far[j]))

    with at(*centre, *turn):
        return place(shape(build), material, bevel, segments)


def loft(sections, material, bevel=0.03, segments=2):
    """Skins cross-sections given as (x, [(y, z), ...]), all with as many corners."""

    def build(bm):
        rings = [[bm.verts.new((x, y, z)) for y, z in ps] for x, ps in sections]
        n = len(rings[0])
        for a, b in zip(rings, rings[1:]):
            for i in range(n):
                bm.faces.new((a[i], a[(i + 1) % n], b[(i + 1) % n], b[i]))
        bm.faces.new(rings[0])
        bm.faces.new(rings[-1])

    return place(shape(build), material, bevel, segments)


def lathe(profile, material, axis="z", centre=(0, 0, 0), sides=24, bevel=0.0, turn=(0, 0, 0), caps=True):
    """Spins (radius, along) points round `axis`. Ends are capped, or joined
    into a tube if the profile comes back to the radius it left."""

    def build(bm):
        rings = []
        for r, h in profile:
            if r < 1e-5:
                rings.append([bm.verts.new((0, 0, h))])
            else:
                turns = [2 * PI * i / sides for i in range(sides)]
                rings.append([bm.verts.new((r * math.cos(a), r * math.sin(a), h)) for a in turns])
        first, last = profile[0], profile[-1]
        closed = first == last
        if closed:
            rings[-1] = rings[0]
        for a, b in zip(rings, rings[1:]):
            for i in range(sides):
                j = (i + 1) % sides
                corners = []
                for v in (a[i % len(a)], a[j % len(a)], b[j % len(b)], b[i % len(b)]):
                    if v not in corners:
                        corners.append(v)
                if len(corners) > 2:
                    bm.faces.new(corners)
        if closed:
            for v in [v for v in bm.verts if not v.link_faces]:
                bm.verts.remove(v)
        elif caps:
            for ring in (rings[0], rings[-1]):
                if len(ring) > 2:
                    bm.faces.new(ring)

    lay = {"z": (0, 0, 0), "x": (0, PI / 2, 0), "y": (-PI / 2, 0, 0)}[axis]
    with at(*centre, *turn), at(0, 0, 0, *lay):
        return place(shape(build), material, bevel, 2, 35)


def rod(a, b, radius, material, sides=10, end=None):
    with along(a, b) as length:
        return lathe([(radius, 0), (radius if end is None else end, length)], material, sides=sides)


def pipe(points, radius, material, sides=8, smooth=3, squash=1.0):
    """A bent tube through `points`."""
    ps = [Vector(p) for p in points]
    for _ in range(smooth if len(ps) > 2 else 0):
        cut = [ps[0]]
        for a, b in zip(ps, ps[1:]):
            cut += [a.lerp(b, 0.25), a.lerp(b, 0.75)]
        ps = cut + [ps[-1]]
    ps = [p for i, p in enumerate(ps) if i == 0 or (p - ps[i - 1]).length > radius * 0.35]

    def build(bm):
        rings, side = [], None
        for i, p in enumerate(ps):
            d = (ps[min(i + 1, len(ps) - 1)] - ps[max(i - 1, 0)]).normalized()
            if side is None:
                side = d.cross(Vector((0, 0, 1)) if abs(d.z) < 0.9 else Vector((1, 0, 0))).normalized()
            side = (side - d * side.dot(d)).normalized()
            up = side.cross(d)
            turns = [2 * PI * k / sides for k in range(sides)]
            rings.append(
                [bm.verts.new(p + side * radius * math.cos(a) + up * radius * squash * math.sin(a)) for a in turns]
            )
        for a, b in zip(rings, rings[1:]):
            for k in range(sides):
                bm.faces.new((a[k], a[(k + 1) % sides], b[(k + 1) % sides], b[k]))
        bm.faces.new(rings[0])
        bm.faces.new(rings[-1])

    return place(shape(build), material, 0, 0, 50)


def skin(capsules, material, bones, keep=0.25, grain=0.014):
    """One soft body fused from `capsules`, each (point, radius, point, radius).

    It bends with `bones`, each (name, from, to, radius), or stays stiff on the
    current bone if there are none. `keep` is the share of its triangles kept."""

    def build(bm):
        for a, r, b, s in capsules:
            a, b = Vector(a), Vector(b)
            for p, size in ((a, r), (b, s)):
                bmesh.ops.create_icosphere(bm, subdivisions=3, radius=size, matrix=Matrix.Translation(p))
            turn = (b - a).to_track_quat("Z", "Y").to_matrix().to_4x4()
            middle = Matrix.Translation((a + b) / 2) @ turn
            bmesh.ops.create_cone(bm, cap_ends=True, segments=24, radius1=r, radius2=s, depth=(b - a).length, matrix=middle)

    obj = place(shape(build), material, 0, 0, 0)
    bends(obj, bones)
    fuse = obj.modifiers.new("fuse", "REMESH")
    fuse.mode, fuse.voxel_size, fuse.use_smooth_shade = "VOXEL", grain, True
    soften = obj.modifiers.new("soften", "SMOOTH")
    soften.iterations, soften.factor = 7, 0.5
    fewer = obj.modifiers.new("fewer", "DECIMATE")
    fewer.ratio = keep
    return obj


def bends(obj, bones):
    """Makes `obj` bend with `bones`, each (name, from, to, radius)."""
    if bones:
        spot = lambda p: "|".join(str(c) for c in _places[-1] @ Vector(p))
        obj["skin"] = [f"{name}|{spot(a)}|{spot(b)}|{r}" for name, a, b, r in bones]


def cloth(row, count, rows, material, bones, thick=0.012):
    """A sheet through the points `row(j)` gives, `count` across, for `rows` rows down."""

    def build(bm):
        grid = [[bm.verts.new(p) for p in row(j)] for j in range(rows)]
        for a, b in zip(grid, grid[1:]):
            for i in range(count - 1):
                bm.faces.new((a[i], b[i], b[i + 1], a[i + 1]))

    obj = place(shape(build), material, 0, 0, 0)
    bends(obj, bones)
    hem = obj.modifiers.new("hem", "SOLIDIFY")
    hem.thickness, hem.offset = thick, 0.0
    return obj


def weld(points, radius, material="weld"):
    """A bead of weld along a seam, lumpy like the real thing."""
    ps = [Vector(p) for p in points]
    fine = []
    for a, b in zip(ps, ps[1:]):
        n = max(1, round((b - a).length / (radius * 2.6)))
        fine += [a.lerp(b, i / n) for i in range(n)]
    fine.append(ps[-1])
    with small():
        obj = pipe(fine, radius, material, sides=5, smooth=0)
    for i, v in enumerate(obj.data.vertices):
        ring = i // 5
        middle = fine[min(ring, len(fine) - 1)]
        v.co = middle + (v.co - middle) * (0.85 if ring % 2 else 0.7)
    return obj


_stamps = {}


def bolt(p, out=(0, 0, 1), size=0.03, material="steel", kind="dome"):
    """A rivet ("dome") or hex bolt; all of one kind and size share a mesh."""
    key = (material, round(size, 4), kind)
    p, out = Vector(p), Vector(out)
    with small(), at(*p, *out.to_track_quat("Z", "Y").to_euler()):
        old = _stamps.get(key)
        try:
            if old is not None and old.name:
                return again(old)
        except ReferenceError:
            pass
        if kind == "dome":
            obj = lathe([(size, 0), (size * 0.85, size * 0.4), (size * 0.45, size * 0.68), (0, size * 0.75)], material, sides=7)
        else:
            profile = [(size * 1.5, 0), (size * 1.5, size * 0.2), (size, size * 0.2), (size, size * 0.8), (0, size * 0.9)]
            obj = lathe(profile, material, sides=6)
        _stamps[key] = obj
        return obj


def bolts(a, b, count, out=(0, 0, 1), size=0.03, material="steel", kind="dome"):
    a, b = Vector(a), Vector(b)
    for i in range(count):
        bolt(a.lerp(b, i / max(1, count - 1)), out, size, material, kind)


def lettering(text, size, material, font, depth=0.004):
    """Flat letters standing on the current place, facing its +z."""
    curve = bpy.data.curves.new("text", "FONT")
    curve.body, curve.size, curve.extrude, curve.resolution_u = text, size, depth, 3
    curve.align_x = curve.align_y = "CENTER"
    curve.font = bpy.data.fonts.load(font)
    holder = bpy.data.objects.new("text", curve)
    bpy.context.scene.collection.objects.link(holder)
    mesh = bpy.data.meshes.new_from_object(holder.evaluated_get(bpy.context.evaluated_depsgraph_get()))
    bpy.data.objects.remove(holder)
    mesh.materials.clear()
    return place(mesh, material, 0, 0, 30)


# ---- Paint ----


def linear(hexcode):
    h = hexcode.lstrip("#")
    c = [int(h[i : i + 2], 16) / 255 for i in (0, 2, 4)]
    return tuple(x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c)


class Nodes:
    """Shorthand for wiring up a shader."""

    def __init__(self, material):
        self.nodes, self.links = material.node_tree.nodes, material.node_tree.links

    def add(self, kind, inputs=(), **settings):
        node = self.nodes.new("ShaderNode" + kind)
        for key, value in settings.items():
            setattr(node, key, value)
        for key, value in dict(inputs).items():
            if isinstance(value, bpy.types.NodeSocket):
                self.links.new(value, node.inputs[key])
            else:
                node.inputs[key].default_value = value
        return node

    def math(self, op, a, b=0.0, clamp=False):
        return self.add("Math", {0: a, 1: b}, operation=op, use_clamp=clamp).outputs[0]

    def mul(self, a, b):
        return self.math("MULTIPLY", a, b)

    def ramp(self, x, low, high):
        """0 at `low` to 1 at `high`, eased at both ends."""
        inputs = {0: x, 1: low, 2: high}
        return self.add("MapRange", inputs, interpolation_type="SMOOTHSTEP").outputs[0]

    def mix(self, t, a, b):
        node = self.add("Mix", data_type="RGBA")
        for key, value in ((0, t), (6, a), (7, b)):
            if isinstance(value, bpy.types.NodeSocket):
                self.links.new(value, node.inputs[key])
            else:
                node.inputs[key].default_value = value if key == 0 else (*value, 1)
        return node.outputs[2]

    def blend(self, t, a, b):
        """`mix` for plain numbers."""
        node = self.add("Mix", {0: t, 2: a, 3: b}, data_type="FLOAT")
        return node.outputs[0]

    def noise(self, where, scale, detail=4.0, rough=0.6):
        inputs = {"Vector": where, "Scale": scale, "Detail": detail, "Roughness": rough}
        return self.add("TexNoise", inputs).outputs[0]


STEEL = linear("#8f8a80")
PRIMER = linear("#4a2a1a")
MUD = linear("#7b6246")
RUST = linear("#7a3f1d")
SOOT = linear("#1c1917")


def paint(
    name,
    color="#808080",
    team=0.0,
    rough=0.5,
    metal=0.0,
    wear=0.0,
    mud=0.6,
    grime=0.8,
    streaks=0.0,
    soot=0.0,
    cast=0.0,
    cloth=0.0,
    glow=0.0,
    ground=1.3,
):
    """A surface with its history on it.

    `team` hands its colour to the owner. `wear` chips edges down to steel,
    `mud` cakes what is low, `cast` pits it like cast armour, `cloth` wrinkles it.
    """
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    k = Nodes(m)
    k.nodes.clear()
    MATERIALS[name] = m
    geometry = k.add("NewGeometry")
    where, normal = geometry.outputs["Position"], geometry.outputs["Normal"]
    split = lambda v, i: k.add("SeparateXYZ", {0: v}).outputs[i]
    up, height = split(normal, 2), split(where, 2)

    # Owner-coloured paint is stored as a share of it, half being all of it,
    # so highlights have room above.
    base = tuple(0.21 * team + c * (1 - team) for c in linear(color)) if team else linear(color)
    team_share, roughness, metallic = team, rough, metal
    color = base
    if glow:
        height_map = 0.5
    else:
        broad = k.noise(where, 1.7, 3.0)
        patch = k.noise(where, 6.0, 5.0, 0.65)
        fine = k.noise(where, 26.0, 4.0, 0.7)
        occlusion = k.add("AmbientOcclusion", {"Distance": 0.28}, samples=16).outputs["AO"]
        crease = k.ramp(occlusion, 0.92, 0.25)
        rounded = k.add("Bevel", {"Radius": 0.030}, samples=8).outputs[0]
        sharp = k.add("VectorMath", {0: rounded, 1: normal}, operation="DOT_PRODUCT").outputs["Value"]
        edge = k.ramp(sharp, 0.995, 0.90)
        shade = lambda f: tuple(c * f for c in base)

        # The painter's part: light from above, colour that drifts, bright rims.
        color = k.mix(k.ramp(up, -0.8, 0.9), shade(0.66), shade(1.16))
        color = k.mix(k.mul(k.ramp(broad, 0.35, 0.68), 0.55), color, shade(1.34))
        color = k.mix(k.mul(k.ramp(patch, 0.48, 0.72), 0.6), color, shade(0.52))
        color = k.mix(k.mul(edge, 0.55), color, tuple(min(1.0, c * 1.75 + 0.02) for c in base))
        roughness = k.blend(patch, rough - 0.1, rough + 0.12)

        def lay(amount, tint, r, share_left=0.0, metal_to=None):
            nonlocal color, roughness, team_share, metallic
            color = k.mix(amount, color, tint)
            roughness = k.blend(amount, roughness, r)
            if team_share != 0.0:
                team_share = k.blend(amount, team_share, share_left * team)
            if metal_to is not None or metallic != 0.0:
                metallic = k.blend(amount, metallic, metal_to or 0.0)

        if grime:
            lay(k.mul(crease, k.mul(k.ramp(fine, 0.15, 0.55), grime * 0.85)), shade(0.16), 0.85, 0.9, metal)
        if streaks:
            stretched = k.add("Mapping", {"Vector": where, "Scale": (9.0, 9.0, 0.7)}).outputs[0]
            run = k.ramp(k.noise(stretched, 1.0, 3.0), 0.56, 0.74)
            side = k.ramp(up, 0.75, 0.2)
            lay(k.mul(k.mul(run, side), 0.85 * streaks), RUST, 0.8)
        if wear:
            ragged = k.math("ADD", k.mul(fine, 0.7), k.mul(patch, 0.3))
            bare = k.math("ADD", k.mul(edge, 0.55 * wear), k.math("ADD", ragged, 0.02 * wear))
            lay(k.ramp(bare, 0.66, 0.68), PRIMER, 0.7)
            lay(k.ramp(bare, 0.70, 0.72), STEEL, 0.5, 0.0, 1.0)
        if mud:
            low = k.ramp(height, ground, 0.0)
            caked = k.math("ADD", k.mul(low, 0.9), k.mul(k.math("SUBTRACT", patch, 0.5), 1.5))
            caked = k.math("ADD", caked, k.mul(crease, 0.25))
            lay(k.mul(k.ramp(caked, 0.38, 0.72), mud), k.mix(fine, tuple(c * 0.55 for c in MUD), MUD), 0.92)
            dust = k.mul(k.ramp(up, 0.6, 1.0), k.ramp(broad, 0.42, 0.75))
            lay(k.mul(dust, 0.6 * mud), MUD, 0.9)
        if soot:
            lay(k.mul(k.ramp(patch, 0.25, 0.6), soot), SOOT, 0.95)
        bumps = k.mul(fine, 0.25 + 1.5 * cast)
        bumps = k.math("ADD", bumps, k.mul(patch, 0.5 + 1.5 * cast))
        if cloth:
            folds = k.add("Mapping", {"Vector": where, "Scale": (5.0, 14.0, 5.0)}).outputs[0]
            bumps = k.math("ADD", bumps, k.mul(k.noise(folds, 1.0, 3.0), 5.0 * cloth))
        height_map = bumps

    value = lambda x: x if isinstance(x, bpy.types.NodeSocket) else k.add("Value").outputs[0]
    sockets = {}
    for key, v in (("team", team_share), ("rough", roughness), ("metal", metallic), ("glow", glow)):
        s = value(v)
        if s is not v:
            s.default_value = v
        sockets[key] = s
    if not isinstance(color, bpy.types.NodeSocket):
        rgb = k.add("RGB").outputs[0]
        rgb.default_value = (*color, 1)
        color = rgb
    sockets["color"] = color
    ao = k.add("AmbientOcclusion", {"Distance": 1.2}, samples=16).outputs["AO"]
    sockets["surface"] = k.add("CombineColor", {0: ao, 1: sockets["rough"], 2: sockets["metal"]}).outputs[0]
    sockets["mask"] = k.add("CombineColor", {0: sockets["team"], 1: sockets["glow"], 2: 0.0}).outputs[0]
    bsdf = k.add("BsdfPrincipled")
    if isinstance(height_map, bpy.types.NodeSocket):
        bump = k.add("Bump", {"Height": height_map, "Strength": 1.0, "Distance": 0.006 + 0.004 * cast})
        k.links.new(bump.outputs[0], bsdf.inputs["Normal"])
    emission, output = k.add("Emission"), k.add("OutputMaterial")
    m["_"] = 1
    _wiring[name] = (k, sockets, bsdf, emission, output)
    return m


_wiring = {}
#: The owner's colour in previews.
PREVIEW = (0.080, 0.090, 0.032)


def show(channel):
    """Makes every material give off `channel` ("color", "mask" or "surface") as
    flat light, or lie ready for its bumps to be read ("normal") or for a look at it ("preview")."""
    for name in MATERIALS:
        k, sockets, bsdf, emission, output = _wiring[name]
        if channel == "normal":
            k.links.new(bsdf.outputs[0], output.inputs[0])
        elif channel == "preview":
            tint = k.mix(sockets["team"], (1, 1, 1), tuple(c / 0.21 for c in PREVIEW))
            k.links.new(k.add("Mix", {6: sockets["color"], 7: tint, 0: 1.0}, data_type="RGBA", blend_type="MULTIPLY").outputs[2], bsdf.inputs["Base Color"])
            for key, slot in ( ("rough", "Roughness"), ("metal", "Metallic")):
                k.links.new(sockets[key], bsdf.inputs[slot])
            k.links.new(bsdf.outputs[0], output.inputs[0])
        else:
            k.links.new(sockets[channel], emission.inputs[0])
            k.links.new(emission.outputs[0], output.inputs[0])


def place_of():
    """Where building is happening now."""
    return _places[-1].copy()

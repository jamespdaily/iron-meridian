"""The Foreman: the Diesel Bloc's main tank. A big blunt gun on a low hull,
with the crew's whole life strapped to the outside."""
from math import cos, pi, sin

from mathutils import Vector

from kit import *

#: Metres in the game for each metre here.
SCALE = 0.72
#: How many texels its textures are across.
TEXTURE = 2048
FONT = "../../data/ui/fonts/dela.ttf"


def paints():
    paint("armour", "#6f7340", team=1.0, rough=0.62, wear=1.0, streaks=0.9, mud=0.75, ground=1.7)
    paint("cast", "#6f7340", team=1.0, rough=0.66, wear=0.9, streaks=0.8, cast=0.35, mud=0.5)
    paint("dark", "#34362a", team=0.25, rough=0.55, wear=1.0, streaks=0.4)
    paint("steel", "#7a756b", rough=0.58, metal=1.0, mud=0.5)
    paint("iron", "#4a4643", rough=0.62, metal=1.0, mud=0.7, wear=0.5)
    paint("gun", "#3a3836", rough=0.5, metal=1.0, mud=0.1, wear=0.6)
    paint("link", "#57504a", rough=0.6, metal=1.0, mud=1.0, wear=1.4, ground=2.2)
    paint("weld", "#6a6a45", team=0.8, rough=0.6, wear=0.3)
    paint("rust", "#7a4526", rough=0.85, wear=0.3, soot=0.55, mud=0.2)
    paint("rubber", "#26241f", rough=0.85, mud=0.9)
    paint("canvas", "#8b7a54", rough=0.95, mud=0.4, cloth=1.0)
    paint("blanket", "#5d4a3a", rough=0.95, mud=0.3, cloth=1.0)
    paint("wood", "#7c5733", rough=0.8, mud=0.5, streaks=0.5)
    paint("leather", "#4b3020", rough=0.6, mud=0.3)
    paint("brass", "#b98a44", rough=0.45, metal=1.0, mud=0.2)
    paint("signal", "#e0a81e", rough=0.5, wear=0.9, mud=0.45, streaks=0.4)
    paint("black", "#1c1b19", rough=0.6, wear=0.5, mud=0.3)
    paint("white", "#d8d0ba", rough=0.6, wear=0.8, mud=0.4, streaks=0.4)
    paint("glass", "#10181a", rough=0.08, mud=0.15, grime=0.3)
    paint("lamp", "#ffc77a", glow=1.0)
    paint("bore", "#0d0c0b", rough=0.9, mud=0.0, grime=0.0)


# ---- Running gear ----

#: The middle of the track, as seen from its side: (x, z).
WHEELS = [-1.72 + 0.68 * i for i in range(6)]
WHEEL_R, TRACK_Y, TRACK_W = 0.36, 1.30, 0.56
FRONT, BACK = (2.42, 0.72, 0.34), (-2.36, 0.68, 0.33)


def track_path():
    """Points round the loop, over sprocket, rollers and idler and under the wheels."""
    gap = 0.045
    fx, fz, fr = FRONT
    bx, bz, br = BACK
    points = []
    arc = lambda cx, cz, r, a0, a1, n: [
        (cx + r * cos(a0 + (a1 - a0) * i / n), cz + r * sin(a0 + (a1 - a0) * i / n)) for i in range(n + 1)
    ]
    points += arc(fx, fz, fr + gap, pi * 0.52, -pi * 0.24, 10)
    points += arc(WHEELS[-1], WHEEL_R + 0.09, WHEEL_R + gap, -pi * 0.24, -pi * 0.5, 4)
    points += arc(WHEELS[0], WHEEL_R + 0.09, WHEEL_R + gap, -pi * 0.5, -pi * 0.77, 4)
    points += arc(bx, bz, br + gap, -pi * 0.77, -pi * 1.52, 10)
    # The top run sags between its rollers.
    a, b = points[-1], points[0]
    for i in range(1, 24):
        t = i / 24
        sag = 0.045 * abs(sin(t * pi * 4))
        points.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t - sag))
    return [Vector(p) for p in points]


def spaced(points, count):
    """`count` spots evenly round a closed path: (point, angle)."""
    lengths = [(points[(i + 1) % len(points)] - p).length for i, p in enumerate(points)]
    total = sum(lengths)
    out = []
    for k in range(count):
        d = k * total / count
        i = 0
        while d > lengths[i]:
            d -= lengths[i]
            i += 1
        out.append(points[i].lerp(points[(i + 1) % len(points)], d / lengths[i]))
    spots = []
    for k, p in enumerate(out):
        d = out[(k + 1) % count] - out[k - 1]
        spots.append((p, math.atan2(d.y, d.x)))
    return spots, total / count


LINKS = 68
#: How far apart they are.
LINK = spaced(track_path(), LINKS)[1]


def link():
    """One track link, lying on its back at the origin: +x along the track, -z outwards."""
    parts = [box((0.165, TRACK_W, 0.045), (0, 0, 0), "link", 0.010, segments=1)]
    parts.append(box((0.05, TRACK_W * 0.96, 0.05), (0.03, 0, 0.034), "link", 0.012, taper=(0.6, 0.97), segments=1))
    for y in (-1, 1):
        parts.append(box((0.10, 0.07, 0.03), (-0.045, y * TRACK_W * 0.30, 0.03), "link", 0, segments=1))
        parts.append(rod((0.085, y * TRACK_W * 0.52, 0), (0.085, y * TRACK_W * 0.40, 0), 0.022, "steel", 5))
    parts.append(box((0.06, 0.05, 0.10), (0, 0, -0.06), "link", 0, taper=(1.4, 1.6)))
    return parts


def track(side):
    spots, pitch = spaced(track_path(), LINKS)
    first = None
    for k, (p, angle) in enumerate(spots):
        after, turned = spots[(k + 1) % LINKS]
        with at(p.x, side * TRACK_Y, p.y, 0, -angle, 0):
            here = place_of()
            if first is None:
                home = here.inverted()
                parts = link()
                first = [(o, home @ o.matrix_world) for o in parts]
            else:
                parts = []
                for o, offset in first:
                    copy = again(o)
                    copy.matrix_world = here @ offset
                    parts.append(copy)
        with at(after.x, side * TRACK_Y, after.y, 0, -turned, 0):
            step = place_of() @ here.inverted()
        for o in parts:
            o["step"] = [x for row in step for x in row]
    return pitch


def road_wheel():
    r, w = WHEEL_R, 0.16
    tyre = [(r * 0.80, -w / 2), (r * 0.97, -w / 2), (r, -w * 0.34), (r, w * 0.34), (r * 0.97, w / 2), (r * 0.80, w / 2), (r * 0.80, -w / 2)]
    disc = [(0, 0.05), (r * 0.2, 0.05), (r * 0.28, 0.0), (r * 0.62, -0.035), (r * 0.74, 0.06), (r * 0.82, 0.06), (r * 0.82, -0.06), (0, -0.06)]
    parts = [lathe(tyre, "rubber", "y", sides=28), lathe(disc, "armour", "y", sides=28)]
    parts.append(lathe([(0.085, 0.03), (0.085, 0.10), (0.06, 0.125), (0, 0.13)], "dark", "y", sides=12))
    for i in range(6):
        a = 2 * pi * i / 6
        bolt((cos(a) * r * 0.42, 0.022, sin(a) * r * 0.42), (0, 1, 0), 0.028, "steel", "hex")
    return parts


def toothed(r, teeth):
    """The drive sprocket and the idler."""
    disc = [(0, 0.10), (r * 0.25, 0.10), (r * 0.32, 0.05), (r * 0.7, 0.03), (r * 0.78, 0.09), (r * 0.92, 0.09), (r * 0.92, -0.09), (0, -0.09)]
    lathe(disc, "armour" if teeth else "dark", "y", sides=24)
    for i in range(teeth):
        a = 2 * pi * i / teeth
        with at(cos(a) * r * 0.97, 0, sin(a) * r * 0.97, 0, -a, 0):
            box((0.09, 0.05, 0.06), (0, 0.04, 0), "iron", 0.01, taper=(0.9, 0.9))
    for i in range(8):
        a = 2 * pi * i / 8
        bolt((cos(a) * r * 0.5, 0.045, sin(a) * r * 0.5), (0, 1, 0), 0.024, "steel", "hex")


def running_gear():
    for side, name in ((1, "l"), (-1, "r")):
        track(side)
        face = 0 if side > 0 else pi
        for i, x in enumerate(WHEELS):
            with at(x, side * (TRACK_Y + 0.13), WHEEL_R + 0.09), bone(f"wheel.{name}{i}", roll=WHEEL_R), at(rz=face):
                road_wheel()
            # A trailing arm to each wheel.
            box((0.42, 0.08, 0.10), (x + 0.15, side * (TRACK_Y - 0.12), WHEEL_R + 0.18), "dark", 0.02, (0, 0.5, 0))
        for (x, z, r), teeth, part in ((FRONT, 13, "sprocket"), (BACK, 0, "idler")):
            with at(x, side * (TRACK_Y + 0.10), z), bone(f"{part}.{name}", roll=r), at(rz=face):
                toothed(r, teeth)
        for x in (-1.2, 0.05, 1.3):
            with at(x, side * TRACK_Y, 0.985):
                lathe([(0.055, -0.13), (0.075, -0.12), (0.075, 0.12), (0.055, 0.13)], "dark", "y", sides=12)


# ---- Hull ----


def hull():
    side = [(-2.62, 0.56), (-2.80, 1.02), (-2.62, 1.52), (-1.15, 1.60), (1.02, 1.60), (1.50, 1.52), (2.86, 0.98), (2.80, 0.78), (2.28, 0.44), (-2.30, 0.40)]
    plate(side, 1.98, (0, 0, 0), "armour", 0.035)
    for y in (-0.995, 0.995):
        weld([(1.50, y, 1.52), (2.86, y, 0.98), (2.80, y, 0.78)], 0.018)
    weld([(1.50, -0.96, 1.535), (1.50, 0.96, 1.535)], 0.018)
    weld([(2.875, -0.96, 0.975), (2.875, 0.96, 0.975)], 0.018)
    # Bolted belly plate and tow points.
    bolts((2.83, -0.8, 0.86), (2.83, 0.8, 0.86), 8, (1, 0, -0.1), 0.032, "steel", "hex")
    for y in (-0.62, 0.62):
        for dy in (-0.07, 0.07):
            plate([(0, 0), (0.20, 0.0), (0.24, 0.08), (0.16, 0.18), (0, 0.2)], 0.035, (2.72, y + dy, 0.72), "dark", 0.01)
        pipe([(2.90, y - 0.05, 0.80), (3.04, y - 0.07, 0.72), (3.08, y, 0.68), (3.04, y + 0.07, 0.72), (2.90, y + 0.05, 0.80)], 0.024, "steel", 7)
    glacis()
    fenders()
    deck()
    rear()


def glacis():
    slope = math.atan2(0.54, 1.36)
    down = Vector((1.36, 0, -0.54)).normalized()
    out = Vector((0.54, 0, 1.36)).normalized()
    spot = lambda along, y, lift=0.0: Vector((1.50, y, 1.52)) + down * along + out * lift
    # Driver's hood with vision blocks.
    with at(*spot(0.34, 0.42), 0, slope, 0):
        box((0.52, 0.56, 0.16), (0, 0, 0.05), "cast", 0.05, taper=(0.8, 0.86))
        for y in (-0.15, 0.0, 0.15):
            box((0.06, 0.10, 0.06), (0.235, y, 0.075), "dark", 0.01, (0, 0.2, 0))
            box((0.02, 0.075, 0.035), (0.268, y, 0.08), "glass", 0.004, (0, 0.2, 0))
        pipe([(-0.10, -0.12, 0.13), (-0.10, -0.12, 0.18), (-0.10, 0.12, 0.18), (-0.10, 0.12, 0.13)], 0.014, "steel", 6, 1)
        weld([(0.27, -0.27, 0.01), (-0.27, -0.29, 0.01), (-0.27, 0.29, 0.01), (0.27, 0.27, 0.01)], 0.014)
    # Hull gunner's ball mount.
    with at(*spot(0.42, -0.46), 0, slope, 0):
        lathe([(0.23, 0), (0.21, 0.05), (0.13, 0.07), (0.12, 0.02)], "dark", sides=18)
        lathe([(0.12, 0.0), (0.12, 0.05), (0.08, 0.10), (0, 0.12)], "cast", sides=14)
        rod((0.02, 0, 0.08), (0.42, 0, 0.02), 0.028, "gun", 8)
        for i in range(8):
            a = 2 * pi * i / 8
            bolt((cos(a) * 0.19, sin(a) * 0.19, 0.055), (0, 0, 1), 0.02, "steel", "hex")
    # Spare links bolted across the nose, held by a bar.
    for i in range(6):
        with at(*spot(1.10, -0.62 + 0.25 * i, 0.045), 0, slope, 0):
            box((0.36, 0.21, 0.05), (0, 0, 0), "link", 0.012)
            box((0.10, 0.19, 0.05), (0.04, 0, 0.035), "link", 0.012, taper=(0.6, 0.95))
    rod(spot(1.16, -0.86, 0.12), spot(1.16, 0.86, 0.12), 0.018, "steel", 6)
    for y in (-0.84, 0.84):
        box((0.07, 0.05, 0.13), spot(1.16, y, 0.06), "dark", 0.01, (0, slope, 0))
    # Splash rail.
    with at(*spot(0.80, 0, 0.03), 0, slope, 0):
        for s in (-1, 1):
            plate([(0.16, 0), (0.20, 0), (-0.12, s * 0.9), (-0.16, s * 0.9)], 0.07, (0, 0, 0), "armour", 0.01, "xy")


def fenders():
    for s in (-1, 1):
        y = s * 1.32
        box((5.10, 0.70, 0.035), (-0.05, y, 1.165), "armour", 0.010)
        box((5.10, 0.03, 0.10), (-0.05, s * 1.66, 1.135), "armour", 0.010)
        plate([(2.48, 1.18), (2.92, 0.98), (3.06, 0.72), (3.03, 0.70), (2.88, 0.95), (2.46, 1.145)], 0.70, (0, y, 0), "armour", 0.008)
        plate([(-2.58, 1.18), (-2.92, 1.02), (-2.98, 0.86), (-2.95, 0.85), (-2.88, 0.99), (-2.56, 1.145)], 0.70, (0, y, 0), "armour", 0.008)
        # Hazard bars on the mudguard.
        for i in range(4):
            with at(2.965, y - 0.25 + 0.165 * i, 0.86, 0, 1.075, 0):
                box((0.24, 0.075, 0.008), (0, 0, 0.016), "signal", 0.002, (0, 0, 0.5))
        for x in (-2.3, -1.2, -0.1, 1.0, 2.1):
            plate([(0, 0), (0.60, 0), (0, -0.16)], 0.03, (x, s * 1.0, 1.145), "dark", 0.006, "yz", (0, 0, 0 if s > 0 else pi))
        bolts((-2.4, s * 1.60, 1.183), (2.3, s * 1.60, 1.183), 17, (0, 0, 1), 0.022, "weld")
        toolbox(-1.62, y, 0.92)
        toolbox(0.92, y, 0.98)
        lamp(2.62, s * 1.18, 1.30)
        # Side number plate and lifting eye.
        for x in (-2.1, 1.05):
            pipe([(x - 0.07, s * 0.90, 1.58), (x - 0.06, s * 0.90, 1.70), (x + 0.06, s * 0.90, 1.70), (x + 0.07, s * 0.90, 1.58)], 0.022, "steel", 6, 2)
    # Between the boxes: cans on the left, a rolled tarpaulin on the right.
    for i in range(3):
        jerrycan(-0.80 + 0.24 * i, 1.36)
    pipe([(-0.90, 1.34, 1.44), (-0.20, 1.34, 1.44)], 0.012, "leather", 6)
    with at(-0.40, -1.34, 1.31):
        lathe([(0.02, -0.46), (0.115, -0.45), (0.13, -0.40), (0.125, 0.0), (0.132, 0.40), (0.115, 0.45), (0.02, 0.46)], "canvas", "x", sides=14)
        for x in (-0.28, 0.28):
            lathe([(0.138, -0.025), (0.138, 0.025)], "leather", "x", (x, 0, 0), 14)
    # A tow cable looped down the right side.
    cable = [(2.1, -1.06, 1.24), (1.6, -1.04, 1.66), (0.6, -0.93, 1.64), (-0.8, -0.93, 1.64), (-1.8, -0.95, 1.60), (-2.3, -1.03, 1.30)]
    pipe(cable, 0.026, "iron", 6, 3)
    for p in (cable[0], cable[-1]):
        lathe([(0.045, -0.02), (0.075, -0.02), (0.075, 0.02), (0.045, 0.02), (0.045, -0.02)], "steel", "y", p, 12)
    # Shovel and pick on the left.
    rod((0.55, 1.03, 1.665), (1.45, 1.03, 1.60), 0.018, "wood", 7)
    plate([(0, -0.09), (0.18, -0.08), (0.25, 0), (0.18, 0.08), (0, 0.09)], 0.015, (0.31, 0.96, 1.66), "steel", 0.004, "xy", (0, 0, 0))


def toolbox(x, y, length):
    s = 1 if y > 0 else -1
    box((length, 0.50, 0.26), (x, y, 1.315), "armour", 0.020)
    box((length + 0.03, 0.53, 0.045), (x, y, 1.455), "armour", 0.012)
    with small():
        for dx in (-0.3, 0.3):
            box((0.06, 0.03, 0.10), (x + dx * length, y + s * 0.262, 1.42), "steel", 0.006)
            box((0.09, 0.015, 0.05), (x + dx * length, y - s * 0.262, 1.46), "dark", 0.004)
        pipe([(x - 0.07, y + s * 0.25, 1.36), (x - 0.06, y + s * 0.30, 1.34), (x + 0.06, y + s * 0.30, 1.34), (x + 0.07, y + s * 0.25, 1.36)], 0.010, "steel", 5, 1)


def jerrycan(x, y):
    with at(x, y, 1.36):
        box((0.17, 0.36, 0.40), (0, 0, 0), "dark", 0.035)
        for t in (0.75, -0.75):
            for dx in (-0.088, 0.088):
                box((0.012, 0.36, 0.03), (dx, 0, 0), "dark", 0.004, (t, 0, 0))
        for dx in (-0.045, 0, 0.045):
            rod((dx, -0.08, 0.235), (dx, 0.09, 0.235), 0.012, "dark", 6)
        lathe([(0.03, 0.19), (0.03, 0.24), (0, 0.25)], "steel", centre=(0, 0.135, 0), sides=8)


def lamp(x, y, z):
    with at(x, y, z):
        lathe([(0, -0.15), (0.08, -0.12), (0.125, -0.02), (0.135, 0.05), (0.12, 0.05), (0.11, 0.0)], "dark", "x", sides=16)
        lathe([(0.112, 0.0), (0.09, 0.03), (0, 0.045)], "lamp", "x", sides=14)
        rod((-0.04, 0, -0.14), (-0.04, 0, -0.08), 0.03, "dark", 8)
        for dy in (-0.16, 0.16):
            pipe([(-0.12, dy, -0.13), (-0.10, dy, 0.17), (0.12, dy, 0.17), (0.14, dy, -0.10)], 0.014, "steel", 5, 2)
        rod((0.0, -0.16, 0.165), (0.0, 0.16, 0.165), 0.012, "steel", 5)


def deck():
    # Raised engine deck: louvres either side of a hatch.
    box((1.35, 1.66, 0.10), (-1.88, 0, 1.60), "armour", 0.022, (0, 0.045, 0))
    for y in (-0.52, 0.52):
        box((1.06, 0.50, 0.05), (-1.86, y, 1.665), "dark", 0.012, (0, 0.045, 0))
        for i in range(9):
            box((0.035, 0.42, 0.055), (-2.30 + 0.11 * i, y, 1.68 - 0.045 * 0.11 * i), "iron", 0.006, (0, -0.6, 0))
    box((0.90, 0.40, 0.035), (-1.86, 0, 1.675), "armour", 0.010, (0, 0.045, 0))
    for x in (-2.22, -1.50):
        for y in (-0.16, 0.16):
            bolt((x, y, 1.70), (0, 0, 1), 0.024, "steel", "hex")
    pipe([(-1.94, -0.08, 1.69), (-1.94, -0.07, 1.74), (-1.94, 0.07, 1.74), (-1.94, 0.08, 1.69)], 0.012, "steel", 5, 1)
    # Filler caps.
    for y in (-0.62, 0.62):
        lathe([(0.10, 0), (0.10, 0.035), (0.08, 0.05), (0, 0.055)], "dark", centre=(-1.02, y, 1.60), sides=14)
        box((0.15, 0.03, 0.025), (-1.02, y, 1.655), "steel", 0.005)
    # Exhaust stacks leaning back, with heat shields and flapped mouths.
    for s in (-1, 1):
        y = s * 0.80
        pipe([(-2.12, y, 1.52), (-2.40, y, 1.60), (-2.55, y, 1.80)], 0.115, "rust", 14, 2)
        foot, top = Vector((-2.53, y, 1.76)), Vector((-2.80, y, 2.80))
        with along(foot, top) as length:
            lathe([(0.12, 0), (0.12, length), (0.095, length), (0.09, length - 0.25), (0, length - 0.25)], "rust", sides=16)
            lathe([(0.142, length * 0.93), (0.142, length * 0.99), (0.118, length * 0.99)], "rust", sides=16)
            lathe([(0.165, 0.10), (0.165, 0.62), (0.155, 0.62), (0.155, 0.10), (0.165, 0.10)], "dark", sides=16)
            for h in (0.14, 0.36, 0.58):
                lathe([(0.176, h - 0.018), (0.176, h + 0.018)], "steel", centre=(0, 0, 0), sides=16)
            point("exhaust." + ("l" if s > 0 else "r"), 0, 0, length)


def rear():
    # Two strapped fuel drums and the log every crew carries for soft ground.
    for s in (-1, 1):
        with at(-2.98, s * 0.52, 1.28):
            r = 0.235
            lathe([(0, -0.44), (r * 0.9, -0.44), (r * 0.92, -0.46), (r, -0.46), (r, -0.16), (r * 1.05, -0.145), (r, -0.13), (r, 0.13), (r * 1.05, 0.145), (r, 0.16), (r, 0.46), (r * 0.92, 0.46), (r * 0.9, 0.44), (0, 0.44)], "dark", "y", sides=20)
            for y in (-0.29, 0.29):
                lathe([(r + 0.012, y - 0.03), (r + 0.012, y + 0.03)], "steel", "y", sides=20)
        for y in (0.24, 0.80):
            plate([(-2.68, 1.0), (-3.22, 1.02), (-3.22, 1.08), (-2.70, 1.10)], 0.05, (0, s * y, 0), "dark", 0.01)
    with at(-3.02, 0, 0.88):
        lathe([(0, -1.02), (0.135, -1.02), (0.15, -0.96), (0.142, -0.3), (0.152, 0.35), (0.14, 0.96), (0.128, 1.02), (0, 1.02)], "wood", "y", sides=12)
        for y in (-0.7, 0.7):
            lathe([(0.156, y - 0.03), (0.156, y + 0.03)], "leather", "y", sides=12)
    for y in (-0.86, 0.86):
        lathe([(0.05, 0), (0.05, -0.05), (0, -0.05)], "signal", "x", (-2.80, y, 1.22), 10)


# ---- Turret ----


def turret():
    with at(0.20, 0, 1.60), bone("turret"):
        lathe([(1.04, -0.02), (1.04, 0.05), (0.98, 0.07)], "dark", sides=36)
        # Wider than it needs to be, cheeks sloped, with a deep overhang behind.
        ring = lambda w, t, low, high: [(-w, low), (-w * 1.03, low + (high - low) * 0.35), (-w * t, high), (w * t, high), (w * 1.03, low + (high - low) * 0.35), (w, low)]
        loft(
            [
                (-1.62, ring(0.74, 0.86, 0.22, 0.80)),
                (-1.28, ring(1.02, 0.82, 0.12, 0.94)),
                (-0.60, ring(1.14, 0.78, 0.06, 1.00)),
                (0.52, ring(1.16, 0.74, 0.06, 0.98)),
                (1.18, ring(0.80, 0.74, 0.10, 0.74)),
            ],
            "cast",
            0.045,
            3,
        )
        for s in (-1, 1):
            cheek(s)
        weld([(0.52, -0.845, 0.985), (-0.60, -0.885, 1.005), (-1.28, -0.83, 0.945)], 0.017)
        weld([(0.52, 0.845, 0.985), (-0.60, 0.885, 1.005), (-1.28, 0.83, 0.945)], 0.017)
        weld([(0.52, -0.84, 0.99), (0.52, 0.84, 0.99)], 0.016)
        cupola()
        hatch()
        bustle()
        # Lifting hooks, an aerial, and a lamp slaved to the gun.
        for x, y in ((0.62, 0.68), (0.62, -0.68), (-1.05, 0.80), (-1.05, -0.80)):
            pipe([(x - 0.06, y, 0.90), (x - 0.05, y, 1.05), (x + 0.05, y, 1.05), (x + 0.06, y, 0.90)], 0.022, "steel", 6, 2)
        lathe([(0.05, 0), (0.05, 0.06), (0.03, 0.10), (0.022, 0.20), (0, 0.20)], "dark", centre=(-1.10, 0.50, 0.96), sides=10)
        pipe([(-1.10, 0.50, 1.14), (-1.14, 0.51, 1.8), (-1.26, 0.53, 2.5)], 0.010, "gun", 5, 2)
        with at(0.55, 0.52, 1.16):
            lathe([(0, -0.13), (0.10, -0.10), (0.15, -0.01), (0.155, 0.07), (0.14, 0.07), (0.13, 0.02)], "dark", "x", sides=18)
            lathe([(0.132, 0.02), (0.10, 0.05), (0, 0.06)], "lamp", "x", sides=14)
            rod((-0.03, 0, -0.20), (-0.03, 0, -0.10), 0.03, "dark", 8)
        gun()


def cheek(s):
    """Bolted-on side armour carrying the tank's number."""
    lean = math.atan2(1.16 * 1.03 - 1.16 * 0.76, 0.6)
    with at(-0.10, s * 1.085, 0.69, -s * lean, 0, 0):
        plate([(-0.98, -0.20), (-0.90, 0.30), (0.62, 0.30), (0.82, 0.02), (0.72, -0.22)], 0.085, (0, s * 0.03, 0), "armour", 0.016)
        for x, z in ((-0.90, -0.13), (-0.84, 0.23), (-0.2, 0.24), (0.56, 0.23), (0.72, 0.02), (0.64, -0.15), (-0.1, -0.15)):
            bolt((x, s * 0.074, z), (0, s, 0), 0.03, "steel", "hex")
        with at(-0.42, s * 0.076, 0.045, pi / 2, 0, 0 if s < 0 else pi):
            lettering("47", 0.40, "white", FONT)
        for i in range(3):
            plate([(0, -0.10), (0.07, -0.10), (0.17, 0.12), (0.10, 0.12)], 0.006, (0.08 + 0.14 * i, s * 0.076, 0.0), "signal", 0.001)


def cupola():
    with at(-0.42, 0.36, 0.98):
        lathe([(0.40, -0.04), (0.40, 0.05), (0.37, 0.07), (0.36, 0.22), (0.33, 0.27), (0.28, 0.28), (0.28, 0.20), (0, 0.20)], "cast", sides=24)
        for i in range(8):
            a = 2 * pi * i / 8
            with at(cos(a) * 0.355, sin(a) * 0.355, 0.155, 0, 0, a):
                box((0.07, 0.15, 0.10), (0, 0, 0), "dark", 0.012)
                box((0.02, 0.11, 0.05), (0.032, 0, 0.008), "glass", 0.004)
        # The hatch stands open.
        with at(-0.31, 0, 0.27, 0, -1.25, 0):
            lathe([(0.27, 0), (0.27, 0.04), (0.20, 0.07), (0, 0.08)], "cast", centre=(-0.27, 0, 0), sides=20)
            lathe([(0.16, -0.03), (0.20, 0)], "leather", centre=(-0.27, 0, 0), sides=14)
        for i in range(10):
            a = 2 * pi * i / 10 + 0.3
            bolt((cos(a) * 0.385, sin(a) * 0.385, 0.05), (0, 0, 1), 0.02, "steel", "hex")


def hatch():
    with at(-0.32, -0.44, 0.99):
        lathe([(0.29, -0.03), (0.29, 0.04), (0.26, 0.07), (0, 0.085)], "armour", sides=20)
        box((0.10, 0.30, 0.05), (-0.28, 0, 0.05), "dark", 0.012)
        pipe([(0.10, -0.10, 0.07), (0.10, -0.09, 0.13), (0.10, 0.09, 0.13), (0.10, 0.10, 0.07)], 0.014, "steel", 6, 1)
    # A heavy machine gun on a post, with its shield and belt.
    with at(0.20, -0.44, 1.02):
        lathe([(0.09, -0.06), (0.05, 0.02), (0.04, 0.24), (0.06, 0.26), (0, 0.26)], "dark", sides=12)
        with at(0, 0, 0.33, 0, -0.06, 0.16):
            box((0.42, 0.10, 0.14), (-0.05, 0, 0), "gun", 0.014)
            box((0.12, 0.06, 0.06), (-0.31, 0, -0.01), "wood", 0.012)
            lathe([(0.050, 0.16), (0.050, 0.62), (0.036, 0.64), (0.030, 0.66), (0.030, 0.92), (0.045, 0.93), (0.045, 1.0), (0.02, 1.0)], "gun", "x", (0, 0, 0.015), 12)
            for i in range(5):
                lathe([(0.056, -0.012), (0.056, 0.012)], "iron", "x", (0.22 + 0.085 * i, 0, 0.015), 10)
            box((0.20, 0.13, 0.17), (0.0, 0.13, -0.03), "dark", 0.012)
            for s in (-1, 1):
                plate([(s * 0.06, -0.16), (s * 0.30, -0.10), (s * 0.28, 0.20), (s * 0.06, 0.24)], 0.02, (0.17, 0, 0), "armour", 0.006, "yz", (0, -0.2, 0))


def bustle():
    # A rack of rails holding bedrolls, a crate and a net.
    for z in (0.26, 0.52, 0.78):
        pipe([(-1.55, -0.78, z), (-2.10, -0.76, z), (-2.10, 0.76, z), (-1.55, 0.78, z)], 0.018, "steel", 6, 0)
    for y in (-0.76, -0.26, 0.26, 0.76):
        rod((-2.10, y, 0.24), (-2.10, y, 0.80), 0.015, "steel", 6)
    for i in range(6):
        rod((-1.60, -0.6 + 0.24 * i, 0.25), (-2.10, -0.6 + 0.24 * i, 0.25), 0.012, "steel", 5)
    rolls = (("canvas", 0.42, 0.42, 0.15, 0.62), ("blanket", 0.45, -0.30, 0.13, 0.66), ("canvas", 0.68, 0.02, 0.12, 0.9))
    for material, z, y, r, length in rolls:
        h = length / 2
        lathe([(0.02, -h), (r * 0.9, -h), (r, -h * 0.9), (r * 0.95, 0), (r, h * 0.9), (r * 0.9, h), (0.02, h)], material, "y", (-1.86, y, z), 14)
        for q in (-0.55, 0.55):
            lathe([(r + 0.008, q * h - 0.022), (r + 0.008, q * h + 0.022)], "leather", "y", (-1.86, y, z), 14)
    box((0.34, 0.30, 0.26), (-1.85, -0.58, 0.72), "wood", 0.012)
    for z in (0.63, 0.80):
        box((0.355, 0.315, 0.03), (-1.85, -0.58, z), "iron", 0.005)
    # Smoke dischargers low on each cheek.
    for s in (-1, 1):
        for i in range(3):
            with at(0.66 + 0.10 * i, s * (1.13 - 0.10 * i), 0.62, 0, 0, s * 0.55):
                with at(0, 0, 0, 0, 0.95, 0):
                    lathe([(0.052, -0.10), (0.052, 0.14), (0.040, 0.14), (0.038, 0.02), (0, 0.02)], "dark", sides=10)


def gun():
    with at(1.10, 0, 0.44), bone("gun", "turret"):
        # A cast mantlet as broad as a door, then a gun too big for the tank.
        section = lambda w, h, c: [(-w, -h + c), (-w + c, -h), (w - c, -h), (w, -h + c), (w, h - c), (w - c, h), (-w + c, h), (-w, h - c)]
        loft([(-0.10, section(0.66, 0.33, 0.10)), (0.12, section(0.66, 0.34, 0.12)), (0.34, section(0.46, 0.28, 0.14)), (0.50, section(0.27, 0.25, 0.12))], "cast", 0.03, 3)
        for y in (-0.52, 0.52):
            for z in (-0.18, 0.18):
                bolt((0.19, y, z), (1, 0, 0), 0.036, "steel", "hex")
        with at(0.27, -0.36, 0.06):
            lathe([(0.05, 0), (0.05, 0.05), (0.03, 0.05)], "dark", "x", sides=10)
            rod((0, 0, 0), (0.30, 0, 0), 0.024, "gun", 8)
        lathe([(0.225, 0.42), (0.235, 0.50), (0.235, 0.72), (0.205, 0.76)], "dark", "x", sides=24)
        lathe([(0.185, 0.70), (0.175, 1.30)], "armour", "x", sides=24)
        lathe([(0.176, 1.28), (0.215, 1.33), (0.225, 1.38), (0.225, 1.68), (0.215, 1.73), (0.170, 1.78)], "armour", "x", sides=24)
        lathe([(0.168, 1.76), (0.155, 2.30)], "armour", "x", sides=24)
        for x in (1.40, 1.66):
            lathe([(0.232, x - 0.02), (0.232, x + 0.02)], "steel", "x", sides=24)
        # Two-chamber muzzle brake, ringed like a finished smokestack.
        lathe([(0.17, 2.28), (0.255, 2.32), (0.265, 2.36), (0.265, 2.82), (0.25, 2.86), (0.15, 2.86), (0.135, 2.80)], "gun", "x", sides=28, caps=False)
        lathe([(0.136, 2.80), (0.13, 2.3), (0, 2.3)], "bore", "x", sides=20, caps=False)
        for x in (2.47, 2.68):
            for s in (-1, 1):
                box((0.11, 0.06, 0.26), (x, s * 0.245, 0), "bore", 0.02)
        for x in (2.335, 2.795):
            lathe([(0.272, x), (0.272, x + 0.04), (0.25, x + 0.04), (0.25, x), (0.272, x)], "signal", "x", sides=28)
        with at(2.90, 0, 0):
            point("muzzle")


def build():
    paints()
    running_gear()
    hull()
    turret()

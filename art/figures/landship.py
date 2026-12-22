"""A Bloc landship, dead since the first war: a battleship on tracks with its
back broken, on the horizon. Built about 9 metres long, so paint and
rust are as fine as they would look from there."""
import random
from math import cos, pi, sin

from kit import *

#: The game makes it full size.
SCALE = 1.0
TEXTURE = 2048


def paints():
    paint("hull", "#5d5641", rough=0.8, wear=1.6, streaks=1.15, mud=0.8, ground=1.6)
    paint("belt", "#4c4436", rough=0.8, wear=1.8, streaks=1.15, mud=0.8, ground=1.6)
    paint("eaten", "#6a4329", rough=0.9, wear=0.6, streaks=1.1, mud=0.7, soot=0.3, ground=1.6)
    paint("deck", "#5c5340", rough=0.85, wear=0.7, streaks=0.6, mud=0.9, ground=0.8)
    paint("rust", "#7a4526", rough=0.9, wear=0.3, soot=0.45, mud=0.5, streaks=0.6)
    paint("burnt", "#2c2520", rough=0.95, mud=0.4, soot=0.6)
    paint("iron", "#4f463c", rough=0.7, metal=0.6, mud=0.8, wear=0.7, ground=1.4)
    paint("steel", "#6d6457", rough=0.65, metal=0.7, mud=0.5, wear=0.5)
    paint("black", "#141210", rough=0.95, mud=0.0, grime=0.0)
    paint("signal", "#a5822e", rough=0.7, wear=1.0, mud=0.5, streaks=1.0)


#: The hull seen from in front: (y, z), half of it.
RIB = [(0.0, 0.10), (0.80, 0.10), (1.18, 0.55), (1.18, 1.30), (0.96, 1.62), (0.0, 1.62)]


def ring(grow=1.0, lift=0.0):
    half = [(y * grow, 0.86 + (z - 0.86) * grow + lift) for y, z in RIB]
    return half + [(-y, z) for y, z in half[1:-1][::-1]]


def shell(xs, ragged, rng):
    """Hull plating between the stations `xs`, torn at the end where `ragged` is."""
    for a, b in zip(xs, xs[1:]):
        loft([(a, ring()), (b, ring())], rng.choice(("hull", "belt", "eaten")), 0.02)
    # The torn end: tongues of plate, bent outwards.
    edge = xs[-1] if ragged > 0 else xs[0]
    points = ring()
    for (y0, z0), (y1, z1) in zip(points, points[1:] + points[:1]):
        count = max(2, round(math.hypot(y1 - y0, z1 - z0) / 0.24))
        for i in range(count):
            t0, t1 = i / count, (i + 1) / count
            reach = ragged * rng.uniform(0.05, 0.62)
            out = rng.uniform(-0.10, 0.14)
            at0 = (y0 + (y1 - y0) * t0, z0 + (z1 - z0) * t0)
            at1 = (y0 + (y1 - y0) * t1, z0 + (z1 - z0) * t1)
            tongue(edge, reach, at0, at1, out, rng)


def tongue(x, reach, a, b, out, rng):
    push = 1 + out
    far = lambda p: (p[0] * push, 0.86 + (p[1] - 0.86) * push)
    fa, fb = far(a), far(b)
    lean = rng.uniform(0.3, 1.0)

    def build(bm):
        thick = 0.96
        corners = []
        for k in (1.0, thick):
            corners.append([
                bm.verts.new((x - math.copysign(0.03, reach), a[0] * k, a[1])),
                bm.verts.new((x - math.copysign(0.03, reach), b[0] * k, b[1])),
                bm.verts.new((x + reach * lean, fb[0] * k, fb[1])),
                bm.verts.new((x + reach, fa[0] * k, fa[1])),
            ])
        o, i = corners
        bm.faces.new(o), bm.faces.new(i[::-1])
        for k in range(4):
            j = (k + 1) % 4
            bm.faces.new((o[j], o[k], i[k], i[j]))

    place(shape(build), "rust", 0)


def innards(x, way, rng):
    """What shows where the hull is torn open: decks, ribs, pipes, darkness."""
    box((0.05, 2.1, 1.36), (x - way * 0.55, 0, 0.86), "black", 0)
    for z in (0.55, 0.95, 1.32):
        box((0.75 + rng.uniform(0, 0.3), 2.14, 0.045), (x - way * 0.15, 0, z), "burnt", 0.008, (rng.uniform(-0.03, 0.03), way * rng.uniform(0.0, 0.14), 0))
    for y in (-0.72, -0.25, 0.3, 0.78):
        box((0.5 + rng.uniform(0, 0.25), 0.04, 1.42), (x - way * 0.2, y, 0.86), "rust", 0.008)
    for i in range(14):
        y, z = rng.uniform(-0.95, 0.95), rng.uniform(0.3, 1.5)
        droop = rng.uniform(0.05, 0.4)
        pipe([(x - way * 0.4, y, z), (x + way * 0.1, y, z), (x + way * rng.uniform(0.2, 0.6), y + rng.uniform(-0.1, 0.1), z - droop)], rng.uniform(0.012, 0.035), "steel", 6, 2)
    for k in range(3):
        rib = ring(0.965)
        where = x + way * (0.10 + 0.17 * k)
        # Fewer of the frame's bars are left the further out it is.
        for i, (p, q) in enumerate(zip(rib, rib[1:] + rib[:1])):
            if rng.random() > 0.22 * k:
                rod((where, *p), (where, *q), 0.035, "iron", 6)


def bogie(x, side, sunk=0.0, turn=0.0, shed=False):
    """One of its eight track units: each as big as a church."""
    with at(x, side * 1.52, -sunk, turn, 0, 0):
        outline = [(-0.88, 0.40), (-0.62, 0.05), (0.62, 0.05), (0.92, 0.46), (0.72, 0.80), (-0.66, 0.80)]
        inner = [(px * 0.86, 0.42 + (pz - 0.42) * 0.80) for px, pz in outline]
        plate(inner, 0.60, (0, 0, 0), "iron", 0.03)
        for i in range(5):
            lathe([(0.17, -0.32), (0.17, 0.32), (0.10, 0.34), (0.10, 0.38), (0, 0.38)], "steel" if i % 2 else "iron", "y", (-0.52 + 0.26 * i, 0, 0.24), 16)
        for px, pz, r in ((-0.68, 0.44, 0.24), (0.70, 0.47, 0.25)):
            lathe([(r, -0.32), (r, 0.32), (r * 0.5, 0.35), (r * 0.5, 0.40), (0, 0.40)], "iron", "y", (px, 0, pz), 18)
        # The track, link by link round the outline.
        total = [(outline[i], outline[(i + 1) % 6]) for i in range(6)]
        for i, (p, q) in enumerate(total):
            if shed and i in (3, 4):
                continue
            length = math.hypot(q[0] - p[0], q[1] - p[1])
            n = max(1, round(length / 0.13))
            angle = math.atan2(q[1] - p[1], q[0] - p[0])
            for k in range(n):
                t = (k + 0.5) / n
                box((0.115, 0.66, 0.05), (p[0] + (q[0] - p[0]) * t, 0, p[1] + (q[1] - p[1]) * t), "iron", 0.008, (0, -angle, 0), segments=1)
        plate([(-0.5, 0.52), (0.5, 0.52), (0.42, 0.74), (-0.42, 0.74)], 0.10, (0, side * 0.36, 0), "hull", 0.015)
        box((0.3, 0.5, 0.26), (0, -side * 0.42, 0.66), "iron", 0.03)


def armour(x0, x1, rng):
    """Slabs bolted along both sides, some eaten through and some gone."""
    count = round((x1 - x0) / 0.52)
    for side in (-1, 1):
        for i in range(count):
            if rng.random() < 0.14:
                continue
            x = x0 + (x1 - x0) * (i + 0.5) / count
            what = rng.choice(("belt", "belt", "hull", "eaten"))
            box((0.49, 0.05, 0.50), (x, side * 1.20, 0.84 - rng.uniform(0, 0.03)), what, 0.012, (0, rng.uniform(-0.02, 0.02), 0), segments=1)
            for dx in (-0.19, 0.19):
                for dz in (-0.18, 0.18):
                    bolt((x + dx, side * 1.225, 0.84 + dz), (0, side, 0), 0.018, "iron")


def hole(x, y, z, r, out, rng):
    """Where a shell went in: a dark mouth with torn lips."""
    with at(x, y, z, *Vector(out).to_track_quat("Z", "Y").to_euler()):
        lathe([(r, 0.0), (r, 0.012), (0, 0.012)], "black", sides=12)
        for i in range(15):
            a = 2 * pi * (i + rng.uniform(-0.4, 0.4)) / 15
            long, wide = r * rng.uniform(0.12, 0.42), r * rng.uniform(0.18, 0.32)
            # Most lips are bent inwards over the hole, some out.
            with at(cos(a) * r, sin(a) * r, 0.016, 0, 0, a + (0 if rng.random() < 0.3 else pi)), at(0, 0, 0, 0, -rng.uniform(0.0, 0.5), 0):
                plate([(-0.02, -wide), (long, -wide * 0.3), (long * 0.7, wide * 0.6), (-0.02, wide)], 0.014, (0, 0, 0), "rust", 0, "xy")


def windows(x0, x1, y, z, count, out):
    """A row of dark ports along a wall."""
    for i in range(count):
        t = (i + 0.5) / count
        box((abs(x1 - x0) / count * 0.5, 0.02, 0.05), (x0 + (x1 - x0) * t, y + out * 0.002, z), "black", 0)


def turret(droop, material="hull", barrels=(0, 0.06, -0.14)):
    """Three guns; `droop` is how far they have sunk, and `barrels` each one's own share."""
    lathe([(0.62, -0.10), (0.62, 0.06), (0.56, 0.08)], "iron", sides=28)
    plate([(-0.66, 0.06), (0.52, 0.06), (0.66, 0.22), (0.40, 0.50), (-0.60, 0.46)], 1.12, (0, 0, 0), material, 0.04)
    box((0.30, 1.42, 0.10), (-0.38, 0, 0.36), material, 0.03)
    for side in (-1, 1):
        box((0.12, 0.10, 0.13), (-0.38, side * 0.74, 0.36), "iron", 0.02)
    for i, more in enumerate(barrels):
        with at(0.52, (i - 1) * 0.33, 0.27, 0, droop + more, 0):
            lathe([(0.135, -0.05), (0.125, 0.18), (0.10, 0.22), (0.085, 0.9), (0.070, 0.95), (0.058, 1.9), (0.078, 1.92), (0.078, 2.02), (0.045, 2.02), (0.045, 1.85), (0, 1.85)], "iron", "x", sides=14)
    for y in (-0.35, 0.05, 0.38):
        lathe([(0.09, 0.45), (0.09, 0.52), (0, 0.54)], "iron", centre=(-0.15, y, 0), sides=10)


def tower():
    """The bridge: a stack of steel boxes with a funnel behind."""
    box((1.7, 1.5, 0.42), (0, 0, 0.21), "hull", 0.03, taper=(0.95, 0.94))
    box((1.2, 1.12, 0.44), (0.08, 0, 0.62), "hull", 0.03, taper=(0.9, 0.92))
    box((0.78, 0.86, 0.50), (0.16, 0, 1.08), "hull", 0.03, taper=(0.86, 0.9))
    box((0.98, 1.26, 0.07), (0.18, 0, 1.36), "deck", 0.012)
    box((0.62, 0.92, 0.30), (0.20, 0, 1.54), "hull", 0.025, taper=(0.92, 0.94))
    box((0.74, 1.04, 0.05), (0.20, 0, 1.71), "deck", 0.012)
    for z, x0, x1, y, n in ((0.24, -0.72, 0.72, 0.735, 11), (0.66, -0.42, 0.56, 0.535, 8), (1.12, -0.12, 0.44, 0.405, 5)):
        for side in (-1, 1):
            windows(x0, x1, side * y, z, n, side)
    for i in range(7):
        box((0.02, 0.085, 0.11), (0.497, -0.36 + 0.12 * i, 1.56), "black", 0)
    for side in (-1, 1):
        for i in range(4):
            box((0.09, 0.02, 0.10), (0.0 + 0.13 * i, side * 0.452, 1.56), "black", 0)
    # Rangefinder, and a mast that has lost its top.
    lathe([(0.16, 0), (0.16, 0.10), (0.12, 0.14), (0.12, 0.24), (0, 0.24)], "iron", centre=(0.2, 0, 1.73), sides=14)
    rod((0.24, -0.66, 1.86), (0.24, 0.66, 1.86), 0.055, "iron", 10)
    feet = [(-0.34, -0.30), (-0.34, 0.30), (0.02, 0.0)]
    top = (-0.42, 0.10, 3.1)
    for fx, fy in feet:
        rod((fx, fy, 1.3), top, 0.035, "iron", 6, 0.02)
    for t in (0.25, 0.5, 0.72):
        ps = [tuple(Vector((fx, fy, 1.3)).lerp(Vector(top), t)) for fx, fy in feet]
        for p, q in zip(ps, ps[1:] + ps[:1]):
            rod(p, q, 0.014, "iron", 5)
    pipe([(-0.42, 0.10, 3.1), (-0.50, 0.14, 3.35), (-0.78, 0.22, 3.42), (-1.0, 0.27, 3.25)], 0.018, "iron", 6, 2)
    rod((-0.40, -0.45, 2.6), (-0.40, 0.65, 2.68), 0.016, "iron", 5)
    # Boats and boxes along the sides.
    for side in (-1, 1):
        for i in range(3):
            box((0.36, 0.13, 0.12), (-0.5 + 0.46 * i, side * 0.66, 0.50), "rust" if i == 1 else "deck", 0.04)


def funnel(broken=False):
    tall = 0.7 if broken else 1.45
    lathe([(0.34, 0), (0.34, 0.12), (0.29, 0.16), (0.27, tall), (0.32, tall + 0.03), (0.32, tall + 0.10), (0.24, tall + 0.10), (0.23, tall - 0.3), (0, tall - 0.3)], "rust" if broken else "hull", sides=20)
    if not broken:
        lathe([(0.283, 1.02), (0.283, 1.2)], "signal", sides=20)
    for i in range(3):
        lathe([(0.305, 0.3 + 0.27 * i), (0.305, 0.34 + 0.27 * i)], "iron", sides=20) if 0.4 + 0.27 * i < tall else None
    for a in (0.6, 2.4, 4.4):
        pipe([(0.36 * cos(a), 0.36 * sin(a), 0), (0.34 * cos(a), 0.34 * sin(a), tall * 0.8), (0.30 * cos(a), 0.30 * sin(a), tall * 0.95)], 0.03, "iron", 6, 1)


def rails(x0, x1, y, z, rng):
    for i in range(round((x1 - x0) / 0.16) + 1):
        x = x0 + 0.16 * i
        if rng.random() > 0.2:
            rod((x, y, z), (x, y + rng.uniform(-0.03, 0.03), z + 0.11), 0.007, "steel", 4)
    rod((x0, y, z + 0.10), (x0 + (x1 - x0) * 0.6, y, z + 0.10), 0.007, "steel", 4)


def build():
    paints()
    rng = random.Random(1919)
    # The stern half, sunk to its belly but nearly level.
    with at(-0.35, 0, -0.42, 0.05, 0.05, 0):
        shell([-4.6, -3.6, -2.4, -1.2, -0.35], 1, rng)
        loft([(-5.15, ring(0.72, 0.12)), (-4.6, ring())], "hull", 0.02)
        innards(-0.35, 1, rng)
        armour(-4.5, -0.5, rng)
        for x, y, z, r, out in ((-1.9, -1.10, 1.40, 0.20, (0, -0.81, 0.56)), (-3.0, 1.10, 1.40, 0.24, (0, 0.81, 0.56)), (-1.0, 0.95, 1.665, 0.3, (0, 0, 1))):
            hole(x, y, z, r, out, rng)
        box((4.0, 1.86, 0.04), (-2.55, 0, 1.64), "deck", 0.01)
        for x, sunk, shed in ((-3.95, 0.05, False), (-1.85, 0.0, True)):
            for side in (-1, 1):
                bogie(x, side, sunk, 0, shed and side > 0)
        with at(-1.25, 0, 1.64):
            tower()
        with at(-2.55, 0, 1.64, 0, -0.10, 0):
            funnel()
        with at(-3.15, 0, 1.64, 0.07, -0.05, 0):
            funnel(True)
        with at(-4.05, 0, 1.70, 0, 0, pi - 0.45):
            turret(0.12)
        for side in (-1, 1):
            rails(-4.5, -0.6, side * 0.93, 1.66, rng)
            windows(-4.3, -0.8, side * 1.185, 1.19, 16, side)
            for i in range(3):
                with at(-3.4 + 1.05 * i, side * 1.20, 0.86, 0, 0, side * pi / 2):
                    lathe([(0.20, -0.10), (0.20, 0.03), (0.13, 0.12), (0, 0.13)], "hull", "x", sides=14)
                    lathe([(0.05, 0.1), (0.035, 0.62), (0.045, 0.63), (0.045, 0.68), (0, 0.68)], "iron", "x", sides=8, turn=(0, 0.25, 0))
    # The bow half has snapped off, rolled, and dug its nose into the sky.
    with at(0.75, 0.32, -0.55, -0.20, -0.42, 0.16):
        shell([0.0, 1.2, 2.4], -1, rng)
        loft([(2.4, ring()), (3.3, ring(0.86, 0.10)), (4.15, [(y * 0.30, 0.9 + (z - 0.86) * 0.62 + 0.22) for y, z in ring()])], "hull", 0.02)
        innards(0.0, -1, rng)
        armour(0.1, 2.3, rng)
        for x, y, z, r, out in ((1.6, -1.10, 1.40, 0.26, (0, -0.81, 0.56)), (2.1, 1.10, 1.40, 0.22, (0, 0.81, 0.56))):
            hole(x, y, z, r, out, rng)
        box((2.6, 1.86, 0.04), (1.35, 0, 1.64), "deck", 0.01)
        for x in (0.85, 2.55):
            for side in (-1, 1):
                if (x, side) != (2.55, -1):  # one is missing
                    bogie(x, side, 0.02, 0, x > 2)
        with at(1.35, 0, 1.70, 0, 0, 0.22):
            turret(0.30, barrels=(0.10, -0.05, 0.34))
        for side in (-1, 1):
            rails(0.2, 2.5, side * 0.93, 1.66, rng)
            windows(0.4, 2.3, side * 1.185, 1.19, 9, side)
            lathe([(0.09, 0), (0.09, 0.06), (0.05, 0.06), (0.05, 0.02), (0, 0.02)], "iron", "y", (3.2, side * 0.80, 1.18), 12)
            pipe([(3.2, side * 0.88, 1.18), (3.24, side * 0.98, 0.9), (3.1, side * 0.96, 0.4)], 0.03, "iron", 6, 1)
    # What fell off lies between and around the halves.
    for i in range(46):
        x, y = rng.uniform(-3.5, 4.2), rng.choice((-1, 1)) * rng.uniform(1.7, 3.4)
        if i % 3 == 0:
            x, y = rng.uniform(-0.4, 1.4), rng.uniform(-1.6, 1.6)
        size = rng.uniform(0.15, 0.62)
        turn = [rng.uniform(-0.6, 0.6), rng.uniform(-0.6, 0.6), rng.uniform(0, pi)]
        plate([(-size, -size * 0.5), (size * 0.6, -size * 0.7), (size, size * 0.2), (size * 0.1, size * 0.7), (-size * 0.8, size * 0.3)], 0.03, (x, y, rng.uniform(-0.05, 0.1)), rng.choice(("rust", "hull", "burnt")), 0.006, "xy", turn, 1)
    for i in range(9):
        x, y, a = rng.uniform(-0.5, 3.5), rng.uniform(-2.8, 2.8), rng.uniform(0, 2 * pi)
        rod((x, y, -0.1), (x + cos(a) * 0.9, y + sin(a) * 0.9, rng.uniform(0.0, 0.9)), 0.035, "iron", 6)

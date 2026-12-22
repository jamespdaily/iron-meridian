"""An Ether Union airship that came down long ago: a skeleton of hoops with its
skin hanging off, on the horizon. Built about 12 metres long and scaled up, like the
landship."""
import random
from math import cos, pi, sin

from kit import *

#: The game makes it full size.
SCALE = 1.0
TEXTURE = 2048

#: Hoops along it: where, and how wide.
LENGTH = 12.0
SIDES = 20


def paints():
    paint("frame", "#6a6156", rough=0.6, metal=0.5, wear=0.6, mud=0.6, streaks=0.8, ground=1.0)
    paint("brass", "#7d6238", rough=0.55, metal=0.6, wear=0.5, mud=0.6, streaks=1.0, ground=1.0)
    paint("cloth", "#8f8470", rough=0.95, mud=0.7, streaks=1.2, cloth=0.6, ground=1.2)
    paint("rust", "#73452a", rough=0.9, soot=0.4, mud=0.6)
    paint("car", "#4d5358", rough=0.6, wear=1.0, mud=0.8, streaks=1.2, ground=1.0)
    paint("black", "#141210", rough=0.95, mud=0.0, grime=0.0)


def radius(t):
    """How wide it is `t` of the way from nose to tail."""
    return 1.75 * max(0.0, 1 - abs((t - 0.42) / (0.42 if t < 0.42 else 0.60)) ** 2.3) ** 0.62


def corner(t, k):
    a = 2 * pi * (k + 0.5) / SIDES
    r = radius(t)
    return Vector((LENGTH * (0.45 - t), r * cos(a), r * sin(a)))


def part(first, last, count, gone, rng, skin_from):
    """A length of the frame. `gone` says how likely a bar is to have fallen at a height."""
    ts = [first + (last - first) * i / count for i in range(count + 1)]
    missing = lambda p: rng.random() < gone(p)
    for i, t in enumerate(ts):
        for k in range(SIDES):
            a, b = corner(t, k), corner(t, k + 1)
            if (a - b).length < 0.02 or missing((a + b) / 2):
                continue
            rod(a, b, 0.028, "frame", 5)
            # Every hoop is a truss: an inner hoop and the bars between.
            ia, ib = a * 1.0, b * 1.0
            ia.y, ia.z, ib.y, ib.z = a.y * 0.87, a.z * 0.87, b.y * 0.87, b.z * 0.87
            rod(ia, ib, 0.015, "frame", 4)
            rod(a, ib, 0.010, "frame", 4)
            rod(ia, a, 0.010, "frame", 4)
    for i, (t, u) in enumerate(zip(ts, ts[1:])):
        for k in range(SIDES):
            a, b = corner(t, k), corner(u, k)
            if missing((a + b) / 2):
                continue
            rod(a, b, 0.018 if k % 2 else 0.026, "brass" if k % 4 == 1 else "frame", 5)
            if rng.random() < 0.45 and not missing(a):
                rod(a, corner(u, k + 1), 0.006, "frame", 3)
        # Rags of skin still laced to the bars, mostly low down.
        for k in range(SIDES):
            q = [corner(t, k), corner(u, k), corner(u, k + 1), corner(t, k + 1)]
            height = sum(p.z for p in q) / 4
            if rng.random() < skin_from(height):
                rag(q, rng)


def rag(q, rng):
    """One panel of cloth, sagging and torn along its lower edge."""
    n = 7
    a, b, c, d = q
    sag = rng.uniform(0.05, 0.22)
    tear = [rng.uniform(0.35, 1.0) for _ in range(n + 1)]

    def build(bm):
        grid = []
        for i in range(n + 1):
            row = []
            for j in range(n + 1):
                u, v = i / n, j / n * tear[i]
                p = a.lerp(b, u).lerp(d.lerp(c, u), v)
                inward = Vector((0, -p.y, -p.z)).normalized()
                p = p + inward * sag * sin(pi * u) * sin(pi * min(1, v + 0.1)) + inward * 0.03
                row.append(bm.verts.new(p))
            grid.append(row)
        for i in range(n):
            for j in range(n):
                bm.faces.new((grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]))

    obj = place(shape(build), "cloth", 0, smooth_angle=60)
    solid = obj.modifiers.new("thick", "SOLIDIFY")
    solid.thickness = 0.02


def fin(turn, broken):
    with at(LENGTH * (0.45 - 0.86), 0, 0, turn, 0, 0):
        z0, z1 = 0.55, 1.6 if broken else 2.5
        outline = [Vector((0.9, 0, z0)), Vector((-0.1, 0, z1)), Vector((-1.3, 0, z1)), Vector((-1.5, 0, z0 * 0.4))]
        for p, q in zip(outline, outline[1:] + outline[:1]):
            rod(p, q, 0.028, "frame", 6)
        for i in range(1, 9):
            t = i / 9
            p, q = outline[0].lerp(outline[3], t), outline[1].lerp(outline[2], t)
            rod(p, q, 0.012, "frame", 5)
            p, q = outline[0].lerp(outline[1], t), outline[3].lerp(outline[2], t)
            rod(p, q, 0.012, "frame", 5)
        if not broken:
            rag([outline[3].lerp(outline[2], 0.1), outline[0].lerp(outline[1], 0.1), outline[0].lerp(outline[1], 0.75), outline[3].lerp(outline[2], 0.9)], random.Random(4))


def gondola():
    plate([(-1.3, 0.0), (-1.0, -0.42), (0.9, -0.42), (1.45, 0.0), (1.3, 0.22), (-1.2, 0.22)], 0.8, (0, 0, 0), "car", 0.04)
    for side in (-1, 1):
        for i in range(9):
            box((0.15, 0.02, 0.13), (-0.95 + 0.24 * i, side * 0.402, 0.03), "black", 0)
        lathe([(0.0, -0.5), (0.20, -0.36), (0.24, 0.1), (0.14, 0.42), (0, 0.46)], "brass", "x", (-0.5, side * 0.95, -0.05), 14)
        for a in (0.3, 1.87, 3.44, 5.01):
            box((0.03, 0.12, 0.62), (0.0, side * 0.95 + sin(a) * 0.32, -0.05 + cos(a) * 0.32), "rust", 0.006, (-a, 0, 0.0))
        rod((-0.5, side * 0.4, 0), (-0.5, side * 0.8, -0.05), 0.05, "frame", 6)


def build():
    paints()
    rng = random.Random(1919)
    # Its belly is buried, its top bars have mostly fallen in, and it has broken a third of the way back.
    front = lambda p: 0.10 if p.z < 0.6 else 0.12 + 0.16 * p.z
    back = lambda p: 0.05 + 0.05 * max(0.0, p.z)
    with at(0.2, 0.25, 0.70, 0.0, 0.10, -0.12):
        part(0.02, 0.40, 12, front, rng, lambda z: 0.34 if z < 0.7 else 0.12)
        nose = corner(0.004, 0)
        lathe([(0.0, 0.35), (0.14, 0.26), (0.36, 0.0), (0.36, -0.06), (0, -0.06)], "brass", "x", (nose.x, 0, 0), 16)
    with at(-0.25, -0.1, 0.85, 0.12, -0.16, 0.06):
        part(0.44, 0.95, 15, back, rng, lambda z: 0.30 if z < 0.9 else 0.16)
        for turn, broken in ((0.0, False), (pi / 2, True), (-pi / 2, False)):
            fin(turn, broken)
        tail = corner(0.95, 0)
        lathe([(0, -0.5), (0.12, -0.35), (0.30, 0.1), (0, 0.1)], "brass", "x", (tail.x, 0, 0), 14)
    with at(1.6, -2.35, 0.25, 0.35, 0.05, 0.5):
        gondola()
    # Bars and cloth on the ground round it.
    for i in range(54):
        x, y, a = rng.uniform(-6.5, 5.5), rng.choice((-1, 1)) * rng.uniform(1.0, 3.0), rng.uniform(0, pi)
        long = rng.uniform(0.3, 1.1)
        rod((x, y, -0.05), (x + cos(a) * long, y + sin(a) * long, rng.uniform(0.0, 0.5)), rng.uniform(0.010, 0.028), rng.choice(("frame", "brass", "rust")), 5)

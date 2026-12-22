"""Prints a figure's card for the Diesel Bloc's screens: three inks and a halftone.

    python card.py foreman tank

writes `data/ui/art/tank.webp`.
"""

import importlib
import math
import os
import sys

import bpy
import numpy as np
from PIL import Image

import kit
from mathutils import Euler, Matrix, Vector

ART = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../data/ui/art")
#: Ink, owner's drab, paper.
INKS = ("#17160f", "#6f7440", "#efe6cc")
#: The biggest a card may be, and how far apart its dots are, in pixels.
SIZE, CELL = (400, 380), 9.0
#: Where the camera stands and what it looks at, in the figure script's metres.
VIEWS = {
    "foreman": ((9.0, 6.0, 4.6), (0.35, 0.0, 1.35)),
    "rifleman": ((1.85, 0.85, 1.72), (0.03, -0.02, 1.50)),
}
#: Where to put a bone that is built apart from the rest: its place, and its turn about x, y and z.
HELD = {"rifleman": ("gun", (0.17, -0.25, 0.72), (0.0, -1.42, 0.5))}


def photograph(name, path):
    kit.reset()
    importlib.import_module(name).build()
    if name in HELD:
        bone, to, turn = HELD[name]
        built = next(at for b, _, at, _ in kit.BONES if b == bone)
        move = Matrix.Translation(to) @ Euler(turn).to_matrix().to_4x4() @ Matrix.Translation(-built)
        for o in bpy.data.objects:
            if o.get("bone") == bone:
                o.matrix_world = move @ o.matrix_world
    kit.show("preview")
    scene = bpy.context.scene
    world = scene.world = bpy.data.worlds.new("sky")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[1].default_value = 1.3
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy, sun.rotation_euler = 4.0, (math.radians(42), 0, math.radians(65))
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    camera.data.lens = 55
    eye, target = (Vector(v) for v in VIEWS[name])
    camera.location, camera.rotation_euler = eye, (target - eye).to_track_quat("-Z", "Y").to_euler()
    for o in (sun, camera):
        scene.collection.objects.link(o)
    scene.camera = camera
    scene.render.engine = "CYCLES"
    scene.cycles.samples, scene.cycles.use_denoising = 8, True
    scene.render.resolution_x, scene.render.resolution_y = 1000, 800
    scene.render.film_transparent = True
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)


def printed(photo):
    photo = photo.crop(photo.getchannel("A").getbbox())
    photo.thumbnail(SIZE, Image.LANCZOS)
    pixels = np.asarray(photo, float) / 255
    light, solid = pixels[..., :3] @ [0.30, 0.59, 0.11], pixels[..., 3]
    low, high = np.percentile(light[solid > 0.5], [2, 98])
    light = np.clip((light - low) / (high - low), 0, 1) ** 0.6
    y, x = np.mgrid[: light.shape[0], : light.shape[1]]
    turn = math.radians(38)
    u, v = x * math.cos(turn) + y * math.sin(turn), y * math.cos(turn) - x * math.sin(turn)
    dots = (np.cos(u * math.pi / CELL) * np.cos(v * math.pi / CELL) + 1) / 2
    ink, drab, paper = (np.array([int(c[i : i + 2], 16) for i in (1, 3, 5)], float) for c in INKS)
    above = lambda start, span: np.clip(((light - start) / span - dots) * 6 + 0.5, 0, 1)[..., None]
    color = ink + (drab - ink) * above(0.12, 0.28)
    color += (paper - color) * above(0.52, 0.30)
    return Image.fromarray(np.dstack([color, solid * 255]).clip(0, 255).astype(np.uint8))


if __name__ == "__main__":
    name, card = sys.argv[1:3]
    photo = os.path.join(bpy.app.tempdir, f"{name}.png")
    photograph(name, photo)
    printed(Image.open(photo)).save(os.path.join(ART, f"{card}.webp"), lossless=True, method=6)

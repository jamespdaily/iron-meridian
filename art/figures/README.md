# Figures

Finished units. Each is one Python script that builds it in Blender; `bake.py` turns that into what the game loads
from `data/figures`.

    python -m venv bl && bl/bin/pip install bpy==5.3.1 pillow
    bl/bin/python bake.py foreman

That takes about ten minutes on four cores for the tank and two for a man. The steps can be run one at a time: `prepare`, then `color`, `mask`,
`surface` and `normal` in any order, then `export`. `BAKE_SIZE` sets the texture size and `BAKE_SAMPLES` the quality.

- `kit.py` is the shapes and paints they are built from. A shape made inside `with bone("turret")` moves with that
  bone, `roll=` marks a wheel, and `point(...)` names a spot the game needs, such as a muzzle. `skin(...)` makes one
  surface over a body's limbs and `cloth(...)` a sheet; both bend with the bones they are given.
- `foreman.py` is the Diesel Bloc's main tank.
- `rifleman.py` is its line infantryman.
- `landship.py` and `airship.py` are the wrecks on the horizon, built about 12 metres long and scaled up by the game.

`card.py foreman tank` and `card.py rifleman rifleman` print the units' cards for the UI. Run it again when a figure changes.

What comes out:

- `NAME.ron`: bones, named spots, and how big each version of the mesh is
- `NAME.mesh`: three versions, for near, middling and far, laid out as the renderer's `FigureVertex`
- `NAME_color.webp`: colour, with how much of it is the owner's paint as opacity
- `NAME_normal.webp`: the bumps' x and y, and glow
- `NAME_surface.webp`: occlusion, roughness, metal

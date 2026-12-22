# Ground

The ground's four materials. `ground.py` builds each as real shapes in Blender (blades, stones, churned earth,
beds of rock) and photographs it from straight above for `data/ground`.

    python -m venv bl && bl/bin/pip install bpy==5.3.1 scipy pillow
    bl/bin/python ground.py            all four, about six minutes on four cores
    bl/bin/python ground.py rock       just one

Each is four metres square and repeats without a seam:

- `NAME_color.webp`: colour, with height as opacity
- `NAME_surface.webp`: the bumps' x and y, roughness, openness

What lies where is decided in the game, by `crates/render/shaders/lib/ground.wgsl`.

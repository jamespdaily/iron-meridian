# Four looks

The same units drawn in four art styles, to choose the game's look. `page/` is the comparison page.

- `grit`: war-worn, real proportions
- `paint`: hand-painted, chunky proportions
- `clean`: panelled desert machines
- `blend`: war-worn surfaces with exaggerated shapes

With Blender's Python module (`bpy` 5.3.1) installed, run `python scene.py LOOK SHOT SCALE SAMPLES`, where SHOT is
`line`, `battle` or `top`. `scene_f.py` takes the same arguments and writes to `final/`. Then `python grade.py page`
finishes the pictures.

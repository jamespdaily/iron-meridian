# Unit and graphics concepts

Proposed units for all three factions and the graphics target scene, built in code with Blender's Python module (`bpy` 5.3.1, Python 3.13). Nothing here is used by the game yet.

- `kit.py` shapes, materials and render settings; `men.py` soldiers and weapons; `units.py` the 25 units
- `shot.py SCALE unit...` draws units on a display base; `scene.py STEP SCALE SAMPLES` draws the battle with techniques 0 to 5; `post.py` adds the camera finish
- `page/` the finished pictures and the page that shows them

The scripts are saved as they were run: output folders and the font folder are absolute paths at the top of each file and need changing first.

# Iron Meridian: Technical Architecture

*Companion to `game-design.md`. Describes how the engine and game are built. Decisions are recorded with their reasons; when one changes, update it here.*

---

## 1. Goals and constraints

| Goal | Consequence |
|---|---|
| Full control, minimal boilerplate | Our own engine. Small focused libraries for solved problems, no framework (no Bevy, Unity or Unreal). |
| Look stunning on high-end PCs (development machine: RTX 4090) | Vulkan 1.3 used directly, with ray tracing and mesh shaders; cheaper fallbacks for mid-range GPUs. |
| Thousands of units, replays, multiplayer later | Deterministic lockstep simulation from day one. |
| Commander possession later | Every unit is driven by a controller that can be either the AI or the player. |
| Fast iteration | Data-driven content, hot reload, in-engine tools. |

**Target hardware:**
- **High tier:** RTX 4090, 4K, 120+ fps with DLSS.
- **Mid tier:** RTX 3070 class, 1440p at 60+ fps, ray tracing off and fallbacks on.
- **Platform:** Windows first. Linux is nice to have (Vulkan makes it cheap).

## 2. Language and core libraries

**Rust (stable)**, as a Cargo workspace.

| Need | Choice | Why |
|---|---|---|
| Window and input | `winit` | The standard; cross-platform |
| Graphics API | `ash` (raw Vulkan 1.3) | Access to ray tracing, mesh shaders, bindless resources and DLSS; wgpu hides these |
| GPU memory | `gpu-allocator` | Solved problem |
| Shaders | WGSL compiled to SPIR-V by `naga` in `build.rs` (Phase 1) | Pure Rust, so building needs no shader SDK. Slang is revisited when mesh shaders and ray tracing arrive, which naga does not support |
| Math (rendering) | `glam` | Fast SIMD maths for rendering |
| Math (simulation) | Our own 48.16 fixed-point type in `im-core` | Determinism (section 4) |
| Audio | `kira` | Game-focused audio; tweens, mixing |
| Text | `cosmic-text` with our own MSDF atlas | Shaping plus crisp text at any scale |
| UI layout | `taffy` | Flexbox and grid layout without writing a layout engine |
| Dev tools UI | `egui` | Debug panels and editors only; never shipped in the game UI |
| Serialization | `serde`, RON for authored data, `bincode` for cooked data | Readable source files, fast binary at runtime |
| Profiling | `tracy-client` | Frame profiler that tracks both CPU and GPU |
| Meshes | `meshoptimizer` | LODs, meshlets, vertex cache optimisation |
| Upscaling | NVIDIA Streamline (DLSS), FSR as fallback | Required for 4K with ray tracing |

The ECS is written by us (section 5); the simulation is the heart of the game and must be deterministic in ways general-purpose ECS libraries don't guarantee.

## 3. Workspace layout

```
iron-meridian/
├── crates/
│   ├── core/        # fixed-point maths, deterministic RNG, IDs, shared types
│   ├── ecs/         # our archetype ECS
│   ├── sim/         # game simulation: deterministic, headless, no rendering or OS code
│   ├── net/         # lockstep, command transport, desync detection
│   ├── ai/          # skirmish AI and unit behaviours (produce commands like players do)
│   ├── render/      # Vulkan renderer
│   ├── ui/          # retained-mode game UI
│   ├── audio/
│   ├── assets/      # runtime asset loading, hot reload
│   ├── cooker/      # offline asset pipeline (glTF → engine formats)
│   ├── tools/       # editor, map editor, particle editor (egui)
│   └── game/        # client binary: ties everything together
├── data/            # authored content: units, weapons, factions (RON), UI screens
├── assets/          # source art (glTF, textures), tracked with Git LFS
└── docs/
```

**The hard rule: `sim` depends on nothing that touches the OS, the GPU or floating-point maths.** It can be run headless, tested at full speed, and run thousands of AI-vs-AI matches for balance and desync testing.

## 4. Simulation: deterministic lockstep

How the classic RTS games scale to thousands of units over a network: **send only commands, never state.**

- **Fixed tick rate: 20 Hz** (50 ms). Rendering runs as fast as the GPU allows and interpolates between ticks.
- **Every input becomes a `Command`** (move, attack, build, use ability…), timestamped for a future tick. Player input, AI and network all produce the same commands, so the AI can't cheat by accident.
- **Every peer runs the identical simulation** on the same command list, so every peer reaches the same state.
- **Determinism rules:**
  - Fixed-point maths only in `sim`: 48.16 in an `i64`, with `i128` intermediates; overflow panics. No `f32` or `f64`.
  - One seeded RNG (PCG32) owned by the simulation.
  - No iterating over `HashMap` (use sorted or indexed containers). No reading the system time. No threads whose results can arrive in different orders.
  - Entity IDs are allocated deterministically.
- **Desync detection:** each tick hashes the simulation state (FNV-1a), and peers compare hashes. CI runs the same script twice and checks every tick's hash, and pins a golden hash that Linux and Windows must both produce.
- **Replays come for free:** a replay is the starting seed plus the command list.
- **Multiplayer (Phase 5):** peer-to-peer or relay-server lockstep with input delay of about 100 ms (2 ticks), hidden by immediate local feedback (sounds, order lines).
- **Commander possession and lockstep:** direct control is also sent as commands (stick input sampled each tick). Input delay is more noticeable in direct control. This is a known risk for Phase 5; options include client-side prediction for the possessed unit only.

## 5. ECS

- **Storage:** Phase 1 uses one sparse set per component type (dense arrays, deterministic order). Archetype storage, where entities with the same set of components share tightly packed arrays, replaces it if profiling shows multi-component queries need it.
- **Systems run in a fixed, explicit order** inside the simulation tick. Running in parallel is allowed only where the results are provably independent of order.
- **Components are plain data**; all game rules live in systems.
- The render, UI and audio side reads a **snapshot** of the simulation each tick (positions, states, events). It never writes back. All changes go through commands.

## 6. Movement and pathfinding

- **Flow fields** for groups: one field per destination, shared by every unit heading there. Scales to large groups.
- **Hierarchical pathfinding** over map sectors for long routes. Fields are computed only for the sectors on the route.
- **Local steering**: separation, avoidance and formation slots, so groups move as formations instead of piling up.
- **Movement layers:** infantry, wheeled vehicles, tracked vehicles, walkers and aircraft each have their own passability. Terrain deformation (craters) marks the affected fields for rebuilding.

## 7. Renderer

Vulkan 1.3 with dynamic rendering, synchronization2, descriptor indexing (bindless) and buffer device addresses.

**Frame structure (render graph):** each frame is declared as a graph of passes and the images each one uses. The graph works out every layout transition and barrier; its planning is pure, so the barrier rules are unit-tested without a GPU. Section 15 lists today's passes. Reusing memory between passes and async compute are added when there are passes that need them.

**Passes (high tier):**
1. **GPU culling:** frustum and occlusion culling on the GPU. Draws are issued indirectly, and meshlets go to mesh shaders.
2. **Visibility buffer or thin G-buffer:** depth, normals, material ID and velocity.
3. **Clustered lighting:** many dynamic lights from muzzle flashes, fires and arcs.
4. **Ray-traced shadows** from the sun and key lights, with cascaded shadow maps as the fallback.
5. **Global illumination:** ray-traced diffuse GI with a probe cache, and a screen-space or baked fallback.
6. **Volumetrics:** froxel fog, smoke and steam, which matter a lot for the dieselpunk look.
7. **GPU particles:** compute-simulated, lit and casting shadows.
8. **Terrain:** a heightfield with clipmaps, blended materials, decals for tracks and scorch marks, and deformation.
9. **Post-processing:** TAA or DLSS, bloom, tone mapping, colour grading.

**Visual clarity tools** (built into the renderer):
- a pass that draws team colour on the mask channel
- an outline and highlight pass for selection and hover
- a debug view that shows only unit silhouettes

**Mid-tier fallbacks:** each ray-tracing feature has a non-ray-traced path. Hardware tiers are selected at startup and can be overridden in settings.

## 8. Game UI

Our own **retained-mode** UI (`crates/ui`), as built in 4e:
- Data files → `taffy` flexbox layout → triangles, in one draw per clipping rectangle. Letters are signed distance fields made from the fonts at start, so any size and tilt stays sharp.
- **Animation is built in:** things slide, lift and arrive on springs, set in the data file. A click counts at once, whatever is still moving.
- **Screens are defined in data files** in `data/ui/` that hot-reload, one sheet a faction. A broken edit is reported and the old sheet stays up.
- **Data binding:** a view is a set of names and values worked out from the simulation snapshot, and a sheet shows them. Clicks come back as named actions, which become `Command`s like any other input.
- **Nested tooltips** are built in: any part of a tooltip can have its own.
- **Painters** draw what data can't describe (the small map, the belt and press), as shapes on the same canvas.
- **Performance budget:** under 0.5 ms of CPU time per frame for the in-match HUD. Measured at 0.3–0.4 ms in 4e, on a cloud machine.

Not there: text shaping, kerning and languages that need them, and effects that sample the scene behind the UI (blur, frosted glass). The Union's screen may want the last.

## 9. Assets and the cooker

- **Source formats:** glTF 2.0 for meshes, skeletons and animation; PNG or EXR for textures; RON for gameplay data.
- **Cooker** (`crates/cooker`, a command-line tool and library):
  - Meshes: `meshoptimizer` for LODs, meshlets and vertex cache optimisation; tangents generated.
  - Textures: BC7 for colour, BC5 for normals, BC4 for masks; mipmaps generated.
  - Output: engine binary format plus pack files with an index.
  - **Checks:** silhouette test renders, team-colour mask present, triangle and texture budgets per unit class, brightness caps on effect materials.
- **Hot reload:** the game watches cooked output and swaps assets and data while running.
- **AI-assisted tools:** local ComfyUI workflows (concept passes, icons, textures) can be called from cooker scripts. Generated files are source assets like any other.

## 10. Tools

Built with `egui` into the game executable. Phase 1 has the debug panel (F1): a frame-time graph, simulation pause, single step and speed, the state hash, camera and GPU details. To come:
- entity inspector and simulation debugger (view flow fields)
- map editor (terrain sculpt and paint, place capture points and props)
- particle and VFX editor
- unit and weapon data editor (reads and writes RON)
- replay viewer with a timeline

## 11. Testing and CI

- **Simulation unit tests**: pure and fast, in `sim`.
- **Determinism tests:** run the same command list twice, and on two "peers", and assert the state hashes match every tick.
- **Headless AI-vs-AI matches** on CI for stability, desyncs and balance trends.
- **Visual regression tests:** render fixed scenes to images and compare them within tolerance (later).
- **CI:** `cargo fmt`, `clippy -D warnings`, tests, a cooker run over sample assets.

## 12. Phase 1 deliverable (the first code)

1. Workspace and CI set up.
2. `winit` window, Vulkan device, swapchain, render graph skeleton.
3. An RTS camera (pan, zoom, rotate, edge scroll).
4. Heightfield terrain with one material, lit by the sun.
5. A fixed 20 Hz simulation loop driving 1,000 moving cubes, interpolated for rendering.
6. Tracy profiling and an `egui` debug panel.

Phase 1 landed in two parts: first items 1–5 without the render graph, then the render graph, Tracy and the `egui` debug panel. Tracy is opt-in through the `profile` feature, so normal builds carry no profiling code. egui-ash-renderer pins egui 0.36, so egui and egui-winit stay on that version until it moves.

**Done when:** you can fly over 3D terrain with 1,000 interpolated cubes at 144+ fps, with the simulation provably deterministic.

## 13. Phase 2: units that fight

Phase 2 lands in three slices, each its own pull request:

1. **Armies and selection (2a).** Two players each start with an army on opposite sides of the map. Every command carries the issuing player, and the simulation ignores orders for units that player does not own, so a peer cannot move someone else's army. Orders are `MoveTo` (grid formation) and `Stop`. Selection, box select and control groups are client-side only: they never enter the simulation, only the orders they produce.
2. **Movement (2b).** Steep slopes become impassable, flow-field pathfinding routes groups around them, and steering keeps units apart. The terrain is terraced so steep hillsides become cliffs with ramps between levels. A cell steeper than 45° is blocked. A move order builds one flow field (Dijkstra over the cell grid, no corner cutting) shared by the whole group. Units walk straight when the line to their slot is clear and down the field otherwise, at the slowest member's pace. A target that can't be reached moves to the nearest reachable spot, and a formation slot behind a cliff is pulled in until it can see the target. Separation pushes units apart until 20 cm of clear ground is left between them, by their sizes, and formation slots widen to fit the biggest unit in the group. Known limit: every unit takes the same shortest path, so a wide army narrows to a column around cliff corners; moving the formation as a shape along one path fixes that later.
3. **Combat (2c).** Every unit has 100 health and one weapon: 10 damage, 12 m range, a shot every second, with a random first cooldown so volleys don't sync. Fire is simultaneous: each tick every unit decides from the same positions, all hits land together, then the dead are removed, so the order units are stored in never decides who shoots first. An idle unit fires at the nearest enemy in range but does not chase. `Attack` chases one named target until it dies; `AttackMove` walks to a spot, stopping to fight anything within 20 m on the way. A plain `MoveTo` ignores enemies. Target searches use a counting-sort grid rebuilt each tick, so the cost stays linear in unit count. The AI (`PushAi`) reads the same `World` the renderer sees and issues ordinary commands through the same input delay as a player: after 30 s, every 5 s it attack-moves its idle units at the enemy's centre. A golden hash of a 40-against-40 battle guards determinism across platforms.

**Done when:** you can select your army, send it across the map around obstacles, and win or lose a fight against the AI.

## 14. Phase 3: the core loop

Phase 3 lands in three slices, each its own pull request: **economy and production (3a)**, **construction (3b)**, and **capture points, Command Points, supply from territory, a skirmish AI that builds, and destroying the HQ to win (3c)**. It builds the whole loop for the Diesel Bloc; the other factions' economies come in Phase 5.

**3a, economy and production.** Units have a kind (rifleman, tank, truck) with a stats table in code until units come from data files. Buildings and deposits are entities without a position or mover, so they are never units: selection, separation and targeting skip them, and buildings can't be attacked until 3c. A building blocks its footprint in the nav grid when the map is made. Each building keeps a flow field to its dock and one to its rally point, and each deposit one to itself; these are built once and pinned, so trucks running back and forth never rebuild a path. A truck loops on its own: to the deposit it last used while it lasts (else the nearest it can reach), load for three seconds, then to the building that would finish refining the load soonest (the drive plus the crude already waiting there), unload, repeat. A player's move or stop takes a truck off the loop until it stops; then it goes back to work from where it stands. Refining is the bottleneck by design: one crude becomes one fuel, every half second at the HQ and every quarter second at a refinery. Production is paid for when queued and refunded when cancelled; a finished unit waits at full progress while its owner is at the supply cap, then attack-moves to the rally point. The AI keeps five trucks and two units queued at the factory, about three riflemen per tank, and pushes once eight fighters are idle. A golden hash of a three-minute AI-versus-AI economy guards determinism across platforms.

**3b, construction.** A `Build` order takes the fuel and blocks the footprint at once; the site then finishes on its own (a refinery in 20 seconds, a factory in 25) and does nothing until it has. A site needs level, unblocked ground inside the map, one of its owner's buildings within 32 metres, and two metres clear of units, doors, rally points and deposits. `World::can_place` is that whole rule: the order, the AI and the placement ghost all ask it, so the ghost can't promise a spot the simulation refuses. The map can now change during a match, so every flow field may run through a new building. Fields are marked stale and rebuilt one a tick (about 6 ms each on the largest map), together with the new building's own two; until a unit's field catches up, a second or so, it slides along the wall but never enters it. The AI builds a second refinery once it has eight fighters and a second factory at fourteen, and holds back units while it saves.

**3c, territory and winning.** Five capture points mirror between the bases. A fighter alone in a ring builds its side's grip; a held point must be drained to neutral first, and two sides present freeze it. Held points pay Command Points, which tanks cost, and raise the supply cap from its base of 30. Buildings have health, which a site gains as it rises, and units have a separate damage figure against them. Units shoot a building only when no enemy unit is in range, and ranges are measured to its nearest wall. An attack order on a building walks there by flow field, since it can be far off behind cliffs. A destroyed building opens its ground again, except cells the terrain itself blocks. In a match, losing the headquarters loses, whatever else is left; losing both on one tick is a draw.

Three rules keep a match from locking up. A match tries other terrain until every unit, building, deposit and point is connected, because about one map in thirty cuts something off. A building can't close a gap: if the open cells around its footprint fall into more than one run, placing it might cut the map in two, so it is refused. And attack-moving units ignore enemies beyond gun range that they can't walk straight to, instead of pinning themselves under a cliff.

The AI's idle fighters defend the base first, then take points in squads of three, two squads per decision, and push at the enemy headquarters once eight are left over. An attack order on an enemy *unit* still chases in a straight line and can be stopped by a cliff.

## 15. Phase 4: the vertical slice

Phase 4 lands in slices, each its own pull request: **lighting (4a)**, **Diesel Bloc models (4b)**, **battle effects (4c)**, **sound (4d)** and **the game UI (4e)**.

**4a, lighting.** The scene is lit in linear HDR and only turned into screen colours at the end. The passes, in order:

1. **Shadows:** four sun cascades of 2048² in one atlas. Each covers a sphere around its slice of the view and moves in whole texels, so edges don't crawl as the camera moves. The camera says how near and far the ground on screen can be, so no resolution goes to empty air.
2. **Depth:** solids only, four samples a pixel, also resolved to one sample for the next pass. The scene pass then shades only what is visible.
3. **Occlusion:** Scalable Ambient Obscurance and a depth-aware 4 × 4 blur. It darkens only light from the sky, never the sun.
4. **Scene:** four samples a pixel. GGX for the sun, an analytic sky for ambient light and reflections, drifting cloud shadow, and haze that thickens in low ground and glows towards the sun. Noise layers finer than a pixel fade out instead of shimmering.
5. **Bloom:** a chain of up to six half-size steps, down and back up.
6. **Tone map:** exposure, an ACES film curve, a slight grade, vignette and dither. The UI draws after it, so its colours are exact.

MSAA rather than TAA: it needs no motion vectors and never smears small moving units. That is revisited with DLSS, which replaces both. Cascades are the shadow path for every tier for now; ray-traced shadows come later as the high tier's. WGSL has no includes, so `build.rs` expands `//!use name` lines from `shaders/lib`. The debug panel shows each pass's GPU time. There are no quality settings yet.

**4b, models.** Units and buildings are built in code from a small kit of bevelled plates, turned shapes, tracks and rods (`crates/game/src/models`). That keeps the whole look in one language, reviewable in a diff, with no import pipeline yet. The renderer takes any mesh, so sculpted or generated ones can replace these one at a time.

- **Materials** are per vertex (colour, roughness, metal, glow, edge wear), with no textures. The shader adds dirt, streaks and chipped paint from noise in the model's own space, offset per copy so no two match. The owner's colour is mixed in by a per-vertex amount.
- **Drawing** is one instanced draw per model, shared by the shadow, depth and scene passes. There are no distance levels yet: the budget is 6,000 triangles a part, checked by a test.
- **Pose** is worked out on the client (`pose.rs`) from how units move and what they shoot: heading, turret aim, recoil, stride. The simulation has no headings, and nothing here feeds back into it.
- **Buildings** stand on the highest ground under them, on deep foundations, so a slope never swallows one. Clicks test against the same height.

**4c, battle effects.** Everything here is for show: `crates/game/src/effects` watches the difference between two snapshots (who fired, who died, what moved) and feeds nothing back to the simulation.

- **Particles** are moved on the CPU and drawn as soft discs, sorted back to front in one draw. Smoke is lit by the sun, its shadows and nearby fires; fire takes its colour from its heat. One blend does both, because colours come out already multiplied by opacity. GPU simulation waits until counts call for it.
- **Lights:** the 32 brightest flashes and fires each light every surface near them, with no shadows. Every pixel looks at every one, so more than that needs clustering.
- **Ground marks:** scorches and vehicle tracks are drawn once into a 4096² image over the whole map and stay for the match. They cost nothing after that, however many there are.
- **What is left behind:** wrecks burn and sink, and a fallen building goes down into its own rubble, which stays a while or until something is built over it.

Two passes join the list in 4a: ground marks first, only when there are new ones, and effects between the scene and bloom, only when there are particles.

**The ground.** Four materials (turf, mud, gravel and rock), each four metres square, are real shapes photographed from straight above in Blender (`art/ground`). They ship as finished textures in `data/ground`. `shaders/lib/ground.wgsl` decides what lies where, from slope, noise and the ground marks, and the ground and the grass on it both ask it.

- **Blending is by height,** so mud fills the gaps between stones instead of fading across them. Each material is laid two ways in patches, which hides that it repeats. Cliffs take their rock from the side, so its beds stay level.
- **Standing grass** covers what is near the camera, up to 85 metres off. The CPU only picks which eight-metre patches are in view; the vertex shader makes every blade from its number, so nothing is stored. Blades lie down where tracks have passed and are gone where the ground is burnt. They receive shadows but cast none.

**The horizon.** The last of the zoom tips the camera up until the skyline shows. Past the map's edge the country runs on for 2.6 km (`crates/game/src/horizon.rs`), a little darker than the map so the edge is plain. Wrecks up to 400 metres long lie on it, at least one whichever way you look. They are figures like the units, built about 12 metres long and scaled up, so paint and rust stay fine for the distance. None of it exists in the simulation.

**4d, sound.** Every sound is made in code when the game starts (`crates/audio`), from noise, filters and struck-metal partials, for the same reasons as the models. There are no sound files. `kira` does the playing; the rules for what is heard are ours and are tested without a sound card.

- **The ear** is the spot the camera looks at. Zooming out counts as walking away, and past 150 m a sound goes dull and echoes.
- **Voices:** a battle makes hundreds of sounds a second. The loudest of each kind play, up to a set number, and what is left out makes the rest slightly louder.
- **Hums** (engines, tracks, fires, machinery) have one voice a kind, however many sources: their powers are added and placed where most of the noise is.
- **Cues** come from the same place as the effects, so a shell is heard when it lands. Tones for the player (orders, finished work, a base under attack) have no place on the map.
- **Nothing overloads:** a compressor ducks the battlefield under its loudest moments and the output bends towards full scale instead of clipping.

`--film out.mp4` renders a scripted scene with its sound, using ffmpeg. Music and unit voices are not in yet.

**4e, game UI.** The design was settled on boards first, then built: a main menu, a choice of side, the Diesel Bloc's battle screen, pause and the end of a match. The faction identities it follows are in the game design document. How the UI works is in section 8.

- **One look a faction.** `bloc.ron` is a factory poster: flat ink, halftone, crooked cards. The menu gives all three sides their own print, and the Union and the Old Guard say they are not ready.
- **The line.** What a building makes is a row of crates on a belt. Each queued unit has a number in the simulation, so clicking a crate cancels that one and not whatever has taken its place by the time the order arrives.
- **Marks over the world** (health, capture rings, rally points, the selection box) are drawn on the same canvas. Red means enemy or danger and nothing else.
- **The client** is split by what it answers for: `play.rs` is the match and its orders, `front.rs` the screens, `capture.rs` screenshots and films, `app.rs` the window and input. egui draws only the debug panel.
- **Art** in `data/ui/art` is finished pictures: the unit cards are renders put through a halftone. `art/figures/card.py` prints a finished figure's; the cards of units still built in code were made by hand.

While a menu is up the world behind it is still drawn, though nothing shows. There is no settings screen yet.

**Figures.** Finished units replace the models of 4b one at a time: so far the Foreman tank and the Line Shift rifleman. Each is a script in `art/figures` that builds it in Blender with every bolt modelled, then bakes that onto a lighter mesh with textures. The results are kept in `data/figures`, so building the game needs no Blender.

- **Bones** move the parts (`figure.rs` in the game). Wheels turn as far as the tank has travelled, the turret and gun follow the pose, and spots such as the muzzle are named in the figure's file rather than typed into the code.
- **Skin** covers the parts that bend. A corner of the mesh follows up to four bones, shared out by how near it is to each. Hard parts such as helmets and packs follow one.
- **Men move by rule, not by recording** (`soldier.rs`). Each boot is put where it lands and stays there while he runs over it, the hands are put on the rifle, and knees and elbows are worked out from those. So any mix of running, aiming, kneeling and falling works with no clips to blend. His coat has a front and back tail on each side, which the legs push aside. A third of the men kneel to fire, and the dead lie along the slope they fall on.
- **Tracks** are one link drawn 68 times a side. Every corner knows the way to the same corner of the next link, and the shader slides it along by how far the tank has gone.
- **Three versions** of each mesh are switched by how many pixels a metre covers. All copies of one version are a single draw, shared by the shadow, depth and scene passes.
- **The owner's colour** is painted in under the dirt and wear, so a red tank is as muddy as a green one.
- Textures are not block-compressed yet: the tank's three take about 64 MB of video memory, the rifleman's 16. The cooker in section 9 is where that belongs.

## 16. Open technical questions

- Visibility buffer or thin G-buffer. Forward shading over a depth prepass holds for the 32 lights of 4c; many more call for clustering or deferred shading.
- Shader language once mesh shaders and ray tracing arrive: Slang or HLSL (Slang preferred).
- Network topology for multiplayer: peer-to-peer or relay server (Phase 5).
- Prediction for the possessed commander under lockstep (Phase 5).

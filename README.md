# Iron Meridian (working title)

A dieselpunk real-time strategy game on a custom Rust + Vulkan engine. Personal project.

- [Game design](docs/game-design.md): pillars, factions, systems, UI and art direction, phases
- [Technical architecture](docs/architecture.md): engine, deterministic simulation, renderer, UI, assets, tools

**Status:** Phase 3 (a full match against the computer) done. Phase 4 (the vertical slice) is done too: lighting, the Diesel Bloc's units and buildings, battle effects, sound, and the game's own UI from the main menu to the end of a match. Next is a graphics and units pass before the other two factions.

## Build and run

Needs stable Rust (installed by `rustup` from `rust-toolchain.toml`) and a GPU driver with Vulkan 1.3. On Linux, building the sound output also needs `libasound2-dev`.
Shaders compile from WGSL during the build, so no shader SDK is needed. For Vulkan validation
in debug builds, install the [Vulkan SDK](https://vulkan.lunarg.com/) (it provides the layer).

```sh
cargo run --release                 # the main menu, then a match against the computer (vsync on)
cargo run --release -- --battle     # the Phase 2 test scene: two armies of 500, no bases
cargo run --release -- --no-vsync   # uncapped frame rate
cargo run --release -- --screenshot out.png --ticks 200   # headless render to PNG
cargo run --release -- --screenshot out.png --ticks 1400 --camera 65,274,12,60   # ... from up close
cargo run --release -- --film out.mp4 --ticks 5640 --camera 52,240,40,125   # six seconds of video (needs ffmpeg)
cargo run --release -- --screenshot out.png --screen menu   # ... of a screen: menu, bloc, union, guard, battle, pause, over
cargo run --release -- --volume 40      # 0 to 100; 0 is silent
cargo run --release -- --debug-ui   # start with the debug panel open
cargo run --release -- --no-ai      # the red side does nothing
cargo run --release --features profile   # stream timings to Tracy
cargo run --release -- --help
```

| Control | Action |
|---|---|
| WASD / arrows / screen edges | Pan |
| Q / E, or middle-drag | Rotate |
| Mouse wheel | Zoom |
| Left-click / left-drag | Select your units (olive); Shift adds to the selection |
| Right-click | Move the selection to that spot, in formation (ignoring enemies); on an enemy unit or building, attack it |
| F, then left-click | Attack-move: walk there, fighting anything met on the way (right-click or Esc cancels) |
| X | Stop the selection |
| Click a building | Select it; what it makes and what is on its line open at the bottom |
| R / T (building selected) | Queue a unit: Rifleman or Tank at the factory, Truck at the HQ |
| B / V (headquarters selected) | Place a Refinery or a Factory near your buildings: green can go there, red says why not. Left-click builds, Shift-click keeps placing, right-click or Esc cancels |
| Backspace (building selected) | Cancel the last unit queued, refunding it; or click any crate on the line |
| Right-click (building selected) | Set where its new units gather |
| Ctrl+0–9 | Make the selection a control group |
| 0–9 | Recall a control group; press twice to centre the camera on it |
| Small map | Left-click or drag looks there; right-click sends the selection |
| Space | Look at whatever is under attack |
| F1 | Debug panel: frame-time graph, GPU time per render pass, pause / step / speed, state hash, camera, GPU |
| Esc | Cancel placing or attack-move, else pause |

**A match:** destroy the enemy headquarters to win. Each side starts with a headquarters, a refinery, a factory, three trucks, eight riflemen, 300 fuel and 40 Command Points.

- **Fuel:** trucks haul crude from the dark deposits to whichever refining building will be done with the load soonest, on their own. Refining turns crude into fuel at a fixed rate, so more trucks need more refineries. Fuel buys units and buildings; a building is paid for when placed and finishes on its own.
- **Territory:** five rings on the map are capture points. Stand fighters in one for ten seconds, with no enemy fighter there, to take it. Each point you hold pays Command Points and raises your supply cap by 10. Tanks cost Command Points as well as fuel.
- **Buildings:** tanks do far more damage to them than riflemen do.
- **The red side** expands, takes points, defends its base, and pushes at your headquarters with eight or more fighters at a time.

The title bar shows frame rate, frame time, simulation tick time, unit count and GPU.
Environment: `IM_VALIDATION=1` / `0` forces Vulkan validation on or off; `RUST_LOG=debug` for more logging.

**Profiling:** build with `--features profile`, start the game, and connect the
[Tracy](https://github.com/wolfpld/tracy) 0.14 profiler (the client speaks only that version). The game marks each frame, simulation tick,
interpolation, UI build, command recording and the wait for the GPU.

## Workspace

| Crate | Role |
|---|---|
| `crates/core` | Fixed-point maths, PCG32 random numbers, state hashing: deterministic on every platform |
| `crates/ecs` | Entity handles and component storage with deterministic iteration |
| `crates/sim` | The game simulation: 20 Hz ticks, commands in, state hash out; no floats, no OS |
| `crates/render` | Vulkan 1.3 renderer (dynamic rendering, synchronization2, reverse-Z), frame graph, sun shadows, ambient occlusion, HDR and bloom, UI drawing |
| `crates/ui` | The game's own UI: sheets from `data/ui`, layout, motion, tooltips, text |
| `crates/audio` | Every sound, made in code, and what is heard of a battle |
| `crates/game` | The client: window, input, RTS camera, simulation clock, interpolation, picking, screens, debug panel |

## Tests

```sh
cargo test --workspace                        # everything that needs no GPU
cargo test --workspace -- --include-ignored   # also renders real frames through Vulkan
cargo run --release -p im-sim --example ticktime   # simulation cost with both armies marching
```

CI runs the GPU tests on Mesa's software Vulkan driver with validation on, uploads a screenshot,
and runs the tests on Windows too, where a pinned simulation hash proves bit-identical results
across platforms.

# Iron Meridian (working title)

A dieselpunk real-time strategy game on a custom Rust + Vulkan engine. Personal project.

- [Game design](docs/game-design.md): pillars, factions, systems, UI and art direction, phases
- [Technical architecture](docs/architecture.md): engine, deterministic simulation, renderer, UI, assets, tools

**Status:** Phase 1 (engine skeleton), part 1 of 2: deterministic simulation, Vulkan renderer, RTS camera.

## Build and run

Needs stable Rust (installed by `rustup` from `rust-toolchain.toml`) and a GPU driver with Vulkan 1.3.
Shaders compile from WGSL during the build, so no shader SDK is needed. For Vulkan validation
in debug builds, install the [Vulkan SDK](https://vulkan.lunarg.com/) (it provides the layer).

```sh
cargo run --release                 # play (vsync on)
cargo run --release -- --no-vsync   # uncapped frame rate
cargo run --release -- --screenshot out.png --ticks 200   # headless render to PNG
cargo run --release -- --help
```

| Control | Action |
|---|---|
| WASD / arrows / screen edges | Pan |
| Q / E, or middle-drag | Rotate |
| Mouse wheel | Zoom |
| Right-click | Send every unit to that spot (formation) |
| Space | Set every unit wandering again |
| Esc | Quit |

The title bar shows frame rate, frame time, simulation tick time, unit count and GPU.
Environment: `IM_VALIDATION=1` / `0` forces Vulkan validation on or off; `RUST_LOG=debug` for more logging.

## Workspace

| Crate | Role |
|---|---|
| `crates/core` | Fixed-point maths, PCG32 random numbers, state hashing: deterministic on every platform |
| `crates/ecs` | Entity handles and component storage with deterministic iteration |
| `crates/sim` | The game simulation: 20 Hz ticks, commands in, state hash out; no floats, no OS |
| `crates/render` | Vulkan 1.3 renderer (dynamic rendering, synchronization2, reverse-Z) |
| `crates/game` | The client: window, input, RTS camera, interpolation, picking |

## Tests

```sh
cargo test --workspace                        # everything that needs no GPU
cargo test --workspace -- --include-ignored   # also renders real frames through Vulkan
```

CI runs the GPU tests on Mesa's software Vulkan driver with validation on, uploads a screenshot,
and runs the tests on Windows too, where a pinned simulation hash proves bit-identical results
across platforms.

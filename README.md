# horror

Slow first-person horror game built with [Bevy](https://bevy.org) 0.20. The 3D assets are made in the *upstruct* project.

## Running

```sh
cargo run --features dev   # development: faster compiles, asset hot reload, debug tools
cargo run                  # without dev features
```

## Controls

| Key | Action |
| --- | --- |
| Left click | Grab the mouse |
| Escape | Release the mouse |
| WASD / left stick | Walk |
| Mouse | Look around |
| Left Ctrl / C | Crouch |
| F1 (`dev` only) | Show collision shapes |
| F3 (`dev` only) | Toggle the stats overlay |
| F12 (`dev` only) | Screenshot to `screenshots/` |

## Structure

- `src/main.rs`: only `DefaultPlugins` + `GamePlugin`
- `src/lib.rs`: `GamePlugin` bundles the feature plugins
- `src/third_party/`: Avian, Tnua backend, Enhanced Input
- `src/player/`: player character (`input`, `movement`, `camera`)
- `src/level.rs`: test room (ramp, stairs, low passage)
- `src/models/`: models from upstruct: placement, collision, preview of new models (dev builds)
- `src/dev_tools/`: debugging aids (collision shapes, stats overlay), only with `--features dev`

Conventions are described in `CLAUDE.md`.

## Placing models

1. Export the model from upstruct to `assets/models/`. In dev builds it shows up right away in a preview row.
2. Add it to `assets/levels/test_room.placements.ron` (position in metres, rotation in degrees, scale, collision).
   Saving the file rebuilds the level in dev builds.
3. Collision: export from upstruct with "Extras (Bevy)" to set it per part (`mesh`, `hull`, `box`).
   Without those hints the placement file decides for the whole model: `Mesh` (exact, default),
   `Hull` (simplified), `None`.

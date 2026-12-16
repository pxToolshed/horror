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
- `src/player/`: player character (`input`, `movement`, `camera`, `spawn`, `character`: the model and its animations)
- `src/level.rs`: level-wide defaults
- `src/models/`: the level and models from upstruct: placement, collision, preview of new models (dev builds)
- `src/dev_tools/`: debugging aids (collision shapes, stats overlay), only with `--features dev`

Conventions are described in `CLAUDE.md`.

## The level

`assets/levels/test_level.placements.ron` names the level scene (`level`, a `.glb` exported from
upstruct) and any additional models. The player starts at the level's `"spawn": "player"`
marker. If the level is missing, a plain floor stands in.

## The player character

`assets/characters/old_man.glb` is the player's body, exported from the upstruct project
`old-man.upstruct` (character `Orbit95`, clips `Idle` and `Walk`). It plays Idle while standing
and Walk while moving (crossfade 0.2 s, faster the faster the player moves). In first person the
head is hidden and the camera sits at the model's eye height; looking down shows the body. In the
iso view the body turns towards the walking direction. Exporting the file again updates the
running game (dev builds). Without the file, a placeholder capsule stands in (iso view only).

## Placing models

1. Export the model from upstruct to `assets/models/`. In dev builds it shows up right away in a preview row.
2. Add it to `assets/levels/test_level.placements.ron` (position in metres, rotation in degrees, scale, collision).
   Saving the file rebuilds the level in dev builds.
3. Collision: export from upstruct with "Extras (Bevy)" to set it per part (`mesh`, `hull`, `box`).
   Without those hints the placement file decides for the whole model: `Mesh` (exact, default),
   `Hull` (simplified), `None`.

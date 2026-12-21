# horror

Slow first-person horror game built with Bevy 0.20.

## Language

Chat with the user in German. Everything else is English: code, identifiers, comments, log
messages, UI text, commit messages, branch names, PR titles and descriptions, docs and handoffs.

## Workflow: interview first, then implement

Before any significant implementation (new feature, new mechanic, noticeable change to gameplay,
controls, perspective, look or structure), interview the user first and **change nothing** until
they have approved. The interview covers:

- Features and scope: what exactly, and what explicitly not
- Impact on gameplay, atmosphere and game feel
- Open design decisions, with options and a recommendation
- Technical consequences (affected modules, risks, effort)

The user makes all design decisions. Don't anticipate any of them, not even "for now". Small,
unambiguous fixes without a design question (typos, obvious bugs, build problems) need no
interview.

## Commands

- `cargo run --features dev`: development (dynamic linking, asset hot reload, debug tools; F1 = collision shapes,
  F2 = level panel (switches between the levels in `assets/levels/` and the sky maps in `assets/levels/skies/`), F3 = stats overlay (compact/full/off),
  F5 = AI panel (NPC settings per kind, decisions and scores, spawn stalker or companion, navmesh),
  F11 = movement & view panel (also the player's clothes per slot and preset), F12 = rendering & app panel; the panels save their `.ron` files, see `dev_tools/mod.rs`)
- In game: V cycles first-person, over-the-shoulder and isometric view (prototype, `player/view.rs`);
  walking speed depends on the direction (forward, sideways, backward) and Space jumps once
  `jump_enabled` is set (`assets/settings/movement.ron`, live in F11 → Movement);
  E grabs or lets go of a physics prop, left click throws it, walking into one pushes it;
  E also pulls drawers, which stop at the end of their rail
  (`interaction/`, `assets/settings/interaction.ron`, live in F11 → Interaction), and presses
  buttons and throws levers, which send signals on named channels that lamps, zones and game
  code listen to (`signals/`, `atmosphere/lamps.rs`, `assets/levels/README.md`)
- Clothes: `outfits/` shows the garment worn per slot (upstruct `slot`/`variant`, `hides`
  for covered body parts, the model's `variants` as default); gameplay changes them with the
  `Wear` and `WearPreset` events on a character with `Wearing` (the player has it); presets
  such as `sleep` and `station` live in `assets/settings/outfits.ron` (live in F11 → Outfit)
- `cargo run`: without dev features
- `cargo clippy` / `cargo test`

## Build pipeline (for Claude)

- Prefer the user's PC through Remote Control (folder `D:\Programming\Projects\Rust\games\horror`):
  warm build cache and a real GPU. The user plays and tests the game from their own checkout
  while Claude works, so never build in it and never touch its `target` folder.
- Claude works in **one fixed git worktree**, `.claude\worktree` inside the checkout (ignored by
  git). Create it once with `git worktree add .claude/worktree`; for each new task switch it to a
  fresh branch from `origin/main` instead of creating another worktree. Never create worktrees
  next to the checkout (`..\horror-*`).
- Claude's builds use their own, permanent build cache: set `CARGO_TARGET_DIR` to
  `D:\Programming\Projects\Rust\games\horror\.claude\target`. Because the worktree and this
  folder never move, the cache stays warm; dependencies only rebuild when `Cargo.lock` changes.
  The user's running game locks only files in their own `target`, so both can run at once.
- Fall back to the cloud container (environment `horror`, dependencies pre-built) when the PC
  is off.
- Build, lint and test with `--features dev` only (`cargo clippy --features dev --all-targets`,
  `cargo test --features dev`). Build without `dev` only when a change touches code outside
  `#[cfg(feature = "dev")]` that behaves differently without it, and then `cargo check` is enough.

## Structure

- `main.rs` only adds `DefaultPlugins` and `horror::GamePlugin`. No logic here.
- `lib.rs` bundles all feature plugins in `GamePlugin`. Tests build an `App` with
  `MinimalPlugins` and the plugin under test.
- One feature = one module with `pub(super) fn plugin(app: &mut App)`. Use `impl Plugin` only when
  configuration or lifecycle hooks are needed.
- Larger features become a folder (`player/mod.rs` + one submodule per concern).
- `third_party/` registers external crates (Avian, Tnua Avian backend, Enhanced Input, mipmap
  generator, frame pacing) in one place. Exception: generic plugins tied to a feature type
  (e.g. `TnuaControllerPlugin::<ControlScheme>` in the player module).
- `dev_tools/` only behind `#[cfg(feature = "dev")]`. New overlay values go in `dev_tools/stats_overlay.rs`.
- Feature modules avoid importing from each other. Shared code goes into its own neutral module.

## Conventions

- Input only through bevy_enhanced_input actions (`player/input.rs`); never query keys directly
  in game logic (exceptions: debug tools, cursor grab).
- Small components, `#[require(...)]` instead of bundles. Gameplay components derive
  `Reflect` with `#[reflect(Component)]` so they are visible over BRP/MCP.
- Physics: Avian 3D; the player is a dynamic body driven by Tnua (floating controller).
- Units: metres, seconds, radians. Y is up, forward is -Z.
- Tuning values as constants at the top of the module.
- Settings files in `assets/settings/*.ron` hold values only; the documentation lives in the doc
  comments of the Rust structs (shown as tooltips in the dev panels).
- Assets live in `assets/`; models from the upstruct project go to `assets/models/`, the player
  character to `assets/characters/` (not shown in the dev preview row). Where they
  stand is set by `assets/levels/*.placements.ron` (data, not code), which also names the level
  `.glb` (`level`). A `.glb` in `assets/levels/` that no placement file names is a level of its
  own (dev builds list all levels in the F2 panel). The player starts at the level's `"spawn": "player"` marker,
  each `"spawn": "enemy"` marker gets a stalker NPC and each `"spawn": "companion"` marker MOP (`npc/`, one
  settings file per kind: `assets/settings/stalker.ron`, `companion.ron`; far NPCs think less
  and sleep, `npc/detail.rs`; only `npc_lights.max_lit` NPCs keep their lights on, `npc/lights.rs`). `models/collision.rs` builds
  collision: per node from upstruct's `extras` (`mesh`/`hull`/`box`/`none`, export mode
  "Extras (Bevy)"), otherwise for the whole model as the placement file says (default: exact).
  A node with `"dynamic": true` (and `"mass"` in kg) becomes a physics prop (`props.rs`,
  `assets/levels/README.md`).

## Skills

`.claude/skills/` holds Bevy reference skills from nolantait/bevy-starter (MIT). They were written
for Bevy 0.19; where they differ, the source in `~/.cargo/registry` wins.

`.claude/skills/upstruct*` are the skills for driving the UpStruct editor through its MCP server
(`upstruct`, `upstruct-game-level`, `upstruct-model-from-reference`, `upstruct-game-asset`).
They are copies: the source is `skills/` in pxToolshed/upstruct. So is `.claude/skills/game-keys.json`,
the editor's list of game keys. Never edit them in this repository; change them in upstruct.
The `editor-sync` skill brings both over, runs `tests/upstruct_keys.rs` (every editor key is
read or ignored, every key the game needs from the editor has an issue in upstruct) and reports.
Run it before work on levels, models or anything through the UpStruct MCP tools, when the user
asks, and when that test fails. When the game starts to read a new key or expect anything new
from the editor, add it to `tests/upstruct_keys.rs` in the same change.
Any work through the UpStruct MCP tools must follow the matching skill: load it before the first
UpStruct call. Where a skill and the server's `guide`/`help` disagree, the server wins.

What this game expects from UpStruct (the skills ask for it; don't ask the user again):

- Project files (`.upstruct`) live in the shared projects folder
  `D:\Programming\Projects\upstruct-projects` (repository pxToolshed/upstruct-projects), this
  game's under `horror\levels\<level>\` and `horror\characters\<character>\`. The editor's
  projects folder (File › Preferences) points there, so MCP paths are relative to it, e.g.
  `horror/levels/station/station.upstruct`. Never save project files in this repository, its
  `target` folder or the upstruct repository. Exports go straight to `assets/` here (allowed as an
  export folder for agents in the editor's preferences).

- Texel density 32 (`update_snap` with `texel_density`; default in `assets/settings/render.ron`,
  a level's scene extras win). Character faces and hands may use 128.
- Export with `collision_hints: "extras"`. Collision is per model: once a node of a model has a
  `collision` hint, only the hints count; a model without any falls back to the placement file.
  A loose physics prop without a hint of its own gets a convex hull.
- Characters get no collision; the player has a capsule.
- Gameplay keys the game reads: `"spawn": "player"`, `"spawn": "enemy"`, `"spawn": "companion"`, `"dynamic": true` with optional `"mass"`
  (kg), `"slot"`, `"variant"` and `"hides"` on garments (slots `top`, `bottom`, `feet`, `outer`, `neck`;
  `henry/handoff-henry-outfits.md` in the project files), `"drawer"` with optional `"drawer_open"` (metres, slides along the node's local +Z, `drawers.rs`), `"wind"` (`cloth`/`flag`, `plant` for scattered vegetation, pxToolshed/upstruct#142) with `"wind_pin"` and `"wind_strength"` on meshes that move in the wind and `"zone_wind"` (m/s) on zone volumes, `"level_wind"` (m/s) for the whole level (`wind/`, `assets/settings/wind.ron`), `"trigger"` with optional
  `"trigger_kind"`, `"trigger_on"`, `"trigger_once"`, `"trigger_delay"` on buttons and levers, `"listen"`
  with optional `"light_on"`, `"light_transition"` on lamps and zones, `"ambient_brightness_off"` on zones
  (`signals/`, `assets/levels/README.md`), `"first_person": "hide"` / `"show"` on parts of the player character (set it on every part,
  a bone's key does not reach its skinned parts), and the atmosphere keys of the `atmosphere` and `levels` guide topics (`flicker`,
  `shadows`, `zone_priority`, `fog_density`, ...). Don't invent others. The exact list is
  `tests/upstruct_keys.rs`.
- Springs: export with `springs: "extras"`; the game simulates upstruct's springs (`spring`
  on bones, `spring_collider` on body bones) at runtime instead of playing them baked
  (`springs/`, `assets/settings/springs.ron`, live in F12 → Wind and springs; handoff in the
  project files, `wind-springs/`).
- Not read yet: clip `regions`, `socket` markers and camera markers. Exporting them does no harm, but the game ignores them; only the player's clips
  `Idle`, the walk clips and MOP's `Lauschen` and `Folgen` are played (by name).
- Player walk clips (`player/locomotion/`): `WalkForward`, `WalkBackward`, `WalkLeft`,
  `WalkRight`, later `WalkForwardLeft`, `WalkForwardRight`, `WalkBackwardLeft`,
  `WalkBackwardRight`; the old `Walk` stands in for `WalkForward` while that is missing. In
  place (no root motion), looping, 1.0 s, two steps, left foot lands at 0.0 and right at 0.5.
  The speed each was made for and its contacts live in `assets/settings/locomotion.ron` (live in
  F11 → Walk animation) until UpStruct exports them (pxToolshed/upstruct#123).
- Sky maps: `sky_texture`, `sky_texture_filter` and `sky_texture_brightness` (a multiplier,
  1 = as painted) are read. The map lies over the procedural sky (transparent pixels show it),
  and the distance file next to the `.ktx2` lets the distance fog cover far ridges, scaled by
  `sky.map_fog_distance_scale` in `render.ron` (`atmosphere/sky.rs`, `assets/levels/README.md`).
  Sky maps go to `assets/levels/skies/`.

## Running game (MCP)

With `--features dev` a BRP server runs on port 15702 (`dev_tools/remote.rs`). The MCP server
`brp` (`.mcp.json`, binary `bevy_brp_mcp` via `cargo install bevy_brp_mcp --locked`) can start the
game, query entities, change values, send input and take screenshots.

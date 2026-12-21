---
name: upstruct-game-level
description: Build a game level (rooms, props, lights, zones, fog, particles, decals, spawn points, sky maps) in the UpStruct editor through its MCP tools and export it as a .glb for a Bevy game. Use when asked to build, light, dress or export a level, a room, an atmosphere or a sky (tree lines, hills or ruins on the horizon as a .ktx2 cube map) in UpStruct.
---

# Building a game level in UpStruct

UpStruct is a low-poly editor driven by commands: everything is built from
parametric primitives, booleans, components and markers through the
`execute` tool. This skill is about *how to work well*; the exact fields of
every command live in the server, not here.

## Ground rules

- **Look things up, do not guess.** Before using a feature, call `guide`
  with its topic; before a command you have not used in this session, call
  `help` with its type. The server is the source of truth: if this skill
  and `guide` or `help` disagree, follow the server.
- Read at the start: `guide` topics `conventions`, `levels`, `atmosphere`,
  `components` and `collision`.
- Metres and degrees, Y up, front faces +Z. Primitives are centred on
  their position: a wall 3 m high stands on the ground at y = 1.5. A
  child's position is in its parent's coordinates.
- Small steps: one room, one component or one group of markers per
  `execute`, then check it. A `batch` is one undo step, all or nothing.
- Unsure? `"dry_run": true` first. Before a risky step, `checkpoint`;
  `jump_to` goes back. `save` after every finished part: unsaved work
  lives only in the app.
- Read every result: `nodes` with world bounds, `warnings`, `hints`.
  Fix what they report before the next step.

## Project conventions for the game

These are choices of your game, not UpStruct defaults. Find out what the
game uses (ask, or read its docs) and set them first.

- **Texel density** (`update_snap` with `texel_density`). UpStruct's
  default is 16; match the game's density (often 32). It is written to
  the scene extras, where the game can read it.
- **Game camera** with `set_lighting`: exposure (EV100) and ambient
  brightness as the game's default camera uses them. These are written to
  the scene extras for the game to copy.
- **Glow is in nits** (`emission` on the material): faint glow 50 to 200,
  lamp shade or tube about 3,000, bare bulb about 20,000.
- **A glowing surface lights nothing.** Every lamp is a **component** with
  the glowing mesh **and** a light node inside. Put `flicker` on the
  component root, never on the light inside, so instances can override
  it.
- **Opacity below 1 only for real translucency** (glass, liquids).
  Grates, fences, leaves and broken windows are holes (painted `"hole"`
  or in a tile).
- **Static level geometry collides as `mesh`**, props as `hull` or
  `box`, characters usually not at all (most games give them a capsule
  collider of their own).
- **Things that animate on their own** (doors, shutters) go at the top
  level of the scene, one node each, so their clips move only them.
- **Game keys are not invented.** Use the keys the `atmosphere` and
  `levels` topics list. Gameplay properties (`spawn`, `interact`, ...) must
  be names the game actually reads: ask, or read the game's docs, before
  adding new ones. Patrol routes, kinds of characters and per-character
  settings have no keys yet.
- **Gameplay markers** are point markers standing on the floor, facing
  along their −Z (rotate about Y to aim them): `{"spawn": "player"}` where
  the player starts (one per level), `{"spawn": "enemy"}` where one enemy
  starts (one marker per enemy), `{"spawn": "companion"}` where a friendly
  companion starts.
- **Loose props** the player can push, grab and throw get
  `{"dynamic": true}` and optionally `"mass"` in kg (default 5) on their
  part or group, with `hull` or `box` collision (`collision` topic).
- **Drawers** get `{"drawer": 0.4}` (how far they pull out along their
  +Z, in metres) and `drawer_open` if modelled open; front, floor, sides
  and back each with `box` collision, the furniture with a real hole and
  `mesh` collision (`collision` topic).
- **Light switches** are a button or lever with `trigger` (a channel
  name) and lamps or zones with `listen` on the same name (`collision`
  and `atmosphere` topics). Put a lever's origin at its hinge, `listen`
  on the lamp instance (not the light inside), `bake` off on every
  switched lamp, and make the start states agree (`trigger_on`,
  `light_on`).
- **Enemies need room to walk.** Games often build a navigation mesh
  from the level's static collision: floors with collision `none` are not
  walkable for enemies, and narrow gaps, low ceilings and high steps
  block them. Ask the game for its limits (typical: about 0.6 m of free
  width, 1.8 m of headroom, steps up to 0.35 m).

## Workflow

1. **Plan on paper first.** Write down the rooms with their sizes and
   positions in metres, where the player enters, the light sources and the
   mood of each area (bright, dim, dark, foggy). A level that is planned
   in numbers needs far fewer fixes.
2. **Set up.** `new` (or `open`), the project conventions above, then all
   materials with `add_material` (ids from 0). Add materials before
   objects.
3. **Shell.** Floors, walls and ceilings per room, openings as child
   forms with `"op": "difference"`, deeper than the wall so they cut
   through. One room per `execute`. Check with `render` (`views: ["top",
   "iso"]`, `xray: true` for cut-outs) and `evaluate` (a working cut-out
   makes the volume smaller).
4. **Repeated things are components.** Lamps, pillars, crates, shelves,
   doors: build once as a component, place instances. Rows of equal
   things are a `repeat`. A component must exist before the `add` that
   places its instances: use two `execute` calls.
5. **Lights.** Lamp components with mesh + light; a weak directional
   light for moon or sun if the level has outside areas. Spots and suns
   shine along the node's −Z: `"rotation": [-90, 0, 0]` points down.
   Point lights with shadows are expensive: give shadows only to the
   lights that matter.
6. **Atmosphere markers.** Box markers with the keys from the
   `atmosphere` topic:
   - a **zone** per area with its own mood; overlapping zones need a
     higher `zone_priority` for the inner one;
   - at most one **fog volume** per room (they cost per pixel);
   - **particles** and **decals** where the story wants them (a decal
     box projects along its −Z: rotate −90° about X for a floor);
   - one point marker with the level keys (`sky_texture`,
     `sky_texture_filter`) if the level has a sky map (next section), and
     `level_wind` if the level's wind differs from the game's (a storm,
     still air underground), and **spawn** markers for the player and the
     enemies (`levels` topic);
   - `zone_wind` on zones that are draughty or still (`[0, 0, 0]`
     indoors);
   - `wind` with `wind_pin` on flags, curtains, tarps and washing: model
     them as a `card` with a `slices` deformer, so they have rows of
     vertices along their free direction to bend (8 to 12 for a 1 m
     flag); a hanging lamp or chain that should swing is a
     small character with bones and `set_spring` (skill `upstruct`);
   - `wind: plant` on grass, reed, grain and bush components before
     scattering them: set once on the component, it reaches every
     placement; no `wind_pin` (the foot, the component's origin, stays).
7. **Collision.** `update` (one `node` per command) with `collision` on
   the level geometry and props (see conventions). Objects, instances,
   components and terrains collide; groups do not (the command refuses):
   make a multi-part prop a component and set it there. Markers and
   lights never collide.
8. **Check** (next section), fix, `save`.
9. **Export** with `export` to a `.glb`: `collision_hints: "extras"` for
   Bevy (which also turns on mipmap-friendly textures), `atlas_limit:
   2048` for a whole level (the default 1024 suits props), and
   `repeat_textures: true` when the export still reports that the atlas
   is too large. `remember` stores these choices with the project, and
   with `on_save` a running game with hot reload stays up to date. Read
   the result's `warnings` (objects without collision, no spawn marker),
   fix them and export again.
   Keep `mipmaps` on: turning it off only narrows the atlas borders and
   brings back shimmering and colour seams in the distance. If the atlas
   is too large, read the error: it names the objects that fill it, their
   texels per metre and the share of the borders. Lower `texel_density`
   on objects painted finer than 32, and paint only sides that need more
   than one colour (every painted side is an atlas region with a border;
   unpainted sides share one colour block per material).

## Sky maps

A sky map is a cube map the game lays over its own sky: transparent
pixels show the game's gradient, clouds, moon and stars; painted pixels
cover them. It is for silhouettes on the horizon: tree lines, hills,
ruins, towers, a huge moon, a far glow. Read `guide` topic `skies` first.

1. **A sky is its own project** (e.g. `skies/forest.upstruct`), so several
   levels can share it. The origin is the viewer, y = 0 the horizon, −Z
   the level's −Z. Keep everything 50 to 500 m out; only the direction
   counts.
2. **Tree lines:** a terrain ring around the origin (a hole in the
   middle, low hills at 150 to 600 m) with simple dark tree components
   scattered on it. Two or three rings at different distances, the far
   ones lighter and greyer, read as depth. Single towers or ruins are
   plain objects; mist bands are objects with a translucent material.
3. **Look before exporting:** `render` with `"sky": true` shows the cross
   of six views and a panorama with the horizon dashed, exactly as the
   export writes it. Check the horizon line, gaps in the tree line and
   what lies straight up and down.
4. **Export** with `export` to the game's skies folder (a `.ktx2` path),
   `sky_sampling` `smooth` (soft, default, 512 px per face) or `pixel`
   (hard pixels, `sky_size` 128), with `remember` and `on_save` so every
   `save` updates the running game. The distance file next to it lets
   the game fog far ridges more than near ones; keep it.
5. **In the level project:** set `sky_texture` (relative to the level's
   `.glb`) and `sky_texture_filter` (the export's sampling) on one point
   marker; the sky export's result suggests both. The level export warns
   when the file is missing.

Do not paint the sky's gradient or clouds into the map unless the game
should not draw its own: an opaque map hides the game's sky completely.

## Checks before export

Work through this list and fix what fails:

- [ ] The game's texel density and camera were set in the first step
      (`update_snap`, `set_lighting`); the export writes both into the
      scene extras.
- [ ] `evaluate`: no object fails; cut-outs reduce volumes; `hints` is
      empty or understood; `atlas` `fits` (with the remembered export).
- [ ] A point marker with `{"spawn": "player"}` where the player starts,
      and one with `{"spawn": "enemy"}` per enemy, each on the floor and
      facing along its −Z.
- [ ] Every enemy start can reach the areas it should patrol: floors with
      collision, corridors and doorways wide and high enough, steps low
      enough for the game's navigation mesh.
- [ ] Every wall, floor, ceiling and prop has a `collision` setting
      (`none` where walking through is meant): once one node has one,
      the game builds colliders from the settings only.
- [ ] `overlaps`: no `twins`, no `coplanar` faces (floor tiles, wall
      pieces and trims that share a face flicker in Bevy), no `hidden`
      props; `overlaps` with `nodes` for each placed prop: none sinks
      into a wall or floor by mistake.
- [ ] `find_nodes` with `property` for every key you used
      (`zone_priority`, `fog_density`, `flicker`, `spawn`, ...): every
      marker is there, once, with the intended values. `get_node` shows
      an instance's `component_properties`.
- [ ] Every lamp: glowing mesh **and** light in the same component;
      `flicker` on the component root.
- [ ] Every `trigger` channel has a `listen` with the same name (and the
      other way round), switched lamps have `bake` off, and the levers'
      `trigger_on` agrees with their lamps' `light_on`.
- [ ] **Lit check from inside**, per zone: `render` with `"lit": true`
      and a `camera` at eye height (about 1.7 m) inside the zone, looking
      into the room. The answer names the zone the camera is in; if it
      says "no zone", the marker does not cover that spot. A dark level
      at the default exposure looks black: compare with the zone's own
      exposure, not the project's.
- [ ] Nothing important is only judged in the preview: the game's own
      sky, particles, decals, colour grading, vignette, flicker and
      volumetric light are not shown by `render` and must be checked in
      the game. A sky map is checked in its own project with `render` and
      `"sky": true`.
- [ ] `save`, then `export`. Read the export result: renamed nodes,
      warnings, refusals with their reason.

## Pitfalls seen in practice

- Instances added in the same `add` as their component are refused: add
  the component first.
- `flicker` on the light *inside* a lamp component wins over every
  instance; per-lamp variation needs it on the component root.
- The framed `render` views look from outside; zones only apply when the
  `camera` is placed inside them.
- A glow below about 200 nits barely shows at a normal exposure; a 35 cd
  bulb lights little in a large room. Check lit before raising values
  blindly.
- Light baking (irradiance volumes, reflection probes) is not built yet:
  probe keys are plain file names the game has to provide.
- Relative paths follow the open project file: after `save` to
  `levels/cellar.upstruct`, `export` to `cellar.glb` lands in `levels/`,
  and `levels/cellar.glb` would land in `levels/levels/`.
- Large batches built blind hide their mistakes; a step that creates more
  than 25 nodes gets a warning for a reason.

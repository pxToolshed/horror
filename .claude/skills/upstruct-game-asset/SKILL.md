---
name: upstruct-game-asset
description: Prepare a prop, character or reusable level piece made in UpStruct for a game engine (Bevy, also Godot): naming, origin, collision, texel density, components, animation clips and .glb export, and reuse across project files with import. Use when asked to export an UpStruct model for a game, make it game-ready, or bring models from other UpStruct files into a level.
---

# Getting UpStruct models into a game

UpStruct exports glTF 2.0 binary (`.glb`) that Bevy, Godot and Blender
load directly. This skill is the checklist that makes an export work in
the game on the first try. The exact fields are in the server: `help`
with `export`, `set_export` or a command type, and `guide` topics
`collision`, `levels`, `components`, `importing`, `painting`,
`animation`. If this skill and the server disagree, follow the server.

## One asset, one file

- Keep each reusable asset (a crate, a lamp, a door, a character) in its
  own `.upstruct` project and its own `.glb`. Levels bring them in with
  `import` (list the source first with `list_nodes` and `file`), or the
  game places the `.glb` itself.
- Name the asset's top node after it ("Crate", "Lamp", "Goblin"). Names
  become node names in the engine, and the game finds nodes by name. The
  export numbers equal sibling names (`Door`, `Door 2`) and reports them
  under `renamed`: avoid that by naming parts clearly.

## Before export

1. **Texel density** of the project matches the game (32 for the
   `horror` game: `update_snap` with `texel_density`). Characters' faces
   and hands may use 128 on the character root.
2. **Origin.** A prop should stand on the origin: build it standing on
   the ground at x = z = 0, or export with `origin_at_selection: true`.
   Its front faces +Z.
3. **Collision** with `update` and `collision` on the asset:
   - static level geometry (walls, floors, stairs): `mesh`;
   - props the player bumps into: `hull` (or `box` for box-like props);
   - small decoration nobody bumps into: leave it without;
   - characters: none; the game gives them a capsule.

   Groups cannot carry a collision setting (the command refuses). A prop
   made of several objects becomes a component (`make_component`) and
   gets `hull` or `box` on the component; one-object props take it on
   the object.
4. **Repeats and instances**: things used many times are components;
   the export stores each component mesh once.
5. **Lamps** are a component with the glowing mesh (emission in nits)
   **and** a light; `flicker` on the component root.
6. **Gameplay data** as `properties` on the node (`interact`, `locked`,
   ...): only names the game reads. Ask, or read the game's docs, before
   inventing keys.
7. **Animation.** Clips are written as glTF animations (choose with
   `clips`; `list_clips` lists them). Something that animates on its own
   (a door) is a top-level node of its own so its clip moves only it.
   Characters export as skinned meshes with their bones; check bending
   with `check_joints` and a bent pose first.
8. **Look once more**: `render` with `views: ["front", "left", "iso"]`,
   `evaluate` for failures, `overlaps` for parts cutting into each other.
   `save`.

## Export

- `export` with a `.glb` `path` and, for Bevy, `collision_hints:
  "extras"` (writes `{"collision": ...}` into node extras and turns on
  mipmap-friendly textures). Godot uses the default `godot`.
- `repeat_textures: true` when the export reports that the atlas is too
  large; `materials: "materials"` when the game wants to swap or tweak
  materials one by one.
- `remember: true` stores the export in the project; with `on_save: true`
  every save exports again, so a running game with hot reload updates.
  Paths outside the working folder need an allowed export root (`status`
  lists them).
- Read the result: written file, `renamed` nodes, warnings. An export
  that fails writes nothing and says why.

## Checklist for the game side

Tell the game's agent (or check yourself) that:

- [ ] the `.glb` loads without missing-extension errors;
- [ ] colliders are built from the `collision` extras (`mesh`: trimesh
      of the node's mesh; `hull`: convex hull of the meshes at and below
      the node; `box`: `center` and `size` in the node's coordinates), all
      static;
- [ ] pixel textures stay crisp up close and do not shimmer far away;
- [ ] glass is translucent (BLEND), holes are cut out (MASK);
- [ ] lights read `shadows` from the extras; glow uses the emissive
      strength as written;
- [ ] animations play on the right node.

## Pitfalls seen in practice

- Exporting before setting the texel density: paint and textures come
  out at the wrong pixel size.
- `flicker` on the light inside a component cannot be overridden per
  instance.
- Doors inside one group all open together in Bevy.
- A collision `mesh` on a skinned character stays in its rest pose and
  does not follow the animation.
- Relative paths follow the open project file: after `save` to
  `levels/cellar.upstruct`, `export` to `cellar.glb` lands in `levels/`,
  and `levels/cellar.glb` would land in `levels/levels/`.
- Old `.glb` files exported before index buffers or extras existed must
  be exported again.

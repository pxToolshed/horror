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
`animation`, `outfits`. If this skill and the server disagree, follow the server.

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

1. **Texel density** of the project matches the game (`update_snap`
   with `texel_density`; often 32, UpStruct's default is 16).
   Characters' faces and hands may use 128 on the character root.
2. **Origin.** A prop should stand on the origin: build it standing on
   the ground at x = z = 0, or export with `origin_at_selection: true`.
   Its front faces +Z.
3. **Collision** with `update` and `collision` on the asset:
   - static level geometry (walls, floors, stairs): `mesh`;
   - props the player bumps into: `hull` (or `box` for box-like props);
   - small decoration nobody bumps into: leave it without;
   - characters: usually none; most games give them a capsule collider.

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
   with `check_joints` and a bent pose first. Export characters for a
   game with `split: "bones"`: the rigid parts of each bone become one
   mesh on the bone, which keeps its name, so the game has far fewer
   nodes and draw calls. A part the game must find or hide on its own
   needs a bone of its own or a property. Clips should use few keys
   with easing (`interpolation`) rather than dense keys; eased curves
   are baked into the glTF keys on export. Springs reach the game as the
   export's `springs` says: `extras` (the default for Bevy) passes them
   on for the game to simulate, so they also swing when the character
   walks, turns or stops; `bake` writes them into the clips for engines
   that do not simulate them. Don't `bake_springs` for a game that
   simulates them: a baked spring stays baked (the export warns). Give
   the body parts a swinging chain must not pass through (chest, back,
   thighs under a cape) a `set_spring_collider`, a capsule along the bone
   where the part is long, small enough that no spring's end lies inside
   it at rest (the export and `check_joints` warn). Motion generated with Kimodo (skill
   `upstruct`, `animate_with_kimodo`) is accepted with `in_place` for a
   character the game moves (a player or an NPC on a controller), so
   the clip does not fight the game's movement, and with `speed` set to
   the speed the game moves it at, so the feet keep to the ground; keep its clip names the
   ones the game plays (`Idle`, `Walk`, ...); generate cycles with
   `looping` and check the loop point before exporting.
8. **Characters for a game with weapons and clothes** (guide topic
   `outfits`):
   - Split clips by body region instead of making every combination:
     legs (`Walk`, `Run`, `Crouch` with `regions: ["lower"]`), one
     upper-body pose per weapon (`Aim_Pistol` with `["torso",
     "left_arm", "right_arm"]`), one-hand actions on one arm
     (`["right_arm"]`). The game layers them. Check a layer over its
     base with `render` `clip` and `base_clip`.
   - Keep bone names stable once the game uses them; the game finds
     bones, sockets and clips by name.
   - Weapons hang at sockets (point markers with `socket`); the biped
     has `hand_r`, `hand_l`, `back`, `hip_r`, `hip_l`, more with
     `add_socket`. A weapon is its own project with a `grip` marker
     (−Z along the barrel), exported with `origin_at` that marker.
   - Swappable clothes and armour are variants (`slot`, `variant`,
     `hides` for body parts they cover). Export all of them in the
     character's `.glb`, or one `.glb` per outfit with `variants`
     (skeleton plus the chosen variants).
   - First-person games (guide topic `cameras`): scripted moments
     (waking up, getting out of bed, a look through a keyhole) are
     body clips; `add_camera` on the head puts a camera marker between
     the eyes that follows them, with its own `fov`. Check the clip
     through it with `render` `through` and `frames`; the head is left
     out, `first_person` on a part overrides that. End such a clip
     standing and looking ahead so the game blends back without a
     jump. Head bob and shake stay in the game.
9. **Look once more**: `render` with `views: ["front", "left", "iso"]`,
   `evaluate` for failures, `overlaps` for `twins`, `coplanar` faces
   (they flicker in the engine) and `hidden` parts (wasted triangles and
   texels).
   `save`.

## Export

- `export` with a `.glb` `path` and, for Bevy, `collision_hints:
  "extras"` (writes `{"collision": ...}` into node extras and turns on
  mipmap-friendly textures and `springs: "extras"`). Godot uses the
  default `godot`. Give `springs` explicitly when the game says which it
  simulates, so a remembered setting can't surprise it.
- Keep `mipmaps` on for Bevy; the atlas borders shrink around small
  regions on their own. If the atlas is too large, read the error (it
  names the objects, their texels per metre and the border share) and
  lower `texel_density` on the objects painted finest. Props and
  characters stay within the default `atlas_limit` of 1024; `evaluate`
  shows the atlas size before exporting.
- `repeat_textures: true` when the export reports that the atlas is too
  large; `materials: "materials"` when the game wants to swap or tweak
  materials one by one.
- `remember: true` stores the export in the project; with `on_save: true`
  every save exports again, so a running game with hot reload updates.
  Paths outside the working folder need an allowed export root (`status`
  lists them); in the app the user adds them once under File ›
  Preferences › Export folders for agents.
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
- [ ] animations play on the right node;
- [ ] layered clips are masked by the `regions` in the scene extras and
      the bones' `region` extras;
- [ ] weapons attach at the `socket` markers, outfits show and hide by
      their `slot`/`variant` extras.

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

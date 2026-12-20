---
name: upstruct-model-from-reference
description: Model a low-poly prop, building or character in the UpStruct editor through its MCP tools from a reference (a screenshot, concept art, a photo or a written description), matching its proportions, shapes and colours. Use when asked to rebuild, recreate or model something "like this picture" in UpStruct.
---

# Modelling from a reference in UpStruct

UpStruct is a low-poly editor driven by commands: models are parametric
primitives combined with booleans, lofts, shells, sculpting and paint,
all through the `execute` tool. Nobody edits vertices. This skill is about
*how to get close to a reference*; the fields of every command live in
the server.

## Ground rules

- **Look things up, do not guess.** `guide` with a topic before using a
  feature; `help` with a command type before using a command for the
  first time. If this skill and the server disagree, follow the server.
- Read at the start: `guide` topics `conventions`, `scene`, `placing`,
  and the topics for what the reference needs (`primitives`, `rounding`,
  `lofts`, `shells`, `characters`, `sculpting`, `painting`).
- Metres and degrees, Y up, the front faces +Z, a character's left is
  +X. Primitives are centred on their position. A child's position is in
  its parent's coordinates.
- One part per `execute` (one limb, one piece of furniture), then look
  at it. `"dry_run": true` when unsure, `checkpoint` before a risky step,
  `save` after every finished part.

## 1. Read the reference before building

Write a short **plan** before the first command. It is the most useful
step of all.

- **Overall size in metres.** Pick one known measure and scale everything
  from it: a door is 2 m high, a chair seat 0.45 m, an adult 1.7 to
  1.8 m. Unknown? Say which size you assumed.
- **Proportions** as ratios of that measure, read from the picture:
  head heights of a figure, width to height of a building, where a
  feature starts and ends. Count pixels if the reference is an image.
- **Parts list**: each part with its primitive (box, cylinder, capsule,
  lathe, extrusion, loft, ...), its size, its position, and what repeats
  (windows, planks, fingers). Mirror-symmetric parts are built once.
- **Palette**: 4 to 8 flat colours picked from the reference (low-poly
  lives from few, well-chosen colours). Note which part gets which.
- **Style**: blocky or rounded, flat or smooth shading, how much detail.
  Match the reference's level of detail, not more: a few large clear
  shapes read better than many small ones.

## 2. Build in passes, coarse to fine

1. **Materials first** with `add_material` (ids from 0), one per palette
   colour. `set_palette` with the same colours if you will paint.
2. **Block-out.** The big masses only, in one group named after the
   model. `render` with `views: ["front", "left", "top"]` and
   `orthographic: true` and compare the silhouette and proportions with
   the reference. Fix proportions **now**: later every detail would have
   to move along.
3. **Secondary shapes.** Cut-outs (`"op": "difference"`, deeper than the
   wall they cut), rounded edges, lofts for organic forms (a form whose
   cross-section changes, such as a head round at the crown and square at
   the jaw, is one loft with `outlines` named at its stations; guide topic
   `lofts`), shells for clothes and rims. Repeats for rows, components for parts used in
   several places.
4. **Details last**: small parts placed on the surface with `side_at`,
   then paint (`draw` on flat sides, `paint_stroke` / `project_image` on
   round ones) for things that should not be geometry: eyes, signs,
   planks, dirt.

### Characters

- Start from `create_character` with the height, `proportions` and
  `style` closest to the reference (realistic, stylised or chibi; round
  or blocky). Do not build a body from loose primitives: bones give
  posing, mirroring and animation for free.
- Fix proportions with the bone commands (`scale_bone`, `move_joint`,
  `set_bone`) **before** reshaping parts; read `joints` in the result:
  coordinates computed earlier are stale after a bone changes.
- Symmetry is on by default: a part added on a `Left...` bone gets a
  twin on the right. For one-sided things (a scar, a satchel) turn it
  off with `update_snap` around that step.
- Plan for animation while building: parts that should swing on their
  own (long ears, a tail, hair, a cape, a bag) get bones of their own
  (`add_bone`, `add_chain`) with the parts on them, and `set_spring`
  (`guide` topic `characters`). A part modelled on the head or hips bone
  can never swing, and springs make every later clip more believable.
- Faces and hands need finer paint: `texel_density` 128 on the
  character root (the level can stay at 32).
- Check joints with a bent pose (`check_joints`) before calling it done.

## 3. Compare with the reference, every pass

- `render` from the **same direction** as the reference (`camera` with
  `position` and `target` if it is not a straight view), at a similar
  framing. Put the two pictures side by side in your head and list the
  three biggest differences. Fix those, render again.
- Use numbers, not only pictures: `evaluate` (bounds, volumes),
  `overlaps` (`twins`, `coplanar` faces and `hidden` parts are mistakes;
  parts reaching into each other are fine), result bounds of each
  `execute`.
- `labels: true` names parts in the picture; `xray: true` shows cut-outs
  and hidden parts; `focus` gives a close-up of a head or a hand.
- Stop when the silhouette, proportions and colours read like the
  reference from its main view. Report what you assumed and what differs.

## Pitfalls seen in practice

- Building a whole model in one blind batch: mistakes multiply. One part,
  one look.
- Starting with details before the proportions are right.
- Too many colours or too many tiny parts: the result stops looking
  low-poly and gets noisy.
- Forgetting that primitives are centred: a box of height h stands on
  the ground at y = h / 2.
- Lofts and extrusions are centred on their bounds; check where they
  ended up in the result's bounds instead of assuming.
- Sculpt strokes along a line add up: dose with `dry_run` and read
  `surface_moved` first.
- Edge wear on small parts at low texel density covers the whole part;
  lower `effect_strength` on them.
- Opacity below 1 is for glass; holes in a fence or a leaf are painted
  `"hole"` texels.

## Finish

- `save` to the requested `.upstruct` file.
- For a game, see the `upstruct-game-asset` skill for collision, origin
  and export.

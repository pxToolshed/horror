---
name: upstruct
description: Build, sculpt and animate low-poly 3D models in the UpStruct editor through its MCP tools, including motion generated with NVIDIA Kimodo. Use when a task asks to model, change, check or animate something in UpStruct.
---

# UpStruct modelling

UpStruct is a low-poly 3D editor: models are parametric primitives
combined with booleans; nobody edits vertices. These workflows are also
served by the UpStruct MCP server as prompts of the same names
(`crates/upstruct-mcp/src/prompts/`); a test fails when the two differ.

## Always

- Metres and degrees; Y is up, the front faces +Z, a character's left is
  +X. Every primitive is centred on its position. A child's position is
  in its parent's coordinates. Material ids start at 0, clip ids at 1;
  add materials before objects.
- `help` lists the command types of `execute` and the arguments of every
  tool; `help` with a type gives its fields and examples. `guide` has a
  topic per feature; read it before using the feature.
- Nodes can be named by id or by a path of names (`"House/Door"`).
- Read every `execute` result: `nodes` with world bounds, `warnings`,
  `surface_moved` for sculpt strokes. Try with `"dry_run": true` when
  unsure; `checkpoint` before a risky step and `jump_to` it to go back.
- Check before going on: `evaluate`, `overlaps`, `render` with several
  `views` and `focus`.
- In the app, `get_view` tells what the user looks at (selection, mode,
  camera, clip and time) when they say "this" or "here"; `render` with
  `user_view` draws their view. `set_view` shows the user a place
  (select, frame, look through a camera, go to a time), but only when
  they asked to be shown something.
- `overlaps` sorts out the mistakes; fix those, not every overlap. Parts
  reaching into each other (an arm in a shoulder, a beam in a wall) are
  how primitives join and are only counted. Fix `twins` (the same part
  twice in the same place: delete one), `coplanar` (faces in the same
  plane flicker in game engines: end one part a few millimetres inside
  the other) and `hidden` (parts entirely inside others: remove them,
  unless they come out when a character bends).

## Build a building or prop (`build_building`)

Work in these steps and check each before going on.

1. Prepare. `new` (or `open`), then `guide` with topics `conventions`,
   `scene` and `placing`. Add every material first with `add_material`
   (ids from 0).
2. Mass. Add the walls as boxes in a group named for the building, in
   one `batch`. A box is centred on its position: a wall 3 m high stands
   on the ground at y = 1.5. Read the `nodes` and `warnings` of the
   result: bounds, and anything below the ground.
3. Openings. Doors and windows are child forms with `"op":
   "difference"`, in the wall's coordinates; make them deeper than the
   wall so they cut through. A row of equal windows is one cut-out with
   a `repeat`. Check with `evaluate`: each working cut-out makes the
   volume smaller; `warnings` and `hints` name cut-outs that touch
   nothing.
4. Roof and details. A gable roof is a `tapered_box` with a top of 0
   depth or an `extrusion` of a triangle; place it on the top of the
   walls (their bounds' max y).
5. Look. `render` with `views: ["front", "left", "top", "iso"]`; fix
   what is off. `checkpoint` before a risky change, `jump_to` it to go
   back.
6. `save` to the file asked for.

## Build a character (`build_figure`)

Work in these steps and check each before going on.

1. Prepare. `new` (or `open`), then `guide` with topics `conventions`,
   `characters` and `placing`. Add materials first (ids from 0).
2. Skeleton. `create_character` with the height asked for: a humanoid
   with bones and parts, facing +Z, its left at +X. `list_bones` shows
   the joints.
3. Proportions. `scale_bone`, `move_joint` and `set_bone`; the result's
   `joints` say where the bones below went. Replace or reshape parts
   (`update` the part forms; lofts for limbs keep their written
   coordinates with `set_origin` at `path`). Round characters already
   have continuous arms, legs, torso and (full biped) fingers that bend
   at their joints (`continuous_limbs`); for other shapes model a limb as one part
   across its bones (delete the separate parts first) and set
   `softness` on the character; `bends_with` in the result names the
   bones.
4. Extras. `add_bone` on a bone for ears, horns, tails. With symmetry on
   (default) a `Left...` bone gets a `Right...` twin, listed in the
   result; for one side only, turn symmetry off with `update_snap` in
   the same batch, around the `add_bone`. Put parts on the surface with
   `side_at` (`only`, `relative_to`). Whatever should swing later (ears,
   tail, hair, a bag) gets bones of its own (`add_chain` for a tail) and
   `set_spring` on them: animations then get follow-through for free.
   For a game, the biped already has sockets for weapons in the hands,
   on the back and at the hips; clothes and armour that can be
   swapped become variants (`slot` and `variant` properties). Read the
   `outfits` guide topic first.
5. Look. `render` with `focus` on the head or hands and `views: ["front",
   "left"]`; `overlaps` for `twins`, `coplanar` faces and `hidden` parts
   (parts reaching into each other are normal),
   `check_joints` with a bent pose for joints that clip or thin, then
   `render` the bent pose too: the check does not judge the shape.
   `checkpoint` before big changes.
6. `save` to the file asked for.

## Sculpt a head (`sculpt_head`)

1. Prepare. `guide` with topic `sculpting`. Add a material, then the
   head (an `icosphere`, `subdivisions` 3 or 4, `smooth` 60) in one
   batch. The face looks along +Z.
2. Plan in the object's own coordinates (`"space": "object"`): the
   head's centre is 0; a 25 cm head reaches about 0.125 in every
   direction. Use `"symmetry": "x"` for paired features.
3. Dose every stroke: run it first with `"dry_run": true` and read
   `surface_moved.max`; scale `strength` until it is what you want. Grab
   short distances; smooth after big moves.
4. `checkpoint` before each feature; `render` with `focus` and `views:
   ["front", "right"]` after it; `jump_to` the checkpoint if it went
   wrong.
5. `save` to the file asked for.

## Animate a walk (`animate_walk`)

1. Prepare. `guide` with topics `animation` and `characters`. `open` the
   character; `list_bones` for the feet's joints and the leg length.
2. Clip. `add_clip` (looping, the length asked for); clip ids start at
   1. Keys are deviations from the rest pose.
3. Body. Key the hips: forward travel (root motion) and a bob, lowest
   when a foot strikes. Key only the poses that matter and shape the way
   between them with `interpolation` (`smooth`, `ease_in_out`) instead of
   many keys; leave ears, tails and hair to their springs.
4. One side. Pose the left leg with `reach` at the key times (a step
   shorter than the leg can reach), the left arm swinging opposite with
   `set_keys`. Hold the standing foot with `add_contact` (`keep_turn`
   keeps it flat). A contact cannot cross the loop point: split it.
5. Other side. `mirror_pose` left to right with a shift of half the
   clip; add the right foot's contacts by hand (they are not mirrored).
6. Check. `list_bones` with `bones: ["LeftFoot", "RightFoot"]` and
   `times` across the clip: a standing foot keeps its place. `render`
   with `clip` and `frames` for a contact sheet. `check_joints` with
   the clip names joints where parts clip or thin. `analyze_motion`
   finds jitter and sliding feet: look at each spike with `frames`
   over a short `start`..`end`.
7. `save` to the file asked for.

## Animate with Kimodo (`animate_with_kimodo`)

1. Prepare. `guide` with topics `animation` and `characters`. `open` the
   character (a *Biped (full)* takes the motion joint for joint; a classic
   biped folds the extra joints into its bones). `kimodo_status`; if it
   is not `ready`, `kimodo_start` and ask `kimodo_status` again until it
   is (about 20 s, or longer the first time). If Kimodo is not set up,
   say so and animate by hand (`animate_walk`).
2. Clip. `add_clip` (the length asked for, `looping` for a cycle). Key
   only the moments that matter as key poses: where a hand rests, a
   crouch, a turn. Fewer and further apart is better; none is fine.
   For a cycle, key the same pose at the start and the end, the hips
   moved on by one cycle's travel (or in place); without them the
   motion's own rhythm sets the cycle's length.
3. Prompt. `generate_motion` with the character, the clip, `start`,
   `segments` (English, "A person ...", the body's speed, posture and
   mood, not the story; each 0.1 to 10 s), `samples` 2 to 4 and
   `looping` for a cycle (one part; with key poses one cycle long, at
   most 3.3 s; without them about two seconds for a walk, the cycle is
   found in it). Several parts may hold key poses anywhere. Read the
   `hint` (an old bridge needs updating); over dense
   keys pass `key_poses` `none`.
4. Choose. `render` with `sample` and `frames` 8 for each sample; pick
   the one that reads best. Floating, sliding or a joint bent wrongly:
   another sample or `seed` rather than repairs.
5. Accept. `accept_motion` with the sample (`in_place` for characters
   a game moves, `speed` for the game's walking speed, `hand_pose` and
   `finger_swing` for the fingers, `rotation_tolerance` higher for fewer
   keys). Read its `notes`: more than ±30 % speed change looks hurried
   or slow, so describe the pace in the prompt and generate again. Only a pose (a start or key pose for the next motion):
   `accept_motion` with `at`.
6. Check. `list_bones` with `bones: ["LeftFoot", "RightFoot"]` and
   `times` across the clip: planted feet keep their place and stand on
   the ground. `render` with `clip` and `frames`, and over the loop
   point for a cycle. `analyze_motion` finds jitter and sliding feet:
   look at each spike with `frames` over a short `start`..`end`.
7. `save` to the file asked for.

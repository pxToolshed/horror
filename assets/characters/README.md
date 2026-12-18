# characters

Character models exported from upstruct (skinned, with animation clips). The dev preview row
(`assets/models/`) does not show them.

- `henry.glb`: Henry, the player character (`src/player/character.rs`). Exported from the upstruct
  project `horror/characters/henry/henry.upstruct` with collision hints "Extras (Bevy)", mipmaps
  and one mesh per bone, all clips. The game plays `Idle` (4.2 s) and `Walk` (0.64 s, authored at
  2.5 m/s); the right-arm clips `Knock`, `PressButton`, `PickUp`, `Insert` and `PullLever` are not
  played yet. Every head and neck part carries `"first_person": "hide"`: most parts are exported as
  skinned meshes next to the skeleton, so a key on the bone alone does not reach them. The model
  faces +Z and stands on the origin; its `eye` camera marker is at 1.685 m, 0.19 m in front of the
  origin (`MODEL_EYE_HEIGHT` and `FIRST_PERSON_BODY_SHIFT`; change them when the marker moves).

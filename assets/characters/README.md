# characters

Character models exported from upstruct (skinned, with animation clips). The dev preview row
(`assets/models/`) does not show them.

- `old_man.glb`: the player character (`src/player/character.rs`). Exported from the upstruct
  project `old-man.upstruct` with collision hints "Extras (Bevy)" and mipmaps. Needs the clips
  `Idle` and `Walk` and the nodes `Head` and `Neck part` (hidden in first person). The model
  faces +Z and stands on the origin; its eyes are at 1.46 m (`MODEL_EYE_HEIGHT`).

---
name: editor-sync
description: Bring the UpStruct skills and the editor's game-key list from pxToolshed/upstruct into this game, check them against the keys the game reads, and report what the editor still has to deliver as issues in upstruct. Use when the user asks to sync or compare game and editor, before work on levels, models or anything through the UpStruct MCP tools, and when the upstruct_keys test fails.
---

# Sync with the UpStruct editor

The editor (pxToolshed/upstruct) is the only source of the `upstruct*` skills and of
`game-keys.json`, the list of keys its properties panel offers. This game keeps copies in
`.claude/skills/` and `tests/upstruct_keys.rs` sorts every key. Nothing here runs on GitHub
Actions; this skill is the whole pipeline.

## 1. Get upstruct's newest `main`

Never touch the user's own upstruct checkout (no checkout, pull, reset or build there); only
fetch and read from `origin/main`.

- On the user's PC: upstruct is at `D:\Programming\Projects\Rust\software\upstruct`. Run
  `git -C <that folder> fetch origin main`, then export the folder without touching the
  working tree: `git -C <that folder> archive origin/main skills | tar -x -C <temp folder>`.
- In the cloud container: add the repository pxToolshed/upstruct to the session if it isn't,
  clone it shallow into a temporary folder and use its `skills/`.

Note the commit (`git rev-parse origin/main`) for the commit message.

## 2. Copy

From upstruct's `skills/` into `.claude/skills/` of this game:

- every skill folder whose name starts with `upstruct` (replace the folder as a whole, so
  removed files go too; skill folders gone from upstruct are removed here as well),
- `game-keys.json`.

Don't copy upstruct's `skills/README.md`. Never edit these copies by hand.

## 3. Check

Run `cargo test --features dev --test upstruct_keys` (with this repository's build rules from
CLAUDE.md). The test tells exactly what is off:

- **The editor offers new keys:** a design decision. Ask the user for each one whether the game
  should read it (implementing it is a feature of its own, with the usual interview) or ignore
  it for now; then add it to `READ` or `IGNORED`. Don't decide for the user.
- **The editor no longer offers a key:** it was renamed or removed in upstruct. Find the change
  there (`git log origin/main -S'"<key>"' -- crates/upstruct-core/src/game_keys.rs`), tell the
  user and adapt the game after their go-ahead.
- **The editor offers an expected key now:** move it from `EXPECTED_FROM_EDITOR` to `READ` and
  close its issue in upstruct (step 4).
- **A listed key no longer appears in `src/`:** the game's reading code changed; fix the list or
  the code.

## 4. Issues for the editor

Every key in `EXPECTED_FROM_EDITOR` needs exactly one open issue in pxToolshed/upstruct titled
``Game key `<key>` for horror``. List the open issues first and only open the missing ones. The
issue says, in English: what the key does in the game, its type, values and default, which node
it belongs on (box marker, point marker, light, part), the file in this game that reads it, and
that once it is in `game_keys.rs` the file `skills/game-keys.json` must be rewritten
(`UPSTRUCT_WRITE_GAME_KEYS=1 cargo test -p upstruct-core game_key_file`). Close the issue of a
key the editor offers now.

The same goes for anything else the game starts to expect from the editor (an export option, a
marker shape, a clip name): if the editor can't deliver it yet, open an issue the same way.

## 5. Report and hand in

Tell the user in German, briefly: which skills changed (one line each), the key decisions you
need from them, and the issues opened or closed. Commit the copied files and any list changes
on a branch with the message `Sync the UpStruct skills and keys from pxToolshed/upstruct@<short
commit>` and open a pull request, as for any other change.

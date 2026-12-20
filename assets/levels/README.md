# levels

`test_level.placements.ron` names the level scene (`test_level.glb`) and any extra models. The
`.glb` is exported from the UpStruct project `test_level.upstruct` (kept in UpStruct's working
folder, not in this repo) with collision hints "Extras (Bevy)", mipmaps and repeating textures.

Every `*.placements.ron` here is a level, and so is every `*.glb` that no placement file names.
Dev builds list them in the level panel (F2) and pick up new files within a few seconds; the
level picked last is loaded at the next start. Without the `dev` feature the game always loads
`test_level.placements.ron`.

## Test level tour

The level exercises every atmosphere feature. The player starts in the yard (`spawn` marker at
z = 10) looking at the building (-Z).

| Area | Where | What to look at |
|---|---|---|
| Yard (zone `Zone outside`, EV 6) | around the spawn | soft daylight (directional `Moon`, shadows), pale procedural sky with clouds, light haze, the same mood as the test grounds so tests are easy to see, ground fog volume drifting in the wind, `debris` particles, `puddle` decal, crates (`box` collision) |
| Corridor (EV 5) | through the door ahead | three fluorescent tube lamps: `Tube steady` (instance override `flicker: false`), `Tube volumetric` (light cone in the haze volume), `Tube flicker` (`fluorescent`); cool grading, vignette; `bullet_hole` decals on the right wall, `dirt` decal on the floor |
| Cellar (EV 4) | left door of the corridor | `Lamp A` flickers `candle` (from the component), `Lamp B` `off_on` (instance override); dust, desaturated grading, strong vignette, film grain key (grain itself is off in `render.ron`); `blood` decal; grate window with real holes (`MASK`) |
| Workshop (EV 4.5) | right door of the corridor | `embers`, `smoke` above the forge and `sparks` at the workbench; `scorch` decal; `pulse` beacon; glass window (`BLEND`); glow samples on the shelf: 200, 3,000 and 20,000 nits |
| Test grounds (EV 6) | behind the spawn (+Z) | movement: 17° ramp with platform, stairs of 15 cm steps, crouch passage 1.4 m high; collision: arch (`mesh`, walk through), trough (`hull`, cannot step in), barrel (`box`, square collider), blue ghost (`none`, walk through); floodlight with shadows |
| Wind and cloth | left of the spawn (x -15 to -9, z 3 to 15) | three identical curtains, from the building outwards: still air (`zone_wind: [0, 0, 0]`), the level wind, and a fan blowing 4 m/s (zone with its own `zone_wind`); a lamp on a cable and a chain hanging from a beam (`spring` bones, the light swings along); a single curtain, a tarp over a crate and a flag on a pole (`wind`, `wind_pin`) |

Not in the level: light probes (no baker yet) and `sky_texture`.

## Henry's bunk

`henrys_koje.glb` is the first room of the game (A1 in the design document), so far a blockout of
plain boxes. It is exported from the UpStruct project `horror/levels/henrys_koje/henrys_koje.upstruct`
on every save there. Pick it in the level panel (F2).

North is -Z, the origin is the middle of the floor. The room is 4 x 5 m and 2.6 m high with a
1.2 x 2.2 m door opening in the east wall; behind it is a closed 2 m stub of the corridor. Bed, dock,
locker and shelf stand where the floor plan has them. The player starts near the door looking at
the bed, MOP next to the bed.

## Day 1

`tag1.glb` joins every room day 1 needs into one blockout level: A1 bunk, A2 corridor, A3 mess,
A4 workshop, A5 control room, B1 pump room and B2 tank room, in the sizes of the design document.
A1 is the same as in `henrys_koje.glb`, which stays a level of its own. B1 and B2 lie 1.5 m lower, at
the end of a ramp behind the workshop. Dark door panels mark ways that stay closed on day 1, the
blue one leads to C1. It is exported from the UpStruct project `horror/levels/tag1/tag1.upstruct` on
every save there.

## Sky maps

`skies/` holds sky maps exported from UpStruct sky projects (`.ktx2` cube maps, with
`<name>.depth.ktx2` next to them). A level uses one through a node with
`"sky_texture": "skies/<name>.ktx2"` (relative to the level's `.glb`) and
`"sky_texture_filter"` (`"smooth"` or `"pixel"`, as exported); `"sky_texture_brightness"`
multiplies the painted colours (1 = as painted). The map lies over the procedural sky, and
the distance fog covers it by the distances in the depth file, scaled by
`sky.map_fog_distance_scale` in `render.ron` (see `src/atmosphere/sky.rs`).

`skies/calibration.ktx2` is UpStruct's calibration sky (`examples/skies/calibration.upstruct`,
128 px, `pixel`): N, E, S and W on the horizon at −Z, +X, +Z and −X, a cap with an arrow to −Z
above, a plate below. Point a test level at it to check the cube face convention.

To try skies without touching a level, open the level panel (F2) in a dev build: its sky
section lists every map in `skies/` (new exports show up within a second) and lays the one
picked over the sky instead of the level's, with the filter chosen there. The choice is not
saved.

## Physics props

A node with `"dynamic": true` in its extras (optional `"mass"` in kg, default 5) becomes a loose
prop: its own dynamic rigid body that the player pushes by walking into it, grabs with E (carried
up to `carry_mass_limit`, dragged above it) and throws with a left click. Give the prop `hull` or
`box` collision on its node or its parts; `mesh` inside a prop becomes a hull, and a prop
without any collision hint gets one hull around all its meshes. Tuning values live in
`assets/settings/interaction.ron` (F11 → Interaction in dev builds).

### Drawers

A node with `"drawer": <metres>` in its extras is a drawer (`src/drawers.rs`): E grabs it, looking
around or walking pulls it out and pushes it in, E lets go. It slides along its own local +Z by at
most that many metres and stops there; it can never be taken out, tilted or jammed. Use
`"drawer_open": <metres>` when it is modelled partly open. Build the drawer as a group (front, floor,
sides, back, each with `box` collision) and leave a real hole in the furniture, whose collision is
`mesh`. Things lying in a drawer are ordinary props next to it in the scene tree, not children; they
ride along. How it follows the hand: `drawer_*` in `assets/settings/interaction.ron`.

## Buttons, levers and signals

Buttons and levers send **signals** on named **channels**; lamps and zones that **listen** to a
channel react (`src/signals/`). They only share the channel's name, so one lever can switch
every lamp of a cellar, and game code can send on the same channel (a power cut) or react to it.
A pulse (a button) toggles what listens, a state (a lever) sets it.

A node with `"trigger": "<channel>"` is a button or lever: its own kinematic body (give it `box`
or `hull` collision, else it gets a hull around its meshes). E uses it when the player looks at
it; the dot in the middle of the screen grows like over a prop.

| Key | On | Values |
| --- | --- | --- |
| `trigger` | button / lever node | the channel it sends on |
| `trigger_kind` | button / lever node | `button` (default): sends a pulse, moves in along its local -Z and back; `lever`: sends on/off, swings 70° about its local X axis around its origin (put the origin at the hinge; "on" lies further around +X) |
| `trigger_on` | lever node | modelled in its on position (default `false`) |
| `trigger_once` | button / lever node | works only the first time (default `false`) |
| `trigger_delay` | button / lever node | seconds between use and signal (default 0) |
| `listen` | light node, lamp instance or any ancestor; zone volume | the channel it reacts to |
| `light_on` | like `listen` | lamp or zone lights on when the level starts (default `true`) |
| `light_transition` | like `listen` (lights) | `instant` (default), `glow` (a bulb: up quickly, fades out slowly), `fluorescent` (a tube: stutters on, goes out at once) |
| `ambient_brightness_off` | zone volume with `ambient_brightness` and `listen` | the zone's ambient brightness while its lights are off, blended like a zone change |

Put `listen` on the lamp instance so its glowing parts go dark with the light (like `flicker`).
Never bake a switchable lamp (`bake`), or its light stays in the room when it is off. Make the
start states agree: a lever modelled on, lamps on, zone lit.

## NPCs

A point marker's `spawn` key names the NPC that starts there (`src/npc/`); the NPC stands on the
marker's floor point and looks along the marker's -Z:

- `"spawn": "enemy"`: a stalker. It follows the player at a distance, backs away when the player
  comes too close and sidesteps props thrown at it. Tuning values: `assets/settings/stalker.ron`.
- `"spawn": "companion"`: MOP (`assets/characters/mop.glb`), a friendly robot that
  follows the player a little behind and to the right, catches up when it falls behind and is
  put back behind the player when it gets lost out of sight. It does not collide with the
  player. Tuning values: `assets/settings/companion.ron`.

NPCs move on a navmesh that is built from the level's static colliders when the level loads, so
a level needs nothing else for them. F5 in dev builds edits the tuning values and spawns NPCs
without a marker.

A level can hold many NPCs: far from the player they cost little. Up to 25 m everything runs;
farther away an NPC decides only 4 times a second and its animation pauses; beyond 50 m it
sleeps, frozen where it is, until the player comes back. Models fade out from about 55 m to
60 m. Each kind sets these distances in its settings file (`detail`); MOP never sleeps. Only
a few NPCs light up the scene with their own lights at once (the quality preset sets how many:
MOP first, then the nearest in view); the others still glow.


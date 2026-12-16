# horror

Langsames First-Person-Horrorspiel mit Bevy 0.20. Der Nutzer schreibt Deutsch; Code-Kommentare
auf Deutsch, Bezeichner auf Englisch.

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

## Befehle

- `cargo run --features dev`: Entwicklung (dynamisches Linken, Asset-Hot-Reload, Debug-Tools; F1 = Kollisionsformen, F3 = Stats-Overlay, F12 = Screenshot)
- In game: V toggles between first-person and isometric view (prototype, `player/view.rs`)
- `cargo run`: ohne Dev-Features
- `cargo clippy` / `cargo test`

## Struktur

- `main.rs` fügt nur `DefaultPlugins` und `horror::GamePlugin` hinzu. Keine Logik hier.
- `lib.rs` bündelt alle Feature-Plugins in `GamePlugin`. Tests bauen eine `App` mit
  `MinimalPlugins` und dem Plugin, das sie testen.
- Ein Feature = ein Modul mit `pub(super) fn plugin(app: &mut App)`. `impl Plugin` nur, wenn
  Konfiguration oder Lifecycle-Hooks nötig sind.
- Größere Features werden zum Ordner (`player/mod.rs` + Untermodule je Zuständigkeit).
- `third_party/` registriert externe Crates (Avian, Tnua-Avian-Backend, Enhanced Input) an einer
  Stelle. Ausnahme: generische Plugins, die an einen Feature-Typ gebunden sind
  (z. B. `TnuaControllerPlugin::<ControlScheme>` im Player-Modul).
- `dev_tools/` nur hinter `#[cfg(feature = "dev")]`. Neue Overlay-Werte in `dev_tools/stats_overlay.rs`.
- Feature-Module importieren möglichst nicht voneinander. Gemeinsames gehört in eigene, neutrale Module.

## Konventionen

- Eingaben nur über bevy_enhanced_input-Aktionen (`player/input.rs`), nie Tasten direkt in
  Spiellogik abfragen (Ausnahme: Debug-Tools, Cursor-Fang).
- Kleine Komponenten, `#[require(...)]` statt Bundles. Spielrelevante Komponenten mit
  `#[derive(Reflect)]` + `#[reflect(Component)]`, damit sie über BRP/MCP sichtbar sind.
- Physik: Avian 3D; Spielfigur ist ein dynamischer Körper, gesteuert von Tnua (schwebender Controller).
- Einheiten: Meter, Sekunden, Radiant. Y ist oben, vorne ist -Z.
- Konstanten für Tuning-Werte oben im Modul.
- Assets in `assets/`; Modelle aus dem Projekt upstruct landen in `assets/models/`. Wo sie stehen,
  bestimmt `assets/levels/*.placements.ron` (Daten statt Code). Kollision baut
  `models/collision.rs`: pro Knoten aus den upstruct-`extras` (`mesh`/`hull`/`box`, Export-Modus
  „Extras (Bevy)“), sonst für das ganze Modell laut Platzierungsdatei (Standard: exakt).

## Skills

`.claude/skills/` enthält Bevy-Referenz-Skills aus nolantait/bevy-starter (MIT). Sie sind für
Bevy 0.19 geschrieben; bei Abweichungen gilt die Quelle in `~/.cargo/registry`.

## Laufendes Spiel (MCP)

Mit `--features dev` läuft ein BRP-Server auf Port 15702 (`dev_tools/remote.rs`). Der MCP-Server
`brp` (`.mcp.json`, Binary `bevy_brp_mcp` via `cargo install bevy_brp_mcp --locked`) kann das Spiel
starten, Entities abfragen, Werte ändern, Eingaben senden und Screenshots machen.

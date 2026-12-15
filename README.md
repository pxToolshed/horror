# horror

Langsames First-Person-Horrorspiel mit [Bevy](https://bevy.org) 0.20. Die 3D-Assets entstehen im Projekt *upstruct*.

## Starten

```sh
cargo run --features dev   # Entwicklung: schnelleres Kompilieren, Asset-Hot-Reload, Debug-Tools
cargo run                  # ohne Dev-Features
```

## Steuerung

| Taste | Aktion |
| --- | --- |
| Linksklick | Maus fangen |
| Escape | Maus freigeben |
| WASD / linker Stick | Gehen |
| Maus | Umschauen |
| Strg links / C | Ducken |
| F1 (nur `dev`) | Kollisionsformen anzeigen |
| F3 (nur `dev`) | Stats-Overlay ein/aus |
| F12 (nur `dev`) | Screenshot nach `screenshots/` |

## Struktur

- `src/main.rs`: nur `DefaultPlugins` + `GamePlugin`
- `src/lib.rs`: `GamePlugin` bündelt die Feature-Plugins
- `src/third_party/`: Avian, Tnua-Backend, Enhanced Input
- `src/player/`: Spielfigur (`input`, `movement`, `camera`)
- `src/level.rs`: Testraum (Rampe, Treppe, niedriger Durchgang)
- `src/models/`: Modelle aus upstruct: Platzierung, Kollision, Vorschau neuer Modelle (Dev-Build)
- `src/dev_tools/`: Debug-Hilfen (Kollisionsformen, Stats-Overlay), nur mit `--features dev`

Details zu den Konventionen stehen in `CLAUDE.md`.

## Modelle platzieren

1. Modell aus upstruct nach `assets/models/` exportieren. Im Dev-Build erscheint es sofort in einer Vorschau-Reihe.
2. In `assets/levels/test_room.placements.ron` eintragen (Position in Metern, Drehung in Grad, Größe, Kollision).
   Beim Speichern wird das Level im Dev-Build neu aufgebaut.
3. Kollision: `Mesh` (exakt, Standard), `Hull` (vereinfacht), `None` (keine).

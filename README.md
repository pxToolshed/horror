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

## Struktur

- `src/main.rs`: nur `DefaultPlugins` + `GamePlugin`
- `src/lib.rs`: `GamePlugin` bündelt die Feature-Plugins
- `src/third_party/`: Avian, Tnua-Backend, Enhanced Input
- `src/player/`: Spielfigur (`input`, `movement`, `camera`)
- `src/level.rs`: Testraum (Rampe, Treppe, niedriger Durchgang)
- `src/models.rs`: lädt alle Modelle aus `assets/models/`
- `src/dev_tools.rs`: Debug-Hilfen, nur mit `--features dev`

Details zu den Konventionen stehen in `CLAUDE.md`.

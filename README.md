# horror

Ein Horror-Spiel mit [Bevy](https://bevy.org) (0.20). Die 3D-Assets entstehen im Projekt *upstruct*.

## Starten

```sh
cargo run
```

Schnellere Kompilierung während der Entwicklung (dynamisches Linken von Bevy):

```sh
cargo run --features dev
```

## Struktur

- `src/` – Spielcode
- `assets/` – Modelle, Texturen, Sounds (von Bevy relativ zu diesem Ordner geladen)

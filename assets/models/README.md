# models

Jede `.glb`/`.gltf`-Datei in diesem Ordner wird beim Start automatisch geladen
(erste Szene der Datei) und nebeneinander bei z = -2 aufgestellt.

Mit `cargo run --features dev` ist Hot Reload aktiv: Wird eine Datei hier
überschrieben (z. B. neuer Export aus upstruct), aktualisiert sich das Modell
in der laufenden App. Neue Dateien erscheinen nach einem Neustart.

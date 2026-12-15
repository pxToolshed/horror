//! Bevy Remote Protocol (BRP) auf Port 15702: Schnittstelle für den MCP-Server
//! `bevy_brp_mcp`, über den Claude das laufende Spiel abfragen, Werte ändern,
//! Screenshots machen und Eingaben schicken kann. Nur im Dev-Build.

use bevy::prelude::*;
use bevy_brp_extras::BrpExtrasPlugin;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(BrpExtrasPlugin);
}

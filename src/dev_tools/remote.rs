//! Bevy Remote Protocol (BRP) on port 15702: the interface for the MCP server
//! `bevy_brp_mcp`, through which Claude can query the running game, change values,
//! take screenshots and send input. Dev builds only.

use bevy::prelude::*;
use bevy_brp_extras::BrpExtrasPlugin;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(BrpExtrasPlugin);
}

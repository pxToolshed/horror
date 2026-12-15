use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_tnua_avian3d::prelude::*;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        PhysicsPlugins::default(),
        // Verbindet Tnua mit Avian. Der Controller selbst wird im Player-Modul registriert,
        // weil er an dessen Steuerungsschema gebunden ist.
        TnuaAvian3dPlugin::new(FixedUpdate),
    ));
}

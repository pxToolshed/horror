use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_tnua_avian3d::prelude::*;

pub(super) fn plugin(app: &mut App) {
    app.add_plugins((
        PhysicsPlugins::default(),
        // Connects Tnua to Avian. The controller itself is registered in the player module
        // because it is tied to its control scheme.
        TnuaAvian3dPlugin::new(FixedUpdate),
    ));
}

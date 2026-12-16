//! Render scale: the 3D scene renders into a smaller image that a 2D camera stretches over the
//! window. All effects (SSAO, fog, bloom, grain) get cheaper with it; text and UI stay sharp.
//!
//! At `render_scale: 1.0` (the default) nothing of this exists and the 3D camera draws
//! straight into the window. Upscaling uses the default pixel-art sampler, so 50 % gives clean
//! 2×2 pixels while 75 % gives slightly uneven ones.

use bevy::camera::{CameraUpdateSystems, ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::window::{PrimaryWindow, WindowRef};

use super::RenderSettings;

/// Draws the scaled image on top of everything else rendered into the window.
const DISPLAY_CAMERA_ORDER: isize = 10;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, update_render_scale.before(CameraUpdateSystems));
}

/// On a 3D camera that renders into a scaled image instead of the window.
#[derive(Component, Debug)]
pub struct ScaledOutput {
    pub image: Handle<Image>,
    /// The 2D camera and the UI node that show the image.
    display: [Entity; 2],
}

fn update_render_scale(
    mut commands: Commands,
    settings: Res<RenderSettings>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<
        (
            Entity,
            &RenderTarget,
            Option<&ScaledOutput>,
            Option<&mut Projection>,
        ),
        With<Camera3d>,
    >,
) {
    let scale = settings.render_scale.clamp(0.5, 1.0);
    let Ok(window) = windows.single() else {
        return;
    };
    let size = (window.physical_size().as_vec2() * scale)
        .round()
        .as_uvec2()
        .max(UVec2::ONE);

    for (entity, target, scaled, projection) in &mut cameras {
        match scaled {
            Some(scaled) if scale >= 0.999 => {
                // Back to drawing straight into the window.
                for display in scaled.display {
                    commands.entity(display).despawn();
                }
                commands
                    .entity(entity)
                    .insert(RenderTarget::Window(WindowRef::Primary))
                    .remove::<ScaledOutput>();
                // Bevy only recomputes the camera's target size on window, image or
                // projection changes, not when the target itself is swapped.
                if let Some(mut projection) = projection {
                    projection.set_changed();
                }
            }
            Some(scaled) => {
                let Some(image) = images.get(&scaled.image) else {
                    continue;
                };
                if image.size() != size {
                    // `get_mut` marks the image as changed so the GPU texture is recreated.
                    if let Some(mut image) = images.get_mut(&scaled.image) {
                        image.resize(Extent3d {
                            width: size.x,
                            height: size.y,
                            ..default()
                        });
                    }
                }
            }
            None if scale < 0.999 => {
                // Only cameras that draw into the main window; render-to-texture cameras of
                // other features stay untouched.
                if !matches!(target, RenderTarget::Window(WindowRef::Primary)) {
                    continue;
                }
                let image = images.add(Image::new_target_texture(
                    size.x,
                    size.y,
                    TextureFormat::Rgba8UnormSrgb,
                    None,
                ));
                let display_camera = commands
                    .spawn((
                        Name::new("Render scale display"),
                        Camera2d,
                        Camera {
                            order: DISPLAY_CAMERA_ORDER,
                            clear_color: ClearColorConfig::Custom(Color::BLACK),
                            ..default()
                        },
                    ))
                    .id();
                let display_node = commands
                    .spawn((
                        Name::new("Render scale image"),
                        Node {
                            position_type: PositionType::Absolute,
                            width: percent(100),
                            height: percent(100),
                            ..default()
                        },
                        ImageNode::new(image.clone()),
                        // Behind every other UI element.
                        GlobalZIndex(i32::MIN),
                        UiTargetCamera(display_camera),
                    ))
                    .id();
                commands.entity(entity).insert((
                    RenderTarget::Image(ImageRenderTarget {
                        handle: image.clone(),
                        scale_factor: 1.0,
                    }),
                    ScaledOutput {
                        image,
                        display: [display_camera, display_node],
                    },
                ));
            }
            None => {}
        }
    }
}

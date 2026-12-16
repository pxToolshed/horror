//! Render-Einstellungen aus `assets/settings/render.ron`.
//!
//! Format (RON), alle Felder optional (Standard = Werte unten in `Default`):
//! ```ron
//! (
//!     tonemapping: TonyMcMapface,   // TonyMcMapface | AgX | AcesFitted | KhronosPbrNeutral | BlenderFilmic
//!     anti_aliasing: Smaa(High),    // Smaa(Low | Medium | High | Ultra) | Msaa4 | Off
//!     deband: true,
//!     exposure: (
//!         default_ev100: 9.7,       // höher = dunkleres Bild
//!         adapt_to_brighter_secs: 1.5,
//!         adapt_to_darker_secs: 4.0,
//!     ),
//! )
//! ```
//!
//! Ablauf: Die Datei wird als Asset geladen; bei jedem Laden oder Ändern wird ihr Inhalt in die
//! Ressource [`RenderSettings`] kopiert. Systeme lesen nur die Ressource. Dadurch können
//! Dev-Werkzeuge (Vergleichstasten, Inspector) die Werte zur Laufzeit überschreiben, bis die
//! Datei das nächste Mal gespeichert wird.

use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;
use serde::Deserialize;
use thiserror::Error;

const SETTINGS_FILE: &str = "settings/render.ron";

pub(super) fn plugin(app: &mut App) {
    app.init_asset::<RenderSettings>()
        .init_asset_loader::<RenderSettingsLoader>()
        .init_resource::<RenderSettings>()
        .add_systems(Startup, load_settings)
        .add_systems(Update, (copy_settings_from_file, apply_to_cameras).chain());
}

/// Wie die Bildpipeline aufgebaut ist. Gilt für alle 3D-Kameras.
#[derive(Asset, Resource, Reflect, Debug, Clone, PartialEq, Deserialize)]
#[reflect(Resource)]
#[serde(default, deny_unknown_fields)]
pub struct RenderSettings {
    pub tonemapping: ToneMapper,
    pub anti_aliasing: AntiAliasing,
    /// Feines Rauschen gegen Farbstufen in dunklen Verläufen (Nebel, Lichtkegel).
    pub deband: bool,
    pub exposure: ExposureSettings,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            tonemapping: ToneMapper::TonyMcMapface,
            anti_aliasing: AntiAliasing::Smaa(SmaaQuality::High),
            deband: true,
            exposure: ExposureSettings::default(),
        }
    }
}

/// Belichtung außerhalb von Zonen und wie schnell sie sich beim Zonenwechsel anpasst.
#[derive(Reflect, Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExposureSettings {
    /// Belichtung (EV100) außerhalb jeder [`ExposureZone`](super::ExposureZone).
    /// Höher = dunkleres Bild. Richtwerte: 7 Innenraum, 9,7 Blender-Standard, 12 bewölkt,
    /// 15 Sonne.
    pub default_ev100: f32,
    /// Zeit (s), bis die Anpassung an eine hellere Umgebung (höherer EV-Wert) weitgehend
    /// abgeschlossen ist. Bis dahin wirkt das Bild überstrahlt, wie beim Schritt ins Freie.
    pub adapt_to_brighter_secs: f32,
    /// Zeit (s) für die Anpassung an eine dunklere Umgebung. Augen gewöhnen sich langsamer an
    /// Dunkelheit; bis dahin wirkt der neue Raum dunkler, als er ist.
    pub adapt_to_darker_secs: f32,
}

impl Default for ExposureSettings {
    fn default() -> Self {
        Self {
            default_ev100: Exposure::EV100_BLENDER,
            adapt_to_brighter_secs: 1.5,
            adapt_to_darker_secs: 4.0,
        }
    }
}

/// Auswahl der Tonemapper, die für den Look in Frage kommen (siehe Interview M1).
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum ToneMapper {
    #[default]
    TonyMcMapface,
    AgX,
    AcesFitted,
    KhronosPbrNeutral,
    BlenderFilmic,
}

impl ToneMapper {
    #[cfg(any(feature = "dev", test))]
    pub const ALL: [Self; 5] = [
        Self::TonyMcMapface,
        Self::AgX,
        Self::AcesFitted,
        Self::KhronosPbrNeutral,
        Self::BlenderFilmic,
    ];

    pub fn to_bevy(self) -> Tonemapping {
        match self {
            Self::TonyMcMapface => Tonemapping::TonyMcMapface,
            Self::AgX => Tonemapping::AgX,
            Self::AcesFitted => Tonemapping::AcesFitted,
            Self::KhronosPbrNeutral => Tonemapping::KhronosPbrNeutral,
            Self::BlenderFilmic => Tonemapping::BlenderFilmic,
        }
    }

    /// Der nächste Eintrag in [`Self::ALL`] (zum Durchschalten).
    #[cfg(any(feature = "dev", test))]
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

/// Kantenglättung. SMAA verträgt sich mit SSAO (kommt in M5), MSAA nicht.
#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum AntiAliasing {
    Smaa(SmaaQuality),
    /// Glättet nur Geometriekanten, Texturen bleiben pixelgenau. Schließt SSAO aus.
    Msaa4,
    Off,
}

#[derive(Reflect, Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum SmaaQuality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

impl SmaaQuality {
    fn to_bevy(self) -> SmaaPreset {
        match self {
            Self::Low => SmaaPreset::Low,
            Self::Medium => SmaaPreset::Medium,
            Self::High => SmaaPreset::High,
            Self::Ultra => SmaaPreset::Ultra,
        }
    }
}

/// Handle auf die Einstellungsdatei, damit sie geladen bleibt und Änderungen erkannt werden.
#[derive(Resource)]
struct SettingsFile(Handle<RenderSettings>);

fn load_settings(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(SettingsFile(asset_server.load(SETTINGS_FILE)));
}

fn copy_settings_from_file(
    mut events: MessageReader<AssetEvent<RenderSettings>>,
    file: Res<SettingsFile>,
    files: Res<Assets<RenderSettings>>,
    mut settings: ResMut<RenderSettings>,
) {
    let changed = events
        .read()
        .any(|e| e.is_loaded_with_dependencies(&file.0) || e.is_modified(&file.0));
    if !changed {
        return;
    }
    if let Some(loaded) = files.get(&file.0) {
        // `set_if_neq`, damit Kameras nur bei echten Änderungen neu konfiguriert werden.
        if settings.set_if_neq(loaded.clone()) {
            info!("{SETTINGS_FILE}: Render-Einstellungen übernommen");
        }
    }
}

/// Konfiguriert neue Kameras und alle Kameras, sobald sich die Einstellungen ändern.
fn apply_to_cameras(
    mut commands: Commands,
    settings: Res<RenderSettings>,
    cameras: Query<(Entity, Ref<Camera3d>)>,
) {
    for (entity, camera) in &cameras {
        if !settings.is_changed() && !camera.is_added() {
            continue;
        }
        let mut camera = commands.entity(entity);
        camera.insert((
            Hdr,
            settings.tonemapping.to_bevy(),
            if settings.deband {
                DebandDither::Enabled
            } else {
                DebandDither::Disabled
            },
        ));
        match settings.anti_aliasing {
            AntiAliasing::Smaa(quality) => {
                camera.insert((
                    Msaa::Off,
                    Smaa {
                        preset: quality.to_bevy(),
                    },
                ));
            }
            AntiAliasing::Msaa4 => {
                camera.insert(Msaa::Sample4).remove::<Smaa>();
            }
            AntiAliasing::Off => {
                camera.insert(Msaa::Off).remove::<Smaa>();
            }
        }
    }
}

#[derive(Default, TypePath)]
struct RenderSettingsLoader;

#[derive(Debug, Error)]
enum RenderSettingsLoaderError {
    #[error("Datei konnte nicht gelesen werden: {0}")]
    Io(#[from] std::io::Error),
    #[error("Fehler in der Render-Einstellungsdatei: {0}")]
    Ron(#[from] ron::error::SpannedError),
}

impl AssetLoader for RenderSettingsLoader {
    type Asset = RenderSettings;
    type Settings = ();
    type Error = RenderSettingsLoaderError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(ron::de::from_bytes(&bytes)?)
    }

    fn extensions(&self) -> &[&str] {
        &["render.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let settings: RenderSettings = ron::from_str("()").unwrap();
        assert_eq!(settings, RenderSettings::default());
    }

    #[test]
    fn shipped_file_parses() {
        let text = std::fs::read_to_string("assets/settings/render.ron").unwrap();
        let settings: RenderSettings = ron::from_str(&text).unwrap();
        assert_eq!(
            settings.anti_aliasing,
            AntiAliasing::Smaa(SmaaQuality::High)
        );
    }

    #[test]
    fn unknown_fields_are_rejected() {
        assert!(ron::from_str::<RenderSettings>("(tonemaping: AgX)").is_err());
    }

    #[test]
    fn tonemapper_cycles_through_all() {
        let mut t = ToneMapper::TonyMcMapface;
        for _ in 0..ToneMapper::ALL.len() {
            t = t.next();
        }
        assert_eq!(t, ToneMapper::TonyMcMapface);
    }
}

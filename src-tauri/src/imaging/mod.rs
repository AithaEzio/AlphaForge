//! Lossless image decoding, SIMD resizing, edge refinement, framing, defringing, and export.

pub mod cleanup;
pub mod defringe;
pub mod edge_brushes;
pub mod encode;
pub mod guided_filter;
pub mod history;
pub mod oklab;
pub mod psd;
pub mod refine;
pub mod selection;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    #[default]
    Png,
    Webp,
    Jpg,
    Psd,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Webp => "webp",
            ExportFormat::Jpg => "jpg",
            ExportFormat::Psd => "psd",
        }
    }

    pub fn supports_alpha(self) -> bool {
        !matches!(self, ExportFormat::Jpg)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PngCompression {
    #[default]
    Fast,
    Smallest,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AspectMode {
    #[default]
    Stretch,
    Letterbox,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundKind {
    #[default]
    Transparent,
    Solid,
    Blur,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MarginUnit {
    #[default]
    Px,
    Percent,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefinementSettings {
    #[serde(default = "default_true")]
    pub defringe_enabled: bool,
    #[serde(default = "default_defringe_strength")]
    pub defringe_strength: f32, // 0.0..=1.0
    #[serde(default = "default_halo_killer")]
    pub halo_killer: f32, // 0.0..=1.0 outer-ring spill suppression
    #[serde(default)]
    pub smart_choke: f32, // 0.0..=1.0 color-aware edge choke
    #[serde(default = "default_clean_haze")]
    pub clean_haze: f32, // 0.0..=0.20 alpha noise floor (default 3%)
    #[serde(default = "default_remove_islands")]
    pub remove_islands: f32, // 0.0..=5.0 % area CCL despeckle (default 0.3%)
    #[serde(default = "default_true")]
    pub guided_upsample: bool,
    #[serde(default)]
    pub shift_edge: f32, // -5.0..=5.0 px
    #[serde(default)]
    pub feather: f32, // 0.0..=10.0 px
    #[serde(default)]
    pub smooth: u32, // 0..=5
    #[serde(default)]
    pub contrast: f32, // -0.5..=1.0 (0 = neutral, >0 crisp cel-cut)
    #[serde(default)]
    pub aspect_mode: AspectMode,
}

fn default_true() -> bool {
    true
}
fn default_defringe_strength() -> f32 {
    0.85
}
fn default_halo_killer() -> f32 {
    0.35
}
fn default_clean_haze() -> f32 {
    0.03
}
fn default_remove_islands() -> f32 {
    0.3
}

impl Default for RefinementSettings {
    fn default() -> Self {
        Self {
            defringe_enabled: true,
            defringe_strength: 0.85,
            halo_killer: 0.35,
            smart_choke: 0.0,
            clean_haze: 0.03,
            remove_islands: 0.3,
            guided_upsample: true,
            shift_edge: 0.0,
            feather: 0.0,
            smooth: 0,
            contrast: 0.0,
            aspect_mode: AspectMode::Stretch,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FramingSettings {
    #[serde(default)]
    pub auto_crop: bool,
    #[serde(default)]
    pub margin: f32,
    #[serde(default)]
    pub margin_unit: MarginUnit,
    #[serde(default)]
    pub background: BackgroundKind,
    #[serde(default = "default_bg_color")]
    pub background_color: String, // "#ffffff"
    #[serde(default = "default_blur_radius")]
    pub blur_radius: u32, // 1..=60
    #[serde(default)]
    pub outline_width: u32, // 0 = off, 1..=32 px
    #[serde(default = "default_bg_color")]
    pub outline_color: String,
}

fn default_bg_color() -> String {
    "#ffffff".into()
}
fn default_blur_radius() -> u32 {
    16
}

impl Default for FramingSettings {
    fn default() -> Self {
        Self {
            auto_crop: false,
            margin: 0.0,
            margin_unit: MarginUnit::Px,
            background: BackgroundKind::Transparent,
            background_color: "#ffffff".into(),
            blur_radius: 16,
            outline_width: 0,
            outline_color: "#ffffff".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettings {
    #[serde(default)]
    pub format: ExportFormat,
    #[serde(default)]
    pub png_compression: PngCompression,
    #[serde(default = "default_jpg_quality")]
    pub jpg_quality: u8,
    #[serde(default)]
    pub also_save_mask: bool,
    #[serde(default = "default_suffix")]
    pub naming_template: String,
    #[serde(default = "default_meta_suffix")]
    pub metadata_only_template: String,
    #[serde(default = "default_true")]
    pub keep_color_profile: bool,
    #[serde(default)]
    pub strip_metadata: bool,
    #[serde(default)]
    pub output_dir: String, // empty = save beside source
    #[serde(default = "default_true")]
    pub mirror_subfolders: bool,
    #[serde(default)]
    pub allow_overwrite: bool,
}

fn default_jpg_quality() -> u8 {
    95
}
fn default_suffix() -> String {
    "{name}_alpha".into()
}
fn default_meta_suffix() -> String {
    "{name}_clean".into()
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            format: ExportFormat::Png,
            png_compression: PngCompression::Fast,
            jpg_quality: 95,
            also_save_mask: false,
            naming_template: "{name}_alpha".into(),
            metadata_only_template: "{name}_clean".into(),
            keep_color_profile: true,
            strip_metadata: false,
            output_dir: String::new(),
            mirror_subfolders: true,
            allow_overwrite: false,
        }
    }
}

/// Decoded native-resolution image stored in Rust memory (RGB8 + optional source alpha).
#[derive(Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

pub fn decode_image_bytes(bytes: &[u8]) -> Result<DecodedImage, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("Could not decode image (supported: PNG, JPG, WebP): {e}"))?;
    let rgb_img = img.to_rgb8();
    let (width, height) = rgb_img.dimensions();
    if width == 0 || height == 0 {
        return Err("Image has zero dimensions.".into());
    }
    Ok(DecodedImage {
        width,
        height,
        rgb: rgb_img.into_raw(),
    })
}

pub fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(255);
        [r, g, b]
    } else if clean.len() == 3 {
        let r = u8::from_str_radix(&clean[0..1], 16).unwrap_or(15) * 17;
        let g = u8::from_str_radix(&clean[1..2], 16).unwrap_or(15) * 17;
        let b = u8::from_str_radix(&clean[2..3], 16).unwrap_or(15) * 17;
        [r, g, b]
    } else {
        [255, 255, 255]
    }
}

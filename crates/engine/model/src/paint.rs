use crate::{
    ImageFit, ImageRef, ImageStyle, Insets, NativeAsset, NineSliceSource, Rect, RichText, TextRun,
    Typography, VectorGraphic,
};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, sync::Arc, time::Duration};

/// A fixed-size, decorative display list baked with the resource pack.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticLayerRef {
    /// Unique `namespace:name` used to register and place the layer.
    pub name: Cow<'static, str>,
    /// Original drawing width in logical pixels.
    pub width: u16,
    /// Original drawing height in logical pixels.
    pub height: u16,
}
impl StaticLayerRef {
    /// Reference a layer by a static name without allocating.
    pub const fn new(name: &'static str, width: u16, height: u16) -> Self {
        Self {
            name: Cow::Borrowed(name),
            width,
            height,
        }
    }

    /// Reference a layer with a dynamically constructed name.
    pub fn owned(name: impl Into<String>, width: u16, height: u16) -> Self {
        Self {
            name: Cow::Owned(name.into()),
            width,
            height,
        }
    }

    /// Check the namespace and logical size before running a layer factory.
    ///
    /// # Errors
    ///
    /// Rejects names without exactly one namespace separator, blank name components and
    /// dimensions outside 1 to 4,096 pixels.
    pub fn validate(&self) -> Result<(), crate::EngineError> {
        let valid_name = self.name.split_once(':').is_some_and(|(namespace, key)| {
            !namespace.trim().is_empty() && !key.trim().is_empty() && !key.contains(':')
        });
        if !valid_name || !(1..=4096).contains(&self.width) || !(1..=4096).contains(&self.height) {
            return Err(crate::EngineError::Field(format!(
                "static layer '{}' requires a namespace:name and dimensions in 1..=4096, got {}x{}",
                self.name, self.width, self.height
            )));
        }
        Ok(())
    }
}

/// Source bitmap and sampling arrangement for [`Paint::Image`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageSource {
    /// Live Minecraft object.
    Native {
        /// Object supplied by the client.
        asset: NativeAsset,
        /// Author-provided artwork for unsupported geometry.
        fallback: Option<crate::ImageFallback>,
    },
    /// Shared vector artwork.
    Vector(Arc<VectorGraphic>),
    /// A single registered bitmap.
    Static(ImageRef),
    /// A sprite identified by its resource name.
    Sprite(String),
    /// A resizable bitmap with preserved corner regions.
    NineSlice {
        /// Sprite or registered bitmap to divide into nine regions.
        source: NineSliceSource,
        /// Insets defining the corner and edge regions.
        border: Insets,
    },
    /// A uniformly divided sheet played in row-major order.
    Animated {
        /// Bitmap containing every frame.
        sheet: ImageRef,
        /// Number of frame columns.
        cols: u16,
        /// Number of frame rows.
        rows: u16,
        /// Playback rate in frames per second.
        fps: u16,
    },
}

impl ImageSource {
    /// Source pixels occupied by each frame of an animated sheet, in row-major order.
    pub fn frames(&self) -> Option<impl ExactSizeIterator<Item = Rect> + use<>> {
        let Self::Animated {
            sheet, cols, rows, ..
        } = self
        else {
            return None;
        };
        if *cols == 0 || *rows == 0 || sheet.width % cols != 0 || sheet.height % rows != 0 {
            return None;
        }
        let width = i32::from(sheet.width / cols);
        let height = i32::from(sheet.height / rows);
        if width == 0 || height == 0 {
            return None;
        }
        let columns = i32::from(*cols);
        let count = i32::from(*rows).checked_mul(columns)?;
        Some((0..count).map(move |frame| {
            Rect::new(
                frame % columns * width,
                frame / columns * height,
                width,
                height,
            )
        }))
    }
}

/// Content to draw in a node or [`Draw`] rectangle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paint {
    /// Place a precomputed decorative display list.
    StaticLayer(StaticLayerRef),
    /// Lay out a sequence of styled runs and inline assets.
    Text(RichText),
    /// Draw a bitmap, sprite or animation.
    Image {
        /// Source pixels and frame arrangement.
        source: ImageSource,
        /// Source crop and RGB tint.
        style: ImageStyle,
        /// How the source fills the destination rectangle.
        fit: ImageFit,
    },
    /// Draw a shared sequence of vector commands.
    Vector {
        /// Paths and their fill or stroke styles.
        graphic: Arc<VectorGraphic>,
        /// How the graphic maps into the destination rectangle.
        fit: ImageFit,
    },

    /// Color a row-major alpha bitmap.
    Mask {
        /// Coverage bytes in row-major order.
        alpha: Arc<[u8]>,
        /// RGB color applied through the mask.
        color: u32,
    },
}

impl Paint {
    /// Frame rate of a sheet with more than one distinct frame.
    pub fn frame_rate(&self) -> Option<u16> {
        let Self::Image { source, .. } = self else {
            return None;
        };
        let ImageSource::Animated { fps, .. } = source else {
            return None;
        };
        (*fps > 0 && source.frames()?.len() > 1).then_some(*fps)
    }

    pub(crate) fn sample_image(&mut self, elapsed: Duration) {
        let Self::Image { source, style, .. } = self else {
            return;
        };
        let ImageSource::Animated { sheet, fps, .. } = &*source else {
            return;
        };
        let Some(mut frames) = source.frames() else {
            return;
        };
        let frame = elapsed.as_nanos() * u128::from(*fps) / 1_000_000_000;
        let count = frames.len() as u128;
        style.source = frames.nth((frame % count) as usize);
        *source = ImageSource::Static(sheet.clone());
    }

    /// Return the first explicit text color, image tint or mask color when present.
    pub fn color(&self) -> Option<u32> {
        match self {
            Self::Text(rich) => rich.runs.iter().find_map(|run| match run {
                TextRun::Span(span) => span.color,
                TextRun::Image(_) => None,
            }),
            Self::Image { style, .. } => Some(style.tint),
            Self::Mask { color, .. } => Some(*color),
            Self::Vector { .. } | Self::StaticLayer(_) => None,
        }
    }

    /// Recolor text spans, images or masks. Other paint kinds are unchanged.
    pub fn tint(&mut self, rgb: u32) {
        let rgb = rgb & 0xff_ffff;
        match self {
            Self::Text(rich) => {
                for run in &mut rich.runs {
                    if let TextRun::Span(span) = run {
                        span.color = Some(rgb);
                    }
                }
            }
            Self::Image { style, .. } => style.tint = rgb,
            Self::Mask { color, .. } => *color = rgb,
            Self::Vector { .. } | Self::StaticLayer(_) => {}
        }
    }
}

/// Client-side appearance applied to a drawing command.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    /// Optional opacity multiplier.
    pub opacity: Option<Oscillator<u8>>,
    /// Optional RGB multiplier.
    pub color: Option<Oscillator<[u8; 3]>>,
}

/// A bounded waveform driven by the client game clock.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Oscillator<T> {
    /// Shape over each cycle.
    pub wave: Wave,
    /// Period in game ticks.
    pub ticks: std::num::NonZeroU16,
    /// Phase offset in 256ths of a cycle.
    pub phase: u8,
    /// Low and high values.
    pub range: [T; 2],
}

/// Periodic functions available in HUD materials.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wave {
    /// Smooth oscillation starting at the maximum.
    Cosine,
    /// Linear descent followed by linear ascent.
    Triangle,
    /// Switch between endpoints every half cycle.
    Square,
}

impl<T> Oscillator<T> {
    fn weight(&self, seconds: f64) -> f64 {
        let x = (seconds.rem_euclid(1200.) * 20. / f64::from(self.ticks.get())
            + f64::from(self.phase) / 256.)
            .fract();
        match self.wave {
            Wave::Cosine => 0.5 + 0.5 * (std::f64::consts::TAU * x).cos(),
            Wave::Triangle => (2. * x - 1.).abs(),
            Wave::Square => {
                if x < 0.5 {
                    1.
                } else {
                    0.
                }
            }
        }
    }
}
impl Effect {
    /// Draw without any time-dependent modulation.
    pub const NONE: Self = Self {
        opacity: None,
        color: None,
    };
    /// Whether the client clock affects this material.
    pub const fn animated(self) -> bool {
        self.opacity.is_some() || self.color.is_some()
    }
    /// Fade between half and full intensity every two seconds.
    pub const fn pulse() -> Self {
        Self::opacity(Oscillator {
            wave: Wave::Cosine,
            ticks: std::num::NonZeroU16::MIN.saturating_add(39),
            phase: 0,
            range: [128, 255],
        })
    }
    /// Animate opacity.
    pub const fn opacity(value: Oscillator<u8>) -> Self {
        Self {
            opacity: Some(value),
            ..Self::NONE
        }
    }
    /// Combine a color wave with this effect.
    #[must_use]
    pub const fn with_color(mut self, value: Oscillator<[u8; 3]>) -> Self {
        self.color = Some(value);
        self
    }
    /// Evaluate the same alpha multiplier as the resource pack shader.
    pub fn alpha(self, seconds: f64) -> f64 {
        self.opacity.map_or(1., |o| {
            let t = o.weight(seconds);
            (f64::from(o.range[0]) * (1. - t) + f64::from(o.range[1]) * t) / 255.
        })
    }
    /// Apply the RGB multiplier to an input tint.
    pub fn tint(self, seconds: f64, tint: [u8; 3]) -> [u8; 3] {
        let Some(o) = self.color else { return tint };
        let t = o.weight(seconds);
        std::array::from_fn(|i| {
            let scale = f64::from(o.range[0][i]) * (1. - t) + f64::from(o.range[1][i]) * t;
            (f64::from(tint[i]) * scale / 255.).round() as u8
        })
    }
}

/// The shader aligns the fitted canvas to this edge of the physical viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Anchor {
    /// Center on both viewport axes.
    #[default]
    Center,
    /// Align to the upper-left corner.
    TopLeft,
    /// Align to the upper-right corner.
    TopRight,
    /// Align to the lower-left corner.
    BottomLeft,
    /// Align to the lower-right corner.
    BottomRight,
    /// Center along the upper edge.
    Top,
    /// Center along the lower edge.
    Bottom,
    /// Center along the left edge.
    Left,
    /// Center along the right edge.
    Right,
}

impl Anchor {
    /// Signed horizontal and vertical alignment within viewport slack.
    pub const fn axes(self) -> [i32; 2] {
        use Anchor::*;
        let x = match self {
            TopLeft | Left | BottomLeft => -1,
            TopRight | Right | BottomRight => 1,
            _ => 0,
        };
        let y = match self {
            TopLeft | Top | TopRight => -1,
            BottomLeft | Bottom | BottomRight => 1,
            _ => 0,
        };
        [x, y]
    }
}
/// How decorative HUD ink maps from the logical canvas to the display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum ViewportFit {
    /// Preserve proportions and show the entire canvas.
    #[default]
    Contain,
    /// Preserve proportions and crop overflow.
    Cover,
    /// Stretch each axis to its viewport extent.
    Fill,
}

/// Resolved, independent projection and modulation for one paint run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaintOptions {
    /// Alignment metadata for viewport previews.
    pub anchor: Anchor,
    /// Viewport mapping.
    pub fit: ViewportFit,
    /// Clock-based modulation.
    pub effect: Effect,
}
impl PaintOptions {
    /// Ordinary fitted ink.
    pub const DEFAULT: Self = Self {
        fit: ViewportFit::Contain,
        anchor: Anchor::Center,
        effect: Effect::NONE,
    };
}

/// One drawing command recorded in local coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draw {
    /// Explicit mapping, or inherit the replay context.
    pub viewport_fit: Option<ViewportFit>,
    /// Destination rectangle relative to the drawing origin.
    pub bounds: Rect,
    /// Content placed in the destination.
    pub paint: Paint,
    /// Optional text settings overriding inherited typography.
    pub typography: Option<Typography>,
    /// Additional rectangle restricting visible output.
    pub clip: Option<Rect>,
    /// Client-side effect applied to the command.
    pub effect: Effect,
}

#[test]
fn wave_phase_and_period_use_game_ticks() {
    for wave in [Wave::Cosine, Wave::Square, Wave::Triangle] {
        let effect = Effect::opacity(Oscillator {
            wave,
            ticks: 40.try_into().unwrap(),
            phase: 128,
            range: [0, 255],
        });
        assert_eq!(effect.alpha(0.), 0.);
        assert_eq!(effect.alpha(1.), 1.);
        assert_eq!(effect.alpha(2.), 0.);
    }
}

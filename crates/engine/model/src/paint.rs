use crate::{ImageSource, Rect, RichText, TextRun, Typography};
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

/// One operation applied to the composited contents of a painter scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupEffect {
    /// Group alpha, applied after children are blended.
    Opacity(u8),
    /// Transform around the top left of the local coordinate system.
    Transform(crate::Affine2),
    /// Mask in local coordinates.
    Clip(Arc<crate::Path>, crate::FillRule),
}

/// Content to draw in a node or [`Draw`] rectangle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paint {
    /// A sampled continuous primitive fitted to the current content area.
    Value(crate::ValueSample),
    /// Ordered local commands recorded by a painter scope.
    Group(GroupEffect, Vec<Draw>),
    /// Place a precomputed decorative display list.
    StaticLayer(StaticLayerRef),
    /// Lay out a sequence of styled runs and inline assets.
    Text(RichText),
    /// Fit artwork inside this drawing rectangle.
    Image(crate::ImageSpec),
    /// Color a row-major alpha bitmap.
    Mask {
        /// Coverage bytes in row-major order.
        alpha: Arc<[u8]>,
        /// RGB color applied through the mask.
        color: u32,
    },
}

impl Draw {
    pub(crate) fn walk(&self) -> impl Iterator<Item = &Self> {
        let nested: Option<Box<dyn Iterator<Item = &Self> + '_>> =
            if let Paint::Group(_, children) = &self.paint {
                Some(Box::new(children.iter().flat_map(Self::walk)))
            } else {
                None
            };
        std::iter::once(self).chain(nested.into_iter().flatten())
    }
    pub(crate) fn clear_effects(&mut self) {
        self.effect = Effect::NONE;
        if let Paint::Group(_, children) = &mut self.paint {
            for child in children {
                child.clear_effects();
            }
        }
    }
}
impl Paint {
    pub(crate) fn reduce_motion(&mut self) {
        match self {
            Self::Group(_, items) => {
                for item in items {
                    item.paint.reduce_motion()
                }
            }
            Self::Image(image) => image.reduce_motion(),
            Self::Text(text) => {
                for run in &mut text.runs {
                    if let TextRun::Image(i) = run {
                        i.image.reduce_motion()
                    }
                }
            }
            Self::StaticLayer(_) | Self::Value(_) | Self::Mask { .. } => {}
        }
    }

    /// Images in declaration order, including inline runs.
    pub fn image_sources(&self) -> impl Iterator<Item = &ImageSource> {
        let direct = if let Self::Image(crate::ImageSpec { source, .. }) = self {
            Some(source)
        } else {
            None
        };
        let runs = if let Self::Text(t) = self {
            t.runs.as_slice()
        } else {
            &[]
        };
        let nested: Option<Box<dyn Iterator<Item = &ImageSource> + '_>> =
            if let Self::Group(_, items) = self {
                Some(Box::new(items.iter().flat_map(|d| d.paint.image_sources())))
            } else {
                None
            };
        direct
            .into_iter()
            .chain(nested.into_iter().flatten())
            .chain(runs.iter().filter_map(|run| match run {
                TextRun::Image(i) => Some(&i.image.source),
                TextRun::Span(_) => None,
            }))
    }

    pub(crate) fn sample_image(&mut self, elapsed: Duration) {
        match self {
            Self::Group(_, items) => {
                for item in items {
                    item.paint.sample_image(elapsed);
                }
            }
            Self::Image(crate::ImageSpec { source, .. }) => source.sample(elapsed),
            Self::Text(t) => {
                for run in &mut t.runs {
                    if let TextRun::Image(i) = run {
                        i.image.source.sample(elapsed);
                    }
                }
            }
            _ => {}
        }
    }

    /// Return the first explicit text color, image tint or mask color when present.
    pub fn color(&self) -> Option<u32> {
        match self {
            Self::Text(rich) => rich.runs.iter().find_map(|run| match run {
                TextRun::Span(span) => span.color,
                TextRun::Image(_) => None,
            }),
            Self::Image(crate::ImageSpec { tint, .. }) => Some(*tint),
            Self::Mask { color, .. } => Some(*color),
            Self::StaticLayer(_) | Self::Value(_) | Self::Group(..) => None,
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
            Self::Image(crate::ImageSpec { tint, .. }) => *tint = rgb,
            Self::Mask { color, .. } => *color = rgb,
            Self::StaticLayer(_) | Self::Value(_) | Self::Group(..) => {}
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

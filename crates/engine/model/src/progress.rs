//! A measured fraction or an advancing application clock.
use crate::{EngineError, Painter, PathBuilder, Rect, Stroke};
use std::time::Duration;

/// Execution preference for eligible visual primitives.
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Interpolation {
    /// Use pack acceleration when available.
    #[default]
    Auto,
    /// Always sample on the host.
    Host,
}

/// Normalized progress. Running clocks advance from the supplied position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    position: Duration,
    total: Duration,
    direction: i8,
    anchor: Option<Duration>,
}
impl Progress {
    /// Clamp the numerator to the denominator. Zero capacity is empty.
    pub fn ratio(value: u32, max: u32) -> Self {
        Self::fixed(
            Duration::from_secs(value.into()),
            Duration::from_secs(max.into()),
        )
    }
    /// A stationary time fraction.
    pub fn fixed(position: Duration, total: Duration) -> Self {
        Self {
            position: position.min(total),
            total,
            direction: 0,
            anchor: None,
        }
    }
    /// Construct a static normalized value.
    ///
    /// # Errors
    /// Rejects non-finite values.
    pub fn fraction(value: f64) -> Result<Self, EngineError> {
        if !value.is_finite() {
            return Err(EngineError::Field("non-finite progress".into()));
        }
        Ok(Self::fixed(
            Duration::from_secs_f64(value.clamp(0., 1.)),
            Duration::from_secs(1),
        ))
    }
    /// Advance until full.
    pub fn playback(position: Duration, total: Duration) -> Self {
        Self {
            direction: 1,
            ..Self::fixed(position, total)
        }
    }
    /// Decrease to zero.
    pub fn countdown(remaining: Duration, total: Duration) -> Self {
        Self {
            direction: -1,
            ..Self::fixed(remaining, total)
        }
    }
    /// Bind the supplied position to the host's monotonic animation clock.
    #[must_use]
    pub fn at(mut self, time: Duration) -> Self {
        self.anchor = Some(time);
        self
    }
    /// Explicit time anchor, or the time of first presentation.
    pub fn anchor(self) -> Option<Duration> {
        self.anchor
    }
    /// Whether the value represents a clock, including its final sample.
    pub fn timed(self) -> bool {
        self.direction != 0
    }
    /// Time until the terminal sample.
    pub fn remaining(self) -> Duration {
        match self.direction {
            1 => self.total.saturating_sub(self.position),
            -1 => self.position,
            _ => Duration::ZERO,
        }
    }
    /// Normalized value after the specified amount of elapsed time.
    pub fn sample(self, elapsed: Duration) -> f64 {
        if self.total.is_zero() {
            return 0.;
        }
        let time = match self.direction {
            1 => self.position.saturating_add(elapsed).min(self.total),
            -1 => self.position.saturating_sub(elapsed),
            _ => self.position,
        };
        time.as_secs_f64() / self.total.as_secs_f64()
    }
    /// Delay to the next elapsed (or remaining) unit boundary, including completion.
    pub fn next_unit(self, elapsed: Duration, unit: Duration) -> Option<Duration> {
        let left = self.remaining().checked_sub(elapsed)?;
        if left.is_zero() || unit.is_zero() {
            return None;
        }
        let step = unit.as_nanos();
        let delta = if self.direction < 0 {
            (left.as_nanos() - 1) % step + 1
        } else {
            step - (self.position + elapsed).as_nanos() % step
        };
        Some(
            Duration::new(
                (delta / 1_000_000_000) as u64,
                (delta % 1_000_000_000) as u32,
            )
            .min(left),
        )
    }
}

/// A clock or measurement bound to paint or relative layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueBinding {
    /// A missing primitive assigns the fraction to the relative width.
    pub paint: Option<ValueTarget>,
    /// Source measurement.
    pub progress: Progress,
}

/// Coordinate space for a value primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueTarget {
    /// Preserve the declared local rectangle.
    Fixed(ValuePaint),
    /// Measure against the allocated content box on each layout.
    Content {
        /// RGB ink.
        color: u32,
        /// Mapping from normalized fraction to geometry.
        shape: ValueShape,
    },
}

impl ValueTarget {
    /// Resolve a local drawing rectangle once the allocation is known.
    pub fn resolve(self, width: i32, height: i32) -> ValuePaint {
        let (color, mut shape) = match self {
            Self::Fixed(paint) => return paint,
            Self::Content { color, shape } => (color, shape),
        };
        let mut bounds = Rect::new(0, 0, width, height);
        if let ValueShape::Ring(stroke) = &mut shape {
            let size = width.min(height).max(0);
            bounds = Rect::new((width - size) / 2, (height - size) / 2, size, size);
            *stroke = (*stroke).min((size / 2).max(1) as u16);
        }
        ValuePaint {
            bounds,
            color,
            shape,
        }
    }

    /// Record a sample. Content-relative geometry stays unresolved until replay,
    /// so full renders and retained redraws use the same measured box.
    pub fn record(self, fraction: f64) -> crate::DisplayList {
        crate::DisplayList::record(|p| match self {
            Self::Fixed(paint) => p.value(paint, fraction),
            Self::Content { shape, color } => p.paint(
                Rect::default(),
                crate::Paint::Value(ValueSample {
                    color,
                    shape,
                    fraction_bits: fraction.clamp(0., 1.).to_bits(),
                }),
            ),
        })
    }
}

/// A deferred content-relative value recorded in a display list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ValueSample {
    color: u32,
    shape: ValueShape,
    // Keep the exact sample for pixel rounding, including half-pixel boundaries.
    fraction_bits: u64,
}

impl ValueSample {
    /// Expand the sample to ordinary fixed-coordinate vector commands.
    pub fn resolve(self, width: i32, height: i32) -> crate::DisplayList {
        let paint = ValueTarget::Content {
            shape: self.shape,
            color: self.color,
        }
        .resolve(width, height);
        crate::DisplayList::record(|p| p.value(paint, f64::from_bits(self.fraction_bits)))
    }
}

/// A fixed drawing area with a single continuous input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ValuePaint {
    /// Local rectangle.
    pub bounds: Rect,
    /// RGB ink.
    pub color: u32,
    /// Mapping from normalized fraction to geometry.
    pub shape: ValueShape,
}
/// Visual geometry independent of layout and input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ValueShape {
    /// Horizontal fill from the leading edge.
    Bar {
        /// Radius in pixels.
        radius: u16,
        /// Fill from right to left.
        reverse: bool,
    },
    /// Fill from bottom to top.
    Vertical,
    /// Clockwise arc from twelve o'clock.
    Ring(u16),
    /// Fade a solid rectangle.
    Opacity,
    /// Translate a rectangle over the specified displacement.
    Offset([i16; 2]),
}
impl Painter<'_> {
    /// Paint a sample without changing layout or hit testing.
    pub fn value(&mut self, paint: ValuePaint, fraction: f64) {
        let t = fraction.clamp(0., 1.);
        let ValuePaint {
            mut bounds,
            color,
            shape,
        } = paint;
        // Keep the vector declaration at zero so a sealed atlas also supports
        // the first nonempty sample and its antialiased edge tiles.
        if t == 0. && !matches!(shape, ValueShape::Offset(_)) {
            self.vector(
                bounds,
                std::sync::Arc::new(crate::VectorGraphic::new(
                    bounds.width as f32,
                    bounds.height as f32,
                )),
                crate::ImageFit::Fill,
            );
            return;
        }
        match shape {
            ValueShape::Bar { radius, reverse } => {
                let w = (f64::from(bounds.width) * t).round() as i32;
                if w <= 0 {
                    return;
                }
                if reverse {
                    bounds.left += bounds.width - w
                }
                bounds.width = w;
                self.rounded_rect(
                    bounds,
                    crate::Corners::uniform(radius.min((w / 2) as u16)),
                    color,
                );
            }
            ValueShape::Vertical => {
                let h = (f64::from(bounds.height) * t).round() as i32;
                bounds.top += bounds.height - h;
                bounds.height = h;
                self.fill(bounds, color);
            }
            ValueShape::Opacity => self.fill_rgba(
                bounds,
                crate::Rgba::rgb(color).with_alpha((t * 255.).round() as u8),
            ),
            ValueShape::Offset([x, y]) => {
                bounds.left += (f64::from(x) * t).round() as i32;
                bounds.top += (f64::from(y) * t).round() as i32;
                self.fill(bounds, color);
            }
            ValueShape::Ring(stroke) => {
                if t <= 0. || stroke == 0 {
                    return;
                }
                let mut path = PathBuilder::default();
                let (x, y) = (bounds.width as f32 * 0.5, bounds.height as f32 * 0.5);
                let r = (x.min(y) - f32::from(stroke) * 0.6).max(0.);
                let steps = (t * 48.).ceil() as usize;
                path.move_to(x, y - r);
                for i in 1..=steps {
                    let a = std::f64::consts::TAU * t * i as f64 / steps as f64;
                    path.line_to(x + r * a.sin() as f32, y - r * a.cos() as f32);
                }
                self.stroke_path(
                    bounds,
                    std::sync::Arc::new(path.build()),
                    Stroke::argb(f32::from(stroke), 0xff000000 | color),
                );
            }
        }
    }
}

#[test]
fn clocks_clamp_and_wake_on_boundaries() {
    let ms = Duration::from_millis;
    let elapsed = Progress::playback(ms(250), ms(2000));
    let remaining = Progress::countdown(ms(1750), ms(2000));
    for value in [elapsed, remaining] {
        assert_eq!(value.next_unit(ms(100), ms(1000)), Some(ms(650)));
        assert_eq!(value.next_unit(ms(750), ms(1000)), Some(ms(1000)));
        assert_eq!(value.next_unit(ms(1750), ms(1000)), None);
        assert_eq!(value.next_unit(ms(0), Duration::ZERO), None);
        assert_eq!(value.sample(ms(750)), 0.5);
    }
    assert_eq!(elapsed.sample(Duration::MAX), 1.);
    assert_eq!(remaining.sample(Duration::MAX), 0.);
    assert_eq!(Progress::ratio(1, 0).sample(ms(0)), 0.);
    assert!(Progress::fraction(f64::NAN).is_err());
}

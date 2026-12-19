//! Record draws under inherited translation, clipping and effect scopes.
mod group;

use super::{
    Corners, Draw, Effect, EngineError, Fill, ImageFit, ImageRef, ImageSource, ImageStyle, Insets,
    NativeAsset, NineSliceSource, Paint, Path, Rect, Rgba, RichText, Shape, Stroke, TextRun,
    Typography, VectorCommand, VectorGraphic,
};
use std::sync::Arc;

/// An ordered sequence of drawing commands suitable for replay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplayList(pub Vec<Draw>);

impl DisplayList {
    /// Run a drawing closure once and retain its commands.
    pub fn record(record: impl FnOnce(&mut Painter<'_>)) -> Self {
        let mut list = Self::default();
        Painter::record(&mut list.0, record);
        list
    }
}

#[derive(Clone, Copy, Default)]
struct Scope {
    viewport_fit: Option<crate::ViewportFit>,
    offset: [i32; 2],
    clip: Option<Rect>,
    effect: Effect,
}

/// Records local drawing commands with scoped translation, clipping and effects.
pub struct Painter<'list> {
    draws: &'list mut Vec<Draw>,
    scope: Scope,
}

impl<'list> Painter<'list> {
    pub(crate) fn record<Output>(
        draws: &'list mut Vec<Draw>,
        record: impl FnOnce(&mut Self) -> Output,
    ) -> Output {
        record(&mut Self {
            draws,
            scope: Scope::default(),
        })
    }
    fn resolve(&self, bounds: Rect) -> Rect {
        Rect {
            left: bounds.left.saturating_add(self.scope.offset[0]),
            top: bounds.top.saturating_add(self.scope.offset[1]),
            ..bounds
        }
    }
    /// Offset the drawing origin for the duration of the closure.
    pub fn translate(&mut self, left: i32, top: i32, record: impl FnOnce(&mut Painter<'_>)) {
        let mut scope = self.scope;
        scope.offset = [
            scope.offset[0].saturating_add(left),
            scope.offset[1].saturating_add(top),
        ];
        record(&mut Painter {
            draws: self.draws,
            scope,
        });
    }
    /// Intersect the active clip with a local rectangle for this closure.
    pub fn clip(&mut self, bounds: Rect, record: impl FnOnce(&mut Painter<'_>)) {
        let bounds = self.resolve(bounds);
        let mut scope = self.scope;
        scope.clip = Some(match scope.clip {
            Some(parent) => {
                let Some(visible) = parent.intersect(bounds) else {
                    return;
                };
                visible
            }
            None => bounds,
        });
        record(&mut Painter {
            draws: self.draws,
            scope,
        });
    }
    /// Apply [`Effect::pulse()`] to commands recorded in the closure.
    pub fn pulse(&mut self, record: impl FnOnce(&mut Painter<'_>)) {
        self.effect(Effect::pulse(), record);
    }
    /// Map decorative ink to the physical viewport. Does not change hit testing.
    pub fn viewport(&mut self, fit: crate::ViewportFit, record: impl FnOnce(&mut Painter<'_>)) {
        record(&mut Painter {
            draws: self.draws,
            scope: Scope {
                viewport_fit: Some(fit),
                ..self.scope
            },
        });
    }
    /// Fill the full logical canvas, subject to the current origin and clip.
    pub fn backdrop(&mut self, color: Rgba) {
        self.viewport(crate::ViewportFit::Fill, |p| {
            p.fill_rgba(
                Rect::new(
                    0,
                    0,
                    crate::CANVAS_WIDTH.into(),
                    crate::CANVAS_HEIGHT.into(),
                ),
                color,
            )
        });
    }
    /// Override only the supplied channels of the enclosing effect.
    pub fn effect(&mut self, effect: Effect, record: impl FnOnce(&mut Painter<'_>)) {
        record(&mut Painter {
            draws: self.draws,
            scope: Scope {
                effect: Effect {
                    color: effect.color.or(self.scope.effect.color),
                    opacity: effect.opacity.or(self.scope.effect.opacity),
                },
                ..self.scope
            },
        });
    }
    fn push(&mut self, bounds: Rect, paint: Paint, typography: Option<Typography>) {
        let mut paint = paint;
        if self.scope.effect.animated()
            && let Paint::Image { source, .. } = &mut paint
            && let ImageSource::Native {
                fallback: Some(art),
                ..
            } = source
        {
            *source = art.source();
        }
        self.draws.push(Draw {
            bounds: self.resolve(bounds),
            paint,
            typography,
            clip: self.scope.clip,
            effect: self.scope.effect,
            viewport_fit: self.scope.viewport_fit,
        });
    }
    /// Place arbitrary paint in a local rectangle.
    pub fn paint(&mut self, bounds: Rect, paint: Paint) {
        self.push(bounds, paint, None);
    }
    /// Record an existing list under the current drawing state.
    pub fn replay(&mut self, list: &DisplayList) {
        for draw in &list.0 {
            self.replay_draw(draw.clip, draw.viewport_fit, draw.effect, |painter| {
                painter.push(draw.bounds, draw.paint.clone(), draw.typography.clone());
            });
        }
    }

    fn replay_draw(
        &mut self,
        clip: Option<Rect>,
        fit: Option<crate::ViewportFit>,
        effect: Effect,
        emit: impl FnOnce(&mut Painter<'_>),
    ) {
        let record = |painter: &mut Painter<'_>| match clip {
            Some(clip) => painter.clip(clip, emit),
            None => emit(painter),
        };
        self.effect(effect, |p| match fit {
            Some(f) => p.viewport(f, record),
            None => record(p),
        });
    }

    fn raster(
        &mut self,
        bounds: Rect,
        color: u32,
        inside: impl Fn([f64; 2]) -> bool,
    ) -> Result<(), EngineError> {
        if !(1..=4096).contains(&bounds.width) || !(1..=4096).contains(&bounds.height) {
            return Err(EngineError::Layout("invalid shape dimensions".into()));
        }
        let mut alpha = Vec::with_capacity((bounds.width * bounds.height) as usize);
        for row in 0..bounds.height {
            for column in 0..bounds.width {
                let mut count = 0_u16;
                for vertical in [0.25, 0.75] {
                    for horizontal in [0.25, 0.75] {
                        count += u16::from(inside([
                            f64::from(column) + horizontal,
                            f64::from(row) + vertical,
                        ]));
                    }
                }
                alpha.push(((count * 255 + 2) / 4) as u8);
            }
        }
        self.mask(bounds, alpha, color);
        Ok(())
    }
    /// Rasterize an outline into an antialiased alpha mask.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Layout`] if either dimension is outside 1 to 4,096 pixels.
    pub fn shape(&mut self, bounds: Rect, shape: &Shape, color: u32) -> Result<(), EngineError> {
        self.raster(bounds, color, |point| shape.covers(bounds, point))
    }
    /// Draw a line between local endpoints. A zero width draws nothing.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Layout`] if the padded mask exceeds 4,096 pixels on either axis.
    pub fn line(
        &mut self,
        start: [i16; 2],
        end: [i16; 2],
        width: u16,
        color: u32,
    ) -> Result<(), EngineError> {
        if width == 0 {
            return Ok(());
        }
        let [left, top] = start.map(i32::from);
        let [right, bottom] = end.map(i32::from);
        let pad = i32::from(width.div_ceil(2));
        let bounds = Rect::new(
            left.min(right) - pad,
            top.min(bottom) - pad,
            (right - left).abs() + pad * 2,
            (bottom - top).abs() + pad * 2,
        );
        let horizontal = f64::from(right - left);
        let vertical = f64::from(bottom - top);
        let length = (horizontal.powi(2) + vertical.powi(2)).max(1.);
        self.raster(bounds, color, |point| {
            let along = point[0] + f64::from(bounds.left - left);
            let down = point[1] + f64::from(bounds.top - top);
            let phase = ((along * horizontal + down * vertical) / length).clamp(0., 1.);
            (along - horizontal * phase).powi(2) + (down - vertical * phase).powi(2)
                <= (f64::from(width) / 2.).powi(2)
        })
    }
    /// Fill horizontal bands with colors interpolated from top to bottom.
    pub fn gradient(&mut self, bounds: Rect, start: u32, end: u32, steps: u8) {
        let count = i32::from(steps.max(1)).min(bounds.height);
        for row in 0..count {
            let channel = |shift: u32| {
                let first = ((start >> shift) & 255) as i32;
                let last = ((end >> shift) & 255) as i32;
                ((first + (last - first) * row / (count - 1).max(1)) as u32) << shift
            };
            let top = (i64::from(bounds.height) * i64::from(row) / i64::from(count)) as i32;
            let bottom = (i64::from(bounds.height) * i64::from(row + 1) / i64::from(count)) as i32;
            self.fill(
                Rect::new(
                    bounds.left,
                    bounds.top.saturating_add(top),
                    bounds.width,
                    bottom - top,
                ),
                channel(16) | channel(8) | channel(0),
            );
        }
    }
    /// Fill a rectangle with an opaque RGB color.
    pub fn fill(&mut self, bounds: Rect, color: u32) {
        self.fill_rgba(bounds, Rgba::rgb(color));
    }
    /// Fill a rectangle with a color that includes opacity.
    pub fn fill_rgba(&mut self, bounds: Rect, color: Rgba) {
        if bounds.width <= 0 || bounds.height <= 0 || color.is_transparent() {
            return;
        }
        let path = Arc::new(Path::rect(Rect::new(0, 0, bounds.width, bounds.height)));
        self.fill_path(bounds, path, Fill::argb(color.0));
    }
    /// Fill a rectangle with a uniform corner radius.
    pub fn rounded(&mut self, bounds: Rect, radius: u8, color: u32) {
        self.rounded_rect(bounds, Corners::uniform(u16::from(radius)), color);
    }
    /// Draw a rectangular outline of the specified thickness.
    pub fn border(&mut self, bounds: Rect, width: u16, color: u32) {
        let width = i32::from(width)
            .min(bounds.width / 2)
            .min(bounds.height / 2);
        if width <= 0 {
            return;
        }
        for top in [bounds.top, bounds.bottom() - width] {
            self.fill(
                Rect {
                    top,
                    height: width,
                    ..bounds
                },
                color,
            );
        }
        for left in [bounds.left, bounds.right() - width] {
            self.fill(
                Rect::new(left, bounds.top + width, width, bounds.height - 2 * width),
                color,
            );
        }
    }
    /// Draw a named sprite with an RGB tint.
    pub fn sprite(&mut self, bounds: Rect, name: impl Into<String>, color: u32) {
        self.paint(
            bounds,
            Paint::Image {
                source: ImageSource::Sprite(name.into()),
                style: ImageStyle::default().tint(color),
                fit: ImageFit::Fill,
            },
        );
    }
    /// Resize a sprite while preserving its corner regions.
    pub fn nine_slice(
        &mut self,
        bounds: Rect,
        sprite: impl Into<String>,
        border: Insets,
        color: u32,
    ) {
        self.paint(
            bounds,
            Paint::Image {
                source: ImageSource::NineSlice {
                    source: NineSliceSource::Sprite(sprite.into()),
                    border,
                },
                style: ImageStyle::default().tint(color),
                fit: ImageFit::Fill,
            },
        );
    }
    /// Apply an RGB color through a row-major alpha mask.
    pub fn mask(&mut self, bounds: Rect, alpha: impl Into<Arc<[u8]>>, color: u32) {
        self.paint(
            bounds,
            Paint::Mask {
                alpha: alpha.into(),
                color,
            },
        );
    }
    /// Draw a plain string with an explicit color and typography.
    pub fn text(
        &mut self,
        bounds: Rect,
        value: impl Into<RichText>,
        color: u32,
        typography: Typography,
    ) {
        let mut rich = value.into();
        for run in &mut rich.runs {
            if let TextRun::Span(span) = run
                && span.color.is_none()
            {
                span.color = Some(color & 0xff_ffff);
            }
        }
        self.push(bounds, Paint::Text(rich), Some(typography));
    }
    /// Draw styled runs and inline assets with the given base typography.
    pub fn rich_text(&mut self, bounds: Rect, value: RichText, typography: Typography) {
        self.push(bounds, Paint::Text(value), Some(typography));
    }
    /// Place a native item or player head.
    pub fn native(&mut self, bounds: Rect, asset: NativeAsset) {
        self.image(bounds, asset);
    }

    /// Place a precomputed layer at its original logical size.
    pub fn static_layer(&mut self, left: i32, top: i32, layer: crate::StaticLayerRef) {
        self.paint(
            Rect::new(left, top, layer.width.into(), layer.height.into()),
            Paint::StaticLayer(layer),
        );
    }

    /// Draw an image with the same fitting rules as an image view.
    pub fn image(&mut self, bounds: Rect, source: impl Into<crate::ImageSpec>) {
        self.paint(bounds, source.into().paint());
    }
    /// Stretch a registered bitmap to fill the destination.
    pub fn bitmap(&mut self, bounds: Rect, image: ImageRef, style: ImageStyle) {
        self.paint(
            bounds,
            Paint::Image {
                source: ImageSource::Static(image),
                style,
                fit: ImageFit::Fill,
            },
        );
    }

    /// Draw a registered bitmap with an explicit fitting policy.
    pub fn image_fit(&mut self, bounds: Rect, image: ImageRef, style: ImageStyle, fit: ImageFit) {
        self.paint(
            bounds,
            Paint::Image {
                source: ImageSource::Static(image),
                style,
                fit,
            },
        );
    }

    /// Scale a registered bitmap while preserving its corner regions.
    pub fn image_nine_slice(&mut self, bounds: Rect, image: ImageRef, border: Insets, tint: u32) {
        self.paint(
            bounds,
            Paint::Image {
                source: ImageSource::NineSlice {
                    source: NineSliceSource::Image(image),
                    border,
                },
                style: ImageStyle::default().tint(tint),
                fit: ImageFit::Fill,
            },
        );
    }

    /// Play a grid of equally sized frames from a bitmap.
    pub fn animated_image(
        &mut self,
        bounds: Rect,
        sheet: ImageRef,
        cols: u16,
        rows: u16,
        fps: u16,
        style: ImageStyle,
    ) {
        self.paint(
            bounds,
            Paint::Image {
                source: ImageSource::Animated {
                    sheet,
                    cols,
                    rows,
                    fps,
                },
                style,
                fit: ImageFit::Fill,
            },
        );
    }

    /// Fit a shared vector graphic into a rectangle.
    pub fn vector(&mut self, bounds: Rect, graphic: Arc<VectorGraphic>, fit: ImageFit) {
        self.paint(bounds, Paint::Vector { graphic, fit });
    }

    /// Fill a vector path using the supplied paint and winding rule.
    pub fn fill_path(&mut self, bounds: Rect, path: Arc<Path>, fill: Fill) {
        if bounds.width <= 0 || bounds.height <= 0 {
            return;
        }
        let graphic = VectorGraphic::new(bounds.width as f32, bounds.height as f32)
            .push(VectorCommand::Fill { path, fill });
        self.vector(bounds, Arc::new(graphic), ImageFit::Fill);
    }

    /// Outline a vector path using the supplied stroke.
    pub fn stroke_path(&mut self, bounds: Rect, path: Arc<Path>, stroke: Stroke) {
        if bounds.width <= 0 || bounds.height <= 0 {
            return;
        }
        let graphic = VectorGraphic::new(bounds.width as f32, bounds.height as f32)
            .push(VectorCommand::Stroke { path, stroke });
        self.vector(bounds, Arc::new(graphic), ImageFit::Fill);
    }

    /// Draw a filled circle around a local center.
    pub fn circle(&mut self, center: [f32; 2], radius: f32, color: u32) {
        if radius <= 0.0 {
            return;
        }
        let left = (center[0] - radius).floor() as i32;
        let top = (center[1] - radius).floor() as i32;
        let right = (center[0] + radius).ceil() as i32;
        let bottom = (center[1] + radius).ceil() as i32;
        let bounds = Rect::new(left, top, (right - left).max(1), (bottom - top).max(1));
        let path = Arc::new(Path::circle(
            center[0] - left as f32,
            center[1] - top as f32,
            radius,
        ));
        self.fill_path(bounds, path, Fill::solid(color));
    }

    /// Draw a filled rectangle with per-corner radii.
    pub fn rounded_rect(&mut self, bounds: Rect, corners: Corners, color: u32) {
        if bounds.width <= 0 || bounds.height <= 0 {
            return;
        }
        let local = Rect::new(0, 0, bounds.width, bounds.height);
        let path = Arc::new(Path::rounded_rect(local, corners));
        self.fill_path(bounds, path, Fill::solid(color));
    }
}

#[cfg(test)]
mod tests;

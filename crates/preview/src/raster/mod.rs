//! Validate the destination once and composite immutable glyph streams into it.
mod carrier;
mod native;
mod stream;
mod texture;

type Pixel = [u8; 4];
const SCALE: usize = DENSITY as usize;

use crate::{PreviewBundle, PreviewError};
use forma_assets::DENSITY;
use forma_model::Rect;
use forma_render::{
    CANVAS_HEIGHT, CANVAS_WIDTH, CanvasFrame, FlatMetrics, GlyphStream, NativeDialogFrame,
    WorldPanelFrame, world_focus,
};

/// Minecraft world `TextDisplay` discards fragments with `alpha < 0.1` (`26 / 255`).
pub const WORLD_ALPHA_CUTOFF: u8 = 26;

/// Screen presets keep the fitted canvas at its original logical resolution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviewViewport {
    /// 16:9.
    #[default]
    Wide,
    /// 16:10.
    Tall,
    /// 4:3.
    Classic,
    /// 21:9.
    Ultrawide,
}
impl PreviewViewport {
    /// Stable display labels, also used for the pixel request.
    pub const ALL: [Self; 4] = [Self::Wide, Self::Tall, Self::Classic, Self::Ultrawide];
    /// Display aspect ratio.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Wide => "16:9",
            Self::Tall => "16:10",
            Self::Classic => "4:3",
            Self::Ultrawide => "21:9",
        }
    }
    /// Parse a supported aspect ratio.
    pub fn parse(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.label() == label)
    }
    /// Screen rectangle in logical pixels.
    pub const fn bounds(self) -> Rect {
        let (w, h) = match self {
            Self::Wide => (960, 540),
            Self::Tall => (960, 600),
            Self::Classic => (960, 720),
            Self::Ultrawide => (1260, 540),
        };
        Rect::new(0, 0, w, h)
    }
    /// Conservative union of the fitted, stretched and cropped damage.
    pub fn damage(self, rect: Rect) -> Rect {
        let screen = self.bounds();
        let inner = self.fitted();
        let mut area = Rect::new(
            inner.left + rect.left,
            inner.top + rect.top,
            rect.width,
            rect.height,
        );
        let x = f64::from(screen.width) / 960.;
        let y = f64::from(screen.height) / 540.;
        // Include both extremes of anchor slack. A centered overlay lies between them.
        for [sx, sy] in [[1., 1.], [x, y], [x.max(y); 2]] {
            let dx = f64::from(screen.width) - 960. * sx;
            let dy = f64::from(screen.height) - 540. * sy;
            let l = (f64::from(rect.left) * sx + dx.min(0.)).floor() as i32;
            let t = (f64::from(rect.top) * sy + dy.min(0.)).floor() as i32;
            let r = (f64::from(rect.right()) * sx + dx.max(0.)).ceil() as i32;
            let b = (f64::from(rect.bottom()) * sy + dy.max(0.)).ceil() as i32;
            area = area.union(Rect::new(l, t, r - l, b - t));
        }
        area.intersect(screen).unwrap_or(screen)
    }
    /// The centered area that accepts canvas interaction.
    pub fn fitted(self) -> Rect {
        let r = self.bounds();
        Rect::new((r.width - 960) / 2, (r.height - 540) / 2, 960, 540)
    }
}

/// Time, transparency and diagnostic settings for software rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RasterOptions {
    /// Elapsed seconds used to sample time-dependent effects.
    pub elapsed_secs: f64,
    /// Discard fragments below this alpha byte, or keep all fragments with `None`.
    pub alpha_cutoff: Option<u8>,
    /// Show the vector carrier grid for inspection.
    pub carrier_grid: bool,
}

impl RasterOptions {
    /// Use the world display's [`WORLD_ALPHA_CUTOFF`] with the clock at zero.
    pub const fn world() -> Self {
        Self {
            elapsed_secs: 0.0,
            alpha_cutoff: Some(WORLD_ALPHA_CUTOFF),
            carrier_grid: false,
        }
    }
}

/// Resolved once per pixel request, including requests drawn in several bands.
pub(crate) struct WorldFocus {
    canvas: Rect,
    stream: GlyphStream,
}

/// Software rasterizer for compiled HUD, Dialog, and World streams.
#[derive(Debug, Clone, Copy)]
pub struct Rasterizer<'a> {
    bundle: &'a PreviewBundle,
}

impl<'a> Rasterizer<'a> {
    /// Borrow the bundle that supplies glyphs, images and fonts.
    pub const fn new(bundle: &'a PreviewBundle) -> Self {
        Self { bundle }
    }

    /// Render a logical HUD region as tightly packed high-density RGBA bytes.
    ///
    /// # Errors
    ///
    /// Rejects invalid bounds and unresolved glyph, spacing or material references.
    pub fn rasterize_canvas<A>(
        &self,
        frame: &CanvasFrame<A>,
        region: Rect,
        options: RasterOptions,
    ) -> Result<Vec<u8>, PreviewError> {
        self.rasterize_stream(
            frame.stream(),
            CANVAS_WIDTH,
            CANVAS_HEIGHT,
            region,
            FlatMetrics::Dialog.stride(),
            options,
        )
    }

    /// Render a region in simulated viewport coordinates.
    ///
    /// # Errors
    /// Rejects invalid regions and missing glyphs.
    pub fn rasterize_viewport<A>(
        &self,
        frame: &CanvasFrame<A>,
        viewport: PreviewViewport,
        region: Rect,
        options: RasterOptions,
    ) -> Result<Vec<u8>, PreviewError> {
        let bounds = viewport.bounds();
        self.rasterize_stream(
            frame.stream(),
            bounds.width as u16,
            bounds.height as u16,
            region,
            FlatMetrics::Dialog.stride(),
            options,
        )
    }

    /// Render a rectangle of a dialog into a new RGBA buffer.
    ///
    /// # Errors
    ///
    /// Rejects invalid bounds and unresolved drawing resources.
    pub fn rasterize_native_dialog<A>(
        &self,
        frame: &NativeDialogFrame<A>,
        region: Rect,
        options: RasterOptions,
    ) -> Result<Vec<u8>, PreviewError> {
        self.rasterize_stream(
            frame.stream(),
            frame.width(),
            frame.height(),
            region,
            FlatMetrics::Dialog.stride(),
            options,
        )
    }

    /// Composite a world region and optionally highlight a control or visual hint.
    ///
    /// # Errors
    ///
    /// Reports invalid bounds, focus compilation failures or unresolved drawing resources.
    pub fn rasterize_world_panel<A>(
        &self,
        frame: &WorldPanelFrame<A>,
        focus_target: Option<crate::WorldHover>,
        region: Rect,
        options: RasterOptions,
    ) -> Result<Vec<u8>, PreviewError> {
        let profile = frame.profile();
        let canvas = Rect::new(0, 0, profile.width.into(), profile.height.into());
        let mut image = vec![0; canvas_len(canvas, region)?];
        let focus = self.prepare_focus(frame, focus_target)?;
        self.composite_world_into(
            &mut image,
            frame.planes(),
            canvas,
            region,
            focus.as_ref(),
            options,
        )?;
        Ok(image)
    }

    pub(crate) fn prepare_focus<A>(
        &self,
        frame: &WorldPanelFrame<A>,
        target: Option<crate::WorldHover>,
    ) -> Result<Option<WorldFocus>, PreviewError> {
        let Some(marker) = target.and_then(|id| id.marker(frame)) else {
            return Ok(None);
        };
        let bounds = marker.bounds;
        let (profile, stream) = world_focus(self.bundle.index(), marker)?;
        let width = i32::from(profile.width);
        let height = i32::from(profile.height);
        let canvas = Rect::new(
            bounds.left + (bounds.width - width) / 2,
            bounds.top + (bounds.height - height) / 2,
            width,
            height,
        );
        Ok(Some(WorldFocus { canvas, stream }))
    }

    pub(crate) fn composite_world_into(
        &self,
        image: &mut [u8],
        planes: &[forma_render::WorldPlane],
        canvas: Rect,
        region: Rect,
        focus: Option<&WorldFocus>,
        options: RasterOptions,
    ) -> Result<(), PreviewError> {
        let (stride, size) = pixel_layout(region)?;
        if image.len() != size {
            return Err(PreviewError::InvalidBounds);
        }
        for plane in planes {
            Target {
                pixels: image.as_chunks_mut::<4>().0,
                region,
                stride,
            }
            .draw(
                self.bundle,
                &plane.stream,
                plane.image,
                canvas,
                FlatMetrics::World.stride(),
                options,
            )?;
        }
        if let Some(focus) = focus {
            self.composite_stream_into(
                image,
                &focus.stream,
                focus.canvas,
                region,
                FlatMetrics::World.stride(),
                options,
            )?;
        }
        Ok(())
    }

    /// Draw a stream into a fresh RGBA buffer using the supplied canvas and stride.
    ///
    /// # Errors
    ///
    /// Reports invalid region dimensions or unresolved drawing resources.
    pub fn rasterize_stream(
        &self,
        stream: &GlyphStream,
        canvas_width: u16,
        canvas_height: u16,
        region: Rect,
        line_stride: u16,
        options: RasterOptions,
    ) -> Result<Vec<u8>, PreviewError> {
        let canvas = Rect::new(0, 0, canvas_width.into(), canvas_height.into());
        let mut image = vec![0; canvas_len(canvas, region)?];
        self.composite_stream_into(&mut image, stream, canvas, region, line_stride, options)?;
        Ok(image)
    }

    /// Blend a stream over existing high-density RGBA pixels within a region.
    ///
    /// # Errors
    ///
    /// Reports invalid output dimensions or unresolved drawing resources.
    pub fn composite_stream_into(
        &self,
        image: &mut [u8],
        stream: &GlyphStream,
        canvas: Rect,
        region: Rect,
        line_stride: u16,
        options: RasterOptions,
    ) -> Result<(), PreviewError> {
        let (stride, size) = pixel_layout(region)?;
        if image.len() != size {
            return Err(PreviewError::InvalidBounds);
        }
        Target {
            pixels: image.as_chunks_mut::<4>().0,
            region,
            stride,
        }
        .draw(self.bundle, stream, None, canvas, line_stride, options)
    }
}

struct Target<'a> {
    pixels: &'a mut [Pixel],
    region: Rect,
    stride: usize,
}

pub(crate) fn canvas_len(canvas: Rect, region: Rect) -> Result<usize, PreviewError> {
    if canvas.intersect(region) != Some(region) {
        return Err(PreviewError::InvalidBounds);
    }
    pixel_layout(region).map(|(_, size)| size)
}

fn pixel_layout(region: Rect) -> Result<(usize, usize), PreviewError> {
    let scale = |extent: i32| {
        usize::try_from(extent)
            .ok()
            .filter(|&n| n > 0)
            .and_then(|n| n.checked_mul(usize::from(DENSITY)))
            .ok_or(PreviewError::InvalidBounds)
    };
    let stride = scale(region.width)?;
    let rows = scale(region.height)?;
    let size = stride
        .checked_mul(rows)
        .and_then(|n| n.checked_mul(4))
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(PreviewError::InvalidBounds)?;
    Ok((stride, size))
}

fn blend(pixel: &mut [u8; 4], rgb: [u8; 3], opacity: u8) {
    if opacity == 255 || pixel[3] == 0 {
        *pixel = [rgb[0], rgb[1], rgb[2], opacity];
        return;
    }
    // An opaque backdrop stays opaque. Its constant denominator avoids
    // three variable divisions for every antialiased edge and translucent fill.
    if pixel[3] == 255 {
        let a = u16::from(opacity);
        for (channel, color) in pixel.iter_mut().zip(rgb) {
            *channel = ((u16::from(color) * a + u16::from(*channel) * (255 - a) + 127) / 255) as u8;
        }
        return;
    }
    let front = u32::from(opacity) * 255;
    let back = u32::from(pixel[3]) * u32::from(255 - opacity);
    let total = front + back;
    for (channel, color) in pixel.iter_mut().zip(rgb) {
        *channel =
            ((u32::from(color) * front + u32::from(*channel) * back + total / 2) / total) as u8;
    }
    pixel[3] = ((total + 127) / 255) as u8;
}

#[cfg(test)]
mod tests {
    use super::blend;

    #[test]
    fn opaque_backdrops_match_source_over_for_every_opacity() {
        for opacity in 0..=u8::MAX {
            let alpha = f64::from(opacity) / 255.0;
            for value in 0..=u8::MAX {
                let mut pixel = [value, 255, 0, 255];
                let source = [255 - value, value, value];
                let original = pixel;
                blend(&mut pixel, source, opacity);
                for channel in 0..3 {
                    let expected = f64::from(source[channel]) * alpha
                        + f64::from(original[channel]) * (1.0 - alpha);
                    assert_eq!(pixel[channel], expected.round() as u8);
                }
                assert_eq!(pixel[3], 255);
            }
        }
    }
}

#[cfg(test)]
mod viewport_tests {
    use super::*;
    use forma_assets::Atlas;
    use forma_model::{Node, Rgba, ViewportFit};
    use forma_render::{Anchor, Engine, FramePatch, HudPlacement};
    #[test]
    fn painter_groups_blend_once_and_clip_in_local_coordinates() {
        use forma_model::{Affine2, FillRule, Path};
        let root = Node::<()>::new("groups").draw(|p| {
            p.opacity(128, |p| {
                p.transform(Rect::new(4, 4, 24, 24), Affine2::translation(3, 0), |p| {
                    p.clip_path(
                        Rect::new(0, 0, 24, 24),
                        std::sync::Arc::new(Path::circle(10., 10., 9.)),
                        FillRule::NonZero,
                        |p| {
                            p.fill(Rect::new(0, 0, 20, 20), 0xff0000);
                            p.fill(Rect::new(6, 0, 14, 20), 0x0000ff);
                        },
                    );
                });
            });
        });
        let mut atlas = Atlas::default();
        let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, root).unwrap();
        atlas.seal();
        let bundle = PreviewBundle::from_atlas(&atlas).unwrap();
        let sample = |x, y| {
            Rasterizer::new(&bundle)
                .rasterize_canvas(&frame, Rect::new(x, y, 1, 1), RasterOptions::default())
                .unwrap()
        };
        assert_eq!(sample(7, 4)[3], 0);
        assert_eq!(sample(6, 14)[3], 0);
        let left = sample(11, 14);
        let overlap = sample(17, 14);
        assert!(left[0] > left[2]);
        assert!(overlap[2] > overlap[0]);
        assert!(left[3].abs_diff(128) <= 2);
        assert_eq!(left[3], overlap[3]);
    }
    #[test]
    fn native_images_keep_layout_bounds_and_local_clips_after_encoding() {
        use forma_model::{NativeAsset, PlayerProfile};
        let mut atlas = Atlas::default();
        let root = Node::<()>::stack("root")
            .child(
                Node::image(
                    "head",
                    NativeAsset::PlayerHead {
                        profile: PlayerProfile {
                            name: Some("Alex".into()),
                            uuid: None,
                        },
                        hat: true,
                    },
                )
                .size(28, 28)
                .at(10, 10)
                .dynamic(),
            )
            .child(Node::new("clip").size(100, 80).draw(|p| {
                p.clip(Rect::new(50, 10, 35, 40), |p| {
                    p.image(
                        Rect::new(50, 10, 40, 40),
                        NativeAsset::item("minecraft:item/apple"),
                    )
                });
            }));
        let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, root).unwrap();
        atlas.seal();
        let bundle = PreviewBundle::from_atlas(&atlas).unwrap();
        let raster = Rasterizer::new(&bundle);
        let alpha = |f: &CanvasFrame<()>, x, y| {
            raster
                .rasterize_canvas(f, Rect::new(x, y, 1, 1), RasterOptions::default())
                .unwrap()[3]
        };
        for (x, y, a) in [
            (9, 10, 0),
            (10, 10, 255),
            (37, 37, 255),
            (38, 37, 0),
            (50, 10, 255),
            (84, 49, 255),
            (85, 49, 0),
        ] {
            assert_eq!(alpha(&frame, x, y), a, "at {x},{y}");
        }
        let faded = frame
            .patched(atlas.index(), FramePatch::default().opacity("head", 128))
            .unwrap();
        assert!(alpha(&faded, 20, 20).abs_diff(128) <= 2);
    }

    #[test]
    fn viewport_quad_keeps_exact_alpha_and_partial_redraws_after_sealing() {
        let mut atlas = Atlas::default();
        let view = Node::<()>::stack("root")
            .size(960, 540)
            .child(
                Node::new("shade")
                    .size(960, 540)
                    .dynamic()
                    .draw(|p| p.backdrop(Rgba::rgba(0x123456, 112))),
            )
            .child(Node::new("panel").size(5, 5).bg_rgb(0xffffff));
        let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, view).unwrap();
        atlas.seal();
        let bundle = PreviewBundle::from_atlas(&atlas).unwrap();
        let raster = Rasterizer::new(&bundle);
        let faded = frame
            .patched(atlas.index(), FramePatch::default().opacity("shade", 128))
            .unwrap();
        for vp in PreviewViewport::ALL {
            let bounds = vp.bounds();
            for (frame, expected) in [(&frame, 112), (&faded, 56)] {
                let pixel = |x, y| {
                    raster
                        .rasterize_viewport(
                            frame,
                            vp,
                            Rect::new(x, y, 1, 1),
                            RasterOptions::default(),
                        )
                        .unwrap()
                };
                for [x, y] in [
                    [bounds.width - 1, 0],
                    [bounds.width - 1, bounds.height - 1],
                    [0, bounds.height - 1],
                ] {
                    assert_eq!(pixel(x, y)[..4], [18, 52, 86, expected]);
                }
                assert_eq!(pixel(vp.fitted().left, vp.fitted().top)[..4], [255; 4]);
            }
        }
    }

    #[test]
    fn independent_overlay_anchors_and_projected_tiles_share_one_stream() {
        use std::convert::Infallible;
        let mut atlas = Atlas::default();
        let anchored = |anchor, color| {
            HudPlacement {
                anchor,
                ..Default::default()
            }
            .place(Node::<Infallible>::new("tile").size(6, 6).bg_rgb(color))
            .unwrap()
        };
        let root = Node::stack("root")
            .size(960, 540)
            .draw(|p| {
                p.viewport(ViewportFit::Fill, |p| {
                    p.fill(Rect::new(0, 0, 480, 540), 0x110000);
                    p.fill(Rect::new(480, 0, 480, 540), 0x220000);
                })
            })
            .child(anchored(Anchor::TopLeft, 0xaa0000).scoped("left"))
            .child(anchored(Anchor::BottomRight, 0xbb0000).scoped("right"));
        let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, root).unwrap();
        let bundle = PreviewBundle::from_atlas(&atlas).unwrap();
        for vp in PreviewViewport::ALL {
            let screen = vp.bounds();
            for (x, y, r) in [
                (0, 0, 0xaa),
                (screen.width - 1, screen.height - 1, 0xbb),
                (screen.width / 2 - 1, 0, 0x11),
                (screen.width / 2, 0, 0x22),
            ] {
                let bytes = Rasterizer::new(&bundle)
                    .rasterize_viewport(&frame, vp, Rect::new(x, y, 1, 1), RasterOptions::default())
                    .unwrap();
                assert!(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|&p| p == [r, 0, 0, 255]),
                    "{vp:?} ({x},{y}) {bytes:?}"
                );
            }
        }
    }
}

//! A pixel request owns only immutable drawing data and the selected visual options.

use super::PreviewSession;
use crate::{
    PreviewApp, PreviewBundle, PreviewError, PreviewSurface, RasterOptions, Rasterizer,
    WORLD_ALPHA_CUTOFF,
    raster::{WorldFocus, canvas_len},
};
use forma_model::Rect;
use forma_render::{FlatMetrics, GlyphStream};
use std::sync::Arc;

enum Drawing {
    Single(Arc<GlyphStream>),
    World {
        planes: Arc<[forma_render::WorldPlane]>,
        focus: Option<WorldFocus>,
    },
}

pub(crate) struct PixelRequest {
    bundle: Arc<PreviewBundle>,
    drawing: Drawing,
    canvas: Rect,
    pub(crate) region: Rect,
    options: RasterOptions,
    pub(crate) size: usize,
}

impl PixelRequest {
    fn render(&self) -> Result<Vec<u8>, PreviewError> {
        let mut image = vec![0; self.size];
        self.draw(self.region, &mut image)?;
        Ok(image)
    }

    pub(crate) fn draw(&self, region: Rect, image: &mut [u8]) -> Result<(), PreviewError> {
        let raster = Rasterizer::new(&self.bundle);
        match &self.drawing {
            Drawing::Single(stream) => raster.composite_stream_into(
                image,
                stream,
                self.canvas,
                region,
                FlatMetrics::Dialog.stride(),
                self.options,
            ),
            Drawing::World { planes, focus } => raster.composite_world_into(
                image,
                planes,
                self.canvas,
                region,
                focus.as_ref(),
                self.options,
            ),
        }
    }
}

impl<A: PreviewApp> PreviewSession<A> {
    /// Render the entire published surface, or return an empty buffer for a form.
    ///
    /// # Errors
    ///
    /// Reports invalid bounds and unresolved drawing resources.
    pub fn pixels_hd(&self) -> Result<Vec<u8>, String> {
        let Some((width, height)) = self.scene.as_ref().and_then(PreviewSurface::dimensions) else {
            return Ok(Vec::new());
        };
        self.pixels(0, 0, width, height)
    }

    /// Render a logical region as tightly packed high-density RGBA bytes.
    ///
    /// # Errors
    ///
    /// Reports missing frames, invalid bounds and unresolved drawing resources.
    pub fn pixels(&self, x: u16, y: u16, width: u16, height: u16) -> Result<Vec<u8>, String> {
        self.pixel_request(Rect::new(x.into(), y.into(), width.into(), height.into()))?
            .render()
            .map_err(|error| error.to_string())
    }

    /// Render into a reusable RGBA slice, clearing the previous pixels first.
    ///
    /// Give the region in logical pixels. The slice must contain exactly
    /// `width * height * DENSITY * DENSITY * 4` bytes.
    ///
    /// # Errors
    ///
    /// A missing frame, invalid bounds or incorrect slice length leaves the
    /// destination untouched. A drawing error can leave a partial image.
    pub fn pixels_into(&self, region: Rect, image: &mut [u8]) -> Result<(), String> {
        self.viewport_pixels_into(region, image, crate::PreviewViewport::default())
    }
    /// Render a viewport region into a reusable output buffer.
    ///
    /// # Errors
    /// Returns an error for an invalid region, buffer size or missing frame.
    pub fn viewport_pixels_into(
        &self,
        region: Rect,
        image: &mut [u8],
        viewport: crate::PreviewViewport,
    ) -> Result<(), String> {
        let request = self.viewport_request(region, viewport)?;
        if image.len() != request.size {
            return Err(PreviewError::InvalidBounds.to_string());
        }
        image.fill(0);
        request
            .draw(region, image)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn pixel_request(&self, region: Rect) -> Result<PixelRequest, String> {
        self.viewport_request(region, crate::PreviewViewport::default())
    }
    pub(crate) fn viewport_request(
        &self,
        region: Rect,
        viewport: crate::PreviewViewport,
    ) -> Result<PixelRequest, String> {
        let surface = self.scene.as_ref().ok_or("missing frame")?;
        let (width, height) = surface.dimensions().ok_or("missing frame")?;
        let canvas = if matches!(surface, PreviewSurface::Screen(_) | PreviewSurface::Hud(_)) {
            viewport.bounds()
        } else {
            Rect::new(0, 0, width.into(), height.into())
        };
        let size = canvas_len(canvas, region).map_err(|error| error.to_string())?;
        let mut options = RasterOptions {
            elapsed_secs: self.app.elapsed().as_secs_f64(),
            carrier_grid: self.carrier_grid,
            alpha_cutoff: None,
        };
        let drawing = match surface {
            PreviewSurface::Screen(frame) | PreviewSurface::Hud(frame) => {
                Drawing::Single(frame.shared_stream())
            }
            PreviewSurface::NativeDialog(frame) => Drawing::Single(frame.shared_stream()),
            PreviewSurface::WorldPanel(frame) => {
                options.alpha_cutoff = self.world_alpha_cutoff.then_some(WORLD_ALPHA_CUTOFF);
                let focus = Rasterizer::new(&self.bundle)
                    .prepare_focus(frame, self.world_hover)
                    .map_err(|error| error.to_string())?;
                Drawing::World {
                    planes: frame.shared_planes(),
                    focus,
                }
            }
            PreviewSurface::NativeForm(_) => return Err("missing frame".into()),
        };
        Ok(PixelRequest {
            bundle: Arc::clone(&self.bundle),
            drawing,
            canvas,
            region,
            options,
            size,
        })
    }
}

#[cfg(all(test, feature = "build"))]
mod tests {
    use super::*;
    use crate::Workbench;
    use forma_model::{DENSITY, Node, Profile};

    #[test]
    fn captured_world_focus_survives_hover_changes_across_bands() {
        let mut session = Workbench::new("Focus")
            .interactive_world_panel(
                "board",
                "Board",
                Profile::new(100, 60),
                || {
                    Node::stack("root")
                        .child(Node::new("control").at(20, 15).size(42, 30).on_click(()))
                },
                |_, _| Ok(()),
            )
            .into_session()
            .unwrap();
        let mut state: serde_json::Value =
            serde_json::from_str(&session.render().unwrap()).unwrap();
        let generation = serde_json::from_value(state["generation"].take()).unwrap();
        session
            .set_world_hover(generation, Some(crate::WorldHover::Control(0)))
            .unwrap();
        let request = session.pixel_request(Rect::new(0, 0, 100, 60)).unwrap();
        let expected = session.pixels_hd().unwrap();
        session.set_world_hover(generation, None).unwrap();
        assert!(session.pixels_hd().unwrap() != expected);
        let mut bands = vec![0; request.size];
        for (index, band) in bands.chunks_exact_mut(request.size / 2).enumerate() {
            request
                .draw(Rect::new(0, index as i32 * 30, 100, 30), band)
                .unwrap();
            assert!(band.iter().any(|&value| value != 0));
        }
        assert!(bands == expected);
    }

    #[test]
    fn borrowed_output_clears_old_pixels_and_rejects_bad_destinations_before_writing() {
        let mut session = Workbench::new("Borrowed")
            .hud(
                "hud",
                "HUD",
                forma_render::HudPlacement {
                    anchor: forma_render::Anchor::TopLeft,
                    ..Default::default()
                },
                || Node::new("tile").size(9, 7).bg_rgb(0x123456),
            )
            .world_panel("world", "World", Profile::new(64, 48), || {
                Node::new("empty")
            })
            .into_session()
            .unwrap();
        let region = Rect::new(2, 1, 20, 12);
        let mut dst = vec![77; 20 * 12 * usize::from(DENSITY).pow(2) * 4];
        assert!(session.pixels_into(region, &mut dst).is_err());
        session.render().unwrap();
        for invalid in [
            Rect::new(-1, 0, 20, 12),
            Rect::new(0, 0, 0, 12),
            Rect::new(0, 0, i32::MAX, i32::MAX),
        ] {
            assert!(session.pixels_into(invalid, &mut dst).is_err());
        }
        assert!(session.pixels_into(region, &mut dst[1..]).is_err());
        assert!(dst.iter().all(|&b| b == 77));
        session.pixels_into(region, &mut dst).unwrap();
        assert_eq!(dst, session.pixels(2, 1, 20, 12).unwrap());
        assert!(dst.iter().any(|&b| b != 0));
        session.open(1).unwrap();
        session.render().unwrap();
        session.pixels_into(region, &mut dst).unwrap();
        assert!(dst.iter().all(|&b| b == 0));
    }
}

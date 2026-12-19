use super::Pass;
use forma_model::{
    Align, Background, Corners, EngineError, Fill, ImageSource, NineSliceSource, Paint, Path, Rect,
    Rgba, Stroke, Style, Typography, VectorGraphic,
};
use forma_scene::{DrawOp, Primitive, native_metrics};
use std::sync::Arc;

fn push_primitive(list: &mut Vec<Primitive>, node: usize, bounds: Rect, clip: Rect, op: DrawOp) {
    if bounds.width <= 0 || bounds.height <= 0 || bounds.intersect(clip).is_none() {
        return;
    }
    list.push(Primitive {
        local_clip: false,
        options: Default::default(),
        node,
        bounds,
        clip,
        op,
    });
}

fn fill_corners_op(bounds: Rect, rgba: Rgba, corners: Corners) -> DrawOp {
    if corners == Corners::ZERO && rgba.alpha() == 255 {
        return DrawOp::Fill(rgba.rgb_bits());
    }
    let local = Rect::new(0, 0, bounds.width, bounds.height);
    let path = Arc::new(Path::rounded_rect(local, corners));
    let graphic = VectorGraphic::new(bounds.width as f32, bounds.height as f32).push(
        forma_model::VectorCommand::Fill {
            path,
            fill: Fill::argb(rgba.0),
        },
    );
    DrawOp::Vector {
        graphic: Arc::new(graphic),
        rounded_fill: corners
            .uniform_radius()
            .filter(|radius| *radius > 0 && rgba.alpha() == 255)
            .map(|radius| (radius, rgba.rgb_bits())),
    }
}

fn opaque_rounded_fill(graphic: &VectorGraphic, bounds: Rect) -> Option<(u16, u32)> {
    let [forma_model::VectorCommand::Fill { path, fill }] = graphic.commands.as_slice() else {
        return None;
    };
    let forma_model::VectorPaint::Solid(argb) = fill.paint else {
        return None;
    };
    if argb >> 24 != 255
        || graphic.view_box
            != [
                forma_model::Fx::ZERO,
                forma_model::Fx::ZERO,
                forma_model::Fx::from_i32(bounds.width),
                forma_model::Fx::from_i32(bounds.height),
            ]
    {
        return None;
    }
    let Some(forma_model::PathCmd::MoveTo([x, y])) = path.0.first() else {
        return None;
    };
    if y.0 != 0 || x.0 % forma_model::Fx::SCALE != 0 {
        return None;
    }
    let radius = u16::try_from(x.0 / forma_model::Fx::SCALE).ok()?;
    let local = Rect::new(0, 0, bounds.width, bounds.height);
    (*path.as_ref() == Path::rounded_rect(local, Corners::uniform(radius)))
        .then_some((radius, argb & 0xff_ffff))
}

impl Pass<'_, '_, '_> {
    pub(super) fn background(
        &mut self,
        node: usize,
        bounds: Rect,
        clip: Rect,
        parent_clip: Rect,
        style: &Style,
    ) -> Result<(), EngineError> {
        if bounds.width <= 0 || bounds.height <= 0 {
            return Ok(());
        }
        if let Some(shadow) = style.appearance.shadow
            && !shadow.color.is_transparent()
        {
            let shadow_bounds = Rect::new(
                bounds.left.saturating_add(i32::from(shadow.offset[0])),
                bounds.top.saturating_add(i32::from(shadow.offset[1])),
                bounds.width,
                bounds.height,
            );
            let op = fill_corners_op(shadow_bounds, shadow.color, style.appearance.corners);
            push_primitive(
                &mut self.result.display_list,
                node,
                shadow_bounds,
                parent_clip,
                op,
            );
        }

        let start = self.result.display_list.len();
        if let Some(background) = &style.appearance.background {
            match background {
                Background::Solid(rgba) if !rgba.is_transparent() => {
                    let op = fill_corners_op(bounds, *rgba, style.appearance.corners);
                    push_primitive(&mut self.result.display_list, node, bounds, clip, op);
                }
                Background::Solid(_) => {}
                Background::Gradient(gradient) => {
                    let local = Rect::new(0, 0, bounds.width, bounds.height);
                    let path = Arc::new(Path::rounded_rect(local, style.appearance.corners));
                    let graphic = VectorGraphic::new(bounds.width as f32, bounds.height as f32)
                        .push(forma_model::VectorCommand::Fill {
                            path,
                            fill: Fill::gradient(gradient.clone()),
                        });
                    push_primitive(
                        &mut self.result.display_list,
                        node,
                        bounds,
                        clip,
                        DrawOp::Vector {
                            graphic: Arc::new(graphic),
                            rounded_fill: None,
                        },
                    );
                }
                Background::Image(image) => project_image(
                    self.result,
                    node,
                    bounds,
                    clip,
                    (&image.source, &image.style, &image.fit),
                    self.solver.engine.surface,
                )?,
                Background::NineSlice {
                    source,
                    border,
                    tint,
                } => {
                    let op = match source {
                        NineSliceSource::Sprite(sprite) => DrawOp::NineSlice {
                            sprite: sprite.clone(),
                            border: *border,
                            color: *tint,
                        },
                        NineSliceSource::Image(image) => DrawOp::ImageNineSlice {
                            name: image.name.to_string(),
                            border: *border,
                            tint: *tint,
                        },
                    };
                    push_primitive(&mut self.result.display_list, node, bounds, clip, op);
                }
            }
        }

        for item in &mut self.result.display_list[start..] {
            item.options.fit = style.appearance.background_viewport;
        }
        if let Some(border) = style.appearance.border
            && border.width > 0
            && !border.color.is_transparent()
        {
            if style.appearance.corners == Corners::ZERO && border.color.alpha() == 255 {
                let w = i32::from(border.width)
                    .min(bounds.width / 2)
                    .min(bounds.height / 2);
                if w > 0 {
                    let rgb = border.color.rgb_bits();
                    for top in [bounds.top, bounds.bottom() - w] {
                        push_primitive(
                            &mut self.result.display_list,
                            node,
                            Rect {
                                top,
                                height: w,
                                ..bounds
                            },
                            clip,
                            DrawOp::Fill(rgb),
                        );
                    }
                    for left in [bounds.left, bounds.right() - w] {
                        push_primitive(
                            &mut self.result.display_list,
                            node,
                            Rect::new(left, bounds.top + w, w, bounds.height - 2 * w),
                            clip,
                            DrawOp::Fill(rgb),
                        );
                    }
                }
            } else {
                let inset = f32::from(border.width) * 0.5;
                let bw = bounds.width as f32;
                let bh = bounds.height as f32;
                let path = Arc::new(Path::rounded_rect(
                    Rect::new(
                        inset.floor() as i32,
                        inset.floor() as i32,
                        (bw - f32::from(border.width)).max(1.0).round() as i32,
                        (bh - f32::from(border.width)).max(1.0).round() as i32,
                    ),
                    style.appearance.corners,
                ));
                let graphic = VectorGraphic::new(bw, bh).push(forma_model::VectorCommand::Stroke {
                    path,
                    stroke: Stroke::argb(f32::from(border.width), border.color.0),
                });
                push_primitive(
                    &mut self.result.display_list,
                    node,
                    bounds,
                    clip,
                    DrawOp::Vector {
                        graphic: Arc::new(graphic),
                        rounded_fill: None,
                    },
                );
            }
        }
        Ok(())
    }

    pub(super) fn paint(
        &mut self,
        node: usize,
        typography: &Typography,
        justify: Align,
        paint: &Paint,
        mut bounds: Rect,
        clip: Rect,
    ) -> Result<(), EngineError> {
        let op = match paint {
            Paint::StaticLayer(target) => {
                let layer = self
                    .solver
                    .engine
                    .layers
                    .and_then(|layers| layers.get(target.name.as_ref()))
                    .ok_or_else(|| {
                        EngineError::Layout(format!("unknown static layer '{}'", target.name))
                    })?;
                return layer.place(target, node, bounds, clip, &mut self.result.display_list);
            }
            Paint::Image { source, style, fit } => {
                return project_image(
                    self.result,
                    node,
                    bounds,
                    clip,
                    (source, style, fit),
                    self.solver.engine.surface,
                );
            }
            Paint::Mask { alpha, color } => DrawOp::Mask {
                alpha: Arc::clone(alpha),
                color: *color,
            },
            Paint::Vector { graphic, fit } => {
                let [vw, vh] = graphic.view_box_size();
                bounds = fit.resolve(bounds, vw, vh);
                if bounds.intersect(clip).is_none() {
                    return Ok(());
                }
                let rounded_fill = opaque_rounded_fill(graphic, bounds);
                if let Some((0, color)) = rounded_fill {
                    DrawOp::Fill(color)
                } else {
                    DrawOp::Vector {
                        graphic: Arc::clone(graphic),
                        rounded_fill,
                    }
                }
            }
            Paint::Text(rich) => {
                return crate::rich::TextBox {
                    node,
                    bounds,
                    clip,
                    justify,
                }
                .paint(self.solver.engine, rich, typography, self.result);
            }
        };
        push_primitive(&mut self.result.display_list, node, bounds, clip, op);
        Ok(())
    }
}

impl Pass<'_, '_, '_> {
    // Reuse the measured rectangles, including the original text line width.
    // No variant participates in measurement, picking or child traversal.
    pub(super) fn state_paint(
        &mut self,
        node: usize,
        view: &forma_model::Node,
        skin: &forma_model::Skin,
        [bounds, clip, parent_clip, origin, inner]: [Rect; 5],
    ) -> Result<forma_scene::StatePaint, EngineError> {
        let mut states = forma_scene::StatePaint {
            owner: skin.owner.clone(),
            transition: skin.transition,
            sprites: Vec::new(),
            slots: [0; 8],
            alternatives: Vec::new(),
        };
        let mut unique = vec![forma_model::PaintPatch::default()];
        for mask in 1..8 {
            let patch = skin.patch(mask);
            if let Some(slot) = unique.iter().position(|other| other == &patch) {
                states.slots[usize::from(mask)] = slot as u8;
                continue;
            }
            let mut style = view.style.clone();
            let mut paint = view.paint.clone();
            patch.apply(&mut style, &mut paint, &skin.inherited);
            let start = self.result.display_list.len();
            let lines = self.result.layout.lines.len();
            self.background(node, bounds, clip, parent_clip, &style)?;
            if let (Some(paint), Some(visible)) = (paint, origin.intersect(inner)) {
                self.paint(
                    node,
                    &style.typography,
                    style.justify,
                    &paint,
                    origin,
                    visible,
                )?;
            }
            self.result.layout.lines.truncate(lines);
            states.slots[usize::from(mask)] = unique.len() as u8;
            states.alternatives.push((
                self.result.display_list.split_off(start),
                patch.opacity.unwrap_or(255),
            ));
            if let Some(source @ ImageSource::Animated { fps: 1.., .. }) = &patch.image
                && source.frames().is_some_and(|f| f.len() > 1)
            {
                states.sprites.push((unique.len() as u8, source.clone()));
            }
            unique.push(patch);
        }
        Ok(states)
    }
}

pub(crate) fn project_image(
    out: &mut forma_scene::Projection,
    node: usize,
    mut bounds: Rect,
    clip: Rect,
    (source, style, fit): (
        &ImageSource,
        &forma_model::ImageStyle,
        &forma_model::ImageFit,
    ),
    surface: Option<forma_model::Capabilities>,
) -> Result<(), EngineError> {
    let Some(clip) = bounds.intersect(clip) else {
        return Ok(());
    };
    let op = match source {
        ImageSource::Native { asset, fallback } => {
            bounds = style.place(
                *fit,
                bounds,
                native_metrics::ASSET_SIZE,
                native_metrics::ASSET_SIZE,
            );
            let Some(visible) = bounds.intersect(clip) else {
                return Ok(());
            };
            let dialog = matches!(
                surface,
                Some(
                    forma_model::Capabilities::NATIVE_DIALOG
                        | forma_model::Capabilities::LIVE_NATIVE_DIALOG
                )
            );
            let world = surface == Some(forma_model::Capabilities::WORLD_PANEL);
            let cropped = visible != bounds;
            let one_edge = (visible.width == bounds.width
                && (visible.top == bounds.top || visible.bottom() == bounds.bottom()))
                || (visible.height == bounds.height
                    && (visible.left == bounds.left || visible.right() == bounds.right()));
            let needs_artwork = style.tint != 0xffffff
                || style.source.is_some()
                || (dialog && (bounds.width != 8 || bounds.height != 8))
                || (cropped
                    && (world
                        || dialog
                        || !one_edge
                        || bounds.width != bounds.height
                        || bounds.width > 511));
            if needs_artwork && let Some(art) = fallback {
                let alternate = art.source();
                return project_image(
                    out,
                    node,
                    bounds,
                    clip,
                    (&alternate, style, &forma_model::ImageFit::Fill),
                    surface,
                );
            }
            if style.tint != 0xffffff || style.source.is_some() {
                return Err(EngineError::Unavailable(
                    "native image sampling requires fallback artwork",
                ));
            }
            DrawOp::NativeAsset(asset.clone())
        }
        ImageSource::Vector(graphic) => {
            let [w, h] = graphic.view_box_size();
            bounds = style.place(*fit, bounds, w, h);
            let mut graphic = Arc::clone(graphic);
            if style.tint != 0xffffff {
                Arc::make_mut(&mut graphic).multiply_tint(style.tint);
            }
            DrawOp::Vector {
                graphic,
                rounded_fill: None,
            }
        }
        ImageSource::Static(image) => {
            let (src_w, src_h) = style.source.map_or_else(
                || (i32::from(image.width), i32::from(image.height)),
                |r| (r.width, r.height),
            );
            bounds = style.place(*fit, bounds, src_w, src_h);
            if bounds.intersect(clip).is_none() {
                return Ok(());
            }
            DrawOp::Image {
                name: image.name.to_string(),
                source: style.source,
                tint: style.tint,
            }
        }
        ImageSource::Sprite(name) => DrawOp::Sprite(name.clone(), style.tint),
        ImageSource::NineSlice { source, border } => match source {
            NineSliceSource::Sprite(sprite) => DrawOp::NineSlice {
                sprite: sprite.clone(),
                border: *border,
                color: style.tint,
            },
            NineSliceSource::Image(image) => DrawOp::ImageNineSlice {
                name: image.name.to_string(),
                border: *border,
                tint: style.tint,
            },
        },
        ImageSource::Animated { sheet, .. } => {
            let mut frames = source.frames().ok_or_else(|| {
                EngineError::Layout(format!("invalid image frame grid for {}", sheet.name))
            })?;
            let first = frames
                .next()
                .ok_or(EngineError::InvalidState("empty image frame grid"))?;
            bounds = style.place(*fit, bounds, first.width, first.height);
            if bounds.intersect(clip).is_none() {
                return Ok(());
            }
            let frame = |source| DrawOp::Image {
                name: sheet.name.to_string(),
                source: Some(source),
                tint: style.tint,
            };
            for crop in frames {
                push_primitive(&mut out.preload, node, bounds, clip, frame(crop));
            }
            frame(first)
        }
    };
    push_primitive(&mut out.display_list, node, bounds, clip, op);
    Ok(())
}

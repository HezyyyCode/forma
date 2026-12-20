use super::Pass;
use forma_model::{
    Align, Background, Corners, EngineError, Fill, ImageSource, Paint, Path, Rect, Rgba, Stroke,
    Style, Typography, VectorGraphic,
};
use forma_scene::{DrawOp, Primitive};
use std::sync::Arc;

fn push_primitive(list: &mut Vec<Primitive>, node: usize, bounds: Rect, clip: Rect, op: DrawOp) {
    if bounds.width <= 0 || bounds.height <= 0 || bounds.intersect(clip).is_none() {
        return;
    }
    list.push(Primitive {
        scope: None,
        unsupported: None,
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
        let preload = self.result.preload.len();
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
                Background::Image(image) => project_image(self.result, node, bounds, clip, image)?,
            }
        }

        for item in self.result.display_list[start..]
            .iter_mut()
            .chain(&mut self.result.preload[preload..])
        {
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
        bounds: Rect,
        clip: Rect,
    ) -> Result<(), EngineError> {
        let op = match paint {
            Paint::Group(..) => {
                return Err(EngineError::Unsupported {
                    surface: "drawing patch",
                    feature: "paint groups must be recorded in a display list",
                    node: node.to_string(),
                });
            }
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
            Paint::Image(spec) => {
                return project_image(self.result, node, bounds, clip, spec);
            }
            Paint::Mask { alpha, color } => DrawOp::Mask {
                alpha: Arc::clone(alpha),
                color: *color,
            },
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
    spec: &forma_model::ImageSpec,
) -> Result<(), EngineError> {
    let source = spec.source();
    spec.validate()?;
    let Some(clip) = bounds.intersect(clip) else {
        return Ok(());
    };
    bounds = spec.place(bounds)?;
    if bounds.intersect(clip).is_none() {
        return Ok(());
    }
    let emit = |list: &mut Vec<Primitive>, op| {
        push_primitive(list, node, bounds, clip, op);
        if let Some(item) = list.last_mut() {
            item.unsupported = Some(spec.unsupported_policy())
        }
    };
    if let Some(p) = source.pixels() {
        emit(
            &mut out.display_list,
            DrawOp::Image {
                image: p.resource().clone(),
                source: p
                    .region()
                    .ok_or(EngineError::InvalidState("invalid frame"))?,
                sampling: p.sampling(),
                animation: p.animation().map(|_| Arc::new(p.clone())),
                tint: spec.tint_rgb(),
            },
        );
        return Ok(());
    }
    let op = match source {
        ImageSource::Native(asset) => DrawOp::NativeAsset {
            asset: Box::new(asset.clone()),
            tint: spec.tint_rgb(),
        },
        ImageSource::Vector(graphic) => {
            let mut graphic = Arc::clone(graphic);
            if spec.tint_rgb() != 0xffffff {
                Arc::make_mut(&mut graphic).multiply_tint(spec.tint_rgb());
            }
            let rounded_fill = opaque_rounded_fill(&graphic, bounds);
            if let Some((0, color)) = rounded_fill {
                DrawOp::Fill(color)
            } else {
                DrawOp::Vector {
                    graphic,
                    rounded_fill,
                }
            }
        }
        ImageSource::Pixels(_) => unreachable!(),
    };
    emit(&mut out.display_list, op);
    Ok(())
}

/// Bake only homogeneous, resolved paths. Mixed groups keep their runtime scope.
pub(super) fn bake_group(
    items: &mut Vec<Primitive>,
    start: usize,
    group: &Arc<forma_scene::PaintScope>,
) -> Result<(), EngineError> {
    use forma_model::{FillRule, GroupEffect, VectorCommand};
    let run = &items[start..];
    let Some(first) = run.first() else {
        return Ok(());
    };
    if matches!(group.effect, GroupEffect::Opacity(_))
        || run.iter().any(|i| {
            !i.scope.as_ref().is_some_and(|s| Arc::ptr_eq(s, group))
                || i.options != first.options
                || i.unsupported != first.unsupported
                || !matches!(i.op, DrawOp::Vector { .. } | DrawOp::Fill(_))
        })
    {
        return Ok(());
    }
    let origin = group.bounds;
    let local = |r: Rect| Rect::new(r.left - origin.left, r.top - origin.top, r.width, r.height);
    let mut commands = Vec::with_capacity(run.len());
    for item in run {
        let bounds = local(item.bounds);
        let cmd = match &item.op {
            DrawOp::Fill(rgb) => VectorCommand::Fill {
                path: Arc::new(Path::rect(bounds)),
                fill: Fill::solid(*rgb),
            },
            DrawOp::Vector { graphic, .. } => VectorCommand::Transform {
                transform: graphic.view_box_transform(bounds)?,
                commands: graphic.commands.clone(),
            },
            _ => unreachable!(),
        };
        commands.push(VectorCommand::Clip {
            path: Arc::new(Path::rect(local(item.clip))),
            rule: FillRule::NonZero,
            commands: vec![cmd],
        });
    }
    let area = local(origin);
    let (rect, command) = match &group.effect {
        GroupEffect::Transform(t) => (
            t.bounds(area)?,
            VectorCommand::Transform {
                transform: *t,
                commands,
            },
        ),
        GroupEffect::Clip(path, rule) => (
            area,
            VectorCommand::Clip {
                path: Arc::clone(path),
                rule: *rule,
                commands,
            },
        ),
        GroupEffect::Opacity(_) => unreachable!(),
    };
    let bounds = Rect::new(
        origin.left.saturating_add(rect.left),
        origin.top.saturating_add(rect.top),
        rect.width,
        rect.height,
    );
    let mut result = first.clone();
    items.truncate(start);
    if let Some(clip) = bounds.intersect(group.clip) {
        let graphic = VectorGraphic::with_view_box(
            rect.left as f32,
            rect.top as f32,
            rect.width as f32,
            rect.height as f32,
        )
        .push(command);
        result.bounds = bounds;
        result.clip = clip;
        result.scope = group.parent.clone();
        result.local_clip = false;
        result.op = DrawOp::Vector {
            graphic: Arc::new(graphic),
            rounded_fill: None,
        };
        items.push(result);
    }
    Ok(())
}

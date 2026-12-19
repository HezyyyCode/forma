//! Preserve draw order across vector scopes and other display-list entries.
use super::{Painter, Scope};
use crate::{Affine2, FillRule, ImageFit, Paint, Path, Rect, VectorCommand, VectorGraphic};
use std::sync::Arc;

enum Group {
    Transform(Affine2),
    Clip(Arc<Path>, FillRule),
}

impl Group {
    fn wrap(&self, commands: Vec<VectorCommand>) -> VectorCommand {
        match self {
            Self::Transform(transform) => VectorCommand::Transform {
                transform: *transform,
                commands,
            },
            Self::Clip(path, rule) => VectorCommand::Clip {
                path: Arc::clone(path),
                rule: *rule,
                commands,
            },
        }
    }
}

// Convert only within a vector scope. The ordinary painter keeps live assets.
fn vector_image(draw: &mut crate::Draw) {
    let Paint::Image { source, style, fit } = &draw.paint else {
        return;
    };
    let (graphic, dimensions) = match source {
        crate::ImageSource::Vector(g) => (g, g.view_box_size()),
        crate::ImageSource::Native {
            fallback: Some(crate::ImageFallback::Vector(g)),
            ..
        } => (g, [8, 8]),
        _ => return,
    };
    let mut graphic = Arc::clone(graphic);
    if style.tint != 0xffffff {
        Arc::make_mut(&mut graphic).multiply_tint(style.tint);
    }
    let outer = draw.bounds;
    draw.bounds = style.place(*fit, outer, dimensions[0], dimensions[1]);
    draw.clip = Some(
        draw.clip
            .map_or(outer, |clip| clip.intersect(outer).unwrap_or_default()),
    );
    draw.paint = Paint::Vector {
        graphic,
        fit: ImageFit::Fill,
    };
}

impl Painter<'_> {
    /// Multiply the opacity of vector fills and strokes in this scope.
    /// Text, bitmaps and other non-vector draws keep their original appearance.
    pub fn opacity(&mut self, alpha: u8, record: impl FnOnce(&mut Painter<'_>)) {
        let start = self.draws.len();
        record(self);
        if alpha != 255 {
            for draw in &mut self.draws[start..] {
                vector_image(draw);
                if let Paint::Vector { graphic, .. } = &mut draw.paint {
                    Arc::make_mut(graphic).multiply_opacity(alpha);
                }
            }
        }
    }

    /// Transform vector commands in the local coordinates of `bounds`.
    /// Other draws retain their positions and ordering in the parent scope.
    pub fn transform(
        &mut self,
        bounds: Rect,
        transform: Affine2,
        record: impl FnOnce(&mut Painter<'_>),
    ) {
        self.group(bounds, &Group::Transform(transform), record);
    }

    /// Clip vector commands to a local path. Other draws use the rectangular
    /// clip of `bounds` in addition to any inherited clipping.
    pub fn clip_path(
        &mut self,
        bounds: Rect,
        path: Arc<Path>,
        rule: FillRule,
        record: impl FnOnce(&mut Painter<'_>),
    ) {
        self.group(bounds, &Group::Clip(path, rule), record);
    }

    fn group(&mut self, bounds: Rect, group: &Group, record: impl FnOnce(&mut Painter<'_>)) {
        let mut inner = Vec::new();
        record(&mut Painter {
            draws: &mut inner,
            scope: Scope {
                effect: self.scope.effect,
                viewport_fit: self.scope.viewport_fit,
                ..Scope::default()
            },
        });

        // Only adjacent vector draws with the same effect form a single graphic.
        let mut commands = Vec::new();
        let mut effect = (self.scope.viewport_fit, self.scope.effect);
        let flush = |painter: &mut Painter<'_>, commands: &mut Vec<_>, (fit, effect)| {
            if !commands.is_empty() {
                let graphic = VectorGraphic::new(bounds.width as f32, bounds.height as f32)
                    .push(group.wrap(std::mem::take(commands)));
                painter.replay_draw(None, fit, effect, |p| {
                    p.vector(bounds, Arc::new(graphic), ImageFit::Fill)
                });
            }
        };
        for mut draw in inner {
            vector_image(&mut draw);
            let Paint::Vector { graphic, fit } = draw.paint else {
                flush(self, &mut commands, effect);
                let emit = |p: &mut Painter<'_>| {
                    p.replay_draw(draw.clip, draw.viewport_fit, draw.effect, |p| {
                        p.push(draw.bounds, draw.paint, draw.typography);
                    });
                };
                match group {
                    Group::Transform(_) => emit(self),
                    Group::Clip(..) => self.clip(bounds, emit),
                }
                continue;
            };
            if effect != (draw.viewport_fit, draw.effect) {
                flush(self, &mut commands, effect);
                effect = (draw.viewport_fit, draw.effect);
            }
            let [width, height] = graphic.view_box_size();
            let fitted = fit.resolve(draw.bounds, width, height);
            if fitted.width <= 0 || fitted.height <= 0 {
                continue;
            }
            let Ok(transform) = graphic.view_box_transform(fitted) else {
                continue;
            };
            let mut local = Arc::unwrap_or_clone(graphic).commands;
            if transform != Affine2::IDENTITY {
                local = vec![VectorCommand::Transform {
                    transform,
                    commands: local,
                }];
            }
            if let Some(clip) = draw.clip {
                commands.push(VectorCommand::Clip {
                    path: Arc::new(Path::rect(clip)),
                    rule: FillRule::NonZero,
                    commands: local,
                });
            } else if commands.is_empty() {
                commands = local;
            } else {
                commands.extend(local);
            }
        }
        flush(self, &mut commands, effect);
    }
}

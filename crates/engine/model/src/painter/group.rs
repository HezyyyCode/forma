//! Preserve draw order across vector scopes and other display-list entries.
use super::{Painter, Scope};
use crate::{Affine2, FillRule, GroupEffect, Paint, Path, Rect};
use std::sync::Arc;
impl Painter<'_> {
    /// Blend the commands in this scope before applying a single opacity.
    pub fn opacity(&mut self, alpha: u8, record: impl FnOnce(&mut Painter<'_>)) {
        if alpha == 255 {
            record(self);
            return;
        }
        if alpha != 0 {
            self.group(Rect::default(), GroupEffect::Opacity(alpha), record);
        }
    }

    /// Transform all children in the local coordinates of `bounds`.
    pub fn transform(
        &mut self,
        bounds: Rect,
        transform: Affine2,
        record: impl FnOnce(&mut Painter<'_>),
    ) {
        self.group(bounds, GroupEffect::Transform(transform), record);
    }

    /// Clip all children to a path in local coordinates.
    pub fn clip_path(
        &mut self,
        bounds: Rect,
        path: Arc<Path>,
        rule: FillRule,
        record: impl FnOnce(&mut Painter<'_>),
    ) {
        self.group(bounds, GroupEffect::Clip(path, rule), record);
    }

    fn group(&mut self, bounds: Rect, group: GroupEffect, record: impl FnOnce(&mut Painter<'_>)) {
        let mut inner = Vec::new();
        record(&mut Painter {
            draws: &mut inner,
            scope: Scope {
                effect: self.scope.effect,
                viewport_fit: self.scope.viewport_fit,
                ..Scope::default()
            },
        });

        if !inner.is_empty() {
            self.paint(bounds, Paint::Group(group, inner));
        }
    }
}

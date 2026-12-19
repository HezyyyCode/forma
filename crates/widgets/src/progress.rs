//! Progress geometry uses ordinary layout and vector drawing.
use forma_model::{
    Binding, Color, Context, Layout, Node, Progress, Rect, Role, Size, ValuePaint, ValueShape, View,
};

fn fraction(value: u32, max: u32) -> u16 {
    let total = u64::from(max.max(1));
    ((u64::from(value.min(max)) * 10000 + total / 2) / total) as u16
}

struct Rail<'a> {
    track: &'a forma_model::PartStyle,
    fill: &'a forma_model::PartStyle,
    height: u16,
    width: u16,
}
impl Rail<'_> {
    fn draw<M>(
        &self,
        ctx: &Context<'_>,
        amount: u16,
        motion: Option<forma_model::Motion>,
    ) -> Node<Binding<M>> {
        let radius = self.height / 2;
        let base = ctx
            .node()
            .layout(Layout::Stack)
            .size(self.width, self.height)
            .role(Role::Progress)
            .rounded(radius)
            .bg_rgb(ctx.theme.color(Color::Control));
        let mut fill = self.fill.apply(
            ctx,
            Node::new(ctx.id.part("fill").to_string())
                .size(Size::BasisPoints(amount), Size::Percent(100))
                .rounded(radius)
                .bg_rgb(ctx.theme.color(Color::Accent)),
        );
        if let Some(motion) = motion {
            fill = fill.transition_for(forma_model::MotionProperty::Size, motion);
        }
        self.track.apply(ctx, base).child(fill)
    }
}

fn height(ctx: &Context<'_>, default: u16) -> u16 {
    match ctx.height {
        Size::Px(h) => h,
        _ => default,
    }
}

pub(super) fn slider_track<M>(ctx: &Context<'_>, value: u32, max: u32) -> Node<Binding<M>> {
    let style = ctx.style::<crate::styles::SliderStyle>();
    let track = crate::styles::interactive_part(ctx, ctx.theme.color(Color::Control), &style.track);
    let height = height(ctx, style.height.unwrap_or(12));
    let amount = fraction(value, max);
    let mut base = Rail {
        track: &track,
        fill: &style.fill,
        height,
        width: 128,
    }
    .draw(ctx, amount, None);
    if let Some(part) = &style.thumb {
        let knob = part.apply(
            ctx,
            Node::new(ctx.id.part("thumb").to_string())
                .size(height, height)
                .rounded(height / 2)
                .bg_rgb(ctx.theme.color(Color::Text)),
        );
        let spacer =
            |name, weight| Node::new(ctx.id.part(name).to_string()).size(Size::Fr(weight), 0);
        base = base.child(
            Node::row(ctx.id.part("handle").to_string())
                .size(Size::Percent(100), Size::Percent(100))
                .children([
                    spacer("before", amount),
                    knob,
                    spacer("after", 10000 - amount),
                ]),
        );
    }
    base
}

/// A fraction of the allocated width. Flexible and styled fills use relative sizing.
pub fn progress_bar<'a, M: 'static>(value: Progress) -> View<'a, M> {
    View::compose(move |ctx| {
        let style = ctx.style::<crate::styles::ProgressBarStyle>();
        let h = height(ctx, style.height.unwrap_or(8));
        let w = match ctx.width {
            Size::Px(w) => w,
            _ => 80,
        };
        let base = ctx
            .node()
            .layout(Layout::Stack)
            .size(w, h)
            .role(Role::Progress)
            .rounded(h / 2)
            .bg_rgb(ctx.theme.color(Color::Control));
        let layer =
            Node::new(ctx.id.part("fill").to_string()).size(Size::Percent(100), Size::Percent(100));
        let color = ctx.theme.color(Color::Accent);
        let fill = if matches!(ctx.width, Size::Px(_)) && style.fill == Default::default() {
            layer.value_paint(
                ValuePaint {
                    bounds: Rect::new(0, 0, w.into(), h.into()),
                    color,
                    shape: ValueShape::Bar {
                        radius: h / 2,
                        reverse: ctx.i18n.direction().is_rtl(),
                    },
                },
                value,
            )
        } else {
            style.fill.apply(
                ctx,
                layer.rounded(h / 2).bg_rgb(color).relative_width(value),
            )
        };
        Ok(style.track.apply(ctx, base).child(
            fill.interpolation(ctx.theme.motion.interpolation)
                .transition_for(forma_model::MotionProperty::Value, ctx.theme.motion.values),
        ))
    })
}
/// Clockwise circular progress with a configurable stroke.
pub fn progress_ring<'a, M: 'static>(value: Progress) -> View<'a, M> {
    View::compose(move |ctx| {
        let style = ctx.style::<crate::styles::ProgressRingStyle>();
        let size = match ctx.width {
            Size::Px(w) => w.max(12),
            _ => 24,
        };
        let shape = ValueShape::Ring(style.stroke.unwrap_or(3).clamp(1, size / 2));
        let bounds = Rect::new(0, 0, size.into(), size.into());
        let track = ValuePaint {
            bounds,
            shape,
            color: style
                .track
                .unwrap_or_else(|| Color::Control.into())
                .resolve(ctx.theme),
        };
        let fill = ValuePaint {
            color: style
                .fill
                .unwrap_or_else(|| Color::Accent.into())
                .resolve(ctx.theme),
            ..track
        };
        Ok(ctx
            .node()
            .layout(Layout::Stack)
            .role(Role::Progress)
            .size(size, size)
            .draw(|p| p.value(track, 1.))
            .child(
                Node::new(ctx.id.part("fill").to_string())
                    .size(size, size)
                    .value_paint(fill, value)
                    .interpolation(ctx.theme.motion.interpolation)
                    .transition_for(forma_model::MotionProperty::Value, ctx.theme.motion.values),
            ))
    })
}

//! Value-producing controls.
use super::progress::slider_track;
use super::row;
use crate::styles::{ButtonStyle, interactive_part};
use forma_model::{
    Align, Binding, Color, Direction, EngineError, Input, Layout, Node, Response, Role, View,
};
use std::{ops::RangeInclusive, sync::Arc};

/// Wrap a label or a composed view in a single button.
///
/// Bind [`View::on_press`] for a fixed message or [`View::on_input`] when the
/// message depends on pointer coordinates. Set [`View::label`] explicitly
/// when the content has no readable text.
///
/// # Examples
///
/// ```
/// use forma_model::{Input, Response, Theme};
/// use forma_widgets::button;
///
/// let save = button("Save").on_press("save").resolve(&Theme::dark())?;
/// let action = save.tree().action.ok_or("missing action")?;
/// let binding = save.bindings().get(action).ok_or("missing binding")?;
/// assert_eq!(binding.dispatch(&Input::Confirm), Response::Message("save"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn button<'a, M: 'static>(label: impl Into<View<'a, M>>) -> View<'a, M> {
    build_button(ButtonContent::Label(label.into()))
}

enum ButtonContent<'a, M> {
    Label(View<'a, M>),
    Icon(View<'a, M>),
}

fn build_button<'a, M: 'static>(content: ButtonContent<'a, M>) -> View<'a, M> {
    View::compose(move |ctx| button_node(ctx, content))
}
fn button_node<M: 'static>(
    ctx: &forma_model::Context<'_>,
    content: ButtonContent<'_, M>,
) -> Result<Node<Binding<M>>, EngineError> {
    let config = ctx.style::<ButtonStyle>();
    let (mut style, foreground) = config.defaults(ctx.theme, ctx.control, ctx.primary);
    if ctx.height != forma_model::Size::Auto {
        style.constraints.min_height = 0;
    }
    let base = match style.appearance.background {
        Some(forma_model::Background::Solid(c)) => c.rgb_bits(),
        _ => ctx.theme.color(Color::Surface),
    };
    let part = interactive_part(ctx, base, &config.body);
    let label_ctx = part.label_context(ctx, foreground);

    let content = match content {
        ButtonContent::Label(label) => label_ctx.child(0, label)?,
        ButtonContent::Icon(asset) => {
            style.padding = config.padding.unwrap_or(forma_model::Insets::all(4));
            config.icon.apply(
                ctx,
                label_ctx.child(
                    0,
                    asset.size(
                        forma_model::Size::Percent(100),
                        forma_model::Size::Percent(100),
                    ),
                )?,
            )
        }
    };
    let mut button = part.apply(ctx, ctx.node().role(Role::Button).styled(style));
    if let Some(label) = content.semantic_label() {
        button = button.named(label)
    }
    // The skin already retains the feedback parts. A second moving layer
    // would bake a separate clip for every button position.
    Ok(button.child(content))
}

/// A compact icon button with an explicit accessible name.
pub fn icon_button<'a, M: 'static>(
    asset: View<'a, M>,
    name: impl Into<forma_model::Label<'a>>,
) -> View<'a, M> {
    build_button(ButtonContent::Icon(asset))
        .label(name)
        .size(20, 20)
}

/// Emit the requested selected state.
pub fn toggle_button<'a, M: 'static>(
    label: impl Into<View<'a, M>>,
    selected: bool,
    change: impl Fn(bool) -> M + Send + Sync + 'static,
) -> View<'a, M> {
    let content = ButtonContent::Label(label.into());
    View::compose(move |ctx| {
        let selected = ctx.control.selected;
        let mut node = button_node(ctx, content)?;
        node.action = Some(Binding::new(move |_| Response::Message(change(!selected))));
        Ok(node)
    })
    .selected(selected)
}

/// Show a boolean setting and emit the proposed next value on activation.
///
/// Store the new value in the model and pass it back on the next render.
/// Use [`checkbox`] for a check mark or [`toggle_button`] for a selected button.
#[doc(alias = "toggle")]
pub fn switch<'a, M: 'static>(
    label: impl Into<View<'a, M>>,
    checked: bool,
    change: impl Fn(bool) -> M + Send + Sync + 'static,
) -> View<'a, M> {
    toggle(label.into(), checked, change, ToggleKind::Switch)
}

/// Emit the requested check state.
pub fn checkbox<'a, M: 'static>(
    label: impl Into<View<'a, M>>,
    checked: bool,
    change: impl Fn(bool) -> M + Send + Sync + 'static,
) -> View<'a, M> {
    toggle(label.into(), checked, change, ToggleKind::Checkbox)
}
enum ToggleKind {
    Switch,
    Checkbox,
}

fn toggle<'a, M: 'static>(
    label: View<'a, M>,
    checked: bool,
    change: impl Fn(bool) -> M + Send + Sync + 'static,
    kind: ToggleKind,
) -> View<'a, M> {
    View::compose(move |ctx| {
        let mut effective = ctx.clone();
        let checked = ctx.control.checked;
        // The outer row's background is independent of the indicator.
        effective.background_override = None;
        let ctx = &effective;
        let theme = ctx.theme;
        let fill = if !ctx.control.interactive() {
            Color::Surface
        } else if checked {
            Color::Accent
        } else {
            Color::Control
        };
        let motion = theme.control_motion();
        let (indicator, caption, label_first) = match kind {
            ToggleKind::Switch => {
                let rail = ctx.style::<crate::styles::SwitchStyle>();
                let [w, h] = rail.track_size.unwrap_or([30, 16]);
                let h = h.max(5);
                let w = w.max(h);
                let travel = i32::from(w - h) * if ctx.i18n.direction().is_rtl() { -1 } else { 1 };
                let knob = Node::new(ctx.id.part("knob").to_string())
                    .size(h - 4, h - 4)
                    .rounded((h - 4) / 2)
                    .bg_rgb(theme.color(if checked {
                        Color::OnAccent
                    } else {
                        Color::Text
                    }));
                let knob = rail.thumb.apply(ctx, knob);
                let knob = if let Some(motion) = motion {
                    knob.with_layer(|l| {
                        l.transform =
                            forma_model::Affine2::translation(if checked { travel } else { 0 }, 0)
                    })
                    .transition(motion)
                } else {
                    knob
                };
                let track = crate::styles::interactive_part(ctx, theme.color(fill), &rail.track);
                let node = track.apply(
                    ctx,
                    Node::row(ctx.id.part("track").to_string())
                        .size(w, h)
                        .padding(2)
                        .align(Align::Center)
                        .justify(if checked && motion.is_none() {
                            Align::End
                        } else {
                            Align::Start
                        })
                        .rounded(h / 2)
                        .bg_rgb(theme.color(fill))
                        .child(knob),
                );
                (node, rail.label.clone(), rail.label_first)
            }
            ToggleKind::Checkbox => {
                let square = ctx.style::<crate::styles::CheckboxStyle>();
                let size = square.size.unwrap_or(16).max(2);
                let mark = Node::new(ctx.id.part("mark").to_string())
                    .size(size / 2, size / 2)
                    .rounded(1)
                    .bg_rgb(theme.color(Color::OnAccent));
                let mark = square.mark.apply(ctx, mark);
                let mark = if let Some(motion) = motion {
                    mark.with_layer(|layer| {
                        if !checked {
                            layer.opacity = 0;
                        }
                    })
                    .transition(motion)
                } else {
                    mark.visible(checked)
                };
                let indicator =
                    crate::styles::interactive_part(ctx, theme.color(fill), &square.indicator);
                let node = indicator.apply(
                    ctx,
                    Node::stack(ctx.id.part("box").to_string())
                        .size(size, size)
                        .align(Align::Center)
                        .justify(Align::Center)
                        .rounded(2)
                        .border(1, theme.rgba(Color::Border, 255))
                        .bg_rgb(theme.color(fill))
                        .child(mark),
                );
                (node, square.label.clone(), square.label_first)
            }
        };
        let label_ctx = caption.label_context(
            ctx,
            if ctx.control.interactive() {
                ctx.foreground
            } else {
                Color::OnDisabled.into()
            },
        );

        let label = label_ctx.child(0, label)?;
        let name = label.semantic_label();
        let indicator = if let Some(motion) = motion {
            indicator.transition(motion)
        } else {
            indicator
        };
        let mut node = ctx
            .node()
            .layout(Layout::Row)
            .align(Align::Center)
            .gap(theme.metrics.gap)
            .role(Role::Toggle)
            .children(if label_first {
                [label, indicator]
            } else {
                [indicator, label]
            })
            .on_click(Binding::new(move |_| Response::Message(change(!checked))));
        node.label = name;
        Ok(node)
    })
    .checked(checked)
}

/// A number control with keyboard and pointer steps.
pub fn stepper<'a, M: 'static>(
    range: RangeInclusive<u32>,
    value: u32,
    change: impl Fn(u32) -> M + Send + Sync + 'static,
) -> View<'a, M> {
    let (lo, hi) = range.into_inner();
    if lo > hi {
        return View::compose(|ctx| {
            Err(EngineError::Field(format!(
                "{}: reversed stepper range",
                ctx.id
            )))
        });
    }
    let value = value.clamp(lo, hi);
    let change = Arc::new(change);
    let less = Arc::clone(&change);
    row([
        button("−")
            .enabled(value > lo)
            .on_input(move |_| less(value.saturating_sub(1).max(lo))),
        View::compose(move |ctx| {
            let mut t = ctx.typography();
            t.font = t.font.with_charset(ctx.i18n.number_charset());
            Ok(ctx.text_node(ctx.i18n.number(value).into()).typography(t))
        }),
        button("+")
            .enabled(value < hi)
            .on_input(move |_| change(value.saturating_add(1).min(hi))),
    ])
    .align(Align::Center)
    .style_with(|t, s| s.gap = forma_model::Gap::all(t.metrics.gap))
    .optional_focus_group()
}

/// Choose a value from an inclusive range by pointing, dragging or pressing Left or Right.
///
/// The track defaults to 128 logical pixels. [`View::width`] changes both the
/// drawn track and its input range. Resolution clamps the current value,
/// disables a single-value range and rejects reversed bounds. Use a canvas
/// for dragging. [`stepper`] also works with primary activation.
///
/// # Examples
///
/// ```
/// use forma_model::{Theme, View};
/// use forma_widgets::slider;
///
/// enum Msg { Volume(u32) }
/// let volume: View<'_, Msg> = slider(0..=100, 50, Msg::Volume).width(180);
/// let frame = volume.resolve(&Theme::dark())?;
/// assert!(frame.tree().drag_action.is_some());
/// # Ok::<(), forma_model::EngineError>(())
/// ```
pub fn slider<'a, M: 'static>(
    range: RangeInclusive<u32>,
    value: u32,
    change: impl Fn(u32) -> M + Send + Sync + 'static,
) -> View<'a, M> {
    let (lo, hi) = range.into_inner();
    let change = Arc::new(change);
    View::compose(move |ctx| {
        if lo > hi {
            return Err(EngineError::Field(format!(
                "{}: reversed slider range",
                ctx.id
            )));
        }
        let value = value.clamp(lo, hi);
        let mut disabled;
        let ctx = if lo == hi {
            disabled = ctx.clone();
            disabled.control.availability = forma_model::Availability::Disabled;
            &disabled
        } else {
            ctx
        };
        let mut n = slider_track(ctx, value - lo, hi - lo).named(ctx.i18n.number(value));
        let rtl = ctx.i18n.direction().is_rtl();
        if lo == hi {
            return Ok(n.enabled(false));
        }
        if ctx.capabilities.activation != forma_model::Activation::Pointer {
            return Err(EngineError::Unsupported {
                feature: "slider requires pointer coordinates",
                surface: ctx.capabilities.name,
                node: ctx.id.to_string(),
            });
        }
        for (key, next) in [
            (
                if rtl {
                    Direction::Right
                } else {
                    Direction::Left
                },
                value.saturating_sub(1).max(lo),
            ),
            (
                if rtl {
                    Direction::Left
                } else {
                    Direction::Right
                },
                value.saturating_add(1).min(hi),
            ),
        ] {
            if !ctx.capabilities.keyboard || next == value {
                continue;
            }
            let change = Arc::clone(&change);
            n = n.on_shortcut(key, Binding::new(move |_| Response::Message(change(next))));
        }
        let adjust = Binding::new(move |input: &Input| {
            if matches!(input, Input::Drag(d) if d.phase==forma_model::DragPhase::Cancel) {
                return Response::Ignored;
            }
            let Some([x, _]) = input.local() else {
                return Response::Ignored;
            };
            let Some([width, _]) = input.size() else {
                return Response::Ignored;
            };
            let end = width.saturating_sub(1).max(1) as u64;
            let x = (x.max(0) as u64).min(end);
            let x = if rtl { end - x } else { x };
            let next = lo + ((x * u64::from(hi - lo) + end / 2) / end) as u32;
            Response::Message(change(next))
        });
        if ctx.capabilities.drag {
            n = n.on_drag(adjust.clone());
        }
        Ok(n.on_click(adjust))
    })
}

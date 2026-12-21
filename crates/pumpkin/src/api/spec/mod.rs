//! Bind declared content to the runtime and prepare presentation surfaces.

mod page;
pub use page::{FormAction, NativeDialogPage, NativeFormPage, Page, ScreenPage};

use super::EventContext;
use crate::{
    Content, DuringScreen, Error, FormDialog, Key,
    declaration::{BoundView, Declaration},
    schedule::{Inbox, Subscription},
    world::{Audience, Facing, Options, Point},
};
use forma_model::{Profile, RenderBudget};
use forma_render::{Anchor, HudPlacement};
use pumpkin::world::World;
use std::{any::Any, convert::Infallible, sync::Arc};

pub(super) type Handler<A> =
    Arc<dyn Fn(&EventContext<'_>, super::Dispatch<'_, A>) -> Result<(), Error> + Send + Sync>;
pub(super) trait Actions: Send + Sync {
    fn values(&self) -> &dyn Any;
    fn same(&self, other: &dyn Actions) -> bool;
    fn invoke(&self, context: &EventContext<'_>, index: usize) -> Result<(), Error>;
    fn scroll(&self, context: &EventContext<'_>, wheel: &super::WheelUpdate) -> Result<(), Error>;
}
struct Bound<A> {
    values: Arc<Vec<A>>,
    callback: Handler<A>,
}
impl<A: PartialEq + Send + Sync + 'static> Actions for Bound<A> {
    fn values(&self) -> &dyn Any {
        self.values.as_ref()
    }
    fn same(&self, other: &dyn Actions) -> bool {
        other
            .values()
            .downcast_ref::<Vec<A>>()
            .is_some_and(|v| std::ptr::eq(v, self.values.as_ref()) || v == self.values.as_ref())
    }
    fn invoke(&self, ctx: &EventContext<'_>, index: usize) -> Result<(), Error> {
        (self.callback)(
            ctx,
            super::Dispatch::Action(self.values.get(index).ok_or(Error::Expired)?),
        )
    }
    fn scroll(&self, ctx: &EventContext<'_>, wheel: &super::WheelUpdate) -> Result<(), Error> {
        (self.callback)(ctx, super::Dispatch::Wheel(&self.values, wheel))
    }
}
pub(super) struct Document {
    /// None uses page defaults. A program can explicitly publish an empty list.
    pub post_effects: Option<forma_runtime::PostEffects>,
    pub publication: Option<crate::declaration::Publication>,
    pub view: Arc<Declaration>,
    pub actions: Option<Arc<dyn Actions>>,
}
pub(super) type ViewerReader = Arc<
    dyn Fn(crate::Connection, &forma_runtime::Session) -> Result<Document, Error> + Send + Sync,
>;
type ViewerView<A> = Arc<
    dyn Fn(crate::Connection, &forma_runtime::Session) -> Result<BoundView<A>, Error> + Send + Sync,
>;
pub(super) type Reader = Arc<dyn Fn() -> Result<Document, Error> + Send + Sync>;
pub(super) struct Feed {
    pub initial: Document,
    pub reader: Option<Reader>,
    pub subscription: Option<Subscription>,
}
fn bind<A: PartialEq + Send + Sync + 'static>(
    bound: BoundView<A>,
    handler: &Option<Handler<A>>,
) -> Result<Document, Error> {
    let BoundView {
        view,
        values,
        post_effects,
        publication,
    } = bound;
    if handler.is_none() && !values.is_empty() {
        return Err(Error::InvalidInput(
            "interactive content requires on_action",
        ));
    }
    let actions = handler.as_ref().map(|callback| {
        Arc::new(Bound {
            values,
            callback: Arc::clone(callback),
        }) as Arc<dyn Actions>
    });
    Ok(Document {
        view,
        actions,
        post_effects,
        publication,
    })
}
fn feed<A: PartialEq + Send + Sync + 'static>(
    content: Content<A>,
    handler: Option<Handler<A>>,
    placement: Option<HudPlacement>,
    key: Key,
    inbox: &Arc<Inbox>,
) -> Result<Feed, Error> {
    let subscription = content.subscribe(key, inbox);
    match content {
        Content::Static(view) => Ok(Feed {
            initial: bind(BoundView::new(*view, placement)?, &handler)?,
            reader: None,
            subscription,
        }),
        Content::Bound(binding) => {
            let reader: Reader = Arc::new(move || bind((binding.read)(placement)?, &handler));
            Ok(Feed {
                initial: reader()?,
                reader: Some(reader),
                subscription,
            })
        }
    }
}

pub(super) type FormBuilder = Arc<dyn Fn() -> Result<forma_model::NativeForm, Error> + Send + Sync>;

pub(super) enum FormSource {
    Ready(FormDialog<usize>),
    Pending(FormBuilder),
}

pub(super) enum Surface {
    Screen {
        paging_keys: bool,
        post_effects: forma_runtime::PostEffects,
        pointer: forma_model::PointerSettings,
        cursor_style: forma_model::CursorStyle,
        motion: Arc<forma_model::MotionSettings>,
        budget: RenderBudget,
    },
    NativeDialog {
        profile: Profile,
        mode: forma_model::NativeDialogMode,
    },
    NativeForm(FormSource),
    Hud {
        placement: HudPlacement,
        order: i16,
        mode: DuringScreen,
        budget: RenderBudget,
    },
    WorldPanel {
        viewer: Option<ViewerReader>,
        options: Options,
        profile: Profile,
    },
}
/// A passive HUD layer configured before [`crate::Forma::show_hud`].
#[must_use]
pub struct Hud {
    pub(crate) viewer: Option<Arc<std::sync::OnceLock<forma_runtime::Viewer>>>,
    content: Content<Infallible>,
    placement: HudPlacement,
    order: i16,
    mode: DuringScreen,
    budget: RenderBudget,
}
impl Hud {
    /// Create a HUD that hides while a screen is open.
    pub fn new(content: impl Into<Content<Infallible>>) -> Self {
        Self {
            content: content.into(),
            viewer: None,
            placement: HudPlacement::default(),
            order: 0,
            mode: DuringScreen::Hide,
            budget: RenderBudget::default(),
        }
    }
    /// Replace the complete viewport placement.
    pub fn placement(mut self, placement: HudPlacement) -> Self {
        self.placement = placement;
        self
    }
    /// Choose the point on the viewport to align with.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.placement.anchor = anchor;
        self
    }
    /// Inset the HUD from its anchored edge in logical pixels.
    pub fn margin(mut self, margin: u16) -> Self {
        self.placement.margin = margin;
        self
    }
    /// Shift the anchored position by signed logical pixels.
    pub fn offset(mut self, x: i16, y: i16) -> Self {
        self.placement.offset = [x, y];
        self
    }
    /// Set composition order relative to other HUD layers.
    pub fn order(mut self, order: i16) -> Self {
        self.order = order;
        self
    }
    /// Choose whether a screen hides this layer.
    pub fn during_screen(mut self, mode: DuringScreen) -> Self {
        self.mode = mode;
        self
    }
    /// Limit glyphs and component bytes for the hud.
    pub fn budget(mut self, budget: RenderBudget) -> Self {
        self.budget = budget;
        self
    }
    pub(super) fn prepare(self, key: Key, inbox: &Arc<Inbox>) -> Result<(Surface, Feed), Error> {
        let surface = Surface::Hud {
            placement: self.placement,
            order: self.order,
            mode: self.mode,
            budget: self.budget,
        };
        Ok((
            surface,
            feed(self.content, None, Some(self.placement), key, inbox)?,
        ))
    }
}

/// A shared panel of virtual displays, visible only to eligible viewers in range.
/// It is never registered with the world or saved to a chunk.
#[must_use]
pub struct WorldPanel<A = Infallible> {
    content: Content<A>,
    profile: Profile,
    options: Options,
    handler: Option<Handler<A>>,
    viewer: Option<ViewerView<A>>,
    explicit_input: bool,
}
impl<A> WorldPanel<A> {
    /// Choose the tint of the focus corners and semantic badge.
    pub fn cursor_palette(mut self, palette: forma_model::CursorPalette) -> Self {
        self.options.cursor_palette = palette;
        self
    }

    /// The position is the center of the panel. Angles follow Minecraft yaw and pitch.
    pub fn new(world: &Arc<World>, position: Point, content: impl Into<Content<A>>) -> Self {
        Self {
            content: content.into(),
            profile: Profile::new(480, 240),
            options: Options {
                opacity: 255,
                interpolation: 0,
                world: Arc::downgrade(world),
                position,
                width: 4.0,
                yaw: 0.,
                pitch: 0.,
                facing: Facing::Fixed,
                distance: 48.,
                audience: Audience::All,
                operators: Audience::All,
                interactive: false,
                personal: false,
                scope: Default::default(),
                motion: forma_render::motion::MotionPolicy::Economy,
                cursor_palette: Default::default(),
                reach: None,
                shown: true,
            },
            handler: None,
            viewer: None,
            explicit_input: false,
        }
    }
    pub(crate) fn viewer(
        mut self,
        personal: bool,
        build: impl Fn(crate::Connection, &forma_runtime::Session) -> Result<BoundView<A>, Error>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.options.personal = personal;
        self.viewer = Some(Arc::new(build));
        self
    }
    /// Apply the same profile and input policy as a program declaration.
    pub fn options(mut self, options: forma_runtime::WorldPanelOptions) -> Self {
        self.profile = options.profile();
        self.options.motion = options.motion_policy();
        self.explicit_input = true;
        self.options.interactive = options.scroll_scope().is_some();
        self.options.scope = options.scroll_scope().unwrap_or_default();
        self
    }
    /// Set the logical dimensions and transport budget together.
    pub fn profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }
    /// Resize the logical panel while preserving its rendering budget.
    pub fn size(mut self, width: u16, height: u16) -> Self {
        self.profile = self.profile.size(width, height);
        self
    }
    /// Set the panel's glyph and component size limits.
    pub fn budget(mut self, budget: RenderBudget) -> Self {
        self.profile.budget = budget;
        self
    }
    /// Choose the physical width of the panel in world blocks.
    pub fn width_blocks(mut self, width: f64) -> Self {
        self.options.width = width;
        self
    }
    /// Set yaw and pitch in degrees for the panel.
    pub fn rotation(mut self, yaw: f32, pitch: f32) -> Self {
        self.options.yaw = yaw;
        self.options.pitch = pitch;
        self
    }
    /// Choose fixed orientation or viewer-relative rotation.
    pub fn facing(mut self, facing: Facing) -> Self {
        self.options.facing = facing;
        self
    }
    /// Set the viewing radius in blocks.
    pub fn view_distance(mut self, distance: f64) -> Self {
        self.options.distance = distance;
        self
    }
    /// Restricts visibility. By default all players with the pack can see the panel.
    pub fn audience(mut self, audience: Audience) -> Self {
        self.options.audience = audience;
        self
    }
    /// Restricts which viewers can activate controls on a fixed panel.
    pub fn operators(mut self, operators: Audience) -> Self {
        self.options.operators = operators;
        self
    }
    /// Optional cap in blocks. By default each player's entity interaction range applies.
    pub fn interaction_distance(mut self, reach: f64) -> Self {
        self.options.reach = Some(reach);
        self
    }
    pub(crate) fn on_dispatch(mut self, callback: Handler<A>) -> Self {
        self.handler = Some(callback);
        self
    }
    /// Handle an accepted action with its player and logical input.
    pub fn on_action(
        mut self,
        handler: impl Fn(&EventContext<'_>, &A) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Self {
        self.handler = Some(super::wheel::direct(handler));
        if !self.explicit_input {
            self.options.interactive = true;
        }
        self
    }
}
impl<A: PartialEq + Send + Sync + 'static> WorldPanel<A> {
    pub(super) fn prepare(
        mut self,
        key: Key,
        inbox: &Arc<Inbox>,
    ) -> Result<(Surface, Feed), Error> {
        // Validate after all builder overrides, including options applied to a program panel.
        if self.options.personal {
            if self.options.interactive && self.options.scope == forma_runtime::ScrollScope::Shared
            {
                return Err(Error::InvalidInput(
                    "personal world panels require per-viewer scrolling",
                ));
            }
            self.options.scope = forma_runtime::ScrollScope::PerViewer;
        }
        // Retained scrolling and hover hints work without an action table.
        if !self.explicit_input && self.options.facing == Facing::Fixed {
            self.options.interactive = true;
        }
        Ok((
            Surface::WorldPanel {
                viewer: self
                    .viewer
                    .filter(|_| self.options.scope == forma_runtime::ScrollScope::PerViewer)
                    .map(|read| {
                        let handler = self.handler.clone();
                        Arc::new(move |user, session: &forma_runtime::Session| {
                            bind(read(user, session)?, &handler)
                        }) as ViewerReader
                    }),
                profile: self.profile,
                options: self.options,
            },
            feed(self.content, self.handler, None, key, inbox)?,
        ))
    }
}

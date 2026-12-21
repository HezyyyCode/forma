//! Foreground declarations. Keep each set of options with its own content.

use super::{Bound, Document, Feed, FormSource, Handler, Surface, feed};
use crate::{Content, Error, EventContext, FormDialog, Key, PassiveNode, schedule::Inbox};
use forma_model::{FormValues, NativeForm, Node, Profile, RenderBudget};
use std::{convert::Infallible, sync::Arc};

type Deferred<A> = Box<dyn FnOnce(forma_runtime::Viewer) -> Result<Page<A>, Error> + Send + Sync>;
enum PageContent<A> {
    Deferred(Deferred<A>),
    Screen(ScreenPage<A>),
    NativeDialog(NativeDialogPage<A>),
    NativeForm(FormSource, Vec<A>),
}

impl<A> PageContent<A> {
    fn form(input: FormDialog<A>) -> Self {
        let mut values = Vec::with_capacity(2);
        let ready = input.map(|action| {
            values.push(action);
            values.len() - 1
        });
        Self::NativeForm(FormSource::Ready(ready), values)
    }
}

/// A foreground page with a shared application action type.
///
/// Configure the surface first. Attach one action handler with [`Self::on_action`]
/// or pass a passive builder directly to [`crate::Forma::open_page`]. Use `.into()`
/// to combine different presentations in a function returning `Page<A>`.
///
/// # Examples
///
/// ```
/// use forma_pumpkin::prelude::*;
/// use forma::model::Node;
///
/// fn settings(dialog: bool, view: Node<bool>) -> Page<bool> {
///     let page: Page<bool> = if dialog {
///         Page::native_dialog(forma::model::NativeDialogMode::Snapshot,view).size(400, 200).into()
///     } else {
///         Page::screen(view).motion(forma::model::MotionSettings { focus_ms: 80, ..Default::default() }).into()
///     };
///     page.on_action(|ctx, _value| ctx.close())
/// }
/// ```
#[must_use]
pub struct Page<A = Infallible> {
    page: PageContent<A>,
    handler: Option<Handler<A>>,
}

impl<A> Page<A> {
    pub(crate) fn deferred(
        build: impl FnOnce(forma_runtime::Viewer) -> Result<Self, Error> + Send + Sync + 'static,
    ) -> Self {
        Self {
            page: PageContent::Deferred(Box::new(build)),
            handler: None,
        }
    }
    pub(in crate::api) fn attach(self, viewer: forma_runtime::Viewer) -> Result<Self, Error> {
        if let PageContent::Deferred(build) = self.page {
            let mut page = build(viewer)?;
            if self.handler.is_some() {
                page.handler = self.handler;
            }
            Ok(page)
        } else {
            Ok(self)
        }
    }
    /// Declare a screen with pointer and keyboard input.
    pub fn screen(content: impl Into<Content<A>>) -> ScreenPage<A> {
        ScreenPage {
            content: content.into(),
            paging_keys: false,
            post_effects: Default::default(),
            pointer: Default::default(),
            cursor_style: Default::default(),
            motion: Default::default(),
            budget: RenderBudget::default(),
        }
    }

    /// Declare a native Java dialog with a client cursor.
    pub fn native_dialog(
        mode: forma_model::NativeDialogMode,
        content: impl Into<Content<A>>,
    ) -> NativeDialogPage<A> {
        NativeDialogPage {
            content: content.into(),
            profile: Profile::new(
                forma_render::NATIVE_DIALOG_WIDTH,
                forma_render::NATIVE_DIALOG_HEIGHT,
            ),
            mode,
        }
    }

    /// Map native form submission and cancellation into application actions.
    ///
    /// # Errors
    ///
    /// Returns an error when the form declaration is invalid.
    pub fn native_form_actions(form: NativeForm, submit: A, cancel: A) -> Result<Self, Error> {
        Ok(Self {
            page: PageContent::form(FormDialog::new(form, submit, cancel)?),
            handler: None,
        })
    }

    pub(crate) fn deferred_form(
        fields: impl Fn() -> Result<NativeForm, Error> + Send + Sync + 'static,
        submit: A,
        cancel: A,
    ) -> Self {
        Self {
            page: PageContent::NativeForm(
                FormSource::Pending(Arc::new(fields)),
                vec![submit, cancel],
            ),
            handler: None,
        }
    }

    pub(crate) fn on_dispatch(mut self, callback: Handler<A>) -> Self {
        self.handler = Some(callback);
        self
    }
    /// Replace the handler for all actions emitted by this page.
    pub fn on_action(
        mut self,
        handler: impl Fn(&EventContext<'_>, &A) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Self {
        self.handler = Some(crate::api::wheel::direct(handler));
        self
    }
}

impl<A: PartialEq + Send + Sync + 'static> Page<A> {
    pub(in crate::api) fn prepare(
        self,
        key: Key,
        inbox: &Arc<Inbox>,
    ) -> Result<(Surface, Feed), Error> {
        let (surface, content) = match self.page {
            PageContent::Deferred(_) => return Err(Error::InvalidInput("missing page viewer")),
            PageContent::Screen(canvas) => (
                Surface::Screen {
                    paging_keys: canvas.paging_keys,
                    post_effects: canvas.post_effects,
                    pointer: canvas.pointer,
                    cursor_style: canvas.cursor_style,
                    motion: canvas.motion,
                    budget: canvas.budget,
                },
                canvas.content,
            ),
            PageContent::NativeDialog(NativeDialogPage {
                content,
                profile,
                mode,
            }) => {
                if matches!(mode, forma_model::NativeDialogMode::Snapshot) && content.live() {
                    return Err(Error::InvalidInput(
                        "live content requires a live native dialog",
                    ));
                }
                (Surface::NativeDialog { profile, mode }, content)
            }
            PageContent::NativeForm(input, values) => {
                let callback = self
                    .handler
                    .ok_or(Error::InvalidInput("input requires on_action"))?;
                let initial = Document {
                    post_effects: Default::default(),
                    publication: None,
                    view: Arc::new(super::Declaration::new(Node::new("input").into())),
                    actions: Some(Arc::new(Bound {
                        values: Arc::new(values),
                        callback,
                    })),
                };
                return Ok((
                    Surface::NativeForm(input),
                    Feed {
                        initial,
                        reader: None,
                        subscription: None,
                    },
                ));
            }
        };
        Ok((surface, feed(content, self.handler, None, key, inbox)?))
    }
}
/// Screen-specific settings. Finish with `.on_action(...)` or pass to `open_page`.
///
/// ```compile_fail,E0599
/// use forma_pumpkin::prelude::*;
/// use forma::model::Node;
/// Page::screen(PassiveNode::new("screen")).size(400, 200);
/// ```
#[must_use]
pub struct ScreenPage<A = Infallible> {
    content: Content<A>,
    paging_keys: bool,
    post_effects: forma_runtime::PostEffects,
    pointer: forma_model::PointerSettings,
    cursor_style: forma_model::CursorStyle,
    motion: Arc<forma_model::MotionSettings>,
    budget: RenderBudget,
}

impl<A> ScreenPage<A> {
    /// Apply an ordered list of world effects while this screen is visible.
    pub fn post_effects(
        mut self,
        ids: impl IntoIterator<Item = forma_model::PostEffectId>,
    ) -> Self {
        self.post_effects = ids.into_iter().collect();
        self
    }

    /// Map Shift+W/S to PageContent Up/Down and Shift+A/D to Home/End.
    /// Explicit Shift shortcuts take precedence. Disabled by default.
    pub fn paging_keys(mut self, enabled: bool) -> Self {
        self.paging_keys = enabled;
        self
    }

    /// Set the rotation sensitivity for this screen pointer.
    pub fn pointer(mut self, value: forma_model::PointerSettings) -> Self {
        self.pointer = value;
        self
    }

    /// Configure cursor scale and palette.
    pub fn cursor_style(mut self, value: forma_model::CursorStyle) -> Self {
        self.cursor_style = value;
        self
    }

    /// Configure screen motion. A zero focus duration disables only focus interpolation.
    pub fn motion(mut self, value: forma_model::MotionSettings) -> Self {
        self.motion = Arc::new(value);
        self
    }

    /// Set the canvas frame limits.
    pub fn budget(mut self, budget: RenderBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Finish configuration and handle application actions.
    pub fn on_action(
        self,
        handler: impl Fn(&EventContext<'_>, &A) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Page<A> {
        Page::from(self).on_action(handler)
    }
}

impl<A> From<ScreenPage<A>> for Page<A> {
    fn from(canvas: ScreenPage<A>) -> Self {
        Self {
            page: PageContent::Screen(canvas),
            handler: None,
        }
    }
}

/// Dialog-specific settings. Bound content requires a visible exit.
///
/// ```compile_fail,E0599
/// use forma_pumpkin::prelude::*;
/// use forma::model::Node;
/// Page::native_dialog(forma::model::NativeDialogMode::Snapshot,PassiveNode::new("dialog")).motion(Default::default());
/// ```
#[must_use]
pub struct NativeDialogPage<A = Infallible> {
    content: Content<A>,
    profile: Profile,
    mode: forma_model::NativeDialogMode,
}

impl<A> NativeDialogPage<A> {
    /// Set the dialog dimensions in logical pixels.
    pub fn size(mut self, width: u16, height: u16) -> Self {
        self.profile = self.profile.size(width, height);
        self
    }

    /// Set the dialog frame limits.
    pub fn budget(mut self, budget: RenderBudget) -> Self {
        self.profile.budget = budget;
        self
    }

    /// Finish configuration and handle application actions.
    pub fn on_action(
        self,
        handler: impl Fn(&EventContext<'_>, &A) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Page<A> {
        Page::from(self).on_action(handler)
    }
}

impl<A> From<NativeDialogPage<A>> for Page<A> {
    fn from(dialog: NativeDialogPage<A>) -> Self {
        Self {
            page: PageContent::NativeDialog(dialog),
            handler: None,
        }
    }
}

/// Actions generated by a native Minecraft form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormAction {
    /// The player submitted the form. Read the values through [`crate::EventContext::input`].
    Submit,
    /// The player dismissed the form without submitting values.
    Cancel,
}

impl Page<FormAction> {
    /// Present a validated native form. Submit and cancel close the page by default.
    ///
    /// # Errors
    ///
    /// Returns an error when the form declaration is invalid.
    pub fn native_form(form: NativeForm) -> Result<NativeFormPage, Error> {
        Ok(NativeFormPage {
            input: FormDialog::new(form, FormAction::Submit, FormAction::Cancel)?,
            submit: None,
            cancel: None,
        })
    }
}

type FormHandler = Arc<dyn Fn(&EventContext<'_>, &FormAction) -> Result<(), Error> + Send + Sync>;

/// A native form with independent submit and cancel handlers.
/// Each unbound action closes the form.
///
/// ```compile_fail,E0599
/// use forma_pumpkin::prelude::*;
/// use forma::model::Node;
/// let form = NativeForm::new("Audio").toggle("mute", "Mute", false);
/// Page::native_form(form).unwrap().size(300, 200);
/// ```
#[must_use]
pub struct NativeFormPage {
    input: FormDialog<FormAction>,
    submit: Option<FormHandler>,
    cancel: Option<FormHandler>,
}

impl NativeFormPage {
    /// Replace the default submit behavior with a typed callback.
    pub fn on_submit(
        mut self,
        handler: impl Fn(&EventContext<'_>, &FormValues) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Self {
        self.submit = Some(Arc::new(move |context, _| {
            handler(context, context.input().values().ok_or(Error::Expired)?)
        }));
        self
    }

    /// Replace the default cancel behavior.
    pub fn on_cancel(
        mut self,
        handler: impl Fn(&EventContext<'_>) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Self {
        self.cancel = Some(Arc::new(move |context, _| handler(context)));
        self
    }

    /// Handle both actions with a single callback, replacing individual handlers.
    pub fn on_action(
        self,
        handler: impl Fn(&EventContext<'_>, &FormAction) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Page<FormAction> {
        Page {
            page: PageContent::form(self.input),
            handler: Some(crate::api::wheel::direct(handler)),
        }
    }
}

impl From<NativeFormPage> for Page<FormAction> {
    fn from(form: NativeFormPage) -> Self {
        let NativeFormPage {
            input,
            submit,
            cancel,
        } = form;
        Self {
            page: PageContent::form(input),
            handler: None,
        }
        .on_action(move |context, action| {
            let handler = match action {
                FormAction::Submit => &submit,
                FormAction::Cancel => &cancel,
            };
            match handler {
                Some(handle) => handle(context, action),
                None => context.close(),
            }
        })
    }
}

impl From<PassiveNode> for Page<Infallible> {
    fn from(view: PassiveNode) -> Self {
        Self::screen(view).into()
    }
}

#[cfg(test)]
mod tests;

//! Typed surface declarations.
use super::{Session, Viewer};
use forma_model::{
    Binding, Capabilities, EngineError, FormValues, NativeForm, Profile, Resolved, Theme, View,
};
use forma_render::HudPlacement;
use std::{fmt, sync::Arc};

/// The stable name used by hosts, routes and navigation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId(String);
impl SurfaceId {
    /// Borrow the name used for lookup in [`crate::Program::surface`].
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl From<String> for SurfaceId {
    fn from(s: String) -> Self {
        Self(s)
    }
}
impl From<&str> for SurfaceId {
    fn from(s: &str) -> Self {
        Self(s.into())
    }
}
impl fmt::Display for SurfaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Options attached to a view declaration. A plain name resolves per mount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceSpec {
    id: SurfaceId,
    memoized: bool,
}
impl<T: Into<SurfaceId>> From<T> for SurfaceSpec {
    fn from(id: T) -> Self {
        Self {
            id: id.into(),
            memoized: false,
        }
    }
}
impl SurfaceSpec {
    /// Reuse one declaration for equivalent inputs on one program host.
    ///
    /// The view and its message bindings must depend only on the immutable model,
    /// theme and session. Read clocks, external state and player identity in the
    /// update or effect handler. A shared view may be evaluated fewer times.
    pub fn memoized(id: impl Into<SurfaceId>) -> Self {
        Self {
            id: id.into(),
            memoized: true,
        }
    }
}

/// Who shares the viewport of a fixed panel.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ScrollScope {
    /// Every viewer sees the same scroll position.
    #[default]
    Shared,
    /// Each connection keeps an independent position.
    PerViewer,
}

/// Logical size and input policy of a world panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldPanelOptions {
    profile: Profile,
    scroll: Option<ScrollScope>,
    policy: forma_render::motion::MotionPolicy,
}
impl WorldPanelOptions {
    /// A fixed panel with pointer input, hints and scrolling.
    pub const fn interactive(profile: Profile, scope: ScrollScope) -> Self {
        Self {
            profile,
            policy: forma_render::motion::MotionPolicy::Economy,
            scroll: Some(scope),
        }
    }
    /// Passive content, also valid on camera-facing displays.
    pub const fn read_only(profile: Profile) -> Self {
        Self {
            profile,
            policy: forma_render::motion::MotionPolicy::Economy,
            scroll: None,
        }
    }
    /// Choose the visual sampling cadence independently of input.
    #[must_use]
    pub const fn motion(mut self, policy: forma_render::motion::MotionPolicy) -> Self {
        self.policy = policy;
        self
    }
    /// Effective visual sampling policy.
    pub const fn motion_policy(self) -> forma_render::motion::MotionPolicy {
        self.policy
    }
    /// Logical resolution and drawing budget.
    pub const fn profile(self) -> Profile {
        self.profile
    }
    /// None for a read-only panel.
    pub const fn scroll_scope(self) -> Option<ScrollScope> {
        self.scroll
    }
}
impl From<Profile> for WorldPanelOptions {
    fn from(profile: Profile) -> Self {
        Self::interactive(profile, ScrollScope::Shared)
    }
}

pub use forma_model::NativeDialogMode;

/// The transport required to present this surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurfaceKind {
    /// A foreground view with pointer, keyboard, drag and scroll input.
    Screen,
    /// A passive HUD with viewport-relative placement.
    Hud(HudPlacement),
    /// A panel in the world with a fixed logical drawing area.
    WorldPanel(WorldPanelOptions),
    /// A native dialog with primary actions.
    NativeDialog(NativeDialogMode),
    /// Native fields with submit and cancel callbacks.
    NativeForm,
}

impl SurfaceKind {
    /// Whether this surface occupies the foreground navigation slot.
    pub const fn is_page(&self) -> bool {
        matches!(
            self,
            Self::Screen | Self::NativeDialog(_) | Self::NativeForm
        )
    }

    /// Return the input and drawing features allowed on this surface.
    pub const fn capabilities(&self) -> Capabilities {
        match self {
            Self::Screen => Capabilities::SCREEN,
            Self::WorldPanel(o) if o.scroll_scope().is_none() => {
                Capabilities::READ_ONLY_WORLD_PANEL
            }
            Self::WorldPanel(_) => Capabilities::WORLD_PANEL,
            Self::Hud(_) => Capabilities::HUD,
            Self::NativeDialog(NativeDialogMode::Snapshot) => Capabilities::NATIVE_DIALOG,
            Self::NativeDialog(NativeDialogMode::Live { exit: _ }) => {
                Capabilities::LIVE_NATIVE_DIALOG
            }
            Self::NativeForm => Capabilities::NATIVE_FORM,
        }
    }
}

type Build<S, M> = dyn for<'a> Fn(&'a S) -> View<'a, M> + Send + Sync;
type PersonalView<S, M> = dyn for<'a> Fn(&'a S, Viewer) -> View<'a, M> + Send + Sync;
type FormBuilder<S> = dyn Fn(&S, forma_i18n::Localizer) -> NativeForm + Send + Sync;
type PersonalForm<S> = dyn Fn(&S, Viewer, forma_i18n::Localizer) -> NativeForm + Send + Sync;
enum Body<S, M> {
    View(Arc<Build<S, M>>),
    Personal(Arc<PersonalView<S, M>>),
    PersonalForm(
        Arc<PersonalForm<S>>,
        Arc<dyn Fn(Option<FormValues>) -> M + Send + Sync>,
    ),
    NativeForm(
        Arc<FormBuilder<S>>,
        Arc<dyn Fn(Option<FormValues>) -> M + Send + Sync>,
    ),
}
/// A registered screen, HUD, world panel, native dialog or native form.
pub struct Surface<S, M> {
    spec: SurfaceSpec,
    kind: SurfaceKind,
    body: Body<S, M>,
    effects: Option<Box<crate::screen::EffectSelection<S>>>,
}
impl<S, M: 'static> Surface<S, M> {
    pub(crate) fn personal(
        spec: SurfaceSpec,
        kind: SurfaceKind,
        build: impl for<'a> Fn(&'a S, Viewer) -> View<'a, M> + Send + Sync + 'static,
    ) -> Self {
        Self {
            spec,
            kind,
            effects: None,
            body: Body::Personal(Arc::new(build)),
        }
    }
    pub(crate) fn personal_form(
        id: SurfaceId,
        build: impl Fn(&S, Viewer, forma_i18n::Localizer) -> NativeForm + Send + Sync + 'static,
        submit: impl Fn(Option<FormValues>) -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            spec: id.into(),
            kind: SurfaceKind::NativeForm,
            effects: None,
            body: Body::PersonalForm(Arc::new(build), Arc::new(submit)),
        }
    }
    pub(crate) fn with_effects(
        mut self,
        effects: Option<Box<crate::screen::EffectSelection<S>>>,
    ) -> Self {
        self.effects = effects;
        self
    }

    /// All effect declarations, independent of the current viewer and model.
    pub fn post_resources(&self) -> impl Iterator<Item = &forma_post::PostEffect> {
        self.effects
            .iter()
            .flat_map(|s| s.layers.iter().map(|(effect, _)| effect))
    }
    /// Whether the surface has a post effect selector.
    pub fn has_post_effects(&self) -> bool {
        self.effects.is_some()
    }

    /// Resolve presentation outside the shared view cache.
    pub fn post_effects(&self, model: &S, context: crate::ScreenContext<'_>) -> crate::PostEffects {
        self.effects
            .as_ref()
            .map_or_else(Default::default, |effects| effects.resolve(model, context))
    }

    /// Whether rendering requires a specific connection.
    pub fn is_personal(&self) -> bool {
        matches!(self.body, Body::Personal(_) | Body::PersonalForm(..))
    }
    pub(crate) fn view(
        spec: SurfaceSpec,
        kind: SurfaceKind,
        f: impl for<'a> Fn(&'a S) -> View<'a, M> + Send + Sync + 'static,
    ) -> Self {
        Self {
            spec,
            kind,
            effects: None,
            body: Body::View(Arc::new(f)),
        }
    }
    pub(crate) fn form(
        id: SurfaceId,
        build: impl Fn(&S, forma_i18n::Localizer) -> NativeForm + Send + Sync + 'static,
        submit: impl Fn(Option<FormValues>) -> M + Send + Sync + 'static,
    ) -> Self {
        Self {
            spec: id.into(),
            kind: SurfaceKind::NativeForm,
            effects: None,
            body: Body::NativeForm(Arc::new(build), Arc::new(submit)),
        }
    }
    /// Borrow the name used to mount or navigate to this surface.
    pub const fn id(&self) -> &SurfaceId {
        &self.spec.id
    }
    /// Whether the host may memoize this view and its message bindings.
    pub const fn is_memoized(&self) -> bool {
        self.spec.memoized && !matches!(self.body, Body::Personal(_) | Body::PersonalForm(..))
    }
    /// Return the presentation mode and any placement or sizing data.
    pub fn kind(&self) -> SurfaceKind {
        self.kind.clone()
    }

    /// Resolve the local content. The host positions HUD layers.
    ///
    /// # Errors
    ///
    /// Rejects form surfaces and invalid declarations.
    pub fn resolve(
        &self,
        model: &S,
        theme: &Theme,
        session: &Session,
    ) -> Result<Resolved<Binding<M>>, EngineError> {
        self.compose(model, theme, session).map(Into::into)
    }
    /// Resolve a mounted subtree before wrapping it in host-specific layers.
    ///
    /// # Errors
    ///
    /// Rejects form surfaces and invalid view declarations, including unsupported surface
    /// features.
    pub fn compose(
        &self,
        model: &S,
        theme: &Theme,
        session: &Session,
    ) -> Result<forma_model::Node<Binding<M>>, EngineError> {
        self.compose_for(model, theme, session, None)
    }
    /// Resolve the presentation for a particular connection.
    ///
    /// # Errors
    /// Returns an error for personal content without a viewer or for forms.
    pub fn compose_for(
        &self,
        model: &S,
        theme: &Theme,
        session: &Session,
        viewer: Option<Viewer>,
    ) -> Result<forma_model::Node<Binding<M>>, EngineError> {
        self.compose_localized(model, theme, session, viewer, None)
    }
    /// Resolve a surface using the host's negotiated locale.
    ///
    /// # Errors
    /// Returns an error for personal content without a viewer or for forms.
    pub fn compose_localized(
        &self,
        model: &S,
        theme: &Theme,
        session: &Session,
        viewer: Option<Viewer>,
        locale: Option<forma_i18n::Localizer>,
    ) -> Result<forma_model::Node<Binding<M>>, EngineError> {
        let view = match &self.body {
            Body::View(build) => build(model),
            Body::Personal(build) => build(
                model,
                viewer.ok_or(EngineError::InvalidState("personal view requires a viewer"))?,
            ),
            _ => return Err(EngineError::InvalidState("use fields for a native form")),
        };
        let view = if let Some(locale) = locale {
            view.localized(locale)
        } else {
            view
        };
        let mut tree = if session.sampling {
            view.compose_sample(theme, &session.viewports, self.kind.capabilities())?
        } else {
            view.compose_for(theme, &session.viewports, self.kind.capabilities())?
        };
        session.prepare(&mut tree);
        Ok(tree)
    }
    /// Produce native form fields for the current model.
    pub fn fields(&self, model: &S) -> Option<NativeForm> {
        self.fields_for(model, None)
    }
    /// Build form fields after resolving the connection.
    pub fn fields_for(&self, model: &S, viewer: Option<Viewer>) -> Option<NativeForm> {
        self.fields_localized(model, viewer, Default::default())
    }
    /// Resolve native fields once. A later language change never rewrites submitted IDs.
    pub fn fields_localized(
        &self,
        model: &S,
        viewer: Option<Viewer>,
        locale: forma_i18n::Localizer,
    ) -> Option<NativeForm> {
        match &self.body {
            Body::NativeForm(build, _) => Some(build(model, locale)),
            Body::PersonalForm(build, _) => Some(build(model, viewer?, locale)),
            _ => None,
        }
    }
    /// Turn a validated submission or cancellation into a model message.
    ///
    /// Hosts should check submitted data with [`NativeForm::validate_values`] first.
    /// Pass `None` when the player cancels. Returns `None` for other surface kinds.
    pub fn submit(&self, values: Option<FormValues>) -> Option<M> {
        if let Body::NativeForm(_, submit) | Body::PersonalForm(_, submit) = &self.body {
            Some(submit(values))
        } else {
            None
        }
    }
}

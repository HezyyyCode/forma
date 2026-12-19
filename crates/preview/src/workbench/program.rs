//! Program snapshots are immutable between frames. Only an accepted event copies state.
//! Publication can retry a failed drawing without replaying an accepted message.
use super::{ActionContext, EntryKind, Snapshot, Workbench, WorkbenchAction, drawing};
use forma_model::{Binding, EngineError, Node};
use forma_render::NativeDialogSpec;
use forma_runtime::{Command, Program, Store, SurfaceKind};
use std::sync::Arc;

fn read<S: 'static>(snapshot: &Snapshot) -> Result<&Store<S>, EngineError> {
    snapshot
        .store
        .downcast_ref()
        .ok_or(EngineError::InvalidState("unexpected program snapshot"))
}

impl Snapshot {
    fn theme<S: 'static, M: 'static, E: 'static>(
        &self,
        program: &Program<S, M, E>,
        surface: &forma_runtime::Surface<S, M>,
        model: &S,
    ) -> forma_model::Theme {
        if let Some(sample) = &self.sample_theme {
            return sample.clone();
        }
        if !program.uses_viewer_theme(surface) {
            return program.appearance().clone();
        }
        self.viewer_theme
            .get_or_init(|| {
                program.resolve_theme(&program.preferences(surface, model, Some(self.viewer)))
            })
            .clone()
    }
}

type External<E> = dyn Fn(&mut ActionContext, E) -> Result<(), String> + Send + Sync;

struct Mount<S, M, E> {
    program: Arc<Program<S, M, E>>,
    external: Arc<External<E>>,
    index: usize,
}
impl<S: Clone + Send + Sync + 'static, M: Send + 'static, E: 'static> Mount<S, M, E> {
    fn resolve(&self, snapshot: &Snapshot) -> Result<Node<Binding<M>>, EngineError> {
        let state = read::<S>(snapshot)?;
        let surface = &self.program.surfaces()[self.index];
        let theme = snapshot.theme(&self.program, surface, state.model());
        let node = surface.compose_localized(
            state.model(),
            &theme,
            &snapshot.session,
            Some(snapshot.viewer),
            self.program
                .localizer(surface, &snapshot.preference, &snapshot.client_locale),
        )?;
        if let SurfaceKind::Hud(layout) = surface.kind() {
            layout.place(node)
        } else {
            Ok(node)
        }
    }

    fn update(self: &Arc<Self>, ctx: &mut ActionContext, message: M) -> Result<(), String> {
        let mut state = read::<S>(&ctx.state).map_err(|e| e.to_string())?.clone();
        let effects = state.update_with(
            &self.program,
            message,
            forma_runtime::UpdateContext::Mounted {
                viewer: ctx.state.viewer,
                surface: self.program.surfaces()[self.index].id().clone(),
                session: ctx.state.session.id(),
                mount: ctx.state.mount,
                source: ctx.input().into(),
            },
        );
        effects
            .validate(&self.program, self.program.surfaces()[self.index].id())
            .map_err(|e| e.to_string())?;
        for command in effects {
            match command {
                Command::SetLocale(pref) => ctx.state.preference = pref,
                Command::OpenPage(id) => ctx.open_page(id.to_string()),
                Command::Back => ctx.back(),
                Command::ClosePage => ctx.close_page(),
                Command::Focus(id) => Arc::make_mut(&mut ctx.state.session).request_focus(id),
                Command::Animation(id, command) => {
                    Arc::make_mut(&mut ctx.state.session).animate(id, command)
                }
                Command::ScrollTo(id, pos) => {
                    Arc::make_mut(&mut ctx.state.session).scroll_to(id, pos);
                }
                Command::ScrollBy(id, delta) => {
                    Arc::make_mut(&mut ctx.state.session).scroll_by(id, delta)
                }
                Command::After(delay, msg) => {
                    let mount = Arc::clone(self);
                    ctx.scheduled
                        .push((delay, Box::new(move |ctx| mount.update(ctx, msg))));
                }
                Command::External(effect) => (self.external)(ctx, effect)?,
            }
        }
        ctx.state.set_store(Arc::new(state));
        Ok(())
    }

    fn bind(self: &Arc<Self>, binding: Binding<M>) -> WorkbenchAction {
        let mount = Arc::clone(self);
        WorkbenchAction(Arc::new(move |ctx| {
            let response = binding.dispatch_in(
                ctx.input(),
                ctx.state.session.viewports(),
                ctx.state.session.id(),
            );
            if let Some(message) =
                forma_runtime::Session::apply_shared(&mut ctx.state.session, response)
            {
                mount.update(ctx, message)?;
            }
            Ok(())
        }))
    }

    fn entry(self: &Arc<Self>, kind: SurfaceKind) -> (&'static str, EntryKind) {
        let view = || {
            let build = Arc::clone(self);
            let bind = Arc::clone(self);
            drawing(
                move |state| build.resolve(state),
                move |action| bind.bind(action),
            )
        };
        match kind {
            SurfaceKind::Screen => ("Screens", EntryKind::Screen(view())),
            SurfaceKind::Hud(_) => ("HUD", EntryKind::Hud(view())),
            SurfaceKind::WorldPanel(options) => (
                "World panels",
                EntryKind::WorldPanel(options.profile(), view()),
            ),
            SurfaceKind::NativeDialog(mode) => {
                let mount = Arc::clone(self);
                (
                    "Native dialogs",
                    EntryKind::NativeDialog(Arc::new(move |snapshot| {
                        let spec = NativeDialogSpec::new(
                            mode.clone(),
                            mount
                                .resolve(snapshot)?
                                .map_actions(|binding| mount.bind(binding)),
                        );
                        Ok(spec)
                    })),
                )
            }
            SurfaceKind::NativeForm => {
                let fields = Arc::clone(self);
                let submit = Arc::clone(self);
                (
                    "Native forms",
                    EntryKind::NativeForm(
                        Arc::new(move |snapshot| {
                            let state = read::<S>(snapshot)?;
                            fields.program.surfaces()[fields.index]
                                .fields_localized(
                                    state.model(),
                                    Some(snapshot.viewer),
                                    fields
                                        .program
                                        .localizer(
                                            &fields.program.surfaces()[fields.index],
                                            &snapshot.preference,
                                            &snapshot.client_locale,
                                        )
                                        .unwrap_or_default(),
                                )
                                .ok_or(EngineError::InvalidState("missing form"))
                        }),
                        Arc::new(move |ctx, values| {
                            if let Some(message) =
                                submit.program.surfaces()[submit.index].submit(values)
                            {
                                submit.update(ctx, message)?;
                            }
                            Ok(())
                        }),
                    ),
                )
            }
        }
    }
}

impl Workbench {
    /// Mount the same program used by a game host. All entries share its model.
    ///
    /// # Errors
    ///
    /// Rejects duplicate or empty surface identifiers.
    pub fn program<S: Clone + Send + Sync + 'static, M: Send + 'static>(
        title: impl Into<String>,
        program: Program<S, M>,
    ) -> Result<Self, EngineError> {
        Self::program_with(title, program, |_, never| match never {})
    }

    /// Supply a deterministic preview implementation for application-specific effects.
    ///
    /// # Errors
    ///
    /// Rejects duplicate or empty surface identifiers.
    pub fn program_with<S: Clone + Send + Sync + 'static, M: Send + 'static, E: 'static>(
        title: impl Into<String>,
        program: Program<S, M, E>,
        external: impl Fn(&mut ActionContext, E) -> Result<(), String> + Send + Sync + 'static,
    ) -> Result<Self, EngineError> {
        program.validate()?;
        let external: Arc<External<E>> = Arc::new(external);
        let program = Arc::new(program);
        let mut workbench = Self::new(title).players(2);
        workbench.registry_mut().catalog = program.catalog();
        let appearance = Arc::clone(&program);
        workbench.registry_mut().appearance = Some(Arc::new(move |snapshot, index| {
            let state = read::<S>(snapshot).ok()?;
            let surface = appearance.surfaces().get(index)?;
            Some(snapshot.theme(&appearance, surface, state.model()))
        }));
        for (id, theme) in std::iter::once(("default", program.appearance())).chain(
            program
                .theme_presets()
                .iter()
                .map(|(id, t)| (id.0.as_ref(), t)),
        ) {
            if !program.theme_presets().is_empty()
                || program
                    .surfaces()
                    .iter()
                    .any(|s| program.uses_viewer_theme(s))
            {
                for (suffix, high_contrast, reduced_motion) in [
                    ("", false, false),
                    ("/contrast", true, false),
                    ("/reduced", false, true),
                    ("/contrast/reduced", true, true),
                ] {
                    workbench.registry_mut().theme_samples.push((
                        format!("{id}{suffix}"),
                        theme.clone().accessible(&forma_model::Accessibility {
                            high_contrast,
                            reduced_motion,
                        }),
                    ));
                }
            }
        }
        workbench.state = Snapshot::new(program.store());
        workbench.initial = workbench.state.clone();
        workbench.registry_mut().samples = program
            .samples()
            .iter()
            .map(|s| Snapshot::new(Store::new(s.clone())))
            .collect();
        for sample in program.viewport_samples() {
            let mut session = forma_runtime::Session::sample();
            session.scroll_to(sample.viewport.clone(), sample.position.clone());
            let mut state = Snapshot::new(Store::new(sample.model.clone()));
            state.session = Arc::new(session);
            workbench
                .registry_mut()
                .viewport_samples
                .push((sample.surface.to_string(), state));
        }
        if !program.static_layers().is_empty() {
            let theme = Arc::new(program.appearance().clone());
            workbench.registry_mut().layers.extend(
                program
                    .static_layers()
                    .iter()
                    .map(|(target, draw)| (target.clone(), *draw, Arc::clone(&theme))),
            );
        }
        for (index, surface) in program.surfaces().iter().enumerate() {
            if surface.is_personal() || program.uses_viewer_theme(surface) {
                workbench.registry_mut().personal.insert(index);
            }
            let mount = Arc::new(Mount {
                program: Arc::clone(&program),
                external: Arc::clone(&external),
                index,
            });
            if matches!(surface.kind(), SurfaceKind::WorldPanel(o) if o.scroll_scope() == Some(forma_runtime::ScrollScope::Shared))
            {
                Arc::make_mut(&mut workbench.shared_panels).insert(index);
            }
            if let SurfaceKind::WorldPanel(options) = surface.kind() {
                workbench
                    .registry_mut()
                    .policies
                    .insert(index, options.motion_policy());
            }
            let (group, kind) = mount.entry(surface.kind());
            let id = surface.id().as_str();
            workbench = workbench.push_entry(id, id, group, kind);
        }
        Ok(workbench)
    }
}

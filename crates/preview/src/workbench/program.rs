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
        index: usize,
        model: &S,
    ) -> forma_model::Theme {
        let resolve = || {
            let surface = &program.surfaces()[index];
            let fallback = forma_model::ThemePreferences::default();
            let prefs = if let Some(sample) = &self.sample_preferences {
                sample
            } else if program.uses_viewer_theme(surface) {
                self.preferences
                    .get_or_init(|| program.preferences(surface, model, Some(self.viewer)))
            } else {
                &fallback
            };
            program.surface_theme(
                surface,
                prefs,
                forma_model::Accessibility {
                    reduced_motion: self.environment.reduced_motion,
                    ..Default::default()
                },
            )
        };
        let (cached, theme) = self.resolved.get_or_init(|| (index, resolve()));
        if *cached == index {
            theme.clone()
        } else {
            resolve()
        }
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
        let theme = snapshot.theme(&self.program, self.index, state.model());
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
        let forma_runtime::StagedUpdate { store, effects } = read::<S>(&ctx.state)
            .map_err(|e| e.to_string())?
            .stage(
                &self.program,
                message,
                forma_runtime::UpdateContext::Mounted {
                    viewer: ctx.state.viewer,
                    surface: self.program.surfaces()[self.index].id().clone(),
                    session: ctx.state.session.id(),
                    mount: ctx.state.mount,
                    source: ctx.input().into(),
                },
            )
            .map_err(|e| e.to_string())?;
        // A failed host precondition must reject the entire update, including
        // external commands ordered before the invalid timer or destination.
        for command in effects.as_slice() {
            match command {
                Command::OpenPage(_) => {
                    ctx.push_check.as_ref().map_err(ToString::to_string)?;
                }
                Command::After(delay, _) if ctx.elapsed.checked_add(*delay).is_none() => {
                    return Err("deadline exceeds clock range".into());
                }
                _ => {}
            }
        }
        if let Some(state) = store {
            ctx.state.set_store(Arc::new(state));
        }
        if let Some(batch) = &mut ctx.batch {
            ctx.navigating = effects.navigates();
            let mount = Arc::clone(self);
            let input = ctx.input.clone();
            batch.push(Box::new(move |ctx| {
                ctx.input = input;
                mount.execute(ctx, effects)
            }));
        } else if let Err(error) = self.execute(ctx, effects) {
            // Validation has succeeded. The accepted store and delivered prefix
            // survive a host failure, and publication never replays this batch.
            ctx.status(error);
        }
        Ok(())
    }

    fn execute(
        self: &Arc<Self>,
        ctx: &mut ActionContext,
        effects: forma_runtime::Effects<M, E>,
    ) -> Result<(), String> {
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
                Command::External(effect) => {
                    if let Err(error) = (self.external)(ctx, effect) {
                        ctx.navigation = None;
                        return Err(error);
                    }
                    if ctx.navigation.is_some() {
                        break;
                    }
                }
            }
        }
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
        workbench.registry_mut().post_resources = program
            .surfaces()
            .iter()
            .flat_map(|s| s.post_resources())
            .cloned()
            .collect();
        let viewer_themes = program
            .surfaces()
            .iter()
            .any(|s| program.uses_viewer_theme(s));
        for (preset, theme) in std::iter::once((None, program.appearance())).chain(
            program
                .theme_presets()
                .iter()
                .map(|(id, t)| (Some(id.clone()), t)),
        ) {
            if !viewer_themes && preset.is_none() {
                continue;
            }
            let id = preset.as_ref().map_or("default", |id| id.0.as_ref());
            let base = theme.accessibility();
            for (suffix, high_contrast, reduced_motion) in [
                ("", false, false),
                ("/contrast", true, false),
                ("/reduced", false, true),
                ("/contrast/reduced", true, true),
            ] {
                if (high_contrast && (!viewer_themes || base.high_contrast))
                    || (reduced_motion && base.reduced_motion)
                {
                    continue;
                }
                workbench.registry_mut().theme_samples.push((
                    format!("{id}{suffix}"),
                    forma_model::ThemePreferences {
                        preset: preset.clone(),
                        accessibility: forma_model::Accessibility {
                            high_contrast,
                            reduced_motion,
                        },
                        ..Default::default()
                    },
                ));
            }
        }
        workbench.initial = Snapshot::new(program.store());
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
            let mount = Arc::new(Mount {
                program: Arc::clone(&program),
                external: Arc::clone(&external),
                index,
            });
            if matches!(surface.kind(), SurfaceKind::WorldPanel(o) if o.scroll_scope() == Some(forma_runtime::ScrollScope::Shared))
            {
                Arc::make_mut(&mut workbench.shared_panels).insert(index);
            }
            let (group, kind) = mount.entry(surface.kind());
            let id = surface.id().as_str();
            workbench = workbench.push_entry(id, id, group, kind);
            let entry = &mut workbench.registry_mut().entries[index];
            entry.personal = surface.is_personal() || program.uses_viewer_theme(surface);
            if let SurfaceKind::WorldPanel(options) = surface.kind() {
                entry.world_motion = options.motion_policy();
            }
            if surface.has_post_effects() {
                let effects = Arc::clone(&program);
                entry.post_effects = Some(Arc::new(move |snapshot| {
                    let surface = &effects.surfaces()[index];
                    let Ok(store) = read::<S>(snapshot) else {
                        return Default::default();
                    };
                    let theme = snapshot.theme(&effects, index, store.model());
                    let fallback = forma_model::ThemePreferences::default();
                    surface.post_effects(
                        store.model(),
                        forma_runtime::ScreenContext {
                            viewer: snapshot.viewer,
                            preferences: snapshot.preferences.get().unwrap_or(&fallback),
                            accessibility: theme.accessibility(),
                        },
                    )
                }));
            }
            let appearance = Arc::clone(&program);
            entry.appearance = Some(Arc::new(move |snapshot| {
                let state = read::<S>(snapshot).ok()?;

                Some(snapshot.theme(&appearance, index, state.model()))
            }));
        }
        Ok(workbench)
    }
}

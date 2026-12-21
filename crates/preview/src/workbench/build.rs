//! Compile resources and verify registered views against a decoded index.
use super::{EntryKind, Workbench, drawing::Draw};
use forma_assets::GlyphIndex;
use forma_model::EngineError;
use forma_render::{CanvasFrame, NativeDialogFrame, WorldPanelFrame};

/// Coverage of declared lazy documents during resource discovery and replay.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Coverage {
    /// Initial, first, middle, last and explicitly registered windows.
    #[default]
    Quick,
    /// Traverse the document one viewport at a time, including nested lists.
    Full,
}

enum Sample {
    Canvas(forma_model::Resolved<super::WorkbenchAction>),
    WorldPanel(
        forma_model::Profile,
        forma_model::Resolved<super::WorkbenchAction>,
    ),
    NativeDialog(Box<forma_render::NativeDialogSpec<super::WorkbenchAction>>),
    NativeForm(forma_model::NativeForm),
}

struct Window {
    key: forma_model::NodeId,
    offset: u64,
    maximum: u64,
    height: u64,
}
fn windows(node: &forma_model::Node, out: &mut Vec<Window>) {
    if let Some(extent) = node.scroll.as_ref().and_then(|s| s.extent)
        && let forma_model::Size::Px(height) = node.style.height
        && height > 0
    {
        out.push(Window {
            key: forma_model::NodeId::from_path(node.key.as_str()),
            offset: extent.offset[1],
            maximum: extent.maximum[1],
            height: height.into(),
        });
    }
    for child in &node.children {
        windows(child, out);
    }
    for (_, child) in &node.variants {
        windows(child, out);
    }
}
fn find<'a>(
    tree: &'a forma_model::Node,
    key: &forma_model::NodeId,
) -> Option<&'a forma_model::Node> {
    if tree.key == key.as_str() {
        return Some(tree);
    }
    tree.children
        .iter()
        .chain(tree.variants.iter().map(|(_, n)| n))
        .find_map(|child| find(child, key))
}

fn visit_entry(
    kind: &EntryKind,
    state: &super::Snapshot,
    coverage: Coverage,
    within: Option<&forma_model::NodeId>,
    missing: &mut Vec<&forma_model::NodeId>,
    visit: &mut impl FnMut(Sample) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let sample = match kind {
        EntryKind::Screen(view) | EntryKind::Hud(view) => {
            Sample::Canvas(view(Draw::Sample(state))?.view)
        }
        EntryKind::WorldPanel(profile, view) => {
            Sample::WorldPanel(*profile, view(Draw::Sample(state))?.view)
        }
        EntryKind::NativeDialog(spec) => {
            return visit(Sample::NativeDialog(Box::new(spec(state)?)));
        }
        EntryKind::NativeForm(form, _) => return visit(Sample::NativeForm(form(state)?)),
    };
    let (Sample::Canvas(view) | Sample::WorldPanel(_, view)) = &sample else {
        unreachable!()
    };
    if within.is_none() {
        missing.retain(|key| {
            !find(view.tree(), key)
                .is_some_and(|n| matches!(n.style.overflow, forma_model::Overflow::Scroll(_)))
        });
    }
    let mut documents = Vec::new();
    if let Some(key) = within {
        let list = find(view.tree(), key)
            .ok_or_else(|| EngineError::Layout(format!("missing sampled viewport {key}")))?;
        for child in &list.children {
            windows(child, &mut documents);
        }
    } else {
        windows(view.tree(), &mut documents);
    }
    visit(sample)?;
    for doc in documents {
        let mut next = state.clone();
        let session = (*state.session).clone();
        next.session = std::sync::Arc::new(session);
        let mut window = |offset| {
            if offset == doc.offset {
                return Ok(());
            }
            std::sync::Arc::make_mut(&mut next.session).set_position(
                doc.key.clone(),
                forma_model::ScrollPosition::new([0, offset]),
            );
            visit_entry(kind, &next, coverage, Some(&doc.key), missing, visit)
        };
        match coverage {
            Coverage::Quick => {
                window(0)?;
                if doc.maximum > 1 {
                    window(doc.maximum / 2)?;
                }
                if doc.maximum > 0 {
                    window(doc.maximum)?;
                }
            }
            Coverage::Full => {
                let mut offset = 0;
                loop {
                    window(offset)?;
                    if offset == doc.maximum {
                        break;
                    }
                    offset = offset.saturating_add(doc.height).min(doc.maximum);
                }
            }
        }
    }
    Ok(())
}

impl Workbench {
    /// Opt out of exhaustive packaging when an external catalog covers row resources.
    pub fn representative_samples(mut self) -> Self {
        self.registry_mut().representative = true;
        self
    }

    fn validate_entries(&self) -> Result<(), EngineError> {
        let mut seen_ids = std::collections::BTreeSet::new();
        for entry in &self.registry.entries {
            if !seen_ids.insert(entry.meta.id.as_str()) {
                return Err(EngineError::Field(format!(
                    "duplicate workbench entry id '{}'",
                    entry.meta.id
                )));
            }
        }
        Ok(())
    }

    /// Compile the registered views, samples, fonts and images into one atlas.
    ///
    /// # Errors
    ///
    /// Reports duplicate entries, invalid declarations, resource failures and rendering errors.
    #[cfg(feature = "build")]
    pub fn build_atlas(&self) -> Result<forma_assets::Atlas, EngineError> {
        self.build_atlas_with(Coverage::Quick)
    }
    /// Compile registered scenarios with the requested lazy document coverage.
    ///
    /// # Errors
    /// Reports invalid declarations, missing resources and drawing budget failures.
    #[cfg(feature = "build")]
    pub fn build_atlas_with(&self, coverage: Coverage) -> Result<forma_assets::Atlas, EngineError> {
        self.validate_entries()?;
        let mut catalog = forma_render::catalog::Catalog::with_native_fonts(
            &self.registry.locale,
            self.registry.fonts.clone(),
            self.registry.native_fonts.clone(),
        )?;
        for (&name, &layout) in &self.registry.layouts {
            catalog.layout(name, layout);
        }
        let atlas = catalog.assets();
        for (name, mask) in &self.registry.sprites {
            atlas.register_mask(name.clone(), mask.clone())?;
        }
        for (name, image) in &self.registry.images {
            atlas.register_image(name.clone(), image.clone())?;
        }
        for hook in &self.registry.atlas_hooks {
            hook(atlas)?;
        }
        if self.registry.vector_support.any() {
            atlas.enable_vectors(self.registry.vector_support)?;
        }
        for (target, draw, theme) in &self.registry.layers {
            target.validate()?;
            let root = draw()
                .compose_for(
                    theme,
                    &forma_model::Viewports::default(),
                    forma_model::Capabilities::STATIC_LAYER,
                )?
                .try_map_actions(|_| {
                    Err(EngineError::InvalidState("static layer contains input"))
                })?;
            catalog.static_layer(target, root)?;
        }
        let mut views = catalog.views();
        self.visit_samples(coverage, |sample| match sample {
            Sample::Canvas(view) => views.screen(view),
            Sample::WorldPanel(profile, view) => views.world_panel(profile, view),
            Sample::NativeDialog(spec) => views.native_dialog(*spec),
            Sample::NativeForm(form) => form.validate(),
        })?;
        for hook in &self.registry.precompile_hooks {
            views.collect(|engine, atlas| hook(engine, atlas))?;
        }
        catalog.finish()
    }

    fn visit_samples(
        &self,
        coverage: Coverage,
        mut visit: impl FnMut(Sample) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let coverage = if self.registry.representative {
            Coverage::Quick
        } else {
            coverage
        };
        let mut visit_viewers = |entry: &super::WorkbenchEntry, state: &super::Snapshot| {
            let kind = &entry.kind;
            // A layout may omit a viewport present in a different theme or locale.
            let viewports = state.session.viewports();
            let mut missing: Vec<_> = viewports.keys().chain(viewports.commands.keys()).collect();
            let mut sample_locale = |state: &super::Snapshot| -> Result<(), EngineError> {
                visit_entry(kind, state, coverage, None, &mut missing, &mut visit)?;
                if !matches!(kind, EntryKind::NativeForm(..))
                    && entry
                        .appearance
                        .as_ref()
                        .and_then(|resolve| resolve(state))
                        .is_none_or(|theme| !theme.motion.reduced)
                {
                    let mut reduced = state.clone();
                    reduced.environment.reduced_motion = true;
                    reduced.resolved.take();
                    visit_entry(kind, &reduced, coverage, None, &mut missing, &mut visit)?;
                }
                if !matches!(kind, EntryKind::NativeForm(..))
                    && entry.appearance.is_some()
                    && (!matches!(kind, EntryKind::WorldPanel(..)) || entry.personal)
                {
                    let active = state.preferences.get();
                    let reduced = active.cloned().map(|mut prefs| {
                        prefs.accessibility.reduced_motion = true;
                        prefs
                    });
                    for (name, theme) in &self.registry.theme_samples {
                        if Some(theme) == active || Some(theme) == reduced.as_ref() {
                            continue;
                        }
                        let mut variant = state.clone();
                        variant.resolved.take();
                        variant.sample_preferences = Some(theme.clone());
                        visit_entry(kind, &variant, coverage, None, &mut missing, &mut visit)
                            .map_err(|e| {
                                EngineError::Field(format!("{} theme {name}: {e}", entry.meta.id))
                            })?;
                    }
                }
                Ok(())
            };
            let mut sample_viewer = |state: &super::Snapshot| -> Result<(), EngineError> {
                let mut sample = state.clone();
                if let Some(catalog) = self.registry.catalog {
                    if sample.session.viewports().is_empty()
                        && sample.session.viewports().commands.is_empty()
                    {
                        sample.session = std::sync::Arc::new(forma_runtime::Session::sample());
                    }
                    for locale in catalog.locales() {
                        sample.client_locale = locale.tag().to_owned();
                        sample_locale(&sample).map_err(|e| {
                            EngineError::Field(format!("{} [{}]: {e}", entry.meta.id, locale.tag()))
                        })?;
                        if matches!(kind, EntryKind::WorldPanel(..)) && !entry.personal {
                            break;
                        }
                    }
                    Ok(())
                } else {
                    sample_locale(state)
                }
            };
            sample_viewer(state)?;
            if entry.personal {
                for slot in 1..self.players {
                    let mut personal = state.clone();
                    personal.set_viewer(forma_runtime::Viewer {
                        player: forma_runtime::PlayerId(slot as u128 + 1),
                        connection: forma_runtime::ConnectionId(slot as u64 + 1),
                    });
                    sample_viewer(&personal)?;
                }
            }
            if let Some(key) = missing.first() {
                return Err(EngineError::Layout(format!(
                    "unknown sampled viewport {key}"
                )));
            }
            Ok::<(), EngineError>(())
        };
        for (sample, state) in std::iter::once(&self.initial)
            .chain(&self.registry.samples)
            .enumerate()
        {
            for entry in &self.registry.entries {
                visit_viewers(entry, state).map_err(|error| match error {
                    EngineError::MissingGlyph(key) => EngineError::MissingGlyph(format!(
                        "{} sample {sample}: {key}",
                        entry.meta.id
                    )),
                    other => other,
                })?;
            }
        }
        for (id, state) in &self.registry.viewport_samples {
            let entry = self
                .registry
                .entries
                .iter()
                .find(|e| e.meta.id == *id)
                .ok_or(EngineError::InvalidState("unknown viewport sample"))?;
            visit_viewers(entry, state)?;
        }
        Ok(())
    }

    /// Replay every registered workbench entry against a decoded `GlyphIndex` and return
    /// the largest drawing JSON size in bytes and coarsest sampling step.
    ///
    /// # Errors
    ///
    /// Reports duplicate entries, invalid samples, missing glyphs or exceeded rendering
    /// budgets.
    pub fn validate(&self, index: &GlyphIndex) -> Result<(usize, u8), EngineError> {
        self.validate_with(index, Coverage::Quick)
    }
    /// Replay the atlas windows and return the largest JSON size and coarsest sampling step.
    ///
    /// # Errors
    /// Reports invalid declarations, missing glyphs and drawing budget failures.
    pub fn validate_with(
        &self,
        index: &GlyphIndex,
        coverage: Coverage,
    ) -> Result<(usize, u8), EngineError> {
        self.validate_entries()?;
        let engine = self.registry.engine(index.text());
        let mut largest = 0;
        let mut step = 1;
        let mut measure = |stream: &forma_render::GlyphStream| {
            step = step.max(stream.downsample.unwrap_or(1));
            stream.bytes
        };
        self.visit_samples(coverage, |sample| {
            let bytes = match sample {
                Sample::Canvas(view) => {
                    measure(CanvasFrame::render(&engine, index, view)?.stream())
                }
                Sample::NativeDialog(spec) => {
                    measure(NativeDialogFrame::render(&engine, index, *spec)?.stream())
                }
                Sample::WorldPanel(profile, view) => {
                    WorldPanelFrame::render(&engine, index, profile, view)?
                        .planes()
                        .iter()
                        .map(|plane| measure(&plane.stream))
                        .sum()
                }
                Sample::NativeForm(form) => {
                    form.validate()?;
                    0
                }
            };
            largest = largest.max(bytes);
            Ok(())
        })?;
        Ok((largest, step))
    }

    /// Build the complete preview, including initially inactive screen effects.
    /// # Errors
    /// Returns atlas, effect compilation or encoding errors.
    #[cfg(all(feature = "build", not(target_arch = "wasm32")))]
    pub fn build_bundle(&self) -> Result<crate::PreviewBundle, crate::PreviewError> {
        if self.registry.entries.is_empty() {
            return Err(EngineError::InvalidState("preview has no entries").into());
        }
        let atlas = self.build_atlas()?;
        let post = forma_post::compile(self.post_resources())
            .map_err(|e| EngineError::Field(e.to_string()))?;
        Ok(crate::PreviewBundle::from_atlas(&atlas)?.with_post(post.into_preview()))
    }

    /// Compile resources and create a session ready for its first render.
    ///
    /// # Errors
    ///
    /// Rejects an empty workbench and propagates atlas or bundle preparation errors.
    ///
    /// # Examples
    ///
    /// ```
    /// use forma_model::{Node, Rect};
    /// use forma_preview::Workbench;
    ///
    /// let mut session = Workbench::new("Status")
    ///     .hud("status", "Status", Default::default(), |_| Node::new("root"))
    ///     .into_session()?;
    /// session.render()?;
    /// let region = Rect::new(0, 0, 128, 72);
    /// let mut rgba = session.pixels(0, 0, 128, 72)?;
    /// session.advance(16)?;
    /// session.render()?;
    /// session.pixels_into(region, &mut rgba)?;
    /// assert_eq!(rgba.len(), 128 * 72 * 3 * 3 * 4);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[cfg(all(feature = "build", not(target_arch = "wasm32")))]
    pub fn into_session(self) -> Result<crate::PreviewSession<Self>, crate::PreviewError> {
        let bundle = self.build_bundle()?;
        Ok(crate::PreviewSession::with_app(self, bundle))
    }

    /// Compile the workbench and run its local server on the requested port.
    ///
    /// # Errors
    ///
    /// Reports session preparation, browser build and server startup failures.
    #[cfg(all(feature = "build", feature = "server", not(target_arch = "wasm32")))]
    pub fn serve(self, port: u16) -> Result<(), crate::PreviewError> {
        let session = self.into_session()?;
        crate::serve(session, crate::ServerConfig { port })
    }
}

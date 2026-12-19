use crate::{
    demo::{Action, CATEGORIES, Demo, DemoPage, GuildProfile, PAGES, Presentation, engine},
    matchday,
};
use forma::assets::GlyphIndex;
use forma::model::{EngineError, FormValues, Input, Profile};
use forma::motion::{MotionLayout, MotionPlan, MotionPolicy, Tracks};
use forma::preview::{PreviewApp, PreviewDownload, PreviewEntry, PreviewMeta, PreviewSurface};
use forma::render::{CanvasFrame, Damage, WorldPanelFrame};
use std::{cell::RefCell, sync::Arc, time::Duration};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Showcase {
    #[default]
    DemoPage,
    WorldBoard,
    ScoreHud,
    SharedMatch {
        from_board: bool,
    },
}

/// Demo application shared by the live workbench and the offline player.
#[derive(Clone, Default)]
pub struct DemoPreview {
    viewer: Option<forma::runtime::Viewer>,
    demo: Demo,
    shared_score: matchday::Score,
    guild: GuildProfile,
    revision: u64,
    note_id: u64,
    showcase: Showcase,
    clock: Duration,
    motion: RefCell<Playback>,
}

// Publication is transactional. A failed preview frame must not advance the
// track origins of the next attempt. Cloned sessions share immutable tracks.
#[derive(Clone, Default)]
struct Playback {
    published: Arc<Sample>,
    pending: Option<Arc<Sample>>,
}

#[derive(Default)]
struct Sample {
    tracks: Tracks,
    effects: bool,
}

impl DemoPreview {
    fn frame_delay(&self) -> Option<Duration> {
        if self.demo.page().presentation() != Presentation::Screen {
            return None;
        }
        let motion = self.motion.borrow();
        let sample = motion.pending.as_ref().unwrap_or(&motion.published);
        let transition = sample.tracks.next_change(self.clock);
        if self.demo.reduced_motion {
            return transition;
        }
        let policy = if transition.is_some() {
            MotionPolicy::Tick
        } else {
            MotionPolicy::Economy
        };
        policy.next(sample.effects, transition)
    }

    fn render_screen(
        &self,
        previous: Option<(&Self, &CanvasFrame<Action>)>,
        index: &GlyphIndex,
    ) -> Result<(PreviewSurface<Action>, Damage), EngineError> {
        let mut motion = self.motion.borrow_mut();
        let prior = if previous.is_some() {
            Arc::clone(&motion.published)
        } else {
            Arc::default()
        };
        // Shaders run on the client in Minecraft. In the offline player, only
        // repaint their bounds while the declaration and geometry are at rest.
        if let Some((app, frame)) = previous
            && prior.effects
            && !prior.tracks.playing(app.clock)
            && self.demo == app.demo
        {
            return Ok((
                PreviewSurface::Screen(frame.clone()),
                frame.damage_since(frame),
            ));
        }
        let previous = previous.map(|(_, frame)| frame);
        let engine = engine(index.text());
        let (mut view, theme) = self.demo.screen_view()?;
        if theme.motion.reduced {
            view.reduce_motion();
        }
        // Responsive samples can use the demo's custom layouts. Measure them
        // with the same fonts, layers and layout registry as the final frame.
        let layout = if MotionLayout::required(&view) {
            let root = forma::model::Resolved::from(view.clone());
            MotionLayout::measure(
                &engine.with_resources(index.layers(), index.native_fonts()),
                root.tree(),
                Profile::new(forma::render::CANVAS_WIDTH, forma::render::CANVAS_HEIGHT),
            )?
        } else {
            MotionLayout::default()
        };
        let effects = MotionPlan::new(&view, &layout).client_motion();
        let mut tracks =
            prior
                .tracks
                .retarget_in(&view, self.clock, theme.motion.reduced, &layout)?;
        if tracks.playing(self.clock) || tracks.retains_sample() {
            tracks.sample(&mut view, self.clock)?;
        }
        let mut frame = if let Some(old) = previous {
            old.reconcile(&engine, index, view)?
        } else {
            CanvasFrame::render(&engine, index, view)?
        };
        frame.motion = theme.motion.into();
        frame.cursor_style = theme.cursor;
        frame.bind_layout(index, &mut tracks, self.clock)?;
        let damage = previous.map_or(Damage::Full, |old| frame.damage_since(old));
        tracks.settle(self.clock);
        motion.pending = Some(Arc::new(Sample { tracks, effects }));
        Ok((PreviewSurface::Screen(frame), damage))
    }

    const WORLD_BOARD: usize = PAGES.len();
    const SCORE_HUD: usize = PAGES.len() + 1;
}

impl PreviewApp for DemoPreview {
    type Action = Action;

    fn end_frame(&self, published: bool) {
        let mut motion = self.motion.borrow_mut();
        if let Some(next) = motion.pending.take()
            && published
        {
            motion.published = next;
        }
    }

    fn catalog(&self) -> Option<&'static forma::i18n::Catalog> {
        Some(&crate::msg::CATALOG)
    }
    fn content_locale(&self) -> forma::i18n::Localizer {
        self.demo.locale
    }
    fn set_client_locale(&mut self, tag: &str) {
        let before = self.demo.locale;
        self.demo.set_client_locale(tag);
        if before != self.demo.locale {
            self.revision = self.revision.saturating_add(1);
        }
    }
    fn client_locale(&self) -> forma::i18n::Localizer {
        self.demo.client_locale
    }
    fn player_count(&self) -> usize {
        2
    }
    fn viewer(&self) -> Option<forma::runtime::Viewer> {
        use forma::runtime::{ConnectionId, PlayerId, Viewer};
        Some(self.viewer.unwrap_or(Viewer {
            player: PlayerId(1),
            connection: ConnectionId(1),
        }))
    }
    fn connect(&mut self, viewer: forma::runtime::Viewer) {
        self.viewer = Some(viewer);
    }
    fn sync_shared(&mut self, other: &Self) {
        if self.shared_score != other.shared_score {
            self.shared_score = other.shared_score;
            self.revision = self.revision.saturating_add(1);
        }
    }
    fn title(&self) -> &str {
        "Forma Demo"
    }

    fn entries(&self) -> Vec<PreviewEntry> {
        let mut list: Vec<_> = PAGES
            .iter()
            .map(|entry| PreviewEntry {
                id: entry.key.into(),
                title: crate::msg::CATALOG
                    .default_locale()
                    .text(entry.title)
                    .into(),
                group: Some(
                    entry
                        .category
                        .map_or("Overview", |index| {
                            crate::msg::CATALOG
                                .default_locale()
                                .text(CATEGORIES[usize::from(index)])
                        })
                        .into(),
                ),
                route: Some(if entry.key == "home" {
                    "/forma".into()
                } else {
                    format!("/forma demo {}", entry.key)
                }),
            })
            .collect();
        list.push(PreviewEntry {
            id: "world-board".into(),
            title: "Matchday panel".into(),
            group: Some("World panels and HUDs".into()),
            route: Some("/forma demo panel-settings".into()),
        });
        list.push(PreviewEntry {
            id: "score-hud".into(),
            title: "Score HUD".into(),
            group: Some("World panels and HUDs".into()),
            route: Some("/forma demo panel-settings".into()),
        });
        list
    }

    fn interaction_revision(&self) -> Option<(forma::runtime::MountId, u64)> {
        Some((
            forma::runtime::MountId(self.active_entry() as u64),
            self.revision,
        ))
    }

    fn active_entry(&self) -> usize {
        match self.showcase {
            Showcase::DemoPage => self.demo.page() as usize,
            Showcase::WorldBoard => Self::WORLD_BOARD,
            Showcase::ScoreHud => Self::SCORE_HUD,
            Showcase::SharedMatch { .. } => DemoPage::Match as usize,
        }
    }

    fn open(&mut self, index: usize) -> Result<(), String> {
        self.revision = self.revision.saturating_add(1);
        match index {
            i if i == DemoPage::Match as usize => {
                self.demo.open(DemoPage::Home);
                self.showcase = Showcase::SharedMatch { from_board: false };
                Ok(())
            }
            i if i < PAGES.len() => {
                self.showcase = Showcase::DemoPage;
                self.demo
                    .open(DemoPage::try_from(i as u8).map_err(|error| error.to_string())?);
                Ok(())
            }
            i if i == Self::WORLD_BOARD => {
                self.showcase = Showcase::WorldBoard;
                Ok(())
            }
            i if i == Self::SCORE_HUD => {
                self.showcase = Showcase::ScoreHud;
                Ok(())
            }
            _ => Err(format!("unknown entry {index}")),
        }
    }

    fn render(
        &self,
        previous: Option<(&Self, &PreviewSurface<Self::Action>)>,
        index: &GlyphIndex,
    ) -> Result<(PreviewSurface<Self::Action>, Damage), EngineError> {
        let engine = engine(index.text());
        match self.showcase {
            Showcase::WorldBoard => {
                let view = matchday::board(&self.shared_score, self.demo.locale)
                    .map_actions(|()| Action::Open(DemoPage::Match));
                let mut frame = WorldPanelFrame::render(
                    &engine,
                    index,
                    Profile::new(matchday::BOARD.0, matchday::BOARD.1),
                    view,
                )?;
                frame.cursor_palette = self.demo.theme().cursor.palette;
                Ok((PreviewSurface::WorldPanel(frame), Damage::Full))
            }
            Showcase::ScoreHud => {
                let view = matchday::SCORE
                    .place(matchday::score_hud(&self.shared_score, self.demo.locale))?
                    .into_node();
                let frame = CanvasFrame::render(&engine, index, view)?;
                Ok((PreviewSurface::Hud(frame), Damage::Full))
            }
            Showcase::SharedMatch { .. } => {
                let theme = self.demo.theme();
                let view = matchday::detail(
                    self.shared_score,
                    matchday::Scope::Shared,
                    &theme,
                    self.demo.locale,
                )?
                .map_actions(Action::from);

                let mut frame = CanvasFrame::render(&engine, index, view)?;
                frame.motion = theme.motion.into();
                frame.cursor_style = theme.cursor;
                Ok((PreviewSurface::Screen(frame), Damage::Full))
            }
            Showcase::DemoPage => {
                let page = self.demo.page();
                match page.presentation() {
                    Presentation::Screen => self.render_screen(
                        previous.and_then(|(app, surface)| match surface {
                            PreviewSurface::Screen(frame)
                                if app.showcase == Showcase::DemoPage
                                    && app.demo.page() == page =>
                            {
                                Some((app, frame))
                            }
                            _ => None,
                        }),
                        index,
                    ),
                    Presentation::LiveNativeDialog { .. } | Presentation::NativeDialog => {
                        let frame =
                            if let Some((prev_app, PreviewSurface::NativeDialog(prev_frame))) =
                                previous
                                && prev_app.showcase == Showcase::DemoPage
                                && prev_frame.exit().is_some()
                                && let Some(patch) = self.demo.patch_from(&prev_app.demo)
                            {
                                prev_frame.patched(index, patch)?
                            } else {
                                self.demo.dialog(index)?
                            };
                        Ok((PreviewSurface::NativeDialog(frame), Damage::Full))
                    }
                    Presentation::NativeForm => Ok((
                        PreviewSurface::NativeForm(self.guild.form(self.demo.locale)),
                        Damage::Full,
                    )),
                }
            }
        }
    }

    fn input(&mut self, action: Self::Action, input: Input) -> Result<(), String> {
        self.revision = self.revision.saturating_add(1);
        match (self.showcase, action) {
            (Showcase::WorldBoard, Action::Open(DemoPage::Match)) => {
                self.showcase = Showcase::SharedMatch { from_board: true };
                return Ok(());
            }
            (Showcase::DemoPage, Action::SharedMatch)
                if self.demo.page() == DemoPage::PanelSettings =>
            {
                self.showcase = Showcase::SharedMatch { from_board: false };
                return Ok(());
            }
            (Showcase::SharedMatch { from_board }, Action::Back) => {
                self.showcase = if from_board {
                    Showcase::WorldBoard
                } else {
                    Showcase::DemoPage
                };
                return Ok(());
            }
            (Showcase::SharedMatch { .. }, Action::Score(change)) => {
                self.shared_score.apply(change);
                return Ok(());
            }
            _ => {}
        }
        if self.showcase != Showcase::DemoPage {
            return Err("invalid action for surface".into());
        }
        self.demo
            .handle_input(action, &input)
            .map_err(|error| error.to_string())?;
        if action.changes_transport() {
            self.note_id = self.note_id.wrapping_add(1);
        }
        Ok(())
    }

    fn exit_native_dialog(&mut self) -> Result<(), String> {
        // The workbench stays open after Minecraft would dismiss the whole page.
        self.open(DemoPage::Home as usize)
    }

    fn submit_form(&mut self, values: Option<FormValues>) -> Result<(), String> {
        if self.showcase != Showcase::DemoPage || self.demo.page() != DemoPage::GuildForm {
            return Err("stale form".into());
        }
        self.demo
            .apply(Action::Back)
            .map_err(|error| error.to_string())?;
        if let Some(values) = values {
            self.guild = GuildProfile::from_values(&values).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn advance(&mut self, delta: Duration) {
        let beat = self.demo.music.beat();
        self.demo.music.advance(delta);
        if self.demo.music.beat() != beat {
            self.note_id = self.note_id.wrapping_add(1);
        }
        if self.showcase == Showcase::DemoPage {
            self.clock = self.clock.saturating_add(delta);
            self.demo.advance(delta);
        }
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.demo.reduced_motion = reduced;
    }

    fn elapsed(&self) -> Duration {
        self.clock
    }

    fn notes(&self) -> Option<forma::preview::PreviewNotes> {
        let (lead, bass) = self.demo.music.notes()?;
        Some(forma::preview::PreviewNotes {
            id: self.note_id,
            volume: self.demo.music.volume.percent(),
            pitches: std::iter::once(lead).chain(bass).collect(),
        })
    }

    fn meta(&self) -> PreviewMeta {
        let mut properties = Vec::new();
        let panel_settings =
            self.showcase == Showcase::DemoPage && self.demo.page() == DemoPage::PanelSettings;
        if panel_settings || self.showcase == Showcase::WorldBoard {
            let settings = self.demo.displays;
            properties.extend([
                (
                    "Operators".into(),
                    if settings.interactive {
                        "Everyone"
                    } else {
                        "Only me"
                    }
                    .into(),
                ),
                (
                    "Distance".into(),
                    format!("{} blocks", settings.distance.blocks()),
                ),
                ("Angle".into(), format!("{}°", settings.angle.degrees())),
                (
                    "Board".into(),
                    if settings.board { "Placed" } else { "Off" }.into(),
                ),
                (
                    "Width".into(),
                    format!("{} blocks", settings.width.blocks()),
                ),
                (
                    "Audience".into(),
                    if settings.public {
                        "Everyone"
                    } else {
                        "Only me"
                    }
                    .into(),
                ),
            ]);
        }
        if panel_settings || self.showcase == Showcase::ScoreHud {
            let pinned = self.demo.displays.score;
            properties.push((
                "Score HUD".into(),
                if pinned { "Pinned" } else { "Off" }.into(),
            ));
        }
        if self.showcase != Showcase::DemoPage {
            return PreviewMeta {
                properties,
                next_update: self.demo.music.next_beat(),
                reduced_motion: self.demo.reduced_motion,
                ..PreviewMeta::default()
            };
        }
        properties.extend([
            ("Theme".into(), self.demo.theme_name().into()),
            (
                "High contrast".into(),
                if self.demo.high_contrast { "On" } else { "Off" }.into(),
            ),
        ]);
        if !self.guild.name.is_empty() {
            properties.push(("Input".into(), self.guild.name.clone()));
            properties.push((
                "Region".into(),
                self.guild.region_name(self.demo.locale).into(),
            ));
        }
        for param in self.demo.parameters() {
            properties.push((param.label.into(), param.value().into()));
        }
        let downloads = if self.demo.page() == DemoPage::IconEditor && self.demo.editor.is_some() {
            vec![PreviewDownload {
                id: "icon".into(),
                label: "Download icon as PNG".into(),
                filename: "forma-icon.png".into(),
            }]
        } else {
            Vec::new()
        };
        PreviewMeta {
            status: (!self.demo.status().is_empty()).then(|| self.demo.status().into()),
            next_update: self
                .demo
                .next_update()
                .into_iter()
                .chain(self.frame_delay())
                .chain(self.demo.music.next_beat())
                .min()
                .map(|delay| delay.max(Duration::from_millis(1))),
            reduced_motion: self.demo.reduced_motion,
            frame_interval: None,
            properties,
            downloads,
        }
    }

    fn export_rgba(&self, download_id: &str) -> Result<Option<(u16, u16, Vec<u8>)>, String> {
        if download_id != "icon" {
            return Ok(None);
        }
        match (self.demo.page(), &self.demo.editor) {
            (DemoPage::IconEditor, Some(editor)) if self.showcase == Showcase::DemoPage => {
                Ok(Some((16, 16, editor.rgba())))
            }
            _ => Err("Open the icon editor first".into()),
        }
    }

    fn debug_action(&self, action: &Self::Action) -> Option<serde_json::Value> {
        serde_json::to_value(action).ok()
    }
}

#[cfg(target_arch = "wasm32")]
forma::preview::export_wasm!(DemoPreview);

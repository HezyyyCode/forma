pub(crate) mod catalog;
pub(crate) mod displays;
pub(crate) mod editor;
use crate::msg;
use forma::i18n::{LocalePreference, Localizer};
mod pages;
use catalog::{DASHBOARD, EXPERIENCES};

impl DemoPage {
    pub(crate) fn is_menu(self) -> bool {
        matches!(self, Self::Home | Self::Lab | Self::Experiences)
    }
}

pub(crate) mod palette;
pub(crate) mod simulation;

pub(crate) use catalog::{
    CATEGORIES, CONTROLS, DemoPage, PAGES, PageState, Parameter, Presentation,
};
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
pub(crate) use pages::Bars;
#[cfg(any(feature = "build", target_arch = "wasm32"))]
pub(crate) use pages::engine;

pub(crate) const RADIUS: u8 = 10;
pub(crate) const BAR_HEIGHT: u16 = 4;
pub(crate) const WIDTH: u16 = 800;
pub(crate) const HEIGHT: u16 = 360;

use forma::model::EngineError;
use forma::runtime::Navigator;
use palette::THEMES;
use serde::{Deserialize, Serialize};

const REGIONS: [forma::i18n::Key; 3] = [msg::asia(), msg::europe(), msg::north_america()];

#[derive(Clone)]
pub(crate) struct GuildProfile {
    pub name: String,
    pub public: bool,
    pub level: f32,
    pub region: usize,
}

impl Default for GuildProfile {
    fn default() -> Self {
        Self {
            name: String::new(),
            public: true,
            level: 10.0,
            region: 0,
        }
    }
}

impl GuildProfile {
    pub fn form(&self, locale: Localizer) -> forma::model::NativeForm {
        forma::model::NativeForm::new(locale.text(msg::guild_profile()))
            .text("name", locale.text(msg::name()), &self.name, INPUT_LIMIT)
            .toggle(
                "public",
                locale.text(msg::public_recruitment()),
                self.public,
            )
            .range(
                "level",
                locale.text(msg::minimum_level()),
                1.0,
                100.0,
                1.0,
                self.level,
            )
            .choice(
                "region",
                locale.text(msg::region()),
                REGIONS.map(|r| locale.text(r)),
                self.region,
            )
            .submit_label(locale.text(msg::save()))
            .cancel_label(locale.text(msg::cancel()))
    }
    pub fn from_values(form: &forma::model::FormValues) -> Result<Self, EngineError> {
        Ok(Self {
            name: form.text("name")?.into(),
            public: form.bool("public")?,
            level: form.number("level")?,
            region: form.choice("region")?,
        })
    }

    pub fn region_name(&self, locale: Localizer) -> &str {
        locale.text(REGIONS[self.region])
    }
}

pub(crate) const PLAYER_CHARS: &str =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_";
const INPUT_LIMIT: u16 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguageChoice {
    Auto,
    English,
    Chinese,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Category(u8),
    Open(DemoPage),
    Back,
    Reset,
    Set(u8, u8),
    Press,
    Refresh,
    CycleTheme,
    Preferences,
    Language,
    ChooseLanguage(LanguageChoice),
    Contrast,
    Motion,
    ShowModal,
    TogglePopover,
    Cancel,
    Confirm,
    Pick(u8),
    Toggle(u8),
    Pause,
    Step,
    Activate,
    Undo,
    Redo,
    Clear,
    ApplySelection,
    Direction(forma::model::Direction),
    Score(crate::matchday::Change),
    Music(crate::music::Command),
    Seek,
    Display(displays::Command),
    SharedMatch,
}

impl Action {
    /// Volume edits must not retrigger a note or replace the playback clock.
    pub(crate) fn changes_transport(self) -> bool {
        match self {
            Self::Music(crate::music::Command::Volume(_)) => false,
            Self::Seek | Self::Music(_) => true,
            _ => false,
        }
    }
}

impl From<crate::matchday::Action> for Action {
    fn from(action: crate::matchday::Action) -> Self {
        match action {
            crate::matchday::Action::Update(change) => Self::Score(change),
            crate::matchday::Action::Close => Self::Back,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Overlay {
    #[default]
    Idle,
    Languages,
    Preferences,
    Popover,
    Modal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Demo {
    pub(crate) score: crate::matchday::Score,
    pub(crate) music: crate::music::Player,
    pub(crate) displays: displays::Settings,
    pub(crate) editor: Option<std::sync::Arc<editor::Editor>>,
    pub(crate) live: simulation::Simulation,
    pub(crate) page_state: PageState,
    pub(crate) overlay: Overlay,
    pub(crate) selection: u8,
    pub(crate) category: u8,
    pub(crate) navigation: Navigator<DemoPage>,
    pub(crate) player: String,
    pub(crate) online: usize,
    pub(crate) high_contrast: bool,
    pub(crate) player_reduced_motion: bool,
    pub(crate) host_reduced_motion: bool,
    pub(crate) locale: Localizer,
    pub(crate) client_locale: Localizer,
    pub(crate) preference: LocalePreference,
    pub(crate) theme: u8,
    pub(crate) status: forma::i18n::Key,
}

impl Default for Demo {
    fn default() -> Self {
        Self::new(DemoPage::Home)
    }
}

impl Demo {
    pub(crate) fn reduced_motion(&self) -> bool {
        self.host_reduced_motion || self.player_reduced_motion
    }

    pub(crate) fn new(page: DemoPage) -> Self {
        let mut demo = Self {
            score: Default::default(),
            music: Default::default(),
            displays: Default::default(),
            editor: None,
            live: Default::default(),
            page_state: page.initial(),
            overlay: Overlay::Idle,
            selection: 0,
            category: 0,
            navigation: Navigator::default(),
            player: "Alex".into(),
            online: 24,
            high_contrast: false,
            player_reduced_motion: false,
            host_reduced_motion: false,
            locale: msg::CATALOG.default_locale(),
            client_locale: msg::CATALOG.default_locale(),
            preference: LocalePreference::Auto,
            theme: 0,
            status: msg::blank(),
        };
        demo.open(page);
        demo
    }

    pub(crate) fn set_client_locale(&mut self, tag: &str) {
        self.client_locale = msg::CATALOG.resolve(tag);
        self.locale = msg::CATALOG.select(&self.preference, self.client_locale.tag());
    }
    pub(crate) fn status(&self) -> &'static str {
        self.locale.text(self.status)
    }
    pub(crate) fn page(&self) -> DemoPage {
        self.page_state.page()
    }

    pub(crate) fn theme_name(&self) -> &'static str {
        THEMES[usize::from(self.theme)]
    }

    pub(crate) fn parameters(&self) -> Vec<Parameter> {
        if self.page() == DemoPage::Lab && self.category != CONTROLS {
            vec![]
        } else if self.page() == DemoPage::Themes {
            vec![Parameter {
                label: self.locale.text(msg::palette()),
                choices: THEMES.to_vec(),
                selected: self.theme,
            }]
        } else {
            self.page_state.parameters(self.locale)
        }
    }

    pub(crate) fn open(&mut self, page: DemoPage) {
        self.navigation.open(page);
        self.category = page.metadata().category.unwrap_or(CONTROLS);
        self.enter(page);
    }
    #[cfg(any(
        feature = "build",
        all(feature = "plugin", not(target_arch = "wasm32"))
    ))]
    pub(crate) fn profile(&mut self, name: &str, online: usize) {
        self.player = if (1..=16).contains(&name.len())
            && name.chars().all(|letter| PLAYER_CHARS.contains(letter))
        {
            name.into()
        } else {
            "Player".into()
        };
        self.online = online;
    }
    fn enter(&mut self, page: DemoPage) {
        // Skill progress belongs to the session. Timers, cursors and games
        // start afresh when a page opens.
        self.live = simulation::Simulation {
            unlocked: self.live.unlocked,
            ..Default::default()
        };
        self.page_state = page.initial();
        if page == DemoPage::IconEditor {
            std::sync::Arc::make_mut(self.editor.get_or_insert_default()).cancel();
        }
        if let PageState::Progress { value, .. } | PageState::Lab { value, .. } =
            &mut self.page_state
        {
            *value = 6;
        }
        self.overlay = Overlay::Idle;
        self.selection = match page {
            DemoPage::Selection => 1,
            DemoPage::Lab => 5,
            _ => 0,
        };
        self.status = msg::blank();
    }

    #[cfg(any(feature = "build", target_arch = "wasm32"))]
    pub(crate) fn apply(&mut self, action: Action) -> Result<(), EngineError> {
        self.interact(action, None)
    }
    pub(crate) fn interact(
        &mut self,
        action: Action,
        local: Option<[i32; 2]>,
    ) -> Result<(), EngineError> {
        use Action::*;
        let mut status = msg::blank();
        if self.overlay == Overlay::Modal {
            self.status = match action {
                Confirm => msg::confirmed(),
                Cancel => msg::cancelled(),
                _ => return Err(EngineError::Field("invalid action for this page".into())),
            };
            self.overlay = Overlay::Idle;
            return Ok(());
        }
        let page = self.page();
        if self.overlay == Overlay::Languages && !matches!(action, Cancel | ChooseLanguage(_)) {
            return Err(EngineError::Field("language menu is open".into()));
        }
        if self.overlay == Overlay::Preferences
            && !matches!(action, Cancel | CycleTheme | Contrast | Motion)
        {
            return Err(EngineError::Field("preferences are open".into()));
        }
        let showcase = page == DemoPage::Lab && self.category == CONTROLS;
        if self.overlay == Overlay::Popover && action != TogglePopover {
            self.overlay = Overlay::Idle;
        }
        match action {
            Score(change) if page == DemoPage::Match => self.score.apply(change),
            Seek if page == DemoPage::Music => self.music.seek(local.map(|p| p[0])),
            Music(command) if page == DemoPage::Music => self.music.apply(command),
            Display(command) if page == DemoPage::PanelSettings => {
                if command == displays::Command::MoveHere && self.displays.board {
                    status = msg::board_moved();
                }
                self.displays.apply(command);
            }
            TogglePopover if showcase => {
                self.overlay = if self.overlay == Overlay::Popover {
                    Overlay::Idle
                } else {
                    Overlay::Popover
                };
            }
            Activate | Undo | Redo | Clear | Direction(_) if page == DemoPage::IconEditor => {
                return self.edit(action, local);
            }
            Step if self.reduced_motion() && matches!(page, DemoPage::Tempo | DemoPage::Motion) => {
                let step = if page == DemoPage::Tempo {
                    simulation::TEMPO_BEAT
                } else {
                    std::time::Duration::from_millis(200)
                };
                self.live.elapsed = self.live.elapsed.saturating_add(step);
            }
            Pause if matches!(page.presentation(), Presentation::LiveNativeDialog { .. }) => {
                self.live.paused = !self.live.paused
            }
            ApplySelection if matches!(page, DemoPage::Map | DemoPage::Skills) => {
                return self.live.interact(page, Activate, None);
            }
            Pause | Activate | Direction(_) if page.is_live_screen() => {
                return self.live.interact(page, action, local);
            }
            Category(category)
                if page == DemoPage::Lab && usize::from(category) < CATEGORIES.len() =>
            {
                self.category = category
            }
            Preferences if page.is_menu() => {
                self.overlay = Overlay::Preferences;
            }
            Cancel if matches!(self.overlay, Overlay::Preferences | Overlay::Languages) => {
                self.overlay = Overlay::Idle
            }
            Open(target) if page.is_menu() && target.is_menu() && target != page => {
                if target == DemoPage::Home {
                    self.open(target);
                } else {
                    if page == DemoPage::Home {
                        self.navigation.push(target)?;
                    } else {
                        self.navigation.replace(target);
                    }
                    self.enter(target);
                }
            }
            Open(target)
                if (page.is_menu()
                    && matches!(target, DemoPage::Music | DemoPage::PanelSettings))
                    || (page == DemoPage::Home
                        && DASHBOARD.iter().flatten().any(|e| e.page == target))
                    || (page == DemoPage::Experiences
                        && EXPERIENCES.iter().flatten().any(|e| e.page == target))
                    || (page == DemoPage::Lab
                        && target.metadata().category == Some(self.category))
                    || (showcase && target == DemoPage::Progress) =>
            {
                self.navigation.push(target)?;
                self.enter(target);
            }
            Back if page != DemoPage::Home => {
                let previous = self.navigation.back().copied().unwrap_or(DemoPage::Home);
                if previous == DemoPage::Home {
                    self.open(previous);
                } else {
                    self.enter(previous);
                }
            }
            Reset if showcase => {
                self.enter(DemoPage::Lab);
                status = msg::reset();
            }
            Reset if page.metadata().category.is_some() => {
                if page == DemoPage::IconEditor {
                    self.editor = None;
                } else if page == DemoPage::Skills {
                    self.live.unlocked = 0;
                } else if page == DemoPage::Themes {
                    self.theme = 0;
                }
                self.enter(page);
            }
            Refresh if page == DemoPage::Home => {
                status = msg::updated();
                self.live.elapsed = std::time::Duration::ZERO;
            }
            CycleTheme if self.overlay == Overlay::Preferences => {
                self.theme = (self.theme + 1) % THEMES.len() as u8
            }
            Language if page.is_menu() => self.overlay = Overlay::Languages,
            ChooseLanguage(choice) if self.overlay == Overlay::Languages => {
                self.preference = match choice {
                    LanguageChoice::Auto => LocalePreference::Auto,
                    LanguageChoice::English => LocalePreference::Fixed("en-US".into()),
                    LanguageChoice::Chinese => LocalePreference::Fixed("zh-CN".into()),
                };
                self.locale = msg::CATALOG.select(&self.preference, self.client_locale.tag());
                self.overlay = Overlay::Idle;
            }
            Contrast if self.overlay == Overlay::Preferences || showcase => {
                self.high_contrast = !self.high_contrast
            }
            Motion
                if !self.host_reduced_motion
                    && (self.overlay == Overlay::Preferences || showcase) =>
            {
                self.player_reduced_motion = !self.player_reduced_motion
            }
            Set(0, value) if page == DemoPage::Themes && usize::from(value) < THEMES.len() => {
                self.theme = value
            }
            Set(slot, value) if page != DemoPage::Lab || showcase => {
                if !self.page_state.set(slot, value)? {
                    return Ok(());
                }
                if page == DemoPage::IconEditor
                    && let Some(editor) = self.editor.as_mut()
                {
                    std::sync::Arc::make_mut(editor).cancel();
                }
                match self.page_state {
                    PageState::Selection { mode: 0, .. } if slot == 0 => self.selection = 1,
                    PageState::Collection { ref mut page, .. } if slot == 1 => *page = 0,
                    _ => {}
                }
            }
            Press => {
                status = match self.page_state {
                    PageState::Buttons {
                        state: 0, feedback, ..
                    } => [msg::success(), msg::warning(), msg::error()][usize::from(feedback)],
                    PageState::Lab { .. } if showcase => msg::applied(),
                    PageState::Activity {
                        mode: 0, compact, ..
                    } => {
                        self.select_day(local, compact != 0);
                        msg::blank()
                    }
                    PageState::Modal { .. } => msg::background_active(),
                    PageState::Popover { .. } => msg::anchor_clicked(),
                    PageState::Vectors { .. } => msg::shape_hit(),
                    _ => return Err(EngineError::Field("invalid action for this page".into())),
                }
            }
            ShowModal if page == DemoPage::Modal || showcase => self.overlay = Overlay::Modal,
            Pick(which) if page == DemoPage::Overlap && which < 2 => {
                status = [msg::circle(), msg::rhombus()][usize::from(which)]
            }
            Toggle(item) if item < 3 => match self.page_state {
                PageState::Selection {
                    mode: 0,
                    enabled: 0,
                } => self.selection = 1 << item,
                PageState::Selection { enabled: 0, .. } => self.selection ^= 1 << item,
                PageState::Lab { .. } if showcase => self.selection ^= 1 << item,
                _ => return Err(EngineError::Field("invalid selection".into())),
            },
            _ => return Err(EngineError::Field("invalid action for this page".into())),
        }
        self.status = status;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_motion_rejects_stale_toggles_and_preserves_personal_choices() {
        let mut demo = Demo::default();
        demo.apply(Action::Preferences).unwrap();
        for personal in [false, true] {
            demo.host_reduced_motion = true;
            assert!(demo.reduced_motion());
            assert!(demo.apply(Action::Motion).is_err());
            demo.host_reduced_motion = false;
            assert_eq!(demo.reduced_motion(), personal);
            demo.apply(Action::Motion).unwrap();
        }
    }

    #[test]
    fn dashboard_opens_each_card_directly_and_respects_modal_focus() {
        let mut demo = Demo::default();
        for card in DASHBOARD.iter().flatten() {
            let page = card.page;
            demo.apply(Action::Open(page)).unwrap();
            assert_eq!(demo.page(), page);
            demo.apply(Action::Back).unwrap();
            assert_eq!(demo.page(), DemoPage::Home);
            assert_eq!(demo.next_update(), None);
        }
        assert!(demo.apply(Action::Open(DemoPage::Chart)).is_err());
        demo.apply(Action::Preferences).unwrap();
        assert!(demo.apply(Action::Open(DemoPage::Skills)).is_err());
        demo.apply(Action::Cancel).unwrap();
        demo.apply(Action::Open(DemoPage::Experiences)).unwrap();
        demo.apply(Action::Open(DemoPage::Chart)).unwrap();
        demo.apply(Action::Back).unwrap();
        assert_eq!(demo.page(), DemoPage::Experiences);
    }

    #[test]
    fn skill_progress_survives_navigation_until_reset() {
        let mut demo = Demo::default();
        for action in [
            Action::Open(DemoPage::Skills),
            Action::ApplySelection,
            Action::Back,
            Action::Open(DemoPage::Map),
            Action::Back,
            Action::Open(DemoPage::Skills),
        ] {
            demo.apply(action).unwrap();
        }
        assert_eq!(demo.live.unlocked, 1);
        demo.apply(Action::Reset).unwrap();
        demo.apply(Action::Back).unwrap();
        assert_eq!(demo.live.unlocked, 0);
    }
}

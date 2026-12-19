use crate::msg;
use forma::i18n::{Key, Localizer};
use forma::model::EngineError;
use serde::{Deserialize, Serialize};

pub(crate) const CONTROLS: u8 = 1;
const STEPS: [Key; 11] = [
    msg::value_0(),
    msg::value_10(),
    msg::value_20(),
    msg::value_30(),
    msg::value_40(),
    msg::value_50(),
    msg::value_60(),
    msg::value_70(),
    msg::value_80(),
    msg::value_90(),
    msg::value_100(),
];
pub(crate) const CATEGORIES: [Key; 7] = [
    msg::layout(),
    msg::controls(),
    msg::data(),
    msg::layers(),
    msg::appearance(),
    msg::drawing(),
    msg::interaction(),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) enum Presentation {
    Screen,
    NativeDialog,
    LiveNativeDialog { exit: &'static str },
    NativeForm,
}

impl Presentation {
    #[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
    pub const fn can_update(self) -> bool {
        matches!(self, Self::Screen | Self::LiveNativeDialog { .. })
    }
}

impl DemoPage {
    pub(crate) const fn presentation(self) -> Presentation {
        match self {
            Self::GuildForm => Presentation::NativeForm,
            Self::Tempo => Presentation::LiveNativeDialog { exit: "exit" },
            Self::Collection | Self::Typography => Presentation::NativeDialog,
            Self::Home
            | Self::PanelSettings
            | Self::Music
            | Self::Match
            | Self::Motion
            | Self::Chart
            | Self::Map
            | Self::Skills
            | Self::Snake
            | Self::Lab
            | Self::IconEditor
            | Self::Activity
            | Self::Images
            | Self::Vectors
            | Self::Flex
            | Self::Grid
            | Self::Position
            | Self::Buttons
            | Self::Selection
            | Self::Progress
            | Self::Overlap
            | Self::Popover
            | Self::Modal
            | Self::Materials
            | Self::Themes
            | Self::Experiences
            | Self::Scroll
            | Self::Market => Presentation::Screen,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Parameter {
    pub label: &'static str,
    pub choices: Vec<&'static str>,
    pub selected: u8,
}

impl Parameter {
    pub fn value(&self) -> &'static str {
        self.choices[usize::from(self.selected)]
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Example {
    pub page: DemoPage,
    pub key: &'static str,
    pub title: Key,
    pub category: Option<u8>,
    pub icon: &'static str,
    pub detail: Key,
}

macro_rules! demo {
    ($($page:ident, $key:literal, $title:expr, $category:expr, $icon:literal, $detail:expr,
        { $($field:ident: $label:expr => $choices:expr),* };)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(try_from = "u8", into = "u8")]
        #[repr(u8)]
        pub enum DemoPage { $($page,)* }

        pub(crate) const PAGES: &[Example] = &[$(Example {
            page: DemoPage::$page, key: $key, title: $title,
            category: $category, icon: $icon, detail: $detail,
        },)*];
        impl DemoPage {
            pub const ALL: &[Self] = &[$(Self::$page,)*];
            pub(crate) fn metadata(self) -> &'static Example { &PAGES[self as usize] }
            pub(crate) fn initial(self) -> PageState {
                match self { $(Self::$page => PageState::$page { $($field: 0,)* },)* }
            }
        }

        #[derive(Clone, Debug, PartialEq, Eq)]
        pub(crate) enum PageState { $($page { $($field: u8,)* },)* }
        impl PageState {
            pub fn page(&self) -> DemoPage {
                match self { $(Self::$page { .. } => DemoPage::$page,)* }
            }
            pub fn parameters(&self, locale:Localizer) -> Vec<Parameter> {
                match self {
                    $(Self::$page { $($field,)* } => vec![$(Parameter {
                        label: locale.text($label), choices: ($choices).map(|k|locale.text(k)).to_vec(), selected: *$field,
                    },)*],)*
                }
            }
            pub(crate) fn set(&mut self, slot: u8, value: u8) -> Result<bool, EngineError> {
                let fields: &mut [(&mut u8,usize)] = match self {
                    $(Self::$page { $($field,)* } => &mut [$(($field, $choices.len()),)*],)*
                };
                let (field, count) = fields.get_mut(usize::from(slot)).ok_or_else(|| EngineError::Field(format!("unknown parameter {slot}")))?;
                if usize::from(value) >= *count { return Err(EngineError::Field(format!("invalid value {value} for parameter {slot}"))); }
                Ok(std::mem::replace(*field, value) != value)
            }
        }
    }
}

demo! {
    Home, "home", msg::home(), None, "layout", msg::blank(), {};
    Lab, "lab", msg::components(), None, "layout", msg::blank(), {
        group: msg::party() => [msg::solo(), msg::duo(), msg::squad()], value: msg::progress() => STEPS };
    IconEditor, "icon-editor", msg::icon_editor(), Some(5), "pen", msg::draw_a_16_16_icon_and_preview(), {
        tool: msg::tool() => [msg::pen(),msg::line(),msg::fill(),msg::eraser()], ink: msg::color() => [msg::mint(),msg::sky(),msg::lilac(),msg::rose(),msg::sun(),msg::coral(),msg::snow(),msg::night()] };
    Flex, "flex", msg::flex(), Some(0), "layout", msg::arrange_items_in_rows_columns_or_a(), {
        direction: msg::direction() => [msg::row(), msg::column(), msg::wrap()], align: msg::alignment() => [msg::center(), msg::start(), msg::end()], gap: msg::gap() => [msg::value_12(), msg::value_4(), msg::value_24()] };
    Grid, "grid", msg::grid(), Some(0), "chart", msg::resize_columns_and_span_tiles_across_tracks(), {
        columns: msg::columns() => [msg::value_3(), msg::value_2(), msg::value_4()], span: msg::first_tile() => [msg::single(), msg::wide(), msg::tall()], ratio: msg::first_column() => [msg::equal(), msg::double()] };
    Position, "position", msg::position(), Some(0), "compass", msg::move_the_marker_or_nudge_it_by(), {
        horizontal: msg::horizontal() => [msg::center(), msg::left(), msg::right()], vertical: msg::vertical() => [msg::center(), msg::top(), msg::bottom()], offset: msg::fine_offset() => [msg::value_0(), msg::minus_eight(), msg::plus_eight()] };
    Buttons, "buttons", msg::buttons(), Some(CONTROLS), "check", msg::try_each_button_style_and_choose_a(), {
        variant: msg::style() => [msg::primary(), msg::secondary()], state: msg::state() => [msg::ready(), msg::disabled(), msg::loading()], feedback: msg::feedback() => [msg::success(), msg::warning(), msg::error()] };
    Selection, "selection", msg::selection(), Some(CONTROLS), "layout", msg::compare_single_and_multiple_selections(), {
        mode: msg::selection_mode() => [msg::single(), msg::multi()], enabled: msg::interaction() => [msg::on(), msg::off()] };
    GuildForm, "guild-form", msg::guild_form(), Some(CONTROLS), "type", msg::edit_a_guild_profile_in_a_native(), {};
    Progress, "progress", msg::progress(), Some(2), "chart", msg::set_a_checkpoint_for_the_current_journey(), {
        value: msg::value() => STEPS, threshold: msg::threshold() => [msg::value_80(), msg::value_50(), msg::value_20()] };
    Collection, "collection", msg::collection(), Some(2), "layout", msg::sort_and_filter_the_color_collection(), {
        order: msg::sort() => [msg::a_z(), msg::z_a()], filter: msg::filter() => [msg::all(), msg::warm(), msg::empty()], page: msg::page() => [msg::value_1(), msg::value_2(), msg::value_3()] };
    Scroll, "scroll", msg::scroll(), Some(2), "chart", msg::scroll_the_trail_list_and_pin_its(), {
        header: msg::header() => [msg::sticky(), msg::scroll()] };
    Overlap, "overlap", msg::overlap(), Some(3), "gem", msg::click_the_overlap_to_identify_the_top(), {
        front: msg::on_top() => [msg::circle(), msg::rhombus()], distance: msg::distance() => [msg::near(), msg::far()] };
    Popover, "popover", msg::popover(), Some(3), "compass", msg::move_the_label_and_see_it_stay(), {
        side: msg::side() => [msg::top(), msg::right(), msg::bottom(), msg::left()], gap: msg::gap() => [msg::value_8(), msg::value_16()], anchor: msg::anchor() => [msg::center(), msg::edge()] };
    Modal, "modal", msg::modal(), Some(3), "check", msg::open_a_prompt_to_isolate_keyboard_and(), {
        tone: msg::emphasis() => [msg::normal(), msg::warning()] };
    Typography, "typography", msg::typography(), Some(4), "type", msg::adjust_the_type_size_alignment_and_line(), {
        size: msg::type_size() => [msg::large(), msg::regular()], align: msg::align() => [msg::center(), msg::start(), msg::end()], width: msg::measure() => [msg::wide(), msg::narrow()] };
    Materials, "materials", msg::materials(), Some(4), "drop", msg::compare_rounded_corners_borders_and_transparency(), {
        material: msg::overlay() => [msg::solid(), msg::glass()], radius: msg::corner_radius() => [msg::value_12(), msg::value_4(), msg::value_0()], finish: msg::finish() => [msg::plain(), msg::border(), msg::shadow()] };
    Themes, "themes", msg::themes(), Some(4), "star", msg::choose_a_color_palette_for_this_session(), {};
    Motion, "motion", msg::motion(), Some(5), "star", msg::catch_the_moving_target_with_the_pointer(), {};
    Chart, "chart", msg::live_chart(), Some(5), "chart", msg::inspect_the_last_eight_seconds_of_activity(), {};
    Map, "map", msg::world_map(), Some(6), "compass", msg::click_two_points_to_measure_distance_pan(), {};
    Skills, "skills", msg::skill_tree(), Some(6), "gem", msg::unlock_skills_along_the_branches_of_ember(), {};
    Snake, "snake", msg::snake(), Some(6), "layout", msg::steer_with_wasd_or_click_towards_the(), {};
    Tempo, "tempo", msg::tempo(), Some(4), "chart", msg::follow_the_beat_or_pause_the_clock(), {};
    Activity, "activity", msg::activity_report(), Some(5), "chart", msg::pick_a_day_clip_the_badge_or(), {
        mode: msg::overlay() => [msg::pass_through(), msg::block()], crop: msg::badge() => [msg::full(), msg::clipped()], compact: msg::chart_width() => [msg::wide(), msg::narrow()] };
    Images, "images", msg::image_playground(), Some(5), "gem", msg::compare_image_sizes(), {
        item: msg::item() => [msg::diamond(), msg::apple(), msg::compass()],
        mode: msg::mode() => [msg::image_contain(), msg::fill(), msg::image_natural()] };
    Vectors, "vectors", msg::vectors_rgba(), Some(5), "pen", msg::compare_svg_gradients_rgba_and_vector_calibration(), {
        mode: msg::mode() => [msg::showcase(), msg::shapes(), msg::color()] };
    Match, "match", msg::match_control(), None, "chart", msg::link_a_score_to_multiple_displays(), {};
    Market, "market", msg::market_inventory(), Some(2), "gem", msg::browse_items_and_inspect_their_localized_names(), {
        item: msg::item() => [msg::diamond(), msg::emerald(), msg::apple(), msg::compass()], locale: msg::language() => [msg::chinese(), msg::english()] };
    PanelSettings, "panel-settings", msg::panel_settings(), None, "layers", msg::place_and_manage_the_shared_scoreboard(), {};
    Music, "music", msg::music(), None, "music-note", msg::play_original_note_block_music(), {};
    Experiences, "experiences", msg::experiences(), None, "compass", msg::choose_an_experience(), {};
}

/// A launcher card uses the page's name plus a short location or category.
#[derive(Clone, Copy)]
pub(super) struct Experience {
    pub page: DemoPage,
    pub caption: Key,
}

impl Experience {
    const fn new(page: DemoPage, caption: Key) -> Self {
        Self { page, caption }
    }

    pub fn title(self) -> Key {
        match self.page {
            DemoPage::Market => msg::market(),
            page => page.metadata().title,
        }
    }
}

pub(super) const MAP: Experience = Experience::new(DemoPage::Map, msg::sky_islands());
pub(super) const SKILLS: Experience = Experience::new(DemoPage::Skills, msg::ember_peaks());
pub(super) const MARKET: Experience = Experience::new(DemoPage::Market, msg::sunlit_harbor());

pub(super) const SHORTCUTS: [Experience; 3] = [
    Experience::new(DemoPage::Snake, msg::arcade()),
    Experience::new(DemoPage::IconEditor, msg::creative()),
    Experience::new(DemoPage::Match, msg::scoreboard()),
];
pub(super) const DASHBOARD: [[Experience; 3]; 2] = [SHORTCUTS, [MAP, SKILLS, MARKET]];
// Row and column also select the matching cell on the thumbnail sheet.
pub(super) const EXPERIENCES: [[Experience; 3]; 3] = [
    DASHBOARD[0],
    DASHBOARD[1],
    [
        Experience::new(DemoPage::Chart, msg::activity()),
        Experience::new(DemoPage::GuildForm, msg::recruitment()),
        Experience::new(DemoPage::Tempo, msg::rhythm()),
    ],
];

impl TryFrom<u8> for DemoPage {
    type Error = EngineError;
    fn try_from(value: u8) -> Result<Self, EngineError> {
        Self::ALL
            .get(usize::from(value))
            .copied()
            .ok_or_else(|| EngineError::Field(format!("unknown page {value}")))
    }
}
impl From<DemoPage> for u8 {
    fn from(value: DemoPage) -> Self {
        value as u8
    }
}

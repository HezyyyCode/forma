//! Liquid Glass menu state and messages.
use forma::prelude::{Command, Effects, Model, Program, UpdateContext};

pub const ROUTES: [(&str, &str, &str); 3] = [
    ("Sunrise Ridge", "Alpine trail", "18 min"),
    ("Mirror Lake", "Lakeside walk", "12 min"),
    ("Cedar Valley", "Forest path", "24 min"),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Explore,
    Saved,
    Settings,
}

#[derive(Clone)]
pub struct State {
    pub page: Page,
    pub route: usize,
    pub saved: [bool; 3],
    pub shortest: bool,
    pub volume: u32,
    pub reduce_transparency: bool,
    pub reduced: bool,
    pub contrast: bool,
    pub confirming: bool,
}

impl std::fmt::Display for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Explore => "explore",
            Self::Saved => "saved",
            Self::Settings => "settings",
        })
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            page: Page::Explore,
            route: 0,
            saved: [false, true, false],
            shortest: false,
            volume: 65,
            reduce_transparency: false,
            reduced: false,
            contrast: false,
            confirming: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Msg {
    Page(Page),
    Route(usize),
    Save(bool),
    Shortest(bool),
    Volume(u32),
    ReduceTransparency(bool),
    Reduced(bool),
    Contrast(bool),
    Confirm(bool),
    Reset,
    Resume,
}

fn update(model: &mut Model<'_, State>, msg: Msg, _: UpdateContext) -> Effects<Msg> {
    match msg {
        Msg::Page(page) => model.write().page = page,
        Msg::Route(index) => {
            let state = model.write();
            state.route = index;
            state.page = Page::Explore;
        }
        Msg::Save(value) => {
            let state = model.write();
            state.saved[state.route] = value;
        }
        Msg::Shortest(value) => model.write().shortest = value,
        Msg::Volume(value) => model.write().volume = value,
        Msg::ReduceTransparency(value) => model.write().reduce_transparency = value,
        Msg::Reduced(value) => model.write().reduced = value,
        Msg::Contrast(value) => model.write().contrast = value,
        Msg::Confirm(value) => model.write().confirming = value,
        Msg::Reset => {
            let state = model.write();
            *state = State {
                page: state.page,
                saved: state.saved,
                route: state.route,
                ..State::default()
            };
        }
        Msg::Resume => return Command::ClosePage.into(),
    }
    Effects::none()
}

pub fn app() -> Program<State, Msg> {
    let settings = State {
        page: Page::Settings,
        ..State::default()
    };
    let mut app = Program::with_model(State::default, update)
        .sample(settings.clone())
        .sample(State {
            confirming: true,
            ..settings.clone()
        })
        .sample(State {
            contrast: true,
            reduce_transparency: true,
            reduced: true,
            ..settings
        })
        .sample(State {
            page: Page::Saved,
            saved: [false; 3],
            ..State::default()
        })
        .sample(State {
            page: Page::Saved,
            saved: [true; 3],
            ..State::default()
        });
    for route in 0..ROUTES.len() {
        app = app.sample(State {
            route,
            shortest: true,
            saved: [true; 3],
            ..State::default()
        });
    }
    app
}

pub fn route_order(s: &State) -> impl Iterator<Item = usize> + '_ {
    let order = if s.shortest { [1, 0, 2] } else { [0, 1, 2] };
    order
        .into_iter()
        .filter(|&i| s.page != Page::Saved || s.saved[i])
}

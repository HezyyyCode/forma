use forma::theme::{Color, Theme, ThemeLayer};

struct Colors {
    surface: u32,
    control: u32,
    text: u32,
    muted: u32,
    accent: u32,
    panel: u32,
}

impl Colors {
    fn tokens(&self) -> [(Color, u32); 8] {
        [
            (Color::Surface, self.surface),
            (Color::Control, self.control),
            (Color::Text, self.text),
            (Color::Muted, self.muted),
            (Color::Border, self.panel),
            (Color::SurfaceRaised, self.panel),
            (Color::Accent, self.accent),
            (Color::OnAccent, self.surface),
        ]
    }
}

struct Palette {
    name: &'static str,
    base: fn() -> Theme,
    standard: Colors,
    contrast: Colors,
}

const PALETTES: [Palette; 4] = [
    Palette {
        name: "Midnight",
        base: Theme::dark,
        standard: Colors {
            surface: 0x101b24,
            control: 0x304653,
            text: 0xf5fbff,
            muted: 0xb3c8d6,
            accent: 0x79efc4,
            panel: 0x1a2a37,
        },
        contrast: Colors {
            surface: 0x071322,
            control: 0x142e48,
            text: 0xffffff,
            muted: 0xe0f1ff,
            accent: 0x8effda,
            panel: 0x0b2036,
        },
    },
    Palette {
        name: "Daylight",
        base: Theme::light,
        standard: Colors {
            surface: 0xfffaf1,
            control: 0xe4e6ec,
            text: 0x112533,
            muted: 0x49627a,
            accent: 0x3354ad,
            panel: 0xf3f0eb,
        },
        contrast: Colors {
            surface: 0xffffff,
            control: 0xe3efff,
            text: 0x06162c,
            muted: 0x213a56,
            accent: 0x003a93,
            panel: 0xbed7fc,
        },
    },
    Palette {
        name: "Contrast",
        base: Theme::dark,
        standard: Colors {
            surface: 0x141821,
            control: 0x526178,
            text: 0xffffff,
            muted: 0xeeeeee,
            accent: 0x89ecff,
            panel: 0x202635,
        },
        contrast: Colors {
            surface: 0x090a0e,
            control: 0x252735,
            text: 0xffffff,
            muted: 0xf8f8fa,
            accent: 0x8efff9,
            panel: 0x141620,
        },
    },
    Palette {
        name: "Forest",
        base: Theme::dark,
        standard: Colors {
            surface: 0x192e2a,
            control: 0x486247,
            text: 0xecffd9,
            muted: 0xacc6a2,
            accent: 0xd0ed8c,
            panel: 0x263e37,
        },
        contrast: Colors {
            surface: 0x091e15,
            control: 0x173926,
            text: 0xfafff1,
            muted: 0xe3f7cf,
            accent: 0xc0ff80,
            panel: 0x102c1e,
        },
    },
];

pub(crate) const THEMES: [&str; PALETTES.len()] = {
    let mut names = [""; PALETTES.len()];
    let mut index = 0;
    while index < names.len() {
        names[index] = PALETTES[index].name;
        index += 1;
    }
    names
};

pub(crate) fn theme(index: u8, mut layer: ThemeLayer) -> Theme {
    let palette = &PALETTES[usize::from(index)];
    layer.colors.extend(palette.standard.tokens());
    layer.contrast_colors.extend(palette.contrast.tokens());
    (palette.base)().with_layer(&layer)
}

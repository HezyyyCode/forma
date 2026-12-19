use super::{Atlas, DENSITY, EngineError, ICON, Mask};
use zeno::{Cap, Join, Stroke, Transform};

// Bitmap font advances are measured up to the last nonzero column. A single
// nearly transparent texel column keeps optical padding inside the icon box.
fn register_texture(atlas: &mut Atlas, name: String, mut mask: Mask) -> Result<(), EngineError> {
    let stride = usize::from(mask.width);
    for row in mask
        .alpha
        .chunks_exact_mut(stride)
        .take(usize::from(DENSITY))
    {
        for pixel in &mut row[stride - usize::from(DENSITY)..] {
            *pixel = (*pixel).max(1);
        }
    }
    atlas.register_texture(name, mask)
}

const ICONS: &[(&str, &str)] = &[
    (
        "music-note",
        "M9 18V5L21 2V15M9 9L21 6M9 18A3.5 3 0 1 0 2 18A3.5 3 0 1 0 9 18M21 15A3.5 3 0 1 0 14 15A3.5 3 0 1 0 21 15",
    ),
    ("previous", "M5 4V20M20 4L9 12L20 20Z"),
    ("skip", "M19 4V20M4 4L15 12L4 20Z"),
    (
        "mountain",
        "M2 20L11 3L15 10L17 7L23 20ZM7 11L10 13L13 10L15 12",
    ),
    (
        "waves",
        "M2 7Q4 4 7 7T12 7T17 7T22 7M2 12Q4 9 7 12T12 12T17 12T22 12M2 17Q4 14 7 17T12 17T17 17T22 17",
    ),
    (
        "shop",
        "M3 10V21H21V10M2 10L5 3H19L22 10M2 10Q5 16 9 10Q12 16 15 10Q19 16 22 10M9 10L10 3M15 10L14 3M9 21V16H15V21",
    ),
    ("launch", "M6 18L18 6M5 6H18V19"),
    (
        "globe",
        "M2 12A10 10 0 1 0 22 12A10 10 0 1 0 2 12M2 12H22 M12 2C6 6 6 18 12 22C18 18 18 6 12 2Z",
    ),
    (
        "settings",
        "M10 2H14L15 5L17 6L20 5L22 9L20 11V13L22 15L20 19L17 18L15 19L14 22H10L9 19L7 18L4 19L2 15L4 13V11L2 9L4 5L7 6L9 5Z M8.5 12A3.5 3.5 0 1 0 15.5 12A3.5 3.5 0 1 0 8.5 12",
    ),
    ("arrow", "M3 12H21M13 4L21 12L13 20"),
    ("back", "M21 12H3M11 4L3 12L11 20"),
    ("next", "M9 5L16 12L9 19"),
    ("refresh", "M3 3V9H9 M3 9A9.3 9.3 0 1 1 3 15"),
    ("motion", "M4 5H17M1 12H13M4 19H17M17 8L21 12L17 16"),
    ("check", "M3 12L9 18L21 5"),
    (
        "gem",
        "M2 9L7 3H17L22 9L12 21Z M2 9H22M9 9L12 21L15 9L12 3Z",
    ),
    (
        "star",
        "M12 2L15 8L22 9L17 14L18 21L12 18L6 21L7 14L2 9L9 8Z",
    ),
    ("chart", "M4 20V13M12 20V4M20 20V9"),
    (
        "layout",
        "M5 3H19Q21 3 21 5V19Q21 21 19 21H5Q3 21 3 19V5Q3 3 5 3Z M3 9H21M10 9V21",
    ),
    ("drop", "M12 2Q4 11 4 14A8 8 0 0 0 20 14Q20 11 12 2Z"),
    ("type", "M4 8V4H20V8M12 4V20M8 20H16"),
    ("compass", "M21 3L15 15L3 21L9 9Z M9 9L15 15"),
    (
        "layers",
        "M2 7L12 2L22 7L12 12Z M2 12L12 17L22 12M2 17L12 22L22 17",
    ),
    ("pen", "M3 21L4 15L17 2L22 7L9 20Z M14 5L19 10"),
    (
        "controls",
        "M2 6H6M12 6H22M2 18H12M18 18H22M6 6A3 3 0 1 0 12 6A3 3 0 1 0 6 6M12 18A3 3 0 1 0 18 18A3 3 0 1 0 12 18",
    ),
    (
        "users",
        "M2 21V19Q2 14 9 14Q16 14 16 19V21M5 7A4 4 0 1 0 13 7A4 4 0 1 0 5 7M17 4Q22 7 17 10M19 15Q22 16 22 21",
    ),
    (
        "focus",
        "M3 9V5Q3 3 5 3H9M15 3H19Q21 3 21 5V9M21 15V19Q21 21 19 21H15M9 21H5Q3 21 3 19V15M8 12A4 4 0 1 0 16 12A4 4 0 1 0 8 12",
    ),
    (
        "map",
        "M2 5L9 2L15 5L22 2V19L15 22L9 19L2 22Z M9 2V19M15 5V22",
    ),
    (
        "clock",
        "M2 12A10 10 0 1 0 22 12A10 10 0 1 0 2 12 M12 6V12L16 15",
    ),
];

pub(super) fn register(atlas: &mut Atlas) -> Result<(), EngineError> {
    let filled = [
        (
            "mark",
            32,
            "M1 8L16 0L31 8L16 16Z M1 11L14 18V32L1 25Z M17 18L30 11V18L17 25Z",
        ),
        (
            "contrast",
            ICON,
            "M12 1A11 11 0 1 0 12 23A11 11 0 1 0 12 1 M12 3.5V20.5A8.5 8.5 0 0 1 12 3.5",
        ),
        ("glint", 16, "M8 0Q9 7 16 8Q9 9 8 16Q7 9 0 8Q7 7 8 0Z"),
        ("circle", 64, "M0 32A32 32 0 1 0 64 32A32 32 0 1 0 0 32"),
        ("diamond", 64, "M32 0L64 32L32 64L0 32Z"),
        (
            "segment",
            16,
            "M4 0H12Q16 0 16 4V12Q16 16 12 16H4Q0 16 0 12V4Q0 0 4 0Z",
        ),
        ("orb", 16, "M0 8A8 8 0 1 0 16 8A8 8 0 1 0 0 8"),
        ("point", 4, "M0 2A2 2 0 1 0 4 2A2 2 0 1 0 0 2"),
        ("dot", 8, "M0 4A4 4 0 1 0 8 4A4 4 0 1 0 0 4"),
    ];
    let outlined = ICONS
        .iter()
        .map(|&(name, path)| (name, ICON, path, Some(2.)))
        .chain([(
            "wave",
            32,
            "M4 14V18 M8 10V22 M12 5V27 M16 12V20 M20 7V25 M24 11V21 M28 14V18",
            Some(2.25),
        )]);
    for (name, size, path, width) in filled
        .into_iter()
        .map(|(name, size, path)| (name, size, path, None))
        .chain(outlined)
    {
        let side = size * DENSITY;
        let scale = if size == ICON {
            f32::from(side) / 24.
        } else {
            f32::from(DENSITY)
        };
        let mut stroke = width.map(Stroke::new);
        let mut vector = zeno::Mask::new(path);
        vector
            .size(side.into(), side.into())
            .transform(Some(Transform::scale(scale, scale)));
        if let Some(stroke) = &mut stroke {
            vector.style(stroke.cap(Cap::Round).join(Join::Round));
        }
        register_texture(
            atlas,
            name.to_owned(),
            Mask {
                width: side,
                height: side,
                alpha: vector.render().0,
            },
        )?;
    }
    Ok(())
}

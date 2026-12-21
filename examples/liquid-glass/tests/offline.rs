//! Exercise the packaged menu and its per-player controls.
#![cfg(all(feature = "build", not(target_arch = "wasm32")))]
#[cfg(test)]
mod support;

#[cfg(test)]
use forma::{
    model::Shortcut,
    preview::{PreviewSession, Workbench},
};
#[cfg(test)]
use serde_json::{Value, json};

#[cfg(test)]
fn start() -> (PreviewSession<Workbench>, Value) {
    support::start(forma_liquid_glass::workbench().unwrap(), "Liquid Glass")
}

#[cfg(test)]
fn control<'a>(state: &'a Value, label: &str) -> &'a Value {
    state["frame"]["semantics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["label"] == label && !n["target"].is_null())
        .unwrap_or_else(|| panic!("missing action {label}"))
}

#[cfg(test)]
fn check_volume(session: &mut PreviewSession<Workbench>, settings: &Value) -> Value {
    let volume = control(settings, "Music volume");
    assert_eq!(volume["role"], "Slider");
    assert_eq!(volume["range"], json!({"min":0,"max":100,"value":65}));
    let index = serde_json::from_value(volume["target"]["index"].clone()).unwrap();
    let generation = serde_json::from_value(settings["generation"].clone()).unwrap();
    session.focus(generation, index).unwrap();
    let next = session
        .navigate(generation, Shortcut::Right)
        .unwrap()
        .unwrap();
    let adjusted: Value = serde_json::from_str(&next).unwrap();
    assert_eq!(control(&adjusted, "Music volume")["range"]["value"], 66);
    assert_eq!(adjusted["focused"], index);
    adjusted
}

#[test]
fn navigation_sorting_and_accessible_settings_are_live() {
    let sort = "Shortest first";
    let appearance = "Reduce transparency";
    let (mut session, initial) = start();
    let click = |session: &mut PreviewSession<Workbench>, state: &Value, label: &str| {
        support::click(session, state, |n| n["label"] == label)
    };
    let selected = |state: &Value, label: &str| control(state, label)["state"]["selected"] == true;
    assert!(selected(&initial, "Explore"));
    assert!(selected(&initial, "Sunrise Ridge"));
    let saved = click(&mut session, &initial, "Save trail");
    let library = click(&mut session, &saved, "Saved");
    assert!(selected(&library, "Saved") && !selected(&library, "Explore"));
    assert!(selected(&library, "Sunrise Ridge"));
    let sorted = click(&mut session, &library, sort);
    let top = |label| {
        control(&sorted, label)["target"]["regions"][0]["top"]
            .as_i64()
            .unwrap()
    };
    assert!(top("Mirror Lake") < top("Sunrise Ridge"));
    assert_eq!(control(&sorted, sort)["state"]["checked"], true);

    let mut settings = click(&mut session, &sorted, "Settings");
    assert!(selected(&settings, "Settings"));
    assert_eq!(control(&settings, appearance)["role"], "Switch");
    assert_eq!(control(&settings, "High contrast")["role"], "Switch");
    let options = [appearance, "High contrast", "Reduce motion"];
    // Flip individual preferences while others stay enabled, including
    // reversing a switch before its first transition has finished.
    let mut checked = [false; 3];
    for option in [0, 0, 1, 2, 0, 1, 1] {
        settings = click(&mut session, &settings, options[option]);
        checked[option] = !checked[option];
        for (label, expected) in options.into_iter().zip(checked) {
            assert_eq!(
                control(&settings, label)["state"]["checked"],
                expected,
                "{label}"
            );
        }
    }
    let adjusted = check_volume(&mut session, &settings);
    let dialog = click(&mut session, &adjusted, "Reset settings");
    let cancelled = click(&mut session, &dialog, "Cancel");
    assert_eq!(control(&cancelled, "Music volume")["range"]["value"], 66);
    let dialog = click(&mut session, &cancelled, "Reset settings");
    let reset = click(&mut session, &dialog, "Reset");
    for label in options {
        assert_eq!(control(&reset, label)["state"]["checked"], false);
    }
    assert_eq!(control(&reset, "Music volume")["range"]["value"], 65);
    let library = click(&mut session, &reset, "Saved");
    assert!(selected(&library, "Sunrise Ridge"));
    assert_eq!(control(&library, sort)["state"]["checked"], false);
}

fn assert_dense_edge(rgba: &[u8], name: &str) {
    let (pixels, _) = rgba.as_chunks::<4>();
    assert!(
        pixels
            .chunks_exact(usize::from(forma::model::DENSITY))
            .any(|samples| samples.iter().any(|p| p[0].abs_diff(samples[0][0]) > 16)),
        "{name} edge lost its high-density coverage"
    );
}

#[test]
fn panes_leave_the_backdrop_to_the_host() {
    let (mut session, initial) = start();
    // Keep samples clear of labels, icons and neighboring contours.
    assert_dense_edge(&session.pixels(295, 47, 10, 10).unwrap(), "Explore tab");
    for (name, x, y) in [
        ("toolbar", 288, 30),
        ("panel", 199, 108),
        ("resume", 376, 456),
    ] {
        assert_dense_edge(&session.pixels(x, y, 20, 20).unwrap(), name);
    }
    let check = |session: &PreviewSession<Workbench>, solid| {
        let alpha = |x, y| session.pixels(x, y, 1, 1).unwrap()[3];
        for (x, y) in [(0, 0), (480, 98), (480, 446), (959, 539)] {
            assert_eq!(alpha(x, y), 0, "menu covered the backdrop at {x}, {y}");
        }
        for y in [33, 116, 460] {
            let a = alpha(480, y);
            assert!(a > 0, "missing pane at y={y}");
            assert_eq!(a == 255, solid, "unexpected pane opacity at y={y}");
        }
    };
    check(&session, false);
    let mut state = support::click(&mut session, &initial, |n| n["label"] == "Settings");
    for name in ["High contrast", "Reduce transparency"] {
        for solid in [true, false] {
            state = support::click(&mut session, &state, |n| n["label"] == name);
            check(&session, solid);
        }
    }
}

#[test]
fn handles_reveal_the_track_only_while_pressed_and_transparency_is_enabled() {
    let (mut session, initial) = start();
    let mut state = support::click(&mut session, &initial, |n| n["label"] == "Settings");
    for preference in [None, Some("High contrast"), Some("Reduce transparency")] {
        if let Some(name) = preference {
            state = support::click(&mut session, &state, |n| n["label"] == name);
        }
        for name in ["Reduce motion", "Music volume"] {
            session.advance(400).unwrap();
            state = support::render(&mut session);
            let target = &control(&state, name)["target"];
            let region = &target["regions"][0];
            let [x, y, w, h] = ["left", "top", "width", "height"]
                .map(|k| serde_json::from_value(region[k].clone()).unwrap());
            if name == "Music volume" && preference.is_none() {
                // Above the rail, the curved handle must retain distinct samples
                // within a logical pixel after the atlas has been compiled.
                let band = session.pixels(x, y + h / 2 - 9, w, 1).unwrap();
                assert_dense_edge(&band, "slider");
            }
            let white = |session: &PreviewSession<Workbench>| {
                session
                    .pixels(x, y, w, h)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[..3].iter().all(|&v| v > 245))
                    .count()
            };
            let index = serde_json::from_value(target["index"].clone()).unwrap();
            let before = white(&session);
            for pressed in [Some(index), None] {
                let generation = serde_json::from_value(state["generation"].clone()).unwrap();
                session.set_pressed(generation, pressed).unwrap();
                session.advance(400).unwrap();
                state = support::render(&mut session);
                let after = white(&session);
                if pressed.is_some() && preference.is_none() {
                    assert!(
                        after + 1000 < before,
                        "{name} still opaque: {before} to {after}"
                    );
                } else {
                    assert_eq!(before, after, "{name}, {preference:?}");
                }
            }
        }
        if let Some(name) = preference {
            state = support::click(&mut session, &state, |n| n["label"] == name);
        }
    }
}

#[test]
fn glass_transitions_stay_within_one_third_of_the_component_budget() {
    let (mut session, mut state) = start();
    let check = |snapshot: &serde_json::Value| {
        let frame = &snapshot["frame"];
        let budget = &frame["budget"];
        assert!(
            budget["bytes"].as_u64().unwrap() * 3 <= budget["maxBytes"].as_u64().unwrap(),
            "{budget}"
        );
        assert!(frame["stream"]["downsample"].is_null());
    };
    check(&state);
    for name in ["Shortest first", "Settings", "Reset settings"] {
        state = support::click(&mut session, &state, |n| n["label"] == name);
        check(&state);
        for _ in 0..8 {
            session.advance(40).unwrap();
            state = support::render(&mut session);
            check(&state);
        }
    }
}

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
    support::start(forma_material::workbench().unwrap(), "Material")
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
    let sort = "Shortest";
    let appearance = "Dark theme";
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
    assert_eq!(control(&settings, "High contrast")["role"], "Checkbox");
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

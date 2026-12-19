//! Exercise the audio switch and reset action in a preview session.
#![cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
#[path = "../../offline.rs"]
mod offline;

#[test]
fn resetting_audio_clears_the_mute_switch() {
    let (mut session, initial) = offline::start(
        forma_quickstart::workbench().unwrap(),
        "Quickstart",
        |app| forma::preview::PreviewBundle::from_atlas(&app.build_atlas().unwrap()).unwrap(),
    );
    let checked = |state: &serde_json::Value| {
        state["frame"]["semantics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["label"] == "Mute music" && !n["target"].is_null())
            .unwrap()["state"]["checked"]
            .as_bool()
            .unwrap()
    };
    assert!(!checked(&initial));
    let muted = offline::click(&mut session, &initial, |n| n["label"] == "Mute music");
    assert!(checked(&muted));
    let reset = offline::click(&mut session, &muted, |n| n["label"] == "Reset");
    assert!(!checked(&reset));
}

//! Exercise the audio switch and reset action in a preview session.
#![cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
mod support;

#[test]
fn resetting_audio_clears_the_mute_switch() {
    let (mut session, initial) =
        support::start(forma_quickstart::workbench().unwrap(), "Quickstart");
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
    let thumb_x = |state: &serde_json::Value| {
        state["frame"]["boxes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["key"].as_str().unwrap().ends_with("/@:thumb"))
            .unwrap()["bounds"]["left"]
            .as_i64()
            .unwrap()
    };
    let off = thumb_x(&initial);
    assert!(!checked(&initial));
    let muted = support::click(&mut session, &initial, |n| n["label"] == "Mute music");
    assert!(checked(&muted));
    assert_eq!(thumb_x(&muted), off);
    session.advance(100).unwrap();
    let halfway = support::render(&mut session);
    assert!((off + 1..off + 14).contains(&thumb_x(&halfway)));
    let reset = support::click(&mut session, &halfway, |n| n["label"] == "Reset");
    assert!(!checked(&reset));
    assert_eq!(thumb_x(&reset), thumb_x(&halfway));
    session.advance(200).unwrap();
    assert_eq!(thumb_x(&support::render(&mut session)), off);
}

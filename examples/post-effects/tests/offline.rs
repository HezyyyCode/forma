//! Verify that effects change independently of the glyph stream.
#![cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
mod support;

use serde_json::json;

#[test]
fn effects_are_independent_and_ordered() {
    let app = forma_post_effects::workbench().unwrap();
    let (mut session, initial) = support::start(app, "Post effects");
    assert_eq!(
        initial["postEffects"],
        json!(["studio:frost", "studio:focus"])
    );
    let trail = support::click(&mut session, &initial, |n| n["label"] == "Motion trails");
    assert_eq!(
        trail["postEffects"],
        json!(["studio:frost", "studio:focus", "studio:trail"])
    );
    let reverse = support::click(&mut session, &trail, |n| n["label"] == "Reverse order");
    assert_eq!(
        reverse["postEffects"],
        json!(["studio:trail", "studio:focus", "studio:frost"])
    );
    let off = support::click(&mut session, &reverse, |n| n["label"] == "Depth of field");
    assert_eq!(off["postEffects"], json!(["studio:trail", "studio:frost"]));
}

#[test]
fn motion_preference_only_suppresses_the_trail() {
    let app = forma_post_effects::workbench().unwrap();
    let (mut session, initial) = support::start(app, "Post effects");
    let active = support::click(&mut session, &initial, |n| n["label"] == "Motion trails");
    session.reduce_motion(true);
    assert_eq!(
        support::render(&mut session)["postEffects"],
        initial["postEffects"]
    );
    session.reduce_motion(false);
    assert_eq!(
        support::render(&mut session)["postEffects"],
        active["postEffects"]
    );
}

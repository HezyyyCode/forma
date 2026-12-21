//! Check per-player theme changes in a preview session.
#![cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
mod support;

#[test]
fn changing_theme_only_affects_the_current_player() {
    let (mut session, dark) = support::start(forma_themes::workbench().unwrap(), "Themes");
    let day = support::click(&mut session, &dark, |n| n["label"] == "Change theme");
    assert_ne!(day["frame"]["stream"], dark["frame"]["stream"]);
    session.switch_player(1).unwrap();
    assert_eq!(
        support::render(&mut session)["frame"]["stream"],
        dark["frame"]["stream"]
    );
    session.switch_player(0).unwrap();
    assert_ne!(
        support::render(&mut session)["frame"]["stream"],
        dark["frame"]["stream"]
    );
}

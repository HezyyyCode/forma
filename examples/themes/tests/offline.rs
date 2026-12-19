//! Check per-player theme changes in a preview session.
#![cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
#[path = "../../offline.rs"]
mod offline;

#[test]
fn changing_theme_only_affects_the_current_player() {
    let (mut session, dark) = offline::start(forma_themes::workbench().unwrap(), "Themes", |app| {
        forma::preview::PreviewBundle::from_atlas(&app.build_atlas().unwrap()).unwrap()
    });
    let day = offline::click(&mut session, &dark, |n| n["label"] == "Change theme");
    assert_ne!(day["frame"]["stream"], dark["frame"]["stream"]);
    session.switch_player(1).unwrap();
    assert_eq!(
        offline::render(&mut session)["frame"]["stream"],
        dark["frame"]["stream"]
    );
    session.switch_player(0).unwrap();
    assert_ne!(
        offline::render(&mut session)["frame"]["stream"],
        dark["frame"]["stream"]
    );
}

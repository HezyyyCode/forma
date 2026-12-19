//! Check localized controls and plural forms in a preview session.
#![cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
#[path = "../../offline.rs"]
mod offline;

#[test]
fn arabic_party_size_uses_dual_and_singular_forms() {
    let (mut session, en) = offline::start(
        forma_localization::workbench().unwrap(),
        "Localization",
        |app| forma::preview::PreviewBundle::from_atlas(&app.build_atlas().unwrap()).unwrap(),
    );
    assert_eq!(en["direction"], "ltr");
    session.set_client_locale("ar_eg").unwrap();
    let mut state = offline::render(&mut session);
    assert_eq!(state["direction"], "rtl");
    for label in ["مستكشفان", "مستكشف واحد"] {
        state = offline::click(&mut session, &state, |n| n["label"] == "إزالة");
        assert!(
            state["frame"]["semantics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["label"] == label)
        );
    }
}

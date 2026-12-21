//! Check localized controls and plural forms in a preview session.
#![cfg(not(target_arch = "wasm32"))]
#[cfg(test)]
mod support;

#[test]
fn party_labels_follow_the_count_and_language_preference() {
    let (mut session, en) =
        support::start(forma_localization::workbench().unwrap(), "Localization");
    assert_eq!(en["direction"], "ltr");
    session.set_client_locale("ar_eg").unwrap();
    let mut state = support::render(&mut session);
    assert_eq!(state["direction"], "rtl");
    for label in ["مستكشفان", "مستكشف واحد", "لا يوجد مستكشفون"] {
        state = support::click(&mut session, &state, |n| n["label"] == "إزالة");
        assert!(
            state["frame"]["semantics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["label"] == label)
        );
    }
    state = support::click(&mut session, &state, |n| n["label"] == "دعوة");
    state = support::click(&mut session, &state, |n| n["label"] == "English");
    assert_eq!(state["direction"], "ltr");
    state = support::click(&mut session, &state, |n| n["label"] == "Follow client");
    assert_eq!(state["direction"], "rtl");
    session.open(1).unwrap();
    session.render().unwrap();
}

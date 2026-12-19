//! Check dashboard navigation in a preview session.
#![cfg(all(feature = "build", not(target_arch = "wasm32")))]
#[cfg(test)]
#[path = "../../offline.rs"]
mod offline;

#[test]
fn dashboard_opens_skills_and_keeps_titles_within_budget() {
    let (mut session, home) =
        offline::start(forma_demo::DemoPreview::default(), "Forma Demo", |_| {
            forma::preview::PreviewBundle::from_atlas(&forma_demo::pack_atlas().unwrap()).unwrap()
        });
    let info: serde_json::Value = serde_json::from_str(&session.info().unwrap()).unwrap();
    let index = info["entries"]
        .as_array()
        .unwrap()
        .iter()
        .position(|page| page["id"] == "skills")
        .unwrap();
    let skills = offline::click(&mut session, &home, |n| {
        n["target"]["action"]["Open"] == index
    });
    assert_eq!(skills["entry"], index);
    for state in [home, skills] {
        assert!(state["frame"]["titleBytes"].as_u64().unwrap() <= 8192);
    }
}

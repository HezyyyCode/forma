//! Native-only surfaces still use the same index, bundle and pack pipeline.
#![cfg(all(feature = "build", not(target_arch = "wasm32")))]

use forma_assets::GlyphIndex;
use forma_model::{EngineError, NativeForm, Node, Profile};
use forma_preview::{PreviewBundle, PreviewError, PreviewSession, Workbench};

#[test]
fn native_forms_and_text_round_trip_without_any_custom_glyphs() {
    let cases = [
        (
            "NativeForm",
            Workbench::new("Settings").native_form(
                "settings",
                "Settings",
                || NativeForm::new("Settings").toggle("music", "Music", true),
                |_, _| Ok(()),
            ),
        ),
        (
            "WorldPanel",
            Workbench::new("Sign").world_panel("sign", "Sign", Profile::new(120, 40), || {
                Node::text("title", "Ready").font(forma_model::Font::Native)
            }),
        ),
    ];
    for (surface, app) in cases {
        let mut atlas = app.build_atlas().unwrap();
        assert!(atlas.glyphs().is_empty());
        let encoded = PreviewBundle::encode(&atlas).unwrap();
        let offline = PreviewBundle::decode(&encoded).unwrap();
        app.validate(offline.index()).unwrap();
        let mut offline = PreviewSession::with_app(app.clone(), offline);
        let mut live = app.into_session().unwrap();
        let actual: serde_json::Value = serde_json::from_str(&live.render().unwrap()).unwrap();
        assert_eq!(actual["presentation"], surface);
        assert_eq!(
            actual,
            serde_json::from_str::<serde_json::Value>(&offline.render().unwrap()).unwrap()
        );
        let directory = tempfile::tempdir().unwrap();
        atlas
            .stage_hud_archive(directory.path())
            .unwrap()
            .publish()
            .unwrap();
        assert!(directory.path().join("forma.zip").metadata().unwrap().len() > 0);
    }
}

#[test]
fn empty_workbench_and_invalid_index_data_are_still_rejected() {
    assert!(matches!(
        Workbench::new("empty").into_session(),
        Err(PreviewError::Engine(EngineError::InvalidState(_)))
    ));
    assert!(GlyphIndex::decode(&[]).is_err());
    let bytes = GlyphIndex::default().encode().unwrap();
    let mut file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    file["samples"] = serde_json::json!([[0, false, [[1, 255]]]]);
    assert!(GlyphIndex::decode(&serde_json::to_vec(&file).unwrap()).is_err());
}

#[test]
fn duplicate_entry_ids_are_rejected_for_both_build_and_replay() {
    let app =
        Workbench::new("Settings").hud("main", "First", Default::default(), || Node::new("first"));
    let atlas = app.build_atlas().unwrap();
    let duplicate = app.hud("main", "Second", Default::default(), || Node::new("second"));
    for error in [
        duplicate.build_atlas().err(),
        duplicate.validate(atlas.index()).err(),
    ] {
        assert!(
            matches!(error, Some(EngineError::Field(message)) if message.contains("duplicate workbench entry id 'main'"))
        );
    }
}

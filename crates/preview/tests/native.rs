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
            Workbench::new("Sign").world_panel("sign", "Sign", Profile::new(120, 40), |_| {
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
        Workbench::new("Settings").hud("main", "First", Default::default(), |_| Node::new("first"));
    let atlas = app.build_atlas().unwrap();
    let duplicate = app.hud("main", "Second", Default::default(), |_| {
        Node::new("second")
    });
    for error in [
        duplicate.build_atlas().err(),
        duplicate.validate(atlas.index()).err(),
    ] {
        assert!(
            matches!(error, Some(EngineError::Field(message)) if message.contains("duplicate workbench entry id 'main'"))
        );
    }
}

#[test]
fn snapshot_lifetime_depends_only_on_the_open_window() {
    use forma_model::NativeDialogMode;
    use forma_render::NativeDialogSpec;
    for order in 0..3 {
        let mut session = Workbench::new("snap")
            .players(2)
            .native_dialog("d", "D", |env| {
                NativeDialogSpec::new(
                    NativeDialogMode::Snapshot,
                    Node::new("color")
                        .size(24, 24)
                        .bg_rgb(if env.reduced_motion {
                            0xff0000
                        } else {
                            0x00ff00
                        }),
                )
                .size(48, 48)
            })
            .into_session()
            .unwrap();
        session.render().unwrap();
        let initial = session.pixels(1, 1, 1, 1).unwrap();
        session.switch_player(1).unwrap();
        session.render().unwrap();
        if order == 0 {
            session.reduce_motion(true);
        }
        session.switch_player(0).unwrap();
        if order == 2 {
            session.render().unwrap();
        }
        session.reduce_motion(true);
        session.render().unwrap();
        assert_eq!(initial, session.pixels(1, 1, 1, 1).unwrap());
        session.open(0).unwrap();
        session.render().unwrap();
        assert_ne!(initial, session.pixels(1, 1, 1, 1).unwrap());
    }
}

#[test]
fn empty_and_closed_workbenches_have_consistent_environment() {
    assert!(Workbench::new("empty").post_resources().is_empty());
    let mut session = Workbench::new("screen")
        .screen(
            "a",
            "A",
            |_| Node::new("close").size(24, 24).on_click(()),
            |ctx, _| {
                ctx.close_page();
                Ok(())
            },
        )
        .into_session()
        .unwrap();
    session.reduce_motion(true);
    let first: serde_json::Value = serde_json::from_str(&session.render().unwrap()).unwrap();
    session
        .dispatch(
            serde_json::from_value(first["generation"].clone()).unwrap(),
            0,
        )
        .unwrap();
    let closed: serde_json::Value = serde_json::from_str(&session.render().unwrap()).unwrap();
    assert_eq!(closed["reducedMotion"], true);
    assert!(closed["nextMs"].is_null());
}

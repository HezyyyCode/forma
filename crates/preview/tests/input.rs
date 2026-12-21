//! Input dispatch through the same workbench interface as the browser.
#![cfg(all(feature = "build", not(target_arch = "wasm32")))]

use forma_model::{
    Affine2, Direction, Input, Layer, Modifiers, MouseButton, Node, Profile, Shortcut,
};
use forma_preview::{ActionContext, Workbench};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn generation(json: &str) -> serde_json::Result<u32> {
    #[derive(serde::Deserialize)]
    struct Snapshot {
        generation: u32,
    }
    Ok(serde_json::from_str::<Snapshot>(json)?.generation)
}

fn target<'a>(snapshot: &'a Value, key: &str) -> Option<&'a Value> {
    snapshot["frame"]["semantics"]
        .as_array()?
        .iter()
        .find(|node| node["key"] == key)?
        .get("target")
}

#[test]
fn preview_validates_targets_and_preserves_buttons_modifiers_and_local_pixels() {
    let view = |_: &forma_preview::PreviewEnvironment| {
        Node::stack("root").child(
            Node::new("tool")
                .at(10, 10)
                .size(20, 20)
                .layer(Layer {
                    transform: Affine2::scale(0.5, 0.5).unwrap(),
                    ..Layer::default()
                })
                .on_click("draw")
                .on_secondary("erase"),
        )
    };
    let events = Arc::new(Mutex::new(Vec::new()));
    let record = {
        let events = Arc::clone(&events);
        move |ctx: &mut ActionContext, action: &&'static str| {
            events.lock().unwrap().push((*action, ctx.input().clone()));
            Ok(())
        }
    };
    let workbench = Workbench::new("Tools")
        .screen("canvas", "Canvas", view, record.clone())
        .interactive_world_panel("panel", "Panel", Profile::new(60, 60), view, record);
    let mut session = workbench.into_session().unwrap();
    for entry in 0..2 {
        session.open(entry).unwrap();
        let initial = session.render().unwrap();
        let first = generation(&initial).unwrap();
        let snapshot: Value = serde_json::from_str(&initial).unwrap();
        let tool = target(&snapshot, "tool").unwrap();
        assert_eq!(tool["primary"], true);
        assert_eq!(tool["secondary"], true);
        assert_eq!(tool["drag"], false);
        let point = [16, 17];
        assert!(session.press(first, 1, point, false).is_err());
        assert!(session.press(first, 0, [2, 2], false).is_err());
        session.press(first, 0, point, true).unwrap();
        assert!(!session.secondary_press(first, point, false).unwrap());
        let second = generation(&session.render().unwrap()).unwrap();
        assert!(!session.secondary_press(first, point, false).unwrap());
        assert!(session.secondary_press(second, point, false).unwrap());
        session.render().unwrap();
        let press = |button, shift| Input::Press {
            thumb_value: None,
            size: [20, 20],
            local: [3, 5],
            button,
            modifiers: Modifiers { shift },
        };
        assert_eq!(
            events.lock().unwrap().drain(..).collect::<Vec<_>>(),
            [
                ("draw", press(MouseButton::Primary, true)),
                ("erase", press(MouseButton::Secondary, false)),
            ]
        );
    }
}

#[test]
fn dialog_tiles_and_confirmations_share_the_visible_target() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&events);
    let mut session = Workbench::new("Actions")
        .interactive_native_dialog(
            "menu",
            "Menu",
            |_| {
                Node::row("actions")
                    .child(
                        Node::new("open")
                            .size(300, 22)
                            .on_click("compact")
                            .at_width(48, Node::new("wide").size(300, 22).on_click("wide")),
                    )
                    .child(Node::new("close").size(36, 22).on_click("close"))
                    .into()
            },
            move |ctx, action| {
                recorded
                    .lock()
                    .unwrap()
                    .push((*action, ctx.input().clone()));
                Ok(())
            },
        )
        .into_session()
        .unwrap();

    let initial = session.render().unwrap();
    let first = generation(&initial).unwrap();
    let snapshot: Value = serde_json::from_str(&initial).unwrap();
    let open = target(&snapshot, "open").unwrap();
    assert_eq!(open["index"], 0);
    assert_eq!(open["primary"], true);
    assert_eq!(open["secondary"], false);
    assert!(open["regions"].as_array().unwrap().len() > 1);
    assert_eq!(target(&snapshot, "close").unwrap()["index"], 1);
    assert!(session.dispatch(first, 2).is_err());
    assert!(session.press(first, 1, [280, 5], false).is_err());
    session.press(first, 0, [280, 5], false).unwrap();
    let next = generation(&session.render().unwrap()).unwrap();
    session.dispatch(next, 1).unwrap();
    assert_eq!(
        *events.lock().unwrap(),
        [("wide", Input::Confirm), ("close", Input::Confirm)]
    );
}

#[test]
fn preview_routes_only_bound_keys_and_leaves_other_keys_for_focus() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&events);
    let mut session = Workbench::new("Settings")
        .screen(
            "audio",
            "Audio",
            |_| {
                Node::column("page")
                    .on_page_shortcut(Direction::Up, "back")
                    .child(
                        Node::new("volume")
                            .size(40, 20)
                            .on_click("mute")
                            .on_shortcut(Direction::Right, "louder"),
                    )
                    .child(Node::new("save").size(40, 20).on_click("save"))
            },
            move |ctx, action| {
                recorded
                    .lock()
                    .unwrap()
                    .push((*action, ctx.input().clone()));
                Ok(())
            },
        )
        .into_session()
        .unwrap();

    let snapshot: Value = serde_json::from_str(&session.render().unwrap()).unwrap();
    let first: u32 = serde_json::from_value(snapshot["generation"].clone()).unwrap();
    let volume_target = target(&snapshot, "volume").unwrap();
    let volume: usize = serde_json::from_value(volume_target["index"].clone()).unwrap();
    let save = &target(&snapshot, "save").unwrap()["index"];
    assert_eq!(snapshot["focused"], volume);
    assert_eq!(volume_target["shortcuts"], json!(["Up", "Right"]));
    assert_eq!(volume_target["keys"], json!(["Up", "Down", "Right"]));
    let envelope = |request: &Value| {
        json!({"client":0, "connection":snapshot["connection"], "mount":snapshot["mount"], "request":request}).to_string()
    };
    for request in [
        json!({"kind":"shortcut", "generation":first, "focus":volume, "key":3}),
        json!({"kind":"navigate", "generation":first, "key":3}),
        json!({"kind":"navigate", "generation":first, "key":"Right", "focus":save}),
        json!({"kind":"navigate", "generation":first, "key":"ArrowRight"}),
    ] {
        assert!(session.request(&envelope(&request)).is_err(), "{request}");
    }
    assert!(
        session
            .navigate(first, Shortcut::ShiftUp)
            .unwrap()
            .is_none()
    );
    let down = json!({"kind":"navigate", "generation":first, "key":"Down"});
    let moved = session.request(&envelope(&down)).unwrap().unwrap();
    let state: Value = serde_json::from_str(&moved).unwrap();
    assert_eq!(state["focused"], *save);
    assert!(events.lock().unwrap().is_empty());
    let current = generation(&moved).unwrap();
    assert!(
        session
            .navigate(current, Shortcut::Right)
            .unwrap()
            .is_none()
    );
    session.focus(current, volume).unwrap();
    let louder = session.navigate(current, Shortcut::Right).unwrap().unwrap();
    let second = generation(&louder).unwrap();
    assert!(session.navigate(current, Shortcut::Up).is_err());
    let back = session.navigate(second, Shortcut::Up).unwrap().unwrap();
    let third = generation(&back).unwrap();
    session.dispatch(third, volume).unwrap();
    assert!(session.navigate(third, Shortcut::Up).is_err());
    assert_eq!(
        *events.lock().unwrap(),
        [
            ("louder", Input::Shortcut(Shortcut::Right)),
            ("back", Input::Shortcut(Shortcut::Up)),
            ("mute", Input::Confirm),
        ]
    );
}

#[test]
fn page_shortcuts_work_without_a_focusable_target() {
    let mut session = Workbench::new("Page")
        .screen(
            "empty",
            "Empty",
            |_| Node::text("title", "Empty").on_page_shortcut(Shortcut::ShiftUp, ()),
            |ctx, ()| {
                assert_eq!(ctx.input(), &Input::Shortcut(Shortcut::ShiftUp));
                Ok(())
            },
        )
        .into_session()
        .unwrap();
    let initial = session.render().unwrap();
    let state: Value = serde_json::from_str(&initial).unwrap();
    assert!(state["focused"].is_null());
    let current = generation(&initial).unwrap();
    assert!(session.navigate(current, Shortcut::Up).unwrap().is_none());
    assert!(
        session
            .navigate(current, Shortcut::ShiftUp)
            .unwrap()
            .is_some()
    );
}

#[test]
fn hover_follows_the_pointer_across_relayout_and_clears_on_remount() {
    use std::sync::atomic::{AtomicBool, Ordering};

    fn hovered(snapshot: &str) -> Option<String> {
        let snapshot: Value = serde_json::from_str(snapshot).ok()?;
        let nodes = snapshot["frame"]["semantics"].as_array()?;
        let node = nodes
            .iter()
            .find(|node| node["interaction"]["hovered"] == true)?;
        Some(node["key"].as_str()?.to_owned())
    }

    let swapped = Arc::new(AtomicBool::new(false));
    let model = Arc::clone(&swapped);
    let mut session = Workbench::new("Pointer")
        .screen(
            "main",
            "Main",
            move |_| {
                let (a, b) = if model.load(Ordering::Relaxed) {
                    (60, 0)
                } else {
                    (0, 60)
                };
                Node::stack("page")
                    .child(Node::new("a").at(a, 0).size(40, 20).on_click(()))
                    .child(Node::new("b").at(b, 0).size(40, 20).on_click(()))
            },
            move |_, _| {
                swapped.store(true, Ordering::Relaxed);
                Ok(())
            },
        )
        .into_session()
        .unwrap();
    let first = generation(&session.render().unwrap()).unwrap();
    let hover = session.hover(first, Some([10, 5])).unwrap().unwrap();
    assert_eq!(hovered(&hover).as_deref(), Some("a"));
    session
        .press(generation(&hover).unwrap(), 0, [10, 5], false)
        .unwrap();
    let moved = session.render().unwrap();
    assert_eq!(hovered(&moved).as_deref(), Some("b"));
    session.open(0).unwrap();
    let fresh = session.render().unwrap();
    assert_eq!(hovered(&fresh), None);
    assert!(session.dispatch(generation(&moved).unwrap(), 0).is_err());
}

#[test]
fn world_hover_rejects_pending_and_superseded_input() {
    let mut session = Workbench::new("World")
        .interactive_world_panel(
            "panel",
            "Panel",
            Profile::new(100, 50),
            |_| Node::new("control").size(40, 20).on_click(()),
            |_, _| Ok(()),
        )
        .into_session()
        .unwrap();
    let first = generation(&session.render().unwrap()).unwrap();
    assert!(
        session
            .set_world_hover(first, Some(forma_preview::WorldHover::Control(0)))
            .unwrap()
            .is_some()
    );
    session.open(0).unwrap();
    assert!(session.set_world_hover(first, None).is_err());
    assert!(session.render().is_ok());
    assert!(
        session
            .set_world_hover(first, Some(forma_preview::WorldHover::Control(0)))
            .is_err()
    );
}

#[test]
fn semantic_feedback_preserves_the_published_pixels_without_requesting_a_repaint() {
    let mut session = Workbench::new("Feedback")
        .screen(
            "buttons",
            "Buttons",
            |_| {
                Node::stack("root")
                    .child(Node::new("a").size(40, 20).bg_rgb(0xff0000).on_click(()))
                    .child(
                        Node::new("b")
                            .at(44, 0)
                            .size(40, 20)
                            .bg_rgb(0x0000ff)
                            .on_click(()),
                    )
            },
            |_, _| Ok(()),
        )
        .into_session()
        .unwrap();
    let first = session.render().unwrap();
    let revision = generation(&first).unwrap();
    let pixels = session.pixels(0, 0, 90, 24).unwrap();
    for event in [
        session.navigate(revision, Shortcut::Right),
        session.hover(revision, Some([3, 4])),
    ] {
        let snapshot: Value = serde_json::from_str(&event.unwrap().unwrap()).unwrap();
        assert_eq!(snapshot["generation"], revision);
        assert_eq!(snapshot["damage"]["kind"], "none");
        assert_eq!(snapshot["focused"], 1);
        assert_eq!(session.pixels(0, 0, 90, 24).unwrap(), pixels);
    }
}

#[test]
fn canvas_prediction_and_cursor_bindings_reach_the_workbench() {
    use forma_model::{Cursor, CursorIcon, CursorPalette, CursorSize, CursorStyle, Theme, View};
    let style = CursorStyle {
        size: CursorSize::Large,
        palette: CursorPalette::Dark,
    };
    let program = forma_runtime::Program::new(|| (), |_, ()| {})
        .theme(Theme::dark().with_cursor(style))
        .screen("tools", |_| {
            View::from_node(
                Node::stack("root")
                    .child(
                        Node::new("ink")
                            .at(0, 0)
                            .size(40, 40)
                            .cursor(CursorIcon::Text),
                    )
                    .child(
                        Node::new("tool")
                            .at(50, 0)
                            .size(40, 40)
                            .cursor(Cursor::Hidden)
                            .on_drag(())
                            .drag_cursor(CursorIcon::Move),
                    ),
            )
        });
    let mut session = Workbench::program("Tools", program)
        .unwrap()
        .into_session()
        .unwrap();
    let snapshot: Value = serde_json::from_str(&session.render().unwrap()).unwrap();
    assert_eq!(snapshot["frame"]["allowsCursorPrediction"], true);
    assert_eq!(snapshot["frame"]["cursorStyle"], json!(style));
    assert_eq!(snapshot["frame"]["cursors"][0]["icon"], "Text");
    assert!(target(&snapshot, "root/ink").is_none());
    let tool = target(&snapshot, "root/tool").unwrap();
    assert_eq!(tool.get("cursor"), Some(&Value::Null));
    assert_eq!(tool["dragCursor"], "Move");
    assert_eq!(tool["index"], 0);
    session.reduce_motion(true);
    let reduced: Value = serde_json::from_str(&session.render().unwrap()).unwrap();
    assert_eq!(reduced["frame"]["allowsCursorPrediction"], false);
    session.reduce_motion(false);
    let restored: Value = serde_json::from_str(&session.render().unwrap()).unwrap();
    assert_eq!(restored["frame"]["allowsCursorPrediction"], true);
}

#[test]
fn a_scrolling_canvas_suspends_cursor_prediction_until_settled() {
    use forma_model::{Motion, ScrollAxis, ScrollBehavior, View};
    let program = forma_runtime::Program::new(|| (), |_, ()| {}).screen("rows", |_| {
        View::from_node(
            Node::stack("page").child(
                Node::column("rows")
                    .size(80, 40)
                    .scrollable(ScrollAxis::Vertical)
                    .scroll_behavior(ScrollBehavior::Smooth(Motion::ease_out_ms(100)))
                    .child(Node::new("tall").size(80, 200).bg_rgb(0x223344)),
            ),
        )
    });
    let mut session = Workbench::program("Rows", program)
        .unwrap()
        .into_session()
        .unwrap();
    let start = generation(&session.render().unwrap()).unwrap();
    let moved = session.scroll(start, [10, 10], [0, 40]).unwrap().unwrap();
    let snapshot: Value = serde_json::from_str(&moved).unwrap();
    assert_eq!(snapshot["frame"]["allowsCursorPrediction"], false);
    session.advance(150).unwrap();
    let settled: Value = serde_json::from_str(&session.render().unwrap()).unwrap();
    assert_eq!(settled["frame"]["allowsCursorPrediction"], true);
}

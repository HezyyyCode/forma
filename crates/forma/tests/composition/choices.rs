use forma::{
    drawing::*,
    model::{Input, Response, View},
    widgets::*,
};

#[test]
fn selection_follows_keys_across_reordering_relabeling_and_new_messages() {
    for role in [Role::Tab, Role::Radio] {
        let group = |active, reordered, title: &'static str| {
            let mut items = [("audio", text(title)), ("video", text("Video"))];
            if reordered {
                items.reverse();
            }
            let choose = move |key| {
                if key == "audio" {
                    if reordered { 10 } else { 1 }
                } else {
                    2
                }
            };
            let view = if role == Role::Tab {
                tabs(items, active, choose)
            } else {
                radio_group(items, active, choose)
            };
            stack([view.key("mode")])
                .key("prefs")
                .resolve(&Theme::dark().with_font(forma_model::Font::Native))
                .unwrap()
        };
        let mut atlas = Atlas::default();
        let engine = Engine::default();
        let mut frame =
            CanvasFrame::compile(&engine, &mut atlas, group("audio", false, "Audio")).unwrap();
        atlas.seal();
        for (active, reordered, label, message) in [
            ("audio", false, "Audio", 1),
            ("video", true, "Audio", 2),
            ("audio", true, "Sound", 10),
        ] {
            frame = frame
                .reconcile(&engine, atlas.index(), group(active, reordered, label))
                .unwrap();
            let choices: Vec<_> = frame.semantics.iter().filter(|s| s.role == role).collect();
            assert_eq!(choices.len(), 2);
            for item in choices {
                let selected = item.key == format!("prefs/mode/{active}");
                assert_eq!(item.state.selected, selected);
                assert_eq!(item.state.checked, selected && role == Role::Radio);
                if selected {
                    assert_eq!(
                        frame
                            .action(item.target.unwrap().0)
                            .unwrap()
                            .dispatch(&Input::Confirm),
                        Response::Message(message)
                    );
                }
            }
            let fresh =
                CanvasFrame::render(&engine, atlas.index(), group(active, reordered, label))
                    .unwrap();
            assert_eq!(frame.stream(), fresh.stream());
            assert_eq!(frame.targets(), fresh.targets());
        }
    }
}

#[test]
fn every_label_slot_preserves_the_subtree_and_its_bindings() {
    let label = || row([text("Title"), button("More").key("more").on_press(2)]).key("label");
    for view in [
        button(label()).on_press(1),
        switch(label(), true, |_| 1),
        checkbox(label(), false, |_| 1),
        tabs([("audio", label())], "audio", |_| 1),
        radio_group([("audio", label())], "audio", |_| 1),
    ] {
        let root = stack([view.key("host").map(|n| n * 10)])
            .key("left")
            .resolve(&Theme::dark())
            .unwrap();
        let frame = CanvasFrame::compile(
            &Engine::new(&crate::support::fonts()),
            &mut Atlas::default(),
            root,
        )
        .unwrap();
        let nested = frame
            .targets()
            .iter()
            .find(|hit| hit.area.key.ends_with("/label/more"))
            .unwrap();
        let rect = nested.area.bounds;
        let picked = frame
            .pick(f64::from(rect.left + 2), f64::from(rect.top + 2))
            .unwrap();
        assert_eq!(picked.0.dispatch(&Input::Confirm), Response::Message(20));
        assert!(frame.targets().iter().any(|hit| {
            frame
                .action(hit.id.0)
                .is_some_and(|b| b.dispatch(&Input::Confirm) == Response::Message(10))
        }));
    }
}

#[test]
fn missing_selections_are_empty_and_duplicate_keys_are_rejected() {
    let missing = radio_group([("a", text("A"))], "absent", |k| k)
        .resolve(&Theme::dark())
        .unwrap();
    assert!(!missing.tree().children[0].state.checked);
    let duplicate = tabs([("a", text("A")), ("a", text("B"))], "a", |k| k)
        .resolve(&Theme::dark())
        .unwrap();
    assert!(CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), duplicate).is_err());
}

#[test]
fn supplied_headings_and_generated_parts_have_independent_bindings() {
    let heading: View<'_, i32> = button("Audio").key("caption").on_press(0);
    let body = column([heading, stepper(0..=5, 1, |v| v as i32).key("volume")]).key("content");
    let tree = modal(card(body).size(200, 120).key("card"))
        .key("prefs")
        .resolve(&Theme::dark())
        .unwrap();
    let frame = CanvasFrame::compile(
        &Engine::new(&crate::support::fonts()),
        &mut Atlas::default(),
        tree,
    )
    .unwrap();
    for (suffix, msg) in [("caption", 0), ("volume/@0", 0), ("volume/@2", 2)] {
        let hit = frame
            .targets()
            .iter()
            .find(|h| h.area.key == format!("prefs/card/content/{suffix}"))
            .unwrap();
        assert_eq!(
            frame.action(hit.id.0).unwrap().dispatch(&Input::Confirm),
            Response::Message(msg)
        );
    }
}

#[test]
fn disclosures_bind_only_the_available_direction_and_remain_clickable_on_dialogs() {
    use forma::model::{Capabilities, Viewports};
    for (open, direction) in [(false, Direction::Right), (true, Direction::Left)] {
        let make = || accordion("Options", open, text("Details"), |v| v);
        let tree = make().resolve(&Theme::dark()).unwrap();
        let frame = CanvasFrame::compile(
            &Engine::new(&crate::support::fonts()),
            &mut Atlas::default(),
            tree,
        )
        .unwrap();
        let binding = frame
            .resolve_shortcut(frame.initial_focus(), direction)
            .unwrap();
        assert_eq!(
            binding.dispatch(&Input::Shortcut(direction.into())),
            Response::Message(!open)
        );
        let dialog = make()
            .resolve_for(
                &Theme::light(),
                &Viewports::default(),
                Capabilities::NATIVE_DIALOG,
            )
            .unwrap();
        assert!(dialog.tree().children[0].action.is_some());
        assert!(dialog.tree().children[0].shortcuts.is_empty());
    }
}

#[test]
fn select_anchors_unpositioned_content_to_the_trigger_within_its_scope() {
    let selector = select(
        button("Pick").key("trigger").size(100, 24).on_press(1),
        Some(
            menu([button("Choice").key("pick").on_press(2)])
                .key("choices")
                .width(120),
        ),
    )
    .key("items")
    .width(100);
    let page = stack([selector])
        .key("page")
        .resolve(&Theme::dark())
        .unwrap();
    let frame = CanvasFrame::compile(
        &Engine::new(&crate::support::fonts()),
        &mut Atlas::default(),
        page,
    )
    .unwrap();
    let boxes = frame.layout_boxes();
    let bounds = |key| boxes.iter().find(|area| area.key == key).unwrap().bounds;
    assert_eq!(
        bounds("page/items/choices").top,
        bounds("page/items/trigger").bottom() + 4
    );
    assert!(
        frame
            .semantics
            .iter()
            .find(|s| s.key == "page/items/trigger")
            .unwrap()
            .state
            .expanded
    );
    assert_eq!(frame.targets().len(), 2);
}

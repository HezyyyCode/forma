use forma::{
    drawing::*,
    model::{Input, Response, View},
    widgets::*,
};

#[test]
fn selection_follows_keys_across_reordering_relabeling_and_new_messages() {
    for (role, custom_fill) in [(Role::Tab, false), (Role::Tab, true), (Role::Radio, false)] {
        let mut theme = Theme::dark().with_font(Font::Native);
        if custom_fill {
            use forma::theme::{ButtonStyle, PaintPatch};
            theme = theme.with_style(
                ButtonStyle::default().base(PaintPatch::default().background(Color::Accent)),
            );
        }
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
                .resolve(&theme)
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
fn choice_indicators_cross_buttons_and_reverse_without_moving_the_targets() {
    use forma::motion::Tracks;
    use std::time::Duration;

    let theme = Theme::dark().with_font(Font::Native);
    let engine = Engine::default();
    for segmented in [false, true] {
        for width in [67, 91] {
            let view = |selected| {
                let items = [(0, text("One").width(67)), (1, text("Two").width(width))];
                let strip = if segmented {
                    segmented_control(items, selected, |v| v)
                } else {
                    tabs(items, selected, |v| v)
                };
                strip.key("mode").resolve(&theme).unwrap()
            };
            let mut atlas = Atlas::default();
            let start = view(0);
            let mut tracks = Tracks::default()
                .retarget(start.tree(), Duration::ZERO, false)
                .unwrap();
            let mut frame = CanvasFrame::compile(&engine, &mut atlas, start).unwrap();
            atlas.seal();
            frame
                .bind_layout(atlas.index(), &mut tracks, Duration::ZERO)
                .unwrap();
            let targets = [frame.bounds(0).unwrap(), frame.bounds(1).unwrap()];
            #[cfg(feature = "preview")]
            let bundle = forma::preview::PreviewBundle::from_atlas(&atlas).unwrap();
            let mut sample = |ms, selected| {
                let now = Duration::from_millis(ms);
                let mut next = view(selected);
                tracks = tracks.retarget(next.tree(), now, false).unwrap();
                tracks.sample(next.tree_mut(), now).unwrap();
                frame = frame.reconcile(&engine, atlas.index(), next).unwrap();
                frame.bind_layout(atlas.index(), &mut tracks, now).unwrap();
                assert_eq!(
                    [frame.bounds(0).unwrap(), frame.bounds(1).unwrap()],
                    targets
                );
                let bounds = frame
                    .layout_boxes()
                    .iter()
                    .find(|b| b.key == "mode/@:indicator")
                    .unwrap()
                    .bounds;
                #[cfg(feature = "preview")]
                if width == 67 {
                    use forma::preview::{RasterOptions, Rasterizer};
                    let pixels = Rasterizer::new(&bundle)
                        .rasterize_canvas(&frame, bounds, RasterOptions::default())
                        .unwrap();
                    let [_, r, g, b] = theme.color(Color::Accent).to_be_bytes();
                    let (pixels, rest) = pixels.as_chunks::<4>();
                    assert!(rest.is_empty() && !pixels.is_empty());
                    assert!(pixels.contains(&[r, g, b, 255]));
                }
                bounds
            };
            let start = sample(0, 1);
            let mid = sample(50, 1);
            let end = sample(200, 1);
            assert!(start.left < mid.left && mid.left < end.left);
            assert_eq!(start, targets[0]);
            assert_eq!(end, targets[1]);
            assert_eq!(sample(200, 0), end);
            let returning = sample(250, 0);
            assert!(mid.left < returning.left && returning.left < end.left);
            assert_eq!(sample(250, 1), returning);
            assert_eq!(sample(450, 1), end);
            if width == 67 {
                assert_eq!((mid.width, returning.width), (start.width, end.width));
            }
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

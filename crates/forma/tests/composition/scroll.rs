use forma::drawing::*;

#[test]
fn linked_views_use_the_same_geometry_before_after_and_inside_a_viewport() {
    let tree = |offset| {
        let horizontal = Node::new("horizontal")
            .at(0, 54)
            .size(100, 3)
            .scroll_thumb("viewport", [ThumbAxis::proportional(0), ThumbAxis::Fixed]);
        let vertical = Node::new("vertical")
            .width(3)
            .position(Position::Fixed(96, 0))
            .height(50)
            .scroll_thumb("viewport", [ThumbAxis::Fixed, ThumbAxis::proportional(0)]);
        let minimap = Node::new("window")
            .at(120, 0)
            .size(40, 40)
            .scroll_thumb("viewport", [ThumbAxis::proportional(0); 2]);
        let viewport = Node::stack("viewport")
            .size(100, 50)
            .scrollable(ScrollAxis::Both)
            .scroll_offset(offset, offset)
            .child(Node::new("content").size(200, 200).on_click("select"))
            .child(vertical);
        Node::stack("page")
            .children([horizontal, viewport, minimap])
            .scoped("map")
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let initial = CanvasFrame::compile(&engine, &mut atlas, tree(0)).unwrap();
    atlas.seal();
    let end = initial
        .scrolled(atlas.index(), [20, 20], [200, 200])
        .unwrap()
        .frame
        .unwrap();
    let direct = CanvasFrame::render(&engine, atlas.index(), tree(200)).unwrap();
    for frame in [&end, &direct] {
        let boxes = frame.layout_boxes();
        let bounds = |key| boxes.iter().find(|area| area.key == key).unwrap().bounds;
        assert_eq!(bounds("map/horizontal"), Rect::new(50, 54, 50, 3));
        assert_eq!(bounds("map/vertical"), Rect::new(96, 38, 3, 12));
        assert_eq!(bounds("map/window"), Rect::new(140, 30, 20, 10));
    }
}

#[test]
fn relative_placement_contributes_to_horizontal_scroll_extent() {
    let strip = Node::row("strip")
        .size(80, 24)
        .scrollable(ScrollAxis::Horizontal)
        .child(
            Node::new("tile")
                .size(80, 24)
                .position(Position::Relative(16, 0))
                .on_click(1),
        );
    let mut atlas = Atlas::default();
    let root = Node::stack("page").child(strip);
    let start = CanvasFrame::compile(&Engine::default(), &mut atlas, root).unwrap();
    assert_eq!(start.at(2., 12.), None);
    atlas.seal();
    let end = start
        .scrolled(atlas.index(), [40, 12], [50, 0])
        .unwrap()
        .frame
        .unwrap();
    assert_eq!(end.action(end.at(2., 12.).unwrap()), Some(&1));
    assert_eq!(end.bounds(0), Some(Rect::new(0, 0, 80, 24)));
}

#[test]
fn reconciliation_keeps_local_state_and_rebinds_actions_across_a_full_layout() {
    let make = |width, initial, action| {
        Node::stack("page").child(
            Node::column("items")
                .size(width, 24)
                .scrollable(ScrollAxis::Vertical)
                .scroll_offset(0, initial)
                .child(Node::new("first").height(24).on_click("start"))
                .child(
                    Node::new("second")
                        .height(24)
                        .on_click(action)
                        .tooltip(Node::text("help", "Details").font(forma_model::Font::Native)),
                ),
        )
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let mut original = CanvasFrame::compile(&engine, &mut atlas, make(80, 0, "old")).unwrap();
    std::sync::Arc::make_mut(&mut original.motion).focus_ms = 0;
    atlas.seal();
    let index = atlas.index();
    let active = original
        .scrolled(index, [10, 10], [0, 24])
        .unwrap()
        .frame
        .unwrap()
        .with_hover(index, Some("second"))
        .unwrap()
        .unwrap();
    let text = |frame: &CanvasFrame<&str>| {
        frame
            .stream()
            .runs
            .iter()
            .filter_map(GlyphRun::as_text)
            .collect::<String>()
    };
    assert!(text(&active).contains("Details"));
    for width in [80, 96] {
        let updated = active
            .reconcile(&engine, index, make(width, 0, "new"))
            .unwrap();
        let id = updated.at(5., 5.).unwrap();
        assert_eq!(updated.action(id), Some(&"new"));
        assert_eq!(updated.bounds(id), Some(Rect::new(0, 0, width.into(), 24)));
        assert_eq!(updated.motion.focus_ms, 0);
        assert!(!updated.motion.reduced);
        assert!(text(&updated).contains("Details"));
        let reset = updated
            .reconcile(&engine, index, make(width, 2, "new"))
            .unwrap();
        assert_eq!(reset.action(reset.at(5., 5.).unwrap()), Some(&"start"));
    }
}

#[test]
fn nested_viewports_pass_only_remaining_pixels_to_their_parent() {
    let inner = Node::<()>::column("inner")
        .size(100, 40)
        .scrollable(ScrollAxis::Vertical)
        .child(Node::new("content").size(100, 60));
    let outer = Node::column("outer")
        .size(100, 60)
        .scrollable(ScrollAxis::Vertical)
        .child(inner)
        .child(Node::new("tail").size(100, 100));
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(
        &Engine::default(),
        &mut atlas,
        Node::stack("root").child(outer),
    )
    .unwrap();
    atlas.seal();
    let moved = frame
        .scrolled(atlas.index(), [10, 10], [0, 39])
        .unwrap()
        .frame
        .unwrap();
    let top = |key| {
        moved
            .layout_boxes()
            .iter()
            .find(|b| b.key == key)
            .unwrap()
            .bounds
            .top
    };
    assert_eq!(top("inner"), -19);
    assert_eq!(top("content"), -39);
    assert_eq!(top("tail"), 21);
    let hints: Vec<_> = moved.scroll_hints().collect();
    assert!(forma::render::ScrollHint::accepts(
        &hints,
        [10, 10],
        [0, 24]
    ));
}

#[test]
fn a_buffered_window_uses_the_document_for_its_thumb_and_bubbles_excess_pixels() {
    use forma::prelude::{
        NodeId, Theme, VirtualList, column, scroll_bar, spacer, stack, text, virtual_list,
    };
    let data = VirtualList::new((0..100).map(|n| (n, 20))).unwrap();

    let list = virtual_list(&data, |_| text::<()>("Row"))
        .height(60)
        .controlled_scroll(forma::model::ScrollPosition::new([0, 1930]), |_| ())
        .key("rows")
        .width(100);
    let parent = column([list, spacer().height(200).grow(0)])
        .key("parent")
        .size(100, 80)
        .scrollable(ScrollAxis::Vertical);
    let id = NodeId::new("page").child("parent").child("rows");
    let bar = scroll_bar(&id, Axis::Vertical)
        .height(60)
        .key("bar")
        .at(104, 0);
    let tree = stack([parent, bar])
        .key("page")
        .resolve(&Theme::dark())
        .unwrap();
    let mut atlas = Atlas::default();
    let frame =
        CanvasFrame::compile(&Engine::new(&crate::support::fonts()), &mut atlas, tree).unwrap();
    let bounds = |frame: &CanvasFrame<_>, key| {
        frame
            .layout_boxes()
            .iter()
            .find(|b| b.key == key)
            .unwrap()
            .bounds
    };
    assert_eq!(bounds(&frame, "page/bar/@:thumb"), Rect::new(104, 51, 4, 8));
    atlas.seal();
    let update = frame.scrolled(atlas.index(), [10, 10], [0, 25]).unwrap();
    assert_eq!(update.actions.len(), 1);
    assert_eq!(update.actions[0].1.delta, [0, 10]);
    assert_eq!(bounds(&update.frame.unwrap(), "page/parent/rows").top, -15);
}

#[test]
fn scroll_respects_stacking_blockers_and_disabled_scopes() {
    let list = |id: &str| {
        Node::<()>::column(id)
            .size(80, 40)
            .scrollable(ScrollAxis::Vertical)
            .child(Node::new(format!("{id}/row")).size(80, 100).on_click(()))
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(
        &engine,
        &mut atlas,
        Node::stack("root").children([list("back"), list("front")]),
    )
    .unwrap();
    let next = frame
        .scrolled(atlas.index(), [3, 3], [0, 70])
        .unwrap()
        .frame
        .unwrap();
    assert_eq!(
        next.layout_boxes()
            .iter()
            .find(|b| b.key == "front/row")
            .unwrap()
            .bounds
            .top,
        -60
    );
    assert!(!next.can_scroll([3, 3], [0, 1]));
    let mut disabled = list("off");
    disabled.state.availability = Availability::Disabled;
    for cover in [
        disabled,
        Node::new("cover").size(80, 40).hit(HitBehavior::Block),
    ] {
        let frame = CanvasFrame::compile(
            &engine,
            &mut atlas,
            Node::stack("page").children([list("other"), cover]),
        )
        .unwrap();
        assert!(!frame.can_scroll([3, 3], [0, 1]));
    }
}

#[test]
fn incremental_scroll_matches_sticky_and_explicit_thumb_layout_after_patch() {
    let build = |offset| {
        Node::<()>::stack("page")
            .child(
                Node::new("thumb")
                    .at(86, 2)
                    .size(4, 8)
                    .scroll_thumb("list", [ThumbAxis::Fixed, ThumbAxis::Travel(32)]),
            )
            .child(
                Node::column("list")
                    .size(80, 40)
                    .scrollable(ScrollAxis::Vertical)
                    .scroll_offset(0, offset)
                    .child(Node::new("lead").size(80, 24).dynamic())
                    .child(
                        Node::new("heading")
                            .size(80, 16)
                            .position(Position::StickyTop(1)),
                    )
                    .child(Node::new("tail").size(80, 80)),
            )
    };
    let mut atlas = Atlas::default();
    let engine = Engine::default();
    let base = CanvasFrame::compile(&engine, &mut atlas, build(0)).unwrap();
    for y in [12, 40, 80] {
        let moved = base
            .scrolled(atlas.index(), [5, 5], [0, y])
            .unwrap()
            .frame
            .unwrap();
        let full = CanvasFrame::render(&engine, atlas.index(), build(y)).unwrap();
        let read = |f: &CanvasFrame<()>, key: &str| {
            f.layout_boxes()
                .iter()
                .find(|b| b.key == key)
                .unwrap()
                .bounds
        };
        assert_eq!(read(&moved, "heading").top, (24 - y).max(1));
        assert_eq!(read(&full, "thumb").top, 2 + 32 * y / 80);
        assert_eq!(read(&full, "thumb"), read(&moved, "thumb"));
        let changed = moved
            .patched(atlas.index(), FramePatch::default().translate("lead", 2, 0))
            .unwrap();
        assert_eq!(read(&changed, "lead").top, -y);
    }
}

#[test]
fn a_panel_without_buttons_scrolls_and_needs_no_interaction_entity() {
    let mut atlas = Atlas::default();
    let frame = WorldPanelFrame::compile(
        &Engine::default(),
        &mut atlas,
        Profile::new(180, 96),
        Node::<()>::stack("view")
            .size(120, 48)
            .scrollable(ScrollAxis::Vertical)
            .child(Node::new("body").size(110, 200).bg_rgb(0x121212)),
    )
    .unwrap();
    atlas.seal();
    assert!(frame.interaction_bounds().is_none());
    assert!(frame.can_scroll([4, 4], [0, 24]));
    let moved = frame
        .scrolled(atlas.index(), [4, 4], [0, 24])
        .unwrap()
        .frame
        .unwrap();
    assert_eq!(moved.scroll_regions().next().unwrap().1.offset, [0, 24]);
    assert!(!frame.same_input_map(&moved));
    assert_eq!(frame.scroll_regions().next().unwrap().1.offset, [0, 0]);
}

#[test]
fn world_hints_patch_only_the_viewer_drawing_and_need_no_click_proxy() {
    let mut atlas = Atlas::default();
    let frame = WorldPanelFrame::compile(
        &Engine::new(&crate::support::fonts()),
        &mut atlas,
        Profile::new(200, 120),
        Node::<()>::new("about")
            .size(40, 20)
            .tooltip(Node::text("help", "Info")),
    )
    .unwrap();
    atlas.seal();
    let target = frame.target_at(1., 1.).unwrap().id.0;
    let hint = frame
        .with_hover(atlas.index(), Some(target))
        .unwrap()
        .unwrap();
    assert_ne!(hint.planes(), frame.planes());
    assert!(frame.interaction_bounds().is_none());
    assert!(frame.same_input_map(&hint));
    assert!(
        hint.with_hover(atlas.index(), Some(target))
            .unwrap()
            .is_none()
    );
    let restored = hint.with_hover(atlas.index(), None).unwrap().unwrap();
    assert_eq!(restored.planes(), frame.planes());
}

#[test]
fn wheel_dispatch_follows_consumption_and_batches_reverse_from_the_clamped_offset() {
    let tree = || {
        let mut inner = Node::column("inner")
            .size(100, 40)
            .scrollable(ScrollAxis::Vertical)
            .child(Node::new("content").size(100, 60));
        inner.scroll_mut().action = Some("inner");
        let outer = Node::column("outer")
            .size(100, 60)
            .scrollable(ScrollAxis::Vertical)
            .child(inner)
            .child(Node::new("tail").size(100, 100));
        Node::stack("root").child(outer)
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let screen = CanvasFrame::compile(&engine, &mut atlas, tree()).unwrap();
    let panel =
        WorldPanelFrame::compile(&engine, &mut atlas, Profile::new(180, 96), tree()).unwrap();
    let point = [5, 5];
    let deltas = [[0, 24], [0, 24], [0, -8]];
    for (at, delta, can_scroll, dispatch) in [
        (point, [0, -12], false, false),
        (point, [0, 24], true, true),
        ([5, 50], [0, 24], true, false),
    ] {
        let route = screen.scroll_route(at, delta).unwrap();
        assert_eq!(Some(route), panel.scroll_route(at, delta));
        assert_eq!(
            (route.can_scroll, route.requires_dispatch),
            (can_scroll, dispatch)
        );
    }
    let screen = screen
        .scrolled_batch_at(atlas.index(), point, &deltas, None)
        .unwrap();
    let panel = panel
        .scrolled_batch_at(atlas.index(), point, &deltas, None)
        .unwrap();
    assert_eq!(screen.actions, panel.actions);
    assert_eq!(screen.actions.len(), 2);
    let offset = |i: usize| (screen.actions[i].1.offset[1], screen.actions[i].1.delta[1]);
    assert_eq!([offset(0), offset(1)], [(0, 20), (20, -8)]);
    assert_eq!(
        screen.frame.unwrap().declared_scroll_regions()[0].offset[1],
        28
    );
    assert_eq!(
        panel.frame.unwrap().declared_scroll_regions()[0].offset[1],
        28
    );
}

#[test]
fn only_the_overflow_reaches_a_bound_ancestor() {
    let inner = Node::column("inner")
        .size(100, 40)
        .scrollable(ScrollAxis::Vertical)
        .child(Node::new("content").size(100, 60));
    let mut outer = Node::column("outer")
        .size(100, 60)
        .scrollable(ScrollAxis::Vertical)
        .child(inner)
        .child(Node::new("tail").size(100, 100));
    outer.scroll_mut().action = Some("outer");
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(
        &Engine::default(),
        &mut atlas,
        Node::stack("root").child(outer),
    )
    .unwrap();
    let point = [5, 5];
    assert!(
        !frame
            .scroll_route(point, [0, 20])
            .unwrap()
            .requires_dispatch
    );
    assert!(
        frame
            .scroll_route(point, [0, 21])
            .unwrap()
            .requires_dispatch
    );
    let mut scroll = frame.scrolled(atlas.index(), point, [0, 21]).unwrap();
    assert_eq!(scroll.actions.pop().unwrap().1.delta, [0, 1]);
    assert_eq!(
        scroll.frame.unwrap().declared_scroll_regions()[1].offset[1],
        20
    );
}

#[test]
fn a_front_viewport_that_fits_its_contents_blocks_the_list_behind_it() {
    let viewport = |name, height| {
        Node::<()>::column(name)
            .size(80, 40)
            .scrollable(ScrollAxis::Vertical)
            .child(Node::new(format!("{name}/row")).size(80, height))
    };
    let tree = || Node::stack("page").children([viewport("back", 150), viewport("front", 24)]);
    let mut atlas = Atlas::default();
    let world = WorldPanelFrame::compile(
        &Engine::default(),
        &mut atlas,
        Profile::new(180, 96),
        tree(),
    )
    .unwrap();
    assert!(world.scroll_region_at([3, 3]).is_some());
    assert!(!world.can_scroll([3, 3], [0, 24]));
    let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, tree()).unwrap();
    assert!(!frame.can_scroll([3, 3], [0, 24]));
    let hints: Vec<_> = frame.scroll_hints().collect();
    assert!(!forma::render::ScrollHint::accepts(&hints, [3, 3], [0, 24]));
}

#[test]
fn preview_wheel_hints_preserve_shaped_viewport_hit_testing() {
    use forma::render::ScrollHint;
    let list = |id: &str, height| {
        Node::<()>::column(id)
            .size(80, 40)
            .scrollable(ScrollAxis::Vertical)
            .child(Node::new(format!("{id}/row")).size(80, height))
    };
    let tree = Node::stack("root").children([
        list("back", 150),
        list("front", 24).hit_shape(Shape::Circle).layer(Layer {
            transform: Affine2::scale(0.5, 0.5).unwrap(),
            ..Layer::default()
        }),
    ]);
    let frame = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), tree).unwrap();
    let json = serde_json::to_string(&frame.scroll_hints().collect::<Vec<_>>()).unwrap();
    let hints: Vec<ScrollHint> = serde_json::from_str(&json).unwrap();
    for (point, expected) in [([3, 3], true), ([26, 20], true), ([40, 20], false)] {
        assert_eq!(frame.can_scroll(point, [0, 24]), expected);
        assert_eq!(ScrollHint::accepts(&hints, point, [0, 24]), expected);
    }
}

#[test]
fn blockers_invalidate_wheel_routes_even_without_actions() {
    let tree = |hit| {
        Node::<()>::stack("page").children([
            Node::column("list")
                .size(80, 40)
                .scrollable(ScrollAxis::Vertical)
                .child(Node::new("row").size(80, 100)),
            Node::new("cover").size(80, 40).hit(hit),
        ])
    };
    let mut atlas = Atlas::default();
    let engine = Engine::default();
    let a = CanvasFrame::compile(&engine, &mut atlas, tree(HitBehavior::PassThrough)).unwrap();
    let b = CanvasFrame::compile(&engine, &mut atlas, tree(HitBehavior::Block)).unwrap();
    assert!(a.can_scroll([3, 3], [0, 24]));
    assert!(!a.same_input_map(&b));
    assert!(!forma::render::ScrollHint::accepts(
        &b.scroll_hints().collect::<Vec<_>>(),
        [3, 3],
        [0, 24]
    ));
    let a = WorldPanelFrame::compile(
        &engine,
        &mut atlas,
        Profile::new(100, 100),
        tree(HitBehavior::PassThrough),
    )
    .unwrap();
    let b = WorldPanelFrame::compile(
        &engine,
        &mut atlas,
        Profile::new(100, 100),
        tree(HitBehavior::Block),
    )
    .unwrap();
    assert!(!a.same_input_map(&b));
}

#[test]
fn bar_dispatches_to_the_document_selected_by_layout() {
    use forma::{
        model::Response,
        prelude::{Input, NodeId, ScrollPosition, Session, Theme, scroll_bar, stack},
    };
    let viewport = |name: &'static str| {
        stack([forma::widgets::spacer().size(80, 300)])
            .scrollable(ScrollAxis::Vertical)
            .controlled_scroll(ScrollPosition::default(), move |_| name)
            .height(60)
    };
    for (width, expected) in [(80, "narrow"), (110, "wide")] {
        let root = stack([
            viewport("narrow")
                .at_width(96, viewport("wide"))
                .key("rows")
                .width(width),
            scroll_bar(&NodeId::new("page").child("rows"), Axis::Vertical)
                .height(60)
                .at(120, 0),
        ])
        .key("page")
        .resolve(&Theme::dark())
        .unwrap();
        let frame = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), root).unwrap();
        let mut session = Session::default();
        session.publish(
            session.sample_requests(),
            frame.declared_scroll_regions(),
            None,
        );
        let id = frame.at(121., 28.).unwrap();
        assert_eq!(
            frame.action(id).unwrap().dispatch_in(
                &Input::Confirm,
                session.viewports(),
                session.id()
            ),
            Response::Message(expected)
        );
    }
}

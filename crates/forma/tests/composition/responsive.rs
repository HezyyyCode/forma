use forma::drawing::*;

#[test]
fn responsive_tooltips_follow_the_selected_owner_in_scoped_components() {
    let compact = Node::text("short", "Short")
        .font(forma_model::Font::Native)
        .on_click(1)
        .tooltip(Node::text("help", "Compact").font(forma_model::Font::Native));
    let wide = Node::text("long", "Long")
        .font(forma_model::Font::Native)
        .on_click(2)
        .tooltip(
            Node::text("help", "Base")
                .font(forma_model::Font::Native)
                .width(120)
                .at_width(
                    100,
                    Node::text("expanded-help", "Expanded").font(forma_model::Font::Native),
                ),
        );
    let root = Node::stack("page").child(compact.width(160).at_width(100, wide).scoped("toolbar"));
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    CanvasFrame::compile(&engine, &mut atlas, root.clone()).unwrap();
    atlas.seal();
    let frame = CanvasFrame::render(&engine, atlas.index(), root).unwrap();

    assert!(
        frame
            .with_hover(atlas.index(), Some("toolbar/unused"))
            .unwrap()
            .is_none()
    );
    let shown = frame
        .with_hover(atlas.index(), Some("toolbar/short"))
        .unwrap()
        .unwrap();
    let text = |frame: &CanvasFrame<i32>| {
        frame
            .stream()
            .runs
            .iter()
            .filter_map(GlyphRun::as_text)
            .collect::<String>()
    };
    assert!(!text(&frame).contains("Expanded"));
    assert!(text(&shown).contains("Expanded"), "{:?}", text(&shown));
    assert!(!text(&shown).contains("Base"));
    let hidden = shown.with_hover(atlas.index(), None).unwrap().unwrap();
    assert_eq!(text(&hidden), text(&frame));
}

#[test]
fn repeated_components_scope_grids_anchors_and_every_kind_of_binding_together() {
    let component = |scope: &'static str| {
        let area = |column| GridArea {
            column,
            row: 0,
            columns: 1,
            rows: 1,
        };
        let overlay = Node::new("tip")
            .size(16, 10)
            .position(Position::Anchor {
                target: "edit".into(),
                side: Side::Bottom,
                gap: 2,
                boundary: Boundary::Canvas,
            })
            .on_click(3);
        let panel = Node::new("grid")
            .height(24)
            .layout(Layout::Template {
                columns: vec![Size::Fr(1), Size::Fr(1)],
                areas: [("label".into(), area(0)), ("edit".into(), area(1))].into(),
            })
            .children([
                overlay,
                Node::new("edit")
                    .height(24)
                    .on_click(1)
                    .on_secondary(2)
                    .on_direction(|d| if d == Direction::Right { 4 } else { 5 }),
                Node::new("label").height(24),
            ]);
        Node::new("compact")
            .width(120)
            .at_width(80, Node::new("medium").at_width(100, panel))
            .scoped(scope)
            .map_actions(|action| (scope, action))
    };
    let tree = Node::row("page")
        .gap(10)
        .children([component("left"), component("right")])
        .scoped("settings");
    let frame = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), tree).unwrap();
    for (scope, x) in [("left", 60), ("right", 190)] {
        let hit = frame
            .targets()
            .iter()
            .find(|hit| hit.area.key == format!("settings/{scope}/edit"))
            .unwrap();
        assert_eq!(hit.area.bounds, Rect::new(x, 0, 60, 24));
        let id = frame.at(f64::from(x + 1), 5.).unwrap();
        assert_eq!(frame.action(id), Some(&(scope, 1)));
        assert_eq!(
            frame.action_for(id, MouseButton::Secondary),
            Some(&(scope, 2))
        );
        assert_eq!(
            frame.resolve_shortcut(Some(id), Direction::Right),
            Some(&(scope, 4))
        );
        let popup = frame.at(f64::from(x + 1), 27.).unwrap();
        assert_eq!(frame.action(popup), Some(&(scope, 3)));
    }
}

#[test]
fn changing_an_inactive_branch_cannot_patch_the_same_key_in_the_active_branch() {
    let page = |visible| {
        let item = |shown| {
            Node::new("shared")
                .size(30, 20)
                .visible(shown)
                .on_click("open")
        };
        Node::stack("page").child(
            Node::stack("compact")
                .width(120)
                .child(item(visible))
                .at_width(100, Node::stack("wide").child(item(true))),
        )
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(&engine, &mut atlas, page(true)).unwrap();
    atlas.seal();
    assert!(FramePatch::between(&page(true), &page(false)).is_none());
    let updated = frame
        .reconcile(&engine, atlas.index(), page(false))
        .unwrap();
    let fresh = CanvasFrame::render(&engine, atlas.index(), page(false)).unwrap();
    assert_eq!(updated.targets(), fresh.targets());
    assert_eq!(updated.action(updated.at(5., 5.).unwrap()), Some(&"open"));
}

#[test]
fn nested_breakpoints_share_one_width_and_edit_only_the_selected_branch() {
    let mut root = Node::new("compact")
        .at_width(100, Node::new("superseded"))
        .at_width(100, Node::new("medium").at_width(160, Node::new("wide")))
        .on_click(0);
    root.resolve_mut(160).action = Some(1);
    assert_eq!(root.resolve(99).action, Some(0));
    assert_eq!(root.resolve(100).key, "compact");
    assert_eq!(root.resolve(159).action, None);
    assert_eq!(root.resolve(160).key, "compact");
    assert_eq!(root.resolve(200).action, Some(1));
}

#[test]
fn tooltip_contents_cannot_collide_with_another_owner_and_size_against_the_canvas() {
    let first = Node::new("row").size(48, 24).on_click("row").tooltip(
        Node::text("label", "First")
            .font(forma_model::Font::Native)
            .size(Size::Percent(25), 20),
    );
    let second = Node::new("row/label")
        .size(48, 24)
        .on_click("label")
        .tooltip(Node::text("label", "Second").font(forma_model::Font::Native));
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(
        &Engine::default(),
        &mut atlas,
        Node::row("page").children([first, second]),
    )
    .unwrap();
    let first = frame
        .with_hover(atlas.index(), Some("row"))
        .unwrap()
        .unwrap();
    let key = forma::layout::tooltip_key("row");
    let areas = first.layout_boxes();
    let popup = areas.iter().find(|item| item.key == key).unwrap();
    assert_eq!(popup.bounds.width, i32::from(CANVAS_WIDTH) / 4);
    assert_eq!(popup.bounds.height, 20);
    let second = first
        .with_hover(atlas.index(), Some("row/label"))
        .unwrap()
        .unwrap();
    let text: String = second
        .stream()
        .runs
        .iter()
        .filter_map(GlyphRun::as_text)
        .collect();
    assert!(text.contains("Second"), "{text:?}");
    assert!(!text.contains("First"), "{text:?}");
}

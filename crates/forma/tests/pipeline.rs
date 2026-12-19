//! Check resource compilation and rendering across supported surfaces.
mod support;
use forma_assets::Atlas;
use forma_font_compiler::compile;
use forma_layout::{Engine, RowIndex};
use forma_model::{
    ActionId, EngineError, Font, Insets, Layout, Node, Paint, Profile, Rect, RichText, Size, Style,
    TextSpan, Typography,
};
use forma_scene::DrawOp;

#[test]
fn local_draws_share_one_target_and_keep_paint_order() {
    let view = Node::new("card")
        .styled(Style {
            padding: Insets::all(2),
            typography: Typography {
                font: Font::baked(),
                ..Typography::default()
            },
            ..Style::default()
        })
        .bg_rgb(1)
        .draw(|painter| {
            painter.clip(Rect::new(0, 0, 10, 3), |painter| {
                painter.fill(Rect::new(-2, 0, 6, 3), 2);
            });
        })
        .draw(|painter| {
            painter.paint(
                Rect::new(3, 1, 18, 20),
                Paint::Text(RichText::from(TextSpan::new("A").color(3))),
            )
        })
        .on_click("open")
        .map_actions(|_| ActionId(7));
    let projection = Engine::new(&support::fonts())
        .project(&view, Profile::new(26, 26))
        .unwrap();
    assert_eq!(projection.layout.boxes.len(), 1);
    assert_eq!(projection.targets.len(), 1);
    assert_eq!(projection.pick(5., 3.), Some(ActionId(7)));
    let items = &projection.display_list;
    assert_eq!(items[1].bounds, Rect::new(0, 2, 6, 3));
    assert_eq!(items[1].clip, Rect::new(2, 2, 10, 3));
    assert_eq!((items[2].bounds.left, items[2].bounds.top), (5, 3));
    assert!(matches!(items[2].op, DrawOp::TextRun { .. }));
    let stream = compile(&mut Atlas::default(), projection.static_batch().unwrap()).unwrap();
    assert_eq!(
        stream.runs.iter().map(|run| run.color).collect::<Vec<_>>(),
        [1, 2, 3, 0xffffff]
    );
}

#[test]
fn foreground_follows_children_and_shares_the_scrolled_content_clip() {
    let root = Node::new("root")
        .styled(Style {
            padding: Insets::all(2),
            scroll: [4, 0],
            ..Default::default()
        })
        .draw(|painter| painter.fill(Rect::new(0, 0, 10, 10), 1))
        .child(
            Node::new("child")
                .styled(Style {
                    height: Size::Px(10),
                    ..Style::default()
                })
                .bg_rgb(2),
        )
        .foreground(|painter| painter.fill(Rect::new(0, 0, 10, 10), 3));
    let scene = Engine::default()
        .project(&root, Profile::new(20, 20))
        .unwrap();
    let [under, child, over] = scene.display_list.as_slice() else {
        panic!("unexpected paint order")
    };
    assert_eq!(
        [&under.op, &child.op, &over.op],
        [&DrawOp::Fill(1), &DrawOp::Fill(2), &DrawOp::Fill(3)]
    );
    assert_eq!(under.clip, Rect::new(2, 2, 6, 10));
    assert_eq!((over.bounds, over.clip), (under.bounds, under.clip));
}

#[test]
fn grid_rounding_is_stable_and_conserves_width() {
    let cell = |key: &str| {
        Node::new(key).styled(Style {
            height: Size::Px(10),
            ..Style::default()
        })
    };
    let grid = Node::new("row")
        .styled(Style {
            gap: forma_model::Gap::all(2),
            layout: Layout::Grid(vec![Size::Fr(1); 3]),
            ..Style::default()
        })
        .child(cell("left"))
        .child(cell("mid"))
        .child(cell("right"));
    let result = Engine::default()
        .project(&grid, Profile::new(101, 10))
        .unwrap();
    assert_eq!(
        result.layout.boxes[1..]
            .iter()
            .map(|area| (area.bounds.left, area.bounds.width))
            .collect::<Vec<_>>(),
        [(0, 33), (35, 32), (69, 32)]
    );
}

#[test]
fn budget_checks_prefix_not_just_final_advance() {
    let mut profile = Profile::new(32, 10);
    profile.line_width = 32;
    let projection = Engine::default()
        .project(&Node::new("fill").bg_rgb(0), profile)
        .unwrap();
    assert!(matches!(
        compile(&mut Atlas::default(), projection.static_batch().unwrap()),
        Err(EngineError::Budget {
            kind: "prefix width",
            actual: 33,
            limit: 32,
            ..
        })
    ));
}

#[test]
fn visible_rows_use_half_open_boundaries() {
    let rows = RowIndex::new([10, 20, 10, 12]);
    assert_eq!(rows.visible(10, 20), 1..2);
    assert_eq!(rows.visible(9, 22), 0..3);
    assert_eq!(rows.visible(52, 10), 4..4);
    assert!(rows.visible(11, 0).is_empty());
    let rows = RowIndex::new(std::iter::repeat_n(10, 10_000));
    assert_eq!(rows.visible(87_001, 100), 8700..8711);
}

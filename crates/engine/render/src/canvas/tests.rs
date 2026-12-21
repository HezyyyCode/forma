use super::*;
use crate::Direction;
use forma_model::{MouseButton, Rect, ThumbAxis};

#[test]
fn layout_boxes_borrow_until_a_layer_moves() {
    use std::borrow::Cow;
    let mut atlas = Atlas::default();
    let view = Node::stack("root").child(
        Node::new("panel")
            .at(20, 20)
            .size(32, 32)
            .dynamic()
            .on_click(()),
    );
    let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, view).unwrap();
    let original = frame.layout_boxes();
    assert!(matches!(original, Cow::Borrowed(_)));
    let moved = frame
        .patched(
            atlas.index(),
            FramePatch::default().translate("panel", 10, 0),
        )
        .unwrap();
    let boxes = moved.layout_boxes();
    assert!(matches!(boxes, Cow::Owned(_)));
    assert_eq!(boxes[1].bounds.left, original[1].bounds.left + 10);
    assert_eq!(original[1].bounds.left, 20);
}

#[test]
fn recoloring_reuses_run_text_and_only_detaches_edited_fragment_pages() -> Result<(), EngineError> {
    use forma_model::DisplayList;

    let rect = Rect::new(0, 0, 8, 8);
    let grid = |first, opacity| {
        (0_i16..70).fold(
            Node::<()>::stack("panel").size(256, 192).opacity(opacity),
            |panel, id| {
                let color = match id {
                    0 => first,
                    _ if id % 2 == 0 => 0x2da479,
                    _ => 0x295795,
                };
                panel.child(
                    Node::new(format!("tile-{id}"))
                        .at((id % 16) * 14 + 4, (id / 16) * 11 + 4)
                        .size(8, 8)
                        .dynamic()
                        .draw(|paint| paint.fill(rect, color)),
                )
            },
        )
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let old = CanvasFrame::compile(&engine, &mut atlas, grid(0x2da479, 255))?.into_runtime();
    let index = atlas.index();
    let paint = DisplayList::record(|paint| paint.fill(rect, 0xdf7f31));
    let next = old.patched(index, FramePatch::default().redraw("tile-0", paint))?;
    let expected = CanvasFrame::render(&engine, index, grid(0xdf7f31, 255))?;
    assert_eq!(next.stream(), expected.stream());
    assert_eq!(
        next.damage_since(&old),
        Damage::Regions(vec![Rect::new(4, 4, 8, 8)])
    );
    let before = &old.plan.as_ref().unwrap().fragments;
    let after = &next.plan.as_ref().unwrap().fragments;
    assert!(!std::ptr::eq(&before[1], &after[1]));
    assert!(std::ptr::eq(&before[40], &after[40]));
    let a = &old.stream().runs[0];
    let b = &next.stream().runs[0];
    assert_ne!(a.color, b.color);
    let text = a.as_text().unwrap();
    assert!(text.len() > 23);
    assert_eq!(text.as_ptr(), b.as_text().unwrap().as_ptr());
    let faded = next.patched(index, FramePatch::default().opacity("panel", 128))?;
    let rebuilt = CanvasFrame::render(&engine, index, grid(0xdf7f31, 128))?;
    assert_eq!(faded.stream(), rebuilt.stream());
    assert_ne!(faded.stream(), next.stream());
    Ok(())
}

#[test]
fn native_asset_separates_adjacent_fills_in_a_translucent_group() -> Result<(), EngineError> {
    use forma_font_compiler::RunContent;
    let mut atlas = Atlas::default();
    let color = 0x345678;
    let view = Node::<()>::new("panel")
        .size(24, 24)
        .opacity(128)
        .draw(|paint| {
            paint.fill(Rect::new(0, 0, 8, 8), color);
            paint.image(
                Rect::new(0, 0, 16, 16),
                forma_model::NativeAsset::item("minecraft:item/map"),
            );
            paint.fill(Rect::new(8, 0, 8, 8), color);
        });
    let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, view)?;
    let runs = &frame.stream().runs;
    let asset = runs
        .iter()
        .position(|run| matches!(run.content, RunContent::AtlasSprite { .. }))
        .unwrap();
    assert!(runs[..asset].iter().any(|run| run.color == color));
    assert!(runs[asset + 1..].iter().any(|run| run.color == color));
    Ok(())
}

#[test]
fn fading_a_parent_reuses_input_until_the_subtree_becomes_transparent() -> Result<(), EngineError> {
    let view = |opacity| {
        Node::stack("panel").size(48, 32).opacity(opacity).child(
            Node::new("button")
                .size(32, 16)
                .draw(|paint| paint.fill(Rect::new(0, 0, 32, 16), 0x123456))
                .on_click(1_u8),
        )
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let original = CanvasFrame::compile(&engine, &mut atlas, view(255))?.into_runtime();
    let index = atlas.index();
    let mut current = original.clone();
    for opacity in [192, 64, 0, 128, 255] {
        current = current.patched(index, FramePatch::default().opacity("panel", opacity))?;
        let rebuilt = CanvasFrame::render(&engine, index, view(opacity))?;
        assert_eq!(current.stream(), rebuilt.stream());
        assert_eq!(current.targets(), rebuilt.targets());
        assert_eq!(current.semantics, rebuilt.semantics);
        if matches!(opacity, 192 | 64) {
            assert!(Arc::ptr_eq(&current.targets, &original.targets));
            assert!(Arc::ptr_eq(&current.semantics, &original.semantics));
        }
        assert_eq!(current.action(0).is_some(), opacity != 0);
    }
    Ok(())
}

#[test]
fn moving_a_control_shares_untouched_layer_pages_and_semantics() -> Result<(), EngineError> {
    use forma_model::{Affine2, Layer};
    let controls = |offset| {
        let button = Node::new("button")
            .at(20, 40)
            .size(60, 20)
            .layer(Layer {
                transform: Affine2::translation(offset, 0),
                ..Layer::default()
            })
            .on_click(1_u16)
            .tooltip(
                Node::text("hint", "Details")
                    .font(forma_model::Font::Native)
                    .size(60, 20),
            );
        (0_i16..96).fold(
            Node::stack("root").size(940, 500).child(button),
            |root, i| {
                root.child(
                    Node::new(format!("item-{i}"))
                        .at((i % 16) * 45, 90 + (i / 16) * 30)
                        .size(36, 20)
                        .dynamic()
                        .on_click(2),
                )
            },
        )
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let old = CanvasFrame::compile(&engine, &mut atlas, controls(0))?.into_runtime();
    let index = atlas.index();
    let next = old.patched(index, FramePatch::default().translate("button", 11, 0))?;
    let rebuilt = CanvasFrame::render(&engine, index, controls(11))?;
    assert_eq!(next.targets(), rebuilt.targets());
    assert_eq!(old.at(21., 41.), Some(0));
    assert_eq!(next.at(21., 41.), None);
    assert!(Arc::ptr_eq(&old.semantics, &next.semantics));
    let before = &old.plan.as_ref().unwrap().layer_states;
    let after = &next.plan.as_ref().unwrap().layer_states;
    assert!(!std::ptr::eq(&before[0], &after[0]));
    assert!(std::ptr::eq(&before[50], &after[50]));
    let hovered = next.with_hover(index, Some("button"))?.unwrap();
    let reference = rebuilt.with_hover(index, Some("button"))?.unwrap();
    assert_eq!(hovered.layout_boxes(), reference.layout_boxes());
    assert_eq!(hovered.stream(), reference.stream());
    let hidden = next.patched(index, FramePatch::default().visible("button", false))?;
    assert!(!Arc::ptr_eq(&old.semantics, &hidden.semantics));
    assert_eq!(hidden.action(0), None);
    assert_eq!(old.action(0), Some(&1));
    Ok(())
}

#[test]
fn offscreen_leaves_reenter_with_their_own_focus_route_and_parent_clip() {
    use forma_model::{Position, Size, Style};
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let view = Node::new("page").on_page_direction(|_| 10_u8).child(
        Node::new("viewport")
            .styled(Style {
                position: Position::Fixed(100, 60),
                width: Size::Px(120),
                height: Size::Px(40),
                ..Style::default()
            })
            .child(
                Node::new("panel")
                    .styled(Style {
                        position: Position::Fixed(-32, 0),
                        width: Size::Px(32),
                        height: Size::Px(32),
                        ..Style::default()
                    })
                    .dynamic()
                    .on_click(1)
                    .on_direction(|_| 20)
                    .draw(|painter| painter.fill(Rect::new(0, 0, 32, 32), 0xffffff)),
            ),
    );
    let compiled = CanvasFrame::compile(&engine, &mut atlas, view.clone()).unwrap();
    atlas.seal();
    let index = atlas.index();
    for initial in [compiled, CanvasFrame::render(&engine, index, view).unwrap()] {
        assert_eq!(initial.stream().glyphs, 0);
        assert!(initial.targets().is_empty());
        assert_eq!(initial.resolve_shortcut(None, Direction::Left), Some(&10));
        assert_eq!(
            initial.resolve_shortcut(Some(usize::MAX), Direction::Left),
            None
        );
        let visible = initial
            .patched(index, FramePatch::default().translate("panel", 16, 0))
            .unwrap();
        let target = visible.at(100.5, 60.5).unwrap();
        assert_eq!(
            visible.resolve_shortcut(Some(target), Direction::Left),
            Some(&20)
        );
        assert_eq!(visible.local(target, 100, 60), Some([16, 0]));
        assert_eq!(
            visible.damage_since(&initial),
            Damage::Regions(vec![Rect::new(100, 60, 16, 32)])
        );
        let unchanged = visible
            .patched(index, FramePatch::default().translate("panel", 16, 0))
            .unwrap();
        assert_eq!(unchanged.damage_since(&visible), Damage::None);
        let hidden = visible
            .patched(index, FramePatch::default().translate("panel", 0, 0))
            .unwrap();
        assert_eq!(hidden.stream(), initial.stream());
        assert_eq!(hidden.semantics, initial.semantics);
        assert_eq!(hidden.action(target), None);
        assert_eq!(hidden.resolve_shortcut(Some(target), Direction::Left), None);
        assert_eq!(
            hidden.damage_since(&visible),
            visible.damage_since(&initial)
        );
    }
}

#[test]
fn hidden_overdraw_is_coalesced_only_when_visible() {
    use forma_model::{Position, Size, Style};
    let mut atlas = Atlas::default();
    let leaf = Node::<u8>::new("tiles")
        .dynamic()
        .styled(Style {
            position: Position::Fixed(960, 0),
            width: Size::Px(1),
            height: Size::Px(1),
            ..Style::default()
        })
        .draw(|painter| {
            for _ in 0..=Profile::new(CANVAS_WIDTH, CANVAS_HEIGHT).budget.glyphs {
                painter.fill(Rect::new(0, 0, 1, 1), 0xffffff);
            }
        });
    let frame = CanvasFrame::compile(
        &Engine::default(),
        &mut atlas,
        Node::new("root").child(leaf),
    )
    .unwrap();
    assert_eq!(frame.stream().glyphs, 0);
    let visible = frame
        .patched(
            atlas.index(),
            FramePatch::default().translate("tiles", -1, 0),
        )
        .unwrap();
    assert!((1..12).contains(&visible.stream().glyphs));
    assert_eq!(frame.stream().glyphs, 0);
}

#[test]
fn damage_tracks_changed_recipes_and_playing_effects_only() {
    use forma_model::{DisplayList, Position, Size, Style};
    let mut atlas = Atlas::default();
    let leaf = |key, left| {
        Node::<u8>::new(key).dynamic().styled(Style {
            position: Position::Fixed(left, 0),
            width: Size::Px(16),
            height: Size::Px(16),
            ..Style::default()
        })
    };
    let rect = Rect::new(0, 0, 16, 16);
    let view = Node::new("root")
        .child(leaf("pulse", 0).draw(|painter| painter.pulse(|layer| layer.fill(rect, 1))))
        .child(leaf("label", 40).draw(|painter| painter.fill(rect, 2)))
        .child(leaf("marker", 80).draw(|painter| painter.fill(rect, 3)));
    let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, view).unwrap();
    let patch = FramePatch::default()
        .redraw(
            "label",
            DisplayList::record(|painter| painter.fill(rect, 2)),
        )
        .translate("marker", 32, 0);
    let next = frame.patched(atlas.index(), patch).unwrap();
    assert_eq!(
        next.damage_since(&frame),
        Damage::Regions(vec![
            rect,
            Rect::new(80, 0, 16, 16),
            Rect::new(112, 0, 16, 16)
        ])
    );
    let pulse = next.patched(atlas.index(), FramePatch::default()).unwrap();
    assert_eq!(pulse.damage_since(&next), Damage::Regions(vec![rect]));
    assert!(std::ptr::eq(pulse.stream(), next.stream()));
}

#[test]
fn patches_reuse_assets_and_recompute_occlusion_from_original_shapes() {
    use forma_model::{DisplayList, Position, Size, Style};
    let tile = |key: &str, left, action| {
        Node::new(key)
            .styled(Style {
                position: Position::Fixed(left, 80),
                width: Size::Px(48),
                height: Size::Px(32),
                ..Style::default()
            })
            .dynamic()
            .draw(|painter| painter.fill(Rect::new(0, 0, 48, 32), 0x123456))
            .on_click(action)
    };
    let view = |left| {
        Node::new("root")
            .child(tile("base", 60, 0_u8))
            .child(tile("top", left, 1))
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    CanvasFrame::compile(&engine, &mut atlas, view(120)).unwrap();
    atlas.seal();
    let index = atlas.index();
    let original = CanvasFrame::render(&engine, index, view(120)).unwrap();
    let shifted = original
        .patched(index, FramePatch::default().translate("top", -40, 0))
        .unwrap();
    let full = CanvasFrame::render(&engine, index, view(80)).unwrap();
    assert_eq!(shifted.targets(), full.targets());
    assert_eq!(shifted.stream(), full.stream());
    assert_eq!(shifted.local(1, 85, 88), Some([5, 8]));
    assert_eq!(shifted.at(85., 88.), Some(1));
    let hidden = shifted
        .patched(index, FramePatch::default().translate("top", -60, 0))
        .unwrap();
    assert_eq!(hidden.action(0), None);
    let covered = CanvasFrame::render(&engine, index, view(60)).unwrap();
    assert_eq!(covered.targets(), hidden.targets());
    assert_eq!(
        covered
            .patched(index, FramePatch::default().translate("top", 60, 0))
            .unwrap()
            .targets(),
        original.targets()
    );
    let clipped = hidden
        .patched(index, FramePatch::default().translate("top", -132, -82))
        .unwrap();
    assert_eq!(clipped.bounds(1), Some(Rect::new(0, 0, 36, 30)));
    assert_eq!(clipped.local(1, 0, 0), Some([12, 2]));
    let outside = clipped
        .patched(index, FramePatch::default().translate("top", 850, 0))
        .unwrap();
    assert_eq!(outside.action(1), None);
    let restored = outside
        .patched(index, FramePatch::default().translate("top", 0, 0))
        .unwrap();
    assert_eq!(restored.targets(), original.targets());
    let list = DisplayList::record(|painter| painter.fill(Rect::new(7, 2, 37, 29), 0x123456));
    let resized = original
        .patched(index, FramePatch::default().redraw("top", list))
        .unwrap();
    assert_ne!(resized.stream(), original.stream());
    assert!(Arc::ptr_eq(&resized.targets, &original.targets));
    assert!(Arc::ptr_eq(&resized.semantics, &original.semantics));
    let overflowing =
        DisplayList::record(|painter| painter.fill(Rect::new(-6, 2, 43, 29), 0x123456));
    let cropped = DisplayList::record(|painter| painter.fill(Rect::new(0, 2, 37, 29), 0x123456));
    let redraw = |list| {
        original
            .patched(index, FramePatch::default().redraw("top", list))
            .unwrap()
    };
    assert_eq!(redraw(overflowing).stream(), redraw(cropped).stream());
    let progress = DisplayList::record(|painter| {
        painter.fill_rgba(Rect::new(-6, 2, 24, 29), forma_model::Rgba::rgb(0x123456));
    });
    let filled = DisplayList::record(|painter| painter.fill(Rect::new(0, 2, 18, 29), 0x123456));
    assert_eq!(redraw(progress).stream(), redraw(filled).stream());
    let invalid = FramePatch::default().translate("base", 0, 40).redraw(
        "top",
        DisplayList::record(|painter| {
            painter.image(
                Rect::new(0, 0, 20, 20),
                forma_model::ImageSpec::new(forma_model::SpriteRef::new("unknown", 20, 20))
                    .tint(0xffffff),
            )
        }),
    );
    assert!(original.patched(index, invalid).is_err());
    assert_eq!(original.bounds(0), Some(Rect::new(60, 80, 48, 32)));
}

#[test]
fn hud_preserves_shape_order_without_dialog_hit_glyphs() {
    use forma_model::{HitBehavior, Position, Shape, Size, Style};
    let button = |name: &str, action: u8| {
        Node::new(name)
            .styled(Style {
                position: Position::Fixed(940, 520),
                width: Size::Px(30),
                height: Size::Px(30),
                ..Style::default()
            })
            .on_click(action)
    };
    let mut circle = button("circle", 2);
    circle.hit_shape = Some(Shape::Circle);
    let root = Node::new("hud")
        .child(button("base", 1))
        .child(circle)
        .child(Node::new("overlay").hit(HitBehavior::PassThrough));
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, root.clone()).unwrap();
    assert_eq!(frame.bounds(0), Some(Rect::new(940, 520, 20, 20)));
    assert_eq!(frame.at(940.5, 520.5), Some(0));
    assert_eq!(frame.at(955.5, 535.5), Some(1));
    assert_eq!(frame.at(960.0, 535.5), None);
    assert_eq!(frame.action(2), None);
    assert!(atlas.glyphs().is_empty());
    assert_eq!(
        CanvasFrame::render(&Engine::default(), atlas.index(), root.clone())
            .unwrap()
            .targets(),
        frame.targets()
    );
    assert!(matches!(
        CanvasFrame::compile(
            &Engine::default(),
            &mut atlas,
            root.child(button("cover", 4))
        ),
        Err(EngineError::Unreachable(_))
    ));
}

#[test]
fn local_scroll_reveals_bindings_and_hover_preserves_secondary_actions() {
    use forma_model::{Font, ScrollAxis, TextSpan};

    let item = |id| {
        Node::text(
            format!("item-{id}"),
            TextSpan::new("物品").font(Font::Native),
        )
        .size(80, 24)
        .bg_rgb(0x222222)
    };
    let tooltip = Node::text("label", "详情")
        .font(forma_model::Font::Native)
        .size(60, 16)
        .bg_rgb(0x444444);
    let root = Node::stack("root")
        .child(
            Node::column("viewport")
                .at(16, 40)
                .size(80, 32)
                .scrollable(ScrollAxis::Vertical)
                .child(item(1).on_click(10))
                .child(item(2).on_secondary(20).tooltip(tooltip)),
        )
        .child(
            Node::new("thumb")
                .at(98, 40)
                .size(4, 16)
                .bg_rgb(0x6efdda)
                .scroll_thumb("viewport", [ThumbAxis::Fixed, ThumbAxis::Travel(16)]),
        );
    let mut atlas = Atlas::default();
    let compiled = CanvasFrame::compile(&Engine::default(), &mut atlas, root.clone()).unwrap();
    atlas.seal();
    let frame = CanvasFrame::render(&Engine::default(), atlas.index(), root).unwrap();
    assert_eq!(compiled.stream(), frame.stream());
    let next = frame
        .scrolled(atlas.index(), [20, 45], [0, 24])
        .unwrap()
        .frame
        .unwrap();
    let hit = next.target_at(20.5, 55.5).unwrap();
    assert_eq!(hit.area.key, "item-2");
    assert_eq!(next.action(hit.id.0), None);
    assert_eq!(next.action_for(hit.id.0, MouseButton::Secondary), Some(&20));
    let boxes = next.layout_boxes();
    let thumb = boxes.iter().find(|item| item.key == "thumb").unwrap();
    assert_eq!(thumb.bounds.top, 56);
    let shared = Arc::new(frame);
    let still = Arc::clone(&shared)
        .with_scroll_from(atlas.index(), &shared)
        .unwrap();
    assert!(Arc::ptr_eq(&still, &shared));
    let local = still.with_scroll_from(atlas.index(), &next).unwrap();
    assert!(!Arc::ptr_eq(&local, &shared));
    assert_eq!(local.stream(), next.stream());
    assert_eq!(shared.stream(), compiled.stream());
    let mut fresh = Arc::unwrap_or_clone(shared);
    fresh.keep_scroll(atlas.index(), &next).unwrap();
    assert_eq!(fresh.stream(), next.stream());
    assert!(
        next.scrolled(atlas.index(), [20, 45], [0, 24])
            .unwrap()
            .frame
            .is_none()
    );
    let item = next
        .targets()
        .iter()
        .find(|hit| hit.area.key == "item-2")
        .unwrap()
        .id
        .0;
    assert!(
        next.project_feedback(std::time::Duration::ZERO, Some(item), None, None)
            .is_none()
    );
    let shown = next
        .with_hover(atlas.index(), Some("item-2"))
        .unwrap()
        .unwrap();
    assert!(
        shown
            .project_feedback(std::time::Duration::ZERO, Some(item), None, None)
            .is_some()
    );
    assert!(
        shown
            .project_feedback(std::time::Duration::ZERO, None, None, None)
            .is_none()
    );
    let text = |frame: &CanvasFrame<i32>| {
        frame
            .stream()
            .runs
            .iter()
            .filter_map(crate::GlyphRun::as_text)
            .collect::<String>()
    };
    assert!(text(&shown).contains("详情"));
    assert!(text(&shown).contains("物品"));
    let hidden = shown.with_hover(atlas.index(), None).unwrap().unwrap();
    assert_eq!(hidden.stream(), next.stream());
}

#[test]
fn owned_feedback_reuses_semantics_and_preserves_published_frames() {
    let mut atlas = Atlas::default();
    let mut frame = CanvasFrame::compile(
        &Engine::default(),
        &mut atlas,
        Node::stack("root").child(Node::new("button").size(40, 16).on_click(())),
    )
    .unwrap();
    let storage = frame.semantics.as_ptr();
    assert!(
        frame
            .set_interaction(
                atlas.index(),
                std::time::Duration::ZERO,
                None,
                Some(0),
                None
            )
            .unwrap()
    );
    assert_eq!(storage, frame.semantics.as_ptr());
    assert!(
        !frame
            .set_interaction(
                atlas.index(),
                std::time::Duration::ZERO,
                None,
                Some(0),
                None
            )
            .unwrap()
    );
    let old = frame.clone();
    let expected = old
        .with_interaction(
            atlas.index(),
            std::time::Duration::ZERO,
            Some(0),
            None,
            Some(0),
        )
        .unwrap()
        .unwrap();
    assert!(
        frame
            .set_interaction(
                atlas.index(),
                std::time::Duration::ZERO,
                Some(0),
                None,
                Some(0)
            )
            .unwrap()
    );
    assert_eq!(frame.semantics, expected.semantics);
    assert!(
        old.semantics
            .iter()
            .any(|node| old.interaction(&node.key).focused)
    );
    assert!(
        !frame
            .semantics
            .iter()
            .any(|node| frame.interaction(&node.key).focused)
    );
    assert!(
        frame
            .semantics
            .iter()
            .any(|node| frame.interaction(&node.key).pressed)
    );
}

#[test]
fn displaced_ids_and_scoped_shortcuts_follow_layer_visibility() {
    use forma_model::{Shortcut, Style};
    let mut atlas = Atlas::default();
    let view = Node::stack("page")
        .on_page_shortcut(Shortcut::Right, 99_u16)
        .child(
            Node::new("top")
                .styled(Style {
                    layer: 3,
                    ..Style::default()
                })
                .size(20, 20)
                .dynamic()
                .on_click(10)
                .on_shortcut(Shortcut::Right, 11),
        )
        .child(
            Node::new("base")
                .size(20, 20)
                .on_click(30)
                .on_shortcut(Shortcut::Left, 31),
        );
    let initial = CanvasFrame::compile(&Engine::default(), &mut atlas, view).unwrap();
    assert_eq!(initial.at(2.5, 2.5), Some(0));
    assert_eq!(initial.action(0), Some(&10));
    assert!(initial.target(1).is_none());
    // A fully covered control has no input, even through its stable ID.
    assert!(initial.action(1).is_none());
    assert!(initial.resolve_shortcut(Some(1), Shortcut::Left).is_none());
    assert_eq!(
        initial.resolve_shortcut(Some(0), Shortcut::Right),
        Some(&11)
    );
    let hidden = initial
        .patched(atlas.index(), FramePatch::default().visible("top", false))
        .unwrap();
    assert_eq!(hidden.at(2.5, 2.5), Some(1));
    assert_eq!(hidden.action(1), Some(&30));
    assert!(hidden.target(0).is_none());
    assert!(hidden.resolve_shortcut(Some(0), Shortcut::Right).is_none());
    assert_eq!(hidden.resolve_shortcut(Some(1), Shortcut::Left), Some(&31));
    assert_eq!(hidden.resolve_shortcut(Some(1), Shortcut::Right), Some(&99));
    let restored = hidden
        .patched(atlas.index(), FramePatch::default().visible("top", true))
        .unwrap();
    assert_eq!(restored.at(2.5, 2.5), Some(0));
    assert!(initial.same_input_map(&restored));
}

#[test]
fn unchanged_retained_view_reuses_the_declaration_and_rebinds_actions() {
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let view = |action| Node::new("button").size(32, 32).dynamic().on_click(action);
    let before = CanvasFrame::compile(&engine, &mut atlas, view(5)).unwrap();
    let after = before.reconcile(&engine, atlas.index(), view(8)).unwrap();
    assert!(Arc::ptr_eq(
        before.declaration.as_ref().unwrap(),
        after.declaration.as_ref().unwrap()
    ));
    assert_eq!(before.pick(1., 1.).map(|(a, _)| *a), Some(5));
    assert_eq!(after.pick(1., 1.).map(|(a, _)| *a), Some(8));
}

#[test]
fn static_damage_tracks_glyph_changes_and_only_repaints_pulses_when_unchanged() {
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let rect = Rect::new(8, 10, 24, 12);
    let view = |color| Node::<()>::new("root").bg_rgb(color);
    let first = CanvasFrame::compile(&engine, &mut atlas, view(0xffffff)).unwrap();
    let same = CanvasFrame::render(&engine, atlas.index(), view(0xffffff)).unwrap();
    let changed = CanvasFrame::compile(&engine, &mut atlas, view(0)).unwrap();
    assert_eq!(same.damage_since(&first), Damage::None);
    assert_eq!(changed.damage_since(&first), Damage::Full);
    let pulse = CanvasFrame::compile(
        &engine,
        &mut atlas,
        view(0).draw(|painter| painter.pulse(|layer| layer.fill(rect, 0xff0000))),
    )
    .unwrap();
    assert_eq!(pulse.damage_since(&pulse), Damage::Regions(vec![rect]));
}

#[test]
fn scroll_targets_accumulate_and_reduced_motion_settles() {
    use forma_model::{Easing, Motion, ScrollAxis, ScrollBehavior};
    let mut atlas = Atlas::default();
    let root = Node::<()>::stack("root").child(
        Node::column("rows")
            .size(80, 40)
            .scrollable(ScrollAxis::Vertical)
            .scroll_behavior(ScrollBehavior::Smooth(
                Motion::new().duration_ms(100).easing(Easing::Linear),
            ))
            .child(Node::new("tall").size(80, 200).bg_rgb(0x223344)),
    );
    let base = CanvasFrame::compile(&Engine::default(), &mut atlas, root).unwrap();
    let ms = std::time::Duration::from_millis;
    let first = base
        .scrolled_at(atlas.index(), [10, 10], [0, 40], Some(ms(0)))
        .unwrap()
        .frame
        .unwrap();
    let mut half = first.clone();
    half.advance_scroll(atlas.index(), &first, ms(50), false)
        .unwrap();
    let region = &half.declared_scroll_regions()[0];
    assert_eq!(region.offset, [0, 20]);
    assert_eq!(region.scroll_input([0, 40]).offset, [0, 40]);
    let second = half
        .scrolled_at(atlas.index(), [10, 10], [0, 40], Some(ms(50)))
        .unwrap()
        .frame
        .unwrap();
    assert_eq!(second.declared_scroll_regions()[0].destination(), [0, 80]);
    let mut end = second.clone();
    end.advance_scroll(atlas.index(), &second, ms(51), true)
        .unwrap();
    assert_eq!(end.declared_scroll_regions()[0].offset, [0, 80]);
    assert!(!end.scrolling());
}

#[test]
fn cursor_declarations_do_not_manufacture_interaction() -> Result<(), EngineError> {
    use forma_model::{Availability, Cursor, CursorIcon::*, HitBehavior, Shape};
    let view = Node::stack("root")
        .child(Node::new("hint").at(0, 0).size(100, 30).cursor(Crosshair))
        .child(Node::new("go").at(20, 0).size(20, 30).on_secondary(1))
        .child(
            Node::new("transparent")
                .at(20, 0)
                .size(20, 30)
                .hit(HitBehavior::PassThrough)
                .cursor(Text),
        )
        .child(
            Node::new("drag")
                .at(40, 0)
                .size(20, 30)
                .on_drag(2)
                .drag_cursor(Move),
        )
        .child(
            Node::new("hidden")
                .at(60, 0)
                .size(20, 30)
                .cursor(Cursor::Hidden)
                .on_click(3),
        )
        .child(Node::new("blocked").at(80, 0).size(20, 30).on_click(4))
        .child(
            Node::new("disabled")
                .at(80, 0)
                .size(20, 30)
                .enabled(false)
                .cursor(Pointer),
        )
        .child(
            Node::new("pending")
                .at(100, 0)
                .size(20, 30)
                .availability(Availability::Loading),
        )
        .child(
            Node::new("circle")
                .at(120, 0)
                .size(20, 20)
                .cursor(Progress)
                .hit_shape(Shape::Circle),
        );
    let frame = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), view)?;
    let at = |x| frame.pointer_at(x, 10.);
    assert_eq!(frame.targets().len(), 3);
    assert_eq!(at(5.).icon(), Some(Crosshair));
    assert!(at(5.).target().is_none());
    assert_eq!(at(25.).icon(), Some(Pointer));
    assert_eq!(at(25.).target().unwrap().id.0, 0);
    assert_eq!(at(45.).icon(), Some(Grab));
    assert_eq!(at(45.).target().unwrap().drag_cursor, Some(Move));
    assert_eq!(at(65.).icon(), None);
    assert_eq!(frame.pick(65., 10.).unwrap().0, &3);
    assert_eq!(at(85.).icon(), Some(NotAllowed));
    assert_eq!(at(105.).icon(), Some(Wait));
    assert!(frame.pick(85., 10.).is_none());
    assert_eq!(at(130.).icon(), Some(Progress));
    assert_eq!(frame.pointer_at(120.5, 0.5).icon(), Some(Arrow));
    assert!(matches!(at(145.), crate::PointerTarget::Background));
    Ok(())
}

#[test]
fn cursor_only_changes_reproject_without_changing_bindings() -> Result<(), EngineError> {
    use forma_model::{CursorIcon::*, ScrollAxis};
    let view = |icon: forma_model::CursorIcon| {
        Node::stack("page")
            .child(
                Node::column("list")
                    .at(0, 0)
                    .size(60, 30)
                    .scrollable(ScrollAxis::Vertical)
                    .child(Node::new("one").size(60, 30).on_click(1).cursor(icon))
                    .child(Node::new("two").size(60, 30).on_click(2)),
            )
            .child(
                Node::new("hint")
                    .at(0, 0)
                    .size(80, 30)
                    .dynamic()
                    .cursor(icon),
            )
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(&engine, &mut atlas, view(Text))?;
    atlas.seal();
    assert!(frame.can_scroll([5, 5], [0, 5]));
    let next = frame.reconcile(&engine, atlas.index(), view(Crosshair))?;
    assert!(frame.same_input_map(&next));
    assert_eq!(next.pointer_at(20., 10.).icon(), Some(Crosshair));
    assert_eq!(next.pointer_at(70., 10.).icon(), Some(Crosshair));
    assert_eq!(next.pick(20., 10.).unwrap().0, &1);
    let moved = next.patched(
        atlas.index(),
        FramePatch::default().translate("hint", 100, 0),
    )?;
    assert_eq!(moved.pointer_at(70., 10.).icon(), Some(Arrow));
    assert_eq!(moved.pointer_at(170., 10.).icon(), Some(Crosshair));
    let scrolled = moved
        .scrolled(atlas.index(), [5, 5], [0, 30])?
        .frame
        .unwrap();
    assert_eq!(scrolled.pointer_at(20., 10.).icon(), Some(Pointer));
    assert_eq!(scrolled.pick(20., 10.).unwrap().0, &2);
    Ok(())
}

#[test]
fn inert_hints_do_not_shift_viewport_routing_or_allow_leading_into_a_boundary()
-> Result<(), EngineError> {
    use forma_model::{Cursor, CursorIcon, ScrollAxis};
    let view = |cursor: Cursor| {
        Node::stack("page")
            .child(Node::new("ink").at(90, 0).size(1, 20).cursor(cursor))
            .child(
                Node::column("list")
                    .at(0, 0)
                    .size(60, 30)
                    .scrollable(ScrollAxis::Vertical)
                    .child(Node::new("content").size(60, 60).on_click(1)),
            )
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let before = CanvasFrame::compile(&engine, &mut atlas, view(Cursor::Auto))?;
    atlas.seal();
    let after = before.reconcile(&engine, atlas.index(), view(CursorIcon::Text.into()))?;
    assert!(before.same_input_map(&after));
    assert!(after.can_scroll([4, 4], [0, 20]));
    assert!(after.pointer_path_clear(Rect::new(60, 1, 3, 1)));
    assert!(!after.pointer_path_clear(Rect::new(59, 1, 3, 1)));
    assert!(before.pointer_path_clear(Rect::new(89, 1, 3, 1)));
    assert!(!after.pointer_path_clear(Rect::new(89, 1, 3, 1)));
    Ok(())
}

#[test]
fn inactive_modal_regions_do_not_leak_cursor_hints() -> Result<(), EngineError> {
    use forma_model::{CursorIcon::*, Role};
    let frame = CanvasFrame::compile(
        &Engine::default(),
        &mut Atlas::default(),
        Node::stack("page")
            .child(Node::new("background").size(200, 200).cursor(Crosshair))
            .child(
                Node::stack("dialog")
                    .size(100, 100)
                    .role(Role::Modal)
                    .child(Node::new("ok").size(20, 20).on_click(1)),
            ),
    )?;
    assert_eq!(frame.pointer_at(50., 50.).icon(), Some(Arrow));
    assert_eq!(frame.pointer_at(10., 10.).icon(), Some(Pointer));
    Ok(())
}

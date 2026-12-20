//! Check nine-slice placement, clipping and packaged recipe reuse.
#![cfg(test)]

use forma_assets::{Atlas, Mask, SliceKey};
use forma_font_compiler::{GlyphStream, RunContent, compile};
use forma_layout::Engine;
use forma_model::{Background, EngineError, Insets, Node, Paint, Profile, Rect, Rgba, Size, Style};

fn replay(atlas: &Atlas, stream: &GlyphStream, width: usize, height: usize) -> Vec<u8> {
    let mut pixels = vec![0; width * height];
    let mut pen = 0_i32;
    for code in stream
        .runs
        .iter()
        .filter_map(|run| match &run.content {
            RunContent::Text(t) => Some(t.chars()),
            _ => None,
        })
        .flatten()
    {
        if let Some(glyph) = atlas.lookup(code) {
            let stride = usize::from(glyph.width);
            for (row, values) in atlas
                .alpha(glyph)
                .chunks_exact(stride)
                .take(usize::from(glyph.height))
                .enumerate()
            {
                let forma_assets::GlyphPlacement::Flat(top) = glyph.placement else {
                    panic!("expected flat glyph");
                };
                let start = (usize::from(top) + row) * width + pen as usize;
                assert!(
                    pixels[start..start + stride]
                        .iter()
                        .all(|value| *value == 0)
                );
                pixels[start..start + stride].copy_from_slice(values);
            }
        }
        pen += atlas.advance(code).unwrap();
    }
    assert_eq!(pen, width as i32);
    pixels
}

fn panel(border: Insets, color: u32, [w, h]: [u16; 2]) -> Node {
    Node::image(
        "panel",
        forma_model::ImageSpec::new(
            forma_model::PixelImage::new(forma_model::SpriteRef::new("card", w, h))
                .nine_slice(border),
        )
        .tint(color),
    )
}

#[test]
fn sprites_and_masks_clip_to_content_and_replay_from_the_index() {
    let mut atlas = Atlas::default();
    atlas
        .register_mask(
            "mark",
            Mask {
                width: 4,
                height: 3,
                alpha: (1..=12).collect(),
            },
        )
        .unwrap();
    let view = Node::new("canvas")
        .styled(Style {
            padding: Insets::all(1),
            ..Style::default()
        })
        .draw(|painter| {
            painter.image(
                Rect::new(-1, -1, 4, 3),
                forma_model::ImageSpec::new(forma_model::SpriteRef::new("mark", 4, 3))
                    .tint(0xffffff),
            )
        })
        .draw(|painter| {
            painter.paint(
                Rect::new(4, 0, 3, 2),
                Paint::Mask {
                    alpha: [31, 0, 33, 41, 0, 43].into(),
                    color: 0xffffff,
                },
            )
        });
    let projection = Engine::default()
        .project(&view, Profile::new(8, 4))
        .unwrap();
    let plan = compile(&mut atlas, projection.static_batch().unwrap()).unwrap();
    let index = forma_assets::GlyphIndex::decode(&atlas.index().encode().unwrap()).unwrap();
    assert_eq!(
        plan,
        forma_font_compiler::render(&index, projection.static_batch().unwrap()).unwrap()
    );
    let pixels = replay(&atlas, &plan, 8, 4);
    assert_eq!(&pixels[8..16], &[0, 6, 7, 8, 0, 31, 0, 0]);
    assert_eq!(&pixels[16..24], &[0, 10, 11, 12, 0, 41, 0, 0]);
}

#[test]
fn rounded_corners_reuse_locked_glyphs_across_index_restore_and_tints() {
    let source = Mask::rounded(4);
    let mut atlas = Atlas::default();
    atlas.register_mask("card", source).unwrap();
    let mut original = Vec::new();
    for tint in [0x123456, 0xabcdef] {
        let profile = Profile::new(310, 62);
        let projection = Engine::default()
            .project(&panel(Insets::all(4), tint, [9, 9]), profile)
            .unwrap();
        let plan = compile(&mut atlas, projection.static_batch().unwrap()).unwrap();
        let restored = forma_assets::GlyphIndex::decode(&atlas.index().encode().unwrap()).unwrap();
        assert_eq!(
            plan,
            forma_font_compiler::render(&restored, projection.static_batch().unwrap()).unwrap()
        );
        let stream = &plan;
        let pixels = replay(&atlas, stream, 310, 62);
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[4], 255);
        assert_eq!(pixels[310 * 62 - 1], 0);
        assert_eq!(pixels[310 * 30 + 130], 255);
        assert_eq!(stream.runs[0].color, tint);
        if tint == 0x123456 {
            original = pixels;
            atlas.seal();
        } else {
            assert_eq!(pixels, original);
        }
    }
}

#[test]
fn asymmetric_tiling_retains_phase_through_clipping_and_power_of_two_splits() {
    let alpha: Vec<_> = (1..=30)
        .map(|value| if value % 3 == 2 { 0 } else { value })
        .collect();
    let mut atlas = Atlas::default();
    atlas
        .register_mask(
            "card",
            Mask {
                width: 6,
                height: 5,
                alpha: alpha.clone(),
            },
        )
        .unwrap();
    let border = Insets {
        top: 2,
        right: 2,
        bottom: 1,
        left: 1,
    };
    let view = Node::new("clip").child(panel(border, 0xffffff, [6, 5]).styled(Style {
        position: forma_model::Position::Absolute(-3, -1),
        width: Size::Px(278),
        height: Size::Px(13),
        ..Default::default()
    }));
    let projection = Engine::default()
        .project(&view, Profile::new(275, 12))
        .unwrap();
    let plan = compile(&mut atlas, projection.static_batch().unwrap()).unwrap();
    let restored = forma_assets::GlyphIndex::decode(&atlas.index().encode().unwrap()).unwrap();
    assert_eq!(
        plan,
        forma_font_compiler::render(&restored, projection.static_batch().unwrap()).unwrap()
    );
    let pixels = replay(&atlas, &plan, 275, 12);
    for row in 0..12 {
        let source_row = match row {
            0 => 1,
            11 => 4,
            _ => 2 + (row - 1) % 2,
        };
        for column in 0..275 {
            let source_column = if column >= 273 {
                column - 269
            } else {
                1 + (column + 2) % 3
            };
            assert_eq!(
                pixels[row * 275 + column],
                alpha[source_row * 6 + source_column]
            );
        }
    }
}

#[test]
fn slice_recipes_are_transactional_and_immutable_after_sealing() {
    let mut atlas = Atlas::default();
    let key = SliceKey {
        source: forma_assets::SliceSource::Text(0),
        size: [4, 4],
        placement: forma_assets::GlyphPlacement::Flat(0),
        clip: [0, 0, 4, 4],
    };
    assert_eq!(
        atlas.transaction(|transaction| {
            transaction.record(key.clone(), Vec::new())?;
            Err::<(), _>(EngineError::InvalidState("transaction aborted"))
        }),
        Err(EngineError::InvalidState("transaction aborted"))
    );
    assert!(atlas.index().recipe(&key).is_none());
    let outside = SliceKey {
        clip: [3, 0, 2, 4],
        ..key.clone()
    };
    assert!(
        atlas
            .transaction(|tx| tx.record(outside, Vec::new()))
            .is_err()
    );
    let missing = SliceKey {
        source: forma_assets::SliceSource::Pixels {
            resource: forma_model::ImageRef::new("missing", 4, 4).into(),
            region: [0, 0, 4, 4],
            sampling: forma_model::ImageSampling::Scale,
        },
        ..key.clone()
    };
    assert!(
        atlas
            .transaction(|tx| tx.record(missing, Vec::new()))
            .is_err()
    );
    atlas
        .transaction(|transaction| transaction.record(key.clone(), Vec::new()))
        .unwrap();
    assert!(
        atlas
            .transaction(|transaction| transaction.record(key.clone(), Vec::new()))
            .is_err()
    );
    assert!(atlas.index().recipe(&key).is_some());
    atlas.seal();
    let other = SliceKey {
        placement: forma_assets::GlyphPlacement::Flat(1),
        ..key
    };
    assert!(
        atlas
            .transaction(|transaction| transaction.record(other.clone(), Vec::new()))
            .is_err()
    );
    assert!(atlas.index().recipe(&other).is_none());
}

#[test]
fn invalid_borders_and_missing_assets_rollback_prior_paint() {
    let mut atlas = Atlas::default();
    let profile = Profile::new(5, 9);
    let mut view = panel(Insets::all(3), 0xffffff, [7, 7]);
    view.style.appearance.background = Some(Background::Solid(Rgba::rgb(0)));
    let projection = Engine::default().project(&view, profile).unwrap();
    assert!(matches!(
        compile(&mut atlas, projection.static_batch().unwrap()),
        Err(EngineError::MissingGlyph(_))
    ));
    atlas.register_mask("card", Mask::rounded(3)).unwrap();
    assert!(atlas.glyphs().is_empty());
    view.style.appearance.background = None;
    let projection = Engine::default().project(&view, profile).unwrap();
    let stream = compile(&mut atlas, projection.static_batch().unwrap()).unwrap();
    assert_eq!(replay(&atlas, &stream, 5, 9)[4 * 5 + 2], 255);
    let invalid = panel(Insets::all(4), 0xffffff, [7, 7]);
    assert!(Engine::default().project(&invalid, profile).is_err());
}

use super::*;
use forma::drawing::RunFont;
use forma_render::{GlyphRun, RunContent, spacing, viewport_offset};

fn text(value: &str) -> GlyphRun {
    GlyphRun::text(value, 0x123456, RunFont::Ui)
}

#[test]
fn identical_live_titles_share_packet_storage_and_release_the_budget() {
    use pumpkin_data::packet::CURRENT_MC_VERSION;
    let registry = Segments::default();
    let stream = Arc::new(GlyphStream {
        runs: vec![text("title"), text("中"), text("🍎"), text("end")],
        ..Default::default()
    });
    let title = || registry.share(Composition::new(registry.get(&stream, None)));
    let expected = super::super::draw::title(&stream)
        .serialize_packet(&CURRENT_MC_VERSION)
        .unwrap();
    let first = title();
    assert_eq!(first.packet().unwrap(), expected);
    assert_eq!(registry.bytes.load(Ordering::Relaxed), 0);
    let second = title();
    let encoded = second.packet().unwrap();
    assert_eq!(encoded, expected);
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(encoded.as_ptr(), first.packet().unwrap().as_ptr());
    assert_eq!(registry.bytes.load(Ordering::Relaxed), expected.len());
    let mut layered = Composition::new(registry.get(&stream, None));
    layered.append(registry.get(&stream, Some(Anchor::Top)));
    let layered = registry.share(layered);
    let mut reordered = Composition::new(registry.get(&stream, Some(Anchor::Top)));
    reordered.append(registry.get(&stream, None));
    let reordered = registry.share(reordered);
    assert!(!Arc::ptr_eq(&layered, &reordered));
    assert_ne!(layered.packet().unwrap(), reordered.packet().unwrap());
    drop((first, second, layered, reordered));
    assert_eq!(registry.bytes.load(Ordering::Relaxed), 0);
    // Queued data can outlive the last surface without retaining the stream.
    assert_eq!(Arc::strong_count(&stream), 1);
    assert_eq!(encoded, expected);
}

#[test]
fn concurrent_publishers_share_one_reservation_and_respect_the_cap() {
    let registry = Segments::default();
    let stream = Arc::new(GlyphStream {
        runs: vec![text("same"); 48],
        ..Default::default()
    });
    let title = registry.share(Composition::new(registry.get(&stream, None)));
    let expected = title.packet().unwrap();
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                start.wait();
                let shared = registry.share(Composition::new(registry.get(&stream, None)));
                assert!(Arc::ptr_eq(&title, &shared));
                assert_eq!(shared.packet().unwrap(), expected);
            });
        }
    });
    assert_eq!(registry.bytes.load(Ordering::Relaxed), expected.len());
    drop(title);
    let budget = Arc::clone(&registry.bytes);
    budget.store(MAX_ENCODED - 1, Ordering::Relaxed);
    let full = registry.share(Composition::new(registry.get(&stream, None)));
    for _ in 0..3 {
        assert_eq!(full.packet().unwrap(), expected);
        assert!(full.packet.get().is_none());
    }
    assert_eq!(budget.load(Ordering::Relaxed), MAX_ENCODED - 1);
    budget.store(0, Ordering::Relaxed);
    assert_eq!(full.packet().unwrap(), expected);
    assert_eq!(budget.load(Ordering::Relaxed), expected.len());
    drop(full);
    assert_eq!(budget.load(Ordering::Relaxed), 0);
}

#[test]
fn oversize_or_failed_packets_never_consume_cache_space() {
    let registry = Segments::default();
    for (size, valid) in [(MAX_ENTRY / 2, true), (MAX_ENTRY, false)] {
        let stream = Arc::new(GlyphStream {
            runs: vec![text(&"z".repeat(size)); 2],
            ..Default::default()
        });
        let title = registry.share(Composition::new(registry.get(&stream, None)));
        for _ in 0..3 {
            assert_eq!(title.packet().is_ok(), valid);
            assert_eq!(registry.bytes.load(Ordering::Relaxed), 0);
        }
    }
}

#[test]
fn shared_and_direct_writes_match_flattened_title_bytes() {
    let registry = Segments::default();
    let native = GlyphRun {
        anchor: Default::default(),
        content: RunContent::AtlasSprite {
            atlas: "minecraft:items".into(),
            sprite: "minecraft:item/apple".into(),
        },
        ..text("")
    };
    for runs in [
        vec![],
        vec![text("only")],
        vec![native.clone()],
        vec![native.clone(), text("🍎\ntext"), text("中"), native.clone()],
        vec![text("start"), native, text("middle"), text("last")],
    ] {
        let stream = Arc::new(GlyphStream {
            runs,
            ..Default::default()
        });
        let fg = Arc::new(GlyphStream {
            runs: vec![text("foreground")],
            ..Default::default()
        });
        let anchor = Anchor::BottomRight;
        let shift = viewport_offset(anchor);
        let mut flat = fg.as_ref().clone();
        let start = flat.runs.len();
        flat.runs.extend_from_slice(&stream.runs);
        let offset = |x| spacing(x).map(|(code, _)| code).collect::<String>();
        if let Some(first) = flat.runs.get_mut(start) {
            if let RunContent::Text(t) = &mut first.content {
                *t = format!("{}{t}", offset(shift)).into();
            } else {
                flat.runs
                    .insert(start, GlyphRun::text(offset(shift), 0xffffff, RunFont::Ui));
            }
            if let RunContent::Text(t) = &mut flat.runs.last_mut().unwrap().content {
                *t = format!("{t}{}", offset(-shift)).into();
            } else {
                flat.runs
                    .push(GlyphRun::text(offset(-shift), 0xffffff, RunFont::Ui));
            }
        }
        let mut expected = Vec::new();
        text::write_stream(&flat, &mut expected).unwrap();
        let mut title = Composition::new(registry.get(&fg, None));
        title.append(registry.get(&stream, Some(anchor)));
        assert_eq!(title.size.bytes(), flat.component_bytes());
        assert!(Arc::ptr_eq(
            &title.extra[0],
            &registry.get(&stream, Some(anchor))
        ));
        assert!(!Arc::ptr_eq(
            &title.extra[0],
            &registry.get(&stream, Some(Anchor::Top))
        ));
        for _ in 0..3 {
            let mut bytes = Vec::new();
            title.write(&mut bytes).unwrap();
            assert_eq!(bytes, expected);
        }
        if stream.runs.len() >= 4 {
            assert!(registry.bytes.load(Ordering::Relaxed) > 0);
        }
        assert!(title.write(&mut [0; 4][..]).is_err());
        drop(title);
        assert_eq!(registry.bytes.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn equality_preserves_run_order_across_different_layer_boundaries() {
    let segments = Segments::default();
    let piece = |values: &[&str]| {
        segments.get(
            &Arc::new(GlyphStream {
                runs: values.iter().map(|v| text(v)).collect(),
                ..Default::default()
            }),
            None,
        )
    };
    let common = piece(&["canvas"]);
    let mut a = Composition::new(Arc::clone(&common));
    a.append(piece(&["status", "open"]));
    let mut b = Composition::new(Arc::clone(&common));
    b.append(piece(&["status"]));
    b.append(piece(&["open"]));
    assert!(a == b);
    assert!(!a.same_segments(&b));
    let mut c = Composition::new(common);
    c.append(piece(&["status", "closed"]));
    assert!(a != c);
}

#[test]
fn shifted_text_keeps_commands_outside_styled_runs_at_every_anchor() {
    let segments = Segments::default();
    let original = "before\0🍎中\nafter";
    let styled = |value: &str| GlyphRun {
        bold: true,
        italic: true,
        underline: true,
        strikethrough: true,
        font: RunFont::Native,
        ..text(value)
    };
    let frame = |value: &str| {
        Arc::new(GlyphStream {
            runs: vec![styled(value)],
            glyphs: value.chars().count(),
            ..GlyphStream::default()
        })
    };
    let stream = frame(original);
    for anchor in [
        Anchor::Center,
        Anchor::TopLeft,
        Anchor::TopRight,
        Anchor::BottomLeft,
        Anchor::BottomRight,
        Anchor::Top,
        Anchor::Bottom,
        Anchor::Left,
        Anchor::Right,
    ] {
        let offset = |dx| spacing(dx).map(|(c, _)| c).collect::<String>();
        let shift = viewport_offset(anchor);
        let mut expected_stream = (*stream).clone();
        if shift != 0 {
            expected_stream
                .runs
                .insert(0, GlyphRun::text(offset(shift), 0xffffff, RunFont::Ui));
            expected_stream
                .runs
                .push(GlyphRun::text(offset(-shift), 0xffffff, RunFont::Ui));
            expected_stream.glyphs += offset(shift).chars().count() * 2;
        }
        let contiguous = Arc::new(expected_stream);
        let title = Composition::new(segments.get(&stream, Some(anchor)));
        let flat = Composition::new(segments.get(&contiguous, None));
        assert!(title == flat, "{anchor:?}");
        assert_eq!(title.glyphs, contiguous.glyphs);
        assert_eq!(title.size.bytes(), contiguous.component_bytes());
        let mut expected = Vec::new();
        text::write_stream(&contiguous, &mut expected).unwrap();
        let mut actual = Vec::new();
        title.write(&mut actual).unwrap();
        assert_eq!(actual, expected, "{anchor:?}");
        let mut changed = (*contiguous).clone();
        changed.runs[usize::from(shift != 0)].underline = false;
        assert!(title != Composition::new(segments.get(&Arc::new(changed), None)));
    }
    assert_eq!(stream.runs[0].as_text(), Some(original));
}

#[test]
fn shifted_string_limit_counts_every_modified_utf8_byte_before_caching() {
    let segments = Segments::default();
    let anchor = Anchor::Right;
    let dx = viewport_offset(anchor);
    let shifts = spacing(dx)
        .chain(spacing(-dx))
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    // Modified UTF-8 encodes the NUL in two bytes and the apple in six.
    let max = usize::from(u16::MAX) - shifts - 8;
    for (length, valid) in [(max, true), (max + 1, false)] {
        let stream = Arc::new(GlyphStream {
            runs: vec![text(&format!("{}\0🍎", "x".repeat(length)))],
            ..GlyphStream::default()
        });
        let title = Composition::new(segments.get(&stream, Some(anchor)));
        for _ in 0..3 {
            assert_eq!(title.packet().is_ok(), valid);
        }
        assert!(title.packet.get().is_none());
    }
    assert_eq!(segments.bytes.load(Ordering::Relaxed), 0);
}

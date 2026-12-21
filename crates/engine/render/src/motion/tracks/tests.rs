use super::*;
use forma_model::{Easing, Motion};
use std::convert::Infallible;

#[test]
fn layer_patches_match_full_sampling_for_pose_and_opaque_color() {
    use crate::{Atlas, CanvasFrame, Engine};
    let spec = Motion::new().duration_ms(100).easing(Easing::Linear);
    let view = |x, opacity, color| {
        Node::stack("root").child(
            Node::new("moving")
                .at(10, 10)
                .size(24, 24)
                .bg_rgb(color)
                .on_click(1)
                .with_layer(|layer| layer.transform = Affine2::translation(x, 0))
                .opacity(opacity)
                .transition(spec),
        )
    };
    let start = view(0, 255, 0xff0077);
    let end = view(40, 127, 0x335577);
    let first = Tracks::default()
        .retarget(&start, Duration::ZERO, false)
        .unwrap();
    let tracks = first.retarget(&end, Duration::ZERO, false).unwrap();
    let mut atlas = Atlas::default();
    let engine = Engine::default();
    let mut frame = CanvasFrame::compile(&engine, &mut atlas, start).unwrap();
    for ms in [0, 50, 100] {
        let now = Duration::from_millis(ms);
        let mut sampled = end.clone();
        tracks.sample(&mut sampled, now).unwrap();
        let full = CanvasFrame::compile(&engine, &mut atlas, sampled).unwrap();
        frame = frame
            .patched(atlas.index(), tracks.patch(now).unwrap().unwrap())
            .unwrap();
        assert_eq!(frame.stream(), full.stream());
        assert_eq!(frame.layout_boxes(), full.layout_boxes());
        assert!(frame.same_input_map(&full));
    }
    let mut translucent = view(0, 255, 0x335577);
    translucent.children[0].style.appearance.background =
        Some(forma_model::Rgba::rgba(0x335577, 128).into());
    let alpha = first.retarget(&translucent, Duration::ZERO, false).unwrap();
    assert!(alpha.patch(Duration::from_millis(50)).unwrap().is_none());
}

#[test]
fn a_non_animated_breakpoint_can_replace_a_moving_layer() {
    let item = |opacity| {
        Node::<()>::new("item")
            .opacity(opacity)
            .transition(Motion::new().duration_ms(100))
            .at_width(80, Node::new("item").opacity(10))
    };
    let start = Duration::ZERO;
    let narrow = MotionLayout {
        widths: BTreeMap::from([("item".into(), 79)]),
    };
    let tracks = Tracks::default()
        .retarget_in(&item(0), start, false, &narrow)
        .unwrap()
        .retarget_in(&item(200), start, false, &narrow)
        .unwrap();
    assert!(
        !tracks
            .retarget(&item(200), start, false)
            .unwrap()
            .playing(start)
    );
    let half = Duration::from_millis(50);
    assert!(tracks.playing(half));
    assert!(tracks.patch(half).unwrap().is_none());
    let mut sampled = item(200);
    tracks.sample(&mut sampled, half).unwrap();
    assert_eq!(sampled.resolve(80).layer.unwrap().opacity, 10);
}

#[test]
fn inactive_tooltips_do_not_share_responsive_tracks() {
    let spec = Motion::new().duration_ms(100).easing(Easing::Linear);
    let view = |base, wide, hint| {
        let item = |opacity| {
            Node::<Infallible>::new("child")
                .opacity(opacity)
                .transition(spec)
        };
        Node::<Infallible>::new("item")
            .opacity(base)
            .transition(spec)
            .at_width(
                80,
                Node::stack("panel").child(item(wide).tooltip(item(hint))),
            )
    };
    let start = Duration::ZERO;
    let scope = MotionLayout {
        widths: BTreeMap::from([("item".into(), 80)]),
    };
    let tracks = Tracks::default()
        .retarget_in(&view(0, 200, 100), start, false, &scope)
        .unwrap();
    let mut next = view(80, 100, 140);
    let tracks = tracks.retarget_in(&next, start, false, &scope).unwrap();
    let half = Duration::from_millis(50);
    assert!(tracks.playing(half));
    assert!(tracks.patch(half).unwrap().is_none());
    tracks.sample(&mut next, half).unwrap();
    // The wide panel inherits the source layer when it has no layer of its own.
    assert_eq!(next.resolve(79).layer.unwrap().opacity, 40);
    let wide = &next.resolve(80).children[0];
    assert_eq!(wide.layer.unwrap().opacity, 150);
    assert_eq!(wide.tooltip.as_ref().unwrap().layer.unwrap().opacity, 140);
    assert!(!tracks.playing(Duration::from_millis(100)));
    let only_tip = view(80, 100, 200);
    let updated = tracks
        .retarget_in(&only_tip, Duration::from_millis(100), false, &scope)
        .unwrap();
    assert!(!updated.playing(Duration::from_millis(110)));
    let reduced = updated.retarget(&only_tip, start, true).unwrap();
    assert!(!reduced.playing(start));
}

#[test]
fn independent_property_clocks_and_clip_phase() {
    use forma_model::{Animation, Easing, Motion};
    let ms = Duration::from_millis;
    let view = |x, opacity| {
        Node::<()>::new("card")
            .with_layer(|layer| layer.transform = Affine2::translation(x, 0))
            .opacity(opacity)
            .transition(Motion::ease_out_ms(100).easing(Easing::Linear))
            .transition_for(P::Opacity, Motion::ease_out_ms(200).easing(Easing::Linear))
            .animate(
                Animation::slide_to_x(60)
                    .duration_ms(300)
                    .easing(Easing::Linear)
                    .repeat_forever(),
            )
    };
    let tracks = Tracks::default()
        .retarget(&view(0, 0), ms(0), false)
        .unwrap()
        .retarget(&view(100, 0), ms(0), false)
        .unwrap()
        .retarget(&view(100, 200), ms(50), false)
        .unwrap();
    let mut node = view(100, 200);
    tracks.sample(&mut node, ms(100)).unwrap();
    let layer = node.layer.unwrap();
    assert_eq!(layer.opacity, 50);
    assert_eq!(layer.transform, Affine2::translation(120, 0));
    let mut target = view(100, 200);
    let still = tracks.retarget(&target, ms(101), true).unwrap();
    still.sample(&mut target, ms(101)).unwrap();
    assert_eq!(target.layer.unwrap().opacity, 200);
    assert!(!still.playing(ms(101)));
}

#[test]
fn exit_is_passive_and_hidden_loops_do_not_wake_the_host() {
    use forma_model::{Animation, Availability};
    let ms = Duration::from_millis;
    let card = |visible| {
        Node::<()>::stack("card")
            .visible(visible)
            .exit(Animation::fade_out().duration_ms(100))
            .child(Node::new("child").animate(Animation::rotate_turns(1).repeat_forever()))
    };
    let first = Tracks::default()
        .retarget(&card(true), ms(0), false)
        .unwrap();
    let hidden = first.retarget(&card(false), ms(50), false).unwrap();
    let mut sample = card(false);
    hidden.sample(&mut sample, ms(100)).unwrap();
    assert!(sample.layer.unwrap().visible);
    assert_eq!(sample.state.availability, Availability::Disabled);
    assert!(hidden.playing(ms(100)));
    assert!(!hidden.playing(ms(150)));
    let mut end = card(false);
    hidden.sample(&mut end, ms(150)).unwrap();
    assert!(!end.layer.unwrap().visible);
}

#[test]
fn interrupted_presence_starts_at_the_displayed_opacity() {
    use forma_model::{Animation, Easing};
    let ms = Duration::from_millis;
    let card = |show| {
        Node::<()>::new("card")
            .visible(show)
            .enter(Animation::fade_in().duration_ms(100).easing(Easing::Linear))
            .exit(
                Animation::fade_out()
                    .duration_ms(100)
                    .easing(Easing::Linear),
            )
    };
    let mut out = card(false);
    let tracks = Tracks::default()
        .retarget(&card(true), ms(0), false)
        .unwrap()
        .retarget(&out, ms(20), false)
        .unwrap();
    tracks.sample(&mut out, ms(20)).unwrap();
    assert_eq!(out.layer.unwrap().opacity, 51);
    assert!(out.layer.unwrap().draw_only);
}

#[test]
fn playback_commands_are_idempotent_and_pause_without_wakes() {
    use forma_model::{Animation, AnimationCommand as Cmd, Easing};
    let ms = Duration::from_millis;
    let mut n = Node::<()>::new("clip")
        .animate(Animation::fade_in().duration_ms(100).easing(Easing::Linear));
    let mut tracks = Tracks::default().retarget(&n, ms(0), false).unwrap();
    for (i, (time, op, expected, running)) in [
        (20, Cmd::Pause, 51, false),
        (30, Cmd::Seek(ms(60)), 153, false),
        (50, Cmd::Resume, 153, true),
        (70, Cmd::Pause, 204, false),
        (90, Cmd::Replay, 0, true),
        (100, Cmd::Finish, 255, false),
        (120, Cmd::Cancel, 255, false),
    ]
    .into_iter()
    .enumerate()
    {
        Arc::make_mut(n.transition.as_mut().unwrap())
            .requests
            .push((i as u64 + 1, op));
        tracks = tracks.retarget(&n, ms(time), false).unwrap();
        let mut out = n.clone();
        tracks.sample(&mut out, ms(time)).unwrap();
        assert_eq!(out.layer.unwrap().opacity, expected);
        assert_eq!(tracks.playing(ms(time)), running);
    }
}

#[test]
fn resolved_layout_retargets_from_current_pose() {
    use crate::{Atlas, CanvasFrame, Engine};
    use forma_model::{Easing, Motion};
    let mut atlas = Atlas::default();
    let mut tracks = Tracks::default();
    let mut sample = |at, x, responsive| {
        let now = Duration::from_millis(at);
        let mut node = Node::stack("root").child(
            Node::new("box")
                .at(x, 10)
                .size(20, 20)
                .bg_rgb(0x112233)
                .on_click(1)
                .animate_layout(Motion::new().duration_ms(100).easing(Easing::Linear)),
        );
        if responsive {
            node = Node::new("base").at_width(80, node);
        }
        tracks = tracks.retarget(&node, now, false).unwrap();
        tracks.sample(&mut node, now).unwrap();
        let mut frame = CanvasFrame::compile(&Engine::default(), &mut atlas, node).unwrap();
        frame.bind_layout(atlas.index(), &mut tracks, now).unwrap();
        frame.layout_boxes()[1].bounds.left
    };
    for responsive in [false, true] {
        let start = if responsive { 200 } else { 0 };
        assert_eq!(sample(start, 10, responsive), 10);
        assert_eq!(sample(start + 10, 110, responsive), 10);
        assert_eq!(sample(start + 60, 210, responsive), 60);
        assert_eq!(sample(start + 110, 210, responsive), 135);
        assert_eq!(sample(start + 160, 210, responsive), 210);
    }
}

#[test]
fn image_deadline_uses_the_exact_next_frame() {
    let plan = MotionPlan {
        rates: [3, 7]
            .into_iter()
            .map(|fps| {
                forma_model::PixelSheet::new(forma_model::ImageRef::new("test", 2, 1), 2, 1)
                    .play(fps)
                    .unwrap()
                    .animation()
                    .unwrap()
            })
            .collect(),
        effect: false,
    };
    assert_eq!(
        plan.next_image(Duration::from_millis(300)),
        Some(Duration::from_nanos(33_333_334))
    );
    assert_eq!(
        plan.next_image(Duration::from_nanos(333_333_334)),
        Some(Duration::from_nanos(95_238_095))
    );
}

#[test]
fn removed_modal_is_paint_only_and_expires() {
    use crate::{Atlas, CanvasFrame, Engine};
    use forma_model::{Animation, Role};
    let mut atlas = Atlas::default();
    let ms = Duration::from_millis;
    let root = || Node::stack("root").child(Node::new("base").size(80, 80).on_click(1));
    let open = root().child(
        Node::new("dialog")
            .role(Role::Modal)
            .at(10, 10)
            .size(50, 50)
            .bg_rgb(0x334455)
            .on_click(2)
            .exit(Animation::fade_out().duration_ms(100)),
    );
    let mut first = Tracks::default().retarget(&open, ms(0), false).unwrap();
    let mut frame = CanvasFrame::compile(&Engine::default(), &mut atlas, open).unwrap();
    frame.bind_layout(atlas.index(), &mut first, ms(0)).unwrap();
    let mut next = root();
    let mut tracks = first.retarget(&next, ms(10), false).unwrap();
    tracks.sample(&mut next, ms(60)).unwrap();
    assert_eq!(next.children.len(), 2);
    let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, next).unwrap();
    assert!(frame.modal.is_none());
    assert_eq!(frame.action(frame.at(20., 20.).unwrap()), Some(&1));
    tracks.settle(ms(110));
    assert!(!tracks.has_exits());
}

#[test]
fn reduced_clips_finish_once_but_hidden_descendants_do_not_emit() {
    use forma_model::{Animation, AnimationCommand, AnimationOutcome};
    let mut node = Node::new("clip")
        .animate(Animation::fade_in())
        .on_animation(7);
    node.reduce_motion();
    let hidden = Node::stack("parent").visible(false).child(node.clone());
    let mut events = Vec::new();
    let mut check = |previous: &Tracks, root: &Node<i32>| {
        let mut next = previous.retarget(root, Duration::ZERO, false).unwrap();
        assert!(!next.playing(Duration::ZERO));
        next.collect_events(root, Duration::ZERO, |action, outcome| {
            events.push((*action, outcome))
        });
        next
    };
    let hidden = check(&Tracks::default(), &hidden);
    let first = check(&hidden, &node);
    Arc::make_mut(node.transition.as_mut().unwrap())
        .requests
        .push((1, AnimationCommand::Replay));
    let replay = check(&first, &node);
    Arc::make_mut(node.transition.as_mut().unwrap())
        .requests
        .clear();
    check(&replay, &node);
    assert_eq!(events, [(7, AnimationOutcome::Finished); 2]);
}

#[test]
fn flexible_slots_bind_only_the_measured_branch() {
    use forma_model::{Animation, Profile, Size};
    let item = Node::new("flex").size(Size::Fr(1), 30).at_width(
        80,
        Node::new("wide").animate(Animation::fade_in().repeat_forever()),
    );
    let root = Node::row("root").children([Node::new("fixed").size(100, 30), item]);
    for (width, playing) in [(160, false), (200, true)] {
        let layout = MotionLayout::measure(
            &forma_layout::Engine::default(),
            &root,
            Profile::new(width, 50),
        )
        .unwrap();
        let tracks = Tracks::default()
            .retarget_in(&root, Duration::ZERO, false, &layout)
            .unwrap();
        assert_eq!(tracks.playing(Duration::ZERO), playing);
    }
}

#[test]
fn travel_sheet_reverses_from_its_current_cell_and_reuses_the_atlas() -> Result<(), EngineError> {
    use crate::{Atlas, CanvasFrame, Engine};
    use forma_model::{ImageRef, ImageSpec, PixelSheet};
    let asset = ImageRef::new("test:travel", 1, 4);
    let mut atlas = Atlas::default();
    let pixels = [0, 80, 160, 240]
        .into_iter()
        .flat_map(|v| [v, 0, 0, 255])
        .collect();
    atlas.register_image(&asset, forma_assets::Image::from_rgba(1, 4, pixels)?)?;
    let sheet = PixelSheet::new(asset, 1, 4).travel()?;
    assert!(sheet.animation().is_none());
    let view = |x| {
        Node::<()>::new("knob")
            .size(8, 8)
            .background(Background::Image(ImageSpec::new(sheet.clone())))
            .with_layer(|l| {
                l.transform = Affine2::translation(x, 0);
                l.snap_translation = true;
            })
            .transition(Motion::new().duration_ms(200).easing(Easing::Linear))
    };
    let engine = Engine::default();
    let mut frame = CanvasFrame::compile(&engine, &mut atlas, view(0))?;
    atlas.seal();
    let ms = Duration::from_millis;
    let opening = Tracks::default()
        .retarget(&view(0), ms(0), false)?
        .retarget(&view(20), ms(0), false)?;
    let closing = opening.retarget(&view(0), ms(80), false)?;
    let reduced = opening.retarget(&view(0), ms(80), true)?;
    for (tracks, x, time, cell) in [
        (&opening, 20, 0, 0),
        (&opening, 20, 80, 3),
        (&closing, 0, 80, 3),
        (&closing, 0, 230, 2),
        (&closing, 0, 280, 0),
    ] {
        let mut node = view(x);
        tracks.sample(&mut node, ms(time))?;
        let Some(Background::Image(image)) = &node.style.appearance.background else {
            unreachable!()
        };
        assert_eq!(image.source().pixels().unwrap().region().unwrap().top, cell);
        if time == 80 {
            assert_eq!(node.layer.unwrap().transform, Affine2::translation(8, 0));
        }
        let full = CanvasFrame::render(&engine, atlas.index(), node)?;
        let patch = tracks.patch(ms(time))?.unwrap();
        assert!(frame.accepts(&patch));
        frame = frame.patched(atlas.index(), patch)?;
        assert_eq!(frame.stream(), full.stream());
    }
    let mut settled = view(0);
    reduced.sample(&mut settled, ms(80))?;
    assert_eq!(settled.style.appearance, view(0).style.appearance);
    assert_eq!(settled.layer, view(0).layer);
    assert!(!closing.playing(ms(280)));
    Ok(())
}

#[test]
fn value_timing_changes_retarget_in_flight_without_restarting_clocks() {
    let ms = Duration::from_millis;
    let motion = |duration| Motion::new().duration_ms(duration).easing(Easing::Linear);
    let meter = |value, timing| {
        Node::<()>::new("meter")
            .relative_width(value)
            .transition_for(P::Value, timing)
    };
    let value = |n| forma_model::Progress::ratio(n, 100);
    let first = meter(value(0), motion(100));
    let target = meter(value(100), motion(100));
    let mut tracks = Tracks::default()
        .retarget(&first, ms(0), false)
        .unwrap()
        .retarget(&target, ms(0), false)
        .unwrap();
    for (time, duration, expected) in [(25, 50, 2500), (50, 50, 6250), (55, 0, 10000)] {
        let mut node = meter(value(100), motion(duration));
        tracks = tracks.retarget(&node, ms(time), false).unwrap();
        tracks.sample(&mut node, ms(time)).unwrap();
        assert_eq!(node.style.width, Size::BasisPoints(expected));
    }
    assert!(!tracks.playing(ms(55)));
    let clock = forma_model::Progress::playback(ms(0), ms(100));
    let mut node = meter(clock, Motion::immediate());
    tracks = tracks
        .retarget(&meter(clock, motion(400)), ms(100), false)
        .unwrap()
        .retarget(&node, ms(135), true)
        .unwrap();
    tracks.sample(&mut node, ms(135)).unwrap();
    assert_eq!(node.style.width, Size::BasisPoints(3500));
}

#[test]
fn layout_timing_changes_take_effect_even_when_the_target_is_unchanged() {
    use crate::{Atlas, CanvasFrame, Engine};
    let mut atlas = Atlas::default();
    let mut tracks = Tracks::default();
    let mut sample = |at, x, duration| {
        let now = Duration::from_millis(at);
        let mut node = Node::stack("root").child(
            Node::new("box")
                .at(x, 10)
                .size(20, 20)
                .bg_rgb(0x112233)
                .on_click(1)
                .animate_layout(Motion::new().duration_ms(duration).easing(Easing::Linear)),
        );
        tracks = tracks.retarget(&node, now, false).unwrap();
        tracks.sample(&mut node, now).unwrap();
        let mut frame = CanvasFrame::compile(&Engine::default(), &mut atlas, node).unwrap();
        frame.bind_layout(atlas.index(), &mut tracks, now).unwrap();
        frame.layout_boxes()[1].bounds.left
    };
    assert_eq!(sample(0, 10, 100), 10);
    assert_eq!(sample(10, 110, 100), 10);
    assert_eq!(sample(30, 110, 40), 30);
    assert_eq!(sample(50, 110, 40), 70);
    assert_eq!(sample(60, 110, 0), 110);
    assert!(!tracks.playing(Duration::from_millis(60)));
}

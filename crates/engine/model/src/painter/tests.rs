use super::*;
use crate::ImageSource;
use crate::{Affine2, FillRule, Gradient, GradientStop, VectorPaint};

fn graphic(draw: &Draw) -> &Arc<VectorGraphic> {
    let Paint::Image(crate::ImageSpec {
        source: ImageSource::Vector(graphic),
        ..
    }) = &draw.paint
    else {
        panic!("expected a vector draw");
    };
    graphic
}

#[test]
fn mixed_groups_preserve_order_clips_and_effect_boundaries() {
    let outer = Rect::new(0, 0, 24, 24);
    let inner = Rect::new(1, 1, 10, 10);
    for clip in [false, true] {
        let list = DisplayList::record(|p| {
            let record = |p: &mut Painter<'_>| {
                p.circle([4.0, 4.0], 2.0, 0xffff00);
                p.clip(inner, |p| {
                    p.text(inner, "middle", 0xffffff, Typography::default())
                });
                p.circle([5.0, 5.0], 2.0, 0xff00ff);
                p.pulse(|p| p.circle([6.0, 6.0], 2.0, 0x00ffff));
            };
            p.translate(5, 4, |p| {
                p.clip(Rect::new(0, 0, 8, 8), |p| {
                    if clip {
                        p.clip_path(
                            outer,
                            Arc::new(Path::rect(outer)),
                            FillRule::NonZero,
                            record,
                        );
                    } else {
                        p.transform(outer, Affine2::translation(1, 2), record);
                    }
                });
            });
        });
        let [group] = list.0.as_slice() else { panic!() };
        let Paint::Group(effect, items) = &group.paint else {
            panic!()
        };
        assert_eq!(group.clip, Some(Rect::new(5, 4, 8, 8)));
        assert_eq!(group.bounds, Rect::new(5, 4, 24, 24));
        assert_eq!(matches!(effect, crate::GroupEffect::Clip(..)), clip);
        let [front, label, back, pulse] = items.as_slice() else {
            panic!()
        };
        assert!(matches!(label.paint, Paint::Text(_)));
        assert_eq!(label.clip, Some(inner));
        assert_eq!(label.bounds, inner);
        assert_eq!(front.effect, Effect::NONE);
        assert_eq!(back.effect, Effect::NONE);
        assert_eq!(pulse.effect, Effect::pulse());
    }
}

#[test]
fn nested_vectors_fit_the_source_view_box_and_preserve_local_clips() {
    let mut source = VectorGraphic::with_view_box(5., 7., 10., 10.);
    source.fill(Arc::new(Path::circle(10., 12., 4.)), Fill::solid(0xff00ff));
    let clip = Rect::new(1, 2, 18, 16);
    let draws = DisplayList::record(|p| {
        p.transform(Rect::new(0, 0, 40, 40), Affine2::IDENTITY, |p| {
            p.clip(clip, |p| {
                p.vector(Rect::new(2, 3, 30, 20), Arc::new(source), ImageFit::Contain);
            });
        });
    });
    let Paint::Group(_, children) = &draws.0[0].paint else {
        panic!()
    };
    assert_eq!(children[0].clip, Some(clip));
    assert_eq!(children[0].bounds, Rect::new(2, 3, 30, 20));
    assert_eq!(graphic(&children[0]).view_box_size(), [10, 10]);
}

#[test]
fn opacity_preserves_shared_ink_and_groups_overlapping_draws() {
    let bounds = Rect::new(0, 0, 12, 12);
    let mut source = VectorGraphic::new(12., 12.);
    let path = Arc::new(Path::rect(bounds));
    let gradient = Gradient::linear(
        [0., 0.],
        [12., 12.],
        vec![
            GradientStop::new(0., 0xff123456),
            GradientStop::new(1., 0x80123456),
        ],
    );
    source.stroke(
        Arc::clone(&path),
        Stroke::with_paint(1., VectorPaint::Gradient(gradient)),
    );
    let source = Arc::new(source);
    let owned = Arc::new((*source).clone());
    let address = Arc::as_ptr(&owned);
    let draws = DisplayList::record(|p| {
        p.opacity(128, |p| {
            p.vector(bounds, Arc::clone(&source), ImageFit::Fill);
            p.vector(bounds, owned, ImageFit::Fill);
        });
    });
    let Paint::Group(crate::GroupEffect::Opacity(128), draws) = &draws.0[0].paint else {
        panic!()
    };
    assert!(Arc::ptr_eq(graphic(&draws[0]), &source));
    assert_eq!(Arc::as_ptr(graphic(&draws[1])), address);
    let colors = |g: &VectorGraphic| {
        let [
            VectorCommand::Stroke {
                path: stroke_path,
                stroke,
            },
        ] = g.commands.as_slice()
        else {
            panic!()
        };
        assert!(Arc::ptr_eq(&path, stroke_path));
        let VectorPaint::Gradient(Gradient::Linear { stops, .. }) = &stroke.paint else {
            panic!()
        };
        [stops[0].color, stops[1].color]
    };
    assert_eq!(colors(&source), [0xff123456, 0x80123456]);
    for draw in draws {
        assert_eq!(colors(graphic(draw)), [0xff123456, 0x80123456]);
        assert_eq!(graphic(draw).as_ref(), source.as_ref());
    }
}

#[test]
fn replay_inherits_viewport_and_effect_without_leaking_nested_overrides() {
    use crate::ViewportFit;
    let bounds = Rect::new(0, 0, 16, 16);
    let list = DisplayList::record(|p| {
        p.fill(bounds, 0xffffff);
        p.backdrop(Rgba::rgba(0, 112));
        p.viewport(ViewportFit::Contain, |p| p.fill(bounds, 0xffffff));
        p.fill(bounds, 0xffffff);
    });
    let result = DisplayList::record(|p| {
        p.pulse(|p| p.viewport(ViewportFit::Cover, |p| p.replay(&list)));
        p.fill(bounds, 0xffffff);
    });
    let [before, shade, reset, after, outside] = result.0.as_slice() else {
        panic!()
    };
    for draw in [before, shade, reset, after] {
        assert_eq!(draw.effect, Effect::pulse());
    }
    assert_eq!(before.viewport_fit, Some(ViewportFit::Cover));
    assert_eq!(shade.viewport_fit, Some(ViewportFit::Fill));
    assert_eq!(reset.viewport_fit, Some(ViewportFit::Contain));
    assert_eq!(after.viewport_fit, before.viewport_fit);
    assert_eq!(outside.viewport_fit, None);
    assert_eq!(outside.effect, Effect::NONE);
}

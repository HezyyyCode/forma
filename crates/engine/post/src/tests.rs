use super::*;
use wire::Input;

fn build(effect: PostEffect) -> std::io::Result<wire::Resources> {
    compile(&[effect]).map(Compiled::into_preview)
}

const BLUR: PostEffect = PostEffect::new("test:blur", |fx| {
    let a = fx.source().blur(Blur::new(2.));
    let b = fx.source().blur(Blur::new(2.));
    fx.pass(
        Pass::new(
            "blur",
            "vec4 shade (vec2 uv){return texture(ASampler,uv)+texture(BSampler,uv);}",
        )
        .linear("A", a)
        .linear("B", b),
    )
});

#[test]
fn reuse_and_conflicts() {
    let web = compile(&[BLUR, BLUR]).unwrap().into_preview();
    let passes = &web.effects["test:blur"];
    assert_eq!(passes.len(), 3);
    assert_eq!(passes[2].inputs[0].input, passes[2].inputs[1].input);
    assert!(compile(&[BLUR, PostEffect::external("test:blur")]).is_err());
}

#[test]
fn validate_before_pruning() {
    for effect in [
        PostEffect::new("test:a", |fx| {
            fx.pass(Pass::new("unused", "// shade(")).mix(0.)
        }),
        PostEffect::new("test:a", |fx| fx.source().mask(Mask::default())),
        PostEffect::new("test:a", |fx| fx.texture(1, 1, [1]).mix(0.)),
        PostEffect::new("test:a", |fx| fx.source().blur(Blur::new(-1.)).mix(0.)),
        PostEffect::new("test:a", |fx| {
            fx.source()
                .color(ColorMatrix::identity().brightness(f32::NAN))
                .mix(0.)
        }),
        PostEffect::new("test:a", |fx| {
            fx.pass(
                Pass::new(
                    "duplicate",
                    "vec4 shade(vec2 uv){return texture(InSampler,uv);}",
                )
                .linear("In", fx.source())
                .input("In", fx.depth()),
            )
            .mix(0.)
        }),
        PostEffect::new("test:a", |fx| {
            let _ = fx.history();
            fx.source()
        }),
        PostEffect::new("test:a", |fx| {
            let slot = fx.history();
            fx.remember(slot, fx.source());
            fx.remember(slot, fx.source());
            fx.source()
        }),
    ] {
        assert!(build(effect).is_err());
    }
}

#[test]
fn history_cycle_reads_both_previous_values_before_publishing() {
    let web = build(PostEffect::new("test:swap", |fx| {
        let a = fx.history();
        let b = fx.history();
        fx.remember(a, b.into());
        fx.remember(b, a.into());
        a.into()
    }))
    .unwrap();
    let passes = &web.effects["test:swap"];
    assert_eq!(passes.len(), 3);
    assert_eq!(passes[0].inputs[0].input, Input::History(1));
    assert_eq!(passes[1].inputs[0].input, Input::History(0));
    assert_eq!(passes[2].inputs[0].input, Input::History(0));
}

#[test]
fn external_is_reference_only() {
    let mut pack = forma_assets::PackAssets::default();
    let plans = compile(&[PostEffect::external("other:effect")]).unwrap();
    plans.write_pack(&mut pack).unwrap();
    let web = plans.into_preview();
    assert!(web.external.contains("other:effect"));
    assert!(pack.is_empty() && web.shaders.is_empty() && web.effects.is_empty());
}

#[test]
fn history_and_repeated_labels() {
    let web = build(PostEffect::new("test:echo", |fx| {
        let previous = fx.history();
        fn copy(input: Image<'_>) -> Pass<'_> {
            Pass::new("same", "vec4 shade(vec2 uv){return texture(InSampler,uv);}")
                .linear("In", input)
        }
        let result = fx.pass(copy(previous.into()));
        let saved = fx.pass(copy(result));
        fx.remember(previous, saved);
        result
    }))
    .unwrap();
    let passes = &web.effects["test:echo"];
    assert_eq!(passes[0].inputs[0].input, Input::History(1));
    assert_eq!(passes[2].inputs[0].input, Input::Output(0));
}

#[test]
fn shared_source_rejects_platform_branches() {
    for code in [
        "vec4 shade(vec2 uv) { discard; }",
        "#version 450",
        "#ifdef GL_ES",
        "#extension GL_ARB_gpu_shader5 : enable",
        "uniform vec2 injected;",
        "// hijack\\",
    ] {
        assert!(shader::check_shared(code).is_err());
    }
    assert!(shader::check_shared("/* #if discard */ float discarded; // uniform discard").is_ok());
    assert!(
        build(PostEffect::new("test:es", |fx| fx.pass(Pass::new(
            "double",
            "vec4 shade(vec2 uv){double d=0.0;return vec4(d);}"
        ))))
        .is_err()
    );
}

#[test]
fn no_op_and_unused_history() {
    for effect in [
        PostEffect::new("test:id", |fx| {
            fx.source()
                .mask(Mask::rounded_rect(forma_model::Rect::new(0, 0, 32, 32), 4.))
        }),
        PostEffect::new("test:id", |fx| {
            fx.source()
                .color(ColorMatrix::identity().brightness(2.))
                .color(ColorMatrix::identity().brightness(0.5))
        }),
        PostEffect::new("test:id", |fx| fx.source().blur(Blur::new(0.))),
        PostEffect::new("test:id", |fx| fx.source().blur(Blur::new(3.)).mix(0.)),
    ] {
        let web = build(effect).unwrap();
        assert!(web.effects["test:id"].is_empty() && web.shaders.is_empty());
    }
    let web = build(PostEffect::new("test:live", |fx| {
        let image = fx.source().blur(Blur::new(2.));
        fx.remember(fx.history(), fx.source());
        image
    }))
    .unwrap();
    assert_eq!(web.effects["test:live"].len(), 2);
}

#[test]
fn mixed_owners_fail_before_lowering() {
    let a = Builder {
        data: Default::default(),
    };
    let b = Builder {
        data: Default::default(),
    };
    a.pass(
        Pass::new("invalid", "")
            .input("A", a.source())
            .linear("B", b.source()),
    );
    assert!(a.data.borrow().error.as_ref().unwrap().contains("B"));
    b.remember(a.history(), b.source());
    assert!(b.data.borrow().error.is_some());
}

#[test]
fn composition_preserves_call_order_and_prunes_unused_images() {
    let web = build(PostEffect::new("test:color", |fx| {
        let _ = fx.texture(1, 1, [255; 4]);
        fx.source()
            .color(ColorMatrix::identity().brightness(0.5))
            .mask(Mask::rounded_rect(forma_model::Rect::new(0, 0, 32, 32), 4.))
            .mix(0.5)
            .blur(Blur::new(2.).resolution(32, 32))
    }))
    .unwrap();
    assert!(web.textures.is_empty());
    let passes = &web.effects["test:color"];
    assert_eq!(
        passes.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["compose", "blur x", "blur y", "resolve"]
    );
    assert_eq!(passes[1].inputs[0].input, Input::Output(0));
    assert_eq!(passes[3].size, None);
}

#[test]
fn texture_and_history_have_distinct_inputs() {
    let web = build(PostEffect::new("test:image", |fx| {
        let h = fx.history();
        fx.remember(h, fx.texture(1, 1, [255; 4]));
        fx.pass(
            Pass::new("read", "vec4 shade(vec2 uv){return texture(InSampler,uv);}").input("In", h),
        )
    }))
    .unwrap();
    assert_eq!(web.textures.len(), 1);
    assert_eq!(
        web.effects["test:image"][0].inputs[0].input,
        Input::History(1)
    );
}

#[test]
fn both_outputs_share_the_same_plan_without_reencoding_unused_assets() {
    let image = PostEffect::new("test:asset", |fx| {
        let input = fx.texture(2, 1, [128; 8]);
        input.mask_over(
            input,
            Mask::rounded_rect(forma_model::Rect::new(0, 0, 10, 10), 1.),
        )
    });
    let plan = compile(std::slice::from_ref(&image)).unwrap();
    let mut pack = forma_assets::PackAssets::default();
    plan.write_pack(&mut pack).unwrap();
    assert!(!pack.is_empty());
    let both = plan.into_preview();
    assert_eq!(both.effects["test:asset"].len(), 1);
    assert_eq!(both.effects["test:asset"][0].name, "resolve");
    assert_eq!(
        serde_json::to_value(both).unwrap(),
        serde_json::to_value(build(image).unwrap()).unwrap()
    );
}

#[test]
fn shared_source_has_one_line_ending_before_comparison_and_validation() {
    let a = PostEffect::new("test:lines", |fx| {
        fx.pass(Pass::new(
            "lines",
            "// comment\r\nvec4 shade(vec2 uv){\rreturn vec4(1.);}",
        ))
    });
    let b = PostEffect::new("test:lines", |fx| {
        fx.pass(Pass::new(
            "lines",
            "// comment\nvec4 shade(vec2 uv){\nreturn vec4(1.);}",
        ))
    });
    let web = compile(&[a, b]).unwrap().into_preview();
    assert!(!web.shaders[0].contains('\r'));
    for invalid in [
        PostEffect::new("test:discard", |fx| {
            fx.pass(Pass::new(
                "bad",
                "vec4 shade(vec2 uv){ // comment\rdiscard; return vec4(1.);}",
            ))
        }),
        PostEffect::new("test:conditional", |fx| {
            fx.pass(Pass::new(
                "bad",
                "// comment\r#ifdef GL_ES\r#endif\rvec4 shade(vec2 uv){return vec4(1.);}",
            ))
        }),
    ] {
        assert!(
            build(invalid)
                .unwrap_err()
                .to_string()
                .contains("shared GLSL line 2")
        );
    }
}

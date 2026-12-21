//! Compare classified vector cells with the reference rasterizer and shader codebook.
use forma_model::{
    Affine2, Fill, FillRule, Gradient, GradientStop, LineCap, LineJoin, Path, Rect, Stroke,
    VectorCommand, VectorGraphic,
};
use forma_vector::{
    CellOp, TEMPLATE_COUNT, VectorConfig, build_codebook_rgba, classify, decode_char, decode_texel,
    encode_char, encode_texel, generate_glsl,
    reference::{rasterize_cells, rasterize_reference},
};
use std::sync::Arc;

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mse: f64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| {
            let d = f64::from(x) - f64::from(y);
            d * d
        })
        .sum::<f64>()
        / a.len() as f64;
    if mse < 1e-9 {
        return 99.0;
    }
    10.0 * ((255.0_f64 * 255.0) / mse).log10()
}

#[test]
fn codebook_roundtrips_and_rejects_ordinary_white() {
    for level in 0..4_u8 {
        for tmpl in 0..TEMPLATE_COUNT as u16 {
            let tex = encode_texel(tmpl, level);
            assert_eq!(tex[3], 1);
            assert_eq!(decode_texel(tex), Some((tmpl, level)));

            let ch = encode_char(tmpl, level);
            assert_eq!(ch.len_utf8(), 3);
            assert_eq!(decode_char(ch), Some((tmpl, level)));
        }
        let (w, h, data) = build_codebook_rgba(level);
        assert_eq!((w, h), (128, 64));
        assert_eq!(data.len(), TEMPLATE_COUNT * 4);
    }
    assert_eq!(decode_texel([255, 255, 255, 1]), None);
    assert_eq!(decode_texel([255, 255, 255, 2]), None);
    assert_eq!(decode_char('A'), None);

    let glsl = generate_glsl();
    assert!(glsl.contains("formaIsCarrier"));
    assert!(glsl.contains("formaCarrierLocal"));
    assert!(glsl.contains("formaHalfPlane"));
}

#[test]
fn golden_circle_star_holes_and_translucent_cells_are_disjoint() {
    // Circle
    let circle_g = VectorGraphic::new(64.0, 64.0).push(VectorCommand::Fill {
        path: Arc::new(Path::circle(32.0, 32.0, 26.0)),
        fill: Fill::alpha(0x2f6df6, 128),
    });
    let bounds = Rect::new(0, 0, 64, 64);
    let cells = classify(
        &circle_g,
        bounds,
        bounds,
        Affine2::IDENTITY,
        VectorConfig::default(),
    );
    // Verify no two emitted cells overlap for a single fill layer.
    for i in 0..cells.len() {
        let r_i = match &cells[i] {
            CellOp::Solid { rect, .. } | CellOp::Edge { rect, .. } => *rect,
        };
        for cell_j in &cells[i + 1..] {
            let r_j = match cell_j {
                CellOp::Solid { rect, .. } | CellOp::Edge { rect, .. } => *rect,
            };
            assert!(
                r_i.intersect(r_j).is_none(),
                "overlapping cells {r_i:?} and {r_j:?}"
            );
        }
    }
    let got = rasterize_cells(&cells, 64, 64);
    let expected = rasterize_reference(&circle_g, bounds, 64, 64);
    let score = psnr(&got, &expected);
    assert!(score > 28.0, "circle PSNR too low: {score}");

    // Concave 5-point star with EvenOdd hole
    let mut star = Path::builder();
    for i in 0..10 {
        let angle = std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 10.0;
        let r = if i % 2 == 0 { 28.0 } else { 11.0 };
        let x = 32.0 + r * angle.cos();
        let y = 32.0 - r * angle.sin();
        if i == 0 {
            star.move_to(x, y);
        } else {
            star.line_to(x, y);
        }
    }
    star.close();
    // Add inner square cutout
    star.move_to(26.0, 26.0)
        .line_to(38.0, 26.0)
        .line_to(38.0, 38.0)
        .line_to(26.0, 38.0)
        .close();
    let star_g = VectorGraphic::new(64.0, 64.0).push(VectorCommand::Fill {
        path: Arc::new(star.build()),
        fill: Fill::solid(0xffc857).rule(FillRule::EvenOdd),
    });
    let star_cells = classify(
        &star_g,
        bounds,
        bounds,
        Affine2::IDENTITY,
        VectorConfig::default(),
    );
    let star_got = rasterize_cells(&star_cells, 64, 64);
    let star_exp = rasterize_reference(&star_g, bounds, 64, 64);
    let star_score = psnr(&star_got, &star_exp);
    assert!(star_score > 24.0, "star PSNR too low: {star_score}");
}

#[test]
fn golden_strokes_dashes_gradients_and_clip_path() {
    let mut line = Path::builder();
    line.move_to(8.0, 12.0)
        .cubic_to(28.0, 2.0, 44.0, 42.0, 56.0, 18.0);
    let stroke_g = VectorGraphic::new(64.0, 64.0).push(VectorCommand::Stroke {
        path: Arc::new(line.build()),
        stroke: Stroke::new(5.0, 0x51d8b5)
            .cap(LineCap::Round)
            .join(LineJoin::Round)
            .dash(&[8.0, 4.0]),
    });
    let bounds = Rect::new(0, 0, 64, 64);
    let cells = classify(
        &stroke_g,
        bounds,
        bounds,
        Affine2::IDENTITY,
        VectorConfig::default(),
    );
    let score = psnr(
        &rasterize_cells(&cells, 64, 64),
        &rasterize_reference(&stroke_g, bounds, 64, 64),
    );
    assert!(score > 26.0, "dashed stroke PSNR too low: {score}");

    // Linear and radial gradients clipped by circle
    let lin = Gradient::linear(
        [0.0, 0.0],
        [64.0, 64.0],
        vec![
            GradientStop::rgb(0.0, 0xff4466),
            GradientStop::rgb(1.0, 0x2266ff),
        ],
    )
    .bands(16);
    let rad = Gradient::radial(
        [32.0, 32.0],
        24.0,
        vec![
            GradientStop::new(0.0, 0xffff_ffff),
            GradientStop::new(1.0, 0x4010_2040),
        ],
    )
    .bands(12);
    let grad_g = VectorGraphic::new(64.0, 64.0).push(VectorCommand::Clip {
        path: Arc::new(Path::circle(32.0, 32.0, 28.0)),
        rule: FillRule::NonZero,
        commands: vec![
            VectorCommand::Fill {
                path: Arc::new(Path::rect(Rect::new(0, 0, 64, 64))),
                fill: Fill::gradient(lin),
            },
            VectorCommand::Fill {
                path: Arc::new(Path::circle(32.0, 32.0, 20.0)),
                fill: Fill::gradient(rad),
            },
        ],
    });
    let g_cells = classify(
        &grad_g,
        bounds,
        bounds,
        Affine2::IDENTITY,
        VectorConfig::default(),
    );
    let g_score = psnr(
        &rasterize_cells(&g_cells, 64, 64),
        &rasterize_reference(&grad_g, bounds, 64, 64),
    );
    assert!(g_score > 24.0, "gradient clip PSNR too low: {g_score}");
}

#[cfg(feature = "svg")]
#[test]
fn svg_parser_handles_shapes_gradients_transforms_and_rejects_unsupported() {
    use forma_vector::parse_svg;
    let svg = r##"
    <svg viewBox="0 0 48 48">
      <defs>
        <linearGradient id="bg" x1="0" y1="0" x2="48" y2="48">
          <stop offset="0%" stop-color="#1e293b"/>
          <stop offset="100%" stop-color="#0f172a"/>
        </linearGradient>
      </defs>
      <rect x="2" y="2" width="44" height="44" rx="8" fill="url(#bg)"/>
      <g transform="translate(24,24) rotate(15)" opacity="0.9">
        <path d="M-10,0 A10,10 0 1,0 10,0 A10,10 0 1,0 -10,0 Z" fill="#38bdf8" fill-rule="evenodd"/>
        <circle cx="0" cy="0" r="4" fill="none" stroke="#ffffff" stroke-width="2"/>
      </g>
    </svg>"##;
    let graphic = parse_svg(svg).expect("parse valid svg");
    assert_eq!(graphic.view_box_size(), [48, 48]);
    let bounds = Rect::new(0, 0, 48, 48);
    let cells = classify(
        &graphic,
        bounds,
        bounds,
        Affine2::IDENTITY,
        VectorConfig::default(),
    );
    assert!(!cells.is_empty());
    let score = psnr(
        &rasterize_cells(&cells, 48, 48),
        &rasterize_reference(&graphic, bounds, 48, 48),
    );
    assert!(score > 25.0, "svg PSNR too low: {score}");

    for bad in [
        r#"<svg viewBox="0 0 10 10"><filter id="f"/></svg>"#,
        r#"<svg viewBox="0 0 10 10"><mask id="m"/></svg>"#,
        r#"<svg viewBox="0 0 10 10"><text>hi</text></svg>"#,
        r#"<svg viewBox="0 0 10 10"><rect width="5" height="5" mix-blend-mode="multiply"/></svg>"#,
    ] {
        assert!(parse_svg(bad).is_err(), "expected error for {bad}");
    }
}

#[test]
fn clipping_uses_the_transformed_graphic_even_outside_its_original_bounds() {
    let bounds = Rect::new(0, 0, 8, 8);
    let clip = Rect::new(22, 2, 4, 4);
    let shape = VectorGraphic::new(8.0, 8.0).push(VectorCommand::Fill {
        path: Arc::new(Path::rect(bounds)),
        fill: Fill::alpha(0x3399ff, 255),
    });
    let cells = |transform| classify(&shape, bounds, clip, transform, VectorConfig::default());
    assert!(cells(Affine2::IDENTITY).is_empty());
    let moved = cells(Affine2::translation(20, 0));
    assert!(!moved.is_empty());
    for cell in moved {
        let rect = match cell {
            CellOp::Solid { rect, .. } | CellOp::Edge { rect, .. } => rect,
        };
        assert_eq!(rect.intersect(clip), Some(rect));
    }
}

#[cfg(feature = "svg")]
#[test]
fn svg_root_presentation_matches_a_group_around_the_same_children() {
    let paint = r##"fill="none" stroke="#ffffff" stroke-width="2" transform="translate(1,2)" "##;
    let shape = r#"<circle cx="5" cy="5" r="3"/>"#;
    let parse = |body: &str| forma_vector::parse_svg(body).unwrap().commands;
    let root = parse(&format!("<svg {paint}>{shape}</svg>"));
    let group = parse(&format!("<svg><g {paint}>{shape}</g></svg>"));
    assert_eq!(root, group);
}

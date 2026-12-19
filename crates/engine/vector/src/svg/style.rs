//! Resolve inherited SVG properties, then emit a shape's fill and stroke.
use super::{
    values::{parse_length, parse_number_list, parse_transform},
    xml::XmlNode,
};
use forma_model::{
    Affine2, EngineError, Fill, FillRule, Gradient, LineCap, LineJoin, Path, Stroke, VectorCommand,
    VectorPaint,
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone)]
pub(super) struct StyleState {
    fill: Option<VectorPaint>,
    fill_opacity: f32,
    fill_rule: FillRule,
    stroke: Option<VectorPaint>,
    stroke_opacity: f32,
    stroke_width: f32,
    stroke_cap: LineCap,
    stroke_join: LineJoin,
    stroke_miter: f32,
    stroke_dash: Vec<f32>,
    opacity: f32,
    pub(super) transform: Affine2,
}

impl Default for StyleState {
    fn default() -> Self {
        Self {
            fill: Some(VectorPaint::Solid(0xff00_0000)),
            fill_opacity: 1.0,
            fill_rule: FillRule::NonZero,
            stroke: None,
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            stroke_cap: LineCap::Butt,
            stroke_join: LineJoin::Miter,
            stroke_miter: 4.0,
            stroke_dash: Vec::new(),
            opacity: 1.0,
            transform: Affine2::IDENTITY,
        }
    }
}

pub(super) fn push_shape(path: &Arc<Path>, state: &StyleState, out: &mut Vec<VectorCommand>) {
    if let Some(paint) = &state.fill {
        out.push(VectorCommand::Fill {
            path: Arc::clone(path),
            fill: Fill {
                paint: apply_opacity(paint, state.fill_opacity * state.opacity),
                rule: state.fill_rule,
            },
        });
    }
    if let Some(paint) = &state.stroke
        && state.stroke_width > 0.0
    {
        let mut stroke = Stroke::with_paint(
            state.stroke_width,
            apply_opacity(paint, state.stroke_opacity * state.opacity),
        )
        .cap(state.stroke_cap)
        .join(state.stroke_join)
        .miter_limit(state.stroke_miter);
        if !state.stroke_dash.is_empty() {
            stroke = stroke.dash(&state.stroke_dash);
        }
        out.push(VectorCommand::Stroke {
            path: Arc::clone(path),
            stroke,
        });
    }
}

fn apply_opacity(paint: &VectorPaint, opacity: f32) -> VectorPaint {
    let mut result = paint.clone();
    let opacity = opacity.clamp(0.0, 1.0);
    if (opacity - 1.0).abs() >= 1e-4 {
        result.map_colors(|argb| {
            let alpha = ((argb >> 24) as f32 * opacity).round() as u32;
            (alpha << 24) | (argb & 0x00ff_ffff)
        });
    }
    result
}

pub(super) fn inherit_style(
    parent: &StyleState,
    node: &XmlNode<'_>,
    defs: &BTreeMap<&str, Gradient>,
) -> Result<StyleState, EngineError> {
    let mut next = parent.clone();
    next.transform = Affine2::IDENTITY;
    if let Some(v) = node.attr("transform") {
        next.transform = parse_transform(v)?;
    }
    if let Some(v) = node.attr("opacity") {
        let op: f32 = v
            .trim()
            .parse()
            .map_err(|_| EngineError::Field("invalid SVG opacity".into()))?;
        next.opacity *= op.clamp(0.0, 1.0);
    }
    if let Some(v) = node.attr("fill") {
        next.fill = parse_paint(v, defs)?;
    }
    if let Some(v) = node.attr("fill-opacity") {
        next.fill_opacity = v
            .trim()
            .parse::<f32>()
            .map_err(|_| EngineError::Field("invalid SVG fill-opacity".into()))?
            .clamp(0.0, 1.0);
    }
    if let Some(v) = node.attr("fill-rule") {
        next.fill_rule = match v.trim() {
            "evenodd" => FillRule::EvenOdd,
            "nonzero" => FillRule::NonZero,
            _ => return Err(EngineError::Field("invalid SVG fill-rule".into())),
        };
    }
    if let Some(v) = node.attr("stroke") {
        next.stroke = parse_paint(v, defs)?;
    }
    if let Some(v) = node.attr("stroke-opacity") {
        next.stroke_opacity = v
            .trim()
            .parse::<f32>()
            .map_err(|_| EngineError::Field("invalid SVG stroke-opacity".into()))?
            .clamp(0.0, 1.0);
    }
    if let Some(v) = node.attr("stroke-width") {
        next.stroke_width = parse_length(v)? as f32;
    }
    if let Some(v) = node.attr("stroke-linecap") {
        next.stroke_cap = match v.trim() {
            "butt" => LineCap::Butt,
            "round" => LineCap::Round,
            "square" => LineCap::Square,
            _ => return Err(EngineError::Field("invalid stroke-linecap".into())),
        };
    }
    if let Some(v) = node.attr("stroke-linejoin") {
        next.stroke_join = match v.trim() {
            "miter" => LineJoin::Miter,
            "round" => LineJoin::Round,
            "bevel" => LineJoin::Bevel,
            _ => return Err(EngineError::Field("invalid stroke-linejoin".into())),
        };
    }
    if let Some(v) = node.attr("stroke-miterlimit") {
        next.stroke_miter = v
            .trim()
            .parse::<f32>()
            .map_err(|_| EngineError::Field("invalid stroke-miterlimit".into()))?
            .max(1.0);
    }
    if let Some(v) = node.attr("stroke-dasharray") {
        next.stroke_dash = if v.trim() == "none" {
            Vec::new()
        } else {
            parse_number_list(v)?
                .into_iter()
                .map(|n| n as f32)
                .collect()
        };
    }
    Ok(next)
}

fn parse_paint(
    value: &str,
    defs: &BTreeMap<&str, Gradient>,
) -> Result<Option<VectorPaint>, EngineError> {
    let trimmed = value.trim();
    if let Some(inner) = trimmed
        .strip_prefix("url(#")
        .and_then(|s| s.strip_suffix(')'))
    {
        let grad = defs
            .get(inner.trim())
            .ok_or_else(|| EngineError::Field(format!("unknown SVG gradient #{inner}")))?;
        return Ok(Some(VectorPaint::Gradient(grad.clone())));
    }
    parse_color(trimmed).map(|opt| opt.map(VectorPaint::Solid))
}

pub(super) fn parse_color(value: &str) -> Result<Option<u32>, EngineError> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        // Validate before expanding shorthand. Indexing a UTF-8 string by a
        // nibble offset can otherwise split a malformed color inside a character.
        if !hex.as_bytes().iter().all(u8::is_ascii_hexdigit) {
            return Err(EngineError::Field("invalid hex color".into()));
        }
        let packed = u32::from_str_radix(hex, 16)
            .map_err(|_| EngineError::Field("invalid hex color".into()))?;
        let rgba = match hex.len() {
            3 | 4 => {
                let channels = if hex.len() == 3 {
                    (packed << 4) | 0xf
                } else {
                    packed
                };
                [12, 8, 4, 0].into_iter().fold(0_u32, |color, shift| {
                    (color << 8) | (((channels >> shift) & 0xf) * 17)
                })
            }
            6 => (packed << 8) | 0xff,
            8 => packed,
            _ => return Err(EngineError::Field("invalid hex color length".into())),
        };
        return Ok(Some(rgba.rotate_right(8)));
    }
    let s = value.to_ascii_lowercase();
    if s == "none" {
        return Ok(None);
    }
    if s == "transparent" {
        return Ok(Some(0));
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let nums = parse_number_list(inner)?;
        if nums.len() != 3 {
            return Err(EngineError::Field("invalid rgb() color".into()));
        }
        let ch = |v: f64| v.round().clamp(0.0, 255.0) as u32;
        return Ok(Some(
            0xff00_0000 | (ch(nums[0]) << 16) | (ch(nums[1]) << 8) | ch(nums[2]),
        ));
    }
    if let Some(inner) = s.strip_prefix("rgba(").and_then(|x| x.strip_suffix(')')) {
        let nums = parse_number_list(inner)?;
        if nums.len() != 4 {
            return Err(EngineError::Field("invalid rgba() color".into()));
        }
        let ch = |v: f64| v.round().clamp(0.0, 255.0) as u32;
        let a = (nums[3].clamp(0.0, 1.0) * 255.0).round() as u32;
        return Ok(Some(
            (a << 24) | (ch(nums[0]) << 16) | (ch(nums[1]) << 8) | ch(nums[2]),
        ));
    }
    let named = match s.as_str() {
        "black" => 0xff00_0000,
        "white" => 0xffff_ffff,
        "red" => 0xffff_0000,
        "green" => 0xff00_8000,
        "lime" => 0xff00_ff00,
        "blue" => 0xff00_00ff,
        "yellow" => 0xffff_ff00,
        "cyan" | "aqua" => 0xff00_ffff,
        "magenta" | "fuchsia" => 0xffff_00ff,
        "gray" | "grey" => 0xff80_8080,
        "silver" => 0xffc0_c0c0,
        "orange" => 0xffff_a500,
        "purple" => 0xff80_0080,
        "pink" => 0xffff_c0cb,
        _ => return Err(EngineError::Field(format!("unknown SVG color: {value}"))),
    };
    Ok(Some(named))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_preserve_alpha_and_reject_non_ascii_digits() {
        for value in ["#aB7", "#aabb77"] {
            assert_eq!(parse_color(value).unwrap(), Some(0xffaa_bb77));
        }
        for value in ["#aB78", "#aabb7788"] {
            assert_eq!(parse_color(value).unwrap(), Some(0x88aa_bb77));
        }
        for value in ["#中", "#中a", "#+fff", "#f", "#ffeegg"] {
            assert!(parse_color(value).is_err());
        }
    }
}

//! Collect reusable gradient definitions before visiting visible shapes.
use super::{style::parse_color, values::parse_length, xml::XmlNode};
use forma_model::{EngineError, Gradient, GradientStop};
use std::collections::BTreeMap;

pub(super) fn collect_defs<'a>(
    node: &XmlNode<'a>,
    defs: &mut BTreeMap<&'a str, Gradient>,
) -> Result<(), EngineError> {
    match node.tag {
        "linearGradient" => {
            if let Some(id) = node.attr("id") {
                let x1 = node
                    .attr("x1")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let y1 = node
                    .attr("y1")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let x2 = node
                    .attr("x2")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(1.0) as f32;
                let y2 = node
                    .attr("y2")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let stops = parse_stops(node)?;
                defs.insert(id, Gradient::linear([x1, y1], [x2, y2], stops));
            }
        }
        "radialGradient" => {
            if let Some(id) = node.attr("id") {
                let cx = node
                    .attr("cx")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.5) as f32;
                let cy = node
                    .attr("cy")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.5) as f32;
                let r = node
                    .attr("r")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.5) as f32;
                let stops = parse_stops(node)?;
                defs.insert(id, Gradient::radial([cx, cy], r, stops));
            }
        }
        _ => {}
    }
    for child in &node.children {
        collect_defs(child, defs)?;
    }
    Ok(())
}

fn parse_stops(node: &XmlNode<'_>) -> Result<Vec<GradientStop>, EngineError> {
    let mut stops = Vec::new();
    for child in &node.children {
        if child.tag != "stop" {
            continue;
        }
        let offset = child
            .attr("offset")
            .map(parse_stop_offset)
            .transpose()?
            .unwrap_or(0.0);
        let color = child
            .attr("stop-color")
            .map(parse_color)
            .transpose()?
            .flatten()
            .unwrap_or(0xff00_0000);
        let op = child
            .attr("stop-opacity")
            .map(|s| s.trim().parse::<f32>())
            .transpose()
            .map_err(|_| EngineError::Field("invalid stop-opacity".into()))?
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let a = (((color >> 24) & 0xff) as f32 * op).round() as u32;
        stops.push(GradientStop::new(offset, (a << 24) | (color & 0x00ff_ffff)));
    }
    if stops.is_empty() {
        stops.push(GradientStop::rgb(0.0, 0));
    }
    Ok(stops)
}

fn parse_stop_offset(s: &str) -> Result<f32, EngineError> {
    let s = s.trim();
    if let Some(pct) = s.strip_suffix('%') {
        let v: f32 = pct
            .trim()
            .parse()
            .map_err(|_| EngineError::Field("invalid gradient stop %".into()))?;
        return Ok((v / 100.0).clamp(0.0, 1.0));
    }
    let v: f32 = s
        .parse()
        .map_err(|_| EngineError::Field("invalid gradient stop".into()))?;
    Ok(v.clamp(0.0, 1.0))
}

//! Parse SVG geometry and resolve graphic commands, keeping the XML tree local.
mod gradients;
mod path;
mod style;
mod values;
mod xml;

use forma_model::{
    Affine2, Corners, EngineError, Gradient, Path, Rect, VectorCommand, VectorGraphic,
};
use gradients::collect_defs;
pub use path::parse_path_data;
use std::{collections::BTreeMap, sync::Arc};
use style::{StyleState, inherit_style, push_shape};
use values::{parse_length, parse_number_list};
use xml::{XmlNode, parse_xml_nodes};

/// Parse an SVG document subset into a `VectorGraphic`.
///
/// Explicitly returns an error on unsupported SVG features (`<filter>`, `<mask>`, `<text>`,
/// `mix-blend-mode`).
///
/// # Errors
///
/// Reports malformed SVG, invalid geometry and unsupported drawing features.
pub fn parse_svg(input: &str) -> Result<VectorGraphic, EngineError> {
    let nodes = parse_xml_nodes(input)?;
    let svg = nodes
        .iter()
        .find(|n| n.tag == "svg")
        .ok_or_else(|| EngineError::Field("missing <svg> root element".into()))?;

    let view_box = if let Some(vb) = svg.attr("viewBox") {
        let nums = parse_number_list(vb)?;
        if nums.len() != 4 || nums[2] <= 0.0 || nums[3] <= 0.0 {
            return Err(EngineError::Field("invalid SVG viewBox".into()));
        }
        [
            nums[0] as f32,
            nums[1] as f32,
            nums[2] as f32,
            nums[3] as f32,
        ]
    } else {
        let w = svg
            .attr("width")
            .and_then(|s| parse_length(s).ok())
            .unwrap_or(100.0);
        let h = svg
            .attr("height")
            .and_then(|s| parse_length(s).ok())
            .unwrap_or(100.0);
        [0.0, 0.0, w as f32, h as f32]
    };

    let mut defs = BTreeMap::new();
    collect_defs(svg, &mut defs)?;

    let mut graphic =
        VectorGraphic::with_view_box(view_box[0], view_box[1], view_box[2], view_box[3]);
    let state = inherit_style(&StyleState::default(), svg, &defs)?;
    emit_children(svg, &state, &defs, &mut graphic.commands)?;
    if state.transform != Affine2::IDENTITY && !graphic.commands.is_empty() {
        graphic.commands = vec![VectorCommand::Transform {
            transform: state.transform,
            commands: graphic.commands,
        }];
    }
    Ok(graphic)
}

fn emit_children(
    parent: &XmlNode<'_>,
    parent_state: &StyleState,
    defs: &BTreeMap<&str, Gradient>,
    out: &mut Vec<VectorCommand>,
) -> Result<(), EngineError> {
    for child in &parent.children {
        match child.tag {
            "defs" | "title" | "desc" | "metadata" | "linearGradient" | "radialGradient" => {
                continue;
            }
            "filter" | "mask" | "text" | "tspan" | "image" | "use" => {
                return Err(EngineError::Unavailable(
                    "unsupported SVG element (filter/mask/text/image/use)",
                ));
            }
            _ => {}
        }
        if child.attr("filter").is_some_and(|v| v != "none")
            || child.attr("mask").is_some_and(|v| v != "none")
            || child.attr("mix-blend-mode").is_some_and(|v| v != "normal")
        {
            return Err(EngineError::Unavailable(
                "unsupported SVG filter, mask, or mix-blend-mode",
            ));
        }

        let state = inherit_style(parent_state, child, defs)?;
        let mut local_cmds = Vec::new();
        match child.tag {
            "g" | "svg" => {
                emit_children(child, &state, defs, &mut local_cmds)?;
            }
            "path" => {
                let d = child.attr("d").unwrap_or("");
                let path = Arc::new(parse_path_data(d)?);
                push_shape(&path, &state, &mut local_cmds);
            }
            "rect" => {
                let x = child
                    .attr("x")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0);
                let y = child
                    .attr("y")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0);
                let w = child
                    .attr("width")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0);
                let h = child
                    .attr("height")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0);
                let rx = child.attr("rx").and_then(|s| parse_length(s).ok());
                let ry = child.attr("ry").and_then(|s| parse_length(s).ok());
                let r = rx.or(ry).unwrap_or(0.0).max(0.0).round() as u16;
                if w > 0.0 && h > 0.0 {
                    let path = Arc::new(Path::rounded_rect(
                        Rect::new(
                            x.round() as i32,
                            y.round() as i32,
                            w.round() as i32,
                            h.round() as i32,
                        ),
                        Corners::uniform(r),
                    ));
                    push_shape(&path, &state, &mut local_cmds);
                }
            }
            "circle" => {
                let cx = child
                    .attr("cx")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let cy = child
                    .attr("cy")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let r = child
                    .attr("r")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                if r > 0.0 {
                    push_shape(&Arc::new(Path::circle(cx, cy, r)), &state, &mut local_cmds);
                }
            }
            "ellipse" => {
                let cx = child
                    .attr("cx")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let cy = child
                    .attr("cy")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let rx = child
                    .attr("rx")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let ry = child
                    .attr("ry")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                if rx > 0.0 && ry > 0.0 {
                    push_shape(
                        &Arc::new(Path::ellipse(cx, cy, rx, ry)),
                        &state,
                        &mut local_cmds,
                    );
                }
            }
            "line" => {
                let x1 = child
                    .attr("x1")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let y1 = child
                    .attr("y1")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let x2 = child
                    .attr("x2")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let y2 = child
                    .attr("y2")
                    .and_then(|s| parse_length(s).ok())
                    .unwrap_or(0.0) as f32;
                let mut b = Path::builder();
                b.move_to(x1, y1).line_to(x2, y2);
                push_shape(&Arc::new(b.build()), &state, &mut local_cmds);
            }
            "polyline" | "polygon" => {
                let nums = parse_number_list(child.attr("points").unwrap_or(""))?;
                if nums.len() >= 4 {
                    let mut b = Path::builder();
                    b.move_to(nums[0] as f32, nums[1] as f32);
                    for pair in nums[2..].as_chunks::<2>().0 {
                        b.line_to(pair[0] as f32, pair[1] as f32);
                    }
                    if child.tag == "polygon" {
                        b.close();
                    }
                    push_shape(&Arc::new(b.build()), &state, &mut local_cmds);
                }
            }
            _ => {
                return Err(EngineError::Unavailable("unsupported SVG element"));
            }
        }
        if !local_cmds.is_empty() {
            if state.transform == Affine2::IDENTITY {
                out.extend(local_cmds);
            } else {
                out.push(VectorCommand::Transform {
                    transform: state.transform,
                    commands: local_cmds,
                });
            }
        }
    }
    Ok(())
}

//! Decode SVG path commands, including implicit repetitions and relative points.
use super::values::take_number;
use forma_model::{EngineError, Path};

fn take_flag(s: &str) -> Result<(bool, &str), EngineError> {
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    match s.as_bytes().first() {
        Some(b'0') => Ok((false, &s[1..])),
        Some(b'1') => Ok((true, &s[1..])),
        _ => Err(EngineError::Field("expected SVG arc flag (0 or 1)".into())),
    }
}

/// Parse an SVG `d` path string into a `Path`.
///
/// # Errors
///
/// Reports malformed commands, coordinates or arc flags.
pub fn parse_path_data(d: &str) -> Result<Path, EngineError> {
    let mut b = Path::builder();
    let mut rest = d;
    let mut cmd: Option<char> = None;
    let mut cur = [0.0_f64; 2];
    let mut start = [0.0_f64; 2];
    let mut last_cubic_ctrl: Option<[f64; 2]> = None;
    let mut last_quad_ctrl: Option<[f64; 2]> = None;

    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if rest.is_empty() {
            break;
        }
        let first = rest.chars().next().unwrap_or('\0');
        let c = if first.is_ascii_alphabetic() {
            rest = &rest[1..];
            cmd = Some(first);
            first
        } else {
            let prev = cmd.ok_or_else(|| EngineError::Field("SVG path missing command".into()))?;
            match prev {
                'M' => 'L',
                'm' => 'l',
                other => other,
            }
        };
        let rel = c.is_ascii_lowercase();
        let abs_pt = |x: f64, y: f64, cur: [f64; 2]| -> [f64; 2] {
            if rel {
                [cur[0] + x, cur[1] + y]
            } else {
                [x, y]
            }
        };
        match c {
            'M' | 'm' => {
                let (x, r) = take_number(rest)?;
                let (y, r) = take_number(r)?;
                rest = r;
                cur = abs_pt(x, y, cur);
                start = cur;
                b.move_to(cur[0] as f32, cur[1] as f32);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            'L' | 'l' => {
                let (x, r) = take_number(rest)?;
                let (y, r) = take_number(r)?;
                rest = r;
                cur = abs_pt(x, y, cur);
                b.line_to(cur[0] as f32, cur[1] as f32);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            'H' | 'h' => {
                let (x, r) = take_number(rest)?;
                rest = r;
                cur[0] = if rel { cur[0] + x } else { x };
                b.line_to(cur[0] as f32, cur[1] as f32);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            'V' | 'v' => {
                let (y, r) = take_number(rest)?;
                rest = r;
                cur[1] = if rel { cur[1] + y } else { y };
                b.line_to(cur[0] as f32, cur[1] as f32);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            'Q' | 'q' => {
                let (cx, r) = take_number(rest)?;
                let (cy, r) = take_number(r)?;
                let (x, r) = take_number(r)?;
                let (y, r) = take_number(r)?;
                rest = r;
                let cp = abs_pt(cx, cy, cur);
                cur = abs_pt(x, y, cur);
                b.quad_to(cp[0] as f32, cp[1] as f32, cur[0] as f32, cur[1] as f32);
                last_quad_ctrl = Some(cp);
                last_cubic_ctrl = None;
            }
            'T' | 't' => {
                let (x, r) = take_number(rest)?;
                let (y, r) = take_number(r)?;
                rest = r;
                let cp = match last_quad_ctrl {
                    Some(prev) => [2.0 * cur[0] - prev[0], 2.0 * cur[1] - prev[1]],
                    None => cur,
                };
                cur = abs_pt(x, y, cur);
                b.quad_to(cp[0] as f32, cp[1] as f32, cur[0] as f32, cur[1] as f32);
                last_quad_ctrl = Some(cp);
                last_cubic_ctrl = None;
            }
            'C' | 'c' => {
                let (x1, r) = take_number(rest)?;
                let (y1, r) = take_number(r)?;
                let (x2, r) = take_number(r)?;
                let (y2, r) = take_number(r)?;
                let (x, r) = take_number(r)?;
                let (y, r) = take_number(r)?;
                rest = r;
                let c1 = abs_pt(x1, y1, cur);
                let c2 = abs_pt(x2, y2, cur);
                cur = abs_pt(x, y, cur);
                b.cubic_to(
                    c1[0] as f32,
                    c1[1] as f32,
                    c2[0] as f32,
                    c2[1] as f32,
                    cur[0] as f32,
                    cur[1] as f32,
                );
                last_cubic_ctrl = Some(c2);
                last_quad_ctrl = None;
            }
            'S' | 's' => {
                let (x2, r) = take_number(rest)?;
                let (y2, r) = take_number(r)?;
                let (x, r) = take_number(r)?;
                let (y, r) = take_number(r)?;
                rest = r;
                let c1 = match last_cubic_ctrl {
                    Some(prev) => [2.0 * cur[0] - prev[0], 2.0 * cur[1] - prev[1]],
                    None => cur,
                };
                let c2 = abs_pt(x2, y2, cur);
                cur = abs_pt(x, y, cur);
                b.cubic_to(
                    c1[0] as f32,
                    c1[1] as f32,
                    c2[0] as f32,
                    c2[1] as f32,
                    cur[0] as f32,
                    cur[1] as f32,
                );
                last_cubic_ctrl = Some(c2);
                last_quad_ctrl = None;
            }
            'A' | 'a' => {
                let (rx, r) = take_number(rest)?;
                let (ry, r) = take_number(r)?;
                let (rot, r) = take_number(r)?;
                let (large, r) = take_flag(r)?;
                let (sweep, r) = take_flag(r)?;
                let (x, r) = take_number(r)?;
                let (y, r) = take_number(r)?;
                rest = r;
                cur = abs_pt(x, y, cur);
                b.arc_to(
                    rx as f32,
                    ry as f32,
                    rot as f32,
                    large,
                    sweep,
                    cur[0] as f32,
                    cur[1] as f32,
                );
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            'Z' | 'z' => {
                // Close has no operands and cannot be implicitly repeated.
                cmd = None;
                cur = start;
                b.close();
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            other => {
                return Err(EngineError::Field(format!(
                    "unknown SVG path command: {other}"
                )));
            }
        }
    }
    Ok(b.build())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_commands_with_operands_can_repeat_implicitly() {
        for close in ['z', 'Z'] {
            let path = format!("M0 0 4 0 4 4{close}");
            assert!(parse_path_data(&format!("{path} 1 1")).is_err());
            assert!(parse_path_data(&format!("{path} M2 2 3 3")).is_ok());
        }
    }
}

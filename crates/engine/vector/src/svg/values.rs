//! Numeric tokens, lengths and transform lists used by SVG attributes.
use forma_model::{Affine2, EngineError};

pub(super) fn parse_length(s: &str) -> Result<f64, EngineError> {
    let s = s.trim();
    let s = s.strip_suffix("px").unwrap_or(s).trim();
    s.parse::<f64>()
        .map_err(|_| EngineError::Field(format!("invalid SVG length: {s}")))
}

pub(super) fn parse_number_list(s: &str) -> Result<Vec<f64>, EngineError> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if rest.is_empty() {
            break;
        }
        let (num, tail) = take_number(rest)?;
        out.push(num);
        rest = tail;
    }
    Ok(out)
}

pub(super) fn take_number(s: &str) -> Result<(f64, &str), EngineError> {
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    let bytes = s.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut seen_dot = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            i += 1;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
            i += 1;
        } else if (b == b'e' || b == b'E') && i > 0 {
            i += 1;
            if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                i += 1;
            }
        } else {
            break;
        }
    }
    if i == 0 {
        return Err(EngineError::Field(format!("expected number in SVG: {s}")));
    }
    let val: f64 = s[..i]
        .parse()
        .map_err(|_| EngineError::Field(format!("invalid number in SVG: {}", &s[..i])))?;
    Ok((val, &s[i..]))
}

pub(super) fn parse_transform(s: &str) -> Result<Affine2, EngineError> {
    let mut result = Affine2::IDENTITY;
    let mut rest = s.trim();
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if rest.is_empty() {
            break;
        }
        let Some(open) = rest.find('(') else {
            return Err(EngineError::Field("invalid SVG transform".into()));
        };
        let name = rest[..open].trim();
        let Some(close) = rest[open + 1..].find(')') else {
            return Err(EngineError::Field("unclosed SVG transform".into()));
        };
        let args = parse_number_list(&rest[open + 1..open + 1 + close])?;
        let mat = match name {
            "translate" => {
                let tx = *args
                    .first()
                    .ok_or_else(|| EngineError::Field("translate args".into()))?;
                let ty = args.get(1).copied().unwrap_or(0.0);
                Affine2::try_from([1.0, 0.0, 0.0, 1.0, tx, ty])?
            }
            "scale" => {
                let sx = *args
                    .first()
                    .ok_or_else(|| EngineError::Field("scale args".into()))?;
                let sy = args.get(1).copied().unwrap_or(sx);
                Affine2::scale(sx, sy)?
            }
            "rotate" => {
                let deg = *args
                    .first()
                    .ok_or_else(|| EngineError::Field("rotate args".into()))?;
                let rot = Affine2::rotation(deg.to_radians())?;
                if args.len() >= 3 {
                    let cx = args[1];
                    let cy = args[2];
                    Affine2::try_from([1.0, 0.0, 0.0, 1.0, -cx, -cy])?
                        .then(rot)?
                        .then(Affine2::try_from([1.0, 0.0, 0.0, 1.0, cx, cy])?)?
                } else {
                    rot
                }
            }
            "matrix" if args.len() == 6 => {
                Affine2::try_from([args[0], args[1], args[2], args[3], args[4], args[5]])?
            }
            "skewX" if args.len() == 1 => {
                Affine2::try_from([1.0, 0.0, args[0].to_radians().tan(), 1.0, 0.0, 0.0])?
            }
            "skewY" if args.len() == 1 => {
                Affine2::try_from([1.0, args[0].to_radians().tan(), 0.0, 1.0, 0.0, 0.0])?
            }
            _ => return Err(EngineError::Field(format!("unsupported transform: {name}"))),
        };
        result = mat.then(result)?;
        rest = &rest[open + 1 + close + 1..];
    }
    Ok(result)
}

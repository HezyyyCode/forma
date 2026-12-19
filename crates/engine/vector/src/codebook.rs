use std::fmt::Write;

/// Number of angles (7-bit) and signed offsets (6-bit) in the half-plane codebook.
pub const ANGLE_COUNT: u16 = 128;
/// Number of discrete signed offsets per normal direction.
pub const OFFSET_COUNT: u16 = 64;
/// Total number of angle and offset combinations.
pub const TEMPLATE_COUNT: usize = (ANGLE_COUNT as usize) * (OFFSET_COUNT as usize);
/// Alpha bytes represented by the four carrier opacity levels.
pub const OPACITY_LEVELS: [u8; 4] = [64, 128, 192, 255];

/// Shared codebook texture dimensions (`128 × 64 = 8,192` 1×1 carrier texels).
pub const CODEBOOK_WIDTH: u16 = 128;
/// Number of rows in a codebook texture.
pub const CODEBOOK_HEIGHT: u16 = 64;

/// UV inset in texel units applied by Minecraft bitmap font quads.
pub const CARRIER_UV_INSET: f32 = 0.01;

/// Half-plane offset range around the normalized cell center `(0.5, 0.5)`.
const OFFSET_SPAN: f32 = 1.6;

/// Disjoint contiguous BMP codepoint start for each of the 4 quantized opacity levels.
pub const OPACITY_RANGES: [u32; 4] = [0x1000, 0xAC00, 0x6E00, 0x4E00];

/// Normalized half-plane edge inside `[0, 1]^2` (`dot(p - 0.5, normal) <= offset`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HalfPlane {
    /// Horizontal component of the unit normal.
    pub nx: f32,
    /// Vertical component of the unit normal.
    pub ny: f32,
    /// Signed displacement from the normalized cell center.
    pub offset: f32,
}

impl HalfPlane {
    /// Evaluate signed distance. Points inside the half-plane have nonpositive values.
    #[inline]
    pub fn eval(self, [px, py]: [f32; 2]) -> f32 {
        (px - 0.5) * self.nx + (py - 0.5) * self.ny - self.offset
    }
}

/// Recover the normal and displacement encoded by a template index.
pub fn decode_template(template: u16) -> HalfPlane {
    let angle_idx = (template >> 6) & (ANGLE_COUNT - 1);
    let offset_idx = template & (OFFSET_COUNT - 1);
    let theta = f32::from(angle_idx) * (std::f32::consts::TAU / f32::from(ANGLE_COUNT));
    let (ny, nx) = theta.sin_cos();
    let offset = (f32::from(offset_idx) / f32::from(OFFSET_COUNT - 1) - 0.5) * OFFSET_SPAN;
    HalfPlane { nx, ny, offset }
}

/// Quantize a half-plane (`nx*px + ny*py + c <= 0`, unit normal `(nx, ny)`) into `[0, 1]^2` template index.
pub fn quantize_half_plane(nx: f64, ny: f64, c: f64) -> u16 {
    let angle = ny.atan2(nx).rem_euclid(std::f64::consts::TAU);
    let angle_idx = ((angle / std::f64::consts::TAU * f64::from(ANGLE_COUNT)).round() as u16)
        & (ANGLE_COUNT - 1);
    let theta = f64::from(angle_idx) * (std::f64::consts::TAU / f64::from(ANGLE_COUNT));
    let (sy, cx) = theta.sin_cos();
    // Evaluate distance at cell center (0.5, 0.5) using aligned normal.
    let dot_align = nx * cx + ny * sy;
    let center_sd = if dot_align >= 0.0 {
        0.5 * nx + 0.5 * ny + c
    } else {
        -(0.5 * nx + 0.5 * ny + c)
    };
    let d = -center_sd;
    let norm = (d / f64::from(OFFSET_SPAN) + 0.5).clamp(0.0, 1.0);
    let offset_idx = (norm * f64::from(OFFSET_COUNT - 1)).round() as u16;
    (angle_idx << 6) | (offset_idx & (OFFSET_COUNT - 1))
}

/// Select a two-bit opacity index for an alpha byte.
#[inline]
pub fn quantize_opacity(alpha: u8) -> u8 {
    match alpha {
        0..=95 => 0,
        96..=159 => 1,
        160..=223 => 2,
        _ => 3,
    }
}

/// Recover an alpha byte from the low two bits of the level.
#[inline]
pub fn opacity_from_level(level: u8) -> u8 {
    OPACITY_LEVELS[usize::from(level & 3)]
}

/// Evaluate a template at normalized cell coordinates.
#[inline]
pub fn eval_half_plane(template: u16, p: [f32; 2]) -> f32 {
    decode_template(template).eval(p)
}

/// Compute the nine-bit carrier checksum for a 15-bit payload.
#[inline]
pub const fn checksum(payload15: u32) -> u32 {
    ((payload15.wrapping_mul(0x9e37_79b1) >> 23) ^ 0x155) & 0x1ff
}

/// Encode `(template, opacity_level)` into a straight-alpha RGBA carrier texel (`alpha == 1`).
pub const fn encode_texel(template: u16, opacity_level: u8) -> [u8; 4] {
    let payload = ((opacity_level as u32 & 3) << 13) | (template as u32 & 0x1fff);
    let sig = checksum(payload);
    let packed = (sig << 15) | payload;
    [
        ((packed >> 16) & 0xff) as u8,
        ((packed >> 8) & 0xff) as u8,
        (packed & 0xff) as u8,
        1,
    ]
}

/// Decode a straight-alpha RGBA texel, returning `(template, opacity_level)` if valid carrier.
pub const fn decode_texel(rgba: [u8; 4]) -> Option<(u16, u8)> {
    if rgba[3] != 1 {
        return None;
    }
    let packed = ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | (rgba[2] as u32);
    let payload = packed & 0x7fff;
    let sig = (packed >> 15) & 0x1ff;
    if sig != checksum(payload) {
        return None;
    }
    let template = (payload & 0x1fff) as u16;
    let opacity_level = ((payload >> 13) & 3) as u8;
    Some((template, opacity_level))
}

/// Encode `(template, opacity_level)` into its BMP carrier character.
pub fn encode_char(template: u16, opacity_level: u8) -> char {
    let base = OPACITY_RANGES[usize::from(opacity_level & 3)];
    char::from_u32(base + u32::from(template & 0x1fff)).unwrap_or('\u{4e00}')
}

/// Decode a BMP carrier character back to `(template, opacity_level)`.
pub fn decode_char(code: char) -> Option<(u16, u8)> {
    let val = u32::from(code);
    for (level, &base) in OPACITY_RANGES.iter().enumerate() {
        if (base..base + TEMPLATE_COUNT as u32).contains(&val) {
            return Some(((val - base) as u16, level as u8));
        }
    }
    None
}

/// Build the `128 × 64` RGBA codebook texture for a given `opacity_level` (`0..4`).
pub fn build_codebook_rgba(opacity_level: u8) -> (u16, u16, Vec<u8>) {
    let mut data = Vec::with_capacity(TEMPLATE_COUNT * 4);
    for template in 0..TEMPLATE_COUNT {
        data.extend_from_slice(&encode_texel(template as u16, opacity_level));
    }
    (CODEBOOK_WIDTH, CODEBOOK_HEIGHT, data)
}

/// Build the 64-row `"chars"` string array for a bitmap font provider at `opacity_level`.
pub fn provider_char_rows(opacity_level: u8) -> Vec<String> {
    let w = usize::from(CODEBOOK_WIDTH);
    let h = usize::from(CODEBOOK_HEIGHT);
    let mut rows = Vec::with_capacity(h);
    for row in 0..h {
        let mut s = String::with_capacity(w * 3);
        for col in 0..w {
            s.push(encode_char((row * w + col) as u16, opacity_level));
        }
        rows.push(s);
    }
    rows
}

/// Generate GLSL helper functions for `canvas.glsl` from the single-source-of-truth constants.
pub fn generate_glsl() -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "const float formaCarrierInset = {CARRIER_UV_INSET:.6};"
    );
    let _ = writeln!(
        out,
        "const float formaCarrierW = {CODEBOOK_WIDTH}.0;\nconst float formaCarrierH = {CODEBOOK_HEIGHT}.0;"
    );
    let _ = writeln!(
        out,
        "const float formaCarrierOpacity[4] = float[4]({:.6}, {:.6}, {:.6}, 1.0);",
        f32::from(OPACITY_LEVELS[0]) / 255.0,
        f32::from(OPACITY_LEVELS[1]) / 255.0,
        f32::from(OPACITY_LEVELS[2]) / 255.0,
    );
    let _ = writeln!(
        out,
        "const float formaCarrierOffsetSpan = {OFFSET_SPAN:.6};\nconst float formaCarrierTau = {:.8};",
        std::f64::consts::TAU
    );
    out.push_str(
        "bool formaIsCarrier(vec4 tex, out int tmpl, out float op) {\n\
    int a = int(round(tex.a * 255.0));\n\
    if (a != 1) { tmpl = 0; op = 1.0; return false; }\n\
    uint r = uint(round(tex.r * 255.0));\n\
    uint g = uint(round(tex.g * 255.0));\n\
    uint b = uint(round(tex.b * 255.0));\n\
    uint packed = (r << 16u) | (g << 8u) | b;\n\
    uint payload = packed & 0x7FFFu;\n\
    uint sig = (packed >> 15u) & 0x1FFu;\n\
    uint expected = ((payload * 0x9E3779B1u) >> 23u ^ 0x155u) & 0x1FFu;\n\
    if (sig != expected) { tmpl = 0; op = 1.0; return false; }\n\
    tmpl = int(payload & 0x1FFFu);\n\
    op = formaCarrierOpacity[int((payload >> 13u) & 3u)];\n\
    return true;\n\
}\n\
vec2 formaCarrierLocal(vec2 uv) {\n\
    vec2 cell = fract(uv * vec2(formaCarrierW, formaCarrierH));\n\
    return clamp((cell - formaCarrierInset) / (1.0 - 2.0 * formaCarrierInset), 0.0, 1.0);\n\
}\n\
float formaHalfPlane(int tmpl, vec2 p) {\n\
    float angleIdx = float((tmpl >> 6) & 127);\n\
    float offsetIdx = float(tmpl & 63);\n\
    float theta = angleIdx * (formaCarrierTau / 128.0);\n\
    float d = (offsetIdx / 63.0 - 0.5) * formaCarrierOffsetSpan;\n\
    vec2 n = vec2(cos(theta), sin(theta));\n\
    return dot(p - vec2(0.5), n) - d;\n\
}\n",
    );
    out
}

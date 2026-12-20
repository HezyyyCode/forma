use forma_model::{CANVAS_HEIGHT, CANVAS_WIDTH, EngineError, Rect};
use serde::{Deserialize, Serialize};

const SPACE_START: u32 = 0xe000;
const SIGN: u32 = 125;
/// Spacing character advancing the HUD cursor by 4,096 units.
pub const HUD_FORWARD: char = '\u{e041}';
/// Spacing character moving the HUD cursor back by 4,096 units.
pub const HUD_BACK: char = '\u{e0be}';
/// Bitmap character used for the HUD overlay.
pub const HUD_OVERLAY: char = '\u{e0fa}';
/// Distance between adjacent encoded HUD rows.
pub const STRIDE: i32 = 2048;
/// Vertical rows per HUD anchor bank.
pub const BANK_ROWS: i32 = 800;
/// Keep positive banks away from unencoded vanilla text.
pub const BANK_GAP: i32 = 32;
/// The sole remaining positive bank below 2^23. Even a half-pixel
/// advance is representable throughout a fading page.
pub const PAGE_OFFSET: i32 = (5 * BANK_ROWS + BANK_GAP) * STRIDE;
/// Interior opacity samples. The two pages always sum to full opacity.
pub const PAGE_LEVELS: u8 = 8;

/// Store opacity in the least significant bit of each RGB channel. The
/// shader reconstructs the same seven-bit tint at every step of the fade.
pub fn page_tint(rgb: u32, level: u8) -> u32 {
    let bits = u32::from(level.clamp(1, PAGE_LEVELS) - 1);
    (rgb & 0xfefefe) | ((bits & 4) << 14) | ((bits & 2) << 7) | (bits & 1)
}

/// Horizontal bias applied by [`encode`].
pub const ORIGIN_X: i32 = 512;
/// Vertical bias applied by [`encode`].
pub const ORIGIN_Y: i32 = 264;
pub(crate) const TAG: i16 = 1034;
pub(crate) const BAND: i16 = 512;

/// Clipping and appearance shared by HUD glyphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    /// Screen mapping for this run.
    pub fit: forma_model::ViewportFit,
    /// Expand a two-pixel solid carrier to canvas size.
    pub canvas_fill: bool,
    /// Rectangle restricting visible fragments.
    pub clip: Rect,
    /// Client-side alpha modulation.
    #[serde(default)]
    pub effect: forma_model::Effect,
    /// Opacity multiplier from 0 to 255.
    pub opacity: u8,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            fit: Default::default(),
            canvas_fill: false,
            clip: Rect::new(0, 0, CANVAS_WIDTH.into(), CANVAS_HEIGHT.into()),
            effect: forma_model::Effect::NONE,
            opacity: 255,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
/// Presentation modes with vector carrier fonts in the pack.
#[serde(deny_unknown_fields)]
pub struct VectorSupport {
    /// Enable carriers for canvases and overlays.
    pub hud: bool,
    /// Enable carriers for world panels.
    pub world: bool,
    /// Enable carriers for native dialogs.
    pub dialog: bool,
}

impl VectorSupport {
    /// Request carriers for all supported presentation modes.
    pub const fn all() -> Self {
        Self {
            hud: true,
            world: true,
            dialog: true,
        }
    }

    /// Whether any mode requires vector carriers.
    pub const fn any(self) -> bool {
        self.hud || self.world || self.dialog
    }
}

/// Coordinate convention used to position a vector carrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CarrierSurface {
    /// Encoded two-dimensional HUD cursor.
    Hud,
    /// Line-based positioning for dialogs and world panels.
    Flat,
}

/// Font selecting a vector tile size and placement variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CarrierFont {
    /// Positioning convention used by this font.
    pub surface: CarrierSurface,
    /// Tile side length in logical pixels.
    pub size: u8,
    /// Placement variant within the font family.
    pub variant: u8,
}

impl CarrierFont {
    /// Return the namespaced resource pack identifier for this font.
    pub fn font_id(self) -> String {
        self.to_string()
    }

    // Repeated in every vector run. Keep the wire name short and share it
    // with the resource pack writer so both always use the same provider.
    pub(crate) fn path(self) -> impl std::fmt::Display {
        let prefix = match self.surface {
            CarrierSurface::Hud => "vh",
            CarrierSurface::Flat => "vf",
        };
        std::fmt::from_fn(move |f| write!(f, "{prefix}{}/{}", self.size, self.variant))
    }
}

impl std::fmt::Display for CarrierFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "forma:{}", self.path())
    }
}

/// Compute a flat carrier ascent that fits within the tile height.
pub const fn flat_carrier_ascent(size: u8, variant: u8) -> i32 {
    let raw = 7 - variant as i32;
    if raw <= size as i32 { raw } else { raw - 10 }
}

/// Find the line and ascent variant for a top coordinate, if representable.
pub const fn flat_carrier_slot(top: i32, size: u8, stride: u16) -> Option<(i32, u8)> {
    if top < 0 || stride == 0 {
        return None;
    }
    let s = stride as i32;
    let direct_v = (top % s) as u8;
    if 7 - direct_v as i32 <= size as i32 {
        return Some((top / s, direct_v));
    }
    if top >= 10 {
        let shifted = top - 10;
        let shifted_v = (shifted % s) as u8;
        if 7 - shifted_v as i32 > size as i32 {
            return Some((shifted / s, shifted_v));
        }
    }
    None
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
/// Font provider selected for one run of glyphs.
pub enum RunFont {
    /// Default Forma bitmap and spacing font.
    #[default]
    Ui,
    /// HUD glyphs with encoded positioning.
    Hud,
    /// Minecraft's native text providers.
    Native,
    /// Minecraft's uniform font provider.
    Uniform,
    /// Vector edge tiles with the supplied placement convention.
    Carrier(CarrierFont),
}

impl RunFont {
    /// Whether this is the default [`Self::Ui`] font.
    pub fn is_default(&self) -> bool {
        *self == Self::Ui
    }

    /// Return the namespaced font identifier used by the client.
    pub fn font_id(self) -> String {
        self.to_string()
    }
}

impl std::fmt::Display for RunFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Ui => "forma:ui",
            Self::Hud => "forma:hud",
            Self::Native => "forma:native",
            Self::Uniform => "forma:uniform",
            Self::Carrier(carrier) => return carrier.fmt(f),
        })
    }
}

impl Material {
    pub(crate) fn validate(self) -> Result<(), EngineError> {
        if self.clip.intersect(Self::default().clip) != Some(self.clip) {
            return Err(EngineError::Layout("invalid HUD viewport".into()));
        }
        Ok(())
    }
}

/// Compact reference to an indexed HUD material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "usize", into = "usize")]
pub struct MaterialId(u8);
impl From<MaterialId> for usize {
    fn from(id: MaterialId) -> Self {
        id.index()
    }
}

impl TryFrom<usize> for MaterialId {
    type Error = EngineError;

    fn try_from(index: usize) -> Result<Self, EngineError> {
        let limit = ((i16::MAX - TAG) / BAND) as usize + 1;
        if index >= limit {
            return Err(EngineError::Budget {
                kind: "HUD materials",
                actual: index.saturating_add(1),
                limit,
            });
        }
        Ok(Self(index as u8))
    }
}

impl MaterialId {
    pub(crate) fn index(self) -> usize {
        usize::from(self.0)
    }

    /// Return the numeric ID stored in encoded placement data.
    pub const fn raw(self) -> u8 {
        self.0
    }
}

/// How a bitmap glyph is positioned by the client font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "PlacementCode", into = "PlacementCode")]
pub enum GlyphPlacement {
    /// Top offset used to derive a flat font ascent.
    Flat(u16),
    /// Material selected by the HUD glyph's encoded ascent.
    Hud(MaterialId),
}

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct PlacementCode(i32);

impl From<GlyphPlacement> for PlacementCode {
    fn from(placement: GlyphPlacement) -> Self {
        match placement {
            GlyphPlacement::Flat(top) => Self(i32::from(top)),
            GlyphPlacement::Hud(id) => Self(-1 - i32::from(id.0)),
        }
    }
}

impl TryFrom<PlacementCode> for GlyphPlacement {
    type Error = EngineError;

    fn try_from(PlacementCode(value): PlacementCode) -> Result<Self, EngineError> {
        if value < 0 {
            return MaterialId::try_from((-1 - value) as usize).map(Self::Hud);
        }
        u16::try_from(value)
            .map(Self::Flat)
            .map_err(|_| EngineError::Layout("invalid flat glyph position".into()))
    }
}

impl GlyphPlacement {
    pub(crate) fn ascent(self) -> i32 {
        7 - match self {
            Self::Flat(top) => i32::from(top),
            Self::Hud(id) => i32::from(TAG + i16::from(id.0) * BAND),
        }
    }
}

/// Map a HUD origin to a signed horizontal pen position.
///
/// # Errors
///
/// Rejects coordinates outside the canvas and its 255-pixel overhang allowance.
pub fn encode(left: i32, top: i32) -> Result<i32, EngineError> {
    if !(-255..i32::from(CANVAS_WIDTH)).contains(&left)
        || !(-255..i32::from(CANVAS_HEIGHT)).contains(&top)
    {
        return Err(EngineError::Layout("HUD glyph outside canvas".into()));
    }
    Ok(left + ORIGIN_X - (top + ORIGIN_Y) * STRIDE)
}

/// Recover the logical HUD origin from an encoded pen position.
pub fn decode(pen: i32) -> (i32, i32) {
    (
        pen.rem_euclid(STRIDE) - ORIGIN_X,
        -pen.div_euclid(STRIDE) - ORIGIN_Y,
    )
}

/// Positive fractional steps for aligning the pen after native runs.
pub const FRACTIONS: [char; 5] = ['\u{e0fb}', '\u{e0fc}', '\u{e0fd}', '\u{e0fe}', '\u{e0ff}'];
/// Subpixel positioning command in 1/65536 pixel units.
pub fn fraction(code: char) -> Option<u16> {
    let shift = u32::from(code).wrapping_sub(0xe0fb);
    (shift < 5).then(|| 32768 >> shift)
}

// Corrections use the UI font exclusively. A literal character with the
// same code point in a third-party native font remains ordinary text.
const CORRECTION_ZERO: i32 = 0x104000;
/// Encode a measured spacing correction of up to a quarter pixel.
pub fn correction_code(delta: i32) -> Option<char> {
    if !(-16384..=16384).contains(&delta) || delta == 0 {
        return None;
    }
    char::from_u32((CORRECTION_ZERO + delta) as u32)
}
/// Recover a correction in 1/65536 pixel units from the UI font.
pub fn correction_units(code: char) -> Option<i32> {
    let delta = code as i32 - CORRECTION_ZERO;
    ((-16384..=16384).contains(&delta) && delta != 0).then_some(delta)
}
/// Look up the signed advance of a spacing character.
pub fn advance(code: char) -> Option<i32> {
    let index = u32::from(code).checked_sub(SPACE_START)?;
    if index >= 2 * SIGN {
        return None;
    }
    let digit = index % SIGN;
    let magnitude = ((digit % 31 + 1) << (5 * (digit / 31))) as i32;
    Some(if index < SIGN { magnitude } else { -magnitude })
}

/// Iterate every reserved spacing character and its signed advance.
pub fn spaces() -> impl DoubleEndedIterator<Item = (char, i32)> {
    (SPACE_START..SPACE_START + 2 * SIGN).filter_map(|index| {
        let code = char::from_u32(index)?;
        Some((code, advance(code)?))
    })
}

/// Decompose a signed movement into spacing characters and their advances.
pub fn spacing(delta: i32) -> impl Iterator<Item = (char, i32)> {
    let mut remaining = delta.unsigned_abs();
    std::iter::from_fn(move || {
        if remaining == 0 {
            return None;
        }
        let place = (remaining.ilog2() / 5).min(4);
        let digit = if place == 4 {
            1
        } else {
            remaining >> (5 * place)
        };
        let amount = digit << (5 * place);
        remaining -= amount;
        let index = place * 31 + digit - 1 + if delta < 0 { SIGN } else { 0 };
        Some((
            char::from_u32(SPACE_START + index)?,
            delta.signum() * amount as i32,
        ))
    })
}

#[test]
fn signed_moves_round_trip_including_partially_visible_tiles() {
    assert_eq!(advance(HUD_FORWARD), Some(4096));
    assert_eq!(advance(HUD_BACK), Some(-4096));
    let mut pen = 0;
    for top in -255..540 {
        for left in [-255, 0, 1, 959] {
            let next = encode(left, top).unwrap();
            for (code, amount) in spacing(next - pen) {
                assert_eq!(advance(code), Some(amount));
                pen += amount;
            }
            assert_eq!(decode(pen), (left, top));
            assert_eq!(decode(pen + 256), (left + 256, top));
        }
    }
}

/// Dedicated HUD animation font range, separate from spacing and corrections.
pub const VALUE_START: u32 = 0x109000;
/// Maximum number of packed visual geometries.
pub const VALUE_LIMIT: usize = 128;
/// Y tag above all ordinary HUD material bands.
pub const VALUE_TAG: i32 = 34_000;
/// Encode a time segment in 19 pen bits and two normalized endpoints in RGB.
/// Two-pixel corners tolerate subpixel error when the projection is inverted.
pub fn value_segment(tick: u16, ticks: u8, from: f64, to: f64) -> Option<(i32, u32)> {
    if tick >= 24000 || !(1..=16).contains(&ticks) || !from.is_finite() || !to.is_finite() {
        return None;
    }
    let data = i32::from(tick) * 16 + i32::from(ticks) - 1;
    let pen = -(9 + data / 512) * STRIDE + (data % 512) * 4;
    let quantize = |v: f64| (v.clamp(0., 1.) * 4095.).round() as u32;
    Some((pen, (quantize(from) << 12) | quantize(to)))
}

#[test]
fn segments_preserve_corners_across_all_viewport_banks() {
    for bank in -4..=4 {
        let shift = (bank * BANK_ROWS + if bank > 0 { BANK_GAP } else { 0 }) * STRIDE;
        for tick in 0..24000 {
            for ticks in [1, 16] {
                let (x, bits) = value_segment(tick, ticks, 0., 1.).unwrap();
                assert_eq!(bits, 4095);
                for corner in [0, 1] {
                    let unit = 2.0_f32 / [853., 960., 1280., 1920., 2560.][tick as usize % 5];
                    let clip = (x + shift + corner * 2) as f32 * 4. * unit;
                    let p = (clip / unit * 0.125).round() as i32 * 2;
                    assert!(p.abs() > 8192);
                    assert_eq!(p.rem_euclid(4), corner * 2);
                    let p = p - shift;
                    assert_eq!(
                        (-p.div_euclid(STRIDE) - 9) * 512 + p.rem_euclid(STRIDE) / 4,
                        i32::from(tick) * 16 + i32::from(ticks) - 1
                    );
                }
            }
        }
    }
}

#[test]
fn fading_pages_preserve_adjacent_bitmap_columns_at_gui_scale() {
    // Title vertices are scaled by four and translated to the GUI center
    // before reaching the shader. Include centers on either side of a tie.
    for width in [427, 640, 853, 854, 960, 1280, 1366, 1920, 2560, 3440, 3840] {
        let unit = 2.0_f32 / width as f32;
        let origin = (unit.recip() + 0.001).floor();
        for y in [-255, 0, 270, 539] {
            for x in -255..i32::from(CANVAS_WIDTH) {
                let pen = PAGE_OFFSET + encode(x, y).unwrap();
                assert!(pen < (1 << 23));
                let view_x = (pen as f32 * 4.0) + (width / 2) as f32;
                let recovered = ((view_x - origin) * 0.25).round() as i32;
                assert_eq!(recovered, pen, "width {width}, x {x}, y {y}");
                let row = recovered.div_euclid(STRIDE);
                let bank = -(BANK_GAP - row - 9).div_euclid(BANK_ROWS);
                assert_eq!(bank, 5);
                assert_eq!(decode(recovered - PAGE_OFFSET), (x, y));
            }
        }
    }
}

#[test]
fn page_opacity_never_changes_the_reconstructed_tint() {
    for channel in 0..=255_u32 {
        let rgb = channel * 0x010101;
        for level in 1..=PAGE_LEVELS {
            let tint = page_tint(rgb, level);
            let [_, r, g, b] = tint.to_be_bytes();
            assert_eq!(1 + 4 * (r & 1) + 2 * (g & 1) + (b & 1), level);
            assert_eq!(tint & 0xfefefe, rgb & 0xfefefe);
        }
    }
}

/// A client sprite after layout, before title encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectQuad {
    /// Full logical destination.
    pub bounds: Rect,
    /// Visible destination.
    pub visible: Rect,
    /// Clockwise rotation in 64ths of a turn.
    pub angle: u8,
    /// Opacity byte.
    pub alpha: u8,
}
/// A reusable HUD image size and stationary clipping window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectTemplate {
    /// Full logical size.
    pub size: [i32; 2],
    /// Clip in canvas coordinates.
    pub clip: Rect,
}
impl ObjectTemplate {
    /// The shader has five bits for a template identifier.
    pub const LIMIT: usize = 32;
    pub(crate) fn valid(self) -> bool {
        self.size.iter().all(|v| (1..=4096).contains(v))
            && self.clip.intersect(Material::default().clip) == Some(self.clip)
    }
}
impl ObjectQuad {
    /// Encode direct geometry first, then try a matching packaged window.
    ///
    /// # Errors
    /// Returns an error when neither representation covers the requested quad.
    pub fn encode_with(self, templates: &[ObjectTemplate]) -> Result<(i32, u32), EngineError> {
        self.encode().or_else(|error| {
            let b = self.bounds;
            if !(-64..960).contains(&b.left)
                || !(-484..540).contains(&b.top)
                || self.angle >= 64
                || (self.angle != 0 && b != self.visible)
            {
                return Err(error);
            }
            let Some(id) = templates.iter().take(ObjectTemplate::LIMIT).position(|t| {
                t.size == [b.width, b.height] && b.intersect(t.clip) == Some(self.visible)
            }) else {
                return Err(error);
            };
            let data = (640 << 10)
                | ((id as i32) << 12)
                | (i32::from(self.angle) << 6)
                | ((i32::from(self.alpha) * 63 + 127) / 255);
            Ok(Self::pack(0, data, b.left + 64, b.top + 484))
        })
    }

    /// Reserve columns 1536..2048 of each anchor bank. Every 16 columns
    /// hold eight origins and their corresponding right vertices.
    /// # Errors
    /// Reject combinations that cannot be represented by a client quad.
    pub fn encode(self) -> Result<(i32, u32), EngineError> {
        let b = self.bounds;
        let v = self.visible;
        let unsupported = EngineError::Unavailable("unsupported native image geometry");
        if v.left < 0
            || v.top < 0
            || v.right() > 960
            || v.bottom() > 540
            || b.intersect(v) != Some(v)
        {
            return Err(unsupported);
        }
        // Heights above the logical canvas are reserved for extended quads.
        // The low 18 bits hold two six-bit side lengths and six-bit opacity.
        let (mode, data) = if b == v
            && self.angle == 0
            && self.alpha != 255
            && b.width != b.height
            && (1..=64).contains(&b.width)
            && (1..=64).contains(&b.height)
        {
            (
                0,
                (768 << 10)
                    | (b.width - 1)
                    | ((b.height - 1) << 6)
                    | (((i32::from(self.alpha) * 63 + 127) / 255) << 12),
            )
        } else if self.angle != 0 || self.alpha != 255 {
            if b != v || b.width != b.height || b.width > 255 {
                return Err(unsupported);
            }
            (
                1,
                b.width
                    | (i32::from(self.angle & 63) << 8)
                    | (((i32::from(self.alpha) * 63 + 127) / 255) << 14),
            )
        } else if b == v {
            (0, b.width | (b.height << 10))
        } else {
            let cuts = [
                v.left - b.left,
                v.top - b.top,
                b.right() - v.right(),
                b.bottom() - v.bottom(),
            ];
            if b.width != b.height || b.width > 511 || cuts.iter().filter(|&&x| x > 0).count() != 1
            {
                return Err(unsupported);
            }
            let edge = cuts.iter().position(|&x| x > 0).ok_or(unsupported)?;
            (2, b.width | (cuts[edge] << 9) | ((edge as i32) << 18))
        };
        Ok(Self::pack(mode, data, v.left, v.top))
    }
    fn pack(mode: i32, data: i32, x: i32, y: i32) -> (i32, u32) {
        let row = 32 + mode * 256 + (data >> 12);
        let column = (data >> 4) & 255;
        (
            1536 + (column / 8) * 16 + column % 8 - row * STRIDE,
            (x | (y << 10) | ((data & 15) << 20)) as u32,
        )
    }
    /// Decode the unanchored pen and component RGB for preview.
    pub fn decode(pen: i32, rgb: u32) -> Option<Self> {
        Self::decode_with(pen, rgb, &[])
    }
    /// Decode an object against the templates in the matching pack.
    pub fn decode_with(pen: i32, rgb: u32, templates: &[ObjectTemplate]) -> Option<Self> {
        let col = pen.rem_euclid(STRIDE) - 1536;
        let row = -pen.div_euclid(STRIDE) - 32;
        if col < 0 || col % 16 >= 8 || !(0..768).contains(&row) {
            return None;
        }
        let data =
            ((row % 256) << 12) | ((col / 16 * 8 + col % 8) << 4) | ((rgb >> 20) as i32 & 15);
        let mut b = Rect::new(
            (rgb & 1023) as i32,
            ((rgb >> 10) & 1023) as i32,
            data & 1023,
            data >> 10,
        );
        let (mut angle, mut alpha) = (0, 255);
        let mut v = b;
        match row / 256 {
            0 if (640..768).contains(&b.height) => {
                let template = templates.get(((data >> 12) & 31) as usize)?;
                b = Rect::new(b.left - 64, b.top - 484, template.size[0], template.size[1]);
                v = b.intersect(template.clip)?;
                angle = ((data >> 6) & 63) as u8;
                alpha = (((data & 63) * 255 + 31) / 63) as u8;
            }
            0 if b.height >= 768 => {
                b.width = (data & 63) + 1;
                b.height = ((data >> 6) & 63) + 1;
                alpha = ((((data >> 12) & 63) * 255 + 31) / 63) as u8;
                v = b;
            }
            1 => {
                b.width = data & 255;
                b.height = b.width;
                v = b;
                angle = ((data >> 8) & 63) as u8;
                alpha = (((data >> 14) * 255 + 31) / 63) as u8;
            }
            2 => {
                b.width = data & 511;
                b.height = b.width;
                v = b;
                let cut = (data >> 9) & 511;
                match data >> 18 {
                    0 => {
                        b.left -= cut;
                        v.width -= cut
                    }
                    1 => {
                        b.top -= cut;
                        v.height -= cut
                    }
                    2 => v.width -= cut,
                    _ => v.height -= cut,
                }
            }
            _ => {}
        }
        Some(Self {
            bounds: b,
            visible: v,
            angle,
            alpha,
        })
    }
}

#[cfg(test)]
mod object_tests {
    use super::*;

    #[test]
    fn packaged_window_keeps_the_original_origin_and_both_clipped_edges() {
        let bounds = Rect::new(-3, -10, 80, 48);
        let visible = Rect::new(0, 0, 77, 38);
        let quad = ObjectQuad {
            bounds,
            visible,
            alpha: 85,
            angle: 0,
        };
        let table = [ObjectTemplate {
            size: [80, 48],
            clip: Material::default().clip,
        }];
        let (pen, rgb) = quad.encode_with(&table).unwrap();
        assert_eq!(ObjectQuad::decode_with(pen, rgb, &table), Some(quad));
        assert!(ObjectQuad::decode(pen, rgb).is_none());
    }
    #[test]
    fn translucent_rectangles_share_the_hud_geometry_codec() {
        for (w, h) in [(40, 20), (1, 64), (64, 63)] {
            let bounds = Rect::new(12, 31, w, h);
            let quad = ObjectQuad {
                bounds,
                visible: bounds,
                angle: 0,
                alpha: 128,
            };
            let (pen, rgb) = quad.encode().unwrap();
            let decoded = ObjectQuad::decode(pen, rgb).unwrap();
            assert_eq!(decoded.bounds, bounds);
            assert_eq!(decoded.visible, bounds);
            assert!(decoded.alpha.abs_diff(128) <= 2);
        }
    }
    #[test]
    fn native_quad_round_trips_size_pose_and_each_clip_edge() {
        for bounds in [
            Rect::new(0, 0, 960, 540),
            Rect::new(932, 512, 28, 28),
            Rect::new(13, 19, 40, 40),
        ] {
            let quad = ObjectQuad {
                bounds,
                visible: bounds,
                angle: 0,
                alpha: 255,
            };
            let (pen, rgb) = quad.encode().unwrap();
            assert_eq!(ObjectQuad::decode(pen, rgb), Some(quad));
        }
        let bounds = Rect::new(10, 10, 40, 40);
        for visible in [
            Rect::new(15, 10, 35, 40),
            Rect::new(10, 15, 40, 35),
            Rect::new(10, 10, 35, 40),
            Rect::new(10, 10, 40, 35),
            bounds,
        ] {
            let pose = visible == bounds;
            let quad = ObjectQuad {
                bounds,
                visible,
                angle: if pose { 63 } else { 0 },
                alpha: if pose { 85 } else { 255 },
            };
            let (pen, rgb) = quad.encode().unwrap();
            assert_eq!(ObjectQuad::decode(pen, rgb), Some(quad));
            assert!(ObjectQuad::decode(pen + 8, rgb).is_none());
        }
    }
}

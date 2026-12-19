use crate::positioning::Material;
use crate::{GLYPH_START, Glyph, GlyphPlacement, Ink, LIMIT, MaterialId, VectorSupport};
use forma_model::{EngineError, Insets, Rect};
use forma_scene::{Paragraph, TextCatalog, TextKey};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::sync::Arc;

const INDEX_VERSION: u8 = 1;
const TEXT_FORMAT: &str = "native-26.4-fixed-1";
const CURSOR_FORMAT: &str = "tip-half-pixel";

/// Pixel data retained for runtime composition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SamplePixels {
    /// Coverage samples for a tintable glyph.
    Alpha(Arc<[u8]>),
    /// Color and coverage samples for an image glyph.
    Rgba(Arc<[u8]>),
}

/// Dimensions and optional pixels of a registered glyph for compositing.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Logical glyph width.
    pub width: u16,
    /// Logical glyph height.
    pub height: u16,
    /// Retained samples, when available.
    pub pixels: Option<SamplePixels>,
    /// Whether every pixel is fully covered.
    pub solid: bool,
}

/// Source of a cached recipe for drawing a cropped or resized resource.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SliceSource {
    /// A registered sprite mask identified by name.
    Sprite(String),
    /// A prepared line identified by its catalog ID.
    Text(u32),
    /// A registered image or subregion.
    Image {
        /// Name of the image in the atlas.
        name: String,
        /// Optional `[left, top, width, height]` source rectangle.
        source: Option<[i32; 4]>,
    },
}
impl From<&str> for SliceSource {
    fn from(name: &str) -> Self {
        Self::Sprite(name.into())
    }
}

/// Lookup key for a reusable sequence of glyph placements.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SliceKey {
    /// Original sprite, text line or image.
    pub source: SliceSource,
    /// Left, top, right and bottom insets of the nine-slice source.
    pub border: [u16; 4],
    /// Destination width and height.
    pub size: [i32; 2],
    /// Flat baseline position or HUD material.
    pub placement: GlyphPlacement,
    /// Visible rectangle relative to the destination origin.
    pub clip: [i32; 4],
}

impl SliceKey {
    fn matches_part(&self, placement: GlyphPlacement, top: i32) -> bool {
        match (self.placement, placement) {
            (GlyphPlacement::Flat(origin), GlyphPlacement::Flat(row)) => {
                top.checked_sub(self.clip[1]) == Some(i32::from(row) - i32::from(origin))
            }
            (GlyphPlacement::Hud(expected), GlyphPlacement::Hud(actual)) => expected == actual,
            _ => false,
        }
    }
    // Apply the same geometry and advance checks at both index entry points.
    pub(super) fn validate_parts(
        &self,
        parts: &[SlicePart],
        lookup: impl Fn(char) -> Option<(u16, u16, GlyphPlacement, i32)>,
    ) -> Result<(), EngineError> {
        for &SlicePart(left, top, code, advance) in parts {
            if !lookup(code).is_some_and(|(width, height, placement, expected)| {
                expected == advance
                    && self.matches_part(placement, top)
                    && left >= 0
                    && top >= 0
                    && top
                        .checked_add(i32::from(height))
                        .is_some_and(|bottom| bottom <= self.size[1])
                    && left
                        .checked_add(i32::from(width))
                        .is_some_and(|right| right <= self.size[0])
            }) {
                return Err(EngineError::Layout("invalid slice glyph".into()));
            }
        }
        Ok(())
    }

    /// Build a key using the visible rectangle relative to the drawing bounds.
    pub fn new(
        source: SliceSource,
        border: Insets,
        bounds: Rect,
        visible: Rect,
        placement: GlyphPlacement,
    ) -> Self {
        Self {
            source,
            border: [border.left, border.top, border.right, border.bottom],
            size: [bounds.width, bounds.height],
            placement,
            clip: [
                visible.left - bounds.left,
                visible.top - bounds.top,
                visible.width,
                visible.height,
            ],
        }
    }
}

/// One recipe entry containing left offset, top offset, character and advance.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SlicePart(pub i32, pub i32, pub char, pub i32);

/// Runtime lookup tables shared by frames built from one resource pack.
#[derive(Debug, Default, Clone)]
pub struct GlyphIndex {
    pub(super) native_fonts: crate::NativeFonts,
    pub(super) layers: forma_scene::StaticLayers,
    pub(super) samples: Vec<Sample>,
    pub(super) materials: Vec<Material>,
    pub(super) values: Vec<forma_model::ValuePaint>,
    pub(super) text: TextCatalog,
    ids: BTreeMap<Glyph, (char, i32)>,
    pub(super) rounded: BTreeMap<String, u16>,
    pub(super) slices: BTreeMap<SliceKey, Vec<SlicePart>>,
    /// Surfaces for which the pack includes vector carriers.
    pub vector_support: VectorSupport,
}

type SampleRecord = (usize, bool, Vec<(u16, u8)>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(deserialize_with = "crate::NativeFonts::deserialize")]
    native_fonts: crate::NativeFonts,
    #[serde(default)]
    layers: Vec<(String, forma_scene::StaticLayer)>,
    samples: Vec<SampleRecord>,
    version: u8,
    material_format: String,
    text_format: String,
    cursor_format: String,
    materials: Vec<Material>,
    values: Vec<forma_model::ValuePaint>,
    text: Vec<(TextKey, Arc<Paragraph>)>,
    glyphs: Vec<(Ink, u16, u16, GlyphPlacement, i32)>,
    rounded: BTreeMap<String, u16>,
    slices: Vec<(SliceKey, Vec<SlicePart>)>,
    vector_support: VectorSupport,
}

// Encoding borrows the catalog. Decoding owns its records until their
// references have been checked and the index can take ownership of them.
#[derive(Serialize)]
struct FileRef<'a> {
    native_fonts: &'a crate::NativeFonts,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    layers: Vec<(&'a str, &'a forma_scene::StaticLayer)>,
    samples: Vec<(usize, bool, Runs<'a>)>,
    version: u8,
    material_format: &'static str,
    text_format: &'static str,
    cursor_format: &'static str,
    materials: &'a [Material],
    values: &'a [forma_model::ValuePaint],
    text: Vec<(&'a TextKey, &'a Paragraph)>,
    glyphs: Vec<(&'a Ink, u16, u16, GlyphPlacement, i32)>,
    rounded: &'a BTreeMap<String, u16>,
    slices: Vec<(&'a SliceKey, &'a [SlicePart])>,
    vector_support: VectorSupport,
}

struct Runs<'a>(&'a [u8]);

impl Serialize for Runs<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let runs = self
            .0
            .chunk_by(|a, b| a == b)
            .flat_map(|run| run.chunks(usize::from(u16::MAX)))
            .map(|run| (run.len() as u16, run[0]));
        serializer.collect_seq(runs)
    }
}

fn key(mut glyph: Glyph) -> Glyph {
    if let Ink::Mask(data) | Ink::Dense(data) | Ink::Rgba(data) | Ink::DenseRgba(data) =
        &mut glyph.ink
    {
        *data = Sha1::digest(&*data).as_slice().into();
    }
    glyph
}

impl GlyphIndex {
    /// Find a precompiled visual template without allocating a material.
    pub fn value_template(&self, paint: forma_model::ValuePaint) -> Option<char> {
        let index = self.values.iter().position(|v| *v == paint)?;
        char::from_u32(crate::positioning::VALUE_START + index as u32)
    }
    /// Native font metrics shared by every surface using this pack.
    pub fn native_fonts(&self) -> &crate::NativeFonts {
        &self.native_fonts
    }
    /// Precomputed display lists, shared across all placements.
    pub fn layers(&self) -> &forma_scene::StaticLayers {
        &self.layers
    }

    /// Look up retained composition data by glyph character.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::MissingGlyph`] for an unavailable sample.
    pub fn sample(&self, code: char) -> Result<&Sample, EngineError> {
        u32::from(code)
            .checked_sub(GLYPH_START)
            .and_then(|offset| self.samples.get(offset as usize))
            .ok_or_else(|| EngineError::MissingGlyph(format!("U+{:04X}", u32::from(code))))
    }
    /// Find the ID assigned to a material during compilation.
    ///
    /// # Errors
    ///
    /// Reports a material that the index cannot resolve.
    pub fn material(&self, material: Material) -> Result<MaterialId, EngineError> {
        let index = self
            .materials
            .iter()
            .position(|item| *item == material)
            .ok_or_else(|| EngineError::MissingGlyph(format!("HUD material {material:?}")))?;
        MaterialId::try_from(index)
    }

    /// Return a material by its compact ID, if present.
    pub fn material_at(&self, id: MaterialId) -> Option<Material> {
        self.materials.get(id.index()).copied()
    }
    pub(super) fn valid_placement(&self, placement: GlyphPlacement) -> bool {
        match placement {
            GlyphPlacement::Flat(_) => true,
            GlyphPlacement::Hud(id) => self.material_at(id).is_some(),
        }
    }
    /// Collect glyphs and their advances in character allocation order.
    pub fn ordered(&self) -> Vec<(&Glyph, i32)> {
        let Some((first, &(_, advance))) = self.ids.first_key_value() else {
            return Vec::new();
        };
        // Insertion and decoding assign contiguous code points. Fill each slot
        // directly, independently of the map's glyph-key iteration order.
        let mut entries = vec![(first, advance); self.ids.len()];
        for (glyph, &(code, advance)) in &self.ids {
            entries[(u32::from(code) - GLYPH_START) as usize] = (glyph, advance);
        }
        entries
    }
    /// Borrow the prepared paragraphs used for runtime layout.
    pub fn text(&self) -> &TextCatalog {
        &self.text
    }
    /// Check whether the sprite is the registered rounded mask for this radius.
    pub fn rounded(&self, name: &str, radius: u16) -> bool {
        self.rounded.get(name) == Some(&radius)
    }

    /// Borrow the glyph recipe matching a particular crop, size and placement.
    pub fn recipe(&self, key: &SliceKey) -> Option<&[SlicePart]> {
        self.slices.get(key).map(Vec::as_slice)
    }

    pub(super) fn remove(&mut self, glyph: Glyph) {
        self.ids.remove(&key(glyph));
    }

    pub(super) fn insert(&mut self, glyph: &Glyph, code: char, advance: i32) {
        self.samples.push(Sample {
            width: glyph.width,
            height: glyph.height,
            pixels: None,
            solid: glyph.ink == Ink::Solid,
        });
        self.ids.insert(key(glyph.clone()), (code, advance));
    }

    pub(super) fn get(&self, glyph: &Glyph) -> Option<(char, i32)> {
        if matches!(
            glyph.ink,
            Ink::Mask(_) | Ink::Dense(_) | Ink::Rgba(_) | Ink::DenseRgba(_)
        ) {
            self.ids.get(&key(glyph.clone()))
        } else {
            self.ids.get(glyph)
        }
        .copied()
    }

    /// Test whether an optimized stamp is present without constructing a diagnostic.
    pub fn contains(&self, glyph: &Glyph) -> bool {
        self.get(glyph).is_some()
    }

    /// Look up the character and advance for an exact glyph description.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::MissingGlyph`] if the glyph was never compiled.
    pub fn measure(&self, glyph: &Glyph) -> Result<(char, i32), EngineError> {
        self.get(glyph).ok_or_else(|| {
            EngineError::MissingGlyph(match glyph.ink {
                Ink::Mask(_) | Ink::Rgba(_) | Ink::DenseRgba(_) => format!(
                    "mask {}x{} at {:?}",
                    glyph.width, glyph.height, glyph.placement
                ),
                _ => format!("{glyph:?}"),
            })
        })
    }

    /// Serialize the runtime index for storage alongside the pack.
    ///
    /// # Errors
    ///
    /// Reports an invalid index or a serialization failure.
    pub fn encode(&self) -> Result<Vec<u8>, EngineError> {
        let file = FileRef {
            native_fonts: &self.native_fonts,
            samples: self
                .samples
                .iter()
                .enumerate()
                .filter_map(|(index, sample)| {
                    let (is_rgba, bytes) = match sample.pixels.as_ref()? {
                        SamplePixels::Alpha(alpha) => (false, alpha),
                        SamplePixels::Rgba(rgba) => (true, rgba),
                    };
                    Some((index, is_rgba, Runs(bytes)))
                })
                .collect(),
            version: INDEX_VERSION,
            material_format: "rgba-wave",
            text_format: TEXT_FORMAT,
            cursor_format: CURSOR_FORMAT,
            layers: self
                .layers
                .iter()
                .map(|(key, layer)| (key.as_str(), layer))
                .collect(),
            materials: &self.materials,
            values: &self.values,
            text: self
                .text
                .iter()
                .map(|(key, value)| (key, value.as_ref()))
                .collect(),
            glyphs: self
                .ordered()
                .into_iter()
                .map(|(glyph, advance)| {
                    (
                        &glyph.ink,
                        glyph.width,
                        glyph.height,
                        glyph.placement,
                        advance,
                    )
                })
                .collect(),
            rounded: &self.rounded,
            slices: self
                .slices
                .iter()
                .map(|(key, parts)| (key, parts.as_slice()))
                .collect(),
            vector_support: self.vector_support,
        };
        serde_json::to_vec(&file).map_err(|error| EngineError::Layout(error.to_string()))
    }

    /// Decode and validate a packaged runtime index.
    ///
    /// # Errors
    ///
    /// Rejects malformed or unsupported data and inconsistent resource references.
    pub fn decode(bytes: &[u8]) -> Result<Self, EngineError> {
        let file: File = serde_json::from_slice(bytes).map_err(|error| {
            EngineError::Layout(format!("invalid glyph index; repackage: {error}"))
        })?;
        // A native-only surface can have a complete index with no custom glyphs.
        // Validate the format and every reference independently of the entry count.
        if file.text_format != TEXT_FORMAT
            || file.cursor_format != CURSOR_FORMAT
            || file.material_format != "rgba-wave"
            || file.version != INDEX_VERSION
            || file.values.len() > crate::positioning::VALUE_LIMIT
            || file
                .values
                .iter()
                .any(|v| v.bounds.intersect(Material::default().clip) != Some(v.bounds))
            || file.glyphs.len() > LIMIT
        {
            return Err(EngineError::Layout(
                "unsupported glyph index version or size; repackage".into(),
            ));
        }
        for (position, material) in file.materials.iter().enumerate() {
            MaterialId::try_from(position)?;
            material.validate()?;
        }
        let mut index = Self {
            native_fonts: file.native_fonts,
            samples: Vec::with_capacity(file.glyphs.len()),
            materials: file.materials,
            values: file.values,
            rounded: file.rounded,
            vector_support: file.vector_support,
            ..Self::default()
        };
        for (name, layer) in file.layers {
            let target = forma_model::StaticLayerRef::owned(name, layer.width, layer.height);
            layer.validate(&target)?;
            if index
                .layers
                .insert(target.name.into_owned(), layer)
                .is_some()
            {
                return Err(EngineError::InvalidState("duplicate static layer"));
            }
        }
        for (key, paragraph) in file.text {
            if paragraph.width < 0
                || paragraph.height < 0
                || index.text.insert(key, paragraph).is_some()
            {
                return Err(EngineError::Layout(
                    "invalid text catalog; repackage".into(),
                ));
            }
        }
        for (key, parts) in file.slices {
            if !index.valid_placement(key.placement) {
                return Err(EngineError::Layout("invalid slice placement".into()));
            }
            key.validate_parts(&parts, |code| {
                let position = u32::from(code).checked_sub(GLYPH_START)? as usize;
                file.glyphs
                    .get(position)
                    .map(|entry| (entry.1, entry.2, entry.3, entry.4))
            })?;
            if index.slices.insert(key, parts).is_some() {
                return Err(EngineError::Layout("duplicate slice".into()));
            }
        }
        for (position, (ink, width, height, placement, advance)) in
            file.glyphs.into_iter().enumerate()
        {
            let glyph = Glyph {
                ink,
                width,
                height,
                placement,
            };
            let code = char::from_u32(GLYPH_START + position as u32)
                .ok_or_else(|| EngineError::Layout("invalid code point".into()))?;
            index.samples.push(Sample {
                width,
                height,
                pixels: None,
                solid: glyph.ink == Ink::Solid,
            });
            if !(1..=256).contains(&width)
                || !(1..=256).contains(&height)
                || !index.valid_placement(placement)
                || !(1..=i32::from(width) + 1).contains(&advance)
                || matches!(
                    &glyph.ink,
                    Ink::Mask(hash) | Ink::Dense(hash) | Ink::Rgba(hash) | Ink::DenseRgba(hash)
                        if hash.len() != 20
                )
                || (glyph.ink == Ink::Hit && advance != i32::from(width))
                || index.ids.insert(glyph, (code, advance)).is_some()
            {
                return Err(EngineError::Layout(format!(
                    "invalid glyph index entry {position}"
                )));
            }
        }
        for (position, is_rgba, runs) in file.samples {
            let invalid = || EngineError::Layout("invalid composition sample; repackage".into());
            let sample = index.samples.get_mut(position).ok_or_else(invalid)?;
            let size = usize::from(sample.width)
                * usize::from(sample.height)
                * if is_rgba { 4 } else { 1 };
            if sample.solid || sample.pixels.is_some() {
                return Err(invalid());
            }
            let mut data = Vec::with_capacity(size);
            for (count, value) in runs {
                if count == 0 || data.len() + usize::from(count) > size {
                    return Err(invalid());
                }
                data.extend(std::iter::repeat_n(value, usize::from(count)));
            }
            if data.len() != size {
                return Err(invalid());
            }
            sample.pixels = Some(if is_rgba {
                SamplePixels::Rgba(data.into())
            } else {
                SamplePixels::Alpha(data.into())
            });
        }
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_rejects_unknown_fields_inside_render_records() {
        use forma_model::{Font, Typography};
        use forma_scene::{Constraint, PreparedLine};

        let key = TextKey(
            "Hi".into(),
            Typography {
                font: Font::baked(),
                ..Typography::default()
            },
            Constraint::MaxContent,
        );
        let paragraph = Paragraph {
            width: 20,
            height: 16,
            baseline: Some(12),
            lines: vec![PreparedLine {
                id: 0,
                text: "Hi".into(),
                bounds: Rect::new(0, 0, 20, 16),
                baseline: 12,
                rtl: false,
                truncated: false,
                alpha: None,
            }],
        };
        let index = GlyphIndex {
            materials: vec![Material::default()],
            text: TextCatalog::from([(key, Arc::new(paragraph))]),
            ..GlyphIndex::default()
        };
        let bytes = index.encode().unwrap();
        assert!(GlyphIndex::decode(&bytes).is_ok());
        let file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        for path in [
            "/materials/0",
            "/materials/0/clip",
            "/vector_support",
            "/text/0/0/1",
            "/text/0/0/1/font/Baked",
            "/text/0/1",
            "/text/0/1/lines/0",
        ] {
            let mut invalid = file.clone();
            invalid.pointer_mut(path).unwrap()["extra"] = true.into();
            assert!(
                GlyphIndex::decode(&serde_json::to_vec(&invalid).unwrap()).is_err(),
                "{path}"
            );
        }
    }

    #[test]
    fn index_requires_the_current_version_and_complete_render_settings() {
        let index = GlyphIndex {
            materials: vec![Material::default()],
            ..GlyphIndex::default()
        };
        let bytes = index.encode().unwrap();
        let mut file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(file["version"], 1);
        assert!(GlyphIndex::decode(&bytes).is_ok());
        for version in [0, 2] {
            file["version"] = version.into();
            assert!(GlyphIndex::decode(&serde_json::to_vec(&file).unwrap()).is_err());
        }
        file["version"] = INDEX_VERSION.into();
        let mut unexpected = file.clone();
        unexpected["extra"] = true.into();
        assert!(GlyphIndex::decode(&serde_json::to_vec(&unexpected).unwrap()).is_err());
        let mut stale_cursor = file.clone();
        stale_cursor["cursor_format"] = "unknown".into();
        assert!(GlyphIndex::decode(&serde_json::to_vec(&stale_cursor).unwrap()).is_err());
        stale_cursor
            .as_object_mut()
            .unwrap()
            .remove("cursor_format");
        assert!(GlyphIndex::decode(&serde_json::to_vec(&stale_cursor).unwrap()).is_err());
        let mut missing_opacity = file.clone();
        missing_opacity["materials"][0]
            .as_object_mut()
            .unwrap()
            .remove("opacity");
        assert!(GlyphIndex::decode(&serde_json::to_vec(&missing_opacity).unwrap()).is_err());
        file.as_object_mut().unwrap().remove("vector_support");
        assert!(GlyphIndex::decode(&serde_json::to_vec(&file).unwrap()).is_err());
    }
}

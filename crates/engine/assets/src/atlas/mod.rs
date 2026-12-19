mod transaction;

use crate::{
    DENSITY, GLYPH_START, Glyph, GlyphIndex, Image, Ink, LIMIT, Mask, VectorSupport,
    glyph::{reduce, round_edge},
    image::reduce_rgba,
    positioning,
};
use forma_model::EngineError;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;
pub use transaction::GlyphTransaction;

/// SHA-1 digest of the client resource archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackHash(pub(super) [u8; 20]);

impl std::str::FromStr for PackHash {
    type Err = EngineError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.len() != 40 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(EngineError::Field("invalid resource pack SHA-1".into()));
        }
        let mut hash = [0; 20];
        for (i, byte) in hash.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)
                .map_err(|_| EngineError::Field("invalid resource pack SHA-1".into()))?;
        }
        Ok(Self(hash))
    }
}

impl std::fmt::Display for PackHash {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// Build-time registry of glyphs, images, text and material definitions.
#[derive(Debug, Default)]
pub struct Atlas {
    index: Arc<GlyphIndex>,
    glyphs: Vec<Glyph>,
    sprites: BTreeMap<String, Mask>,
    textures: BTreeMap<String, Mask>,
    images: BTreeMap<String, (u16, Image)>,
    sealed: bool,
    pub(super) published: Option<PackHash>,
}

impl Atlas {
    /// Create a new atlas with its final client font configuration.
    pub fn with_native_fonts(native_fonts: crate::NativeFonts) -> Self {
        let mut atlas = Self::default();
        Arc::make_mut(&mut atlas.index).native_fonts = native_fonts;
        atlas
    }
    /// Register local drawing commands before collecting the views that use them.
    ///
    /// # Errors
    ///
    /// Rejects invalid layer data, duplicate registrations or an atlas that no longer
    /// permits registration.
    pub fn register_layer(
        &mut self,
        target: &forma_model::StaticLayerRef,
        layer: forma_scene::StaticLayer,
    ) -> Result<(), EngineError> {
        layer.validate(target)?;
        let name = target.name.as_ref();
        if self.sealed || self.index.layers.contains_key(name) {
            return Err(EngineError::Layout(format!(
                "duplicate or sealed static layer '{name}'"
            )));
        }
        Arc::make_mut(&mut self.index)
            .layers
            .insert(name.to_owned(), layer);
        Ok(())
    }

    /// Register a high-density sprite and derive its logical mask before collecting glyphs.
    ///
    /// # Errors
    ///
    /// Rejects late or duplicate registration, invalid dimensions, coverage or advance.
    pub fn register_texture(&mut self, name: String, mask: Mask) -> Result<(), EngineError> {
        if self.sealed
            || !self.glyphs.is_empty()
            || self.textures.contains_key(&name)
            || mask.width == 0
            || mask.height == 0
            || mask.width > 256
            || mask.height > 256
            || !mask.width.is_multiple_of(DENSITY)
            || !mask.height.is_multiple_of(DENSITY)
            || mask.alpha.len() != usize::from(mask.width) * usize::from(mask.height)
        {
            return Err(EngineError::Layout("invalid high-density texture".into()));
        }
        let width = mask.width / DENSITY;
        let height = mask.height / DENSITY;
        let used = mask
            .alpha
            .chunks_exact(usize::from(mask.width))
            .filter_map(|row| row.iter().rposition(|value| *value != 0))
            .max()
            .map_or(0, |last| {
                (last + 1 + usize::from(DENSITY / 2)) / usize::from(DENSITY)
            });
        if used != usize::from(width) {
            return Err(EngineError::Layout("invalid texture metrics".into()));
        }
        self.register(
            name.clone(),
            Mask {
                width,
                height,
                alpha: reduce(mask.width, &mask.alpha, |alpha| *alpha),
            },
        )?;
        self.textures.insert(name, mask);
        Ok(())
    }

    /// Register an image with one sample per logical pixel.
    ///
    /// # Errors
    ///
    /// Rejects duplicate names and writes to a sealed atlas.
    pub fn register_image(&mut self, name: String, image: Image) -> Result<(), EngineError> {
        if self.sealed || self.images.contains_key(&name) {
            return Err(EngineError::Layout(format!("invalid image: {name}")));
        }
        self.images.insert(name, (1, image));
        Ok(())
    }

    /// Register an image sampled at [`DENSITY`] pixels per logical unit.
    ///
    /// # Errors
    ///
    /// Rejects duplicate names, sealed atlases and dimensions indivisible by the density.
    pub fn register_image_dense(&mut self, name: String, image: Image) -> Result<(), EngineError> {
        if self.sealed
            || self.images.contains_key(&name)
            || !image.width.is_multiple_of(DENSITY)
            || !image.height.is_multiple_of(DENSITY)
        {
            return Err(EngineError::Layout(format!("invalid dense image: {name}")));
        }
        self.images.insert(name, (DENSITY, image));
        Ok(())
    }

    /// Borrow an image together with its sampling density.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::MissingGlyph`] for an unknown name.
    pub fn image(&self, name: &str) -> Result<(u16, &Image), EngineError> {
        self.images
            .get(name)
            .map(|(density, image)| (*density, image))
            .ok_or_else(|| EngineError::MissingGlyph(name.into()))
    }

    /// Configure vector carriers for the requested presentation modes.
    ///
    /// # Errors
    ///
    /// Rejects a sealed atlas or incompatible carrier resources.
    pub fn enable_vectors(&mut self, support: VectorSupport) -> Result<(), EngineError> {
        if self.sealed {
            return Err(EngineError::Unavailable("sealed atlas"));
        }
        let index = Arc::make_mut(&mut self.index);
        index.vector_support = support;
        if support.hud && index.materials.is_empty() {
            index.materials.push(positioning::Material::default());
        }
        const TILE_SIZES: [u16; 5] = [1, 4, 16, 64, 256];
        let inks = [
            Ink::Solid,
            Ink::Coverage(64),
            Ink::Coverage(128),
            Ink::Coverage(192),
        ];
        if support.hud {
            let placement =
                crate::GlyphPlacement::Hud(crate::positioning::MaterialId::try_from(0)?);
            for ink in &inks {
                for &width in &TILE_SIZES {
                    for &height in &TILE_SIZES {
                        self.intern(Glyph {
                            ink: ink.clone(),
                            width,
                            height,
                            placement,
                        })?;
                    }
                }
            }
        }
        if support.world || support.dialog {
            let stride = if support.world { 10 } else { 9 };
            for top in 0..stride {
                let placement = crate::GlyphPlacement::Flat(top);
                for ink in &inks {
                    for &width in &TILE_SIZES {
                        for &height in &TILE_SIZES {
                            self.intern(Glyph {
                                ink: ink.clone(),
                                width,
                                height,
                                placement,
                            })?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Return the number of source samples per logical pixel on each axis.
    pub fn density(&self, glyph: &Glyph) -> u16 {
        match glyph.ink {
            Ink::RoundEdge { .. } if glyph.texture_height() <= 256 / DENSITY => DENSITY,
            Ink::Dense(_) | Ink::DenseRgba(_) => DENSITY,
            Ink::Sprite(ref name) if self.textures.contains_key(name) => DENSITY,
            _ => 1,
        }
    }

    /// Get straight-alpha texture pixels, borrowing compatible RGBA storage when possible.
    pub fn rgba<'source>(&'source self, glyph: &'source Glyph) -> Cow<'source, [u8]> {
        let density = self.density(glyph);
        if let Ink::Rgba(data) | Ink::DenseRgba(data) = &glyph.ink {
            let mut pixels = Cow::Borrowed(data.as_ref());
            let expected = usize::from(glyph.width * density)
                * usize::from(glyph.texture_height() * density)
                * 4;
            if pixels.len() != expected {
                pixels.to_mut().resize(expected, 0);
            }
            return pixels;
        }
        let alpha = self.texture(glyph);
        let mut out = Vec::with_capacity(alpha.len() * 4);
        for &a in alpha.iter() {
            out.extend_from_slice(&[255, 255, 255, a]);
        }
        Cow::Owned(out)
    }

    /// Produce an owned RGBA bitmap at logical resolution.
    pub fn logical_rgba(&self, glyph: &Glyph) -> Vec<u8> {
        match &glyph.ink {
            Ink::Rgba(data) => data.to_vec(),
            Ink::DenseRgba(data) => {
                reduce_rgba(glyph.width * DENSITY, glyph.height * DENSITY, data)
            }
            _ => {
                let size = usize::from(glyph.width) * usize::from(glyph.height);
                let alpha = self.alpha(glyph);
                let mut out = Vec::with_capacity(size * 4);
                for &a in &alpha[..size] {
                    out.extend_from_slice(&[255, 255, 255, a]);
                }
                out
            }
        }
    }

    /// Get the alpha texture at the glyph's sampling density.
    pub fn texture<'source>(&'source self, glyph: &'source Glyph) -> Cow<'source, [u8]> {
        if self.density(glyph) == 1 {
            return self.alpha(glyph);
        }
        let mut alpha = if let Ink::RoundEdge { right } = glyph.ink {
            Cow::Owned(round_edge(
                glyph.width * DENSITY,
                glyph.height * DENSITY,
                right,
            ))
        } else if let Ink::Sprite(name) = &glyph.ink {
            Cow::Borrowed(self.textures[name].alpha.as_slice())
        } else if let Ink::Dense(data) = &glyph.ink {
            Cow::Borrowed(data.as_ref())
        } else if let Ink::DenseRgba(data) = &glyph.ink {
            Cow::Owned(data.as_chunks::<4>().0.iter().map(|px| px[3]).collect())
        } else {
            return self.alpha(glyph);
        };
        if glyph.texture_height() > glyph.height {
            alpha.to_mut().resize(
                usize::from(glyph.width * DENSITY) * usize::from(glyph.texture_height() * DENSITY),
                0,
            );
        }
        alpha
    }

    /// Install paragraphs prepared by the layout engine.
    ///
    /// # Errors
    ///
    /// Rejects a sealed atlas or an invalid text catalog.
    pub fn set_text(&mut self, catalog: forma_scene::TextCatalog) -> Result<(), EngineError> {
        if self.sealed {
            return Err(EngineError::Unavailable("sealed atlas"));
        }
        if catalog
            .values()
            .any(|paragraph| paragraph.width < 0 || paragraph.height < 0)
        {
            return Err(EngineError::Layout("invalid text catalog".into()));
        }
        Arc::make_mut(&mut self.index).text = catalog;
        Ok(())
    }
    /// Freeze the registry so subsequent rendering can only reuse known resources.
    pub fn seal(&mut self) {
        self.sealed = true;
    }
    /// Borrow the current mapping from drawing resources to glyphs and advances.
    pub fn index(&self) -> &GlyphIndex {
        &self.index
    }
    /// Share the current index. Later atlas edits leave this snapshot intact.
    pub fn shared_index(&self) -> Arc<GlyphIndex> {
        Arc::clone(&self.index)
    }

    /// Return the archive hash after successful publication.
    pub fn published(&self) -> Option<PackHash> {
        self.published
    }
    /// Register a sprite mask whose rightmost column contributes to its advance.
    ///
    /// # Errors
    ///
    /// Rejects sealed atlases, duplicate names, invalid dimensions and inconsistent coverage.
    pub fn register(&mut self, name: String, mask: Mask) -> Result<(), EngineError> {
        if self.sealed
            || mask.width == 0
            || mask.height == 0
            || mask.width > 256
            || mask.height > 256
            || mask.alpha.len() != usize::from(mask.width) * usize::from(mask.height)
            || self.sprites.contains_key(&name)
            || !mask
                .alpha
                .chunks_exact(usize::from(mask.width))
                .any(|row| row.last() != Some(&0))
        {
            return Err(EngineError::Layout(name));
        }
        if mask.width == mask.height && mask.width % 2 == 1 && mask.width > 1 {
            let radius = mask.width / 2;
            if mask == Mask::rounded(radius as u8)? {
                Arc::make_mut(&mut self.index)
                    .rounded
                    .insert(name.clone(), radius);
            }
        }
        self.sprites.insert(name, mask);
        Ok(())
    }
    /// Borrow registered glyphs in character allocation order.
    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }
    /// Look up the logical alpha mask of a sprite.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::MissingGlyph`] for an unknown sprite.
    pub fn sprite(&self, name: &str) -> Result<&Mask, EngineError> {
        self.sprites
            .get(name)
            .ok_or_else(|| EngineError::MissingGlyph(name.into()))
    }
    /// Find the glyph associated with an allocated character.
    pub fn lookup(&self, code: char) -> Option<&Glyph> {
        self.glyphs
            .get(u32::from(code).checked_sub(GLYPH_START)? as usize)
    }
    /// Reuse a glyph or allocate a character for it.
    ///
    /// # Errors
    ///
    /// Reports invalid glyph data, missing resources or exhausted atlas capacity.
    pub fn intern(&mut self, glyph: Glyph) -> Result<char, EngineError> {
        self.intern_measured(glyph).map(|(code, _)| code)
    }
    /// Intern a glyph and return its character and horizontal advance.
    ///
    /// # Errors
    ///
    /// Rejects absent glyphs in a sealed atlas, invalid placement or pixel data,
    /// missing sprites and allocations beyond the glyph budget.
    pub fn intern_measured(&mut self, glyph: Glyph) -> Result<(char, i32), EngineError> {
        if self.sealed {
            return self.index.measure(&glyph);
        }
        if let Some(pair) = self.index.get(&glyph) {
            return Ok(pair);
        }
        if self.glyphs.len() >= LIMIT {
            return Err(EngineError::Budget {
                kind: "atlas",
                actual: self.glyphs.len() + 1,
                limit: LIMIT,
            });
        }
        if !self.index.valid_placement(glyph.placement) {
            return Err(EngineError::Layout("invalid glyph placement".into()));
        }
        if glyph.width == 0
            || glyph.height == 0
            || glyph.width > 256
            || glyph.texture_height() > 256
        {
            return Err(EngineError::Layout("invalid bitmap dimensions".into()));
        }
        match &glyph.ink {
            Ink::RoundEdge { .. } if glyph.width * 2 > glyph.height => {
                return Err(EngineError::Layout("invalid rounded edge".into()));
            }
            Ink::Mask(alpha)
                if alpha.len() != usize::from(glyph.width) * usize::from(glyph.height)
                    || !alpha
                        .chunks_exact(usize::from(glyph.width))
                        .any(|row| row.last() != Some(&0)) =>
            {
                return Err(EngineError::Layout(
                    "invalid mask dimensions or trailing transparency".into(),
                ));
            }
            Ink::Dense(alpha)
                if glyph.width * DENSITY > 256
                    || glyph.texture_height() * DENSITY > 256
                    || alpha.len()
                        != usize::from(glyph.width * DENSITY)
                            * usize::from(glyph.height * DENSITY) =>
            {
                return Err(EngineError::Layout("invalid dense texture".into()));
            }
            Ink::Rgba(rgba)
                if rgba.len() != usize::from(glyph.width) * usize::from(glyph.height) * 4
                    || !rgba
                        .chunks_exact(usize::from(glyph.width) * 4)
                        .any(|row| row[row.len() - 1] != 0) =>
            {
                return Err(EngineError::Layout(
                    "invalid RGBA dimensions or trailing transparency".into(),
                ));
            }
            Ink::DenseRgba(rgba)
                if glyph.width * DENSITY > 256
                    || glyph.texture_height() * DENSITY > 256
                    || rgba.len()
                        != usize::from(glyph.width * DENSITY)
                            * usize::from(glyph.height * DENSITY)
                            * 4
                    || !rgba
                        .chunks_exact(usize::from(glyph.width * DENSITY) * 4)
                        .any(|row| {
                            row.as_chunks::<4>()
                                .0
                                .iter()
                                .rev()
                                .take(usize::from(DENSITY))
                                .any(|px| px[3] != 0)
                        }) =>
            {
                return Err(EngineError::Layout("invalid dense RGBA texture".into()));
            }
            Ink::Sprite(name)
                if !self.sprites.get(name).is_some_and(|mask| {
                    mask.width == glyph.width && mask.height == glyph.height
                }) =>
            {
                return Err(EngineError::MissingGlyph(name.clone()));
            }
            _ => {}
        }
        let code = char::from_u32(GLYPH_START + self.glyphs.len() as u32)
            .ok_or_else(|| EngineError::Layout("code point".into()))?;
        let advance = glyph
            .advance()
            .ok_or_else(|| EngineError::MissingGlyph(format!("{:?}", glyph.ink)))?;
        Arc::make_mut(&mut self.index).insert(&glyph, code, advance);
        self.glyphs.push(glyph);
        Ok((code, advance))
    }
    /// Return coverage at logical resolution, borrowing existing masks when possible.
    pub fn alpha<'source>(&'source self, glyph: &'source Glyph) -> Cow<'source, [u8]> {
        let mut pixels: Cow<'_, [u8]> = match &glyph.ink {
            Ink::Coverage(value) => Cow::Owned(vec![
                *value;
                usize::from(glyph.width)
                    * usize::from(glyph.height)
            ]),
            Ink::Hit => {
                let mut pixels = vec![0; usize::from(glyph.width) * usize::from(glyph.height)];
                if glyph.width > 1 {
                    pixels[usize::from(glyph.width) - 2] = 1;
                }
                Cow::Owned(pixels)
            }
            Ink::Mask(alpha) => Cow::Borrowed(alpha),
            Ink::RoundEdge { right } => Cow::Owned(round_edge(glyph.width, glyph.height, *right)),
            Ink::Dense(data) => Cow::Owned(reduce(glyph.width * DENSITY, data, |alpha| *alpha)),
            Ink::Solid => Cow::Owned(vec![
                255;
                usize::from(glyph.width) * usize::from(glyph.height)
            ]),
            Ink::Sprite(name) => Cow::Borrowed(
                self.sprites
                    .get(name)
                    .map_or(&[], |mask| mask.alpha.as_slice()),
            ),
            Ink::Rgba(rgba) => Cow::Owned(rgba.as_chunks::<4>().0.iter().map(|px| px[3]).collect()),
            Ink::DenseRgba(rgba) => Cow::Owned(reduce(
                glyph.width * DENSITY,
                rgba.as_chunks::<4>().0,
                |px| px[3],
            )),
        };
        let size = usize::from(glyph.width) * usize::from(glyph.texture_height());
        if pixels.len() != size {
            pixels.to_mut().resize(size, 0);
        }
        pixels
    }
    /// Return the horizontal advance of a registered character when known.
    pub fn advance(&self, code: char) -> Option<i32> {
        if let Some(glyph) = self.lookup(code) {
            return glyph.advance();
        }
        positioning::advance(code)
    }
}

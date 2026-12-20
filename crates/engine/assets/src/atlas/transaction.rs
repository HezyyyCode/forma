use super::Atlas;
use crate::{
    GLYPH_START, Glyph, GlyphIndex, Image, Ink, Mask, MaterialId, SamplePixels, SliceKey,
    SlicePart, positioning,
};
use forma_model::EngineError;
use std::sync::Arc;

/// A batch of glyph and resource changes rolled back if compilation fails.
pub struct GlyphTransaction<'atlas> {
    tiles_start: usize,
    sampling_start: usize,
    frames: usize,
    committed: bool,
    sampled: Vec<usize>,
    atlas: &'atlas mut Atlas,
    start: usize,
    recipes: Vec<SliceKey>,
    material_start: usize,
    value_start: usize,
    object_start: usize,
    vector_start: crate::VectorSupport,
}

impl GlyphTransaction<'_> {
    /// Charge one uncached animation recipe.
    /// # Errors
    /// Reports the offending resource when the transaction limit is exhausted.
    pub fn charge_frame(&mut self, name: &str) -> Result<(), EngineError> {
        let limit = self.atlas.frame_limit.unwrap_or(4096);
        self.frames += 1;
        if self.frames > limit {
            return Err(EngineError::ImageBudget {
                resource: name.into(),
                actual: self.frames,
                limit,
            });
        }
        Ok(())
    }
    /// Borrow the index including changes made in this transaction.
    pub fn index(&self) -> &GlyphIndex {
        self.atlas.index()
    }

    /// Accumulate carrier fonts needed by projected scenes, rolling them back on error.
    ///
    /// # Errors
    ///
    /// Reports an atlas that cannot add the requested vector carriers.
    pub fn require_vectors(&mut self, requested: crate::VectorSupport) -> Result<(), EngineError> {
        let mut support = self.atlas.index.vector_support;
        support.hud |= requested.hud;
        support.world |= requested.world;
        support.dialog |= requested.dialog;
        if support != self.atlas.index.vector_support {
            self.atlas.enable_vectors(support)?;
        }
        Ok(())
    }

    /// Keep the glyph's pixels for later compositing.
    ///
    /// # Errors
    ///
    /// Rejects an unknown character or unavailable composition sample.
    pub fn retain_sample(&mut self, code: char) -> Result<(), EngineError> {
        let sample = self.atlas.index.sample(code)?;
        if sample.uniform.is_some() || sample.solid || sample.pixels.is_some() {
            return Ok(());
        }
        if self.atlas.sealed {
            return Err(EngineError::MissingGlyph("composition sample".into()));
        }
        let glyph = self
            .atlas
            .lookup(code)
            .ok_or_else(|| EngineError::MissingGlyph(format!("U+{:04X}", u32::from(code))))?;
        let pixels = match &glyph.ink {
            Ink::Rgba(data) => SamplePixels::Rgba(Arc::clone(data)),
            Ink::Mask(data) => SamplePixels::Alpha(Arc::clone(data)),
            Ink::DenseRgba(_) => SamplePixels::Rgba(Arc::from(self.atlas.logical_rgba(glyph))),
            _ => {
                let size = usize::from(glyph.width) * usize::from(glyph.height);
                SamplePixels::Alpha(Arc::from(&self.atlas.alpha(glyph)[..size]))
            }
        };
        let position = (u32::from(code) - GLYPH_START) as usize;
        Arc::make_mut(&mut self.atlas.index).samples[position].pixels = Some(pixels);
        self.sampled.push(position);
        Ok(())
    }
    /// Find or allocate a HUD material identifier.
    ///
    /// # Errors
    ///
    /// Reports invalid material settings or exhausted material capacity.
    pub fn material(&mut self, material: positioning::Material) -> Result<MaterialId, EngineError> {
        if self.atlas.sealed || self.atlas.index.materials.contains(&material) {
            return self.atlas.index.material(material);
        }
        material.validate()?;
        let id = MaterialId::try_from(self.atlas.index.materials.len())?;
        Arc::make_mut(&mut self.atlas.index)
            .materials
            .push(material);
        Ok(id)
    }
    /// Collect a geometry template once, without changing a sealed pack.
    pub fn object_template(&mut self, template: positioning::ObjectTemplate) {
        let index = &mut self.atlas.index;
        if !self.atlas.sealed
            && template.valid()
            && index.objects.len() < positioning::ObjectTemplate::LIMIT
            && !index.objects.contains(&template)
        {
            Arc::make_mut(index).objects.push(template);
        }
    }
    /// Register an optional GPU template. Missing templates use host drawing.
    pub fn value_template(&mut self, paint: forma_model::ValuePaint) {
        let index = &mut self.atlas.index;
        if !self.atlas.sealed
            && index.values.len() < positioning::VALUE_LIMIT
            && !index.values.contains(&paint)
        {
            Arc::make_mut(index).values.push(paint);
        }
    }
    /// Look up an existing recipe for a scaled or clipped asset.
    pub fn recipe(&self, key: &SliceKey) -> Option<&[SlicePart]> {
        self.atlas.index.recipe(key)
    }
    /// Retain all samples needed to composite a previously compiled image.
    /// # Errors
    /// Reports missing recipes and unavailable glyphs.
    pub fn retain_recipe(&mut self, key: &SliceKey) -> Result<(), EngineError> {
        let parts = self
            .recipe(key)
            .ok_or(EngineError::InvalidState("missing image recipe"))?
            .to_vec();
        for part in parts {
            self.retain_sample(part.2)?;
        }
        Ok(())
    }
    /// Associate a validated sequence of glyph placements with a slice.
    ///
    /// # Errors
    ///
    /// Rejects missing glyphs, invalid placements or conflicting recipes.
    pub fn record(&mut self, key: SliceKey, parts: Vec<SlicePart>) -> Result<(), EngineError> {
        if self.atlas.sealed {
            return Err(EngineError::MissingGlyph(format!("slice {:?}", key.source)));
        }
        self.atlas.index.validate_slice(&key)?;
        key.validate_parts(&parts, |code| {
            let glyph = self.atlas.lookup(code)?;
            Some((glyph.width, glyph.height, glyph.placement, glyph.advance()?))
        })?;
        let std::collections::btree_map::Entry::Vacant(entry) =
            Arc::make_mut(&mut self.atlas.index).slices.entry(key)
        else {
            return Err(EngineError::Layout("duplicate slice".into()));
        };
        self.recipes.push(entry.key().clone());
        entry.insert(parts);
        Ok(())
    }
    /// Borrow a registered physical sprite mask.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::MissingGlyph`] for an unknown name.
    pub fn sprite(&self, name: &str) -> Result<&Mask, EngineError> {
        self.atlas.sprite(name)
    }

    /// Borrow the density and pixels of a registered image.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::MissingGlyph`] for an unknown name.
    pub fn image(&self, name: &str) -> Result<(u16, &Image), EngineError> {
        self.atlas.image(name)
    }

    /// Intern a glyph and return its character and advance in this transaction.
    ///
    /// # Errors
    ///
    /// Propagates glyph validation, lookup and capacity failures.
    pub fn intern_measured(&mut self, glyph: Glyph) -> Result<(char, i32), EngineError> {
        self.atlas.intern_measured(glyph)
    }

    /// Intern a glyph and return the character allocated to it.
    ///
    /// # Errors
    ///
    /// Propagates glyph validation, lookup and capacity failures.
    pub fn intern(&mut self, glyph: Glyph) -> Result<char, EngineError> {
        self.atlas.intern(glyph)
    }
}

impl Drop for GlyphTransaction<'_> {
    fn drop(&mut self) {
        // A successful or read-only transaction has nothing to roll back.
        // Do not detach a published index for such a transaction.
        if self.committed
            || (self.tiles_start == self.atlas.index.tiles.order.len()
                && self.sampling_start == self.atlas.index.sampling.len()
                && self.start == self.atlas.glyphs.len()
                && self.object_start == self.atlas.index.objects.len()
                && self.value_start == self.atlas.index.values.len()
                && self.material_start == self.atlas.index.materials.len()
                && self.vector_start == self.atlas.index.vector_support
                && self.sampled.is_empty()
                && self.recipes.is_empty())
        {
            return;
        }
        let index = Arc::make_mut(&mut self.atlas.index);
        for &position in &self.sampled {
            index.samples[position].pixels = None;
        }
        index.tiles.truncate(self.tiles_start);
        index.sampling.truncate(self.sampling_start);
        index.samples.truncate(self.start);
        index.values.truncate(self.value_start);
        index.objects.truncate(self.object_start);
        index.materials.truncate(self.material_start);
        index.vector_support = self.vector_start;
        for key in &self.recipes {
            index.slices.remove(key);
        }
        for glyph in self.atlas.glyphs.drain(self.start..) {
            index.remove(glyph);
        }
    }
}

impl Atlas {
    /// Run a batch of atlas edits, committing only on success.
    ///
    /// # Errors
    ///
    /// Returns the closure's error after rolling back its pending changes.
    pub fn transaction<T>(
        &mut self,
        build: impl FnOnce(&mut GlyphTransaction<'_>) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        let mut transaction = GlyphTransaction {
            tiles_start: self.index.tiles.order.len(),
            sampling_start: self.index.sampling.len(),
            frames: 0,
            committed: false,
            sampled: Vec::new(),
            material_start: self.index.materials.len(),
            value_start: self.index.values.len(),
            object_start: self.index.objects.len(),
            vector_start: self.index.vector_support,
            recipes: Vec::new(),
            start: self.glyphs.len(),
            atlas: self,
        };
        let result = build(&mut transaction);
        transaction.committed = result.is_ok();
        result
    }
}

impl GlyphTransaction<'_> {
    /// Declare an editable material or a flat line offset used by sampled images.
    /// # Errors
    /// Reports unsupported sealed targets or exhausted glyph capacity.
    pub fn require_sampling(
        &mut self,
        placement: crate::SamplingTarget,
    ) -> Result<(), EngineError> {
        if matches!(placement,crate::SamplingTarget::Hud(id) if self.index().material_at(id).is_none())
        {
            return Err(EngineError::Field("unknown sampling material".into()));
        }
        if self.index().sampling.contains(&placement) {
            return Ok(());
        }
        if self.atlas.sealed {
            return Err(EngineError::MissingGlyph("sampling target".into()));
        }
        if self.index().has_runtime_images() {
            self.prepare_sampling(placement)?;
        }
        Arc::make_mut(&mut self.atlas.index)
            .sampling
            .push(placement);
        Ok(())
    }
    pub(super) fn activate_sampling(&mut self) -> Result<(), EngineError> {
        for i in 0..self.index().sampling.len() {
            self.prepare_sampling(self.index().sampling[i])?;
        }
        Ok(())
    }
    /// Declare a rectangle palette in the active transaction.
    /// # Errors
    /// Rejects invalid material identifiers or line offsets.
    pub fn require_tiles(
        &mut self,
        placement: crate::GlyphPlacement,
        set: crate::TileSet,
    ) -> Result<(), EngineError> {
        if matches!(placement, crate::GlyphPlacement::Flat(10..)) {
            return Err(EngineError::Field("invalid tile offset".into()));
        }
        for g in set.glyphs(placement) {
            self.intern(g)?;
        }
        Ok(())
    }
    fn prepare_sampling(&mut self, placement: crate::SamplingTarget) -> Result<(), EngineError> {
        for glyph in crate::index::sampling_glyphs(placement) {
            let code = self.intern(glyph)?;
            self.retain_sample(code)?;
        }
        Ok(())
    }
}

//! Build-time declarations for one resource pack, independent of Pumpkin.
use crate::{
    CanvasFrame, CustomLayout, HudPlacement, NativeDialogFrame, NativeDialogSpec, WorldPanelFrame,
};
use forma_assets::{Atlas, Image, Mask, PixelRegistration, VectorSupport};
use forma_layout::{Engine, FontBook};
use forma_model::{EngineError, ImageRef, Node, Profile, Resolved};
use std::{collections::BTreeMap, convert::Infallible};

/// Collect resources and compile views until the catalog is sealed.
pub struct Catalog {
    atlas: Atlas,
    fonts: FontBook,
    layouts: BTreeMap<&'static str, &'static (dyn CustomLayout + Sync)>,
}
impl Catalog {
    /// Start a pack catalog with a locale and optional baked fonts.
    ///
    /// # Errors
    ///
    /// Reports invalid font data if a font collection was supplied.
    pub fn new(
        locale: &str,
        fonts: impl IntoIterator<Item = Vec<u8>>,
    ) -> Result<Self, EngineError> {
        Self::with_native_fonts(locale, fonts, forma_assets::NativeFonts::default())
    }
    /// Create a catalog bound to the supplied client fonts.
    /// # Errors
    /// Returns a font parsing error for malformed baked fonts.
    pub fn with_native_fonts(
        locale: &str,
        fonts: impl IntoIterator<Item = Vec<u8>>,
        native: forma_assets::NativeFonts,
    ) -> Result<Self, EngineError> {
        Ok(Self {
            atlas: Atlas::with_native_fonts(native),
            fonts: FontBook::new(locale, fonts)?,
            layouts: BTreeMap::new(),
        })
    }
    /// Borrow the underlying atlas to register additional resources.
    pub fn assets(&mut self) -> &mut Atlas {
        &mut self.atlas
    }
    /// Set the budget for extra animation recipes per transaction.
    pub fn set_image_frame_budget(&mut self, limit: usize) {
        self.atlas.set_image_frame_budget(limit);
    }
    /// Associate a custom layout implementation with its declaration name.
    pub fn layout(
        &mut self,
        name: &'static str,
        layout: &'static (dyn CustomLayout + Sync),
    ) -> &mut Self {
        self.layouts.insert(name, layout);
        self
    }
    /// Register an alpha mask and return its typed reference.
    ///
    /// # Errors
    ///
    /// Rejects invalid namespace or key components, duplicate names and malformed masks.
    pub fn sprite(
        &mut self,
        namespace: &str,
        key: &str,
        mask: impl Into<PixelRegistration<Mask>>,
    ) -> Result<forma_model::SpriteRef, EngineError> {
        let name = qualified_name(namespace, key)?;
        self.atlas.register_mask(name, mask)
    }
    /// Register a bitmap matching its logical declaration.
    /// # Errors
    /// Rejects invalid dimensions or duplicate resources.
    pub fn image(
        &mut self,
        target: &ImageRef,
        image: impl Into<PixelRegistration<Image>>,
    ) -> Result<(), EngineError> {
        self.atlas.register_image(target, image)
    }
    /// Enable vector carriers for the selected presentation modes.
    ///
    /// # Errors
    ///
    /// Reports an atlas that cannot accept the requested carriers.
    pub fn vectors(&mut self, support: VectorSupport) -> Result<(), EngineError> {
        self.atlas.enable_vectors(support)
    }
    /// Resolve a decorative subtree once, using local coordinates and the same
    /// fonts as the consuming surfaces. Actual placements still collect glyphs.
    ///
    /// # Errors
    ///
    /// Propagates compilation and registration errors for invalid or duplicate layers.
    pub fn static_layer(
        &mut self,
        target: &forma_model::StaticLayerRef,
        root: Node<Infallible>,
    ) -> Result<(), EngineError> {
        let views = self.views();
        let layer = views
            .engine
            .compile_layer(target, root, views.atlas.index())?;
        self.atlas.register_layer(target, layer)
    }

    /// Borrow the catalog to compile representative surface declarations.
    pub fn views(&mut self) -> Views<'_> {
        let mut engine = Engine::new(&self.fonts);
        engine.native_fonts = self.atlas.index().native_fonts().clone();
        for (&name, &layout) in &self.layouts {
            engine.custom.insert(name.into(), layout);
        }
        Views {
            engine,
            atlas: &mut self.atlas,
        }
    }
    /// Store the prepared text catalog, seal the atlas and return it.
    ///
    /// # Errors
    ///
    /// Reports invalid paragraphs or an atlas sealed before text registration.
    pub fn finish(mut self) -> Result<Atlas, EngineError> {
        self.atlas.set_text(self.fonts.into_catalog())?;
        self.atlas.seal();
        Ok(self.atlas)
    }
}

fn qualified_name(namespace: &str, key: &str) -> Result<String, EngineError> {
    if [namespace, key]
        .into_iter()
        .any(|s| s.is_empty() || s.contains(':'))
    {
        return Err(EngineError::Field(
            "expected a sprite namespace and key".into(),
        ));
    }
    Ok(format!("{namespace}:{key}"))
}

/// A catalog pass that collects resources across multiple surfaces.
pub struct Views<'a> {
    /// Layout engine configured with the catalog's fonts and registered layouts.
    pub engine: Engine<'a>,
    atlas: &'a mut Atlas,
}
impl Views<'_> {
    /// Register additional resources using the exact same font and layout configuration.
    ///
    /// # Errors
    ///
    /// Propagates any error returned by the supplied hook.
    pub fn collect(
        &mut self,
        hook: impl FnOnce(&Engine<'_>, &mut Atlas) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        hook(&self.engine, self.atlas)
    }
    /// Collect the resources for a screen.
    ///
    /// # Errors
    ///
    /// Propagates layout, resource and budget errors from [`CanvasFrame::compile`].
    pub fn screen<A>(&mut self, view: impl Into<Resolved<A>>) -> Result<(), EngineError> {
        CanvasFrame::compile(&self.engine, self.atlas, view).map(drop)
    }
    /// Place a passive HUD layer before collecting its resources.
    ///
    /// # Errors
    ///
    /// Reports invalid placement or canvas compilation failures.
    pub fn hud(&mut self, layout: HudPlacement, view: Node<Infallible>) -> Result<(), EngineError> {
        self.screen(layout.place(view)?)
    }
    /// Collect the glyphs and interaction regions needed by a native dialog.
    ///
    /// # Errors
    ///
    /// Reports invalid dialog settings, unreachable actions or drawing errors.
    pub fn native_dialog<A>(&mut self, dialog: NativeDialogSpec<A>) -> Result<(), EngineError> {
        NativeDialogFrame::compile(&self.engine, self.atlas, dialog).map(drop)
    }
    /// Collect resources for a world panel at the given logical size.
    ///
    /// # Errors
    ///
    /// Propagates layout, glyph and budget errors from [`WorldPanelFrame::compile`].
    pub fn world_panel<A>(
        &mut self,
        profile: Profile,
        view: impl Into<Resolved<A>>,
    ) -> Result<(), EngineError> {
        WorldPanelFrame::compile(&self.engine, self.atlas, profile, view).map(drop)
    }
}

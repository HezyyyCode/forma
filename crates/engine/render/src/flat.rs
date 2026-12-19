use crate::{
    Engine,
    composite::{Raster, VisibleAction},
    plan::RenderPlan,
};
use forma_assets::{Glyph, GlyphIndex, GlyphPlacement, GlyphTransaction, Ink, RunFont};
use forma_font_compiler::{
    FlatMetrics, GlyphStream, RecipeRecorder, StampKind, TILE_SIZES, tile_rect,
};
use forma_model::{Bindings, EngineError, Profile};
use forma_scene::{Hit, Projection};

use std::sync::Arc;

/// Apply surface capabilities once, before compilation or rendering.
/// Keep the sources used by patches consistent with the initial hit list.
pub(super) fn project<A>(
    engine: &Engine<'_>,
    profile: Profile,
    view: impl Into<forma_model::Resolved<A>>,
    capabilities: forma_model::Capabilities,
) -> Result<(Projection, Bindings<A>), EngineError> {
    let (tree, actions) = view.into().into_shared_parts();
    capabilities.validate(&tree)?;
    let mut engine = engine.clone();
    engine.surface = Some(capabilities);
    let scene = if capabilities.tooltip {
        engine.project_with_tooltips(&tree, profile)?
    } else {
        engine.project(&tree, profile)?
    };
    Ok((scene, actions))
}

#[derive(Clone, Debug)]
pub(super) struct DialogPlan {
    base: Arc<GlyphStream>,
    native: Arc<[forma_font_compiler::Stamp]>,
    pub scene: Option<RenderPlan>,
    pub exit: Option<Arc<VisibleAction>>,
}

impl DialogPlan {
    pub fn stream(
        &self,
        index: &GlyphIndex,
        profile: Profile,
        targets: &[Hit],
        previous: Option<&GlyphStream>,
    ) -> Result<Arc<GlyphStream>, EngineError> {
        let raster = self
            .scene
            .as_ref()
            .map(|plan| Raster::flat(plan, index, &self.native))
            .transpose()?;
        if let Some(exit) = &self.exit {
            let target = targets
                .iter()
                .find(|target| target.area.key == exit.key.as_str())
                .ok_or_else(|| EngineError::Unreachable(exit.key.to_string()))?;
            exit.validate(index, target, raster.as_ref())?;
        }
        match raster {
            Some(overlay) => append(
                index,
                profile,
                FlatMetrics::Dialog,
                &self.base,
                &overlay,
                self.exit.is_some(),
                previous,
            )
            .map(Arc::new),
            None => Ok(Arc::clone(&self.base)),
        }
    }
}

pub(super) fn append(
    index: &GlyphIndex,
    profile: Profile,
    metrics: FlatMetrics,
    base: &GlyphStream,
    overlay: &Raster<'_>,
    exact: bool,
    previous: Option<&GlyphStream>,
) -> Result<GlyphStream, EngineError> {
    let mut rows = Vec::new();
    for step in [1, 2, 4, 8] {
        rows.clear();
        let mut count = base.glyphs + overlay.native.len();
        let result = overlay
            .spans(step, |rect, color, alpha, _| {
                tile_rect(rect, |tile| {
                    count += 1;
                    profile.check_budget("flat tiles", count, profile.budget.glyphs)?;
                    rows.push((tile.top / i32::from(metrics.stride()), tile, alpha, color));
                    Ok(())
                })
            })
            .and_then(|()| {
                rows.sort_unstable_by_key(|(row, tile, ..)| (*row, tile.left, tile.top));
                forma_font_compiler::append_rows_reusing(
                    index,
                    profile,
                    base.clone(),
                    metrics,
                    rows.iter()
                        .map(|&(_, tile, alpha, color)| (tile, alpha, color)),
                    &overlay.native,
                    previous,
                )
            });
        if !matches!(result, Err(EngineError::Budget { .. })) || exact || step == 8 {
            return result;
        }
    }
    Err(EngineError::InvalidState("no flat sampling step"))
}

fn composite_prefix(projection: &Projection, live: bool) -> bool {
    !projection.layers.is_empty()
        && !live
        && projection
            .static_prefix()
            .items()
            .iter()
            .any(|item| matches!(item.op, forma_scene::DrawOp::Vector { .. }))
}

pub(super) fn compile(
    atlas: &mut GlyphTransaction<'_>,
    projection: &mut Projection,
    key: Option<forma_model::NodeId>,
) -> Result<DialogPlan, EngineError> {
    let skip_prefix = composite_prefix(projection, key.is_some());
    let mut native = Vec::new();
    let deferred = (!projection.layers.is_empty()).then_some(&mut native);
    let mut trace = Vec::new();
    let base = Arc::new(if skip_prefix {
        GlyphStream::default()
    } else {
        let batch = projection.static_prefix();
        let sample = if let Some(key) = &key {
            let target = projection
                .targets
                .iter()
                .find(|target| target.area.key == key.as_str())
                .ok_or_else(|| EngineError::Unreachable(key.to_string()))?;
            Some((target.area.bounds, &mut trace))
        } else {
            None
        };
        forma_font_compiler::compile_dialog_base(atlas, batch, sample, deferred)?
    });
    let exit = key
        .map(|key| VisibleAction::new(projection, key, atlas.index(), trace).map(Arc::new))
        .transpose()?;
    if let Some(exit) = &exit {
        for (_, stamp) in &exit.ink {
            if matches!(stamp.font, RunFont::Ui | RunFont::Hud)
                && let StampKind::Char(code) = stamp.kind
            {
                atlas.retain_sample(code)?;
            }
        }
    }
    let scene = compile_layers(atlas, projection, FlatMetrics::Dialog, skip_prefix)?;
    Ok(DialogPlan {
        base,
        native: native.into(),
        scene,
        exit,
    })
}

pub(super) fn compile_layers(
    atlas: &mut GlyphTransaction<'_>,
    projection: &mut Projection,
    metrics: FlatMetrics,
    skip_prefix: bool,
) -> Result<Option<RenderPlan>, EngineError> {
    if projection.layers.is_empty() {
        return Ok(None);
    }
    let moving_hits = projection
        .sources
        .iter()
        .any(|source| source.layer.is_some());
    for row in 0..metrics.stride() {
        for width in TILE_SIZES {
            for height in TILE_SIZES {
                for ink in [
                    Ink::Solid,
                    Ink::Coverage(64),
                    Ink::Coverage(128),
                    Ink::Coverage(192),
                    Ink::Hit,
                ] {
                    if ink == Ink::Hit && (metrics != FlatMetrics::Dialog || !moving_hits) {
                        continue;
                    }
                    let top = if ink == Ink::Hit {
                        row + metrics.stride()
                    } else {
                        row
                    };
                    atlas.intern(Glyph {
                        ink,
                        width,
                        height,
                        placement: GlyphPlacement::Flat(top),
                    })?;
                }
            }
        }
    }
    let mut recorder = RecipeRecorder::collect(atlas, projection.layout.profile);
    layers(&mut recorder, projection, skip_prefix).map(Some)
}

fn layers(
    recorder: &mut RecipeRecorder<'_, '_>,
    projection: &mut Projection,
    skip_prefix: bool,
) -> Result<RenderPlan, EngineError> {
    let prefix = if skip_prefix {
        0
    } else {
        projection.static_prefix().span_count()
    };
    RenderPlan::build(recorder, projection, crate::plan::Output::Flat { prefix })
}

pub(super) fn render_layers(
    index: &GlyphIndex,
    projection: &mut Projection,
    skip_prefix: bool,
) -> Result<Option<RenderPlan>, EngineError> {
    if projection.layers.is_empty() {
        return Ok(None);
    }
    let mut recorder = RecipeRecorder::read(index, projection.layout.profile);
    layers(&mut recorder, projection, skip_prefix).map(Some)
}

pub(super) fn render(
    index: &GlyphIndex,
    projection: &mut Projection,
    key: Option<forma_model::NodeId>,
) -> Result<DialogPlan, EngineError> {
    let skip_prefix = composite_prefix(projection, key.is_some());
    let mut native = Vec::new();
    let deferred = (!projection.layers.is_empty()).then_some(&mut native);
    let mut trace = Vec::new();
    let base = Arc::new(if skip_prefix {
        GlyphStream::default()
    } else {
        let batch = projection.static_prefix();
        forma_font_compiler::render_dialog_base(
            index,
            batch,
            key.is_some().then_some(&mut trace),
            deferred,
        )?
    });
    let exit = key
        .map(|key| VisibleAction::new(projection, key, index, trace).map(Arc::new))
        .transpose()?;
    let scene = render_layers(index, projection, skip_prefix)?;
    Ok(DialogPlan {
        base,
        native: native.into(),
        scene,
        exit,
    })
}

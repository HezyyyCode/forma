//! State changes swap fragments, never hit shapes, actions or layout.
use super::{Fragment, FramePatch, RenderPlan};
use crate::motion::{Interpolate, Rgb};
use forma_assets::GlyphIndex;
use forma_font_compiler::RecipeRecorder;
use forma_model::{EngineError, ImageSource, Motion, Rect};
use forma_scene::{DrawOp, Primitive};
use forma_scene::{SmolStr, StatePaint};
use std::time::Duration;
use std::{collections::BTreeMap, sync::Arc};

pub(super) type Active = [Option<SmolStr>; 3];
#[derive(Debug, Clone)]
pub(super) enum Alternative {
    Tint(u32),
    Paint(Box<Fragment>),
}
#[derive(Debug, Clone)]
struct Part {
    key: SmolStr,
    timing: Motion,
    sprites: Box<[(u8, Arc<Sheet>)]>,
    base: Fragment,
    index: usize,
    slots: [u8; 8],
    variants: Box<[(Alternative, u8)]>,
}
impl Part {
    fn paint(&self, slot: u8) -> (Fragment, u8) {
        let mut alt = self.base.clone();
        let mut alpha = 255;
        if let Some(slot) = slot.checked_sub(1) {
            let (paint, value) = &self.variants[usize::from(slot)];
            alpha = *value;
            match paint {
                Alternative::Paint(fragment) => alt.clone_from(fragment),
                Alternative::Tint(rgb) => {
                    let mut stamps = alt.recipe.0.clone();
                    for stamp in &mut stamps {
                        stamp.color = *rgb;
                    }
                    alt.recipe = Arc::new(forma_font_compiler::GlyphRecipe(stamps));
                    alt.vectors = None;
                }
            }
        }
        (alt, alpha)
    }
}
#[derive(Debug, Clone, Default)]
pub(super) struct States {
    owners: Option<Arc<BTreeMap<SmolStr, Vec<Part>>>>,
    active: Option<Box<Active>>,
    opacity: BTreeMap<usize, u8>,
    tips: Option<Arc<BTreeMap<SmolStr, Tip>>>,
    playback: Option<Box<Playback>>,
}
impl States {
    pub(super) fn insert(
        &mut self,
        state: &StatePaint,
        key: &str,
        index: usize,
        base: Fragment,
        variants: Vec<(Alternative, u8)>,
        clip: Rect,
    ) {
        Arc::make_mut(self.owners.get_or_insert_with(Arc::default))
            .entry(state.owner.as_str().into())
            .or_default()
            .push(Part {
                key: key.into(),
                timing: state.transition,
                sprites: state
                    .sprites
                    .iter()
                    .filter_map(|(slot, src)| {
                        let items = &state.alternatives[usize::from(*slot) - 1].0;
                        Sheet::new(items, std::slice::from_ref(src), clip)
                            .map(|sheet| (*slot, sheet))
                    })
                    .collect(),
                base,
                index,
                slots: state.slots,
                variants: variants.into_boxed_slice(),
            });
    }
}

#[derive(Clone, Debug)]
pub(super) struct Update {
    active: Active,
    tip: Option<SmolStr>,
    now: Duration,
    resume: Option<Box<Resume>>,
}

// A rebuild can renumber every fragment. Only associate clocks through control
// identity and stable part keys, and always paint with the new frame's geometry.
#[derive(Clone, Debug, Default)]
struct Resume {
    active: Active,
    fades: BTreeMap<usize, Arc<Fade>>,
    sheets: BTreeMap<usize, Duration>,
    tip: Option<(SmolStr, Duration)>,
}
fn mask(active: &Active, key: &SmolStr) -> usize {
    active.iter().enumerate().fold(0, |v, (bit, k)| {
        v | usize::from(k.as_ref() == Some(key)) << bit
    })
}
#[derive(Clone, Debug, Default)]
struct Tip {
    clips: Vec<(String, Arc<forma_model::Animation>, forma_model::Layer)>,
    images: Vec<(usize, Arc<Sheet>)>,
}
#[derive(Debug)]
struct Sheet {
    items: Box<[Primitive]>,
    images: Vec<(usize, ImageSource)>,
    clip: Rect,
}
impl Sheet {
    fn new(items: &[Primitive], sources: &[ImageSource], clip: Rect) -> Option<Arc<Self>> {
        let mut images = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let DrawOp::Image {
                name,
                source: Some(crop),
                ..
            } = &item.op
            else {
                continue;
            };
            if let Some(src) = sources.iter().find(|src| {
                matches!(src, ImageSource::Animated { sheet, fps: 1.., .. } if sheet.name.as_ref() == name)
                    && src.frames().and_then(|mut f| f.next()) == Some(*crop)
            }) {
                images.push((i, src.clone()));
            }
        }
        (!images.is_empty()).then(|| {
            Arc::new(Self {
                items: items.into(),
                images,
                clip,
            })
        })
    }
    fn sample(
        &self,
        elapsed: Duration,
        recorder: &mut RecipeRecorder<'_, '_>,
        layer: usize,
    ) -> Result<(Fragment, Duration), EngineError> {
        let mut items = self.items.to_vec();
        let mut delay = Duration::MAX;
        for (i, sheet) in &self.images {
            let ImageSource::Animated { fps, .. } = sheet else {
                continue;
            };
            let fps = u128::from(*fps);
            let phase = elapsed.as_nanos() * fps;
            let mut frames = sheet
                .frames()
                .ok_or(EngineError::InvalidState("invalid animation grid"))?;
            let at = (phase / 1_000_000_000 % frames.len() as u128) as usize;
            if let DrawOp::Image { source, .. } = &mut items[*i].op {
                *source = frames.nth(at);
            }
            delay = delay.min(Duration::from_nanos(
                (1_000_000_000 - phase % 1_000_000_000).div_ceil(fps) as u64,
            ));
        }
        Ok((
            recorder.alternative(|r| Fragment::record(r, layer, &items, self.clip))?,
            delay,
        ))
    }
}
#[derive(Clone, Debug)]
struct Fade {
    from: Arc<forma_font_compiler::GlyphRecipe>,
    to: Fragment,
    alpha: [u8; 2],
    start: Duration,
    timing: Motion,
}
impl Fade {
    fn sample(&self, now: Duration) -> (Fragment, u8, bool) {
        let t = now.saturating_sub(self.start).as_secs_f64() * 1000.
            / f64::from(self.timing.duration_ms);
        if t >= 1. {
            return (self.to.clone(), self.alpha[1], true);
        }
        let p = self.timing.easing.apply(t);
        let mut result = self.to.clone();
        if self.from != result.recipe {
            let mut stamps = result.recipe.0.clone();
            for (a, b) in self.from.0.iter().zip(&mut stamps) {
                b.color = Rgb(a.color).mix(Rgb(b.color), p).0;
            }
            result.recipe = Arc::new(forma_font_compiler::GlyphRecipe(stamps));
            result.vectors = None;
        }
        (
            result,
            f64::from(self.alpha[0])
                .mix(f64::from(self.alpha[1]), p)
                .round()
                .clamp(0., 255.) as u8,
            false,
        )
    }
}
fn compatible(a: &Fragment, b: &Fragment) -> bool {
    a.recipe.0.len() == b.recipe.0.len()
        && a.recipe.0.iter().zip(&b.recipe.0).all(|(a, b)| {
            a.left == b.left
                && a.top == b.top
                && a.kind == b.kind
                && a.font == b.font
                && a.style == b.style
                && a.advance == b.advance
        })
}
#[derive(Clone, Debug, Default)]
struct Playback {
    tip: Option<(SmolStr, Duration)>,
    fades: BTreeMap<usize, Arc<Fade>>,
    sheets: BTreeMap<usize, (Arc<Sheet>, Duration)>,
    next: Option<Duration>,
    sampled: Duration,
}
impl States {
    pub(super) fn bind_tip(
        &mut self,
        owner: &str,
        key: &str,
        motion: &forma_scene::TooltipMotion,
        index: usize,
        items: &[Primitive],
        clip: Rect,
    ) {
        let tips = Arc::make_mut(self.tips.get_or_insert_with(Arc::default));
        let tip = tips.entry(owner.into()).or_default();
        if let Some((anim, layer)) = &motion.clip
            && !tip.clips.iter().any(|(k, _, _)| k == key)
        {
            tip.clips.push((key.into(), Arc::clone(anim), *layer));
        }
        if let Some(sheet) = Sheet::new(items, &motion.images, clip) {
            tip.images.push((index, sheet));
        }
    }
}
impl RenderPlan {
    pub(crate) fn has_state(&self, key: &str) -> bool {
        self.states
            .owners
            .as_ref()
            .is_some_and(|m| m.contains_key(key))
    }
    pub(crate) fn next_feedback(&self) -> Option<Duration> {
        self.states.playback.as_ref()?.next
    }
    pub(crate) fn state_patch(
        &self,
        keys: [Option<&str>; 3],
        tip: Option<&str>,
        now: Duration,
    ) -> FramePatch {
        let mut patch = FramePatch::default();
        let next = keys.map(|key| key.filter(|key| self.has_state(key)));
        let tip = tip.filter(|key| {
            self.states
                .tips
                .as_ref()
                .is_some_and(|tips| tips.contains_key(*key))
        });
        let active = self.states.active.as_deref().unwrap_or(&[None, None, None]);
        let play = self.states.playback.as_deref();
        if active.each_ref().map(Option::as_deref) != next
            || play.and_then(|p| p.tip.as_ref().map(|t| t.0.as_str())) != tip
            || play.is_some_and(|p| {
                p.next
                    .is_some_and(|d| now > p.sampled && now.saturating_sub(p.sampled) >= d)
            })
        {
            patch.1 = Some(Box::new(Update {
                active: next.map(|key| key.map(SmolStr::new)),
                tip: tip.map(SmolStr::new),
                now,
                resume: None,
            }));
        }
        patch
    }
    pub(crate) fn last_sample(&self) -> Duration {
        self.states
            .playback
            .as_ref()
            .map_or(Duration::ZERO, |p| p.sampled)
    }

    pub(crate) fn resume_feedback(&self, previous: &Self, patch: &mut FramePatch, now: Duration) {
        if self.states.active.is_some() || self.states.playback.is_some() {
            return;
        }
        let old = &previous.states;
        if old.active.is_none() && old.playback.is_none() {
            return;
        }
        let mut resume = Resume {
            active: old.active.as_deref().cloned().unwrap_or_default(),
            ..Resume::default()
        };
        if let Some(play) = old.playback.as_deref() {
            resume.tip.clone_from(&play.tip);
            if (!play.fades.is_empty() || !play.sheets.is_empty())
                && let (Some(before), Some(after)) = (&old.owners, &self.states.owners)
            {
                for (key, parts) in before.iter() {
                    let Some(current) = after.get(key) else {
                        continue;
                    };
                    for a in parts {
                        let fade = play.fades.get(&a.index);
                        let sheet = play.sheets.get(&a.index);
                        if fade.is_none() && sheet.is_none() {
                            continue;
                        }
                        let Some(b) = current.iter().find(|p| p.key == a.key) else {
                            continue;
                        };
                        if let Some(fade) = fade
                            && fade.timing == b.timing
                        {
                            resume.fades.insert(b.index, Arc::clone(fade));
                        }
                        if let Some((old_sheet, start)) = sheet
                            && b.sprites
                                .iter()
                                .any(|(_, new)| new.images == old_sheet.images)
                        {
                            resume.sheets.insert(b.index, *start);
                        }
                    }
                }
            }
        }
        if patch.1.is_some() || !resume.fades.is_empty() {
            let update = patch.1.get_or_insert_with(|| {
                Box::new(Update {
                    active: Active::default(),
                    tip: None,
                    now,
                    resume: None,
                })
            });
            update.resume = Some(Box::new(resume));
        }
    }

    fn set_part(&mut self, i: usize, part: Fragment, alpha: u8) -> Result<(), EngineError> {
        let layer = part
            .layer
            .ok_or(EngineError::InvalidState("missing state layer"))?;
        self.stamps = self.stamps - self.fragments[i].recipe.0.len() + part.recipe.0.len();
        self.fragments[i] = part;
        if alpha == 255 {
            self.states.opacity.remove(&layer);
        } else {
            self.states.opacity.insert(layer, alpha);
        }
        Ok(())
    }
    pub(super) fn apply_states(
        &mut self,
        index: &GlyphIndex,
        update: Update,
        patch: &mut FramePatch,
    ) -> Result<bool, EngineError> {
        let Update {
            active: next,
            tip,
            now,
            mut resume,
        } = update;
        let mut play = self.states.playback.take().map(|p| *p).unwrap_or_default();
        let changed = self.retarget_controls(&mut play, &next, now, resume.as_deref_mut())?;
        let previous_tip = resume.and_then(|r| r.tip);
        let mut delay = self.update_tip(&mut play, tip, previous_tip, now, patch)?;
        let playing = !play.fades.is_empty() || !play.sheets.is_empty();
        if playing {
            delay = delay.min(self.sample_feedback(index, &mut play, now)?);
        }
        play.sampled = now;
        play.next = (delay != Duration::MAX).then_some(delay);
        if play.next.is_some() || play.tip.is_some() {
            self.states.playback = Some(Box::new(play));
        }
        self.profile
            .check_budget("glyphs", self.stamps, self.profile.budget.glyphs)?;
        Ok(changed || playing)
    }

    fn retarget_controls(
        &mut self,
        play: &mut Playback,
        next: &Active,
        now: Duration,
        mut resume: Option<&mut Resume>,
    ) -> Result<bool, EngineError> {
        let owners = self.states.owners.clone();
        let old_active = self.states.active.take();
        let old = old_active.as_deref().unwrap_or(&[None, None, None]);
        let mut changed = false;
        for (i, key) in old.iter().chain(next).enumerate() {
            let Some(key) = key else { continue };
            if old
                .iter()
                .chain(next)
                .take(i)
                .any(|other| other.as_ref() == Some(key))
            {
                continue;
            }
            let (before, after) = (mask(old, key), mask(next, key));
            if before == after {
                continue;
            }
            let Some(parts) = owners.as_ref().and_then(|o| o.get(key)) else {
                continue;
            };
            for part in parts {
                if part.slots[before] == part.slots[after] {
                    continue;
                }
                let (alt, alpha) = part.paint(part.slots[after]);
                let i = part.index;
                let layer = alt
                    .layer
                    .ok_or(EngineError::InvalidState("missing state layer"))?;
                let previous = self.states.opacity.get(&layer).copied().unwrap_or(255);
                let restored = resume
                    .as_deref_mut()
                    .filter(|r| mask(&r.active, key) == after);
                play.fades.remove(&i);
                play.sheets.remove(&i);
                if let Some((_, sheet)) = part
                    .sprites
                    .iter()
                    .find(|(slot, _)| *slot == part.slots[after])
                {
                    let start = restored
                        .and_then(|r| r.sheets.get(&i).copied())
                        .unwrap_or(now);
                    play.sheets.insert(i, (Arc::clone(sheet), start));
                    self.set_part(i, alt, alpha)?;
                } else if let Some(r) = restored {
                    if let Some(mut fade) = r.fades.remove(&i)
                        && fade.to.recipe == alt.recipe
                        && fade.alpha[1] == alpha
                    {
                        Arc::make_mut(&mut fade).to = alt;
                        play.fades.insert(i, fade);
                    } else {
                        self.set_part(i, alt, alpha)?;
                    }
                } else if part.timing.duration_ms > 0
                    && compatible(&self.fragments[i], &alt)
                    && (previous != alpha || self.fragments[i].recipe != alt.recipe)
                {
                    play.fades.insert(
                        i,
                        Arc::new(Fade {
                            from: Arc::clone(&self.fragments[i].recipe),
                            to: alt,
                            alpha: [previous, alpha],
                            start: now,
                            timing: if after & 4 != 0 {
                                part.timing.duration_ms(part.timing.duration_ms.min(50))
                            } else {
                                part.timing
                            },
                        }),
                    );
                } else {
                    self.set_part(i, alt, alpha)?;
                }
                changed = true;
            }
        }
        if let Some(r) = resume {
            // A fade back to rest has no active owner.
            for (i, mut fade) in std::mem::take(&mut r.fades) {
                if fade.alpha[1] == 255
                    && fade.to.recipe == self.fragments[i].recipe
                    && !play.sheets.contains_key(&i)
                    && !play.fades.contains_key(&i)
                {
                    Arc::make_mut(&mut fade).to = self.fragments[i].clone();
                    play.fades.insert(i, fade);
                }
            }
        }
        if old == next {
            self.states.active = old_active;
        } else if next.iter().any(Option::is_some) {
            self.states.active = Some(Box::new(next.clone()));
        }
        Ok(changed)
    }

    fn update_tip(
        &self,
        play: &mut Playback,
        tip: Option<SmolStr>,
        previous_tip: Option<(SmolStr, Duration)>,
        now: Duration,
        patch: &mut FramePatch,
    ) -> Result<Duration, EngineError> {
        let mut delay = Duration::MAX;
        if play.tip.as_ref().map(|p| &p.0) != tip.as_ref() {
            if let Some((key, _)) = play.tip.take()
                && let Some(old) = self.states.tips.as_ref().and_then(|t| t.get(&key))
            {
                for (i, _) in &old.images {
                    play.sheets.remove(i);
                }
            }
            if let Some(key) = tip
                && let Some(active) = self.states.tips.as_ref().and_then(|t| t.get(&key))
            {
                let start = previous_tip
                    .filter(|(owner, _)| owner == &key)
                    .map_or(now, |(_, start)| start);
                for (i, sheet) in &active.images {
                    play.sheets.insert(*i, (Arc::clone(sheet), start));
                }
                play.tip = Some((key, start));
            }
        }
        if let Some((key, start)) = &play.tip
            && let Some(active) = self.states.tips.as_ref().and_then(|t| t.get(key))
        {
            let elapsed = now.saturating_sub(*start);
            for (path, clip, initial) in &active.clips {
                if !self.bindings.contains_key(path) {
                    continue;
                }
                let mut pose = *initial;
                if let Some(d) = clip.next_change(elapsed) {
                    delay = delay.min(d);
                    clip.sample(elapsed, &mut pose)?;
                }
                *patch = std::mem::take(patch)
                    .transform(path, pose.transform)
                    .opacity(path, pose.opacity);
            }
        }
        Ok(delay)
    }

    fn sample_feedback(
        &mut self,
        index: &GlyphIndex,
        play: &mut Playback,
        now: Duration,
    ) -> Result<Duration, EngineError> {
        let mut delay = Duration::MAX;
        let mut done = Vec::new();
        for (i, fade) in &play.fades {
            let (part, alpha, finished) = fade.sample(now);
            self.set_part(*i, part, alpha)?;
            if finished {
                done.push(*i);
            } else {
                delay = Duration::ZERO;
            }
        }
        for i in done {
            play.fades.remove(&i);
        }
        if !play.sheets.is_empty() {
            let mut recorder = RecipeRecorder::replacing(index, self.profile, 0);
            for (&i, (sheet, start)) in &play.sheets {
                let layer = self.fragments[i]
                    .layer
                    .ok_or(EngineError::InvalidState("missing sprite layer"))?;
                let (part, d) = sheet.sample(now.saturating_sub(*start), &mut recorder, layer)?;
                delay = delay.min(d);
                self.set_part(
                    i,
                    part,
                    self.states.opacity.get(&layer).copied().unwrap_or(255),
                )?;
            }
        }
        Ok(delay)
    }

    // Apply opacity only to a drawing snapshot. Even alpha zero must not move the input target.
    pub(crate) fn visual_opacity(&self) -> Result<Option<Self>, EngineError> {
        if self.states.opacity.is_empty() {
            return Ok(None);
        }
        let mut visual = self.clone();
        let mut dirty = vec![false; self.nodes.len()];
        for (id, alpha) in std::mem::take(&mut visual.states.opacity) {
            let pose = &mut visual.layer_states[id].pose;
            pose.opacity = ((u16::from(pose.opacity) * u16::from(alpha) + 127) / 255) as u8;
            dirty[id] = true;
        }
        forma_layout::recompose(&visual.nodes, &mut visual.layer_states, &mut dirty)?;
        Ok(Some(visual))
    }
}

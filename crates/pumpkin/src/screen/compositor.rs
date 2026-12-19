use super::{
    draw,
    segments::{Composition, Segments},
};
use crate::{Connection, Error, HudId, lock, owner};
use forma_model::{Profile, RenderBudget};
use forma_render::{Anchor, GlyphStream};
use pumpkin::entity::player::Player;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, Weak},
};

/// Visibility of a HUD overlay while a screen is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuringScreen {
    /// Suppress this layer until the menu closes.
    #[default]
    Hide,
    /// Keep this layer in the composition during a menu.
    Show,
}

pub(crate) struct Plane {
    pub stream: Arc<GlyphStream>,
    pub budget: RenderBudget,
    pub owner: Weak<crate::schedule::Inbox>,
    pub anchor: Anchor,
    pub during_screen: DuringScreen,
    pub shown: bool,
}

type Foreground = (Arc<GlyphStream>, RenderBudget);
type PlaneKey = (i16, HudId);

enum Change {
    Foreground(Option<Foreground>),
    Plane(PlaneKey, Option<Plane>),
}

#[derive(Default)]
struct Content {
    foreground: Option<Foreground>,
    planes: BTreeMap<PlaneKey, Plane>,
}

impl Content {
    // The surface lock gives us exclusive access. Save only the displaced
    // value until both budget validation and queue admission succeed.
    fn replace(&mut self, change: Change) -> Change {
        match change {
            Change::Foreground(next) => {
                Change::Foreground(std::mem::replace(&mut self.foreground, next))
            }
            Change::Plane(key, next) => {
                let old = match next {
                    Some(plane) => self.planes.insert(key, plane),
                    None => self.planes.remove(&key),
                };
                Change::Plane(key, old)
            }
        }
    }

    fn update<T>(
        &mut self,
        change: Change,
        submit: impl FnOnce(&Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let undo = self.replace(change);
        let result = submit(self);
        if result.is_err() {
            self.replace(undo);
        }
        result
    }

    fn compose(
        &self,
        foreground: Option<&Foreground>,
        segments: &Segments,
    ) -> Result<Option<Composition>, Error> {
        let mut profile = Profile::new(forma_render::CANVAS_WIDTH, forma_render::CANVAS_HEIGHT);
        let layers = self.planes.values().filter(|plane| {
            plane.shown && (foreground.is_none() || plane.during_screen == DuringScreen::Show)
        });
        // Small titles fit inline. For a larger stack count only visible
        // layers so a menu hiding many overlays stays cheap to retain.
        let additional = if self.planes.len() > 2 {
            layers
                .clone()
                .count()
                .saturating_sub(usize::from(foreground.is_none()))
        } else {
            0
        };
        let start = |first| {
            let mut title = Composition::new(first);
            title.reserve(additional);
            title
        };
        let mut result = foreground.map(|(stream, budget)| {
            profile.budget = *budget;
            start(segments.get(stream, None))
        });
        for layer in layers {
            profile.budget.glyphs = profile.budget.glyphs.max(layer.budget.glyphs);
            profile.budget.component_bytes = profile
                .budget
                .component_bytes
                .max(layer.budget.component_bytes);
            let segment = segments.get(&layer.stream, Some(layer.anchor));
            let current = match result.as_mut() {
                Some(current) => {
                    current.append(segment);
                    current
                }
                None => result.insert(start(segment)),
            };
            profile.check_budget("screen glyphs", current.glyphs, profile.budget.glyphs)?;
        }
        if let Some(current) = &result {
            profile.check_budget(
                "screen component",
                current.size.bytes(),
                profile.budget.component_bytes,
            )?;
        }
        Ok(result)
    }
}

#[derive(Default)]
struct Surface {
    content: Content,
    sent: Option<Arc<Composition>>,
    player: Weak<Player>,
}

impl Surface {
    fn submit(
        &mut self,
        player: &Player,
        change: Change,
        segments: &Segments,
    ) -> Result<(), Error> {
        let had_menu = self.content.foreground.is_some();
        let check_restore = had_menu && matches!(change, Change::Plane(_, Some(_)));
        self.sent = self.content.update(change, |next| {
            if check_restore {
                // A menu must always be able to restore all visible overlays.
                next.compose(None, segments)?;
            }
            let stream = next
                .compose(next.foreground.as_ref(), segments)?
                .map(|title| segments.share(title));
            if stream != self.sent {
                if let Some(stream) = &stream {
                    if self.sent.is_none() {
                        draw::start(player)?;
                    }
                    draw::page(player, stream)?;
                } else {
                    draw::clear(player)?;
                }
            }
            if had_menu && next.foreground.is_none() && stream.is_some() {
                draw::clear_pointer(player)?;
                for (&(_, id), plane) in &next.planes {
                    if plane.shown
                        && plane.during_screen == DuringScreen::Hide
                        && let Some(owner) = plane.owner.upgrade()
                    {
                        owner.schedule(
                            crate::Key::Hud(id),
                            crate::schedule::Task::Render,
                            std::time::Instant::now(),
                        );
                    }
                }
            }
            Ok(stream)
        })?;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Compositor {
    segments: Segments,
    surfaces: Mutex<HashMap<Connection, Arc<Mutex<Surface>>>>,
    pub ids: crate::transport::EntityIds,
}
impl Compositor {
    fn change(&self, player: &Player, change: Change) -> Result<(), Error> {
        let user = Connection::of(player)?;
        let surface = Arc::clone(lock(&self.surfaces).entry(user).or_default());
        let mut surface = lock(&surface);
        if surface.player.strong_count() == 0 {
            surface.player = owner(player)?;
        }
        surface.submit(player, change, &self.segments)
    }
    pub fn foreground(
        &self,
        player: &Player,
        stream: Option<(Arc<GlyphStream>, RenderBudget)>,
    ) -> Result<(), Error> {
        self.change(player, Change::Foreground(stream))
    }
    pub fn put(&self, player: &Player, order: i16, id: HudId, plane: Plane) -> Result<(), Error> {
        self.change(player, Change::Plane((order, id), Some(plane)))
    }
    pub fn remove(&self, player: &Player, order: i16, id: HudId) -> Result<(), Error> {
        self.change(player, Change::Plane((order, id), None))
    }
    pub fn visible(&self, user: Connection, mode: DuringScreen) -> bool {
        let surface = lock(&self.surfaces).get(&user).cloned();
        mode == DuringScreen::Show || surface.is_none_or(|s| lock(&s).content.foreground.is_none())
    }
    pub fn forget(&self, user: Connection) {
        lock(&self.surfaces).remove(&user);
    }
    pub fn shutdown(&self) -> Result<(), Error> {
        let surfaces = std::mem::take(&mut *lock(&self.surfaces));
        let mut result = Ok(());
        for surface in surfaces.into_values() {
            let surface = lock(&surface);
            if surface.sent.is_some()
                && let Some(player) = surface.player.upgrade()
                && !player.client.closed()
            {
                let clear = draw::clear(&player);
                result = result.and(clear);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Inbox;
    use forma::drawing::RunFont;
    use forma_render::GlyphRun;

    fn plane(name: &str, mode: DuringScreen) -> Plane {
        Plane {
            stream: Arc::new(GlyphStream {
                runs: vec![GlyphRun::text(name, 0xffffff, RunFont::Ui)],
                glyphs: name.len(),
                ..Default::default()
            }),
            owner: Weak::<Inbox>::new(),
            anchor: Anchor::Top,
            budget: RenderBudget::default(),
            during_screen: mode,
            shown: true,
        }
    }

    #[test]
    fn hidden_layers_do_not_contribute_to_the_packet_or_the_menu_budget() {
        let segments = Segments::default();
        let mut content = Content::default();
        let menu = (
            plane("menu", DuringScreen::Show).stream,
            RenderBudget::default(),
        );
        let mut expected = Composition::new(segments.get(&menu.0, None));
        for id in 0..40 {
            let mut layer = plane(&format!("layer {id}"), DuringScreen::Hide);
            if id == 2 || id == 33 {
                layer.during_screen = DuringScreen::Show;
                expected.append(segments.get(&layer.stream, Some(layer.anchor)));
            } else if id == 12 {
                layer.shown = false;
                layer.during_screen = DuringScreen::Show;
                Arc::make_mut(&mut layer.stream).glyphs = layer.budget.glyphs + 1;
            }
            content.planes.insert((0, HudId(id)), layer);
        }
        let visible = content.compose(Some(&menu), &segments).unwrap().unwrap();
        assert_eq!(visible.packet().unwrap(), expected.packet().unwrap());
        let restored = content.compose(None, &segments).unwrap().unwrap();
        assert_eq!(restored.size.runs(), 39);
    }

    #[test]
    fn failed_updates_restore_the_exact_foreground_and_plane_order() {
        let registry = Segments::default();
        let mut content = Content::default();
        let first = (1, HudId(2));
        let last = (1, HudId(3));
        content
            .planes
            .insert(last, plane("last", DuringScreen::Show));
        content
            .planes
            .insert(first, plane("first", DuringScreen::Hide));
        let original = content.compose(None, &registry).unwrap().unwrap();
        let before = Arc::clone(&content.planes[&first].stream);
        let menu = plane("menu", DuringScreen::Show).stream;
        content.foreground = Some((Arc::clone(&menu), RenderBudget::default()));
        let mut oversized = plane("oversized", DuringScreen::Hide);
        Arc::make_mut(&mut oversized.stream).glyphs = RenderBudget::default().glyphs + 1;
        let result = content.update(Change::Plane(first, Some(oversized)), |next| {
            next.compose(next.foreground.as_ref(), &registry)?;
            next.compose(None, &registry)
        });
        assert!(matches!(
            result,
            Err(Error::Engine(forma_model::EngineError::Budget { .. }))
        ));
        assert!(Arc::ptr_eq(&content.planes[&first].stream, &before));
        for change in [
            Change::Plane(last, None),
            Change::Plane((0, HudId(4)), Some(plane("new", DuringScreen::Show))),
            Change::Foreground(None),
        ] {
            let rejected = content.update(change, |_| Err::<(), _>(Error::Disconnected));
            assert!(rejected.is_err());
            assert!(Arc::ptr_eq(&content.foreground.as_ref().unwrap().0, &menu));
            assert!(content.compose(None, &registry).unwrap().unwrap() == original);
        }
        content
            .update(Change::Plane(last, None), |_| Ok(()))
            .unwrap();
        assert_eq!(content.planes.len(), 1);
        assert!(content.planes.contains_key(&first));
    }
}

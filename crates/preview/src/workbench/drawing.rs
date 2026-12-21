//! Adapt a typed canvas or world declaration once, after sampling its motion.
use super::{Snapshot, WorkbenchAction, WorkbenchLocal};
use forma_model::{EngineError, Node, Resolved};
use forma_render::motion::Tracks;
use std::{sync::Arc, time::Duration};

pub(super) enum Draw<'a> {
    Sample(&'a Snapshot),
    Live(&'a WorkbenchLocal, &'a forma_render::Engine<'a>),
}

pub(super) struct Drawing {
    pub view: Resolved<WorkbenchAction>,
    pub tracks: Tracks,
    pub next: Option<Duration>,
}

pub(super) type DrawingBuilder =
    Arc<dyn Fn(Draw<'_>) -> Result<Drawing, EngineError> + Send + Sync>;

/// Raw builders can adapt layout first. Normalize any remaining effects before measurement.
pub(super) fn raw_drawing<A: 'static>(
    build: impl Fn(&crate::PreviewEnvironment) -> Result<Node<A>, EngineError> + Send + Sync + 'static,
    bind: impl Fn(A) -> WorkbenchAction + Send + Sync + 'static,
) -> DrawingBuilder {
    drawing(
        move |state| {
            let mut tree = build(&state.environment)?;
            if state.environment.reduced_motion {
                tree.reduce_motion();
            }
            Ok(tree)
        },
        bind,
    )
}

pub(super) fn drawing<A>(
    build: impl Fn(&Snapshot) -> Result<Node<A>, EngineError> + Send + Sync + 'static,
    bind: impl Fn(A) -> WorkbenchAction + Send + Sync + 'static,
) -> DrawingBuilder {
    Arc::new(move |pass| {
        // Resource discovery needs the original animation and all sprite frames.
        // Only a live presentation samples the clock.
        let (view, tracks, next) = match pass {
            Draw::Sample(state) => (
                Resolved::bind(build(state)?, &bind),
                Tracks::default(),
                None,
            ),
            Draw::Live(host, engine) => {
                let mut view = Resolved::bind(build(&host.state)?, &bind);
                let profile = match host.registry.entries[host.active].kind {
                    super::EntryKind::WorldPanel(profile, _) => profile,
                    _ => forma_model::Profile::new(
                        forma_model::CANVAS_WIDTH,
                        forma_model::CANVAS_HEIGHT,
                    ),
                };
                let layout =
                    forma_render::motion::MotionLayout::measure(engine, view.tree(), profile)?;
                let (tracks, next) = host.retarget_view(view.tree_mut(), &layout)?;
                (view, tracks, next)
            }
        };
        Ok(Drawing { view, tracks, next })
    })
}

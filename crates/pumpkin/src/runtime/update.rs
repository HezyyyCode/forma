use super::{LiveNativeDialog, PageState};
use crate::{
    CanvasFrame, Connection, Error, NativeDialogFrame, PageId, Runtime, dialog, screen::Update,
};
use pumpkin::entity::player::Player;
use std::sync::Arc;

impl<Action> LiveNativeDialog<Action> {
    pub(super) fn commit(
        &mut self,
        next: Arc<NativeDialogFrame<Action>>,
        rebind: bool,
        send: impl FnOnce(&NativeDialogFrame<Action>, u64) -> Result<(), Error>,
    ) -> Result<crate::Revision, Error>
    where
        Action: PartialEq,
    {
        if self.frame.exit().is_none() || next.exit().is_none() {
            return Err(Error::InvalidInput("refresh requires a live native dialog"));
        }
        let mut revision = self.revision;
        if rebind || !self.frame.same_interaction(&next) {
            revision.bump_interaction()?;
        }
        if self.frame.stream() != next.stream()
            || self.frame.height() != next.height()
            || revision != self.revision
        {
            revision.bump_visual()?;
            send(&next, revision.interaction)?;
        }
        self.frame = next;
        self.revision = revision;
        Ok(revision)
    }
}

impl Runtime {
    pub fn revision(&self, player: &Player, id: PageId) -> Result<crate::Revision, Error> {
        self.pages.with_frame(Connection::of(player)?, |frame| {
            if frame.id != id {
                return Err(Error::Expired);
            }
            match &frame.state {
                PageState::Screen(screen) => Ok(screen.revision),
                PageState::LiveNativeDialog(dialog) => Ok(dialog.revision),
                PageState::NativeForm(_) | PageState::NativeDialog(_) => {
                    Ok(crate::Revision::default())
                }
            }
        })
    }
    pub fn refresh_native_dialog(
        &self,
        player: &Player,
        id: PageId,
        expected: crate::Revision,
        next: Arc<NativeDialogFrame<usize>>,
        rebind: bool,
    ) -> Result<crate::Revision, Error> {
        self.pages.with_frame(Connection::of(player)?, |frame| {
            if frame.id != id {
                return Err(Error::Expired);
            }
            let PageState::LiveNativeDialog(dialog) = &mut frame.state else {
                return Err(Error::Unavailable("refresh requires a live native dialog"));
            };
            if dialog.revision != expected {
                return Err(Error::Expired);
            }
            dialog.commit(next, rebind, |menu, revision| {
                dialog::send(player, &dialog::revision_list(menu, id, revision))
            })
        })
    }
    pub fn refresh_screen(
        &self,
        player: &Player,
        id: PageId,
        expected: crate::Revision,
        next: Arc<CanvasFrame<usize>>,
        rebind: bool,
    ) -> Result<crate::Revision, Error> {
        self.pages.with_frame(Connection::of(player)?, |frame| {
            if frame.id != id {
                return Err(Error::Expired);
            }
            let PageState::Screen(screen) = &mut frame.state else {
                return Err(Error::Unavailable("refresh requires a HUD"));
            };
            if screen.revision != expected {
                return Err(Error::Expired);
            }
            let mut next = next.with_scroll_from(&self.index, &screen.frame)?;
            if screen.frame.scrolling() {
                let reduced = next.motion.reduced;
                Arc::make_mut(&mut next).advance_scroll(
                    &self.index,
                    &screen.frame,
                    crate::visual_time(),
                    reduced,
                )?;
            }
            if !Arc::ptr_eq(&next, &screen.frame)
                && let Some(restored) = next.with_interaction_from(&self.index, &screen.frame)?
            {
                next = Arc::new(restored);
            }
            screen.commit(
                next,
                if rebind {
                    Update::Refresh
                } else {
                    Update::Patch
                },
            )?;
            Ok(screen.revision)
        })
    }
}

//! Publish a new ordered list in one packet, retaining other plugins' effects.
use crate::{Error, lock, transport};
use forma_runtime::PostEffects;
use pumpkin::entity::player::Player;
use pumpkin_protocol::java::client::play::CPostEffects;

#[derive(Default)]
pub(super) struct ActiveEffects {
    requested: PostEffects,
    owned: Vec<String>,
}

impl ActiveEffects {
    pub(super) fn update(&mut self, player: &Player, next: &PostEffects) -> Result<(), Error> {
        if self.owned.is_empty() && next.as_slice().is_empty() {
            return Ok(());
        }
        // Pumpkin's individual add/remove methods each send the entire list. Use the
        // same lock and packet, admitting the final order before committing ownership.
        self.replace(&mut lock(&player.post_effects), next, |effects| {
            transport::send_packet(player, &CPostEffects::new(effects))
        })
    }

    fn replace<E>(
        &mut self,
        current: &mut Vec<String>,
        next: &PostEffects,
        send: impl FnOnce(&[String]) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.requested == *next
            && next
                .as_slice()
                .iter()
                .all(|id| current.iter().any(|v| v == id.as_str()))
            && current
                .iter()
                .filter(|id| self.owned.contains(id))
                .eq(&self.owned)
        {
            return Ok(());
        }
        let mut merged: Vec<_> = current
            .iter()
            .filter(|id| !self.owned.contains(id))
            .cloned()
            .collect();
        let external = merged.len();
        for id in next.as_slice() {
            if !merged[..external].iter().any(|other| other == id.as_str()) {
                merged.push(id.as_str().to_owned());
            }
        }
        if merged != *current {
            send(&merged)?;
            *current = merged;
        }
        self.owned = current[external..].to_vec();
        self.requested.clone_from(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_model::PostEffectId;

    #[test]
    fn repair_removed_effect_without_moving_unrelated_entries() {
        let mut active = ActiveEffects::default();
        let requested = [PostEffectId::new("demo:a")].into_iter().collect();
        let mut ids = vec!["demo:a".to_owned()];
        active
            .replace(&mut ids, &requested, |_| -> Result<(), ()> {
                panic!("already present")
            })
            .unwrap();
        ids.clear();
        active
            .replace(&mut ids, &requested, |packet| {
                assert_eq!(packet, ["demo:a"]);
                Ok::<_, ()>(())
            })
            .unwrap();
        assert_eq!(active.owned, ["demo:a"]);
        ids.push("other:effect".to_owned());
        active
            .replace(&mut ids, &requested, |_| -> Result<(), ()> {
                panic!("unchanged")
            })
            .unwrap();
        assert_eq!(ids, ["demo:a", "other:effect"]);
    }

    #[test]
    fn reorder_preserves_external_ownership_and_failed_publication() {
        const A: PostEffectId = PostEffectId::new("demo:a");
        const B: PostEffectId = PostEffectId::new("demo:b");
        const OTHER: PostEffectId = PostEffectId::new("other:active");
        let mut active = ActiveEffects::default();
        let mut ids = vec![OTHER.as_str().to_owned()];
        let first = [A, OTHER, B].into_iter().collect();
        active
            .replace(&mut ids, &first, |packet| {
                assert_eq!(packet, ["other:active", "demo:a", "demo:b"]);
                Ok::<_, ()>(())
            })
            .unwrap();
        active
            .replace(&mut ids, &first, |_| -> Result<(), ()> {
                panic!("unchanged")
            })
            .unwrap();
        let second = [B, A].into_iter().collect();
        assert!(active.replace(&mut ids, &second, |_| Err(())).is_err());
        assert_eq!(active.requested, first);
        assert_eq!(ids, ["other:active", "demo:a", "demo:b"]);
        active
            .replace(&mut ids, &second, |_| Ok::<_, ()>(()))
            .unwrap();
        assert_eq!(ids, ["other:active", "demo:b", "demo:a"]);
        ids.push("another:external".into());
        active
            .replace(&mut ids, &PostEffects::default(), |_| Ok::<_, ()>(()))
            .unwrap();
        assert_eq!(ids, ["other:active", "another:external"]);
    }
}

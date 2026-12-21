//! Resource identities shared by the pack, preview and screen hosts.
use crate::EngineError;
use std::borrow::Cow;

/// A namespaced post chain in the client resource pack.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct PostEffectId(Cow<'static, str>);

impl PostEffectId {
    /// Reference a static resource without allocating.
    ///
    /// # Panics
    /// Invalid literals fail during constant evaluation. Use `try_from` for user input.
    pub const fn new(id: &'static str) -> Self {
        assert!(valid(id), "invalid post effect resource identifier");
        Self(Cow::Borrowed(id))
    }

    /// Full identifier, including the namespace.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PostEffectId {
    type Error = EngineError;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        if valid(&id) {
            Ok(Self(Cow::Owned(id)))
        } else {
            Err(EngineError::Field(format!("invalid post effect {id}")))
        }
    }
}

const fn valid(id: &str) -> bool {
    let bytes = id.as_bytes();
    let mut path = false;
    let mut start = 0;
    let mut i = 0;
    while i <= bytes.len() {
        if i == bytes.len() || bytes[i] == b':' || bytes[i] == b'/' {
            let len = i - start;
            if len == 0
                || (bytes[start] == b'.' && (len == 1 || (len == 2 && bytes[start + 1] == b'.')))
            {
                return false;
            }
            if i == bytes.len() {
                return path;
            }
            if !path && bytes[i] == b':' {
                path = true;
            } else if !path || bytes[i] != b'/' {
                return false;
            }
            start = i + 1;
        } else if !matches!(bytes[i], b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.') {
            return false;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_names_are_safe_pack_paths() {
        const ID: PostEffectId = PostEffectId::new("menu:glass/low");
        assert_eq!(PostEffectId::try_from(ID.as_str().to_owned()).unwrap(), ID);
        for name in [
            "", ":x", "a:", "a", "A:x", "a:b:c", "a:b//c", "a:../x", "a/b:c", "a:x/.", "..:x",
        ] {
            assert!(PostEffectId::try_from(name.to_owned()).is_err(), "{name}");
        }
    }
}

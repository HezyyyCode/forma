//! Static Fluent catalogs and per-viewer localization. No global current locale.
//!
//! Use [`catalog!`] to compile FTL at build time. The first resource is required.
//! Message identifiers are local to the module, so independent plugins can reuse
//! names without coordinating a global registry.
mod format;
mod message;
pub use forma_i18n_macros::catalog;
pub use format::{Date, Number, Time};
use icu_locale_core::Locale;
use intl_pluralrules::PluralRules;
pub use message::{Argument, Error, Key, Message, Part, Value};
use serde::{Deserialize, Serialize};
use std::{fmt, sync::OnceLock};

/// Types used by generated catalogs.
#[doc(hidden)]
pub mod compiled {
    pub use super::Language;
    pub use super::format::Profile;
    pub use super::message::{Branch, Entry, Format, Kind, Op, Parameter};
}

/// The inline layout direction. Absolute drawing coordinates stay physical.
#[derive(
    Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize,
)]
pub enum LayoutDirection {
    /// Left to right.
    #[default]
    Ltr,
    /// Right to left.
    Rtl,
}

impl LayoutDirection {
    /// Whether inline start is the right edge.
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Rtl)
    }
    /// HTML direction token.
    pub const fn as_str(self) -> &'static str {
        if self.is_rtl() { "rtl" } else { "ltr" }
    }
}

/// A preference belongs to one application on one connection. Persist it in
/// application storage when it should survive reconnects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LocalePreference {
    /// Follow the most recent client settings.
    #[default]
    Auto,
    /// Prefer a particular BCP 47 language tag.
    Fixed(String),
}

#[doc(hidden)]
pub struct Language {
    pub tag: &'static str,
    pub script: &'static str,
    pub direction: LayoutDirection,
    pub profile: &'static format::Profile,
    pub messages: &'static [Option<&'static [compiled::Op]>],
    pub cardinal: OnceLock<Option<PluralRules>>,
    pub ordinal: OnceLock<Option<PluralRules>>,
}

static EN: Language = Language {
    tag: "en-US",
    script: "Latn",
    direction: LayoutDirection::Ltr,
    profile: &format::EN,
    messages: &[],
    cardinal: OnceLock::new(),
    ordinal: OnceLock::new(),
};

/// A statically compiled namespace of messages.
pub struct Catalog {
    #[doc(hidden)]
    pub languages: &'static [Language],
    #[doc(hidden)]
    pub entries: &'static [compiled::Entry],
}

/// The language and layout inherited by a view. Copying this does not copy a catalog.
#[derive(Clone, Copy)]
pub struct Localizer {
    language: &'static Language,
    direction: LayoutDirection,
}

impl fmt::Debug for Localizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Localizer")
            .field("tag", &self.tag())
            .field("direction", &self.direction)
            .finish()
    }
}
impl PartialEq for Localizer {
    fn eq(&self, other: &Self) -> bool {
        self.tag() == other.tag() && self.direction == other.direction
    }
}
impl Eq for Localizer {}
impl Default for Localizer {
    fn default() -> Self {
        Self::new(&EN)
    }
}

impl Localizer {
    const fn new(language: &'static Language) -> Self {
        Self {
            language,
            direction: language.direction,
        }
    }
    /// Canonical language tag of the selected resource.
    pub const fn tag(self) -> &'static str {
        self.language.tag
    }
    /// Effective inline direction.
    pub const fn direction(self) -> LayoutDirection {
        self.direction
    }
    /// Override layout without changing language, e.g. a number pad.
    #[must_use]
    pub const fn with_direction(mut self, direction: LayoutDirection) -> Self {
        self.direction = direction;
        self
    }
    /// Resolve a literal message without allocating.
    pub fn text(self, key: Key) -> &'static str {
        key.text(self)
    }
    /// Resolve for native dialogs, accessibility and other plain-text hosts.
    pub fn plain<'a>(self, message: impl Into<Message<'a>>) -> String {
        message.into().plain(self)
    }
}

impl Catalog {
    /// All declared locales, starting with the default.
    pub fn locales(&'static self) -> impl ExactSizeIterator<Item = Localizer> + Clone {
        self.languages.iter().map(Localizer::new)
    }
    /// Default locale, used for unknown or malformed tags and shared surfaces.
    pub fn default_locale(&'static self) -> Localizer {
        self.languages
            .first()
            .map_or_else(Localizer::default, Localizer::new)
    }
    /// Select a supported resource. Handles Minecraft's lowercase underscore tags,
    /// script/region distinctions, and BCP 47 extensions.
    pub fn resolve(&'static self, tag: &str) -> Localizer {
        if let Some(lang) = self
            .languages
            .iter()
            .find(|l| l.tag.eq_ignore_ascii_case(tag))
        {
            return Localizer::new(lang);
        }
        let Ok(locale) = tag.replace('_', "-").parse::<Locale>() else {
            return self.default_locale();
        };
        let tag = locale.id.to_string();
        let base = locale.id.language.as_str();
        let region = locale.id.region.map(|r| r.to_string());
        let script = locale.id.script.as_ref().map(|s| s.as_str()).or({
            match (base, region.as_deref()) {
                ("zh", Some("TW" | "MO" | "HK")) => Some("Hant"),
                ("zh", _) => Some("Hans"),
                ("az", Some("IR")) | ("pa", Some("PK")) | ("uz", Some("AF")) => Some("Arab"),
                _ => None,
            }
        });
        let mut best = None;
        let mut score = 0;
        for l in self.languages {
            if l.tag == tag {
                return Localizer::new(l);
            }
            if l.tag.split('-').next() != Some(base) || script.is_some_and(|s| l.script != s) {
                continue;
            }
            let rank = if region
                .as_ref()
                .is_some_and(|r| l.tag.split('-').any(|p| p == r))
            {
                4
            } else if script.is_some_and(|s| l.tag.ends_with(s)) {
                3
            } else if l.tag == base {
                2
            } else {
                1
            };
            if rank > score {
                best = Some(l);
                score = rank;
            }
        }
        best.map_or_else(|| self.default_locale(), Localizer::new)
    }
    /// Resolve the viewer's explicit preference or latest client setting.
    pub fn select(&'static self, preference: &LocalePreference, client: &str) -> Localizer {
        self.resolve(match preference {
            LocalePreference::Auto => client,
            LocalePreference::Fixed(tag) => tag,
        })
    }
    /// Missing translations, in deterministic language and message order.
    pub fn missing(&'static self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.languages.iter().flat_map(|l| {
            l.messages
                .iter()
                .zip(self.entries)
                .filter_map(move |(p, e)| p.is_none().then_some((l.tag, e.id)))
        })
    }
}

/// Drop control and direction markers and escape reserved pen commands.
/// Other private-use characters remain available to resource packs.
pub fn literal_char(c: char) -> Option<char> {
    match c {
        '\u{e000}'..='\u{e0ff}' => Some(char::REPLACEMENT_CHARACTER),
        '\u{061c}'
        | '\u{200e}'
        | '\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{206f}' => None,
        _ if c.is_control() => None,
        _ => Some(c),
    }
}

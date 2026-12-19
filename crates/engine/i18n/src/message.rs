use crate::{Catalog, Date, Localizer, Number, Time};
use intl_pluralrules::{PluralCategory, PluralRuleType, PluralRules};
use smallvec::SmallVec;
use std::borrow::Cow;
use unic_langid::LanguageIdentifier;

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    Date,
    Time,
}
#[doc(hidden)]
pub struct Parameter {
    pub name: &'static str,
    pub kind: Kind,
}
#[doc(hidden)]
pub struct Entry {
    pub id: &'static str,
    pub parameters: &'static [Parameter],
}
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Default,
    Percent,
    Ordinal,
}
#[doc(hidden)]
pub enum Op {
    Literal(&'static str),
    Variable(usize, Format),
    Select(usize, Format, &'static [Branch]),
}
#[doc(hidden)]
pub struct Branch {
    pub key: &'static str,
    pub default: bool,
    pub ops: &'static [Op],
}

/// A value for dynamic lookups or generated message constructors.
#[derive(Debug, Clone, Copy)]
pub enum Value<'a> {
    /// Untrusted, direction-isolated text rendered with the client font.
    Text(&'a str),
    /// Number for selection or formatting.
    Number(Number),
    /// Local calendar date.
    Date(Date),
    /// Wall time.
    Time(Time),
}
impl Value<'_> {
    fn kind(self) -> Kind {
        match self {
            Self::Text(_) => Kind::Text,
            Self::Number(_) => Kind::Number,
            Self::Date(_) => Kind::Date,
            Self::Time(_) => Kind::Time,
        }
    }
}
/// A named argument for dynamic message lookup.
pub type Argument<'a> = (&'a str, Value<'a>);
/// Invalid dynamic message call.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// No such message in this namespace.
    #[error("unknown message {0}")]
    Unknown(String),
    /// A required argument was missing, repeated or had the wrong type.
    #[error("invalid arguments for {0}")]
    Arguments(String),
}

/// A literal translation. Copyable for static navigation tables.
#[derive(Clone, Copy)]
pub struct Key {
    catalog: &'static Catalog,
    index: usize,
}
impl Key {
    #[doc(hidden)]
    pub const fn new(catalog: &'static Catalog, index: usize) -> Self {
        Self { catalog, index }
    }
    /// Stable message identifier, independent of display text.
    pub fn id(self) -> &'static str {
        self.catalog.entries[self.index].id
    }
    fn pattern(self, locale: Localizer) -> (Localizer, &'static [Op]) {
        let catalog = self.catalog;
        let lang = if catalog
            .languages
            .as_ptr_range()
            .contains(&std::ptr::from_ref(locale.language))
        {
            locale
        } else {
            catalog.resolve(locale.tag())
        };
        if let Some(ops) = lang.language.messages[self.index] {
            return (lang, ops);
        }
        // A regional resource can inherit a less specific parent but never
        // an unrelated sibling, particularly across different writing systems.
        let base = lang.tag().split('-').next().unwrap_or_default();
        for script in [Some(lang.language.script), None] {
            if let Some(language) = catalog.languages.iter().find(|l| {
                let mut parts = l.tag.split('-');
                l.script == lang.language.script
                    && parts.next() == Some(base)
                    && parts.next() == script
                    && parts.next().is_none()
            }) && let Some(ops) = language.messages[self.index]
            {
                return (Localizer::new(language), ops);
            }
        }
        let fallback = catalog.default_locale();
        (
            fallback,
            fallback.language.messages[self.index].unwrap_or_default(),
        )
    }
    pub(crate) fn text(self, locale: Localizer) -> &'static str {
        match self.pattern(locale).1 {
            [Op::Literal(text)] => text,
            _ => self.id(),
        }
    }
}
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id())
    }
}
impl PartialEq for Key {
    fn eq(&self, rhs: &Self) -> bool {
        std::ptr::eq(self.catalog, rhs.catalog) && self.index == rhs.index
    }
}
impl Eq for Key {}

/// A deferred message. It borrows arguments only until view resolution.
#[derive(Clone, Debug)]
pub struct Message<'a> {
    key: Key,
    values: SmallVec<[Value<'a>; 2]>,
}
impl<'a> From<Key> for Message<'a> {
    fn from(key: Key) -> Self {
        Self {
            key,
            values: SmallVec::new(),
        }
    }
}
/// One output fragment, classified by the font resources it needs.
#[derive(Debug, PartialEq, Eq)]
pub enum Part<'a> {
    /// Static, fully shapeable text.
    Literal(&'static str),
    /// Arbitrary client-rendered text.
    Native(Cow<'a, str>),
    /// Formatted text with a bounded alphabet.
    Formatted(String, &'static str),
}
impl Catalog {
    /// Resolve a dynamic key, validating all arguments against the default catalog.
    ///
    /// # Errors
    /// Returns an error for unknown keys or missing, extra, repeated or mistyped parameters.
    pub fn lookup<'a>(
        &'static self,
        id: &str,
        args: &[Argument<'a>],
    ) -> Result<Message<'a>, Error> {
        let index = self
            .entries
            .binary_search_by_key(&id, |e| e.id)
            .map_err(|_| Error::Unknown(id.to_owned()))?;
        let entry = &self.entries[index];
        if entry.parameters.len() != args.len() {
            return Err(Error::Arguments(id.to_owned()));
        }
        let mut message = Message::from(Key::new(self, index));
        for p in entry.parameters {
            let (_, v) = args
                .iter()
                .find(|(name, v)| *name == p.name && v.kind() == p.kind)
                .ok_or_else(|| Error::Arguments(id.to_owned()))?;
            message.values.push(*v);
        }
        Ok(message)
    }
}
impl<'a> Message<'a> {
    #[doc(hidden)]
    pub fn new<const N: usize>(key: Key, values: [Value<'a>; N]) -> Self {
        Self {
            key,
            values: values.into_iter().collect(),
        }
    }
    /// Stable message identifier.
    pub fn id(&self) -> &'static str {
        self.key.id()
    }
    /// Visit the selected fragments in logical order.
    pub fn visit(&self, locale: Localizer, mut emit: impl FnMut(Part<'a>)) {
        let (lang, ops) = self.key.pattern(locale);
        self.render(lang, ops, &mut emit)
    }
    fn render(&self, lang: Localizer, ops: &[Op], emit: &mut impl FnMut(Part<'a>)) {
        for op in ops {
            match op {
                Op::Literal(s) => emit(Part::Literal(s)),
                Op::Variable(i, fmt) => {
                    let text = match self.values[*i] {
                        Value::Text(s) => {
                            emit(Part::Native(Localizer::user_text(s)));
                            continue;
                        }
                        Value::Number(n) if *fmt == Format::Percent => lang.percent(n),
                        Value::Number(n) => lang.number(n),
                        Value::Date(d) => lang.date(d),
                        Value::Time(t) => lang.time(t),
                    };
                    emit(Part::Formatted(text, lang.charset()));
                }
                Op::Select(i, fmt, branches) => {
                    let value = self.values[*i];
                    let branch = match value {
                        Value::Text(s) => branches.iter().find(|b| b.key == s),
                        Value::Number(n) => {
                            let raw = n.raw(false);
                            branches.iter().find(|b| b.key == raw).or_else(|| {
                                let category = lang.plural(&raw, *fmt == Format::Ordinal);
                                branches.iter().find(|b| b.key == category)
                            })
                        }
                        _ => None,
                    };
                    if let Some(branch) = branch.or_else(|| branches.iter().find(|b| b.default)) {
                        self.render(lang, branch.ops, emit);
                    }
                }
            }
        }
    }
    /// Visit every literal and return the alphabet for any formatted branches.
    /// Preparation visits each branch once without expanding combinations.
    pub fn resources(
        &self,
        locale: Localizer,
        mut emit: impl FnMut(&'static str),
    ) -> Option<&'static str> {
        fn walk(
            ops: &[Op],
            values: &[Value<'_>],
            emit: &mut impl FnMut(&'static str),
            formatted: &mut bool,
        ) {
            for op in ops {
                match op {
                    Op::Literal(s) => emit(s),
                    Op::Variable(i, _) => *formatted |= !matches!(values[*i], Value::Text(_)),
                    Op::Select(_, _, branches) => {
                        for b in *branches {
                            walk(b.ops, values, emit, formatted)
                        }
                    }
                }
            }
        }
        let (lang, ops) = self.key.pattern(locale);
        let mut formatted = false;
        walk(ops, &self.values, &mut emit, &mut formatted);
        formatted.then_some(lang.charset())
    }
    /// Format plain text with Unicode isolation around untrusted substitutions.
    pub fn plain(&self, locale: Localizer) -> String {
        let mut text = String::new();
        self.visit(locale, |part| match part {
            Part::Literal(s) => text.push_str(s),
            Part::Native(s) => {
                text.push('\u{2068}');
                text.push_str(&s);
                text.push('\u{2069}');
            }
            Part::Formatted(s, _) => text.push_str(&s),
        });
        text
    }
}

impl Localizer {
    fn plural(self, n: &str, ordinal: bool) -> &'static str {
        let cell = if ordinal {
            &self.language.ordinal
        } else {
            &self.language.cardinal
        };
        let rules = cell.get_or_init(|| {
            let mut id = self.tag().parse::<LanguageIdentifier>().ok()?;
            let create = |id| {
                PluralRules::create(
                    id,
                    if ordinal {
                        PluralRuleType::ORDINAL
                    } else {
                        PluralRuleType::CARDINAL
                    },
                )
                .ok()
            };
            if let Some(r) = create(id.clone()) {
                return Some(r);
            }
            id.script = None;
            id.region = None;
            id.clear_variants();
            create(id)
        });
        match rules
            .as_ref()
            .and_then(|r| r.select(n.trim_start_matches('-')).ok())
        {
            Some(PluralCategory::ZERO) => "zero",
            Some(PluralCategory::ONE) => "one",
            Some(PluralCategory::TWO) => "two",
            Some(PluralCategory::FEW) => "few",
            Some(PluralCategory::MANY) => "many",
            _ => "other",
        }
    }
}

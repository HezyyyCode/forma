use crate::Localizer;
use std::borrow::Cow;

/// A decimal operand. Integers remain exact, including counters larger than 2^53.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    /// An integral value.
    Integer(i128),
    /// A floating-point value.
    Decimal(f64),
}
macro_rules! int {
    ($($ty:ty),*)=>{$(impl From<$ty> for Number {fn from(n:$ty)->Self{Self::Integer(i128::from(n))}})*}
}
int!(i8, i16, i32, i64, i128, u8, u16, u32, u64);
impl From<usize> for Number {
    fn from(n: usize) -> Self {
        Self::Integer(n as i128)
    }
}
impl From<isize> for Number {
    fn from(n: isize) -> Self {
        Self::Integer(n as i128)
    }
}
impl From<f64> for Number {
    fn from(n: f64) -> Self {
        Self::Decimal(n)
    }
}
impl From<f32> for Number {
    fn from(n: f32) -> Self {
        Self::Decimal(f64::from(n))
    }
}
impl Number {
    pub(crate) fn raw(self, percent: bool) -> String {
        match self {
            Self::Integer(i) if percent && i != 0 => format!("{i}00"),
            Self::Integer(i) => i.to_string(),
            Self::Decimal(n) if !n.is_finite() => "–".into(),
            Self::Decimal(n) => {
                let scaled = if percent { n * 100.0 } else { n };
                if !scaled.is_finite() {
                    return "–".into();
                }
                let s = format!("{scaled:.3}");
                s.trim_end_matches('0').trim_end_matches('.').to_owned()
            }
        }
    }
}
/// A Gregorian date in the viewer's calendar day. Convert time zones in the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date(u16, u8, u8);
impl Date {
    /// Construct a valid date in years 1 through 9999.
    pub fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let max = match month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        };
        ((1..=9999).contains(&year) && (1..=max).contains(&day)).then_some(Self(year, month, day))
    }
}
/// A local wall-clock time, with minute precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time(u8, u8);
impl Time {
    /// Construct from a 24-hour clock.
    pub fn new(hour: u8, minute: u8) -> Option<Self> {
        (hour < 24 && minute < 60).then_some(Self(hour, minute))
    }
}

#[doc(hidden)]
pub struct Profile {
    pub digits: &'static str,
    pub group: &'static str,
    pub decimal: &'static str,
    pub minus: &'static str,
    pub secondary: usize,
    pub group_four: bool,
    pub percent: &'static str,
    pub date: &'static str,
    pub am: &'static str,
    pub pm: &'static str,
    pub numbers: &'static str,
    pub charset: &'static str,
}
pub(crate) const EN: Profile = Profile {
    digits: "0123456789",
    group: ",",
    decimal: ".",
    minus: "-",
    secondary: 3,
    group_four: true,
    percent: "#%",
    date: "{m}/{d}/{y}",
    am: "{h}:{i} AM",
    pm: "{h}:{i} PM",
    numbers: "0123456789,.-–",
    charset: "0123456789,.-%/: APM–",
};
impl Profile {
    fn digits(&self, s: String) -> String {
        if self.digits == "0123456789" {
            return s;
        }
        s.chars()
            .map(|c| {
                c.to_digit(10)
                    .and_then(|n| self.digits.chars().nth(n as usize))
                    .unwrap_or(c)
            })
            .collect()
    }
    fn format(&self, value: Number, percent: bool) -> String {
        let raw = value.raw(percent);
        if raw == "–" {
            return raw;
        }
        let mut out = String::with_capacity(raw.len() + 8);
        let unsigned = raw
            .strip_prefix('-')
            .inspect(|_| out.push_str(self.minus))
            .unwrap_or(&raw);
        let (whole, frac) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        for (i, d) in whole.chars().enumerate() {
            let left = whole.len() - i;
            if i > 0
                && left >= 3
                && (self.group_four || whole.len() > 4)
                && (left - 3).is_multiple_of(self.secondary)
            {
                out.push_str(self.group)
            }
            out.push(d);
        }
        if !frac.is_empty() {
            out.push_str(self.decimal);
            out.push_str(frac)
        }
        let s = self.digits(out);
        if percent {
            self.percent.replace('#', &s)
        } else {
            s
        }
    }
}

impl Localizer {
    /// Format decimal numbers with locale grouping and up to three fractional digits.
    pub fn number(self, value: impl Into<Number>) -> String {
        self.language.profile.format(value.into(), false)
    }
    /// Format a ratio as a percentage.
    pub fn percent(self, value: impl Into<Number>) -> String {
        self.language.profile.format(value.into(), true)
    }
    /// Numeric Gregorian date.
    pub fn date(self, Date(y, m, d): Date) -> String {
        let p = self.language.profile;
        p.digits(
            p.date
                .replace("{y}", &format!("{y:04}"))
                .replace("{m}", &format!("{m:02}"))
                .replace("{d}", &format!("{d:02}")),
        )
    }
    /// Local wall time in this locale's hour cycle.
    pub fn time(self, Time(h, m): Time) -> String {
        let p = self.language.profile;
        let pattern = if h < 12 { p.am } else { p.pm };
        p.digits(
            pattern
                .replace("{H}", &format!("{h:02}"))
                .replace("{h}", &format!("{:02}", (h + 11) % 12 + 1))
                .replace("{i}", &format!("{m:02}")),
        )
    }
    /// Glyphs for decimal numbers without date, time or percentage symbols.
    pub const fn number_charset(self) -> &'static str {
        self.language.profile.numbers
    }
    /// Finite alphabet required for formatted variables.
    pub const fn charset(self) -> &'static str {
        self.language.profile.charset
    }
    /// Sanitize direction controls before embedding user input in a message.
    pub fn user_text(value: &str) -> Cow<'_, str> {
        if value.chars().all(|c| crate::literal_char(c) == Some(c)) {
            Cow::Borrowed(value)
        } else {
            Cow::Owned(value.chars().filter_map(crate::literal_char).collect())
        }
    }
}

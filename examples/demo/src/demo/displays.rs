//! Per-login presentation settings. Shared scores stay in the match program.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Width {
    Small,
    #[default]
    Medium,
    Large,
}

impl Width {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn blocks(self) -> f64 {
        match self {
            Self::Small => 2.4,
            Self::Medium => 3.6,
            Self::Large => 4.8,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Distance {
    Near,
    #[default]
    Normal,
    Far,
}

impl Distance {
    pub const ALL: [Self; 3] = [Self::Near, Self::Normal, Self::Far];

    pub fn blocks(self) -> f64 {
        match self {
            Self::Near => 1.5,
            Self::Normal => 2.25,
            Self::Far => 3.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Angle {
    Left,
    #[default]
    Center,
    Right,
}

impl Angle {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub fn degrees(self) -> f32 {
        match self {
            Self::Left => -20.,
            Self::Center => 0.,
            Self::Right => 20.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Board,
    Score,
    Audience,
    Operators,
    Width(Width),
    Distance(Distance),
    Angle(Angle),
    MoveHere,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    pub board: bool,
    pub score: bool,
    pub public: bool,
    pub interactive: bool,
    pub width: Width,
    pub distance: Distance,
    pub angle: Angle,
}

impl Settings {
    pub fn apply(&mut self, command: Command) {
        match command {
            Command::Board => self.board = !self.board,
            Command::Score => self.score = !self.score,
            Command::Audience => {
                self.public = !self.public;
                self.interactive = false;
            }
            Command::Operators if self.public => self.interactive = !self.interactive,
            Command::Width(width) => self.width = width,
            Command::Distance(distance) => self.distance = distance,
            Command::Angle(angle) => self.angle = angle,
            Command::MoveHere | Command::Operators => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_never_implicitly_grants_input() {
        let mut settings = Settings::default();
        assert!(!settings.public);
        settings.apply(Command::Operators);
        assert!(!settings.interactive);
        settings.apply(Command::Audience);
        assert!(!settings.interactive);
        settings.apply(Command::Operators);
        assert!(settings.interactive);
        settings.apply(Command::Audience);
        settings.apply(Command::Audience);
        assert!(!settings.interactive);
    }
}

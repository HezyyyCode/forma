//! Original note-block arrangements. The browser and Minecraft share the
//! same transport, pitches and beat grid. No audio is sent while idle.
use crate::art::hud;
use forma::model::{Node, Progress, Rect, TextAlign, Typography, ValuePaint, ValueShape};
use forma::render::{Anchor, HudPlacement};
use serde::{Deserialize, Serialize};
use std::{convert::Infallible, time::Duration};

pub(crate) const LAYOUT: HudPlacement = HudPlacement {
    anchor: Anchor::BottomLeft,
    margin: 10,
    offset: [0, 0],
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Track {
    #[default]
    Horizons,
    Orchard,
    Harbor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Select(Track),
    Previous,
    Next,
    Play,
    Pause,
    Stop,
    Volume(Volume),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Volume {
    Muted,
    Low,
    Medium,
    #[default]
    Full,
}

impl Volume {
    pub const ALL: [Self; 4] = [Self::Muted, Self::Low, Self::Medium, Self::Full];

    pub const fn percent(self) -> u8 {
        match self {
            Self::Muted => 0,
            Self::Low => 30,
            Self::Medium => 65,
            Self::Full => 100,
        }
    }
}

pub(crate) struct Song {
    pub title: &'static str,
    beat_ms: u64,
    // MIDI note numbers. A one-octave answer follows the first phrase.
    melody: [u8; 32],
    roots: [u8; 8],
}

const SONGS: [Song; 3] = [
    Song {
        title: "Soft Horizons",
        beat_ms: 375,
        melody: [
            62, 66, 69, 73, 71, 69, 66, 64, 59, 62, 66, 69, 66, 62, 64, 66, 55, 59, 62, 69, 67, 66,
            62, 59, 57, 61, 64, 71, 69, 64, 61, 64,
        ],
        roots: [38, 45, 35, 42, 31, 38, 33, 40],
    },
    Song {
        title: "Glass Orchard",
        beat_ms: 250,
        melody: [
            64, 67, 71, 67, 72, 71, 67, 64, 60, 64, 67, 74, 72, 69, 67, 64, 57, 60, 64, 67, 69, 72,
            71, 67, 59, 62, 67, 71, 74, 71, 67, 62,
        ],
        roots: [40, 47, 36, 43, 33, 40, 31, 38],
    },
    Song {
        title: "Harbor Lights",
        beat_ms: 300,
        melody: [
            65, 69, 72, 69, 67, 65, 64, 60, 62, 65, 69, 72, 74, 72, 69, 65, 58, 62, 65, 69, 72, 69,
            65, 62, 60, 64, 67, 70, 69, 67, 64, 60,
        ],
        roots: [41, 48, 38, 45, 34, 41, 36, 43],
    },
];

impl Track {
    pub const ALL: [Self; 3] = [Self::Horizons, Self::Orchard, Self::Harbor];

    pub(crate) fn song(self) -> &'static Song {
        &SONGS[self as usize]
    }

    pub fn duration(self) -> Duration {
        Duration::from_millis(self.song().beat_ms * BEATS)
    }

    pub fn time_label(self) -> String {
        format!("0:{:02}", self.duration().as_secs())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Status {
    #[default]
    Stopped,
    Playing,
    Paused,
}

const BEATS: u64 = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Player {
    pub track: Track,
    pub volume: Volume,
    status: Status,
    position: Duration,
}

impl Player {
    pub fn apply(&mut self, command: Command) {
        let index = self.track as usize;
        let count = Track::ALL.len();
        match command {
            Command::Volume(volume) => self.volume = volume,
            Command::Play => self.status = Status::Playing,
            Command::Pause => self.status = Status::Paused,
            Command::Stop => {
                self.status = Status::Stopped;
                self.position = Duration::ZERO;
            }
            Command::Select(track) => {
                self.track = track;
                self.status = Status::Playing;
                self.position = Duration::ZERO;
            }
            Command::Previous => {
                self.apply(Command::Select(Track::ALL[(index + count - 1) % count]))
            }
            Command::Next => self.apply(Command::Select(Track::ALL[(index + 1) % count])),
        }
    }

    /// Click positions select a beat. Keyboard activation advances one phrase.
    pub fn seek(&mut self, x: Option<i32>) {
        let beat = x.map_or_else(
            || (self.beat() + 8) % BEATS,
            |x| x.clamp(0, 255) as u64 * BEATS / 256,
        );
        self.position = Duration::from_millis(beat * self.track.song().beat_ms);
        if !self.playing() {
            self.status = Status::Paused;
        }
    }

    pub fn advance(&mut self, delta: Duration) {
        if self.playing() {
            self.position = self.position.saturating_add(delta);
            if self.position >= self.track.duration() {
                self.apply(Command::Stop);
            }
        }
    }

    pub fn playing(self) -> bool {
        self.status == Status::Playing
    }

    pub fn paused(self) -> bool {
        self.status == Status::Paused
    }

    pub fn next_beat(self) -> Option<Duration> {
        let ms = self.track.song().beat_ms;
        self.playing()
            .then(|| Duration::from_millis(ms * (self.beat() + 1)).saturating_sub(self.position))
    }

    pub fn beat(self) -> u64 {
        self.position.as_millis() as u64 / self.track.song().beat_ms
    }

    pub fn notes(self) -> Option<(u8, Option<u8>)> {
        if !self.playing() {
            return None;
        }
        let song = self.track.song();
        let beat = self.beat() as usize;
        let slot = beat % song.melody.len();
        let mut lead = song.melody[slot];
        if beat >= song.melody.len() && slot.is_multiple_of(4) && lead <= 66 {
            lead += 12;
        }
        Some((lead, slot.is_multiple_of(4).then(|| song.roots[slot / 4])))
    }

    pub fn progress(self, width: i32) -> i32 {
        (Progress::fixed(self.position, self.track.duration()).sample(Duration::ZERO)
            * f64::from(width))
        .floor() as i32
    }

    pub fn waveform(self) -> [i32; 32] {
        self.track
            .song()
            .melody
            .map(|note| 8 + (i32::from(note) - 54) * 2)
    }

    /// The caller mounts this overlay only while the transport is running.
    pub fn hud(self) -> Node<Infallible> {
        self.hud_at(None)
    }
    pub fn hud_at(self, anchor: Option<Duration>) -> Node<Infallible> {
        let progress = Progress::playback(self.position, self.track.duration());
        let progress = anchor.map_or(progress, |time| progress.at(time));
        let line = |size, weight| Typography {
            size,
            line_height: size + 4,
            weight,
            max_lines: Some(1),
            ..Typography::default()
        };
        Node::stack("now-playing")
            .size(232, 76)
            .paint(crate::art::hud_shade())
            .draw(|p| {
                let wave = Rect::new(17, 22, 32, 32);
                p.image(
                    hud::shadow(wave),
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("wave", 32, 32))
                        .tint(hud::SHADOW),
                );
                p.image(
                    wave,
                    forma::model::ImageSpec::new(forma::model::SpriteRef::new("wave", 32, 32))
                        .tint(hud::INK),
                );
                hud::label(
                    p,
                    Rect::new(60, 15, 148, 19),
                    self.track.song().title,
                    hud::INK,
                    line(15, 640),
                );
                hud::label(
                    p,
                    Rect::new(60, 35, 104, 16),
                    "Studio Forma",
                    hud::MUTED,
                    line(12, 510),
                );
                hud::label(
                    p,
                    Rect::new(170, 35, 38, 16),
                    &self.track.time_label(),
                    hud::MUTED,
                    Typography {
                        align: TextAlign::End,
                        ..line(11, 540)
                    },
                );
                p.paint(Rect::new(60, 56, 148, 2), crate::art::TRACK.tint(hud::INK));
            })
            .child(
                Node::new("now-playing/fill")
                    .at(60, 56)
                    .size(148, 2)
                    .value_paint(
                        ValuePaint {
                            bounds: Rect::new(0, 0, 148, 2),
                            color: hud::INK,
                            shape: ValueShape::Bar {
                                radius: 0,
                                reverse: false,
                            },
                        },
                        progress,
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeking_and_adjusting_volume_do_not_start_or_restart_the_track() {
        let mut player = Player::default();
        player.seek(Some(128));
        assert!(player.paused());
        assert_eq!(player.beat(), 32);
        assert_eq!(player.notes(), None);
        player.apply(Command::Play);
        player.advance(Duration::from_millis(100));
        let due = player.next_beat();
        player.apply(Command::Volume(Volume::Muted));
        assert_eq!(player.next_beat(), due);
        player.seek(Some(256));
        assert_eq!(player.beat(), 63);
        player.advance(player.next_beat().unwrap());
        assert!(!player.playing());
        assert_eq!(player.volume, Volume::Muted);
    }

    #[test]
    fn every_track_ends_without_an_extra_note_or_wakeup() {
        for track in Track::ALL {
            let mut player = Player::default();
            player.apply(Command::Select(track));
            let mut elapsed = Duration::ZERO;
            let mut count = 0;
            while let Some(delay) = player.next_beat() {
                assert!(!delay.is_zero());
                let (lead, bass) = player.notes().unwrap();
                assert!((54..=78).contains(&lead));
                assert!(bass.is_none_or(|note| (30..=54).contains(&note)));
                count += 1;
                elapsed += delay;
                player.advance(delay);
            }
            assert_eq!(count, 64);
            assert_eq!(elapsed, track.duration());
            assert_eq!(player.notes(), None);
            assert!(!player.paused());
            assert_eq!(player.progress(148), 0);
        }
    }

    #[test]
    fn pause_keeps_the_phase_and_late_ticks_skip_missed_notes() {
        let mut player = Player::default();
        assert_eq!(player.next_beat(), None);
        player.apply(Command::Play);
        player.apply(Command::Pause);
        assert!(player.paused());
        player.apply(Command::Play);
        player.advance(Duration::from_millis(810));
        assert_eq!(player.notes(), Some((69, None)));
        player.apply(Command::Pause);
        player.advance(Duration::MAX);
        assert_eq!(player.notes(), None);
        assert_eq!(player.next_beat(), None);
        player.apply(Command::Play);
        assert_eq!(player.next_beat(), Some(Duration::from_millis(315)));
        player.apply(Command::Previous);
        assert_eq!(player.track, Track::Harbor);
        player.apply(Command::Next);
        assert_eq!(player.notes(), Some((62, Some(38))));
        player.apply(Command::Stop);
        assert_eq!(player, Player::default());
    }
}

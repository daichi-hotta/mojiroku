//! What the voice looks like while somebody speaks. All of them are made of the same dots, so that each
//! can roll up into every shape.

use std::f64::consts::{PI, TAU};

use super::voiceprint::{chance, Voice, COLUMNS, HEIGHT, LEFT, PITCH, RIGHT, STEP, TONES};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Look {
    /// Time runs to the left, high tones lie further back, and a loud tone is a hill.
    #[default]
    Landscape,
    /// A band that a loud voice makes wider.
    Stream,
    /// One for each tone.
    Strings,
    /// The newest sound is in the middle and goes to both sides.
    Mirror,
    /// Waves on a flat field.
    Ripple,
    /// A ring is born with each moment and grows.
    Rings,
}

/// A dot of a look.
pub(super) struct Spot {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) radius: f64,
    pub(super) alpha: f64,
    /// How loud the voice is here, from 0 to 1.
    pub(super) height: f64,
    /// From the newest sound at 0 to the oldest at 1.
    pub(super) age: f64,
    pub(super) is_live: bool,
}

const MIDDLE: f64 = (LEFT + RIGHT) / 2.0;
const HALF: f64 = (COLUMNS - 1) as f64 / 2.0;

impl Look {
    /// One after the other, so that nobody sees the same one twice in a row.
    pub(super) const ALL: [Self; 6] = [
        Self::Landscape,
        Self::Stream,
        Self::Strings,
        Self::Mirror,
        Self::Ripple,
        Self::Rings,
    ];

    pub(super) fn spot(self, voice: &Voice, row: usize, column: usize) -> Spot {
        let now = voice.now;
        // Within the newest column.
        let moved = (now / STEP).fract();
        let from_right = column as f64;
        let tone = row as f64 / (TONES - 1) as f64;
        // From the lowest tone at -1 to the highest at 1.
        let up = 2.0 * tone - 1.0;
        let age = from_right / COLUMNS as f64;
        match self {
            Self::Landscape => {
                let said = voice.column(now).checked_sub(column);
                let height = said.map_or(0.0, |said| voice.height(said, row));
                let x = RIGHT - (from_right + moved) * PITCH;
                // A loud dot does not sit still, and some fly up.
                let number = said.map_or(-1.0, |said| (said * TONES + row) as f64);
                let loose = (height - 0.5).max(0.0) * 2.0;
                let wind = now * 9.0 + number;
                let flies = match chance(number, 3.0) > 0.8 {
                    true => loose * 5.0 * chance(number, 4.0),
                    false => 0.0,
                };
                Spot {
                    x: MIDDLE + (x - MIDDLE) * (1.0 - 0.2 * tone) + wind.sin() * loose * 1.5,
                    y: HEIGHT - 8.0 - tone * 21.0 - height * (19.0 - 7.0 * tone) - flies
                        + (wind * 1.3).cos() * loose * 0.9,
                    radius: (0.66 + 0.62 * height) * (1.0 - 0.3 * tone),
                    alpha: (0.26 + 0.95 * height) * (1.0 - 0.36 * tone) * comes_to_an_end(x),
                    height,
                    age,
                    is_live: column < 2 && height > 0.12,
                }
            }
            Self::Stream => {
                let said = voice.column(now) as f64 - from_right;
                let height = voice.loudness(said * STEP);
                let number = (said * TONES as f64) + row as f64;
                let x = RIGHT - (from_right + moved) * PITCH;
                let scattered = (chance(number, 2.0) - 0.5) * (1.0 + 7.0 * height);
                Spot {
                    x: x + (chance(number, 5.0) - 0.5) * 3.0,
                    y: HEIGHT / 2.0 - up * (1.2 + 17.0 * height) - scattered,
                    radius: 0.5
                        + 0.9 * height * (1.0 - 0.5 * up.abs())
                        + 0.35 * chance(number, 6.0),
                    alpha: (0.24 + 0.85 * height) * (1.0 - 0.45 * up.abs()) * comes_to_an_end(x),
                    height,
                    age,
                    is_live: column < 2 && height > 0.12,
                }
            }
            Self::Strings => {
                let ago = from_right * 0.03;
                let height = voice.height_at(now - ago, row);
                // Held at both ends.
                let free = (PI * from_right / (COLUMNS - 1) as f64).sin();
                let wave = (from_right * 0.62 + now * 13.0 - row as f64 * 0.9).sin();
                Spot {
                    x: RIGHT - from_right * PITCH,
                    y: HEIGHT / 2.0 - up * 17.2 + wave * free * 7.5 * height,
                    radius: 0.62 + 0.6 * height,
                    alpha: 0.26 + 0.8 * height,
                    height,
                    age,
                    is_live: column < 2 && height > 0.12,
                }
            }
            Self::Mirror => {
                let away = (from_right - HALF).abs();
                let secs = now - away * STEP;
                let height = voice.height_at(secs, row);
                Spot {
                    x: MIDDLE + (HALF - from_right) * PITCH,
                    y: HEIGHT / 2.0 - up * (6.0 + 14.4 * voice.loudness(secs)),
                    radius: 0.6 + 0.75 * height,
                    alpha: (0.26 + 0.95 * height) * (1.0 - 0.45 * away / HALF),
                    height,
                    age: away / HALF,
                    is_live: away < 1.0 && height > 0.12,
                }
            }
            Self::Ripple => {
                let (x, y) = ((HALF - from_right) * PITCH, -up * 20.0);
                // A wave is as high as the display while it is much wider.
                let away = (x * 0.6).hypot(y);
                let farthest = (HALF * PITCH * 0.6).hypot(20.0);
                let height = voice.loudness(now - away * 0.0135) * (1.0 - away / 90.0);
                let push = height * 3.4 / away.max(4.0);
                Spot {
                    x: MIDDLE + x * (1.0 + 0.5 * push),
                    y: HEIGHT / 2.0 + y * (1.0 + 0.8 * push),
                    radius: 0.55 + 1.05 * height,
                    alpha: 0.24 + 0.85 * height,
                    height,
                    age: away / farthest,
                    is_live: away < 5.4 && height > 0.2,
                }
            }
            Self::Rings => {
                /// Seconds between two rings.
                const EACH: f64 = 0.13;
                let newest = (now / EACH).floor();
                let number = newest - row as f64;
                let height = voice.loudness(number * EACH);
                let grown = (row as f64 + (now / EACH).fract()) / TONES as f64;
                let around = age * TAU + number * 0.35;
                let bump = height
                    * (0.6 * (around * 3.0 + number).sin()
                        + 0.4 * (around * 5.0 - number * 1.7).sin());
                let far = 0.08 + 0.92 * grown;
                Spot {
                    x: MIDDLE + around.cos() * far * (86.0 + 10.0 * bump),
                    y: HEIGHT / 2.0 - around.sin() * far * (19.5 + 5.0 * bump),
                    radius: 0.55 + 0.75 * height,
                    alpha: (0.26 + 0.9 * height) * (1.0 - 0.75 * grown * grown),
                    height,
                    age: grown,
                    is_live: row == 0 && height > 0.12,
                }
            }
        }
    }
}

/// The oldest sound fades away at the left.
fn comes_to_an_end(x: f64) -> f64 {
    ((x - LEFT + PITCH) / 26.0 + 0.1).clamp(0.0, 1.0)
}

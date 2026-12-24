//! The shapes that the voice rolls up into. The tones stay on the surface as hills, so that no two
//! dictations look the same.

use std::f64::consts::{PI, TAU};

use super::voiceprint::{COLUMNS, TONES};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Shape {
    #[default]
    Globe,
    Ring,
    /// The low and the high tones are its two strands, the tones between them the rungs.
    Helix,
    /// The newest sound is in the middle.
    Whirl,
    Cube,
    Knot,
}

impl Shape {
    /// One after the other, so that nobody sees the same one twice in a row.
    pub(super) const ALL: [Self; 6] = [
        Self::Globe,
        Self::Ring,
        Self::Helix,
        Self::Whirl,
        Self::Cube,
        Self::Knot,
    ];

    /// Where a dot is `secs` after the release: to the right, up, and towards the viewer from the
    /// middle. `age` and `tone` go from 0 to 1, and so does `height`.
    pub(super) fn point(self, age: f64, tone: f64, height: f64, secs: f64) -> (f64, f64, f64) {
        let around = age * TAU;
        let point = match self {
            Self::Globe => {
                let (sin, cos) = (around + secs * 2.4).sin_cos();
                let (up, flat) = ((tone - 0.5) * PI * 0.86).sin_cos();
                let radius = 14.5 + height * 7.0;
                Point(sin * flat * radius, up * radius, cos * flat * radius)
                    .tilted(0.42)
                    .leaning(-0.31)
            }
            Self::Ring => {
                let (sin, cos) = (around + secs * 1.9).sin_cos();
                let radius = 5.0 + height * 4.5;
                let (up, out) = (tone * TAU * 8.0 / 9.0 + secs * 1.2).sin_cos();
                let far = 16.0 + radius * out;
                Point(sin * far, radius * up, cos * far)
                    .tilted(0.95)
                    .leaning(-0.25)
            }
            Self::Helix => {
                let is_rung = ((age * COLUMNS as f64).round() as usize).is_multiple_of(4);
                let (side, ahead) = match tone {
                    low if low < 0.3 => (1.0, low * 0.55),
                    high if high > 0.7 => (-1.0, (high - 0.75) * 0.55),
                    between if is_rung => ((0.5 - between) * 4.4, 0.0),
                    between => (if between < 0.5 { 1.0 } else { -1.0 }, 0.0),
                };
                let (up, near) = (around * 1.6 + secs * 2.6 + ahead).sin_cos();
                let radius = (13.0 + height * 7.0) * side;
                Point((age - 0.5) * 104.0, up * radius, near * radius)
            }
            Self::Whirl => {
                let arm = (tone * (TONES - 1) as f64).round() % 3.0;
                let turn = arm * TAU / 3.0 + age * 4.6 - secs * (3.4 - 1.6 * age);
                let far = 3.0 + 23.0 * age.powf(0.8);
                let radius = far + (tone - 0.5) * 4.0 * (0.4 + age);
                let up = height * 7.0 + 3.0 * (-far / 5.0).exp();
                Point(turn.sin() * radius, up, turn.cos() * radius)
                    .tilted(0.72)
                    .leaning(-0.14)
            }
            Self::Cube => {
                let dot = (age * COLUMNS as f64).round() as usize * TONES
                    + (tone * (TONES - 1) as f64).round() as usize;
                let along = (dot / 12) as f64 / ((COLUMNS * TONES / 12) as f64 - 0.5) * 2.0 - 1.0;
                // Four edges in each of the three directions.
                let side = |bit: usize| if (dot % 4) & bit == 0 { -1.0 } else { 1.0 };
                let radius = 10.5 + height * 4.5;
                let (a, b, c) = (along * radius, side(1) * radius, side(2) * radius);
                let corner = match dot % 12 / 4 {
                    0 => Point(a, b, c),
                    1 => Point(b, a, c),
                    _ => Point(b, c, a),
                };
                corner
                    .leaning(0.5 + secs * 0.35)
                    .turned(secs * 1.7)
                    .tilted(0.5)
            }
            Self::Knot => {
                let x = around.sin() + 2.0 * (2.0 * around).sin();
                let y = around.cos() - 2.0 * (2.0 * around).cos();
                let (thick, out) = (tone * TAU).sin_cos();
                let radius = 1.6 + height * 3.2;
                let far = 6.8 + out * radius / x.hypot(y).max(1.0);
                let near = -(3.0 * around).sin() * 7.0 + radius * thick;
                // Seen from the side it would be a ring, so it only sways.
                let Point(x, y, near) = Point(x * far, y * far, near)
                    .leaning(secs * 1.5)
                    .turned(0.4 * (secs * 1.4 - 1.2).sin())
                    .tilted(0.2);
                // It is flat, and needs more light on what lies in front to show where it crosses.
                Point(x, y, near * 2.4)
            }
        };
        (point.0, point.1, point.2)
    }
}

/// To the right, up, and towards the viewer.
struct Point(f64, f64, f64);

impl Point {
    /// Around the vertical axis.
    fn turned(self, angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self(
            self.0 * cos + self.2 * sin,
            self.1,
            self.2 * cos - self.0 * sin,
        )
    }

    /// The upper side towards the viewer.
    fn tilted(self, angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self(
            self.0,
            self.1 * cos - self.2 * sin,
            self.2 * cos + self.1 * sin,
        )
    }

    /// To the left, as a wheel turns.
    fn leaning(self, angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self(
            self.0 * cos - self.1 * sin,
            self.1 * cos + self.0 * sin,
            self.2,
        )
    }
}

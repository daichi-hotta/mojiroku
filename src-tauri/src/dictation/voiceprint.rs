//! The picture in the display: the voice as a landscape of dots. Time runs to the left, high tones lie
//! further back, and a loud tone is a hill. After the release the landscape rolls up into one of the
//! shapes and turns until the text is there. Then it closes into a text cursor.
//!
//! Only numbers here. `display.rs` draws them.

use std::f64::consts::{PI, TAU};

use super::shapes::Shape;

pub(super) const WIDTH: f64 = 300.0;
pub(super) const HEIGHT: f64 = 54.0;
/// Where the word beside the landscape begins.
pub(super) const WORD_LEFT: f64 = 234.0;
/// The display around the cursor.
const CLOSED_WIDTH: f64 = 36.0;

pub(super) const COLUMNS: usize = 46;
pub(super) const TONES: usize = 9;
const PITCH: f64 = 4.25;
const LEFT: f64 = 22.0;
const RIGHT: f64 = LEFT + (COLUMNS - 1) as f64 * PITCH;
/// Seconds in a column.
const STEP: f64 = 0.075;

/// Seconds for the landscape to roll up, with the oldest sound last.
const ROLL: f64 = 0.36;
const ROLL_DELAY: f64 = 0.2;
/// It closes no sooner after the release, or nobody would see the shape of a few words. Their text is
/// there already by then.
const SEEN: f64 = 1.1;
/// Seconds after it began to close: the cursor is there, blinks, and fades.
const CURSOR: f64 = 0.26;
const BLINK: std::ops::Range<f64> = 0.72..0.9;
const FADE_OUT: std::ops::Range<f64> = 1.2..1.45;
const FADE_IN: f64 = 0.18;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ink {
    Paper,
    /// Transcribed already.
    Moss,
    /// Live: the newest sound, and the place where the work goes on.
    Clay,
}

pub(super) struct Dot {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) radius: f64,
    pub(super) ink: Ink,
    pub(super) alpha: f64,
}

pub(super) struct Picture {
    pub(super) dots: Vec<Dot>,
    /// How tall the text cursor in the middle is.
    pub(super) cursor: Option<(f64, Ink)>,
    pub(super) width: f64,
    pub(super) word_alpha: f64,
    pub(super) alpha: f64,
}

/// What was said, as the height of each tone in each column, from 0 to 1.
#[derive(Default)]
pub(super) struct Voice {
    columns: Vec<[f64; TONES]>,
    /// Seconds since the start.
    now: f64,
    /// The first seconds that are a text already.
    pub(super) transcribed: f64,
    pub(super) shape: Shape,
}

impl Voice {
    pub(super) const fn new(shape: Shape) -> Self {
        Self {
            columns: Vec::new(),
            now: 0.0,
            transcribed: 0.0,
            shape,
        }
    }

    pub(super) fn push(&mut self, now: f64, heights: [f64; TONES]) {
        self.now = now;
        self.columns.resize((now / STEP) as usize + 1, heights);
        if let Some(newest) = self.columns.last_mut() {
            for (height, new) in newest.iter_mut().zip(heights) {
                *height = height.max(new);
            }
        }
    }

    pub(super) fn landscape(&self) -> Picture {
        Picture {
            dots: self.dots().map(|(_, dot)| dot).collect(),
            cursor: None,
            width: WIDTH,
            word_alpha: 1.0,
            alpha: ease(self.now / FADE_IN),
        }
    }

    /// `secs` after the release.
    pub(super) fn rolled_up(&self, secs: f64) -> Picture {
        Picture {
            dots: self.rolling(secs).map(|(_, dot)| dot).collect(),
            cursor: None,
            width: WIDTH,
            word_alpha: 1.0,
            alpha: 1.0,
        }
    }

    /// `secs` after the release and `typed` after the text was typed. `None` when nothing is left.
    pub(super) fn closing(&self, secs: f64, typed: f64) -> Option<Picture> {
        let done = typed.min(secs - SEEN).max(0.0);
        if done >= FADE_OUT.end {
            return None;
        }
        let dots = self.rolling(secs).map(|(place, mut dot)| {
            let falls = ease((done - 0.1 * chance(place.number(), 7.0)) / 0.3);
            dot.x = mix(dot.x, WIDTH / 2.0, falls);
            dot.y = mix(dot.y, HEIGHT / 2.0 - (place.tone() - 0.5) * 21.0, falls);
            if falls > 0.3 {
                dot.ink = Ink::Clay;
            }
            dot.alpha = mix(dot.alpha, 0.8, falls);
            dot
        });
        let is_cursor = done > CURSOR && !BLINK.contains(&done);
        let ink = match done < BLINK.start {
            true => Ink::Clay,
            false => Ink::Paper,
        };
        let faded = (done - FADE_OUT.start) / (FADE_OUT.end - FADE_OUT.start);
        Some(Picture {
            dots: match done > 0.4 {
                true => Vec::new(),
                false => dots.collect(),
            },
            cursor: is_cursor.then(|| (22.0 * ease((done - CURSOR) / 0.16), ink)),
            width: mix(WIDTH, CLOSED_WIDTH, ease((done - 0.12) / 0.4)),
            word_alpha: 1.0 - (typed / 0.12).min(1.0),
            alpha: 1.0 - ease(faded),
        })
    }

    /// The dots of the landscape, from the back to the front.
    fn dots(&self) -> impl Iterator<Item = (Place, Dot)> + '_ {
        let now = self.now / STEP;
        let transcribed = self.transcribed / STEP;
        let places = (0..TONES).rev();
        places
            .flat_map(|row| (0..COLUMNS).map(move |column| (row, column)))
            .map(move |(row, column)| {
                let said = (now as usize).checked_sub(column);
                let height = said
                    .and_then(|column| self.columns.get(column))
                    .map_or(0.0, |heights| heights[row]);
                let place = Place {
                    row,
                    column,
                    height,
                };
                let ink = match said {
                    Some(_) if column < 2 && height > 0.12 => Ink::Clay,
                    Some(said) if (said as f64) < transcribed => Ink::Moss,
                    _ => Ink::Paper,
                };
                let far = place.tone();
                let x = RIGHT - (column as f64 + now.fract()) * PITCH;
                // A loud dot does not sit still, and some fly up.
                let number = said.map_or(-1.0, |said| (said * TONES + row) as f64);
                let loose = (height - 0.5).max(0.0) * 2.0;
                let wind = self.now * 9.0 + number;
                let flies = match chance(number, 3.0) > 0.8 {
                    true => loose * 5.0 * chance(number, 4.0),
                    false => 0.0,
                };
                let middle = (LEFT + RIGHT) / 2.0;
                let dot = Dot {
                    x: middle + (x - middle) * (1.0 - 0.2 * far) + wind.sin() * loose * 1.5,
                    y: HEIGHT - 8.0 - far * 21.0 - height * (19.0 - 7.0 * far) - flies
                        + (wind * 1.3).cos() * loose * 0.9,
                    radius: (0.66 + 0.62 * height) * (1.0 - 0.3 * far),
                    ink,
                    alpha: ((0.26 + 0.95 * height) * (1.0 - 0.36 * far)).min(1.0)
                        // The landscape comes to an end at the left.
                        * ((x - LEFT + PITCH) / 26.0 + 0.1).clamp(0.0, 1.0),
                };
                (place, dot)
            })
    }

    /// The same dots on their way into the shape.
    fn rolling(&self, secs: f64) -> impl Iterator<Item = (Place, Dot)> + '_ {
        self.dots().map(move |(place, mut dot)| {
            let age = place.age();
            let there = ease((secs - ROLL_DELAY * age) / ROLL);
            let (x, y, depth) = self.shape.point(age, place.tone(), place.height, secs);
            let detour = (there * PI).sin() * (chance(place.number(), 6.0) - 0.5) * 16.0;
            dot.x = mix(dot.x, WIDTH / 2.0 + x, there);
            dot.y = mix(dot.y, HEIGHT / 2.0 - y, there) + detour;
            let front = ((depth / 19.0).clamp(-1.0, 1.0) + 1.0) / 2.0;
            let lit = (0.1 + 0.9 * front * front) * (0.45 + 0.55 * place.height);
            dot.alpha = mix(dot.alpha, lit, there);
            let radius = 0.5 + 0.55 * front + 0.25 * place.height;
            dot.radius = mix(dot.radius, radius, there);
            // A light runs from the newest sound to the oldest, again and again.
            let away = ((age - secs * 0.6).rem_euclid(1.0) - 0.5).abs();
            if there > 0.9 && away > 0.455 && front > 0.35 {
                dot.ink = Ink::Clay;
                dot.alpha = 0.95;
            } else if dot.ink == Ink::Clay {
                dot.ink = Ink::Paper;
            }
            (place, dot)
        })
    }
}

/// A dot of the landscape.
struct Place {
    row: usize,
    column: usize,
    height: f64,
}

impl Place {
    /// From the lowest tone at 0 to the highest at 1.
    fn tone(&self) -> f64 {
        self.row as f64 / (TONES - 1) as f64
    }

    /// From the newest sound at 0 to nearly 1.
    fn age(&self) -> f64 {
        self.column as f64 / COLUMNS as f64
    }

    fn number(&self) -> f64 {
        (self.column * TONES + self.row) as f64
    }
}

/// Hears how loud each tone is, compared with the voice and with the noise of the room. So a soft voice
/// and a distant microphone make hills too.
pub(super) struct Ear {
    /// The level in dB that reaches the top. It goes up with a loud voice and slowly down again.
    loudest: f64,
    /// The level of each tone in dB while nobody speaks.
    noise: [f64; TONES],
}

impl Ear {
    pub(super) const fn new() -> Self {
        Self {
            loudest: -45.0,
            noise: [-60.0; TONES],
        }
    }

    /// The height of each tone in `samples`, from 0 to 1, `now` seconds after the start.
    pub(super) fn heights(&mut self, now: f64, samples: &[f32], rate: u32) -> [f64; TONES] {
        /// From the top to a flat landscape, in dB.
        const RANGE: f64 = 34.0;
        /// The top is at least this far above the floor, or the noise itself would make hills.
        const LEAST: f64 = 16.0;
        /// Noise goes up and down by itself.
        const ABOVE_NOISE: f64 = 9.0;
        /// Until then the microphone may hear the sound of the start, which can be much louder than
        /// the voice.
        const SOUND: f64 = 0.5;
        // Before the microphone runs, there is no noise to learn from.
        if samples.iter().all(|&sample| sample == 0.0) {
            return [0.0; TONES];
        }
        let levels = levels(samples, rate);
        for (noise, level) in self.noise.iter_mut().zip(levels) {
            // Down with every pause between two syllables, and up only slowly.
            let step = match level < *noise {
                true => 0.25 * (level - *noise),
                false => 0.1 + 0.006 * (level - *noise),
            };
            *noise = (*noise + step).clamp(-84.0, -44.0);
        }
        if now < SOUND {
            self.loudest = Self::new().loudest;
        }
        let top = levels.into_iter().fold(f64::MIN, f64::max);
        self.loudest = top.max(self.loudest - 0.15);
        std::array::from_fn(|tone| {
            let quiet = self.noise[tone] + ABOVE_NOISE;
            let floor = quiet.max(self.loudest - RANGE);
            let top = self.loudest.max(quiet + LEAST);
            ((levels[tone] - floor) / (top - floor)).clamp(0.0, 1.0)
        })
    }
}

/// The level of each tone in dB.
fn levels(samples: &[f32], rate: u32) -> [f64; TONES] {
    const LOWEST: f64 = 130.0;
    const HIGHEST: f64 = 4800.0;
    /// Frequencies to look at for each tone.
    const EACH: usize = 3;
    let window = |i: usize| 0.5 - 0.5 * (TAU * (i as f64 + 0.5) / samples.len() as f64).cos();
    let level = |frequency: f64| {
        let turn = TAU * frequency / f64::from(rate);
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (i, &sample) in samples.iter().enumerate() {
            let (sin, cos) = (turn * i as f64).sin_cos();
            let sample = f64::from(sample) * window(i);
            real += sample * cos;
            imaginary += sample * sin;
        }
        let loud = 4.0 * f64::hypot(real, imaginary) / samples.len() as f64;
        // High tones of a voice are much softer than low ones.
        20.0 * loud.max(1e-6).log10() + 6.0 * (frequency / 500.0).log2().max(0.0)
    };
    std::array::from_fn(|tone| {
        let frequency = |i: usize| {
            let share = (tone * EACH + i) as f64 / (TONES * EACH - 1) as f64;
            LOWEST * (HIGHEST / LOWEST).powf(share)
        };
        (0..EACH)
            .map(|i| level(frequency(i)))
            .fold(f64::MIN, f64::max)
    })
}

/// Slow at both ends.
fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn mix(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

/// Always the same number from 0 to 1 for a dot.
fn chance(number: f64, purpose: f64) -> f64 {
    ((number * 12.9898 + purpose * 78.233).sin() * 43758.5453).rem_euclid(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn tone(frequency: f64, loud: f64) -> Vec<f32> {
        (0..RATE / 30)
            .map(|i| (loud * (TAU * frequency * f64::from(i) / f64::from(RATE)).sin()) as f32)
            .collect()
    }

    fn voice(shape: Shape) -> Voice {
        let mut voice = Voice::new(shape);
        for frame in 0..200 {
            let loud = f64::from(frame % 9) / 8.0;
            voice.push(f64::from(frame) / 30.0, [loud; TONES]);
        }
        voice
    }

    #[test]
    fn a_tone_is_a_hill_at_its_place() {
        let highest = |frequency| {
            let heights = Ear::new().heights(1.0, &tone(frequency, 0.2), RATE);
            (0..TONES).max_by(|&a, &b| heights[a].total_cmp(&heights[b]))
        };
        assert_eq!(highest(150.0), Some(0));
        assert_eq!(highest(4500.0), Some(TONES - 1));
        assert!(highest(400.0) < highest(1500.0));
        for silent in [tone(400.0, 0.0), Vec::new()] {
            assert_eq!(Ear::new().heights(1.0, &silent, RATE), [0.0; TONES]);
        }
    }

    #[test]
    fn a_soft_voice_makes_hills_and_the_noise_of_a_room_does_not() {
        for (noise, voice) in [(0.0002, 0.004), (0.002, 0.04), (0.01, 0.3)] {
            let mut ear = Ear::new();
            let mut random = 1_u32;
            let mut hear = |voice: f64| {
                let samples = tone(400.0, voice).into_iter().map(|sample| {
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    sample + (noise * (f64::from(random) / f64::from(u32::MAX) - 0.5) * 2.0) as f32
                });
                let heights = ear.heights(1.0, &samples.collect::<Vec<_>>(), RATE);
                heights.into_iter().fold(0.0, f64::max)
            };
            let highest = |heights: Vec<f64>| heights.into_iter().fold(0.0, f64::max);
            let _learns = highest((0..30).map(|_| hear(0.0)).collect());
            let room = highest((0..60).map(|_| hear(0.0)).collect());
            assert!(room < 0.2, "{room} for a noise of {noise}");
            let spoken = hear(voice);
            assert!(spoken > 0.6, "{spoken} for a voice of {voice}");
        }
    }

    #[test]
    fn the_sound_of_the_start_does_not_hide_a_soft_voice() {
        let mut ear = Ear::new();
        for frame in 0..10 {
            ear.heights(f64::from(frame) * 0.033, &tone(4800.0, 0.3), RATE);
        }
        ear.heights(0.4, &tone(400.0, 0.0001), RATE);
        let spoken = ear.heights(0.6, &tone(400.0, 0.004), RATE);
        let highest = spoken.into_iter().fold(0.0, f64::max);
        assert!(highest > 0.6, "{highest}");
    }

    #[test]
    fn the_shape_of_a_few_words_is_seen_before_it_closes() {
        let voice = voice(Shape::Globe);
        // The text came 0.2 seconds after the release.
        let picture = |secs: f64| voice.closing(secs, secs - 0.2);
        assert!(picture(1.0).is_some_and(|p| p.width == WIDTH && p.word_alpha == 0.0));
        assert!(picture(1.8).is_some_and(|p| p.width < WIDTH && p.cursor.is_some()));
        assert!(picture(SEEN + FADE_OUT.end + 0.01).is_none());
    }

    #[test]
    fn every_dot_stays_in_the_display() {
        for shape in Shape::ALL {
            let voice = voice(shape);
            let inside = |picture: &Picture| {
                picture.dots.iter().all(|dot| {
                    (0.0..=WIDTH).contains(&dot.x)
                        && (0.0..=HEIGHT).contains(&dot.y)
                        && (0.0..=1.0).contains(&dot.alpha)
                })
            };
            assert!(inside(&voice.landscape()));
            for tenths in 0..100 {
                let picture = voice.rolled_up(f64::from(tenths) / 10.0);
                // On the way there a dot may take a detour.
                assert!(tenths < 7 || inside(&picture), "{shape:?} {tenths}");
                assert!(tenths < 7 || picture.dots.iter().all(|dot| dot.x < WORD_LEFT));
            }
        }
    }

    #[test]
    fn it_ends_with_a_cursor_and_then_nothing() {
        let voice = voice(Shape::Globe);
        let cursor = |done| voice.closing(2.0 + done, done).map(|p| p.cursor.is_some());
        assert_eq!(cursor(0.1), Some(false));
        assert_eq!(cursor(0.6), Some(true));
        assert_eq!(cursor(0.8), Some(false));
        assert_eq!(cursor(1.1), Some(true));
        assert_eq!(cursor(1.5), None);
    }

    #[test]
    fn what_is_transcribed_has_its_own_color() {
        let mut voice = voice(Shape::Globe);
        let moss = |voice: &Voice| {
            let dots = voice.landscape().dots;
            dots.iter().filter(|dot| dot.ink == Ink::Moss).count()
        };
        assert_eq!(moss(&voice), 0);
        voice.transcribed = 5.0;
        assert!(moss(&voice) > 0 && moss(&voice) < COLUMNS * TONES);
    }
}

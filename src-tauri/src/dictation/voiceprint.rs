//! The picture in the display: the voice as dots, in one of the looks. It is flat and dark until the
//! microphone is open. After the release it rolls up into one of the shapes and turns until the text is
//! there. Then it closes into a text cursor.
//!
//! Only numbers here. `display.rs` draws them.

use std::f64::consts::{PI, TAU};

use super::looks::Look;
use super::shapes::Shape;

pub(super) const WIDTH: f64 = 300.0;
pub(super) const HEIGHT: f64 = 54.0;
/// Where the word beside the dots begins.
pub(super) const WORD_LEFT: f64 = 234.0;
/// How much wider the display is for a longer word, half of it on each side.
pub(super) const LONGER: f64 = 64.0;
/// The display around the cursor.
const CLOSED_WIDTH: f64 = 36.0;

pub(super) const COLUMNS: usize = 46;
pub(super) const TONES: usize = 9;
pub(super) const PITCH: f64 = 4.25;
pub(super) const LEFT: f64 = 22.0;
pub(super) const RIGHT: f64 = LEFT + (COLUMNS - 1) as f64 * PITCH;
/// Seconds in a column.
pub(super) const STEP: f64 = 0.075;

/// Seconds for the dots to roll up, with the oldest sound last.
const ROLL: f64 = 0.36;
const ROLL_DELAY: f64 = 0.2;
pub(super) const ROLLED_UP: f64 = ROLL + ROLL_DELAY;
/// Seconds after the text was typed: the dots fall into the cursor, and it fades. Nobody waits for the
/// display, so it is quick.
const CURSOR: f64 = 0.2;
const FADE_OUT: std::ops::Range<f64> = 0.38..0.5;
const FADE_IN: f64 = 0.1;
/// Seconds for the dots to light up once the microphone is open, and how dark it is before.
const LIGHT_UP: f64 = 0.15;
const DARK: f64 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ink {
    Paper,
    /// The transcript follows the voice. A sign of progress: it does not say which sound is a text already.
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
    pub(super) cursor: Option<f64>,
    /// Around the same middle.
    pub(super) width: f64,
    /// How far the word is from `WORD_LEFT`.
    pub(super) word_x: f64,
    pub(super) word_alpha: f64,
    pub(super) alpha: f64,
}

/// What was said, as the height of each tone in each column, from 0 to 1.
#[derive(Default)]
pub(super) struct Voice {
    columns: Vec<[f64; TONES]>,
    /// Seconds since the start.
    pub(super) now: f64,
    /// The first seconds that are a text already.
    pub(super) transcribed: f64,
    pub(super) look: Look,
    pub(super) shape: Shape,
    /// The word beside the dots needs more room.
    pub(super) long_word: bool,
}

impl Voice {
    pub(super) const fn new(look: Look, shape: Shape) -> Self {
        Self {
            columns: Vec::new(),
            now: 0.0,
            transcribed: 0.0,
            look,
            shape,
            long_word: false,
        }
    }

    /// The picture of a dictation after so many others. The looks and the shapes take turns, and each
    /// look comes with another shape the next time.
    pub(super) fn after(dictations: usize) -> Self {
        let (looks, shapes) = (Look::ALL, Shape::ALL);
        let round = dictations / looks.len();
        Self::new(
            looks[dictations % looks.len()],
            shapes[(dictations + round) % shapes.len()],
        )
    }

    pub(super) fn push(&mut self, now: f64, heights: [f64; TONES]) {
        self.now = now;
        self.columns.resize(self.column(now) + 1, heights);
        if let Some(newest) = self.columns.last_mut() {
            for (height, new) in newest.iter_mut().zip(heights) {
                *height = height.max(new);
            }
        }
    }

    /// The number of the column for a time in seconds.
    pub(super) fn column(&self, secs: f64) -> usize {
        (secs / STEP) as usize
    }

    pub(super) fn height(&self, column: usize, tone: usize) -> f64 {
        self.columns
            .get(column)
            .map_or(0.0, |heights| heights[tone])
    }

    /// The same at a time in seconds, without a step between two columns.
    pub(super) fn height_at(&self, secs: f64, tone: usize) -> f64 {
        self.between_columns(secs, |column| self.height(column, tone))
    }

    /// How loud the loudest tone is at a time in seconds.
    pub(super) fn loudness(&self, secs: f64) -> f64 {
        self.between_columns(secs, |column| {
            (0..TONES).fold(0.0, |top: f64, tone| top.max(self.height(column, tone)))
        })
    }

    fn between_columns(&self, secs: f64, height: impl Fn(usize) -> f64) -> f64 {
        if secs < 0.0 {
            return 0.0;
        }
        let column = self.column(secs);
        let next = (column + 1).min(self.columns.len().saturating_sub(1));
        mix(height(column), height(next), (secs / STEP).fract())
    }

    /// `secs` after the key press, while the microphone opens. A light runs along to say so.
    pub(super) fn opening(&self, secs: f64) -> Picture {
        let dots = self.dots().map(|(place, mut dot)| {
            let away = (place.age() - secs * 1.4 + 0.2).rem_euclid(1.3) - 0.2;
            let light = 1.0 - (away / 0.2).abs().min(1.0);
            dot.alpha *= mix(DARK, 3.0, ease(light));
            dot
        });
        Picture {
            dots: dots.collect(),
            cursor: None,
            width: WIDTH,
            word_x: 0.0,
            word_alpha: 0.0,
            // The first picture is seen already.
            alpha: ease(0.3 + secs / FADE_IN),
        }
    }

    /// While the user speaks.
    pub(super) fn speaking(&self) -> Picture {
        let light = ease(self.now / LIGHT_UP);
        let dots = self.dots().map(|(_, mut dot)| {
            dot.alpha *= mix(DARK, 1.0, light);
            dot
        });
        Picture {
            dots: dots.collect(),
            cursor: None,
            width: WIDTH + 2.0 * self.moved(),
            word_x: -self.moved(),
            word_alpha: light,
            alpha: 1.0,
        }
    }

    /// `secs` after the release.
    pub(super) fn rolled_up(&self, secs: f64) -> Picture {
        Picture {
            dots: self.rolling(secs).map(|(_, dot)| dot).collect(),
            cursor: None,
            width: self.rolling_width(secs),
            word_x: 0.0,
            word_alpha: 1.0,
            alpha: 1.0,
        }
    }

    /// `secs` after the release and `typed` after the text was typed. `None` when nothing is left.
    pub(super) fn closing(&self, secs: f64, typed: f64) -> Option<Picture> {
        if typed >= FADE_OUT.end {
            return None;
        }
        // Dots that still roll up go on to the cursor from where they are.
        let dots = self.rolling(secs).map(|(place, mut dot)| {
            let falls = ease((typed - 0.06 * chance(place.number(), 7.0)) / 0.2);
            dot.x = mix(dot.x, WIDTH / 2.0, falls);
            dot.y = mix(dot.y, HEIGHT / 2.0 - (place.tone() - 0.5) * 21.0, falls);
            if falls > 0.3 {
                dot.ink = Ink::Clay;
            }
            dot.alpha = mix(dot.alpha, 0.8, falls);
            dot
        });
        let faded = (typed - FADE_OUT.start) / (FADE_OUT.end - FADE_OUT.start);
        Some(Picture {
            dots: match typed > 0.3 {
                true => Vec::new(),
                false => dots.collect(),
            },
            cursor: (typed > CURSOR).then(|| 22.0 * ease((typed - CURSOR) / 0.1)),
            width: mix(
                self.rolling_width(secs),
                CLOSED_WIDTH,
                ease((typed - 0.05) / 0.25),
            ),
            word_x: 0.0,
            word_alpha: 1.0 - (typed / 0.1).min(1.0),
            alpha: 1.0 - ease(faded),
        })
    }

    /// How far the dots are to the left of their place, to make room for a long word.
    fn moved(&self) -> f64 {
        match self.long_word {
            true => LONGER / 2.0 * ease(self.now / LIGHT_UP),
            false => 0.0,
        }
    }

    /// The room for a long word goes away after the release.
    fn rolling_width(&self, secs: f64) -> f64 {
        WIDTH + 2.0 * self.moved() * (1.0 - ease(secs / ROLLED_UP))
    }

    /// From the back to the front.
    fn dots(&self) -> impl Iterator<Item = (Place, Dot)> + '_ {
        let newest = self.column(self.now) as f64;
        let transcribed = 0.0..self.transcribed / STEP;
        let places = (0..TONES).rev();
        places
            .flat_map(|row| (0..COLUMNS).map(move |column| (row, column)))
            .map(move |(row, column)| {
                let spot = self.look.spot(self, row, column);
                // Every look turns green from its oldest dots on, as fast as the landscape. Most looks
                // show only the last second or two, which are hardly ever transcribed yet.
                let said = newest - (spot.age * COLUMNS as f64).round();
                let ink = match spot.is_live {
                    true => Ink::Clay,
                    false if transcribed.contains(&said) => Ink::Moss,
                    false => Ink::Paper,
                };
                let place = Place {
                    row,
                    column,
                    height: spot.height,
                };
                let dot = Dot {
                    x: spot.x - self.moved(),
                    y: spot.y,
                    radius: spot.radius,
                    ink,
                    alpha: spot.alpha.min(1.0),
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
            // Some looks fill the display, and there a detour could lead out of it.
            let y = mix(dot.y, HEIGHT / 2.0 - y, there) + detour;
            dot.y = y.clamp(1.0, HEIGHT - 1.0);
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

/// Which dot it is, and how loud the voice is there.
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
pub(super) fn chance(number: f64, purpose: f64) -> f64 {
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

    fn voice(look: Look, shape: Shape) -> Voice {
        let mut voice = Voice::new(look, shape);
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

    fn pairs() -> impl Iterator<Item = (Look, Shape)> {
        Look::ALL
            .into_iter()
            .flat_map(|look| Shape::ALL.map(|shape| (look, shape)))
    }

    /// When the text came after the release: at once, while the dots roll up, and after a long wait.
    const TYPED_AFTER: [f64; 4] = [0.0, 0.2, 0.5, 3.0];

    #[test]
    fn the_first_picture_is_seen_and_brighter_once_the_microphone_is_open() {
        let bright = |picture: Picture| picture.dots.iter().map(|dot| dot.alpha).sum::<f64>();
        for look in Look::ALL {
            let mut voice = Voice::new(look, Shape::Globe);
            assert!(voice.opening(0.0).alpha > 0.1);
            assert_eq!(voice.opening(0.08).alpha, 1.0);
            assert_eq!(voice.opening(0.08).word_alpha, 0.0);
            voice.push(0.0, [0.0; TONES]);
            let dark = bright(voice.speaking());
            voice.push(0.2, [0.0; TONES]);
            assert_eq!(voice.speaking().word_alpha, 1.0);
            assert!(bright(voice.speaking()) > 1.4 * dark, "{look:?}");
        }
    }

    #[test]
    fn every_look_comes_with_every_shape() {
        let mut pairs = Vec::new();
        for dictations in 0..36 {
            let (voice, next) = (Voice::after(dictations), Voice::after(dictations + 1));
            assert!(voice.look != next.look && voice.shape != next.shape);
            assert!(!pairs.contains(&(voice.look, voice.shape)));
            pairs.push((voice.look, voice.shape));
        }
    }

    #[test]
    fn every_look_follows_the_voice() {
        for look in Look::ALL {
            // How much light there is, and how far the dots are from where they are in silence.
            let seen = |loud: f64| {
                let still = Voice {
                    columns: vec![[0.0; TONES]; 40],
                    now: 2.95,
                    ..Voice::new(look, Shape::Globe)
                };
                let mut voice = Voice::new(look, Shape::Globe);
                voice.columns = vec![[loud; TONES]; 40];
                voice.now = still.now;
                let (dots, still) = (voice.speaking().dots, still.speaking().dots);
                let light =
                    |dots: &[Dot]| dots.iter().map(|dot| dot.alpha * dot.radius).sum::<f64>();
                let way = |(a, b): (&Dot, &Dot)| (a.x - b.x).hypot(a.y - b.y);
                (
                    light(&dots) / light(&still),
                    dots.iter().zip(&still).map(way).fold(0.0, f64::max),
                )
            };
            let (soft, loud) = (seen(0.35), seen(1.0));
            assert!(soft.0 > 1.4 && soft.1 > 0.9, "{look:?} {soft:?}");
            assert!(
                loud.0 > 1.6 * soft.0 && loud.1 > 1.5 * soft.1,
                "{look:?} {loud:?}"
            );
        }
    }

    #[test]
    fn it_closes_into_a_cursor_within_half_a_second() {
        let voice = voice(Look::Landscape, Shape::Globe);
        for after in TYPED_AFTER {
            let picture = |typed: f64| voice.closing(after + typed, typed);
            assert!(picture(0.1).is_some_and(|p| p.width < WIDTH && p.word_alpha == 0.0));
            assert!(picture(0.35).is_some_and(|p| p.dots.is_empty() && p.width == CLOSED_WIDTH));
            for hundredths in 25..50 {
                let cursor = picture(f64::from(hundredths) / 100.0).and_then(|p| p.cursor);
                assert!(cursor.is_some_and(|height| height > 5.0), "{hundredths}");
            }
            assert!(picture(0.5).is_none());
        }
    }

    #[test]
    fn every_look_goes_over_into_every_shape_without_a_jump() {
        for (look, shape) in pairs() {
            let voice = voice(look, shape);
            let mut last = voice.speaking().dots;
            for frame in 0..60 {
                let dots = voice.rolled_up(f64::from(frame) / 60.0).dots;
                for (dot, last) in dots.iter().zip(&last) {
                    let way = (dot.x - last.x).hypot(dot.y - last.y);
                    assert!(way < 16.0, "{look:?} {shape:?} {frame}: {way}");
                }
                last = dots;
            }
        }
    }

    #[test]
    fn dots_go_to_the_cursor_from_where_they_are() {
        for (look, shape) in pairs() {
            let voice = voice(look, shape);
            for after in TYPED_AFTER {
                let mut last = voice.rolled_up(after).dots;
                for milliseconds in (0..300).step_by(10) {
                    let typed = f64::from(milliseconds) / 1000.0;
                    let dots = voice.closing(after + typed, typed).unwrap().dots;
                    for (dot, last) in dots.iter().zip(&last) {
                        let way = (dot.x - last.x).hypot(dot.y - last.y);
                        assert!(way < 14.0, "{look:?} {shape:?} {after} {typed}: {way}");
                    }
                    last = dots;
                }
            }
        }
    }

    #[test]
    fn every_dot_stays_in_the_display() {
        let inside = |picture: &Picture| {
            let side = (WIDTH - picture.width) / 2.0;
            picture.dots.iter().all(|dot| {
                (side..=WIDTH - side).contains(&dot.x)
                    && (0.0..=HEIGHT).contains(&dot.y)
                    && (0.0..=1.0).contains(&dot.alpha)
            })
        };
        let before_word = |dot: &Dot, picture: &Picture| dot.x < WORD_LEFT + picture.word_x;
        for (look, long_word) in Look::ALL.into_iter().flat_map(|l| [(l, false), (l, true)]) {
            let silent = Voice::new(look, Shape::Globe);
            let mut voice = Voice::new(look, Shape::Globe);
            voice.long_word = long_word;
            for frame in 0..600 {
                assert!(inside(&silent.opening(f64::from(frame) / 60.0)));
                let loud = f64::from(frame % 9) / 8.0;
                voice.push(f64::from(frame) / 30.0, [loud; TONES]);
                let picture = voice.speaking();
                assert!(inside(&picture), "{look:?} {frame}");
                assert!(picture.dots.iter().all(|dot| before_word(dot, &picture)));
            }
        }
        for (look, shape, long_word) in pairs().flat_map(|(l, s)| [(l, s, false), (l, s, true)]) {
            let mut voice = voice(look, shape);
            voice.long_word = long_word;
            for hundredths in 0..1000 {
                let secs = f64::from(hundredths) / 100.0;
                let picture = voice.rolled_up(secs);
                assert!(inside(&picture), "{look:?} {shape:?} {secs}");
                assert!(picture.dots.iter().all(|dot| before_word(dot, &picture)));
                for after in TYPED_AFTER {
                    let picture = voice.closing(after + secs, secs);
                    assert!(
                        picture.is_none_or(|p| inside(&p)),
                        "{look:?} {shape:?} {after} {secs}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_newest_sound_and_what_is_transcribed_have_their_own_color() {
        for look in Look::ALL {
            let mut voice = Voice::new(look, Shape::Globe);
            voice.push(6.0, [0.8; TONES]);
            let dots = |voice: &Voice, ink| {
                let dots = voice.speaking().dots;
                dots.iter().filter(|dot| dot.ink == ink).count()
            };
            assert!((1..60).contains(&dots(&voice, Ink::Clay)), "{look:?}");
            assert_eq!(dots(&voice, Ink::Moss), 0);
            // The oldest dots are 3.5 seconds back.
            voice.transcribed = 4.5;
            let moss = dots(&voice, Ink::Moss);
            assert!(moss > 60 && moss < COLUMNS * TONES - 60, "{look:?} {moss}");
        }
    }
}

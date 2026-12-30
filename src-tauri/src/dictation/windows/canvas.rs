//! Draws the few forms of the display into a picture with transparent places, as a layered window of
//! Windows wants it. Sizes are those of the Mac, and `scale` turns them into the dots of the screen.

/// Red, green and blue from 0 to 255, and how much covers what is below, from 0 to 1.
#[derive(Clone, Copy)]
pub(super) struct Color(pub [f64; 3], pub f64);

#[derive(Clone, Copy)]
pub(super) struct Rect {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

/// How much of each dot a text covers, from 0 to 255.
pub(super) struct Mask {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) dots: Vec<u8>,
}

pub(super) struct Canvas {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) scale: f64,
    /// Blue, green, red and how much is covered, each from 0 to 255 and already multiplied with the last.
    pub(super) dots: Vec<[u8; 4]>,
}

impl Canvas {
    pub(super) fn new(width: f64, height: f64, scale: f64) -> Self {
        let size = |length: f64| (length * scale).ceil().max(1.0) as usize;
        let (width, height) = (size(width), size(height));
        Self {
            width,
            height,
            scale,
            dots: vec![[0; 4]; width * height],
        }
    }

    pub(super) fn clear(&mut self) {
        self.dots.fill([0; 4]);
    }

    /// Fills a rectangle with round corners. With a corner of half its size it is a circle.
    pub(super) fn fill(&mut self, rect: Rect, corner: f64, color: Color) {
        self.shape(rect, corner, color, cover);
    }

    /// Draws a line inside of its edge.
    pub(super) fn border(&mut self, rect: Rect, corner: f64, line: f64, color: Color) {
        let line = line * self.scale;
        self.shape(rect, corner, color, |outside| {
            cover(outside) - cover(outside + line)
        });
    }

    /// `covers` gets how far the middle of a dot is outside of the shape.
    fn shape(&mut self, rect: Rect, corner: f64, color: Color, covers: impl Fn(f64) -> f64) {
        let scaled = |length: f64| length * self.scale;
        let (half_width, half_height) = (scaled(rect.width) / 2.0, scaled(rect.height) / 2.0);
        let (middle_x, middle_y) = (scaled(rect.x) + half_width, scaled(rect.y) + half_height);
        let corner = scaled(corner).min(half_width).min(half_height);
        let (rows, columns) = (
            range(middle_y, half_height, self.height),
            range(middle_x, half_width, self.width),
        );
        for row in rows {
            for column in columns.clone() {
                let x = (column as f64 + 0.5 - middle_x).abs() - (half_width - corner);
                let y = (row as f64 + 0.5 - middle_y).abs() - (half_height - corner);
                let outside = x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - corner;
                self.mix(row, column, color, covers(outside));
            }
        }
    }

    /// Draws a text with its left upper corner at `x` and `y`.
    pub(super) fn text(&mut self, mask: &Mask, x: f64, y: f64, color: Color) {
        let left = (x * self.scale).round() as isize;
        let top = (y * self.scale).round() as isize;
        for (index, &covered) in mask.dots.iter().enumerate().filter(|(_, &dot)| dot > 0) {
            let row = top + (index / mask.width) as isize;
            let column = left + (index % mask.width) as isize;
            let is_inside = (0..self.height as isize).contains(&row)
                && (0..self.width as isize).contains(&column);
            if is_inside {
                let covered = f64::from(covered) / 255.0;
                self.mix(row as usize, column as usize, color, covered);
            }
        }
    }

    fn mix(&mut self, row: usize, column: usize, Color(ink, alpha): Color, covered: f64) {
        let alpha = (alpha * covered).clamp(0.0, 1.0);
        if alpha == 0.0 {
            return;
        }
        let below = &mut self.dots[row * self.width + column];
        let [red, green, blue] = ink;
        for (dot, new) in below.iter_mut().zip([blue, green, red, 255.0]) {
            *dot = (new * alpha + f64::from(*dot) * (1.0 - alpha)).round() as u8;
        }
    }
}

/// How much of a dot is covered whose middle is this far outside of an edge.
fn cover(outside: f64) -> f64 {
    (0.5 - outside).clamp(0.0, 1.0)
}

/// The dots of a row or a column that a shape touches.
fn range(middle: f64, half: f64, end: usize) -> std::ops::Range<usize> {
    let from = (middle - half - 1.0).floor().max(0.0) as usize;
    let to = (middle + half + 1.0).ceil().max(0.0) as usize;
    from.min(end)..to.min(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Color = Color([255.0; 3], 1.0);
    const ALL: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 20.0,
        height: 10.0,
    };

    #[test]
    fn a_round_shape_leaves_its_corners_free() {
        let mut canvas = Canvas::new(20.0, 10.0, 1.5);
        assert_eq!((canvas.width, canvas.height), (30, 15));
        canvas.fill(ALL, 5.0, WHITE);
        assert_eq!(canvas.dots[0], [0; 4]);
        assert_eq!(canvas.dots[7 * 30 + 15], [255; 4]);
        // The middle of the left edge is covered too.
        assert!(canvas.dots[7 * 30][3] > 200);
    }

    #[test]
    fn half_covered_dots_are_multiplied() {
        let mut canvas = Canvas::new(20.0, 10.0, 1.0);
        canvas.fill(ALL, 0.0, Color([200.0, 100.0, 0.0], 0.5));
        assert_eq!(canvas.dots[5 * 20 + 10], [0, 50, 100, 128]);
    }

    #[test]
    fn a_border_leaves_the_middle_free() {
        let mut canvas = Canvas::new(20.0, 10.0, 1.0);
        canvas.border(ALL, 0.0, 1.0, WHITE);
        assert_eq!(canvas.dots[5 * 20], [255; 4]);
        assert_eq!(canvas.dots[5 * 20 + 1], [0; 4]);
    }

    #[test]
    fn a_text_outside_of_the_picture_is_cut() {
        let mask = Mask {
            width: 2,
            height: 1,
            dots: vec![255, 255],
        };
        let mut canvas = Canvas::new(20.0, 10.0, 1.0);
        canvas.text(&mask, 19.0, 9.0, WHITE);
        assert_eq!(canvas.dots[9 * 20 + 19], [255; 4]);
        assert_eq!(canvas.dots.iter().filter(|dot| dot[3] > 0).count(), 1);
    }
}

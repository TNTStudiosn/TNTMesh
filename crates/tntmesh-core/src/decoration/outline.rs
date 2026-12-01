use glam::DVec2;
use harfrust::font::glyph::outline::PathSink;

use crate::{Error, Result};

pub(super) struct Outline {
    tolerance_squared: f64,
    last: DVec2,
    contour: Vec<DVec2>,
    contours: Vec<Vec<[f64; 2]>>,
    count: usize,
    invalid: bool,
}

impl Outline {
    pub(super) fn new(tolerance: f64) -> Self {
        Self {
            tolerance_squared: tolerance * tolerance,
            last: DVec2::ZERO,
            contour: Vec::new(),
            contours: Vec::new(),
            count: 0,
            invalid: false,
        }
    }

    pub(super) fn move_to(&mut self, point: DVec2) {
        self.close();
        self.line_to(point);
    }

    pub(super) fn line_to(&mut self, point: DVec2) {
        if self.invalid
            || !point.is_finite()
            || point.abs().max_element() > 50_000.0
            || self.count >= 100_000
        {
            self.invalid = true;
            return;
        }
        if self
            .contour
            .last()
            .is_none_or(|point_before| point_before.distance_squared(point) > 1e-16)
        {
            self.contour.push(point);
            self.count += 1;
        }
        self.last = point;
    }

    pub(super) fn quad_to(&mut self, control: DVec2, end: DVec2) {
        let begin = self.last;
        self.cubic_to(
            begin.lerp(control, 2.0 / 3.0),
            end.lerp(control, 2.0 / 3.0),
            end,
        );
    }

    pub(super) fn cubic_to(&mut self, first: DVec2, second: DVec2, end: DVec2) {
        self.flatten([self.last, first, second, end], 0);
    }

    fn flatten(&mut self, [a, b, c, d]: [DVec2; 4], level: u8) {
        if self.invalid {
            return;
        }
        let chord = d - a;
        let distance = |point: DVec2| {
            let fraction = if chord.length_squared() > 0.0 {
                ((point - a).dot(chord) / chord.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (point - (a + fraction * chord)).length_squared()
        };
        if distance(b).max(distance(c)) <= self.tolerance_squared {
            self.line_to(d);
        } else if level < 14 {
            let ab = a.midpoint(b);
            let bc = b.midpoint(c);
            let cd = c.midpoint(d);
            let abc = ab.midpoint(bc);
            let bcd = bc.midpoint(cd);
            let mid = abc.midpoint(bcd);
            self.flatten([a, ab, abc, mid], level + 1);
            self.flatten([mid, bcd, cd, d], level + 1);
        } else {
            self.invalid = true;
        }
    }

    pub(super) fn close(&mut self) {
        if let Some((&first, &last)) = self.contour.first().zip(self.contour.last())
            && first.distance_squared(last) <= 1e-16
        {
            self.contour.pop();
        }
        if self.contour.len() >= 3 {
            self.contours.push(
                self.contour
                    .drain(..)
                    .map(|point| point.to_array())
                    .collect(),
            );
        } else {
            self.contour.clear();
        }
    }

    pub(super) fn finish(mut self) -> Result<Vec<Vec<[f64; 2]>>> {
        self.close();
        if self.invalid {
            return Err(Error::Invalid(
                "The design outline exceeds the complexity limit",
            ));
        }
        Ok(self.contours)
    }

    pub(super) fn font_pen(&mut self, scale: f64, offset: DVec2) -> FontPen<'_> {
        FontPen {
            outline: self,
            scale,
            offset,
        }
    }
}

pub(super) struct FontPen<'a> {
    outline: &'a mut Outline,
    scale: f64,
    offset: DVec2,
}

impl FontPen<'_> {
    fn point(&self, x: f32, y: f32) -> DVec2 {
        self.offset + self.scale * DVec2::new(f64::from(x), f64::from(y))
    }
}

impl PathSink for FontPen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.outline.move_to(self.point(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.outline.line_to(self.point(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.outline.quad_to(self.point(x1, y1), self.point(x, y));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.outline
            .cubic_to(self.point(x1, y1), self.point(x2, y2), self.point(x, y));
    }

    fn close(&mut self) {
        self.outline.close();
    }
}

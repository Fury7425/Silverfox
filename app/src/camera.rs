//! Which part of the film the window shows. Lengths in um on the film; `window` in screen points.

/// Space left around the whole photo, in points.
const EDGE: f64 = 22.0;

#[derive(Clone, Copy, Debug)]
struct Flight {
    /// The place that both views show at the same spot of the window, and that spot as a share of the window's width from its middle.
    at: (f64, f64),
    spot: (f64, f64),
    from: f64,
    to: f64,
    start: f64,
    seconds: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// Middle and width of the view.
    pub x: f64,
    pub y: f64,
    pub wide: f64,
    /// The whole photo is in view, and stays so when the window changes.
    pub whole: bool,
    frame: (f64, f64),
    window: (f64, f64),
    /// Closest view. Film whose development is not known has no crystals to look at.
    least: f64,
    flight: Option<Flight>,
}

impl Camera {
    pub fn new(frame: (f64, f64), window: (f64, f64)) -> Camera {
        let mut c = Camera { x: 0.0, y: 0.0, wide: 1.0, whole: true, frame, window, least: 5.0, flight: None };
        c.place(0.0, 0.0, f64::MAX);
        c
    }

    /// Follows the window, and the film format: the same part of the photo stays in view.
    pub fn fit_to(&mut self, frame: (f64, f64), window: (f64, f64), least: f64) {
        let k = frame.0 / self.frame.0;
        (self.frame, self.window, self.least) = (frame, window, least);
        if k != 1.0 {
            self.flight = None;
        }
        let wide = if self.whole { f64::MAX } else { self.wide * k };
        self.place(self.x * k, self.y * k, wide);
    }

    pub fn widest(&self) -> f64 {
        let ((w, h), (a, b)) = (self.frame, self.window);
        (w * a / (a - 2.0 * EDGE).max(1.0)).max(h * a / (b - 2.0 * EDGE).max(1.0))
    }

    pub fn tall(&self) -> f64 {
        self.wide * self.window.1 / self.window.0
    }

    /// Film per screen point.
    pub fn dot(&self) -> f64 {
        self.wide / self.window.0
    }

    /// Shows this view, as far as the photo reaches.
    pub fn place(&mut self, x: f64, y: f64, wide: f64) {
        let most = self.widest();
        self.wide = wide.min(most).max(self.least.min(most));
        let dot = self.dot();
        let within = |c: f64, view: f64, whole: f64| {
            let a = view / 2.0 - EDGE * dot;
            if a > whole - a { whole / 2.0 } else { c.clamp(a, whole - a) }
        };
        self.x = within(x, self.wide, self.frame.0);
        self.y = within(y, self.tall(), self.frame.1);
        self.whole = self.wide > most * 0.999;
    }

    /// Place on the film at a spot of the window, in shares of its width from the middle.
    pub fn at(&self, spot: (f64, f64)) -> (f64, f64) {
        (self.x + spot.0 * self.wide, self.y + spot.1 * self.wide)
    }

    /// Keeps the place under `spot` where it is.
    pub fn zoom(&mut self, by: f64, spot: (f64, f64)) {
        self.flight = None;
        let (x, y) = self.at(spot);
        let wide = (self.wide * by).min(self.widest()).max(self.least);
        self.place(x - spot.0 * wide, y - spot.1 * wide, wide);
    }

    pub fn fly(&mut self, (x, y, wide): (f64, f64, f64), now: f64) {
        let d = wide - self.wide;
        let spot = if d.abs() < 1e-6 { (0.0, 0.0) } else { ((self.x - x) / d, (self.y - y) / d) };
        let seconds = (0.26 + 0.17 * (wide / self.wide).ln().abs()).min(1.5);
        self.flight = Some(Flight { at: self.at(spot), spot, from: self.wide, to: wide, start: now, seconds });
    }

    pub fn fly_out(&mut self, now: f64) {
        self.fly((self.frame.0 / 2.0, self.frame.1 / 2.0, self.widest()), now);
    }

    pub fn stop(&mut self) {
        self.flight = None;
    }

    /// Moves along a flight. Returns whether there is more to come.
    pub fn step(&mut self, now: f64) -> bool {
        let Some(f) = self.flight else { return false };
        let t = ((now - f.start) / f.seconds).clamp(0.0, 1.0);
        let e = if t < 0.5 { 4.0 * t.powi(3) } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 };
        let wide = f.from * (f.to / f.from).powf(e);
        self.place(f.at.0 - f.spot.0 * wide, f.at.1 - f.spot.1 * wide, wide);
        if t >= 1.0 {
            self.flight = None;
        }
        self.flight.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera::new((36000.0, 24000.0), (900.0, 500.0))
    }

    #[test]
    fn starts_with_the_whole_photo_in_the_middle() {
        let c = camera();
        assert!(c.whole && (c.x - 18000.0).abs() < 1e-6 && (c.y - 12000.0).abs() < 1e-6 && c.tall() >= 24000.0);
    }

    #[test]
    fn zooming_keeps_the_place_under_the_pointer() {
        let mut c = camera();
        c.zoom(0.1, (0.0, 0.0));
        let spot = (0.2, -0.1);
        let before = c.at(spot);
        c.zoom(0.01, spot);
        let after = c.at(spot);
        assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6);
    }

    #[test]
    fn a_flight_ends_where_it_should() {
        let mut c = camera();
        c.fly((9000.0, 8000.0, 50.0), 0.0);
        while c.step(9.0) {}
        assert!((c.x - 9000.0).abs() < 1e-3 && (c.y - 8000.0).abs() < 1e-3 && (c.wide - 50.0).abs() < 1e-6);
    }
}

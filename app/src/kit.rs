//! The controls of the window: buttons, switches, faders and dials. Shapes go to a `Skin`, texts straight to the painter.

use crate::skin::{Ink, Skin, Slab};
use eframe::egui::{
    Align2, CornerRadius, CursorIcon, EventFilter, FontFamily, FontId, Galley, Id, Key, Modifiers, Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke,
    StrokeKind, TextureId, Ui, WidgetInfo, layers::ShapeIdx, pos2, text::LayoutJob, vec2,
};
use std::sync::Arc;

/// Colours of the body. Orange means one thing: you moved this away from the real film.
pub struct Theme {
    pub dark: bool,
    pub body: Ink,
    pub lift: Ink,
    pub pit: Ink,
    pub ink: Ink,
    pub sub: Ink,
    pub mark: Ink,
    pub mark_ink: Ink,
    hi: Ink,
    lo: Ink,
    edge: Ink,
    pub line: Ink,
    key: (Ink, Ink),
    pub key_ink: Ink,
    pill: (Ink, Ink),
    metal: (Ink, Ink),
    grip: (Ink, Ink),
    cap: (Ink, Ink),
    notch: Ink,
}

pub const SILVER: Theme = Theme {
    dark: false,
    body: Ink::new(0xdfe1e5, 1.0),
    lift: Ink::new(0xe9ebee, 1.0),
    pit: Ink::new(0xcdd0d6, 1.0),
    ink: Ink::new(0x23252a, 1.0),
    sub: Ink::new(0x535760, 1.0),
    mark: Ink::new(0xdd4a07, 1.0),
    mark_ink: Ink::new(0xa43502, 1.0),
    hi: Ink::new(0xffffff, 0.88),
    lo: Ink::new(0x70788c, 0.42),
    edge: Ink::new(0xffffff, 0.8),
    line: Ink::new(0x262c3a, 0.16),
    key: (Ink::new(0x3d4046, 1.0), Ink::new(0x212327, 1.0)),
    key_ink: Ink::new(0xf5f6f8, 1.0),
    pill: (Ink::new(0xfbfbfc, 1.0), Ink::new(0xe9ebee, 1.0)),
    metal: (Ink::new(0xfbfbfc, 1.0), Ink::new(0xc3c7ce, 1.0)),
    grip: (Ink::new(0x8f949e, 1.0), Ink::new(0xeceef0, 1.0)),
    cap: (Ink::new(0xfbfbfc, 1.0), Ink::new(0xc3c7ce, 1.0)),
    notch: Ink::new(0x535760, 1.0),
};

pub const DARK: Theme = Theme {
    dark: true,
    body: Ink::new(0x2b2d31, 1.0),
    lift: Ink::new(0x33363b, 1.0),
    pit: Ink::new(0x202226, 1.0),
    ink: Ink::new(0xeef0f2, 1.0),
    sub: Ink::new(0xa9adb6, 1.0),
    mark: Ink::new(0xff7a33, 1.0),
    mark_ink: Ink::new(0xff9257, 1.0),
    hi: Ink::new(0xffffff, 0.06),
    lo: Ink::new(0x000000, 0.5),
    edge: Ink::new(0xffffff, 0.1),
    line: Ink::new(0x000000, 0.5),
    key: (Ink::new(0xf4f5f7, 1.0), Ink::new(0xcdd0d6, 1.0)),
    key_ink: Ink::new(0x1d1f23, 1.0),
    pill: (Ink::new(0x50545b, 1.0), Ink::new(0x3a3d42, 1.0)),
    metal: (Ink::new(0x62666e, 1.0), Ink::new(0x26282c, 1.0)),
    grip: (Ink::new(0x17181b, 1.0), Ink::new(0x5a5e66, 1.0)),
    cap: (Ink::new(0xc9ccd3, 1.0), Ink::new(0x8d919a, 1.0)),
    notch: Ink::new(0x2b2d31, 1.0),
};

const SHADE: Ink = Ink::new(0x141822, 1.0);
/// Seconds of a press or a switch.
const QUICK: f32 = 0.14;

impl Theme {
    /// Raised from the body.
    pub fn up(&self, r: Rect, corner: f32) -> Slab {
        let none = (0.0, 0.0, 0.0, Ink::NONE);
        Slab::new(r, corner)
            .gradient(160.0, self.lift, self.body)
            .drops((-5.0, -5.0, 12.0, self.hi), (5.0, 6.0, 14.0, self.lo))
            .cuts((0.0, 1.0, 0.0, self.edge), none)
            .line(self.line)
    }

    /// Raised a little.
    pub fn low(&self, r: Rect, corner: f32) -> Slab {
        self.up(r, corner).drops((-2.0, -2.0, 5.0, self.hi), (2.0, 3.0, 6.0, self.lo))
    }

    /// Cut into it. Has no colour of its own.
    pub fn down(&self, r: Rect, corner: f32) -> Slab {
        Slab::new(r, corner).cuts((2.0, 3.0, 6.0, self.lo), (-2.0, -2.0, 5.0, self.hi)).line(self.line)
    }

    /// The large opening the photo lies in: its edge, to lie over the photo.
    pub fn well(&self, r: Rect, corner: f32) -> Slab {
        Slab::new(r, corner).cuts((4.0, 6.0, 16.0, self.lo), (-3.0, -3.0, 8.0, self.hi)).line(self.line)
    }

    /// The one important button, the chosen film and notes over the photo.
    pub fn key(&self, r: Rect, corner: f32) -> Slab {
        self.up(r, corner).gradient(180.0, self.key.0, self.key.1).cuts((0.0, 1.0, 0.0, Ink::new(0xffffff, 0.22)), (0.0, 0.0, 0.0, Ink::NONE))
    }

    /// Floats above everything.
    pub fn float(&self, r: Rect, corner: f32) -> Slab {
        self.up(r, corner).drops((0.0, 18.0, 50.0, SHADE.fade(0.34)), (0.0, 3.0, 8.0, SHADE.fade(0.16)))
    }
}

/// A number that a fader or dial sets.
#[derive(Clone)]
pub struct Range {
    pub v: f64,
    /// The real film's value.
    pub def: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Range {
    fn snap(&self, v: f64) -> f64 {
        (((v - self.min) / self.step).round() * self.step + self.min).clamp(self.min, self.max)
    }

    fn share(&self, v: f64) -> f32 {
        ((v - self.min) / (self.max - self.min)) as f32
    }

    pub fn moved(&self) -> bool {
        (self.v - self.def).abs() > 1e-6
    }
}

/// How a dial is written on.
pub struct Face<'a> {
    pub tick: f64,
    /// Numbers stand at multiples of this.
    pub number: f64,
    pub plus: bool,
    /// The button in the middle, and whether it is a switch that is on.
    pub middle: &'a str,
    pub middle_help: &'a str,
    pub on: Option<bool>,
    /// The chosen development comes without a time, so there is nothing to point at.
    pub blank: bool,
}

pub fn font(size: f32, bold: bool) -> FontId {
    FontId::new(size, FontFamily::Name(if bold { "semibold" } else { "medium" }.into()))
}

pub struct Kit<'a> {
    pub ui: &'a Ui,
    pub t: &'a Theme,
    pub painter: Painter,
    /// The body, what lies on the photo, and notes on top of that.
    skins: [Skin; 3],
    /// Which of them the controls are drawn on.
    pub level: usize,
    film: ShapeIdx,
    map: ShapeIdx,
    /// Nothing is drawn or pressed outside.
    pub clip: Rect,
}

impl<'a> Kit<'a> {
    /// `slot`: first of three buffer places that no other kit of this frame uses.
    pub fn new(ui: &'a Ui, t: &'a Theme, slot: usize) -> Kit<'a> {
        let painter = ui.painter().clone();
        let body = Skin::new(&painter, slot);
        let film = painter.add(Shape::Noop);
        let over = Skin::new(&painter, slot + 1);
        let map = painter.add(Shape::Noop);
        let top = Skin::new(&painter, slot + 2);
        Kit { ui, t, painter, skins: [body, over, top], level: 0, film, map, clip: Rect::EVERYTHING }
    }

    pub fn finish(self) {
        let screen = self.ui.ctx().viewport_rect();
        for s in self.skins {
            s.finish(&self.painter, screen);
        }
    }

    /// The photo, under everything that lies on it.
    pub fn film(&self, id: TextureId, r: Rect) {
        self.painter.set(self.film, picture(id, r));
    }

    pub fn map(&self, id: TextureId, r: Rect) {
        self.painter.set(self.map, picture(id, r));
    }

    pub fn add(&mut self, s: Slab) {
        let s = if self.clip == Rect::EVERYTHING { s } else { s.clip(self.clip) };
        self.skins[self.level].add(s);
    }

    /// 0 to 1, following a switch smoothly.
    pub fn slide(&self, id: Id, on: bool) -> f32 {
        let t = self.ui.ctx().animate_bool_with_time(id, on, QUICK);
        1.0 - (1.0 - t).powi(3)
    }

    fn pen(&self) -> Painter {
        if self.clip == Rect::EVERYTHING { self.painter.clone() } else { self.painter.with_clip_rect(self.clip) }
    }

    pub fn text(&self, at: Pos2, align: Align2, s: &str, size: f32, bold: bool, c: Ink) -> Rect {
        self.pen().text(at, align, s, font(size, bold), c.color())
    }

    pub fn lay(&self, s: &str, size: f32, bold: bool, c: Ink, wide: f32) -> Arc<Galley> {
        self.painter.layout(s.to_owned(), font(size, bold), c.color(), wide)
    }

    pub fn put(&self, at: Pos2, g: Arc<Galley>, c: Ink) {
        self.pen().galley(at, g, c.color());
    }

    /// One line, cut off with an ellipsis. Centred in the height of `r`.
    pub fn line(&self, r: Rect, s: &str, size: f32, bold: bool, c: Ink) {
        let mut job = LayoutJob::simple_singleline(s.to_owned(), font(size, bold), c.color());
        (job.wrap.max_width, job.wrap.max_rows, job.wrap.break_anywhere) = (r.width(), 1, true);
        let g = self.painter.layout_job(job);
        let at = pos2(r.left(), r.center().y - g.size().y / 2.0);
        self.put(at, g, c);
    }

    pub fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        self.painter.layout_no_wrap(s.to_owned(), font(size, bold), self.t.ink.color()).size().x
    }

    fn ring(&self, r: &Response, rect: Rect, corner: f32) {
        if r.has_focus() {
            self.pen().rect_stroke(rect.expand(3.0), CornerRadius::same((corner + 3.0) as u8), Stroke::new(2.0, self.t.ink.color()), StrokeKind::Outside);
        }
    }

    /// Something to press, without a look.
    pub fn press(&self, id: Id, rect: Rect, enabled: bool, role: Role, label: &str, selected: Option<bool>) -> Response {
        let r = self.ui.interact(rect.intersect(self.clip), id, if enabled { Sense::click() } else { Sense::hover() });
        r.widget_info(|| match selected {
            Some(s) => WidgetInfo::selected(role, enabled, s, label),
            None => WidgetInfo::labeled(role, enabled, label),
        });
        if enabled { r.on_hover_cursor(CursorIcon::PointingHand) } else { r }
    }

    /// `held`: stays pressed, as with an open menu. An empty label leaves room for a drawing.
    pub fn button(&mut self, id: Id, rect: Rect, label: &str, says: &str, key: bool, enabled: bool, held: bool) -> Response {
        let r = self.press(id, rect, enabled, Role::Button, if says.is_empty() { label } else { says }, None);
        let down = r.is_pointer_button_down_on() && enabled;
        let push = self.slide(id.with("push"), down);
        let dent = self.slide(id.with("dent"), down || held);
        let face = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.03 * push));
        let dim = if enabled { 1.0 } else { 0.45 };
        let corner = 12.0;
        if key {
            self.add(self.t.key(face, corner).opacity(dim));
            let shade = if self.t.dark { Ink::new(0xffffff, 0.22) } else { Ink::new(0x000000, 0.22) };
            self.add(Slab::new(face, corner).fill(shade).opacity(dent));
        } else {
            self.add(self.t.up(face, corner).opacity(dim));
            self.add(self.t.down(face, corner).fill(self.t.body).opacity(dent));
        }
        let c = if key { self.t.key_ink } else { self.t.ink };
        self.text(face.center(), Align2::CENTER_CENTER, label, 15.0, true, c.fade(dim));
        self.ring(&r, rect, corner);
        r
    }

    /// A switch with several places. `even`: all equally wide. Returns the place that was pressed.
    pub fn seg(&mut self, id: Id, rect: Rect, names: &[(&str, bool)], at: Option<usize>, even: bool) -> Option<usize> {
        self.add(self.t.down(rect, 13.0));
        let inner = rect.shrink(4.0);
        let widths: Vec<f32> = if even { vec![1.0; names.len()] } else { names.iter().map(|n| self.width(n.0, 15.0, true) + 28.0).collect() };
        let k = inner.width() / widths.iter().sum::<f32>().max(1.0);
        let (mut x, mut pressed) = (inner.left(), None);
        for (i, ((name, enabled), w)) in names.iter().zip(&widths).enumerate() {
            let r = Rect::from_min_size(pos2(x, inner.top()), vec2(w * k, inner.height()));
            x += w * k;
            let id = id.with(i);
            let on = at == Some(i);
            let a = self.press(id, r, *enabled, Role::RadioButton, name, Some(on));
            let shown = self.slide(id.with("on"), on);
            if shown > 0.0 {
                self.add(self.t.low(r, 9.5).gradient(160.0, self.t.pill.0, self.t.pill.1).opacity(shown));
            }
            let c = self.t.sub.mix(self.t.ink, if a.hovered() && *enabled { 1.0 } else { shown }).fade(if *enabled { 1.0 } else { 0.45 });
            self.text(r.center(), Align2::CENTER_CENTER, name, 15.0, on, c);
            self.ring(&a, r, 9.5);
            if a.clicked() {
                pressed = Some(i);
            }
        }
        pressed
    }

    /// Width that `seg` needs when its places are as wide as their names.
    pub fn seg_width(&self, names: &[&str]) -> f32 {
        names.iter().map(|n| self.width(n, 15.0, true) + 28.0).sum::<f32>() + 8.0
    }

    /// Steps from the arrow keys while `r` has the keyboard.
    fn keys(&self, r: &Response) -> f64 {
        if r.clicked() || r.drag_started() {
            r.request_focus();
        }
        if !r.has_focus() {
            return 0.0;
        }
        self.ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        self.ui.input_mut(|i| {
            let mut hit = |k: Key| i.consume_key(Modifiers::NONE, k) as i32;
            (hit(Key::ArrowRight) + hit(Key::ArrowUp) - hit(Key::ArrowLeft) - hit(Key::ArrowDown)) as f64
        })
    }

    /// A groove with a metal cap. Orange from the real film's value to the chosen one. Returns a new value.
    pub fn fader(&mut self, id: Id, rect: Rect, n: &Range, enabled: bool, label: &str) -> Option<f64> {
        let r = self.ui.interact(rect.intersect(self.clip), id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
        r.widget_info(|| WidgetInfo::slider(enabled, n.v, label));
        let (a, b) = (rect.left() + 10.0, rect.right() - 10.0);
        let x = |v: f64| a + (b - a) * n.share(v).clamp(0.0, 1.0);
        let dim = if enabled { 1.0 } else { 0.45 };
        let y = rect.center().y;
        let groove = Rect::from_min_max(pos2(rect.left(), y - 4.0), pos2(rect.right(), y + 4.0));
        if n.moved() {
            let (from, to) = (x(n.v.min(n.def)), x(n.v.max(n.def)));
            self.add(Slab::new(Rect::from_min_max(pos2(from, y - 4.0), pos2(to, y + 4.0)), 0.0).fill(self.t.mark).opacity(dim));
        }
        self.add(self.t.down(groove, 4.0).opacity(dim));
        if n.def > n.min && n.def < n.max {
            self.add(Slab::new(Rect::from_center_size(pos2(x(n.def), rect.top() + 4.5), vec2(2.0, 5.0)), 0.5).fill(self.t.sub).opacity(dim));
        }
        self.cap(pos2(x(n.v), y), n.moved(), dim);
        if r.has_focus() {
            self.ring(&r, Rect::from_center_size(pos2(x(n.v), y), vec2(20.0, 28.0)), 6.0);
        }
        let mut v = n.v + self.keys(&r) * n.step;
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked() || r.is_pointer_button_down_on()) {
            v = n.min + ((p.x - a) / (b - a)).clamp(0.0, 1.0) as f64 * (n.max - n.min);
        }
        let v = n.snap(v);
        (enabled && (v - n.snap(n.v)).abs() > 1e-9).then_some(v)
    }

    fn cap(&mut self, at: Pos2, marked: bool, dim: f32) {
        let r = Rect::from_center_size(at, vec2(20.0, 28.0));
        let side = self.t.cap.1.fade(0.9);
        self.add(
            Slab::new(r, 6.0)
                .fill(self.t.cap.0)
                .drops((0.0, 0.0, 0.0, Ink::NONE), (1.0, 3.0, 6.0, SHADE.fade(0.35)))
                .cuts((3.0, 0.0, 4.0, side), (-3.0, 0.0, 4.0, side))
                .line(SHADE.fade(0.45))
                .opacity(dim),
        );
        self.add(Slab::new(Rect::from_center_size(at, vec2(2.0, 14.0)), 1.0).fill(if marked { Ink::new(0xdd4a07, 1.0) } else { self.t.notch }).opacity(dim));
    }

    /// The grip and the pointer turn, the light on the metal stays where it is. Right or up turns it up, relative, so it never jumps to the
    /// pointer. Returns a new value, and whether the button in the middle was pressed.
    pub fn dial(&mut self, id: Id, rect: Rect, n: &Range, f: &Face, label: &str) -> (Option<f64>, bool) {
        let r = self.ui.interact(rect.intersect(self.clip), id, Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::slider(true, n.v, label));
        let r = r.on_hover_cursor(if r_down(self.ui) { CursorIcon::Grabbing } else { CursorIcon::Grab });
        let middle = pos2(rect.center().x, rect.top() + 100.0);
        let turn = |v: f64| (-120.0 + 240.0 * n.share(v)).to_radians();
        let at = |a: f32, far: f32| middle + vec2(a.sin(), -a.cos()) * far;
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let marks = |d: f64| {
            let first = (n.min / d - 1e-6).ceil() as i64;
            (first..=(n.max / d + 1e-6).floor() as i64).map(move |i| i as f64 * d)
        };
        let (low, high) = (n.v.min(n.def), n.v.max(n.def));
        let pen = self.pen();
        for v in marks(f.tick).chain([n.def]) {
            let major = near(v, n.def) || marks(f.number).any(|x| near(x, v));
            let lit = n.moved() && v > low - 1e-6 && v < high + 1e-6;
            let (w, c) = if lit { (2.4, self.t.mark) } else if major { (1.8, self.t.sub) } else { (1.2, self.t.sub.fade(0.55)) };
            pen.line_segment([at(turn(v), 69.0), at(turn(v), if major { 79.0 } else { 75.0 })], Stroke::new(w, c.color()));
        }
        for v in marks(f.number) {
            let sign = if v < 0.0 { "−" } else if v > 0.0 && f.plus { "+" } else { "" };
            self.text(at(turn(v), 91.0), Align2::CENTER_CENTER, &format!("{sign}{}", v.abs()), 13.0, false, self.t.sub);
        }
        // The knob.
        let angle = self.ui.ctx().animate_value_with_time(id.with("turn"), turn(n.v), if r.dragged() { 0.05 } else { 0.12 });
        let t = self.t;
        self.add(Slab::disc(middle, 64.0).fill(t.body).drops((-6.0, -6.0, 14.0, t.hi), (8.0, 12.0, 22.0, t.lo)).line(t.line));
        self.add(Slab::disc(middle, 60.0).fill(t.grip.0).gradient(0.0, t.grip.0, t.grip.1).grip(angle));
        let (gleam, dusk) = if t.dark { (0.14, 0.5) } else { (0.4, 0.36) };
        self.add(Slab::disc(middle, 60.0).gradient(140.0, Ink::new(0xffffff, gleam), SHADE.fade(dusk)));
        self.add(Slab::disc(middle, 52.0).gradient(0.0, t.metal.0, t.metal.1).brushed().cuts((0.0, 1.0, 1.0, t.edge), (0.0, 0.0, 0.0, Ink::NONE)).line(SHADE.fade(0.4)));
        self.ring(&r, Rect::from_center_size(middle, vec2(128.0, 128.0)), 64.0);
        if !f.blank {
            self.painter_line(at(angle, 30.0), at(angle, 47.0), 4.0, if n.moved() { t.mark } else { t.ink });
        }
        // The button in its middle.
        let b = Rect::from_center_size(middle, vec2(48.0, 48.0));
        let m = self.press(id.with("middle"), b, true, if f.on.is_some() { Role::Switch } else { Role::Button }, f.middle_help, f.on);
        let push = self.slide(id.with("push"), m.is_pointer_button_down_on());
        let dent = self.slide(id.with("dent"), m.is_pointer_button_down_on() || f.on == Some(true));
        let b = Rect::from_center_size(middle, b.size() * (1.0 - 0.03 * push));
        self.add(t.low(b, 14.0));
        self.add(t.down(b, 14.0).fill(t.body).opacity(dent));
        self.text(middle, Align2::CENTER_CENTER, f.middle, 13.0, true, if f.on == Some(false) { t.mark_ink } else { t.ink });
        self.ring(&m, b, 14.0);
        let m = m.on_hover_text(f.middle_help);

        let hold = id.with("hold");
        if r.drag_started() {
            self.ui.data_mut(|d| d.insert_temp(hold, n.v));
        }
        let mut v = n.v + self.keys(&r) * n.step;
        if let (true, Some(d)) = (r.dragged(), r.total_drag_delta()) {
            let from = self.ui.data_mut(|d| d.get_temp::<f64>(hold)).unwrap_or(n.v);
            let pixels = (150.0 * n.step / (n.max - n.min)).max(3.5);
            v = from + ((d.x - d.y) as f64 / pixels).round() * n.step;
        }
        let v = n.snap(v);
        ((v - n.snap(n.v)).abs() > 1e-9).then_some(v).map_or((None, m.clicked()), |v| (Some(v), m.clicked()))
    }

    fn painter_line(&self, a: Pos2, b: Pos2, w: f32, c: Ink) {
        let pen = self.pen();
        pen.line_segment([a, b], Stroke::new(w, c.color()));
        pen.circle_filled(a, w / 2.0, c.color());
        pen.circle_filled(b, w / 2.0, c.color());
    }

    /// Shows a choice and opens a list.
    pub fn pick(&mut self, id: Id, rect: Rect, name: &str, label: &str, open: bool) -> Response {
        let r = self.press(id, rect, true, Role::ComboBox, &format!("{label}: {name}"), None);
        let dent = self.slide(id.with("dent"), open || r.is_pointer_button_down_on());
        self.add(self.t.low(rect, 12.0));
        self.add(self.t.down(rect, 12.0).fill(self.t.body).opacity(dent));
        self.line(Rect::from_min_max(rect.min + vec2(14.0, 0.0), rect.max - vec2(36.0, 0.0)), name, 15.0, false, self.t.ink);
        let (m, pen) = (pos2(rect.right() - 18.0, rect.center().y), self.pen());
        for d in [-1.0, 1.0] {
            let stroke = Stroke::new(1.8, self.t.ink.color());
            pen.line_segment([m + vec2(-3.0, 2.0 * d), m + vec2(0.0, 5.0 * d)], stroke);
            pen.line_segment([m + vec2(0.0, 5.0 * d), m + vec2(3.0, 2.0 * d)], stroke);
        }
        self.ring(&r, rect, 12.0);
        r
    }

    /// A row of a menu. `on`: it can be chosen, and is or is not.
    pub fn row(&mut self, id: Id, rect: Rect, name: &str, help: &str, on: Option<bool>) -> Response {
        let r = self.press(id, rect, true, if on.is_some() { Role::RadioButton } else { Role::MenuItem }, name, on);
        if r.hovered() || r.has_focus() {
            self.add(Slab::new(rect, 10.0).fill(self.t.pit));
        }
        let mut left = rect.left() + 12.0;
        if let Some(on) = on {
            let m = pos2(left + 10.0, rect.center().y);
            self.add(self.t.down(Rect::from_center_size(m, vec2(20.0, 20.0)), 0.0).round(10.0));
            let k = self.slide(id.with("on"), on);
            if k > 0.0 {
                self.add(Slab::disc(m, 5.0 * (0.6 + 0.4 * k)).fill(self.t.ink).opacity(k));
            }
            left += 32.0;
        }
        let room = Rect::from_min_max(pos2(left, rect.top()), pos2(rect.right() - 12.0, rect.bottom()));
        if help.is_empty() {
            self.line(room, name, 15.0, false, self.t.ink);
        } else {
            let (a, b) = room.split_top_bottom_at_y(rect.center().y);
            self.text(a.left_bottom() + vec2(0.0, 1.0), Align2::LEFT_BOTTOM, name, 15.0, true, self.t.ink);
            self.line(Rect::from_min_max(b.min, pos2(b.right(), b.top() + 19.0)), help, 14.0, false, self.t.sub);
        }
        r
    }

    /// An on and off switch; returns whether it was pressed.
    pub fn switch(&mut self, id: Id, at: Pos2, on: bool, label: &str) -> bool {
        let rect = Rect::from_min_size(at, vec2(48.0, 28.0));
        let r = self.press(id, rect, true, Role::Switch, label, Some(on));
        let k = self.slide(id.with("on"), on);
        self.add(Slab::new(Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(12.0, 12.0)), 4.0).fill(self.t.mark).opacity(k));
        self.add(self.t.down(rect, 9.0));
        let cap = Rect::from_min_size(rect.min + vec2(3.0 + 20.0 * k, 3.0), vec2(22.0, 22.0));
        let side = self.t.cap.1.fade(0.8);
        self.add(
            Slab::new(cap, 7.0)
                .fill(self.t.cap.0)
                .drops((0.0, 0.0, 0.0, Ink::NONE), (1.0, 2.0, 4.0, SHADE.fade(0.35)))
                .cuts((3.0, 0.0, 4.0, side), (-3.0, 0.0, 4.0, side))
                .line(SHADE.fade(0.45)),
        );
        self.ring(&r, rect, 9.0);
        r.clicked()
    }
}

fn picture(id: TextureId, r: Rect) -> Shape {
    let mut m = eframe::egui::Mesh::with_texture(id);
    m.add_rect_with_uv(r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), eframe::egui::Color32::WHITE);
    Shape::mesh(m)
}

fn r_down(ui: &Ui) -> bool {
    ui.input(|i| i.pointer.primary_down())
}

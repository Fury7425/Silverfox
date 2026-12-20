// The body of the window: pieces of bead-blasted metal, raised from it or cut into it. One quad per piece, all in one draw.
// Corners are superellipses, so a side flows into its corner instead of meeting an arc.

struct Screen { size: vec2f, scale: f32, none: f32 } // in points; pixels per point
struct Slab {
    @location(0) rect: vec4f,       // left, top, right, bottom
    @location(1) shape: vec4f,      // corner, kind, turn in radians, opacity
    @location(2) clip: vec4f,
    @location(3) fill: vec4f,       // not premultiplied, display values
    @location(4) fill_end: vec4f,
    @location(5) drop_a: vec4f,     // shift x, shift y, blur, unused
    @location(6) drop_a_color: vec4f,
    @location(7) drop_b: vec4f,
    @location(8) drop_b_color: vec4f,
    @location(9) cut_a: vec4f,      // shadows inside, for pieces cut into the body; a raised piece has its bright upper edge here
    @location(10) cut_a_color: vec4f,
    @location(11) cut_b: vec4f,
    @location(12) cut_b_color: vec4f,
    @location(13) line: vec4f,      // hairline around it
}
struct Piece {
    @builtin(position) at: vec4f, @location(0) p: vec2f,
    @location(1) @interpolate(flat) rect: vec4f, @location(2) @interpolate(flat) shape: vec4f, @location(3) @interpolate(flat) clip: vec4f,
    @location(4) @interpolate(flat) fill: vec4f, @location(5) @interpolate(flat) fill_end: vec4f,
    @location(6) @interpolate(flat) drop_a: vec4f, @location(7) @interpolate(flat) drop_a_color: vec4f, @location(8) @interpolate(flat) drop_b: vec4f, @location(9) @interpolate(flat) drop_b_color: vec4f,
    @location(10) @interpolate(flat) cut_a: vec4f, @location(11) @interpolate(flat) cut_a_color: vec4f, @location(12) @interpolate(flat) cut_b: vec4f, @location(13) @interpolate(flat) cut_b_color: vec4f,
    @location(14) @interpolate(flat) line: vec4f,
}
@group(0) @binding(0) var<uniform> screen: Screen;

// kinds
const SQUIRCLE = 0.;
const ROUND = 1.;
const OUTSIDE = 2.;   // fills what lies around the squircle: a frame
const GRIP = 3.;      // the knurled edge of a dial
const BRUSHED = 4.;   // turned metal

@vertex fn slab(@builtin(vertex_index) i: u32, s: Slab) -> Piece {
    let far = max(max(s.drop_a.z * 1.3 + length(s.drop_a.xy), s.drop_b.z * 1.3 + length(s.drop_b.xy)), 1.5) * select(1., 0., s.shape.y == OUTSIDE);
    let k = vec2f(f32(i & 1u), f32(i >> 1u)); let p = mix(s.rect.xy - far, s.rect.zw + far, k); var o: Piece;
    o.at = vec4f(p.x / screen.size.x * 2. - 1., 1. - p.y / screen.size.y * 2., 0., 1.); o.p = p;
    o.rect = s.rect; o.shape = s.shape; o.clip = s.clip; o.fill = s.fill; o.fill_end = s.fill_end; o.drop_a = s.drop_a; o.drop_a_color = s.drop_a_color; o.drop_b = s.drop_b; o.drop_b_color = s.drop_b_color;
    o.cut_a = s.cut_a; o.cut_a_color = s.cut_a_color; o.cut_b = s.cut_b; o.cut_b_color = s.cut_b_color; o.line = s.line; return o;
}

fn edge(p: vec2f, rect: vec4f, corner: f32, round_: bool) -> f32 {
    let half_ = (rect.zw - rect.xy) * .5; let r = min(corner, min(half_.x, half_.y)); let q = abs(p - (rect.xy + rect.zw) * .5) - half_ + r; let m = max(q, vec2f(0.));
    if (round_) { return length(m) + min(max(q.x, q.y), 0.) - r; }
    let m2 = m * m; return sqrt(sqrt(dot(m2, m2))) + min(max(q.x, q.y), 0.) - r;
}
// Share of a blurred edge at a distance from it; `blur` as in CSS.
fn fade(d: f32, blur: f32) -> f32 { return 1. / (1. + exp(clamp(d / max(blur * .5, .18) * 1.7, -30., 30.))); }
fn over(under: vec4f, c: vec3f, a: f32) -> vec4f { return vec4f(c * a + under.rgb * (1. - a), a + under.a * (1. - a)); }
fn around(p: vec2f, middle: vec2f, turn: f32) -> f32 { let d = p - middle; return fract((atan2(d.x, -d.y) - turn) / 6.2831853 + 1.); }

@fragment fn metal(v: Piece) -> @location(0) vec4f {
    if (any(v.p < v.clip.xy) || any(v.p > v.clip.zw)) { discard; }
    let kind = v.shape.y; let round_ = kind == ROUND || kind == GRIP || kind == BRUSHED; let soft = .5 / screen.scale; let d = edge(v.p, v.rect, v.shape.x, round_);
    let inside = 1. - smoothstep(-soft, soft, d); let middle = (v.rect.xy + v.rect.zw) * .5; let size = v.rect.zw - v.rect.xy; var o = vec4f(0.);
    if (kind == OUTSIDE) { let a = (1. - inside) * v.fill.a * v.shape.w; return vec4f(v.fill.rgb * a, a); }
    // shadows on the body
    o = over(o, v.drop_a_color.rgb, v.drop_a_color.a * fade(edge(v.p - v.drop_a.xy, v.rect, v.shape.x, round_), v.drop_a.z) * (1. - inside));
    o = over(o, v.drop_b_color.rgb, v.drop_b_color.a * fade(edge(v.p - v.drop_b.xy, v.rect, v.shape.x, round_), v.drop_b.z) * (1. - inside));
    // the piece
    let way = vec2f(sin(v.shape.z), -cos(v.shape.z)); let long_ = abs(size.x * way.x) + abs(size.y * way.y); let t = clamp(dot(v.p - middle, way) / max(long_, 1e-3) + .5, 0., 1.); var c = mix(v.fill, v.fill_end, t);
    if (kind == GRIP) {
        let a = around(v.p, middle, v.shape.z) * 72.; let w = 72. / 6.2831853 / max(length(v.p - middle), 1.) / screen.scale; let f = fract(a); c = mix(v.fill, v.fill_end, smoothstep(.44 - w, .44 + w, f) * (1. - smoothstep(1. - w, 1., f)));
    }
    if (kind == BRUSHED) {
        // light catches the turned grooves in two broad streaks and a few weak ones
        let a = (around(v.p, middle, .349)) * 6.2831853; let g = .5 + .30 * cos(2. * (a - .57)) + .12 * cos(4. * a + 1.1) + .08 * cos(7. * a + .4); c = mix(v.fill_end, v.fill, clamp(g, 0., 1.));
        c = vec4f(c.rgb + (fract(sin(floor(length(v.p - middle) * screen.scale) * 91.7) * 43758.5) - .5) * .018, c.a);
    }
    o = over(o, c.rgb, c.a * inside);
    o = over(o, v.cut_a_color.rgb, v.cut_a_color.a * (1. - fade(edge(v.p - v.cut_a.xy, v.rect, v.shape.x, round_), v.cut_a.z)) * inside);
    o = over(o, v.cut_b_color.rgb, v.cut_b_color.a * (1. - fade(edge(v.p - v.cut_b.xy, v.rect, v.shape.x, round_), v.cut_b.z)) * inside);
    o = over(o, v.line.rgb, v.line.a * (1. - smoothstep(.25, .25 + soft * 2., abs(d - .25))));
    return o * v.shape.w;
}

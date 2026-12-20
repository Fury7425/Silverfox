// The film at any moment and any magnification, the same sums as core/src/live.rs: one picture from the whole frame down to single crystals.
// Crystals are not stored. `born` works each one out from its place on the film; they fade in by size while zooming in, and what is not drawn
// yet stays in the average, so the brightness never jumps. Display values in and out, as everywhere in this window.

struct Scene {
    size: vec4f,        // picture in pixels; um of film per pixel; um per screen point
    view: vec4f,        // middle of the view and its width and height, um
    frame: vec4f,       // the frame, um; exposure setting (log); lamp under the film
    axis: vec4f,        // first and last exposure of the curves; share between two steps; the earlier step
    earlier: array<vec4f, 3>, // layer interaction at that step, at the next one, and when finished
    later: array<vec4f, 3>,
    finished: array<vec4f, 3>,
    amax: vec4f,
    area: vec4f,        // of salt per area of film, per layer
    clump: vec4f,
    seen: vec4f,        // share of it drawn crystal by crystal
    keep: vec4f,        // layers shown
    plain: vec4f,       // around the film
    film_low: vec4f, film_high: vec4f,
    log_low: vec4f, log_high: vec4f,
    paper_low: vec4f, paper_high: vec4f,
    offsets: vec4f,     // printer; paper dye that has come up
    paper: vec4f,       // first and last exposure of the paper's curve; kind of the last stage (0 slide, 1 scan, 2 print); how far it is
    moment: vec4f,      // development on the crystals' clock; second developer; its share done; share of the first
    finish: vec4f,      // bleach, fixer, flash of the exposure, scan bar from the top (2: past the end)
    look: vec4f,        // clouds instead of noise; grain; cloud size, um; strength of the pale salt
    bath: vec4f,        // end, life, order, fog
    more: vec4f,        // most a crystal can have turned; exposure done; strength of undrawn crystals' outlines; show the photo itself
    used: vec4f,        // how far each layer's coupler runs out
    full: array<vec4f, 3>, // dye of each coat when it is used up
    flags: vec4u,       // layers; slide; colour; cut through
    tags: vec4u,        // number of classes; added to the noise's hash
}
struct Class {
    ids: vec4u,         // hash, layer, coat, cells across
    grid: vec4i,        // first cell; cells; place in the buffer
    size: vec4f,        // cell, diameter, centre, reach
    part: vec4f,        // share of the coat's coupler, fog, lowest and highest place
    draw: vec4f,        // cloud size, how visible, crystals per cell used, correction for clouds left out
    place: vec4f,       // first cell from the middle of the view; how far outside it still counts
}
struct Crystal { place: vec4f, life: vec4f } // x, y from the middle of the view, height, diameter; start, photons, turn, class

@group(0) @binding(0) var<uniform> s: Scene;
@group(0) @binding(1) var smooth_: sampler;
@group(0) @binding(2) var light: texture_2d<f32>;
@group(0) @binding(3) var curves: texture_2d<f32>;
@group(0) @binding(4) var film_cube: texture_3d<f32>;
@group(0) @binding(5) var log_cube: texture_3d<f32>;
@group(0) @binding(6) var paper_cube: texture_3d<f32>;
@group(0) @binding(7) var paper_curve: texture_2d<f32>;
@group(0) @binding(8) var thin_table: texture_2d<f32>;
@group(0) @binding(9) var photo: texture_2d<f32>;
@group(1) @binding(0) var<storage, read> classes: array<Class>;
@group(1) @binding(1) var<storage, read_write> made: array<Crystal>;
@group(1) @binding(2) var<storage, read> crystals: array<Crystal>;
@group(2) @binding(0) var top_coat: texture_2d<f32>;
@group(2) @binding(1) var middle_coat: texture_2d<f32>;
@group(2) @binding(2) var low_coat: texture_2d<f32>;
@group(2) @binding(3) var level: texture_2d<f32>;
@group(2) @binding(4) var cut_top: texture_2d<f32>;
@group(2) @binding(5) var cut_middle: texture_2d<f32>;
@group(2) @binding(6) var cut_low: texture_2d<f32>;

const TAU = 6.2831853;
const BASE = 3.;
const MIDDLE = 14.5;
const SLAB = .9;
const SLOTS = 12;
const NEVER = 1e6;
const CREAM = vec3f(.96, .94, .89);
const SOOT = vec3f(.08);

// ---- numbers from places: PCG 4D, whole numbers only, the same in core and here

fn pcg(a: vec4u) -> vec4u {
    var v = a * 1664525u + 1013904223u;
    v.x += v.y * v.w; v.y += v.z * v.x; v.z += v.x * v.y; v.w += v.y * v.z;
    v ^= v >> vec4u(16u);
    v.x += v.y * v.w; v.y += v.z * v.x; v.z += v.x * v.y; v.w += v.y * v.z;
    return v;
}
fn rnd(c: vec2i, k: u32, n: i32) -> vec4f { return vec4f(pcg(vec4u(bitcast<vec2u>(c), k, bitcast<u32>(n))) >> vec4u(8u)) / 16777216.; }

// ---- light to development

fn soft(t: texture_2d<f32>, uv: vec2f) -> vec3f {
    let n = vec2f(textureDimensions(t)); let p = uv * n - .5; let f = fract(p); let i = floor(p); let f2 = f * f; let f3 = f2 * f;
    let w0 = (1. - f) * (1. - f) * (1. - f) / 6.; let w1 = (4. - 6. * f2 + 3. * f3) / 6.; let w3 = f3 / 6.; let w2 = 1. - w0 - w1 - w3;
    let g0 = w0 + w1; let g1 = w2 + w3; let a = (i - .5 + w1 / g0) / n; let b = (i + 1.5 + w3 / g1) / n;
    return (textureSampleLevel(t, smooth_, a, 0.).rgb * g0.x + textureSampleLevel(t, smooth_, vec2f(b.x, a.y), 0.).rgb * g1.x) * g0.y
        + (textureSampleLevel(t, smooth_, vec2f(a.x, b.y), 0.).rgb * g0.x + textureSampleLevel(t, smooth_, b, 0.).rgb * g1.x) * g1.y;
}
fn reading(t: texture_2d<f32>, uv: vec2f) -> vec3f {
    // Smaller than a pixel of the photo: round its squares off.
    let l = log2(s.size.z * f32(textureDimensions(t).x) / s.frame.x);
    if (l < -.5) { return mix(soft(t, uv), textureSampleLevel(t, smooth_, uv, 0.).rgb, smoothstep(-2., -.5, l)); }
    return textureSampleLevel(t, smooth_, uv, max(l, 0.)).rgb;
}
fn curve(step: f32, row: f32, x: vec3f) -> vec3f {
    let t = (clamp((x - s.axis.x) / (s.axis.y - s.axis.x), vec3f(0.), vec3f(1.)) * 511. + .5) / 512.; let y = (step * 5. + row + .5) / 55.;
    return vec3f(textureSampleLevel(curves, smooth_, vec2f(t.x, y), 0.).r, textureSampleLevel(curves, smooth_, vec2f(t.y, y), 0.).g, textureSampleLevel(curves, smooth_, vec2f(t.z, y), 0.).b);
}
fn rows(m: array<vec4f, 3>, v: vec3f) -> vec3f { return vec3f(dot(m[0].xyz, v), dot(m[1].xyz, v), dot(m[2].xyz, v)); }
fn caught(uv: vec2f) -> vec3f { return reading(light, uv) + s.frame.z; }
fn felt(x: vec3f) -> vec3f { return curve(10., 4., x - rows(s.finished, curve(10., 0., x))); }

struct Grown { dye: vec3f, spread: vec3f, silver: vec3f }
fn develop(x: vec3f) -> Grown {
    let k = s.axis.w; var r = x - rows(s.earlier, curve(k, 0., x)); var g = Grown(curve(k, 1., r), curve(k, 2., r), curve(k, 3., r)); let f = s.axis.z;
    if (f > 0.) { r = x - rows(s.later, curve(k + 1., 0., x)); g = Grown(mix(g.dye, curve(k + 1., 1., r), f), mix(g.spread, curve(k + 1., 2., r), f), mix(g.silver, curve(k + 1., 3., r), f)); }
    g.spread = sqrt(max(g.spread, vec3f(0.))); return g;
}
// What the (second) developer has made of it.
fn dyed(d: vec3f) -> vec3f { let p = clamp(d, vec3f(0.), s.amax.xyz); if (s.flags.y == 1u) { return (s.amax.xyz - p) * s.moment.z; } return p; }
fn clouds(x: vec3f, coat: i32) -> vec3f { return s.full[coat].xyz * (1. - exp(-s.used.xyz * x)) / (1. - exp(-s.used.xyz)); }
fn cube(t: texture_3d<f32>, a: vec3f, low: vec3f, high: vec3f) -> vec3f {
    let n = vec3f(textureDimensions(t)); return textureSampleLevel(t, smooth_, (clamp((a - low) / (high - low), vec3f(0.), vec3f(1.)).zyx * (n - 1.) + .5) / n, 0.).rgb;
}
fn linear(c: vec3f) -> vec3f { return select(pow((c + .055) / 1.055, vec3f(2.4)), c / 12.92, c < vec3f(.04045)); }

// ---- the whole sheet

struct Flat { @builtin(position) at: vec4f }
@vertex fn whole(@builtin(vertex_index) i: u32) -> Flat { return Flat(vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0., 1.)); }

fn bell(c: vec2i, k: u32) -> vec3f {
    let a = rnd(c, k, 11); let b = rnd(c, k, 12);
    return sqrt(-2. * log(1. - vec3f(a.x, a.z, b.x))) * cos(TAU * vec3f(a.y, a.w, b.y));
}
fn speckle(um: vec2f, k: f32) -> vec3f { return bell(vec2i(floor(um / (1.6 * exp2(k)))), bitcast<u32>(1000 + i32(k)) + s.tags.y); }
fn puffs(um: vec2f) -> vec3f {
    let p = um / (3.02 * s.look.z); let j = vec2i(floor(p)); var n = vec3f(0.);
    for (var y = -1; y < 2; y++) { for (var x = -1; x < 2; x++) {
        let c = j + vec2i(x, y); let d = vec2f(c) + rnd(c, 999u + s.tags.y, 13).xy - p; let w = max(0., 1. - dot(d, d));
        if (w > 0.) { n += bell(c, 999u + s.tags.y) * w * w * w; }
    } }
    return n * 1.49;
}
// Noise that stays where it is on the film, as coarse as the film one pixel averages over (`eff`); close up it is soft clouds.
fn noise(um: vec2f, eff: f32) -> vec3f {
    let a = smoothstep(1.8, 3.3, s.size.z / s.look.z); let l = log2(eff / 1.6); let k = floor(l); let f = (l - k) * 1.5707963; var n = vec3f(0.);
    if (a > 0.) { n = (speckle(um, k) * cos(f) + speckle(um, k + 1.) * sin(f)) * sqrt(a); }
    if (a < 1.) { n += puffs(um) * sqrt(1. - a); }
    return n;
}
// Grain makes some spots thin and others dense, and a thin spot lets through more than a dense one holds back. The table shifts the spread so
// that the light through the film stays the same at every magnification, down to single opaque grains.
fn thin(d: vec3f, dev: vec3f, sd: vec3f) -> vec3f {
    let x = (clamp(d / 4., vec3f(0.), vec3f(1.)) * 191. + .5) / 192.; let y = (clamp(sd / 4., vec3f(0.), vec3f(1.)) * 63. + .5) / 64.;
    let up = vec3f(textureSampleLevel(thin_table, smooth_, vec2f(x.x, y.x), 0.).r, textureSampleLevel(thin_table, smooth_, vec2f(x.y, y.y), 0.).r, textureSampleLevel(thin_table, smooth_, vec2f(x.z, y.z), 0.).r);
    return max(d + dev + up, vec3f(0.));
}
fn box(e: vec2f) -> f32 { var p = max(e, vec2f(0.)); p *= p; return sqrt(sqrt(dot(p, p))) + min(max(e.x, e.y), 0.); }
fn lit(d: vec3f) -> vec3f { let c = pow(max(cube(film_cube, d, s.film_low.xyz, s.film_high.xyz), vec3f(0.)), vec3f(2.2)) * s.frame.w; return c / (1. + max(c - .8, vec3f(0.))); }

fn positive(d: vec3f) -> vec3f {
    if (s.paper.z == 0.) { return cube(paper_cube, d, s.paper_low.xyz, s.paper_high.xyz); }
    let x = cube(log_cube, d, s.log_low.xyz, s.log_high.xyz) + s.offsets.xyz; let t = (clamp((x - s.paper.x) / (s.paper.y - s.paper.x), vec3f(0.), vec3f(1.)) * 511. + .5) / 512.;
    let ink = vec3f(textureSampleLevel(paper_curve, smooth_, vec2f(t.x, .5), 0.).r, textureSampleLevel(paper_curve, smooth_, vec2f(t.y, .5), 0.).g, textureSampleLevel(paper_curve, smooth_, vec2f(t.z, .5), 0.).b);
    return cube(paper_cube, ink * s.offsets.w, s.paper_low.xyz, s.paper_high.xyz);
}

fn cut(q: vec2f) -> vec3f {
    let pitch = s.size.z; let up = MIDDLE + (.5 - q.y) * s.view.w; let k = textureLoad(level, vec2i(0), 0).rgb; let skin = BASE + select(9., 23., s.flags.x == 3u);
    var d = vec3f(0.);
    if (s.flags.z == 1u) { d = s.keep.xyz * k * (clouds(textureSampleLevel(cut_top, smooth_, q, 0.).rgb, 0) + clouds(textureSampleLevel(cut_middle, smooth_, q, 0.).rgb, 1) + clouds(textureSampleLevel(cut_low, smooth_, q, 0.).rgb, 2)); }
    let c = cube(film_cube, d, s.film_low.xyz, s.film_high.xyz); let inside = smoothstep(BASE - pitch, BASE + pitch, up) * (1. - smoothstep(skin - pitch, skin + pitch, up));
    return mix(select(s.plain.xyz, mix(s.plain.xyz, c, .45), up < BASE), c, inside);
}

@fragment fn sheet(v: Flat) -> @location(0) vec4f {
    let q = v.at.xy / s.size.xy; let pitch = s.size.z;
    if (s.flags.w == 1u) { return vec4f(cut(q), 1.); }
    let um = s.view.xy + (q - .5) * s.view.zw; let half_ = s.frame.xy * .5;
    let d = box((abs(um - half_) - half_) / pitch + 8.) - 8.; let below = box((abs(um - vec2f(0., 8. * pitch) - half_) - half_) / pitch + 8.) - 8.;
    let back = s.plain.xyz * (1. - .36 * exp(-max(below, 0.) / 13.));
    if (d > 1.) { return vec4f(back, 1.); }
    let uv = clamp(um / s.frame.xy, vec2f(0.), vec2f(1.)); var col: vec3f;
    if (s.more.w == 1.) { col = reading(photo, uv); } else {
        let g = develop(caught(uv)); let even = dyed(g.dye); let blob = s.look.z; let micro = s.look.x; let grain = s.look.y; let seen = s.seen.xyz;
        let eff = sqrt(pitch * pitch + 12.566 * blob * blob); let n = noise(um, eff);
        // Close up the clouds take over from the noise: two unrelated patterns, so share out their spread, not their values.
        let wide = g.spread * select(1., s.moment.z, s.flags.y == 1u); var dev = grain * wide / eff * n * sqrt(1. - micro);
        let sd = wide * sqrt(grain * grain * (1. - micro) / (eff * eff) + micro / (12.566 * blob * blob));
        if (micro > 0.) {
            let raw = clouds(textureSampleLevel(top_coat, smooth_, q, 0.).rgb, 0) + clouds(textureSampleLevel(middle_coat, smooth_, q, 0.).rgb, 1) + clouds(textureSampleLevel(low_coat, smooth_, q, 0.).rgb, 2);
            dev += (raw * textureLoad(level, vec2i(0), 0).rgb - even) * sqrt(micro);
        }
        let dye = thin(even, dev, sd) * s.keep.xyz;
        // Film on a lit table: dye, then crystals too small to draw as a veil, black silver and pale, undeveloped salt.
        let calm = g.silver * s.keep.xyz;
        let uneven = max(g.silver + grain * sqrt(g.silver * s.clump.xyz / (pitch * pitch + 4. * s.clump.xyz) / max(1. - seen, vec3f(.1))) * n, vec3f(0.)) * s.keep.xyz;
        var rest = max(s.area.xyz * s.keep.xyz - uneven, vec3f(0.)); var black = uneven;
        if (s.flags.y == 1u) { black += rest * s.moment.z; rest *= 1. - s.moment.z; }
        rest = (rest + black * s.finish.x) * (1. - s.finish.y); black *= 1. - s.finish.x;
        var through = dye;
        if (s.flags.z == 0u) { through = thin(max(even * s.keep.xyz - .390865 * calm * seen, vec3f(0.)), dev * s.keep.xyz * sqrt(1. - seen), sd * sqrt(1. - seen)); }
        // Crystals cover at random: four kinds of spot, never blackened (3), or last blackened in layer 0, 1 or 2. Pale salt above lies over each.
        var x = array<vec3f, 4>(SOOT, SOOT, SOOT, pow(lit(through), vec3f(1. / 2.2))); var h = array<f32, 4>(0., 0., 0., 1.);
        for (var i = 2; i >= 0; i--) {
            let clear = exp(-s.look.w * rest[i] * (1. - seen[i])); let open = select(1., exp(-black[i] * (1. - seen[i])), s.flags.z == 1u);
            for (var j = 3; j > i; j--) { h[i] += h[j] * (1. - open); h[j] *= open; x[j] = mix(CREAM, x[j], clear); }
            x[i] = mix(CREAM, SOOT, sqrt(clear));
        }
        var film = vec3f(0.); for (var j = 0; j < 4; j++) { film += h[j] * pow(x[j], vec3f(2.2)); }
        if (s.finish.z > 0.) { film += linear(reading(photo, uv)) * s.finish.z * .85; }
        col = pow(min(film, vec3f(1.)), vec3f(1. / 2.2));
        if (s.paper.w > 0.) {
            // A print is made through a lens: it gets the grain as it lies, not corrected for single grains.
            let z = positive(select((even + dev) * s.keep.xyz, dye, s.paper.z == 0.)); var k = s.paper.w; let far = (q.y - s.finish.w) * s.size.y;
            if (s.paper.z == 1.) { k = 1. - smoothstep(-1.5, 1.5, far); }
            col = mix(col, z, k);
            if (s.paper.z == 1. && s.finish.w < 1.5) { col += (1. - col) * (exp(-far * far / 60.) + .35 * exp(-abs(far) / 34.)); }
        }
    }
    return vec4f(mix(col, back, smoothstep(-.7, .7, d)), 1.);
}

// ---- crystals

fn quantile(u: f32, m: f32) -> f32 {
    if (m > 25.) { let q = clamp(u, 1e-6, .999999); return max(0., floor(m + sqrt(m) * (pow(q, .135) - pow(1. - q, .135)) / .1975 + .5)); }
    var p = exp(-m); var c = p; for (var n = 0; n < 60; n++) { if (u <= c) { return f32(n); } p *= m / f32(n + 1); c += p; } return 60.;
}
fn below_six(l: f32) -> f32 { if (l > 60.) { return 0.; } return exp(-l) * (1. + l * (1. + l / 2. * (1. + l / 3. * (1. + l / 4. * (1. + l / 5.))))); }

@compute @workgroup_size(64) fn born(@builtin(global_invocation_id) id: vec3u) {
    var low = 0u; var high = s.tags.x;
    loop { if (high - low < 2u) { break; } let m = (low + high) / 2u; if (u32(classes[m].grid.w) <= id.x) { low = m; } else { high = m; } }
    let c = classes[low]; let n = id.x - u32(c.grid.w); let cells = u32(c.grid.z);
    if (n >= cells * u32(c.draw.z) || id.x >= arrayLength(&made)) { return; }
    made[id.x].place = vec4f(0.);
    // The first crystal of every cell, then the second, so that clouds of the many small ones can be thinned evenly.
    let cell = vec2i(i32(n % cells % c.ids.w), i32(n % cells / c.ids.w)); let k = i32(n / cells); let at = c.grid.xy + cell;
    let w = rnd(at, c.ids.x, -1).x; var p = exp(-6.); var sum = p; var count = 0;
    loop { if (count > k || w <= sum) { break; } count++; p *= 6. / f32(count); sum += p; }
    if (count <= k) { return; }
    let r = rnd(at, c.ids.x, 3 * k); let q = c.place.xy + (vec2f(cell) + r.xy) * c.size.x; let um = s.view.xy + q;
    if (any(abs(q) > s.view.zw * .5 + c.place.z) || any(um < vec2f(0.)) || any(um > s.frame.xy)) { return; }
    let e = rnd(at, c.ids.x, 3 * k + 1); let size = exp(.29356 * sqrt(-2. * log(1. - e.x)) * cos(TAU * e.y) - .04309);
    let mean = min(1e6, pow(10., felt(caught(um / s.frame.xy))[c.ids.y] - c.size.z + .816821) * size * size / 1.09); let photons = quantile(e.z, mean); var start = NEVER;
    if (e.z > below_six(mean * c.size.w) || e.w < c.part.y) {
        let rate = s.bath.w + pow(max(photons, .5) / 6.5, s.bath.z) * .6931472; start = -log(1. - rnd(at, c.ids.x, 3 * k + 2).x * (1. - exp(-rate * s.bath.x))) / rate;
    }
    made[id.x] = Crystal(vec4f(q, mix(c.part.z, c.part.w, r.z), c.size.y * size), vec4f(start, photons, r.w, bitcast<f32>(low)));
}

fn turned(start: f32) -> f32 { if (s.moment.x <= start) { return 0.; } let v = clamp(1. - (s.moment.x - start) / s.bath.y, 0., 1.); return 1. - v * v; }
fn placed(g: Crystal, side: bool) -> vec2f { if (side) { return vec2f(g.place.x, g.place.z + BASE - MIDDLE); } return vec2f(g.place.x, -g.place.y); }
fn corner(i: u32) -> vec2f { return vec2f(f32(i & 1u), f32(i >> 1u)) * 2. - 1.; }
const NOWHERE = vec4f(2., 2., 0., 1.);

struct Cloud { @builtin(position) at: vec4f, @location(0) v: vec2f, @location(1) @interpolate(flat) strength: f32, @location(2) @interpolate(flat) layer: u32, @location(3) @interpolate(flat) coat: u32 }
fn cloud(i: u32, n: u32, side: bool) -> Cloud {
    let g = crystals[n]; var o = Cloud(NOWHERE, vec2f(0.), 0., 0u, 0u); if (g.place.w <= 0.) { return o; }
    let c = classes[bitcast<u32>(g.life.w)]; let sigma = c.draw.x; if (side && abs(g.place.y) > 3.3 * sigma) { return o; }
    var share = turned(g.life.x) / max(s.more.x, 1e-6); if (s.flags.y == 1u) { share = select(0., 1., g.life.x > s.bath.x && s.moment.y > 0.); }
    if (share <= 0.) { return o; }
    o.strength = c.part.x * c.draw.w * share / (TAU * sigma * sigma); if (side) { let y = g.place.y / sigma; o.strength *= 2.2 * exp(-.5 * y * y); }
    o.v = corner(i) * 3.; o.layer = c.ids.y; o.coat = c.ids.z; o.at = vec4f((placed(g, side) + o.v * sigma) / (s.view.zw * .5), 0., 1.); return o;
}
@vertex fn cloud_above(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Cloud { return cloud(i, n, false); }
@vertex fn cloud_cut(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Cloud { return cloud(i, n, true); }
struct Coats { @location(0) top: vec4f, @location(1) middle: vec4f, @location(2) low: vec4f }
@fragment fn cloud_dye(v: Cloud) -> Coats {
    // Not c[v.layer] = ...: the shader compiler that Windows comes with cannot write to a place it only learns while running.
    let none = vec4f(0.); let w = v.strength * exp(-.5 * dot(v.v, v.v)); let c = select(none, vec4f(w), vec4<bool>(v.layer == 0u, v.layer == 1u, v.layer == 2u, false));
    return Coats(select(none, c, v.coat == 0u), select(none, c, v.coat == 1u), select(none, c, v.coat == 2u));
}
// Factor that brings the clouds to the engine's average over this view: one pixel.
@fragment fn levels(v: Flat) -> @location(0) vec4f {
    var have = vec3f(0.); var want = vec3f(0.);
    for (var j = 0; j < 40; j++) { for (var i = 0; i < 72; i++) {
        let q = (vec2f(f32(i), f32(j)) + .5) / vec2f(72., 40.); let uv = (s.view.xy + (q - .5) * s.view.zw) / s.frame.xy;
        if (any(uv < vec2f(0.)) || any(uv > vec2f(1.))) { continue; }
        have += clouds(textureSampleLevel(top_coat, smooth_, q, 0.).rgb, 0) + clouds(textureSampleLevel(middle_coat, smooth_, q, 0.).rgb, 1) + clouds(textureSampleLevel(low_coat, smooth_, q, 0.).rgb, 2);
        want += dyed(develop(caught(uv)).dye);
    } }
    return vec4f(clamp(want / max(have, vec3f(1e-5)), vec3f(0.), vec3f(30.)), 1.);
}

struct Grain { @builtin(position) at: vec4f, @location(0) v: vec2f, @location(1) @interpolate(flat) k: vec4f, @location(2) @interpolate(flat) speck: vec2f, @location(3) @interpolate(flat) ink: vec4f }
@vertex fn grain(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> Grain {
    let g = crystals[n]; let side = s.flags.w == 1u; var o = Grain(NOWHERE, vec2f(0.), vec4f(0.), vec2f(0.), vec4f(0.)); if (g.place.w <= 0. || (side && abs(g.place.y) > SLAB)) { return o; }
    let c = classes[bitcast<u32>(g.life.w)]; let pitch = s.size.z; let r = g.place.w * .5; let t = g.life.z * TAU; var silver = turned(g.life.x);
    if (s.flags.y == 1u && g.life.x > s.bath.x) { silver = s.moment.z; }
    o.v = corner(i) * 1.12; o.k = vec4f(silver, smoothstep(2., 9., g.life.y * s.more.y), r / pitch, g.life.z); o.speck = .5 * vec2f(cos(t * 3.), sin(t * 3.)); var p = o.v * r;
    if (side) { o.speck.y = 0.; p.y = o.v.y * max(select(.065, .03, g.place.w < .55), pitch * 1.1); } else { p = vec2f(cos(t) * p.x - sin(t) * p.y, sin(t) * p.x + cos(t) * p.y); }
    var tint = vec3f(.9, .9, .92); if (s.flags.x == 3u) { tint = select(select(vec3f(1., .36, .36), vec3f(.3, .8, .45), c.ids.y == 1u), vec3f(.36, .5, 1.), c.ids.y == 0u); }
    o.ink = vec4f(tint, c.draw.y); o.at = vec4f((placed(g, side) + p) / (s.view.zw * .5), 0., 1.); return o;
}
fn hash(p: vec2f) -> f32 { return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453); }
fn ragged(p: vec2f) -> f32 { let i = floor(p); var f = fract(p); f = f * f * (3. - 2. * f); return mix(mix(hash(i), hash(i + vec2f(1., 0.)), f.x), mix(hash(i + vec2f(0., 1.)), hash(i + 1.), f.x), f.y); }
@fragment fn grain_ink(v: Grain) -> @location(0) vec4f {
    let side = s.flags.w == 1u; let p = abs(v.v); let d = select(max(p.x, p.x * .5 + p.y * .8660254) / .866, max(p.x, p.y), side); let w = fwidth(d) + 1e-4;
    let inside = 1. - smoothstep(1. - w, 1. + w * .2, d); let rim = smoothstep(1. - 2.4 * w, 1. - 1.2 * w, d); var silver = select(0., 1., v.k.x > .995);
    if (v.k.x > 0. && silver < 1.) {
        // The black part covers the share k.x of the crystal.
        let r = select(.91 * sqrt(v.k.x) * (1. + .65 * v.k.x * v.k.x), v.k.x * (1. + .5 * v.k.x), side); var far = length(select(v.v - v.speck, vec2f(v.v.x - v.speck.x, 0.), side));
        if (v.k.z > 3.) { far += .34 * min(1., 1.5 * r) * (ragged(v.v * 4. + v.k.w * 90.) - .5); } let e = max(w, .03); silver = 1. - smoothstep(r - e, r + e, far);
    }
    let small = smoothstep(.8, 5., v.k.z); var al = mix(.34, .17 + .5 * rim, small) * s.more.z; let black = silver * (1. - s.finish.x);
    var c = mix(mix(vec3f(.97, .95, .9), v.ink.rgb, select(.34 * small, .5, side)), vec3f(.065, .065, .075), black); al = mix(al, select(.9, .96, side), black);
    let glow = v.k.y * (1. - silver) * (1. - smoothstep(0., max(.2, 2.2 / v.k.z), length(v.v - v.speck))); c = mix(c, vec3f(1., .98, .86), glow); al = max(al, glow);
    al *= inside * v.ink.w * (1. - s.finish.y * select(1. - silver, 1., s.flags.z == 1u));
    if (s.paper.z == 1. && s.paper.w > 0. && !side && v.at.y < s.finish.w * s.size.y) { al = 0.; } // the scan bar has passed
    return vec4f(c * al, al);
}

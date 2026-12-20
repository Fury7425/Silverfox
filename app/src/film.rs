//! Draws the film on the graphics card: see shaders/film.wgsl. The numbers come from silverfox_core::tables, and `Live::picture` in core is the
//! reference for what must come out.

use crate::moment::{Moment, ease, grown};
use bytemuck::{Pod, Zeroable};
use eframe::{
    egui::TextureId,
    egui_wgpu::{RenderState, wgpu},
};
use half::f16;
use silverfox_core::{
    bake::{Cube, Positive},
    live::thin_table,
    tables::{Exposed, POINTS, ROWS, Tables},
};
use std::{cmp::Ordering, sync::Arc};

/// Crystals a cell can hold, and holds on average. The hash in core/src/live.rs asks for exactly these.
const SLOTS: u32 = 12;
const PER_CELL: f64 = 6.0;
/// Mean area of a crystal over its diameter squared.
const HEX: f32 = 0.708;
/// Most crystals worked out for one picture, and the number of clouds that is enough for a smooth colour.
const MOST: u64 = 1_500_000;
const CLOUDS: f64 = 160_000.0;
const STEPS: usize = 10;

const DATA: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const SCREEN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// A picture with its smaller copies, ready to upload. Made off the window's thread.
pub struct Plate<T> {
    pub w: usize,
    pub h: usize,
    levels: Vec<Vec<[T; 4]>>,
}

fn halves<T: Copy>(w: usize, h: usize, first: Vec<[T; 4]>, mean: impl Fn([[T; 4]; 4]) -> [T; 4]) -> Plate<T> {
    let mut levels = vec![first];
    let (mut a, mut b) = (w, h);
    while a > 1 || b > 1 {
        let (c, d) = ((a / 2).max(1), (b / 2).max(1));
        let big = &levels[levels.len() - 1];
        let mut small = Vec::with_capacity(c * d);
        for y in 0..d {
            for x in 0..c {
                let at = |i: usize, j: usize| big[(2 * y + j).min(b - 1) * a + (2 * x + i).min(a - 1)];
                small.push(mean([at(0, 0), at(1, 0), at(0, 1), at(1, 1)]));
            }
        }
        levels.push(small);
        (a, b) = (c, d);
    }
    Plate { w, h, levels }
}

impl Plate<f16> {
    pub fn light(e: &Exposed) -> Plate<f16> {
        let first = e.light.iter().map(|c| [f16::from_f32(c[0]), f16::from_f32(c[1]), f16::from_f32(c[2]), f16::ONE]).collect();
        halves(e.w, e.h, first, |q| std::array::from_fn(|i| f16::from_f32(q.iter().map(|c| c[i].to_f32()).sum::<f32>() / 4.0)))
    }
}

impl Plate<u8> {
    /// Display values.
    pub fn photo(w: usize, h: usize, rgba: Vec<[u8; 4]>) -> Plate<u8> {
        halves(w, h, rgba, |q| std::array::from_fn(|i| (q.iter().map(|c| c[i] as u32).sum::<u32>() / 4) as u8))
    }
}

/// One picture of the film.
#[derive(Clone, Copy, PartialEq)]
pub struct Shot {
    /// Middle and width, um on the film.
    pub view: (f64, f64, f64),
    pub size: (u32, u32),
    /// The same width in screen points.
    pub points: f32,
    /// Cut through the film instead of looking down on it.
    pub side: bool,
    pub only: Option<usize>,
    pub moment: Moment,
    pub original: bool,
    /// Around the film.
    pub plain: [f32; 3],
    pub grain: f32,
    /// Too small to show grain: the map in the corner.
    pub small: bool,
}

/// `Scene` in film.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Scene {
    size: [f32; 4],
    view: [f32; 4],
    frame: [f32; 4],
    axis: [f32; 4],
    earlier: [[f32; 4]; 3],
    later: [[f32; 4]; 3],
    finished: [[f32; 4]; 3],
    amax: [f32; 4],
    area: [f32; 4],
    clump: [f32; 4],
    seen: [f32; 4],
    keep: [f32; 4],
    plain: [f32; 4],
    film: [[f32; 4]; 2],
    log: [[f32; 4]; 2],
    print: [[f32; 4]; 2],
    offsets: [f32; 4],
    paper: [f32; 4],
    moment: [f32; 4],
    finish: [f32; 4],
    look: [f32; 4],
    bath: [f32; 4],
    more: [f32; 4],
    used: [f32; 4],
    full: [[f32; 4]; 3],
    flags: [u32; 4],
    tags: [u32; 4],
}

/// `Class` in film.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Class {
    ids: [u32; 4],
    grid: [i32; 4],
    size: [f32; 4],
    part: [f32; 4],
    draw: [f32; 4],
    place: [f32; 4],
}

/// Crystals of one class in the buffer.
struct Lot {
    class: usize,
    first: u32,
    all: u32,
    /// Enough of them for the clouds.
    some: u32,
    shown: f32,
}

struct Target {
    view: wgpu::TextureView,
    size: (u32, u32),
    id: TextureId,
}

type Three = Option<((u32, u32), [wgpu::TextureView; 3])>;

/// The film's tables on the card.
struct Sheets {
    tables: Arc<Tables>,
    curves: wgpu::TextureView,
    film: wgpu::TextureView,
    log: wgpu::TextureView,
    paper: wgpu::TextureView,
    ink: wgpu::TextureView,
    ranges: [[[f32; 4]; 2]; 3],
    balanced: [f32; 3],
    unbalanced: [f32; 3],
    axis: (f32, f32),
}

pub struct Film {
    state: RenderState,
    sampler: wgpu::Sampler,
    scene: wgpu::BindGroupLayout,
    making: wgpu::BindGroupLayout,
    drawing: wgpu::BindGroupLayout,
    sheets: wgpu::BindGroupLayout,
    coats: wgpu::BindGroupLayout,
    empty: wgpu::BindGroup,
    born: wgpu::ComputePipeline,
    whole: wgpu::RenderPipeline,
    above: wgpu::RenderPipeline,
    cut: wgpu::RenderPipeline,
    level: wgpu::RenderPipeline,
    grain: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    classes: Option<wgpu::Buffer>,
    crystals: Option<wgpu::Buffer>,
    blank: wgpu::TextureView,
    one: wgpu::TextureView,
    thin: wgpu::TextureView,
    clouds: Three,
    cuts: Three,
    light: Option<(wgpu::TextureView, (f64, f64))>,
    photo: Option<wgpu::TextureView>,
    film: Option<Sheets>,
    targets: [Option<Target>; 2],
}

impl Film {
    pub fn new(state: &RenderState) -> Film {
        let d = &state.device;
        use wgpu::ShaderStages as S;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("film"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/film.wgsl").into()) });
        let entry = |binding: u32, visibility: S, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let texture = |view_dimension: wgpu::TextureViewDimension| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension,
            multisampled: false,
        };
        let (flat, deep) = (texture(wgpu::TextureViewDimension::D2), texture(wgpu::TextureViewDimension::D3));
        let buffer = |ty: wgpu::BufferBindingType| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let storage = |read_only: bool| buffer(wgpu::BufferBindingType::Storage { read_only });
        let layout = |name: &str, entries: &[wgpu::BindGroupLayoutEntry]| d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(name), entries });
        let both = S::FRAGMENT | S::COMPUTE;
        let scene = layout(
            "film scene",
            &[
                entry(0, S::VERTEX | both, buffer(wgpu::BufferBindingType::Uniform)),
                entry(1, both, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, both, flat),
                entry(3, both, flat),
                entry(4, S::FRAGMENT, deep),
                entry(5, S::FRAGMENT, deep),
                entry(6, S::FRAGMENT, deep),
                entry(7, S::FRAGMENT, flat),
                entry(8, S::FRAGMENT, flat),
                entry(9, S::FRAGMENT, flat),
            ],
        );
        let making = layout("film making", &[entry(0, S::COMPUTE, storage(true)), entry(1, S::COMPUTE, storage(false))]);
        let drawing = layout("film drawing", &[entry(0, S::VERTEX, storage(true)), entry(2, S::VERTEX, storage(true))]);
        let sheets = layout("film sheets", &[0, 1, 2, 3, 4, 5, 6].map(|i| entry(i, S::FRAGMENT, flat)));
        let coats = layout("film coats", &[0, 1, 2].map(|i| entry(i, S::FRAGMENT, flat)));
        let none = layout("film none", &[]);
        let empty = d.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &none, entries: &[] });
        let lay = |groups: &[Option<&wgpu::BindGroupLayout>]| d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, immediate_size: 0 });
        let pipeline = |name: &str, layout: &wgpu::PipelineLayout, vertex: &str, fragment: &str, targets: &[Option<wgpu::ColorTargetState>], strip: bool| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vertex), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState {
                    topology: if strip { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList },
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fragment), compilation_options: Default::default(), targets }),
                multiview_mask: None,
                cache: None,
            })
        };
        let to = |format: wgpu::TextureFormat, blend: Option<wgpu::BlendState>| Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL });
        let sum = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let add = Some(wgpu::BlendState { color: sum, alpha: sum });
        let drawn = lay(&[Some(&scene), Some(&drawing)]);
        let three = [to(DATA, add), to(DATA, add), to(DATA, add)];
        let born = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("film born"),
            layout: Some(&lay(&[Some(&scene), Some(&making)])),
            module: &module,
            entry_point: Some("born"),
            compilation_options: Default::default(),
            cache: None,
        });
        let whole = pipeline("film sheet", &lay(&[Some(&scene), Some(&none), Some(&sheets)]), "whole", "sheet", &[to(SCREEN, None)], false);
        let above = pipeline("film clouds", &drawn, "cloud_above", "cloud_dye", &three, true);
        let cut = pipeline("film cut", &drawn, "cloud_cut", "cloud_dye", &three, true);
        let level = pipeline("film level", &lay(&[Some(&scene), Some(&none), Some(&coats)]), "whole", "levels", &[to(DATA, None)], false);
        let grain = pipeline("film grain", &drawn, "grain", "grain_ink", &[to(SCREEN, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING))], true);
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("film"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let uniform = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("film scene"),
            size: size_of::<Scene>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let thin: Vec<[f32; 4]> = thin_table().iter().map(|v| [*v, 0.0, 0.0, 0.0]).collect();
        Film {
            state: state.clone(),
            sampler,
            scene,
            making,
            drawing,
            sheets,
            coats,
            empty,
            born,
            whole,
            above,
            cut,
            level,
            grain,
            uniform,
            classes: None,
            crystals: None,
            blank: canvas(d, (1, 1), DATA),
            one: canvas(d, (1, 1), DATA),
            thin: table(state, (192, 64, 1), &thin),
            clouds: None,
            cuts: None,
            light: None,
            photo: None,
            film: None,
            targets: [None, None],
        }
    }

    pub fn set_light(&mut self, p: &Plate<f16>, frame_um: (f64, f64)) {
        self.light = Some((upload(&self.state, p, DATA), frame_um));
    }

    /// A new photo. The light of the one before no longer applies.
    pub fn set_photo(&mut self, p: &Plate<u8>) {
        self.photo = Some(upload(&self.state, p, SCREEN));
        self.light = None;
    }

    pub fn set_tables(&mut self, t: Arc<Tables>) {
        let s = &self.state;
        let (film, film_range) = cube(s, &t.film);
        let curves = table(s, (POINTS, ROWS * (STEPS + 1), 1), &t.curves);
        self.film = Some(match &t.positive {
            Positive::Slide(c) => {
                let (paper, range) = cube(s, c);
                Sheets {
                    tables: t.clone(),
                    curves,
                    film,
                    log: table(s, (2, 2, 2), &[[0.0; 4]; 8]),
                    paper,
                    ink: table(s, (2, 2, 1), &[[0.0; 4]; 4]),
                    ranges: [film_range, [[0.0; 4], [1.0; 4]], range],
                    balanced: [0.0; 3],
                    unbalanced: [0.0; 3],
                    axis: (0.0, 1.0),
                }
            }
            Positive::Print { log, balanced, unbalanced, axis, curve, paper } => {
                let ((log, log_range), (paper, range)) = (cube(s, log), cube(s, paper));
                Sheets {
                    tables: t.clone(),
                    curves,
                    film,
                    log,
                    paper,
                    ink: table(s, (curve.len(), 1, 1), curve),
                    ranges: [film_range, log_range, range],
                    balanced: *balanced,
                    unbalanced: *unbalanced,
                    axis: *axis,
                }
            }
        });
    }

    /// Draws the picture and returns it for the window. `place`: 0 the picture, 1 the map.
    pub fn draw(&mut self, s: &Shot, place: usize) -> Option<TextureId> {
        let (Some((light, frame)), Some(photo), Some(f)) = (&self.light, &self.photo, &self.film) else { return None };
        let (d, q) = (&self.state.device, &self.state.queue);
        let t = &*f.tables;
        let m = &s.moment;
        let (w, h) = s.size;
        let (x, y, wide) = s.view;
        let tall = wide * h as f64 / w as f64;
        let dot = wide as f32 / s.points;
        let n = t.layers;

        // Places on the timeline and in the zoom.
        let run = m.run * STEPS as f32;
        let k = (run + 1e-4).min(STEPS as f32) as usize;
        let between = if k == STEPS || run - (k as f32) < 1e-4 { 0.0 } else { run - k as f32 };
        let late = if t.slide && t.watchable { grown(m.second) } else { 1.0 };
        let close = t.watchable && !s.small;
        let micro = if close && !s.side { ease(0.0, 1.0, (200.0 / wide as f32).ln() / (200f32 / 75.0).ln()) } else { 0.0 };
        let weight = |diameter: f32| if close { ease(3.2, 7.0, diameter / dot) } else { 0.0 };
        let mut seen = [0f32; 4];
        for c in &t.classes {
            let i = c.layer as usize;
            seen[i] += weight(c.diameter) * c.number * HEX * c.diameter * c.diameter / t.area[i].max(1e-6);
        }
        let alone = match (s.only, n) {
            (Some(_), 3) if s.side => 1.0,
            (Some(_), 3) => micro,
            _ => 0.0,
        };
        let keep: [f32; 4] = std::array::from_fn(|i| if s.only == Some(i) { 1.0 } else { 1.0 - alone });
        let (mut full, mut used) = ([[0f32; 4]; 3], [1f32; 4]);
        for c in &t.coats {
            full[c.coat as usize][c.layer as usize] = c.full;
            used[c.layer as usize] = c.exhaustion;
        }
        let bar = if m.kind != 1 || m.sweep >= 1.0 {
            2.0
        } else {
            let (top, end) = ((0.5 - y / tall).clamp(0.0, 1.0), (0.5 + (frame.1 - y) / tall).clamp(0.0, 1.0));
            (top + (end - top) * (m.sweep as f64 * 1.04 - 0.02)) as f32
        };
        // How much of the film is still to be seen in the last stage.
        let under = match m.kind {
            _ if s.side => 1.0,
            1 if m.sweep >= 1.0 => 0.0,
            1 => 1.0,
            _ => 1.0 - m.done,
        };
        let clouds = close && (micro > 0.0 || s.side) && (m.clock > 0.0 || m.second > 0.0);
        let shown = |diameter: f32, layer: usize| {
            let w = if s.side { weight(diameter).max(0.25) } else { weight(diameter) };
            w * under * keep[if n == 3 { layer } else { 0 }].powi(2)
        };
        let (classes, lots, total) = if close { lots(t, s, tall, clouds, &weight, &shown) } else { Default::default() };

        let four = |v: [f32; 3], a: f32| [v[0], v[1], v[2], a];
        let matrix = |k: usize| t.matrix[k].map(|r| four(r, 0.0));
        let amax: [f32; 3] = std::array::from_fn(|i| if i < n { t.amax[i] } else { 1.0 });
        let scene = Scene {
            size: [w as f32, h as f32, (wide / w as f64) as f32, dot],
            view: [x as f32, y as f32, wide as f32, tall as f32],
            frame: [frame.0 as f32, frame.1 as f32, t.ev_log, 1.0 + (t.lamp - 1.0) * if t.slide { m.second } else { m.run }],
            axis: [t.axis.0, t.axis.1, between, k as f32],
            earlier: matrix(k),
            later: matrix((k + 1).min(STEPS)),
            finished: matrix(STEPS),
            amax: four(amax, 0.0),
            area: four(t.area, 0.0),
            clump: four(t.clump.map(|v| v.max(1e-3)), 0.0),
            seen,
            keep,
            plain: four(s.plain, 1.0),
            film: f.ranges[0],
            log: f.ranges[1],
            print: f.ranges[2],
            offsets: four(std::array::from_fn(|i| f.unbalanced[i] + (f.balanced[i] - f.unbalanced[i]) * m.tune), m.paper),
            paper: [f.axis.0, f.axis.1, m.kind as f32, m.done],
            moment: [m.clock, m.second, late, m.run],
            finish: [m.bleached, if t.watchable { m.fixed } else { 1.0 }, m.flash, bar],
            look: [micro, if s.small { 0.0 } else { s.grain }, t.cloud_um.max(0.05), if n == 3 { 0.17 } else { 0.34 }],
            bath: [t.end, t.life, t.order, t.fog_rate],
            more: [grown(m.clock / t.life.max(1e-3)), m.exposed, if !s.side && n == 3 { 0.5 + 0.5 * alone } else { 1.0 }, if s.original { 1.0 } else { 0.0 }],
            used,
            full,
            flags: [n as u32, t.slide as u32, t.dyed as u32, s.side as u32],
            tags: [classes.len() as u32, 0, 0, 0],
        };
        q.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&scene));

        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("film scene"),
            layout: &self.scene,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                shows(2, light),
                shows(3, &f.curves),
                shows(4, &f.film),
                shows(5, &f.log),
                shows(6, &f.paper),
                shows(7, &f.ink),
                shows(8, &self.thin),
                shows(9, photo),
            ],
        });
        let mut encoder = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("film") });

        // Work out every crystal in view.
        let mut crystals = None;
        if total > 0 {
            let small = |have: &Option<wgpu::Buffer>, need: u64| have.as_ref().is_none_or(|b| b.size() < need);
            let need = (classes.len() * size_of::<Class>()) as u64;
            if small(&self.classes, need) {
                let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
                self.classes = Some(d.create_buffer(&wgpu::BufferDescriptor { label: Some("film classes"), size: need, usage, mapped_at_creation: false }));
            }
            if small(&self.crystals, total * 32) {
                let size = (total * 5 / 4).min(MOST) * 32;
                self.crystals = Some(d.create_buffer(&wgpu::BufferDescriptor { label: Some("film crystals"), size, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false }));
            }
            if let (Some(a), Some(b)) = (&self.classes, &self.crystals) {
                q.write_buffer(a, 0, bytemuck::cast_slice(&classes));
                let bind = |layout: &wgpu::BindGroupLayout, at: u32| {
                    d.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("film crystals"),
                        layout,
                        entries: &[wgpu::BindGroupEntry { binding: 0, resource: a.as_entire_binding() }, wgpu::BindGroupEntry { binding: at, resource: b.as_entire_binding() }],
                    })
                };
                let make = bind(&self.making, 1);
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("film born"), timestamp_writes: None });
                pass.set_pipeline(&self.born);
                pass.set_bind_group(0, &group, &[]);
                pass.set_bind_group(1, &make, &[]);
                pass.dispatch_workgroups((total as u32).div_ceil(64), 1, 1);
                drop(pass);
                crystals = Some(bind(&self.drawing, 2));
            }
        }

        // Their dye clouds.
        if let (true, Some(crystals)) = (clouds, &crystals) {
            let finest = t.coats.iter().map(|c| c.cloud_um).fold(f32::MAX, f32::min).max(0.02);
            let a = (wide as f32 / (finest / 2.3)).clamp(64.0, if s.side { 200.0 } else { 420.0 }) as u32;
            let size = (a, (a as f32 * h as f32 / w as f32).round().max(8.0) as u32);
            let mut splat = |pipeline: &wgpu::RenderPipeline, to: &mut Three| {
                if to.as_ref().is_none_or(|t| t.0 != size) {
                    *to = Some((size, std::array::from_fn(|_| canvas(d, size, DATA))));
                }
                let Some((_, views)) = to else { return };
                let attachments = [Some(attach(&views[0])), Some(attach(&views[1])), Some(attach(&views[2]))];
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("film clouds"), color_attachments: &attachments, ..Default::default() });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.set_bind_group(1, crystals, &[]);
                for l in &lots {
                    pass.draw(0..4, l.first..l.first + l.some);
                }
            };
            splat(&self.above, &mut self.clouds);
            if s.side {
                splat(&self.cut, &mut self.cuts);
            }
            if let Some((_, c)) = &self.clouds {
                let coats = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("film coats"), layout: &self.coats, entries: &[shows(0, &c[0]), shows(1, &c[1]), shows(2, &c[2])] });
                let attachments = [Some(attach(&self.one))];
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("film level"), color_attachments: &attachments, ..Default::default() });
                pass.set_pipeline(&self.level);
                pass.set_bind_group(0, &group, &[]);
                pass.set_bind_group(1, &self.empty, &[]);
                pass.set_bind_group(2, &coats, &[]);
                pass.draw(0..3, 0..1);
            }
        }

        // The picture itself.
        let target = match self.targets[place].take() {
            Some(t) if t.size == s.size => t,
            old => {
                let view = canvas(d, s.size, SCREEN);
                let mut renderer = self.state.renderer.write();
                let id = if let Some(old) = old {
                    renderer.update_egui_texture_from_wgpu_texture(d, &view, wgpu::FilterMode::Linear, old.id);
                    old.id
                } else {
                    renderer.register_native_texture(d, &view, wgpu::FilterMode::Linear)
                };
                Target { view, size: s.size, id }
            }
        };
        {
            let b = &self.blank;
            let c = self.clouds.as_ref().filter(|_| clouds).map_or([b, b, b], |(_, c)| [&c[0], &c[1], &c[2]]);
            let e = self.cuts.as_ref().filter(|_| clouds && s.side).map_or([b, b, b], |(_, c)| [&c[0], &c[1], &c[2]]);
            let level = if clouds { &self.one } else { b };
            let sheets = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("film sheets"),
                layout: &self.sheets,
                entries: &[shows(0, c[0]), shows(1, c[1]), shows(2, c[2]), shows(3, level), shows(4, e[0]), shows(5, e[1]), shows(6, e[2])],
            });
            let attachments = [Some(attach(&target.view))];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("film"), color_attachments: &attachments, ..Default::default() });
            pass.set_pipeline(&self.whole);
            pass.set_bind_group(0, &group, &[]);
            pass.set_bind_group(1, &self.empty, &[]);
            pass.set_bind_group(2, &sheets, &[]);
            pass.draw(0..3, 0..1);
            let gone = (t.dyed && m.fixed >= 1.0) || s.original || under <= 0.0;
            if let (Some(crystals), false) = (&crystals, gone) {
                pass.set_pipeline(&self.grain);
                pass.set_bind_group(1, crystals, &[]);
                // Lowest in the film first.
                let mut order: Vec<&Lot> = lots.iter().filter(|l| l.shown >= 0.01).collect();
                let key = |l: &Lot| (t.classes[l.class].low + t.classes[l.class].high, -t.classes[l.class].diameter);
                order.sort_by(|a, b| key(a).partial_cmp(&key(b)).unwrap_or(Ordering::Equal));
                for l in order {
                    pass.draw(0..4, l.first..l.first + l.all);
                }
            }
        }
        q.submit([encoder.finish()]);
        let id = target.id;
        self.targets[place] = Some(target);
        Some(id)
    }
}

#[cfg(test)]
impl Film {
    /// Average display value of the picture drawn last.
    fn average(&self, place: usize) -> [f32; 3] {
        let (d, q) = (&self.state.device, &self.state.queue);
        let t = self.targets[place].as_ref().unwrap();
        let (w, h) = t.size;
        let row = (w * 4).next_multiple_of(256);
        let buffer = d.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut e = d.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: t.view.texture(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            extent(w, h, 1),
        );
        q.submit([e.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap();
        let mut sum = [0f64; 3];
        for y in 0..h as usize {
            for x in 0..w as usize {
                (0..3).for_each(|c| sum[c] += data[y * row as usize + 4 * x + c] as f64);
            }
        }
        sum.map(|v| (v / 255.0 / (w * h) as f64) as f32)
    }
}

/// Which crystals to work out for this view.
fn lots(t: &Tables, s: &Shot, tall: f64, clouds: bool, weight: &dyn Fn(f32) -> f32, shown: &dyn Fn(f32, usize) -> f32) -> (Vec<Class>, Vec<Lot>, u64) {
    let (x, y, wide) = s.view;
    let few = if clouds { CLOUDS / t.classes.len().max(1) as f64 } else { 0.0 };
    let mut order: Vec<usize> = (0..t.classes.len()).collect();
    order.sort_by(|a, b| t.classes[*b].diameter.total_cmp(&t.classes[*a].diameter));
    let (mut rows, mut lots, mut total) = (Vec::new(), Vec::new(), 0u64);
    for i in order {
        let c = &t.classes[i];
        let seen = s.side || weight(c.diameter) > 0.0;
        if !clouds && !seen {
            continue;
        }
        let cell = c.cell as f64;
        let far = (3.3 * c.cloud_um as f64).max(1.5 * c.diameter as f64);
        let (x0, y0) = (((x - wide / 2.0 - far) / cell).floor(), ((y - tall / 2.0 - far) / cell).floor());
        let across = ((x + wide / 2.0 + far) / cell).floor() - x0 + 1.0;
        let cells = across * (((y + tall / 2.0 + far) / cell).floor() - y0 + 1.0);
        let enough = ((few / cells).round() as u32).clamp(2, SLOTS);
        let slots = if seen { SLOTS } else { enough };
        let all = cells as u64 * slots as u64;
        if total + all > MOST {
            break;
        }
        let shown = if seen { shown(c.diameter, c.layer as usize) } else { 0.0 };
        rows.push(Class {
            ids: [c.id, c.layer, c.coat, across as u32],
            grid: [x0 as i32, y0 as i32, cells as i32, total as i32],
            size: [c.cell, c.diameter, c.center, c.reach],
            part: [c.part, c.fog, c.low, c.high],
            draw: [c.cloud_um, shown, slots as f32, (PER_CELL / used_per_cell(enough)) as f32],
            place: [(x0 * cell - x) as f32, (y0 * cell - y) as f32, far as f32, 0.0],
        });
        lots.push(Lot { class: i, first: total as u32, all: all as u32, some: cells as u32 * enough, shown });
        total += all;
    }
    (rows, lots, total)
}

/// Crystals per cell on average when only the first `n` of each are used.
fn used_per_cell(n: u32) -> f64 {
    let mut p = (-PER_CELL).exp();
    let (mut below, mut sum) = (p, 0.0);
    for k in 1..=n {
        sum += 1.0 - below;
        p *= PER_CELL / k as f64;
        below += p;
    }
    sum
}

// ---- small helpers for wgpu

fn extent(w: u32, h: u32, d: u32) -> wgpu::Extent3d {
    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: d }
}

fn shows(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
}

fn attach(view: &wgpu::TextureView) -> wgpu::RenderPassColorAttachment<'_> {
    let ops = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store };
    wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops }
}

fn canvas(d: &wgpu::Device, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::TextureView {
    let t = d.create_texture(&wgpu::TextureDescriptor {
        label: Some("film canvas"),
        size: extent(size.0.max(1), size.1.max(1), 1),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    t.create_view(&Default::default())
}

fn write(q: &wgpu::Queue, t: &wgpu::Texture, level: u32, data: &[u8], row: u32, size: wgpu::Extent3d) {
    q.write_texture(
        wgpu::TexelCopyTextureInfo { texture: t, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(size.height) },
        size,
    );
}

fn upload<T: Pod>(s: &RenderState, p: &Plate<T>, format: wgpu::TextureFormat) -> wgpu::TextureView {
    let t = s.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("film photo"),
        size: extent(p.w as u32, p.h as u32, 1),
        mip_level_count: p.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (k, level) in p.levels.iter().enumerate() {
        let (w, h) = ((p.w >> k).max(1) as u32, (p.h >> k).max(1) as u32);
        write(&s.queue, &t, k as u32, bytemuck::cast_slice(level), w * size_of::<[T; 4]>() as u32, extent(w, h, 1));
    }
    t.create_view(&Default::default())
}

/// Depth 1 makes a flat table, more a cube.
fn table(s: &RenderState, (w, h, depth): (usize, usize, usize), rgba: &[[f32; 4]]) -> wgpu::TextureView {
    let data: Vec<[f16; 4]> = rgba.iter().map(|c| c.map(f16::from_f32)).collect();
    let size = extent(w as u32, h as u32, depth as u32);
    let t = s.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("film table"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: if depth > 1 { wgpu::TextureDimension::D3 } else { wgpu::TextureDimension::D2 },
        format: DATA,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write(&s.queue, &t, 0, bytemuck::cast_slice(&data), w as u32 * 8, size);
    t.create_view(&Default::default())
}

/// The first layer changes slowest, so it is the depth.
fn cube(s: &RenderState, c: &Cube) -> (wgpu::TextureView, [[f32; 4]; 2]) {
    let side = if c.rgb.len() == c.size { 1 } else { c.size };
    let high: [f32; 3] = std::array::from_fn(|i| if c.high[i] > c.low[i] { c.high[i] } else { c.low[i] + 1.0 });
    (table(s, (side, side, c.size), &c.rgb), [c.low, high].map(|v| [v[0], v[1], v[2], 0.0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws with the graphics code on whatever card there is, a simulated one on the build server, and compares with the engine's own picture.
    #[test]
    fn draws_what_the_engine_draws() {
        use crate::moment::moment;
        use eframe::egui_wgpu::RendererOptions;
        use silverfox_core::{Library, Live, Params, Photo, live};
        let config = crate::native_options().wgpu_options;
        let instance = pollster::block_on(config.wgpu_setup.new_instance());
        let state = match pollster::block_on(RenderState::create(&config, &instance, None, RendererOptions::default())) {
            Ok(state) => state,
            Err(e) => {
                eprintln!("no graphics card, nothing compared: {e}");
                return;
            }
        };
        let adapter = state.adapter.get_info();
        eprintln!("Comparing on {} ({:?})", adapter.name, adapter.backend);
        // Makes every shader and pipeline; wgpu panics if anything does not fit.
        crate::skin::install(&state);
        let mut film = Film::new(&state);

        let lib = Library::load(std::path::Path::new("../profiles"));
        assert!(lib.films.len() > 20, "{:?}", lib.errors);
        let (w, h) = (300, 200);
        let rgb = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            [0.05 + 0.5 * x, 0.05 + 0.3 * y, 0.4 - 0.3 * x]
        });
        let photo = Photo::new(w, h, rgb.collect());
        film.set_photo(&Plate::photo(w, h, vec![[128; 4]; w * h]));
        let mut worst = 0f32;
        for id in ["kodak_portra_400", "kodak_tri_x_400", "fujifilm_velvia_100"] {
            let p = Params { film: id.into(), ..Params::default() };
            let exposed = Exposed::new(&lib, &photo, &p).unwrap();
            let tables = Arc::new(Tables::new(&lib, &exposed, &p).unwrap());
            let live = Live::new(&lib, &photo, &p).unwrap();
            film.set_light(&Plate::light(&exposed), exposed.frame_um);
            film.set_tables(tables.clone());
            let all = live.frame_um;
            for (time, wide) in [(0.3, all.0), (0.3, 900.0), (0.4, 120.0), (0.4, 40.0), (0.7, all.0), (0.7, 60.0), (1.0, all.0)] {
                let m = moment(time, &tables);
                let view = (all.0 * 0.6, all.1 * 0.5, wide);
                let view = if wide == all.0 { (all.0 / 2.0, all.1 / 2.0, wide) } else { view };
                let shot = Shot { view, size: (360, 240), points: 360.0, side: false, only: None, moment: m, original: false, plain: [0.5; 3], grain: 1.0, small: false };
                film.draw(&shot, 0).unwrap();
                let mine = film.average(0);
                let show = if time == 1.0 && !tables.slide { live::Show::Positive { tune: 1.0, grown: 1.0 } } else { live::Show::Film };
                let minute = m.run as f64 * tables.minutes + m.second as f64 * tables.second_minutes;
                let frame = live.picture(&live::Shot { show, minute, view: Some(view), size: (360, 240), point: 1.0, layer: None, background: [0.5; 3], exposed: m.exposed, bleached: m.bleached, fixed: m.fixed });
                let n = frame.rgb.len() as f32;
                let theirs: [f32; 3] = std::array::from_fn(|i| frame.rgb.iter().map(|c| c[i]).sum::<f32>() / n);
                let off = (0..3).map(|i| (mine[i] - theirs[i]).abs()).fold(0.0, f32::max);
                eprintln!("{id} at {time}, {wide:.0} um: card {mine:.3?}, engine {theirs:.3?}");
                // The finished slide is shown by itself, not by the engine's light table.
                if !(tables.slide && time == 1.0) {
                    worst = worst.max(off);
                }
            }
        }
        assert!(worst < 0.04, "largest difference of an average colour: {worst}");
    }

    #[test]
    fn twelve_places_hold_nearly_all_crystals() {
        assert!(used_per_cell(SLOTS) / PER_CELL > 0.997);
    }

    #[test]
    fn halving_ends_at_one_pixel() {
        let p = Plate::photo(5, 3, vec![[8, 16, 24, 255]; 15]);
        assert_eq!(p.levels.iter().map(Vec::len).collect::<Vec<_>>(), [15, 2, 1]);
        assert_eq!(p.levels[2][0], [8, 16, 24, 255]);
    }
}

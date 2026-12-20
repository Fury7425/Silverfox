//! Draws the pieces of the window's body: squircles, shadows, knurled and turned metal. See shaders/skin.wgsl.

use bytemuck::{Pod, Zeroable};
use eframe::{
    egui::{self, Color32, Painter, Pos2, Rect, Shape, layers::ShapeIdx, pos2},
    egui_wgpu::{self, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor, wgpu},
};

/// CSS corner radii grow by this where the corner is a squircle, to look as round as an arc.
const SQUIRCLE: f32 = 1.6;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Slab {
    rect: [f32; 4],
    shape: [f32; 4],
    clip: [f32; 4],
    fill: [f32; 4],
    fill_end: [f32; 4],
    drop_a: [f32; 4],
    drop_a_color: [f32; 4],
    drop_b: [f32; 4],
    drop_b_color: [f32; 4],
    cut_a: [f32; 4],
    cut_a_color: [f32; 4],
    cut_b: [f32; 4],
    cut_b_color: [f32; 4],
    line: [f32; 4],
}

/// A colour with opacity, display values.
#[derive(Clone, Copy, PartialEq)]
pub struct Ink(pub [f32; 4]);

impl Ink {
    pub const NONE: Ink = Ink([0.0; 4]);

    pub const fn new(rgb: u32, a: f32) -> Ink {
        Ink([((rgb >> 16) & 255) as f32 / 255.0, ((rgb >> 8) & 255) as f32 / 255.0, (rgb & 255) as f32 / 255.0, a])
    }

    pub fn fade(self, k: f32) -> Ink {
        Ink([self.0[0], self.0[1], self.0[2], self.0[3] * k])
    }

    pub fn mix(self, to: Ink, t: f32) -> Ink {
        Ink(std::array::from_fn(|i| self.0[i] + (to.0[i] - self.0[i]) * t))
    }

    pub fn color(self) -> Color32 {
        let b = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(b(self.0[0]), b(self.0[1]), b(self.0[2]), b(self.0[3]))
    }
}

impl Slab {
    pub fn new(rect: Rect, corner: f32) -> Slab {
        Slab {
            rect: [rect.min.x, rect.min.y, rect.max.x, rect.max.y],
            shape: [corner * SQUIRCLE, 0.0, 0.0, 1.0],
            clip: [-1e6, -1e6, 1e6, 1e6],
            ..Slab::zeroed()
        }
    }

    pub fn disc(middle: Pos2, radius: f32) -> Slab {
        let mut s = Slab::new(Rect::from_center_size(middle, egui::Vec2::splat(2.0 * radius)), 0.0);
        (s.shape[0], s.shape[1]) = (radius, 1.0);
        s
    }

    /// Fills what is outside its squircle instead, up to `rect`.
    pub fn frame(rect: Rect, corner: f32, color: Ink) -> Slab {
        let mut s = Slab::new(rect, corner).fill(color);
        s.shape[1] = 2.0;
        s
    }

    /// Corners as arcs of this radius.
    pub fn round(mut self, radius: f32) -> Slab {
        (self.shape[0], self.shape[1]) = (radius, 1.0);
        self
    }

    pub fn grip(mut self, turn: f32) -> Slab {
        (self.shape[1], self.shape[2]) = (3.0, turn);
        self
    }

    pub fn brushed(mut self) -> Slab {
        self.shape[1] = 4.0;
        self
    }

    pub fn fill(mut self, c: Ink) -> Slab {
        (self.fill, self.fill_end) = (c.0, c.0);
        self
    }

    /// As in CSS: 0 degrees is upwards, 90 to the right.
    pub fn gradient(mut self, degrees: f32, from: Ink, to: Ink) -> Slab {
        (self.fill, self.fill_end, self.shape[2]) = (from.0, to.0, degrees.to_radians());
        self
    }

    pub fn drops(mut self, a: (f32, f32, f32, Ink), b: (f32, f32, f32, Ink)) -> Slab {
        (self.drop_a, self.drop_a_color) = ([a.0, a.1, a.2, 0.0], a.3.0);
        (self.drop_b, self.drop_b_color) = ([b.0, b.1, b.2, 0.0], b.3.0);
        self
    }

    pub fn cuts(mut self, a: (f32, f32, f32, Ink), b: (f32, f32, f32, Ink)) -> Slab {
        (self.cut_a, self.cut_a_color) = ([a.0, a.1, a.2, 0.0], a.3.0);
        (self.cut_b, self.cut_b_color) = ([b.0, b.1, b.2, 0.0], b.3.0);
        self
    }

    pub fn line(mut self, c: Ink) -> Slab {
        self.line = c.0;
        self
    }

    pub fn opacity(mut self, v: f32) -> Slab {
        self.shape[3] *= v;
        self
    }

    pub fn clip(mut self, r: Rect) -> Slab {
        self.clip = [r.min.x, r.min.y, r.max.x, r.max.y];
        self
    }
}

/// Pieces that are drawn together, at the place in the painter's order where the skin was made.
pub struct Skin {
    slabs: Vec<Slab>,
    place: ShapeIdx,
    /// Tells the buffers of the skins of one frame apart.
    slot: usize,
}

impl Skin {
    pub fn new(painter: &Painter, slot: usize) -> Skin {
        Skin { slabs: Vec::new(), place: painter.add(Shape::Noop), slot }
    }

    pub fn add(&mut self, s: Slab) {
        self.slabs.push(s);
    }

    /// `painter` must be the one it was made with. `screen`: the whole window.
    pub fn finish(self, painter: &Painter, screen: Rect) {
        if !self.slabs.is_empty() {
            painter.set(self.place, egui_wgpu::Callback::new_paint_callback(screen, Draw { slabs: self.slabs, slot: self.slot, screen }));
        }
    }
}

struct Draw {
    slabs: Vec<Slab>,
    slot: usize,
    screen: Rect,
}

struct Gpu {
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    group: wgpu::BindGroup,
    slabs: Vec<Option<wgpu::Buffer>>,
}

/// Call once when the window opens.
pub fn install(state: &RenderState) {
    let d = &state.device;
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("skin"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/skin.wgsl").into()) });
    let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("skin"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        }],
    });
    let screen = d.create_buffer(&wgpu::BufferDescriptor { label: Some("skin screen"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("skin"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() }] });
    let attributes: Vec<wgpu::VertexAttribute> =
        (0..14).map(|i| wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16 * i, shader_location: i as u32 }).collect();
    let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("skin"),
        layout: Some(&d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("skin"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 })),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("slab"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<Slab>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &attributes })],
        },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("metal"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: state.target_format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    });
    state.renderer.write().callback_resources.insert(Gpu { pipeline, screen, group, slabs: Vec::new() });
}

impl CallbackTrait for Draw {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<Gpu>() else { return Vec::new() };
        let size = self.screen.max - pos2(0.0, 0.0);
        queue.write_buffer(&gpu.screen, 0, bytemuck::cast_slice(&[size.x, size.y, screen.pixels_per_point, 0.0]));
        if gpu.slabs.len() <= self.slot {
            gpu.slabs.resize_with(self.slot + 1, || None);
        }
        let data: &[u8] = bytemuck::cast_slice(&self.slabs);
        let buffer = &mut gpu.slabs[self.slot];
        if buffer.as_ref().is_none_or(|b| b.size() < data.len() as u64) {
            *buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("skin pieces"),
                size: (data.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(b) = buffer {
            queue.write_buffer(b, 0, data);
        }
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        let Some(gpu) = resources.get::<Gpu>() else { return };
        let Some(buffer) = gpu.slabs.get(self.slot).and_then(Option::as_ref) else { return };
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &gpu.group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..4, 0..self.slabs.len() as u32);
    }
}

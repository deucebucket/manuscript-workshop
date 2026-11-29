//! GPU drawing of overlay meshes inside the egui frame (an egui-wgpu paint callback).
//!
//! Each layer's three levels of detail are uploaded once as vertex and index buffers. Per frame
//! only a small uniform (the image-to-clip transform, minimum stroke width, opacity and the class
//! colours) is written, and only the grid cells in view are drawn.
use eframe::egui_wgpu::{self, wgpu, CallbackResources, CallbackTrait};
use std::collections::HashMap;
use ws_overlay::mesh::{CellRun, Mesh};

/// Class colours a layer can carry (classes beyond this are drawn in the last colour).
pub const MAX_CLASSES: usize = 64;
const UNIFORM_BYTES: u64 = 32 + 16 * MAX_CLASSES as u64;
const VERTEX_BYTES: u64 = 24;

const SHADER: &str = r#"
struct U {
    m: vec4<f32>,
    offset: vec2<f32>,
    min_half: f32,
    opacity: f32,
    colors: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> u: U;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs(@location(0) pos: vec2<f32>, @location(1) normal: vec2<f32>, @location(2) half_width: f32, @location(3) cls: u32) -> Out {
    let p = pos + normal * max(half_width, u.min_half);
    var o: Out;
    o.pos = vec4<f32>(vec2<f32>(u.m.x * p.x + u.m.y * p.y, u.m.z * p.x + u.m.w * p.y) + u.offset, 0.0, 1.0);
    var c = u.colors[min(cls, 63u)];
    c.a = c.a * u.opacity;
    o.color = vec4<f32>(c.rgb * c.a, c.a);
    return o;
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    return i.color;
}
"#;

pub type LayerKey = (String, String, String);

struct GpuLod {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    cells: Vec<CellRun>,
}

struct GpuLayer {
    lods: Vec<GpuLod>,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

/// Lives in the egui-wgpu renderer's callback resources.
pub struct OverlayGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    layers: HashMap<LayerKey, GpuLayer>,
}

impl OverlayGpu {
    /// The overlay pipeline for render targets of `format`.
    pub fn create(device: &wgpu::Device, format: wgpu::TextureFormat) -> OverlayGpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("overlay"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("overlay"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Uint32];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: VERTEX_BYTES, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        OverlayGpu { pipeline, layout, layers: HashMap::new() }
    }

    pub fn install(rs: &egui_wgpu::RenderState) {
        rs.renderer.write().callback_resources.insert(OverlayGpu::create(&rs.device, rs.target_format));
    }

    /// Upload the three levels of detail of a layer.
    pub fn upload(rs: &egui_wgpu::RenderState, key: LayerKey, meshes: &[Mesh]) {
        let mut renderer = rs.renderer.write();
        if let Some(gpu) = renderer.callback_resources.get_mut::<OverlayGpu>() {
            gpu.add_layer(&rs.device, key, meshes);
        }
    }

    pub fn add_layer(&mut self, device: &wgpu::Device, key: LayerKey, meshes: &[Mesh]) {
        use wgpu::util::DeviceExt;
        let lods = meshes
            .iter()
            .map(|m| {
                let mut vb = Vec::with_capacity(m.vertices.len() * VERTEX_BYTES as usize);
                for v in &m.vertices {
                    for f in [v.pos[0], v.pos[1], v.normal[0], v.normal[1], v.half_width] {
                        vb.extend_from_slice(&f.to_le_bytes());
                    }
                    vb.extend_from_slice(&v.class.to_le_bytes());
                }
                let ib: Vec<u8> = m.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
                // wgpu wants non-empty buffers.
                let vb = if vb.is_empty() { vec![0u8; VERTEX_BYTES as usize] } else { vb };
                let ib = if ib.is_empty() { vec![0u8; 4] } else { ib };
                GpuLod {
                    vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("overlay vertices"), contents: &vb, usage: wgpu::BufferUsages::VERTEX }),
                    indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("overlay indices"), contents: &ib, usage: wgpu::BufferUsages::INDEX }),
                    cells: m.cells.clone(),
                }
            })
            .collect();
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("overlay uniform"),
            size: UNIFORM_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        self.layers.insert(key, GpuLayer { lods, uniform, bind });
    }

    /// Free every layer not in `keep`.
    pub fn retain(rs: &egui_wgpu::RenderState, keep: impl Fn(&LayerKey) -> bool) {
        if let Some(gpu) = rs.renderer.write().callback_resources.get_mut::<OverlayGpu>() {
            gpu.layers.retain(|k, _| keep(k));
        }
    }
}

/// Per-frame drawing parameters of one layer.
pub struct DrawLayer {
    pub key: LayerKey,
    pub lod: usize,
    /// Image area in view (x0, y0, x1, y1), for cell culling.
    pub view: [f32; 4],
    /// clip = A * image + offset, A as `[a, b, c, d]` (x' = a x + b y, y' = c x + d y)
    pub scale: [f32; 4],
    pub offset: [f32; 2],
    /// Smallest half-width drawn, in image pixels.
    pub min_half: f32,
    pub opacity: f32,
    pub colors: Vec<[f32; 4]>,
}

impl DrawLayer {
    fn uniform(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(UNIFORM_BYTES as usize);
        for f in [self.scale[0], self.scale[1], self.scale[2], self.scale[3], self.offset[0], self.offset[1], self.min_half, self.opacity] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        for i in 0..MAX_CLASSES {
            let c = self.colors.get(i).or(self.colors.last()).copied().unwrap_or([0.9, 0.7, 0.3, 1.0]);
            for f in c {
                b.extend_from_slice(&f.to_le_bytes());
            }
        }
        b
    }
}

pub struct OverlayCallback {
    pub layers: Vec<DrawLayer>,
}

impl CallbackTrait for OverlayCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(gpu) = resources.get::<OverlayGpu>() {
            gpu.write_uniforms(queue, &self.layers);
        }
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        if let Some(gpu) = resources.get::<OverlayGpu>() {
            gpu.draw(pass, &self.layers);
        }
    }
}

impl OverlayGpu {
    pub fn write_uniforms(&self, queue: &wgpu::Queue, layers: &[DrawLayer]) {
        for l in layers {
            if let Some(g) = self.layers.get(&l.key) {
                queue.write_buffer(&g.uniform, 0, &l.uniform());
            }
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, layers: &[DrawLayer]) {
        pass.set_pipeline(&self.pipeline);
        for l in layers {
            let Some(g) = self.layers.get(&l.key) else { continue };
            let Some(lod) = g.lods.get(l.lod) else { continue };
            pass.set_bind_group(0, &g.bind, &[]);
            pass.set_vertex_buffer(0, lod.vertices.slice(..));
            pass.set_index_buffer(lod.indices.slice(..), wgpu::IndexFormat::Uint32);
            for (start, count) in ws_overlay::mesh::visible_runs(&lod.cells, l.view) {
                pass.draw_indexed(start..start + count, 0, 0..1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Renders an overlay offscreen and checks pixels. Runs on any Vulkan/GL adapter; on a
    //! machine without one (or in a sandbox) it prints a note and passes. Use Mesa's lavapipe
    //! (`VK_ICD_FILENAMES=.../lvp_icd.x86_64.json`) to run it on the CPU with no GPU memory.
    use super::*;
    use ws_overlay::mesh::build_mesh;

    const SIZE: u32 = 64;

    fn geom() -> ws_overlay::OverlayGeom {
        // a horizontal stroke 4 px wide across the middle of a 64x64 page, class "a"
        let l: ws_core::OverlayLayer = serde_json::from_value(serde_json::json!({
            "label": "t", "width": 64, "height": 64,
            "items": [{"id": "s", "class": "a", "pts": [8, 32, 4, 56, 32, 4]}]
        }))
        .unwrap();
        ws_overlay::merge(&[("t".into(), l, 1)]).unwrap()
    }

    #[test]
    fn draws_strokes_where_the_geometry_says() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN | wgpu::Backends::GL, ..wgpu::InstanceDescriptor::new_without_display_handle() });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("no GPU adapter: offscreen overlay test skipped");
            return;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut gpu = OverlayGpu::create(&device, format);
        let key: LayerKey = ("m".into(), "p".into(), "t".into());
        let g = geom();
        gpu.add_layer(&device, key.clone(), &[build_mesh(&g, 0.0)]);
        // identity page: 64 image px onto 64 screen px, centre in the middle
        let (s, o) = (2.0 / SIZE as f32, -1.0);
        let layer = DrawLayer { key, lod: 0, view: [0.0, 0.0, 64.0, 64.0], scale: [s, 0.0, 0.0, -s], offset: [o, 1.0], min_half: 0.5, opacity: 1.0, colors: vec![[1.0, 0.0, 0.0, 1.0]] };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        gpu.write_uniforms(&queue, std::slice::from_ref(&layer));
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            gpu.draw(&mut pass, std::slice::from_ref(&layer));
        }
        let row = SIZE * 4; // 256: already aligned
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * SIZE) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(SIZE) } },
            wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let px = buf.slice(..).get_mapped_range().to_vec();
        let at = |x: u32, y: u32| &px[(y * row + x * 4) as usize..(y * row + x * 4 + 4) as usize];
        assert_eq!(at(32, 32), &[255, 0, 0, 255], "on the stroke");
        assert_eq!(at(10, 31)[0], 255, "inside the 4 px width");
        assert_eq!(at(32, 10), &[0, 0, 0, 0], "off the stroke");
        assert_eq!(at(62, 32), &[0, 0, 0, 0], "past its end");
    }
}

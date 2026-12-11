//! Draws the terminal on the GPU: one instanced quad per background run, glyph, line or image.
//! It runs inside egui's render pass as a paint callback, so egui draws the tab bar and overlays
//! on top in the same frame.

use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};

use crate::atlas::{SIZE, Upload};

pub const KIND_RECT: u32 = 0;
pub const KIND_MASK: u32 = 1;
pub const KIND_COLOR: u32 = 2;
/// A picture from the Kitty graphics protocol, in its own texture.
pub const KIND_IMAGE: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Inst {
    /// Top left, in window pixels.
    pub pos: [f32; 2],
    pub size: [f32; 2],
    /// Texture pixels: x0, y0, x1, y1.
    pub uv: [f32; 4],
    /// Straight RGBA, 0..1.
    pub color: [f32; 4],
    pub kind: u32,
    pub _pad: [u32; 3],
}

impl Inst {
    pub fn rect(x: f32, y: f32, w: f32, h: f32, c: [u8; 3], a: f32) -> Inst {
        Inst {
            pos: [x, y],
            size: [w, h],
            uv: [0.0; 4],
            color: rgba(c, a),
            kind: KIND_RECT,
            _pad: [0; 3],
        }
    }
}

pub fn rgba(c: [u8; 3], a: f32) -> [f32; 4] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        a,
    ]
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    screen: [f32; 2],
    atlas: [f32; 2],
}

const SHADER: &str = r#"
struct U { screen: vec2<f32>, atlas: vec2<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct Inst {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) kind: u32,
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: u32,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Inst) -> VOut {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let p = i.pos + corner * i.size;
    var o: VOut;
    o.pos = vec4<f32>(p.x / u.screen.x * 2.0 - 1.0, 1.0 - p.y / u.screen.y * 2.0, 0.0, 1.0);
    let size = select(u.atlas, vec2<f32>(1.0, 1.0), i.kind == 3u);
    o.uv = mix(i.uv.xy, i.uv.zw, corner) / size;
    o.color = i.color;
    o.kind = i.kind;
    return o;
}

@fragment
fn fs_atlas(v: VOut) -> @location(0) vec4<f32> {
    let t = textureSample(atlas, samp, v.uv);
    if v.kind == 0u {
        return vec4<f32>(v.color.rgb * v.color.a, v.color.a);
    }
    if v.kind == 1u {
        let a = t.r * v.color.a;
        return vec4<f32>(v.color.rgb * a, a);
    }
    return t * v.color.a;
}
"#;

pub struct Gpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    atlas_tex: wgpu::Texture,
    atlas_bind: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    instances: wgpu::Buffer,
    cap: usize,
    generation: u64,
    /// Kitty graphics textures, by image id and its version.
    images: std::collections::HashMap<u64, (u64, wgpu::BindGroup)>,
}

fn texture(device: &wgpu::Device, w: u32, h: u32, label: &str) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

impl Gpu {
    pub fn install(rs: &egui_wgpu::RenderState) {
        let gpu = Gpu::new(&rs.device, rs.target_format);
        rs.renderer.write().callback_resources.insert(gpu);
    }

    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Gpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tether"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tether"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tether"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Uint32];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tether"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Inst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_atlas"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let atlas_tex = texture(device, SIZE, SIZE, "tether atlas");
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tether"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tether uniform"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas_bind = Self::bind(device, &layout, &uniform, &atlas_tex, &sampler);
        let cap = 16 * 1024;
        let instances = Self::instance_buffer(device, cap);
        Gpu {
            pipeline,
            layout,
            atlas_tex,
            atlas_bind,
            sampler,
            uniform,
            instances,
            cap,
            generation: 0,
            images: Default::default(),
        }
    }

    fn bind(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        uniform: &wgpu::Buffer,
        tex: &wgpu::Texture,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        let view = tex.create_view(&Default::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tether"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    fn instance_buffer(device: &wgpu::Device, cap: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tether instances"),
            size: (cap * std::mem::size_of::<Inst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
}

/// A picture for the frame. Pixels go up only when the version changes.
pub struct ImageUpload {
    pub id: u64,
    pub version: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Option<Arc<Vec<u8>>>,
}

/// One draw: a run of instances, from the atlas or from one image.
#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub start: u32,
    pub end: u32,
    pub image: Option<u64>,
}

pub struct Frame {
    pub instances: Vec<Inst>,
    pub batches: Vec<Batch>,
    pub uploads: Vec<Upload>,
    pub images: Vec<ImageUpload>,
    pub generation: u64,
}

pub struct Callback(pub Frame);

impl CallbackTrait for Callback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        res: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = res.get_mut::<Gpu>() else {
            return Vec::new();
        };
        let f = &self.0;
        if gpu.generation != f.generation {
            // The atlas started over. Old pixels can stay: no entry points at them any more.
            gpu.generation = f.generation;
        }
        let u = Uniform {
            screen: [
                screen.size_in_pixels[0] as f32,
                screen.size_in_pixels[1] as f32,
            ],
            atlas: [SIZE as f32, SIZE as f32],
        };
        queue.write_buffer(&gpu.uniform, 0, bytemuck::bytes_of(&u));
        for up in &f.uploads {
            if up.w == 0 || up.h == 0 {
                continue;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &gpu.atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: up.x,
                        y: up.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &up.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(up.w * 4),
                    rows_per_image: Some(up.h),
                },
                wgpu::Extent3d {
                    width: up.w,
                    height: up.h,
                    depth_or_array_layers: 1,
                },
            );
        }
        let live: std::collections::HashSet<u64> = f.images.iter().map(|i| i.id).collect();
        gpu.images.retain(|id, _| live.contains(id));
        for img in &f.images {
            let fresh = gpu
                .images
                .get(&img.id)
                .is_none_or(|(v, _)| *v != img.version);
            let Some(rgba) = img.rgba.as_ref().filter(|_| fresh) else {
                continue;
            };
            let tex = texture(device, img.w, img.h, "tether image");
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(img.w * 4),
                    rows_per_image: Some(img.h),
                },
                wgpu::Extent3d {
                    width: img.w,
                    height: img.h,
                    depth_or_array_layers: 1,
                },
            );
            let bind = Gpu::bind(device, &gpu.layout, &gpu.uniform, &tex, &gpu.sampler);
            gpu.images.insert(img.id, (img.version, bind));
        }
        if f.instances.len() > gpu.cap {
            gpu.cap = f.instances.len().next_power_of_two();
            gpu.instances = Gpu::instance_buffer(device, gpu.cap);
        }
        if !f.instances.is_empty() {
            queue.write_buffer(&gpu.instances, 0, bytemuck::cast_slice(&f.instances));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        res: &CallbackResources,
    ) {
        let Some(gpu) = res.get::<Gpu>() else { return };
        if self.0.instances.is_empty() {
            return;
        }
        pass.set_pipeline(&gpu.pipeline);
        pass.set_vertex_buffer(0, gpu.instances.slice(..));
        for b in &self.0.batches {
            let bind = match b.image {
                None => &gpu.atlas_bind,
                Some(id) => match gpu.images.get(&id) {
                    Some((_, bg)) => bg,
                    None => continue,
                },
            };
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..4, b.start..b.end);
        }
    }
}

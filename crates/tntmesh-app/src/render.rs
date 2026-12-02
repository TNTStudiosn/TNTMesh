use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use bytemuck::{Pod, Zeroable};
use eframe::{
    egui::{self, Color32, Pos2, Rect, Stroke, Vec2},
    egui_wgpu,
};
use glam::{DMat4, DVec3, DVec4};
use tntmesh_core::printer::{BedShape, BuildVolume};
use tntmesh_core::{Bounds, Mesh, Object, Plane, Transform};
use wgpu::util::DeviceExt as _;

pub struct Camera {
    target: DVec3,
    radius: f64,
    yaw: f64,
    pitch: f64,
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub id: u64,
    pub point: DVec3,
    pub normal: DVec3,
    pub right: DVec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: DVec3::Z * 50.0,
            radius: 100.0,
            yaw: -1.05,
            pitch: 0.52,
        }
    }
}

impl Camera {
    pub fn fit(&mut self, bounds: Bounds) {
        self.target = bounds.center();
        self.radius = (bounds.size().length() * 0.58).max(0.1);
    }

    pub fn set_view(&mut self, yaw: f64, pitch: f64) {
        self.yaw = yaw;
        self.pitch = pitch;
    }

    pub fn orbit(&mut self, delta: Vec2) {
        self.yaw -= f64::from(delta.x) * 0.008;
        self.pitch = (self.pitch + f64::from(delta.y) * 0.008).clamp(-1.55, 1.55);
    }

    pub fn zoom(&mut self, delta: f32) {
        self.radius = (self.radius * (-f64::from(delta) * 0.003).exp()).clamp(0.05, 2_000_000.0);
    }

    pub fn pan(&mut self, rect: Rect, delta: Vec2) {
        self.target +=
            self.world_at(rect, rect.center()) - self.world_at(rect, rect.center() + delta);
    }

    fn eye_direction(&self) -> DVec3 {
        DVec3::new(
            self.pitch.cos() * self.yaw.cos(),
            self.pitch.cos() * self.yaw.sin(),
            self.pitch.sin(),
        )
    }

    fn matrix(&self, rect: Rect) -> DMat4 {
        let aspect = f64::from((rect.width() / rect.height()).max(0.001));
        let h = self.radius * (1.0 / aspect).max(1.0);
        let w = h * aspect;
        let far = (self.radius * 200.0).max(5000.0);
        let view = DMat4::look_at_rh(self.target + self.eye_direction(), self.target, DVec3::Z);
        DMat4::orthographic_rh(-w, w, -h, h, -far, far) * view
    }

    pub fn projector(&self, rect: Rect) -> impl Fn(DVec3) -> Pos2 + use<> {
        let matrix = self.matrix(rect);
        move |point| project(matrix, rect, point)
    }

    pub fn project(&self, rect: Rect, point: DVec3) -> Pos2 {
        project(self.matrix(rect), rect, point)
    }

    fn world_at(&self, rect: Rect, point: Pos2) -> DVec3 {
        let x = f64::from((point.x - rect.left()) / rect.width()) * 2.0 - 1.0;
        let y = 1.0 - f64::from((point.y - rect.top()) / rect.height()) * 2.0;
        let world = self.matrix(rect).inverse() * DVec4::new(x, y, 0.5, 1.0);
        world.truncate()
    }

    pub fn line_plane(&self, rect: Rect, a: Pos2, b: Pos2) -> tntmesh_core::Result<Plane> {
        let a = self.world_at(rect, a);
        let b = self.world_at(rect, b);
        Plane::through((b - a).cross(self.eye_direction()), a)
    }

    pub fn plane_point(&self, rect: Rect, pos: Pos2, plane: Plane, shift: DVec3) -> Option<DVec3> {
        let origin = self.world_at(rect, pos) - shift;
        let direction = self.eye_direction();
        let divisor = plane.normal.dot(direction);
        if divisor.abs() < 1e-4 {
            return None;
        }
        Some(origin + direction * ((plane.offset - plane.normal.dot(origin)) / divisor))
    }

    pub fn pick<'a>(
        &self,
        rect: Rect,
        pos: Pos2,
        objects: impl Iterator<Item = (&'a Object, Transform, DVec3)>,
    ) -> Option<Hit> {
        let direction = self.eye_direction();
        let origin = self.world_at(rect, pos);
        objects
            .filter_map(|(object, transform, shift)| {
                let rotation = transform.rotation();
                let inverse = rotation.inverse();
                let from = inverse * (origin - transform.position - shift) / transform.scale;
                let along = inverse * direction / transform.scale;
                let vertices = object.mesh.vertices();
                let (distance, normal) = object
                    .mesh
                    .triangles()
                    .iter()
                    .filter_map(|face| {
                        let [a, b, c] = face.map(|index| vertices[index as usize]);
                        let distance = ray_triangle(from, along, a, b, c)?;
                        Some((distance, (b - a).cross(c - a)))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0))?;
                let normal = (rotation * (normal / transform.scale)).normalize_or_zero();
                Some((
                    distance,
                    Hit {
                        id: object.id,
                        point: origin + direction * distance - shift,
                        normal,
                        right: DVec3::Z.cross(direction).normalize_or_zero(),
                    },
                ))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|value| value.1)
    }
}

fn ray_triangle(origin: DVec3, ray: DVec3, a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
    let ab = b - a;
    let ac = c - a;
    let cross = ray.cross(ac);
    let determinant = ab.dot(cross);
    if determinant.abs() <= ab.length() * ac.length() * ray.length() * 1e-12 {
        return None;
    }
    let inverse = determinant.recip();
    let from = origin - a;
    let u = from.dot(cross) * inverse;
    let q = from.cross(ab);
    let v = ray.dot(q) * inverse;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then_some(ac.dot(q) * inverse)
}

fn project(matrix: DMat4, rect: Rect, point: DVec3) -> Pos2 {
    let clip = matrix.transform_point3(point);
    rect.center() + Vec2::new(clip.x as f32, -clip.y as f32) * rect.size() * 0.5
}

pub fn draw_bed(
    painter: &egui::Painter,
    rect: Rect,
    camera: &Camera,
    volume: BuildVolume<'_>,
    show_cage: bool,
    light: bool,
) {
    let matrix = camera.matrix(rect);
    let size = volume.size;
    let half = size * 0.5;
    let (minor, major, fill) = if light {
        (
            Color32::from_rgb(193, 193, 194),
            Color32::from_rgb(136, 136, 143),
            Color32::from_rgb(225, 223, 222),
        )
    } else {
        (
            Color32::from_rgb(57, 56, 60),
            Color32::from_rgb(106, 103, 109),
            Color32::from_rgb(37, 35, 39),
        )
    };
    let outline = |half: DVec3, z: f64| match volume.shape {
        BedShape::Rectangle => vec![
            DVec3::new(-half.x, -half.y, z),
            DVec3::new(half.x, -half.y, z),
            DVec3::new(half.x, half.y, z),
            DVec3::new(-half.x, half.y, z),
        ],
        BedShape::Circle => (0..48)
            .map(|index| {
                let angle = f64::from(index) * std::f64::consts::TAU / 48.0;
                DVec3::new(half.x * angle.cos(), half.y * angle.sin(), z)
            })
            .collect(),
    };
    let polygon: Vec<_> = outline(half, 0.0)
        .into_iter()
        .map(|point| project(matrix, rect, point))
        .collect();
    painter.add(egui::Shape::convex_polygon(
        polygon,
        fill,
        Stroke::new(1.0_f32, major),
    ));
    let line = |a, b, stroke| {
        painter.line_segment([project(matrix, rect, a), project(matrix, rect, b)], stroke)
    };
    for i in 1..20 {
        let x = size.x * (f64::from(i) / 20.0 - 0.5);
        let y = size.y * (f64::from(i) / 20.0 - 0.5);
        let stroke = Stroke::new(1.0_f32, if i == 10 { major } else { minor });
        let y_extent = match volume.shape {
            BedShape::Rectangle => half.y,
            BedShape::Circle => (half.y * half.y - x * x).max(0.0).sqrt(),
        };
        let x_extent = match volume.shape {
            BedShape::Rectangle => half.x,
            BedShape::Circle => (half.x * half.x - y * y).max(0.0).sqrt(),
        };
        line(
            DVec3::new(x, -y_extent, 0.0),
            DVec3::new(x, y_extent, 0.0),
            stroke,
        );
        line(
            DVec3::new(-x_extent, y, 0.0),
            DVec3::new(x_extent, y, 0.0),
            stroke,
        );
    }
    let usable_color = Color32::from_rgb(56, 164, 174);
    if volume.margin > 0.0 {
        let margin = outline(half - DVec3::splat(volume.margin), 0.0)
            .into_iter()
            .map(|point| project(matrix, rect, point))
            .collect();
        painter.add(egui::Shape::closed_line(
            margin,
            Stroke::new(1.3_f32, usable_color),
        ));
    }
    for region in volume.excluded_regions() {
        let [a, b] = [region.min, region.max.with_z(0.0)];
        let zone = [a, DVec3::new(b.x, a.y, 0.0), b, DVec3::new(a.x, b.y, 0.0)]
            .into_iter()
            .map(|point| project(matrix, rect, point))
            .collect();
        painter.add(egui::Shape::convex_polygon(
            zone,
            Color32::from_rgba_unmultiplied(213, 91, 56, 100),
            Stroke::new(1.4_f32, Color32::from_rgb(229, 116, 75)),
        ));
    }
    if show_cage {
        let top = outline(half, size.z);
        let edges = top
            .iter()
            .map(|&point| project(matrix, rect, point))
            .collect();
        painter.add(egui::Shape::closed_line(edges, Stroke::new(1.0_f32, major)));
        for &point in top.iter().step_by(top.len() / 4) {
            line(point, point.with_z(0.0), Stroke::new(1.0_f32, minor));
        }
        if volume.top_margin > 0.0 {
            let roof = outline(
                half - DVec3::splat(volume.margin),
                size.z - volume.top_margin,
            )
            .into_iter()
            .map(|point| project(matrix, rect, point))
            .collect();
            painter.add(egui::Shape::closed_line(
                roof,
                Stroke::new(1.2_f32, usable_color),
            ));
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DrawUniform {
    mvp: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    tint: [f32; 4],
}

struct Draw {
    id: u64,
    mesh: Arc<Mesh>,
    uniform: DrawUniform,
}

struct GpuMesh {
    // Keep the allocation alive while its address identifies the cached geometry.
    _source: Arc<Mesh>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

struct GpuInstance {
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

struct Renderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    meshes: HashMap<usize, GpuMesh>,
    instances: HashMap<u64, GpuInstance>,
}

pub fn init(state: &egui_wgpu::RenderState) {
    let device = &state.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("TNTMesh geometry"),
        source: wgpu::ShaderSource::Wgsl(include_str!("viewport.wgsl").into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("TNTMesh viewport"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: state.target_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    state.renderer.write().callback_resources.insert(Renderer {
        pipeline,
        layout,
        meshes: HashMap::new(),
        instances: HashMap::new(),
    });
}

pub fn paint_models<'a>(
    painter: &egui::Painter,
    rect: Rect,
    camera: &Camera,
    objects: impl Iterator<Item = (&'a Object, Transform, DVec3)>,
    selected: Option<u64>,
    color_for: impl Fn(&Object) -> Option<[u8; 3]>,
) {
    let view = camera.matrix(rect);
    let draws = objects
        .map(|(object, transform, shift)| {
            let model = DMat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation(),
                transform.position + shift,
            );
            let tint = if selected == Some(object.id) {
                [0.96, 0.60, 0.36, 1.0]
            } else if let Some([r, g, b]) = color_for(object) {
                let to_float = |channel| f32::from(channel) / 255.0;
                [to_float(r), to_float(g), to_float(b), 1.0]
            } else if object.id % 2 == 0 {
                [0.57, 0.69, 0.73, 1.0]
            } else {
                [0.73, 0.72, 0.70, 1.0]
            };
            Draw {
                id: object.id,
                mesh: Arc::clone(&object.mesh),
                uniform: DrawUniform {
                    mvp: (view * model).as_mat4().to_cols_array_2d(),
                    model: model.as_mat4().to_cols_array_2d(),
                    tint,
                },
            }
        })
        .collect();
    painter.add(egui_wgpu::Callback::new_paint_callback(
        rect,
        RenderModels(draws),
    ));
}

struct RenderModels(Vec<Draw>);

impl egui_wgpu::CallbackTrait for RenderModels {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(renderer) = resources.get_mut::<Renderer>() else {
            return Vec::new();
        };
        let meshes: HashSet<_> = self
            .0
            .iter()
            .map(|draw| Arc::as_ptr(&draw.mesh) as usize)
            .collect();
        let instances: HashSet<_> = self.0.iter().map(|draw| draw.id).collect();
        renderer.meshes.retain(|key, _| meshes.contains(key));
        renderer.instances.retain(|id, _| instances.contains(id));
        let make_buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents,
                usage,
            })
        };
        for draw in &self.0 {
            let key = Arc::as_ptr(&draw.mesh) as usize;
            renderer.meshes.entry(key).or_insert_with(|| {
                let positions: Vec<_> = draw
                    .mesh
                    .vertices()
                    .iter()
                    .map(|vertex| vertex.as_vec3().to_array())
                    .collect();
                let vertices =
                    make_buffer(bytemuck::cast_slice(&positions), wgpu::BufferUsages::VERTEX);
                let indices = make_buffer(
                    bytemuck::cast_slice(draw.mesh.triangles()),
                    wgpu::BufferUsages::INDEX,
                );
                GpuMesh {
                    _source: Arc::clone(&draw.mesh),
                    vertices,
                    indices,
                    index_count: draw.mesh.triangles().len() as u32 * 3,
                }
            });
            let instance = renderer.instances.entry(draw.id).or_insert_with(|| {
                let uniform = make_buffer(
                    bytemuck::bytes_of(&draw.uniform),
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                );
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &renderer.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    }],
                });
                GpuInstance { uniform, bind }
            });
            queue.write_buffer(&instance.uniform, 0, bytemuck::bytes_of(&draw.uniform));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(renderer) = resources.get::<Renderer>() else {
            return;
        };
        pass.set_pipeline(&renderer.pipeline);
        for draw in &self.0 {
            let Some(mesh) = renderer.meshes.get(&(Arc::as_ptr(&draw.mesh) as usize)) else {
                continue;
            };
            let Some(instance) = renderer.instances.get(&draw.id) else {
                continue;
            };
            pass.set_bind_group(0, &instance.bind, &[]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }
}

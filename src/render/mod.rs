//! 3D renderer on raw miniquad: static geometry lives in immutable GPU
//! buffers uploaded once at load, so a frame costs a few dozen draw calls and
//! a handful of uniform updates — very light on integrated GPUs like the M1.

pub mod car_model;
pub mod mesh;
pub mod world;

use macroquad::math::{Mat4, Vec3, Vec4};
use macroquad::miniquad::{
    Bindings, BlendFactor, BlendState, BlendValue, BufferLayout, BufferSource, BufferType,
    BufferUsage, Comparison, Equation, PassAction, Pipeline, PipelineParams, RenderingBackend,
    ShaderMeta, ShaderSource, UniformBlockLayout, UniformDesc, UniformType, UniformsSource,
    VertexAttribute, VertexFormat,
};
use mesh::MeshBuilder;

pub struct GpuMesh {
    bindings: Bindings,
    index_count: i32,
    pub centre: Vec3,
    pub radius: f32,
}

impl GpuMesh {
    pub fn upload(ctx: &mut dyn RenderingBackend, m: &MeshBuilder) -> GpuMesh {
        let vb = ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&m.vertices),
        );
        let ib = ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&m.indices),
        );
        let (centre, radius) = m.bounds();
        GpuMesh {
            bindings: Bindings {
                vertex_buffers: vec![vb],
                index_buffer: ib,
                images: vec![],
            },
            index_count: m.indices.len() as i32,
            centre,
            radius,
        }
    }
}

#[repr(C)]
struct Uniforms {
    view_proj: Mat4,
    model: Mat4,
    cam_pos: Vec4,
    sun_dir: Vec4,
    fog_color: Vec4,
    tint: Vec4,
    params: Vec4,
}

/// Per-frame scene settings.
#[derive(Clone, Copy)]
pub struct FrameParams {
    pub view_proj: Mat4,
    pub cam_pos: Vec3,
    pub cam_forward: Vec3,
    pub tan_half_fov: f32,
    pub aspect: f32,
    pub far: f32,
    pub time: f32,
}

pub const SUN_DIR: Vec3 = Vec3::new(-0.45, 0.75, 0.35);
pub const FOG_COLOR: Vec3 = Vec3::new(0.74, 0.83, 0.92);
const FOG_DENSITY: f32 = 1.0 / 1900.0;

pub struct Renderer {
    opaque: Pipeline,
    blended: Pipeline,
    frame: Option<FrameParams>,
    pub draw_calls: u32,
}

impl Renderer {
    pub fn new(ctx: &mut dyn RenderingBackend) -> Result<Renderer, String> {
        let shader = ctx
            .new_shader(
                ShaderSource::Glsl {
                    vertex: shader::VERTEX,
                    fragment: shader::FRAGMENT,
                },
                shader::meta(),
            )
            .map_err(|e| format!("shader compilation failed: {e:?}"))?;
        let layout = [BufferLayout::default()];
        let attrs = [
            VertexAttribute::new("in_pos", VertexFormat::Float3),
            VertexAttribute::new("in_normal", VertexFormat::Float3),
            VertexAttribute::new("in_color", VertexFormat::Byte4),
        ];
        let opaque = ctx.new_pipeline(
            &layout,
            &attrs,
            shader,
            PipelineParams {
                depth_test: Comparison::LessOrEqual,
                depth_write: true,
                ..Default::default()
            },
        );
        let blended = ctx.new_pipeline(
            &layout,
            &attrs,
            shader,
            PipelineParams {
                depth_test: Comparison::LessOrEqual,
                depth_write: false,
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha),
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                ..Default::default()
            },
        );
        Ok(Renderer {
            opaque,
            blended,
            frame: None,
            draw_calls: 0,
        })
    }

    pub fn begin(&mut self, ctx: &mut dyn RenderingBackend, frame: FrameParams) {
        let fog = FOG_COLOR;
        ctx.begin_default_pass(PassAction::Clear {
            color: Some((fog.x, fog.y, fog.z, 1.0)),
            depth: Some(1.0),
            stencil: None,
        });
        ctx.apply_pipeline(&self.opaque);
        self.frame = Some(frame);
        self.draw_calls = 0;
    }

    pub fn set_blended(&mut self, ctx: &mut dyn RenderingBackend, blended: bool) {
        ctx.apply_pipeline(if blended { &self.blended } else { &self.opaque });
    }

    /// Cheap sphere-vs-view-cone test plus a distance cut-off.
    pub fn visible(&self, centre: Vec3, radius: f32) -> bool {
        let Some(f) = &self.frame else { return true };
        let d = centre - f.cam_pos;
        let along = d.dot(f.cam_forward);
        if along < -radius || along - radius > f.far {
            return false;
        }
        // Distance from the view axis vs. the widest half-extent of the view.
        let half = f.tan_half_fov * f.aspect.max(1.0) * along.max(0.0);
        let off_axis = (d - f.cam_forward * along).length();
        off_axis - radius < half * 1.15 + 2.0
    }

    pub fn draw(
        &mut self,
        ctx: &mut dyn RenderingBackend,
        mesh: &GpuMesh,
        model: Mat4,
        tint: Vec4,
    ) {
        let Some(f) = self.frame else { return };
        let u = Uniforms {
            view_proj: f.view_proj,
            model,
            cam_pos: f.cam_pos.extend(1.0),
            sun_dir: SUN_DIR.normalize().extend(0.0),
            fog_color: FOG_COLOR.extend(1.0),
            tint,
            params: Vec4::new(FOG_DENSITY, f.time, 0.0, 0.0),
        };
        ctx.apply_bindings(&mesh.bindings);
        ctx.apply_uniforms(UniformsSource::table(&u));
        ctx.draw(0, mesh.index_count, 1);
        self.draw_calls += 1;
    }

    /// Draw a static (identity-transform) mesh if it is in view.
    pub fn draw_static(&mut self, ctx: &mut dyn RenderingBackend, mesh: &GpuMesh) {
        if self.visible(mesh.centre, mesh.radius) {
            self.draw(ctx, mesh, Mat4::IDENTITY, Vec4::ZERO);
        }
    }

    pub fn end(&mut self, ctx: &mut dyn RenderingBackend) {
        ctx.end_render_pass();
        self.frame = None;
    }
}

mod shader {
    use super::*;

    pub const VERTEX: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec3 in_normal;
attribute vec4 in_color;

uniform mat4 view_proj;
uniform mat4 model;
uniform vec4 cam_pos;
uniform vec4 sun_dir;
uniform vec4 fog_color;
uniform vec4 tint;
uniform vec4 params;

varying highp vec3 v_world;
varying highp vec3 v_normal;
varying highp vec3 v_color;
varying highp float v_mat;

void main() {
    vec4 world = model * vec4(in_pos, 1.0);
    v_world = world.xyz;
    float mat_id = floor(in_color.a + 0.5);
    if (mat_id > 4.5 && mat_id < 5.5) {
        // Shadow decal: keep the local footprint coordinates in the normal.
        v_normal = in_normal;
    } else {
        v_normal = (model * vec4(in_normal, 0.0)).xyz;
    }
    v_color = tint.a > 0.0 ? tint.rgb : in_color.rgb / 255.0;
    v_mat = tint.a > 1.5 ? 3.0 : mat_id;
    gl_Position = view_proj * world;
}
"#;

    pub const FRAGMENT: &str = r#"#version 100
// highp throughout: Apple GPUs and Mesa honour mediump as half floats,
// which overflows the procedural noise below.
precision highp float;

varying highp vec3 v_world;
varying highp vec3 v_normal;
varying highp vec3 v_color;
varying highp float v_mat;

uniform highp vec4 cam_pos;
uniform highp vec4 sun_dir;
uniform highp vec4 fog_color;
uniform highp vec4 params;

float hash(vec2 p) {
    // Keep the argument small so sin() stays accurate at any precision.
    p = mod(p, 251.0);
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

vec3 sky(vec3 dir) {
    float h = clamp(dir.y, 0.0, 1.0);
    vec3 zenith = vec3(0.28, 0.50, 0.86);
    vec3 col = mix(fog_color.rgb, zenith, pow(h, 0.55));
    float sun = max(dot(dir, normalize(sun_dir.xyz)), 0.0);
    col += vec3(1.0, 0.92, 0.75) * (pow(sun, 600.0) * 4.0 + pow(sun, 12.0) * 0.18);
    return col;
}

void main() {
    highp vec3 to_cam = cam_pos.xyz - v_world;
    float dist = length(to_cam);
    vec3 view = to_cam / max(dist, 0.001);

    if (v_mat > 5.5 && v_mat < 6.5) {
        gl_FragColor = vec4(sky(-view), 1.0);
        return;
    }
    if (v_mat > 4.5 && v_mat < 5.5) {
        float r = length(v_normal.xz);
        float a = 0.5 * (1.0 - smoothstep(0.45, 1.0, r));
        gl_FragColor = vec4(0.0, 0.0, 0.0, a);
        return;
    }

    vec3 base = v_color;
    vec3 n = normalize(v_normal);
    float detail_fade = clamp(1.0 - dist / 140.0, 0.0, 1.0);

    if (v_mat > 0.5 && v_mat < 1.5) {
        // Grass: mown stripes and blotches.
        float stripe = mod(floor((v_world.x + v_world.z * 0.35) / 9.0), 2.0);
        float blotch = hash(floor(v_world.xz / 7.0));
        float far_fade = clamp(1.0 - dist / 700.0, 0.0, 1.0);
        base *= 0.94 + (0.10 * stripe - 0.05 + 0.08 * (blotch - 0.5)) * far_fade;
        base *= 1.0 + (hash(floor(v_world.xz * 3.0)) - 0.5) * 0.10 * detail_fade;
    } else if (v_mat > 1.5 && v_mat < 2.5) {
        // Asphalt grain.
        float g = hash(floor(v_world.xz * 14.0));
        float patch = hash(floor(v_world.xz * 0.5));
        base *= 1.0 + (g - 0.5) * 0.09 * detail_fade + (patch - 0.5) * 0.05;
    } else if (v_mat > 3.5 && v_mat < 4.5) {
        float g = hash(floor(v_world.xz * 4.0));
        base *= 1.0 + (g - 0.5) * 0.35 * detail_fade;
    } else if (v_mat > 7.5 && v_mat < 8.5) {
        // Water: rippled normal, sky reflection and sun glint.
        float t = params.y;
        vec2 p = v_world.xz;
        n = normalize(vec3(
            sin(p.x * 0.35 + t * 1.3) * 0.05 + sin(p.y * 0.9 + t * 2.1) * 0.025,
            1.0,
            cos(p.y * 0.4 - t * 1.1) * 0.05 + cos(p.x * 0.8 - t * 1.7) * 0.025));
        vec3 refl = reflect(-view, n);
        float fres = 0.25 + 0.75 * pow(1.0 - max(dot(n, view), 0.0), 3.0);
        vec3 col = mix(base, sky(refl), fres);
        col += vec3(1.0, 0.95, 0.8) * pow(max(dot(refl, normalize(sun_dir.xyz)), 0.0), 120.0) * 1.5;
        float fog = 1.0 - exp(-pow(dist * params.x, 2.0));
        gl_FragColor = vec4(mix(col, fog_color.rgb, fog), 1.0);
        return;
    }

    vec3 col;
    if (v_mat > 2.5 && v_mat < 3.5) {
        col = base;
    } else {
        vec3 l = normalize(sun_dir.xyz);
        float diff = max(dot(n, l), 0.0);
        float hemi = 0.5 + 0.5 * n.y;
        vec3 ambient = mix(vec3(0.30, 0.28, 0.25), vec3(0.50, 0.58, 0.70), hemi);
        col = base * (ambient + vec3(1.0, 0.96, 0.88) * diff * 0.85);
        if (v_mat > 8.5) {
            // Glossy paint: a tight sun highlight plus a sky sheen.
            vec3 h = normalize(l + view);
            col += vec3(1.0, 0.97, 0.9) * pow(max(dot(n, h), 0.0), 48.0) * 0.6;
            col += sky(reflect(-view, n)) * 0.08;
        }
    }

    float density = params.x;
    if (v_mat > 6.5 && v_mat < 7.5) {
        density *= 0.55;
    }
    float fog = 1.0 - exp(-pow(dist * density, 2.0));
    gl_FragColor = vec4(mix(col, fog_color.rgb, fog), 1.0);
}
"#;

    pub fn meta() -> ShaderMeta {
        ShaderMeta {
            images: vec![],
            uniforms: UniformBlockLayout {
                uniforms: vec![
                    UniformDesc::new("view_proj", UniformType::Mat4),
                    UniformDesc::new("model", UniformType::Mat4),
                    UniformDesc::new("cam_pos", UniformType::Float4),
                    UniformDesc::new("sun_dir", UniformType::Float4),
                    UniformDesc::new("fog_color", UniformType::Float4),
                    UniformDesc::new("tint", UniformType::Float4),
                    UniformDesc::new("params", UniformType::Float4),
                ],
            },
        }
    }
}

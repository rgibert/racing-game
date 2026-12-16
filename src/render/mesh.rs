//! CPU-side mesh building: flat-shaded low-poly primitives with per-vertex
//! colour. The colour's alpha channel carries a material id that the shader
//! uses for procedural detail (grass stripes, asphalt grain, water, ...).

use macroquad::math::{Mat4, Vec3, vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [u8; 4],
}

/// Material ids (stored in the vertex colour alpha).
pub mod mat {
    pub const PLAIN: u8 = 0;
    pub const GRASS: u8 = 1;
    pub const ASPHALT: u8 = 2;
    /// Unlit (also forced via a tint with alpha > 1.5).
    #[allow(dead_code)]
    pub const EMISSIVE: u8 = 3;
    pub const GRAVEL: u8 = 4;
    pub const SHADOW: u8 = 5;
    pub const SKY: u8 = 6;
    pub const DISTANT: u8 = 7;
    pub const WATER: u8 = 8;
    pub const GLOSS: u8 = 9;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn with(self, material: u8) -> [u8; 4] {
        [self.0, self.1, self.2, material]
    }

    pub fn scale(self, f: f32) -> Rgb {
        let s = |c: u8| (c as f32 * f).clamp(0.0, 255.0) as u8;
        Rgb(s(self.0), s(self.1), s(self.2))
    }

    pub fn lerp(self, o: Rgb, t: f32) -> Rgb {
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).clamp(0.0, 255.0) as u8;
        Rgb(l(self.0, o.0), l(self.1, o.1), l(self.2, o.2))
    }
}

#[derive(Default, Clone)]
pub struct MeshBuilder {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
}

/// Largest vertex count we put in one GPU buffer (u16 indices).
pub const MAX_VERTICES: usize = 60_000;

impl MeshBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn vertex(&mut self, p: Vec3, n: Vec3, c: [u8; 4]) -> u16 {
        let i = self.vertices.len();
        debug_assert!(i < u16::MAX as usize);
        self.vertices.push(Vertex {
            pos: p.to_array(),
            normal: n.to_array(),
            color: c,
        });
        i as u16
    }

    pub fn tri(&mut self, a: u16, b: u16, c: u16) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    /// Quad with an explicit normal; corners in order around the edge.
    pub fn quad_n(&mut self, p: [Vec3; 4], n: Vec3, c: [u8; 4]) {
        let a = self.vertex(p[0], n, c);
        let b = self.vertex(p[1], n, c);
        let cc = self.vertex(p[2], n, c);
        let d = self.vertex(p[3], n, c);
        self.tri(a, b, cc);
        self.tri(a, cc, d);
    }

    /// Quad with per-corner colours (for gradients), explicit normal.
    pub fn quad_colors(&mut self, p: [Vec3; 4], n: Vec3, c: [[u8; 4]; 4]) {
        let a = self.vertex(p[0], n, c[0]);
        let b = self.vertex(p[1], n, c[1]);
        let cc = self.vertex(p[2], n, c[2]);
        let d = self.vertex(p[3], n, c[3]);
        self.tri(a, b, cc);
        self.tri(a, cc, d);
    }

    /// Quad whose flat normal is chosen to face away from `inside`.
    pub fn quad_out(&mut self, p: [Vec3; 4], inside: Vec3, c: [u8; 4]) {
        let mut n = (p[1] - p[0]).cross(p[3] - p[0]);
        if n.length_squared() < 1e-12 {
            n = (p[2] - p[1]).cross(p[0] - p[1]);
        }
        let mut n = n.normalize_or_zero();
        let centre = (p[0] + p[1] + p[2] + p[3]) * 0.25;
        if n.dot(centre - inside) < 0.0 {
            n = -n;
        }
        self.quad_n(p, n, c);
    }

    /// A hexahedron from 8 corners: bottom face 0..4 then top face 4..8,
    /// both in the same winding.
    pub fn hexa(&mut self, k: [Vec3; 8], c: [u8; 4]) {
        let centre = k.iter().fold(Vec3::ZERO, |a, &b| a + b) / 8.0;
        self.quad_out([k[0], k[1], k[2], k[3]], centre, c);
        self.quad_out([k[4], k[5], k[6], k[7]], centre, c);
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.quad_out([k[i], k[j], k[j + 4], k[i + 4]], centre, c);
        }
    }

    pub fn cuboid(&mut self, min: Vec3, max: Vec3, c: [u8; 4]) {
        self.hexa(
            [
                vec3(min.x, min.y, min.z),
                vec3(max.x, min.y, min.z),
                vec3(max.x, min.y, max.z),
                vec3(min.x, min.y, max.z),
                vec3(min.x, max.y, min.z),
                vec3(max.x, max.y, min.z),
                vec3(max.x, max.y, max.z),
                vec3(min.x, max.y, max.z),
            ],
            c,
        );
    }

    /// A box tapering along x: at each end a (half-width, bottom, top) profile,
    /// centred on `zc`. The workhorse of the car bodywork.
    pub fn taper(
        &mut self,
        x0: f32,
        p0: (f32, f32, f32),
        x1: f32,
        p1: (f32, f32, f32),
        zc: f32,
        c: [u8; 4],
    ) {
        let (w0, b0, t0) = p0;
        let (w1, b1, t1) = p1;
        self.hexa(
            [
                vec3(x0, b0, zc - w0),
                vec3(x1, b1, zc - w1),
                vec3(x1, b1, zc + w1),
                vec3(x0, b0, zc + w0),
                vec3(x0, t0, zc - w0),
                vec3(x1, t1, zc - w1),
                vec3(x1, t1, zc + w1),
                vec3(x0, t0, zc + w0),
            ],
            c,
        );
    }

    /// A thin square rod between two points.
    pub fn rod(&mut self, a: Vec3, b: Vec3, thickness: f32, c: [u8; 4]) {
        let d = (b - a).normalize_or_zero();
        let helper = if d.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let u = d.cross(helper).normalize() * thickness * 0.5;
        let v = d.cross(u).normalize() * thickness * 0.5;
        self.hexa(
            [
                a - u - v,
                a + u - v,
                a + u + v,
                a - u + v,
                b - u - v,
                b + u - v,
                b + u + v,
                b - u + v,
            ],
            c,
        );
    }

    /// Closed cylinder around `axis` (unit), with flat caps.
    #[allow(clippy::too_many_arguments)]
    pub fn cylinder(
        &mut self,
        centre: Vec3,
        axis: Vec3,
        radius: f32,
        half_len: f32,
        segments: usize,
        side: [u8; 4],
        cap: [u8; 4],
    ) {
        let helper = if axis.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let u = axis.cross(helper).normalize();
        let v = axis.cross(u).normalize();
        let ring = |i: usize| {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            u * a.cos() + v * a.sin()
        };
        for i in 0..segments {
            let (r0, r1) = (ring(i), ring(i + 1));
            let n = (r0 + r1).normalize();
            let p = [
                centre + r0 * radius - axis * half_len,
                centre + r1 * radius - axis * half_len,
                centre + r1 * radius + axis * half_len,
                centre + r0 * radius + axis * half_len,
            ];
            self.quad_n(p, n, side);
            for s in [-1.0f32, 1.0] {
                let c0 = self.vertex(centre + axis * half_len * s, axis * s, cap);
                let c1 = self.vertex(centre + axis * half_len * s + r0 * radius, axis * s, cap);
                let c2 = self.vertex(centre + axis * half_len * s + r1 * radius, axis * s, cap);
                self.tri(c0, c1, c2);
            }
        }
    }

    /// Upright cone (base on `base`, apex above), smooth-ish side normals.
    pub fn cone(&mut self, base: Vec3, radius: f32, height: f32, segments: usize, c: [u8; 4]) {
        let apex = base + Vec3::Y * height;
        let slope = radius / height;
        for i in 0..segments {
            let a0 = i as f32 / segments as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let d0 = vec3(a0.cos(), 0.0, a0.sin());
            let d1 = vec3(a1.cos(), 0.0, a1.sin());
            let n0 = (d0 + Vec3::Y * slope).normalize();
            let n1 = (d1 + Vec3::Y * slope).normalize();
            let nm = (n0 + n1).normalize();
            let a = self.vertex(base + d0 * radius, n0, c);
            let b = self.vertex(base + d1 * radius, n1, c);
            let t = self.vertex(apex, nm, c);
            self.tri(a, b, t);
        }
    }

    /// Append another mesh, transformed.
    pub fn append(&mut self, other: &MeshBuilder, m: Mat4) {
        let base = self.vertices.len() as u16;
        for v in &other.vertices {
            let p = m.transform_point3(Vec3::from(v.pos));
            let n = m
                .transform_vector3(Vec3::from(v.normal))
                .normalize_or_zero();
            self.vertices.push(Vertex {
                pos: p.to_array(),
                normal: n.to_array(),
                color: v.color,
            });
        }
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    pub fn bounds(&self) -> (Vec3, f32) {
        if self.vertices.is_empty() {
            return (Vec3::ZERO, 0.0);
        }
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for v in &self.vertices {
            let p = Vec3::from(v.pos);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let c = (lo + hi) * 0.5;
        (c, (hi - lo).length() * 0.5)
    }
}

/// Collects primitives into spatial buckets so the world can be frustum
/// culled per chunk, splitting buckets that grow past the u16 index limit.
pub struct ChunkedBuilder {
    cell: f32,
    buckets: std::collections::HashMap<(i32, i32), Vec<MeshBuilder>>,
}

impl ChunkedBuilder {
    pub fn new(cell: f32) -> Self {
        ChunkedBuilder {
            cell,
            buckets: Default::default(),
        }
    }

    /// Add a self-contained primitive; it goes in the bucket of its centre.
    pub fn add(&mut self, prim: &MeshBuilder) {
        if prim.is_empty() {
            return;
        }
        let (c, _) = prim.bounds();
        let key = (
            (c.x / self.cell).floor() as i32,
            (c.z / self.cell).floor() as i32,
        );
        let list = self.buckets.entry(key).or_default();
        if list
            .last()
            .is_none_or(|m| m.vertices.len() + prim.vertices.len() > MAX_VERTICES)
        {
            list.push(MeshBuilder::new());
        }
        list.last_mut().unwrap().append(prim, Mat4::IDENTITY);
    }

    pub fn finish(self) -> Vec<MeshBuilder> {
        self.buckets
            .into_values()
            .flatten()
            .filter(|m| !m.is_empty())
            .collect()
    }
}

//! Builds the static circuit scenery from the track data: ground, asphalt,
//! curbs, run-off, barriers, start gantry, grandstands, trees, a lake and a
//! ring of distant hills. Everything is baked into spatial chunks.

use super::mesh::{ChunkedBuilder, MeshBuilder, Rgb, mat};
use crate::track::{CURB_WIDTH, ROAD_HALF_WIDTH, Track};
use macroquad::math::{Mat4, Vec2, Vec3, vec2, vec3};

// Layer heights (kept well apart to avoid z-fighting at distance).
const Y_GRAVEL: f32 = 0.03;
const Y_ROAD: f32 = 0.06;
const Y_PAINT: f32 = 0.085;
const Y_CURB: f32 = 0.08;

pub struct WorldMeshes {
    pub chunks: Vec<MeshBuilder>,
    pub sky: MeshBuilder,
    /// Centre of each of the five start lights (world space).
    pub start_lights: Vec<Vec3>,
    pub light: MeshBuilder,
}

/// Tiny deterministic RNG so the scenery is the same every run.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u32(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }

    pub fn f32(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }

    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f32()
    }
}

fn v3(p: Vec2, y: f32) -> Vec3 {
    vec3(p.x, y, p.y)
}

/// Lateral grid position of the k-th starting slot and its distance before
/// the line.
pub fn grid_slot(k: usize) -> (f32, f32) {
    let lateral = if k.is_multiple_of(2) { -3.0 } else { 3.0 };
    let back = 12.0 + k as f32 * 8.0;
    (lateral, back)
}

fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn build(track: &Track) -> WorldMeshes {
    let mut world = ChunkedBuilder::new(220.0);
    let n = track.len();
    let samples = &track.samples;

    let (lo, hi) = samples.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), s| (lo.min(s.pos), hi.max(s.pos)),
    );
    let centre = (lo + hi) * 0.5;

    // --- Ground: a big grass plane in tiles (so it culls per chunk).
    let grass = Rgb(72, 128, 52).with(mat::GRASS);
    let extent = 2600.0;
    let tile = 220.0;
    let tiles = (2.0 * extent / tile) as i32;
    for ix in 0..tiles {
        for iz in 0..tiles {
            let x0 = centre.x - extent + ix as f32 * tile;
            let z0 = centre.y - extent + iz as f32 * tile;
            let mut q = MeshBuilder::new();
            q.quad_n(
                [
                    vec3(x0, 0.0, z0),
                    vec3(x0 + tile, 0.0, z0),
                    vec3(x0 + tile, 0.0, z0 + tile),
                    vec3(x0, 0.0, z0 + tile),
                ],
                Vec3::Y,
                grass,
            );
            world.add(&q);
        }
    }

    // Smoothed curvature decides where curbs and gravel go.
    let curv: Vec<f32> = (0..n)
        .map(|i| {
            (0..=10)
                .map(|k| samples[(i + n + k - 5) % n].curvature)
                .sum::<f32>()
                / 11.0
        })
        .collect();

    // --- Road, paint, curbs, gravel, barriers: one primitive per segment.
    let lanes = 6;
    let asphalt = Rgb(62, 63, 68);
    let rubber = Rgb(40, 40, 44);
    for i in 0..n {
        let a = &samples[i];
        let b = &samples[(i + 1) % n];
        let mut seg = MeshBuilder::new();
        let at = |s: &crate::track::TrackSample, lat: f32, y: f32| v3(s.pos + s.right * lat, y);

        // Asphalt in lateral strips, darker where the racing line runs.
        for l in 0..lanes {
            let l0 = -ROAD_HALF_WIDTH + 2.0 * ROAD_HALF_WIDTH * l as f32 / lanes as f32;
            let l1 = -ROAD_HALF_WIDTH + 2.0 * ROAD_HALF_WIDTH * (l + 1) as f32 / lanes as f32;
            let shade = |s_idx: usize, lat: f32| {
                let d = (lat - track.line_offset[s_idx]).abs();
                asphalt
                    .lerp(rubber, (1.0 - d / 2.5).clamp(0.0, 1.0) * 0.8)
                    .with(mat::ASPHALT)
            };
            let j = (i + 1) % n;
            seg.quad_colors(
                [
                    at(a, l0, Y_ROAD),
                    at(b, l0, Y_ROAD),
                    at(b, l1, Y_ROAD),
                    at(a, l1, Y_ROAD),
                ],
                Vec3::Y,
                [shade(i, l0), shade(j, l0), shade(j, l1), shade(i, l1)],
            );
        }
        // White edge lines.
        let white = Rgb(235, 235, 235).with(mat::PLAIN);
        for side in [-1.0f32, 1.0] {
            let l0 = side * (ROAD_HALF_WIDTH - 0.55);
            let l1 = side * (ROAD_HALF_WIDTH - 0.25);
            seg.quad_n(
                [
                    at(a, l0, Y_PAINT),
                    at(b, l0, Y_PAINT),
                    at(b, l1, Y_PAINT),
                    at(a, l1, Y_PAINT),
                ],
                Vec3::Y,
                white,
            );
        }
        // Curbs: red/white blocks through corners, a plain strip elsewhere.
        let in_corner = curv[i].abs() > 1.0 / 260.0;
        for side in [-1.0f32, 1.0] {
            let col = if in_corner {
                if (i / 2) % 2 == 0 {
                    Rgb(200, 30, 30)
                } else {
                    Rgb(240, 240, 240)
                }
            } else {
                Rgb(96, 110, 84)
            }
            .with(mat::PLAIN);
            let l0 = side * ROAD_HALF_WIDTH;
            let lm = side * (ROAD_HALF_WIDTH + CURB_WIDTH * 0.5);
            let l1 = side * (ROAD_HALF_WIDTH + CURB_WIDTH);
            let hump = if in_corner { 0.07 } else { 0.0 };
            let n0 = (Vec3::Y - v3(a.right * side, 0.0) * 0.1).normalize();
            let n1 = (Vec3::Y + v3(a.right * side, 0.0) * 0.1).normalize();
            seg.quad_n(
                [
                    at(a, l0, Y_CURB),
                    at(b, l0, Y_CURB),
                    at(b, lm, Y_CURB + hump),
                    at(a, lm, Y_CURB + hump),
                ],
                n0,
                col,
            );
            seg.quad_n(
                [
                    at(a, lm, Y_CURB + hump),
                    at(b, lm, Y_CURB + hump),
                    at(b, l1, Y_CURB),
                    at(a, l1, Y_CURB),
                ],
                n1,
                col,
            );
        }
        // Gravel traps on the outside of the sharper corners.
        if curv[i].abs() > 1.0 / 140.0 {
            let side = -curv[i].signum(); // outside of the turn
            let wall = |s: &crate::track::TrackSample| {
                if side > 0.0 {
                    s.wall_right
                } else {
                    s.wall_left
                }
            };
            let g0 = side * (ROAD_HALF_WIDTH + CURB_WIDTH + 1.5);
            let gravel = Rgb(196, 178, 140).with(mat::GRAVEL);
            let ga = side * (wall(a) - 1.5);
            let gb = side * (wall(b) - 1.5);
            if ga.abs() > g0.abs() + 1.0 {
                seg.quad_n(
                    [
                        at(a, g0, Y_GRAVEL),
                        at(b, g0, Y_GRAVEL),
                        at(b, gb, Y_GRAVEL),
                        at(a, ga, Y_GRAVEL),
                    ],
                    Vec3::Y,
                    gravel,
                );
            }
        }
        // Barriers: 1.1 m concrete wall with alternating advertising panels.
        for side in [-1.0f32, 1.0] {
            let wa = if side > 0.0 {
                a.wall_right
            } else {
                a.wall_left
            } * side;
            let wb = if side > 0.0 {
                b.wall_right
            } else {
                b.wall_left
            } * side;
            let t = side * 0.5;
            let panel = (i / 7) % 4;
            let face = match panel {
                0 => Rgb(235, 235, 235),
                1 => Rgb(30, 70, 160),
                2 => Rgb(235, 235, 235),
                _ => Rgb(200, 40, 40),
            }
            .with(mat::PLAIN);
            let top = Rgb(150, 150, 150).with(mat::PLAIN);
            let h = 1.1;
            let inward = v3(-a.right * side, 0.0);
            seg.quad_n(
                [at(a, wa, 0.0), at(b, wb, 0.0), at(b, wb, h), at(a, wa, h)],
                inward,
                face,
            );
            seg.quad_n(
                [
                    at(a, wa, h),
                    at(b, wb, h),
                    at(b, wb + t, h),
                    at(a, wa + t, h),
                ],
                Vec3::Y,
                top,
            );
            seg.quad_n(
                [
                    at(a, wa + t, 0.0),
                    at(b, wb + t, 0.0),
                    at(b, wb + t, h),
                    at(a, wa + t, h),
                ],
                -inward,
                top,
            );
            // Catch-fence posts every 20 m.
            if i % 10 == 0 {
                let base = at(a, wa + t * 0.5, h);
                seg.rod(
                    base,
                    base + Vec3::Y * 3.0,
                    0.08,
                    Rgb(110, 110, 115).with(mat::PLAIN),
                );
            }
        }
        world.add(&seg);
    }

    // --- Start / finish line and grid boxes.
    {
        let s0 = &samples[0];
        let mut m = MeshBuilder::new();
        let squares = 14;
        for row in 0..2 {
            for c in 0..squares {
                let l0 = -ROAD_HALF_WIDTH + c as f32 * (2.0 * ROAD_HALF_WIDTH / squares as f32);
                let l1 = l0 + 2.0 * ROAD_HALF_WIDTH / squares as f32;
                let a0 = row as f32 * 0.8 - 0.8;
                let a1 = a0 + 0.8;
                let col = if (c + row) % 2 == 0 {
                    Rgb(20, 20, 20)
                } else {
                    Rgb(240, 240, 240)
                };
                let p = |along: f32, lat: f32| {
                    v3(
                        s0.pos + s0.tangent * along + s0.right * lat,
                        Y_PAINT + 0.005,
                    )
                };
                m.quad_n(
                    [p(a0, l0), p(a1, l0), p(a1, l1), p(a0, l1)],
                    Vec3::Y,
                    col.with(mat::PLAIN),
                );
            }
        }
        for k in 0..8 {
            let (lat, back) = grid_slot(k);
            let (pos, t, r) = track.frame_at(track.length - back);
            let p = |along: f32, side: f32| v3(pos + t * along + r * side, Y_PAINT);
            let w = Rgb(235, 235, 235).with(mat::PLAIN);
            // Front bar of the box.
            m.quad_n(
                [
                    p(2.9, lat - 1.2),
                    p(3.2, lat - 1.2),
                    p(3.2, lat + 1.2),
                    p(2.9, lat + 1.2),
                ],
                Vec3::Y,
                w,
            );
            // Side ticks.
            for side in [-1.2f32, 1.2] {
                m.quad_n(
                    [
                        p(1.6, lat + side - 0.12),
                        p(3.2, lat + side - 0.12),
                        p(3.2, lat + side + 0.12),
                        p(1.6, lat + side + 0.12),
                    ],
                    Vec3::Y,
                    w,
                );
            }
        }
        world.add(&m);
    }

    // --- Start gantry over the line with five light housings.
    let mut start_lights = Vec::new();
    {
        let s0 = &samples[0];
        let mut m = MeshBuilder::new();
        let truss = Rgb(70, 72, 80).with(mat::PLAIN);
        let span = ROAD_HALF_WIDTH + 3.0;
        let x = |lat: f32, y: f32| v3(s0.pos + s0.right * lat + s0.tangent * 1.0, y);
        for side in [-1.0f32, 1.0] {
            m.rod(x(side * span, 0.0), x(side * span, 7.2), 0.5, truss);
        }
        m.rod(x(-span, 6.6), x(span, 6.6), 0.6, truss);
        // Light panel facing the grid (back towards -tangent).
        let panel = Rgb(18, 18, 20).with(mat::PLAIN);
        let c = x(0.0, 6.0);
        let along = v3(s0.tangent, 0.0);
        let across = v3(s0.right, 0.0);
        let corner = |a: f32, l: f32, y: f32| c + along * a + across * l + Vec3::Y * y;
        m.hexa(
            [
                corner(-0.25, -2.6, -0.6),
                corner(0.25, -2.6, -0.6),
                corner(0.25, 2.6, -0.6),
                corner(-0.25, 2.6, -0.6),
                corner(-0.25, -2.6, 0.5),
                corner(0.25, -2.6, 0.5),
                corner(0.25, 2.6, 0.5),
                corner(-0.25, 2.6, 0.5),
            ],
            panel,
        );
        for k in 0..5 {
            let lat = (k as f32 - 2.0) * 1.0;
            start_lights.push(c + along * -0.3 + across * lat);
        }
        world.add(&m);
    }
    let mut light = MeshBuilder::new();
    light.cuboid(
        vec3(-0.1, -0.32, -0.32),
        vec3(0.1, 0.32, 0.32),
        Rgb(255, 255, 255).with(mat::PLAIN),
    );

    // --- Grandstands along the outside of the main straight.
    let mut rng = Rng::new(7);
    let mut stand_zones: Vec<(Vec2, f32)> = Vec::new();
    for (s_start, count) in [(40.0f32, 5usize), (330.0, 3)] {
        for k in 0..count {
            let s = s_start + k as f32 * 52.0;
            let (pos, t, r) = track.frame_at(s);
            let smp = track.sample(track.index_at(s));
            let side = -1.0; // left of the straight = outside of the circuit
            let origin = pos + r * side * (smp.wall_left + 6.0);
            stand_zones.push((origin, 40.0));
            let stand = grandstand(&mut rng);
            // Local frame: x along the track, z away from it, y up.
            let away = r * side;
            let m = Mat4::from_cols(
                v3(t, 0.0).extend(0.0),
                Vec3::Y.extend(0.0),
                v3(away, 0.0).extend(0.0),
                v3(origin, 0.0).extend(1.0),
            );
            let mut placed = MeshBuilder::new();
            placed.append(&stand, m);
            world.add(&placed);
        }
    }
    // Pit / paddock building on the inside of the straight.
    {
        let s = 220.0;
        let (pos, t, r) = track.frame_at(s);
        let smp = track.sample(track.index_at(s));
        let origin = pos + r * (smp.wall_right + 14.0);
        stand_zones.push((origin, 130.0));
        let b = pit_building();
        let m = Mat4::from_cols(
            v3(t, 0.0).extend(0.0),
            Vec3::Y.extend(0.0),
            v3(r, 0.0).extend(0.0),
            v3(origin, 0.0).extend(1.0),
        );
        let mut placed = MeshBuilder::new();
        placed.append(&b, m);
        world.add(&placed);
    }

    // --- Lake in the biggest open patch of the infield.
    let outline = track.outline(4);
    let wall_max = samples
        .iter()
        .map(|s| s.wall_left.max(s.wall_right))
        .fold(0.0, f32::max);
    let mut best = (centre, 0.0f32);
    let mut gx = lo.x;
    while gx < hi.x {
        let mut gz = lo.y;
        while gz < hi.y {
            let p = vec2(gx, gz);
            if point_in_polygon(p, &outline) {
                let d = track.distance_to_centreline(p);
                let clear = stand_zones.iter().all(|(c, r)| c.distance(p) > r + 60.0);
                if d > best.1 && clear {
                    best = (p, d);
                }
            }
            gz += 20.0;
        }
        gx += 20.0;
    }
    let mut lake_zone = None;
    if best.1 > wall_max + 40.0 {
        let (c, d) = best;
        let radius = (d - wall_max - 20.0).min(140.0);
        lake_zone = Some((c, radius + 12.0));
        let mut m = MeshBuilder::new();
        let segs = 40;
        let water = Rgb(40, 80, 105).with(mat::WATER);
        let sand = Rgb(170, 160, 120).with(mat::GRAVEL);
        let wobble: Vec<f32> = (0..segs).map(|_| rng.range(0.82, 1.0)).collect();
        let ring = |i: usize, extra: f32| {
            let a = i as f32 / segs as f32 * std::f32::consts::TAU;
            let w = wobble[i % segs];
            let rx = radius * 1.3 * w + extra;
            let rz = radius * 0.85 * w + extra;
            c + vec2(a.cos() * rx, a.sin() * rz)
        };
        let cw = m.vertex(v3(c, 0.05), Vec3::Y, water);
        for i in 0..segs {
            let a = m.vertex(v3(ring(i, 0.0), 0.05), Vec3::Y, water);
            let b = m.vertex(v3(ring(i + 1, 0.0), 0.05), Vec3::Y, water);
            m.tri(cw, a, b);
            m.quad_n(
                [
                    v3(ring(i, 0.0), 0.04),
                    v3(ring(i + 1, 0.0), 0.04),
                    v3(ring(i + 1, 6.0), 0.04),
                    v3(ring(i, 6.0), 0.04),
                ],
                Vec3::Y,
                sand,
            );
        }
        world.add(&m);
    }

    // --- Trees: clustered with a cheap noise, kept clear of everything.
    let mut placed = 0;
    let mut attempts = 0;
    while placed < 900 && attempts < 20000 {
        attempts += 1;
        let p = centre + vec2(rng.range(-1500.0, 1500.0), rng.range(-1300.0, 1300.0));
        let cluster =
            ((p.x * 0.006).sin() + (p.y * 0.0075).cos() + (p.x * 0.013 + p.y * 0.011).sin()) / 3.0;
        if cluster < 0.05 && rng.f32() > 0.12 {
            continue;
        }
        if stand_zones.iter().any(|(c, r)| c.distance(p) < r + 15.0) {
            continue;
        }
        if lake_zone.is_some_and(|(c, r)| {
            let d = p - c;
            (d.x / (r * 1.3)).powi(2) + (d.y / (r * 0.9)).powi(2) < 1.4
        }) {
            continue;
        }
        let d = track.distance_to_centreline(p);
        if d < wall_max + 10.0 {
            continue;
        }
        let mut t = MeshBuilder::new();
        tree(&mut t, p, &mut rng);
        world.add(&t);
        placed += 1;
    }

    // --- Distant hills.
    {
        let mut m = MeshBuilder::new();
        let segs = 72;
        let r0 = 2300.0;
        let heights: Vec<f32> = (0..segs)
            .map(|i| {
                let a = i as f32 / segs as f32 * std::f32::consts::TAU;
                140.0
                    + 110.0 * (a * 3.0).sin().abs()
                    + 80.0 * (a * 7.0 + 1.3).sin()
                    + rng.range(0.0, 60.0)
            })
            .collect();
        for i in 0..segs {
            let a0 = i as f32 / segs as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / segs as f32 * std::f32::consts::TAU;
            let d0 = vec2(a0.cos(), a0.sin());
            let d1 = vec2(a1.cos(), a1.sin());
            let h0 = heights[i];
            let h1 = heights[(i + 1) % segs];
            let base0 = v3(centre + d0 * r0, -2.0);
            let base1 = v3(centre + d1 * r0, -2.0);
            let top0 = v3(centre + d0 * (r0 + 260.0), h0);
            let top1 = v3(centre + d1 * (r0 + 260.0), h1);
            let col = Rgb(70, 100, 72).lerp(Rgb(95, 110, 120), (h0 / 330.0).clamp(0.0, 1.0));
            m.quad_out(
                [base0, base1, top1, top0],
                v3(centre, 400.0),
                col.with(mat::DISTANT),
            );
            let back0 = v3(centre + d0 * (r0 + 600.0), -2.0);
            let back1 = v3(centre + d1 * (r0 + 600.0), -2.0);
            m.quad_out(
                [top0, top1, back1, back0],
                v3(centre, -400.0),
                col.scale(0.85).with(mat::DISTANT),
            );
        }
        // Split into a few pieces so it culls.
        let quarter = m.indices.len() / 4 / 3 * 3;
        for q in 0..4 {
            let mut piece = MeshBuilder::new();
            let lo_i = q * quarter;
            let hi_i = if q == 3 {
                m.indices.len()
            } else {
                (q + 1) * quarter
            };
            for tri in m.indices[lo_i..hi_i].chunks(3) {
                let vs: Vec<u16> = tri
                    .iter()
                    .map(|&i| {
                        let v = m.vertices[i as usize];
                        piece.vertex(Vec3::from(v.pos), Vec3::from(v.normal), v.color)
                    })
                    .collect();
                piece.tri(vs[0], vs[1], vs[2]);
            }
            world.add(&piece);
        }
    }

    // --- Sky dome (drawn around the camera).
    let mut sky = MeshBuilder::new();
    {
        let c = [0, 0, 0, mat::SKY];
        let (rings, segs) = (8, 16);
        let r = 3500.0;
        for j in 0..rings {
            let e0 = -0.15 + (j as f32 / rings as f32) * (std::f32::consts::FRAC_PI_2 + 0.15);
            let e1 = -0.15 + ((j + 1) as f32 / rings as f32) * (std::f32::consts::FRAC_PI_2 + 0.15);
            for i in 0..segs {
                let a0 = i as f32 / segs as f32 * std::f32::consts::TAU;
                let a1 = (i + 1) as f32 / segs as f32 * std::f32::consts::TAU;
                let p = |a: f32, e: f32| vec3(a.cos() * e.cos(), e.sin(), a.sin() * e.cos()) * r;
                sky.quad_n([p(a0, e0), p(a1, e0), p(a1, e1), p(a0, e1)], Vec3::Y, c);
            }
        }
    }

    WorldMeshes {
        chunks: world.finish(),
        sky,
        start_lights,
        light,
    }
}

/// Tiered grandstand with a roof, 48 m long. Local: x along, z away, y up.
fn grandstand(rng: &mut Rng) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let len = 48.0;
    let concrete = Rgb(185, 185, 180).with(mat::PLAIN);
    let tiers = 8;
    for k in 0..tiers {
        let z0 = k as f32 * 1.6;
        let y1 = 1.0 + k as f32 * 1.0;
        m.cuboid(
            vec3(-len / 2.0, 0.0, z0),
            vec3(len / 2.0, y1, z0 + 1.6),
            concrete,
        );
        // Crowd: small coloured blocks on each step.
        let mut x = -len / 2.0 + 0.4;
        while x < len / 2.0 - 0.6 {
            if rng.f32() < 0.85 {
                let col = Rgb(
                    (rng.f32() * 200.0 + 40.0) as u8,
                    (rng.f32() * 200.0 + 40.0) as u8,
                    (rng.f32() * 200.0 + 40.0) as u8,
                );
                m.cuboid(
                    vec3(x, y1, z0 + 0.5),
                    vec3(x + 0.5, y1 + 0.55, z0 + 0.9),
                    col.with(mat::PLAIN),
                );
            }
            x += rng.range(0.6, 1.1);
        }
    }
    let back = tiers as f32 * 1.6;
    let top = tiers as f32 + 5.0;
    m.cuboid(
        vec3(-len / 2.0, 0.0, back),
        vec3(len / 2.0, top, back + 0.5),
        Rgb(60, 70, 90).with(mat::PLAIN),
    );
    for x in [-len / 2.0 + 0.3, 0.0, len / 2.0 - 0.3] {
        m.cuboid(
            vec3(x - 0.15, 0.0, -0.3),
            vec3(x + 0.15, top - 0.5, 0.0),
            Rgb(90, 90, 95).with(mat::PLAIN),
        );
    }
    m.hexa(
        [
            vec3(-len / 2.0, top - 0.6, -1.0),
            vec3(len / 2.0, top - 0.6, -1.0),
            vec3(len / 2.0, top, back + 0.5),
            vec3(-len / 2.0, top, back + 0.5),
            vec3(-len / 2.0, top - 0.3, -1.0),
            vec3(len / 2.0, top - 0.3, -1.0),
            vec3(len / 2.0, top + 0.3, back + 0.5),
            vec3(-len / 2.0, top + 0.3, back + 0.5),
        ],
        Rgb(225, 230, 235).with(mat::PLAIN),
    );
    m
}

/// Long pit / paddock building with garage doors facing the track.
fn pit_building() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let len = 220.0;
    m.cuboid(
        vec3(-len / 2.0, 0.0, 0.0),
        vec3(len / 2.0, 9.0, 18.0),
        Rgb(225, 228, 232).with(mat::PLAIN),
    );
    m.cuboid(
        vec3(-len / 2.0, 9.0, -1.0),
        vec3(len / 2.0, 10.0, 18.5),
        Rgb(40, 60, 110).with(mat::PLAIN),
    );
    // Glass hospitality level.
    m.cuboid(
        vec3(-len / 2.0 + 2.0, 5.5, -0.15),
        vec3(len / 2.0 - 2.0, 8.0, 0.0),
        Rgb(50, 70, 90).with(mat::GLOSS),
    );
    let mut x = -len / 2.0 + 4.0;
    let mut k = 0;
    while x < len / 2.0 - 8.0 {
        let col = super::car_model::LIVERIES[k % 8].primary;
        m.cuboid(
            vec3(x, 0.0, -0.12),
            vec3(x + 7.0, 4.2, 0.0),
            Rgb(30, 32, 36).with(mat::PLAIN),
        );
        m.cuboid(
            vec3(x, 4.2, -0.12),
            vec3(x + 7.0, 4.8, 0.0),
            col.with(mat::PLAIN),
        );
        x += 9.0;
        k += 1;
    }
    m
}

fn tree(m: &mut MeshBuilder, p: Vec2, rng: &mut Rng) {
    let scale = rng.range(0.7, 1.4);
    let base = v3(p, 0.0);
    let trunk = Rgb(90, 64, 40).with(mat::PLAIN);
    if rng.f32() < 0.6 {
        // Conifer.
        let green = Rgb(34, 82, 44).lerp(Rgb(60, 100, 50), rng.f32());
        m.cylinder(
            base + Vec3::Y * 1.5 * scale,
            Vec3::Y,
            0.35 * scale,
            1.5 * scale,
            5,
            trunk,
            trunk,
        );
        m.cone(
            base + Vec3::Y * 2.0 * scale,
            3.4 * scale,
            6.0 * scale,
            7,
            green.with(mat::PLAIN),
        );
        m.cone(
            base + Vec3::Y * 5.0 * scale,
            2.4 * scale,
            5.0 * scale,
            7,
            green.scale(1.1).with(mat::PLAIN),
        );
    } else {
        // Broadleaf: trunk plus a chunky crown.
        let green = Rgb(60, 110, 45).lerp(Rgb(100, 130, 50), rng.f32());
        m.cylinder(
            base + Vec3::Y * 2.0 * scale,
            Vec3::Y,
            0.4 * scale,
            2.0 * scale,
            5,
            trunk,
            trunk,
        );
        let c = base + Vec3::Y * 6.0 * scale;
        let r = 3.6 * scale;
        let k = [
            c + vec3(-r, -r * 0.7, -r),
            c + vec3(r, -r * 0.7, -r),
            c + vec3(r, -r * 0.7, r),
            c + vec3(-r, -r * 0.7, r),
            c + vec3(-r * 0.6, r * 0.8, -r * 0.6),
            c + vec3(r * 0.6, r * 0.8, -r * 0.6),
            c + vec3(r * 0.6, r * 0.8, r * 0.6),
            c + vec3(-r * 0.6, r * 0.8, r * 0.6),
        ];
        let rot = Mat4::from_rotation_y(rng.range(0.0, 1.5));
        let mut crown = MeshBuilder::new();
        crown.hexa(k.map(|v| v - c), green.with(mat::PLAIN));
        m.append(&crown, Mat4::from_translation(c) * rot);
    }
}

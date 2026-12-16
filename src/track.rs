//! Track geometry: a closed centripetal Catmull-Rom spline resampled at a
//! fixed spacing, plus everything derived from it (curvature, wall offsets,
//! racing line, spatial queries). Pure data; no rendering in here.

use macroquad::math::{Vec2, vec2};

/// Half the asphalt width (the track is 14 m wide, a typical GP width).
pub const ROAD_HALF_WIDTH: f32 = 7.0;
/// Width of the curbs that sit just outside the asphalt.
pub const CURB_WIDTH: f32 = 1.4;
/// Distance between two consecutive samples, in metres.
pub const SAMPLE_SPACING: f32 = 2.0;
/// Run-off before the barrier on straights / on the outside of corners.
const RUNOFF_STRAIGHT: f32 = 10.0;
const RUNOFF_CORNER: f32 = 22.0;

#[derive(Clone, Copy, Debug)]
pub struct TrackSample {
    pub pos: Vec2,
    /// Unit direction of travel.
    pub tangent: Vec2,
    /// Unit vector pointing to the right of the direction of travel.
    pub right: Vec2,
    /// Distance from the start line along the centreline.
    pub s: f32,
    /// Signed curvature (1/radius); positive = turning right.
    pub curvature: f32,
    /// Distance from the centreline to the barrier on the left / right.
    pub wall_left: f32,
    pub wall_right: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Asphalt,
    Curb,
    Grass,
}

impl Surface {
    pub fn from_lateral(lateral: f32) -> Surface {
        let a = lateral.abs();
        if a <= ROAD_HALF_WIDTH {
            Surface::Asphalt
        } else if a <= ROAD_HALF_WIDTH + CURB_WIDTH {
            Surface::Curb
        } else {
            Surface::Grass
        }
    }
}

/// Where a point is relative to the track.
#[derive(Clone, Copy, Debug)]
pub struct Location {
    pub index: usize,
    /// Interpolated distance along the track, in `[0, length)`.
    pub s: f32,
    /// Signed distance from the centreline (positive = right).
    pub lateral: f32,
}

pub struct Track {
    pub name: &'static str,
    pub samples: Vec<TrackSample>,
    pub length: f32,
    /// Lateral offset of the racing line at each sample.
    pub line_offset: Vec<f32>,
    /// Signed curvature of the racing line at each sample.
    pub line_curvature: Vec<f32>,
}

/// "Lakeside Park": a fictional ~4 km circuit with a long main straight,
/// a heavy-braking first corner, fast esses, a hairpin and a tight infield.
pub const LAKESIDE_PARK: &[(f32, f32)] = &[
    (0.0, 0.0),
    (300.0, 0.0),
    (600.0, 0.0),
    (820.0, 0.0),
    (900.0, 40.0),
    (910.0, 150.0),
    (860.0, 260.0),
    (760.0, 300.0),
    (640.0, 300.0),
    (560.0, 360.0),
    (560.0, 460.0),
    (640.0, 540.0),
    (640.0, 640.0),
    (560.0, 720.0),
    (420.0, 740.0),
    (300.0, 700.0),
    (220.0, 600.0),
    (100.0, 580.0),
    (-40.0, 640.0),
    (-160.0, 700.0),
    (-280.0, 660.0),
    (-300.0, 560.0),
    (-220.0, 500.0),
    (-120.0, 440.0),
    (-120.0, 330.0),
    (-220.0, 260.0),
    (-300.0, 160.0),
    (-260.0, 40.0),
    (-140.0, 0.0),
];

fn catmull_rom_centripetal(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    // Centripetal parameterisation (alpha = 0.5) avoids cusps and loops.
    let knot = |a: Vec2, b: Vec2| a.distance(b).max(1e-3).sqrt();
    let t0 = 0.0;
    let t1 = t0 + knot(p0, p1);
    let t2 = t1 + knot(p1, p2);
    let t3 = t2 + knot(p2, p3);
    let t = t1 + (t2 - t1) * t;
    let a1 = p0 * ((t1 - t) / (t1 - t0)) + p1 * ((t - t0) / (t1 - t0));
    let a2 = p1 * ((t2 - t) / (t2 - t1)) + p2 * ((t - t1) / (t2 - t1));
    let a3 = p2 * ((t3 - t) / (t3 - t2)) + p3 * ((t - t2) / (t3 - t2));
    let b1 = a1 * ((t2 - t) / (t2 - t0)) + a2 * ((t - t0) / (t2 - t0));
    let b2 = a2 * ((t3 - t) / (t3 - t1)) + a3 * ((t - t1) / (t3 - t1));
    b1 * ((t2 - t) / (t2 - t1)) + b2 * ((t - t1) / (t2 - t1))
}

fn right_of(t: Vec2) -> Vec2 {
    vec2(-t.y, t.x)
}

/// Signed angle from `a` to `b` (positive = clockwise in screen terms, i.e.
/// turning right with our x/z convention).
fn signed_angle(a: Vec2, b: Vec2) -> f32 {
    (a.x * b.y - a.y * b.x).atan2(a.dot(b))
}

/// Circular moving average.
fn smooth_cyclic(values: &[f32], radius: usize) -> Vec<f32> {
    let n = values.len();
    let w = (2 * radius + 1) as f32;
    (0..n)
        .map(|i| {
            (0..=2 * radius)
                .map(|k| values[(i + n + k - radius) % n])
                .sum::<f32>()
                / w
        })
        .collect()
}

/// Curvature of a closed polyline of evenly spaced points.
fn polyline_curvature(points: &[Vec2], span: usize) -> Vec<f32> {
    let n = points.len();
    let raw: Vec<f32> = (0..n)
        .map(|i| {
            let a = points[(i + n - span) % n];
            let b = points[i];
            let c = points[(i + span) % n];
            let d1 = b - a;
            let d2 = c - b;
            let len = 0.5 * (d1.length() + d2.length());
            signed_angle(d1, d2) / len.max(1e-3)
        })
        .collect();
    smooth_cyclic(&raw, 2)
}

impl Track {
    pub fn lakeside_park() -> Track {
        Track::from_control_points("Lakeside Park", LAKESIDE_PARK)
    }

    pub fn from_control_points(name: &'static str, ctrl: &[(f32, f32)]) -> Track {
        let pts: Vec<Vec2> = ctrl.iter().map(|&(x, z)| vec2(x, z)).collect();
        let n = pts.len();

        // 1. Dense sampling of the spline.
        let mut dense = Vec::new();
        const STEPS: usize = 64;
        for i in 0..n {
            let (p0, p1, p2, p3) = (
                pts[(i + n - 1) % n],
                pts[i],
                pts[(i + 1) % n],
                pts[(i + 2) % n],
            );
            for k in 0..STEPS {
                dense.push(catmull_rom_centripetal(
                    p0,
                    p1,
                    p2,
                    p3,
                    k as f32 / STEPS as f32,
                ));
            }
        }

        // 2. Cumulative arc length, then resample at a fixed spacing.
        let mut cum = Vec::with_capacity(dense.len() + 1);
        let mut acc = 0.0;
        cum.push(0.0);
        for i in 0..dense.len() {
            acc += dense[i].distance(dense[(i + 1) % dense.len()]);
            cum.push(acc);
        }
        let total = acc;
        let count = (total / SAMPLE_SPACING).round() as usize;
        let spacing = total / count as f32;
        let mut positions = Vec::with_capacity(count);
        let mut j = 0;
        for i in 0..count {
            let s = i as f32 * spacing;
            while cum[j + 1] < s {
                j += 1;
            }
            let t = (s - cum[j]) / (cum[j + 1] - cum[j]).max(1e-6);
            let a = dense[j];
            let b = dense[(j + 1) % dense.len()];
            positions.push(a.lerp(b, t));
        }

        let curvature = polyline_curvature(&positions, 3);
        let mut samples: Vec<TrackSample> = (0..count)
            .map(|i| {
                let prev = positions[(i + count - 1) % count];
                let next = positions[(i + 1) % count];
                let tangent = (next - prev).normalize();
                TrackSample {
                    pos: positions[i],
                    tangent,
                    right: right_of(tangent),
                    s: i as f32 * spacing,
                    curvature: curvature[i],
                    wall_left: 0.0,
                    wall_right: 0.0,
                }
            })
            .collect();

        compute_walls(&mut samples);

        let mut track = Track {
            name,
            samples,
            length: total,
            line_offset: Vec::new(),
            line_curvature: Vec::new(),
        };
        track.compute_racing_line();
        track
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn spacing(&self) -> f32 {
        self.length / self.samples.len() as f32
    }

    pub fn wrap_s(&self, s: f32) -> f32 {
        s.rem_euclid(self.length)
    }

    pub fn index_at(&self, s: f32) -> usize {
        ((self.wrap_s(s) / self.spacing()) as usize) % self.len()
    }

    pub fn sample(&self, i: usize) -> &TrackSample {
        &self.samples[i % self.len()]
    }

    /// Centreline position, tangent and right vector at distance `s`
    /// (linearly interpolated).
    pub fn frame_at(&self, s: f32) -> (Vec2, Vec2, Vec2) {
        let s = self.wrap_s(s);
        let f = s / self.spacing();
        let i = f.floor() as usize % self.len();
        let t = f.fract();
        let a = self.sample(i);
        let b = self.sample(i + 1);
        let tangent = a.tangent.lerp(b.tangent, t).normalize();
        (a.pos.lerp(b.pos, t), tangent, right_of(tangent))
    }

    /// Point on the racing line at distance `s`, shifted sideways by `extra`.
    pub fn line_point(&self, s: f32, extra: f32) -> Vec2 {
        let (p, _, r) = self.frame_at(s);
        let f = self.wrap_s(s) / self.spacing();
        let i = f.floor() as usize % self.len();
        let t = f.fract();
        let off = self.line_offset[i] * (1.0 - t) + self.line_offset[(i + 1) % self.len()] * t;
        let lim = ROAD_HALF_WIDTH - 1.2;
        p + r * (off + extra).clamp(-lim, lim)
    }

    /// Locate `p` relative to the track. With a `hint` (the previous index)
    /// only a local window is searched, which is what the cars use per frame.
    pub fn locate(&self, p: Vec2, hint: Option<usize>) -> Location {
        let n = self.len();
        let best = match hint {
            Some(h) => {
                const WINDOW: usize = 40;
                let mut best = h % n;
                let mut best_d = f32::MAX;
                for k in 0..=2 * WINDOW {
                    let i = (h + n + k - WINDOW) % n;
                    let d = self.samples[i].pos.distance_squared(p);
                    if d < best_d {
                        best_d = d;
                        best = i;
                    }
                }
                best
            }
            None => (0..n)
                .min_by(|&a, &b| {
                    self.samples[a]
                        .pos
                        .distance_squared(p)
                        .total_cmp(&self.samples[b].pos.distance_squared(p))
                })
                .unwrap_or(0),
        };
        let smp = &self.samples[best];
        let d = p - smp.pos;
        let along = d.dot(smp.tangent);
        let s = self.wrap_s(smp.s + along);
        Location {
            index: best,
            s,
            lateral: d.dot(smp.right),
        }
    }

    /// Lay a smooth racing line inside the track limits by repeatedly pulling
    /// each point towards the midpoint of its neighbours (a discrete
    /// minimum-curvature path). Runs once at load time on a coarse grid.
    fn compute_racing_line(&mut self) {
        const STRIDE: usize = 5; // one coarse point every 10 m
        let n = self.len();
        let m = n / STRIDE;
        let centre: Vec<Vec2> = (0..m).map(|i| self.samples[i * STRIDE].pos).collect();
        let right: Vec<Vec2> = (0..m).map(|i| self.samples[i * STRIDE].right).collect();
        let lim = ROAD_HALF_WIDTH - 1.6;
        let mut off = vec![0.0f32; m];
        let mut pts = centre.clone();
        for _ in 0..1500 {
            for i in 0..m {
                let target = (pts[(i + m - 1) % m] + pts[(i + 1) % m]) * 0.5;
                let o = (target - centre[i]).dot(right[i]).clamp(-lim, lim);
                off[i] = o;
                pts[i] = centre[i] + right[i] * o;
            }
        }
        let smooth = smooth_cyclic(&off, 1);
        self.line_offset = (0..n)
            .map(|i| {
                let f = i as f32 / STRIDE as f32;
                let a = (f.floor() as usize) % m;
                let b = (a + 1) % m;
                let t = f.fract();
                smooth[a] * (1.0 - t) + smooth[b] * t
            })
            .collect();
        let line_pts: Vec<Vec2> = (0..n)
            .map(|i| self.samples[i].pos + self.samples[i].right * self.line_offset[i])
            .collect();
        self.line_curvature = polyline_curvature(&line_pts, 4);
    }

    /// Points for the minimap / debugging, every `step` samples.
    pub fn outline(&self, step: usize) -> Vec<Vec2> {
        self.samples
            .iter()
            .step_by(step.max(1))
            .map(|s| s.pos)
            .collect()
    }

    /// Minimum distance between the centreline and any part of the track that
    /// is more than `skip` metres away along the track. Used by tests and for
    /// placing scenery.
    pub fn distance_to_centreline(&self, p: Vec2) -> f32 {
        self.samples
            .iter()
            .map(|s| s.pos.distance_squared(p))
            .fold(f32::MAX, f32::min)
            .sqrt()
    }
}

/// Barrier offsets: generous run-off on the outside of corners, tight on the
/// inside, never crossing over another part of the circuit.
fn compute_walls(samples: &mut [TrackSample]) {
    let n = samples.len();
    let min_wall = ROAD_HALF_WIDTH + CURB_WIDTH + 3.0;
    let curv = smooth_cyclic(&samples.iter().map(|s| s.curvature).collect::<Vec<_>>(), 15);
    let mut left = vec![0.0f32; n];
    let mut right = vec![0.0f32; n];
    for i in 0..n {
        let k = curv[i];
        let cornering = (k.abs() * 120.0).clamp(0.0, 1.0); // 0 = straight, 1 = r <= 120 m
        let outside =
            ROAD_HALF_WIDTH + RUNOFF_STRAIGHT + (RUNOFF_CORNER - RUNOFF_STRAIGHT) * cornering;
        let inside = ROAD_HALF_WIDTH + RUNOFF_STRAIGHT;
        // Right turn (k > 0): the right side is the inside.
        let (mut l, mut r) = if k > 0.0 {
            (outside, inside)
        } else {
            (inside, outside)
        };
        // The inside barrier must stay well within the corner radius.
        if k.abs() > 1e-4 {
            let lim = (0.6 / k.abs()).max(min_wall);
            if k > 0.0 {
                r = r.min(lim);
            } else {
                l = l.min(lim);
            }
        }
        left[i] = l;
        right[i] = r;
    }
    // Clamp against other sections of the track.
    let pos: Vec<Vec2> = samples.iter().map(|s| s.pos).collect();
    for i in 0..n {
        let p = pos[i];
        let rv = samples[i].right;
        for j in (0..n).step_by(2) {
            let along = (i as isize - j as isize).unsigned_abs();
            let along = along.min(n - along) as f32 * SAMPLE_SPACING;
            if along < 120.0 {
                continue;
            }
            let d = pos[j] - p;
            let dist = d.length();
            if dist > 120.0 {
                continue;
            }
            // Share the gap: half each, minus a margin.
            let budget = (dist * 0.5 - 4.0).max(min_wall);
            if d.dot(rv) > 0.0 {
                right[i] = right[i].min(budget);
            } else {
                left[i] = left[i].min(budget);
            }
        }
    }
    // Smooth: take the running minimum then blur so the barriers flow.
    let min_filter = |v: &[f32]| -> Vec<f32> {
        (0..n)
            .map(|i| {
                (0..=20)
                    .map(|k| v[(i + n + k - 10) % n])
                    .fold(f32::MAX, f32::min)
            })
            .collect()
    };
    let left = smooth_cyclic(&min_filter(&left), 8);
    let right = smooth_cyclic(&min_filter(&right), 8);
    for i in 0..n {
        samples[i].wall_left = left[i].max(min_wall);
        samples[i].wall_right = right[i].max(min_wall);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_is_closed_and_evenly_sampled() {
        let t = Track::lakeside_park();
        assert!(
            t.length > 3000.0 && t.length < 6000.0,
            "length {}",
            t.length
        );
        for i in 0..t.len() {
            let d = t.sample(i).pos.distance(t.sample(i + 1).pos);
            assert!((d - t.spacing()).abs() < 0.3, "gap {d} at {i}");
        }
    }

    #[test]
    fn corners_are_driveable() {
        let t = Track::lakeside_park();
        let min_radius = t
            .samples
            .iter()
            .map(|s| 1.0 / s.curvature.abs().max(1e-6))
            .fold(f32::MAX, f32::min);
        assert!(min_radius > 18.0, "tightest corner radius {min_radius}");
    }

    #[test]
    fn track_does_not_overlap_itself() {
        let t = Track::lakeside_park();
        let n = t.len();
        for i in (0..n).step_by(3) {
            for j in (0..n).step_by(3) {
                let along = (i as isize - j as isize).unsigned_abs();
                let along = along.min(n - along) as f32 * t.spacing();
                if along < 150.0 {
                    continue;
                }
                let d = t.samples[i].pos.distance(t.samples[j].pos);
                assert!(
                    d > 2.0 * (ROAD_HALF_WIDTH + CURB_WIDTH + 6.0),
                    "sections {i} and {j} only {d} m apart"
                );
            }
        }
    }

    #[test]
    fn locate_roundtrip() {
        let t = Track::lakeside_park();
        for i in (0..t.len()).step_by(37) {
            let smp = t.samples[i];
            let p = smp.pos + smp.right * 3.0;
            let loc = t.locate(p, Some(i + 5));
            assert!((loc.lateral - 3.0).abs() < 0.2);
            let full = t.locate(p, None);
            assert_eq!(full.index, i);
        }
    }

    #[test]
    fn racing_line_stays_on_track() {
        let t = Track::lakeside_park();
        assert!(t.line_offset.iter().all(|o| o.abs() <= ROAD_HALF_WIDTH));
        // It should actually use the width of the track somewhere.
        assert!(t.line_offset.iter().any(|o| o.abs() > 3.0));
    }
}

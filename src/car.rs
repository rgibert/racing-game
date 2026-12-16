//! Open-wheel car model: an arcade-leaning "bicycle" model with a friction
//! circle, aerodynamic downforce and drag, power-limited acceleration and
//! speed-sensitive steering. Cheap enough to run at 120 Hz for a full grid.

use crate::track::{Surface, Track};
use macroquad::math::{Vec2, vec2};

pub const G: f32 = 9.81;
/// Fixed physics step.
pub const PHYSICS_DT: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarClass {
    /// F1-style: lighter, more downforce and brakes, lower top speed.
    Formula,
    /// Indy-style: low-drag, higher top speed, less downforce.
    Indy,
}

impl CarClass {
    pub fn label(self) -> &'static str {
        match self {
            CarClass::Formula => "Formula GP (F1-style)",
            CarClass::Indy => "Speedway (Indy-style)",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            CarClass::Formula => "Huge downforce and brakes. Owns the corners.",
            CarClass::Indy => "Slippery and fast. Owns the straights.",
        }
    }

    pub fn spec(self) -> CarSpec {
        match self {
            CarClass::Formula => CarSpec {
                mass: 800.0,
                power: 760_000.0,
                drag: 0.95,
                downforce: 0.0030,
                mu: 1.75,
                brake_mu: 1.9,
                wheelbase: 3.6,
                max_steer: 0.38,
                gear_tops: [24.0, 35.0, 46.0, 57.0, 67.0, 76.0, 85.0, 100.0],
                max_rpm: 12500.0,
            },
            CarClass::Indy => CarSpec {
                mass: 760.0,
                power: 560_000.0,
                drag: 0.55,
                downforce: 0.0021,
                mu: 1.65,
                brake_mu: 1.7,
                wheelbase: 3.05,
                max_steer: 0.36,
                gear_tops: [26.0, 38.0, 50.0, 62.0, 74.0, 87.0, 100.0, 110.0],
                max_rpm: 12000.0,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CarSpec {
    pub mass: f32,
    /// Peak engine power, W.
    pub power: f32,
    /// Aerodynamic drag force per (m/s)^2, N.
    pub drag: f32,
    /// Extra vertical load per (m/s)^2, in m/s^2 (i.e. downforce / mass).
    pub downforce: f32,
    /// Tyre friction coefficient.
    pub mu: f32,
    pub brake_mu: f32,
    pub wheelbase: f32,
    /// Steering lock at walking pace, rad.
    pub max_steer: f32,
    /// Speed (m/s) at which each of the 8 gears tops out. Cosmetic.
    pub gear_tops: [f32; 8],
    pub max_rpm: f32,
}

impl CarSpec {
    /// Theoretical top speed where drag absorbs all the power.
    pub fn top_speed(&self) -> f32 {
        (self.power / self.drag).cbrt()
    }

    /// Grip available as acceleration at a given speed and surface.
    pub fn grip(&self, speed: f32, surface_grip: f32) -> f32 {
        self.mu * surface_grip * (G + self.downforce * speed * speed)
    }

    /// Steering lock available at a given speed: lots at hairpin speeds,
    /// very little at 300 km/h so keyboard input stays controllable.
    pub fn steer_limit(&self, speed: f32) -> f32 {
        let k = speed / 28.0;
        (self.max_steer / (1.0 + k * k)).max(0.03)
    }

    /// Maximum cornering speed for a curvature (used by the AI's speed plan).
    pub fn corner_speed(&self, curvature: f32, margin: f32) -> f32 {
        let c = curvature.abs();
        let mu = self.mu * margin;
        let denom = c - mu * self.downforce;
        if denom <= 1e-6 {
            return self.top_speed();
        }
        (mu * G / denom).sqrt().min(self.top_speed())
    }

    pub fn brake_decel(&self, speed: f32) -> f32 {
        self.brake_mu * (G + self.downforce * speed * speed) + self.drag * speed * speed / self.mass
    }

    pub fn drive_accel(&self, speed: f32) -> f32 {
        let traction = 0.8 * self.mu * (G + self.downforce * speed * speed);
        let power = self.power / (self.mass * speed.max(6.0));
        traction.min(power) - self.drag * speed * speed / self.mass
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CarInput {
    pub throttle: f32,
    pub brake: f32,
    /// -1 = full left, +1 = full right (fraction of the available lock).
    pub steer: f32,
}

#[derive(Clone, Debug)]
pub struct Car {
    pub spec: CarSpec,
    pub pos: Vec2,
    /// Heading angle; forward = (cos, sin) on the x/z ground plane.
    pub heading: f32,
    pub vel: Vec2,
    pub yaw_rate: f32,
    /// Current front-wheel angle, rad.
    pub steer_angle: f32,
    pub input: CarInput,
    // Track-relative state, refreshed every step.
    pub track_index: usize,
    pub s: f32,
    pub lateral: f32,
    pub surface: Surface,
    // Cosmetic / feedback.
    pub wheel_spin: f32,
    pub gear: usize,
    pub rpm: f32,
    pub impact: f32,
    pub sliding: f32,
}

pub fn forward(heading: f32) -> Vec2 {
    vec2(heading.cos(), heading.sin())
}

pub fn right(heading: f32) -> Vec2 {
    vec2(-heading.sin(), heading.cos())
}

fn move_toward(v: f32, target: f32, max_delta: f32) -> f32 {
    if (target - v).abs() <= max_delta {
        target
    } else {
        v + (target - v).signum() * max_delta
    }
}

/// Half-length and half-width of the car's collision footprint.
pub const CAR_HALF_LENGTH: f32 = 2.6;
pub const CAR_HALF_WIDTH: f32 = 0.95;

impl Car {
    pub fn new(spec: CarSpec, track: &Track, pos: Vec2, heading: f32) -> Car {
        let loc = track.locate(pos, None);
        Car {
            spec,
            pos,
            heading,
            vel: Vec2::ZERO,
            yaw_rate: 0.0,
            steer_angle: 0.0,
            input: CarInput::default(),
            track_index: loc.index,
            s: loc.s,
            lateral: loc.lateral,
            surface: Surface::from_lateral(loc.lateral),
            wheel_spin: 0.0,
            gear: 0,
            rpm: 0.0,
            impact: 0.0,
            sliding: 0.0,
        }
    }

    pub fn forward(&self) -> Vec2 {
        forward(self.heading)
    }

    pub fn right(&self) -> Vec2 {
        right(self.heading)
    }

    pub fn speed(&self) -> f32 {
        self.vel.length()
    }

    pub fn forward_speed(&self) -> f32 {
        self.vel.dot(self.forward())
    }

    fn surface_grip(&self) -> f32 {
        match self.surface {
            Surface::Asphalt => 1.0,
            Surface::Curb => 0.92,
            Surface::Grass => 0.5,
        }
    }

    /// Advance one fixed physics step.
    pub fn step(&mut self, dt: f32, track: &Track) {
        let spec = self.spec;
        let input = self.input;
        let surface_grip = self.surface_grip();

        let mut f = self.forward();
        let v_long = self.vel.dot(f);
        let speed = self.vel.length();
        let grip = spec.grip(v_long.abs(), surface_grip);

        // --- Steering: rate-limited towards a speed-dependent lock.
        let target_steer = input.steer.clamp(-1.0, 1.0) * spec.steer_limit(speed);
        self.steer_angle = move_toward(self.steer_angle, target_steer, 2.2 * dt);

        // --- Longitudinal forces.
        let throttle = input.throttle.clamp(0.0, 1.0);
        let brake = input.brake.clamp(0.0, 1.0);
        let mut a_long = 0.0;
        if v_long > 0.5 || throttle > 0.0 && brake == 0.0 {
            let traction = 0.8 * grip;
            let engine = spec.power / (spec.mass * v_long.max(6.0));
            a_long += throttle * engine.min(traction);
        }
        let mut braking = 0.0;
        if brake > 0.0 {
            if v_long > 0.5 {
                braking =
                    brake * spec.brake_mu * surface_grip * (G + spec.downforce * v_long * v_long);
            } else {
                // Held brake at a standstill = reverse gear, slowly.
                a_long -= brake * 6.0 * (1.0 + v_long / 8.0).max(0.0);
            }
        }
        let drag = spec.drag * v_long * v_long.abs() / spec.mass;
        let rolling = 0.012 * G * v_long.signum()
            + if self.surface == Surface::Grass {
                (2.5 + 0.08 * v_long.abs()) * v_long.signum()
            } else {
                0.0
            };
        a_long -= drag + rolling;

        // --- Friction circle: braking / traction eat into cornering grip.
        let used_long = (a_long.max(0.0) + braking).min(grip * 0.98);
        let lat_budget = (grip * grip - used_long * used_long)
            .max((0.25 * grip).powi(2))
            .sqrt();

        // --- Yaw: bicycle-model demand, capped by the lateral grip.
        let demand = v_long * self.steer_angle.tan() / spec.wheelbase;
        let cap = lat_budget / v_long.abs().max(1.0);
        let target_yaw = demand.clamp(-cap, cap);
        self.yaw_rate += (target_yaw - self.yaw_rate) * (dt * 10.0).min(1.0);
        self.heading += self.yaw_rate * dt;

        // --- Re-project velocity onto the new heading.
        f = self.forward();
        let r = self.right();
        let mut vl = self.vel.dot(f);
        let mut vt = self.vel.dot(r);
        vl += a_long * dt;
        if braking > 0.0 {
            vl = move_toward(vl, 0.0, braking * dt);
        }
        // Tyres scrub sideways velocity; whatever they can't remove is a slide.
        let scrub = grip * dt * 1.05;
        self.sliding = ((vt.abs() - scrub) / dt / grip.max(1.0)).clamp(0.0, 1.0);
        vt = move_toward(vt, 0.0, scrub);
        self.vel = f * vl + r * vt;
        self.pos += self.vel * dt;

        // --- Track relationship and barriers.
        self.update_track(track);
        self.collide_walls(track);

        // --- Cosmetics.
        self.wheel_spin = (self.wheel_spin + vl * dt / 0.34) % std::f32::consts::TAU;
        let v = vl.abs();
        let gear = spec.gear_tops.iter().position(|&top| v < top).unwrap_or(7);
        self.gear = gear;
        let low = if gear == 0 {
            0.0
        } else {
            spec.gear_tops[gear - 1] * 0.72
        };
        let high = spec.gear_tops[gear];
        let t = ((v - low) / (high - low)).clamp(0.0, 1.0);
        self.rpm = 4500.0 + t * (spec.max_rpm - 4500.0);
        self.impact = (self.impact - dt * 2.0).max(0.0);
    }

    pub fn update_track(&mut self, track: &Track) {
        let loc = track.locate(self.pos, Some(self.track_index));
        self.track_index = loc.index;
        self.s = loc.s;
        self.lateral = loc.lateral;
        self.surface = Surface::from_lateral(loc.lateral);
    }

    fn collide_walls(&mut self, track: &Track) {
        let smp = track.sample(self.track_index);
        let reach = CAR_HALF_WIDTH + 0.3;
        let (excess, normal) = if self.lateral > smp.wall_right - reach {
            (self.lateral - (smp.wall_right - reach), smp.right)
        } else if self.lateral < -(smp.wall_left - reach) {
            (-(smp.wall_left - reach) - self.lateral, -smp.right)
        } else {
            return;
        };
        self.pos -= normal * excess;
        let vn = self.vel.dot(normal);
        if vn > 0.0 {
            // Bounce off a little and scrub speed along the wall.
            self.vel -= normal * vn * 1.35;
            self.vel *= 1.0 - (0.15 * (vn / 20.0).min(1.0) + 0.01);
            self.impact = self.impact.max((vn / 15.0).min(1.0));
            // Turn the nose towards the wall direction.
            self.yaw_rate *= 0.5;
        }
        self.update_track(track);
    }

    /// Put the car back on the track centre, pointing the right way.
    pub fn reset_to_track(&mut self, track: &Track) {
        let (p, t, _) = track.frame_at(self.s);
        self.pos = p;
        self.heading = t.y.atan2(t.x);
        self.vel = Vec2::ZERO;
        self.yaw_rate = 0.0;
        self.steer_angle = 0.0;
        self.update_track(track);
    }
}

/// Push overlapping cars apart. Each car is two circles (front/rear axle).
pub fn resolve_car_collisions(cars: &mut [&mut Car]) {
    let r = CAR_HALF_WIDTH + 0.15;
    let off = CAR_HALF_LENGTH - r;
    let n = cars.len();
    for i in 0..n {
        for j in (i + 1)..n {
            let (a, b) = {
                let (lo, hi) = cars.split_at_mut(j);
                (&mut *lo[i], &mut *hi[0])
            };
            if a.pos.distance_squared(b.pos) > (2.0 * CAR_HALF_LENGTH + 0.5).powi(2) {
                continue;
            }
            let ca = [a.pos + a.forward() * off, a.pos - a.forward() * off];
            let cb = [b.pos + b.forward() * off, b.pos - b.forward() * off];
            for pa in ca {
                for pb in cb {
                    let d = pb - pa;
                    let dist = d.length();
                    if dist >= 2.0 * r || dist < 1e-4 {
                        continue;
                    }
                    let n = d / dist;
                    let push = (2.0 * r - dist) * 0.5;
                    a.pos -= n * push;
                    b.pos += n * push;
                    let rel = (b.vel - a.vel).dot(n);
                    if rel < 0.0 {
                        let imp = -rel * 0.65;
                        a.vel -= n * imp;
                        b.vel += n * imp;
                        a.impact = a.impact.max((imp / 12.0).min(1.0));
                        b.impact = b.impact.max((imp / 12.0).min(1.0));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_speeds_are_plausible() {
        let f = CarClass::Formula.spec().top_speed() * 3.6;
        let i = CarClass::Indy.spec().top_speed() * 3.6;
        assert!((300.0..360.0).contains(&f), "formula {f}");
        assert!((340.0..400.0).contains(&i), "indy {i}");
        assert!(i > f);
    }

    #[test]
    fn accelerates_in_a_straight_line() {
        let track = Track::lakeside_park();
        let smp = *track.sample(0);
        let mut car = Car::new(
            CarClass::Formula.spec(),
            &track,
            smp.pos,
            smp.tangent.y.atan2(smp.tangent.x),
        );
        car.input.throttle = 1.0;
        for _ in 0..(120 * 3) {
            car.step(PHYSICS_DT, &track);
        }
        let kph = car.speed() * 3.6;
        // ~0-100 km/h in under 3 s for an F1-ish car.
        assert!(kph > 130.0 && kph < 260.0, "{kph} km/h after 3 s");
        assert!(car.lateral.abs() < 1.0);
    }

    #[test]
    fn brakes_hard() {
        let track = Track::lakeside_park();
        let smp = *track.sample(0);
        let mut car = Car::new(
            CarClass::Formula.spec(),
            &track,
            smp.pos,
            smp.tangent.y.atan2(smp.tangent.x),
        );
        car.vel = smp.tangent * 80.0;
        car.input.brake = 1.0;
        let mut t = 0.0;
        while car.forward_speed() > 1.0 && t < 10.0 {
            car.step(PHYSICS_DT, &track);
            t += PHYSICS_DT;
        }
        assert!(t < 3.0, "took {t}s to stop from 288 km/h");
    }
}

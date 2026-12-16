//! AI drivers: pure-pursuit steering along the racing line, a pre-computed
//! braking/acceleration speed plan, and simple overtaking / avoidance.

use crate::car::{Car, CarInput, CarSpec};
use crate::track::{ROAD_HALF_WIDTH, Track};

/// Target speed at every track sample for a given car spec.
pub struct SpeedPlan {
    pub speed: Vec<f32>,
}

impl SpeedPlan {
    pub fn new(track: &Track, spec: &CarSpec, grip_margin: f32) -> SpeedPlan {
        let n = track.len();
        let ds = track.spacing();
        let mut v: Vec<f32> = track
            .line_curvature
            .iter()
            .map(|&k| spec.corner_speed(k, grip_margin))
            .collect();
        // Two laps of each pass so the wrap-around settles.
        for _ in 0..2 {
            // Backwards: can we brake from here in time for what's next?
            for k in (0..n).rev() {
                let next = v[(k + 1) % n];
                let decel = spec.brake_decel(next) * grip_margin * 0.9;
                v[k] = v[k].min((next * next + 2.0 * decel * ds).sqrt());
            }
            // Forwards: limited by how hard the car can accelerate.
            for k in 0..n {
                let prev = v[(k + n - 1) % n];
                let acc = spec.drive_accel(prev).max(0.0);
                v[k] = v[k].min((prev * prev + 2.0 * acc * ds).sqrt());
            }
        }
        SpeedPlan { speed: v }
    }

    pub fn at(&self, track: &Track, s: f32) -> f32 {
        let f = track.wrap_s(s) / track.spacing();
        let i = f.floor() as usize % self.speed.len();
        let j = (i + 1) % self.speed.len();
        let t = f.fract();
        self.speed[i] * (1.0 - t) + self.speed[j] * t
    }
}

/// What an AI driver can see of another car.
#[derive(Clone, Copy)]
pub struct Traffic {
    pub s: f32,
    pub lateral: f32,
    pub speed: f32,
}

#[derive(Clone, Debug)]
pub struct AiDriver {
    /// Fraction of the plan's target speed this driver aims for.
    pub pace: f32,
    /// Current sideways shift from the racing line (for passing).
    pub lane: f32,
    /// Small per-driver randomness in braking points.
    pub brake_bias: f32,
}

impl AiDriver {
    pub fn new(pace: f32, brake_bias: f32) -> AiDriver {
        AiDriver {
            pace,
            lane: 0.0,
            brake_bias,
        }
    }

    pub fn drive(
        &mut self,
        car: &Car,
        track: &Track,
        plan: &SpeedPlan,
        traffic: &[Traffic],
        dt: f32,
    ) -> CarInput {
        let speed = car.forward_speed().max(0.0);

        // --- Traffic: pick a lane to go around a slower car ahead.
        let mut desired_lane = 0.0;
        for t in traffic {
            let mut ahead = t.s - car.s;
            if ahead < -track.length * 0.5 {
                ahead += track.length;
            } else if ahead > track.length * 0.5 {
                ahead -= track.length;
            }
            let side_gap = t.lateral - car.lateral;
            if ahead > 0.0
                && ahead < 18.0 + speed * 0.4
                && side_gap.abs() < 2.6
                && speed > t.speed - 2.0
            {
                let line_here = track.line_offset[car.track_index];
                // Pass on whichever side has more road.
                let pass_right = t.lateral < line_here;
                desired_lane = if pass_right { 3.2 } else { -3.2 };
            }
        }
        self.lane += (desired_lane - self.lane).clamp(-2.0 * dt, 2.0 * dt);
        let lim = ROAD_HALF_WIDTH - 1.2;
        self.lane = self.lane.clamp(-lim * 2.0, lim * 2.0);

        // --- Steering: pure pursuit on the (shifted) racing line.
        let look = 7.0 + speed * 0.42;
        let target = track.line_point(car.s + look, self.lane);
        let to = target - car.pos;
        let local_x = to.dot(car.forward());
        let local_y = to.dot(car.right());
        let alpha = local_y.atan2(local_x.max(0.1));
        let wheel = (2.0 * car.spec.wheelbase * alpha.sin() / look).atan();
        let steer = (wheel / car.spec.steer_limit(car.speed())).clamp(-1.0, 1.0);

        // --- Speed: chase the plan a little ahead of the car.
        let mut target_speed =
            plan.at(track, car.s + 3.0 + speed * 0.12 * self.brake_bias) * self.pace;
        // Recover gracefully when off the racing surface or heavily sideways.
        if car.lateral.abs() > ROAD_HALF_WIDTH + 1.0 {
            target_speed = target_speed.min(35.0);
        }
        let err = target_speed - speed;
        // Leave enough of the friction circle for the corner we're in.
        let spec = &car.spec;
        let grip = spec.grip(speed, 1.0);
        let k = track.line_curvature[car.track_index]
            .abs()
            .max(track.line_curvature[track.index_at(car.s + 10.0)].abs());
        let lat_need = speed * speed * k * 1.15;
        let long_avail = (grip * grip - lat_need * lat_need).max(0.0).sqrt();
        let engine = spec.power / (spec.mass * speed.max(6.0));
        let throttle_cap = (long_avail / engine).clamp(0.2, 1.0);
        let (throttle, brake) = if err > 0.0 {
            ((err * 0.35 + 0.35).min(throttle_cap), 0.0)
        } else if err > -2.0 {
            (0.0, 0.0)
        } else {
            (0.0, ((-err - 2.0) * 0.25).min(1.0))
        };
        CarInput {
            throttle,
            brake,
            steer,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::{CarClass, PHYSICS_DT};

    fn lap(class: CarClass) -> (f32, f32) {
        let track = Track::lakeside_park();
        let spec = class.spec();
        let plan = SpeedPlan::new(&track, &spec, 0.94);
        let smp = *track.sample(0);
        let mut car = Car::new(spec, &track, smp.pos, smp.tangent.y.atan2(smp.tangent.x));
        let mut ai = AiDriver::new(1.0, 1.0);
        let mut t = 0.0;
        let mut travelled = 0.0;
        let mut last_s = car.s;
        let mut worst_lateral: f32 = 0.0;
        while travelled < track.length && t < 300.0 {
            car.input = ai.drive(&car, &track, &plan, &[], PHYSICS_DT);
            car.step(PHYSICS_DT, &track);
            let mut ds = car.s - last_s;
            if ds < -track.length * 0.5 {
                ds += track.length;
            }
            travelled += ds;
            last_s = car.s;
            t += PHYSICS_DT;
            worst_lateral = worst_lateral.max(car.lateral.abs());
        }
        (t, worst_lateral)
    }

    #[test]
    fn ai_laps_the_track_cleanly() {
        for class in [CarClass::Formula, CarClass::Indy] {
            let (t, worst) = lap(class);
            assert!(t < 150.0, "{class:?} lap took {t}s");
            assert!(
                worst < ROAD_HALF_WIDTH + 1.5,
                "{class:?} left the track by {worst} m"
            );
            println!("{class:?}: standing-start lap {t:.2}s, worst lateral {worst:.2} m");
        }
    }
}

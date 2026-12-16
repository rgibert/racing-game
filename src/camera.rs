//! Chase / far-chase / cockpit cameras with smoothing and impact shake.

use crate::car::Car;
use macroquad::math::{Mat4, Vec3, vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Chase,
    Far,
    Cockpit,
}

impl CameraMode {
    pub fn next(self) -> CameraMode {
        match self {
            CameraMode::Chase => CameraMode::Far,
            CameraMode::Far => CameraMode::Cockpit,
            CameraMode::Cockpit => CameraMode::Chase,
        }
    }
}

pub struct View {
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub forward: Vec3,
    pub tan_half_fov: f32,
    pub aspect: f32,
    pub far: f32,
}

pub const NEAR: f32 = 0.25;
pub const FAR: f32 = 4200.0;

pub struct ChaseCamera {
    pub mode: CameraMode,
    yaw: f32,
    eye: Vec3,
    shake: f32,
    initialised: bool,
}

fn car_pos3(car: &Car) -> Vec3 {
    vec3(car.pos.x, 0.0, car.pos.y)
}

fn angle_diff(a: f32, b: f32) -> f32 {
    let mut d = (a - b) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    d
}

impl ChaseCamera {
    pub fn new() -> Self {
        ChaseCamera {
            mode: CameraMode::Chase,
            yaw: 0.0,
            eye: Vec3::ZERO,
            shake: 0.0,
            initialised: false,
        }
    }

    pub fn snap(&mut self) {
        self.initialised = false;
    }

    pub fn update(&mut self, car: &Car, dt: f32, time: f32, aspect: f32) -> View {
        if !self.initialised {
            self.yaw = car.heading;
            self.initialised = true;
            self.eye = Vec3::ZERO;
        }
        // The camera swings round after the car, which sells the slides.
        self.yaw += angle_diff(car.heading, self.yaw) * (dt * 5.0).min(1.0);
        self.shake = self.shake.max(car.impact).max(0.0) - dt * 1.5;
        self.shake = self.shake.max(0.0);

        let speed = car.speed();
        let base = car_pos3(car);
        let fwd = vec3(self.yaw.cos(), 0.0, self.yaw.sin());
        let car_fwd = vec3(car.heading.cos(), 0.0, car.heading.sin());
        let (eye, target, fov_deg) = match self.mode {
            CameraMode::Chase => {
                let dist = 7.5 + speed * 0.015;
                let eye = base - fwd * dist + Vec3::Y * 2.3;
                (eye, base + fwd * 6.0 + Vec3::Y * 0.9, 62.0 + speed * 0.10)
            }
            CameraMode::Far => {
                let dist = 13.0 + speed * 0.02;
                let eye = base - fwd * dist + Vec3::Y * 4.2;
                (eye, base + fwd * 8.0 + Vec3::Y * 0.8, 58.0 + speed * 0.08)
            }
            CameraMode::Cockpit => {
                let eye = base + car_fwd * 0.35 + Vec3::Y * 1.1;
                (
                    eye,
                    eye + car_fwd * 20.0 - Vec3::Y * 0.9,
                    72.0 + speed * 0.06,
                )
            }
        };
        // Smooth the eye a touch in chase modes (not in the cockpit).
        let eye = if self.mode == CameraMode::Cockpit || self.eye == Vec3::ZERO {
            eye
        } else {
            self.eye.lerp(eye, (dt * 14.0).min(1.0))
        };
        self.eye = eye;
        let shake = if self.shake > 0.0 {
            vec3(
                (time * 61.0).sin(),
                (time * 47.0).sin(),
                (time * 53.0).cos(),
            ) * self.shake
                * 0.12
        } else {
            Vec3::ZERO
        };
        let eye = eye + shake;
        let fov = fov_deg.min(85.0).to_radians();
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let proj = Mat4::perspective_rh_gl(fov, aspect, NEAR, FAR);
        View {
            view_proj: proj * view,
            eye,
            forward: (target - eye).normalize(),
            tan_half_fov: (fov * 0.5).tan(),
            aspect,
            far: FAR,
        }
    }
}

/// Slow orbit used behind the title screen.
pub fn orbit_view(centre: Vec3, time: f32, aspect: f32) -> View {
    let a = time * 0.08;
    let eye = centre
        + vec3(
            a.cos() * 38.0,
            9.0 + (time * 0.2).sin() * 2.0,
            a.sin() * 38.0,
        );
    let target = centre + Vec3::Y * 1.0;
    let fov = 50f32.to_radians();
    let view = Mat4::look_at_rh(eye, target, Vec3::Y);
    let proj = Mat4::perspective_rh_gl(fov, aspect, NEAR, FAR);
    View {
        view_proj: proj * view,
        eye,
        forward: (target - eye).normalize(),
        tan_half_fov: (fov * 0.5).tan(),
        aspect,
        far: FAR,
    }
}

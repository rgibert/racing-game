//! Procedural low-poly open-wheel car. Local frame: +x forward, +y up,
//! +z right; the origin sits on the ground between the axles.

use super::mesh::{MeshBuilder, Rgb, mat};
use crate::car::CarClass;
use macroquad::math::{Vec3, vec3};

#[derive(Clone, Copy, Debug)]
pub struct Livery {
    pub primary: Rgb,
    pub secondary: Rgb,
    pub helmet: Rgb,
}

pub const LIVERIES: [Livery; 8] = [
    Livery {
        primary: Rgb(200, 20, 28),
        secondary: Rgb(245, 245, 245),
        helmet: Rgb(250, 210, 20),
    },
    Livery {
        primary: Rgb(20, 60, 170),
        secondary: Rgb(250, 200, 20),
        helmet: Rgb(240, 240, 240),
    },
    Livery {
        primary: Rgb(10, 120, 70),
        secondary: Rgb(235, 235, 235),
        helmet: Rgb(30, 30, 30),
    },
    Livery {
        primary: Rgb(245, 120, 10),
        secondary: Rgb(20, 70, 160),
        helmet: Rgb(245, 245, 245),
    },
    Livery {
        primary: Rgb(170, 175, 182),
        secondary: Rgb(25, 25, 28),
        helmet: Rgb(0, 160, 160),
    },
    Livery {
        primary: Rgb(90, 30, 140),
        secondary: Rgb(230, 180, 40),
        helmet: Rgb(230, 230, 230),
    },
    Livery {
        primary: Rgb(240, 210, 20),
        secondary: Rgb(20, 20, 20),
        helmet: Rgb(200, 30, 30),
    },
    Livery {
        primary: Rgb(0, 150, 160),
        secondary: Rgb(240, 80, 150),
        helmet: Rgb(250, 250, 250),
    },
];

pub struct WheelLayout {
    pub front_x: f32,
    pub rear_x: f32,
    pub track_half: f32,
    pub front_radius: f32,
    pub rear_radius: f32,
    pub front_width: f32,
    pub rear_width: f32,
}

pub fn wheel_layout(class: CarClass) -> WheelLayout {
    match class {
        CarClass::Formula => WheelLayout {
            front_x: 1.85,
            rear_x: -1.75,
            track_half: 0.82,
            front_radius: 0.36,
            rear_radius: 0.36,
            front_width: 0.30,
            rear_width: 0.40,
        },
        CarClass::Indy => WheelLayout {
            front_x: 1.6,
            rear_x: -1.45,
            track_half: 0.80,
            front_radius: 0.33,
            rear_radius: 0.35,
            front_width: 0.28,
            rear_width: 0.38,
        },
    }
}

const CARBON: Rgb = Rgb(28, 28, 32);
const DARK: Rgb = Rgb(45, 45, 50);

pub fn build_body(class: CarClass, livery: Livery) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let p = livery.primary.with(mat::GLOSS);
    let s = livery.secondary.with(mat::GLOSS);
    let carbon = CARBON.with(mat::PLAIN);
    let dark = DARK.with(mat::PLAIN);
    let wl = wheel_layout(class);
    let indy = class == CarClass::Indy;
    let nose_len = if indy { 0.3 } else { 0.0 };

    // Floor / plank.
    m.taper(
        -2.0,
        (0.72, 0.11, 0.15),
        1.3,
        (0.62, 0.11, 0.15),
        0.0,
        carbon,
    );
    // Nose cone and tip.
    m.taper(
        1.45,
        (0.30, 0.20, 0.62),
        3.0 + nose_len,
        (0.12, 0.22, 0.38),
        0.0,
        p,
    );
    m.taper(
        3.0 + nose_len,
        (0.12, 0.22, 0.38),
        3.25 + nose_len,
        (0.06, 0.24, 0.31),
        0.0,
        s,
    );
    // Nose stripe.
    m.taper(
        1.6,
        (0.06, 0.61, 0.625),
        3.0 + nose_len,
        (0.04, 0.375, 0.39),
        0.0,
        s,
    );
    // Monocoque around the cockpit.
    m.taper(-0.7, (0.44, 0.12, 0.74), 1.45, (0.30, 0.20, 0.62), 0.0, p);
    // Cockpit opening + driver.
    m.cuboid(
        vec3(-0.35, 0.70, -0.27),
        vec3(0.75, 0.755, 0.27),
        Rgb(15, 15, 18).with(mat::PLAIN),
    );
    m.cuboid(
        vec3(-0.15, 0.72, -0.15),
        vec3(0.22, 1.0, 0.15),
        livery.helmet.with(mat::GLOSS),
    );
    m.cuboid(
        vec3(0.21, 0.86, -0.12),
        vec3(0.225, 0.93, 0.12),
        Rgb(20, 20, 25).with(mat::GLOSS),
    );
    // Sidepods, with dark intakes.
    for side in [-1.0f32, 1.0] {
        m.taper(
            -1.5,
            (0.10, 0.12, 0.36),
            0.75,
            (0.26, 0.12, 0.62),
            side * 0.68,
            p,
        );
        m.cuboid(
            vec3(0.75, 0.2, side * 0.68 - 0.22),
            vec3(0.78, 0.58, side * 0.68 + 0.22),
            carbon,
        );
        // Livery flash along the pod.
        m.taper(
            -1.2,
            (0.11, 0.30, 0.37),
            0.6,
            (0.25, 0.50, 0.60),
            side * 0.69,
            s,
        );
    }
    // Engine cover, airbox and fin.
    m.taper(-2.15, (0.16, 0.14, 0.48), -0.7, (0.44, 0.12, 0.92), 0.0, p);
    m.taper(-0.95, (0.15, 0.70, 0.98), -0.3, (0.12, 0.70, 1.08), 0.0, s);
    m.cuboid(vec3(-0.32, 0.88, -0.09), vec3(-0.28, 1.04, 0.09), carbon);
    m.taper(-2.1, (0.02, 0.48, 0.92), -0.95, (0.02, 0.70, 1.02), 0.0, s);
    // Diffuser.
    m.taper(
        -2.45,
        (0.62, 0.12, 0.34),
        -1.95,
        (0.62, 0.11, 0.16),
        0.0,
        carbon,
    );

    // Front wing: main plane, flap and endplates.
    let fx = 2.75 + nose_len;
    let fw = if indy { 1.0 } else { 0.98 };
    m.cuboid(vec3(fx, 0.07, -fw), vec3(fx + 0.5, 0.12, fw), s);
    m.hexa(
        [
            vec3(fx, 0.13, -fw),
            vec3(fx + 0.28, 0.13, -fw),
            vec3(fx + 0.28, 0.13, fw),
            vec3(fx, 0.13, fw),
            vec3(fx - 0.02, 0.25, -fw),
            vec3(fx + 0.12, 0.17, -fw),
            vec3(fx + 0.12, 0.17, fw),
            vec3(fx - 0.02, 0.25, fw),
        ],
        p,
    );
    for side in [-1.0f32, 1.0] {
        m.cuboid(
            vec3(fx - 0.05, 0.05, side * fw - 0.025),
            vec3(fx + 0.55, 0.32, side * fw + 0.025),
            p,
        );
    }

    // Rear wing.
    let rw = if indy { 0.58 } else { 0.62 };
    let rx = -2.6;
    m.cuboid(vec3(rx, 0.78, -rw), vec3(rx + 0.42, 0.86, rw), s);
    m.hexa(
        [
            vec3(rx - 0.02, 0.88, -rw),
            vec3(rx + 0.25, 0.88, -rw),
            vec3(rx + 0.25, 0.88, rw),
            vec3(rx - 0.02, 0.88, rw),
            vec3(rx - 0.04, 1.0, -rw),
            vec3(rx + 0.08, 0.95, -rw),
            vec3(rx + 0.08, 0.95, rw),
            vec3(rx - 0.04, 1.0, rw),
        ],
        p,
    );
    for side in [-1.0f32, 1.0] {
        m.cuboid(
            vec3(rx - 0.12, 0.34, side * rw - 0.025),
            vec3(rx + 0.55, 1.02, side * rw + 0.025),
            p,
        );
    }
    m.cuboid(
        vec3(rx + 0.15, 0.3, -0.03),
        vec3(rx + 0.3, 0.8, 0.03),
        carbon,
    );
    // Rain light.
    m.cuboid(
        vec3(-2.48, 0.32, -0.06),
        vec3(-2.44, 0.40, 0.06),
        Rgb(90, 10, 10).with(mat::PLAIN),
    );

    // Cockpit protection: halo (Formula) or aeroscreen (Indy).
    if indy {
        let glass = Rgb(30, 40, 52).with(mat::GLOSS);
        m.hexa(
            [
                vec3(-0.35, 0.74, -0.38),
                vec3(0.78, 0.70, -0.30),
                vec3(0.78, 0.70, 0.30),
                vec3(-0.35, 0.74, 0.38),
                vec3(-0.30, 1.04, -0.34),
                vec3(0.30, 1.04, -0.28),
                vec3(0.30, 1.04, 0.28),
                vec3(-0.30, 1.04, 0.34),
            ],
            glass,
        );
        // Re-draw the helmet top poking through the open roof.
        m.cuboid(
            vec3(-0.12, 1.0, -0.13),
            vec3(0.18, 1.045, 0.13),
            livery.helmet.with(mat::GLOSS),
        );
    } else {
        let h = carbon;
        let t = 0.055;
        let front = vec3(0.85, 0.70, 0.0);
        let top = vec3(0.55, 0.98, 0.0);
        m.rod(front, top, t, h);
        let mut prev_l = top;
        let mut prev_r = top;
        for (x, y, z) in [(0.25, 0.98, 0.30), (-0.25, 0.94, 0.34), (-0.45, 0.74, 0.36)] {
            let l = vec3(x, y, -z);
            let r = vec3(x, y, z);
            m.rod(prev_l, l, t, h);
            m.rod(prev_r, r, t, h);
            prev_l = l;
            prev_r = r;
        }
    }

    // Suspension arms to each hub.
    for (x, body_x) in [
        (wl.front_x, wl.front_x - 0.3),
        (wl.rear_x, wl.rear_x + 0.35),
    ] {
        for side in [-1.0f32, 1.0] {
            let hub = vec3(x, 0.34, side * (wl.track_half - 0.12));
            let body_w = if x > 0.0 { 0.2 } else { 0.25 };
            m.rod(
                vec3(body_x, 0.45, side * body_w),
                hub + vec3(0.0, 0.08, 0.0),
                0.04,
                dark,
            );
            m.rod(
                vec3(body_x + 0.35, 0.25, side * body_w),
                hub - vec3(0.0, 0.08, 0.0),
                0.04,
                dark,
            );
            m.rod(
                vec3(body_x - 0.35, 0.25, side * body_w),
                hub - vec3(0.0, 0.08, 0.0),
                0.04,
                dark,
            );
        }
    }
    m
}

/// Unit wheel: radius 1, width 1, axle along z. Scaled per axle at draw time.
pub fn build_wheel(compound: Rgb) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let tyre = Rgb(24, 24, 26).with(mat::PLAIN);
    let segs = 18;
    m.cylinder(Vec3::ZERO, Vec3::Z, 1.0, 0.5, segs, tyre, tyre);
    // Sidewall compound band + rim with spokes, on both faces.
    for side in [-1.0f32, 1.0] {
        let z = side * 0.505;
        let n = Vec3::Z * side;
        for i in 0..segs {
            let a0 = i as f32 / segs as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / segs as f32 * std::f32::consts::TAU;
            let ring = |a: f32, r: f32| vec3(a.cos() * r, a.sin() * r, z);
            let band = if i % 6 < 2 {
                Rgb(235, 235, 235)
            } else {
                compound
            };
            m.quad_n(
                [
                    ring(a0, 0.72),
                    ring(a1, 0.72),
                    ring(a1, 0.84),
                    ring(a0, 0.84),
                ],
                n,
                band.with(mat::PLAIN),
            );
            let rim = if i % 3 == 0 {
                Rgb(60, 60, 66)
            } else {
                Rgb(150, 152, 160)
            };
            m.quad_n(
                [
                    ring(a0, 0.12),
                    ring(a1, 0.12),
                    ring(a1, 0.62),
                    ring(a0, 0.62),
                ],
                n,
                rim.with(mat::GLOSS),
            );
        }
    }
    m
}

/// Soft blob shadow under the car (alpha computed in the shader).
pub fn build_shadow() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let (hx, hz) = (2.75, 1.15);
    let c = [0, 0, 0, mat::SHADOW];
    let corners = [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let idx: Vec<u16> = corners
        .iter()
        .map(|&(x, z)| m.vertex(vec3(x * hx, 0.095, z * hz), vec3(x, 0.0, z), c))
        .collect();
    m.tri(idx[0], idx[1], idx[2]);
    m.tri(idx[0], idx[2], idx[3]);
    m
}

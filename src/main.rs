//! Apex Racer — a lightweight open-wheel racing game.
//!
//! Rust + macroquad for the window, input and 2D overlay, with the 3D scene
//! drawn through raw miniquad from static GPU buffers. Designed to hold 60 FPS
//! on an M1 MacBook with 8 GB of RAM while using well under 200 MB.

mod ai;
mod camera;
mod car;
mod hud;
mod race;
mod render;
mod telemetry;
mod track;

use camera::{CameraMode, ChaseCamera, View, orbit_view};
use car::{Car, CarClass, CarInput};
use hud::{Minimap, text, text_centered, ui_scale};
use macroquad::miniquad::conf::Platform;
use macroquad::prelude::*;
use race::{Difficulty, Phase, Race, RaceConfig, RaceEvent};
use render::car_model::{self, LIVERIES};
use render::mesh::Rgb;
use render::{FrameParams, GpuMesh, Renderer};
use telemetry::Telemetry;
use track::Track;

fn window_conf() -> Conf {
    Conf {
        window_title: "Apex Racer".to_owned(),
        window_width: 1280,
        window_height: 800,
        high_dpi: true,
        sample_count: std::env::var("APEX_MSAA")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4),
        window_resizable: true,
        platform: Platform {
            swap_interval: Some(1),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn main() {
    // Telemetry first, so panics during start-up are reported too.
    let telemetry = Telemetry::init();
    if std::env::args().any(|a| a == "--sentry-test") {
        println!("{}", telemetry.status.describe());
        let ok = telemetry.self_test();
        if ok {
            println!(
                "Test event and transaction handed to Sentry. Check the apex-racer project for"
            );
            println!(
                "an issue named \"Apex Racer Sentry self-test\" (delivery isn't confirmed here)."
            );
        } else {
            println!("Nothing sent.");
        }
        std::process::exit(if ok { 0 } else { 1 });
    }
    macroquad::Window::from_config(window_conf(), run(telemetry));
}

/// GPU-side assets.
struct Assets {
    world: Vec<GpuMesh>,
    sky: GpuMesh,
    light: GpuMesh,
    start_lights: Vec<Vec3>,
    /// [class][livery]
    bodies: Vec<Vec<GpuMesh>>,
    wheel: GpuMesh,
    shadow: GpuMesh,
}

struct Menu {
    selected: usize,
    class: CarClass,
    laps: i32,
    opponents: usize,
    difficulty: Difficulty,
}

const LAP_CHOICES: [i32; 5] = [1, 3, 5, 10, 20];

enum Screen {
    Menu,
    Race { paused: bool },
}

struct Game {
    track: Track,
    assets: Assets,
    renderer: Renderer,
    telemetry: Telemetry,
    minimap: Minimap,
    menu: Menu,
    screen: Screen,
    race: Race,
    camera: ChaseCamera,
    steer: f32,
    show_fps: bool,
    seed: u64,
    toast: Option<(String, f32)>,
    dev: DevOptions,
}

/// Developer / attract-mode switches, read from the environment:
/// `APEX_DEMO=1` starts a race straight away with the AI driving your car,
/// `APEX_CAMERA=chase|far|cockpit`, and `APEX_SHOT=out.png APEX_SHOT_AT=8`
/// saves a screenshot after that many seconds and exits.
struct DevOptions {
    demo: bool,
    shot: Option<(String, f32)>,
    camera: Option<CameraMode>,
    /// Bird's-eye debug view of the whole circuit.
    top: bool,
    laps: Option<i32>,
}

impl DevOptions {
    fn from_env() -> DevOptions {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        DevOptions {
            demo: var("APEX_DEMO").is_some_and(|v| v != "0"),
            shot: var("APEX_SHOT").map(|p| {
                (
                    p,
                    var("APEX_SHOT_AT")
                        .and_then(|t| t.parse().ok())
                        .unwrap_or(5.0),
                )
            }),
            top: var("APEX_CAMERA").is_some_and(|c| c == "top"),
            laps: var("APEX_LAPS")
                .and_then(|l| l.parse().ok())
                .filter(|&l| l > 0),
            camera: var("APEX_CAMERA").and_then(|c| match c.as_str() {
                "far" => Some(CameraMode::Far),
                "cockpit" => Some(CameraMode::Cockpit),
                "chase" => Some(CameraMode::Chase),
                _ => None,
            }),
        }
    }
}

fn class_index(c: CarClass) -> usize {
    match c {
        CarClass::Formula => 0,
        CarClass::Indy => 1,
    }
}

async fn run(telemetry: Telemetry) {
    // Show something while the world builds.
    clear_background(Color::new(0.05, 0.06, 0.09, 1.0));
    text_centered(
        "APEX RACER",
        screen_width() / 2.0,
        screen_height() / 2.0 - 20.0,
        64.0,
        WHITE,
    );
    text_centered(
        "building circuit...",
        screen_width() / 2.0,
        screen_height() / 2.0 + 30.0,
        28.0,
        GRAY,
    );
    next_frame().await;

    let load = telemetry.transaction("game.load", "game.load");
    let span = load.child("track.build", "Build track + racing line");
    let track = Track::lakeside_park();
    span.set_data("track.length_m", track.length as f64);
    span.finish();

    let span = load.child("world.build", "Generate scenery meshes");
    let world = render::world::build(&track);
    span.set_data("chunks", world.chunks.len() as f64);
    span.set_data(
        "vertices",
        world.chunks.iter().map(|c| c.vertices.len()).sum::<usize>() as f64,
    );
    span.finish();

    let span = load.child("gpu.upload", "Upload static buffers");
    let (renderer, assets) = {
        let InternalGlContext {
            quad_context: ctx, ..
        } = unsafe { get_internal_gl() };
        let renderer = match Renderer::new(ctx) {
            Ok(r) => r,
            Err(e) => {
                telemetry.capture_error(&e);
                panic!("{e}");
            }
        };
        let bodies = [CarClass::Formula, CarClass::Indy]
            .iter()
            .map(|&c| {
                LIVERIES
                    .iter()
                    .map(|&l| GpuMesh::upload(ctx, &car_model::build_body(c, l)))
                    .collect()
            })
            .collect();
        let assets = Assets {
            world: world
                .chunks
                .iter()
                .map(|c| GpuMesh::upload(ctx, c))
                .collect(),
            sky: GpuMesh::upload(ctx, &world.sky),
            light: GpuMesh::upload(ctx, &world.light),
            start_lights: world.start_lights.clone(),
            bodies,
            wheel: GpuMesh::upload(ctx, &car_model::build_wheel(Rgb(210, 30, 30))),
            shadow: GpuMesh::upload(ctx, &car_model::build_shadow()),
        };
        (renderer, assets)
    };
    span.finish();
    drop(world);
    load.finish();

    let menu = Menu {
        selected: 4,
        class: CarClass::Formula,
        laps: 3,
        opponents: 7,
        difficulty: Difficulty::Medium,
    };
    let race = Race::new(&track, &config(&menu, 1));
    let mut game = Game {
        minimap: Minimap::new(&track),
        track,
        assets,
        renderer,
        telemetry,
        menu,
        screen: Screen::Menu,
        race,
        camera: ChaseCamera::new(),
        steer: 0.0,
        show_fps: false,
        seed: 1,
        toast: None,
        dev: DevOptions::from_env(),
    };
    game.telemetry.breadcrumb("game", "loaded");
    if let Some(laps) = game.dev.laps {
        game.menu.laps = laps;
    }
    if let Some(mode) = game.dev.camera {
        game.camera.mode = mode;
    }
    if game.dev.demo {
        game.start_race();
    }
    let started = get_time();

    loop {
        let dt = get_frame_time().min(0.1);
        let time = get_time();
        let frame_tx = game.telemetry.frame(time, dt as f64);
        frame_tx.set_tag(
            "screen",
            if matches!(game.screen, Screen::Menu) {
                "menu"
            } else {
                "race"
            },
        );

        let span = frame_tx.child("game.update", "Input + simulation");
        game.update(dt);
        span.finish();

        let span = frame_tx.child("render.scene", "3D scene");
        let view = game.view(dt, time as f32);
        game.draw_scene(&view, time as f32);
        span.set_data("draw_calls", game.renderer.draw_calls as f64);
        span.finish();

        let span = frame_tx.child("render.hud", "2D overlay");
        game.draw_overlay();
        span.finish();
        frame_tx.finish();

        if let Some((path, at)) = &game.dev.shot
            && get_time() - started >= *at as f64
        {
            get_screen_data().export_png(path);
            println!(
                "saved {path} ({} draw calls, {} fps)",
                game.renderer.draw_calls,
                get_fps()
            );
            std::process::exit(0);
        }
        next_frame().await;
    }
}

fn config(menu: &Menu, seed: u64) -> RaceConfig {
    RaceConfig {
        class: menu.class,
        laps: menu.laps,
        opponents: menu.opponents,
        difficulty: menu.difficulty,
        seed,
    }
}

impl Game {
    fn new_race(&mut self) {
        self.seed = self.seed.wrapping_add(1);
        self.race = Race::new(&self.track, &config(&self.menu, self.seed));
        if self.dev.demo {
            self.race.set_player_autopilot();
        }
        self.camera.snap();
        self.steer = 0.0;
    }

    fn start_race(&mut self) {
        self.new_race();
        self.screen = Screen::Race { paused: false };
        self.telemetry
            .set_context_tag("car_class", self.menu.class.label());
        self.telemetry.breadcrumb(
            "race",
            &format!(
                "start: {} laps, {} opponents, {}",
                self.menu.laps,
                self.menu.opponents,
                self.menu.difficulty.label()
            ),
        );
    }

    fn player_input(&mut self, dt: f32) -> CarInput {
        let left = is_key_down(KeyCode::Left) || is_key_down(KeyCode::A);
        let right = is_key_down(KeyCode::Right) || is_key_down(KeyCode::D);
        let target = (right as i32 - left as i32) as f32;
        // Ramp keyboard steering so it behaves like a (fast) wheel.
        let rate = if target == 0.0 {
            6.0
        } else if target * self.steer < 0.0 {
            7.0
        } else {
            3.2
        };
        self.steer += (target - self.steer).clamp(-rate * dt, rate * dt);
        CarInput {
            throttle: if is_key_down(KeyCode::Up) || is_key_down(KeyCode::W) {
                1.0
            } else {
                0.0
            },
            brake: if is_key_down(KeyCode::Down)
                || is_key_down(KeyCode::S)
                || is_key_down(KeyCode::Space)
            {
                1.0
            } else {
                0.0
            },
            steer: self.steer,
        }
    }

    fn update(&mut self, dt: f32) {
        if is_key_pressed(KeyCode::F3) {
            self.show_fps = !self.show_fps;
        }
        if let Some((_, t)) = &mut self.toast {
            *t -= dt;
            if *t <= 0.0 {
                self.toast = None;
            }
        }
        match self.screen {
            Screen::Menu => self.update_menu(),
            Screen::Race { paused } => self.update_race(dt, paused),
        }
    }

    fn update_menu(&mut self) {
        let items = 5;
        if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) {
            self.menu.selected = (self.menu.selected + items - 1) % items;
        }
        if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) {
            self.menu.selected = (self.menu.selected + 1) % items;
        }
        let dir = if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) {
            1
        } else if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) {
            -1
        } else {
            0
        };
        let mut changed = false;
        if dir != 0 {
            changed = true;
            match self.menu.selected {
                0 => {
                    self.menu.class = match self.menu.class {
                        CarClass::Formula => CarClass::Indy,
                        CarClass::Indy => CarClass::Formula,
                    }
                }
                1 => {
                    let i = LAP_CHOICES
                        .iter()
                        .position(|&l| l == self.menu.laps)
                        .unwrap_or(1) as i32;
                    let i = (i + dir).rem_euclid(LAP_CHOICES.len() as i32) as usize;
                    self.menu.laps = LAP_CHOICES[i];
                }
                2 => {
                    self.menu.opponents = (self.menu.opponents as i32 + dir).rem_euclid(8) as usize
                }
                3 => {
                    self.menu.difficulty = match (self.menu.difficulty, dir > 0) {
                        (Difficulty::Easy, true) => Difficulty::Medium,
                        (Difficulty::Medium, true) => Difficulty::Hard,
                        (Difficulty::Hard, true) => Difficulty::Easy,
                        (Difficulty::Easy, false) => Difficulty::Hard,
                        (Difficulty::Medium, false) => Difficulty::Easy,
                        (Difficulty::Hard, false) => Difficulty::Medium,
                    }
                }
                _ => changed = false,
            }
        }
        if changed {
            self.new_race();
        }
        if is_key_pressed(KeyCode::Enter)
            || is_key_pressed(KeyCode::KpEnter)
            || is_key_pressed(KeyCode::Space)
        {
            self.start_race();
        }
        if is_key_pressed(KeyCode::Escape) {
            std::process::exit(0);
        }
    }

    fn update_race(&mut self, dt: f32, paused: bool) {
        if paused {
            if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Enter) {
                self.screen = Screen::Race { paused: false };
            } else if is_key_pressed(KeyCode::R) {
                self.start_race();
            } else if is_key_pressed(KeyCode::Q) {
                self.screen = Screen::Menu;
                self.new_race();
            }
            return;
        }
        let finished = matches!(self.race.phase, Phase::Finished { .. });
        if is_key_pressed(KeyCode::Escape) && !finished {
            self.screen = Screen::Race { paused: true };
            return;
        }
        if finished && self.results_visible() {
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Escape) {
                self.screen = Screen::Menu;
                self.new_race();
                return;
            }
            if is_key_pressed(KeyCode::R) {
                self.start_race();
                return;
            }
        }
        if is_key_pressed(KeyCode::C) {
            self.camera.mode = self.camera.mode.next();
        }
        if is_key_pressed(KeyCode::R)
            && !finished
            && !matches!(self.race.phase, Phase::Countdown { .. })
        {
            let p = self.race.player;
            let track = &self.track;
            self.race.entrants[p].car.reset_to_track(track);
            self.camera.snap();
        }
        let input = self.player_input(dt);
        self.race.update(&self.track, dt, input);
        for ev in std::mem::take(&mut self.race.events) {
            match ev {
                RaceEvent::LightsOut => self.telemetry.breadcrumb("race", "lights out"),
                RaceEvent::LapCompleted {
                    entrant,
                    lap,
                    time,
                    best,
                } if entrant == self.race.player => {
                    let msg = format!(
                        "Lap {lap}: {}{}",
                        race::format_time(time),
                        if best { "  (personal best)" } else { "" }
                    );
                    self.telemetry.breadcrumb("race", &msg);
                    self.toast = Some((msg, 3.0));
                }
                RaceEvent::Finished { entrant, position } if entrant == self.race.player => {
                    self.telemetry
                        .breadcrumb("race", &format!("finished P{position}"));
                }
                _ => {}
            }
        }
    }

    fn minimap_centre(&self) -> Vec3 {
        let pts = self.track.outline(10);
        let c = pts.iter().fold(Vec2::ZERO, |a, &b| a + b) / pts.len() as f32;
        vec3(c.x, 0.0, c.y)
    }

    fn results_visible(&self) -> bool {
        match self.race.phase {
            Phase::Finished { at } => self.race.elapsed - at > 2.0,
            _ => false,
        }
    }

    fn view(&mut self, dt: f32, time: f32) -> View {
        let aspect = screen_width() / screen_height().max(1.0);
        if self.dev.top {
            let c = self.minimap_centre();
            let eye = c + vec3(0.0, 1100.0, 700.0);
            let fov = 60f32.to_radians();
            let view = Mat4::look_at_rh(eye, c, Vec3::Y);
            return View {
                view_proj: Mat4::perspective_rh_gl(fov, aspect, camera::NEAR, camera::FAR) * view,
                eye,
                forward: (c - eye).normalize(),
                tan_half_fov: (fov * 0.5).tan(),
                aspect,
                far: camera::FAR,
            };
        }
        match self.screen {
            Screen::Menu => {
                let p = self.race.player().car.pos;
                orbit_view(vec3(p.x, 0.0, p.y), time, aspect)
            }
            Screen::Race { paused } => {
                let car = &self.race.player().car;
                self.camera
                    .update(car, if paused { 0.0 } else { dt }, time, aspect)
            }
        }
    }

    fn draw_scene(&mut self, view: &View, time: f32) {
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let ctx = gl.quad_context;
        let r = &mut self.renderer;
        r.begin(
            ctx,
            FrameParams {
                view_proj: view.view_proj,
                cam_pos: view.eye,
                cam_forward: view.forward,
                tan_half_fov: view.tan_half_fov,
                aspect: view.aspect,
                far: view.far,
                time,
            },
        );
        // Sky dome follows the camera.
        r.draw(
            ctx,
            &self.assets.sky,
            Mat4::from_translation(view.eye),
            Vec4::ZERO,
        );
        for chunk in &self.assets.world {
            r.draw_static(ctx, chunk);
        }

        // Start lights: red when lit, dark otherwise.
        let lit = self.race.lights_lit();
        for (k, p) in self.assets.start_lights.iter().enumerate() {
            let tint = if k < lit {
                vec4(1.0, 0.08, 0.05, 2.0)
            } else {
                vec4(0.12, 0.02, 0.02, 2.0)
            };
            let t = self.track.samples[0].tangent;
            let m = Mat4::from_translation(*p) * Mat4::from_rotation_y(-t.y.atan2(t.x));
            r.draw(ctx, &self.assets.light, m, tint);
        }

        // Cars.
        let class = class_index(self.race.class);
        let wl = car_model::wheel_layout(self.race.class);
        for e in &self.race.entrants {
            let car = &e.car;
            let model = car_matrix(car);
            if !r.visible(model.transform_point3(Vec3::ZERO), 4.0) {
                continue;
            }
            r.draw(
                ctx,
                &self.assets.bodies[class][e.livery % LIVERIES.len()],
                model,
                Vec4::ZERO,
            );
            for (x, radius, width, steer) in [
                (wl.front_x, wl.front_radius, wl.front_width, car.steer_angle),
                (wl.rear_x, wl.rear_radius, wl.rear_width, 0.0),
            ] {
                for side in [-1.0f32, 1.0] {
                    let z = side * (wl.track_half + width * 0.5 - 0.1);
                    let m = model
                        * Mat4::from_translation(vec3(x, radius, z))
                        * Mat4::from_rotation_y(-steer)
                        * Mat4::from_rotation_z(-car.wheel_spin)
                        * Mat4::from_scale(vec3(radius, radius, width));
                    r.draw(ctx, &self.assets.wheel, m, Vec4::ZERO);
                }
            }
        }
        // Soft shadows last (alpha blended, no depth write).
        r.set_blended(ctx, true);
        for e in &self.race.entrants {
            let model = car_matrix(&e.car);
            if r.visible(model.transform_point3(Vec3::ZERO), 4.0) {
                r.draw(ctx, &self.assets.shadow, model, Vec4::ZERO);
            }
        }
        r.set_blended(ctx, false);
        r.end(ctx);
    }

    fn draw_overlay(&self) {
        match self.screen {
            Screen::Menu => self.draw_menu(),
            Screen::Race { paused } => {
                let label = match self.camera.mode {
                    CameraMode::Chase => "chase",
                    CameraMode::Far => "far",
                    CameraMode::Cockpit => "cockpit",
                };
                hud::draw_race_hud(&self.race, &self.minimap, self.show_fps, label);
                if let Some((msg, t)) = &self.toast {
                    let s = ui_scale();
                    let a = t.min(1.0);
                    text_centered(
                        msg,
                        screen_width() / 2.0,
                        screen_height() * 0.22,
                        34.0 * s,
                        Color::new(1.0, 1.0, 1.0, a),
                    );
                }
                if self.results_visible() {
                    let pos = self.race.position_of(self.race.player);
                    let title = match pos {
                        1 => "VICTORY!".to_string(),
                        2 | 3 => format!("PODIUM - P{pos}"),
                        _ => format!("FINISHED P{pos}"),
                    };
                    hud::draw_results(&self.race, &title);
                }
                if paused {
                    draw_pause();
                }
            }
        }
    }

    fn draw_menu(&self) {
        let s = ui_scale();
        let w = screen_width();
        let h = screen_height();
        draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.05, 0.25));
        text_centered("APEX RACER", w / 2.0, h * 0.16, 96.0 * s, WHITE);
        text_centered(
            &format!(
                "{} circuit  -  {:.2} km",
                self.track.name,
                self.track.length / 1000.0
            ),
            w / 2.0,
            h * 0.16 + 44.0 * s,
            26.0 * s,
            Color::new(0.9, 0.9, 0.95, 0.9),
        );

        let pw = 560.0 * s;
        let ph = 330.0 * s;
        let x = (w - pw) / 2.0;
        let y = h * 0.34;
        draw_rectangle(x, y, pw, ph, Color::new(0.04, 0.05, 0.08, 0.78));
        let rows: [(&str, String); 5] = [
            ("Car", self.menu.class.label().to_string()),
            ("Laps", self.menu.laps.to_string()),
            ("Opponents", self.menu.opponents.to_string()),
            ("AI difficulty", self.menu.difficulty.label().to_string()),
            ("", "START RACE".to_string()),
        ];
        for (i, (label, value)) in rows.iter().enumerate() {
            let ry = y + 52.0 * s + i as f32 * 52.0 * s;
            let sel = i == self.menu.selected;
            if sel {
                draw_rectangle(
                    x + 10.0 * s,
                    ry - 32.0 * s,
                    pw - 20.0 * s,
                    44.0 * s,
                    Color::new(0.85, 0.1, 0.1, 0.85),
                );
            }
            if label.is_empty() {
                text_centered(value, w / 2.0, ry, 34.0 * s, WHITE);
            } else {
                text(
                    label,
                    x + 28.0 * s,
                    ry,
                    28.0 * s,
                    Color::new(0.8, 0.8, 0.85, 1.0),
                );
                let v = if sel {
                    format!("<  {value}  >")
                } else {
                    value.clone()
                };
                text(&v, x + 220.0 * s, ry, 28.0 * s, WHITE);
            }
        }
        text_centered(
            self.menu.class.blurb(),
            w / 2.0,
            y + ph - 18.0 * s,
            22.0 * s,
            Color::new(1.0, 0.85, 0.4, 1.0),
        );

        let help = [
            "Drive: W/Up throttle, S/Down brake, A/D or Left/Right steer",
            "C camera   R reset car   Esc pause   F3 FPS",
            "Menu: Up/Down select, Left/Right change, Enter start",
        ];
        for (i, line) in help.iter().enumerate() {
            text_centered(
                line,
                w / 2.0,
                h * 0.34 + ph + 40.0 * s + i as f32 * 28.0 * s,
                22.0 * s,
                Color::new(1.0, 1.0, 1.0, 0.8),
            );
        }
        text(
            self.telemetry.status.describe(),
            14.0 * s,
            h - 14.0 * s,
            18.0 * s,
            Color::new(1.0, 1.0, 1.0, 0.5),
        );
    }
}

fn draw_pause() {
    let s = ui_scale();
    let w = screen_width();
    let h = screen_height();
    draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.55));
    text_centered("PAUSED", w / 2.0, h * 0.4, 80.0 * s, WHITE);
    text_centered(
        "[Esc] resume    [R] restart    [Q] quit to menu",
        w / 2.0,
        h * 0.4 + 60.0 * s,
        26.0 * s,
        Color::new(1.0, 1.0, 1.0, 0.85),
    );
}

fn car_matrix(car: &Car) -> Mat4 {
    let f = vec3(car.heading.cos(), 0.0, car.heading.sin());
    let r = vec3(-car.heading.sin(), 0.0, car.heading.cos());
    Mat4::from_cols(
        f.extend(0.0),
        Vec3::Y.extend(0.0),
        r.extend(0.0),
        vec3(car.pos.x, 0.0, car.pos.y).extend(1.0),
    )
}

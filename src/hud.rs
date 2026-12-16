//! 2D overlay: timing, standings tower, speed/gear/RPM, minimap, messages.

use crate::car::Car;
use crate::race::{Gap, Phase, Race, format_time};
use crate::render::car_model::LIVERIES;
use crate::track::Track;
use macroquad::prelude::*;

pub fn ui_scale() -> f32 {
    (screen_height() / 800.0).clamp(0.6, 2.5)
}

fn panel(x: f32, y: f32, w: f32, h: f32) {
    draw_rectangle(x, y, w, h, Color::new(0.04, 0.05, 0.08, 0.72));
}

pub fn text(s: &str, x: f32, y: f32, size: f32, color: Color) {
    draw_text(s, x, y, size, color);
}

pub fn text_centered(s: &str, cx: f32, y: f32, size: f32, color: Color) {
    let m = measure_text(s, None, size as u16, 1.0);
    draw_text(s, cx - m.width / 2.0, y, size, color);
}

fn livery_color(i: usize) -> Color {
    let c = LIVERIES[i % LIVERIES.len()].primary;
    Color::from_rgba(c.0, c.1, c.2, 255)
}

pub struct Minimap {
    points: Vec<Vec2>,
    lo: Vec2,
    hi: Vec2,
}

impl Minimap {
    pub fn new(track: &Track) -> Minimap {
        let points = track.outline(6);
        let lo = points.iter().fold(Vec2::splat(f32::MAX), |a, &b| a.min(b));
        let hi = points.iter().fold(Vec2::splat(f32::MIN), |a, &b| a.max(b));
        Minimap { points, lo, hi }
    }

    fn map(&self, p: Vec2, x: f32, y: f32, size: f32) -> Vec2 {
        let span = (self.hi - self.lo).max_element();
        let off = (Vec2::splat(span) - (self.hi - self.lo)) * 0.5;
        let n = (p - self.lo + off) / span;
        vec2(x + n.x * size, y + n.y * size)
    }

    pub fn draw(&self, race: &Race, x: f32, y: f32, size: f32) {
        panel(x - 10.0, y - 10.0, size + 20.0, size + 20.0);
        let n = self.points.len();
        for i in 0..n {
            let a = self.map(self.points[i], x, y, size);
            let b = self.map(self.points[(i + 1) % n], x, y, size);
            draw_line(
                a.x,
                a.y,
                b.x,
                b.y,
                5.0 * ui_scale(),
                Color::new(0.85, 0.85, 0.9, 0.9),
            );
        }
        let start = self.map(self.points[0], x, y, size);
        draw_rectangle(start.x - 3.0, start.y - 6.0, 6.0, 12.0, WHITE);
        for (i, e) in race.entrants.iter().enumerate() {
            if i == race.player {
                continue;
            }
            let p = self.map(e.car.pos, x, y, size);
            draw_circle(p.x, p.y, 4.5 * ui_scale(), livery_color(e.livery));
        }
        let p = self.map(race.player().car.pos, x, y, size);
        draw_circle(p.x, p.y, 7.0 * ui_scale(), WHITE);
        draw_circle(p.x, p.y, 5.0 * ui_scale(), livery_color(0));
    }
}

pub fn draw_race_hud(race: &Race, minimap: &Minimap, show_fps: bool, camera_label: &str) {
    let s = ui_scale();
    let w = screen_width();
    let h = screen_height();
    let me = race.player();
    let pos = race.position_of(race.player);
    let total = race.entrants.len();

    // --- Position + lap, top left.
    panel(16.0 * s, 16.0 * s, 230.0 * s, 92.0 * s);
    text("POS", 28.0 * s, 40.0 * s, 20.0 * s, GRAY);
    text(
        &format!("{pos}/{total}"),
        28.0 * s,
        92.0 * s,
        56.0 * s,
        WHITE,
    );
    text("LAP", 140.0 * s, 40.0 * s, 20.0 * s, GRAY);
    let lap = me.lap.clamp(1, race.laps);
    text(
        &format!("{lap}/{}", race.laps),
        140.0 * s,
        92.0 * s,
        56.0 * s,
        WHITE,
    );

    // --- Standings tower.
    let row = 24.0 * s;
    let top = 124.0 * s;
    panel(16.0 * s, top, 230.0 * s, row * total as f32 + 12.0 * s);
    for (k, &idx) in race.order.iter().enumerate() {
        let e = &race.entrants[idx];
        let y = top + 6.0 * s + row * (k as f32 + 0.75);
        let col = if e.is_player() { YELLOW } else { WHITE };
        draw_rectangle(
            26.0 * s,
            y - 14.0 * s,
            5.0 * s,
            16.0 * s,
            livery_color(e.livery),
        );
        text(&format!("{:>2}", k + 1), 36.0 * s, y, 20.0 * s, col);
        text(&e.name, 66.0 * s, y, 20.0 * s, col);
        let gap = if k == 0 {
            if e.finish_time.is_some() {
                "FLAG".to_string()
            } else {
                "Leader".to_string()
            }
        } else {
            match race.gap_to_leader(idx) {
                Gap::Time(t) => format!("+{t:.1}"),
                Gap::Laps(l) => format!("+{l} LAP"),
            }
        };
        text(
            &gap,
            176.0 * s,
            y,
            18.0 * s,
            Color::new(0.8, 0.8, 0.85, 1.0),
        );
    }

    // --- Timing, top right.
    let tx = w - 270.0 * s;
    panel(tx, 16.0 * s, 254.0 * s, 112.0 * s);
    let (label, current) = if let Some(f) = me.finish_time {
        ("RACE", f)
    } else if race.clock < 0.0 || me.lap < 1 {
        ("TIME", 0.0)
    } else {
        ("TIME", race.clock - me.lap_start)
    };
    text(label, tx + 12.0 * s, 42.0 * s, 20.0 * s, GRAY);
    text(
        &format_time(current),
        tx + 90.0 * s,
        44.0 * s,
        32.0 * s,
        WHITE,
    );
    text("LAST", tx + 12.0 * s, 76.0 * s, 20.0 * s, GRAY);
    text(
        &me.last_lap
            .map(format_time)
            .unwrap_or_else(|| "-:--.---".into()),
        tx + 90.0 * s,
        76.0 * s,
        24.0 * s,
        WHITE,
    );
    text("BEST", tx + 12.0 * s, 108.0 * s, 20.0 * s, GRAY);
    text(
        &me.best_lap
            .map(format_time)
            .unwrap_or_else(|| "-:--.---".into()),
        tx + 90.0 * s,
        108.0 * s,
        24.0 * s,
        Color::new(0.75, 0.45, 1.0, 1.0),
    );

    // --- Speed / gear / RPM, bottom right.
    draw_dash(&me.car, w - 300.0 * s, h - 160.0 * s, s);

    // --- Minimap, bottom left.
    let size = 190.0 * s;
    minimap.draw(race, 26.0 * s, h - size - 26.0 * s, size);

    // --- Messages.
    if me.wrong_way > 1.0 && me.finish_time.is_none() {
        text_centered(
            "WRONG WAY",
            w / 2.0,
            h * 0.3,
            64.0 * s,
            Color::new(1.0, 0.25, 0.2, 1.0),
        );
    }
    match race.phase {
        Phase::Countdown { .. } => {
            let lit = race.lights_lit();
            draw_start_lights(lit, w / 2.0, h * 0.14, s);
            text_centered(
                "Get ready... go when the lights go out",
                w / 2.0,
                h * 0.14 + 70.0 * s,
                24.0 * s,
                WHITE,
            );
        }
        Phase::Racing if race.clock < 2.0 => {
            let a = (1.0 - race.clock / 2.0).clamp(0.0, 1.0);
            text_centered(
                "GO!",
                w / 2.0,
                h * 0.3,
                110.0 * s,
                Color::new(0.3, 1.0, 0.4, a),
            );
        }
        _ => {}
    }
    if me.lap == race.laps && me.finish_time.is_none() {
        text_centered(
            "FINAL LAP",
            w / 2.0,
            46.0 * s,
            32.0 * s,
            Color::new(1.0, 0.85, 0.2, 1.0),
        );
    }

    // --- Footer.
    let hint = format!("[C] camera: {camera_label}   [R] reset car   [Esc] pause");
    text(
        &hint,
        w / 2.0 - 190.0 * s,
        h - 14.0 * s,
        18.0 * s,
        Color::new(1.0, 1.0, 1.0, 0.55),
    );
    if show_fps {
        text(
            &format!("{} FPS", get_fps()),
            w - 110.0 * s,
            150.0 * s,
            22.0 * s,
            GREEN,
        );
    }
}

fn draw_start_lights(lit: usize, cx: f32, cy: f32, s: f32) {
    let spacing = 56.0 * s;
    panel(
        cx - 2.5 * spacing - 10.0 * s,
        cy - 34.0 * s,
        5.0 * spacing + 20.0 * s,
        68.0 * s,
    );
    for k in 0..5 {
        let x = cx + (k as f32 - 2.0) * spacing;
        let on = k < lit;
        draw_circle(x, cy, 22.0 * s, Color::new(0.1, 0.1, 0.1, 1.0));
        draw_circle(
            x,
            cy,
            18.0 * s,
            if on {
                Color::new(1.0, 0.1, 0.08, 1.0)
            } else {
                Color::new(0.25, 0.05, 0.05, 1.0)
            },
        );
    }
}

fn draw_dash(car: &Car, x: f32, y: f32, s: f32) {
    panel(x, y, 284.0 * s, 144.0 * s);
    let kph = car.forward_speed().abs() * 3.6;
    text(
        &format!("{kph:>3.0}"),
        x + 14.0 * s,
        y + 86.0 * s,
        84.0 * s,
        WHITE,
    );
    text("km/h", x + 150.0 * s, y + 86.0 * s, 22.0 * s, GRAY);
    let gear = if car.forward_speed() < -0.5 {
        "R".to_string()
    } else if car.speed() < 0.5 && car.input.throttle == 0.0 {
        "N".to_string()
    } else {
        (car.gear + 1).to_string()
    };
    text(&gear, x + 222.0 * s, y + 90.0 * s, 80.0 * s, YELLOW);

    // Shift-light LED bar.
    let leds = 15;
    let frac = ((car.rpm - 4500.0) / (car.spec.max_rpm - 4500.0)).clamp(0.0, 1.0);
    let lit = (frac * leds as f32).round() as usize;
    for k in 0..leds {
        let col = if k >= lit {
            Color::new(0.15, 0.15, 0.18, 1.0)
        } else if k < 5 {
            Color::new(0.2, 0.9, 0.3, 1.0)
        } else if k < 10 {
            Color::new(1.0, 0.2, 0.2, 1.0)
        } else {
            Color::new(0.5, 0.4, 1.0, 1.0)
        };
        draw_rectangle(
            x + 14.0 * s + k as f32 * 17.5 * s,
            y + 10.0 * s,
            13.0 * s,
            10.0 * s,
            col,
        );
    }
    // Pedals.
    let bw = 256.0 * s;
    draw_rectangle(
        x + 14.0 * s,
        y + 104.0 * s,
        bw,
        10.0 * s,
        Color::new(0.15, 0.15, 0.18, 1.0),
    );
    draw_rectangle(
        x + 14.0 * s,
        y + 104.0 * s,
        bw * car.input.throttle,
        10.0 * s,
        Color::new(0.2, 0.85, 0.3, 1.0),
    );
    draw_rectangle(
        x + 14.0 * s,
        y + 120.0 * s,
        bw,
        10.0 * s,
        Color::new(0.15, 0.15, 0.18, 1.0),
    );
    draw_rectangle(
        x + 14.0 * s,
        y + 120.0 * s,
        bw * car.input.brake,
        10.0 * s,
        Color::new(0.95, 0.2, 0.2, 1.0),
    );
}

pub fn draw_results(race: &Race, title: &str) {
    let s = ui_scale();
    let w = screen_width();
    let h = screen_height();
    draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.45));
    let pw = 620.0 * s;
    let row = 34.0 * s;
    let ph = 150.0 * s + row * race.entrants.len() as f32;
    let x = (w - pw) / 2.0;
    let y = (h - ph) / 2.0;
    panel(x, y, pw, ph);
    text_centered(title, w / 2.0, y + 52.0 * s, 46.0 * s, WHITE);
    let hy = y + 92.0 * s;
    text("POS", x + 24.0 * s, hy, 20.0 * s, GRAY);
    text("DRIVER", x + 90.0 * s, hy, 20.0 * s, GRAY);
    text("TIME", x + 300.0 * s, hy, 20.0 * s, GRAY);
    text("BEST LAP", x + 460.0 * s, hy, 20.0 * s, GRAY);
    for (k, &idx) in race.order.iter().enumerate() {
        let e = &race.entrants[idx];
        let ry = hy + row * (k as f32 + 1.0);
        let col = if e.is_player() { YELLOW } else { WHITE };
        draw_rectangle(
            x + 70.0 * s,
            ry - 18.0 * s,
            6.0 * s,
            22.0 * s,
            livery_color(e.livery),
        );
        text(&format!("{}", k + 1), x + 30.0 * s, ry, 26.0 * s, col);
        text(&e.name, x + 90.0 * s, ry, 26.0 * s, col);
        let time = match e.finish_time {
            Some(t) if k == 0 => format_time(t),
            Some(_) => match race.gap_to_leader(idx) {
                Gap::Time(g) => format!("+{g:.3}"),
                Gap::Laps(l) => format!("+{l} lap"),
            },
            None => "running".to_string(),
        };
        text(&time, x + 300.0 * s, ry, 26.0 * s, col);
        text(
            &e.best_lap.map(format_time).unwrap_or_else(|| "-".into()),
            x + 460.0 * s,
            ry,
            26.0 * s,
            col,
        );
    }
    text_centered(
        "[Enter] main menu     [R] race again",
        w / 2.0,
        y + ph - 18.0 * s,
        22.0 * s,
        Color::new(1.0, 1.0, 1.0, 0.75),
    );
}

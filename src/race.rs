//! Race management: grid, start lights, lap counting, timing and standings.

use crate::ai::{AiDriver, SpeedPlan, Traffic};
use crate::car::{Car, CarClass, CarInput, PHYSICS_DT, resolve_car_collisions};
use crate::render::world::{Rng, grid_slot};
use crate::track::Track;

pub const DRIVER_NAMES: [&str; 7] = [
    "A. Novak",
    "L. Moreau",
    "K. Tanaka",
    "S. Okafor",
    "J. Lindqvist",
    "R. Alvarez",
    "T. Brennan",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Medium => "Medium",
            Difficulty::Hard => "Hard",
        }
    }

    fn pace_range(self) -> (f32, f32) {
        match self {
            Difficulty::Easy => (0.84, 0.90),
            Difficulty::Medium => (0.90, 0.955),
            Difficulty::Hard => (0.95, 1.0),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Driver {
    Player,
    Ai(AiDriver),
}

#[derive(Clone, Debug)]
pub struct Entrant {
    pub name: String,
    pub livery: usize,
    pub car: Car,
    pub driver: Driver,
    /// Lap currently being driven (0 = still behind the line on the grid).
    pub lap: i32,
    pub lap_start: f32,
    pub last_lap: Option<f32>,
    pub best_lap: Option<f32>,
    pub finish_time: Option<f32>,
    /// Total distance covered since the start line, used for ordering.
    pub progress: f32,
    prev_s: f32,
    pub wrong_way: f32,
    /// After finishing the player's car is driven home by the AI.
    autopilot: Option<AiDriver>,
}

impl Entrant {
    pub fn is_player(&self) -> bool {
        matches!(self.driver, Driver::Player)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Lights come on one per second, then go out after a random hold.
    Countdown {
        lights_out_at: f32,
    },
    Racing,
    /// The player has taken the flag.
    Finished {
        at: f32,
    },
}

pub struct RaceConfig {
    pub class: CarClass,
    pub laps: i32,
    pub opponents: usize,
    pub difficulty: Difficulty,
    pub seed: u64,
}

pub struct Race {
    pub entrants: Vec<Entrant>,
    pub phase: Phase,
    /// Time since the lights went out (negative during the countdown).
    pub clock: f32,
    /// Time since the race screen opened.
    pub elapsed: f32,
    pub laps: i32,
    pub class: CarClass,
    pub player: usize,
    plan: SpeedPlan,
    accumulator: f32,
    /// Entrant indices in running order.
    pub order: Vec<usize>,
    pub events: Vec<RaceEvent>,
    finishers: usize,
    track_length: f32,
}

#[derive(Clone, Debug)]
pub enum RaceEvent {
    LightsOut,
    LapCompleted {
        entrant: usize,
        lap: i32,
        time: f32,
        best: bool,
    },
    Finished {
        entrant: usize,
        position: usize,
    },
}

impl Race {
    pub fn new(track: &Track, cfg: &RaceConfig) -> Race {
        let spec = cfg.class.spec();
        let plan = SpeedPlan::new(track, &spec, 0.94);
        let mut rng = Rng::new(cfg.seed);
        let total = cfg.opponents.min(7) + 1;
        // Player starts towards the back half of the grid.
        let player_slot = (total * 2 / 3).min(total - 1);
        let (lo, hi) = cfg.difficulty.pace_range();
        let mut names = DRIVER_NAMES.iter();
        let mut entrants = Vec::with_capacity(total);
        let mut ai_k = 0;
        for slot in 0..total {
            let (lat, back) = grid_slot(slot);
            let (pos, t, r) = track.frame_at(track.length - back);
            let mut car = Car::new(spec, track, pos + r * lat, t.y.atan2(t.x));
            car.update_track(track);
            let (name, livery, driver) = if slot == player_slot {
                ("YOU".to_string(), 0, Driver::Player)
            } else {
                ai_k += 1;
                // Faster drivers start nearer the front.
                let rank = 1.0 - slot as f32 / total.max(2) as f32;
                let pace = lo + (hi - lo) * (0.5 * rank + 0.5 * rng.f32());
                (
                    names.next().unwrap_or(&"AI").to_string(),
                    ai_k,
                    Driver::Ai(AiDriver::new(pace, rng.range(0.85, 1.15))),
                )
            };
            entrants.push(Entrant {
                name,
                livery,
                car,
                driver,
                lap: 0,
                lap_start: 0.0,
                last_lap: None,
                best_lap: None,
                finish_time: None,
                progress: -back,
                prev_s: track.length - back,
                wrong_way: 0.0,
                autopilot: None,
            });
        }
        let order = (0..total).collect();
        Race {
            entrants,
            phase: Phase::Countdown {
                lights_out_at: 5.0 + rng.range(0.4, 1.6),
            },
            clock: -6.0,
            elapsed: 0.0,
            laps: cfg.laps,
            class: cfg.class,
            player: player_slot,
            plan,
            accumulator: 0.0,
            order,
            events: Vec::new(),
            finishers: 0,
            track_length: track.length,
        }
    }

    /// Number of start lights lit (0..=5) during the countdown.
    pub fn lights_lit(&self) -> usize {
        match self.phase {
            Phase::Countdown { .. } => (self.elapsed.floor() as i32).clamp(0, 5) as usize,
            _ => 0,
        }
    }

    pub fn player(&self) -> &Entrant {
        &self.entrants[self.player]
    }

    pub fn position_of(&self, entrant: usize) -> usize {
        self.order.iter().position(|&e| e == entrant).unwrap_or(0) + 1
    }

    pub fn update(&mut self, track: &Track, frame_dt: f32, player_input: CarInput) {
        // Cap catch-up work so a hitch never spirals.
        self.accumulator = (self.accumulator + frame_dt).min(PHYSICS_DT * 10.0);
        while self.accumulator >= PHYSICS_DT {
            self.accumulator -= PHYSICS_DT;
            self.step(track, player_input);
        }
    }

    fn step(&mut self, track: &Track, player_input: CarInput) {
        let dt = PHYSICS_DT;
        self.elapsed += dt;
        if let Phase::Countdown { lights_out_at } = self.phase {
            self.clock = self.elapsed - lights_out_at;
            if self.elapsed >= lights_out_at {
                self.phase = Phase::Racing;
                self.clock = 0.0;
                self.events.push(RaceEvent::LightsOut);
            }
        } else {
            self.clock += dt;
        }
        let racing = !matches!(self.phase, Phase::Countdown { .. });

        // Inputs.
        let traffic: Vec<Traffic> = self
            .entrants
            .iter()
            .map(|e| Traffic {
                s: e.car.s,
                lateral: e.car.lateral,
                speed: e.car.forward_speed(),
            })
            .collect();
        for (i, e) in self.entrants.iter_mut().enumerate() {
            let others: Vec<Traffic> = traffic
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, t)| *t)
                .collect();
            let input = if let Some(ai) = e.autopilot.as_mut() {
                ai.drive(&e.car, track, &self.plan, &others, dt)
            } else {
                match &mut e.driver {
                    Driver::Player => player_input,
                    Driver::Ai(ai) => ai.drive(&e.car, track, &self.plan, &others, dt),
                }
            };
            e.car.input = if racing {
                input
            } else {
                CarInput {
                    throttle: 0.0,
                    brake: 1.0,
                    steer: input.steer,
                }
            };
        }

        // Physics.
        for e in self.entrants.iter_mut() {
            e.car.step(dt, track);
            if !racing {
                e.car.vel = macroquad::math::Vec2::ZERO;
            }
        }
        let mut cars: Vec<&mut Car> = self.entrants.iter_mut().map(|e| &mut e.car).collect();
        resolve_car_collisions(&mut cars);

        // Laps.
        let len = track.length;
        for idx in 0..self.entrants.len() {
            let clock = self.clock;
            let e = &mut self.entrants[idx];
            e.car.update_track(track);
            let ds = e.car.s - e.prev_s;
            if ds < -len * 0.5 {
                e.lap += 1;
                if e.lap == 1 {
                    e.lap_start = 0.0;
                } else if e.finish_time.is_none() {
                    let lap_time = clock - e.lap_start;
                    let best = e.best_lap.is_none_or(|b| lap_time < b);
                    if best {
                        e.best_lap = Some(lap_time);
                    }
                    e.last_lap = Some(lap_time);
                    e.lap_start = clock;
                    self.events.push(RaceEvent::LapCompleted {
                        entrant: idx,
                        lap: e.lap - 1,
                        time: lap_time,
                        best,
                    });
                    if e.lap > self.laps {
                        e.finish_time = Some(clock);
                        self.finishers += 1;
                        self.events.push(RaceEvent::Finished {
                            entrant: idx,
                            position: self.finishers,
                        });
                        if e.is_player() {
                            self.phase = Phase::Finished { at: self.elapsed };
                            if let Driver::Player = e.driver {
                                e.autopilot = Some(AiDriver::new(0.9, 1.0));
                            }
                        }
                    }
                }
            } else if ds > len * 0.5 {
                e.lap -= 1;
            }
            e.prev_s = e.car.s;
            e.progress = (e.lap - 1) as f32 * len + e.car.s;
            if e.lap <= 0 {
                e.progress = e.car.s - len + (e.lap as f32) * len;
            }
            // Wrong way: heading against the track while moving.
            let t = track.sample(e.car.track_index).tangent;
            let against = e.car.forward().dot(t) < -0.3 && e.car.speed() > 3.0;
            e.wrong_way = if against {
                (e.wrong_way + dt).min(5.0)
            } else {
                0.0
            };
        }

        // Standings: finishers by finish time, the rest by distance covered.
        let mut order: Vec<usize> = (0..self.entrants.len()).collect();
        order.sort_by(|&a, &b| {
            let (ea, eb) = (&self.entrants[a], &self.entrants[b]);
            match (ea.finish_time, eb.finish_time) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => eb.progress.total_cmp(&ea.progress),
            }
        });
        self.order = order;
    }

    /// Gap (seconds, estimated) from the leader to an entrant still running.
    pub fn gap_to_leader(&self, entrant: usize) -> Gap {
        let leader = &self.entrants[self.order[0]];
        let e = &self.entrants[entrant];
        if let (Some(t), Some(lt)) = (e.finish_time, leader.finish_time) {
            return Gap::Time(t - lt);
        }
        let dist = leader.progress - e.progress;
        let laps_down = (dist / self.track_length).floor() as i32;
        if laps_down >= 1 {
            return Gap::Laps(laps_down);
        }
        let speed = e.car.speed().max(30.0);
        Gap::Time(dist.max(0.0) / speed)
    }

    /// Let the AI drive the player's car (attract / demo mode).
    pub fn set_player_autopilot(&mut self) {
        let p = self.player;
        self.entrants[p].autopilot = Some(AiDriver::new(0.96, 1.0));
    }

    /// Every car has taken the chequered flag.
    #[cfg(test)]
    pub fn all_done(&self) -> bool {
        self.entrants.iter().all(|e| e.finish_time.is_some())
    }
}

pub enum Gap {
    Time(f32),
    Laps(i32),
}

pub fn format_time(t: f32) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor() as i32;
    let s = t - m as f32 * 60.0;
    format!("{m}:{s:06.3}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_field_completes_a_race() {
        let track = Track::lakeside_park();
        let cfg = RaceConfig {
            class: CarClass::Formula,
            laps: 2,
            opponents: 7,
            difficulty: Difficulty::Hard,
            seed: 3,
        };
        let mut race = Race::new(&track, &cfg);
        // Let the AI drive the player car too.
        let p = race.player;
        race.entrants[p].driver = Driver::Ai(AiDriver::new(0.95, 1.0));
        let mut t = 0.0;
        while !race.all_done() && t < 400.0 {
            race.update(&track, 1.0 / 60.0, CarInput::default());
            t += 1.0 / 60.0;
        }
        assert!(race.all_done(), "race did not finish in time");
        for e in &race.entrants {
            let best = e.best_lap.unwrap();
            assert!(best > 55.0 && best < 110.0, "{} best lap {best}", e.name);
            println!(
                "{:<12} finish {:>9}  best {}",
                e.name,
                format_time(e.finish_time.unwrap()),
                format_time(best)
            );
        }
    }

    #[test]
    fn time_format() {
        assert_eq!(format_time(83.456), "1:23.456");
        assert_eq!(format_time(5.0), "0:05.000");
    }
}

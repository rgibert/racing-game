//! Sentry error and performance monitoring.
//!
//! Enabled by default, and easy to switch off:
//!
//! * at build time: `cargo build --release --no-default-features`
//!   (the Sentry SDK is not compiled in at all);
//! * at run time: `APEX_TELEMETRY=off` or the `--no-telemetry` flag;
//! * the DSN defaults to the project's own Sentry project; `SENTRY_DSN` (run
//!   time) or `APEX_SENTRY_DSN` (build time) point it elsewhere.
//!
//! Performance monitoring is deliberately light so it never costs frame time:
//! one start-up transaction (`game.load`), and one sampled frame transaction
//! (`game.frame`) every [`FRAME_SAMPLE_INTERVAL`] seconds carrying the rolling
//! FPS statistics.

#![cfg_attr(not(feature = "sentry"), allow(dead_code))]

/// The project's own Sentry DSN (`gibert/apex-racer`). DSNs are public
/// client keys; override with `SENTRY_DSN` or `APEX_SENTRY_DSN`.
pub const DEFAULT_DSN: &str = "https://2400f13987a872a0cbf0ca55ddec7ea7@o4505621531983872.ingest.us.sentry.io/4512612299964416";

/// Seconds between two sampled `game.frame` transactions.
pub const FRAME_SAMPLE_INTERVAL: f64 = 30.0;

/// Why telemetry is (in)active, shown on the title screen.
#[derive(Clone, Debug)]
pub enum Status {
    Active,
    DisabledByUser,
    NoDsn,
    #[cfg_attr(feature = "sentry", allow(dead_code))]
    NotCompiled,
}

impl Status {
    pub fn describe(&self) -> &'static str {
        match self {
            Status::Active => "Sentry monitoring: on",
            Status::DisabledByUser => "Sentry monitoring: disabled",
            Status::NoDsn => "Sentry monitoring: off (no SENTRY_DSN set)",
            Status::NotCompiled => "Sentry monitoring: not compiled in",
        }
    }
}

fn disabled_by_user() -> bool {
    let flag = std::env::args().any(|a| a == "--no-telemetry");
    let env = std::env::var("APEX_TELEMETRY")
        .map(|v| {
            matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
        })
        .unwrap_or(false);
    flag || env
}

/// Rolling frame-time statistics, reported with each sampled transaction.
#[derive(Default)]
struct FrameStats {
    frames: u32,
    total: f64,
    worst: f64,
}

impl FrameStats {
    fn push(&mut self, dt: f64) {
        self.frames += 1;
        self.total += dt;
        self.worst = self.worst.max(dt);
    }
}

pub struct Telemetry {
    pub status: Status,
    stats: FrameStats,
    next_sample_at: f64,
    #[cfg(feature = "sentry")]
    _guard: Option<sentry::ClientInitGuard>,
}

/// A span handle; a no-op when telemetry is off.
pub struct Span {
    #[cfg(feature = "sentry")]
    inner: Option<sentry::TransactionOrSpan>,
}

impl Span {
    pub fn none() -> Self {
        Span {
            #[cfg(feature = "sentry")]
            inner: None,
        }
    }

    pub fn child(&self, op: &str, description: &str) -> Span {
        #[cfg(feature = "sentry")]
        {
            Span {
                inner: self
                    .inner
                    .as_ref()
                    .map(|p| p.start_child(op, description).into()),
            }
        }
        #[cfg(not(feature = "sentry"))]
        {
            let _ = (op, description);
            Span::none()
        }
    }

    pub fn set_data(&self, key: &str, value: f64) {
        #[cfg(feature = "sentry")]
        if let Some(s) = &self.inner {
            s.set_data(key, value.into());
        }
        #[cfg(not(feature = "sentry"))]
        let _ = (key, value);
    }

    pub fn set_tag(&self, key: &str, value: &str) {
        #[cfg(feature = "sentry")]
        if let Some(sentry::TransactionOrSpan::Transaction(t)) = &self.inner {
            t.set_tag(key, value);
        }
        #[cfg(not(feature = "sentry"))]
        let _ = (key, value);
    }

    pub fn finish(self) {
        #[cfg(feature = "sentry")]
        if let Some(s) = self.inner {
            s.finish();
        }
    }
}

impl Telemetry {
    pub fn init() -> Telemetry {
        #[cfg(feature = "sentry")]
        {
            if disabled_by_user() {
                return Telemetry::inactive(Status::DisabledByUser);
            }
            let dsn = std::env::var("SENTRY_DSN")
                .ok()
                .filter(|d| !d.trim().is_empty())
                .or_else(|| option_env!("APEX_SENTRY_DSN").map(str::to_owned))
                .or_else(|| Some(DEFAULT_DSN.to_owned()));
            let Some(dsn) = dsn else {
                return Telemetry::inactive(Status::NoDsn);
            };
            let traces_sample_rate = std::env::var("SENTRY_TRACES_SAMPLE_RATE")
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let environment = std::env::var("SENTRY_ENVIRONMENT").unwrap_or_else(|_| {
                if cfg!(debug_assertions) {
                    "development"
                } else {
                    "production"
                }
                .to_owned()
            });
            let guard = sentry::init((
                dsn,
                sentry::ClientOptions::new()
                    .maybe_release(sentry::release_name!())
                    .environment(environment)
                    .traces_sample_rate(traces_sample_rate)
                    .attach_stacktrace(true),
            ));
            if !guard.is_enabled() {
                return Telemetry::inactive(Status::NoDsn);
            }
            // The game loop runs inside the platform event loop: a panic there may
            // abort before the guard is dropped, so flush right after reporting.
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                previous(info);
                if let Some(client) = sentry::Hub::current().client() {
                    client.flush(Some(std::time::Duration::from_secs(2)));
                }
            }));
            sentry::configure_scope(|scope| {
                scope.set_tag("os", std::env::consts::OS);
                scope.set_tag("arch", std::env::consts::ARCH);
            });
            Telemetry {
                status: Status::Active,
                stats: FrameStats::default(),
                next_sample_at: FRAME_SAMPLE_INTERVAL,
                _guard: Some(guard),
            }
        }
        #[cfg(not(feature = "sentry"))]
        {
            let _ = disabled_by_user();
            Telemetry::inactive(Status::NotCompiled)
        }
    }

    fn inactive(status: Status) -> Telemetry {
        Telemetry {
            status,
            stats: FrameStats::default(),
            next_sample_at: f64::INFINITY,
            #[cfg(feature = "sentry")]
            _guard: None,
        }
    }

    pub fn active(&self) -> bool {
        matches!(self.status, Status::Active)
    }

    /// Start a top-level transaction (no-op when inactive).
    pub fn transaction(&self, name: &str, op: &str) -> Span {
        #[cfg(feature = "sentry")]
        if self.active() {
            let ctx = sentry::TransactionContext::new(name, op);
            let tx = sentry::start_transaction(ctx);
            return Span {
                inner: Some(tx.into()),
            };
        }
        let _ = (name, op);
        Span::none()
    }

    /// Called once per frame with the previous frame's duration. Returns a
    /// transaction when this frame has been picked for sampling.
    pub fn frame(&mut self, now: f64, dt: f64) -> Span {
        self.stats.push(dt);
        if !self.active() || now < self.next_sample_at {
            return Span::none();
        }
        self.next_sample_at = now + FRAME_SAMPLE_INTERVAL;
        let span = self.transaction("game.frame", "game.frame");
        let s = std::mem::take(&mut self.stats);
        if s.frames > 0 {
            let avg = s.total / s.frames as f64;
            span.set_data("frames", s.frames as f64);
            span.set_data("frame_time.avg_ms", avg * 1000.0);
            span.set_data("frame_time.worst_ms", s.worst * 1000.0);
            span.set_data("fps.avg", if avg > 0.0 { 1.0 / avg } else { 0.0 });
        }
        span
    }

    pub fn breadcrumb(&self, category: &str, message: &str) {
        #[cfg(feature = "sentry")]
        if self.active() {
            sentry::add_breadcrumb(sentry::Breadcrumb {
                category: Some(category.into()),
                message: Some(message.into()),
                level: sentry::Level::Info,
                ..Default::default()
            });
        }
        let _ = (category, message);
    }

    pub fn set_context_tag(&self, key: &str, value: &str) {
        #[cfg(feature = "sentry")]
        if self.active() {
            sentry::configure_scope(|scope| scope.set_tag(key, value));
        }
        let _ = (key, value);
    }

    /// `--sentry-test`: send one test error and one transaction, wait for
    /// delivery, and report whether the transport flushed in time.
    pub fn self_test(&self) -> bool {
        #[cfg(feature = "sentry")]
        if self.active() {
            let tx = self.transaction("sentry.self_test", "test");
            let span = tx.child("test.span", "Self-test span");
            span.finish();
            tx.finish();
            sentry::capture_message("Apex Racer Sentry self-test", sentry::Level::Info);
            return sentry::Hub::current()
                .client()
                .is_some_and(|c| c.flush(Some(std::time::Duration::from_secs(10))));
        }
        false
    }

    /// Report a non-fatal error (e.g. a shader that failed to compile).
    pub fn capture_error(&self, message: &str) {
        #[cfg(feature = "sentry")]
        if self.active() {
            sentry::capture_message(message, sentry::Level::Error);
        }
        let _ = message;
    }
}

# Apex Racer

A lightweight open-wheel racing game written in Rust. Race F1-style or
Indy-style cars against up to seven AI drivers on **Lakeside Park**, a
fictional 3.95 km grand-prix circuit.

![Racing into turn 4](docs/screenshot.png)

## Quick start (macOS, Apple silicon)

```sh
# One-time: Xcode command-line tools and Rust
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Build and play
cargo run --release
```

The first build takes a minute or two. The release binary is a single
executable with no runtime assets.

### Pre-built downloads

Every CI run uploads ready-to-play builds: `apex-racer-macos-arm64` (Apple
silicon) and `apex-racer-linux-x64`. Open the run (PR → **Checks** → **CI** →
**Summary**), download one from **Artifacts** at the bottom, then:

```sh
unzip apex-racer-macos-arm64.zip && tar -xzf apex-racer-macos-arm64.tar.gz
cd apex-racer-macos-arm64
xattr -d com.apple.quarantine apex-racer
./apex-racer
```

Some browsers (Safari, by default) unzip downloads for you; if there's no
`.zip`, start from the `tar` command.

**Why the `xattr` step:** the CI build isn't signed or notarised by Apple, so
macOS marks the downloaded file as quarantined and Gatekeeper refuses to run
it ("apex-racer can't be opened because Apple cannot check it for malicious
software"). `xattr -d com.apple.quarantine` removes that mark from this one
file. If it says `No such xattr`, the file wasn't quarantined and you can skip
it.

If macOS still blocks the game, open **System Settings → Privacy & Security**,
scroll to the message about `apex-racer`, click **Open Anyway**, and run
`./apex-racer` again. Building it yourself with `cargo run --release` avoids
all of this, because locally built programs aren't quarantined.

## Controls

| Action            | Keys                      |
|-------------------|---------------------------|
| Throttle          | `W` / `↑`                 |
| Brake / reverse   | `S` / `↓` / `Space`       |
| Steer             | `A` `D` / `←` `→`         |
| Change camera     | `C` (chase, far, cockpit) |
| Reset car to track| `R`                       |
| Pause             | `Esc`                     |
| FPS counter       | `F3`                      |

On the title screen, `↑`/`↓` pick a row, `←`/`→` change it, and `Enter` starts.
Hold the brake at a standstill to reverse.

## What's in the game

- **Two car classes**, both driving on the same physics model with different specs:
  - *Formula GP (F1-style)*: 800 kg, ~1000 hp, lots of downforce and brakes,
    ~335 km/h top speed. Quickest through corners.
  - *Speedway (Indy-style)*: lower drag and less downforce, ~360 km/h top speed.
    Quickest on the straights.
- **Car physics**: a bicycle model with a friction circle, speed-squared
  downforce and drag, power-limited acceleration, speed-sensitive steering,
  grip that drops on curbs and grass, and barrier and car-to-car collisions.
  Physics runs on a fixed 120 Hz step.
- **AI opponents** follow a minimum-curvature racing line computed at load
  time. A braking/acceleration speed plan tells them how fast to go, and they
  pull out to overtake slower cars. You can pick Easy, Medium or Hard.
- **A race weekend in miniature**: grid start with five red lights, lap
  timing (last and best), a live standings tower with gaps, a minimap, a
  wrong-way warning, a final-lap banner and a results table.
- **The circuit**: red/white curbs through the corners, gravel traps on the
  outside of the sharper bends, barriers with advertising panels, a start
  gantry whose lights match the countdown, grandstands with a crowd, a pit
  building, an infield lake, about 900 trees and a ring of hazy hills.

## Performance (M1, 8 GB)

The game is built to use little memory and little GPU time:

- **Static GPU buffers.** All scenery is generated once at start-up and
  uploaded to immutable vertex and index buffers, split into spatial chunks.
  After that, each frame only sends uniforms and issues about 150–250 draw
  calls. Chunks outside the camera's view are skipped.
- **One small shader.** A single flat-shaded material with fog. Grass,
  asphalt and water detail is generated procedurally in the shader, so the
  game loads no textures at all.
- **Low memory.** About 170 MB resident, measured on Linux with Mesa's
  *software* renderer, which itself accounts for a large share of that.
- **Cheap simulation.** In the test suite, a full 8-car, 2-lap race simulates
  in well under a second.
- **Display settings.** The window is Retina-aware with 4x MSAA and vsync.
  `APEX_MSAA=1 cargo run --release` turns MSAA off if you want more headroom.

## Sentry error and performance monitoring

Sentry is **compiled in and enabled by default**. Events go to the
`apex-racer` project in the `gibert` Sentry organization
(<https://gibert.sentry.io/projects/apex-racer/>), whose DSN is built in
(`DEFAULT_DSN` in `src/telemetry.rs`).

```sh
# Check that events reach Sentry (sends one test issue + one transaction, no window):
cargo run --release -- --sentry-test

# Send to a different project instead, at run time or build time:
SENTRY_DSN=https://<key>@<org>.ingest.sentry.io/<project> cargo run --release
APEX_SENTRY_DSN=https://... cargo build --release
```

What gets reported:

- **Errors**: panics, with stack traces and breadcrumbs (race start, lights
  out, laps, finish), plus GPU set-up failures such as a shader that fails to
  compile.
- **Performance**: a `game.load` transaction with spans for building the
  track, generating the meshes and uploading to the GPU. Every 30 seconds, one
  sampled `game.frame` transaction with update/scene/HUD spans and the rolling
  average and worst frame time and FPS.

Optional settings: `SENTRY_ENVIRONMENT` (default `development` or
`production`) and `SENTRY_TRACES_SAMPLE_RATE` (default `1.0`; volume is
already limited by the 30-second sampling).

**To disable it:**

| How | Effect |
|-----|--------|
| `APEX_TELEMETRY=off` (or `--no-telemetry`) | Turned off at run time |
| `cargo build --release --no-default-features` | The Sentry SDK isn't compiled in at all |

The title screen shows the current status in its bottom-left corner.

## Development

```sh
cargo test --release   # track, physics, AI and full-race tests
cargo clippy --release
```

Developer and attract-mode switches (environment variables):

| Variable | Effect |
|----------|--------|
| `APEX_DEMO=1` | Start a race immediately with the AI driving your car |
| `APEX_CAMERA=chase\|far\|cockpit\|top` | Starting camera (`top` = bird's-eye debug view) |
| `APEX_LAPS=N` | Override the lap count |
| `APEX_SHOT=out.png APEX_SHOT_AT=8` | Save a screenshot after 8 s, then quit |
| `APEX_MSAA=1` | Set the MSAA sample count |

### Layout

```
src/
  main.rs          window, game states, menus, input, frame loop
  track.rs         spline circuit, sampling, barriers, racing line, queries
  car.rs           vehicle model, car classes, collisions
  ai.rs            speed plan + AI driver
  race.rs          grid, start lights, laps, timing, standings
  camera.rs        chase / far / cockpit cameras
  hud.rs           2D overlay, minimap, results
  telemetry.rs     Sentry integration (feature-gated)
  render/
    mod.rs         miniquad renderer + GLSL shader
    mesh.rs        mesh builder and spatial chunking
    world.rs       procedural circuit scenery
    car_model.rs   procedural open-wheel car models
```

Built with [macroquad](https://github.com/not-fl3/macroquad) and miniquad.

## Ideas for next steps

- Engine and tyre audio (needs a synthesiser with pitch control)
- Gamepad and wheel support
- More circuits: the track is just a list of spline control points
- Ghost car and saved best laps
- Elevation changes and banking for an oval

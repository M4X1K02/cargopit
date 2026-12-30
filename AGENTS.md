# AGENTS.md

Guidance for coding agents working in this repository.

Cargopit is a hard fork of [monocoque](https://github.com/Spacefreak18/monocoque): a Rust device manager for driving and flight simulators (USB HID, serial/Arduino, haptic shakers, tachometers, wheels, and pedals). It reads live sim data through the [simapi](https://github.com/spacefreak18/simapi) shared-memory API.

User-facing docs: [README.md](README.md), [HOW-TO-USE.md](HOW-TO-USE.md), and [spacefreak18.github.io/simapi](https://spacefreak18.github.io/simapi/). Scope and the session-front-door plan: [docs/rig-session-plan.md](docs/rig-session-plan.md).

## Scope

Cargopit is the telemetry-to-device gateway and the session front door. Keep changes inside that job.

A feature belongs in this tree when `cargopit play` needs it, or when the user is configuring a Cargopit device. A feature stays out when it would still make sense with Cargopit uninstalled.

Own these:

- simd start, live `SIMAPI.DAT`, UDP bind, and play/test/reload/stop
- the shared device profile, device presence, and hardware tests
- shaker tone generation and the Sound device's sink id
- session health, diagnostics, and handoff to a companion tool

For a companion tool, use three verbs only: detect it, report its status, and open it or copy the next action. Do not import its settings schema, rewrite its config, or rebuild its UI.

Leave these with their owners:

- game mappers and Proton bridges: simapi, simd, simshmbridge
- force feedback and wheel base settings: kernel drivers, Boxflat, Oversteer
- haptic EQ, limiting, and graph routing: PipeWire, Easy Effects, Carla, qpwgraph, WirePlumber
- dashboards, overlays, and lap analysis: a separate app reading `SIMAPI.DAT`
- motion platforms, ambient lighting, input remapping, firmware flashing

Do not add a plugin SDK, a formula engine, FFB pages, Dash Studio, a motion tuner, a Hyperion layout editor, or a general audio patchbay. Do not vendor Boxflat or Oversteer into the TUI.

The planned order is in [docs/rig-session-plan.md](docs/rig-session-plan.md). Implement the next unfinished step there. Stop when the missing work is another program's domain.

## Coding rules

Follow these on every change:

1. **Don't nest functions more than 3 levels.** Flatten control flow with early returns, helper functions, or named locals instead of deeper nesting.
2. **DRY: Don't repeat yourself. Reuse code whenever possible.** Extract shared helpers rather than copying device, config, or install logic.
3. **Inverse programming; exceptions and edge cases first.** Validate inputs and handle errors at the top of a function, then the happy path.
4. **No magic strings and no magic numbers.** Use named constants, enums, or `const`s (see `crates/cargopit-config/src/keys.rs` and `crates/cargopit-config/src/names.rs`).

## Layout

| Path | Role |
| --- | --- |
| `crates/cargopit/` | Host runtime: CLI, play/test loop, scheduler (`cargopit` binary) |
| `crates/cargopit-devices/` | USB, serial, sound, haptic types, Lua, and transport backends |
| `crates/cargopit-haptics/` | Bass shaker feature: effect detectors, offline replay, live mixing, profiles, import |
| `crates/cargopit-config/` | Config parser/writer, names, paths, tach XML |
| `crates/simapi-sys/` | Bindgen + `cc` build of the simapi mapper submodule |
| `crates/parity/` | Device golden scenarios and capture comparison |
| `src/cargopit/simulatorapi/simapi` | simapi submodule (C mappers; do not vendor copies) |
| `src/arduino/` | Sample sketches (shift lights, simwind, simhaptic, custom Lua serial) |
| `conf/` | Example `cargopit.config` |
| `tests/` | CMake-wrapped `cargo test`, startup scripts, parity goldens. Hardware/interactive tools in `tests/manual/` |
| `tui/` | Ratatui manager: `cargopit-tui` |
| `docs/` | Diagrams, protocol notes, and [rig-session-plan.md](docs/rig-session-plan.md) |
| `tools/` | Installer helpers, distro packaging, haptic seat-sweep / filter-chain generators |
| `udev/` | `69-cargopit.rules` |
| `.github/workflows/` | PR build (`pr-build.yaml`), installer CI (`installer.yml`), manual release packages (`ci.yaml`) |

## Submodules

Initialize before building:

```bash
git submodule sync --recursive
git submodule update --init --recursive
```

| Path | Upstream | Notes |
| --- | --- | --- |
| `src/cargopit/simulatorapi/simapi` | [M4X1K02/simapi](https://github.com/M4X1K02/simapi) | Shared-memory headers (`simdata.h`). Forked until the DiRT Rally 2 local-velocity mapping is on spacefreak18/simapi. Do not vendor copies. |

Do not edit submodule trees in this repo unless the task is explicitly to bump a submodule pin.

## Build

From a source checkout:

```bash
git submodule update --init --recursive
cmake -B build -DENABLE_TESTS=ON -DCMAKE_BUILD_TYPE=Debug
cmake --build build
```

Useful CMake options: `ENABLE_TESTS`, `BUILD_TUI` (default ON). GCC 13+ is required (simapi uses C23 enum-with-underlying-type). Debian 12 / GCC 12 cannot compile current simapi.

End-user source install (compiles simapi, simd, and this tree; does not configure Steam, audio, or wheel firmware):

```bash
./install.sh --from-source
```

## Release

Packages are not published on merge. Push a version tag (for example `0.4.0`) or run **Make Packages** from the Actions tab. Only a tag uploads assets to a GitHub Release.

## Tests

PR CI (`.github/workflows/pr-build.yaml`) configures with `-DENABLE_TESTS=ON` and runs:

```bash
ctest --test-dir build --output-on-failure --timeout 300
```

Automated tests live in the Cargo workspace (`crates/` and `tui/`) plus `tests/` scripts (`startup_play.sh`, `version_reporting.sh`, `fr_to_filterchain_test.py`, `seat_sweep_test.py`, parity goldens). Do not add hardware-dependent or interactive tools there; those belong in `tests/manual/`. The phyphox seat-sweep tests use a mock HTTP server (Android and iOS), not a phone.

Device-level check with real hardware (config must list only connected devices):

```bash
./cargopit test -vv
```

Installer changes should keep `.github/workflows/installer.yml` green. Local container checks:

```bash
bash tools/distro/test-install-containers.sh detect|mocks|immutable|full <distro>
```

Logs: `~/.cache/cargopit/*.log`. A running `cargopit play` answers `status`, `reload` and `stop` on `$XDG_RUNTIME_DIR/cargopit.sock` (one line in, one JSON line out; e.g. `echo status | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/cargopit.sock`). Valgrind: see README (`cd build && valgrind ... --suppressions=../.valgrindrc`).

## Conventions

- Prefer existing enums (`DeviceType`, `DeviceSubType`, `ProgramAction`, `VibrationEffectType`, …) over new stringly-typed switches.
- New USB/serial devices go under `crates/cargopit-devices/`; their config names go in `crates/cargopit-config/src/names.rs` (parse and save both read them, and `tui/tests/config_names.rs` checks the TUI against them). Sample Arduino sketches stay in `src/arduino/`.
- Bass shaker effect detectors, replay/live mixing, profiles and import live under `crates/cargopit-haptics/`; the host runtime keeps the legacy renderer, paired-render comparison and shaker trace glue (`crates/cargopit/src/haptics_legacy.rs`, `haptics_pair.rs`, `shaker_trace.rs`) because they need the scheduler, sound host and control IPC.
- Keep `LICENSE.rst` intact (GPL-3.0-or-later). Packaging copyright inventory: `tools/distro/debian/dpkg/copyright`.
- Do not commit build artifacts (`/build`, `*.flatpak`, `flatpak/repo/`).
- Public usage documentation for sims, bridges, and devices lives at spacefreak18.github.io/simapi, not in this tree. Keep README / HOW-TO-USE pointers accurate; do not duplicate that site here.

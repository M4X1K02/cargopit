# Changelog

## [Unreleased]

### Added

- README, AGENTS.md, and `docs/rig-session-plan.md` record Cargopit's scope as the telemetry-to-device gateway and session front door, with companion tools kept outside the tree.
- The Rig board shows a session checklist for simd, play, live SIMAPI, devices, sinks, groups, udev, and, when needed, the bridge EXE and Boxflat or Oversteer. `b` copies the Steam bridge launch option. `w` opens Boxflat or Oversteer when that wheel is configured.
- Sound Tune starts with the output device, channel, volume, and effect controls. FPS stays at the end of the list.
- The ShakeIt bass shaker effect engine in the new `cargopit-haptics`
  crate: 20 reference effects (ABS, speed, G-force, traction, gear
  grinding, missed shifts, wing load, touchdown, jump, wheel rumble, …)
  with offline replay against declared input capabilities, live mixing
  buses, per-game profiles, and ShakeIt profile import. Play mode stays
  on the legacy PCM path until migration gates pass.
- Persistent telemetry calibration, independent of seat-response audio
  EQ, plus shaker trace types for the TUI monitor.
- `tools/haptics/compare_captures.py` compares a cargopit replay with a
  SimHub capture; `tests/shaker_capture_comparison_test.py` runs it in
  CI against a synthetic capture.
- The TUI shaker monitor shows live shaker stream activity, and
  telemetry history graphs plot recent telemetry on the Rig board.
- Sound streams carry `node.name = cargopit.<Effect>[.<Tyre>]` plus
  `cargopit.effect` / `cargopit.tyre` properties, so Easy Effects, Carla,
  PipeWire filter-chain, or WirePlumber rules can pick them up.
- `tools/haptics/fr_to_filterchain.py` turns a seat sweep CSV into a
  PipeWire filter-chain sink with fitted peaking cuts, a subsonic high-pass,
  a band-top low-pass, and a clamp. Sweeps and presets stay in the user's
  config.
- `tools/haptics/seat_sweep.py` plays a stepped sine on the shaker sink and
  records the seat with phyphox (Android and iOS remote API) as a
  `frequency_hz,transfer_db` CSV. iOS points above Nyquist are dropped.
- The TUI **Bass shaker calibration** screen (Settings, or **c** while tuning
  a Sound device) runs that sweep and then proposes applying the automatic
  tactile filter: PipeWire drop-in, Sound devices retargeted to
  `cargopit_tactile`, PipeWire restart, and play reload.
- The TUI lists hardware sinks before processor sinks, tags processors, and
  shows the selected sink's full name in the field help.

### Changed

- The device manager is the Rust host. The C host (`cargopit-legacy`) is gone.
  simapi mappers, simd, and Arduino sketches stay C.

- The built-in seat equalization is gone from cargopit. It was one rig's
  measurement compiled into every build. Generate a preset from your own
  sweep, or use another processor, to correct your seat.

### Fixed

- A shaker device test now starts playback even when Pulse asks for the first
  buffer before the write callback is installed. That request used to be
  dropped, so the shaker stayed quiet unless a later request happened to arrive.
- A sound device whose sink is missing is now reported and skipped. Before,
  cargopit waited on the stream forever or played through the default sink.
- Sound streams no longer move to the default sink when their target sink
  (for example an external processor) disappears. They go silent until
  `reload`.

## [0.4.0] - 2026-09-23

Cargopit is the first release of this independent fork of monocoque. The
original GPL attribution remains in the source and package copyright files.

### Added

- Ratatui terminal manager for starting, testing, restarting, and stopping the
  telemetry stack.
- Shared device profiles with live play profiles, device templates, speaker
  masks, telemetry, diagnostics, and a ready health gauge.
- Per-device worker threads and per-device haptic state.
- USB shaker engine rumble, seat equalization, rolling and slip gates, and
  PipeWire-compatible stream volume controls.
- Higher telemetry and device refresh-rate choices up to 500 FPS.
- C static analysis and legacy unsafe-API checks in CI.
- Version reporting from both `cargopit` and `cargopit-tui`.
- Release packages for Debian/Ubuntu, Fedora, AppImage, and Flatpak.

### Changed

- Renamed the user-facing application and package identity from monocoque to
  cargopit.
- Made the installer, TUI, control socket, and package workflows follow the
  fork's repository and application identity.
- Pinned the simulator API submodule used by this fork, including its DiRT
  Rally 2 telemetry mapping.

### Fixed

- Improved startup and shutdown handling for the TUI and telemetry processes.
- Prevented stale simulator shared memory and ACR helper processes from being
  treated as a live session.
- Hardened serial, PulseAudio, installer, and package error paths.
- Fixed package builds so release artifacts contain the tagged source tree and
  carry the release version.

### Requirements

- Linux with GCC 13 or newer for the current simapi headers.
- Rust 1.88 or newer when building `cargopit-tui`.
- Supported simulator bridges and hardware still require the setup described
  in the simapi documentation.

[0.4.0]: https://github.com/M4X1K02/cargopit/releases/tag/0.4.0

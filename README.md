# Cargopit

Cargopit is a hard fork of [monocoque](https://github.com/Spacefreak18/monocoque).
This source was modified in 2026. Original copyright 2022 Paul Jones.
The program remains GNU GPL v3 or later; see [License](#license).

```text
░█▀▀░█▀█░█▀▄░█▀▀░█▀█░█▀█░▀█▀░▀█▀
░█░░░█▀█░█▀▄░█░█░█░█░█▀▀░░█░░░█░
░▀▀▀░▀░▀░▀░▀░▀▀▀░▀▀▀░▀░░░▀▀▀░░▀░
```

Linux device manager for driving and flight simulators. It reads live telemetry through the [simapi](https://github.com/spacefreak18/simapi) shared-memory API and drives USB HID, serial/Arduino, and PulseAudio (PipeWire) devices.

The device manager is written in Rust. `./install.sh --from-source` installs the host as `cargopit`. The simapi mapper, the simd daemon, and the Arduino sketches stay C. Cargopit talks to them from Rust.

Usage docs for sims, bridges, and hardware: [spacefreak18.github.io/simapi](https://spacefreak18.github.io/simapi/). Device setup after the binaries exist: [HOW-TO-USE.md](HOW-TO-USE.md). Scope, companion tools, and the session-front-door plan: [docs/rig-session-plan.md](docs/rig-session-plan.md).

## Scope

Cargopit owns one job: get the live telemetry frame onto the configured hardware, and give that session a front door. `cargopit play` is the engine. `cargopit-tui` starts, watches, tunes, tests, and stops that engine.

A Linux rig already has specialist tools for the rest of the stack. Cargopit detects those tools, reports whether the session can use them, and hands the user off. It does not absorb their engines or rebuild their screens.

| Job | Owner |
| --- | --- |
| Game mapping and `SIMAPI.DAT` | simd, simapi, simshmbridge |
| Device ticks, tests, device profile | Cargopit |
| Wheel force feedback and base settings | Kernel drivers, [Boxflat](https://github.com/Lawstorant/boxflat), [Oversteer](https://github.com/berarma/oversteer) |
| Haptic EQ, limiting, seat-correction graph | PipeWire, Easy Effects, Carla, WirePlumber |
| Dashboards, overlays, lap analysis | A dash or overlay app reading `SIMAPI.DAT` |
| Motion platforms | A motion cueing stack |
| Ambient screen lighting | Hyperion |
| Button maps and keyboard emulation | The kernel, Steam Input, an input remapper |

Cargopit still writes live wheel LEDs and flags. On a Moza that means sharing the serial port with Boxflat, as in [Telemetry gateway](#telemetry-gateway). Cargopit still generates shaker tones. EQ and limiting stay on the processor sink named as the Sound device id, as in [Audio filters](#audio-filters).

The session UI hides those seams: the Rig board shows whether simd, the bridge, the sink, the devices, and the companion apps are ready, then either fixes the Cargopit step or opens the other tool. The remaining order is in [docs/rig-session-plan.md](docs/rig-session-plan.md).

## Telemetry gateway

simd publishes one shared-memory record, `SIMAPI.DAT`. Cargopit is the gateway from that record to the rig: USB HID, Arduino serial, bass-shaker streams, and a RevBurner tachometer. Shared-memory titles in Proton (Assetto Corsa, ACC, AMS2, and the other Project CARS–family games) put a [simshmbridge](https://github.com/spacefreak18/simshmbridge) EXE in the game's prefix. UDP titles skip that bridge. Cargopit binds their ports when the sim uses UDP, and the same SIMAPI record still feeds the devices. Cargopit starts simd when it is installed and not already running.

On Moza serial wheels (R3, R5, R8, R9/new-firmware, KS Pro) the same port can have two owners. Cargopit drives base telemetry output—shift lights on R3/R5/R8, RPM bar, flags, and corner LEDs on R9-style bases, display updates on KS Pro. [Boxflat](https://github.com/Lawstorant/boxflat) keeps force feedback and base settings. When cargopit opens the port it drops the exclusive lock and clears hang-up-on-close so Boxflat can share the serial device. If that drop fails, the log says Boxflat may still contend for the wheel.

![Telemetry gateway: sim to simd to cargopit, with Boxflat sharing the Moza serial port](docs/diagrams/gateway.svg)

## Audio filters

Cargopit generates the haptic signal. Each effect is its own PulseAudio stream and its own PipeWire node, named `cargopit.<Effect>` or `cargopit.<Effect>.<Tyre>` (for example `cargopit.TyreSlip.FrontLeft`), with `cargopit.effect` and `cargopit.tyre` properties. Those nodes are how filters connect.

A shared chain is one virtual sink. Point the Sound device's device id at it and every effect on that device plays through the same filters, in order: 10 Hz high-pass, peaking cuts fitted to your seat, 120 Hz low-pass, then a sample clamp, then the tactile amplifier. The chain does not fall back to your speakers when the amplifier sink is missing.

A single node can leave that chain. Carla, Easy Effects, or a WirePlumber rule can pick up `cargopit.TyreSlip.FrontLeft` and send it through its own EQ into one shaker, while Engine, Gear, ABS, and Suspension stay on the shared sink. qpwgraph draws the same links by hand.

![Haptic streams into a shared filter chain, and one tyre stream on its own EQ](docs/diagrams/audio-filters.svg)

## Calibrating bass shakers

Seat response depends on the seat, the mount, and the amplifier. Cargopit does not ship a curve. Measure the seat, fit a filter, and keep both files with your own config.

`tools/haptics/seat_sweep.py` plays a stepped sine on the tactile amplifier sink and records the seat with phyphox **Acceleration with g** over the [remote HTTP API](https://phyphox.org/docs/remote-interface/). That API is the same on Android and iOS once **Allow remote access** is on.

1. Put the phone on the seat. Open **Acceleration with g**. From the experiment menu, enable **Allow remote access**. Use the URL phyphox shows.
2. Phone and PC on the same Wi-Fi. iPhone: turn cellular data off (iOS will not serve remote access while mobile data is up) and use port 80 (`http://PHONE_IP`). Android defaults to port 8080 (`http://PHONE_IP:8080`).
3. Play the sweep and write `frequency_hz,transfer_db`. Replace the URL and the amplifier sink (`pactl list short sinks`, or `seat_sweep.py --list-sinks`):

```bash
tools/haptics/seat_sweep.py \
    --phyphox http://192.168.1.20:8080 \
    --sink <amp sink from pactl list short sinks> \
    --output ~/.config/cargopit/seat-sweep.csv
```

`--check` only talks to phyphox (experiment, Android vs iOS, measuring state) without playing audio. iOS accelerometer rate is typically 100 Hz, so the script keeps points below 90% of Nyquist (~45 Hz) and drops the rest of the 10–120 Hz shaker band. Android phones that report 200 Hz or faster can cover the full band.

4. From a source checkout, fit the filter and install it as a PipeWire drop-in:

```bash
tools/haptics/fr_to_filterchain.py ~/.config/cargopit/seat-sweep.csv \
    --target-sink <amp sink from pactl list short sinks> \
    > ~/.config/pipewire/pipewire.conf.d/cargopit-tactile.conf
systemctl --user restart pipewire
```

The sink is named `cargopit_tactile`. The fit cuts towards the median level of the 32–120 Hz band and does not boost. It adds the 10 Hz high-pass, the 120 Hz low-pass, and the sample clamp from the diagram above. `--help` lists the target, resonance, cut, filter, and channel options. PipeWire 1.0 or newer is required.

`cargopit-tui` runs the same path: **Setup → Bass shaker calibration**, or **c** on a Sound device in Tune. After a successful sweep it asks to apply the automatic tactile filter. Yes writes `~/.config/pipewire/pipewire.conf.d/cargopit-tactile.conf`, points matching Sound devices at `cargopit_tactile`, restarts PipeWire, and reloads play. No keeps the CSV. The measurement still belongs to that seat.

## How to install

Build from source. That compiles simapi, simd, and cargopit. It does not configure Steam, audio devices, or wheel firmware.

```bash
git clone https://github.com/M4X1K02/cargopit.git
cd cargopit
git submodule update --init --recursive
./install.sh --from-source
```

Run the script in a terminal so prompts work. Options include `--skip-bridges`, `--build-bridges`, `--deps-only`, `--detect-only`, `--force-native`, `--distrobox`, and `--allow-root`. See `./install.sh --help`.

When it finishes you have:

- `cargopit`, `start-cargopit`, `test-cargopit`, `start-simd`, and `cargopit-tui` in `~/.local/bin`
- configs in `~/.config/simd/` and `~/.config/cargopit/`
- an optional user unit `~/.config/systemd/user/simd.service`

Add `~/.local/bin` to `PATH` if the installer says it is missing. Compiler and library packages are listed under [Building](#building).

**Packages.** Pushing a version tag publishes builds to [Releases](https://github.com/M4X1K02/cargopit/releases):

- `.deb` for Ubuntu, Debian testing, and Debian stable.
- RPMs for Fedora 43 and Fedora 44. Nobara uses the Fedora RPM.
- an x86_64 AppImage
- a Flatpak bundle

simshmbridge is not in those packages. Use the [prebuilt compatibility EXEs](https://github.com/spacefreak18/simshmbridge/releases).

Release preparation and publishing steps are in [RELEASING.md](RELEASING.md).

**Bazzite / Silverblue / Steam Deck (immutable).** Do not layer this with `rpm-ostree`. Use the distrobox helper:

```bash
bash tools/distro/distrobox/install-distrobox.sh
```

From a source checkout, `./install.sh --distrobox` runs that same script.

The helper creates an Arch Linux distrobox named `cargopit` (privileged, with AUR packages and host wrapper scripts), installs simapi and simd, builds cargopit under `~/.local/share/cargopit`, and puts wrapper scripts (`start-simd`, `start-cargopit`, `test-cargopit`, `cargopit-tui`) in `~/.local/bin/`. Uninstall with `bash tools/distro/distrobox/uninstall-distrobox.sh`.

If you already have a legacy `simracing` container from an older install, the helper reuses it and prints a one-line note; new installs use `cargopit`.

**Supported games.** [Supported Sims](https://spacefreak18.github.io/simapi/supportedsims). On Linux some titles need a compatibility exe from simshmbridge. Follow the linked documentation for setup.

## How to use

Startup is the whole session. Cargopit starts simd, then you start the game.

1. Open a terminal and run `cargopit-tui`.
2. On the Rig board, press **p**. That launches `cargopit play`. The same launch is `start-cargopit` if you are not using the TUI.
3. Cargopit starts simd when the simd binary is installed and nothing is already serving `SIMAPI.DAT`. If simd is not installed, install it and start again. That is the one startup step that needs you.
4. Launch the game from Steam as usual.
5. Leave the TUI open. The health gauge is **ready** when simd, cargopit, live SIMAPI, and every configured device are up.

Shared-memory titles still need the bridge EXE in the Steam launch command, in the same Proton prefix as the game:

```bash
SIMD_BRIDGE_EXE=/home/YOU/.local/share/cargopit/simshmbridge/assets/acbridge.exe %command%
```

Exact EXE names: [simd usage](https://spacefreak18.github.io/simapi/simd_usage). Game toggles (AMS2 shared memory, and the rest) are in [HOW-TO-USE.md](HOW-TO-USE.md#steam--game-config).

Stop the session from the Rig board with **x**, or with:

```bash
echo stop | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/cargopit.sock
```

`status` and `reload` use that same socket, one line in and one JSON line out. A hardware check of the devices listed in the config is `test-cargopit` or **t** in the TUI. Press **t** again to stop the test.

Logs: `~/.cache/cargopit/*.log`.

## cargopit-tui

`cargopit-tui` is the manager. It starts, tests, restarts, and stops the stack, edits one device profile shared across games, and follows the title that is actually running. Play and test flags, `simd.config`, Lua scripts, tachometer calibration, and tyre diameters are edited in the TUI. The on-disk config is shown read-only. Set `CARGOPIT_BIN` to the host the TUI should launch. The footer on each screen lists bindings for that view (more complete than the table below).

The frames below are the current UI with a sample profile and a sample SIMAPI session (Assetto Corsa on track, devices present, simd and cargopit running).

### Rig

The Rig board is the home screen. The header shows the profile, play phase, live title, and health. Health is **ready** only when simd, cargopit, live SIMAPI, and every configured device are up. Each row is one device in the shared profile. A missing port or sink is named on that row. The session checklist sits under the list: simd, play, live SIMAPI, devices, sinks, groups, udev, and, when the profile needs them, the bridge EXE and Boxflat or Oversteer. On a wide terminal, Enter focuses the selected device beside the list; on a narrow terminal, Enter opens Tune.

`p` starts play, `R` restarts, `x` stops. `t` tests the selected device. `b` copies the Steam bridge launch option for the current title. `w` opens Boxflat or Oversteer when that wheel is configured.

![Rig board: shared profile and the selected device](docs/tui/dashboard.png)

### Tune

A Sound row starts with the output device, channel, volume, and effect controls. FPS stays at the end of the list. EQ and limiting are not tuned here: route the device to a processor sink as in [Audio filters](#audio-filters). Save writes the config. Apply reloads the devices of a running play session through its control socket when that session plays the same profile, and restarts play otherwise.

![Offline tune for an engine shaker, right channel](docs/tui/tune.png)

### Telemetry

**v** opens Telemetry, which samples `SIMAPI.DAT`: session, rpm, gear, speed, and pedals. Esc returns to the Rig.

![Live telemetry for a sample lap](docs/tui/telemetry.png)

### Setup

**o** opens Setup. Setup follows the sim that is playing. The device profile does not. Flags, `simd.config`, Lua, tachometer XML, tyre diameters, diagnostics, and a read-only view of `cargopit.config` live here. **l** opens Logs. Esc returns to the Rig.

![Settings bound to the running sim](docs/tui/settings.png)


| Keys               | Action                                                         |
| ------------------ | -------------------------------------------------------------- |
| `o` `l` `v`        | Setup, Logs, Telemetry; Esc returns to the Rig                 |
| `p` `R` `x`        | Start, restart, or stop play                                   |
| `b`                | Copy the Steam bridge launch option for the current title      |
| `w`                | Open Boxflat or Oversteer when that wheel is configured        |
| Enter / Space      | Focus tune, or toggle the selected device                      |
| `t`                | Start or stop a hardware test for the selected device          |
| `a` `e` `y` `d`    | Add, edit, duplicate, delete a device                          |
| `T`                | Insert a device template                                       |
| Shift+↑↓           | Reorder devices in the profile                                 |
| `s`                | Save (profile name editor, device forms, Tune)                 |
| `A`                | Apply Tune changes to a running play session (or restart play) |
| `c`                | Bass-shaker seat sweep / phyphox check (Tune or Setup)         |
| `,` `.`            | Previous or next profile; `D` deletes the current profile      |
| `q` / Esc          | Quit; Esc also backs out of nested editors                     |




## Features

- Update loop at 60 fps by default, up to 1000 fps (`play --fps` for telemetry, per-device `fps` in `cargopit.config`), with a modular USB, serial, and sound backend.
- Bass shakers over PulseAudio (including PipeWire's Pulse server): engine rumble (RPM mapped across the calibrated shaker band), gear shifts, ABS, tyre slip/lock, and suspension. Per-device `enabled` and `streamVolume` keys in `cargopit.config`.
- USB haptic pedals and shakers: configured haptic effects on HID hardware, with chassis/tyre gating so rumble stays off when the car is not rolling (no engine-band mapping; that mapping is for Sound devices).
- Tachometers: Revburner only, including existing Revburner XML and `cargopit config tachometer` to write a calibration file.
- Serial output to Arduino and ESP32. Sample sketches for shift lights, simwind, and motor haptics live in `src/arduino/`. Custom serial devices use a [Lua payload format](https://spacefreak18.github.io/simapi/serial_custom).
- Wheels and pedals including Clubsport Elite V3, [Logitech G29](https://spacefreak18.github.io/simapi/logitechg29), Moza R3/R5/R8/R9/KS Pro, Cammus C5/C12, Simagic GT Neo / P1000, and Simnet. Full list: [third-party devices](https://spacefreak18.github.io/simapi/thirdpartydevices).



## Adding More Devices

If a device is not already supported, a USB HID pcap or a pull request with working code is the fastest path.

[https://santeri.pikarinen.com/pages/usb_hid_reverse_engineering/](https://santeri.pikarinen.com/pages/usb_hid_reverse_engineering/)

## Building

GCC 13+ is required (simapi uses C23 enum-with-underlying-type). Debian 12 ships GCC 12 and cannot compile current simapi; use Ubuntu 24.04, a newer GCC, or a release `.deb` when one is published.

This tree depends on the simapi shared-memory headers as a submodule. If they are missing after clone or pull:

```bash
git submodule sync --recursive
git submodule update --init --recursive
```

Then:

```bash
cmake -B build -DENABLE_TESTS=ON -DCMAKE_BUILD_TYPE=Debug
cmake --build build
```

Useful CMake options: `ENABLE_TESTS` and `BUILD_TUI` (default ON; needs cargo). CMake builds the Rust host (`cargopit`) and TUI through cargo.

### Dependencies

Vendored/static copies are listed so their licenses stay visible. PulseAudio is the sound backend.

- libserialport — Arduino / serial devices
- hidapi (hidraw) — USB HID
- libpulse — bass shakers and USB shaker streams
- lua, libproc2 (or libprocps)
- rustc / cargo — host and `cargopit-tui` (rustc 1.88+)
- [simapi](https://github.com/spacefreak18/simapi) (submodule)
- [simshmbridge](https://github.com/spacefreak18/simshmbridge) — optional; shared-memory titles such as Assetto Corsa and Project CARS–related sims

**Arch**

```bash
pacman -S --needed git cmake base-devel curl hidapi lua54 libpulse pkgconf libserialport rust clang procps-ng
```

**Fedora / Nobara**

```bash
dnf install git cmake gcc gcc-c++ make pkgconf-pkg-config curl hidapi-devel lua-devel pulseaudio-libs-devel libserialport-devel procps-ng-devel cargo clang-devel libudev-devel
```

`yder-devel` (needed to build simd) is often missing from Fedora repos. `install.sh` builds yder from source when the package is absent. Extra packages: [https://repo.spacefreak18.xyz/Packages/Fedora/43/](https://repo.spacefreak18.xyz/Packages/Fedora/43/)

**Debian / Ubuntu / Mint**

```bash
apt install build-essential git cmake pkg-config cargo rustc libserialport-dev libhidapi-dev liblua5.4-dev libpulse-dev libproc2-dev libclang-dev libudev-dev
```

Use `liblua5.3-dev` if 5.4 is not in the repo, and `libprocps-dev` if `libproc2-dev` is absent. `libyder-dev` is similarly optional; the installer can build yder.

Ubuntu 24.04's default `cargo` / `rustc` packages are 1.75 and cannot build the Rust host or `cargopit-tui` (needs rustc 1.88+). `./install.sh` installs rustup when the distro toolchain is too old. For a manual build, install [rustup](https://rustup.rs/) or `rustc-1.89` first.

**openSUSE**

```bash
zypper install git cmake gcc gcc-c++ make pkg-config cargo rust hidapi-devel lua-devel libpulse-devel libserialport-devel procps-devel clang-devel libudev-devel
```



## Testing

Automated suite (same as PR CI in `.github/workflows/pr-build.yaml`):

```bash
cmake -B build -DENABLE_TESTS=ON -DCMAKE_BUILD_TYPE=Debug
cmake --build build
ctest --test-dir build --output-on-failure --timeout 300
```

Or run the workspace tests directly:

```bash
cargo test --workspace
```

Hardware check (config must list only connected devices):

```bash
./cargopit test -vv
```

## License

The program is GNU GPL v3 or later. Keep `LICENSE.rst` intact; that file is
the GPL text. Debian-format inventory of this tree and bundled works:
`tools/distro/debian/dpkg/copyright`.


| Component                 | License          | Where                                                                            |
| ------------------------- | ---------------- | -------------------------------------------------------------------------------- |
| cargopit (this fork)      | GPL-3.0-or-later | `LICENSE.rst`                                                                    |
| simapi (submodule)        | LGPL-3.0         | [https://github.com/Spacefreak18/simapi](https://github.com/Spacefreak18/simapi) |
| Lua 5.4                   | MIT              | `packaging/licenses/lua-5.4-LICENSE.txt`                                         |
| ratatui / crossterm (TUI) | MIT              | Cargo crates linked into `cargopit-tui`                                          |




## ToDo

- road and kerb sound haptic effects


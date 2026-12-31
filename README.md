# Cargopit

**Bring your simulator to life.** Cargopit connects live driving and flight telemetry to your Linux rig: wheels, pedals, LEDs, Arduino devices, bass shakers, and more.

> **Pre-alpha · Work in progress**
>
> Features, configuration, and installation may change. Expect bugs and unfinished edges.

```mermaid
flowchart LR
    Game["🎮 Simulator"] --> Simapi["📡 simd + simapi"]
    Simapi --> Cargopit["🕹️ Cargopit"]
    Cargopit --> Hardware["⚙️ Wheels · pedals · LEDs"]
    Cargopit --> Sound["🔊 Bass shakers"]
    Cargopit --> DIY["🔧 Arduino · serial"]
```

## Get started

```bash
git clone https://github.com/M4X1K02/cargopit.git
cd cargopit
git submodule update --init --recursive
./install.sh --from-source
cargopit-tui
```

In the TUI, configure your devices, press **p** to start play, then launch your sim. The Rig board shows session health and what's missing. Press **t** to test a device and **x** to stop play.

Shared-memory games running through Proton may need a bridge launch option: press **b** on the Rig board to copy it. See [supported sims and bridge setup](https://spacefreak18.github.io/simapi/) and [HOW-TO-USE.md](HOW-TO-USE.md) for setup details.

The source installer builds simapi, simd, and Cargopit; it does not configure Steam, audio devices, or wheel firmware. See `./install.sh --help` for options. On Bazzite, Silverblue, or Steam Deck, use `./install.sh --distrobox`. Packages, when published, are available on [Releases](https://github.com/M4X1K02/cargopit/releases); simshmbridge is [separate](https://github.com/spacefreak18/simshmbridge/releases).

## Your session at a glance

| View | What you can do |
| --- | --- |
| **Rig** | Start and stop play, check devices and session readiness, test hardware, and tune a shared profile. |
| **Telemetry** · `v` | See live data and recent history. **Space** pauses; **s** shows the shaker monitor; **← / →** selects a stream. |
| **Setup** · `o` | Edit session settings, simd config, Lua, tachometer and tyre settings, or run diagnostics. |
| **Logs** · `l` | Inspect session logs. |

The footer shows the controls for each view. **Esc** returns to the Rig. On wide terminals, Tune appears alongside the device list; on narrow terminals it opens as a separate view. Save device changes with **s** and apply them to play with **A**.

## From telemetry to hardware

![Telemetry gateway from simulator to Cargopit and connected hardware](docs/diagrams/gateway.svg)

Cargopit starts simd when needed and sends live `SIMAPI.DAT` telemetry to configured devices. It also generates shaker tones. Wheel force feedback stays with tools such as [Boxflat](https://github.com/Lawstorant/boxflat) or [Oversteer](https://github.com/berarma/oversteer); Cargopit can open the companion tool for a configured wheel with **w**.

### Bass shakers

![Haptic streams routed through audio filters to shakers](docs/diagrams/audio-filters.svg)

Route a Sound device to your amplifier or a PipeWire processor sink. For seat-specific EQ, use **Setup → Bass shaker calibration** or **c** on a Sound device in Tune. The sweep uses a phone running [phyphox](https://phyphox.org/docs/remote-interface/); the TUI can create a tactile filter and update matching devices. Details and commands: [HOW-TO-USE.md](HOW-TO-USE.md) and [haptics tools](tools/haptics/).

A new ShakeIt-inspired engine, offline replay, and profile import inspection are experimental. Normal play still uses the existing live renderer. See [offline shaker replay](docs/haptics-replay.md) for usage and limitations.

## Explore further

| | |
| --- | --- |
| **Devices and games** | [Supported hardware and sims](https://spacefreak18.github.io/simapi/) · [Device setup](HOW-TO-USE.md) |
| **Roadmap** | [Rig session plan](docs/rig-session-plan.md) · [Shaker implementation plan](docs/shakeit-implementation-plan.md) |
| **Build and test** | GCC 13+ and Rust 1.88+ are required. Initialize submodules, then run `cmake -B build -DENABLE_TESTS=ON -DCMAKE_BUILD_TYPE=Debug`, `cmake --build build`, and `ctest --test-dir build --output-on-failure --timeout 300`. |
| **Troubleshooting** | Logs: `~/.cache/cargopit/*.log`. The running play session accepts `status`, `reload`, and `stop` on `$XDG_RUNTIME_DIR/cargopit.sock`. |
| **Releases** | [Release preparation](RELEASING.md) · [Changelog](CHANGELOG.md) |

## License

Cargopit is a hard fork of [monocoque](https://github.com/Spacefreak18/monocoque), modified in 2026. Original copyright 2022 Paul Jones. Licensed under [GNU GPL v3 or later](LICENSE.rst); bundled component notices are in [the copyright inventory](tools/distro/debian/dpkg/copyright).

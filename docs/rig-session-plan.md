# Rig session plan

Cargopit is the Linux telemetry-to-device gateway and the session front door. This plan keeps that job easy to run without turning the project into a general sim-racing suite.

User-facing summary: [README.md](../README.md#scope). Agent rules: [AGENTS.md](../AGENTS.md#scope).

## Goal

A session should be startable from Cargopit without the user assembling the Linux stack by hand. The everyday path is: open Cargopit, see whether the rig is ready, fix or hand off the missing step, launch the game, and leave play running.

The engines stay split:

- simd, simapi, and simshmbridge map the game into `SIMAPI.DAT`
- Cargopit ticks USB, serial, and shaker devices from that record
- Boxflat or Oversteer keep wheel force feedback and base settings
- PipeWire keeps haptic EQ, limiting, and sink routing
- a dash or overlay app can read `SIMAPI.DAT` on its own

Cargopit hides the seams. It does not become the owner of every seam.

## Boundary

A feature belongs here when play cannot succeed without it, or when the user is configuring a Cargopit device.

A feature stays out when it would still make sense with Cargopit uninstalled.

| In Cargopit | Outside Cargopit |
| --- | --- |
| Start simd, map or bind the live title, tick devices | Per-game mapper internals and Proton bridge implementation |
| Device profile, presence, Tune, Apply, hardware test | Wheel FFB strength, rotation, pedal curves, vendor presets |
| Shaker tones, sink id, missing-sink status | Parametric EQ editor, limiter UI, PipeWire patchbay |
| Seat sweep that writes `cargopit_tactile` and points Sound devices at it | A general room-correction studio |
| Session checklist and companion handoff | Dash Studio, overlays, fuel and lap analysis |
| Live RPM LEDs, flags, tach, Arduino payloads | Firmware flash, Arduino wiring designer |
| Copy the Steam bridge launch option for this title | Steam library management |

For each companion tool, Cargopit may detect it, report its status, and open it or copy the next action. Cargopit does not import that tool's settings schema, rewrite its config, or rebuild its UI.

## Current state

Already in the tree:

- `cargopit play` starts simd when needed, maps or binds the sim, and ticks devices
- the control socket answers `status`, `reload`, and `stop`
- `cargopit-tui` starts play, edits one shared device profile, and follows the live title
- the Rig board is the home screen: play phase and live-SIMAPI health in the header, the shared device list, and Tune beside the list on a wide terminal
- Rig health is ready only when simd, cargopit, live SIMAPI, and every configured device are up
- the Rig checklist reports groups, udev rules, sinks, live `SIMAPI.DAT`, the bridge, and companion-app presence
- Sound Tune starts with the output device, channel, volume, and effect controls; FPS stays secondary
- a missing port or sink is named on the device row
- the TUI seat sweep writes the tactile filter and points matching Sound devices at `cargopit_tactile`
- Moza serial sharing with Boxflat is part of the play path
- Rig `b` copies the Steam bridge launch option; `w` opens Boxflat or Oversteer when that wheel is configured
- `SIMAPI.DAT` is a published record other programs can read

Still outside Cargopit, or still a user step:

- shared-memory Proton titles need the copied bridge launch option pasted into the Steam launch command
- wheel force feedback and base settings stay in Boxflat or Oversteer
- haptic EQ beyond the generated tactile filter stays in PipeWire or a processor app

## Companion handoff

| Companion | Detect | Report | Hand off |
| --- | --- | --- | --- |
| simd | binary on `PATH` or install prefix | running, mapping, live `SIMAPI.DAT` | start it with play; tell the user to install it when missing |
| simshmbridge | EXE present under the install assets | required for this title; process visible when the game is up | copy the Steam launch option for that EXE |
| Boxflat | `boxflat` on `PATH` or desktop entry | Moza serial port shared or contended | launch Boxflat |
| Oversteer | `oversteer` on `PATH` or desktop entry | Logitech wheel present | launch Oversteer |
| PipeWire processor | sink list, tagged `[processor]` | Sound device id missing or present | point the user at Easy Effects, Carla, or `cargopit_tactile` |
| Dash or overlay app | optional; not required for play | `SIMAPI.DAT` live | leave the app to its own launcher |

Headless `cargopit play` stays valid. The checklist is a TUI concern. Play keeps ticking devices when the TUI is closed.

## Work order

Implement these in order. Each step should leave play, test, and the control socket working.

### 1. Session checklist

Extend the existing health and diagnostics model. Do not add a second status system.

The checklist reports:

- simd running
- live SIMAPI
- bridge required for the live or selected title, and whether that bridge is in place
- configured devices present
- each Sound sink present
- Moza port shared or contended, when a Moza wheel is configured
- groups and udev rules
- companion apps available when the matching hardware is configured

Each failed row has one action. If the fix belongs to Cargopit, do it here: start play, reload, pick a sink, run a test. If the fix belongs to another tool, open that tool or copy the exact next command.

First-run setup uses this same checklist.

### 2. Handoff actions

Add the small actions the checklist needs:

- copy the Steam launch option for the bridge EXE that matches the title
- launch Boxflat when a Moza wheel is configured and Boxflat is installed
- launch Oversteer when a supported Logitech wheel is configured and Oversteer is installed

If the companion is missing, say so and stop. Do not install or configure that companion from Cargopit.

### 3. Shaker path Cargopit already owns

Finish the haptic setup that ends in a Sound device id:

- keep the sink picker and missing-sink status
- run the seat sweep from the TUI
- write the PipeWire drop-in for `cargopit_tactile`
- point matching Sound devices at that sink and reload

After the sink is chosen, EQ editing stays in PipeWire or the processor app.

### 4. Rig language in Tune

Keep the same config keys. Change the labels and grouping so a Sound row reads as a shaker, a channel, and an effect, with test on that row. Host details such as FPS stay available and stay secondary.

### 5. Stop

After those four steps, further work needs a new reason. A missing dash, motion platform, FFB page, or ambient-light layout is another program's job. `SIMAPI.DAT` remains the bus those programs can read.

## Out of scope

Do not add these to Cargopit:

- a plugin SDK or formula engine
- force-feedback or wheel-base settings pages
- a dashboard or overlay compositor
- a motion cueing engine
- Hyperion or Adalight layout
- input remapping or button-box binding
- a general PipeWire graph editor
- vendored Boxflat, Oversteer, Easy Effects, or dash-app UIs

## Done when

- opening Cargopit shows a single ready or not-ready session state
- a missing bridge, sink, device, group, or udev rule is named on that checklist
- a Cargopit-owned failure can be fixed or tested from that screen
- a companion-owned failure offers one handoff action
- play still runs headless, and closing the TUI leaves that play session running
- the tree still contains no FFB editor, dash compositor, motion engine, or audio patchbay

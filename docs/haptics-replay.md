# Experimental offline shaker replay

`cargopit haptics replay input.json output.wav` renders a 48 kHz, 16-bit WAV and prints its rendered PCM peak. It never opens an audio device. The output path must not already exist. This is a development interface; it does not change live playback or migrate profiles, and its effects have not been compared against reference captures.

Example input:

```json
{
  "end_ms": 200,
  "abs_source": "auto",
  "abs_envelope": "hold",
  "verified_abs_flag": false,
  "road_grain": 0.2,
  "seed": 1,
  "frames": [
    {
      "time_ms": 0,
      "speed_kmh": 60,
      "rpm": 4000,
      "max_rpm": 8000,
      "local_y_velocity": 16.7,
      "local_z_velocity": 0.0,
      "brake": 0.5,
      "abs": 0.0,
      "wheel_slip": [0.2, 0.2, 0.2, 0.2],
      "suspension_velocity": [0.0, 0.0, 0.0, 0.0]
    },
    {
      "time_ms": 50,
      "speed_kmh": 60,
      "rpm": 4500,
      "max_rpm": 8000,
      "local_y_velocity": 16.7,
      "local_z_velocity": 0.0,
      "brake": 0.5,
      "abs": 1.0,
      "wheel_slip": [0.7, 0.7, 0.7, 0.7],
      "suspension_velocity": [5.0, 0.0, 0.0, 0.0]
    }
  ]
}
```

Frame times are milliseconds from the start; the first must be zero, times must strictly increase, and `end_ms` must follow the last frame and be at most 600000. Frames are valid unless `valid` is false. A frame expires after 100 ms; the renderer clears effect state and produces silence until a fresh frame arrives. Missing optional input fields are unavailable; an explicit zero is a supported zero. Speed is required by ABS, suspension and road texture; engine needs RPM and either maximum RPM or a learned RPM range. Inferred ABS also needs `wheel_slip`, `brake`, `local_y_velocity`, and `local_z_velocity`; suspension needs `suspension_velocity`. A present ABS value of zero is supported but inactive. In `auto`, a verified mapper uses the game flag; if that frame lacks a flag, ABS is unavailable rather than falling back to slip. An unverified mapper uses the inferred detector if its inputs are available. `game_flag` selects a present flag explicitly and `inferred` selects slip. Do not mark a mapper verified without representative recordings.

Experimental `wheel_spin` and `wheel_lock` each require `speed_kmh`, direct `wheel_slip`, `local_y_velocity` and `local_z_velocity`; spin also requires `gas`, and lock requires `brake`. `wheel_spin_lock` requires both pedals and those shared inputs. It combines the maximum raw spin and lock level and then applies its own independent shaping. Missing or invalid required inputs make the respective effect unavailable. A supported zero slip sample remains inactive and does not fall back to a wheel-speed estimate. These provisional effects use a 44 Hz carrier and have not been verified against matched reference captures or enabled in live playback.

Experimental `traction_control` requires an explicitly routed effect and both `speed_kmh` and `tc_active` in each frame. `tc_active` must represent actual intervention, not the driver's TC setting: zero is inactive, a positive value is active, and a missing, negative or invalid value makes the effect unavailable. It uses a provisional 44 Hz carrier, speed-scaled level and 80 ms hold, with silence at standstill. Its behavior and mapper flags are not validated against matched captures, and it is not enabled in live playback.

Experimental `speed` requires `speed_kmh` and an explicit route. Its level rises linearly from zero at `min_kmh` to full at `max_kmh`, then applies `shaping.speed`. Optional `"speed":{"min_kmh":20,"max_kmh":120,"frequency_hz":40}` configures the band and fixed carrier; defaults are 0–200 km/h and 50 Hz. The minimum must be nonnegative and below the maximum, and frequency must be positive and no greater than 20000 Hz; all values must be finite. Missing or stale speed is unavailable, while a supported zero is silent. The default band and carrier are provisional and have not been compared against matched reference captures; the effect is not enabled in live playback.

Experimental `lateral_g` and `longitudinal_g` require explicitly routed effects and signed replay-frame values in units of g. Positive lateral values route to `right` and negative to `left`; positive longitudinal values route to `front` and negative to `rear`. `all` selects the aggregate. Each accepts `{"full_scale_g":2,"frequency_hz":50}` and its own shaping settings. Missing or stale input is unavailable and zero is silent. The sign conventions and defaults are provisional; host mapper capabilities and reference captures have not been verified.

Experimental `impact` requires an explicit route and all three local velocity fields (`local_x_velocity`, `local_y_velocity`, `local_z_velocity`) in m/s. It arms on the first valid frame, then uses the magnitude of the change between consecutive fresh samples; it holds the shaped level for 80 ms. Optional `"impact":{"threshold_mps":1,"full_scale_mps":5,"frequency_hz":50}` configures the band and fixed carrier, and `shaping.impact` controls the response. The threshold must be nonnegative and below full scale; frequency must be finite and in (0, 20000] Hz. Missing, invalid or stale input clears the hold and history, so a returning frame arms without triggering. The defaults and mapper velocity units remain unverified against matched captures. This effect is not enabled in live playback.

Experimental `wing_load` requires an explicit route and both `pitch_rate` and `roll_rate` in each frame. Its level follows the recovered flight reference: the rate combination `sqrt((pitch * 2)^2 + (roll / 2)^2)` is normalized against `150 - sensitivity / 100 * 150` and squared. Optional `"wing_load":{"sensitivity":50,"frequency_hz":50}` configures the reference sensitivity and fixed carrier; sensitivity must be finite within 0..100 and frequency in (0, 20000] Hz. At sensitivity 100 the reference range collapses to zero, where the reference divides by zero; any positive load then reads full scale. Missing, stale or invalid rates are unavailable rather than zero. Mapper units, the airborne capability gate and reference captures remain unverified; this effect is not enabled in live playback.

Experimental `touchdown` requires an explicit route and `ground_contacts` in each frame. The first frame arms silently; an increase in the contact count emits a gain-1.0 pulse held for 80 ms, while an equal or lower count stays quiet. Optional `"touchdown":{"frequency_hz":50}` configures the fixed carrier; frequency must be finite and in (0, 20000] Hz. Missing, stale, invalid or backwards input clears the pulse and history. The mapper units and the reference pulse-filter equivalence remain unverified against matched captures; this effect is not enabled in live playback.

Experimental `jump` requires an explicit route and per-axle landing forces (`landing_force_front`, `landing_force_rear`). Each axle is independent: a positive force re-arms that placement and holds its normalized level (`force / full_scale_force`, clamped to 0..1) for `normalized * 90 + 80` milliseconds; the reference leaves this level unclamped, and this implementation clamps it. Optional `"jump":{"full_scale_force":5,"frequency_hz":50}` configures the divisor and fixed carrier; the full scale must be positive and finite and frequency in (0, 20000] Hz. A missing force clears only its placement; invalid settings or shape clear both. The `all` location selects the stronger axle. Mapper units, the landing-effect capability gate and reference captures remain unverified; this effect is not enabled in live playback.

Experimental `gear_grinding` requires an explicit route and the `gear_grinding` signal plus `rpm` and `max_rpm` in each frame. While the grinding signal is positive, the level is the RPM percent (`rpm / max_rpm`, clamped to 0..1) divided by the reference full-scale 0.8 and clamped; a non-positive signal is supported but quiet. Optional `"gear_grinding":{"frequency_hz":44}` configures the fixed carrier, matching the recovered container default; frequency must be finite and in (0, 20000] Hz. A missing signal, RPM or maximum, a non-finite signal or a zero maximum is unavailable. The game-specific grinding units and the iRacing/BeamNG capability gate remain unverified against matched captures; this effect is not enabled in live playback.

Experimental `missed_gear` requires an explicit route and `gear`, `clutch`, `gear_engaged`, `rpm` and `max_rpm` in each frame. It outputs the RPM fraction `rpm / (max_rpm + 1)`, clamped to 0..1, only while the reported gear is neutral (encoded 1), the clutch is below 20 percent and the runtime gear-engaged state is set; the reference leaves the level unclamped. The engaged state is controller UI state rather than telemetry, so captures must supply it explicitly. Optional `"missed_gear":{"frequency_hz":44}` configures the fixed carrier, matching the recovered container default; frequency must be finite and in (0, 20000] Hz. Any missing input or a non-finite clutch is unavailable; a gear outside neutral, a high clutch or a cleared engaged state is supported but quiet. Mapper units and reference captures remain unverified; this effect is not enabled in live playback.

Experimental `wheel_rumble` requires an explicit route and the per-wheel `wheel_rumble` signals plus `speed_kmh` in each frame; optional `wheels_on_kerbs` separates rumble strips from grass. With kerb data, a wheel on a kerb outputs its strip level and a wheel off-kerb with a positive signal outputs a grass level that ramps down toward `ramp_down_to` percent over `ramp_down_delay + 500` milliseconds; without kerb data any positive signal is a strip level. Each corner outputs the stronger of its own wheel and the other wheels attenuated by `1 - localization/100`, and the level scales with the speed fraction `abs(speed) / max_effect_speed`, clamped to 0..1. Optional `"wheel_rumble":{"max_effect_speed":80,"ramp_down_delay":1000,"ramp_down_to":25,"use_vibration_ramp_down":true,"localization":50,"frequency_hz":44}` configures the recovered container defaults; the maximum speed must be positive and finite, the delay nonnegative and finite, `ramp_down_to` and localization in 0..=100, and frequency in (0, 20000] Hz. The reference's randomized grass pulse transients and speed-dependent pulse frequencies are not reproduced; this is the deterministic level path at the container's fixed carrier, so replays stay reproducible. Missing, stale or non-finite inputs or invalid settings are unavailable; a quiet wheel is supported but inactive. Mapper units, the WheelsRumble capability gate and reference captures remain unverified; this effect is not enabled in live playback.

Experimental `speed_curving` requires an explicit route and `speed_kmh` plus `yaw_rate` (signed, degrees per second) in each frame. It ports ShakeIt's localized-speed effect: the level is the clamped band `Offset(low_speed, max, abs(speed))` shaped by the curvature bias `Offset(-span, span, yaw) * 2 - 1` with `span = (101 - curvature) / 100 * 100`, giving `band * (1 - bias)` or, with `only_in_turns`, `band * max(0, -2 * bias)`; the `right` location negates the yaw rate like the reference Right instance while `all` and `left` keep its sign. `max` is `high_speed`, or with `auto_max_speed` the adaptive maximum that ratchets toward the observed speed by at most 2 kmh per frame, scaled by `max_speed_percent / 100`. Optional `"speed_curving":{"low_speed":5,"high_speed":120,"auto_max_speed":true,"max_speed_percent":90,"only_in_turns":false,"curvature":50,"frequency_hz":55}` configures the recovered container defaults; low and high speed must be finite and nonnegative, `max_speed_percent` and `curvature` in 0..=100, and frequency in (0, 20000] Hz. The reference's raw value can reach 2.0; this implementation clamps levels to 0..1 like every other effect. The reference prefers the calibrated GroundSpeed and DefaultMaxSpeed fields, which host telemetry does not provide; speed uses the frame's `speed_kmh` and the adaptive maximum starts from zero, which saturates the band at steady speed. Missing, stale or non-finite inputs or invalid settings are unavailable; straight driving is supported but the curvature bias can silence it. Mapper units, the yaw sign convention and reference captures remain unverified; this effect is not enabled in live playback.

`abs_envelope` accepts `hold` or `legacy_gate`; `road_grain` ranges from zero to one and `seed` controls repeatability. `channels` selects mono (1, the default), stereo (2), quad (4), 5.1 (6), or 7.1 (8). Quad channels are front left, front right, rear left and rear right. The 5.1 order is front left, front right, center, LFE, rear left and rear right; 7.1 adds side left and side right. Surround files use WAVE_FORMAT_EXTENSIBLE channel masks. Without `routes`, the available default effects (`abs`, `suspension`, `road`, `engine`, and `gear`) go to every channel. `wheel_spin`, `wheel_lock`, `wheel_spin_lock`, `traction_loss`, `traction_control`, `speed`, `lateral_g`, `longitudinal_g`, `impact`, `wing_load`, `touchdown`, `jump`, `gear_grinding`, `missed_gear`, `wheel_rumble` and `speed_curving` require explicit routes. With `routes`, only explicitly listed routes are active. For example, `"routes":[{"effect":"engine","channel":1,"gain":0.5}]` sends Engine to the right channel of a stereo file. Channel indices are zero-based, gain ranges from zero to one, and an optional `mute` disables a route. `global_gain` controls the summed mix; `ceiling` sets the final hard PCM limit. Both range from zero to one and default to one.

Each route has an optional `location`, defaulting to `all`. For suspension, wheel spin, wheel lock and combined wheel spin/lock, `all` selects the aggregate signal; the additional locations `front_left`, `front_right`, `rear_left` and `rear_right` select independent wheel signals. `traction_loss`, `lateral_g` and `speed_curving` accept `all`, `left` and `right`; `longitudinal_g` accepts `all`, `front` and `rear`; `jump` accepts `all`, `front` and `rear`. Other effects currently accept only `all`. For example, these routes send each suspension corner to its corresponding quad channel:

```json
"channels": 4,
"routes": [
  {"effect": "suspension", "location": "front_left",  "channel": 0},
  {"effect": "suspension", "location": "front_right", "channel": 1},
  {"effect": "suspension", "location": "rear_left",   "channel": 2},
  {"effect": "suspension", "location": "rear_right",  "channel": 3}
]
```

Suspension velocities and wheel slip use the same front-left, front-right, rear-left, rear-right order. Aggregate and corner routes are independent voices; routing both to the same channel sums them. Location routing is currently available only in offline replay.

Optional `effects` and `groups` entries add effect and group gain, mute and solo. For example, `"groups":[{"name":"motor","gain":0.5}],"effects":[{"effect":"engine","group":"motor","gain":0.8,"priority":2}]` scales the engine routes by both gains. Each effect may appear once and refer to one existing group; group names must be unique. `profile_gain` and `global_gain` scale the sum before the final ceiling. All gains range from zero to one. Solo selection includes unmuted solo routes, effects and groups; mute always wins.

Optional `channel_trims` scales each output channel before the final PCM ceiling, for example `"channel_trims":[0.5,2.0]` for stereo. Supply exactly one finite, nonnegative value per channel; values above one are allowed. The default is one for every channel. This is an offline replay setting and does not change live output or authorize migration.

Optional `"ducking":{"attenuation":0.25,"threshold":0.05}` attenuates lower-priority effects on each channel while a higher-priority routed effect exceeds the threshold on that channel. Attenuation and threshold range from zero to one; threshold is evaluated against command level after route, effect and group gains, before profile and global gains. An unavailable, muted, unrouted or zero-level effect does not trigger ducking. Priorities are nonnegative integers from 0 to 255 and default to zero.

Experimental `traction_loss` requires `speed_kmh`, `local_x_velocity`, `local_y_velocity` and boolean `airborne`. Missing or invalid inputs make it unavailable; a supported airborne frame is silent. Its provisional 50 Hz detector splits the signed lateral-to-forward velocity ratio into left and right signals, with a speed ramp from zero to full at 5 km/h. The aggregate uses the stronger side. Matched-capture validation and live integration remain pending.

The seeded grain and suspension response are initial approximations, not verified reproductions. Input and output levels are normalized; the reported peak is a PCM measurement, not a physical output level.

Each reference effect accepts optional level shaping. For example, `"shaping":{"engine":{"threshold":0.1,"gamma":2.0,"minimum_force":0.15,"pitch_source":"post_shape","curve":[[0,0],[0.5,0.3],[1,1]]}}` gates the first 10%, remaps the remainder to zero through one, applies the exponent and optional curve, then applies the minimum active force. Silence remains silent. Threshold must be in `[0,1)`, gamma must be positive, and minimum force must be in `[0,1]`. A curve has 2–16 points with strictly increasing x values, starts at `[0,0]`, ends at x=1, and keeps both coordinates in `[0,1]`. Segments use cubic Hermite interpolation with zero slope at control points. Omitted settings use identity shaping. `pitch_source` is `pre_shape` by default; `post_shape` changes the engine and road frequency sweep to follow the shaped level. ABS and suspension currently use fixed carrier frequencies.

Each recorded frame is passed to the detectors once at its timestamp. Between frames, the renderer advances the effect envelopes without inventing additional telemetry samples.

The optional `gear` frame field uses SIMAPI's numeric convention: reverse is 0, neutral is 1, and forward gears start at 2. A missing gear clears the detector; the first available value establishes its baseline without a pulse. The reference gear effect uses a 44 Hz carrier and an 80 ms hold. `gear_mode` can be `always` (default), `engage`, or `disengage`; `gear_debounce_ms` defaults to 100 and applies to re-engagement from neutral in `always` mode. This behavior is based on the inspected effect settings and remains unverified against a matched capture.

Add `--trace trace.jsonl` to write versioned diagnostics alongside the WAV. Each record describes a replay interval and includes freshness, ABS trigger source, normalized raw and shaped levels, post-envelope level, oscillator frequency and command level, plus the channel and route configuration. The `suspension_corners`, `wheel_spin_corners`, `wheel_lock_corners` and `wheel_spin_lock_corners` arrays report those levels for front left, front right, rear left and rear right, in that order; the corresponding effect fields report aggregate signals. Traction-loss diagnostics use `traction_loss`, `traction_loss_left` and `traction_loss_right`; G-force diagnostics similarly expose aggregate and directional values; `impact` reports its raw, shaped and held levels; `wing_load` and `touchdown` report their normalized levels; jump diagnostics use `jump` (the stronger axle), `jump_front` and `jump_rear`; `gear_grinding` and `missed_gear` report their normalized levels; wheel rumble diagnostics use `wheel_rumble` (the strongest wheel) and the `wheel_rumble_corners` array in front left, front right, rear left, rear right order; speed curving diagnostics use `speed_curving` (the normal-sign instance) and `speed_curving_right` (the yaw-negated Right instance). `null` levels mean unavailable input; zero is a supported but inactive signal. Between frames, raw and shaped levels describe the most recent recorded sample while post-envelope levels continue to advance. Command levels are not PCM peaks; the CLI reports the separately measured rendered PCM peak per channel. The trace is an offline reference-engine diagnostic and does not yet extend the live shaker monitor.

Telemetry calibration can be learned from the valid frames of a replay with `cargopit haptics calibration learn input.json calibration.json GAME CAR`. Optional `wheel_speed` (four values) and `roll` fields are recorded alongside RPM, slip and suspension. Use `haptics calibration status calibration.json GAME CAR` to inspect the learned peaks, sample counts, freeze state and sensitivity without modifying the file. Set sensitivity with `haptics calibration sensitivity calibration.json GAME CAR VALUE` (0 through 2). Use `haptics calibration freeze calibration.json GAME CAR on` or `off` to control learning, and `haptics calibration reset calibration.json GAME CAR` to clear learned ranges. Reset preserves the freeze and sensitivity settings.

Pass `--calibration calibration.json GAME CAR` after the replay output path to apply learned RPM, slip and suspension ranges and sensitivity. Suspension is scaled to the experimental detector's reference range. Wheel-speed and roll ranges are stored but are not yet applied to effects. Calibration remains independent of seat-response EQ and never changes live playback.

For offline replay, `--profile book.json GAME CAR` selects settings from a versioned profile book. When this option is used, the replay input must contain only `end_ms` and `frames`; all replay settings come from the selected profile, with omitted settings using their normal defaults. For example:

```json
{
  "version": 1,
  "profiles": [
    {"name": "rally-car", "settings": {"channels": 2, "routes": [{"effect": "engine", "channel": 1}]}},
    {"name": "rally-default", "settings": {"channels": 2}},
    {"name": "default", "settings": {}}
  ],
  "bindings": [
    {"game": "rally", "car": "car1", "profile": "rally-car"},
    {"game": "rally", "car": null, "profile": "rally-default"},
    {"game": null, "car": null, "profile": "default"}
  ]
}
```

For example, `cargopit haptics replay input.json output.wav --profile book.json rally car1` selects `rally-car`. Selection tries the exact game and car, then the game default, then the global default. A missing matching binding is an error. Profile storage and selection are experimental and do not affect live playback; UI management remains pending.

The experimental profile CLI manages these offline books:

```text
cargopit haptics profile add book.json NAME settings.json
cargopit haptics profile bind book.json NAME global
cargopit haptics profile bind book.json NAME game GAME
cargopit haptics profile bind book.json NAME car GAME CAR
cargopit haptics profile clone book.json SOURCE NAME
cargopit haptics profile gain book.json NAME 0.5
cargopit haptics profile mute book.json NAME engine on
cargopit haptics profile mute book.json NAME engine off
cargopit haptics profile effect-gain book.json NAME engine 0.5
cargopit haptics profile group-set book.json NAME motor 0.8 off off
cargopit haptics profile group-assign book.json NAME engine motor
cargopit haptics profile group-unassign book.json NAME engine
cargopit haptics profile route-clear book.json NAME
cargopit haptics profile route-set book.json NAME engine all 1 0.5 off off
cargopit haptics profile route-remove book.json NAME engine all 1
cargopit haptics profile export book.json NAME settings.json with-routing
cargopit haptics profile export book.json NAME settings.json without-routing
cargopit haptics profile list book.json
```

`add` reads a JSON object of replay settings and creates the book if necessary; timeline fields belong in replay input, not profile settings. `bind` replaces the binding for the selected scope. `list` prints the book. `export` creates a new settings file; `without-routing` writes an empty route list so the exported settings remain silent until routes are added. Profile CLI writes coordinate through a persistent `.lock` sidecar beside the book. Direct external edits do not participate in this coordination.

`gain` sets the offline profile gain from zero to one. `mute` turns an effect's mute flag on or off while retaining its other settings. `effect-gain` adjusts a single effect. `group-set` creates or updates a group with gain, mute and solo flags; `group-assign` attaches an effect to an existing group and `group-unassign` removes the assignment. `route-clear` explicitly replaces all routes with an empty, silent list. `route-set` adds or replaces an effect/location/channel route with gain, mute and solo values, and `route-remove` deletes it. A profile using implicit default routes must first be cleared before editing its routes. Edits reject invalid routes or ambiguous duplicates. These commands do not change live playback.

To inspect an exported ShakeIt JSON profile without activating it, run `cargopit haptics import inspect source.json report.json [--mapping map.json] [--global-gain 50]`. The optional mapping is a JSON object from exact Windows output settings keys to PipeWire sink names, for example `{"windows-output-id":"sink-name"}`. The optional `--global-gain` supplies ShakeIt's global gain as a percentage when the profile explicitly inherits that external setting; it does not override an enabled profile gain. The supplied value is recorded in the report. The report retains the original JSON and records discovered effects, formulas, output mappings and diagnostics. Its `candidate_settings` contains an empty route list and can include gain and mute controls for one unambiguous RPM or ABS container when it supplies valid `Gain` and `IsEnabled` fields; an omitted `IsMuted` means false. For nested effects, supported unconditional group gain and mute controls are combined into a replay group only when every ancestor has valid controls. Conditional or unknown groups and ambiguous, duplicate or invalid supported containers are not converted. A valid enabled profile gain is also included when explicitly supplied. Source percentages are normalized to the replay gain range.

For review, each output's `decoded_maps` lists explicit serialized channel entries with their source paths, zero-based indices, enabled flags, gains, and any names, frequencies or button conditions. The original effect and global maps remain in the report. Malformed maps, including duplicate channel indices, are retained without partial decoding and receive diagnostics.

All candidate routes and imported formulas remain disabled, including mapped routes. ShakeIt has separate effect-to-logical and logical-to-hardware mapping stages, including preset and inherited mappings; replay does not yet represent the full multi-sink mapping. For an RPM `ToneOutput`, an explicit `FrequencyBasedOnPreFilter` setting is retained as the candidate's pitch source; the response and frequency range are not yet converted, so this does not establish equivalent output. Other response settings, filters, channel assignments, conditional groups and formulas are not converted, and unsupported entries remain in the original JSON and diagnostics for review. The report path must not already exist. Full profile conversion and formula execution remain pending.

`cargopit haptics migrate --check [--config config-file]` currently performs a read-only configuration preflight and prints a JSON report. It reports legacy sound devices, effective route metadata and known blockers; it does not render comparison cases or authorize migration. A blocked profile makes the command exit unsuccessfully. A profile with no active shakers is reported separately and is not an eligible upgrade. Without `--config`, the command reads the normal configuration path. `--apply` and rollback are not implemented.

For a manual, virtual-sink investigation, export a matched legacy/candidate pair for one enabled Sound entry and one explicitly routed replay effect:

```sh
cargo run -p cargopit --example shaker_pair -- CONFIG PROFILE_INDEX DEVICE_INDEX REPLAY_JSON SUPPORTS_HAPTICS NEW_PAIR_DIR
python3 tests/manual/shaker-pair-sink-isolated.py NEW_PAIR_DIR NEW_REPORT_DIR
```

`SUPPORTS_HAPTICS` is `true` or `false` and must match the source simulator's capability; the exporter does not infer or verify it. The exporter uses the configuration's sink identity to validate the paired routes; it does not open that sink. It writes signed 16-bit, 48 kHz PCM before Pulse stream gain and channel masking. The second command starts a private PipeWire/Pulse server and null sink, applies the configured stream volume and channel mask, and captures the two streams separately. It requires `dbus-run-session`, PipeWire, WirePlumber, `pactl`, `paplay` and `parec`; the current experiment supports mono and stereo only. It adds a synchronization marker to the private sink and records its monitor, without playing to the configured hardware sink.

Both engines receive the latest source sample at the legacy device's configured update ticks. The comparison rejects stale inputs and device intervals of 100 ms or more because replay cannot represent the independent freshness and detector schedules needed for those rates. This models a future live adapter using the same cadence; it does not validate that adapter.

To fit and re-render several independently chosen cases against the offline Pulse gain model:

```sh
cargo run -p cargopit --example shaker_fit -- CONFIG PROFILE_INDEX DEVICE_INDEX SUPPORTS_HAPTICS RMS_THRESHOLD WINDOW_MS CASE_JSON... [--new-event LEGACY_SYNTHETIC_JSON CANDIDATE_EVENT_JSON]...
```

The caller chooses the activity threshold and window duration. The tool selects windows where any legacy channel exceeds that RMS threshold, then checks the aggregate RMS of the selected samples and the full-case peak independently for each active output channel. It fits shared trims across the cases and checks the actual re-rendered output. Each optional `--new-event` pair limits the candidate event's peak against a caller-supplied synthetic legacy replay of the same effect and route, without imposing an RMS target on that event. The caller must establish that the synthetic ceiling is appropriate; the tool cannot establish event correspondence. The report is explicitly model-only and cannot authorize migration. Supply representative cases and synthetic event ceilings. Silence, missing baselines and incompatible cases fail closed.

The report compares peaks over the full capture and RMS over 100 ms windows where the legacy monitor exceeds 0.001 RMS. It also counts windows where both streams or only one stream exceed that threshold. Marker alignment is approximate; the threshold and window counts describe this investigation, not verified event timing. Select representative, fresh input cases independently, fit trims on separate cases and re-render them before drawing conclusions. A single mixed digital monitor or a virtual sink cannot establish physical output, combined-effect behavior, all per-channel gates, synthetic event ceilings or migration eligibility. Telemetry snapshots collected without an atomic source can contain torn frames, and unverified mapper capabilities or units remain unverified in replay.

For aligned, single-tone reference captures, `python3 tools/haptics/compare_captures.py reference.wav candidate.wav --reference-channel 0 --candidate-channel 1 --tick-ms 10 --threshold 0.1` compares event onset and release within one tick and estimates each event's carrier from zero crossings (1 Hz tolerance). Inputs must have the same rate and duration and use uncompressed 16-bit PCM. The threshold is a caller-selected normalized per-tick RMS level; choose it from the capture's noise floor and inspect event boundaries. Silent channels, insufficient crossings, mismatched event counts and incompatible files are rejected. This method assumes a reasonably clean, approximately constant single carrier: noise, mixed tones, sweeps, filtering, resampling, or a poor threshold can make its measurements misleading. It does not measure rendered peak equivalence, validate the alignment, or authorize migration. No reference capture has been validated by the synthetic tests.

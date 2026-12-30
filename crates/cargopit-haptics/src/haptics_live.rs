//! Experimental PCM source for a single mix bus. It is not selected by play mode.

use std::time::{Duration, Instant};

use cargopit_devices::transport::{PulsePlayback, PULSE_RATE};

use super::*;

const MAX_FRAME_AGE: Duration = Duration::from_millis(MAX_FRAME_AGE_MS);
const BYTES_PER_SAMPLE: usize = SAMPLE_BYTES as usize;

/// Explicitly verified fields in a host telemetry mapper. A false field is
/// unavailable, including when its value in shared memory happens to be zero.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostCapabilities {
    pub speed: bool,
    pub rpm: bool,
    pub max_rpm: bool,
    pub gear: bool,
    pub local_x_velocity: bool,
    pub local_y_velocity: bool,
    pub local_z_velocity: bool,
    pub brake: bool,
    pub gas: bool,
    pub abs: bool,
    pub wheel_slip: bool,
    pub suspension_velocity: bool,
}

impl HostCapabilities {
    fn frame(self, telemetry: &Telemetry, valid: bool) -> Frame {
        Frame {
            time_ms: 0,
            valid,
            speed_kmh: self.speed.then(|| telemetry.velocity()),
            rpm: self.rpm.then(|| telemetry.rpms()),
            max_rpm: self.max_rpm.then(|| telemetry.maxrpm()),
            gear: self.gear.then(|| telemetry.gear()),
            local_x_velocity: self.local_x_velocity.then(|| telemetry.x_velocity()),
            local_y_velocity: self.local_y_velocity.then(|| telemetry.y_velocity()),
            local_z_velocity: self.local_z_velocity.then(|| telemetry.z_velocity()),
            brake: self.brake.then(|| telemetry.brake()),
            gas: self.gas.then(|| telemetry.gas()),
            abs: self.abs.then(|| telemetry.abs()),
            wheel_slip: self
                .wheel_slip
                .then(|| std::array::from_fn(|index| telemetry.tyre_slip(index))),
            suspension_velocity: self
                .suspension_velocity
                .then(|| std::array::from_fn(|index| telemetry.susp_velocity(index))),
            // These inputs are not represented in the host Telemetry API.
            airborne: None,
            tc_active: None,
            wheel_speed: None,
            roll: None,
            lateral_g: None,
            longitudinal_g: None,
            yaw_rate: None,
            pitch_rate: None,
            roll_rate: None,
            ground_contacts: None,
            landing_force_front: None,
            landing_force_rear: None,
            gear_grinding: None,
            clutch: None,
            gear_engaged: None,
            wheel_rumble: None,
            wheels_on_kerbs: None,
        }
    }
}

/// One sink's renderer. Callers must update it with fresh frames while connected.
/// The Pulse source must use this instance's configured channel count and sample rate.
pub struct LiveMix {
    bus: MixBus,
    channels: usize,
    engine: ReferenceEngine,
    tc: TractionControl,
    impact: Impact,
    impact_settings: ImpactSettings,
    impact_shape: LevelShape,
    touchdown: Touchdown,
    touchdown_settings: TouchdownSettings,
    touchdown_shape: LevelShape,
    jump: Jump,
    jump_settings: JumpSettings,
    jump_shape: LevelShape,
    wing_load_settings: WingLoadSettings,
    wing_load_shape: LevelShape,
    gear_grinding_settings: GearGrindingSettings,
    gear_grinding_shape: LevelShape,
    missed_gear_settings: MissedGearSettings,
    missed_gear_shape: LevelShape,
    wheel_rumble: WheelRumble,
    wheel_rumble_settings: WheelRumbleSettings,
    wheel_rumble_shape: LevelShape,
    speed_curving: SpeedCurving,
    speed_curving_settings: SpeedCurvingSettings,
    speed_curving_shape: LevelShape,
    traction_shape: LevelShape,
    tc_shape: LevelShape,
    speed_shape: LevelShape,
    speed_settings: SpeedSettings,
    g_shape: LevelShape,
    g_settings: GForceSettings,
    longitudinal_g_shape: LevelShape,
    longitudinal_g_settings: GForceSettings,
    verified_abs_flag: bool,
    calibration: Option<Calibration>,
    frame: Option<Frame>,
    last_frame: Option<Instant>,
    last_time: Option<Instant>,
    origin: Instant,
    connected: bool,
    active: bool,
    peaks: Vec<f32>,
}

impl LiveMix {
    /// Compile the same routing and effect settings as offline replay.
    pub fn new(replay: &Replay, calibration: Option<Calibration>) -> Result<Self, &'static str> {
        if SAMPLE_RATE != PULSE_RATE {
            return Err("replay and Pulse sample rates differ");
        }
        let bus = replay.compile_bus()?;
        let shapes = replay.shaping.compile()?;
        let traction_shape = replay.shaping.traction_loss.compile()?;
        let impact_shape = replay.shaping.impact.compile()?;
        let tc_shape = replay.shaping.traction_control.compile()?;
        let speed_shape = replay.shaping.speed.compile()?;
        let g_shape = replay.shaping.lateral_g.compile()?;
        let longitudinal_g_shape = replay.shaping.longitudinal_g.compile()?;
        let touchdown_shape = replay.shaping.touchdown.compile()?;
        let jump_shape = replay.shaping.jump.compile()?;
        let wing_load_shape = replay.shaping.wing_load.compile()?;
        let gear_grinding_shape = replay.shaping.gear_grinding.compile()?;
        let missed_gear_shape = replay.shaping.missed_gear.compile()?;
        let wheel_rumble_shape = replay.shaping.wheel_rumble.compile()?;
        let speed_curving_shape = replay.shaping.speed_curving.compile()?;
        let gear_settings = GearSettings {
            mode: replay.gear_mode.into(),
            debounce: Duration::from_millis(replay.gear_debounce_ms),
        };
        let channels = usize::from(replay.channels);
        Ok(Self {
            bus,
            channels,
            engine: ReferenceEngine::with_settings(
                replay.abs_source.into(),
                replay.abs_envelope.into(),
                gear_settings,
                shapes,
            ),
            tc: TractionControl::default(),
            impact: Impact::default(),
            impact_settings: replay.impact.into(),
            impact_shape,
            touchdown: Touchdown::default(),
            touchdown_settings: replay.touchdown.into(),
            touchdown_shape,
            jump: Jump::default(),
            jump_settings: replay.jump.into(),
            jump_shape,
            wing_load_settings: replay.wing_load.into(),
            wing_load_shape,
            gear_grinding_settings: replay.gear_grinding.into(),
            gear_grinding_shape,
            missed_gear_settings: replay.missed_gear.into(),
            missed_gear_shape,
            wheel_rumble: WheelRumble::default(),
            wheel_rumble_settings: replay.wheel_rumble.into(),
            wheel_rumble_shape,
            speed_curving: SpeedCurving::default(),
            speed_curving_settings: replay.speed_curving.into(),
            speed_curving_shape,
            traction_shape,
            tc_shape,
            speed_shape,
            speed_settings: replay.speed.into(),
            g_shape,
            g_settings: replay.lateral_g.into(),
            longitudinal_g_shape,
            longitudinal_g_settings: replay.longitudinal_g.into(),
            verified_abs_flag: replay.verified_abs_flag,
            calibration,
            frame: None,
            last_frame: None,
            last_time: None,
            origin: Instant::now(),
            connected: false,
            active: false,
            peaks: vec![0.0; channels],
        })
    }

    /// Process one telemetry sample. Updates while disconnected are ignored.
    pub fn update(&mut self, frame: Frame) {
        self.update_at(frame, Instant::now());
    }

    /// Submit shared-memory telemetry using an independently verified mapper
    /// capability set. No effect is enabled merely because memory contains a
    /// default zero; the caller must also supply the current validity state.
    pub fn update_telemetry(
        &mut self,
        telemetry: &Telemetry,
        capabilities: HostCapabilities,
        valid: bool,
    ) {
        self.update(capabilities.frame(telemetry, valid));
    }

    /// Number of interleaved S16LE channels required by this bus.
    pub fn channels(&self) -> u8 {
        self.channels as u8
    }

    /// Read and reset the quantized output peaks since the last read.
    pub fn take_peaks(&mut self) -> Vec<f32> {
        std::mem::replace(&mut self.peaks, vec![0.0; self.channels])
    }

    fn reset(&mut self, now: Instant) {
        let time = now.saturating_duration_since(self.origin);
        self.engine.advance(time, false);
        self.tc.advance(time, false);
        self.impact
            .advance(time, false, self.impact_settings.frequency_hz);
        self.touchdown
            .advance(time, false, self.touchdown_settings.frequency_hz);
        self.jump
            .advance(time, false, self.jump_settings, self.jump_shape);
        self.wheel_rumble.advance(
            time,
            false,
            self.wheel_rumble_settings,
            self.wheel_rumble_shape,
        );
        self.speed_curving.advance(time, false);
        self.frame = None;
        self.last_frame = None;
        self.last_time = None;
        self.active = false;
    }

    fn fresh_at(&self, now: Instant) -> bool {
        self.connected
            && self.last_frame.is_some_and(|last| {
                now.checked_duration_since(last)
                    .is_some_and(|age| age < MAX_FRAME_AGE)
            })
            && self.last_time.is_none_or(|last| now >= last)
    }

    fn update_at(&mut self, frame: Frame, now: Instant) {
        if !self.connected || !valid_frame(&frame) {
            self.reset(now);
            return;
        }
        if !self.fresh_at(now) {
            self.reset(now);
        }
        let time = now.saturating_duration_since(self.origin);
        let mut telemetry = frame.telemetry();
        if let Some(calibration) = &self.calibration {
            apply_calibration(&mut telemetry, &frame, calibration);
        }
        self.engine.update(
            time,
            &telemetry,
            frame.capabilities(self.verified_abs_flag, self.calibration.as_ref()),
            true,
        );
        self.tc.update(
            time,
            frame.speed_kmh.map(f64::from),
            frame.tc_active,
            true,
            self.tc_shape,
        );
        self.impact.update(
            time,
            [
                frame.local_x_velocity,
                frame.local_y_velocity,
                frame.local_z_velocity,
            ],
            true,
            self.impact_settings,
            self.impact_shape,
        );
        self.touchdown.update(
            time,
            frame.ground_contacts,
            true,
            self.touchdown_settings,
            self.touchdown_shape,
        );
        self.jump.update(
            time,
            frame.landing_force_front,
            frame.landing_force_rear,
            true,
            self.jump_settings,
            self.jump_shape,
        );
        self.wheel_rumble.update(
            time,
            WheelRumbleInput {
                speed_kmh: frame.speed_kmh.map(f64::from),
                wheel_rumble: frame.wheel_rumble,
                wheels_on_kerbs: frame.wheels_on_kerbs,
            },
            true,
            self.wheel_rumble_settings,
            self.wheel_rumble_shape,
        );
        self.speed_curving.update(
            time,
            SpeedCurvingInput {
                speed_kmh: frame.speed_kmh.map(f64::from),
                yaw_rate: frame.yaw_rate,
            },
            true,
            self.speed_curving_settings,
            self.speed_curving_shape,
        );
        self.frame = Some(frame);
        self.last_frame = Some(now);
        self.last_time = Some(now);
        // Until the first render, conservatively keep a pending update alive
        // for drain instead of reporting silence before it has been examined.
        self.active = true;
    }

    fn render_at(&mut self, nbytes: usize, now: Instant) -> Vec<u8> {
        let mut output = vec![0; nbytes];
        if !self.fresh_at(now) {
            self.reset(now);
            return output;
        }
        let Some(frame) = &self.frame else {
            return output;
        };
        let time = now.saturating_duration_since(self.origin);
        let commands = self.engine.advance(time, true);
        let tc = self.tc.advance(time, true);
        let impact = self
            .impact
            .advance(time, true, self.impact_settings.frequency_hz);
        let touchdown = self
            .touchdown
            .advance(time, true, self.touchdown_settings.frequency_hz);
        let jump = self
            .jump
            .advance(time, true, self.jump_settings, self.jump_shape);
        let wheel_rumble = self.wheel_rumble.advance(
            time,
            true,
            self.wheel_rumble_settings,
            self.wheel_rumble_shape,
        );
        let speed_curving = self.speed_curving.advance(time, true);
        let wing_load = wing_load(
            frame.pitch_rate,
            frame.roll_rate,
            self.wing_load_settings,
            self.wing_load_shape,
        );
        let gear_grinding = gear_grinding(
            frame.gear_grinding,
            frame.rpm,
            frame.max_rpm,
            self.gear_grinding_settings,
            self.gear_grinding_shape,
        );
        let missed_gear = missed_gear(
            MissedGearInput {
                gear: frame.gear,
                clutch: frame.clutch,
                gear_engaged: frame.gear_engaged,
                rpm: frame.rpm,
                max_rpm: frame.max_rpm,
            },
            self.missed_gear_settings,
            self.missed_gear_shape,
        );
        let traction = traction_loss(
            TractionLossInput {
                lateral: frame.local_x_velocity,
                forward: frame.local_y_velocity,
                speed_kmh: frame.speed_kmh.map(f64::from),
                airborne: frame.airborne,
            },
            self.traction_shape,
        );
        let speed = speed(
            frame.speed_kmh.map(f64::from),
            self.speed_settings,
            self.speed_shape,
        );
        let g_force = signed_g_force(frame.lateral_g, self.g_settings, self.g_shape);
        let longitudinal_g = signed_g_force(
            frame.longitudinal_g,
            self.longitudinal_g_settings,
            self.longitudinal_g_shape,
        );
        let tones = positioned_commands(
            commands,
            &ExtraOutputs {
                traction: &traction,
                tc: &tc,
                speed: &speed,
                g_force: &g_force,
                longitudinal_g: &longitudinal_g,
                impact: &impact,
                wing_load: &wing_load,
                touchdown: &touchdown,
                jump: &jump,
                gear_grinding: &gear_grinding,
                missed_gear: &missed_gear,
                wheel_rumble: &wheel_rumble,
                speed_curving: &speed_curving,
            },
        );
        self.active = tones.iter().flatten().any(|tone| {
            tone.level > 0.0
                && tone.frequency_hz > 0.0
                && tone.frequency_hz < f64::from(SAMPLE_RATE) / 2.0
        });
        let frame_bytes = self.channels * BYTES_PER_SAMPLE;
        let frames = nbytes / frame_bytes;
        let usable = frames * frame_bytes;
        if self
            .bus
            .render_frames(&mut &mut output[..usable], tones, frames, &mut self.peaks)
            .is_err()
        {
            self.reset(now);
            output.fill(0);
        }
        self.last_time = Some(now);
        output
    }
}

fn valid_frame(frame: &Frame) -> bool {
    frame.valid
        && [
            frame.local_y_velocity,
            frame.local_x_velocity,
            frame.local_z_velocity,
            frame.brake,
            frame.gas,
            frame.abs,
            frame.tc_active,
            frame.roll,
            frame.lateral_g,
            frame.longitudinal_g,
            frame.yaw_rate,
            frame.pitch_rate,
            frame.roll_rate,
            frame.landing_force_front,
            frame.landing_force_rear,
            frame.gear_grinding,
            frame.clutch,
        ]
        .into_iter()
        .flatten()
        .all(f64::is_finite)
        && [
            frame.wheel_slip,
            frame.wheel_speed,
            frame.suspension_velocity,
            frame.wheel_rumble,
        ]
        .into_iter()
        .flatten()
        .flatten()
        .all(f64::is_finite)
}

impl PulsePlayback for LiveMix {
    fn channels(&self) -> u8 {
        LiveMix::channels(self)
    }

    fn render(&mut self, nbytes: usize) -> Vec<u8> {
        self.render_at(nbytes, Instant::now())
    }

    fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
        if !connected {
            self.reset(Instant::now());
        }
    }

    fn is_silent(&self) -> bool {
        !self.active || !self.fresh_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLAY: &str = r#"{"end_ms":20,"channels":2,"routes":[{"effect":"engine","channel":0}],"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#;
    const BLOCK_BYTES: usize = 480 * 2 * BYTES_PER_SAMPLE;

    fn setup() -> (Replay, LiveMix, Frame, Instant) {
        let replay: Replay = serde_json::from_str(REPLAY).unwrap();
        let mix = LiveMix::new(&replay, None).unwrap();
        let frame = replay.frames[0].clone();
        let now = mix.origin;
        (replay, mix, frame, now)
    }

    #[test]
    fn host_capabilities_distinguish_zero_from_missing_and_keep_unknowns_unavailable() {
        let mut telemetry = Telemetry::new();
        telemetry.set_velocity(0);
        telemetry.set_rpms(4000);
        telemetry.set_maxrpm(8000);
        telemetry.set_abs(0.0);
        telemetry.set_y_velocity(12.0);
        telemetry.set_tyre_slip(0, 0.25);
        let capabilities = HostCapabilities {
            speed: true,
            rpm: true,
            max_rpm: true,
            abs: true,
            local_y_velocity: true,
            wheel_slip: true,
            ..HostCapabilities::default()
        };
        let frame = capabilities.frame(&telemetry, true);
        assert_eq!(frame.speed_kmh, Some(0));
        assert_eq!(frame.abs, Some(0.0));
        assert_eq!(frame.rpm, Some(4000));
        assert_eq!(frame.local_y_velocity, Some(12.0));
        assert_eq!(frame.wheel_slip.unwrap()[0], 0.25);
        assert_eq!(frame.gear, None);
        assert_eq!(frame.airborne, None);
        assert_eq!(frame.tc_active, None);
        assert!(!capabilities.frame(&telemetry, false).valid);
        assert!(HostCapabilities::default()
            .frame(&telemetry, true)
            .rpm
            .is_none());
    }

    #[test]
    fn host_telemetry_needs_verified_rpm_fields_and_valid_frame_to_render() {
        let (_, mut mix, _, _) = setup();
        mix.set_connected(true);
        let mut telemetry = Telemetry::new();
        telemetry.set_rpms(4000);
        telemetry.set_maxrpm(8000);
        mix.update_telemetry(&telemetry, HostCapabilities::default(), true);
        assert!(mix.render(BLOCK_BYTES).iter().all(|byte| *byte == 0));
        let capabilities = HostCapabilities {
            rpm: true,
            max_rpm: true,
            ..HostCapabilities::default()
        };
        mix.update_telemetry(&telemetry, capabilities, true);
        assert!(mix.render(BLOCK_BYTES).iter().any(|byte| *byte != 0));
        mix.update_telemetry(&telemetry, capabilities, false);
        assert!(mix.render(BLOCK_BYTES).iter().all(|byte| *byte == 0));
    }

    #[test]
    fn live_bus_matches_offline_pcm_and_meters_channels() {
        let (replay, mut mix, frame, now) = setup();
        mix.set_connected(true);
        mix.update_at(frame, now);
        let first = mix.render_at(BLOCK_BYTES, now);
        let second = mix.render_at(BLOCK_BYTES, now + Duration::from_millis(10));
        let mut offline = Vec::new();
        render(&replay, &mut offline).unwrap();
        assert_eq!([first, second].concat(), offline[WAV_HEADER_LEN as usize..]);
        let peaks = mix.take_peaks();
        assert!(peaks[0] > 0.0);
        assert_eq!(peaks[1], 0.0);
        assert_eq!(mix.take_peaks(), vec![0.0; 2]);
    }

    #[test]
    fn impact_consumes_each_telemetry_sample_once() {
        let replay: Replay = serde_json::from_str(r#"{"end_ms":40,"channels":2,"routes":[{"effect":"impact","channel":1}],"frames":[{"time_ms":0,"local_x_velocity":0,"local_y_velocity":0,"local_z_velocity":0},{"time_ms":20,"local_x_velocity":3,"local_y_velocity":0,"local_z_velocity":0}]}"#).unwrap();
        let mut mix = LiveMix::new(&replay, None).unwrap();
        let now = mix.origin;
        mix.set_connected(true);
        let mut live = Vec::new();
        for index in 0..2 {
            let start = now + Duration::from_millis(index * 20);
            mix.update_at(replay.frames[index as usize].clone(), start);
            live.extend(mix.render_at(BLOCK_BYTES, start));
            live.extend(mix.render_at(BLOCK_BYTES, start + Duration::from_millis(10)));
        }
        let mut offline = Vec::new();
        render(&replay, &mut offline).unwrap();
        assert_eq!(live, offline[WAV_HEADER_LEN as usize..]);
        assert!(live[BLOCK_BYTES * 2..].iter().any(|byte| *byte != 0));
    }

    #[test]
    fn stale_disconnect_and_invalid_samples_require_a_new_frame() {
        let (_, mut mix, frame, now) = setup();
        mix.update_at(frame.clone(), now);
        assert!(mix
            .render_at(BLOCK_BYTES, now)
            .iter()
            .all(|byte| *byte == 0));
        mix.set_connected(true);
        mix.update_at(frame.clone(), now);
        assert!(mix
            .render_at(BLOCK_BYTES, now)
            .iter()
            .any(|byte| *byte != 0));
        assert!(mix
            .render_at(BLOCK_BYTES, now + MAX_FRAME_AGE)
            .iter()
            .all(|byte| *byte == 0));
        mix.update_at(frame.clone(), now + MAX_FRAME_AGE);
        assert!(mix
            .render_at(BLOCK_BYTES, now + MAX_FRAME_AGE)
            .iter()
            .any(|byte| *byte != 0));
        mix.set_connected(false);
        mix.set_connected(true);
        assert!(mix
            .render_at(BLOCK_BYTES, now + MAX_FRAME_AGE)
            .iter()
            .all(|byte| *byte == 0));
        let mut invalid = frame.clone();
        invalid.gas = Some(f64::NAN);
        mix.update_at(invalid, now + MAX_FRAME_AGE);
        assert!(mix
            .render_at(BLOCK_BYTES, now + MAX_FRAME_AGE)
            .iter()
            .all(|byte| *byte == 0));
        mix.update_at(frame, now + MAX_FRAME_AGE);
        assert!(mix
            .render_at(BLOCK_BYTES, now + MAX_FRAME_AGE)
            .iter()
            .any(|byte| *byte != 0));
    }

    #[test]
    fn incomplete_pcm_frames_are_silent_padding() {
        let (_, mut mix, frame, now) = setup();
        mix.set_connected(true);
        mix.update_at(frame, now);
        let output = mix.render_at(BLOCK_BYTES + 3, now);
        assert!(output[..BLOCK_BYTES].iter().any(|byte| *byte != 0));
        assert_eq!(&output[BLOCK_BYTES..], &[0; 3]);
    }

    #[test]
    #[ignore = "requires an isolated PipeWire session; run tests/manual/shaker-reconnect-isolated.py"]
    fn isolated_live_mix_renders_through_pulse() {
        use cargopit_devices::transport::{
            PulseOutcome, PulseSession, ShakerRequest, SharedPulsePlayback,
        };
        use std::process::Command;
        use std::sync::{Arc, Mutex};

        const SINK: &str = "cargopit_live_mix_test";
        const ATTEMPTS: usize = 100;
        const WAIT_MS: u64 = 10;
        assert_eq!(std::env::var("CARGOPIT_ISOLATED_PULSE").as_deref(), Ok("1"));
        let output = Command::new("pactl")
            .args([
                "load-module",
                "module-null-sink",
                &format!("sink_name={SINK}"),
            ])
            .output()
            .unwrap();
        assert!(output.status.success());
        let module = String::from_utf8(output.stdout).unwrap();
        let (_, mix, frame, _) = setup();
        let source = Arc::new(Mutex::new(mix));
        let playback: SharedPulsePlayback = source.clone();
        let request = ShakerRequest {
            sink: SINK.to_owned(),
            node: "cargopit.LiveMix".to_owned(),
            stream_name: "LiveMix".to_owned(),
            effect_name: "LiveMix".to_owned(),
            tyre_name: None,
            volume_percent: 0,
            channels: 2,
            mask: 3,
            gear: false,
        };
        let mut session = PulseSession::open();
        assert_eq!(session.outcome(), PulseOutcome::Ready);
        session.connect_playback(&request, Some(playback)).unwrap();
        let mut rendered = false;
        for _ in 0..ATTEMPTS {
            {
                let mut mix = source.lock().unwrap();
                mix.update(frame.clone());
                rendered |= mix.take_peaks()[0] > 0.0;
            }
            if rendered {
                break;
            }
            std::thread::sleep(Duration::from_millis(WAIT_MS));
        }
        assert!(rendered, "Pulse never rendered the mixed source");
        session.disconnect_shakers();
        let output = Command::new("pactl")
            .args(["unload-module", module.trim()])
            .output()
            .unwrap();
        assert!(output.status.success());
    }
}

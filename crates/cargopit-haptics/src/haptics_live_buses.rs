//! Inactive per-sink live mix preparation. Play mode does not select this path.
//!
//! Preparing or queueing these buses does not establish migration eligibility.
//! Callers must supply the explicitly selected sink, stream volume and mask, and
//! independently establish that profile activation and output levels are safe.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use cargopit_config::calibration::Calibration;
use cargopit_devices::telemetry::Telemetry;
use cargopit_devices::transport::{PulseOutcome, PulseSession, ShakerRequest, SharedPulsePlayback};

use crate::haptics_replay::live::{HostCapabilities, LiveMix};
use crate::shaker_profiles::ShakerProfileBook;

const MAX_VOLUME_PERCENT: i64 = 100;

/// One sink/format and its own profile book and optional game/car calibration.
pub struct BusDefinition<'a> {
    pub request: ShakerRequest,
    pub profiles: &'a ShakerProfileBook,
    pub calibration: Option<Calibration>,
}

struct Bus {
    request: ShakerRequest,
    profile: String,
    source: Arc<Mutex<LiveMix>>,
}

/// Independently stateful buses, each prepared for one explicit sink and format.
pub struct LiveBuses {
    buses: Vec<Bus>,
    queued: bool,
}

/// Output peaks since the preceding meter read, before downstream sink DSP.
pub struct BusPeaks {
    pub sink: String,
    pub channels: u8,
    pub profile: String,
    pub peaks: Vec<f32>,
}

impl LiveBuses {
    /// Resolve profile selection and prepare all buses before any are queued.
    /// An absent profile, duplicate sink/format, ambiguous node, invalid route,
    /// or mismatched calibration fails the entire preparation.
    pub fn prepare(
        definitions: Vec<BusDefinition<'_>>,
        game: &str,
        car: &str,
    ) -> Result<Self, String> {
        if definitions.is_empty() || game.trim().is_empty() || car.trim().is_empty() {
            return Err("a game, car and at least one bus are required".into());
        }
        let mut identities = HashSet::new();
        let mut nodes = HashSet::new();
        let mut buses = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let request = definition.request;
            if request.sink.trim().is_empty()
                || request.node.trim().is_empty()
                || !(0..=MAX_VOLUME_PERCENT).contains(&request.volume_percent)
                || request.channels == 0
                || request.channels > u32::BITS as u8
            {
                return Err("invalid live bus sink, node, volume or channels".into());
            }
            let mask = if request.channels == u32::BITS as u8 {
                u32::MAX
            } else {
                (1_u32 << request.channels) - 1
            };
            if request.mask == 0 || request.mask & !mask != 0 {
                return Err("invalid live bus channel mask".into());
            }
            if !identities.insert((request.sink.clone(), request.channels))
                || !nodes.insert(request.node.clone())
            {
                return Err("duplicate live bus sink/format or node".into());
            }
            if definition
                .calibration
                .as_ref()
                .is_some_and(|calibration| calibration.game != game || calibration.car != car)
            {
                return Err("calibration does not match the selected game and car".into());
            }
            let profile = definition
                .profiles
                .select(game, car)
                .map_err(|error| error.to_string())?
                .ok_or("no shaker profile selected")?;
            let settings = profile.live_settings().map_err(|error| error.to_string())?;
            let source = LiveMix::new(&settings, definition.calibration).map_err(str::to_owned)?;
            if source.channels() != request.channels {
                return Err("profile and live bus channel counts differ".into());
            }
            buses.push(Bus {
                request,
                profile: profile.name.clone(),
                source: Arc::new(Mutex::new(source)),
            });
        }
        Ok(Self {
            buses,
            queued: false,
        })
    }

    /// Queue the already validated buses for identity-based sink reconciliation.
    /// This is deliberately separate from preparation and never called by play.
    pub fn queue(&mut self, session: &mut PulseSession) -> Result<(), String> {
        if self.queued {
            return Err("live buses have already been queued".into());
        }
        if session.outcome() != PulseOutcome::Ready {
            return Err("Pulse session is not ready".into());
        }
        for bus in &self.buses {
            let playback: SharedPulsePlayback = bus.source.clone();
            session.queue_playback(bus.request.clone(), Some(playback))?;
        }
        session.enable_sink_retry();
        self.queued = true;
        Ok(())
    }

    /// Forward one host frame to all buses; each tracks freshness independently.
    pub fn update(&self, telemetry: &Telemetry, capabilities: HostCapabilities, valid: bool) {
        for bus in &self.buses {
            bus.source
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .update_telemetry(telemetry, capabilities, valid);
        }
    }

    pub fn take_peaks(&self) -> Vec<BusPeaks> {
        self.buses
            .iter()
            .map(|bus| BusPeaks {
                sink: bus.request.sink.clone(),
                channels: bus.request.channels,
                profile: bus.profile.clone(),
                peaks: bus
                    .source
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .take_peaks(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cargopit_devices::transport::PulsePlayback;

    const PCM_FRAMES: usize = 480;
    const SAMPLE_BYTES: usize = 2;

    fn profiles() -> ShakerProfileBook {
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "profiles": [
                {"name":"global", "settings":{"channels":2,"routes":[{"effect":"engine","channel":0}]}},
                {"name":"car", "settings":{"channels":2,"routes":[{"effect":"engine","channel":1}]}}
            ],
            "bindings": [
                {"game":null,"car":null,"profile":"global"},
                {"game":"game","car":"car","profile":"car"}
            ]
        })).unwrap()
    }

    fn request(sink: &str, node: &str, channels: u8) -> ShakerRequest {
        ShakerRequest {
            sink: sink.into(),
            node: node.into(),
            stream_name: node.into(),
            effect_name: "mixed".into(),
            tyre_name: None,
            volume_percent: 100,
            channels,
            mask: (1 << channels) - 1,
            gear: false,
        }
    }

    fn definition<'a>(book: &'a ShakerProfileBook, sink: &str, node: &str) -> BusDefinition<'a> {
        BusDefinition {
            request: request(sink, node, 2),
            profiles: book,
            calibration: None,
        }
    }

    #[test]
    fn selected_profiles_render_independently_and_meter_each_sink() {
        let first = profiles();
        let mut second = profiles();
        second.bindings.retain(|binding| binding.game.is_none());
        let buses = LiveBuses::prepare(
            vec![
                definition(&first, "sink-a", "a"),
                definition(&second, "sink-b", "b"),
            ],
            "game",
            "car",
        )
        .unwrap();
        assert_eq!(buses.buses[0].profile, "car");
        assert_eq!(buses.buses[1].profile, "global");
        for bus in &buses.buses {
            bus.source.lock().unwrap().set_connected(true);
        }
        let mut telemetry = Telemetry::new();
        telemetry.set_rpms(4000);
        telemetry.set_maxrpm(8000);
        let capabilities = HostCapabilities {
            rpm: true,
            max_rpm: true,
            ..HostCapabilities::default()
        };
        buses.update(&telemetry, capabilities, true);
        let data: Vec<_> = buses
            .buses
            .iter()
            .map(|bus| {
                bus.source
                    .lock()
                    .unwrap()
                    .render(PCM_FRAMES * 2 * SAMPLE_BYTES)
            })
            .collect();
        for (index, channel) in [1, 0].into_iter().enumerate() {
            let (frames, remainder) = data[index].as_chunks::<{ 2 * SAMPLE_BYTES }>();
            assert!(remainder.is_empty());
            let samples: Vec<_> = frames
                .iter()
                .map(|frame| {
                    [
                        i16::from_le_bytes([frame[0], frame[1]]),
                        i16::from_le_bytes([frame[2], frame[3]]),
                    ]
                })
                .collect();
            assert!(samples.iter().all(|sample| sample[1 - channel] == 0));
            assert!(samples.iter().any(|sample| sample[channel] != 0));
        }
        let peaks = buses.take_peaks();
        assert_eq!(peaks[0].sink, "sink-a");
        assert!(peaks[0].peaks[1] > 0.0 && peaks[0].peaks[0] == 0.0);
        assert!(peaks[1].peaks[0] > 0.0 && peaks[1].peaks[1] == 0.0);
        assert!(buses
            .take_peaks()
            .iter()
            .all(|entry| entry.peaks.iter().all(|peak| *peak == 0.0)));
        buses.update(&telemetry, capabilities, false);
        assert!(buses.buses.iter().all(|bus| bus
            .source
            .lock()
            .unwrap()
            .render(PCM_FRAMES * 2 * SAMPLE_BYTES)
            .iter()
            .all(|byte| *byte == 0)));
    }

    #[test]
    fn invalid_or_ambiguous_buses_fail_before_queueing() {
        let book = profiles();
        assert!(LiveBuses::prepare(Vec::new(), "game", "car").is_err());
        assert!(LiveBuses::prepare(
            vec![definition(&book, "a", "one"), definition(&book, "a", "two")],
            "game",
            "car"
        )
        .is_err());
        assert!(LiveBuses::prepare(
            vec![definition(&book, "a", "one"), definition(&book, "b", "one")],
            "game",
            "car"
        )
        .is_err());
        let mut bad = definition(&book, "a", "one");
        bad.request.mask = 4;
        assert!(LiveBuses::prepare(vec![bad], "game", "car").is_err());
        let mut bad = definition(&book, "a", "one");
        bad.request.channels = 1;
        bad.request.mask = 1;
        assert!(LiveBuses::prepare(vec![bad], "game", "car").is_err());
        let mut bad = definition(&book, "a", "one");
        bad.calibration = Some(Calibration::new("other".into(), "car".into()));
        assert!(LiveBuses::prepare(vec![bad], "game", "car").is_err());
        let mut buses =
            LiveBuses::prepare(vec![definition(&book, "a", "one")], "game", "car").unwrap();
        assert!(buses.queue(&mut PulseSession::not_ready()).is_err());
        assert!(!buses.queued);
    }

    #[test]
    #[ignore = "requires an isolated PipeWire session; run tests/manual/shaker-reconnect-isolated.py"]
    fn isolated_buses_reconcile_independently() {
        use std::{process::Command, thread, time::Duration};

        const FIRST: &str = "cargopit_bus_first";
        const SECOND: &str = "cargopit_bus_second";
        const ATTEMPTS: u64 = 100;
        const WAIT_MS: u64 = 10;
        const RETRY_STEP_MS: u64 = 1_000;
        assert_eq!(std::env::var("CARGOPIT_ISOLATED_PULSE").as_deref(), Ok("1"));
        let load = |name: &str| {
            let output = Command::new("pactl")
                .args([
                    "load-module",
                    "module-null-sink",
                    &format!("sink_name={name}"),
                ])
                .output()
                .unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        let second_module = load(SECOND);
        let book = profiles();
        let mut first = definition(&book, FIRST, "bus-first");
        let mut second = definition(&book, SECOND, "bus-second");
        first.request.volume_percent = 0;
        second.request.volume_percent = 0;
        let mut buses = LiveBuses::prepare(vec![first, second], "game", "car").unwrap();
        let mut session = PulseSession::open();
        assert_eq!(session.outcome(), PulseOutcome::Ready);
        buses.queue(&mut session).unwrap();
        assert!(buses.queue(&mut session).is_err());
        let mut telemetry = Telemetry::new();
        telemetry.set_rpms(4000);
        telemetry.set_maxrpm(8000);
        let capabilities = HostCapabilities {
            rpm: true,
            max_rpm: true,
            ..HostCapabilities::default()
        };
        let mut tick = 0;
        let mut second_rendered = false;
        for _ in 0..ATTEMPTS {
            session.reconcile_shakers(tick);
            tick += RETRY_STEP_MS;
            buses.update(&telemetry, capabilities, true);
            let peaks = buses.take_peaks();
            assert!(peaks[0].peaks.iter().all(|peak| *peak == 0.0));
            if peaks[1].peaks[1] > 0.0 {
                second_rendered = true;
                break;
            }
            thread::sleep(Duration::from_millis(WAIT_MS));
        }
        assert!(second_rendered, "present sink did not render");
        let first_module = load(FIRST);
        let mut first_rendered = false;
        for _ in 0..ATTEMPTS {
            session.reconcile_shakers(tick);
            tick += RETRY_STEP_MS;
            buses.update(&telemetry, capabilities, true);
            if buses.take_peaks()[0].peaks[1] > 0.0 {
                first_rendered = true;
                break;
            }
            thread::sleep(Duration::from_millis(WAIT_MS));
        }
        assert!(first_rendered, "missing sink did not reconnect");
        session.disconnect_shakers();
        for module in [first_module, second_module] {
            assert!(Command::new("pactl")
                .args(["unload-module", &module])
                .status()
                .unwrap()
                .success());
        }
    }
}

use cargopit_config::shaker_trace::{oldest_slot, Point, COMMAND_AMPLITUDE_UNITY, WINDOW_SLOTS};
use std::collections::VecDeque;

use crate::consts;
use crate::simapi_shm::{self, FlowSnapshot, TelemetryView};

const SIMAPI_TEST: u8 = simapi_sys::bindings::SimulatorAPI_SIMULATORAPI_SIMAPI_TEST as u8;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Source {
    api: u8,
    executable: u64,
    car: [u8; consts::TELEMETRY_NAME_LEN],
    track: [u8; consts::TELEMETRY_NAME_LEN],
    test_pid: Option<u32>,
}

#[derive(Clone, Copy, PartialEq)]
struct Values {
    rpm: f64,
    max_rpm: f64,
    speed: f64,
    throttle: Option<f64>,
    brake: Option<f64>,
    abs: Option<f64>,
}

impl From<&TelemetryView> for Values {
    fn from(view: &TelemetryView) -> Self {
        Self {
            rpm: f64::from(view.rpms),
            max_rpm: f64::from(view.maxrpm),
            speed: f64::from(view.velocity),
            throttle: finite(view.gas),
            brake: finite(view.brake),
            abs: finite(view.abs),
        }
    }
}

fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

#[derive(Clone, Copy)]
struct Observation {
    source: Source,
    flow: FlowSnapshot,
    values: Values,
}

impl Observation {
    fn new(view: &TelemetryView, test_pid: Option<u32>) -> Option<Self> {
        if view.valid == 0 || (view.simon == 0 && view.simstatus < consts::SIMAPI_STATUS_ACTIVEPLAY)
        {
            return None;
        }
        let test_pid = test_pid.filter(|_| view.simapi == SIMAPI_TEST);
        Some(Self {
            source: Source {
                api: view.simapi,
                executable: view.simexe,
                car: view.car,
                track: view.track,
                test_pid,
            },
            flow: simapi_shm::flow_snapshot(view),
            values: view.into(),
        })
    }
}

#[derive(Default)]
pub(crate) struct History {
    last_observation: Option<Observation>,
    live: Window,
    paused: Option<Window>,
}

impl History {
    pub(crate) fn update(&mut self, slot: u64, view: &TelemetryView, test_pid: Option<u32>) {
        self.live.advance(slot);
        let Some(current) = Observation::new(view, test_pid) else {
            return;
        };
        let Some(previous) = self.last_observation.replace(current) else {
            return;
        };
        if previous.flow == current.flow && previous.values == current.values {
            return;
        }
        if self.live.source != Some(current.source) || current.flow.mtick < previous.flow.mtick {
            self.live.samples.clear();
        }
        self.live.source = Some(current.source);
        self.live.record(current.values);
    }

    pub(crate) fn toggle_pause(&mut self) {
        self.paused = match self.paused.take() {
            Some(_) => None,
            None => Some(self.live.clone()),
        };
    }

    pub(crate) fn paused(&self) -> bool {
        self.paused.is_some()
    }

    pub(crate) fn displayed(&self) -> &Window {
        self.paused.as_ref().unwrap_or(&self.live)
    }
}

#[derive(Clone, Default)]
pub(crate) struct Window {
    end: u64,
    source: Option<Source>,
    samples: VecDeque<(u64, Values)>,
}

impl Window {
    fn advance(&mut self, slot: u64) {
        self.end = slot;
        let oldest = oldest_slot(slot);
        while self.samples.front().is_some_and(|(slot, _)| *slot < oldest) {
            self.samples.pop_front();
        }
    }

    fn record(&mut self, values: Values) {
        if self
            .samples
            .back()
            .is_some_and(|(slot, _)| *slot == self.end)
        {
            return;
        }
        self.samples.push_back((self.end, values));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub(crate) fn plot(&self, series: Series, width: usize) -> Plot {
        self.plot_values(
            width,
            self.samples
                .iter()
                .map(|&(slot, values)| (slot, series.value(values), series.ceiling(values))),
        )
    }

    pub(crate) fn plot_shaker(&self, series: ShakerSeries, width: usize, points: &[Point]) -> Plot {
        self.plot_values(
            width,
            points.iter().map(|point| {
                let (value, ceiling) = match series {
                    ShakerSeries::Frequency => (point.hz, point.hz),
                    ShakerSeries::Amplitude => (
                        f64::from(point.amplitude),
                        f64::from(COMMAND_AMPLITUDE_UNITY),
                    ),
                };
                (point.slot, Some(value), ceiling.max(value))
            }),
        )
    }

    fn plot_values(
        &self,
        width: usize,
        samples: impl Iterator<Item = (u64, Option<f64>, f64)>,
    ) -> Plot {
        let width = width.min(WINDOW_SLOTS as usize);
        let mut columns = vec![None; width];
        let mut ceiling = 1.0_f64;
        if width == 0 {
            return Plot { columns, ceiling };
        }
        let visible = oldest_slot(self.end)..=self.end;
        for (slot, value, sample_ceiling) in samples.filter(|sample| visible.contains(&sample.0)) {
            ceiling = ceiling.max(sample_ceiling);
            let Some(value) = value else {
                continue;
            };
            // Before the window fills, leave empty space to the left of the first sample.
            let offset = WINDOW_SLOTS - 1 - (self.end - slot);
            let column = (((offset + 1) * width as u64 - 1) / WINDOW_SLOTS) as usize;
            let peak = &mut columns[column];
            *peak = Some(peak.map_or(value, |previous: f64| previous.max(value)));
        }
        Plot { columns, ceiling }
    }
}

pub(crate) struct Plot {
    pub(crate) columns: Vec<Option<f64>>,
    pub(crate) ceiling: f64,
}

#[derive(Clone, Copy)]
pub(crate) enum ShakerSeries {
    Frequency,
    Amplitude,
}

impl ShakerSeries {
    pub(crate) const ALL: [Self; 2] = [Self::Frequency, Self::Amplitude];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Frequency => consts::LABEL_SHAKER_FREQUENCY,
            Self::Amplitude => consts::LABEL_SHAKER_AMPLITUDE,
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Series {
    Rpm,
    Speed,
    Throttle,
    Brake,
    Abs,
}

impl Series {
    pub(crate) const ALL: [Self; 5] = [
        Self::Rpm,
        Self::Speed,
        Self::Throttle,
        Self::Brake,
        Self::Abs,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Rpm => consts::LABEL_RPM,
            Self::Speed => consts::LABEL_VELOCITY,
            Self::Throttle => consts::LABEL_THROTTLE,
            Self::Brake => consts::LABEL_BRAKE,
            Self::Abs => consts::LABEL_ABS,
        }
    }

    fn value(self, values: Values) -> Option<f64> {
        match self {
            Self::Rpm => Some(values.rpm),
            Self::Speed => Some(values.speed),
            Self::Throttle => values.throttle,
            Self::Brake => values.brake,
            Self::Abs => values.abs,
        }
    }

    fn ceiling(self, values: Values) -> f64 {
        match self {
            Self::Rpm => values.rpm.max(values.max_rpm),
            Self::Speed => values.speed,
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_frame() -> TelemetryView {
        TelemetryView {
            valid: 1,
            simstatus: consts::SIMAPI_STATUS_ACTIVEPLAY,
            mtick: 1,
            ..TelemetryView::default()
        }
    }

    #[test]
    fn history_samples_once_per_slot_and_keeps_stalls_and_missing_frames_visible() {
        let start = 10;
        let mut history = History::default();
        let mut view = active_frame();
        history.update(start, &view, None);
        assert!(history.displayed().is_empty());

        view.mtick += 1;
        view.rpms = 2000;
        history.update(start + 1, &view, None);
        view.rpms = 2100;
        history.update(start + 1, &view, None);
        history.update(start + 2, &view, None);
        history.update(start + 3, &TelemetryView::default(), None);
        view.mtick += 1;
        view.rpms = 3000;
        history.update(start + 4, &view, None);

        let plot = history.displayed().plot(Series::Rpm, WINDOW_SLOTS as usize);
        assert!(plot
            .columns
            .ends_with(&[Some(2000.0), None, None, Some(3000.0)]));
        history.update(start + 4 + WINDOW_SLOTS, &view, None);
        assert!(history.displayed().is_empty());
    }

    #[test]
    fn pause_keeps_the_old_trace_while_a_new_test_records() {
        let start = 10;
        let mut history = History::default();
        let mut view = active_frame();
        view.simapi = SIMAPI_TEST;
        history.update(start, &view, Some(11));
        view.rpms = 4000;
        history.update(start + 1, &view, Some(11));
        history.toggle_pause();

        // The old frame can still be in the map when replay starts.
        history.update(start + 2, &view, Some(12));
        view.rpms = 1000;
        history.update(start + 3, &view, Some(12));

        assert_eq!(
            history.displayed().plot(Series::Rpm, 1).columns,
            [Some(4000.0)]
        );
        history.toggle_pause();
        assert_eq!(
            history.displayed().plot(Series::Rpm, 1).columns,
            [Some(1000.0)]
        );
    }
}

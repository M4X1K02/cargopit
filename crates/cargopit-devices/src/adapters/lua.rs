use super::*;

pub(super) struct LuaPaint {
    pub(super) leds: Vec<u8>,
    pub(super) message: Option<String>,
    pub(super) failure: Option<String>,
    pub(super) slog: Vec<LuaLedLog>,
}
impl LuaPaint {
    fn blank() -> Self {
        Self {
            leds: Vec::new(),
            message: None,
            failure: None,
            slog: Vec::new(),
        }
    }
}
pub(super) fn lua_config(entry: &DeviceEntry) -> (Vec<InitNotice>, Option<PathBuf>) {
    match config_source(entry) {
        ConfigSource::Unset => (
            vec![notice(Level::Trace, messages::MSG_TACH_CONFIG_NONE)],
            None,
        ),
        ConfigSource::NamedNone => (Vec::new(), None),
        ConfigSource::File(path) => {
            let shown = path.display().to_string();
            (
                vec![notice(
                    Level::Trace,
                    messages::tach_config_load_message(&shown),
                )],
                Some(path),
            )
        }
    }
}
pub(super) fn device_script_path(entry: &DeviceEntry) -> Option<PathBuf> {
    match config_source(entry) {
        ConfigSource::File(path) => Some(path),
        ConfigSource::Unset | ConfigSource::NamedNone => None,
    }
}
pub(super) fn lua_led_notices(painted: &LuaPaint) -> Vec<InitNotice> {
    painted
        .slog
        .iter()
        .map(|log| notice(lua_log_level(log.level), log.message.clone()))
        .collect()
}
fn lua_log_level(level: LuaLedLevel) -> Level {
    match level {
        LuaLedLevel::Trace => Level::Trace,
        LuaLedLevel::Debug => Level::Debug,
    }
}
pub(super) fn script_colors(host: Option<&mut LuaHost>, frame: &Telemetry, total: i64) -> LuaPaint {
    let Some(host) = host else {
        return LuaPaint::blank();
    };
    let clock = SystemClock::new();
    let mut sim = frame.clone_buf();
    let script = host.call_script(&mut sim, total, &clock);
    let Ok((tick, failure)) = script else {
        return LuaPaint::blank();
    };
    LuaPaint {
        leds: tick.leds,
        message: tick.message,
        failure: failure.map(|err| lua_detail(&err)),
        slog: tick.slog,
    }
}

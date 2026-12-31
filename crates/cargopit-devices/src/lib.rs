//! Device core: `SimDevice`, the injectable clock, transports, the Lua host, and haptic math.

pub mod clock;
pub mod device;
pub mod haptic;
pub mod lua_host;
pub mod serial;
pub mod sound;
pub mod telemetry;
pub mod transport;
pub mod usb;

pub use clock::{Clock, SystemClock, VirtualClock};
pub use device::{tick_interval_ms, DeviceKind, SimDevice, DEFAULT_DEVICE_FPS, MS_PER_SECOND};
pub use haptic::{
    measure_tyre_diameter, HapticEffect, HapticPlay, HapticSettings, HapticTrace, TyreId,
    VibrationEffect,
};
pub use lua_host::{LuaHost, LuaLedLevel, LuaLedLog, LuaLedMode};
pub use transport::{FakeHid, FakePulse, FakeSerial, FakeSysfs, TransportError};

pub fn clamp_fps(fps: i32) -> u32 {
    if fps < cargopit_config::keys::FPS_MIN {
        return cargopit_config::keys::FPS_MIN as u32;
    }
    if fps > cargopit_config::keys::FPS_MAX {
        return cargopit_config::keys::FPS_MAX as u32;
    }
    fps as u32
}

pub mod adapters;
pub mod notices;
pub mod sound_host;

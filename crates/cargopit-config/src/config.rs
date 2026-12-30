use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{anyhow, Context, Result};

use crate::keys;
use crate::libconfig::{self, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceClass {
    Usb,
    Sound,
    Serial,
}

impl DeviceClass {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceClass::Usb => crate::keys::CLASS_USB,
            DeviceClass::Sound => crate::keys::CLASS_SOUND,
            DeviceClass::Serial => crate::keys::CLASS_SERIAL,
        }
    }

    pub fn cycle(self) -> Self {
        self.cycle_by(1)
    }

    pub fn cycle_by(self, delta: i32) -> Self {
        let all = Self::all();
        let index = all.iter().position(|item| *item == self).unwrap_or(0) as i32;
        let next = (index + delta).rem_euclid(all.len() as i32) as usize;
        all[next]
    }

    pub fn all() -> [DeviceClass; crate::keys::DEVICE_CLASS_COUNT] {
        [DeviceClass::Usb, DeviceClass::Sound, DeviceClass::Serial]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CargopitConfig {
    pub profiles: Vec<SimProfile>,
    pub extra: Vec<(String, Value)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SimProfile {
    pub name: String,
    pub sim: String,
    pub car: String,
    pub api: Option<String>,
    pub devices: Vec<DeviceEntry>,
    pub extra: Vec<(String, Value)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceEntry {
    pub settings: Vec<(String, Value)>,
}

impl Default for CargopitConfig {
    fn default() -> Self {
        Self {
            profiles: vec![SimProfile::default()],
            extra: Vec::new(),
        }
    }
}

impl Default for SimProfile {
    fn default() -> Self {
        Self {
            name: String::new(),
            sim: keys::DEFAULT_SIM.to_string(),
            car: keys::DEFAULT_CAR.to_string(),
            api: None,
            devices: Vec::new(),
            extra: Vec::new(),
        }
    }
}

impl DeviceEntry {
    pub fn new() -> Self {
        Self {
            settings: Vec::new(),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        libconfig::group_get(&self.settings, key)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str)
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(Value::as_bool)
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(Value::as_i64)
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Value::as_f64)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        libconfig::group_set(&mut self.settings, key, value);
    }

    pub fn set_str(&mut self, key: &str, value: impl Into<String>) {
        self.set(key, Value::String(value.into()));
    }

    pub fn set_bool(&mut self, key: &str, value: bool) {
        self.set(key, Value::Bool(value));
    }

    pub fn set_int(&mut self, key: &str, value: i64) {
        self.set(key, Value::Int(value));
    }

    pub fn set_float(&mut self, key: &str, value: f64) {
        self.set(key, Value::Float(value));
    }

    pub fn remove(&mut self, key: &str) {
        libconfig::group_remove(&mut self.settings, key);
    }

    pub fn class(&self) -> DeviceClass {
        match self.get_str(keys::KEY_DEVICE) {
            Some(keys::CLASS_USB) => DeviceClass::Usb,
            Some(keys::CLASS_SERIAL) => DeviceClass::Serial,
            _ => DeviceClass::Sound,
        }
    }

    pub fn type_name(&self) -> &str {
        self.get_str(keys::KEY_TYPE).unwrap_or(keys::TYPE_HAPTIC)
    }

    pub fn enabled(&self) -> bool {
        self.get_bool(keys::KEY_ENABLED)
            .unwrap_or(keys::DEFAULT_ENABLED)
    }

    pub fn identity(&self) -> String {
        self.get_str(keys::KEY_DEVID)
            .or_else(|| self.get_str(keys::KEY_DEVPATH))
            .unwrap_or("")
            .to_string()
    }

    pub fn summary(&self) -> String {
        let class = self
            .get_str(keys::KEY_DEVICE)
            .unwrap_or(keys::SUMMARY_UNKNOWN_CLASS);
        let kind = self
            .get_str(keys::KEY_TYPE)
            .unwrap_or(keys::SUMMARY_UNKNOWN_TYPE);
        let extra = self
            .get_str(keys::KEY_SUBTYPE)
            .or_else(|| self.get_str(keys::KEY_EFFECT))
            .unwrap_or("");
        if extra.is_empty() {
            format!("{class} - {kind}")
        } else {
            format!("{class} - {kind} - {extra}")
        }
    }

    pub fn keep_keys_for_class(&mut self, class: DeviceClass, type_name: &str, allowed: &[&str]) {
        self.settings
            .retain(|(key, _)| allowed.contains(&key.as_str()));
        self.set_str(keys::KEY_DEVICE, class.as_str());
        if class == DeviceClass::Sound && type_name == keys::TYPE_HAPTIC {
            self.remove(keys::KEY_TYPE);
        } else {
            self.set_str(keys::KEY_TYPE, type_name);
        }
    }
}

impl Default for DeviceEntry {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_cargopit(src: &str) -> Result<CargopitConfig> {
    let root = libconfig::parse(src).map_err(|err| anyhow!("{err}"))?;
    from_value(&root)
}

pub fn from_value(root: &Value) -> Result<CargopitConfig> {
    let Some(group) = root.as_group() else {
        return Err(anyhow!("config root must be a group"));
    };
    let mut extra = Vec::new();
    let mut profiles = Vec::new();
    for (key, value) in group {
        if key == keys::KEY_CONFIGS {
            let list = value
                .as_list()
                .ok_or_else(|| anyhow!("configs must be a list"))?;
            for item in list {
                profiles.push(profile_from_value(item)?);
            }
            continue;
        }
        extra.push((key.clone(), value.clone()));
    }
    if profiles.is_empty() {
        profiles.push(SimProfile::default());
    }
    Ok(CargopitConfig { profiles, extra })
}

fn profile_from_value(value: &Value) -> Result<SimProfile> {
    let Some(group) = value.as_group() else {
        return Err(anyhow!("profile must be a group"));
    };
    let mut profile = SimProfile::default();
    let mut extra = Vec::new();
    for (key, item) in group {
        match key.as_str() {
            keys::KEY_PROFILE_NAME => {
                profile.name = item.as_str().unwrap_or("").to_string();
            }
            keys::KEY_SIM => {
                profile.sim = item.as_str().unwrap_or(keys::DEFAULT_SIM).to_string();
            }
            keys::KEY_CAR => {
                profile.car = item.as_str().unwrap_or(keys::DEFAULT_CAR).to_string();
            }
            keys::KEY_API => {
                profile.api = item.as_str().map(str::to_string);
            }
            keys::KEY_DEVICES => {
                let list = item
                    .as_list()
                    .ok_or_else(|| anyhow!("devices must be a list"))?;
                profile.devices = list
                    .iter()
                    .map(device_from_value)
                    .collect::<Result<Vec<_>>>()?;
            }
            _ => extra.push((key.clone(), item.clone())),
        }
    }
    profile.extra = extra;
    Ok(profile)
}

fn device_from_value(value: &Value) -> Result<DeviceEntry> {
    let Some(group) = value.as_group() else {
        return Err(anyhow!("device must be a group"));
    };
    Ok(DeviceEntry {
        settings: group.to_vec(),
    })
}

pub fn to_value(config: &CargopitConfig) -> Value {
    let mut root = config.extra.clone();
    let profiles = config
        .profiles
        .iter()
        .map(profile_to_value)
        .collect::<Vec<_>>();
    libconfig::group_set(&mut root, keys::KEY_CONFIGS, Value::List(profiles));
    Value::Group(root)
}

fn profile_to_value(profile: &SimProfile) -> Value {
    let mut items = profile.extra.clone();
    if profile.name.is_empty() {
        libconfig::group_remove(&mut items, keys::KEY_PROFILE_NAME);
    } else {
        libconfig::group_set(
            &mut items,
            keys::KEY_PROFILE_NAME,
            Value::String(profile.name.clone()),
        );
    }
    libconfig::group_set(
        &mut items,
        keys::KEY_SIM,
        Value::String(profile.sim.clone()),
    );
    libconfig::group_set(
        &mut items,
        keys::KEY_CAR,
        Value::String(profile.car.clone()),
    );
    if let Some(api) = &profile.api {
        libconfig::group_set(&mut items, keys::KEY_API, Value::String(api.clone()));
    } else {
        libconfig::group_remove(&mut items, keys::KEY_API);
    }
    let devices = profile
        .devices
        .iter()
        .map(|device| Value::Group(device.settings.clone()))
        .collect();
    libconfig::group_set(&mut items, keys::KEY_DEVICES, Value::List(devices));
    Value::Group(items)
}

pub fn render(config: &CargopitConfig) -> String {
    libconfig::render(&to_value(config))
}

pub fn load_file(path: &Path) -> Result<CargopitConfig> {
    if !path.exists() {
        return Ok(CargopitConfig::default());
    }
    let src = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    parse_cargopit(&src)
}

const ATOMIC_TEMP_ATTEMPTS: usize = 128;
static ATOMIC_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn create_atomic_temp(path: &Path) -> Result<(PathBuf, fs::File)> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("cfg");
    for _ in 0..ATOMIC_TEMP_ATTEMPTS {
        let sequence = ATOMIC_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!(
            "{}{}-{}-{}",
            extension,
            keys::ATOMIC_SAVE_SUFFIX,
            std::process::id(),
            sequence
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => return Ok((tmp, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).with_context(|| format!("create {}", tmp.display())),
        }
    }
    Err(anyhow!(
        "could not create a unique temporary file for {}",
        path.display()
    ))
}

pub fn atomic_write(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let (tmp, mut file) = create_atomic_temp(path)?;
    let result = (|| -> Result<()> {
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path).with_context(|| format!("rename {}", tmp.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn save_file(path: &Path, config: &CargopitConfig) -> Result<()> {
    let rendered = render(config);
    libconfig::parse(&rendered).map_err(|err| anyhow!("would-be file failed parse: {err}"))?;
    atomic_write(path, &rendered)
}

pub fn read_raw(path: &Path) -> Result<String> {
    if !path.exists() {
        return Ok(String::new());
    }
    fs::read_to_string(path).with_context(|| format!("read {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_preserves_preexisting_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.json");
        let old_tmp = dir.path().join("book.json.tmp");
        fs::write(&old_tmp, "existing input").unwrap();
        atomic_write(&path, "new book").unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "new book");
        assert_eq!(fs::read_to_string(old_tmp).unwrap(), "existing input");
    }

    #[test]
    fn atomic_write_concurrent_writers_never_share_partial_files() {
        const WRITERS: usize = 8;
        const CONTENT_LENGTH: usize = 131_072;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.json");
        let barrier = std::sync::Barrier::new(WRITERS);
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..WRITERS)
                .map(|index| {
                    let path = &path;
                    let barrier = &barrier;
                    scope.spawn(move || {
                        let contents = index.to_string().repeat(CONTENT_LENGTH);
                        barrier.wait();
                        atomic_write(path, &contents).unwrap();
                    })
                })
                .collect();
            for handle in handles {
                handle.join().unwrap();
            }
        });
        let contents = fs::read_to_string(&path).unwrap();
        assert_eq!(contents.len(), CONTENT_LENGTH);
        assert!(contents.bytes().all(|byte| byte == contents.as_bytes()[0]));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn atomic_write_removes_its_temporary_file_if_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("existing-directory");
        fs::create_dir(&destination).unwrap();
        assert!(atomic_write(&destination, "contents").is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(destination.is_dir());
    }

    #[test]
    fn parse_sample_config() {
        let path = crate::paths::source_root()
            .join("conf")
            .join(keys::CONFIG_FILE_NAME);
        let src = std::fs::read_to_string(&path).expect("sample config");
        let config = parse_cargopit(&src).expect("parse sample");
        assert!(!config.profiles.is_empty());
        assert!(!config.profiles[0].devices.is_empty());
        let usb = config.profiles[0]
            .devices
            .iter()
            .find(|d| d.class() == DeviceClass::Usb)
            .expect("usb device");
        assert_eq!(usb.get_str(keys::KEY_TYPE), Some(keys::TYPE_TACHOMETER));
    }

    #[test]
    fn round_trip_catalog_keys() {
        let mut device = DeviceEntry::new();
        device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
        device.set_str(keys::KEY_TYPE, keys::TYPE_SIMLEDS);
        device.set_str(keys::KEY_DEVPATH, "/dev/simdev0");
        device.set_int(keys::KEY_BAUD, 115200);
        device.set_float(keys::KEY_AMPFACTOR, 1.0);
        device.set_int(keys::KEY_NUMLEDS, 6);
        device.set_int(keys::KEY_STARTLED, 2);
        device.set_int(keys::KEY_ENDLED, 5);
        device.set_str(keys::KEY_CONFIG, "basic_rpms.lua");
        device.set_bool(keys::KEY_ENABLED, true);
        let mut config = CargopitConfig::default();
        config.profiles[0].devices.push(device);
        let rendered = render(&config);
        let parsed = parse_cargopit(&rendered).unwrap();
        let again = &parsed.profiles[0].devices[0];
        assert_eq!(again.get_i64(keys::KEY_NUMLEDS), Some(6));
        assert_eq!(again.get_f64(keys::KEY_AMPFACTOR), Some(1.0));
        assert_eq!(again.get_str(keys::KEY_DEVPATH), Some("/dev/simdev0"));
    }

    #[test]
    fn serial_wheel_keep_keys_preserves_moza_r9() {
        let mut device = DeviceEntry::new();
        device.set_str(keys::KEY_DEVICE, keys::CLASS_SERIAL);
        device.set_str(keys::KEY_TYPE, keys::TYPE_WHEEL);
        device.set_str(keys::KEY_SUBTYPE, keys::SUBTYPE_MOZA_R9);
        device.set_str(keys::KEY_DEVPATH, "/dev/serial/by-id/r9");
        device.set_int(keys::KEY_BAUD, 115200);
        device.keep_keys_for_class(
            DeviceClass::Serial,
            crate::keys::TYPE_WHEEL,
            &[
                crate::keys::KEY_DEVICE,
                crate::keys::KEY_TYPE,
                crate::keys::KEY_SUBTYPE,
                crate::keys::KEY_DEVPATH,
                crate::keys::KEY_BAUD,
            ],
        );
        assert_eq!(
            device.get_str(keys::KEY_SUBTYPE),
            Some(keys::SUBTYPE_MOZA_R9)
        );
        assert_eq!(
            device.get_str(keys::KEY_DEVPATH),
            Some("/dev/serial/by-id/r9")
        );
    }
}

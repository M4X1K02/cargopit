//! Versioned storage for experimental offline shaker replay settings.
//!
//! This store does not select or activate profiles in the live playback path.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::haptics_replay::{Effect, GroupMix, Location, Replay, Route};

const FORMAT_VERSION: u32 = 1;
const TIMELINE_END: &str = "end_ms";
const TIMELINE_FRAMES: &str = "frames";
const ROUTES: &str = "routes";
const EFFECTS: &str = "effects";
const EFFECT: &str = "effect";
const GROUPS: &str = "groups";
const GROUP: &str = "group";
const NAME: &str = "name";
const MUTE: &str = "mute";
const GAIN: &str = "gain";
const PROFILE_GAIN: &str = "profile_gain";
const VALIDATION_END_MS: u64 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShakerProfile {
    pub name: String,
    pub settings: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileBinding {
    pub game: Option<String>,
    pub car: Option<String>,
    pub profile: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShakerProfileBook {
    version: u32,
    pub profiles: Vec<ShakerProfile>,
    pub bindings: Vec<ProfileBinding>,
}

impl Default for ShakerProfileBook {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            profiles: Vec::new(),
            bindings: Vec::new(),
        }
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn validate_settings(settings: &Map<String, Value>) -> io::Result<()> {
    settings_as_replay(settings)?.validate().map_err(invalid)
}

fn settings_as_replay(settings: &Map<String, Value>) -> io::Result<Replay> {
    if settings.contains_key(TIMELINE_END) || settings.contains_key(TIMELINE_FRAMES) {
        return Err(invalid(
            "profile settings cannot contain replay timeline fields",
        ));
    }
    let mut input = settings.clone();
    input.insert(TIMELINE_END.into(), VALIDATION_END_MS.into());
    input.insert(TIMELINE_FRAMES.into(), serde_json::json!([{"time_ms": 0}]));
    serde_json::from_value(Value::Object(input))
        .map_err(|error| invalid(format!("invalid profile settings: {error}")))
}

impl ShakerProfile {
    /// Create a validated settings snapshot for an experimental live mix bus.
    /// The placeholder timeline is only required by the shared replay schema.
    pub fn live_settings(&self) -> io::Result<Replay> {
        let replay = settings_as_replay(&self.settings)?;
        replay.validate().map_err(invalid)?;
        Ok(replay)
    }
}

fn present(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|text| !text.trim().is_empty())
}

impl ShakerProfileBook {
    pub fn validate(&self) -> io::Result<()> {
        if self.version != FORMAT_VERSION {
            return Err(invalid(format!(
                "unsupported shaker profile version {}",
                self.version
            )));
        }
        for (index, profile) in self.profiles.iter().enumerate() {
            if profile.name.trim().is_empty()
                || self.profiles[..index]
                    .iter()
                    .any(|other| other.name == profile.name)
            {
                return Err(invalid("empty or duplicate shaker profile name"));
            }
            validate_settings(&profile.settings)?;
        }
        for (index, binding) in self.bindings.iter().enumerate() {
            if !present(&binding.game)
                || !present(&binding.car)
                || binding.car.is_some() && binding.game.is_none()
                || !self
                    .profiles
                    .iter()
                    .any(|profile| profile.name == binding.profile)
                || self.bindings[..index]
                    .iter()
                    .any(|other| other.game == binding.game && other.car == binding.car)
            {
                return Err(invalid("invalid or ambiguous shaker profile binding"));
            }
        }
        Ok(())
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let data = match std::fs::read(path) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let book: Self =
            serde_json::from_slice(&data).map_err(|error| invalid(error.to_string()))?;
        book.validate()?;
        Ok(book)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        let data =
            serde_json::to_string_pretty(self).map_err(|error| invalid(error.to_string()))?;
        cargopit_config::config::atomic_write(path, &data).map_err(io::Error::other)
    }

    /// Select exact game/car first, then game-wide, then global default.
    pub fn select(&self, game: &str, car: &str) -> io::Result<Option<&ShakerProfile>> {
        self.validate()?;
        let choices = [(Some(game), Some(car)), (Some(game), None), (None, None)];
        let binding = choices.iter().find_map(|&(game, car)| {
            self.bindings
                .iter()
                .find(|binding| binding.game.as_deref() == game && binding.car.as_deref() == car)
        });
        Ok(binding.and_then(|binding| self.profiles.iter().find(|p| p.name == binding.profile)))
    }

    pub fn clone_profile(&mut self, source: &str, name: &str) -> io::Result<()> {
        self.validate()?;
        if name.trim().is_empty() || self.profiles.iter().any(|profile| profile.name == name) {
            return Err(invalid("empty or duplicate shaker profile name"));
        }
        let mut profile = self
            .profiles
            .iter()
            .find(|profile| profile.name == source)
            .ok_or_else(|| invalid("shaker profile not found"))?
            .clone();
        profile.name = name.to_owned();
        self.profiles.push(profile);
        Ok(())
    }

    /// Set the offline profile's overall gain.
    pub fn set_gain(&mut self, name: &str, gain: f64) -> io::Result<()> {
        self.validate()?;
        if !gain.is_finite() || !(0.0..=1.0).contains(&gain) {
            return Err(invalid("profile gain must be between 0 and 1"));
        }
        let profile = self
            .profiles
            .iter_mut()
            .find(|profile| profile.name == name)
            .ok_or_else(|| invalid("shaker profile not found"))?;
        profile
            .settings
            .insert(PROFILE_GAIN.into(), Value::from(gain));
        Ok(())
    }

    /// Change one effect's mute flag while retaining its other settings.
    pub fn set_effect_mute(&mut self, name: &str, effect: Effect, mute: bool) -> io::Result<()> {
        self.set_effect_property(name, effect, MUTE, Value::Bool(mute))
    }

    /// Set an individual effect's gain without disturbing its other controls.
    pub fn set_effect_gain(&mut self, name: &str, effect: Effect, gain: f64) -> io::Result<()> {
        if !gain.is_finite() || !(0.0..=1.0).contains(&gain) {
            return Err(invalid("effect gain must be between 0 and 1"));
        }
        self.set_effect_property(name, effect, GAIN, Value::from(gain))
    }

    /// Assign an effect to an existing group, or remove its assignment.
    pub fn set_effect_group(
        &mut self,
        name: &str,
        effect: Effect,
        group: Option<&str>,
    ) -> io::Result<()> {
        let value = group.map_or(Value::Null, |group| Value::String(group.into()));
        self.set_effect_property(name, effect, GROUP, value)
    }

    /// Create or update a mixer group, retaining existing effect assignments.
    pub fn set_group(&mut self, name: &str, group: GroupMix) -> io::Result<()> {
        self.edit_settings(name, |settings| {
            let groups = settings
                .entry(GROUPS)
                .or_insert_with(|| Value::Array(Vec::new()));
            let groups = groups
                .as_array_mut()
                .ok_or_else(|| invalid("invalid groups"))?;
            let index = groups.iter().position(|item| {
                item.get(NAME).and_then(Value::as_str) == Some(group.name.as_str())
            });
            let value = serde_json::to_value(group).map_err(|error| invalid(error.to_string()))?;
            if let Some(index) = index {
                groups[index] = value;
            } else {
                groups.push(value);
            }
            Ok(())
        })
    }

    fn set_effect_property(
        &mut self,
        name: &str,
        effect: Effect,
        key: &str,
        value: Value,
    ) -> io::Result<()> {
        self.edit_settings(name, |settings| {
            let effects = settings
                .entry(EFFECTS)
                .or_insert_with(|| Value::Array(Vec::new()));
            let effects = effects
                .as_array_mut()
                .ok_or_else(|| invalid("invalid effects"))?;
            let encoded =
                serde_json::to_value(effect).map_err(|error| invalid(error.to_string()))?;
            if let Some(setting) = effects
                .iter_mut()
                .find(|setting| setting.get(EFFECT) == Some(&encoded))
            {
                let setting = setting
                    .as_object_mut()
                    .ok_or_else(|| invalid("invalid effect"))?;
                setting.insert(key.into(), value);
            } else {
                let mut setting = Map::new();
                setting.insert(EFFECT.into(), encoded);
                setting.insert(key.into(), value);
                effects.push(Value::Object(setting));
            }
            Ok(())
        })
    }

    /// Explicitly clear all routes, producing a silent profile instead of defaults.
    pub fn clear_routes(&mut self, name: &str) -> io::Result<()> {
        self.edit_settings(name, |settings| {
            settings.insert(ROUTES.into(), Value::Array(Vec::new()));
            Ok(())
        })
    }

    /// Insert or update one explicitly routed effect/location/channel.
    /// Duplicate existing routes are rejected as ambiguous.
    pub fn set_route(&mut self, name: &str, route: Route) -> io::Result<()> {
        self.edit_settings(name, |settings| {
            let routes = explicit_routes(settings)?;
            let index = route_index(routes, route.effect, route.location, route.channel)?;
            let value = serde_json::to_value(route).map_err(|error| invalid(error.to_string()))?;
            if let Some(index) = index {
                routes[index] = value;
            } else {
                routes.push(value);
            }
            Ok(())
        })
    }

    /// Remove one explicit route, leaving an empty list silent.
    pub fn remove_route(
        &mut self,
        name: &str,
        effect: Effect,
        location: Location,
        channel: u16,
    ) -> io::Result<()> {
        self.edit_settings(name, |settings| {
            let routes = explicit_routes(settings)?;
            let index = route_index(routes, effect, location, channel)?
                .ok_or_else(|| invalid("route not found"))?;
            routes.remove(index);
            Ok(())
        })
    }

    fn edit_settings(
        &mut self,
        name: &str,
        edit: impl FnOnce(&mut Map<String, Value>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.validate()?;
        let profile = self
            .profiles
            .iter_mut()
            .find(|profile| profile.name == name)
            .ok_or_else(|| invalid("shaker profile not found"))?;
        let mut settings = profile.settings.clone();
        edit(&mut settings)?;
        validate_settings(&settings)?;
        profile.settings = settings;
        Ok(())
    }

    /// Omitted routing exports as an explicitly silent route list, not default routes.
    pub fn export_profile(&self, name: &str, include_routing: bool) -> io::Result<ShakerProfile> {
        self.validate()?;
        let mut profile = self
            .profiles
            .iter()
            .find(|profile| profile.name == name)
            .ok_or_else(|| invalid("shaker profile not found"))?
            .clone();
        if !include_routing {
            profile
                .settings
                .insert(ROUTES.into(), Value::Array(Vec::new()));
        }
        Ok(profile)
    }
}

fn explicit_routes(settings: &mut Map<String, Value>) -> io::Result<&mut Vec<Value>> {
    settings
        .get_mut(ROUTES)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| {
            invalid("profile uses implicit default routes; clear routes first to edit explicitly")
        })
}

fn route_index(
    routes: &[Value],
    effect: Effect,
    location: Location,
    channel: u16,
) -> io::Result<Option<usize>> {
    let mut found = None;
    for (index, value) in routes.iter().enumerate() {
        let route: Route =
            serde_json::from_value(value.clone()).map_err(|error| invalid(error.to_string()))?;
        if route.effect == effect
            && route.location == location
            && route.channel == channel
            && found.replace(index).is_some()
        {
            return Err(invalid("duplicate routes are ambiguous"));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(name: &str, settings: Value) -> ShakerProfile {
        ShakerProfile {
            name: name.into(),
            settings: settings.as_object().unwrap().clone(),
        }
    }

    fn binding(game: Option<&str>, car: Option<&str>, profile: &str) -> ProfileBinding {
        ProfileBinding {
            game: game.map(str::to_owned),
            car: car.map(str::to_owned),
            profile: profile.into(),
        }
    }

    #[test]
    fn profile_controls_preserve_effect_settings_and_reject_invalid_gain() {
        let mut book = ShakerProfileBook::default();
        book.profiles.push(profile(
            "test",
            serde_json::json!({"effects":[{"effect":"engine","gain":0.5}]}),
        ));
        book.set_effect_mute("test", Effect::Engine, true).unwrap();
        book.set_effect_mute("test", Effect::Road, true).unwrap();
        book.set_gain("test", 0.4).unwrap();
        book.validate().unwrap();
        let settings = &book.profiles[0].settings;
        assert_eq!(settings[EFFECTS][0]["gain"], 0.5);
        assert_eq!(settings[EFFECTS][0][MUTE], true);
        assert_eq!(settings[EFFECTS][1][EFFECT], "road");
        assert_eq!(settings[EFFECTS][1][MUTE], true);
        let before = book.clone();
        assert!(book.set_gain("test", f64::NAN).is_err());
        assert!(book.set_gain("test", 1.1).is_err());
        assert_eq!(book, before);
    }

    #[test]
    fn persists_clones_and_selects_most_specific_binding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let mut book = ShakerProfileBook::load(&path).unwrap();
        book.profiles = vec![
            profile("default", serde_json::json!({"profile_gain":0.4})),
            profile("game", serde_json::json!({"profile_gain":0.5})),
            profile("car", serde_json::json!({"profile_gain":0.6})),
        ];
        book.bindings = vec![
            binding(None, None, "default"),
            binding(Some("sim"), None, "game"),
            binding(Some("sim"), Some("car"), "car"),
        ];
        book.clone_profile("car", "copy").unwrap();
        assert!(book.clone_profile("car", "copy").is_err());
        book.save(&path).unwrap();
        let loaded = ShakerProfileBook::load(&path).unwrap();
        assert_eq!(loaded, book);
        assert_eq!(loaded.select("sim", "car").unwrap().unwrap().name, "car");
        assert_eq!(loaded.select("sim", "other").unwrap().unwrap().name, "game");
        assert_eq!(
            loaded.select("other", "car").unwrap().unwrap().name,
            "default"
        );
    }

    #[test]
    fn export_can_strip_routing_without_enabling_default_routes() {
        let mut book = ShakerProfileBook::default();
        book.profiles.push(profile(
            "test",
            serde_json::json!({"channels":2,"routes":[
            {"effect":"engine","channel":1,"mute":true}]}),
        ));
        let original = book.export_profile("test", true).unwrap();
        assert_eq!(original.settings[ROUTES][0]["mute"], true);
        let stripped = book.export_profile("test", false).unwrap();
        assert_eq!(stripped.settings[ROUTES], serde_json::json!([]));
        validate_settings(&stripped.settings).unwrap();
        assert_eq!(book.profiles[0], original);
    }

    #[test]
    fn rejects_invalid_settings_ambiguous_bindings_and_unsupported_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.json");
        let mut book = ShakerProfileBook::default();
        book.profiles
            .push(profile("test", serde_json::json!({"end_ms":1})));
        assert!(book.save(&path).is_err());
        assert!(!path.exists());
        book.profiles[0] = profile("test", serde_json::json!({"frames":[]}));
        assert!(book.validate().is_err());
        book.profiles[0] = profile("test", serde_json::json!({"profile_gain":2}));
        assert!(book.save(&path).is_err());
        book.profiles[0] = profile(
            "test",
            serde_json::json!({"channels":1,"routes":[{"effect":"engine","channel":1}]}),
        );
        assert!(book.validate().is_err());
        book.profiles[0] = profile("test", serde_json::json!({"unknown_setting":1}));
        assert!(book.save(&path).is_err());
        book.profiles[0] = profile("test", serde_json::json!({}));
        book.bindings = vec![
            binding(Some("sim"), None, "test"),
            binding(Some("sim"), None, "test"),
        ];
        assert!(book.select("sim", "car").is_err());
        book.bindings = vec![binding(None, Some("car"), "test")];
        assert!(book.validate().is_err());
        book.bindings = vec![binding(None, None, "missing")];
        assert!(book.validate().is_err());
        std::fs::write(&path, "{").unwrap();
        assert!(ShakerProfileBook::load(&path).is_err());
        std::fs::write(&path, r#"{"version":99,"profiles":[],"bindings":[]}"#).unwrap();
        assert!(ShakerProfileBook::load(&path).is_err());
    }

    #[test]
    fn no_matching_binding_returns_no_profile() {
        let mut book = ShakerProfileBook::default();
        book.profiles.push(profile("test", serde_json::json!({})));
        book.bindings
            .push(binding(Some("sim"), Some("car"), "test"));
        assert!(book.select("sim", "other").unwrap().is_none());
        assert!(book.select("other", "car").unwrap().is_none());
    }

    #[test]
    fn route_edits_are_explicit_validated_and_transactional() {
        let mut book = ShakerProfileBook::default();
        book.profiles
            .push(profile("test", serde_json::json!({"channels":2})));
        let route = || Route {
            effect: Effect::Engine,
            location: Location::All,
            channel: 1,
            gain: 0.4,
            mute: true,
            solo: false,
        };
        let original = book.clone();
        assert!(book.set_route("test", route()).is_err());
        assert_eq!(book, original);
        book.clear_routes("test").unwrap();
        book.set_route("test", route()).unwrap();
        book.set_effect_gain("test", Effect::Engine, 0.5).unwrap();
        book.set_effect_mute("test", Effect::Engine, true).unwrap();
        let settings = &book.profiles[0].settings;
        assert_eq!(settings[ROUTES][0]["channel"], 1);
        assert_eq!(settings[ROUTES][0][MUTE], true);
        assert_eq!(settings[EFFECTS][0][GAIN], 0.5);
        assert_eq!(settings[EFFECTS][0][MUTE], true);
        let before = book.clone();
        let mut invalid_route = route();
        invalid_route.channel = 2;
        assert!(book.set_route("test", invalid_route).is_err());
        assert!(book
            .set_effect_gain("test", Effect::Engine, f64::NAN)
            .is_err());
        assert_eq!(book, before);
        book.remove_route("test", Effect::Engine, Location::All, 1)
            .unwrap();
        assert_eq!(book.profiles[0].settings[ROUTES], serde_json::json!([]));
        assert!(book
            .remove_route("test", Effect::Engine, Location::All, 1)
            .is_err());
    }

    #[test]
    fn route_edits_refuse_ambiguous_duplicates() {
        let mut book = ShakerProfileBook::default();
        book.profiles.push(profile(
            "test",
            serde_json::json!({"routes":[
                {"effect":"engine", "channel":0}, {"effect":"engine", "location":"all", "channel":0}
            ]}),
        ));
        let before = book.clone();
        assert!(book
            .remove_route("test", Effect::Engine, Location::All, 0)
            .is_err());
        assert_eq!(book, before);
    }
}

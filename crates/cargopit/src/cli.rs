//! CLI contracts shared with the C host: subcommands, flags, and version text.

pub const PROGRAM_NAME: &str = "cargopit";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUG_URL: &str = "github.com/M4X1K02/cargopit";
const FPS_DEFAULT: i32 = 60;
const CONFIG_INDEX_UNSET: i32 = -1;
const DEVICE_INDEX_ALL: i32 = -1;
const VERBOSITY_MAX: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramAction {
    Play,
    Test,
    ConfigTach,
    HapticsReplay,
    HapticsCalibration,
    HapticsProfile,
    HapticsImportInspect,
    HapticsMigrateCheck,
    HapticsMigrateUnsupported,
    Exit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub action: ProgramAction,
    pub fps: i32,
    pub verbosity: u8,
    pub force_udp: bool,
    pub disable_audio: bool,
    pub config_file: Option<String>,
    pub config_dir: Option<String>,
    pub config_index: i32,
    pub device_index: i32,
    pub max_revs: u32,
    pub granularity: u32,
    pub save_file: Option<String>,
    pub replay_input: Option<String>,
    pub replay_output: Option<String>,
    pub replay_trace: Option<String>,
    pub replay_calibration: Option<ReplayCalibration>,
    pub replay_profile: Option<ReplayProfile>,
    pub calibration: Option<CalibrationCommand>,
    pub profile: Option<ProfileCommand>,
    pub import_inspect: Option<ImportInspect>,
    pub migration_config: Option<String>,
    pub log_file: Option<String>,
    pub version_line: Option<String>,
    pub usage: bool,
}

impl Invocation {
    fn defaults() -> Self {
        Self {
            action: ProgramAction::Exit,
            fps: FPS_DEFAULT,
            verbosity: 0,
            force_udp: false,
            disable_audio: false,
            config_file: None,
            config_dir: None,
            config_index: CONFIG_INDEX_UNSET,
            device_index: DEVICE_INDEX_ALL,
            max_revs: 0,
            granularity: 1,
            save_file: None,
            replay_input: None,
            replay_output: None,
            replay_trace: None,
            replay_calibration: None,
            replay_profile: None,
            calibration: None,
            profile: None,
            import_inspect: None,
            migration_config: None,
            log_file: None,
            version_line: None,
            usage: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportInspect {
    pub input: String,
    pub output: String,
    pub mapping: Option<String>,
    pub global_gain: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayCalibration {
    pub path: String,
    pub game: String,
    pub car: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayProfile {
    pub path: String,
    pub game: String,
    pub car: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalibrationCommand {
    Learn {
        input: String,
        path: String,
        game: String,
        car: String,
    },
    Reset {
        path: String,
        game: String,
        car: String,
    },
    Freeze {
        path: String,
        game: String,
        car: String,
        frozen: bool,
    },
    Status {
        path: String,
        game: String,
        car: String,
    },
    Sensitivity {
        path: String,
        game: String,
        car: String,
        value: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileCommand {
    Add {
        book: String,
        name: String,
        settings: String,
    },
    Bind {
        book: String,
        name: String,
        game: Option<String>,
        car: Option<String>,
    },
    Clone {
        book: String,
        source: String,
        name: String,
    },
    Gain {
        book: String,
        name: String,
        gain: String,
    },
    Mute {
        book: String,
        name: String,
        effect: String,
        muted: bool,
    },
    EffectGain {
        book: String,
        name: String,
        effect: String,
        gain: String,
    },
    GroupSet {
        book: String,
        name: String,
        group: String,
        gain: String,
        mute: bool,
        solo: bool,
    },
    GroupAssign {
        book: String,
        name: String,
        effect: String,
        group: Option<String>,
    },
    RouteClear {
        book: String,
        name: String,
    },
    RouteSet {
        book: String,
        name: String,
        effect: String,
        location: String,
        channel: String,
        gain: String,
        mute: bool,
        solo: bool,
    },
    RouteRemove {
        book: String,
        name: String,
        effect: String,
        location: String,
        channel: String,
    },
    Export {
        book: String,
        name: String,
        output: String,
        include_routing: bool,
    },
    List {
        book: String,
    },
}

pub fn version_line() -> String {
    format!("{PROGRAM_NAME} {VERSION}")
}

pub fn parse(args: &[String]) -> Invocation {
    let mut parsed = Invocation::defaults();
    if args.iter().any(|arg| arg == "--version") {
        parsed.version_line = Some(version_line());
        parsed.action = ProgramAction::Exit;
        return parsed;
    }
    if args.is_empty() || args.iter().any(|arg| arg == "--help") {
        parsed.usage = true;
        parsed.action = ProgramAction::Exit;
        return parsed;
    }
    match args[0].to_ascii_lowercase().as_str() {
        "play" => parse_play(&mut parsed, &args[1..]),
        "test" => parse_test(&mut parsed, &args[1..]),
        "config" => parse_config(&mut parsed, &args[1..]),
        "haptics" => parse_haptics(&mut parsed, &args[1..]),
        _ => {
            parsed.usage = true;
        }
    }
    parsed
}

fn parse_haptics(parsed: &mut Invocation, args: &[String]) {
    if args.first().is_some_and(|command| command == "migrate") {
        match &args[1..] {
            [check] if check == "--check" => parsed.action = ProgramAction::HapticsMigrateCheck,
            [check, option, path]
                if check == "--check" && option == "--config" && !path.starts_with("--") =>
            {
                parsed.action = ProgramAction::HapticsMigrateCheck;
                parsed.migration_config = Some(path.clone());
            }
            _ => parsed.action = ProgramAction::HapticsMigrateUnsupported,
        }
        return;
    }
    if args.first().is_some_and(|command| command == "replay") && parse_replay(parsed, &args[1..]) {
        return;
    }
    if args.first().is_some_and(|command| command == "calibration") {
        parsed.calibration = parse_calibration(&args[1..]);
        if parsed.calibration.is_some() {
            parsed.action = ProgramAction::HapticsCalibration;
            return;
        }
    }
    if args.first().is_some_and(|command| command == "profile") {
        parsed.profile = parse_profile(&args[1..]);
        if parsed.profile.is_some() {
            parsed.action = ProgramAction::HapticsProfile;
            return;
        }
    }
    if args.first().is_some_and(|command| command == "import") {
        parsed.import_inspect = parse_import_inspect(&args[1..]);
        if parsed.import_inspect.is_some() {
            parsed.action = ProgramAction::HapticsImportInspect;
            return;
        }
    }
    parsed.usage = true;
}

fn parse_import_inspect(args: &[String]) -> Option<ImportInspect> {
    let [cmd, input, output, rest @ ..] = args else {
        return None;
    };
    if cmd != "inspect" {
        return None;
    }
    let mut parsed = ImportInspect {
        input: input.clone(),
        output: output.clone(),
        mapping: None,
        global_gain: None,
    };
    let (options, remainder) = rest.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    for pair in options {
        if pair[1].starts_with("--") {
            return None;
        }
        let target = match pair[0].as_str() {
            "--mapping" => &mut parsed.mapping,
            "--global-gain" => &mut parsed.global_gain,
            _ => return None,
        };
        if target.replace(pair[1].clone()).is_some() {
            return None;
        }
    }
    Some(parsed)
}

fn parse_profile(args: &[String]) -> Option<ProfileCommand> {
    match args {
        [cmd, book, name, settings] if cmd == "add" => Some(ProfileCommand::Add {
            book: book.clone(),
            name: name.clone(),
            settings: settings.clone(),
        }),
        [cmd, book, name, scope] if cmd == "bind" && scope == "global" => {
            Some(ProfileCommand::Bind {
                book: book.clone(),
                name: name.clone(),
                game: None,
                car: None,
            })
        }
        [cmd, book, name, scope, game] if cmd == "bind" && scope == "game" => {
            Some(ProfileCommand::Bind {
                book: book.clone(),
                name: name.clone(),
                game: Some(game.clone()),
                car: None,
            })
        }
        [cmd, book, name, scope, game, car] if cmd == "bind" && scope == "car" => {
            Some(ProfileCommand::Bind {
                book: book.clone(),
                name: name.clone(),
                game: Some(game.clone()),
                car: Some(car.clone()),
            })
        }
        [cmd, book, source, name] if cmd == "clone" => Some(ProfileCommand::Clone {
            book: book.clone(),
            source: source.clone(),
            name: name.clone(),
        }),
        [cmd, book, name, gain] if cmd == "gain" => Some(ProfileCommand::Gain {
            book: book.clone(),
            name: name.clone(),
            gain: gain.clone(),
        }),
        [cmd, book, name, effect, value] if cmd == "mute" && (value == "on" || value == "off") => {
            Some(ProfileCommand::Mute {
                book: book.clone(),
                name: name.clone(),
                effect: effect.clone(),
                muted: value == "on",
            })
        }
        [cmd, book, name, effect, gain] if cmd == "effect-gain" => {
            Some(ProfileCommand::EffectGain {
                book: book.clone(),
                name: name.clone(),
                effect: effect.clone(),
                gain: gain.clone(),
            })
        }
        [cmd, book, name, group, gain, mute, solo]
            if cmd == "group-set"
                && ["on", "off"].contains(&mute.as_str())
                && ["on", "off"].contains(&solo.as_str()) =>
        {
            Some(ProfileCommand::GroupSet {
                book: book.clone(),
                name: name.clone(),
                group: group.clone(),
                gain: gain.clone(),
                mute: mute == "on",
                solo: solo == "on",
            })
        }
        [cmd, book, name, effect, group] if cmd == "group-assign" => {
            Some(ProfileCommand::GroupAssign {
                book: book.clone(),
                name: name.clone(),
                effect: effect.clone(),
                group: Some(group.clone()),
            })
        }
        [cmd, book, name, effect] if cmd == "group-unassign" => Some(ProfileCommand::GroupAssign {
            book: book.clone(),
            name: name.clone(),
            effect: effect.clone(),
            group: None,
        }),
        [cmd, book, name] if cmd == "route-clear" => Some(ProfileCommand::RouteClear {
            book: book.clone(),
            name: name.clone(),
        }),
        [cmd, book, name, effect, location, channel, gain, mute, solo]
            if cmd == "route-set"
                && ["on", "off"].contains(&mute.as_str())
                && ["on", "off"].contains(&solo.as_str()) =>
        {
            Some(ProfileCommand::RouteSet {
                book: book.clone(),
                name: name.clone(),
                effect: effect.clone(),
                location: location.clone(),
                channel: channel.clone(),
                gain: gain.clone(),
                mute: mute == "on",
                solo: solo == "on",
            })
        }
        [cmd, book, name, effect, location, channel] if cmd == "route-remove" => {
            Some(ProfileCommand::RouteRemove {
                book: book.clone(),
                name: name.clone(),
                effect: effect.clone(),
                location: location.clone(),
                channel: channel.clone(),
            })
        }
        [cmd, book, name, output, choice]
            if cmd == "export"
                && ["with-routing", "without-routing"].contains(&choice.as_str()) =>
        {
            Some(ProfileCommand::Export {
                book: book.clone(),
                name: name.clone(),
                output: output.clone(),
                include_routing: choice == "with-routing",
            })
        }
        [cmd, book] if cmd == "list" => Some(ProfileCommand::List { book: book.clone() }),
        _ => None,
    }
}

fn parse_replay(parsed: &mut Invocation, args: &[String]) -> bool {
    let [input, output, options @ ..] = args else {
        return false;
    };
    let mut trace = None;
    let mut calibration = None;
    let mut profile = None;
    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--trace" if trace.is_none() && index + 1 < options.len() => {
                trace = Some(options[index + 1].clone());
                index += 2;
            }
            "--calibration" if calibration.is_none() && replay_book_args(options, index) => {
                calibration = Some(ReplayCalibration {
                    path: options[index + 1].clone(),
                    game: options[index + 2].clone(),
                    car: options[index + 3].clone(),
                });
                index += 4;
            }
            "--profile" if profile.is_none() && replay_book_args(options, index) => {
                profile = Some(ReplayProfile {
                    path: options[index + 1].clone(),
                    game: options[index + 2].clone(),
                    car: options[index + 3].clone(),
                });
                index += 4;
            }
            _ => return false,
        }
    }
    parsed.action = ProgramAction::HapticsReplay;
    parsed.replay_input = Some(input.clone());
    parsed.replay_output = Some(output.clone());
    parsed.replay_trace = trace;
    parsed.replay_calibration = calibration;
    parsed.replay_profile = profile;
    true
}

fn replay_book_args(options: &[String], index: usize) -> bool {
    options
        .get(index + 1..index + 4)
        .is_some_and(|values| values.iter().all(|value| !value.starts_with("--")))
}

fn parse_calibration(args: &[String]) -> Option<CalibrationCommand> {
    match args {
        [command, input, path, game, car] if command == "learn" => {
            Some(CalibrationCommand::Learn {
                input: input.clone(),
                path: path.clone(),
                game: game.clone(),
                car: car.clone(),
            })
        }
        [command, path, game, car] if command == "reset" => Some(CalibrationCommand::Reset {
            path: path.clone(),
            game: game.clone(),
            car: car.clone(),
        }),
        [command, path, game, car] if command == "status" => Some(CalibrationCommand::Status {
            path: path.clone(),
            game: game.clone(),
            car: car.clone(),
        }),
        [command, path, game, car, value] if command == "sensitivity" => {
            Some(CalibrationCommand::Sensitivity {
                path: path.clone(),
                game: game.clone(),
                car: car.clone(),
                value: value.clone(),
            })
        }
        [command, path, game, car, value]
            if command == "freeze" && (value == "on" || value == "off") =>
        {
            Some(CalibrationCommand::Freeze {
                path: path.clone(),
                game: game.clone(),
                car: car.clone(),
                frozen: value == "on",
            })
        }
        _ => None,
    }
}

fn parse_play(parsed: &mut Invocation, args: &[String]) {
    parsed.action = ProgramAction::Play;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "-d" || arg == "--udp" {
            parsed.force_udp = true;
        } else if arg == "-a" || arg == "--disable_audio" {
            parsed.disable_audio = true;
        } else if arg == "-v" || arg == "--verbose" {
            bump_verbosity(parsed);
        } else if arg == "-vv" {
            bump_verbosity(parsed);
            bump_verbosity(parsed);
        } else if let Some(value) = take_value(args, &mut index, arg, &["-l", "--log"]) {
            parsed.log_file = Some(value);
        } else if let Some(value) = take_value(args, &mut index, arg, &["-c", "--config-file"]) {
            parsed.config_file = Some(value);
        } else if let Some(value) = take_value(args, &mut index, arg, &["--config-dir"]) {
            parsed.config_dir = Some(value);
        } else if let Some(value) = take_value(args, &mut index, arg, &["-f", "--fps"]) {
            parsed.fps = crate::scheduler::clamp_fps(value.parse().unwrap_or(FPS_DEFAULT)) as i32;
        } else if let Some(value) = take_value(args, &mut index, arg, &["--config-index"]) {
            parsed.config_index = value.parse().unwrap_or(CONFIG_INDEX_UNSET);
        } else {
            parsed.usage = true;
            parsed.action = ProgramAction::Exit;
            return;
        }
        index += 1;
    }
}

fn parse_test(parsed: &mut Invocation, args: &[String]) {
    parsed.action = ProgramAction::Test;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "-a" || arg == "--disable_audio" {
            parsed.disable_audio = true;
        } else if arg == "-v" || arg == "--verbose" {
            bump_verbosity(parsed);
        } else if arg == "-vv" {
            bump_verbosity(parsed);
            bump_verbosity(parsed);
        } else if let Some(value) = take_value(args, &mut index, arg, &["-c", "--config-file"]) {
            parsed.config_file = Some(value);
        } else if let Some(value) = take_value(args, &mut index, arg, &["--device-index"]) {
            parsed.device_index = value.parse().unwrap_or(DEVICE_INDEX_ALL);
        } else if let Some(value) = take_value(args, &mut index, arg, &["--config-index"]) {
            parsed.config_index = value.parse().unwrap_or(CONFIG_INDEX_UNSET);
        } else {
            parsed.usage = true;
            parsed.action = ProgramAction::Exit;
            return;
        }
        index += 1;
    }
}

fn parse_config(parsed: &mut Invocation, args: &[String]) {
    if args
        .first()
        .map(|arg| arg.eq_ignore_ascii_case("tachometer"))
        != Some(true)
    {
        parsed.usage = true;
        return;
    }
    parsed.action = ProgramAction::ConfigTach;
    let mut index = 1;
    let mut saw_revs = false;
    let mut saw_save = false;
    while index < args.len() {
        let arg = &args[index];
        if arg == "-v" || arg == "--verbose" {
            bump_verbosity(parsed);
        } else if arg == "-vv" {
            bump_verbosity(parsed);
            bump_verbosity(parsed);
        } else if let Some(value) = take_value(args, &mut index, arg, &["-m", "--max_revs"]) {
            parsed.max_revs = value.parse().unwrap_or(0);
            saw_revs = true;
        } else if let Some(value) = take_value(args, &mut index, arg, &["-g", "--granularity"]) {
            parsed.granularity = accepted_granularity(value.parse().unwrap_or(1));
        } else if let Some(value) = take_value(args, &mut index, arg, &["-s", "--savefile"]) {
            parsed.save_file = Some(value);
            saw_save = true;
        } else {
            parsed.usage = true;
            parsed.action = ProgramAction::Exit;
            return;
        }
        index += 1;
    }
    if !saw_revs || !saw_save {
        parsed.usage = true;
        parsed.action = ProgramAction::Exit;
    }
}

fn take_value(args: &[String], index: &mut usize, arg: &str, names: &[&str]) -> Option<String> {
    if !names.contains(&arg) {
        return None;
    }
    let value = args.get(*index + 1)?.clone();
    *index += 1;
    Some(value)
}

fn bump_verbosity(parsed: &mut Invocation) {
    parsed.verbosity = parsed.verbosity.saturating_add(1).min(VERBOSITY_MAX);
}

fn accepted_granularity(value: u32) -> u32 {
    if (1..=4).contains(&value) && value != 3 {
        return value;
    }
    1
}

pub fn usage_text() -> String {
    format!(
        "Usage: {PROGRAM_NAME}\n\
         Usage 1: {PROGRAM_NAME} play\n\
         Usage 2: {PROGRAM_NAME} config tachometer\n\
         Usage 3: {PROGRAM_NAME} test\n\
         Usage 4: {PROGRAM_NAME} haptics replay <input.json> <output.wav> [--calibration <calibration.json> <game> <car>] [--profile <book.json> <game> <car>] [--trace <trace.jsonl>]\n\
         Usage 5: {PROGRAM_NAME} haptics calibration learn <input.json> <calibration.json> <game> <car>\n\
         Usage 6: {PROGRAM_NAME} haptics calibration reset <calibration.json> <game> <car>\n\
         Usage 7: {PROGRAM_NAME} haptics calibration freeze <calibration.json> <game> <car> <on|off>\n\
         Usage 8: {PROGRAM_NAME} haptics calibration status <calibration.json> <game> <car>\n\
         Usage 9: {PROGRAM_NAME} haptics calibration sensitivity <calibration.json> <game> <car> <0..2>\n\
         Usage 10: {PROGRAM_NAME} haptics profile add <book.json> <name> <settings.json>\n\
         Usage 11: {PROGRAM_NAME} haptics profile bind <book.json> <name> <global|game GAME|car GAME CAR>\n\
         Usage 12: {PROGRAM_NAME} haptics profile clone <book.json> <source> <name>\n\
         Usage 13: {PROGRAM_NAME} haptics profile export <book.json> <name> <settings.json> <with-routing|without-routing>\n\
         Usage 14: {PROGRAM_NAME} haptics profile list <book.json>\n\
         Usage 15: {PROGRAM_NAME} haptics profile gain <book.json> <name> <0..1>\n\
         Usage 16: {PROGRAM_NAME} haptics profile mute <book.json> <name> <effect> <on|off>\n\
         Usage 17: {PROGRAM_NAME} haptics import inspect <input.json> <report.json> [--mapping <map.json>] [--global-gain <0..100>]\n\
         Usage 18: {PROGRAM_NAME} haptics migrate --check [--config <config-file>]\n\
         Usage 19: {PROGRAM_NAME} haptics profile effect-gain <book.json> <name> <effect> <0..1>\n\
         Usage 20: {PROGRAM_NAME} haptics profile route-clear <book.json> <name>\n\
         Usage 21: {PROGRAM_NAME} haptics profile route-set <book.json> <name> <effect> <location> <channel> <gain> <mute on|off> <solo on|off>\n\
         Usage 22: {PROGRAM_NAME} haptics profile route-remove <book.json> <name> <effect> <location> <channel>\n\
         Usage 23: {PROGRAM_NAME} haptics profile group-set <book.json> <name> <group> <gain> <mute on|off> <solo on|off>\n\
         Usage 24: {PROGRAM_NAME} haptics profile group-assign <book.json> <name> <effect> <group>\n\
         Usage 25: {PROGRAM_NAME} haptics profile group-unassign <book.json> <name> <effect>\n\
         \n\
         Report bugs on {BUG_URL}.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_string()).collect()
    }

    #[test]
    fn version_and_help_exit_without_running() {
        let version = parse(&args(&["--version"]));
        assert_eq!(version.action, ProgramAction::Exit);
        assert_eq!(version.version_line.as_deref(), Some("cargopit 0.4.0"));
        let help = parse(&args(&["--help"]));
        assert!(help.usage);
        assert!(parse(&[]).usage);
    }

    #[test]
    fn play_and_test_flags_match_the_c_defaults() {
        let play = parse(&args(&[
            "play",
            "--disable_audio",
            "--udp",
            "--fps",
            "144",
            "-v",
            "-v",
        ]));
        assert_eq!(play.action, ProgramAction::Play);
        assert!(play.disable_audio);
        assert!(play.force_udp);
        assert_eq!(play.fps, 144);
        assert_eq!(parse(&args(&["play", "-vv"])).verbosity, 2);
        assert_eq!(parse(&args(&["play", "--fps", "0"])).fps, 1);
        assert_eq!(
            parse(&args(&["play", "--log", "/tmp/cargopit.log"]))
                .log_file
                .as_deref(),
            Some("/tmp/cargopit.log")
        );
        assert_eq!(play.verbosity, 2);
        assert_eq!(play.config_index, CONFIG_INDEX_UNSET);
        let test = parse(&args(&["test", "--device-index", "1"]));
        assert_eq!(test.action, ProgramAction::Test);
        assert_eq!(test.device_index, 1);
    }

    #[test]
    fn replay_accepts_trace_and_calibration_in_either_order() {
        let replay = parse(&args(&[
            "haptics",
            "replay",
            "in.json",
            "out.wav",
            "--trace",
            "out.jsonl",
            "--calibration",
            "cal.json",
            "game",
            "car",
        ]));
        assert_eq!(replay.action, ProgramAction::HapticsReplay);
        assert_eq!(replay.replay_trace.as_deref(), Some("out.jsonl"));
        assert_eq!(replay.replay_calibration.unwrap().game, "game");
        let other_order = parse(&args(&[
            "haptics",
            "replay",
            "in.json",
            "out.wav",
            "--calibration",
            "cal.json",
            "game",
            "car",
            "--trace",
            "out.jsonl",
        ]));
        assert_eq!(other_order.action, ProgramAction::HapticsReplay);
        assert!(
            parse(&args(&[
                "haptics", "replay", "in.json", "out.wav", "--trace"
            ]))
            .usage
        );
        assert!(
            parse(&args(&[
                "haptics", "replay", "in.json", "out.wav", "--trace", "a", "--trace", "b"
            ]))
            .usage
        );
    }

    #[test]
    fn replay_profile_can_be_combined_with_other_options_and_must_be_complete() {
        let replay = parse(&args(&[
            "haptics",
            "replay",
            "in.json",
            "out.wav",
            "--profile",
            "book.json",
            "sim",
            "car",
            "--trace",
            "out.jsonl",
            "--calibration",
            "cal.json",
            "sim",
            "car",
        ]));
        assert_eq!(replay.action, ProgramAction::HapticsReplay);
        assert_eq!(
            replay.replay_profile,
            Some(ReplayProfile {
                path: "book.json".into(),
                game: "sim".into(),
                car: "car".into(),
            })
        );
        assert_eq!(replay.replay_trace.as_deref(), Some("out.jsonl"));
        assert!(replay.replay_calibration.is_some());
        for invalid in [
            vec!["--profile"],
            vec!["--profile", "book.json"],
            vec!["--profile", "book.json", "sim"],
            vec!["--profile", "book.json", "sim", "--trace"],
            vec![
                "--profile",
                "a",
                "sim",
                "car",
                "--profile",
                "b",
                "sim",
                "car",
            ],
            vec![
                "--calibration",
                "cal.json",
                "sim",
                "--profile",
                "book",
                "sim",
                "car",
            ],
        ] {
            let mut command = vec!["haptics", "replay", "in.json", "out.wav"];
            command.extend(invalid);
            assert!(parse(&args(&command)).usage, "accepted {command:?}");
        }
    }

    #[test]
    fn import_inspect_requires_complete_mapping_option() {
        let valid = parse(&args(&[
            "haptics",
            "import",
            "inspect",
            "source",
            "report",
            "--mapping",
            "map",
        ]));
        assert_eq!(valid.action, ProgramAction::HapticsImportInspect);
        assert_eq!(
            valid.import_inspect.unwrap().mapping.as_deref(),
            Some("map")
        );
        let no_mapping = parse(&args(&["haptics", "import", "inspect", "source", "report"]));
        assert_eq!(no_mapping.action, ProgramAction::HapticsImportInspect);
        let both = parse(&args(&[
            "haptics",
            "import",
            "inspect",
            "source",
            "report",
            "--global-gain",
            "35",
            "--mapping",
            "map",
        ]));
        let options = both.import_inspect.unwrap();
        assert_eq!(options.global_gain.as_deref(), Some("35"));
        assert_eq!(options.mapping.as_deref(), Some("map"));
        for suffix in [
            vec!["--mapping"],
            vec!["--mapping", "--mapping"],
            vec!["--global-gain"],
            vec!["--global-gain", "10", "--global-gain", "20"],
            vec!["--unknown", "map"],
        ] {
            let mut command = vec!["haptics", "import", "inspect", "source", "report"];
            command.extend(suffix);
            assert!(parse(&args(&command)).usage);
        }
    }

    #[test]
    fn profile_commands_require_scope_and_explicit_export_routing() {
        for command in [
            vec!["add", "book", "base", "settings"],
            vec!["bind", "book", "base", "global"],
            vec!["bind", "book", "base", "game", "sim"],
            vec!["bind", "book", "base", "car", "sim", "car"],
            vec!["clone", "book", "base", "copy"],
            vec!["export", "book", "base", "out", "with-routing"],
            vec!["export", "book", "base", "out", "without-routing"],
            vec!["list", "book"],
        ] {
            let mut input = vec!["haptics", "profile"];
            input.extend(command);
            assert_eq!(parse(&args(&input)).action, ProgramAction::HapticsProfile);
        }
        for command in [
            vec!["bind", "book", "base", "car", "sim"],
            vec!["bind", "book", "base", "invalid"],
            vec!["export", "book", "base", "out"],
            vec!["export", "book", "base", "out", "yes"],
        ] {
            let mut input = vec!["haptics", "profile"];
            input.extend(command);
            assert!(parse(&args(&input)).usage);
        }
    }
}

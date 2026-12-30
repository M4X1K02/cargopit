use std::process::Command;

#[test]
fn migration_check_reports_blockers_without_changing_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("cargopit.config");
    let input = r#"configs = ({ name = "test"; sim = "default"; car = "default"; devices = (
        { device = "Sound"; effect = "Engine"; devid = "sink-a"; channels = 2; pan = 1; volume = 50; },
        { device = "Sound"; effect = "Engine"; devid = "sink-b"; enabled = false; }
    ); });"#;
    std::fs::write(&config, input).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "migrate", "--check", "--config"])
        .arg(&config)
        .output()
        .unwrap();
    assert!(!result.status.success());
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["stage"], "preflight_only");
    assert_eq!(report["profiles"][0]["status"], "blocked");
    assert_eq!(
        report["profiles"][0]["devices"][0]["route"]["sink"],
        "sink-a"
    );
    assert_eq!(report["profiles"][0]["devices"][1]["enabled"], false);
    assert!(report["profiles"][0]["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "matched_cases_unmeasured"));
    assert_eq!(std::fs::read_to_string(&config).unwrap(), input);
    let apply = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "migrate", "--apply"])
        .output()
        .unwrap();
    assert!(!apply.status.success());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), input);
    let missing = dir.path().join("missing.config");
    let result = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "migrate", "--check", "--config"])
        .arg(&missing)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!missing.exists());
}

#[test]
fn profile_gain_and_effect_mute_control_offline_replay() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("book.json");
    let settings = dir.path().join("settings.json");
    let input = dir.path().join("input.json");
    std::fs::write(&settings, r#"{"channels":2,"routes":[{"effect":"engine","channel":1}],"effects":[{"effect":"engine","gain":0.5}]}"#).unwrap();
    std::fs::write(
        &input,
        r#"{"end_ms":100,"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#,
    )
    .unwrap();
    let profile = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .args(["haptics", "profile"])
            .args(args)
            .output()
            .unwrap()
    };
    let book_str = book.to_str().unwrap();
    assert!(profile(&["add", book_str, "p", settings.to_str().unwrap()])
        .status
        .success());
    assert!(profile(&["bind", book_str, "p", "global"]).status.success());
    assert!(profile(&["gain", book_str, "p", "0.4"]).status.success());
    let before = std::fs::read(&book).unwrap();
    assert!(!profile(&["gain", book_str, "p", "1.1"]).status.success());
    assert!(!profile(&["mute", book_str, "p", "unknown", "on"])
        .status
        .success());
    assert_eq!(std::fs::read(&book).unwrap(), before);
    let render = |name: &str| {
        let output = dir.path().join(name);
        let result = Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .args(["haptics", "replay"])
            .arg(&input)
            .arg(&output)
            .arg("--profile")
            .arg(&book)
            .args(["sim", "car"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        std::fs::read(output).unwrap()
    };
    assert!(profile(&["mute", book_str, "p", "engine", "on"])
        .status
        .success());
    let muted = render("muted.wav");
    assert!(muted[44..].iter().all(|byte| *byte == 0));
    assert!(profile(&["mute", book_str, "p", "engine", "off"])
        .status
        .success());
    let unmuted = render("unmuted.wav");
    assert!(unmuted[44..].iter().any(|byte| *byte != 0));
    let (samples, remainder) = unmuted[44..].as_chunks::<2>();
    assert!(remainder.is_empty());
    let peak = samples
        .iter()
        .map(|sample| i16::from_le_bytes(*sample).unsigned_abs())
        .max()
        .unwrap();
    assert!((3200..=3300).contains(&peak));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&book).unwrap()).unwrap();
    assert_eq!(saved["profiles"][0]["settings"]["effects"][0]["gain"], 0.5);
    assert_eq!(saved["profiles"][0]["settings"]["profile_gain"], 0.4);
}

#[test]
fn simultaneous_profile_additions_preserve_every_update() {
    const WRITERS: usize = 16;
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("book.json");
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, "{}").unwrap();
    let mut children: Vec<_> = (0..WRITERS)
        .map(|index| {
            Command::new(env!("CARGO_BIN_EXE_cargopit"))
                .args(["haptics", "profile", "add"])
                .arg(&book)
                .arg(format!("profile-{index}"))
                .arg(&settings)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for child in &mut children {
        assert!(child.wait().unwrap().success());
    }
    let book = cargopit_haptics::shaker_profiles::ShakerProfileBook::load(&book).unwrap();
    assert_eq!(book.profiles.len(), WRITERS);
    for index in 0..WRITERS {
        assert!(book
            .profiles
            .iter()
            .any(|entry| entry.name == format!("profile-{index}")));
    }
}

#[test]
fn profile_readers_do_not_wait_for_writer_lock() {
    use std::os::fd::AsRawFd;
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("book.json");
    let lock_path = dir.path().join("book.json.lock");
    let export = dir.path().join("export.json");
    std::fs::write(
        &book,
        r#"{"version":1,"profiles":[{"name":"p","settings":{}}],"bindings":[]}"#,
    )
    .unwrap();
    let lock = std::fs::File::create(lock_path).unwrap();
    // SAFETY: lock owns this descriptor until the test finishes.
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);
    for args in [
        vec!["list", book.to_str().unwrap()],
        vec![
            "export",
            book.to_str().unwrap(),
            "p",
            export.to_str().unwrap(),
            "without-routing",
        ],
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .args(["haptics", "profile"])
            .args(args)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(
            status.is_some_and(|status| status.success()),
            "reader blocked or failed"
        );
    }
}

#[test]
fn profile_lock_failure_leaves_book_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("book.json");
    let settings = dir.path().join("settings.json");
    let contents = r#"{"version":1,"profiles":[],"bindings":[]}"#;
    std::fs::write(&book, contents).unwrap();
    std::fs::write(&settings, "{}").unwrap();
    std::fs::create_dir(dir.path().join("book.json.lock")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "profile", "add"])
        .arg(&book)
        .arg("p")
        .arg(&settings)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(std::fs::read_to_string(&book).unwrap(), contents);
}

#[test]
fn profile_cli_manages_bindings_and_exports_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("book.json");
    let settings = dir.path().join("settings.json");
    let silent = dir.path().join("silent.json");
    let routed = dir.path().join("routed.json");
    let absent = dir.path().join("absent.json");
    std::fs::write(
        &settings,
        r#"{"channels":2,"routes":[{"effect":"engine","channel":1}]}"#,
    )
    .unwrap();
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .args(["haptics", "profile"])
            .args(args)
            .output()
            .unwrap()
    };
    let word = |s: &'static str| std::ffi::OsStr::new(s);
    assert!(!run(&[word("list"), absent.as_os_str()]).status.success());
    assert!(!absent.exists());
    assert!(run(&[
        word("add"),
        book.as_os_str(),
        word("base"),
        settings.as_os_str()
    ])
    .status
    .success());
    for (name, scope) in [
        ("global", vec!["global"]),
        ("game", vec!["game", "sim"]),
        ("car", vec!["car", "sim", "car"]),
    ] {
        assert!(run(&[
            word("clone"),
            book.as_os_str(),
            word("base"),
            std::ffi::OsStr::new(name)
        ])
        .status
        .success());
        let mut args = vec![word("bind"), book.as_os_str(), std::ffi::OsStr::new(name)];
        args.extend(scope.iter().map(std::ffi::OsStr::new));
        assert!(run(&args).status.success());
    }
    let saved = std::fs::read(&book).unwrap();
    assert!(!run(&[
        word("bind"),
        book.as_os_str(),
        word("missing"),
        word("global")
    ])
    .status
    .success());
    assert!(!run(&[
        word("add"),
        book.as_os_str(),
        word("base"),
        settings.as_os_str()
    ])
    .status
    .success());
    std::fs::write(&settings, r#"{"profile_gain":2}"#).unwrap();
    assert!(!run(&[
        word("add"),
        book.as_os_str(),
        word("invalid"),
        settings.as_os_str()
    ])
    .status
    .success());
    assert_eq!(std::fs::read(&book).unwrap(), saved);
    assert!(run(&[
        word("export"),
        book.as_os_str(),
        word("base"),
        silent.as_os_str(),
        word("without-routing")
    ])
    .status
    .success());
    assert!(run(&[
        word("export"),
        book.as_os_str(),
        word("base"),
        routed.as_os_str(),
        word("with-routing")
    ])
    .status
    .success());
    let quiet: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&silent).unwrap()).unwrap();
    assert_eq!(quiet["routes"], serde_json::json!([]));
    let output: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&routed).unwrap()).unwrap();
    assert_eq!(output["routes"][0]["channel"], 1);
    assert!(!run(&[
        word("export"),
        book.as_os_str(),
        word("base"),
        routed.as_os_str(),
        word("without-routing")
    ])
    .status
    .success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(routed).unwrap()).unwrap(),
        output
    );
    let listing = run(&[word("list"), book.as_os_str()]);
    assert!(listing.status.success());
    let listed: serde_json::Value = serde_json::from_slice(&listing.stdout).unwrap();
    assert_eq!(listed["profiles"].as_array().unwrap().len(), 4);
    assert_eq!(listed["bindings"].as_array().unwrap().len(), 3);
    assert!(run(&[
        word("add"),
        book.as_os_str(),
        word("quiet"),
        silent.as_os_str()
    ])
    .status
    .success());
    assert!(run(&[
        word("bind"),
        book.as_os_str(),
        word("quiet"),
        word("global")
    ])
    .status
    .success());
    let input = dir.path().join("timeline.json");
    let wav = dir.path().join("quiet.wav");
    std::fs::write(
        &input,
        r#"{"end_ms":50,"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#,
    )
    .unwrap();
    let replay = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "replay"])
        .arg(&input)
        .arg(&wav)
        .arg("--profile")
        .arg(&book)
        .args(["other", "car"])
        .output()
        .unwrap();
    assert!(
        replay.status.success(),
        "{}",
        String::from_utf8_lossy(&replay.stderr)
    );
    assert!(std::fs::read(wav).unwrap()[44..]
        .iter()
        .all(|sample| *sample == 0));
}

#[test]
fn replay_selects_an_offline_profile_and_rejects_ambiguous_settings() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.json");
    let book = dir.path().join("profiles.json");
    let output = dir.path().join("output.wav");
    std::fs::write(
        &input,
        r#"{"end_ms":50,"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#,
    )
    .unwrap();
    std::fs::write(&book, r#"{"version":1,"profiles":[{"name":"right-engine","settings":{"channels":2,"routes":[{"effect":"engine","channel":1}]}}],"bindings":[{"game":"sim","car":"car","profile":"right-engine"}]}"#).unwrap();
    let run = |output: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .args(["haptics", "replay"])
            .arg(&input)
            .arg(output)
            .arg("--profile")
            .arg(&book)
            .args(["sim", "car"])
            .output()
            .unwrap()
    };
    let result = run(&output);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let wav = std::fs::read(&output).unwrap();
    let (frames, _) = wav[44..].as_chunks::<4>();
    assert!(frames.iter().all(|frame| frame[..2] == [0, 0]));
    assert!(frames.iter().any(|frame| frame[2..] != [0, 0]));
    std::fs::write(
        &input,
        r#"{"end_ms":50,"channels":1,"frames":[{"time_ms":0}]}"#,
    )
    .unwrap();
    let invalid_output = dir.path().join("invalid.wav");
    assert!(!run(&invalid_output).status.success());
    assert!(!invalid_output.exists());
}

#[test]
fn replay_does_not_leave_an_output_when_trace_already_exists() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.json");
    let output = dir.path().join("output.wav");
    let trace = dir.path().join("trace.jsonl");
    std::fs::write(&input, r#"{"end_ms":50,"frames":[{"time_ms":0}]}"#).unwrap();
    std::fs::write(&trace, b"existing trace").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "replay"])
        .arg(&input)
        .arg(&output)
        .arg("--trace")
        .arg(&trace)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!output.exists());
    assert_eq!(std::fs::read(trace).unwrap(), b"existing trace");
}

#[test]
fn replay_command_writes_a_wav_and_refuses_to_overwrite_it() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.json");
    let output = dir.path().join("output.wav");
    std::fs::write(
        &input,
        r#"{"end_ms":50,"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#,
    )
    .unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .arg("haptics")
            .arg("replay")
            .arg(&input)
            .arg(&output)
            .output()
            .unwrap()
    };
    let first = run();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(String::from_utf8_lossy(&first.stdout).contains("rendered PCM peak:"));
    let wav = std::fs::read(&output).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert!(!run().status.success());
    assert_eq!(std::fs::read(output).unwrap(), wav);
}

#[test]
fn calibration_commands_learn_freeze_and_reset_without_using_audio() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.json");
    let calibration = dir.path().join("calibration.json");
    std::fs::write(
        &input,
        r#"{"end_ms":50,"frames":[{"time_ms":0,"rpm":4000}]}"#,
    )
    .unwrap();
    let run = |operation: &str, include_input: bool, freeze: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargopit"));
        command.args(["haptics", "calibration", operation]);
        if include_input {
            command.arg(&input);
        }
        command.arg(&calibration).args(["sim", "car"]);
        if let Some(value) = freeze {
            command.arg(value);
        }
        command.output().unwrap()
    };
    assert!(run("learn", true, None).status.success());
    let book = cargopit_config::calibration::CalibrationBook::load(&calibration).unwrap();
    assert_eq!(book.find("sim", "car").unwrap().rpm.peak, 4000.0);
    let replay_input = dir.path().join("replay.json");
    let plain_output = dir.path().join("plain.wav");
    let calibrated_output = dir.path().join("calibrated.wav");
    let trace_output = dir.path().join("trace.jsonl");
    std::fs::write(
        &replay_input,
        r#"{"end_ms":50,"frames":[{"time_ms":0,"rpm":2000,"max_rpm":8000}]}"#,
    )
    .unwrap();
    let mut replay = Command::new(env!("CARGO_BIN_EXE_cargopit"));
    assert!(replay
        .args(["haptics", "replay"])
        .arg(&replay_input)
        .arg(&plain_output)
        .status()
        .unwrap()
        .success());
    let mut calibrated = Command::new(env!("CARGO_BIN_EXE_cargopit"));
    assert!(calibrated
        .args(["haptics", "replay"])
        .arg(&replay_input)
        .arg(&calibrated_output)
        .arg("--calibration")
        .arg(&calibration)
        .args(["sim", "car", "--trace"])
        .arg(&trace_output)
        .status()
        .unwrap()
        .success());
    assert_ne!(
        std::fs::read(plain_output).unwrap(),
        std::fs::read(calibrated_output).unwrap()
    );
    let trace = std::fs::read_to_string(trace_output).unwrap();
    let first: serde_json::Value = serde_json::from_str(trace.lines().next().unwrap()).unwrap();
    assert_eq!(first["engine"]["raw"], 0.5);
    assert_eq!(first["abs_source"], "unavailable");
    assert!(run("freeze", false, Some("on")).status.success());
    assert!(!run("learn", true, None).status.success());
    assert!(run("reset", false, None).status.success());
    let book = cargopit_config::calibration::CalibrationBook::load(&calibration).unwrap();
    let entry = book.find("sim", "car").unwrap();
    assert!(entry.frozen);
    assert_eq!(entry.rpm.samples, 0);
}

#[test]
fn gear_replay_cli_exports_a_routed_shift_and_trace() {
    const WAV_HEADER_LEN: usize = 44;
    const STEREO_FRAME_BYTES: usize = 4;
    const SAMPLE_RATE_HZ: f64 = 48_000.0;
    const EXPECTED_HZ: f64 = 44.0;
    const FREQUENCY_TOLERANCE_HZ: f64 = 1.0;
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("gear.json");
    let output = dir.path().join("gear.wav");
    let trace = dir.path().join("gear.jsonl");
    std::fs::write(&input, r#"{"end_ms":100,"channels":2,"gear_mode":"engage","routes":[{"effect":"gear","channel":1}],"frames":[{"time_ms":0,"gear":1},{"time_ms":10,"gear":2}]}"#).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "replay"])
        .arg(&input)
        .arg(&output)
        .arg("--trace")
        .arg(&trace)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let records = std::fs::read_to_string(trace).unwrap();
    let hit: serde_json::Value = records
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|record| record["time_ms"] == 10)
        .unwrap();
    assert_eq!(hit["gear"]["raw"], 1.0);
    assert_eq!(hit["gear"]["frequency_hz"], 44.0);
    let wav = std::fs::read(output).unwrap();
    let (frames, remainder) = wav[WAV_HEADER_LEN..].as_chunks::<STEREO_FRAME_BYTES>();
    assert!(remainder.is_empty());
    assert!(frames.iter().all(|frame| frame[..2] == [0, 0]));
    assert!(frames.iter().any(|frame| frame[2..] != [0, 0]));
    let right: Vec<i16> = frames
        .iter()
        .map(|frame| i16::from_le_bytes([frame[2], frame[3]]))
        .collect();
    let rising: Vec<usize> = right
        .windows(2)
        .enumerate()
        .filter_map(|(index, samples)| (samples[0] <= 0 && samples[1] > 0).then_some(index))
        .collect();
    assert!(rising.len() >= 3);
    let measured_hz = SAMPLE_RATE_HZ / (rising[2] - rising[1]) as f64;
    assert!((measured_hz - EXPECTED_HZ).abs() <= FREQUENCY_TOLERANCE_HZ);
}

#[test]
fn suspension_replay_cli_routes_corners_and_exports_trace() {
    const WAV_EXTENSIBLE_HEADER_LEN: usize = 68;
    const QUAD_FRAME_BYTES: usize = 8;
    const SAMPLE_BYTES: usize = 2;
    const SAMPLES_PER_MS: usize = 48;
    const FIRST_IMPACT_MS: usize = 20;
    const SECOND_IMPACT_MS: usize = 40;
    const FRONT_LEFT: usize = 0;
    const FRONT_RIGHT: usize = 1;
    const REAR_LEFT: usize = 2;
    const REAR_RIGHT: usize = 3;

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("suspension.json");
    let output = dir.path().join("suspension.wav");
    let trace = dir.path().join("suspension.jsonl");
    std::fs::write(&input, r#"{"end_ms":100,"channels":4,"routes":[{"effect":"suspension","location":"front_left","channel":0},{"effect":"suspension","location":"front_right","channel":1},{"effect":"suspension","location":"rear_left","channel":2},{"effect":"suspension","location":"rear_right","channel":3}],"frames":[{"time_ms":0,"speed_kmh":100,"suspension_velocity":[0.2,0.2,0.2,0.2]},{"time_ms":20,"speed_kmh":100,"suspension_velocity":[5,0.2,0.2,0.2]},{"time_ms":40,"speed_kmh":100,"suspension_velocity":[5,5,0.2,0.2]}]}"#).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "replay"])
        .arg(&input)
        .arg(&output)
        .arg("--trace")
        .arg(&trace)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let wav = std::fs::read(output).unwrap();
    let (frames, remainder) = wav[WAV_EXTENSIBLE_HEADER_LEN..].as_chunks::<QUAD_FRAME_BYTES>();
    assert!(remainder.is_empty());
    let channel_is_silent = |frames: &[[u8; QUAD_FRAME_BYTES]], channel: usize| {
        frames.iter().all(|frame| {
            let start = channel * SAMPLE_BYTES;
            frame[start..start + SAMPLE_BYTES] == [0, 0]
        })
    };
    let first = FIRST_IMPACT_MS * SAMPLES_PER_MS;
    let second = SECOND_IMPACT_MS * SAMPLES_PER_MS;
    assert!(channel_is_silent(&frames[..first], FRONT_LEFT));
    assert!(!channel_is_silent(&frames[first..second], FRONT_LEFT));
    assert!(channel_is_silent(&frames[..second], FRONT_RIGHT));
    assert!(!channel_is_silent(&frames[second..], FRONT_RIGHT));
    assert!(channel_is_silent(frames, REAR_LEFT));
    assert!(channel_is_silent(frames, REAR_RIGHT));

    let records = std::fs::read_to_string(trace).unwrap();
    let hit: serde_json::Value = records
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|record| record["time_ms"] == FIRST_IMPACT_MS)
        .unwrap();
    assert!(
        hit["suspension_corners"][FRONT_LEFT]["command_level"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert_eq!(hit["suspension_corners"][FRONT_RIGHT]["command_level"], 0.0);
    assert_eq!(hit["routes"][FRONT_LEFT]["location"], "front_left");
}

#[test]
fn import_inspect_cli_preserves_source_and_never_activates_unconverted_items() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("profile.json");
    let output = dir.path().join("report.json");
    let mapping = dir.path().join("mapping.json");
    let original = serde_json::json!({
        "EffectsContainers": [{"ContainerType":"Unknown", "LeftFormula":{"Interpreter":"NCalc", "Expression":"42"}}],
        "OutputManager": {"ChannelsSettings":{"windows-id":{"Name":"Windows speaker", "IsEnabled":true, "EffectToChannelsMapStore":"0;1;100;"}}},
        "FutureField": {"data": 5}
    });
    std::fs::write(&input, serde_json::to_vec(&original).unwrap()).unwrap();
    std::fs::write(&mapping, r#"{"windows-id":"sink-name"}"#).unwrap();
    let run = |output: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .args(["haptics", "import", "inspect"])
            .arg(&input)
            .arg(output)
            .arg("--mapping")
            .arg(&mapping)
            .output()
            .unwrap()
    };
    let result = run(&output);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = std::fs::read(&output).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report["original"], original);
    assert_eq!(report["outputs"][0]["mapped_sink"], "sink-name");
    assert_eq!(report["outputs"][0]["routes_enabled"], false);
    assert_eq!(report["formulas"][0]["enabled"], false);
    assert!(!report["diagnostics"].as_array().unwrap().is_empty());
    assert!(!run(&output).status.success());
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    let invalid_output = dir.path().join("invalid.json");
    std::fs::write(&mapping, r#"{"windows-id":42}"#).unwrap();
    assert!(!run(&invalid_output).status.success());
    assert!(!invalid_output.exists());
    std::fs::write(&mapping, "{}").unwrap();
    std::fs::write(&input, "{}").unwrap();
    assert!(!run(&invalid_output).status.success());
    assert!(!invalid_output.exists());
}

#[test]
fn import_inspect_cli_uses_explicit_inherited_gain_and_rejects_bad_values() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("profile.json");
    let output = dir.path().join("report.json");
    std::fs::write(&input, r#"{"UseProfileGain":false,"EffectsContainers":[]}"#).unwrap();
    let run = |gain: &str| {
        Command::new(env!("CARGO_BIN_EXE_cargopit"))
            .args(["haptics", "import", "inspect"])
            .arg(&input)
            .arg(&output)
            .args(["--global-gain", gain])
            .output()
            .unwrap()
    };
    for gain in ["NaN", "101", "-1", "bad"] {
        assert!(!run(gain).status.success());
        assert!(!output.exists());
    }
    assert!(run("35").status.success());
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output).unwrap()).unwrap();
    assert_eq!(report["inherited_global_gain_percent"], 35.0);
    assert_eq!(report["candidate_settings"]["profile_gain"], 0.35);
    assert_eq!(
        report["candidate_settings"]["routes"],
        serde_json::json!([])
    );
}

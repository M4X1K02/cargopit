use std::{path::Path, process::Command};

fn profile(path: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "profile", args[0]])
        .arg(path)
        .args(&args[1..])
        .output()
        .unwrap()
}

#[test]
fn edits_an_explicit_profile_route_and_replays_only_the_selected_channel() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let settings = dir.path().join("settings.json");
    let input = dir.path().join("input.json");
    let output = dir.path().join("output.wav");
    std::fs::write(&settings, r#"{"channels":2}"#).unwrap();
    std::fs::write(
        &input,
        r#"{"end_ms":50,"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#,
    )
    .unwrap();
    assert!(profile(&path, &["add", "test", settings.to_str().unwrap()])
        .status
        .success());
    assert!(profile(&path, &["bind", "test", "global"]).status.success());
    let before = std::fs::read(&path).unwrap();
    assert!(!profile(
        &path,
        &[
            "route-set",
            "test",
            "engine",
            "all",
            "1",
            "0.5",
            "off",
            "off"
        ]
    )
    .status
    .success());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(profile(&path, &["route-clear", "test"]).status.success());
    assert!(profile(
        &path,
        &[
            "route-set",
            "test",
            "engine",
            "all",
            "1",
            "0.5",
            "off",
            "off"
        ]
    )
    .status
    .success());
    assert!(profile(&path, &["effect-gain", "test", "engine", "0.4"])
        .status
        .success());
    assert!(
        profile(&path, &["group-set", "test", "motor", "0.8", "off", "off"])
            .status
            .success()
    );
    assert!(profile(&path, &["group-assign", "test", "engine", "motor"])
        .status
        .success());
    let before = std::fs::read(&path).unwrap();
    assert!(
        !profile(&path, &["group-assign", "test", "engine", "missing"])
            .status
            .success()
    );
    assert!(!profile(
        &path,
        &[
            "route-set",
            "test",
            "engine",
            "left",
            "1",
            "0.5",
            "off",
            "off"
        ]
    )
    .status
    .success());
    assert!(!profile(&path, &["effect-gain", "test", "engine", "NaN"])
        .status
        .success());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let replay = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "replay"])
        .arg(&input)
        .arg(&output)
        .arg("--profile")
        .arg(&path)
        .args(["sim", "car"])
        .output()
        .unwrap();
    assert!(
        replay.status.success(),
        "{}",
        String::from_utf8_lossy(&replay.stderr)
    );
    let wav = std::fs::read(output).unwrap();
    let (frames, remainder) = wav[44..].as_chunks::<4>();
    assert!(remainder.is_empty());
    assert!(frames.iter().all(|frame| frame[0] == 0 && frame[1] == 0));
    assert!(frames.iter().any(|frame| frame[2] != 0 || frame[3] != 0));
    assert!(
        profile(&path, &["group-set", "test", "motor", "0.8", "on", "off"])
            .status
            .success()
    );
    let muted_output = dir.path().join("muted.wav");
    let muted = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "replay"])
        .arg(&input)
        .arg(&muted_output)
        .arg("--profile")
        .arg(&path)
        .args(["sim", "car"])
        .output()
        .unwrap();
    assert!(muted.status.success());
    assert!(std::fs::read(muted_output).unwrap()[44..]
        .iter()
        .all(|byte| *byte == 0));
    assert!(
        profile(&path, &["route-remove", "test", "engine", "all", "1"])
            .status
            .success()
    );
    let book = cargopit_haptics::shaker_profiles::ShakerProfileBook::load(&path).unwrap();
    assert_eq!(book.profiles[0].settings["routes"], serde_json::json!([]));
}

use std::{path::Path, process::Command};

fn calibration(action: &str, path: &Path, extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "calibration", action])
        .arg(path)
        .args(["sim", "car"])
        .args(extra)
        .output()
        .unwrap()
}

#[test]
fn status_is_read_only_and_sensitivity_is_validated_and_persisted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("calibration.json");
    let input = dir.path().join("input.json");
    std::fs::write(
        &input,
        r#"{"end_ms":100,"frames":[{"time_ms":0,"rpm":4000,"max_rpm":8000}]}"#,
    )
    .unwrap();
    let learn = Command::new(env!("CARGO_BIN_EXE_cargopit"))
        .args(["haptics", "calibration", "learn"])
        .arg(&input)
        .arg(&path)
        .args(["sim", "car"])
        .output()
        .unwrap();
    assert!(
        learn.status.success(),
        "{}",
        String::from_utf8_lossy(&learn.stderr)
    );
    let before = std::fs::read(&path).unwrap();
    let status = calibration("status", &path, &[]);
    assert!(status.status.success());
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["rpm"]["samples"], 1);
    assert_eq!(status["sensitivity"], 1.0);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    for value in ["NaN", "inf", "-0.1", "2.1", "bad"] {
        assert!(!calibration("sensitivity", &path, &[value]).status.success());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    assert!(calibration("sensitivity", &path, &["2"]).status.success());
    let status = calibration("status", &path, &[]);
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["sensitivity"], 2.0);
    assert_eq!(status["rpm"]["samples"], 1);
    let missing = dir.path().join("missing.json");
    assert!(!calibration("status", &missing, &[]).status.success());
    assert!(!missing.exists());
}

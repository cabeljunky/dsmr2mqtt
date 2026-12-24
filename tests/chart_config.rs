//! The config files that the Helm chart writes (charts/dsmr2mqtt/templates/configmap.yaml) are accepted by the program.
//!
//! tests/chart.sh renders the chart with each file of values into a directory, and runs this test with
//! DSMR2MQTT_CHART_CONFIGS set to it. Without that variable the test has nothing to check, and says so: `cargo test`
//! needs no Helm.

use std::{env, fs, path::PathBuf};

use dsmr2mqtt::config::{Partial, Settings};

/// Where the chart mounts the Secret with the MQTT password.
const PASSWORD_FILE: &str = "/run/secrets/dsmr2mqtt/mqtt_password";

#[test]
fn chart_configs_are_accepted() {
    let Some(dir) = env::var_os("DSMR2MQTT_CHART_CONFIGS").map(PathBuf::from) else {
        eprintln!("DSMR2MQTT_CHART_CONFIGS not set: no chart configs to check (tests/chart.sh sets it)");
        return;
    };
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no .toml files in {}", dir.display());

    let password = env::temp_dir().join(format!("dsmr2mqtt-chart-password-{}", std::process::id()));
    fs::write(&password, "secret\n").unwrap();
    for file in &files {
        let mut partial = Partial::load(file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        // The chart only ever names the file of its Secret; here it is a file of the test
        if let Some(path) = partial.mqtt.password_file.take() {
            assert_eq!(path, PASSWORD_FILE, "{}", file.display());
            partial.mqtt.password_file = Some(password.display().to_string());
        }
        let settings =
            Settings::resolve(&Partial::default(), &partial).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert!(settings.health.listen.is_some(), "{}: the probes need the health checks", file.display());
        eprintln!("ok      {}", file.display());
    }
    fs::remove_file(&password).ok();
    eprintln!("checked {} chart configs", files.len());
}

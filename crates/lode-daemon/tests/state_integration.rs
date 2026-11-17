use std::path::Path;

#[test]
fn test_daemon_state_roundtrip() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let state_path = dir.path().join("daemon-state.json");

    let mut state = lode_daemon::DaemonState::new();
    state.add_watcher("src".to_string());
    state.add_watcher("tests".to_string());
    state.increment_events();

    lode_daemon::save_state(&state_path, &state).expect("save_state");
    assert!(state_path.exists(), "state file must exist");

    let loaded = lode_daemon::load_state(&state_path).expect("load_state");
    assert!(loaded.active);
    assert_eq!(loaded.events_count, 1);
    assert_eq!(loaded.watchers.len(), 2);
    assert!(loaded.watchers.contains(&"src".to_string()));
}

#[test]
fn test_daemon_state_load_default_for_missing() {
    let state = lode_daemon::load_state(Path::new("nonexistent-state.json")).expect("load missing");
    assert!(!state.active);
    assert_eq!(state.events_count, 0);
}

#[test]
fn test_daemon_state_save_creates_parent_dirs() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let nested = dir.path().join("sub").join("daemon-state.json");

    let state = lode_daemon::DaemonState::new();
    lode_daemon::save_state(&nested, &state).expect("save nested");
    assert!(nested.exists());
}

#[test]
fn test_cross_crate_validated_root_with_daemon_state() {
    let dir = tempfile::TempDir::new().expect("temp dir");

    let root = lode_core::ValidatedRoot::new(dir.path()).expect("ValidatedRoot");
    let state_path = root.path().join("daemon-state.json");

    let mut daemon = lode_daemon::DaemonState::new();
    daemon.add_watcher("cross-crate".to_string());
    daemon.increment_events();

    lode_daemon::save_state(&state_path, &daemon).expect("save_state");
    let loaded = lode_daemon::load_state(&state_path).expect("load_state");

    assert!(loaded.active);
    assert_eq!(loaded.events_count, 1);
    assert!(loaded.watchers.contains(&"cross-crate".to_string()));
}

#![cfg(target_os = "linux")]

use harness_adapters::native_control::{request, ControlError, ControllerGuard, LocalCommand};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires AF_UNIX runtime; run with --ignored"]
fn singleton_lifetime_permissions_authenticated_command_and_restart() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    let guard = ControllerGuard::acquire(&directory).unwrap();
    assert!(matches!(
        ControllerGuard::acquire(&directory),
        Err(ControlError::AlreadyRunning)
    ));
    assert_eq!(
        fs::metadata(&directory).unwrap().permissions().mode() & 0o7777,
        0o700
    );
    for name in [
        "controller.lock",
        "controller.token",
        "controller.sock",
        "controller.version",
    ] {
        assert_eq!(
            fs::metadata(directory.join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o600
        );
    }
    let client_directory = directory.clone();
    let client = std::thread::spawn(move || {
        request(
            &client_directory,
            &LocalCommand::Status {
                run_id: "run-1".into(),
            },
            Duration::from_secs(2),
        )
    });
    let session = guard.accept(Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!(
        session.command(),
        Some(&LocalCommand::Status {
            run_id: "run-1".into()
        })
    );
    session.respond("{\"state\":\"running\"}").unwrap();
    assert_eq!(client.join().unwrap().unwrap(), "{\"state\":\"running\"}");
    let old_token = fs::read(directory.join("controller.token")).unwrap();
    drop(guard);
    assert!(!directory.join("controller.sock").exists());
    let restarted = ControllerGuard::acquire(&directory).unwrap();
    assert_eq!(
        fs::read(directory.join("controller.token")).unwrap(),
        old_token
    );
    drop(restarted);
}

#[test]
#[ignore = "requires AF_UNIX runtime; run with --ignored"]
fn incorrect_secret_cannot_reach_command_handler() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    let guard = ControllerGuard::acquire(&directory).unwrap();
    fs::write(directory.join("controller.token"), [0_u8; 32]).unwrap();
    let path = directory.clone();
    let client = std::thread::spawn(move || {
        request(
            &path,
            &LocalCommand::Capabilities {},
            Duration::from_secs(2),
        )
    });
    assert!(matches!(
        guard.accept(Duration::from_secs(2)),
        Err(ControlError::Authentication)
    ));
    assert!(client.join().unwrap().is_err());
}

#[test]
fn untrusted_modes_symlink_and_preexisting_socket_collisions_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(
        ControllerGuard::acquire(&directory),
        Err(ControlError::Permissions)
    ));
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    let outside = temp.path().join("do-not-change");
    fs::write(&outside, b"unchanged").unwrap();
    symlink(&outside, directory.join("controller.lock")).unwrap();
    assert!(ControllerGuard::acquire(&directory).is_err());
    assert_eq!(fs::read(&outside).unwrap(), b"unchanged");
    fs::remove_file(directory.join("controller.lock")).unwrap();
    fs::write(directory.join("controller.sock"), b"unrelated file").unwrap();
    assert!(matches!(
        ControllerGuard::acquire(&directory),
        Err(ControlError::UnsafePath)
    ));
    assert_eq!(
        fs::read(directory.join("controller.sock")).unwrap(),
        b"unrelated file"
    );
}

#[test]
#[ignore = "requires AF_UNIX runtime; run with --ignored"]
fn oversized_unauthenticated_frame_and_slow_client_are_bounded() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    let guard = ControllerGuard::acquire(&directory).unwrap();
    let path = guard.endpoint().to_owned();
    let client = std::thread::spawn(move || {
        let mut socket = UnixStream::connect(path).unwrap();
        let mut challenge = [0_u8; 36];
        socket.read_exact(&mut challenge).unwrap();
        socket.write_all(&u32::MAX.to_be_bytes()).unwrap();
    });
    assert!(matches!(
        guard.accept(Duration::from_secs(1)),
        Err(ControlError::FrameLimit)
    ));
    client.join().unwrap();
    let _silent_client = UnixStream::connect(guard.endpoint()).unwrap();
    let started = Instant::now();
    assert!(matches!(
        guard.accept(Duration::from_millis(75)),
        Err(ControlError::Timeout)
    ));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn commands_have_no_principal_or_argv_fields() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    for input in [
        r#"{"command":"status","run_id":"run","principal":"admin"}"#,
        r#"{"command":"run","argv":["rm","-rf"]}"#,
        r#"{"command":"capabilities","policy":"override"}"#,
        r#"{"command":"run_fixture","run_id":"run","scenario":"pass","argv":["exec"]}"#,
        r#"{"command":"run_fixture","run_id":"run","scenario":"user_program"}"#,
    ] {
        assert!(serde_json::from_str::<LocalCommand>(input).is_err());
    }
    assert!(request(
        &directory,
        &LocalCommand::Status {
            run_id: "\n".into()
        },
        Duration::from_secs(1)
    )
    .is_err());
}

#[test]
#[ignore = "subprocess helper invoked by controller_survives_abrupt_restart"]
fn controller_crash_helper() {
    let path = std::env::var_os("HARNESS_TEST_CONTROL_DIRECTORY").unwrap();
    let _guard = ControllerGuard::acquire(std::path::Path::new(&path)).unwrap();
    std::process::exit(71);
}

#[test]
#[ignore = "requires AF_UNIX runtime; run with --ignored"]
fn controller_survives_abrupt_restart() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "controller_crash_helper"])
        .env("HARNESS_TEST_CONTROL_DIRECTORY", &directory)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(71));
    assert!(directory.join("controller.sock").exists());
    let restarted = ControllerGuard::acquire(&directory).unwrap();
    assert!(restarted.endpoint().exists());
    drop(restarted);
    assert!(!directory.join("controller.sock").exists());
}

#[test]
#[ignore = "requires AF_UNIX runtime; run with --ignored"]
fn response_limit_is_enforced_before_writing_a_frame() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    let guard = ControllerGuard::acquire(&directory).unwrap();
    let path = directory.clone();
    let client = std::thread::spawn(move || {
        request(
            &path,
            &LocalCommand::Inventory {
                run_id: "run-1".into(),
            },
            Duration::from_secs(2),
        )
    });
    let session = guard.accept(Duration::from_secs(2)).unwrap().unwrap();
    assert!(matches!(
        session.respond(&"x".repeat(1_048_577)),
        Err(ControlError::FrameLimit)
    ));
    assert!(client.join().unwrap().is_err());
}

#[test]
fn unavailable_socket_capability_fails_closed_without_any_listener() {
    let capability = harness_adapters::native_control::capability();
    if capability.available {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("control");
    assert!(matches!(
        ControllerGuard::acquire(&directory),
        Err(ControlError::CapabilityUnavailable)
    ));
    assert!(!directory.join("controller.sock").exists());
    assert!(!capability.available);
}

#[test]
fn database_authentication_rejects_symlinks_hardlinks_and_readable_by_others() {
    use harness_adapters::native_control::{canonical_database_path, prepare_database_file};
    let temp = tempfile::tempdir().unwrap();
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let database = temp.path().join("state.sqlite3");
    let canonical = canonical_database_path(&database).unwrap();
    prepare_database_file(&canonical).unwrap();
    assert_eq!(
        fs::metadata(&database).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    let alias = temp.path().join("alias.sqlite3");
    symlink(&database, &alias).unwrap();
    assert!(canonical_database_path(&alias).is_err());
    fs::remove_file(&alias).unwrap();
    fs::hard_link(&database, &alias).unwrap();
    assert!(canonical_database_path(&database).is_err());
    fs::remove_file(&alias).unwrap();
    fs::set_permissions(&database, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(canonical_database_path(&database).is_err());
}

use super::{canonical, invalid};
use harness_application::native_process::{
    CapabilityReport, IsolationProfile, ProcessError, ProcessErrorKind, SpawnRequest,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) fn validate_environment(values: &BTreeMap<String, String>) -> Result<(), ProcessError> {
    const ALLOWED: &[&str] = &[
        "LANG",
        "LC_ALL",
        "TZ",
        "RUST_BACKTRACE",
        "CARGO_TARGET_DIR",
        "PYTHONHASHSEED",
    ];
    if values.len() > ALLOWED.len()
        || values.iter().any(|(key, value)| {
            !ALLOWED.contains(&key.as_str()) || value.len() > 4096 || value.contains('\0')
        })
    {
        return Err(invalid(
            ProcessErrorKind::InvalidRequest,
            "environment_not_allowlisted",
        ));
    }
    Ok(())
}

pub(crate) fn validate_mounts(request: &SpawnRequest) -> Result<(), ProcessError> {
    if request.workspace == Path::new("/")
        || request.read_only_paths.len() > 16
        || request.writable_paths.len() > 16
    {
        return Err(invalid(
            ProcessErrorKind::InvalidRequest,
            "invalid_mount_scope",
        ));
    }
    // No override may cover the workspace, another mount or an OS control
    // subtree. The trusted caller must additionally exclude its own DB/secrets.
    let mut paths: Vec<&Path> = vec![&request.workspace];
    for path in request
        .read_only_paths
        .iter()
        .chain(&request.writable_paths)
    {
        if canonical(path)? != *path
            || [
                "/", "/proc", "/sys", "/dev", "/etc", "/run", "/home", "/root", "/tmp",
            ]
            .iter()
            .any(|root| path == Path::new(root))
            || ["/proc", "/sys", "/dev", "/run"]
                .iter()
                .any(|root| path.starts_with(root))
            || paths
                .iter()
                .any(|other| path.starts_with(other) || other.starts_with(path))
        {
            return Err(invalid(
                ProcessErrorKind::InvalidRequest,
                "overlapping_or_control_mount",
            ));
        }
        paths.push(path);
    }
    for path in std::iter::once(&request.workspace).chain(&request.writable_paths) {
        if [
            "/usr", "/bin", "/lib", "/lib64", "/etc", "/proc", "/sys", "/dev", "/run",
        ]
        .iter()
        .any(|root| path.starts_with(root))
            || !path.is_dir()
        {
            return Err(invalid(
                ProcessErrorKind::InvalidRequest,
                "writable_mount_not_workspace",
            ));
        }
    }
    if let Some(target) = request.environment.get("CARGO_TARGET_DIR") {
        let target = Path::new(target);
        if !target.is_absolute()
            || !(request.workspace_writable && target.starts_with(&request.workspace)
                || request
                    .writable_paths
                    .iter()
                    .any(|root| target.starts_with(root)))
        {
            return Err(invalid(
                ProcessErrorKind::InvalidRequest,
                "build_output_outside_write_scope",
            ));
        }
    }
    Ok(())
}

pub(crate) fn unavailable(profile: IsolationProfile, code: &str) -> CapabilityReport {
    CapabilityReport {
        profile,
        available: false,
        os: std::env::consts::OS.into(),
        backend: if cfg!(target_os = "linux") {
            "bubblewrap"
        } else {
            "unimplemented"
        }
        .into(),
        detail_code: code.into(),
        protects_control_state: false,
        contains_descendants: false,
    }
}

pub(crate) fn capability(profile: IsolationProfile) -> CapabilityReport {
    if !cfg!(target_os = "linux") {
        return unavailable(profile, "os_supervisor_not_verified");
    }
    if profile == IsolationProfile::ControlledFixture {
        return CapabilityReport {
            profile,
            available: Path::new("/proc/self/stat").is_file()
                && Path::new("/proc/sys/kernel/random/boot_id").is_file()
                && Path::new("/proc/self/ns/pid").exists()
                && Path::new("/usr/bin/python3").is_file(),
            os: "linux".into(),
            backend: "linux-guarded-process-group-controlled-fixture".into(),
            detail_code: "trusted_fixture_only_no_security_isolation".into(),
            protects_control_state: false,
            contains_descendants: false,
        };
    }
    let Ok(mut command) = base_command() else {
        return unavailable(profile, "bubblewrap_not_installed");
    };
    command.args(["--", "/usr/bin/true"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let Ok(mut child) = command.spawn() else {
        return unavailable(profile, "bubblewrap_probe_spawn_failed");
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return CapabilityReport {
                    profile,
                    available: true,
                    os: "linux".into(),
                    backend: "bubblewrap-user-mount-pid-net-namespace".into(),
                    detail_code: "backend_probe_passed_requires_profile_conformance".into(),
                    protects_control_state: true,
                    contains_descendants: true,
                };
            }
            Ok(Some(_)) => return unavailable(profile, "bubblewrap_kernel_or_policy_denied"),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return unavailable(profile, "bubblewrap_probe_failed_or_timed_out");
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn command(
    request: &SpawnRequest,
    parent_start_ticks: u64,
) -> Result<Command, ProcessError> {
    let mut command = if request.isolation == IsolationProfile::Restricted {
        let mut command = base_command()?;
        command.arg(if request.workspace_writable {
            "--bind"
        } else {
            "--ro-bind"
        });
        command.arg(&request.workspace).arg(&request.workspace);
        for path in &request.read_only_paths {
            command.arg("--ro-bind").arg(path).arg(path);
        }
        for path in &request.writable_paths {
            command.arg("--bind").arg(path).arg(path);
        }
        command.arg("--chdir").arg(&request.cwd);
        for (key, value) in &request.environment {
            command.arg("--setenv").arg(key).arg(value);
        }
        command.arg("--").arg(&request.executable);
        command
    } else {
        // The embedded guardian survives controller death and retains its own
        // process-group identity until the worker and group have stopped. It
        // is a controlled-fixture mechanism, not security isolation.
        let python = canonical(Path::new("/usr/bin/python3"))?;
        let mut command = Command::new(python);
        command
            .arg("-I")
            .arg("-S")
            .arg("-c")
            .arg(include_str!("guardian.py"))
            .arg(std::process::id().to_string())
            .arg(parent_start_ticks.to_string())
            .arg(request.deadline_unix_ms.to_string())
            .arg(request.termination_grace_ms.to_string())
            .arg(&request.executable)
            .current_dir(&request.cwd);
        command
    };
    command.args(&request.args);
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8")
        .env("HOME", "/nonexistent")
        .envs(&request.environment);
    Ok(command)
}

fn base_command() -> Result<Command, ProcessError> {
    let bwrap: PathBuf = canonical(Path::new("/usr/bin/bwrap"))?;
    if !bwrap.is_file() {
        return Err(invalid(
            ProcessErrorKind::CapabilityUnavailable,
            "bubblewrap_not_installed",
        ));
    }
    let mut command = Command::new(bwrap);
    command.args([
        "--unshare-all",
        "--unshare-user",
        "--disable-userns",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--setenv",
        "PATH",
        "/usr/bin:/bin",
        "--setenv",
        "HOME",
        "/nonexistent",
        "--setenv",
        "LANG",
        "C.UTF-8",
        "--setenv",
        "LC_ALL",
        "C.UTF-8",
    ]);
    for root in ["/usr", "/bin", "/lib", "/lib64"] {
        if Path::new(root).exists() {
            command.args(["--ro-bind", root, root]);
        }
    }
    if Path::new("/etc/ld.so.cache").exists() {
        command.args(["--ro-bind", "/etc/ld.so.cache", "/etc/ld.so.cache"]);
    }
    command.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
    command.env_clear();
    Ok(command)
}

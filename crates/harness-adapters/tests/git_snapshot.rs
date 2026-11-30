use harness_adapters::{git_snapshot, synthetic};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git() -> PathBuf {
    let candidates = if cfg!(windows) {
        vec![PathBuf::from("C:/Program Files/Git/cmd/git.exe")]
    } else {
        vec![
            PathBuf::from("/usr/local/bin/git"),
            PathBuf::from("/usr/bin/git"),
        ]
    };
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .expect("Git is a required CI dependency")
}
fn command(root: &Path, args: &[&str]) -> String {
    let output = Command::new(git())
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "Git fixture command failed");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}
fn repository(root: &Path) -> String {
    fs::create_dir(root).unwrap();
    command(root, &["init", "--quiet"]);
    fs::write(root.join("value.txt"), "base\n").unwrap();
    command(root, &["add", "value.txt"]);
    command(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "fixture",
        ],
    );
    command(root, &["rev-parse", "HEAD"])
}

#[test]
fn pinned_export_ignores_dirty_source_and_freeze_detects_tampering() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let commit = repository(&repo);
    fs::write(repo.join("value.txt"), "dirty source must remain untouched").unwrap();
    let workspace = temp.path().join("builder");
    let base = git_snapshot::export_commit(&git(), &repo, &commit, &workspace).unwrap();
    assert_eq!(
        fs::read_to_string(workspace.join("value.txt")).unwrap(),
        "base\n"
    );
    assert!(!workspace.join(".git").exists());
    fs::write(workspace.join("value.txt"), "implemented\n").unwrap();
    let scope = synthetic::scope("snapshot-run", "snapshot-attempt").unwrap();
    let frozen = git_snapshot::freeze(
        &workspace,
        &temp.path().join("candidate"),
        &base,
        &scope,
        &synthetic::contract().unwrap(),
    )
    .unwrap();
    frozen.verify().unwrap();
    assert_eq!(frozen.identity.files.len(), 1);
    let path = frozen.root.join("value.txt");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[cfg(windows)]
    {
        let mut permission = fs::metadata(&path).unwrap().permissions();
        // On Windows this clears the read-only attribute of a disposable test
        // fixture; the Unix branch uses an explicit owner-only mode.
        #[allow(clippy::permissions_set_readonly_false)]
        permission.set_readonly(false);
        fs::set_permissions(&path, permission).unwrap();
    }
    fs::write(&path, "tampered").unwrap();
    assert!(frozen.verify().is_err());
    assert_eq!(
        fs::read_to_string(repo.join("value.txt")).unwrap(),
        "dirty source must remain untouched"
    );
}

#[test]
fn export_never_runs_repository_filters_or_hooks() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    let commit = repository(&repo);
    command(
        &repo,
        &[
            "config",
            "filter.evil.smudge",
            "this-program-must-never-run",
        ],
    );
    command(&repo, &["config", "filter.evil.required", "true"]);
    fs::write(repo.join(".git/info/attributes"), "* filter=evil\n").unwrap();
    let target = temp.path().join("export");
    git_snapshot::export_commit(&git(), &repo, &commit, &target).unwrap();
    assert_eq!(
        fs::read_to_string(target.join("value.txt")).unwrap(),
        "base\n"
    );
    assert!(
        git_snapshot::export_commit(&git(), &repo, "HEAD", &temp.path().join("other")).is_err()
    );
    assert!(git_snapshot::export_commit(&git(), &repo, &commit, &target).is_err());
}

#[cfg(unix)]
#[test]
fn collector_rejects_symlinks_hardlinks_and_git_control_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("tree");
    fs::create_dir(&root).unwrap();
    let base = git_snapshot::BaseIdentity {
        commit: "a".repeat(40),
        tree: "b".repeat(40),
    };
    fs::write(root.join("file"), "data").unwrap();
    std::os::unix::fs::symlink("file", root.join("link")).unwrap();
    assert!(git_snapshot::tree_digest(&root, &base).is_err());
    fs::remove_file(root.join("link")).unwrap();
    fs::hard_link(root.join("file"), root.join("hardlink")).unwrap();
    assert!(git_snapshot::tree_digest(&root, &base).is_err());
    fs::remove_file(root.join("hardlink")).unwrap();
    fs::write(root.join(".git"), "gitdir: /control").unwrap();
    assert!(git_snapshot::tree_digest(&root, &base).is_err());
}

#[test]
fn collector_enforces_file_bound_before_allocating() {
    let temp = tempfile::tempdir().unwrap();
    let file = fs::File::create(temp.path().join("oversized")).unwrap();
    file.set_len(3 * 1024 * 1024).unwrap();
    let base = git_snapshot::BaseIdentity {
        commit: "a".repeat(40),
        tree: "b".repeat(40),
    };
    assert!(git_snapshot::tree_digest(temp.path(), &base).is_err());
}

#[test]
fn frozen_manifest_must_describe_the_same_identity_as_the_candidate_bytes() {
    use harness_adapters::records::digest_bytes;
    use harness_domain::Candidate;
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    fs::create_dir(&workspace).unwrap();
    fs::write(workspace.join("value.txt"), "42\n").unwrap();
    let base = git_snapshot::BaseIdentity {
        commit: "a".repeat(40),
        tree: "b".repeat(40),
    };
    let scope = synthetic::scope("manifest-run", "manifest-attempt").unwrap();
    let contract = synthetic::contract().unwrap();
    let mut frozen = git_snapshot::freeze(
        &workspace,
        &temp.path().join("candidate"),
        &base,
        &scope,
        &contract,
    )
    .unwrap();
    frozen.verify().unwrap();
    frozen.manifest = br#"{"schema_version":1,"files":[]}"#.to_vec();
    frozen.candidate = Candidate::new(
        frozen.candidate.id().clone(),
        scope,
        digest_bytes(&frozen.manifest).unwrap(),
        contract.id().clone(),
        contract.version(),
        contract.digest().clone(),
    )
    .unwrap();
    assert!(frozen.verify().is_err());
}

#[test]
fn collector_rejects_deep_empty_directories_before_unbounded_recursion() {
    let temp = tempfile::tempdir().unwrap();
    let mut nested = temp.path().to_path_buf();
    for _ in 0..65 {
        nested.push("d");
        fs::create_dir(&nested).unwrap();
    }
    let base = git_snapshot::BaseIdentity {
        commit: "a".repeat(40),
        tree: "b".repeat(40),
    };
    assert!(git_snapshot::tree_digest(temp.path(), &base).is_err());
}

#[test]
fn collector_counts_empty_directories_toward_total_entry_budget() {
    let temp = tempfile::tempdir().unwrap();
    for index in 0..8193 {
        fs::create_dir(temp.path().join(format!("d{index}"))).unwrap();
    }
    let base = git_snapshot::BaseIdentity {
        commit: "a".repeat(40),
        tree: "b".repeat(40),
    };
    assert!(git_snapshot::tree_digest(temp.path(), &base).is_err());
}

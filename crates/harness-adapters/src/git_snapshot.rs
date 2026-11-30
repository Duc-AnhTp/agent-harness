//! Trusted byte collection from pinned Git objects and a stopped builder tree.
//! No checkout, hooks, filters, credential helper, replacement refs or lazy fetch.
use crate::bounded_command::capture;
use crate::records::{digest_bytes, invalid};
use harness_application::persistence::StoreError;
use harness_domain::{AcceptanceContract, Candidate, CandidateId, Digest, ExecutionScope};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_TREE: u64 = 32 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const MAX_ENTRIES: usize = 8192;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BaseIdentity {
    pub commit: String,
    pub tree: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FileRecord {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub executable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SnapshotManifest {
    pub schema_version: u32,
    pub collector: String,
    pub base: BaseIdentity,
    pub files: Vec<FileRecord>,
}

#[derive(Clone)]
pub struct FrozenSnapshot {
    pub root: PathBuf,
    pub candidate: Candidate,
    pub manifest: Vec<u8>,
    pub identity: SnapshotManifest,
}

/// Export raw object bytes to a new disposable tree. The source repository is
/// never modified or exposed to the builder through a .git control directory.
pub fn export_commit(
    git: &Path,
    repository: &Path,
    commit: &str,
    destination: &Path,
) -> Result<BaseIdentity, StoreError> {
    validate_oid(commit)?;
    let repository = fs::canonicalize(repository).map_err(invalid)?;
    if !git.is_absolute() || !git.is_file() {
        return Err(invalid("Git executable must be an absolute trusted file"));
    }
    let resolved = git_text(
        git,
        &repository,
        &["rev-parse", "--verify", &format!("{commit}^{{commit}}")],
    )?;
    if resolved != commit {
        return Err(invalid("pinned commit did not resolve exactly"));
    }
    let tree = git_text(
        git,
        &repository,
        &["rev-parse", "--verify", &format!("{commit}^{{tree}}")],
    )?;
    validate_oid(&tree)?;
    let listing = git_bytes(
        git,
        &repository,
        &["ls-tree", "-r", "-z", commit],
        MAX_TREE as usize,
    )?;
    let mut entries = Vec::new();
    let mut total = 0_u64;
    for entry in listing
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let entry = std::str::from_utf8(entry).map_err(invalid)?;
        let (metadata, path) = entry
            .split_once('\t')
            .ok_or_else(|| invalid("invalid Git tree entry"))?;
        validate_path(path)?;
        let fields: Vec<_> = metadata.split(' ').collect();
        if fields.len() != 3 || fields[1] != "blob" || !matches!(fields[0], "100644" | "100755") {
            return Err(invalid(
                "symlinks, submodules and special Git entries are refused",
            ));
        }
        validate_oid(fields[2])?;
        let size: u64 = git_text(git, &repository, &["cat-file", "-s", fields[2]])?
            .parse()
            .map_err(invalid)?;
        total = total
            .checked_add(size)
            .ok_or_else(|| invalid("tree size overflow"))?;
        if size > MAX_FILE || total > MAX_TREE || entries.len() >= MAX_FILES {
            return Err(invalid("Git tree exceeds collection limits"));
        }
        let bytes = git_bytes(
            git,
            &repository,
            &["cat-file", "blob", fields[2]],
            MAX_FILE as usize,
        )?;
        if bytes.len() as u64 != size {
            return Err(invalid("Git object size changed"));
        }
        entries.push((path.to_string(), bytes, fields[0] == "100755"));
    }
    fs::create_dir(destination).map_err(invalid)?;
    for (path, bytes, executable) in entries {
        write_new(destination, &path, &bytes, executable)?;
    }
    Ok(BaseIdentity {
        commit: commit.to_owned(),
        tree,
    })
}

pub fn tree_digest(root: &Path, base: &BaseIdentity) -> Result<Digest, StoreError> {
    digest_bytes(&serde_json::to_vec(&manifest(root, base)?).map_err(invalid)?)
}

pub fn freeze(
    workspace: &Path,
    destination: &Path,
    base: &BaseIdentity,
    scope: &ExecutionScope,
    contract: &AcceptanceContract,
) -> Result<FrozenSnapshot, StoreError> {
    let identity = manifest(workspace, base)?;
    fs::create_dir(destination).map_err(invalid)?;
    for entry in &identity.files {
        let bytes = read_regular(&workspace.join(&entry.path))?;
        if digest_bytes(&bytes)?.as_str() != entry.sha256 {
            return Err(invalid("builder tree changed during freeze"));
        }
        write_new(destination, &entry.path, &bytes, entry.executable)?;
    }
    if manifest(workspace, base)? != identity || manifest(destination, base)? != identity {
        return Err(invalid("tree changed during trusted collection"));
    }
    seal(destination)?;
    let bytes = serde_json::to_vec(&identity).map_err(invalid)?;
    let candidate = Candidate::new(
        CandidateId::new(format!("{}:native-candidate", scope.attempt_id())).map_err(invalid)?,
        scope.clone(),
        digest_bytes(&bytes)?,
        contract.id().clone(),
        contract.version(),
        contract.digest().clone(),
    )
    .map_err(invalid)?;
    Ok(FrozenSnapshot {
        root: fs::canonicalize(destination).map_err(invalid)?,
        candidate,
        manifest: bytes,
        identity,
    })
}

impl FrozenSnapshot {
    pub fn verify(&self) -> Result<(), StoreError> {
        let canonical_manifest = serde_json::to_vec(&self.identity).map_err(invalid)?;
        if self.manifest != canonical_manifest
            || manifest(&self.root, &self.identity.base)? != self.identity
            || digest_bytes(&canonical_manifest)? != *self.candidate.manifest_digest()
        {
            return Err(invalid("frozen candidate bytes or manifest changed"));
        }
        Ok(())
    }
}

fn manifest(root: &Path, base: &BaseIdentity) -> Result<SnapshotManifest, StoreError> {
    validate_oid(&base.commit)?;
    validate_oid(&base.tree)?;
    if fs::symlink_metadata(root)
        .map_err(invalid)?
        .file_type()
        .is_symlink()
    {
        return Err(invalid("tree root cannot be a symlink"));
    }
    let mut files = Vec::new();
    let mut total = 0_u64;
    let mut visited = 0;
    walk(root, root, &mut files, &mut total, &mut visited, 0)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(SnapshotManifest {
        schema_version: 1,
        collector: "git-raw-object-and-native-byte-collector-v1".into(),
        base: base.clone(),
        files,
    })
}

fn walk(
    root: &Path,
    dir: &Path,
    records: &mut Vec<FileRecord>,
    total: &mut u64,
    visited: &mut usize,
    depth: usize,
) -> Result<(), StoreError> {
    if depth > MAX_DEPTH {
        return Err(invalid("candidate exceeds directory depth limit"));
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(invalid)? {
        // Count files AND directories across the entire walk before buffering
        // another entry. Empty directories cannot bypass memory/work bounds.
        if *visited >= MAX_ENTRIES {
            return Err(invalid("candidate exceeds directory entry limit"));
        }
        *visited += 1;
        entries.push(entry.map_err(invalid)?);
    }
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .map_err(invalid)?
            .to_str()
            .ok_or_else(|| invalid("non-UTF8 candidate path"))?
            .replace(std::path::MAIN_SEPARATOR, "/");
        validate_path(&relative)?;
        let metadata = fs::symlink_metadata(&path).map_err(invalid)?;
        if metadata.file_type().is_symlink() {
            return Err(invalid("candidate symlink refused"));
        }
        if metadata.is_dir() {
            walk(root, &path, records, total, visited, depth + 1)?;
        } else if metadata.is_file() {
            let bytes = read_regular(&path)?;
            *total = total
                .checked_add(bytes.len() as u64)
                .ok_or_else(|| invalid("tree size overflow"))?;
            if *total > MAX_TREE || records.len() >= MAX_FILES {
                return Err(invalid("candidate exceeds collection limits"));
            }
            records.push(FileRecord {
                path: relative,
                sha256: digest_bytes(&bytes)?.to_string(),
                bytes: bytes.len() as u64,
                executable: executable(&metadata),
            });
        } else {
            return Err(invalid("candidate special file refused"));
        }
    }
    Ok(())
}

fn read_regular(path: &Path) -> Result<Vec<u8>, StoreError> {
    let metadata = fs::symlink_metadata(path).map_err(invalid)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE {
        return Err(invalid("regular bounded file required"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(invalid("candidate hardlinks refused"));
        }
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(invalid)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(invalid("file grew beyond collection limit"));
    }
    Ok(bytes)
}

fn write_new(root: &Path, relative: &str, bytes: &[u8], exec: bool) -> Result<(), StoreError> {
    validate_path(relative)?;
    let path = root.join(relative);
    let parent = path
        .parent()
        .ok_or_else(|| invalid("missing file parent"))?;
    fs::create_dir_all(parent).map_err(invalid)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(invalid)?;
    output.write_all(bytes).map_err(invalid)?;
    output.sync_all().map_err(invalid)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            path,
            fs::Permissions::from_mode(if exec { 0o700 } else { 0o600 }),
        )
        .map_err(invalid)?;
    }
    #[cfg(not(unix))]
    let _ = exec;
    Ok(())
}

fn seal(root: &Path) -> Result<(), StoreError> {
    for entry in fs::read_dir(root).map_err(invalid)? {
        let path = entry.map_err(invalid)?.path();
        if path.is_dir() {
            seal(&path)?;
        } else {
            let mut permissions = fs::metadata(&path).map_err(invalid)?.permissions();
            permissions.set_readonly(true);
            fs::set_permissions(&path, permissions).map_err(invalid)?;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root, fs::Permissions::from_mode(0o500)).map_err(invalid)?;
    }
    Ok(())
}

fn executable(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

fn validate_path(path: &str) -> Result<(), StoreError> {
    if path.is_empty()
        || path.len() > 1024
        || path.split('/').count() > MAX_DEPTH + 1
        || path.contains('\\')
        || path.contains(':')
        || path.chars().any(char::is_control)
        || Path::new(path)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || path.split('/').any(|part| {
            part.is_empty() || part.eq_ignore_ascii_case(".git") || part.ends_with([' ', '.'])
        })
    {
        return Err(invalid("unsafe candidate path"));
    }
    Ok(())
}

fn validate_oid(value: &str) -> Result<(), StoreError> {
    if !matches!(value.len(), 40 | 64)
        || !value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Err(invalid("full lowercase Git object ID required"));
    }
    Ok(())
}

fn git_command(git: &Path, repository: &Path) -> Command {
    let mut command = Command::new(git);
    command
        .env_clear()
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0");
    command
        .arg("--no-replace-objects")
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=",
            "-c",
            "credential.helper=",
        ])
        .arg("-C")
        .arg(repository);
    command
}

fn git_bytes(
    git: &Path,
    repository: &Path,
    args: &[&str],
    limit: usize,
) -> Result<Vec<u8>, StoreError> {
    let mut command = git_command(git, repository);
    command.args(args);
    let output = capture(command, limit)?;
    if !output.status.success() {
        return Err(invalid("read-only Git object command failed"));
    }
    Ok(output.stdout)
}

fn git_text(git: &Path, repository: &Path, args: &[&str]) -> Result<String, StoreError> {
    String::from_utf8(git_bytes(git, repository, args, 1024)?)
        .map(|text| text.trim().to_owned())
        .map_err(invalid)
}

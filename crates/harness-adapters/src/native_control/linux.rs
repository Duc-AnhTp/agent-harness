use super::{ControlCapability, ControlError, LocalCommand};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::fs::{openat, Mode, OFlags, CWD};
use rustix::net::{connect, socket_with, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use sha2::{Digest as _, Sha256};
use std::fs::{self, File, TryLockError};
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const REQUEST_LIMIT: usize = 4096;
const RESPONSE_LIMIT: usize = 1_048_576;
const MARKER: &[u8] = b"rust-agent-harness-native-control-v1\n";

pub fn capability() -> ControlCapability {
    let result = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
        None,
    );
    let (available, code) = match result {
        Ok(_) => (true, "unix_socket_available_conformance_required"),
        Err(error) if error == rustix::io::Errno::PERM || error == rustix::io::Errno::ACCESS => {
            (false, "unix_socket_kernel_or_policy_denied")
        }
        Err(_) => (false, "unix_socket_unavailable"),
    };
    ControlCapability {
        available,
        backend: "linux-unix-socket-hmac-sha256",
        code,
    }
}

/// Resolve the parent without following a database symlink. The fixed filename
/// derives the controller lock path, preventing path aliases from minting a
/// second controller for the same local file.
pub fn canonical_database_path(path: &Path) -> Result<PathBuf, ControlError> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|_| ControlError::Io)?
            .join(path)
    };
    let name = absolute.file_name().ok_or(ControlError::UnsafePath)?;
    let parent = fs::canonicalize(absolute.parent().ok_or(ControlError::UnsafePath)?)
        .map_err(|_| ControlError::UnsafePath)?;
    let metadata = fs::metadata(&parent).map_err(|_| ControlError::Io)?;
    if metadata.uid() != rustix::process::geteuid().as_raw() || metadata.mode() & 0o022 != 0 {
        return Err(ControlError::Permissions);
    }
    let result = parent.join(name);
    match fs::symlink_metadata(&result) {
        Ok(metadata)
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || metadata.nlink() != 1
                || !private_metadata(&metadata, 0o600) =>
        {
            return Err(ControlError::Permissions)
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(ControlError::Io),
    }
    Ok(result)
}

/// Called only after acquiring the controller lock. SQLite receives an owned
/// private regular file; no principal is inferred from the stored policy.
pub fn prepare_database_file(path: &Path) -> Result<(), ControlError> {
    let checked = canonical_database_path(path)?;
    if checked != path {
        return Err(ControlError::UnsafePath);
    }
    let parent = path.parent().ok_or(ControlError::UnsafePath)?;
    let directory = openat(
        CWD,
        parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| ControlError::UnsafePath)?;
    let directory = File::from(directory);
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or(ControlError::UnsafePath)?;
    let _ = private_file(&directory, name)?;
    Ok(())
}

pub struct ControllerGuard {
    _directory: File,
    _lock: File,
    listener: UnixListener,
    endpoint: PathBuf,
    endpoint_identity: (u64, u64),
    secret: [u8; 32],
}

impl ControllerGuard {
    pub fn acquire(path: &Path) -> Result<Self, ControlError> {
        if !path.is_absolute() {
            return Err(ControlError::UnsafePath);
        }
        match fs::symlink_metadata(path) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::DirBuilder::new()
                    .mode(0o700)
                    .create(path)
                    .map_err(|_| ControlError::Io)?;
            }
            Err(_) => return Err(ControlError::Io),
        }
        let directory = private_directory(path)?;
        let (lock, _) = private_file(&directory, "controller.lock")?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(ControlError::AlreadyRunning),
            Err(TryLockError::Error(_)) => return Err(ControlError::Io),
        }
        let endpoint = path.join("controller.sock");
        // Refuse path collisions before minting our ownership marker.
        let marker_exists = path
            .join("controller.version")
            .try_exists()
            .map_err(|_| ControlError::Io)?;
        if !marker_exists && fs::symlink_metadata(&endpoint).is_ok() {
            return Err(ControlError::UnsafePath);
        }
        let (mut marker, created) = private_file(&directory, "controller.version")?;
        if created {
            marker
                .write_all(MARKER)
                .and_then(|()| marker.sync_all())
                .map_err(|_| ControlError::Io)?;
        } else {
            let mut bytes = Vec::new();
            marker
                .take(128)
                .read_to_end(&mut bytes)
                .map_err(|_| ControlError::Io)?;
            if bytes != MARKER {
                return Err(ControlError::UnsafePath);
            }
        }
        let (mut token, created) = private_file(&directory, "controller.token")?;
        let mut secret = [0_u8; 32];
        if created {
            random(&mut secret)?;
            token
                .write_all(&secret)
                .and_then(|()| token.sync_all())
                .map_err(|_| ControlError::Io)?;
        } else {
            if token.metadata().map_err(|_| ControlError::Io)?.len() != 32 {
                return Err(ControlError::Authentication);
            }
            token
                .read_exact(&mut secret)
                .map_err(|_| ControlError::Io)?;
        }
        if let Ok(metadata) = fs::symlink_metadata(&endpoint) {
            if !metadata.file_type().is_socket() || !private_metadata(&metadata, 0o600) {
                return Err(ControlError::UnsafePath);
            }
            fs::remove_file(&endpoint).map_err(|_| ControlError::Io)?;
        }
        let listener = UnixListener::bind(&endpoint).map_err(|error| {
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                ControlError::CapabilityUnavailable
            } else {
                ControlError::Io
            }
        })?;
        fs::set_permissions(&endpoint, fs::Permissions::from_mode(0o600))
            .map_err(|_| ControlError::Io)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| ControlError::Io)?;
        let metadata = fs::symlink_metadata(&endpoint).map_err(|_| ControlError::Io)?;
        Ok(Self {
            _directory: directory,
            _lock: lock,
            listener,
            endpoint,
            endpoint_identity: (metadata.dev(), metadata.ino()),
            secret,
        })
    }

    pub fn endpoint(&self) -> &Path {
        &self.endpoint
    }

    /// Authentication and each frame share one absolute deadline. The owning
    /// root then handles the typed read-only command outside filesystem locks.
    pub fn accept(
        &self,
        timeout: Duration,
    ) -> Result<Option<AuthenticatedLocalSession>, ControlError> {
        let deadline = deadline(timeout)?;
        let stream = loop {
            match self.listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    match ready(&self.listener, PollFlags::IN, deadline) {
                        Err(ControlError::Timeout) => return Ok(None),
                        other => other?,
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(ControlError::Io),
            }
        };
        stream.set_nonblocking(true).map_err(|_| ControlError::Io)?;
        peer_owner(&stream)?;
        let mut nonce = [0_u8; 32];
        random(&mut nonce)?;
        let mut stream = stream;
        write_frame(&mut stream, &nonce, deadline)?;
        let frame = read_frame(&mut stream, REQUEST_LIMIT + 32, deadline)?;
        if frame.len() < 32 {
            return Err(ControlError::Authentication);
        }
        let (tag, payload) = frame.split_at(32);
        let expected = authenticate(&self.secret, b"request", &nonce, payload);
        if !constant_time_eq(tag, &expected) {
            return Err(ControlError::Authentication);
        }
        let command: LocalCommand =
            serde_json::from_slice(payload).map_err(|_| ControlError::InvalidCommand)?;
        command.validate()?;
        Ok(Some(AuthenticatedLocalSession {
            stream,
            command,
            secret: self.secret,
            nonce,
            deadline,
        }))
    }
}

impl Drop for ControllerGuard {
    fn drop(&mut self) {
        if let Ok(metadata) = fs::symlink_metadata(&self.endpoint) {
            if metadata.file_type().is_socket()
                && (metadata.dev(), metadata.ino()) == self.endpoint_identity
            {
                let _ = fs::remove_file(&self.endpoint);
            }
        }
    }
}

pub struct AuthenticatedLocalSession {
    stream: UnixStream,
    command: LocalCommand,
    secret: [u8; 32],
    nonce: [u8; 32],
    deadline: Instant,
}
impl AuthenticatedLocalSession {
    pub fn command(&self) -> Option<&LocalCommand> {
        Some(&self.command)
    }
    pub fn respond(mut self, response: &str) -> Result<(), ControlError> {
        if response.len() > RESPONSE_LIMIT {
            return Err(ControlError::FrameLimit);
        }
        let mut frame =
            authenticate(&self.secret, b"response", &self.nonce, response.as_bytes()).to_vec();
        frame.extend_from_slice(response.as_bytes());
        write_frame(&mut self.stream, &frame, self.deadline)
    }
}

pub fn request(
    path: &Path,
    command: &LocalCommand,
    timeout: Duration,
) -> Result<String, ControlError> {
    command.validate()?;
    let deadline = deadline(timeout)?;
    let directory = private_directory(path)?;
    let token_fd = openat(
        &directory,
        "controller.token",
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| ControlError::Io)?;
    let mut token = File::from(token_fd);
    let metadata = token.metadata().map_err(|_| ControlError::Io)?;
    if !metadata.is_file()
        || !private_metadata(&metadata, 0o600)
        || metadata.nlink() != 1
        || metadata.len() != 32
    {
        return Err(ControlError::Permissions);
    }
    let mut secret = [0_u8; 32];
    token
        .read_exact(&mut secret)
        .map_err(|_| ControlError::Io)?;
    let endpoint = path.join("controller.sock");
    let metadata = fs::symlink_metadata(&endpoint).map_err(|_| ControlError::Io)?;
    if !metadata.file_type().is_socket() || !private_metadata(&metadata, 0o600) {
        return Err(ControlError::Permissions);
    }
    let address = SocketAddrUnix::new(&endpoint).map_err(|_| ControlError::UnsafePath)?;
    let fd = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
        None,
    )
    .map_err(|_| ControlError::Io)?;
    match connect(&fd, &address) {
        Ok(()) => {}
        Err(error) if error == rustix::io::Errno::INPROGRESS => {
            ready(&fd, PollFlags::OUT, deadline)?;
            rustix::net::sockopt::socket_error(&fd)
                .map_err(|_| ControlError::Io)?
                .map_err(|_| ControlError::Io)?;
        }
        // A full local backlog is refused immediately, never a blocking connect.
        Err(error) if error == rustix::io::Errno::AGAIN => return Err(ControlError::Timeout),
        Err(_) => return Err(ControlError::Io),
    }
    let mut stream = UnixStream::from(fd);
    peer_owner(&stream)?;
    let nonce = read_frame(&mut stream, 32, deadline)?;
    let nonce: [u8; 32] = nonce.try_into().map_err(|_| ControlError::Authentication)?;
    let payload = serde_json::to_vec(command).map_err(|_| ControlError::InvalidCommand)?;
    if payload.len() > REQUEST_LIMIT {
        return Err(ControlError::FrameLimit);
    }
    let mut frame = authenticate(&secret, b"request", &nonce, &payload).to_vec();
    frame.extend_from_slice(&payload);
    write_frame(&mut stream, &frame, deadline)?;
    let response = read_frame(&mut stream, RESPONSE_LIMIT + 32, deadline)?;
    if response.len() < 32 {
        return Err(ControlError::Authentication);
    }
    let (tag, text) = response.split_at(32);
    if !constant_time_eq(tag, &authenticate(&secret, b"response", &nonce, text)) {
        return Err(ControlError::Authentication);
    }
    String::from_utf8(text.to_vec()).map_err(|_| ControlError::InvalidCommand)
}

fn private_directory(path: &Path) -> Result<File, ControlError> {
    if !path.is_absolute() || fs::canonicalize(path).map_err(|_| ControlError::UnsafePath)? != path
    {
        return Err(ControlError::UnsafePath);
    }
    let fd = openat(
        CWD,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| ControlError::UnsafePath)?;
    let directory = File::from(fd);
    let metadata = directory.metadata().map_err(|_| ControlError::Io)?;
    if !metadata.is_dir() || !private_metadata(&metadata, 0o700) {
        return Err(ControlError::Permissions);
    }
    Ok(directory)
}

fn private_file(directory: &File, name: &str) -> Result<(File, bool), ControlError> {
    let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let (fd, created) = match openat(
        directory,
        name,
        flags | OFlags::CREATE | OFlags::EXCL,
        Mode::RUSR | Mode::WUSR,
    ) {
        Ok(fd) => (fd, true),
        Err(error) if error == rustix::io::Errno::EXIST => (
            openat(directory, name, flags, Mode::empty()).map_err(|_| ControlError::UnsafePath)?,
            false,
        ),
        Err(_) => return Err(ControlError::Io),
    };
    let file = File::from(fd);
    let metadata = file.metadata().map_err(|_| ControlError::Io)?;
    if !metadata.is_file() || !private_metadata(&metadata, 0o600) || metadata.nlink() != 1 {
        return Err(ControlError::Permissions);
    }
    Ok((file, created))
}

fn private_metadata(metadata: &fs::Metadata, mode: u32) -> bool {
    metadata.uid() == rustix::process::geteuid().as_raw() && metadata.mode() & 0o7777 == mode
}
fn peer_owner(stream: &UnixStream) -> Result<(), ControlError> {
    let peer =
        rustix::net::sockopt::socket_peercred(stream).map_err(|_| ControlError::Authentication)?;
    if peer.uid != rustix::process::geteuid() {
        return Err(ControlError::Authentication);
    }
    Ok(())
}
fn random(bytes: &mut [u8]) -> Result<(), ControlError> {
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(bytes))
        .map_err(|_| ControlError::Io)
}
fn deadline(timeout: Duration) -> Result<Instant, ControlError> {
    if timeout.is_zero() || timeout > Duration::from_secs(30) {
        return Err(ControlError::Timeout);
    }
    Ok(Instant::now() + timeout)
}
fn ready(fd: &impl AsFd, flag: PollFlags, deadline: Instant) -> Result<(), ControlError> {
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(ControlError::Timeout)?;
        let timeout = Timespec::try_from(remaining).map_err(|_| ControlError::Timeout)?;
        let mut fds = [PollFd::new(fd, flag)];
        match poll(&mut fds, Some(&timeout)) {
            Ok(0) => return Err(ControlError::Timeout),
            Ok(_) if fds[0].revents().intersects(flag | PollFlags::HUP) => return Ok(()),
            Ok(_) => return Err(ControlError::Io),
            Err(error) if error == rustix::io::Errno::INTR => continue,
            Err(_) => return Err(ControlError::Io),
        }
    }
}
fn read_exact(
    stream: &mut UnixStream,
    mut buffer: &mut [u8],
    deadline: Instant,
) -> Result<(), ControlError> {
    while !buffer.is_empty() {
        if Instant::now() >= deadline {
            return Err(ControlError::Timeout);
        }
        match stream.read(buffer) {
            Ok(0) => return Err(ControlError::Io),
            Ok(count) => buffer = &mut buffer[count..],
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                ready(stream, PollFlags::IN, deadline)?
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ControlError::Io),
        }
    }
    Ok(())
}
fn write_all(
    stream: &mut UnixStream,
    mut bytes: &[u8],
    deadline: Instant,
) -> Result<(), ControlError> {
    while !bytes.is_empty() {
        if Instant::now() >= deadline {
            return Err(ControlError::Timeout);
        }
        match stream.write(bytes) {
            Ok(0) => return Err(ControlError::Io),
            Ok(count) => bytes = &bytes[count..],
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                ready(stream, PollFlags::OUT, deadline)?
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ControlError::Io),
        }
    }
    Ok(())
}
fn read_frame(
    stream: &mut UnixStream,
    limit: usize,
    deadline: Instant,
) -> Result<Vec<u8>, ControlError> {
    let mut prefix = [0_u8; 4];
    read_exact(stream, &mut prefix, deadline)?;
    let len = u32::from_be_bytes(prefix) as usize;
    if len > limit {
        return Err(ControlError::FrameLimit);
    }
    let mut bytes = vec![0; len];
    read_exact(stream, &mut bytes, deadline)?;
    Ok(bytes)
}
fn write_frame(
    stream: &mut UnixStream,
    bytes: &[u8],
    deadline: Instant,
) -> Result<(), ControlError> {
    let len = u32::try_from(bytes.len()).map_err(|_| ControlError::FrameLimit)?;
    write_all(stream, &len.to_be_bytes(), deadline)?;
    write_all(stream, bytes, deadline)
}

fn authenticate(secret: &[u8; 32], label: &[u8], nonce: &[u8; 32], payload: &[u8]) -> [u8; 32] {
    let mut input = b"harness-local-control-v1\0".to_vec();
    input.extend_from_slice(label);
    input.extend_from_slice(nonce);
    input.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    input.extend_from_slice(payload);
    hmac(secret, &input)
}
fn hmac(key: &[u8], bytes: &[u8]) -> [u8; 32] {
    let mut padded = [0_u8; 64];
    if key.len() > 64 {
        padded[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        padded[..key.len()].copy_from_slice(key);
    }
    let mut inner = [0x36_u8; 64];
    let mut outer = [0x5c_u8; 64];
    for index in 0..64 {
        inner[index] ^= padded[index];
        outer[index] ^= padded[index];
    }
    let mut hash = Sha256::new();
    hash.update(inner);
    hash.update(bytes);
    let inner_hash = hash.finalize();
    let mut hash = Sha256::new();
    hash.update(outer);
    hash.update(inner_hash);
    hash.finalize().into()
}
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hmac_sha256_rfc4231_vectors_and_nonce_domain_separation() {
        let hex = |bytes: [u8; 32]| {
            bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            hex(hmac(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex(hmac(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        let key = [42; 32];
        let nonce = [1; 32];
        let tag = authenticate(&key, b"request", &nonce, b"status");
        assert!(!constant_time_eq(
            &tag,
            &authenticate(&key, b"response", &nonce, b"status")
        ));
        assert!(!constant_time_eq(
            &tag,
            &authenticate(&key, b"request", &[2; 32], b"status")
        ));
    }
    #[test]
    fn owned_lock_excludes_other_handles_and_releases_after_drop() {
        let temp = tempfile::tempdir().unwrap();
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let directory = private_directory(temp.path()).unwrap();
        let (first, _) = private_file(&directory, "controller.lock").unwrap();
        first.try_lock().unwrap();
        let (second, _) = private_file(&directory, "controller.lock").unwrap();
        assert!(matches!(second.try_lock(), Err(TryLockError::WouldBlock)));
        drop(first);
        // Parallel tests may fork while the first descriptor is open. CLOEXEC
        // releases that inherited descriptor at exec, not at fork; the lock
        // correctly remains held until then. Do not require immediate release.
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match second.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                result => panic!("lock not released after all owned handles closed: {result:?}"),
            }
        }
    }
}

use crate::{
    core::Result,
    launch::{self, Request},
};
use std::{
    fs,
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{FileTypeExt, MetadataExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// macOS limits `sockaddr_un.sun_path` to 104 bytes, including the terminator.
const MAX_SOCKET_PATH: usize = 100;
const PRIVATE_TMP_ROOT: &str = "/tmp";

fn socket_path(directory: &Path) -> Result<PathBuf> {
    let key = launch::session_key(directory)?;
    let uid = unsafe { libc::geteuid() };
    let temporary = std::env::temp_dir();
    let candidate = temporary.join(format!("rstpd.{uid}.{key}.sock"));
    if candidate.as_os_str().as_bytes().len() <= MAX_SOCKET_PATH
        && let Some(parent) = candidate.parent()
        && let Ok(metadata) = fs::metadata(parent)
        && metadata.is_dir()
        && metadata.uid() == uid
        && metadata.mode() & 0o022 == 0
    {
        return Ok(candidate);
    }
    let private = Path::new(PRIVATE_TMP_ROOT).join(format!("rstpd-{uid}"));
    match fs::symlink_metadata(&private) {
        Ok(metadata) => {
            if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
                return Err(format!(
                    "{} must be a private directory owned by the current user.",
                    private.display()
                ));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = fs::DirBuilder::new();
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
            match builder.create(&private) {
                Ok(()) => {
                    fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).map_err(
                        |error| format!("Could not make {} private: {error}", private.display()),
                    )?;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(format!("Could not create {}: {error}", private.display()));
                }
            }
        }
        Err(error) => {
            return Err(format!("Could not inspect {}: {error}", private.display()));
        }
    }
    let path = private.join(format!("{key}.sock"));
    if path.as_os_str().as_bytes().len() > MAX_SOCKET_PATH {
        return Err("The file launch socket path is too long.".into());
    }
    Ok(path)
}

fn check_peer(stream: &UnixStream) -> Result<()> {
    let mut euid: libc::uid_t = 0;
    let mut egid: libc::gid_t = 0;
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut euid, &mut egid) } != 0 {
        return Err(format!(
            "Could not verify the file launch peer: {}",
            std::io::Error::last_os_error()
        ));
    }
    if euid != unsafe { libc::geteuid() } {
        return Err("File launches must come from the same user.".into());
    }
    Ok(())
}

struct Pending {
    stream: UnixStream,
    bytes: Vec<u8>,
    deadline: Instant,
}

impl Pending {
    fn read_request(&mut self) -> Result<Option<Request>> {
        if Instant::now() >= self.deadline {
            return Err("Timed out receiving a file launch request.".into());
        }
        loop {
            let total = if self.bytes.len() < 4 {
                4
            } else {
                let length = u32::from_le_bytes(self.bytes[..4].try_into().unwrap()) as usize;
                if length > launch::MAX_REQUEST_BYTES {
                    return Err("The file launch request exceeds 64 KiB.".into());
                }
                length + 4
            };
            if self.bytes.len() == total && total != 4 {
                return Request::decode(&self.bytes[4..]).map(Some);
            }
            if self.bytes.len() == 4 && total == 4 {
                return Err("The file launch request is empty.".into());
            }
            let mut buffer = [0; 4096];
            let remaining = (total - self.bytes.len()).min(buffer.len());
            match self.stream.read(&mut buffer[..remaining]) {
                Ok(0) => {
                    return Err("The file launch sender disconnected before completion.".into());
                }
                Ok(count) => self.bytes.extend_from_slice(&buffer[..count]),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(format!("Could not receive the file launch: {error}")),
            }
        }
    }
}

pub struct Server {
    listener: UnixListener,
    pending: Vec<Pending>,
    path: PathBuf,
    identity: (u64, u64),
}

impl Server {
    pub fn new(directory: &Path) -> Result<Self> {
        let path = socket_path(directory)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if !metadata.file_type().is_socket() || metadata.uid() != unsafe { libc::geteuid() }
                {
                    return Err(format!(
                        "{} exists and is not a socket owned by the current user.",
                        path.display()
                    ));
                }
                fs::remove_file(&path).map_err(|error| {
                    format!(
                        "Could not replace the stale file launch socket {}: {error}",
                        path.display()
                    )
                })?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("Could not inspect {}: {error}", path.display()));
            }
        }
        let listener = UnixListener::bind(&path)
            .map_err(|error| format!("Could not register file launch forwarding: {error}"))?;
        if let Err(error) = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(&path);
            return Err(format!("Could not protect the file launch socket: {error}"));
        }
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                let _ = fs::remove_file(&path);
                return Err(format!("Could not inspect {}: {error}", path.display()));
            }
        };
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            listener,
            pending: Vec::new(),
            path,
            identity: (metadata.dev(), metadata.ino()),
        })
    }

    pub fn poll(&mut self) -> Vec<Result<Request>> {
        let mut results = Vec::new();
        for _ in self.pending.len()..launch::MAX_PENDING_REQUESTS {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Err(error) = check_peer(&stream).and_then(|()| {
                        stream
                            .set_nonblocking(true)
                            .map_err(|error| error.to_string())
                    }) {
                        results.push(Err(error));
                    } else {
                        self.pending.push(Pending {
                            stream,
                            bytes: Vec::new(),
                            deadline: Instant::now() + Duration::from_secs(5),
                        });
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => {
                    results.push(Err(format!("Could not accept the file launch: {error}")));
                    break;
                }
            }
        }
        let mut index = 0;
        while index < self.pending.len() {
            let result = self.pending[index].read_request();
            if matches!(result, Ok(None)) {
                index += 1;
                continue;
            }
            let mut pending = self.pending.remove(index);
            let accepted = u8::from(result.is_ok());
            match pending.stream.write_all(&[accepted]) {
                Ok(()) => {
                    if let Ok(Some(request)) = result {
                        results.push(Ok(request));
                    } else if let Err(error) = result {
                        results.push(Err(error));
                    }
                }
                Err(error) => results.push(Err(format!(
                    "Could not acknowledge the file launch: {error}"
                ))),
            }
        }
        results
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(metadata) = fs::symlink_metadata(&self.path)
            && metadata.file_type().is_socket()
            && (metadata.dev(), metadata.ino()) == self.identity
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub fn forward(directory: &Path, request: &Request) -> Result<()> {
    let path = socket_path(directory)?;
    let bytes = request.encode()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut stream = loop {
        match UnixStream::connect(&path) {
            Ok(stream) => break stream,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => {
                return Err(format!(
                    "The session is in use, but its editor is not ready for file launches: {error}. Close an older version first, or retry after startup finishes."
                ));
            }
        }
    };
    check_peer(&stream)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .and_then(|()| stream.set_write_timeout(Some(Duration::from_secs(5))))
        .and_then(|()| stream.write_all(&(bytes.len() as u32).to_le_bytes()))
        .and_then(|()| stream.write_all(&bytes))
        .map_err(|error| format!("Could not forward the file launch: {error}"))?;
    let mut accepted = [0];
    stream.read_exact(&mut accepted).map_err(|error| {
        format!("The running editor did not acknowledge the file launch: {error}")
    })?;
    if accepted != [1] {
        return Err("The running editor rejected the file launch.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_directory(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "rstpd-socket-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn partial_requests_do_not_block_and_complete_only_after_the_full_frame() {
        let (mut sender, receiver) = UnixStream::pair().unwrap();
        receiver.set_nonblocking(true).unwrap();
        check_peer(&receiver).unwrap();
        let request = Request::new(vec!["unicode-\u{65e5}.txt".into()], vec![], vec![]).unwrap();
        let bytes = request.encode().unwrap();
        let mut pending = Pending {
            stream: receiver,
            bytes: vec![],
            deadline: Instant::now() + Duration::from_secs(5),
        };
        sender
            .write_all(&(bytes.len() as u32).to_le_bytes()[..2])
            .unwrap();
        assert!(pending.read_request().unwrap().is_none());
        sender
            .write_all(&(bytes.len() as u32).to_le_bytes()[2..])
            .unwrap();
        sender.write_all(&bytes[..5]).unwrap();
        assert!(pending.read_request().unwrap().is_none());
        sender.write_all(&bytes[5..]).unwrap();
        assert_eq!(pending.read_request().unwrap(), Some(request));
    }

    #[test]
    fn oversized_and_expired_requests_are_rejected_without_blocking() {
        let (mut sender, receiver) = UnixStream::pair().unwrap();
        receiver.set_nonblocking(true).unwrap();
        let mut pending = Pending {
            stream: receiver,
            bytes: vec![],
            deadline: Instant::now() + Duration::from_secs(5),
        };
        sender
            .write_all(&((launch::MAX_REQUEST_BYTES + 1) as u32).to_le_bytes())
            .unwrap();
        assert!(pending.read_request().is_err());
        pending.deadline = Instant::now();
        assert!(pending.read_request().is_err());
    }

    #[test]
    fn socket_path_stays_under_macos_sun_path_limit_for_deep_session_directories() {
        let root = temporary_directory("deep");
        let mut directory = root.clone();
        while directory.as_os_str().as_bytes().len() < 200 {
            directory = directory.join("a-fairly-long-workspace-directory-name");
        }
        fs::create_dir_all(&directory).unwrap();
        let path = socket_path(&directory).unwrap();
        assert!(
            path.as_os_str().as_bytes().len() <= MAX_SOCKET_PATH,
            "{}",
            path.display()
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn server_replaces_stale_socket_and_cleans_up_on_drop() {
        let directory = temporary_directory("stale");
        let path = socket_path(&directory).unwrap();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let _ = fs::remove_file(&path);
        let stale = UnixListener::bind(&path).unwrap();
        drop(stale);
        let server = Server::new(&directory).unwrap();
        assert!(path.exists());
        drop(server);
        assert!(!path.exists());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn server_refuses_to_remove_regular_file_at_socket_path() {
        let directory = temporary_directory("regular");
        let path = socket_path(&directory).unwrap();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let _ = fs::remove_file(&path);
        fs::write(&path, b"not a socket").unwrap();
        assert!(Server::new(&directory).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"not a socket");
        fs::remove_file(&path).unwrap();
        fs::remove_dir_all(&directory).unwrap();
    }
}

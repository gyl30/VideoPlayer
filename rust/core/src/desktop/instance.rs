#[cfg(unix)]
use std::os::unix::{
    fs::DirBuilderExt,
    net::{UnixListener, UnixStream},
};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    net::Shutdown,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

const LIMIT: usize = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

struct Incoming {
    stream: UnixStream,
    bytes: Vec<u8>,
    started: Instant,
}

pub(super) struct Instance {
    listener: UnixListener,
    incoming: Option<Incoming>,
    endpoint: PathBuf,
    _lock: File,
}

#[cfg(unix)]
fn connect(endpoint: &Path) -> std::io::Result<UnixStream> {
    use socket2::{Domain, SockAddr, Socket, Type};
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    socket.connect_timeout(&SockAddr::unix(endpoint)?, Duration::from_millis(500))?;
    Ok(std::os::fd::OwnedFd::from(socket).into())
}

#[cfg(windows)]
fn connect(endpoint: &Path) -> std::io::Result<UnixStream> {
    UnixStream::connect(endpoint)
}

pub(crate) struct Reply(UnixStream);
impl Reply {
    pub(crate) fn finish(mut self, accepted: bool) {
        let _ = self.0.write_all(&[u8::from(accepted)]);
    }
}

fn forward(endpoint: &Path, paths: &[PathBuf]) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(paths)?;
    anyhow::ensure!(bytes.len() <= LIMIT, "启动参数过长");
    let start = Instant::now();
    let mut stream = loop {
        match connect(endpoint) {
            Ok(stream) => break stream,
            Err(_) if start.elapsed() < Duration::from_millis(500) => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error.into()),
        }
    };
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.write_all(&bytes)?;
    stream.shutdown(Shutdown::Write)?;
    let mut reply = [0];
    stream.read_exact(&mut reply)?;
    anyhow::ensure!(reply == [1], "实例未接受文件请求");
    Ok(())
}

impl Instance {
    pub(super) fn acquire(dir: &Path, paths: &[PathBuf]) -> anyhow::Result<Self> {
        let mut folder = fs::DirBuilder::new();
        #[cfg(unix)]
        folder.mode(0o700);
        folder.recursive(true).create(dir)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))?;
        let endpoint = dir.join("open.sock");
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                forward(&endpoint, paths)?;
                std::process::exit(0)
            }
            Err(e) => return Err(e.into()),
        }
        if endpoint.exists() {
            fs::remove_file(&endpoint)?
        }
        let listener = UnixListener::bind(&endpoint)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            incoming: None,
            endpoint,
            _lock: lock,
        })
    }

    pub(super) fn poll(&mut self) -> Option<(Vec<PathBuf>, Reply)> {
        let mut client = match self.incoming.take() {
            Some(client) => client,
            None => {
                let (stream, _) = self.listener.accept().ok()?;
                stream.set_nonblocking(true).ok()?;
                Incoming {
                    stream,
                    bytes: Vec::new(),
                    started: Instant::now(),
                }
            }
        };
        if client.started.elapsed() >= TIMEOUT {
            return None;
        }
        let mut buf = [0; 16384];
        for _ in 0..64 {
            match client.stream.read(&mut buf) {
                Ok(0) => {
                    let paths: Vec<PathBuf> = serde_json::from_slice(&client.bytes).ok()?;
                    if paths.iter().any(|p| !p.is_absolute()) {
                        return None;
                    }
                    return Some((paths, Reply(client.stream)));
                }
                Ok(n) if client.bytes.len() + n <= LIMIT => {
                    client.bytes.extend_from_slice(&buf[..n])
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                _ => return None,
            }
        }
        self.incoming = Some(client);
        None
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.endpoint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_large_request_is_acknowledged_after_validation() {
        let dir = tempfile::tempdir().unwrap();
        let mut server = Instance::acquire(dir.path(), &[]).unwrap();
        let endpoint = server.endpoint.clone();
        let paths = vec![dir.path().join("电影.webm"); 4096];
        let mut client = UnixStream::connect(&endpoint).unwrap();
        client.write_all(b"[").unwrap();
        assert!(server.poll().is_none());
        client.write_all(br#""relative"]"#).unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        assert!(server.poll().is_none());
        assert_eq!(client.read(&mut [0]).unwrap(), 0);

        let expected = paths.clone();
        let sender = std::thread::spawn(move || forward(&endpoint, &paths).unwrap());
        let start = Instant::now();
        loop {
            if let Some((received, reply)) = server.poll() {
                assert_eq!(received, expected);
                reply.finish(true);
                break;
            }
            assert!(start.elapsed() < TIMEOUT);
            std::thread::sleep(Duration::from_millis(1));
        }
        sender.join().unwrap();
    }
}

//! Starts the Python sidecar and talks JSON-RPC to it over stdio.
//!
//! - Runtime-agnostic: replies arrive on `flume` channels, so callers can block
//!   ([`Pending::wait`]) or `.await` ([`Pending::wait_async`]) from any executor, the UI's included.
//! - Everything the sidecar prints to stderr goes to an optional log file and comes back as
//!   [`Event::Log`], so the app can show a debug console.
//! - The sidecar dies with the app: on Windows it runs in a Job Object that kills the whole
//!   process tree when the app exits or crashes; elsewhere it exits when its stdin closes.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::marker::PhantomData;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize as _;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use vopre_protocol::{
    CANCEL_METHOD, Empty, Localized, ModelsMissing, Notification, Request, Shutdown, error_code,
};

#[cfg(windows)]
mod job;

/// How to start the sidecar. `vopre-env` builds this from the data folder.
#[derive(Debug, Clone)]
pub struct SidecarCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    /// Inherited variables to drop (e.g. a PYTHONHOME from the user's shell).
    pub env_remove: Vec<OsString>,
    pub current_dir: Option<PathBuf>,
    /// Append the sidecar's stderr here.
    pub log_file: Option<PathBuf>,
}

/// Something the sidecar did that nobody asked for.
#[derive(Debug, Clone)]
pub enum Event {
    Notification(Notification),
    /// One line the sidecar wrote to stderr (logs, warnings, tracebacks).
    Log(String),
    /// The process is gone; every pending request has failed with [`Error::Exited`].
    Exited {
        code: Option<i32>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not start the sidecar ({program}): {source}")]
    Spawn { program: PathBuf, source: io::Error },
    #[error("sidecar I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("the sidecar exited")]
    Exited,
    #[error("timed out waiting for the sidecar")]
    Timeout,
    #[error("cancelled")]
    Cancelled { data: Option<Value> },
    #[error("busy: another job is running")]
    Busy,
    #[error("{message} (code {code})")]
    Rpc {
        code: i64,
        message: String,
        data: Option<Value>,
    },
    #[error("unexpected reply from the sidecar: {0}")]
    Decode(#[from] serde_json::Error),
}

impl Error {
    /// What went wrong as a user should read it. `Display` adds the error code, for the log.
    pub fn user_text(&self) -> String {
        match self {
            Self::Rpc { message, .. } => message.clone(),
            err => err.to_string(),
        }
    }

    /// The Python traceback, when the sidecar sent one.
    pub fn traceback(&self) -> Option<&str> {
        match self {
            Self::Rpc {
                data: Some(data), ..
            } => data.get("traceback").and_then(Value::as_str),
            _ => None,
        }
    }

    /// The message in every language, for the failures the sidecar explains to the user.
    pub fn messages(&self) -> Option<Localized> {
        match self {
            Self::Rpc {
                data: Some(data), ..
            } => Localized::deserialize(data.get("messages")?).ok(),
            _ => None,
        }
    }

    /// The model ids `job.run` found missing, for a [`error_code::MODELS_MISSING`] error.
    pub fn models_missing(&self) -> Option<Vec<String>> {
        match self {
            Self::Rpc {
                code: error_code::MODELS_MISSING,
                data,
                ..
            } => Some(
                data.clone()
                    .and_then(|d| serde_json::from_value::<ModelsMissing>(d).ok())
                    .map(|m| m.missing)
                    .unwrap_or_default(),
            ),
            _ => None,
        }
    }
}

/// Identifies a request, e.g. to cancel it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequestId(pub u64);

type Reply = Result<Value, Error>;

struct Shared {
    pending: Mutex<HashMap<u64, flume::Sender<Reply>>>,
    alive: AtomicBool,
}

/// A thread that panicked while it held the lock leaves nothing half done here.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn fail_all(&self) {
        self.alive.store(false, Ordering::SeqCst);
        for (_, tx) in lock(&self.pending).drain() {
            let _ = tx.send(Err(Error::Exited));
        }
    }
}

pub struct Sidecar {
    child: Arc<Mutex<Child>>,
    stdin: Mutex<ChildStdin>,
    next_id: AtomicU64,
    shared: Arc<Shared>,
    pid: u32,
    #[cfg(windows)]
    _job: job::Job,
}

impl Sidecar {
    /// Start the process. Events (notifications, log lines, exit) arrive on the returned receiver.
    pub fn spawn(cmd: SidecarCommand) -> Result<(Self, flume::Receiver<Event>), Error> {
        let mut command = Command::new(&cmd.program);
        for key in &cmd.env_remove {
            command.env_remove(key);
        }
        command
            .args(&cmd.args)
            .envs(cmd.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = &cmd.current_dir {
            command.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        #[cfg(windows)]
        let job = job::Job::kill_on_close()?;
        let mut child = command.spawn().map_err(|source| Error::Spawn {
            program: cmd.program.clone(),
            source,
        })?;
        #[cfg(windows)]
        if let Err(err) = job.assign(&child) {
            let _ = child.kill();
            return Err(err.into());
        }

        let pid = child.id();
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let log = match &cmd.log_file {
            Some(path) => Some(open_log(path)?),
            None => None,
        };

        let shared = Arc::new(Shared {
            pending: Mutex::new(HashMap::new()),
            alive: AtomicBool::new(true),
        });
        let child = Arc::new(Mutex::new(child));
        let (events_tx, events_rx) = flume::unbounded();

        {
            let events = events_tx.clone();
            thread::Builder::new()
                .name("sidecar-stderr".into())
                .spawn(move || read_stderr(stderr, log, events))?;
        }
        {
            let shared = shared.clone();
            let child = child.clone();
            thread::Builder::new()
                .name("sidecar-stdout".into())
                .spawn(move || read_stdout(stdout, &shared, &child, events_tx))?;
        }

        Ok((
            Self {
                child,
                stdin: Mutex::new(stdin),
                next_id: AtomicU64::new(1),
                shared,
                pid,
                #[cfg(windows)]
                _job: job,
            },
            events_rx,
        ))
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn is_alive(&self) -> bool {
        self.shared.alive.load(Ordering::SeqCst)
    }

    /// Send a request; the reply arrives through the returned [`Pending`].
    pub fn request<R: Request>(&self, params: &R::Params) -> Result<Pending<R::Result>, Error> {
        if !self.is_alive() {
            return Err(Error::Exited);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = flume::bounded(1);
        lock(&self.shared.pending).insert(id, tx);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": R::METHOD, "params": params});
        if let Err(err) = self.write(&message) {
            lock(&self.shared.pending).remove(&id);
            return Err(err);
        }
        Ok(Pending {
            id: RequestId(id),
            rx,
            _result: PhantomData,
        })
    }

    /// Send a request and block until it answers.
    pub fn call<R: Request>(&self, params: &R::Params) -> Result<R::Result, Error> {
        self.request::<R>(params)?.wait()
    }

    /// Ask a running request to stop. It ends with [`Error::Cancelled`] after its current step.
    pub fn cancel(&self, id: RequestId) -> Result<(), Error> {
        self.write(&json!({"jsonrpc": "2.0", "method": CANCEL_METHOD, "params": {"id": id.0}}))
    }

    /// Ask the sidecar to exit; kill it if it hasn't after `timeout`.
    pub fn shutdown(&self, timeout: Duration) {
        if let Ok(pending) = self.request::<Shutdown>(&Empty {}) {
            let _ = pending.wait_timeout(timeout);
        }
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if matches!(lock(&self.child).try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        self.kill();
    }

    /// Stop the process now (and, on Windows, everything it started). Cached steps survive.
    pub fn kill(&self) {
        let _ = lock(&self.child).kill();
    }

    fn write(&self, message: &Value) -> Result<(), Error> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        let mut stdin = lock(&self.stdin);
        stdin.write_all(&line)?;
        stdin.flush()?;
        Ok(())
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        // Closing stdin makes a healthy sidecar exit on its own; kill covers a stuck one.
        self.kill();
    }
}

/// A request in flight.
pub struct Pending<T> {
    id: RequestId,
    rx: flume::Receiver<Reply>,
    _result: PhantomData<fn() -> T>,
}

impl<T: DeserializeOwned> Pending<T> {
    pub fn id(&self) -> RequestId {
        self.id
    }

    pub fn wait(self) -> Result<T, Error> {
        decode(self.rx.recv().unwrap_or(Err(Error::Exited)))
    }

    pub fn wait_timeout(self, timeout: Duration) -> Result<T, Error> {
        match self.rx.recv_timeout(timeout) {
            Ok(reply) => decode(reply),
            Err(flume::RecvTimeoutError::Timeout) => Err(Error::Timeout),
            Err(flume::RecvTimeoutError::Disconnected) => Err(Error::Exited),
        }
    }

    pub async fn wait_async(self) -> Result<T, Error> {
        decode(self.rx.recv_async().await.unwrap_or(Err(Error::Exited)))
    }
}

fn decode<T: DeserializeOwned>(reply: Reply) -> Result<T, Error> {
    Ok(serde_json::from_value(reply?)?)
}

fn open_log(path: &PathBuf) -> io::Result<File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

fn read_stdout(
    stdout: impl io::Read,
    shared: &Shared,
    child: &Mutex<Child>,
    events: flume::Sender<Event>,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
            let _ = events.send(Event::Log(format!(
                "[client] not a protocol message: {}",
                line.trim()
            )));
            continue;
        };
        if let Some(id) = message.get("id").and_then(Value::as_u64) {
            let reply = reply_from(&message);
            if let Some(tx) = lock(&shared.pending).remove(&id) {
                let _ = tx.send(reply);
            }
        } else if let Some(method) = message.get("method").and_then(Value::as_str) {
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            let _ = events.send(Event::Notification(Notification::parse(method, params)));
        }
    }
    shared.fail_all();
    let code = wait_for_exit(child, Duration::from_secs(2));
    let _ = events.send(Event::Exited { code });
}

fn reply_from(message: &Value) -> Reply {
    let Some(error) = message.get("error") else {
        return Ok(message.get("result").cloned().unwrap_or(Value::Null));
    };
    let code = error
        .get("code")
        .and_then(Value::as_i64)
        .unwrap_or(error_code::INTERNAL_ERROR);
    let data = error.get("data").cloned();
    Err(match code {
        error_code::BUSY => Error::Busy,
        error_code::REQUEST_CANCELLED => Error::Cancelled { data },
        _ => Error::Rpc {
            code,
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error")
                .to_owned(),
            data,
        },
    })
}

fn wait_for_exit(child: &Mutex<Child>, timeout: Duration) -> Option<i32> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(Some(status)) = lock(child).try_wait() {
            return status.code();
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// tqdm and friends redraw with `\r`; the log file keeps everything, events get the last redraw.
fn read_stderr(stderr: impl io::Read, mut log: Option<File>, events: flume::Sender<Event>) {
    let mut reader = BufReader::new(stderr);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if let Some(file) = log.as_mut() {
            let _ = file.write_all(&buf);
        }
        let text = String::from_utf8_lossy(&buf);
        let last = text.trim_end().rsplit('\r').next().unwrap_or("").trim_end();
        if !last.is_empty() {
            let _ = events.send(Event::Log(last.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_missing_error_is_recognised() {
        let reply = reply_from(&json!({"jsonrpc": "2.0", "id": 1, "error": {
            "code": error_code::MODELS_MISSING, "message": "models missing",
            "data": {"missing": ["game:medium", "beat_this"]}}}));
        let err = reply.unwrap_err();
        assert_eq!(
            err.models_missing(),
            Some(vec!["game:medium".to_owned(), "beat_this".to_owned()])
        );
        let other = reply_from(&json!({"id": 2, "error": {"code": -32603, "message": "x"}}));
        assert_eq!(other.unwrap_err().models_missing(), None);
    }
}

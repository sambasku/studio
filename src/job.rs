//! Running one command: its output line by line, and a stop that also reaches its worker processes.
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::io::{self, BufReader, Read, Write as _};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

#[derive(Clone, Debug, PartialEq)]
pub struct Cmd {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(&'static str, &'static str)>,
}

pub enum Event {
    Line(String),
    /// the process ended; true = exit code 0
    End(bool),
}

/// The running program and everything it started. Dropping it stops them all, so closing the app leaves no render
/// behind.
pub struct Running {
    group: Group,
    ended: Arc<AtomicBool>,
    input: Option<ChildStdin>,
}

impl Running {
    /// Send one line to a program started with `talk`.
    pub fn say(&mut self, line: &str) -> io::Result<()> {
        let pipe = self.input.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        writeln!(pipe, "{line}")?;
        pipe.flush()
    }

    pub fn stop(&self) {
        if !self.ended.load(Ordering::SeqCst) {
            self.group.stop();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start(cmd: &Cmd) -> io::Result<(Running, UnboundedReceiver<Event>)> {
    spawn(cmd, Stdio::null())
}

/// Like `start`, for a program that also listens while it runs.
pub fn talk(cmd: &Cmd) -> io::Result<(Running, UnboundedReceiver<Event>)> {
    spawn(cmd, Stdio::piped())
}

fn spawn(cmd: &Cmd, input: Stdio) -> io::Result<(Running, UnboundedReceiver<Event>)> {
    let mut command = crate::system::program(&cmd.program);
    command
        .args(&cmd.args)
        .current_dir(&cmd.cwd)
        .env("PYTHONUNBUFFERED", "1")
        // the engine reads and writes UTF-8 without saying so, which is not the default on Windows
        .env("PYTHONUTF8", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(cmd.env.iter().copied())
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    let group = Group::new(&child);
    let (tx, rx) = unbounded();
    let out = forward(child.stdout.take().unwrap(), tx.clone());
    let err = forward(child.stderr.take().unwrap(), tx.clone());
    let ended = Arc::new(AtomicBool::new(false));
    let running = Running { group, ended: ended.clone(), input: child.stdin.take() };
    thread::spawn(move || {
        let _ = (out.join(), err.join());
        let ok = child.wait().is_ok_and(|s| s.success());
        ended.store(true, Ordering::SeqCst);
        let _ = tx.unbounded_send(Event::End(ok));
    });
    Ok((running, rx))
}

/// The process group a program was started in.
#[cfg(unix)]
struct Group(i32);

#[cfg(unix)]
impl Group {
    fn new(child: &Child) -> Self {
        Self(child.id() as i32)
    }

    fn stop(&self) {
        // SAFETY: plain system call; the group was created by us in `spawn` and has not been reaped yet
        unsafe { libc::killpg(self.0, libc::SIGTERM) };
    }
}

/// A job object: Windows ends everything in it together, also when this app itself is ended.
#[cfg(windows)]
struct Group(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Group {
    fn new(child: &Child) -> Self {
        use std::os::windows::io::AsRawHandle as _;
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: plain system calls with a structure of the size given, and the handle of a child we still own
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of_val(&limits) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size);
            AssignProcessToJobObject(job, child.as_raw_handle());
            Self(job)
        }
    }

    fn stop(&self) {
        // SAFETY: our own job object, open until this is dropped
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1) };
    }
}

#[cfg(windows)]
impl Drop for Group {
    fn drop(&mut self) {
        // SAFETY: as in `stop`
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// Split on newlines and on the carriage returns progress bars use.
fn forward(pipe: impl Read + Send + 'static, tx: UnboundedSender<Event>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut line = Vec::new();
        let send = |line: &mut Vec<u8>| {
            let text = String::from_utf8_lossy(line).trim_end().to_string();
            line.clear();
            if !text.is_empty() {
                let _ = tx.unbounded_send(Event::Line(text));
            }
        };
        for byte in BufReader::new(pipe).bytes().map_while(Result::ok) {
            match byte {
                b'\n' | b'\r' => send(&mut line),
                b => line.push(b),
            }
        }
        send(&mut line);
    })
}

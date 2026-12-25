//! Running one engine command: its output line by line, and a stop that also reaches its worker processes.
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::io::{self, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

#[derive(Clone, Debug, PartialEq)]
pub struct Cmd {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

pub enum Event {
    Line(String),
    /// the process ended; true = exit code 0
    End(bool),
}

/// The running process group. Dropping it stops the group, so closing the app leaves no render behind.
pub struct Running {
    group: i32,
    ended: Arc<AtomicBool>,
}

impl Running {
    pub fn stop(&self) {
        if !self.ended.load(Ordering::SeqCst) {
            // SAFETY: plain system call; the group was created by us in `start` and has not been reaped yet
            unsafe { libc::killpg(self.group, libc::SIGTERM) };
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start(cmd: &Cmd) -> io::Result<(Running, UnboundedReceiver<Event>)> {
    let mut child = Command::new(&cmd.program)
        .args(&cmd.args)
        .current_dir(&cmd.cwd)
        .env("PATH", crate::media::tool_path())
        .env("PYTHONUNBUFFERED", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let (tx, rx) = unbounded();
    let out = forward(child.stdout.take().unwrap(), tx.clone());
    let err = forward(child.stderr.take().unwrap(), tx.clone());
    let ended = Arc::new(AtomicBool::new(false));
    let running = Running { group: child.id() as i32, ended: ended.clone() };
    thread::spawn(move || {
        let _ = (out.join(), err.join());
        let ok = child.wait().is_ok_and(|s| s.success());
        ended.store(true, Ordering::SeqCst);
        let _ = tx.unbounded_send(Event::End(ok));
    });
    Ok((running, rx))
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

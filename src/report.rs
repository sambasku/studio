//! What went wrong, written down so a person can report it and we can look into it: a log file, the trace of a crash,
//! and a mail to MAIL. Nothing leaves the computer by itself, and private things are taken out before they are written.
use crate::system;
use regex::{Captures, Regex};
use std::backtrace::Backtrace;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

/// Where reports go.
pub const MAIL: &str = "mail@sambasku.com";
/// The commit this was built from; build.rs fills it in.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (", env!("STUDIO_COMMIT"), ")");

const LOG: &str = "studio.log";
const OLD_LOG: &str = "studio.1.log";
/// The log starts over at this size; the one before it is kept.
const FULL: u64 = 1_000_000;
/// How much of the log goes into a report.
const LINES: usize = 300;
/// The longest mail address with its text that Windows opens, and what mail programs elsewhere take.
const LONGEST: usize = if system::WINDOWS { 2000 } else { 6000 };

struct State {
    dir: PathBuf,
    log: Mutex<Writer>,
    /// how the run before this one ended, when it was not closed
    before: Option<String>,
    crash: File,
}

struct Writer {
    file: File,
    size: u64,
    /// the last line without its time, and how often it came again
    last: String,
    again: usize,
}

static STATE: OnceLock<State> = OnceLock::new();
/// The window is open, so there is somewhere to show a problem.
static OPEN: AtomicBool = AtomicBool::new(false);
/// What the app is doing now: episode, page, step.
static NOW: Mutex<BTreeMap<&'static str, String>> = Mutex::new(BTreeMap::new());
static PROBLEM: Mutex<Option<Problem>> = Mutex::new(None);

/// Something that failed, with everything around it.
#[derive(Clone, Debug)]
pub struct Problem {
    time: String,
    what: String,
    context: Vec<(&'static str, String)>,
    /// the end of a program's output, e.g. a Python traceback
    trace: String,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // a thread that panicked while it wrote a line is no reason to lose the next ones
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn clock() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

// -------------------------------------------------------------------- the log

/// Begin to write in `dir`, and keep the trace of whatever ends this run.
pub fn start(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let file = OpenOptions::new().create(true).append(true).open(dir.join(LOG))?;
    let size = file.metadata()?.len();
    let crash = dir.join("crash.txt");
    let before = fs::read_to_string(&crash).ok().map(|t| clean(t.trim())).filter(|t| !t.is_empty());
    let writer = Writer { file, size, last: String::new(), again: 0 };
    let state = State { dir: dir.into(), log: Mutex::new(writer), before, crash: File::create(&crash)? };
    if STATE.set(state).is_err() {
        return Ok(());
    }
    let level = std::env::var("SAMBASKU_LOG").ok().and_then(|l| l.parse().ok()).unwrap_or(log::LevelFilter::Info);
    let _ = log::set_logger(&Logger).map(|()| log::set_max_level(level));
    catch_panics();
    catch_signals();
    log::info!("---- {} {VERSION} on {}", system::NAME, system::describe());
    if let Some(b) = before_this() {
        log::warn!("the run before this one stopped: {}", b.lines().next().unwrap_or_default());
    }
    Ok(())
}

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, about: &log::Metadata) -> bool {
        let ours = about.target().starts_with("studio") || about.target().starts_with("sambasku_studio");
        ours || about.level() <= log::Level::Warn || log::max_level() > log::LevelFilter::Info
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            write(&format!("{:<5} {}  {}", r.level(), r.target(), clean(&r.args().to_string())));
        }
    }

    fn flush(&self) {}
}

fn write(line: &str) {
    let Some(s) = STATE.get() else { return };
    let mut w = lock(&s.log);
    // some errors come back with every picture drawn
    if w.last == line {
        w.again += 1;
        return;
    }
    let again = std::mem::take(&mut w.again);
    let mut text = String::new();
    if again > 0 {
        let _ = writeln!(text, "{}  (the same {again} times more)", clock());
    }
    let _ = writeln!(text, "{}  {line}", clock());
    w.last = line.into();
    if w.size > FULL {
        let (now, old) = (s.dir.join(LOG), s.dir.join(OLD_LOG));
        let _ = fs::copy(&now, old);
        let _ = w.file.set_len(0);
        let _ = w.file.rewind();
        w.size = 0;
    }
    if w.file.write_all(text.as_bytes()).is_ok() {
        w.size += text.len() as u64;
    }
}

/// The folder with the log files.
pub fn folder() -> Option<&'static Path> {
    STATE.get().map(|s| s.dir.as_path())
}

/// How the run before this one ended, when it was not closed.
pub fn before_this() -> Option<&'static str> {
    STATE.get()?.before.as_deref()
}

// -------------------------------------------------------------------- crashes

/// The window is there; from now on problems are shown in it.
pub fn window_open() {
    OPEN.store(true, SeqCst);
}

/// The app cannot go on, and has no window to say so.
pub fn give_up(why: &str) {
    log::error!("{why}");
    let where_to = folder().map(|f| f.join(LOG).to_string_lossy().into_owned()).unwrap_or_default();
    let holes = [("why", why), ("log", &where_to), ("mail", MAIL)];
    system::alert(&crate::text::fill("report.no_window", &holes));
}

fn write_crash(text: &str) {
    if let Some(s) = STATE.get() {
        let _ = (&s.crash).write_all(clean(text).as_bytes());
    }
}

fn catch_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let what = info.payload_as_str().unwrap_or("no message");
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed").to_string();
        let context = NOW.try_lock().map(|n| n.iter().map(|(k, v)| format!("{k}: {v}\n")).collect::<String>()).unwrap_or_default();
        let trace = shorten(&Backtrace::force_capture().to_string());
        let text = format!("panic in thread {name} at {place}: {what}\ntime: {}\n{context}\n{trace}\n", clock());
        log::error!("{text}");
        if name == "main" {
            write_crash(&text);
            if !OPEN.load(SeqCst) {
                give_up(what);
            }
        } else {
            // the app goes on, so this is one of its problems
            *lock(&PROBLEM) = Some(Problem { time: clock(), what: format!("{what} ({place})"), context: snapshot(), trace });
        }
        usual(info);
    }));
}

/// The frames that say something: without the machinery of the panic itself.
fn shorten(trace: &str) -> String {
    let lines: Vec<&str> = trace.lines().collect();
    let from = lines.iter().rposition(|l| l.contains("rust_begin_unwind") || l.contains("core::panicking::panic_fmt"));
    lines[from.map_or(0, |n| n + 1)..].iter().take(120).copied().collect::<Vec<_>>().join("\n")
}

#[cfg(unix)]
fn catch_signals() {
    /// Only calls that are allowed after memory was damaged: no locks, no new memory.
    extern "C" fn caught(signal: libc::c_int) {
        use std::os::fd::AsRawFd as _;
        // SAFETY: plain system calls on a file that stays open; afterwards the usual handling ends the app
        unsafe {
            if let Some(s) = STATE.get() {
                let fd = s.crash.as_raw_fd();
                let name: &[u8] = match signal {
                    libc::SIGSEGV => b"stopped by the system: SIGSEGV, memory that is not there\n",
                    libc::SIGBUS => b"stopped by the system: SIGBUS, memory that is not there\n",
                    libc::SIGILL => b"stopped by the system: SIGILL, an impossible instruction\n",
                    _ => b"stopped by the system: SIGABRT, it gave up\n",
                };
                libc::write(fd, name.as_ptr().cast(), name.len());
                let mut frames = [std::ptr::null_mut(); 64];
                let n = libc::backtrace(frames.as_mut_ptr(), frames.len() as libc::c_int);
                libc::backtrace_symbols_fd(frames.as_ptr(), n, fd);
            }
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
    // SAFETY: the handler above keeps to what a handler may do; the first `backtrace` loads what it needs, here and now
    unsafe {
        libc::backtrace([std::ptr::null_mut(); 1].as_mut_ptr(), 1);
        for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGABRT] {
            let mut act: libc::sigaction = std::mem::zeroed();
            act.sa_sigaction = caught as extern "C" fn(libc::c_int) as libc::sighandler_t;
            act.sa_flags = libc::SA_ONSTACK;
            libc::sigaction(signal, &act, std::ptr::null_mut());
        }
    }
}

#[cfg(windows)]
fn catch_signals() {
    use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
    unsafe extern "system" fn caught(about: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows hands over a record that lives during this call
        let (code, at) = unsafe {
            let record = &*(*about).ExceptionRecord;
            (record.ExceptionCode, record.ExceptionAddress)
        };
        write_crash(&format!("stopped by the system: exception {code:#x} at {at:p}\n{}\n", Backtrace::force_capture()));
        // let Windows go on as usual
        0
    }
    // SAFETY: a function that lives as long as the program
    unsafe { SetUnhandledExceptionFilter(Some(caught)) };
}

// -------------------------------------------------------------------- problems

/// Remember what the app is doing, for the moment something goes wrong. An empty value forgets it.
pub fn now(key: &'static str, value: impl Into<String>) {
    let value = value.into();
    let mut all = lock(&NOW);
    if value.is_empty() {
        all.remove(key);
    } else {
        all.insert(key, value);
    }
}

fn snapshot() -> Vec<(&'static str, String)> {
    lock(&NOW).iter().map(|(k, v)| (*k, v.clone())).collect()
}

/// Something failed. `trace` is what the failing program said last.
pub fn problem(what: &str, trace: &str) {
    if trace.is_empty() {
        log::warn!("{what}");
    } else {
        log::warn!("{what}\n{trace}");
    }
    let p = Problem { time: clock(), what: clean(what), context: snapshot(), trace: clean(trace) };
    *lock(&PROBLEM) = Some(p);
}

/// Everything we need to look into a problem. `facts` are the ones only the window knows.
pub fn full(facts: &[(&str, String)]) -> String {
    let mut out = format!("{} {VERSION}\nsystem: {}\ntime: {}\n", system::NAME, system::describe(), clock());
    for (name, value) in facts {
        let _ = writeln!(out, "{name}: {}", clean(value));
    }
    if let Some(p) = &*lock(&PROBLEM) {
        let _ = write!(out, "\n== Error\n{}  {}\n{}", p.time, p.what, p.around());
        if !p.trace.is_empty() {
            let _ = write!(out, "\ntrace:\n{}\n", p.trace);
        }
    }
    if let Some(b) = before_this() {
        let _ = write!(out, "\n== The run before this one stopped\n{b}\n");
    }
    if let Some(dir) = folder() {
        let lines = |name| fs::read_to_string(dir.join(name)).unwrap_or_default();
        let all = lines(OLD_LOG) + &lines(LOG);
        let all: Vec<&str> = all.lines().collect();
        let last = all[all.len().saturating_sub(LINES)..].join("\n");
        let _ = write!(out, "\n== Log\n{last}\n");
    }
    out
}

impl Problem {
    fn around(&self) -> String {
        self.context.iter().fold(String::new(), |all, (k, v)| all + k + ": " + &clean(v) + "\n")
    }
}

/// The same, short enough for the address that opens a mail: the error, what was going on, and the end of the trace.
/// `asks` is what the person reads first.
pub fn mail(asks: &str) -> String {
    let problem = lock(&PROBLEM).clone();
    let (what, around, trace) = match (&problem, before_this()) {
        (Some(p), _) => (p.what.clone(), p.around(), p.trace.clone()),
        (None, Some(b)) => {
            let (what, rest) = b.split_once('\n').unwrap_or((b, ""));
            (what.to_string(), String::new(), rest.to_string())
        }
        (None, None) => (String::new(), String::new(), String::new()),
    };
    let first: String = what.chars().take(90).collect();
    let subject = format!("{} {}: {first}", system::NAME, env!("CARGO_PKG_VERSION"));
    let head = format!("mailto:{MAIL}?subject={}&body=", encode(subject.trim_end_matches([':', ' '])));
    let body = |trace: &[&str]| {
        let mut text = format!("{asks}\n\n\n--\n");
        for part in [&what, &around, &trace.join("\n")] {
            if !part.is_empty() {
                let _ = writeln!(text, "{}", part.trim_end());
            }
        }
        let _ = write!(text, "{} {VERSION}\n{}\n", system::NAME, system::describe());
        encode(&text)
    };
    let lines: Vec<&str> = trace.lines().collect();
    // a Python traceback ends with what matters, the trace of a crash begins with it
    let end_matters = problem.is_some();
    let part = |n: usize| if end_matters { &lines[lines.len() - n..] } else { &lines[..n] };
    let fits = (0..=lines.len()).map(|n| body(part(n))).take_while(|b| head.len() + b.len() <= LONGEST).last();
    head + &fits.unwrap_or_else(|| encode(asks))
}

/// Write the whole report next to the log, to send along or to look at.
pub fn save(text: &str) -> std::io::Result<PathBuf> {
    let dir = folder().ok_or(std::io::ErrorKind::NotFound)?;
    let to = dir.join(chrono::Local::now().format("report-%Y-%m-%d-%H%M%S.txt").to_string());
    fs::write(&to, text)?;
    Ok(to)
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.replace("\r\n", "\n").replace('\n', "\r\n").bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            b => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// Take out what nobody else needs to see: the name of the person in paths, addresses, passwords and keys.
pub fn clean(text: &str) -> String {
    static HOME: LazyLock<Option<Regex>> = LazyLock::new(|| {
        let home = system::home().to_string_lossy().into_owned();
        // the same folder as Windows, a web address and a quoted text write it
        let forms = [home.clone(), home.replace('\\', "\\\\"), home.replace('\\', "/")].map(|h| regex::escape(&h));
        let case = if system::WINDOWS { "(?i)" } else { "" };
        (home.len() > 1).then(|| Regex::new(&format!("{case}({})", forms.join("|"))).unwrap())
    });
    static OTHERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)([/\\](?:users|home)[/\\]+)[^/\\\s"':]+"#).unwrap());
    static LOGIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"://[^/\s@]+@").unwrap());
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+").unwrap());
    static KEYS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(?:sk[-_][\w-]{8,}|gh[a-z]_\w{10,}|github_pat_\w{10,}|eyJ[\w-]{10,}\.[\w.-]+)").unwrap()
    });
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)((?:api[-_]?key|token|password|passwd|secret|authorization|bearer)["']?\s*[=:]\s*["']?(?:bearer\s+)?)[^\s"',;}]+"#).unwrap()
    });
    let text = match &*HOME {
        Some(home) => home.replace_all(text, "~").into_owned(),
        None => text.to_string(),
    };
    let text = OTHERS.replace_all(&text, "${1}***");
    let text = LOGIN.replace_all(&text, "://***@");
    let text = ADDRESS.replace_all(&text, |c: &Captures| {
        if [MAIL, "git@github.com"].contains(&&c[0]) { c[0].to_string() } else { "***@***".into() }
    });
    let text = KEYS.replace_all(&text, "***");
    NAMED.replace_all(&text, "${1}***").into_owned()
}

//! What a report holds. One process, one log, so this is a single test.
use std::{env, fs, panic, process, thread};
use studio::{report, system};

#[test]
fn a_problem_is_written_down_without_private_things() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("logs");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("crash.txt"), "panic in thread main at src/x.rs:1: old trouble\nframe one\nframe two\n").unwrap();
    report::start(&dir).unwrap();
    assert!(report::before_this().unwrap().contains("old trouble"));
    assert_eq!(fs::read_to_string(dir.join("crash.txt")).unwrap(), "", "it is told once");
    // nothing failed yet in this run, so the mail is about the last one
    let mail = report::mail("What did you do?");
    assert!(mail.starts_with("mailto:mail@sambasku.com?subject=SambasKu%20Studio%20Dev%20") && mail.contains("old%20trouble"), "{mail}");
    assert!(mail.contains("frame%20one"));

    let home = system::home();
    let secret = format!(
        "open {}/Documents/a.png as budi@example.com, https://budi:rahasia@github.com/x, api_key=abc123 \
         Authorization: Bearer abc.def ghp_abcdefghijklmnop sk-ant-abcdefgh12 git@github.com",
        home.display()
    );
    report::now("episode", "27_acara");
    report::now("step", "Render of 27_acara");
    let trace: Vec<String> = (0..400).map(|n| format!("  File \"scene.py\", line {n}, in é & draw")).collect();
    report::problem(&secret, &(trace.join("\n") + "\nValueError: the end"));
    for _ in 0..5 {
        log::warn!("studio says the same");
    }
    log::warn!("something else");

    let full = report::full(&[("graphics", "Test GPU".into())]);
    for private in ["budi", "rahasia", "abc123", "abc.def", "ghp_a", "sk-ant", home.to_str().unwrap()] {
        assert!(!full.contains(private), "{private} is in the report:\n{full}");
    }
    assert!(full.contains("open ~/Documents/a.png as ***@***"), "{full}");
    for told in ["Test GPU", "episode: 27_acara", "step: Render of 27_acara", "ValueError: the end", "(the same 4 times more)", "git@github.com"] {
        assert!(full.contains(told), "{told} is not in the report");
    }

    let mail = report::mail("What did you do?");
    assert!(mail.len() <= if system::WINDOWS { 2000 } else { 6000 }, "{}", mail.len());
    assert!(mail.is_ascii() && !mail.contains([' ', '\n', '"']));
    assert!(mail.contains("ValueError%3A%20the%20end") && mail.contains("27_acara"), "the end of the trace is what matters");

    // a thread that fails does not end the app, and is a problem like any other
    let _ = thread::Builder::new().name("helper".into()).spawn(|| panic!("no picture")).unwrap().join();
    let full = report::full(&[]);
    assert!(full.contains("no picture (tests") && full.contains("a_problem_is_written_down"), "{full}");
    drop(panic::take_hook());

    let saved = report::save(&full).unwrap();
    assert_eq!((saved.parent(), fs::read_to_string(&saved).unwrap()), (report::folder(), full));
}

/// Memory that is not there ends the app without a panic. The trace of that has to be in crash.txt too.
#[test]
fn a_crash_leaves_its_trace() {
    let t = tempfile::tempdir().unwrap();
    let child = process::Command::new(env::current_exe().unwrap())
        .args(["--exact", "crash_here", "--ignored"])
        .env("CRASH_DIR", t.path())
        .output()
        .unwrap();
    assert!(!child.status.success());
    let told = fs::read_to_string(t.path().join("crash.txt")).unwrap();
    assert!(told.starts_with("stopped by the system: ") && told.lines().count() > 3, "{told}");
    assert!(told.contains(if system::WINDOWS { "0xc0000005" } else { "SIG" }), "{told}");
}

#[test]
#[ignore = "crashes; the test above starts it"]
fn crash_here() {
    report::start(env::var_os("CRASH_DIR").unwrap().as_ref()).unwrap();
    // SAFETY: none, that is the point
    unsafe { std::hint::black_box(8 as *mut u32).write_volatile(1) };
}

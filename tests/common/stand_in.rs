//! Stands in for programs a test must not start for real; which one, its own file name says. Compiled by `stand_in`.
use std::io::{BufRead as _, Write as _};
use std::process::{Command, exit};
use std::time::Duration;
use std::{env, fs, path::Path, thread};

fn main() {
    let me = env::current_exe().unwrap();
    let args: Vec<String> = env::args().skip(1).collect();
    let first = args.first().map_or("", String::as_str);
    match (me.file_stem().unwrap().to_str().unwrap(), first) {
        // signing in worked
        ("agent", "login") => {}
        ("agent", _) => agent(),
        ("python", "-c") => println!("skia"),
        ("python", "--version") => println!("Python 3.9.6"),
        ("python", _) => python(&args),
        (_, "talk") => {
            println!("satu");
            eprint!("a\rb\n");
            exit(3);
        }
        // a program with a child of its own that keeps the output open
        (_, "family") => drop(Command::new(me).arg("sleep").spawn().unwrap().wait()),
        _ => thread::sleep(Duration::from_secs(30)),
    }
}

/// The project's Python: prints its arguments, and does what each script leaves behind.
fn python(args: &[String]) {
    println!("{}", args.join(" "));
    if args[0].ends_with("vs_generate.py") {
        fs::create_dir_all("input/voicestudio").unwrap();
        fs::write("input/voicestudio/VoiceStudio_27_jeda.wav", "RIFF").unwrap();
    }
    if args[0].ends_with("check_narasi.py") {
        if Path::new("gagal").exists() {
            println!("FAIL jumlah_kata");
            exit(1);
        }
        if Path::new("lama").exists() {
            thread::sleep(Duration::from_secs(30));
        }
        println!("PASS");
    }
}

/// An agent with the Agent Client Protocol: every message brings the recording up to its next answer or question.
fn acp(stream: &str) {
    let mut lines = stream.lines();
    for line in std::io::stdin().lock().lines() {
        let mut heard = fs::OpenOptions::new().create(true).append(true).open("heard").unwrap();
        writeln!(heard, "{}", line.unwrap()).unwrap();
        for out in lines.by_ref() {
            println!("{out}");
            if out.contains(r#""id": "#) {
                break;
            }
        }
    }
}

/// The agent: plays back a recorded session, and writes down what it is told.
fn agent() {
    let stream = fs::read_to_string("stream").unwrap();
    if stream.contains("jsonrpc") {
        return acp(&stream);
    }
    let ask = 1 + stream.lines().position(|l| l.contains("\"ask-1\"")).unwrap();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut heard = fs::OpenOptions::new().create(true).append(true).open("heard").unwrap();
        writeln!(heard, "{line}").unwrap();
        if line.contains(r#""type":"user""#) {
            stream.lines().take(ask).for_each(|l| println!("{l}"));
        } else if line.contains("control_response") {
            // the work it was allowed to do
            if let Ok(todo) = fs::read_to_string("todo") {
                let (file, text) = todo.split_once('\n').unwrap();
                fs::write(file, text).unwrap();
            }
            stream.lines().skip(ask).for_each(|l| println!("{l}"));
        } else if line.contains("interrupt") {
            println!(r#"{{"type":"result","is_error":true,"duration_ms":1000}}"#);
        }
    }
}

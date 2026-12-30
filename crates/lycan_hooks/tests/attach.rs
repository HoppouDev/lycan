//! Loads the hooks into a small program that this test starts, with the engine of the real game.

#![expect(clippy::unwrap_used, reason = "a test ends when its helpers fail")]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use lycan::ring::{Kind, Reader};
use mat::{Expr, Memory, Pid, Process};

const MODEL: u8 = 1;
const CONNECTION: u8 = 2;

/// Is the program, which ends with the test.
struct Host {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Host {
    /// Lets the program go on, and waits until it says that it is done.
    fn go_on(&mut self, expected: &str) {
        writeln!(self.input).unwrap();
        self.wait_for(expected);
    }

    fn wait_for(&mut self, expected: &str) {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), expected);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn run(command: &mut Command) {
    let output = command.output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (out, err) = (text(&output.stdout), text(&output.stderr));
    assert!(output.status.success(), "{out}{err}");
    // A warning of clrhook means that a hook misses calls.
    assert!(!err.contains("Warning"), "{err}");
}

#[test]
#[ignore = "needs the files of the game, .NET 11 and the command clrhook"]
fn hooks_tell_what_the_engine_does() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let build = Path::new(env!("CARGO_TARGET_TMPDIR"));
    // Cargo builds no `cdylib` for tests.
    run(Command::new(env!("CARGO")).args(["build", "--package", "lycan_hooks"]));
    run(Command::new("dotnet")
        .arg("build")
        .arg(manifest.join("tests/host.cs"))
        .arg("--output")
        .arg(build.join("host"))
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1"));

    let game = lycan_map::game().unwrap().join("bin/managed");
    let mut process = Command::new("dotnet")
        .arg(build.join("host/host.dll"))
        .arg(game)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut host = Host {
        input: process.stdin.take().unwrap(),
        output: BufReader::new(process.stdout.take().unwrap()),
        process,
    };
    host.wait_for("ready");
    let id = host.process.id();
    run(Command::new("clrhook")
        .args(["attach", &id.to_string()])
        .arg(build.with_file_name("debug/liblycan_hooks.so")));

    let program = Process::open(Pid::new(id.cast_signed()).unwrap()).unwrap();
    let ring: Expr = "liblycan_hooks.so!LYCAN_RING_1".parse().unwrap();
    let ring = ring.resolve(&program, &program.map().unwrap()).unwrap();
    let mut reader = Reader::new(ring.at);
    assert!(reader.read(&program).unwrap().is_empty());

    host.go_on("called");
    let events = reader.read(&program).unwrap();
    let events: Vec<_> = events
        .iter()
        .map(|event| (event.kind, event.id[15], event.text.as_str()))
        .collect();
    let expected = [
        (Kind::Signal, MODEL, "jump"),
        (Kind::Signal, MODEL, "action WAVE"),
        (Kind::Signal, MODEL, "fish_input_type LEFT"),
        (Kind::Signal, MODEL, "fish_input_pressed"),
        (Kind::Call, 0, "SwingSeat.Push"),
        (Kind::Call, CONNECTION, "SwingSeat.Incoming"),
        (Kind::Call, 0, "SwingSeat.Nested"),
        (Kind::Call, 0, "SwingSeat.After"),
        (Kind::Call, 0, "SwingSeat.AfterNothing"),
        (Kind::Call, 0, "SwingSeat.AfterFailure"),
    ];
    assert_eq!(events, expected);
    assert!(!reader.is_complete(&program).unwrap());

    host.go_on("loaded");
    assert!(reader.is_complete(&program).unwrap());
}

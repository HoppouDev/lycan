//! Loads the hooks into a small program that this test starts, with the engine of the real game.

#![expect(clippy::unwrap_used, reason = "a test ends when its helpers fail")]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use lycan::edits::{Edit, Place, Sender, Value};
use lycan::ring::{Kind, Reader};
use mat::{Expr, Memory, Pid, Process};

const MODEL: u8 = 1;
const CONNECTION: u8 = 2;
const OBJECT: u8 = 3;
const COLLIDER: u8 = 4;

/// Is the program, which ends with the test.
struct Host {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Host {
    /// Lets the program go on, and waits until it says that it is done.
    fn go_on(&mut self, expected: &str) {
        self.go_on_as("", expected);
    }

    /// Lets the program go on after telling it something.
    fn go_on_as(&mut self, role: &str, expected: &str) {
        writeln!(self.input, "{role}").unwrap();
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

/// Returns the id that the program gives something.
fn id(last: u8) -> [u8; 16] {
    u128::from(last).to_be_bytes()
}

/// Returns edits that move the object and change its collider.
fn edits(x: f32, is_enabled: bool) -> [Edit; 2] {
    let place = |x: f32| Place {
        position: [x, 2.0, 3.0],
        scale: [1.0; 3],
        turn: [0.0, 0.0, 0.0, 1.0],
    };
    [
        Edit {
            id: id(OBJECT),
            now: Value::At(place(x)),
            before: Value::At(place(1.0)),
        },
        Edit {
            id: id(COLLIDER),
            now: Value::Enabled(is_enabled),
            before: Value::Enabled(true),
        },
    ]
}

/// Sends edits for a scene, and returns what keeps them.
fn send(host: &Host, scene: &str, edits: &[Edit]) -> Sender {
    let mut sender = Sender::open(host.process.id(), scene).unwrap();
    for edit in edits {
        sender.push(edit);
    }
    sender.flush().unwrap();
    sender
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

    // Nobody is connected to anything, so the scene can change.
    host.go_on("0 True");
    let mut sender = send(&host, "pond", &edits(5.0, false));
    host.go_on("5 False");
    // It stays without any new edits, and while others can join.
    host.go_on_as("host", "5 False");
    edits(6.0, true).iter().for_each(|edit| sender.push(edit));
    sender.flush().unwrap();
    host.go_on("6 True");
    edits(7.0, false).iter().for_each(|edit| sender.push(edit));
    sender.flush().unwrap();
    // A guest gets the map back, and can't change it again.
    host.go_on_as("guest", "1 True");
    assert!(sender.flush().is_err());
    let _refused = send(&host, "pond", &edits(8.0, false));
    host.go_on("1 True");
    // It also comes back when lycan closes.
    host.go_on_as("host", "1 True");
    let sender = send(&host, "pond", &edits(9.0, false));
    host.go_on("9 False");
    drop(sender);
    host.go_on("1 True");
    // Nothing happens in another scene.
    let _other = send(&host, "ocean", &edits(4.0, false));
    host.go_on("1 True");
}

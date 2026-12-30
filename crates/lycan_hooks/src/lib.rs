//! Runs inside the game and notices what is over before anybody could read it from outside.
//!
//! `clrhook` loads this library, and [`lycan::ring`] describes how the events get out again.
//! No hook may change anything, so none of them takes a `&mut`, a `Cell` or a `Slot`, or returns anything.

use std::cell::Cell;
use std::iter::once;

use clrhook::{Object, Str, class, hooks, value};
use lycan::ring::{ACTION, DIRECTION, Kind, NO_ACTION, Ring, SIGNALS};

/// Has the events for `lycan`, which finds it by this name.
// SAFETY: No other symbol in the game has this name.
#[unsafe(no_mangle)]
pub static LYCAN_RING_1: Ring = Ring::new();

/// Is a part of the name of the code whose calls and animations get recorded.
const GAMEMODE: &str = "mouse_fishing";

thread_local! {
    /// Has who made the incoming call that did not run yet.
    static CALLER: Cell<Option<[u8; 16]>> = const { Cell::new(None) };
}

value! {
    struct Guid = "System.Guid" {
        a = "_a": i32,
        b = "_b": i16,
        c = "_c": i16,
        d = "_d": u8,
        e = "_e": u8,
        f = "_f": u8,
        g = "_g": u8,
        h = "_h": u8,
        i = "_i": u8,
        j = "_j": u8,
        k = "_k": u8,
    }
}

class! {
    struct Parameters = "Sandbox.Animation.GraphParameters" {
        graph = "_graph": Option<Accessor>,
    }
}

class! {
    struct Accessor = "Sandbox.Animation.AnimationAccessor" {
        model = "_renderer": Option<Component>,
    }
}

class! {
    struct Component = "Sandbox.Component" {
        id = "_id": Guid,
    }
}

class! {
    struct Connection = "Sandbox.Connection" {
        id = "Id": Guid,
    }
}

class! {
    struct Method = "Sandbox.WrappedMethod" {
        class = "TypeName": Option<Str>,
        name = "MethodName": Option<Str>,
    }
}

class! {
    struct Script = "Sandbox.Rpc+ScriptCall" {}
}

hooks! {
    "Sandbox.Animation.GraphParameters:TrySet" => fn on_flag(
        parameters: Parameters, name: Option<Str>, value: bool,
    ) {
        // Most values come with each frame, so everything else waits until it is a signal.
        if value && let Some(name) = name && SIGNALS.iter().any(|signal| is(name, signal)) {
            tell_signal(parameters, name.as_utf16().iter().copied());
        }
    }

    "Sandbox.Animation.GraphParameters:TrySet" => fn on_choice(
        parameters: Parameters, name: Option<Str>, value: Option<Str>,
    ) {
        if let (Some(name), Some(value)) = (name, value)
            && (is(name, DIRECTION) || is(name, ACTION) && !is(value, NO_ACTION))
        {
            let [name, value] = [name, value].map(|text| text.as_utf16().iter().copied());
            tell_signal(parameters, name.chain(once(u16::from(b' '))).chain(value));
        }
    }

    "Sandbox.Rpc:WithCaller" => fn on_incoming(caller: Option<Connection>) {
        CALLER.set(caller.map(|caller| bytes(caller.id())));
    }

    "Sandbox.Rpc:RestoreCaller" => fn on_done(_caller: Option<Connection>, _was_calling: bool) {
        CALLER.set(None);
    }

    "Sandbox.Rpc:Resume" => fn on_call(method: Method, _script: Script) {
        // Calls that this one makes in turn are from this computer.
        let caller = CALLER.take().unwrap_or_default();
        if let (Some(class), Some(name)) = (method.class(), method.name()) {
            let class = class.as_utf16().rsplit(|unit| *unit == u16::from(b'.')).next();
            let class = class.unwrap_or_default().iter().copied();
            let name = name.as_utf16().iter().copied();
            let text = class.chain(once(u16::from(b'.'))).chain(name);
            LYCAN_RING_1.push(Kind::Call, caller, text);
        }
    }

    "Sandbox.PackageLoader:AddAssembly" => fn on_code(
        _loader: Object,
        _package: Option<Object>,
        name: Option<Str>,
        _code: Option<Object>,
        _archive: Option<Object>,
    ) {
        // Code from before the hooks can have the methods of the engine built in, which hides its calls.
        if name.is_some_and(|name| name.to_string().contains(GAMEMODE)) {
            LYCAN_RING_1.complete();
        }
    }
}

/// Passes on that a model got a signal, unless it was removed.
fn tell_signal(parameters: Parameters, text: impl Iterator<Item = u16>) {
    if let Some(model) = parameters.graph().and_then(|graph| graph.model()) {
        LYCAN_RING_1.push(Kind::Signal, bytes(model.id()), text);
    }
}

/// Returns whether a text is this one.
fn is(text: Str, expected: &str) -> bool {
    let text = text.as_utf16();
    text.len() == expected.len() && expected.encode_utf16().eq(text.iter().copied())
}

/// Returns an id as it lies in memory.
fn bytes(id: Guid) -> [u8; 16] {
    let [a0, a1, a2, a3] = id.a.to_ne_bytes();
    let [b0, b1] = id.b.to_ne_bytes();
    let [c0, c1] = id.c.to_ne_bytes();
    [
        a0, a1, a2, a3, b0, b1, c0, c1, id.d, id.e, id.f, id.g, id.h, id.i, id.j, id.k,
    ]
}

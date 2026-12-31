//! Runs inside the game and notices what is over before anybody could read it from outside.
//!
//! `clrhook` loads this library, and [`lycan::ring`] describes how the events get out again.
//! No hook may change what a method does, so none of them takes a `&mut`, a `Cell` or a `Slot`.
//! Only those that make the [edits](lycan::edits) of the user return anything, which are calls for the game to make.

use std::cell::Cell;
use std::iter::once;
use std::sync::{LazyLock, Mutex};

use clrhook::{Object, Str, call, class, delegate, hooks, new, value};
use lycan::edits::{Inbox, Place};
use lycan::ring::{ACTION, DIRECTION, Kind, NO_ACTION, Ring, SIGNALS};

/// Has the events for `lycan`, which finds it by this name.
// SAFETY: No other symbol in the game has this name.
#[unsafe(no_mangle)]
pub static LYCAN_RING_1: Ring = Ring::new();

/// Is a part of the name of the code whose calls and animations get recorded.
const GAMEMODE: &str = "mouse_fishing";

/// Has the edits for the next frames, or nothing if the user has no folder for the socket.
static INBOX: LazyLock<Mutex<Option<Inbox>>> = LazyLock::new(|| Mutex::new(Inbox::open().ok()));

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

value! {
    struct Vector = "Vector3" {
        inner = "_vec": Numbers,
    }
}

value! {
    struct Numbers = "System.Numerics.Vector3" {
        x = "X": f32,
        y = "Y": f32,
        z = "Z": f32,
    }
}

value! {
    struct Rotation = "Rotation" {
        inner = "_quat": Quaternion,
    }
}

value! {
    struct Quaternion = "System.Numerics.Quaternion" {
        x = "X": f32,
        y = "Y": f32,
        z = "Z": f32,
        w = "W": f32,
    }
}

value! {
    struct Transform = "Transform" {
        position = "Position": Vector,
        scale = "Scale": Vector,
        rotation = "Rotation": Rotation,
    }
}

class! {
    struct Scene = "Sandbox.Scene" {
        name = "_name": Option<Str>,
        directory = "Directory": Option<Object>,
    }
}

call! {
    struct FindObject<'call> = "Sandbox.GameObjectDirectory:FindByGuid" -> "Sandbox.GameObject" {
        directory: Option<Object<'call>>,
        id: Guid,
    }
}

call! {
    struct FindComponent<'call> = "Sandbox.GameObjectDirectory:FindComponentByGuid" -> "Sandbox.Component" {
        directory: Option<Object<'call>>,
        id: Guid,
    }
}

call! {
    struct Put<'call> = "Sandbox.GameObject:set_LocalTransform" {
        object: FindObject<'call>,
        place: Transform,
    }
}

call! {
    struct Switch<'call> = "Sandbox.Component:set_Enabled" {
        component: FindComponent<'call>,
        is_enabled: bool,
    }
}

// The component still counts as enabled after this, which is what others get when they join.
call! {
    struct Rest<'call> = "Sandbox.Component:OnDisabledInternal" {
        component: FindComponent<'call>,
    }
}

call! {
    struct Material = "Sandbox.Material:Load" -> "Sandbox.Material" {
        path: String,
    }
}

delegate! {
    struct LoadMaterial = "System.Func`2<string, Sandbox.Material>" => fn(path: Str) -> Material {
        Material { path: path.to_string() }
    }
}

call! {
    struct Prepare<'call> = "Sandbox.VmdlImporter:Prepare" -> "System.Collections.Generic.IEnumerable`1<Sandbox.Model>" {
        name: String,
        bytes: Vec<u8>,
        read: Option<Object<'call>>,
        material: LoadMaterial,
        surface: Option<Object<'call>>,
        data: Option<Object<'call>>,
    }
}

new! {
    struct Steps<'call> = "System.Collections.Generic.List`1<Sandbox.Model>" {
        steps: Prepare<'call>,
    }
}

// The list goes through all steps when it is made, and a hook can only return a call without a result.
call! {
    struct Build<'call> = "System.Collections.Generic.List`1<Sandbox.Model>:Clear" {
        steps: Steps<'call>,
    }
}

new! {
    struct NewObject<'call> = "Sandbox.GameObject" {
        parent: FindObject<'call>,
        is_enabled: bool,
        name: Option<Str<'call>>,
    }
}

call! {
    struct Parse = "Sandbox.Json:ParseToJsonObject" -> "System.Text.Json.Nodes.JsonObject" {
        json: String,
    }
}

call! {
    struct Fill<'call> = "Sandbox.GameObject:Deserialize" {
        object: NewObject<'call>,
        json: Parse,
    }
}

call! {
    struct Remove<'call> = "Sandbox.GameObject:DestroyImmediate" {
        object: FindObject<'call>,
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

    // One edit of each kind per frame is enough, because only the last value of everything waits.
    "Sandbox.Scene:GameTick" => fn on_frame(scene: Scene, _seconds: f64) -> Option<Put> {
        if let Ok(mut inbox) = INBOX.lock() && let Some(inbox) = inbox.as_mut() {
            inbox.look();
        }
        let (id, place) = next(scene, Inbox::next_place)?;
        let object = FindObject { directory: scene.directory(), id: guid(id) };
        Some(Put { object, place: transform(&place) })
    }

    "Sandbox.Scene:GameTick" => fn on_frame_with_switch(
        scene: Scene, _seconds: f64,
    ) -> Option<Switch> {
        let (id, is_enabled) = next(scene, Inbox::next_switch)?;
        let component = FindComponent { directory: scene.directory(), id: guid(id) };
        Some(Switch { component, is_enabled })
    }

    "Sandbox.Scene:GameTick" => fn on_frame_with_rest(scene: Scene, _seconds: f64) -> Option<Rest> {
        let id = next(scene, Inbox::next_rest)?;
        let component = FindComponent { directory: scene.directory(), id: guid(id) };
        Some(Rest { component })
    }

    // The object that needs the model comes in the same frame, because the engine soon forgets what nothing uses.
    "Sandbox.Scene:GameTick" => fn on_frame_with_model(
        scene: Scene, _seconds: f64,
    ) -> Option<Build> {
        let (name, bytes) = next(scene, Inbox::next_model)?;
        let material = LoadMaterial;
        let steps = Prepare { name, bytes, read: None, material, surface: None, data: None };
        Some(Build { steps: Steps { steps } })
    }

    "Sandbox.Scene:GameTick" => fn on_frame_with_object(
        scene: Scene, _seconds: f64,
    ) -> Option<Fill> {
        let new = next(scene, Inbox::next_object)?;
        let parent = FindObject { directory: scene.directory(), id: guid(new.parent) };
        let object = NewObject { parent, is_enabled: false, name: None };
        Some(Fill { object, json: Parse { json: new.json } })
    }

    "Sandbox.Scene:GameTick" => fn on_frame_with_removal(
        scene: Scene, _seconds: f64,
    ) -> Option<Remove> {
        let id = next(scene, Inbox::next_removal)?;
        let object = FindObject { directory: scene.directory(), id: guid(id) };
        Some(Remove { object })
    }
}

/// Returns the next edit for a scene, because panels and the sky have scenes of their own.
fn next<T>(scene: Scene, take: fn(&mut Inbox) -> Option<T>) -> Option<T> {
    let mut inbox = INBOX.lock().ok()?;
    let inbox = inbox.as_mut()?;
    let is_right = inbox.is_for(scene.name()?.as_utf16().iter().copied());
    is_right.then(|| take(inbox))?
}

/// Returns a place as the engine has it.
fn transform(place: &Place) -> Transform {
    let vector = |[x, y, z]: [f32; 3]| Vector {
        inner: Numbers { x, y, z },
    };
    let [x, y, z, w] = place.turn;
    Transform {
        position: vector(place.position),
        scale: vector(place.scale),
        rotation: Rotation {
            inner: Quaternion { x, y, z, w },
        },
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

/// Returns an id from how it lies in memory.
fn guid(id: [u8; 16]) -> Guid {
    let [a0, a1, a2, a3, b0, b1, c0, c1, d, e, f, g, h, i, j, k] = id;
    Guid {
        a: i32::from_ne_bytes([a0, a1, a2, a3]),
        b: i16::from_ne_bytes([b0, b1]),
        c: i16::from_ne_bytes([c0, c1]),
        d,
        e,
        f,
        g,
        h,
        i,
        j,
        k,
    }
}

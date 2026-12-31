// Calls the hooked methods of the real engine, whose code after the hooks fails without the rest of the game.
#:property PublishAot=false
#:property InvariantGlobalization=true

using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;

const BindingFlags Any = BindingFlags.Instance | BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic;

var folder = args[0];
AssemblyLoadContext.Default.Resolving += (context, name) =>
{
    var file = Path.Combine(folder, name.Name + ".dll");
    return File.Exists(file) ? context.LoadFromAssemblyPath(file) : null;
};
var engine = AssemblyLoadContext.Default.LoadFromAssemblyPath(Path.Combine(folder, "Sandbox.Engine.dll"));
Type Find(string name) => engine.GetType("Sandbox." + name, true)!;

var model = New("SkinnedModelRenderer", ("_id", new Guid("00000000-0000-0000-0000-000000000001")));
var graph = New("Animation.AnimationAccessor", ("_renderer", model));
var parameters = New("Animation.GraphParameters", ("_graph", graph));
var connection = New("Network.LocalConnection", ("<Id>k__BackingField", new Guid("00000000-0000-0000-0000-000000000002")));
var loader = New("PackageLoader");
var rpc = Find("Rpc");
// Another assembly has this one.
var wrapped = rpc.GetMethod("Resume", Any)!.GetParameters()[0].ParameterType;
var resume = MakeResume();
var within = MakeWithin();
var thing = New("GameObject", ("_id", new Guid("00000000-0000-0000-0000-000000000003")));
var place = New("GameTransform", ("GameObject", thing));
Put(thing, "_gameTransform", place);
Put(thing, "Children", Activator.CreateInstance(typeof(List<>).MakeGenericType(Find("GameObject"))));
var collider = New("ModelCollider", ("_id", new Guid("00000000-0000-0000-0000-000000000004")), ("_enabled", true));
// The panel has the same things, which must stay as they are.
var (pond, panel) = (Scene("pond", thing, collider), Scene("panel"));
var network = New("Network.NetworkSystem");

Console.WriteLine("ready");
Console.ReadLine();

Set("sliding", true);
Set("jump", false);
Set("jump", true);
Set("action", "NONE");
Set("action", "WAVE");
Set("fishing_state", "BITE");
Set("fish_input_type", "LEFT");
Set("fish_input_pressed", true);
Call("Push");
Within(() => { Call("Incoming"); Call("Nested"); });
Call("After");
Within(() => { });
Call("AfterNothing");
Within(() => throw new Exception());
Call("AfterFailure");
Load("package.other");
Console.WriteLine("called");
Console.ReadLine();

Load("package.pom.mouse_fishing");
Console.WriteLine("loaded");

// Each line can say who hosts the server from now on, and before that there is none.
while (Console.ReadLine() is { } role)
{
    if (role != "")
    {
        Put(network, "IsHost", role == "host");
        Find("Networking").GetField("_system", Any)!.SetValue(null, network);
    }
    Try(() => panel.GetType().GetMethod("GameTick")!.Invoke(panel, [0.0]));
    // Each frame makes one edit of each kind.
    for (var frame = 0; frame < 3; frame++)
    {
        Try(() => pond.GetType().GetMethod("GameTick")!.Invoke(pond, [0.0]));
    }
    var local = Get(place, "_targetLocal")!;
    Console.WriteLine($"{Get(Get(Get(local, "Position")!, "_vec")!, "X")} {Get(collider, "_enabled")}");
}

object Scene(string name, params object[] parts)
{
    var scene = New("Scene", ("_name", name));
    var directory = Activator.CreateInstance(Find("GameObjectDirectory"), Any, null, [scene], null)!;
    Put(scene, "<Directory>k__BackingField", directory);
    foreach (var part in parts)
    {
        var all = part == thing ? "objectsById" : "componentsById";
        ((System.Collections.IDictionary)Get(directory, all)!)[Get(part, "_id")!] = part;
    }
    return scene;
}

object New(string name, params (string, object)[] fields)
{
    var made = RuntimeHelpers.GetUninitializedObject(Find(name));
    foreach (var (field, value) in fields)
    {
        Put(made, field, value);
    }
    return made;
}

FieldInfo Field(object of, string name)
{
    for (var type = of.GetType(); type != null; type = type.BaseType)
    {
        if ((type.GetField(name, Any) ?? type.GetField($"<{name}>k__BackingField", Any)) is { } found) return found;
    }
    throw new MissingFieldException($"{of.GetType()}.{name}");
}

void Put(object to, string field, object? value) => Field(to, field).SetValue(to, value);
object? Get(object of, string field) => Field(of, field).GetValue(of);

void Try(Action action)
{
    try { action(); } catch (Exception) { }
}

void Set(string name, object value)
{
    var method = parameters.GetType().GetMethod("TrySet", Any, [typeof(string), value.GetType()])!;
    Try(() => method.Invoke(parameters, [name, value]));
}

void Call(string name) => Try(() => resume("Some.Space.SwingSeat", name));

void Within(Action inside) => Try(() => within(connection, inside));

void Load(string name)
{
    var method = loader.GetType().GetMethods(Any).Single(one => one.Name == "AddAssembly" && one.GetParameters().Length == 4);
    Try(() => method.Invoke(loader, [null, name, null, null]));
}

// Reflection can't pass a `ref struct`, so this needs code of its own.
Action<string, string> MakeResume()
{
    var made = new DynamicMethod("Resume", null, [typeof(string), typeof(string)], engine.ManifestModule, true);
    var code = made.GetILGenerator();
    var method = code.DeclareLocal(wrapped);
    var script = code.DeclareLocal(Find("Rpc+ScriptCall"));
    foreach (var (member, argument) in new[] { ("TypeName", OpCodes.Ldarg_0), ("MethodName", OpCodes.Ldarg_1) })
    {
        code.Emit(OpCodes.Ldloca, method);
        code.Emit(argument);
        if (wrapped.GetProperty(member, Any) is { } property) code.Emit(OpCodes.Call, property.GetSetMethod(true)!);
        else code.Emit(OpCodes.Stfld, wrapped.GetField(member, Any)!);
    }
    code.Emit(OpCodes.Ldloc, method);
    code.Emit(OpCodes.Ldloca, script);
    code.Emit(OpCodes.Call, rpc.GetMethod("Resume", Any)!);
    code.Emit(OpCodes.Ret);
    return made.CreateDelegate<Action<string, string>>();
}

// This is what `using (WithCaller(connection))` becomes.
Action<object, Action> MakeWithin()
{
    var method = rpc.GetMethod("WithCaller", Any)!;
    var made = new DynamicMethod("Within", null, [typeof(object), typeof(Action)], engine.ManifestModule, true);
    var code = made.GetILGenerator();
    var end = code.DeclareLocal(method.ReturnType);
    code.Emit(OpCodes.Ldarg_0);
    code.Emit(OpCodes.Castclass, Find("Connection"));
    code.Emit(OpCodes.Call, method);
    code.Emit(OpCodes.Stloc, end);
    code.BeginExceptionBlock();
    code.Emit(OpCodes.Ldarg_1);
    code.Emit(OpCodes.Callvirt, typeof(Action).GetMethod("Invoke")!);
    code.BeginFinallyBlock();
    code.Emit(OpCodes.Ldloca, end);
    code.Emit(OpCodes.Call, method.ReturnType.GetMethod("Dispose", Any)!);
    code.EndExceptionBlock();
    code.Emit(OpCodes.Ret);
    return made.CreateDelegate<Action<object, Action>>();
}

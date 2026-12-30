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
Console.ReadLine();

object New(string name, params (string, object)[] fields)
{
    var made = RuntimeHelpers.GetUninitializedObject(Find(name));
    foreach (var (field, value) in fields)
    {
        FieldInfo? found = null;
        for (var type = made.GetType(); type != null && found == null; type = type.BaseType)
        {
            found = type.GetField(field, Any);
        }
        found!.SetValue(made, value);
    }
    return made;
}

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

# lycan_hooks

This library runs inside the game, where `clrhook` loads it, tells `lycan` what happens at the moment it does, and changes objects as the user asks.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `src/lib.rs` | Has all hooks, and the memory that `lycan` reads |
| `tests/attach.rs` | Tries the hooks on the engine of the real game |
| `tests/host.cs` | Is the program for this, which calls the hooked methods |

## Rules

- A hook never changes an argument, a result or whether a method runs.
- Only the hooks on `GameTick` change the game, and only by calling methods of the engine with `call!`, never by writing to memory.
- Panels and the sky have scenes of their own, so an edit has to wait for the scene that it is for.
- A mistake in a hook can crash the game, so keep hooks short and leave all decisions to `lycan`.
- `TrySet` runs many times per frame, so drop what nobody needs before anything else.
- Only methods of the engine can have hooks, because .NET refuses them for gamemodes, whose code it can unload.
- The code of a gamemode from before the hooks can bypass them, so nothing counts until `AddAssembly` has loaded Mouse Fishing.
- When the gamemode gets a new signal that ends by itself, add it to `SIGNALS` in `ring.rs` of `lycan`.
- One hook that does not fit makes `clrhook` refuse all of them, so run the test after each update of the game.
- The test may only load the hooks into the program that it starts itself.

## Tests

This one needs the files of the game, .NET 11 and the command `clrhook`, but not the running game:

```sh
cargo test -p lycan_hooks -- --ignored
```

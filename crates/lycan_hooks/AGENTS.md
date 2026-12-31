# lycan_hooks

This library runs inside the game, where `clrhook` loads it, tells `lycan` what happens at the moment it does, and changes, adds and removes objects as the user asks.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `src/lib.rs` | Has all hooks, and the memory that `lycan` reads |

## Rules

- A hook never changes an argument, a result or whether a method runs.
- Only the hooks on `GameTick` change the game, and only by calling methods of the engine with `call!` and making its objects with `new!`, never by writing to memory.
- Panels and the sky have scenes of their own, so an edit has to wait for the scene that it is for.
- A mistake in a hook can crash the game, so keep hooks short and leave all decisions to `lycan`.
- `TrySet` runs many times per frame, so drop what nobody needs before anything else.
- Only methods of the engine can have hooks, because .NET refuses them for gamemodes, whose code it can unload.
- The code of a gamemode from before the hooks can bypass them, so nothing counts until `AddAssembly` has loaded Mouse Fishing.
- When the gamemode gets a new signal that ends by itself, add it to `SIGNALS` in `ring.rs` of `lycan`.
- One hook that does not fit makes `clrhook` refuse all of them.

# lycan

This library finds the players in the running game by reading its memory, and records them and what they do.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `session.rs` | Follows a game through rejoining and map changes, and is where reading starts |
| `players/` | Reads everyone's name, place and direction, with a file for each kind of game |
| `players/layout.rs` | Checks that the classes of the game are still as we know them |
| `server.rs` | Reads the server and who is connected |
| `facts/` | Reads what else gets recorded, with a file for each group of channels |
| `hooks.rs` | Loads the library of `lycan_hooks` into the game, and finds it there |
| `ring.rs` | Describes the memory in which the hooks leave events, for both sides |
| `edits.rs` | Hands edits of objects and new ones to the hooks through a socket, and keeps what undoes them, for both sides |
| `game.rs` | Finds things by their names in the game's code |
| `types/` | Mirrors the engine's classes as they lie in memory, with a file for each |
| `objects.rs` | Reads objects of a gamemode by the names of their fields |
| `error.rs` | Tells why the game can't be read |
| `ids.rs` | Gives players and maps their ids, and turns players into captures |
| `recorder/tape.rs` | Writes captures to the files of a recording |
| `recorder/log.rs` | Writes the facts that are different from before |
| `clock.rs` | Tells the time for captures, which never goes back |
| `recorder/mod.rs` | Records until the program is stopped |
| `recorder/background.rs` | Starts, finds and stops recorders, which are processes of their own |
| `recorder/control.rs` | Keeps track of the recorder for the viewer |

## Rules

- A game update can move the fields of a class, so every mirrored class that is read needs `Mirror` and a `check` before its first use.
- Updates of a gamemode move its fields much more often, so read its classes by name with `Objects` instead of mirroring them.
- Look up classes in `decompiled`, but take the offsets from the running game, because .NET orders fields itself.
- The game goes on while it is read, so every read can fail or return garbage.
  Limit lengths, and try again instead of giving up.
- A group in `facts/` returns everything as it is now and knows nothing about files, because only `recorder/log.rs` decides what gets written.
- Physics moves the limbs of a ragdoll, so no animation tells how they lie, and `facts/ragdolls.rs` reads the bones themselves.
- Some values only reach the newer animations of the game, where nobody can read them by name, so `facts/fireworks.rs` works out those of launchers from what a launcher does.
- A group that can't be read is left out with a message, so that an update of the game never stops a recording.
- The player at this computer always gets id 0, so a recording can only start with them.
- Captures are in the order of time, so date them with `clock::unix_time` and not with `SystemTime`.
- Hooks only count once `facts/hooked.rs` knows that they see everything, and until then everything is read as if there were none.
- The hooks stay in the game until it closes, so a change to the layout of `Ring` needs a new number in the name `LYCAN_RING_1`.
- The hooks of an older version stay as long, so a change to what goes through the socket needs a new number in its name.
- Without hooks, the game keeps only the last call of each kind, so `Session::listen` has to run every `LISTEN_INTERVAL`, also between captures.
- Without hooks, signals to animations are gone after a few milliseconds, so whoever needs them waits with `Session::wait`, which looks at each one of these.
- A capture is written in one piece, so that a recorder can be stopped at any time.
- A busy disk can hold up a write for half a second, so the thread that reads must never use the disk.
- A recorder locks its captures, and nothing may delete a recording while they are locked.
- A recorder is found by the name of its program and its first argument, so `PROGRAM` in `recorder/background.rs` has to match the name of the viewer.

## Tests

This one compares the mirrored classes with the game, which has to run with a player in the sandbox gamemode:

```sh
cargo test -p lycan structs_match_the_running_game -- --ignored
```

This one reads every group of facts, and needs a player in Mouse Fishing on a server that others can join:

```sh
cargo test -p lycan facts_are_read_from_the_running_game -- --ignored
```

This one looks up all objects of the map by their ids, and needs a player in Mouse Fishing and the files of the game:

```sh
cargo test -p lycan objects_have_the_ids_of_the_running_game -- --ignored
```

These pose players, ducks and shopkeepers with the animations of `lycan_map` and compare all bones with the game for half a minute each, so they also need the files of the game.
The one for players also compares the heads of those who look far to the side, so somebody has to look at somebody else:

```sh
cargo test --release -p lycan posed_like_in_the_running_game -- --ignored --test-threads=1
```

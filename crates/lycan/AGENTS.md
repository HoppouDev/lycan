# lycan

This library finds the players in the running game by reading its memory, and records them.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `session.rs` | Follows a game through rejoining and map changes, and is where reading starts |
| `players/` | Reads everyone's name, place and direction, with a file for each kind of game |
| `players/layout.rs` | Checks that the classes of the game are still as we know them |
| `server.rs` | Reads the server and who is connected |
| `game.rs` | Finds things by their names in the game's code |
| `types/` | Mirrors the engine's classes as they lie in memory, with a file for each |
| `objects.rs` | Reads objects of a gamemode by the names of their fields |
| `error.rs` | Tells why the game can't be read |
| `ids.rs` | Gives players and maps their ids, and turns players into captures |
| `recorder/tape.rs` | Writes captures to the files of a recording |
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
- The player at this computer always gets id 0, so a recording can only start with them.
- Captures are in the order of time, so date them with `clock::unix_time` and not with `SystemTime`.
- A capture is written in one piece, so that a recorder can be stopped at any time.
- A recorder locks its captures, and nothing may delete a recording while they are locked.
- A recorder is found by the name of its program and its first argument, so `PROGRAM` in `recorder/background.rs` has to match the name of the viewer.

## Tests

This one compares the mirrored classes with the game, which has to run with a player in the sandbox gamemode:

```sh
cargo test -p lycan structs_match_the_running_game -- --ignored
```

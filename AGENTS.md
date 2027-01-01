# Working on lycan

lycan records where players are in s&box, and shows them live or from a recording in 3D.

Follow [STYLE.md](STYLE.md) for all code, comments, tests and docs.
Read the `AGENTS.md` of a module before you change anything in it.

## Modules

| Module | Job |
| --- | --- |
| [lycan](crates/lycan/AGENTS.md) | Reads the running game and records it |
| [lycan_hooks](crates/lycan_hooks/AGENTS.md) | Runs inside the game, notices what is over too soon to be read from outside, and makes the edits of the user |
| [lycan_map](crates/lycan_map/AGENTS.md) | Reads the maps and characters of the game from the files that Steam keeps |
| [lycan_recording](crates/lycan_recording/AGENTS.md) | Describes, writes and loads recordings |
| [lycan_render](crates/lycan_render/AGENTS.md) | Draws voxels and the map with its own shaders |
| [lycan_viewer](crates/lycan_viewer/AGENTS.md) | Is the program, with the 3D view, the live view and everything that happens in the window |
| [lycan_volume](crates/lycan_volume/AGENTS.md) | Turns the time that people spent somewhere into voxels |
| [lycan_window](crates/lycan_window/AGENTS.md) | Has the window and its controls, written in Slint |

`lycan_viewer` uses all others, and `lycan`, `lycan_volume` and `lycan_render` use `lycan_recording`.
`lycan_render` also uses `lycan_map` and `lycan_volume`, and the tests of `lycan` use `lycan_map`.
`lycan_hooks` uses `lycan` for the memory and the socket that both share.
No crate uses `lycan_hooks`, because `lycan` loads the built library into the game.
No crate may depend on `lycan_viewer`.

These folders are no source code of this project:

- `decompiled` has the code of the game, to look up its classes.
- `pictures` has the pictures that the user saved.
- `sbox` has the game itself.
- `vendor` has the crates of others with our changes, which the `CHANGES.md` of each one lists.

The recordings of the user are in `lycan/recordings` of their data folder, which is `~/.local/share` or `XDG_DATA_HOME`.
`lycan/addon` there has a copy of Mouse Fishing, which the program makes from the files of Steam.
Their settings are in `lycan/config.hcl` of the folder for settings, which is `~/.config` or `XDG_CONFIG_HOME`.

## Commands

| Command | Job |
| --- | --- |
| `cargo build --release` | Builds the program and the hooks, which `cargo run` alone leaves out, so run it before the others |
| `cargo run --release` | Shows the running game, or else the newest recording |
| `cargo run --release -- <time>.lycan` | Opens a recording, for which it needs the path of the file |
| `cargo run --profile dist` | Is the same as the first with 6 % less work for the processor, but takes 5 minutes to build after each change, and needs `cargo build --profile dist` for the hooks |
| `cargo run --release -- record` | Records without a window until it is stopped |
| `cargo install --locked --git https://github.com/HoppouDev/clrhook.git clrhook_cli` | Installs the command that loads the hooks, without which lycan only reads the game and misses short events |

## Checks

Run all of these before you call a change finished, because CI does so too:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo deny --workspace check
sh scripts/check-punctuation.sh
sh scripts/check-comments.sh
```

The last two only see files that git tracks, so add new ones first.
CI also runs `prek run --all-files`, which formats Markdown and TOML, and `cog check`.
Some tests need a graphics card, the files of the game or the running game, and the `AGENTS.md` of their module has the command.

## Commits

Run `prek install` once in each clone, so that every commit is checked and formatted.
It needs [prek](https://prek.j178.dev) and [cocogitto](https://docs.cocogitto.io).

Messages follow [Conventional Commits](https://www.conventionalcommits.org), such as `fix: keep lines in place`, and `cog verify` refuses others.

## Rules for the whole project

- Never write to the recordings of the user or delete any of them, because nobody can record the same hours again.
- Try out recording with another `XDG_DATA_HOME`, because recordings go to the data folder of the user.
- Never stop a recorder that you did not start.
- Versions of dependencies are only in the main `Cargo.toml` as workspace dependencies.
- Update the `AGENTS.md` of a module in the same change that makes it wrong, and add a new module to the table above.
- Do not add or remove rules based on your own opinion on what is right or wrong.
- This is a project you are working on and not a project that you are directing.
- Do not make undisclosed changes to the code outside of the scope.

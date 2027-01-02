# lycan_recording

This library describes the files of a recording, loads them, and tells how everyone moved in them.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `format.rs` | Describes every byte of a file |
| `capture.rs` | Is the only place that puts captures together |
| `columns.rs` | Puts the numbers of captures in an order that packs well, and back |
| `packet.rs` | Packs and unpacks a part of a file, and finds all of them |
| `writer.rs`, `stored.rs` | Write a recording while it goes on, and load it |
| `change.rs` | Describes what else changed, with a channel for each kind of thing |
| `motion.rs` | Turns what animations follow into changes and back |
| `turn.rs` | Does the same with how things are turned |
| `gear.rs` | Reads from changes what everyone has for fishing |
| `time.rs`, `id.rs` | Have the types for times, moments, players and maps |
| `place.rs` | Turns places of the game into those of the view |
| `recording.rs`, `folder.rs` | Have a recording in memory, and find recordings on the disk |
| `steps.rs` | Goes through the ways of people from capture to capture |
| `area.rs` | Leaves out the places where hardly anyone goes |
| `samples.rs` | Makes up recordings for tests, with the feature `samples` |

## Rules

- Old recordings have to stay readable, so the layout of `Capture`, `Entry` and `Change` must not change.
- All of them have 20 bytes, because a recording is one list of slots in memory.
- A change to the bytes in a file needs a new version in `START`, and a reader for the older one.
- Everything in a file may be broken, so check each size before taking memory for it, and never panic.
- Packing works on bits and never on numbers, so that each capture comes back exactly as it was.
- The number of a `Channel` is in files, so new channels get new numbers.
- A recorder may still write, or may have been cut off, so ignore half a packet at the end.
- A recording of 10 hours with 60 players has about 1.1 GB in memory, so never copy one without need.
- In the files, times are unix times in milliseconds, places are in inches with z up, and angles are in degrees.
- Outside of `format.rs`, places are in meters with y up, and `place` converts to them.
- Whatever leaves out captures picks the first one of each `beat` in `steps.rs`.
  Only `Captures::skip_repeats` picks others, because a hidden game moves on less often than the recorder looks, and people would stop and go on all the time.

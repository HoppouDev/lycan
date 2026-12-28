# lycan_recording

This library describes the files of a recording, loads them, and tells how everyone moved in them.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `format.rs` | Describes every file and byte |
| `capture.rs` | Is the only place that puts captures together |
| `time.rs`, `id.rs` | Have the types for times, moments, players and maps |
| `place.rs` | Turns places of the game into those of the view |
| `recording.rs`, `folder.rs` | Load a recording into memory, and find recordings on the disk |
| `steps.rs` | Goes through the ways of people from capture to capture |
| `area.rs` | Leaves out the places where hardly anyone goes |
| `samples.rs` | Makes up recordings for tests, with the feature `samples` |

## Rules

- Old recordings have to stay readable, so the layout of `Capture` and `Entry` must not change.
- Both have 20 bytes, because a recording is loaded as one list of slots.
- A recorder may still write, or may have been cut off, so ignore half a capture at the end.
- A recording of 10 hours has about 800 MB, so never copy one without need.
- In the files, times are unix times in milliseconds, places are in inches with z up, and angles are in degrees.
- Outside of `format.rs`, places are in meters with y up, and `place` converts to them.
- Whatever leaves out captures picks the first one of each `beat` in `steps.rs`.

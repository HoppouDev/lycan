# lycan_recording

This library describes the files of a recording, loads them, and finds the part of a map that people share.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `format.rs` | Describes every file and byte |
| `recording.rs` | Finds recordings, and loads one into memory |
| `area.rs` | Leaves out the places where hardly anyone goes |

## Rules

- Old recordings have to stay readable, so the layout of `Capture` and `Entry` must not change.
- Both have 20 bytes, because a recording is loaded as one list of slots.
- A recorder may still write, or may have been cut off, so ignore half a capture at the end.
- A recording of 10 hours has about 800 MB, so never copy one without need.
- Times are unix times in milliseconds, places are in inches with z up, and angles are in degrees.

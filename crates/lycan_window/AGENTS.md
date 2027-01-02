# lycan_window

This library has the window of the viewer with all of its cards and controls, written in Slint.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.
What the controls do is in [lycan_viewer](../lycan_viewer/AGENTS.md).

It is a crate of its own because Slint writes Rust that needs `unsafe`, which the other crates forbid.
Miri can't check it, because its tests call libraries in C.

## Files

| Files | Job |
| --- | --- |
| `ui/app.slint` | Arranges all cards, also in small windows |
| `ui/data.slint` | Is everything that the window and the viewer exchange |
| `ui/parts/` | Has one card or dialog in each file |
| `ui/components/` | Has controls that Material lacks |
| `ui/theme.slint`, `ui/icons.slint` | Have the colors, sizes, font and icons |
| `ui/material/` | Is a changed copy of Slint's Material library |

## Rules

- The window only shows what `Show` has, and asks for everything with `Do.act`, or `Do.change` for the numbers of an object.
  It decides nothing itself.
- A new `Action` also needs a line in `act` in `interface/desk.rs` or `interface/actions.rs` of the viewer, or nothing happens.
- Use a control from `ui/material` or `ui/components` before you write a new one.
- Take colors and sizes from `Theme`.
- Avoid changes in `ui/material`, and list every one in [CHANGES.md](ui/material/CHANGES.md), because an update of the library would lose it.
- Animate with `animate` and never with `animation-tick()`, which draws forever.
- A control that disappears while it has the focus takes the keyboard with it, so call `focus-view` first.
- Every control works with the keyboard alone, has an `accessible-label`, and is at least 24 pixels high and wide.
- Never tell something by color alone.
- Names in the view have a soft shadow instead of a plate, and `Show.mark-spots` has their places apart from `Show.marks`.
  A name is only drawn again when its `Mark` changes, so never put anything into `Mark` that changes while people move.
  For the same reason everyone keeps their row, and `Spot` says with `z` who is in front.
- Nothing blurs what is behind it, because that costs weak graphics cards more than the whole rest of the window.
- Export new types in `src/lib.rs`.

## Tests

| File | Checks |
| --- | --- |
| `tests/colors.rs` | All text is readable, whatever is behind the glass |
| `tests/controls.rs` | The changes to the Material library work |
| `tests/dialogs.rs` | Dialogs work with the mouse |
| `tests/keyboard.rs` | Everything works with the keyboard alone |

# Changes to this copy

This folder is Slint's Material library 1.1 from [Slint 1.19.1](https://github.com/slint-ui/slint/tree/v1.19.1/ui-libraries/material/src) with the changes below.
Whoever updates it has to make them again, unless Slint has fixed [the ripples](https://github.com/slint-ui/slint/issues/4117) by then.

## Ripples

They now follow [Google's implementation](https://github.com/material-components/material-web/blob/main/ripple/internal/ripple.ts), and `tests/controls.rs` checks them.

| File | Change |
| --- | --- |
| `ui/components/state_layer.slint` | `Ripple` outlives the press, grows from the place of the press to the middle until it covers every corner, has a soft edge and fades out. `StateLayerArea` no longer lights up the whole control on top of it |
| `ui/components/switch.slint`, `ui/components/navigation_bar.slint` | They use the new `Ripple` |
| `ui/styling/material_animations.slint` | The times are Google's |
| `ui/components/state_layer.slint`, `ui/components/extended_touch_area.slint` | Losing the focus ends the press of a key, which otherwise lasted forever |

## Other fixes

| File | Change |
| --- | --- |
| `ui/components/slider.slint` | It counts from `minimum`, `stop_count` always rounds, it is as tall as its handle, and screen readers move it by whole steps |
| `ui/components/slider.slint`, `ui/components/switch.slint` | Only the user causes their callbacks, not the program |
| `ui/components/state_layer.slint`, `ui/components/switch.slint`, `ui/components/slider.slint` | `FocusRing` shows which control has the keyboard |
| `ui/components/state_layer.slint` | Tooltips are Slint's own, which wait a moment and which nothing covers. They are below the control and don't come back after a click, which only hides them because Slint 1.19.1 panics when one in a dialog goes away |
| `ui/components/scroll_view.slint` | The bar always shows and stays inside, because nothing else tells that there is more |
| `ui/components/menu.slint` | The arrow keys move through a menu, a check mark shows the current item, screen readers know the items, rows are 40 pixels high, and it is a pane of glass with rounder corners |
| `ui/components/list_view.slint` | It has `ensure_row_visible`, like Slint's own list |
| `ui/components/segmented_button.slint` | Its padding is smaller, so that three buttons fit in a card, and screen readers can press them |
| `ui/components/dialog.slint` | `Esc` closes a dialog wherever the focus is, `key_pressed` gets all other keys, it is a pane of glass, and screen readers read its title and `description` |
| `ui/components/icon.slint` | Screen readers skip icons, because the control around them has a name |
| `ui/components/tab_bar.slint` | The highlight of secondary tabs has round corners |
| `ui/components/text_button.slint`, `ui/components/icon_button.slint`, `ui/components/filled_button.slint` | `has_focus` tells whether they have the keyboard. `IconButton` also has `focus_offset` |

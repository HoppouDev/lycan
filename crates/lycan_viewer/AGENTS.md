# lycan_viewer

This program shows the running game and recordings in 3D, with people who move and voxels for the time that they spent somewhere.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.
The look of the window is in [lycan_window](../lycan_window/AGENTS.md).

## How it works

Slint owns the window, the keyboard and the mouse, and Bevy draws the 3D view into a picture that Slint shows behind its cards.
Both run in one thread, and Bevy only goes on when something changed or the map moves.

1. A key or button becomes an `Action`, which `interface.rs` handles itself or hands on to `act.rs`.
2. `act.rs` changes `Settings`, `Playback`, `Chosen` or the camera.
3. The systems in `viewer.rs` update the view, and those in `parts` write the result into the window.

`W`, `A`, `S` and `D` move the camera for as long as they are held, so they don't become an `Action` for `act.rs`.
`Desk::listen` notes in `Driving` which keys are held, and `camera::drive` flies where the camera looks, or moves the map in 2D.
The wheel sets how fast in `Flight`, but it zooms in 2D and while the camera follows someone.
While a button is held in 3D, the mouse looks around on the spot, or around whoever is followed.
`Desk::hold` locks and hides it for that, and then only `Ear` hears how it moves, because Slint gets no places any more.
X11 can't lock it, so there the places have to do.

`workshop.rs` reads recordings and builds voxels in the background, and `live.rs` does the same for the running game.
The running game is a recording in memory that is replaced about twice a second, so everything that works with a recording also works live.
Its newest captures are in `Live::recent`, which the view reads directly, so people are shown a tenth of a second after the game.
Use `Opened::captures` for where people are, and `Opened::known` for a moment that the diary has to know.

`render/layer.rs` keeps the voxels and the map as two pictures, because sending rays takes far longer than everything else.
Rays are only sent again when something in `Shown` differs, and until enough frames are averaged.
People are drawn in front of both pictures, and averaged once the voxels are finished.
While the window has the focus, `Rest::is_live` lets the map go on, with water that flows and plants that sway.
It is then drawn with every refresh of the screen, and each frame is blended into the last ones where nothing moved away.
Without the focus, time stops for the map, and its last picture stays until the view changes.
When nobody moves either, the camera is off and nothing in 3D is drawn at all, also while time goes on.
People only count as moving once someone in the view got half a pixel farther, which `people::watch` finds out.
`Desk::plan` in `interface.rs` then waits until the next frame can look different, instead of drawing with every refresh of the screen.
It also keeps the program at 30 frames in a second while another window has the focus, if `Settings::is_calm` is set.
While voxels grow, as in the running game, they are not averaged, because their light would change with each new build.
Rays jump over everything that is empty or below the least level, by what `jumps.rs` in `lycan_volume` packs for the shader.
Fog first gets a ray for every fourth pixel in both directions, then for every second one, and then for the rest.
Each time, pixels whose neighbors look the same are blended from them, and need no ray.
`map.rs` lets `lycan_map` read the map of the game in a thread, and gives it to `Land::show` in `render/map/`.
Each camera has a second one below it that draws only the map, with exactly the same projection and size.
Bevy draws all copies of a shape together, and leaves out what is hidden behind others by `OcclusionCulling`.
Moss is a third of all triangles, so each copy stands there once per form in `Shape::forms`, and its `VisibilityRange` picks the one for its distance.
The view from above always has the simplest form, because its camera is 2 km high.
Rays end where the map is, and people behind it shine through as they do behind the surface.
The map has the light and the colors of the game, which are not those of Bevy.
`render/map/materials/light.wesl` lights each surface, and `render/map/materials/grade.wesl` turns the light into colors once `blend_map` in `render/voxels/voxels.wesl` adds the frame to the picture of the map.
That pass also puts the sky where nothing else is, but not behind a map that is cut open.
`MapSun` and `AmbientLight` carry the light of the map to the shaders, so their numbers have no unit.
Everything toward the sun throws a shadow, however far away it is, and never limit that by what the camera sees.
The game does limit it, so some places that are sunny there are shady here, but shadows of high trees would come and go with each turn.
`render/map/shadows.rs` keeps the shadows until the camera, the sun or the map changes, so nothing that throws one may ever move.
`render/map/materials/surface.wesl` has ports of all shaders for things and plants, and `render/map/materials/ground.wesl` that for the ground.
`surface.rs` picks the variant for each `Kind` of material, and only that needs its textures.
Bevy binds all of these materials together, because sorting copies by material takes the processor longer than everything else.
Cards that can't do that take the other branch of each `@if(BINDLESS)`, so both need a new texture.
The pass for the depth cuts all holes, and the one for the color only draws where the depth is exactly the same, so both have to move corners in the same way.
What differs from copy to copy, such as the wind or the color of a flower, is calculated from its place in the shader, so that copies stay copies.
Plants that sway need a larger `Aabb`, or they vanish at the edge of the view.
`render/map/materials/water.wesl` is a port of the shader of the game for water, and `water.rs` its material.
Bevy draws it after everything else on the map and gives it the picture and the depth of that, so rays end at the ground below the water.
Water and wind follow the clock of Bevy (`globals.time` in shaders), which counts real seconds like that of the game.
Never change materials to move something, because Bevy then prepares all of their copies again.
`flow` in `map.rs` stops this clock without the focus, and while a picture is saved, which averages many frames.
Everything else needs `Time<Real>`.
Crowns of trees and far scenery are in `Land::outside`, which only shows while the camera is in the area where one can walk, or with `Scenery::Whole`.
`Land::sun` is where the sun of the map is, and lights people and voxels too.
The camera of the map only draws when `Rest::needs_map` says so, and the voxels wait for its picture.
The mouse and the scale take the nearer of voxels and `Terrain::hit`.
Each layer of the view has a switch in `Settings`, such as `has_voxels` and `has_people`.
Hidden voxels are an empty box for `Rays`, because their pass also draws the map.
`Settings::has_map` hides everything of it, and then only the sun is another one than without a map.
In 2D, `Pilot::is_flat` keeps the camera straight above with north up, and it has no perspective.
There, `Look::Flat` adds up the time in each column, whatever look is chosen for 3D.
Whatever changes how voxels look belongs into `Rays` or `Shown`, or the view keeps showing the old picture.

## Files

| Files | Job |
| --- | --- |
| `main.rs`, `lib.rs`, `stage.rs`, `interface.rs` | Start the program, run Bevy without a window, and connect it with Slint |
| `viewer.rs` | Lists the Bevy systems in their order, and opens recordings |
| `recording.rs`, `diary.rs` | Sum up a recording, with who was there when |
| `live.rs` | Follows the running game |
| `playback.rs`, `now.rs`, `people.rs` | Tell and show where everyone is at the shown moment, and what they do |
| `camera.rs`, `picture.rs` | Move the camera, and save pictures |
| `act.rs`, `keys.rs`, `settings.rs`, `status.rs`, `saved.rs` | Have the actions, keys, settings, messages, and what the next start remembers |
| `parts/` | Fills one part of the window in each file |
| `map.rs` | Reads the map of the game, and lets its water and wind move |
| `workshop.rs` | Reads recordings and builds voxels in the background |
| `render/` | Draws voxels and the map with its own shaders, and has the materials of the map and all colors |
| `scene.rs` | Draws views for the benchmark in `benches/` |
| `text.rs`, `words.rs` | Write times and names |

## Rules

- Never do slow work in a system, because the window stands still meanwhile.
  Give it to the thread in `workshop.rs`.
- Draw nothing while nothing happens, except for the map while the window has the focus.
  Each changed property of the window draws all of it again, so round numbers to what a pixel can show.
  A system that needs another frame writes `RequestRedraw`, and a thread calls `Wake`.
- The running game needs the processor and the graphics card more, so the live view rests between two builds of voxels.
- People always move in the live view, so whatever waits for them to rest never happens there.
  Voxels must not depend on them, and only a slow camera may lower the resolution.
- Whatever leaves out captures picks the first one of each `beat` in `lycan_recording`.
  Counting from the shown moment would pick others each time, and lines would tremble.
- Add a key only to the list in `keys.rs`, which the keyboard, the tooltips and the help share.
- Slint and Bevy share a graphics device, so update both together, and only when they use the same version of wgpu.
- The world is in meters with y up, and `place` in `lycan_recording` converts to it.
- A `Moment` counts from `Recording::begin`, and a `UnixTime` from 1970.
- Recordings go to the trash and are never erased.

## Tests

These need a graphics card, and draw into pictures that nobody sees:

```sh
cargo test --release -p lycan_viewer tests:: -- --ignored --test-threads=1
```

Several at once make shaders so late that a view can rest before someone's figure is there.

Tests must not read or change the settings of the user, so only `run` in `lib.rs` may open `Store`.

## Speed

This measures how long the graphics card takes for a frame, so run it before and after a change to `render/`:

```sh
cargo bench -p lycan_viewer --bench render
```

`RECORDING` can name the folder of a real recording, and `WGPU_ADAPTER_NAME` the graphics card.
Below each case are the average times for the processor and for each pass.
Both have to stay below 5.5 ms for a screen that shows 180 frames in a second.
Give each new pass a span, or its time is missing.

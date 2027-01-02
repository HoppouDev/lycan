# lycan_viewer

This program shows the running game and recordings in 3D, with people who move and voxels for the time that they spent somewhere.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.
The look of the window is in [lycan_window](../lycan_window/AGENTS.md).

## How it works

Slint owns the window, the keyboard and the mouse, and Bevy draws the 3D view into a picture that Slint shows behind its cards.
Both run in one thread, and Bevy only goes on when something changed or the map moves.

1. A key or button becomes an `Action`, which `interface/desk.rs` handles itself or hands on to `actions.rs`.
2. `actions.rs` changes `Settings`, `Playback`, `Chosen`, `Inspector` or the camera.
3. The systems in `viewer.rs` update the view, and those in `interface/parts/` write the result into the window.

### Camera

`W`, `A`, `S` and `D` move the camera for as long as they are held, so they don't become an `Action` for `actions.rs`.
`Desk::listen` notes in `Driving` which keys are held, and `camera::drive` flies where the camera looks, or moves the map in 2D.
The wheel sets how fast in `Flight`, but it zooms in 2D and while the camera follows someone.
It then zooms to the eyes of whoever is followed, wherever the mouse is, and stops 1 m before them.
While a button is held in 3D, the mouse looks around on the spot, or around whoever is followed.
`Desk::hold` locks and hides it for that, and then only `Ear` hears how it moves, because Slint gets no places any more.
X11 can't lock it, so there the places have to do.

In 2D, `Pilot::dimensions` keeps the camera straight above with north up, and it has no perspective.
There, `Look::Flat` adds up the time in each column, whatever look is chosen for 3D.
The mouse and the scale take the nearer of voxels and `Terrain::hit`.
That looks through the whole map, so `camera::measure` only does it for the scale after the camera, the map or the voxels changed, and at most ten times in a second.

### Recordings

`workshop/` reads recordings, follows the running game and builds voxels, all in the background.
The running game is a recording in memory that is replaced about twice a second, so everything that works with a recording also works live.
Its newest captures are in `Live::recent`, which the view reads directly, so people are shown a tenth of a second after the game.
Use `Opened::captures` for where people are, and `Opened::known` for a moment that the diary has to know.

### Rest

[lycan_render](../lycan_render/AGENTS.md) draws voxels and the map, and `camera::rest` tells it when a view comes to rest.
With a map, the view is drawn with every refresh of the screen, whatever moves.
`Desk::plan` starts each picture as soon as the window has the one before, because the world and the graphics card together may need longer than a refresh.
`Settings::is_steady` draws it only 30 times in a second while the camera rests.
`camera::rest` keeps this `BEAT`, and the window waits for it in `Desk::plan`.
Without one, the camera is off when nobody moves, and nothing in 3D is drawn at all, also while time goes on.
People then only count as moving once someone in the view got half a pixel farther, which `figures::watch` finds out.
`Desk::plan` in `interface/frames.rs` then waits until the next frame can look different, instead of drawing with every refresh of the screen.
`Settings::resolution` draws fewer pixels of the map and of voxels at all times, while names and cards stay sharp.
While another window has the focus, `Settings::is_calm` keeps every view at 15 frames in a second.

### Map

`map.rs` lets `lycan_map` read the map of the game in a thread, and gives it to `Land::show`.
It reads everything again once another recording or another process of the game is shown and Steam updated the files meanwhile.
Before that, `prepare` lets `lycan_map` copy the pinned version of Mouse Fishing if there is no copy yet, so updates of Steam only count for other maps.
Once there is a player, it does the same with their wardrobe for `Cast::show`.
Animals have one wardrobe each, which another thread reads one after the other once the map is there.
`Settings::textures` limits the size of the textures of both, and another choice reads the files again but only replaces the textures, so changed objects stay as they are.
Each person in `figures/` is one, with the outfit that `Opened::outfit` knows, and `act.rs` moves it by playing the animations of the game up to the shown moment.
After a jump in time it starts 8 seconds earlier, so the same moment always looks the same.
While someone is a ragdoll, `Motions::fallen` knows how each limb is turned in the world and where the hips are, and `act.rs` lays their bones down like that.
`swing.rs` then lets `Skeleton` swing ears, hair and skirts, which only depends on the last frames.
`interface/parts/marks/` then puts a name over the head of everybody in the view, however far they are and even if names cover each other.
People of whom only places are known move as `playback/guess.rs` guesses.
The recorded value for sitting is also on while someone slides, so `Act` first finds out who really sits.
`Act` keeps the events of the animations of the last seconds, such as the one at which a hand takes a rod.
`gear.rs` puts things where they are by those events and by what `recording/gear.rs` knows, so it needs nothing from the last frame.
`wake.rs` remembers what people stirred up in the last seconds, such as splashes, dust and footprints, which no recording has.
`dew.rs` finds out who touched which drop of dew since the last rain.
`dandelions.rs` puts the tops of dandelions on the map, which are no part of it because people take them along.
It also finds out who flies with one, from `Channel::Dandelion` or from how fast they get up beside a whole one.
Whoever has the motions of a recording must use `everyone_in` instead of `everyone`, which would wait for them forever.
`fireworks.rs` shows launchers and works out from where rockets were what they leave in the air, so a moment looks the same after a jump.
A rocket bursts once a later look finds it gone or still at the same place, because the game never removes those for a new rank.
Its name tells whether it comes from a player, a won raid or a new rank.
`keepers.rs` puts the shopkeepers of the map into their shops and decides whom they look at.
In the game they only see the player at each computer, so here the followed person comes first, then whoever tries on clothes, then whoever has their attention already, and then whoever came first.
It looks at who is near on a fixed grid of times from 68 seconds before the shown moment, so that a moment looks the same after a jump.
The cat looks at the followed person or whoever is nearest, wherever they are, and leans in when anybody is near.
`animals.rs` shows the ducks, bees and snails of `Motions::things`.
What they do comes from their motions, and is guessed from their places if a recording has none, always the same for the same time.
`reel.rs` plays the animations of everyone who is no player, as `act.rs` does for players, and lets those rest who are too far from the camera.
`effects.rs` then lists all small effects of the moment for `lycan_render`, which works out their particles from when they began.
Recordings say which face someone makes, so there are no rules for that either.
They also say where eyes look, except for the small movements that `act.rs` adds, which are random at each computer in the game.
They are capsules while there is no wardrobe, such as in other games.
`Rest::is_live` lets the map go on for as long as there is one.
`clock.rs` stops the clock of wind and water without a map.
Everything else needs `Time<Real>`.
`weather::follow` alone decides on the weather, and gives it to the renderer as a `Change`.
It comes from the clock of the game at the shown moment, or from `Settings::weather`.
What the user picks is there at once, because a slow change would first show what was picked before.
New recordings also have it as `Channel::Weather`, which the viewer does not use yet.
`figures/things.rs` carries shells and the seats of swings to where a recording has them.
Shells are found on the map by their name and id, and seats by their place, because the map only has the pictures of those.
If no seat is recorded, a swing follows whoever sits on it, who then sits and turns with it unless their animations are known.

### Objects

While the list shows the scene, `Inspector::is_open` is set, and clicks and the arrow keys pick objects of the map instead of people.
`Objects` in [lycan_render](../lycan_render/AGENTS.md) has all of them, and `Catalog` those that match the search.
Someone who is picked stays so meanwhile, but only the card of the object is shown.
The numbers in its card become an `Edit`, which `objects::edit` gives to `Objects::put` in the units of the s&box editor.
The arrows, rings and the knob of `objects/handles.rs` do the same with the mouse, and `steer` leaves alone what `Handles::at` finds.
They are drawn as they are in the last frame, so nothing else has to know the camera to find them.
Objects of which the map shows nothing are only there to bump into, or notice people, so nobody can click on them, and the list says so.
There are thousands of objects, so the list follows the camera only every few seconds.

In the live view, `objects/remote.rs` keeps the running game like `Objects`, through the socket of `edits.rs` in [lycan](../lycan/AGENTS.md).
It compares everything that differs from the map with what the game was told last, so nothing else has to report a change.
`workshop/follow.rs` tells it which game runs.
The game only answers one window at a time, so `Reach` only promises a change after that answer.
The game has a landscape in one piece, so the first change of a piece makes `Remote` read it again in a thread and send all pieces as new objects.
Until the game has made them, their `Reach` is `Soon`, and their changes wait.

### Layers

Each layer of the view has a switch in `Settings`, such as `has_voxels`, `has_people` and `has_animals`.
Hidden voxels are not built, because they take most of the memory and of the processor.
`Built` is missing then, but `Places` always knows where people were.
Their last pass goes on with an empty box in `Rays`, because it also draws the map, but no rays are sent.
`Settings::has_map` hides everything of it, and then only the sun is another one than without a map.

## Files

| Files | Job |
| --- | --- |
| `main.rs`, `lib.rs`, `stage.rs` | Start the program, and run Bevy without a window |
| `interface/` | Connects Bevy with the window, with a file each for actions, keys, the mouse, frames and lists |
| `interface/parts/` | Fills one part of the window in each file |
| `viewer.rs` | Lists the Bevy systems in their order |
| `opening.rs` | Opens recordings, and shows what the workshop made of them |
| `voxels.rs` | Orders voxels, and says how the view shows them |
| `recording/` | Has the opened recording, with sums, outfits, where animals, shells, swings and fireworks are, fishing gear with fish, what animations follow and a diary of who was there when |
| `workshop/` | Reads recordings, follows the running game, and builds voxels in the background |
| `playback/` | Moves through a recording, and tells where everyone is and was, or guesses how they move |
| `people/` | Knows who is there, who is chosen, and what everyone does |
| `figures/` | Shows people as moving characters or capsules, with what they hold, and their trails |
| `view.rs`, `wake.rs` | Have what the camera and all that it shows share, and let threads wake up the program |
| `camera/` | Moves the camera with the mouse, with keys, on planned ways and with people, and lets it rest |
| `picture.rs` | Saves pictures |
| `settings.rs`, `status.rs`, `saved.rs` | Have the settings, messages, and what the next start remembers from `config.hcl` |
| `objects/` | Knows which object of the map is picked, marks it, and changes it, also in the running game |
| `map.rs` | Reads the map of the game, and what characters wear |
| `clock.rs` | Lets water and wind move |
| `weather.rs` | Decides which weather the map shows |
| `scene.rs`, `scene/` | Draw views for the benchmarks in `benches/`, and crowds together with the window |
| `text.rs` | Writes times and names |
| `tests/` | Checks on the graphics card what several of them do together, with a file for each topic |

## Rules

- Never do slow work in a system, because the window stands still meanwhile.
  Give it to the threads in `workshop/`.
- Draw nothing while nothing happens, except for the map.
  Each changed property of the window draws all of it again, so round numbers to what a pixel can show.
  A system that needs another frame writes `RequestRedraw`, and a thread calls `Wake`.
- The running game needs the processor and the graphics card more, so the live view only adds what is new to voxels, on a quarter of the cores.
  New places only count once everything is built again, and that may only take 1 % of the time.
  The old voxels are gone by then, so `Built` only has a weak link to them, and the mouse meets the map until the new ones are there.
- People always move in the live view, so whatever waits for them to rest never happens there.
  Voxels must not depend on them, and only a slow camera and `Settings::resolution` may lower the resolution.
- Whatever leaves out captures picks the first one of each `beat` in `lycan_recording`.
  Counting from the shown moment would pick others each time, and lines would tremble.
- Add a key only to the list in `interface/keys.rs`, which the keyboard, the tooltips and the help share.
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
A view with a map only draws on its beat, so let time pass with `draw` instead of `Stage::update`.

Tests must not read or change the settings of the user, so only `run` in `lib.rs` may open `Store`.
Those of `saved.rs` have a folder of their own.

## Speed

This measures how long the graphics card takes for a frame, so run it before and after a change to `lycan_render`:

```sh
cargo bench -p lycan_viewer --bench render
```

`RECORDING` can name the file of a real recording, and `WGPU_ADAPTER_NAME` the graphics card.
Below each case are the average times for the processor and for each pass.
Both have to stay below 5.5 ms for a screen that shows 180 frames in a second.

This measures frames with 60 people who walk, sit and fish, with the lowest and the default settings, with half of the resolution, and also the window in front of them:

```sh
cargo bench -p lycan_viewer --bench crowd
```

`benches/made_up/` makes up their recording, so nothing in it comes from real people.
It needs the map of the game, and takes `WGPU_ADAPTER_NAME` too.
`SIZE` is the size of the window, such as `1920x1080`.
`PICTURES` can name a folder for a picture of each case, which shows whether a change looks the same.

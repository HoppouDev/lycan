# lycan_render

This library draws voxels and the map of the game into the pictures of Bevy cameras, with its own shaders.
It knows nothing about recordings in files, settings or the window.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Views that rest

`layer.rs` keeps the voxels and the map as two pictures, because sending rays takes far longer than everything else.
Rays are only sent again when something in `Shown` differs, or while a shader is missing.
Trails and capsules are drawn in front of both pictures.

`Rest` tells whether something is missing in the last frame, and the program that uses this library calls `Rest::go_on` for each frame.
`Rest::is_live` lets the map go on, with water that flows and plants that sway.
Otherwise the last picture of the map stays until the view changes.

No frame is mixed with others, so each one gets smooth edges from Bevy's `Smaa`, unless its camera has none.
That compares colors as if they were spread as eyes see them, so `edges.rs` bends them before it and undoes that afterwards.
Without this, edges in the dark stay jagged.

No camera lets Bevy clear, tonemap or copy its picture, because each of these is a pass over every pixel.
`finish.rs` clears it instead, and the last pass writes right into what the user sees, with the noise that hides steps between colors.
If a view shows nothing but the map, `finish::choose` has `show_map` draw all of it in a single pass.
`Halved` has how many pixels are drawn, and `edges.rs` blends the whole picture from them, in the last pass unless edges have to be smooth.

## Voxels

Rays jump over everything that is empty or below the least level, by what `jumps.rs` in [lycan_volume](../lycan_volume/AGENTS.md) packs for the shader.
Fog first gets a ray for every fourth pixel in both directions, then for every second one, and then for the rest.
Each time, pixels whose neighbors look the same are blended from them, and need no ray.
Characters are part of the map and move, so voxels must not depend on where it is after they were drawn.
The surface ignores the map until it is shown, and fog ends where the map was then.
`show_fog` calculates it anew for pixels where something moved since.
It takes the fog of the pixel next to it at edges of plants, which only sway, because a few rays all over the picture take as long as many.

## Map

A thread turns a map into `Ready`, and `Land::show` puts it into the world with the next update.
Each camera has a second one below it that draws only the map, with exactly the same projection and size.
It only draws when `Rest::needs_map` says so, and the voxels wait for its picture.

Bevy draws all copies of a shape together, and leaves out what is hidden behind others by `OcclusionCulling`.
Moss is a third of all triangles, so each copy stands there once per form in `Shape::forms`, and its `VisibilityRange` picks the one for its distance.
Everything else with many triangles has such forms too, each of which is only used where nobody could see the difference.
The view from above always has the simplest form, because its camera is 2 km high.
Crowns of trees and far scenery are below `Land::outside`, which only shows while the camera is in the area where one can walk, or with `Scenery::Whole`.

## Light

The map has the light and the colors of the game, which are not those of Bevy.
`light.wesl` lights each surface, and `grade.wesl` turns the light into colors in `draw_map` in `voxels/map.wesl`.
Surfaces reflect the sun, and the pictures of `probes.rs` where the map has some, which is only near its start.
`probes.wesl` blends those as the game does, so they carry other numbers than what Bevy means by them.
Mist near them gets light from their blurriest level, blended with the same ranks.
`MapSun` and `AmbientLight` carry the light of the map to the shaders, so their numbers have no unit.
`Land::sun` is where the sun of the map is, and lights people and voxels too.

`cascades.rs` splits the shadows of the sun into parts like the game, and `shadow.wesl` reads them like its shaders.
All but the last part only know what is up to 4,096 inches nearer to the sun, so high trees shade a place from far away that is sunny from nearby.
Nothing beyond the last part is in the shade, and a copy throws no shadow if the map turns that off.
The lowest level has a short shader of its own, which `light::choose` picks with the filter of Bevy for the camera, so no material changes.
`Shadows` has the levels of the game, and `Shadows::Whole`, with which everything toward the sun throws a shadow.
The view from above always has that one, because it has no distance that could limit anything.
Bevy only knows its own parts, so `light.rs` replaces them in each frame, and `clip_shadow` cuts off what is nearer to the sun than a part begins.
`shadows.rs` keeps each part of the shadows until the camera or the map changes, or a bone or a carried object moves by half a pixel of that part.
The sharpest part is drawn again with every movement, because plants sway in it, while they stand still in the others and throw no shadow at the lowest level.
It has to stay behind `MapSun` in the lights of a view, because the shaders take the first one for the map.

Those shadows miss what is thinner than a few centimeters, or as close as that to what is behind it, such as hair before a face.
`contact/` finds these in the depth of the picture like the game does, and puts them into a picture that `surface.wesl` and `ground.wesl` read.
It does so in a compute pass before anything is drawn, where 64 pixels on the same ray share what they read, because each has to look at 60 others.
`blocks` cuts the picture into the strips for that, and its test checks that exactly one ray draws each pixel, because these shadows would flicker with more.
That picture only grows, in large steps, because all materials have to be prepared again for a new one.
Only solid surfaces are in that depth, so balls of dust get no such shadows, and the lowest level leaves them out.

Characters keep about half of their own colors, so their pixels have `MARK` as alpha, and `grade.wesl` looks for that.
In haze they lose them, so `layer.rs` gives `draw_map` the haze after it noticed what changed, because voxels stay the same.
Whatever light goes through has to blend with `see_through` in `materials/mod.rs`, or the mark behind it gets lost.

## Air

`Land` has the weather of its map, and `CurrentWeather` is the one that it shows.
Light, haze and everything else calculate what they need from both with `Weather::air`, so nothing has to be kept from one frame to the next.
`haze/` fills a picture of the air between the camera and everything else, with the light that haze adds and how much it hides.
What throws shadows also leaves shafts of light in mist, with the same parts as on surfaces.
Each cell looks for the sun at places that never change, because shafts of light flicker otherwise.
Mist only shows with `HasMist`, because the game has none without volumetric fog.
It reaches as far as in the game, and a few layers behind that have the haze that hides what is far away.
That haze has the color of the sky, or its own color with a glow around the sun, or something in between.
`show.wesl` puts it over everything solid, and the sky behind that, but not behind a map that is cut open.
Whatever is drawn later, such as water, glass and sprites, has to read the picture itself with `haze.wesl`.
Without mist, haze only depends on where the camera looks, so the picture is filled again only when that or the weather changes.
The view from above has no haze, because nothing is farther away there.

All clouds share one square on the whole view, whose shader goes through them from the front until nothing shines through.
With a square for each cloud, most of the time went into clouds behind others.
Only the material of the clouds changes, whenever one of them ends.
Clouds and particles leave the alpha of the picture alone, which says where there is a map and what keeps its own color.

Rain and small effects such as splashes are particles that `bevy_hanabi` moves on the graphics card.
All drops of the rain are created once in `map/particles/rain.rs`, and each falls again and again to another place.
They end at the heights of `heights.rs`, which leaves don't raise.
Everything about small effects goes through `Effect::births` in `map/particles/points.rs`, which says how each of their particles begins.
Each sort of particles is a single effect of hanabi, whose look is a function in `looks.wesl`.
`follow.rs` hands over what is born in a frame, and moves the clock of hanabi on by what passed in the recording.
Particles move in steps of fixed length, so a moment looks the same after playing up to it and after a jump.
After a jump, `generation` ends all older particles, and those that should be there by then are born with their age.
Water writes its depth but hides no particles in the game, so they only end at what is in the prepass.
Stars and sparks of fireworks add their light with `AlphaMode::Add`, so `shining` only takes away what the haze swallows.
The game lets them glow with bloom, for which `Sort::Glow` stands in.
Without bloom, `VIVID` keeps them dim enough to show their color.
The balls of dust behind someone who slides are the only solid ones, so they are spheres with the light of the map.
They are in the prepass too, which lets them throw contact shadows, and vanish pixel by pixel with the noise of the game.

## Materials

`surface.wesl` has ports of all shaders for things and plants, `ground.wesl` that for the ground, `water.wesl` that for water and `glass.wesl` that for glass.
`surface.rs` picks the variant for each `Kind` of material, and only that needs its textures.
Nearly everywhere, only two layers of the ground meet, so `ground.wesl` blends those without the arrays that more of them need.
Footprints are hollows that `prints.wesl` presses into the ground before any light falls on it, like the decals of the game.
`map/prints.rs` packs all of them into one buffer with a grid, so that each pixel only looks at those near it.
That buffer always has the same size, because the material would be prepared again otherwise.
Skin is one of these variants, and `face.wesl` has the port for faces, whose pictures lie above each other.
`wings.wesl` has the port for insects that fly, which shows copies of a wing that fade out behind it.
Bones move corners in the vertex shader that all passes of `surface.wesl` share.
Faces are drawn after lenses because of `AFTER_LENSES`, so lenses only tint the skin as in the game.
Both add the haze before them themselves.
Bumps need the directions of the texture, which only the meshes of materials with bumps keep.
Bevy binds all of these materials together, because sorting copies by material takes the processor longer than everything else.
Cards that can't do that take the other branch of each `@if(BINDLESS)`, so both need a new texture.
`Repaint` replaces all pictures at once, and a frame later has all materials prepared again, because they keep the pictures that they had.

The pass for the depth cuts all holes, and the one for the color only draws where the depth is exactly the same, so both have to move corners in the same way.
Bevy draws water and glass after everything else on the map and gives them the picture and the depth of that, so rays end at the ground below the water.
`map/blur/` replaces that picture, because Bevy's has no faces and no blurred copies for rough glass.
Each copy is half as large as the last, with the filter of the game, and glass picks one by its roughness and by how far away things are behind it.
What is in front of the nearest glass or water gets the blurred colors of the last frame instead, or it would smear into the glass around it.
It is only made while water or glass is in the view, which the processor finds out, and water alone needs no blurred copies.
Only faces and lenses are drawn again for it, so glass hides clouds behind it.
Rain and small effects show through it, because they only look into the prepass.
Water and wind follow the clock of Bevy (`globals.time` in shaders), which counts real seconds like that of the game.

## Characters

A thread turns a wardrobe into `Costumes`, and `Cast::show` gives it to all characters of its species with the next update.
Players, shopkeepers and animals are all characters, but only players have things to hold, a grip and pictures for effects.
Whoever wants to show someone spawns a `Character` with an outfit, and moves its entity.
Its `Skeleton` then has all bones in one list, and `Skeleton::pose` turns them, for which `Cast::animations` has the animations.
Whoever changes a pose also calls `settle`, or `swing` for hair, ears and skirts, and the list then knows where each bone is on the map.
Each bone has an entity too, but without a `Transform`, because Bevy would take longer to go through thousands of them than everything else here.
`skeleton::publish` only gives those entities the finished places, which the meshes follow.
Bones stay in inches with z up, like all their values from the game, and the root between them and the character turns and scales everything.
Those with morphs also have `MorphWeights` on their entity, which are 0 until somebody sets them.
Clothes follow the bones of the body with the same names, and only bring the bones that it lacks.
A new outfit replaces the clothes with those bones, so the pose stays.
`forms.rs` gives characters that are small in the view meshes with fewer triangles, because a single hairstyle can have more than 60,000.
Each part of a mesh only names the bones that move it, because all of them go to the graphics card in each frame.
A new `Character::face` only replaces the material of the face, so nothing blinks.
`Gaze` says where its eyes look, and reaches `face.wesl` as the `MeshTag` of the face, so all with the same face still share a material.
Whatever they hold is a `Thing`, which is no part of an outfit, because a new outfit spawns all of its parts again.
Whoever spawns one also moves it, and `Cast::grip` says where a rod belongs.
All fishing lines share one straight mesh, which `Line::stretch` turns toward the bobber and the shader lets hang down by its `MeshTag`.

`Moves` on the character, and `Falls` and `Links` on the entities of its bones have the physics values of the game.
They depend on no physics engine, and nothing uses them so far.

`Objects` has the things on the map that someone can move, turn, resize and hide.
Each `Part` keeps the place that the map gave it, and its new place is always worked out from that, so nothing drifts and a reset is exact.
Objects take everything along that is in them.
`Objects::let_pass` changes nothing here, and only says what the running game should do.
`Objects::carry` puts shells and swings where a recording has them, in every frame and only for as long as it is called with them.
It wins over what someone changed, except while they hold that object.
While someone still moves an object, voxels wait, and they start over once `Objects::hold` lets go of it.
The rain, water, dew, prints and reflections stay where the map had them.
`outlines::draw` shows what others bump into of an object as lines, which `lycan_map` has as `Obstacle`.
It only makes them for objects with `Objects::outline`, because the shapes of a map have millions of edges.

## Files

| Files | Job |
| --- | --- |
| `lib.rs` | Adds all passes in their order |
| `rest.rs`, `layer.rs`, `edges.rs` | Bring a view to rest, keep its pictures, and make its edges smooth |
| `finish.rs`, `finish.wesl` | Begin and end the picture of each camera |
| `stroke.rs` | Fills a picture with one pass |
| `voxels/` | Keeps the voxels on the graphics card, and shows them as `surface.wesl`, `fog.wesl` or `flat.wesl` |
| `voxels/rays.wesl`, `voxels/volume.wesl` | Send rays through the voxels, and find levels in them |
| `voxels/picture.wesl`, `voxels/map.wesl` | Read the pictures of other passes, and give that of the map its colors |
| `map/` | Puts maps into the world, with their cameras, their light and their shadows |
| `map/repaint.rs` | Replaces the textures of the map and of characters by sharper or simpler ones |
| `map/objects.rs` | Changes where objects of the map are, and whether they are shown |
| `map/outlines.rs` | Draws what others bump into of objects as lines |
| `map/characters.rs` | Puts characters into the world, with their bones, their outfits and their physics values |
| `map/things.rs` | Shows what characters hold, and the tops of dandelions |
| `map/line.rs` | Draws fishing lines |
| `map/dew.rs` | Lets drops of dew grow and shrink, and fly to whoever touches them |
| `map/contact/` | Finds shadows of what is too thin or too close for those of the sun |
| `map/skeleton.rs` | Keeps the bones of characters, moves them, and lets some of them swing |
| `map/forms.rs` | Shows characters with fewer triangles when they are small |
| `map/haze/` | Fills the air of the map with haze, and shows the sky |
| `map/blur/` | Makes the picture that glass and water show of what is behind them |
| `map/sprites/` | Shows clouds, and lists small effects such as splashes |
| `map/particles/` | Lets hanabi move and show rain and the particles of small effects |
| `map/prints.rs` | Tells the ground where feet left prints |
| `map/heights.rs` | Finds how high the map is for the rain |
| `map/materials/` | Has the materials of the map and their shaders |
| `map/samples.rs` | Makes up maps for tests, also for those of `lycan_viewer` with the feature `samples` |
| `colors.rs` | Has the colors |

## Rules

- Whatever changes how voxels look belongs into `Rays` or `Shown`, or the view keeps showing the old picture.
- Never change materials to move something, because Bevy then prepares all of their copies again.
- Calculate what differs from copy to copy, such as the wind or the color of a flower, from its place in the shader, so that copies stay copies.
- Give plants that sway a larger `Aabb`, or they vanish at the edge of the view.
- Never move anything on the map that throws a shadow, except for characters and through `Objects`, because the shadows are kept.
  `characters::notice`, `objects::carry` and `objects::follow` have them drawn again, without changing the version of the map, which would start the voxels over.
- Give each new pass a span, or its time is missing in the benchmark.

The tests that need a graphics card and the benchmark are in [lycan_viewer](../lycan_viewer/AGENTS.md).

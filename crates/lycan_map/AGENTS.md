# lycan_map

This library reads the maps and characters of the game from the workshop files that Steam keeps, so that a program can draw them.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `map.rs` | Reads a whole map, and says what is missing in it |
| `names.rs` | Gives materials and textures the numbers by which everything else names them |
| `shape.rs` | Describes a mesh that stands in many places |
| `object.rs` | Describes a thing on the map that has a name, and what the running game knows it by |
| `obstacle.rs` | Has what others bump into and what notices them, as lines |
| `landscape.rs` | Builds a model and objects for each piece of a landscape, so that the running game can have them too |
| `addon.rs` | Keeps a copy of the pinned version of Mouse Fishing in the data folder of the user |
| `folders.rs` | Finds the game, and the workshop item with a map and its version, in Steam's folders |
| `resource/`, `kv3.rs`, `json.rs` | Read and write the container of all compiled files, and the two kinds of data in it, of which `heatel` decodes the binary one |
| `scene/` | Finds everything that stands on a map, in its scene, prefabs and painted plants, and the shopkeepers with the areas where they notice people |
| `mesh.rs`, `model/`, `texture.rs` | Describe meshes, and read them, their textures, and the bones, bodies and joints that move them |
| `model/morph.rs` | Reads how the faces of the cat and the body of the snail change their form |
| `model/raw.rs` | Writes models with some triangles of another one |
| `material/` | Reads how surfaces look, with a file for each shader of the game that needs values |
| `light.rs` | Reads the light of a map, and what the game does with colors at the end |
| `probe.rs` | Reads the pictures that surfaces reflect, and which of them are in front |
| `weather/` | Reads the weather of a map with everything that shows it, and picks it by the clock like the game |
| `ground/` | Reads the painted ground, gives it fewer triangles, and knows where feet leave which prints |
| `pieces/` | Takes merged meshes apart, finds copies among their pieces, splits large shapes, and makes simpler forms of moss and of everything solid for far away |
| `cut/` | Cuts meshes at the edge of the area where one can walk, and closes them there |
| `character/` | Reads the body that everyone has, all that it can wear, and how it moves, and dresses it in the outfits of recordings |
| `character/species.rs` | Reads animals and shopkeepers from the same parts |
| `character/gear.rs` | Reads what they can hold, such as fishing rods, bobbers, dandelions and launchers for fireworks |
| `character/fish.rs` | Reads all fish, their size and how people hold them |
| `character/sprites.rs` | Finds the pictures of small effects |
| `animation/` | Reads the animations of the body with what happens in them, and plays the graph of the game that says which of them can be seen |
| `error.rs` | Says why a file can't be used |

## Rules

- Files of the game are only read, and none of them may get into this repository.
  Tests make their own small ones.
  Only ten need those of the game, because they compare the copy of the addon with Steam's folder, put on everything that the game has, play its emotes, look for the object of each shape, for what throws no shadow and for dandelions, take its landscapes apart, and look for all animals, for the wings of bees and for shopkeepers: `cargo test -p lycan_map -- --ignored`.
- `addon.rs` copies a version of the addon only if it has as many files and bytes as Steam says, and only keeps a copy that reads like Steam's folder.
  For a newer version, change all of `VERSION` and `SIZE`, and then look at everything that the update changed.
- An update of the game can change any file, so leave out what is broken and name it in `Map::problems` or `Wardrobe::problems`.
  Nothing in a file may lead to a panic or take all of the memory.
- The head of anything in a file is a struct of `bytemuck`, read with `read_at` or `list_at`.
  Places in files are counted from where they are written, so add `offset_of!` of their field.
- `Mesh`, `Texture` and `Ground` can't be broken, because only their constructors put them together.
- The shaders of the game are not run.
  Those that maps use are ported to [lycan_render](../lycan_render/AGENTS.md), and `material/` and `ground/` read their values.
  Each shader is a `Kind`, and what lacks a texture becomes a simpler one.
  Only faces are left out then, because their material has no pictures of its own.
  A material without a value has the default from the shader of the game.
  Colors in files stay as they are, because only the standard shader converts its own.
- Simpler forms of what bones move are made while all bones are bent, because a straight tail shows no need for the corners between its ends.
- Places are in inches with z up, like in recordings, and triangles are counterclockwise from outside.
- Every `Placement` belongs to an `Object`, except for drops of dew, whose places are not in `Map::placements`.
  The game merges most of a landscape into a few models, so `map.rs` makes an object of each of their pieces and names it after its material.
  `pieces::take_apart` numbers those pieces before large ones are split, so all parts of a piece have the same number.
  `Ids::of_piece` makes up ids for them from those of the landscape, so they are the same each time.
- Whatever moves is no part of a map, such as animals, and `Map::keepers` only says where shopkeepers stand.
  So `model::read` leaves out bones, and only `character/` reads them, with `model::bones`, `model::physics` and `animation`.
  `Weather` only says how much of everything there is, and [lycan_render](../lycan_render/AGENTS.md) moves it.
- All of a `Species` share one `Wardrobe`, and an `Outfit` only has the numbers of its pieces and their colored materials.
  Pieces keep their own places of bones, because some were made for a slightly different body.
  Forms of a part of the body are pieces too, such as `wings_landed=1` for a bee that sits.
- Which animations play is up to the graph of the game, which changes with updates, so never write such rules in code.
  An unknown kind of node passes on the pose below it, and is named in `Wardrobe::problems`.
- `animation/actor.rs` follows the engine of the game exactly, so a change needs a comparison with the bones in the running game.
- Values of physics are those of the files, in inches, kilograms and seconds, and belong to no physics engine.
- The rule in `weather/clock.rs` has to stay exactly like in the game, with all its overflows, or the weather is another one.

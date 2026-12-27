# lycan_map

This library reads the maps of the game from the workshop files that Steam keeps, so that a program can draw them.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## Files

| File | Job |
| --- | --- |
| `find.rs` | Finds the workshop item with a map in Steam's folders |
| `resource.rs`, `kv3.rs` | Read the container of all compiled files, and the data in models and materials |
| `scene.rs` | Finds everything that stands on a map, in its scene, prefabs and painted plants |
| `model.rs`, `material.rs`, `texture.rs` | Read meshes, how they look, and their textures |
| `light.rs` | Reads the light of a map, and what the game does with colors at the end |
| `water.rs` | Reads the values of the shader for water |
| `ground.rs` | Reads the painted ground, and gives it fewer triangles |
| `pieces.rs` | Takes merged meshes apart, finds copies among their pieces, splits large shapes, and makes simpler moss for far away |
| `cut.rs` | Cuts meshes at the edge of the area where one can walk |

## Rules

- Files of the game are only read, and none of them may get into this repository.
  Tests make their own small ones.
- An update of the game can change any file, so leave out what is broken and name it in `Map::problems`.
  Nothing in a file may lead to a panic or take all of the memory.
- The shaders of the game are not run.
  Those that maps use are ported to `render/` of the viewer, and `material.rs`, `ground.rs` and `water.rs` read their values.
  Each shader is a `Kind`, and what lacks a texture becomes a simpler one.
  A material without a value has the default from the shader of the game.
  Colors in files stay as they are, because only the standard shader converts its own.
- Places are in inches with z up, like in recordings, and triangles are counterclockwise from outside.
- Whatever moves is no part of a map, such as animals.

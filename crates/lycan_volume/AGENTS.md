# lycan_volume

This library turns the time that people spent somewhere into voxels, which a program can draw.
It knows nothing about graphics cards, except that its lists have the layout of their textures.

The [main AGENTS.md](../../AGENTS.md) has the commands and rules for the whole project, and [STYLE.md](../../STYLE.md) the style.

## How it works

1. `Area::find` tells which cubes of 1 m belong to a map, because someone flying far above would make it huge.
2. `Voxels::new` finds all stays, which are uninterrupted times of a person in a voxel, and sorts them by bricks of 8 voxels on each side.
   It creates every brick that time in the area can ever spread to, so that `Voxels::grow` can add later stays without another tree.
3. `Voxels::build` adds up those that a `Choice` takes, smooths them, and packs what rays need.
   It only does so again for bricks near a change, and tells which bricks and nodes have to be uploaded.

## Files

| File | Job |
| --- | --- |
| `area.rs` | Finds the part of a map where enough people were |
| `grid.rs` | Says where voxels are in the world |
| `stays.rs` | Tells who was in which voxel, when and for how long |
| `tree.rs` | Finds bricks by their place |
| `smooth.rs` | Spreads the time of a voxel to its neighbors |
| `jumps.rs`, `counts.rs` | Pack for each empty place how far a ray can jump |
| `voxels.rs` | Puts all of this together |

## Rules

- Everything that goes through all captures runs in parallel, and takes most of the time of a build.
  Measure before and after a change to it with a real recording.
- The lists for textures and `jumps.rs` have the layout that `volume.wesl` and `rays.wesl` in `lycan_render` read, so change both together.
- The highest level of a brick must never be lower than one of its voxels, or rays skip it.

# Changes to this copy

This folder is [bevy_hanabi 0.20.0](https://github.com/djeedai/bevy_hanabi/tree/v0.20.0) with the changes below.
Whoever updates it has to make them again.

| File | Change |
| --- | --- |
| `Cargo.toml` | It only has what lycan uses, without tests, examples and the window system X11 |
| `src/lib.rs` | No lint looks at this code |
| `src/points.rs`, `vfx_common.wesl`, `vfx_init.wesl`, `src/render/mod.rs` | With the component `SpawnPoints`, the processor says how each new particle begins, and the spawner does not count |
| `src/modifier/mod.rs`, all templates, `src/lib.rs` | `ShaderWriter` and `RenderContext` have `imports`, because Bevy only loads modules that are named at the top of a shader |
| `src/asset.rs` | `AlphaMode::Blend` leaves the alpha of the picture alone |
| `src/render/mod.rs`, `vfx_render.wesl` | The color pass binds the view of Bevy with its lights, shadows and depth as group 0, so it has no `sim_params` any more |
| `src/render/mod.rs`, `vfx_render.wesl`, `src/plugin.rs` | Masked effects are also drawn in the prepass, and have to bring a function `is_kept` |
| `src/render/mod.rs` | Blended effects have no depth test, so their own code looks into the prepass |
| `src/render/property.rs`, `src/render/mod.rs` | Effects with the same layout but other images no longer share the images of the first one, and replaced images are used |
| `src/render/mod.rs` | Masked and opaque effects are taken out of the lists of Bevy again after each frame, because those that vanished made it crash |
| `src/render/mod.rs` | The simulation has the span `particles`, so that benchmarks show its time |
| `src/render/mod.rs` | Effects that no camera sees still move, as long as they are not hidden |

`docs`, `examples`, `gpu_tests`, `assets` and `CHANGELOG.md` of the original are left out.

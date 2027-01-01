//! Draws the window into a texture, so that nobody sees it.

use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use bevy::math::UVec2;
use lycan_window::MainWindow;
use slint::platform::femtovg_renderer::FemtoVGWGPURenderer;
use slint::platform::{
    Platform, Renderer, WindowAdapter, WindowEvent, update_timers_and_animations,
};
use slint::wgpu_30::WGPUConfiguration;
use slint::wgpu_30::wgpu::{
    Extent3d, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use slint::{ComponentHandle, LogicalSize, PhysicalSize, PlatformError, Window};

/// Is a window that only exists as a texture.
struct Paper {
    window: Window,
    renderer: FemtoVGWGPURenderer,
    size: PhysicalSize,
}

impl WindowAdapter for Paper {
    fn window(&self) -> &Window {
        &self.window
    }

    fn size(&self) -> PhysicalSize {
        self.size
    }

    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }
}

/// Gives Slint the only window that there is.
struct Press {
    paper: Rc<Paper>,
    begin: Instant,
}

impl Platform for Press {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(Rc::<Paper>::clone(&self.paper))
    }

    fn duration_since_start(&self) -> Duration {
        self.begin.elapsed()
    }
}

/// Is the window with everything on it.
pub(super) struct Printed {
    paper: Rc<Paper>,
    pub(super) window: MainWindow,
    texture: Texture,
}

impl Printed {
    /// Creates the only window of this thread, which uses this graphics card.
    pub(super) fn new(graphics: WGPUConfiguration, size: UVec2) -> Self {
        let WGPUConfiguration::Manual {
            instance,
            device,
            queue,
            ..
        } = graphics
        else {
            panic!("the stage should share its graphics card");
        };
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("window"),
            size: Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Bgra8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let renderer = FemtoVGWGPURenderer::new(instance, device, queue)
            .expect("Slint should be able to use the graphics card of Bevy");
        let paper = Rc::new_cyclic(|weak: &Weak<Paper>| {
            let weak: Weak<dyn WindowAdapter> = Weak::<Paper>::clone(weak);
            Paper {
                window: Window::new(weak),
                renderer,
                size: PhysicalSize::new(size.x, size.y),
            }
        });
        let press = Press {
            paper: Rc::clone(&paper),
            begin: Instant::now(),
        };
        slint::platform::set_platform(Box::new(press)).expect("there should be no other window");
        let window = MainWindow::new().expect("the window should open");
        window.show().expect("the window should open");
        window.set_keeps_list(true);
        window.set_has_cards(true);
        window.window().dispatch_event(WindowEvent::Resized {
            size: LogicalSize::new(size.x as f32, size.y as f32),
        });
        Printed {
            paper,
            window,
            texture,
        }
    }

    /// Draws the window again with everything that changed.
    pub(super) fn draw(&self) {
        update_timers_and_animations();
        self.paper
            .renderer
            .render_to_texture(&self.texture)
            .expect("the window should be drawn");
    }
}

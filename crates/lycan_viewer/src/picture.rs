//! Saves pictures of the view that are larger and smoother than the screen.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use bevy::camera::SubCameraView;
use bevy::image::IntoDynamicImageError;
use bevy::prelude::*;
use bevy::render::camera::TemporalJitter;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::RequestRedraw;
use lycan_render::{Look, Rays, Rest, STILL, add_camera, shake};

use crate::camera::camera;
use crate::playback::Playback;
use crate::recording::Opened;
use crate::settings::PictureSize;
use crate::status::Status;
use crate::view::View;
use crate::wake::Wake;

/// Is the folder for pictures.
const PICTURES: &str = "pictures";

/// Asks for a picture of the view in some size.
#[derive(Debug, Message)]
pub(crate) struct TakePicture(pub(crate) PictureSize);

/// Asks to give up on a picture that is not finished.
#[derive(Debug, Message)]
pub(crate) struct Cancel;

/// Is why a picture can't be saved.
#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("can't create the folder {PICTURES}: {0}")]
    Folder(#[source] io::Error),
    #[error("every name for it is taken")]
    NoName,
    #[error("the graphics card sent no colors: {0}")]
    Colors(#[from] IntoDynamicImageError),
    #[error("{0}")]
    File(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Is the camera of a picture that is not finished yet.
#[derive(Clone, Component, Debug)]
pub(crate) struct Painter {
    image: Handle<Image>,
    path: PathBuf,
}

/// Hears from the threads that write files, because a large picture takes seconds.
#[derive(Debug, Resource)]
pub(crate) struct Saved {
    sender: Sender<Result<PathBuf, Error>>,
    receiver: Mutex<Receiver<Result<PathBuf, Error>>>,
    /// Has the threads that may still write.
    writers: Vec<JoinHandle<()>>,
}

impl Default for Saved {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Saved {
            sender,
            receiver: Mutex::new(receiver),
            writers: Vec::new(),
        }
    }
}

impl Saved {
    /// Waits until all files are complete, because the end of the program would cut them off.
    pub(crate) fn wait(&mut self) {
        for writer in self.writers.drain(..) {
            // A thread that panicked has no file to wait for.
            let _ = writer.join();
        }
    }
}

impl PictureSize {
    /// Returns the size in pixels, with the shape of the view.
    pub(crate) fn pixels(self, view: UVec2) -> UVec2 {
        let width = match self {
            PictureSize::View => return view.max(UVec2::ONE),
            PictureSize::Uhd => 3840,
            PictureSize::Uhd2 => 7680,
        };
        let view = view.max(UVec2::ONE).as_vec2();
        let height = (width as f32 * view.y / view.x).round() as u32;
        // A very high view would be larger than any texture can be.
        UVec2::new(width, height.min(width * 2))
    }
}

/// Starts a picture of what the view shows, unless there is one already.
#[expect(
    clippy::too_many_arguments,
    reason = "Bevy gives systems everything they use as a parameter"
)]
pub(crate) fn start(
    mut commands: Commands,
    mut asked: MessageReader<TakePicture>,
    view: Single<(&Camera, &Transform, &Projection, &Rays, &Look), With<View>>,
    painters: Query<(), With<Painter>>,
    opened: Option<Res<Opened>>,
    mut images: ResMut<Assets<Image>>,
    mut playback: ResMut<Playback>,
    mut status: ResMut<Status>,
) {
    let asked = asked.read().last().filter(|_| painters.is_empty());
    let (Some(opened), Some(TakePicture(size))) = (opened, asked) else {
        return;
    };
    let (seen, transform, projection, rays, look) = *view;
    let pixels = seen.physical_target_size().unwrap_or_default();
    let size = size.pixels(pixels);
    // The picture shows the same part of the world as the view, also behind the cards.
    let view = seen.sub_camera_view.map(|view| SubCameraView {
        full_size: size,
        offset: view.offset * size.x as f32 / pixels.x.max(1) as f32,
        size,
    });
    let mut projection = projection.clone();
    if let Projection::Orthographic(flat) = &mut projection {
        // Its scale is for a pixel, of which the picture may have more.
        let height = seen.logical_viewport_size().unwrap_or_default().y;
        flat.scale *= height / size.y as f32;
    }
    let name = opened.date(playback.moment.into(), "lycan %Y-%m-%d %H-%M-%S");
    let path = match free_path(Path::new(PICTURES), &name) {
        Ok(path) => path,
        Err(e) => {
            *status = Status::Problem(format!(
                "Can't save the picture: {e}. Start the viewer from a folder that you can write to."
            ));
            return;
        }
    };
    // Everyone has to stand still while the frames are averaged.
    playback.pause();
    let image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    let image = images.add(image);
    let painter = commands.spawn((
        camera(image.clone(), -2, view),
        *transform,
        projection,
        *rays,
        *look,
        Rest::new(look.frames()),
        Painter { image, path },
    ));
    let painter = painter.id();
    add_camera(&mut commands, &mut images, painter, -4);
}

/// Returns a path in `folder` that no file has yet, and creates the folder.
fn free_path(folder: &Path, name: &str) -> Result<PathBuf, Error> {
    fs::create_dir_all(folder).map_err(Error::Folder)?;
    let more = (2..).map(|number| format!("{name} ({number}).png"));
    std::iter::once(format!("{name}.png"))
        .chain(more)
        .map(|name| folder.join(name))
        .find(|path| !path.exists())
        .ok_or(Error::NoName)
}

/// Opens the folder with the pictures in the file manager.
pub(crate) fn show_folder() -> io::Result<()> {
    let mut opener = Command::new("xdg-open").arg(PICTURES).spawn()?;
    // It may run as long as the file manager does.
    thread::spawn(move || opener.wait());
    Ok(())
}

/// Gives up on a picture.
pub(crate) fn cancel(
    mut commands: Commands,
    mut asked: MessageReader<Cancel>,
    painters: Query<(Entity, &Painter)>,
    mut images: ResMut<Assets<Image>>,
    mut status: ResMut<Status>,
) {
    if asked.read().count() == 0 {
        return;
    }
    for (entity, painter) in &painters {
        commands.entity(entity).despawn();
        images.remove(&painter.image);
        *status = Status::Done("Canceled the picture".to_owned());
    }
}

/// Averages frames for a picture, and takes it when there are enough.
pub(crate) fn go_on(
    mut commands: Commands,
    painter: Option<Single<(Entity, &Painter, &Camera, &mut Rest, &mut TemporalJitter)>>,
    mut status: ResMut<Status>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some(painter) = painter else {
        return;
    };
    let (entity, painter, camera, mut rest, mut jitter) = painter.into_inner();
    redraw.write(RequestRedraw);
    if rest.frame == STILL {
        return;
    }
    let left = rest.go_on();
    jitter.offset = shake(rest.frame, camera.clip_from_view());
    *status = Status::Painting(rest.share(left));
    if left == 0 {
        commands
            .spawn(Screenshot::image(painter.image.clone()))
            .observe(keep(entity, painter.clone()));
    }
}

/// Returns what saves the picture of a camera as soon as the graphics card sends it.
fn keep(
    entity: Entity,
    painter: Painter,
) -> impl Fn(
    On<ScreenshotCaptured>,
    Commands,
    ResMut<Assets<Image>>,
    Query<(), With<Painter>>,
    ResMut<Saved>,
    ResMut<Status>,
    Option<Res<Wake>>,
) {
    move |captured, mut commands, mut images, painters, mut saved, mut status, wake| {
        // It may have been canceled while the picture was on its way.
        if !painters.contains(entity) {
            return;
        }
        commands.entity(entity).despawn();
        images.remove(&painter.image);
        *status = Status::Working("Saving the picture".to_owned());
        let wake = wake.map(|wake| wake.clone());
        let (picture, path) = (captured.image.clone(), painter.path.clone());
        let sender = saved.sender.clone();
        saved.writers.retain(|writer| !writer.is_finished());
        saved.writers.push(thread::spawn(move || {
            // The app may be closed by now, and then nobody reads this.
            let _ = sender.send(save(picture, &path).map(|()| path));
            if let Some(Wake(wake)) = wake {
                wake();
            }
        }));
    }
}

/// Writes a picture into a file.
fn save(picture: Image, path: &Path) -> Result<(), Error> {
    let picture = picture.try_into_dynamic()?;
    // The view has no transparent parts.
    let saved = picture.to_rgb8().save(path);
    saved.map_err(|e| Error::File(e.into()))
}

/// Tells where a picture was saved.
pub(crate) fn finish(mut saved: ResMut<Saved>, mut status: ResMut<Status>) {
    let receiver = saved.bypass_change_detection().receiver.get_mut();
    let receiver = receiver.unwrap_or_else(PoisonError::into_inner);
    for result in receiver.try_iter() {
        *status = match result {
            Ok(path) => Status::Saved(path),
            Err(e) => Status::Problem(format!(
                "Can't save the picture: {e}. Make room and try again."
            )),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_the_shape_of_the_view() {
        let view = uvec2(1920, 1080);
        assert_eq!(PictureSize::View.pixels(view), view);
        assert_eq!(PictureSize::Uhd.pixels(view), uvec2(3840, 2160));
        assert_eq!(PictureSize::Uhd2.pixels(view), uvec2(7680, 4320));
        assert_eq!(
            PictureSize::Uhd.pixels(uvec2(1000, 1000)),
            uvec2(3840, 3840)
        );
        assert_eq!(PictureSize::View.pixels(UVec2::ZERO), UVec2::ONE);
    }

    #[test]
    fn waiting_lasts_until_the_files_are_written() {
        let mut saved = Saved::default();
        let sender = saved.sender.clone();
        saved.writers.push(thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(50));
            sender.send(Ok(PathBuf::new())).unwrap();
        }));
        saved.wait();
        assert!(saved.receiver.get_mut().unwrap().try_recv().is_ok());
    }

    #[test]
    fn a_picture_never_replaces_another() {
        let folder = std::env::temp_dir().join(format!("lycan-pictures-{}", std::process::id()));
        let first = free_path(&folder, "123").unwrap();
        fs::write(&first, []).unwrap();
        let second = free_path(&folder, "123").unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(first, folder.join("123.png"));
        assert_eq!(second, folder.join("123 (2).png"));
    }
}

//! Lists recordings, and opens and deletes them.

use lycan_window::{MainWindow, Offer as Shown, Show};
use slint::ComponentHandle;

use super::desk::Desk;
use super::parts::model;
use crate::opening::{Open, close};
use crate::recording::{MapChoice, Offer, Opened, offers, throw_away};
use crate::status::Status;
use crate::text::{date, long};
use crate::workshop::Source;

impl Desk {
    /// Lists all recordings. `opening` is one that is about to be shown.
    pub(super) fn open_recordings(&self, window: &MainWindow, opening: Option<&Offer>) {
        let offers = offers();
        let mut stage = self.stage.borrow_mut();
        let opened = stage.world().get_resource::<Opened>();
        let shown = offers.iter().map(|offer| {
            let [begin, end] = offer.times;
            let length = long(end.since(begin));
            Shown {
                title: date(begin, "%-d %B %Y, %H:%M").into(),
                details: format!("{}, {length}", offer.map_name).into(),
                is_open: match opening {
                    Some(opening) => opening == offer,
                    None => opened.is_some_and(|opened| {
                        opened.folder.file_name() == offer.folder.file_name()
                            && offer.map == MapChoice::One(opened.map)
                    }),
                },
            }
        });
        window.global::<Show>().set_offers(model(shown));
        drop(stage);
        self.offers.replace(offers);
        window.invoke_open_recordings();
    }

    /// Opens a recording from the list.
    pub(super) fn open(&self, index: i32) {
        let offers = self.offers.borrow();
        if let Some(offer) = offers.get(index as usize) {
            self.tell(Open(Source::Folder(offer.folder.clone(), offer.map)));
        }
    }

    /// Asks whether a recording from the list should go away.
    pub(super) fn ask_to_delete(&self, window: &MainWindow, index: i32) {
        let offers = self.offers.borrow();
        let Some(offer) = offers.get(index as usize) else {
            return;
        };
        let begin = date(offer.times[0], "%-d %B %Y, %H:%M");
        let maps = match offer.is_part {
            true => " with all of its maps",
            false => "",
        };
        let show = window.global::<Show>();
        show.set_question(format!("The recording of {begin}{maps} goes to the trash.").into());
        show.set_asked_offer(index);
        window.invoke_ask_to_delete();
    }

    /// Deletes a recording from the list, and shows what is left.
    pub(super) fn delete(&self, window: &MainWindow, index: i32) {
        let offer = self.offers.borrow().get(index as usize).cloned();
        let Some(Offer { folder, .. }) = offer else {
            return;
        };
        if let Err(e) = throw_away(&folder) {
            self.say(Status::Problem(format!("Can't delete the recording: {e}")));
            return;
        }
        let mut stage = self.stage.borrow_mut();
        let opened = stage.world().get_resource::<Opened>();
        let is_open = opened.is_some_and(|opened| opened.folder.file_name() == folder.file_name());
        let Some(newest) = offers().into_iter().next() else {
            if is_open {
                close(stage.world());
            }
            drop(stage);
            self.stir();
            return;
        };
        drop(stage);
        if is_open {
            let source = Source::Folder(newest.folder.clone(), newest.map);
            self.tell(Open(source));
        }
        // Whoever deletes one often deletes more.
        self.open_recordings(window, is_open.then_some(&newest));
    }
}

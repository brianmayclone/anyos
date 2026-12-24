//! Microphone, camera, wireless networks and media for the app.
use super::protocol::event;
use super::files::reply;
use super::{app, send};
use crate::camera;
use crate::microphone::News;
use anyos_std::i18n::t;

/// Pass on what the microphone hears. An app that does not read loses it.
pub(super) fn listen() {
    let mut sound = [0; 4096];
    while app().output.len() < 65536 {
        let a = app();
        match a.microphone.poll(&a.name, &mut sound) {
            Some(News::Sound(n)) => {
                send(event::SOUND, n as i32, 0, 0, 0);
                a.output.extend_from_slice(&sound[..n]);
            }
            Some(News::Ended(unavailable)) => {
                send(event::SOUND, 0, 0, 0, 0);
                if unavailable {
                    anyos_std::ui::window::show_notification(&a.name, t("There is no free microphone for this app."), 3000);
                }
            }
            None => return,
        }
    }
}

/// Pass on what the camera sees. An app that does not read misses pictures.
pub(super) fn watch() {
    let a = app();
    if a.output.len() >= 65536 {
        return;
    }
    a.camera.poll(&a.name, |news| match news {
        camera::News::Picture { data, format, width, height } => {
            send(event::PICTURE, data.len() as i32, format as i32, width as i32, height as i32);
            app().output.extend_from_slice(data);
        }
        camera::News::Ended(why) => {
            send(event::PICTURE, 0, 0, why as i32, 0);
            if why == camera::UNAVAILABLE {
                anyos_std::ui::window::show_notification(&app().name, t("There is no free camera for this app."), 3000);
            }
        }
    });
}

/// Tell the app about wireless networks, as far as the user allows it.
pub(super) fn look_around() {
    while let Some((request, list)) = app().library.poll() {
        reply(request, list, None);
    }
    while let Some((state, list)) = app().nearby.poll() {
        send(event::NEARBY, list.len() as i32, state, 0, 0);
        app().output.extend_from_slice(&list);
    }
}

//! The devices button in the player bar: where the music plays (this computer or another
//! Spotify Connect device: the phone, a speaker, the TV, the Spotify app).

use gpui::{Context, Pixels, Point};

use super::LibraryWindow;
use super::parts::MenuItem;
use crate::spotify::connect;

impl LibraryWindow {
    pub(super) fn devices_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let mut items = Vec::new();
        if !self.spotify.read(cx).signed_in() {
            items.push(MenuItem::new(
                crate::i18n::t("Accedi a Spotify per usare gli altri dispositivi"),
                Some("devices"),
                |this, _, cx| this.go(super::Page::Home, cx),
            ));
            self.open_menu(position, items, cx);
            return;
        }
        // For an account that plays through Soloist, Soloist is this computer.
        let here = crate::spotify::soloist::takes_over()
            .then(crate::spotify::soloist::device)
            .flatten()
            .map(|d| d.id);
        let remote = connect::remote_now()
            .map(|(d, _)| d.id)
            .filter(|id| Some(id) != here.as_ref());
        let soloist = here.clone();
        items.push(MenuItem::new(
            if remote.is_none() {
                crate::i18n::t("Questo computer · LumiFi ✓")
            } else {
                crate::i18n::t("Questo computer · LumiFi")
            },
            Some("computer"),
            move |this, _, cx| {
                if let Some(id) = &soloist {
                    this.play_on_device(id, cx);
                    return;
                }
                if connect::remote_now().is_some()
                    && let Err(error) = connect::transfer_to(None)
                {
                    this.spotify.update(cx, |s, cx| {
                        s.notify_user(format!("Spotify Connect: {error}"), cx)
                    });
                }
            },
        ));
        let mut devices = connect::devices();
        devices.retain(|d| Some(&d.id) != here.as_ref());
        if !connect::online() {
            items.push(
                MenuItem::new(
                    crate::i18n::t("Collegamento a Spotify Connect…"),
                    Some("refresh"),
                    |_, _, _| {},
                )
                .separated(),
            );
        } else if devices.is_empty() {
            items.push(
                MenuItem::new(
                    crate::i18n::t(
                        "Nessun altro dispositivo: apri Spotify sul telefono o su una cassa",
                    ),
                    Some("info"),
                    |_, _, _| {},
                )
                .separated(),
            );
        }
        for (i, device) in devices.into_iter().enumerate() {
            let playing = remote.as_deref() == Some(device.id.as_str());
            let label = if playing {
                format!("{} ✓", device.name)
            } else {
                device.name.clone()
            };
            let mut item = MenuItem::new(label, Some(device.kind.icon()), move |this, _, cx| {
                this.play_on_device(&device.id, cx)
            });
            if i == 0 {
                item = item.separated();
            }
            items.push(item);
        }
        self.open_menu(position, items, cx);
    }

    /// Moves the music to another device: what LumiFi is playing goes on there.
    fn play_on_device(&mut self, id: &str, cx: &mut Context<Self>) {
        let (list, position, at, local) = {
            let p = self.playback.read(cx);
            let (list, position) = p.upcoming();
            let local =
                p.current_path().is_some_and(crate::spotify::is_spotify) && !p.controls_remote();
            (list, position, p.position(), local)
        };
        let result = if local {
            let mut start = 0;
            let mut ids = Vec::new();
            for (i, path) in list.iter().enumerate() {
                if let Some(track) = crate::spotify::track_id(path) {
                    if i == position {
                        start = ids.len();
                    }
                    ids.push(track.to_owned());
                }
            }
            let sent = connect::remote_play(id, &ids, start, at.as_millis() as u64);
            if sent.is_ok() {
                self.playback.update(cx, |p, cx| {
                    if !p.is_paused() {
                        p.act_here(|p| p.toggle_play(cx));
                    }
                });
            }
            sent
        } else {
            connect::transfer_to(Some(id))
        };
        if let Err(error) = result {
            self.spotify.update(cx, |s, cx| {
                s.notify_user(format!("Spotify Connect: {error}"), cx)
            });
        }
    }
}

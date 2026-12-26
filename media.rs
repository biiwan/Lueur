//! Touches multimédia du clavier. Windows les confie à l'appli qui joue, même en
//! arrière-plan, et montre le morceau dans son panneau de volume.

use crate::model::{Cmd, Status, TrackRef};
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Toggle,
    Play,
    Pause,
    Next,
    Prev,
}

/// Par où l'appui est arrivé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// La fenêtre de Lueur, quand elle est au premier plan.
    Window,
    /// Windows.
    System,
}

struct State {
    status: Status,
    last: Option<(Press, From, Instant)>,
}

static STATE: Mutex<State> = Mutex::new(State { status: Status::Stopped, last: None });

impl State {
    /// Un même appui peut arriver par les deux chemins : le second est ignoré.
    fn accept(&mut self, press: Press, from: From, now: Instant) -> Option<Cmd> {
        let kind = |p| if matches!(p, Press::Play | Press::Pause) { Press::Toggle } else { p };
        if let Some((p, f, t)) = self.last
            && kind(p) == kind(press)
            && f != from
            && now.duration_since(t) < Duration::from_millis(400)
        {
            return None;
        }
        self.last = Some((press, from, now));
        let playing = matches!(self.status, Status::Playing | Status::Loading);
        match press {
            Press::Next => Some(Cmd::Next),
            Press::Prev => Some(Cmd::Prev),
            Press::Toggle => Some(Cmd::Toggle),
            Press::Play => (!playing).then_some(Cmd::Toggle),
            Press::Pause => playing.then_some(Cmd::Toggle),
        }
    }
}

pub fn press(cmd: &UnboundedSender<Cmd>, press: Press, from: From) {
    let c = STATE.lock().unwrap_or_else(|e| e.into_inner()).accept(press, from, Instant::now());
    if let Some(c) = c {
        let _ = cmd.send(c);
    }
}

static KEYS: OnceLock<sys::Keys> = OnceLock::new();

#[cfg_attr(not(windows), allow(dead_code))]
/// Relie la fenêtre aux commandes de lecture de Windows.
pub fn attach(window: isize, cmd: UnboundedSender<Cmd>) {
    match sys::Keys::new(window, cmd) {
        Ok(k) => _ = KEYS.set(k),
        Err(e) => log::warn!("touches multimédia indisponibles : {e}"),
    }
}

/// Dit à Windows ce qui joue : c'est ainsi qu'il sait à qui donner les touches.
pub fn show(track: Option<&TrackRef>, status: Status) {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).status = status;
    if let Some(k) = KEYS.get()
        && let Err(e) = k.show(track, status)
    {
        log::warn!("touches multimédia : {e}");
    }
}

#[cfg(windows)]
mod sys {
    use super::{Cmd, From, Press, Status, TrackRef, press};
    use std::sync::Mutex;
    use tokio::sync::mpsc::UnboundedSender;
    use windows::{
        Foundation::{TypedEventHandler, Uri},
        Media::{
            MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls as Controls,
            SystemMediaTransportControlsButton as Button,
            SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
        },
        Storage::Streams::RandomAccessStreamReference,
        Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
        core::{HSTRING, Ref, Result, factory},
    };

    pub struct Keys {
        controls: Controls,
        shown: Mutex<String>,
    }

    impl Keys {
        pub fn new(window: isize, cmd: UnboundedSender<Cmd>) -> Result<Self> {
            let interop = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
            let controls: Controls = unsafe { interop.GetForWindow(HWND(window as *mut _))? };
            controls.SetIsPlayEnabled(true)?;
            controls.SetIsPauseEnabled(true)?;
            controls.SetIsNextEnabled(true)?;
            controls.SetIsPreviousEnabled(true)?;
            controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            controls.ButtonPressed(&TypedEventHandler::new(move |_: Ref<Controls>, e: Ref<Pressed>| {
                let p = match e.ok()?.Button()? {
                    Button::Play => Press::Play,
                    Button::Pause => Press::Pause,
                    Button::Next => Press::Next,
                    Button::Previous => Press::Prev,
                    _ => return Ok(()),
                };
                press(&cmd, p, From::System);
                Ok(())
            }))?;
            Ok(Self { controls, shown: Mutex::default() })
        }

        pub fn show(&self, track: Option<&TrackRef>, status: Status) -> Result<()> {
            let state = match (track, status) {
                (None, _) => MediaPlaybackStatus::Closed,
                (_, Status::Playing | Status::Loading) => MediaPlaybackStatus::Playing,
                (_, Status::Paused) => MediaPlaybackStatus::Paused,
                (_, Status::Stopped) => MediaPlaybackStatus::Stopped,
            };
            self.controls.SetPlaybackStatus(state)?;
            let Some(t) = track else { return Ok(()) };
            let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
            if *shown == t.uri {
                return Ok(());
            }
            let d = self.controls.DisplayUpdater()?;
            d.SetType(MediaPlaybackType::Music)?;
            let m = d.MusicProperties()?;
            m.SetTitle(&HSTRING::from(&t.name))?;
            m.SetArtist(&HSTRING::from(&t.artists))?;
            m.SetAlbumTitle(&HSTRING::from(&t.album))?;
            let cover = t.cover_large.as_deref().and_then(|u| Uri::CreateUri(&HSTRING::from(u)).ok());
            let cover = cover.and_then(|u| RandomAccessStreamReference::CreateFromUri(&u).ok());
            d.SetThumbnail(cover.as_ref())?;
            d.Update()?;
            shown.clone_from(&t.uri);
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use super::{Cmd, Status, TrackRef, UnboundedSender};

    pub struct Keys;

    impl Keys {
        pub fn new(_: isize, _: UnboundedSender<Cmd>) -> Result<Self, &'static str> {
            Err("Windows seulement")
        }
        pub fn show(&self, _: Option<&TrackRef>, _: Status) -> Result<(), &'static str> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_press_is_one_command() {
        let mut s = State { status: Status::Playing, last: None };
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        assert!(matches!(s.accept(Press::Next, From::System, ms(0)), Some(Cmd::Next)));
        // Le même appui, vu aussi par la fenêtre.
        assert!(s.accept(Press::Next, From::Window, ms(5)).is_none());
        // Deux appuis rapides par le même chemin comptent pour deux.
        assert!(matches!(s.accept(Press::Next, From::System, ms(150)), Some(Cmd::Next)));
        assert!(matches!(s.accept(Press::Prev, From::Window, ms(200)), Some(Cmd::Prev)));
        // Lecture/pause : la fenêtre dit « bascule », Windows dit « pause ».
        assert!(matches!(s.accept(Press::Pause, From::System, ms(900)), Some(Cmd::Toggle)));
        assert!(s.accept(Press::Toggle, From::Window, ms(903)).is_none());
        // « Lecture » ne met jamais en pause.
        assert!(s.accept(Press::Play, From::System, ms(2000)).is_none());
        s.status = Status::Paused;
        assert!(matches!(s.accept(Press::Play, From::System, ms(3000)), Some(Cmd::Toggle)));
    }
}

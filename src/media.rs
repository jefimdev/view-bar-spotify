//! O que esta tocando, lido uma vez so para todas as barras, em uma tarefa separada.
//! O Windows avisa quando algo muda; sem aviso, nada roda.
use crate::{cover, settings, theme::Rgb};
use std::{sync::{Arc, Mutex, OnceLock, mpsc::*}, time::{Duration, Instant}};
use windows::{
    Foundation::TypedEventHandler, Media::{Control::*, MediaPlaybackAutoRepeatMode as Repeating},
    Storage::Streams::DataReader, Win32::System::{Com::*, SystemInformation::GetSystemTimeAsFileTime}, core::*,
};
use GlobalSystemMediaTransportControlsSession as Session;
use GlobalSystemMediaTransportControlsSessionManager as Manager;
use GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Repeat { #[default] Off, All, One }

/// Retrato do momento, trocado inteiro a cada mudanca.
#[derive(Clone, Default)]
pub struct Snap {
    pub id: Option<String>,
    pub playing: bool,
    pub last_play: Option<Instant>,
    pub title: String, pub artist: String, pub album: String, pub album_artist: String,
    pub cover: Option<Arc<cover::Pic>>,
    pub color: Option<Rgb>,
    pub track: u32, // muda com a musica ou a capa
    position: i64, pub end: i64, at: i64, rate: f64,
    pub shuffle: bool, pub repeat: Repeat,
    pub can_shuffle: bool, pub can_repeat: bool, pub can_prev: bool, pub can_next: bool, pub(crate) can_seek: bool,
}

impl Snap {
    #[cfg(test)]
    pub(crate) fn visual_fixture(ticks: i64) -> Self {
        Self { id: Some("Spotify.exe".into()), title: "Test".into(), artist: "Test".into(), end: 100_000_000, can_seek: true, position: ticks, ..Default::default() }
    }

    // Album credits are often different from the current track's featured artists.
    pub(crate) fn album_by(&self) -> &str {
        if self.album_artist.trim().is_empty() { self.artist.trim() } else { self.album_artist.trim() }
    }

    pub fn spotify(&self) -> bool { self.id.as_deref().is_some_and(is_spotify) }
    /// True for dedicated desktop/PWA music players (Apple Music, iTunes, Deezer, TIDAL, SoundCloud, etc.)
    /// so lyrics/motion/tunnel/preview work seamlessly without matching generic video tabs.
    pub fn is_music_app(&self) -> bool { self.id.as_deref().is_some_and(is_dedicated_music) }
    /// True only for known web browsers (prevents non-music desktop apps from triggering online lookups).
    pub fn is_browser(&self) -> bool { self.id.as_deref().is_some_and(is_browser_id) }
    /// True when the session is short enough to be a song (<= 15 min, or duration not yet reported).
    /// Non-music browser streams are still strictly filtered by Deezer/iTunes verification.
    pub fn is_song_length(&self) -> bool { self.end <= 15 * 60 * 10_000_000 }

    /// 0 a 1: quanto da musica ja tocou agora; 0 quando nao ha duracao (ao vivo).
    pub fn part(&self) -> f64 {
        if self.end <= 0 { return 0.0 }
        let now_t = now();
        let elapsed = if self.playing && self.at > 0 && now_t >= self.at {
            now_t - self.at
        } else {
            0
        };
        // Only guard against absurd stale timestamps (> 24 h), never truncate normal long songs.
        let run = if elapsed <= 86_400 * 10_000_000 { elapsed as f64 * self.rate } else { 0.0 };
        ((self.position as f64 + run) / self.end as f64).clamp(0.0, 1.0)
    }

    /// Nome do processo do player atual, para o volume e para trazer a janela; None se nao der para saber.
    pub fn process(&self) -> Option<String> {
        let id = self.id.as_deref()?;
        let low = id.to_lowercase();
        if is_spotify(id) && !testing() { return Some("Spotify".into()) }
        let base = low.rsplit(['\\', '/', '!']).next().unwrap_or(&low);
        let stem = base.strip_suffix(".exe").unwrap_or(base);
        // Exact executable stem match first so unrelated apps (e.g. OperationGame.exe, TidalWave.exe) never collide.
        match stem {
            "applemusic" => return Some("AppleMusic".into()),
            "itunes" => return Some("iTunes".into()),
            "deezer" => return Some("Deezer".into()),
            "tidal" => return Some("TIDAL".into()),
            "soundcloud" => return Some("SoundCloud".into()),
            "qobuz" => return Some("Qobuz".into()),
            "youtubemusic" | "ytmusic" => return Some("YouTube Music".into()),
            "musicbee" => return Some("MusicBee".into()),
            "foobar2000" => return Some("foobar2000".into()),
            "aimp" => return Some("AIMP".into()),
            "winamp" => return Some("winamp".into()),
            "dopamine" => return Some("Dopamine".into()),
            "opera" => return Some("opera".into()),
            "chrome" | "chromium" => return Some("chrome".into()),
            "msedge" | "edge" => return Some("msedge".into()),
            "brave" => return Some("brave".into()),
            "firefox" => return Some("firefox".into()),
            "vivaldi" => return Some("vivaldi".into()),
            "librewolf" => return Some("librewolf".into()),
            "waterfox" => return Some("waterfox".into()),
            "floorp" => return Some("floorp".into()),
            "zen" | "zen-browser" => return Some("zen".into()),
            "arc" => return Some("Arc".into()),
            "zunemusic" => return Some("Microsoft.Media.Player".into()),
            _ => {}
        }
        // Known Store/AUMID package prefixes (never raw substring match inside arbitrary exe names).
        for (prefix, name) in [
            ("appleinc.applemusic", "AppleMusic"),
            ("deezer.", "Deezer"),
            ("tidal.", "TIDAL"),
            ("soundcloud.", "SoundCloud"),
            ("microsoft.zunemusic", "Microsoft.Media.Player"),
            ("308046b0af4a39cb", "firefox"),
            ("google.chrome", "chrome"),
            ("microsoft.microsoftedge", "msedge"),
        ] {
            if low.starts_with(prefix) { return Some(name.into()) }
        }
        low.ends_with(".exe").then(|| id[..id.len() - 4].rsplit(['\\', '/']).next().unwrap().to_string())
    }
}

pub enum Do { Toggle, Prev, Next, Shuffle, Repeat, Seek(f64) }
enum Msg { State, Track, List, Do(Do) }

static NOW: Mutex<Option<Arc<Snap>>> = Mutex::new(None);
static SEND: OnceLock<Sender<Msg>> = OnceLock::new();

pub fn snap() -> Arc<Snap> { NOW.lock().unwrap().clone().unwrap_or_default() }
pub fn send(d: Do) { if let Some(s) = SEND.get() { let _ = s.send(Msg::Do(d)); } }

/// Os testes nunca mexem nos players de verdade.
pub fn testing() -> bool { std::env::var_os("VIEWBAR_TESTE").is_some() }
fn is_spotify(id: &str) -> bool {
    let low = id.to_lowercase();
    let base = low.rsplit(['\\', '/', '!']).next().unwrap_or(&low);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    stem == "spotify" || low.starts_with("spotifyab.") || low.contains("spotify.music") || (testing() && id == "SpotifyTest.exe")
}
fn is_dedicated_music(id: &str) -> bool {
    let low = id.to_lowercase();
    if is_excluded_media_app(id) { return false }
    if is_spotify(id) { return true }
    let base = low.rsplit(['\\', '/', '!']).next().unwrap_or(&low);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    const STEMS: [&str; 14] = [
        "applemusic", "itunes", "deezer", "tidal", "soundcloud", "qobuz",
        "youtubemusic", "ytmusic", "musicbee", "foobar2000", "aimp",
        "winamp", "dopamine", "zunemusic",
    ];
    if STEMS.contains(&stem) { return true }
    low.starts_with("appleinc.applemusic")
        || low.starts_with("deezer.")
        || low.starts_with("tidal.")
        || low.starts_with("microsoft.zunemusic")
        || low.starts_with("soundcloud.")
}
fn is_browser_id(id: &str) -> bool {
    if testing() && id == "OtherTest.exe" { return true }
    let low = id.to_lowercase();
    let base = low.rsplit(['\\', '/', '!']).next().unwrap_or(&low);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    if matches!(stem, "chrome" | "msedge" | "edge" | "firefox" | "brave" | "opera" | "vivaldi" | "zen" | "zen-browser" | "arc" | "librewolf" | "waterfox" | "floorp" | "chromium") {
        return true;
    }
    low.starts_with("308046b0af4a39cb")
        || low.contains("googlechrome")
        || low.contains("microsoftedge")
        || low.contains("firefox")
        || low.contains("bravebrowser")
}
fn is_excluded_media_app(id: &str) -> bool {
    let low = id.to_lowercase();
    let base = low.rsplit(['\\', '/', '!']).next().unwrap_or(&low);
    matches!(base.strip_suffix(".exe").unwrap_or(base), "vlc" | "amazonmusic")
        || low.starts_with("amazonmusic.")
        || low.contains("amazon.music")
}
fn ours(id: &str) -> bool {
    if testing() {
        id == "SpotifyTest.exe" || id == "OtherTest.exe"
    } else if is_excluded_media_app(id) {
        false
    } else {
        settings::others() || is_spotify(id)
    }
}

fn pick_session(items: &[(String, bool)], last_id: Option<&str>) -> Option<usize> {
    let on = |pred: &dyn Fn(&str) -> bool| items.iter().position(|(id, playing)| *playing && pred(id));
    on(&is_spotify)
        .or_else(|| on(&is_dedicated_music))
        .or_else(|| last_id.and_then(|last| items.iter().position(|(id, playing)| *playing && id == last)))
        .or_else(|| items.iter().position(|(_, playing)| *playing))
        .or_else(|| last_id.and_then(|last| items.iter().position(|(id, _)| id == last)))
        .or_else(|| items.iter().position(|(id, _)| is_spotify(id)))
        .or_else(|| items.iter().position(|(id, _)| is_dedicated_music(id)))
        .or_else(|| (!items.is_empty()).then_some(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_dedicated_music_apps_only() {
        assert!(is_dedicated_music("Spotify.exe"));
        assert!(is_dedicated_music("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"));
        assert!(is_dedicated_music("Deezer.exe"));
        assert!(is_dedicated_music("TIDAL.exe"));
        assert!(is_dedicated_music("SoundCloud.exe"));
        assert!(is_dedicated_music("iTunes.exe"));
        assert!(is_dedicated_music("MusicBee.exe"));
        assert!(is_dedicated_music("foobar2000.exe"));
        assert!(is_dedicated_music("AIMP.exe"));
        assert!(!is_dedicated_music("AmazonMusic.exe"));
        assert!(!is_dedicated_music("vlc.exe"));
        assert!(!is_dedicated_music("chrome.exe"));
        assert!(!is_dedicated_music("firefox.exe"));
        assert!(is_excluded_media_app("vlc.exe"));
        assert!(!is_excluded_media_app("Spotify.exe"));
        assert_eq!(Snap { id: Some("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App".into()), ..Default::default() }.process().as_deref(), Some("AppleMusic"));
        assert_eq!(Snap { id: Some("zen.exe".into()), ..Default::default() }.process().as_deref(), Some("zen"));
        assert_eq!(Snap { id: Some("Search.exe".into()), ..Default::default() }.process().as_deref(), Some("Search"));
        assert_eq!(Snap { id: Some("OperationGame.exe".into()), ..Default::default() }.process().as_deref(), Some("OperationGame"));
        assert_eq!(Snap { id: Some("TidalWave.exe".into()), ..Default::default() }.process().as_deref(), Some("TidalWave"));
        assert_eq!(Snap { id: Some("ChromeInstaller.exe".into()), ..Default::default() }.process().as_deref(), Some("ChromeInstaller"));
        assert_eq!(Snap { id: Some("Starcraft.exe".into()), ..Default::default() }.process().as_deref(), Some("Starcraft"));
        assert_eq!(Snap { id: Some("Ryzen.exe".into()), ..Default::default() }.process().as_deref(), Some("Ryzen"));
        assert_eq!(clock(-50_000_000), "0:00");
        let red = cover::Pic { w: 16, h: 16, px: [0, 0, 255, 255].repeat(256) };
        let green = cover::Pic { w: 16, h: 16, px: [0, 255, 0, 255].repeat(256) };
        assert_ne!(pic_sig(Some(&red)), pic_sig(Some(&green)));
        let base64 = cover::Pic { w: 64, h: 64, px: [0, 0, 0, 255].repeat(64 * 64) };
        let mut stripe = cover::Pic { w: 64, h: 64, px: base64.px.clone() };
        for y in 0..64 {
            for x in 1..16 {
                let i = (y * 64 + x) * 4;
                stripe.px[i..i + 4].copy_from_slice(&[0, 0, 255, 255]);
            }
        }
        assert_ne!(pic_sig(Some(&base64)), pic_sig(Some(&stripe)));
        let s90 = Snap {
            playing: true,
            position: 0,
            end: 180 * 10_000_000,
            at: now() - 90 * 10_000_000,
            rate: 1.0,
            ..Default::default()
        };
        assert!((s90.part() - 0.5).abs() < 0.02, "90s into 180s song should be ~0.5, got {}", s90.part());
    }

    #[test]
    fn session_priority_prefers_music_over_browser() {
        let s = vec![
            ("firefox.exe".into(), true),
            ("AppleInc.AppleMusicWin!App".into(), true),
        ];
        assert_eq!(pick_session(&s, Some("firefox.exe")), Some(1));
        let s2 = vec![
            ("firefox.exe".into(), true),
            ("Spotify.exe".into(), true),
            ("Deezer.exe".into(), true),
        ];
        assert_eq!(pick_session(&s2, Some("Deezer.exe")), Some(1));
        let paused = vec![
            ("Spotify.exe".into(), false),
            ("firefox.exe".into(), false),
        ];
        assert_eq!(pick_session(&paused, Some("firefox.exe")), Some(1));
        assert_eq!(pick_session(&paused, None), Some(0));
        assert_eq!(pick_session(&[], None), None);
    }

    #[test]
    fn spotify_helper_is_false_when_empty() {
        assert!(!Snap::default().spotify());
        assert!(Snap { id: Some("Spotify.exe".into()), ..Default::default() }.spotify());
        assert!(!Snap { id: Some("NotSpotify.exe".into()), ..Default::default() }.spotify());
        assert!(!is_dedicated_music("NotSpotify.exe"));
        assert!(!is_dedicated_music("MyDeezerClone.exe"));
        assert!(is_browser_id("chrome.exe"));
        assert!(is_browser_id("firefox.exe"));
        assert!(is_browser_id("308046b0af4a39cb"));
        assert!(!is_browser_id("NotMusicApp.exe"));
        assert!(is_excluded_media_app("AmazonMusic.exe"));
        assert!(Snap { id: Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into()), ..Default::default() }.spotify());
    }

    #[test]
    fn song_length_accepts_zero_and_caps_at_fifteen_minutes() {
        let with_end = |end: i64| Snap { end, ..Default::default() };
        assert!(with_end(0).is_song_length());
        assert!(with_end(3 * 60 * 10_000_000).is_song_length());
        assert!(with_end(15 * 60 * 10_000_000).is_song_length());
        assert!(!with_end(15 * 60 * 10_000_000 + 1).is_song_length());
    }

    #[test]
    fn process_covers_store_music_and_modern_browsers() {
        for (id, expected) in [
            ("Deezer.exe", "Deezer"),
            ("TIDAL.exe", "TIDAL"),
            ("SoundCloud.exe", "SoundCloud"),
            ("Qobuz.exe", "Qobuz"),
            ("ytmusic.exe", "YouTube Music"),
            ("MusicBee.exe", "MusicBee"),
            ("foobar2000.exe", "foobar2000"),
            ("AIMP.exe", "AIMP"),
            ("Arc.exe", "Arc"),
            ("floorp.exe", "floorp"),
            ("waterfox.exe", "waterfox"),
            ("librewolf.exe", "librewolf"),
        ] {
            let s = Snap { id: Some(id.into()), ..Default::default() };
            assert_eq!(s.process().as_deref(), Some(expected), "{id}");
        }
    }
}

fn now() -> i64 { let f = unsafe { GetSystemTimeAsFileTime() }; ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 }

/// Espera a resposta por ate 3 s: um player que fechou pode nunca responder.
macro_rules! wait {
    ($op:expr) => {{
        let op = $op?;
        let from = Instant::now();
        while op.Status()? == windows::Foundation::AsyncStatus::Started {
            if from.elapsed() > Duration::from_secs(3) { let _ = op.Cancel(); return Err(Error::empty()) }
            std::thread::sleep(Duration::from_millis(3));
        }
        op.GetResults()
    }};
}

struct Reader { manager: Manager, all: Vec<(Session, String, [i64; 3])>, id: Option<String>, selected: Option<Session>, owner: Option<String>, name: String, cover_sig: u64, read: bool, list: bool, seek: i64, seek_min: i64, seek_max: i64, again: Option<Instant>, again_tries: u8, last_track_read: Instant, snap: Snap, size: u32 }

fn pic_sig(pic: Option<&cover::Pic>) -> u64 {
    let Some(p) = pic else { return 0 };
    let mut h = 0xcbf29ce484222325u64 ^ (p.w as u64) ^ ((p.h as u64) << 16) ^ ((p.px.len() as u64) << 32);
    // Hash every 4-byte pixel so even localized cover edits always change the signature.
    for chunk in p.px.as_chunks::<4>().0 {
        h ^= u32::from_le_bytes(*chunk) as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// changed(true) quando a musica ou a capa mudou.
pub fn start(cover_size: u32, changed: impl Fn(bool) + Send + 'static) {
    let (tx, rx) = channel();
    let _ = SEND.set(tx.clone());
    std::thread::Builder::new().stack_size(512 << 10).spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let manager = loop {
            match request() { Ok(m) => break m, Err(_) => std::thread::sleep(Duration::from_secs(3)) }
        };
        let t = tx.clone();
        let _ = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| { let _ = t.send(Msg::List); Ok(()) }));
        let mut r = Reader { manager, all: vec![], id: None, selected: None, owner: None, name: String::new(), cover_sig: 0, read: true, list: true, seek: 0, seek_min: 0, seek_max: 0, again: None, again_tries: 0, last_track_read: Instant::now(), snap: Snap::default(), size: cover_size };
        loop {
            if r.last_track_read.elapsed() >= Duration::from_secs(5) {
                r.read = true;
            }
            let track = r.refresh(&tx);
            *NOW.lock().unwrap() = Some(Arc::new(r.snap.clone()));
            changed(track);
            // sem aviso, confere a cada 5 s, caso um aviso se perca; a capa chega depois do titulo
            let wait = r.again.map_or(Duration::from_secs(5), |a| a.saturating_duration_since(Instant::now()));
            match rx.recv_timeout(wait) {
                Ok(m) => {
                    r.take(m);
                    let until = Instant::now() + Duration::from_millis(60); // junta avisos seguidos
                    while let Ok(m) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) { r.take(m) }
                }
                Err(RecvTimeoutError::Timeout) => { r.read = true; }
                Err(_) => return,
            }
            if r.again.is_some_and(|a| a <= Instant::now()) { r.again = None; r.read = true }
        }
    }).expect("media");
}

fn request() -> Result<Manager> { wait!(Manager::RequestAsync()) }

impl Reader {
    fn take(&mut self, m: Msg) {
        match m {
            Msg::State => {}
            Msg::Track => self.read = true,
            Msg::List => { self.read = true; self.list = true }
            Msg::Do(d) => { let _ = self.act(d); }
        }
    }

    fn session(&self) -> Option<Session> { self.selected.clone() }

    fn act(&mut self, d: Do) -> Result<()> {
        let Some(s) = self.session() else { return Ok(()) };
        match d {
            Do::Toggle => wait!(s.TryTogglePlayPauseAsync()),
            Do::Prev => wait!(s.TrySkipPreviousAsync()),
            Do::Next => wait!(s.TrySkipNextAsync()),
            Do::Shuffle => wait!(s.TryChangeShuffleActiveAsync(!self.snap.shuffle)),
            Do::Repeat => wait!(s.TryChangeAutoRepeatModeAsync(match self.snap.repeat { Repeat::Off => Repeating::List, Repeat::All => Repeating::Track, Repeat::One => Repeating::None })),
            Do::Seek(part) => {
                if self.snap.end <= 0 || !self.snap.can_seek { return Ok(()) }
                let lo = self.seek_min.max(0);
                let hi = if self.seek_max > lo { self.seek_max } else { self.snap.end };
                let to = lo + ((hi - lo) as f64 * part.clamp(0.0, 1.0)) as i64;
                let ok = wait!(s.TryChangePlaybackPositionAsync(to));
                if ok == Ok(true) { (self.snap.position, self.snap.at, self.seek) = (to, now(), now()) }
                ok
            }
        }.map(|_| ())
    }

    fn watch(&mut self, tx: &Sender<Msg>) -> Result<()> {
        for (s, _, t) in self.all.drain(..) {
            let _ = s.RemovePlaybackInfoChanged(t[0]);
            let _ = s.RemoveTimelinePropertiesChanged(t[1]);
            let _ = s.RemoveMediaPropertiesChanged(t[2]);
        }
        for s in self.manager.GetSessions()? {
            let (a, b, c) = (tx.clone(), tx.clone(), tx.clone());
            let Ok(id) = s.SourceAppUserModelId() else { continue };
            let t = [
                s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Msg::State); Ok(()) })).unwrap_or_default(),
                s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Msg::State); Ok(()) })).unwrap_or_default(),
                s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = c.send(Msg::Track); Ok(()) })).unwrap_or_default(),
            ];
            self.all.push((s, id.to_string_lossy(), t));
        }
        Ok(())
    }

    fn refresh(&mut self, tx: &Sender<Msg>) -> bool {
        self.read_state(tx).unwrap_or_else(|_| {
            // o player fechou no meio da leitura
            self.id = None;
            self.selected = None;
            self.list = true;
            let n = &mut self.snap;
            (n.id, n.playing, n.can_shuffle, n.can_repeat, n.can_prev, n.can_next, n.can_seek) = (None, false, false, false, false, false, false);
            false
        })
    }

    fn read_state(&mut self, tx: &Sender<Msg>) -> Result<bool> {
        let sessions = self.manager.GetSessions()?;
        let same_list = sessions.Size().ok() == Some(self.all.len() as u32)
            && (0..self.all.len()).all(|i| {
                let Ok(s) = sessions.GetAt(i as u32) else { return false };
                match (s.cast::<IUnknown>(), self.all[i].0.cast::<IUnknown>()) {
                    (Ok(a), Ok(b)) => a.as_raw() == b.as_raw(),
                    _ => false,
                }
            });
        if self.list || !same_list { self.watch(tx)?; self.list = false }

        // Spotify playing > dedicated music app playing > last playing > any playing;
        // when paused, keep the last active session before falling back to Spotify/music apps.
        let live = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Status::Playing);
        let mine: Vec<_> = self.all.iter().filter(|s| ours(&s.1)).map(|s| (s.0.clone(), s.1.clone(), live(&s.0))).collect();
        let meta: Vec<(String, bool)> = mine.iter().map(|s| (s.1.clone(), s.2)).collect();
        let next = pick_session(&meta, self.id.as_deref()).map(|i| mine[i].clone());
        let same_session = match (&self.selected, &next) {
            (Some(a), Some((b, _, _))) => match (a.cast::<IUnknown>(), b.cast::<IUnknown>()) {
                (Ok(ua), Ok(ub)) => ua.as_raw() == ub.as_raw(),
                _ => false,
            },
            (None, None) => true,
            _ => false,
        };
        let id = next.as_ref().map(|s| s.1.clone());
        if id != self.id || !same_session { (self.read, self.seek) = (true, 0) }
        self.selected = next.as_ref().map(|s| s.0.clone());
        let n = &mut self.snap;
        let mut track = false;
        // Never leak title, cover, controls, or timeline across players or distinct sessions of the same browser.
        if id.is_some() && (id != self.owner || !same_session) {
            self.owner = id.clone();
            self.name.clear();
            self.cover_sig = 0;
            *n = Snap { id: id.clone(), track: n.track, last_play: n.last_play, rate: 1.0, ..Default::default() };
            track = true;
        }
        (self.id, n.id) = (id.clone(), id);
        let Some((s, _, _)) = next else {
            let had_track = !n.title.is_empty();
            self.owner = None;
            self.name.clear();
            self.cover_sig = 0;
            self.seek_min = 0;
            self.seek_max = 0;
            *n = Snap { track: n.track + u32::from(had_track), last_play: n.last_play, rate: 1.0, ..Default::default() };
            return Ok(had_track);
        };
        let i = s.GetPlaybackInfo()?;
        n.playing = i.PlaybackStatus().unwrap_or(Status::Paused) == Status::Playing;
        n.rate = i.PlaybackRate().and_then(|r| r.Value()).ok().filter(|r| r.is_finite() && *r > 0.0).unwrap_or(1.0);
        n.shuffle = i.IsShuffleActive().and_then(|r| r.Value()).unwrap_or(false);
        n.repeat = match i.AutoRepeatMode().and_then(|r| r.Value()) { Ok(Repeating::List) => Repeat::All, Ok(Repeating::Track) => Repeat::One, _ => Repeat::Off };
        if let Ok(c) = i.Controls() {
            n.can_shuffle = c.IsShuffleEnabled().unwrap_or(false);
            n.can_repeat = c.IsRepeatEnabled().unwrap_or(false);
            n.can_prev = c.IsPreviousEnabled().unwrap_or(false);
            n.can_next = c.IsNextEnabled().unwrap_or(false);
            n.can_seek = c.IsPlaybackPositionEnabled().unwrap_or(false);
        } else {
            (n.can_shuffle, n.can_repeat, n.can_prev, n.can_next, n.can_seek) = (false, false, false, false, false);
        }
        if n.playing { n.last_play = Some(Instant::now()) }
        if let Ok(t) = s.GetTimelineProperties()
            && let (Ok(pos), Ok(end), Ok(upd)) = (t.Position(), t.EndTime(), t.LastUpdatedTime())
        {
            let at = upd.universal_time;
            let now_t = now();
            // Reject zero or far-future timestamps and stale pre-seek updates.
            if (at <= now_t + 50_000_000) && (at >= self.seek || now_t - self.seek > 30_000_000) {
                (n.position, n.end, n.at) = (pos.duration.max(0), end.duration.max(0), if at > 0 { at } else { now_t });
                self.seek_min = t.MinSeekTime().map(|v| v.duration.max(0)).unwrap_or(0);
                self.seek_max = t.MaxSeekTime().map(|v| v.duration.max(0)).unwrap_or(0);
            }
        } else {
            (n.position, n.end, n.at) = (0, 0, 0);
            (self.seek_min, self.seek_max) = (0, 0);
        }
        if self.read {
            self.read = false;
            self.last_track_read = Instant::now();
            match self.read_track(&s) { Ok(t) => track |= t, Err(_) => self.read = true }
        }
        if track { self.snap.track += 1 }
        Ok(track)
    }

    fn read_track(&mut self, s: &Session) -> Result<bool> {
        let p = wait!(s.TryGetMediaPropertiesAsync())?;
        let (title, artist) = (p.Title()?.to_string_lossy(), p.Artist().map(|v| v.to_string_lossy()).unwrap_or_default());
        if title.is_empty() { return Ok(false) }
        let album = p.AlbumTitle().map(|v| v.to_string_lossy()).unwrap_or_default();
        let album_artist = p.AlbumArtist().map(|v| v.to_string_lossy()).unwrap_or_default();
        let name = format!("{title}\n{artist}");
        let pic = read_cover(&p, self.size).ok().map(Arc::new);
        let sig = pic_sig(pic.as_deref());
        let name_changed = name != self.name;
        if name_changed {
            self.seek = 0;
            self.again_tries = 0;
            self.again = Some(Instant::now() + Duration::from_millis(if artist.is_empty() || pic.is_none() { 800 } else { 1500 }));
        } else if (artist.is_empty() || pic.is_none()) && self.again.is_none() && self.again_tries < 3 && self.snap.cover.is_none() {
            self.again_tries += 1;
            self.again = Some(Instant::now() + Duration::from_millis(1500));
        }
        let n = &mut self.snap;
        if !name_changed && album == n.album && album_artist == n.album_artist && sig == self.cover_sig {
            return Ok(false);
        }
        self.name = name;
        self.cover_sig = sig;
        (n.title, n.artist, n.album, n.album_artist) = (title, artist, album, album_artist);
        n.color = pic.as_ref().and_then(|p| p.vivid());
        n.cover = pic;
        Ok(true)
    }
}

fn read_cover(p: &GlobalSystemMediaTransportControlsSessionMediaProperties, size: u32) -> Result<cover::Pic> {
    let s = wait!(p.Thumbnail()?.OpenReadAsync())?;
    let n = s.Size()?.min(32 << 20) as u32;
    let r = DataReader::CreateDataReader(&s)?;
    wait!(r.LoadAsync(n))?;
    let mut bytes = vec![0; r.UnconsumedBufferLength()? as usize];
    r.ReadBytes(&mut bytes)?;
    let _ = r.Close();
    let _ = s.Close();
    cover::Pic::decode(&bytes, size)
}

pub fn clock(t: i64) -> String {
    let s = t.max(0) / 10_000_000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

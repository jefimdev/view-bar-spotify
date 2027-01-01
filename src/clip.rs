//! Previa do clipe oficial, do catalogo aberto da Apple, sem login e sem som. Quem toca e o proprio Windows, na placa de video: nada de navegador.
use crate::{gpu::*, log, media::Snap};
use std::{collections::HashMap, sync::{Arc, atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Relaxed}, mpsc::*}, time::{Duration, Instant}};
use windows::{Data::Json::JsonObject, Foundation::Uri, Web::Http::HttpClient, Win32::{Foundation::RECT, Globalization::*, Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Media::MediaFoundation::*, System::Com::*}, core::*};

// ---------- achar ----------

#[derive(Debug)]
pub(crate) enum MotionEvent { Url(String), SourceUnavailable }

type Found = (String, Option<String>);
pub struct Videos { known: HashMap<String, String>, cache_gen: u64, busy: bool, current: String, cancel: Arc<AtomicBool>, again: Option<Instant>, link: (Sender<Found>, Receiver<Found>) }

impl Videos {
    pub fn new() -> Videos { Videos { known: HashMap::new(), cache_gen: crate::cache::generation(), busy: false, current: String::new(), cancel: Arc::new(AtomicBool::new(false)), again: None, link: channel() } }

    /// Endereco da previa, ou None: ainda nao se sabe ou nao tem.
    pub fn get(&mut self, m: &Snap) -> Option<String> {
        let cache_gen = crate::cache::generation();
        if cache_gen != self.cache_gen {
            self.cache_gen = cache_gen;
            self.known.clear();
            self.again = None;
        }
        while let Ok((key, url)) = self.link.1.try_recv() {
            if key == self.current { self.busy = false; }
            match url {
                Some(u) => {
                    if self.known.len() >= 256 { self.known.clear(); }
                    self.known.insert(key, u);
                }
                None if key == self.current => self.again = Some(Instant::now() + Duration::from_secs(8)),
                None => {}
            }
        }
        let key = format!("{}\t{}", m.title, m.artist);
        if self.current != key {
            self.cancel.store(true, Relaxed);
            self.cancel = Arc::new(AtomicBool::new(false));
            self.current = key.clone();
            self.busy = false;
            self.again = None;
        }
        if let Some(u) = self.known.get(&key) { return (!u.is_empty()).then(|| u.clone()) }
        if let Some(cached) = crate::cache::get("clip", &key) {
            if self.known.len() >= 256 { self.known.clear(); }
            self.known.insert(key, cached.clone());
            return Some(cached);
        }
        if !self.busy && self.again.is_none_or(|a| a <= Instant::now()) && !m.title.is_empty() {
            let (tx, title, artist) = (self.link.0.clone(), m.title.clone(), m.artist.clone());
            let gen_now = crate::cache::generation();
            let cancel = self.cancel.clone();
            self.busy = std::thread::Builder::new().spawn(move || {
                if cancel.load(Relaxed) { return }
                unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
                let found = apple(&title, &artist).ok();
                if cancel.load(Relaxed) { return }
                if let Some(url) = &found && !url.is_empty() {
                    crate::cache::set_if_gen("clip", &key, url, gen_now);
                }
                let _ = tx.send((key, found));
            }).is_ok();
        }
        None
    }
}

/// Estimated horizontal resolution explicitly encoded in an Apple video URL (e.g. `.1920w.`, `.1280x720.`).
fn video_width(url: &str) -> i32 {
    let path = url.split('?').next().unwrap_or(url);
    for seg in path.split('.') {
        if let Some(w_str) = seg.strip_suffix('w')
            && let Ok(n) = w_str.parse::<i32>()
            && (100..10000).contains(&n)
        {
            return n;
        }
        if let Some((w_str, h_str)) = seg.split_once('x')
            && let (Ok(w), Ok(h)) = (w_str.parse::<i32>(), h_str.parse::<i32>())
            && (100..10000).contains(&w) && (100..10000).contains(&h)
        {
            return w;
        }
    }
    0
}

fn better_video(candidate: &str, current: &str) -> bool {
    let cw = video_width(candidate);
    if cw > 1920 { return false }
    if current.is_empty() { return true }
    let curw = video_width(current);
    cw > curw
}

#[test]
fn video_quality_ranking() {
    assert!(video_width("https://x.apple.com/a.1920w.h264lc.U.p.m4v") > video_width("https://x.apple.com/b.1280x720.h264lc.U.p.m4v"));
    assert!(video_width("https://x.apple.com/b.1280x720.h264lc.U.p.m4v") > video_width("https://x.apple.com/c.640x384.h264lc.U.p.m4v"));
    assert_eq!(video_width("https://x.apple.com/unknown.2025.m4v"), 0);
    assert!(!better_video("https://x.apple.com/a.3840w.h264lc.U.p.m4v", ""));
    assert!(better_video("https://x.apple.com/a.1920w.h264lc.U.p.m4v", "https://x.apple.com/b.1280x720.m4v"));
}

fn thread_http_client() -> Result<HttpClient> {
    thread_local! {
        static CLIENT: std::cell::RefCell<Option<HttpClient>> = const { std::cell::RefCell::new(None) };
    }
    CLIENT.with(|slot| {
        if let Some(c) = slot.borrow().as_ref() {
            return Ok(c.clone());
        }
        let client = HttpClient::new()?;
        if let Ok(headers) = client.DefaultRequestHeaders() {
            let _ = headers.UserAgent().and_then(|ua| ua.TryParseAdd(&HSTRING::from(concat!("ViewBarSpotify/", env!("CARGO_PKG_VERSION")))));
        }
        *slot.borrow_mut() = Some(client.clone());
        Ok(client)
    })
}

/// GET HTTPS/HTTP bytes with HTTP status check, hard incremental byte cap, and explicit deadline cancellation.
pub(crate) fn http_get_bytes(url: &str, timeout: Duration, max_bytes: u32) -> Result<Vec<u8>> {
    use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
    crate::ttml::keep_mta_alive();
    let client = thread_http_client()?;
    let uri = Uri::CreateUri(&HSTRING::from(url))?;
    let start = Instant::now();
    let get_op = client.GetAsync(&uri)?;
    while get_op.Status()? == windows::Foundation::AsyncStatus::Started {
        if start.elapsed() >= timeout {
            let _ = get_op.Cancel();
            return Err(Error::from_hresult(HRESULT(0x800705B4u32 as i32)));
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    let resp = get_op.GetResults()?;
    if !resp.IsSuccessStatusCode()? {
        let _ = resp.Close();
        return Err(Error::empty());
    }
    let stream_op = resp.Content()?.ReadAsInputStreamAsync()?;
    while stream_op.Status()? == windows::Foundation::AsyncStatus::Started {
        if start.elapsed() >= timeout {
            let _ = stream_op.Cancel();
            let _ = resp.Close();
            return Err(Error::from_hresult(HRESULT(0x800705B4u32 as i32)));
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    let stream = stream_op.GetResults()?;
    let mut out = Vec::new();
    let chunk_size = 64 * 1024u32;
    let buf = Buffer::Create(chunk_size)?;
    loop {
        if start.elapsed() >= timeout {
            let _ = stream.Close();
            let _ = resp.Close();
            return Err(Error::from_hresult(HRESULT(0x800705B4u32 as i32)));
        }
        let read_op = stream.ReadAsync(&buf, chunk_size, InputStreamOptions::Partial)?;
        while read_op.Status()? == windows::Foundation::AsyncStatus::Started {
            if start.elapsed() >= timeout {
                let _ = read_op.Cancel();
                let _ = stream.Close();
                let _ = resp.Close();
                return Err(Error::from_hresult(HRESULT(0x800705B4u32 as i32)));
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let got = read_op.GetResults()?;
        let len = got.Length()?;
        if len == 0 { break }
        if out.len().saturating_add(len as usize) > max_bytes as usize {
            let _ = stream.Close();
            let _ = resp.Close();
            return Err(Error::empty());
        }
        let mut chunk = vec![0u8; len as usize];
        DataReader::FromBuffer(&got)?.ReadBytes(&mut chunk)?;
        out.extend_from_slice(&chunk);
    }
    let _ = stream.Close();
    let _ = resp.Close();
    if out.is_empty() { return Err(Error::empty()) }
    Ok(out)
}

/// GET HTTPS/HTTP text with HTTP status validation, strict deadline, and hard 4 MB cap before allocation.
pub(crate) fn http_get_text(url: &str, timeout: Duration) -> Result<String> {
    let bytes = http_get_bytes(url, timeout, 4 * 1024 * 1024)?;
    String::from_utf8(bytes).map_err(|_| Error::empty())
}

fn user_country() -> String {
    let mut geo = [0u16; 8];
    unsafe { GetUserDefaultGeoName(&mut geo) };
    if (65..=90).contains(&geo[0]) && (65..=90).contains(&geo[1]) && geo[2] == 0 {
        String::from_utf16_lossy(&geo[..2])
    } else {
        "US".into()
    }
}

/// Lead artist token safe for search queries across iTunes, Deezer, TheAudioDB and NetEase.
/// Avoids `"&"` (`%26`), `"/"` and `" x "` breaking API searches (e.g. `"113 & Rim'K"` -> `"113"`).
fn search_artist(artist: &str) -> &str {
    let mut s = crate::scene::primary_artist(artist);
    for sep in [" & ", "&", " x ", " X ", " / "] {
        if let Some((lead, _)) = s.split_once(sep) {
            let lead = lead.trim();
            if !lead.is_empty() { s = lead; }
        }
    }
    s
}

/// Endereco da previa do clipe na Apple, ou vazio. Consulta a regiao local e os EUA em paralelo
/// e escolhe sempre a maior resolucao compativel. So aceita o mesmo titulo e o mesmo artista.
pub fn apple(title: &str, artist: &str) -> Result<String> {
    let country = user_country();
    let regions: Vec<&str> = if country == "US" { vec!["US"] } else { vec![country.as_str(), "US"] };
    let primary = search_artist(artist);
    let term = Uri::EscapeComponent(&HSTRING::from(format!("{} {primary}", short(title))))?.to_string_lossy();
    let results: Vec<Option<String>> = std::thread::scope(|s| {
        let handles: Vec<_> = regions.into_iter().map(|region| {
            let term = term.clone();
            s.spawn(move || -> Option<String> {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let ask = format!("https://itunes.apple.com/search?country={region}&media=musicVideo&entity=musicVideo&limit=50&term={term}");
                let text = http_get_text(&ask, Duration::from_secs(6)).ok()?;
                pick(&text, title, artist).ok()
            })
        }).collect();
        handles.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut any_ok = false;
    let mut best = String::new();
    for url in results.into_iter().flatten() {
        any_ok = true;
        if !url.is_empty() && better_video(&url, &best) {
            best = url;
        }
    }
    if !any_ok { return Err(Error::from_hresult(HRESULT(0x80004005u32 as i32))) }
    Ok(best)
}

fn pick(json: &str, title: &str, artist: &str) -> Result<String> {
    let clean_who = crate::scene::primary_artist(artist);
    let (name, who) = (plain(&short(title)), plain(clean_who));
    if name.is_empty() || who.is_empty() { return Ok(String::new()) }
    let all = JsonObject::Parse(&HSTRING::from(json))?.GetNamedArray(h!("results"))?;
    let mut best = String::new();
    // Second pass accepts any credited collaborator across commas, semicolons, "&", "x", "/".
    let mut artists: Vec<String> = Vec::new();
    for part in artist.split([',', ';']) {
        let p = plain(crate::scene::primary_artist(part));
        if !p.is_empty() { artists.push(p); }
        for sep in [" & ", " x ", " X ", " / "] {
            for sub in part.split(sep) {
                let sp = plain(crate::scene::primary_artist(sub));
                if !sp.is_empty() && !artists.contains(&sp) { artists.push(sp); }
            }
        }
    }
    for turn in 0..2 {
        for i in 0..all.Size()? {
            let Ok(v) = all.GetObjectAt(i) else { continue };
            let get = |k: &HSTRING| v.GetNamedString(k).map(|s| s.to_string_lossy()).unwrap_or_default();
            let raw_track = get(h!("trackName"));
            let raw_by = get(h!("artistName"));
            let low_track = raw_track.to_lowercase();
            let low_by = raw_by.to_lowercase();
            if (!title.to_lowercase().contains("karaoke") && low_track.contains("karaoke"))
                || (!artist.to_lowercase().contains("karaoke") && low_by.contains("karaoke"))
                || (!artist.to_lowercase().contains("tribute") && low_by.contains("tribute"))
            {
                continue;
            }
            let by = plain(&raw_by);
            let raw_parts: Vec<String> = raw_by
                .split([',', ';'])
                .flat_map(|p| p.split(" & ").flat_map(|s| s.split(" x ")).flat_map(|s| s.split(" / ")))
                .map(|p| plain(crate::scene::primary_artist(p)))
                .filter(|p| !p.is_empty())
                .collect();
            let matches_artist = |target: &str| {
                by == target
                    || by.starts_with(&format!("{target} feat "))
                    || by.starts_with(&format!("{target} featuring "))
                    || raw_parts.iter().any(|p| p == target)
            };
            let same = if turn == 0 {
                matches_artist(&who)
            } else {
                artists.iter().any(|a| matches_artist(a))
            };
            if by.is_empty() || !same || plain(&short(&raw_track)) != name { continue }
            let url = get(h!("previewUrl"));
            let host = url.strip_prefix("https://").and_then(|u| u.split('/').next()).unwrap_or("");
            if (host.ends_with(".apple.com") || host.ends_with(".mzstatic.com")) && video_width(&url) <= 1920 && better_video(&url, &best) { best = url }
        }
        if !best.is_empty() { break }
    }
    Ok(best)
}

/// Titulo sem o que nao muda a gravacao: participacoes, "clipe oficial", ano da remasterizacao. Remix e ao vivo ficam: sao outra gravacao.
fn short(s: &str) -> String {
    const OUT: [&str; 24] = [
        "feat", "ft", "with", "com", "official", "oficial", "clipe oficial", "clip officiel",
        "clip", "vídeo", "video", "music video", "official audio", "audio", "lyrics",
        "lyric video", "official lyric", "visualizer", "paroles", "mv", "m/v",
        "4k", "hd", "explicit",
    ];
    const KEEP: [&str; 7] = ["remix", "mix", "live", "ao vivo", "acoustic", "acústico", "acústica"];
    let word = |t: &str, w: &str| t.match_indices(w).any(|(i, _)| !t[..i].ends_with(char::is_alphanumeric) && !t[i + w.len()..].starts_with(char::is_alphanumeric));
    let year = |t: &str| t.split_once(' ').filter(|p| p.0.len() == 4 && p.0.parse::<u32>().is_ok()).map_or(t.to_string(), |p| p.1.to_string()).starts_with("remaster");
    let (mut o, mut rest) = (String::new(), s);
    while let Some(i) = rest.find(['(', '[']) {
        let Some(n) = rest[i..].find([')', ']']) else { break };
        let inside = rest[i + 1..i + n].to_lowercase();
        // "part. Fulano" sai; "Part 2" e "Part II" ficam
        let part = inside.strip_prefix("part").is_some_and(|p| !p.starts_with(char::is_alphanumeric) && !p.trim_start_matches('.').split_whitespace().next().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit() || "ivx".contains(c))));
        let prod = inside.starts_with("prod.") || inside.starts_with("prod ");
        let cut = !KEEP.iter().any(|w| word(&inside, w)) && (part || prod || year(&inside) || OUT.iter().any(|w| inside.starts_with(w) && !inside[w.len()..].starts_with(char::is_alphanumeric)));
        o += if cut { rest[..i].trim_end() } else { &rest[..i + n + 1] };
        rest = &rest[i + n + 1..];
    }
    o += rest;
    if let Some(i) = o.rfind(" - ") && year(&o[i + 3..].trim().to_lowercase()) { o.truncate(i) }
    // Scan byte indices directly on `o` so case-folding length changes (e.g. 'İ' -> 'i\u{307}') never panic.
    let mut depth = 0i32;
    let mut cut_at: Option<usize> = None;
    for (i, c) in o.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            ' ' if depth == 0 && i >= 1 => {
                let tail = &o[i..];
                if [" feat. ", " feat ", " ft. ", " ft ", " featuring "]
                    .iter()
                    .any(|sep| tail.len() >= sep.len() && tail.is_char_boundary(sep.len()) && tail[..sep.len()].eq_ignore_ascii_case(sep))
                {
                    cut_at = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    if let Some(i) = cut_at { o.truncate(i); }
    o.trim().into()
}

/// So letras e numeros, minusculos e sem acento.
fn plain(s: &str) -> String {
    let u: Vec<u16> = s.to_lowercase().encode_utf16().collect();
    let mut b = vec![0u16; u.len() * 4 + 16];
    let n = unsafe { NormalizeString(NormalizationD, &u, Some(&mut b)) };
    let s = if n > 0 { String::from_utf16_lossy(&b[..n as usize]) } else { s.to_lowercase() };
    let s: String = s.chars().filter(|c| !matches!(*c as u32, 0x300..=0x36F | 0x64B..=0x65F | 0x3099 | 0x309A)).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------- tocar ----------

const PLAYING: u8 = 1;
const FAILED: u8 = 2;

#[implement(IMFMediaEngineNotify)]
struct Notify(Arc<AtomicU8>);
impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_PLAYING.0 as u32 { self.0.fetch_or(PLAYING, Relaxed); }
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 { self.0.fetch_or(FAILED, Relaxed); }
        Ok(())
    }
}

/// Single shared lock guarding MFStartup/MFShutdown refcount transitions across threads.
static MF_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static MF_REFS: AtomicUsize = AtomicUsize::new(0);
struct MfGuard;
impl MfGuard {
    fn acquire() -> Result<Self> {
        let _g = MF_LOCK.lock().map_err(|_| Error::empty())?;
        if MF_REFS.load(Relaxed) == 0 {
            unsafe { MFStartup(MF_VERSION, 0)?; }
        }
        MF_REFS.fetch_add(1, Relaxed);
        Ok(MfGuard)
    }
}
impl Drop for MfGuard {
    fn drop(&mut self) {
        if let Ok(_g) = MF_LOCK.lock() {
            let prev = MF_REFS.fetch_sub(1, Relaxed);
            if prev == 1 {
                unsafe { let _ = MFShutdown(); }
            }
        }
    }
}

struct Player { engine: IMFMediaEngine, state: Arc<AtomicU8>, _manager: IMFDXGIDeviceManager, _mf: MfGuard, image: Option<Target>, last: i64, run: bool }
impl Drop for Player { fn drop(&mut self) { unsafe { let _ = self.engine.Shutdown(); } } }

/// A previa atual e quanto ela ja apareceu.
#[derive(Default)]
pub struct Clip { url: Option<String>, failed_at: Option<Instant>, player: Option<Player>, light: f64 }

impl Clip {
    pub fn loading_or_playing(&self) -> bool { self.player.is_some() }

    pub fn show(&mut self, gpu: &Gpu, url: Option<String>) {
        if url == self.url {
            // Allow retrying a previously failed URL after a brief cooldown.
            let retry = url.is_some() && self.player.is_none() && self.failed_at.is_some_and(|t| t.elapsed() >= Duration::from_secs(15));
            if !retry { return }
        }
        (self.player, self.light, self.failed_at) = (None, 0.0, None);
        self.url = url;
        if let Some(u) = &self.url {
            match open(gpu, u) {
                Ok(p) => self.player = Some(p),
                Err(e) => {
                    self.failed_at = Some(Instant::now());
                    log(&format!("clip {:?}", e.code()));
                }
            }
        }
    }

    /// Um quadro: traz a imagem nova do video, se houver. true quando mudou algo.
    pub fn step(&mut self, gpu: &Gpu, dt: f64, run: bool) -> bool {
        let Some(p) = &mut self.player else { return false };
        let state = p.state.load(Relaxed);
        if state & FAILED != 0 {
            self.player = None;
            self.light = 0.0;
            self.failed_at = Some(Instant::now());
            return true;
        }
        unsafe {
            if run != p.run {
                let res = if run { p.engine.Play() } else { p.engine.Pause() };
                if res.is_ok() { p.run = run; }
            }
            if state & PLAYING == 0 { return false }
            let (mut w, mut h) = (0, 0);
            if p.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)).is_err() || w == 0 || h == 0 { return false }
            if p.image.as_ref().is_none_or(|t| t.tex.w != w || t.tex.h != h) {
                p.image = gpu.target(w, h, false).ok();
                p.last = -1;
            }
            let Some(image) = &p.image else { return false };
            let mut new = false;
            if let Ok(at) = p.engine.OnVideoStreamTick() && at != p.last && let Some(s) = Gpu::surface(image) {
                new = p.engine.TransferVideoFrame(&s, None, &RECT { left: 0, top: 0, right: image.tex.w as i32, bottom: image.tex.h as i32 }, None).is_ok();
                if new { p.last = at }
            }
            if self.light < 1.0 && p.last >= 0 { self.light = (self.light + dt / 0.8).min(1.0); new = true }
            new
        }
    }

    pub fn image(&self) -> Option<(&Tex, f64)> { self.player.as_ref().filter(|_| self.light > 0.0).and_then(|p| p.image.as_ref()).map(|t| (&t.tex, self.light)) }
}

fn open(gpu: &Gpu, url: &str) -> Result<Player> {
    unsafe {
        let mf = MfGuard::acquire()?;
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(Error::empty)?;
        manager.ResetDevice(&gpu.dev, token)?;
        let mut a = None;
        MFCreateAttributes(&mut a, 3)?;
        let a = a.ok_or_else(Error::empty)?;
        let state = Arc::new(AtomicU8::new(0));
        let notify: IMFMediaEngineNotify = Notify(state.clone()).into();
        a.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        a.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
        a.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        let engine = factory.CreateInstance(0, &a)?;
        engine.SetMuted(true)?; // o som e o do Spotify que ja esta tocando
        engine.SetLoop(true)?;
        engine.SetSource(&BSTR::from(url))?;
        engine.Play()?;
        Ok(Player { engine, state, _manager: manager, _mf: mf, image: None, last: -1, run: true })
    }
}

/// For Apple HLS master playlists, select the highest-resolution H.264 variant
/// (<= 2160p) so Media Foundation starts sharp immediately instead of locking
/// onto the lowest adaptive tier. Falls back to the master URL on any error.
fn best_hls(master_url: &str) -> Option<String> {
    let path = master_url.split('?').next().unwrap_or(master_url);
    if !path.ends_with(".m3u8") { return None }
    let body = http_get_text(master_url, Duration::from_secs(4)).ok()?;
    pick_hls_variant(&body, master_url)
}

fn pick_hls_variant(playlist: &str, base_url: &str) -> Option<String> {
    let base_no_query = base_url.split('?').next().unwrap_or(base_url);
    let base_prefix = base_no_query.rsplit_once('/').map(|(p, _)| format!("{p}/"))?;
    let mut best: Option<(bool, u64, u64, String)> = None;
    let mut pending: Option<(bool, u64, u64)> = None;
    for raw in playlist.lines() {
        let line = raw.trim();
        if let Some(info) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let mut w = 0u64;
            let mut h = 0u64;
            let mut bw = 0u64;
            let is_avc = info.contains("avc1");
            for part in info.split(',') {
                if let Some(res) = part.strip_prefix("RESOLUTION=") {
                    if let Some((ws, hs)) = res.split_once('x') {
                        w = ws.parse().unwrap_or(0);
                        h = hs.parse().unwrap_or(0);
                    }
                } else if let Some(b) = part.strip_prefix("BANDWIDTH=") {
                    bw = b.parse().unwrap_or(0);
                }
            }
            // Enforce strict 1920w cap on HLS motion artwork matching README guarantees.
            let pixels = if w > 0 && w <= 1920 && h > 0 && h <= 1920 { w.saturating_mul(h) } else { 0 };
            pending = (pixels > 0).then_some((is_avc, pixels, bw));
        } else if !line.is_empty() && !line.starts_with('#')
            && let Some((is_avc, pixels, bw)) = pending.take()
        {
                let candidate = if line.starts_with("https://") {
                    line.to_string()
                } else if line.starts_with('/') {
                    let origin = base_url.strip_prefix("https://")
                        .and_then(|rest| rest.split('/').next())
                        .map(|h| format!("https://{h}"))?;
                    format!("{origin}{line}")
                } else {
                    format!("{base_prefix}{line}")
                };
                let host = candidate.strip_prefix("https://").and_then(|s| s.split('/').next()).unwrap_or("");
                if !(host.ends_with(".mzstatic.com") || host.ends_with(".itunes.apple.com") || host.ends_with(".apple.com")) {
                    continue;
                }
                let rank = (is_avc, pixels, bw);
                if best.as_ref().is_none_or(|b| rank > (b.0, b.1, b.2)) {
                    best = Some((is_avc, pixels, bw, candidate));
                }
        }
    }
    best.map(|b| b.3)
}

#[test]
fn hls_picks_highest_avc_variant() {
    let master = "\
#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=263923,CODECS=\"avc1.64001f\",RESOLUTION=310x414
low.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=11287731,CODECS=\"avc1.640028\",RESOLUTION=1080x1440
hd.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=26796986,CODECS=\"hvc1.2.20000000\",RESOLUTION=2048x2732
hevc.m3u8
";
    assert_eq!(
        pick_hls_variant(master, "https://mvod.itunes.apple.com/dir/master.m3u8").as_deref(),
        Some("https://mvod.itunes.apple.com/dir/hd.m3u8")
    );
    assert!(pick_hls_variant("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100,RESOLUTION=640x480\nhttps://evil.invalid/v.m3u8\n", "https://mvod.itunes.apple.com/dir/master.m3u8").is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn titles() {
        for (a, b) in [("Song (feat. X)", "Song"), ("Song (Official Video) [4K]", "Song"), ("Song - 2011 Remastered", "Song"), ("Song (Live)", "Song (Live)"), ("Song (Remix feat. X)", "Song (Remix feat. X)"), ("Song (Part 2)", "Song (Part 2)"), ("Song (part. Fulano)", "Song"), ("Song (Party)", "Song (Party)"), ("Song - Live", "Song - Live")] { assert_eq!(short(a), b, "{a}") }
        assert_eq!(plain("Águas de Março!"), "aguas de marco");
    }
    #[test]
    fn apple_cdn() {
        let j = r#"{"results":[{"trackName":"Sophie Marceau","artistName":"Test","previewUrl":"https://video.mzstatic.com/test.m4v"}]}"#;
        assert_eq!(pick(j, "Sophie Marceau", "Test").unwrap(), "https://video.mzstatic.com/test.m4v");
        assert_eq!(pick(j, "Sophie Marceau", "Other").unwrap(), "");
    }
    #[test]
    fn choice() {
        let j = r#"{"results":[{"trackName":"Song (Live)","artistName":"Ana","previewUrl":"https://a.apple.com/x.640x360.m4v"},{"trackName":"Song","artistName":"Ana","previewUrl":"https://a.apple.com/y.640x360.m4v"},{"trackName":"Song (Official Video)","artistName":"Ana","previewUrl":"https://a.apple.com/z.1280x720.m4v"},{"trackName":"Song","artistName":"Bia","previewUrl":"https://a.apple.com/w.m4v"},{"trackName":"Song","artistName":"Caio","previewUrl":"https://mal.com/w.m4v"}]}"#;
        assert_eq!(pick(j, "Song", "Ana").unwrap(), "https://a.apple.com/z.1280x720.m4v");
        assert_eq!(pick(j, "Song", "Bia, Léo").unwrap(), "https://a.apple.com/w.m4v");
        assert_eq!(pick(j, "Song", "Bia Junior").unwrap(), "");
        assert_eq!(pick(j, "Song", "Caio").unwrap(), "");
        assert_eq!(pick(j, "Other", "Ana").unwrap(), "");
        assert_eq!(search_artist("113 & Rim'K"), "113");
        assert_eq!(search_artist("Gorillaz & De La Soul"), "Gorillaz");
        assert_eq!(search_artist("Drake - Topic"), "Drake");
        let j2 = r#"{"results":[{"trackName":"Tonton du bled","artistName":"113 & Rim'K","previewUrl":"https://video-ssl.itunes.apple.com/tonton.1920w.m4v"}]}"#;
        assert_eq!(pick(j2, "Tonton du bled", "113 & Rim'K").unwrap(), "https://video-ssl.itunes.apple.com/tonton.1920w.m4v");
        assert_eq!(pick(j2, "Tonton du bled", "113").unwrap(), "https://video-ssl.itunes.apple.com/tonton.1920w.m4v");
        let j3 = r#"{"results":[{"trackName":"Track","artistName":"Alpha","previewUrl":"https://video.mzstatic.com/alpha.1280w.m4v"}]}"#;
        assert_eq!(pick(j3, "Track", "Alpha x Beta").unwrap(), "https://video.mzstatic.com/alpha.1280w.m4v");
        assert_eq!(pick(j3, "Track", "Beta / Alpha").unwrap(), "https://video.mzstatic.com/alpha.1280w.m4v");
        assert_eq!(search_artist("Alpha x Beta"), "Alpha");
        assert_eq!(search_artist("Alpha / Beta"), "Alpha");
    }
    #[test]
    fn short_strips_noise_and_bare_feat_outside_parens() {
        assert_eq!(short("Song feat. Guest"), "Song");
        assert_eq!(short("Song ft Guest"), "Song");
        assert_eq!(short("Song featuring Guest"), "Song");
        assert_eq!(short("Song [Official Lyric Video]"), "Song");
        assert_eq!(short("Song (prod. Producer)"), "Song");
        assert_eq!(short("Song (Explicit) [4K]"), "Song");
        assert_eq!(short("Song (Acoustic)"), "Song (Acoustic)");
        assert_eq!(short("Song (Remix ft. Guest)"), "Song (Remix ft. Guest)");
        // Turkish capital dotted I expands in to_lowercase() (2 bytes -> 3 bytes); must never panic.
        assert_eq!(short("İstanbul feat. Guest"), "İstanbul");
        assert_eq!(short("Kelvin ft. X"), "Kelvin");
        assert_eq!(short("A feat. B"), "A");
        assert_eq!(short("Artist - Song - 2011 Remastered"), "Artist - Song");
        assert_eq!(file_url(std::path::Path::new("C:\\Music\\Track #1 %50?.mp4")), "file:///C:/Music/Track%20%231%20%2550%3F.mp4");
    }
    #[test]
    fn browser_candidates_handles_collaborators_and_upload_formats() {
        let c1 = browser_candidates("Track (Official Audio)", "Alpha · Beta");
        assert!(c1.contains(&("Track".into(), "Alpha · Beta".into())));
        assert!(c1.contains(&("Track".into(), "Alpha".into())));
        for sep in [" • ", " and ", " & ", " x ", " / "] {
            let c = browser_candidates("Track", &format!("Alpha{sep}Beta"));
            assert!(c.contains(&("Track".into(), "Alpha".into())), "missing lead for {sep:?}: {c:?}");
        }
        let c2 = browser_candidates("Alpha - Track (Official Video)", "ChannelVEVO");
        assert!(c2.contains(&("Track".into(), "Alpha".into())));
        assert!(c2.contains(&("Alpha".into(), "Track".into())));
        let c3 = browser_candidates("Alpha – Track", "Uploader");
        assert!(c3.contains(&("Track".into(), "Alpha".into())));
        let c4 = browser_candidates("Alpha — Track", "Uploader");
        assert!(c4.contains(&("Track".into(), "Alpha".into())));
    }
    #[test]
    fn song_match_rejects_karaoke_and_tribute() {
        assert!(song_match("Track", "Alpha", "Track", "Alpha", "Album"));
        assert!(song_match("Track (Official Audio)", "Alpha", "Track", "Alpha", "Album"));
        assert!(!song_match("Track", "Alpha", "Track (Karaoke Version)", "Alpha", "Album"));
        assert!(!song_match("Track", "Alpha", "Track", "Alpha Tribute Band", "Album"));
    }
}

fn art_rank(title: &str, artist: &str, album: &str, song: &str, by: &str, record: &str) -> Option<u8> {
    let (low_song, low_by) = (song.to_lowercase(), by.to_lowercase());
    let (low_title, low_artist) = (title.to_lowercase(), artist.to_lowercase());
    if (!low_title.contains("karaoke") && low_song.contains("karaoke"))
        || (!low_artist.contains("karaoke") && low_by.contains("karaoke"))
        || (!low_artist.contains("tribute") && low_by.contains("tribute"))
    {
        return None;
    }
    let (pt, ps) = (plain(title), plain(song));
    let (st, ss) = (plain(&short(title)), plain(&short(song)));
    let exact_title = pt == ps;
    let same_title = exact_title || (!st.is_empty() && st == ss);
    if !same_title || plain(by).is_empty() { return None }
    let (pa, pb) = (plain(artist), plain(by));
    let (fa, fb) = (plain(crate::scene::primary_artist(artist)), plain(crate::scene::primary_artist(by)));
    let exact_artist = pa == pb;
    let same_artist = exact_artist || (!fa.is_empty() && fa == fb && ((pa == fa) != (pb == fb)));
    if !same_artist { return None }
    let exact_album = !album.is_empty() && plain(album) == plain(record);
    if !album.is_empty() && !exact_album && plain(&short(album)) != plain(&short(record)) { return None }
    Some(if exact_album { 3 } else if exact_title && exact_artist { 2 } else { 1 })
}

#[test]
fn artwork_match() {
    assert_eq!(art_rank("A","B","C","a","b","C"),Some(3));
    assert_eq!(art_rank("A","B","C","A","B","Other"),None);
    assert_eq!(art_rank("A","B","C","A (Live)","B","C"),None);
    assert!(art_rank("One Dance","Drake, Wizkid, Kyla","","One Dance (feat. Wizkid & Kyla)","Drake","Views").is_some());
    assert!(art_rank("One Dance","Drake, Wizkid, Kyla","","One Dance (Karaoke Version)","Karaoke","Views").is_none());
}

fn song_match(title: &str, artist: &str, song: &str, by: &str, record: &str) -> bool {
    if art_rank(title, artist, "", song, by, record).is_some() { return true }
    let (st, ss) = (plain(&short(title)), plain(&short(song)));
    if st.is_empty() || st != ss { return false }
    let (low_song, low_by) = (song.to_lowercase(), by.to_lowercase());
    if low_song.contains("karaoke") || low_by.contains("karaoke") || low_by.contains("tribute") { return false }
    let (fa, fb) = (plain(crate::scene::primary_artist(artist)), plain(crate::scene::primary_artist(by)));
    !fa.is_empty() && fa == fb
}

/// Ordered `(title, artist)` cleanup hypotheses for messy browser/YouTube/SoundCloud sessions.
/// Tried against Deezer/iTunes reference catalogs so the first verified match wins.
fn browser_candidates(title: &str, artist: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::with_capacity(3);
    let mut push = |t: String, a: String| {
        let (t, a) = (t.trim().to_string(), a.trim().to_string());
        if !t.is_empty() && !a.is_empty() && !out.iter().any(|(ot, oa)| ot.eq_ignore_ascii_case(&t) && oa.eq_ignore_ascii_case(&a)) {
            out.push((t, a));
        }
    };
    let clean_t = short(title);
    let clean_a = crate::scene::primary_artist(artist).to_string();
    push(clean_t.clone(), clean_a.clone());
    // YouTube Music / web players often join collaborators with " & ", " x " or " / "
    // while Deezer/iTunes credit only the primary artist (e.g. "Gorillaz & Del..." -> "Gorillaz").
    for sep in [" & ", " x ", " X ", " / ", " · ", " • ", " and "] {
        if let Some((lead, _)) = clean_a.split_once(sep) {
            push(clean_t.clone(), lead.trim().to_string());
        }
    }
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = title.split_once(sep) {
            // Classic YouTube/SoundCloud upload format: "Artist - Song (Official Audio)".
            let (sl, sr) = (short(left), short(right));
            push(sr.clone(), crate::scene::primary_artist(&sl).to_string());
            push(sl, crate::scene::primary_artist(&sr).to_string());
            break;
        }
    }
    out
}

fn itunes_match_song(json: &str, title: &str, artist: &str) -> Result<Option<(String, String, String)>> {
    let items = JsonObject::Parse(&HSTRING::from(json))?.GetNamedArray(h!("results"))?;
    for i in 0..items.Size()?.min(8) {
        let Ok(item) = items.GetObjectAt(i) else { continue };
        let field = |k: &HSTRING| item.GetNamedString(k).map(|s| s.to_string_lossy()).unwrap_or_default();
        let (track, by, rec) = (field(h!("trackName")), field(h!("artistName")), field(h!("collectionName")));
        if song_match(title, artist, &track, &by, &rec) {
            return Ok(Some((track, by, rec)));
        }
    }
    Ok(None)
}

fn deezer_match_song(json: &str, title: &str, artist: &str) -> Result<Option<(String, String, String)>> {
    let items = JsonObject::Parse(&HSTRING::from(json))?.GetNamedArray(h!("data"))?;
    for i in 0..items.Size()?.min(8) {
        let Ok(item) = items.GetObjectAt(i) else { continue };
        let (Ok(a), Ok(b)) = (item.GetNamedObject(h!("artist")), item.GetNamedObject(h!("album"))) else { continue };
        let field = |o: &JsonObject, k: &HSTRING| o.GetNamedString(k).map(|s| s.to_string_lossy()).unwrap_or_default();
        let (track, by, rec) = (field(&item, h!("title")), field(&a, h!("name")), field(&b, h!("title")));
        if song_match(title, artist, &track, &by, &rec) {
            return Ok(Some((track, by, rec)));
        }
    }
    Ok(None)
}

#[cfg(test)]
fn itunes_has_song(json: &str, title: &str, artist: &str) -> Result<bool> {
    itunes_match_song(json, title, artist).map(|o| o.is_some())
}

#[cfg(test)]
fn deezer_has_song(json: &str, title: &str, artist: &str) -> Result<bool> {
    deezer_match_song(json, title, artist).map(|o| o.is_some())
}

fn neg_cache() -> &'static std::sync::Mutex<(u64, HashMap<String, Instant>)> {
    static NEG: std::sync::OnceLock<std::sync::Mutex<(u64, HashMap<String, Instant>)>> = std::sync::OnceLock::new();
    NEG.get_or_init(|| std::sync::Mutex::new((crate::cache::generation(), HashMap::new())))
}

/// Read-only cache lookup for confirmed browser songs so cached tracks never blink on switch.
pub fn is_known_song_cached(title: &str, artist: &str) -> Option<bool> {
    cached_browser_song(title, artist).map(|_| true).or_else(|| {
        let key = format!("{}\t{}", crate::scene::primary_artist(artist), short(title));
        let gen_now = crate::cache::generation();
        let mut guard = neg_cache().lock().ok()?;
        if guard.0 != gen_now {
            guard.0 = gen_now;
            guard.1.clear();
            return None;
        }
        guard.1.get(&key).filter(|t| t.elapsed() < Duration::from_secs(600)).map(|_| false)
    })
}

pub fn cached_browser_song(title: &str, artist: &str) -> Option<(String, String, String)> {
    let who = crate::scene::primary_artist(artist);
    if title.trim().is_empty() || who.trim().is_empty() { return None }
    let key = format!("{who}\t{}", short(title));
    let raw = crate::cache::get("songref", &key)?;
    let sep = if raw.contains('\x1f') { '\x1f' } else { '\t' };
    let mut parts = raw.split(sep);
    let ct = parts.next()?.trim();
    let ca = parts.next()?.trim();
    let cal = parts.next().unwrap_or("").trim();
    (!ct.is_empty() && !ca.is_empty()).then(|| (ct.to_string(), ca.to_string(), cal.to_string()))
}

/// Verify messy browser titles (YouTube Music / SoundCloud / Spotify Web / Deezer Web) against
/// Deezer and iTunes using ordered cleanup candidates. Returns the canonical `(title, artist, album)`
/// from the reference catalog when matched. Negatives are only cached in memory briefly.
/// Return `Ok(Some(...))` on match, `Ok(None)` on confirmed miss, `Err(())` on transient network failure.
pub fn resolve_browser_song_cancel(title: &str, artist: &str, cancel: &AtomicBool) -> std::result::Result<Option<(String, String, String)>, ()> {
    if cancel.load(Relaxed) || title.trim().is_empty() || artist.trim().is_empty() { return Err(()) }
    if let Some(hit) = cached_browser_song(title, artist) {
        return Ok(Some(hit));
    }
    let key = format!("{}\t{}", crate::scene::primary_artist(artist), short(title));
    let gen_now = crate::cache::generation();
    if let Ok(mut guard) = neg_cache().lock() {
        if guard.0 != gen_now {
            guard.0 = gen_now;
            guard.1.clear();
        } else if guard.1.get(&key).is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
            return Ok(None);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let country = user_country();
    let mut any_err = false;
    for (cand_t, cand_a) in browser_candidates(title, artist) {
        if cancel.load(Relaxed) || Instant::now() >= deadline { any_err = true; break; }
        let rem = deadline.saturating_duration_since(Instant::now()).min(Duration::from_secs(5));
        let Ok(term) = Uri::EscapeComponent(&HSTRING::from(format!("{cand_t} {}", search_artist(&cand_a)))).map(|s| s.to_string_lossy()) else {
            continue;
        };
        let mut urls = vec![
            (false, format!("https://api.deezer.com/search?limit=8&q={term}")),
            (true, format!("https://itunes.apple.com/search?country={country}&entity=song&limit=8&term={term}")),
        ];
        if country != "US" {
            urls.push((true, format!("https://itunes.apple.com/search?country=US&entity=song&limit=8&term={term}")));
        }
        let results: Vec<Option<Option<(String, String, String)>>> = std::thread::scope(|s| {
            let handles: Vec<_> = urls.into_iter().map(|(is_itunes, url)| {
                let (ct, ca) = (cand_t.clone(), cand_a.clone());
                s.spawn(move || -> Option<Option<(String, String, String)>> {
                    if cancel.load(Relaxed) { return None }
                    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                    let body = http_get_text(&url, rem).ok()?;
                    if is_itunes { itunes_match_song(&body, &ct, &ca).ok() } else { deezer_match_song(&body, &ct, &ca).ok() }
                })
            }).collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        if results.iter().any(|r| r.is_none()) { any_err = true; }
        if let Some(canon) = results.into_iter().flatten().flatten().next() {
            if !cancel.load(Relaxed) {
                let clean = |s: &str| s.replace('\x1f', " ");
                crate::cache::set_if_gen("songref", &key, &format!("{}\x1f{}\x1f{}", clean(&canon.0), clean(&canon.1), clean(&canon.2)), gen_now);
            }
            return Ok(Some(canon));
        }
    }
    if any_err { return Err(()) }
    if !cancel.load(Relaxed) && let Ok(mut guard) = neg_cache().lock() {
        if guard.0 != gen_now { guard.0 = gen_now; guard.1.clear(); }
        if guard.1.len() >= 256 { guard.1.retain(|_, t| t.elapsed() < Duration::from_secs(600)); }
        if guard.1.len() >= 256 { guard.1.clear(); }
        guard.1.insert(key, Instant::now());
    }
    Ok(None)
}

#[test]
fn browser_cleanup_candidates() {
    let c = browser_candidates("God's Plan (Official Audio)", "Drake - Topic");
    assert_eq!(c[0], ("God's Plan".into(), "Drake".into()));
    let c2 = browser_candidates("PNL - Au DD (Clip Officiel)", "PNL");
    assert!(c2.iter().any(|(t, a)| t == "Au DD" && a == "PNL"));
    let c3 = browser_candidates("Clint Eastwood", "Gorillaz & Del The Funky Homosapien");
    assert_eq!(c3[0], ("Clint Eastwood".into(), "Gorillaz & Del The Funky Homosapien".into()));
    assert!(c3.iter().any(|(t, a)| t == "Clint Eastwood" && a == "Gorillaz"));
    assert_eq!(short("Song [Official Lyric Video]"), "Song");
    assert_eq!(short("Song (prod. Metro)"), "Song");
    assert_eq!(short("Song (Visualizer)"), "Song");
}

#[test]
fn known_song_parsers() {
    let dz = r#"{"data":[{"title":"La Rue","artist":{"name":"Fresh laDouille"},"album":{"title":"La Rue"}}]}"#;
    assert!(deezer_has_song(dz, "La Rue", "Fresh laDouille").unwrap());
    assert!(!deezer_has_song(dz, "Other", "Fresh laDouille").unwrap());
    assert!(!deezer_has_song(r#"{"data":[]}"#, "JE JUGE VOS NOUVELLES RÉSOLUTIONS 2027", "You Live").unwrap());
    let it = r#"{"results":[{"trackName":"All Caps","artistName":"Madvillain, Madlib & MF DOOM","collectionName":"Madvillainy"}]}"#;
    assert!(itunes_has_song(it, "All Caps", "Madvillain, Madlib, MF DOOM").unwrap());
    assert!(!itunes_has_song(it, "JE JUGE VOS NOUVELLES RÉSOLUTIONS 2027", "You Live").unwrap());
    assert!(song_match("One Dance", "Drake, Wizkid, Kyla", "One Dance", "Drake, Wizkid", "Views"));
    assert!(!song_match("One Dance", "Drake, Wizkid, Kyla", "One Dance (Karaoke)", "Drake", "Karaoke"));
}

fn file_url(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(raw.len() + 16);
    out.push_str("file:///");
    for (i, b) in raw.bytes().enumerate() {
        let keep = b.is_ascii_alphanumeric()
            || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~')
            || (b == b':' && i == 1);
        if keep {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

/// Check `<exe_dir>/covers/` for a user-supplied custom looping video cover (`.mp4` or `.m4v`)
/// matching `artist - title` or `artist - album`, 100% local and cookie-free.
pub fn local_motion(title: &str, artist: &str, album: &str) -> Option<String> {
    let dir = crate::settings::dir().join("covers");
    let entries = std::fs::read_dir(dir).ok()?;
    let p_artist = plain(crate::scene::primary_artist(artist));
    let p_title = plain(&short(title));
    let p_album = plain(&short(album));
    let want_track = if !p_artist.is_empty() && !p_title.is_empty() { format!("{p_artist} {p_title}") } else { String::new() };
    let want_album = if !p_artist.is_empty() && !p_album.is_empty() { format!("{p_artist} {p_album}") } else { String::new() };
    let mut album_match_path = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() { continue }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "mp4" | "m4v") { continue }
        let stem = plain(path.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
        if !want_track.is_empty() && stem == want_track {
            return Some(file_url(&path));
        }
        if album_match_path.is_none() && !want_album.is_empty() && stem == want_album {
            album_match_path = Some(file_url(&path));
        }
    }
    album_match_path
}

fn theaudiodb_cover(title: &str, artist: &str, album: &str) -> Option<(u8, String)> {
    let who = search_artist(artist);
    let (esc_a, esc_t) = (
        Uri::EscapeComponent(&HSTRING::from(who)).ok()?.to_string_lossy(),
        Uri::EscapeComponent(&HSTRING::from(short(title))).ok()?.to_string_lossy(),
    );
    let url = format!("https://www.theaudiodb.com/api/v1/json/123/searchtrack.php?s={esc_a}&t={esc_t}");
    let body = http_get_text(&url, Duration::from_secs(5)).ok()?;
    let tracks = JsonObject::Parse(&HSTRING::from(body)).ok()?.GetNamedArray(h!("track")).ok()?;
    for i in 0..tracks.Size().ok()?.min(5) {
        let Ok(item) = tracks.GetObjectAt(i) else { continue };
        let field = |k: &HSTRING| item.GetNamedString(k).map(|v| v.to_string_lossy()).unwrap_or_default();
        let Some(rank) = art_rank(title, artist, album, &field(h!("strTrack")), &field(h!("strArtist")), &field(h!("strAlbum"))) else { continue };
        let thumb = field(h!("strTrackThumb"));
        let host = thumb.strip_prefix("https://").and_then(|u| u.split('/').next()).unwrap_or("");
        if host.ends_with(".theaudiodb.com") && !thumb.is_empty() {
            return Some((rank, thumb));
        }
    }
    None
}

fn netease_cover(title: &str, artist: &str, album: &str) -> Option<(u8, String)> {
    let who = search_artist(artist);
    let term = Uri::EscapeComponent(&HSTRING::from(format!("{} {who}", short(title)))).ok()?.to_string_lossy();
    let url = format!("https://music.163.com/api/search/get?s={term}&type=1&limit=8");
    let body = http_get_text(&url, Duration::from_secs(5)).ok()?;
    let songs = JsonObject::Parse(&HSTRING::from(body)).ok()?.GetNamedObject(h!("result")).ok()?.GetNamedArray(h!("songs")).ok()?;
    for i in 0..songs.Size().ok()?.min(8) {
        let Ok(song) = songs.GetObjectAt(i) else { continue };
        let song_name = song.GetNamedString(h!("name")).map(|s| s.to_string_lossy()).unwrap_or_default();
        let by = song.GetNamedArray(h!("artists")).ok()
            .map(|arr| (0..arr.Size().unwrap_or(0)).filter_map(|j| arr.GetObjectAt(j).ok()?.GetNamedString(h!("name")).ok().map(|s| s.to_string_lossy())).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let record = song.GetNamedObject(h!("album")).ok().and_then(|a| a.GetNamedString(h!("name")).ok().map(|s| s.to_string_lossy())).unwrap_or_default();
        let Some(rank) = art_rank(title, artist, album, &song_name, &by, &record) else { continue };
        let id = song.GetNamedNumber(h!("id")).unwrap_or(0.0) as u64;
        if id == 0 { continue }
        let detail_url = format!("https://music.163.com/api/song/detail?id={id}&ids=%5B{id}%5D");
        let Ok(d_body) = http_get_text(&detail_url, Duration::from_secs(5)) else { continue };
        let pic = JsonObject::Parse(&HSTRING::from(d_body)).ok()?.GetNamedArray(h!("songs")).ok()?.GetObjectAt(0).ok()?
            .GetNamedObject(h!("album")).ok()?.GetNamedString(h!("picUrl")).ok()?.to_string_lossy();
        let pic = pic.strip_prefix("http://").map_or(pic.clone(), |rest| format!("https://{rest}"));
        let host = pic.strip_prefix("https://").and_then(|u| u.split('/').next()).unwrap_or("");
        if host.ends_with(".music.126.net") {
            return Some((rank, pic));
        }
    }
    None
}

pub fn cached_motion(title: &str, artist: &str, album: &str) -> Option<String> {
    let who = crate::scene::primary_artist(artist);
    if !album.trim().is_empty()
        && let Some(u) = crate::cache::get("motion", &format!("album\t{who}\t{album}"))
        && !u.is_empty()
    {
        return Some(u);
    }
    crate::cache::get("motion", &format!("track\t{who}\t{title}")).filter(|u| !u.is_empty())
}

fn remember_motion(title: &str, artist: &str, album: &str, url: &str, expected_gen: u64) {
    if url.is_empty() { return }
    let who = crate::scene::primary_artist(artist);
    if !album.trim().is_empty() {
        crate::cache::set_if_gen("motion", &format!("album\t{who}\t{album}"), url, expected_gen);
    }
    if !title.trim().is_empty() {
        crate::cache::set_if_gen("motion", &format!("track\t{who}\t{title}"), url, expected_gen);
    }
}

pub fn artwork(title: &str, artist: &str, album: &str, native: bool, motion: std::sync::mpsc::Sender<MotionEvent>, cancel: Arc<AtomicBool>) -> Result<crate::cover::Pic> {
    use windows::Data::Json::JsonArray;
    let gen_now = crate::cache::generation();
    let deadline = Instant::now() + Duration::from_secs(10);
    let country = user_country();
    let term = Uri::EscapeComponent(&HSTRING::from(format!("{} {}", short(title), search_artist(artist))))?.to_string_lossy();
    let mut queries = vec![(true, format!("https://itunes.apple.com/search?country={country}&entity=song&limit=20&term={term}"))];
    if country != "US" {
        queries.push((true, format!("https://itunes.apple.com/search?country=US&entity=song&limit=20&term={term}")));
    }
    if !native {
        queries.push((false, format!("https://api.deezer.com/search?limit=20&q={term}")));
    }
    let mut album_candidates: Vec<(bool, u8, u64)> = vec![];
    let mut all_choices: Vec<(u8, String)> = vec![];
    for (apple, query) in queries {
        if cancel.load(Relaxed) || Instant::now() >= deadline { break }
        let rem = deadline.saturating_duration_since(Instant::now()).min(Duration::from_secs(5));
        let Ok(body) = http_get_text(&query, rem) else { continue };
        let Ok(json) = JsonObject::Parse(&HSTRING::from(body)) else { continue };
        let Ok(items): Result<JsonArray> = json.GetNamedArray(if apple { h!("results") } else { h!("data") }) else { continue };
        for i in 0..items.Size()?.min(20) {
            let Ok(item) = items.GetObjectAt(i) else { continue };
            let field = |obj: &JsonObject, key: &HSTRING| obj.GetNamedString(key).map(|v| v.to_string_lossy()).unwrap_or_default();
            let (song,by,record,url) = if apple {
                (field(&item,h!("trackName")),field(&item,h!("artistName")),field(&item,h!("collectionName")),field(&item,h!("artworkUrl100")).replace("100x100bb","1000x1000bb"))
            } else {
                let (Ok(a),Ok(b)) = (item.GetNamedObject(h!("artist")),item.GetNamedObject(h!("album"))) else { continue };
                (field(&item,h!("title")),field(&a,h!("name")),field(&b,h!("title")),field(&b,h!("cover_xl")))
            };
            let Some(rank) = art_rank(title,artist,album,&song,&by,&record) else { continue };
            let collection_artist = if apple { field(&item, h!("collectionArtistName")) } else { String::new() };
            let is_compilation = collection_artist.eq_ignore_ascii_case("various artists")
                || record.to_lowercase().contains("greatest hits")
                || record.to_lowercase().contains("compilation");
            if is_compilation && album.is_empty() { continue }
            if apple && let Ok(n) = item.GetNamedNumber(h!("collectionId")) {
                let id = n as u64;
                if id != 0 && !album_candidates.iter().any(|c| c.2 == id) {
                    let is_album = !record.to_lowercase().ends_with(" - single");
                    album_candidates.push((is_album, rank, id));
                }
            }
            if !native {
                let host = url.strip_prefix("https://").and_then(|u| u.split('/').next()).unwrap_or("");
                if host.ends_with(if apple { ".mzstatic.com" } else { ".dzcdn.net" }) { all_choices.push((rank,url)) }
            }
        }
    }
    // Kick off album motion artwork lookup regardless of which static cover provider wins.
    if !album_candidates.is_empty() && !cancel.load(Relaxed) {
        album_candidates.sort_by_key(|c| std::cmp::Reverse((c.0, c.1)));
        let ids: Vec<u64> = album_candidates.into_iter().take(4).map(|c| c.2).collect();
        let (t, a, al) = (title.to_string(), artist.to_string(), album.to_string());
        let tx = motion.clone();
        let cflag = cancel.clone();
        let _ = std::thread::Builder::new().spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            for id in ids {
                if cflag.load(Relaxed) { break }
                if let Ok(url) = public_motion(id) && !url.is_empty() && !cflag.load(Relaxed) {
                    remember_motion(&t, &a, &al, &url, gen_now);
                    let _ = tx.send(MotionEvent::Url(url));
                    break;
                }
            }
        });
    }
    if !native && !cancel.load(Relaxed) && Instant::now() < deadline {
        // Better-first: add TheAudioDB and NetEase HD covers when native artwork is missing.
        if all_choices.iter().all(|(r, _)| *r < 3) {
            if Instant::now() < deadline && let Some(c) = theaudiodb_cover(title, artist, album) { all_choices.push(c); }
            if !cancel.load(Relaxed) && Instant::now() < deadline && let Some(c) = netease_cover(title, artist, album) { all_choices.push(c); }
        }
        all_choices.sort_by_key(|v| std::cmp::Reverse(v.0));
        all_choices.dedup();
        for (_, url) in all_choices.into_iter().take(4) {
            if cancel.load(Relaxed) || Instant::now() >= deadline { break }
            let rem = deadline.saturating_duration_since(Instant::now()).min(Duration::from_secs(5));
            let Ok(bytes) = http_get_bytes(&url, rem, 8_000_000) else { continue };
            if let Ok(pic) = crate::cover::Pic::decode(&bytes, 1000) {
                return Ok(pic);
            }
        }
    }
    Err(Error::from_hresult(HRESULT(0x80004005u32 as i32)))
}

// Only explicit album video metadata from the public page. Never use a song preview.
// Query the album separately. Radio edits, localized titles and featured artists
// regularly prevent a song search from identifying the release even when album data is exact.
fn album_match(artist: &str, album: &str, by: &str, record: &str) -> bool {
    let (a,b) = (plain(artist),plain(by));
    let (first_a,first_b) = (plain(crate::scene::primary_artist(artist)),plain(crate::scene::primary_artist(by)));
    let same_artist = a == b || first_a == first_b && ((a == first_a) != (b == first_b));
    !a.is_empty() && !b.is_empty() && !plain(album).is_empty() &&
    same_artist && plain(album)==plain(record)
}

#[test]
fn album_not_track() {
    assert!(album_match("Artiste","Été","ARTISTE","Ete"));
    assert!(!album_match("Artiste","Record","Artiste","Record (Live)"));
    assert!(!album_match("Artiste","Record","Autre","Record"));
    assert!(album_match("Artiste, Invitée","Record","Artiste","Record"));
    assert!(!album_match("Artiste, Invitée","Record","Artiste, Autre","Record"));
    assert!(!album_match("Artiste, Invitée","Record","Artiste","Different"));
    assert!(!album_match("Artiste","","Artiste",""));
}

pub fn apple_album_motion(artist: &str, album: &str, tx: Sender<MotionEvent>, cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Relaxed) || album.trim().is_empty() || artist.trim().is_empty() { return Ok(()) }
    let gen_now = crate::cache::generation();
    let deadline = Instant::now() + Duration::from_secs(10);
    let country = user_country();
    let regions: Vec<&str> = if country == "US" { vec!["US"] } else { vec![country.as_str(), "US"] };
    let term = Uri::EscapeComponent(&HSTRING::from(format!("{album} {}", search_artist(artist))))?.to_string_lossy();
    let mut ids = Vec::new();
    let mut found_motion = false;
    let mut unavailable = false;
    for region in regions {
        if cancel.load(Relaxed) || Instant::now() >= deadline { break }
        let rem = deadline.saturating_duration_since(Instant::now()).min(Duration::from_secs(5));
        let page = format!("https://itunes.apple.com/search?country={region}&entity=album&limit=20&term={term}");
        let Ok(body) = http_get_text(&page, rem) else { unavailable = true; continue };
        let Ok(matches) = JsonObject::Parse(&HSTRING::from(body)).and_then(|o| o.GetNamedArray(h!("results"))) else { unavailable = true; continue };
        for index in 0..matches.Size()?.min(20) {
            if cancel.load(Relaxed) || Instant::now() >= deadline { break }
            let Ok(item) = matches.GetObjectAt(index) else { continue };
            let get = |key:&HSTRING| item.GetNamedString(key).map(|s|s.to_string_lossy()).unwrap_or_default();
            if !album_match(artist,album,&get(h!("artistName")),&get(h!("collectionName"))) { continue }
            let Ok(n) = item.GetNamedNumber(h!("collectionId")) else { continue };
            let id = n as u64;
            if id==0 || ids.contains(&id) { continue }
            ids.push(id);
            match public_motion(id) {
                Ok(url) if !url.is_empty() => {
                    found_motion = true;
                    if !cancel.load(Relaxed) {
                        remember_motion("", artist, album, &url, gen_now);
                        if tx.send(MotionEvent::Url(url)).is_err() { return Ok(()) }
                    }
                }
                Err(_) => unavailable = true,
                _ => {}
            }
            if ids.len()>=4 { break }
        }
        if ids.len()>=4 { break }
    }
    if unavailable && !found_motion { Err(Error::from_hresult(HRESULT(0x80004005u32 as i32))) } else { Ok(()) }
}

#[cfg(test)]
#[test]
#[ignore = "network: verify public motion metadata by album rather than song"]
fn apple_album_live_lookup() -> Result<()> {
    unsafe { let _ = CoInitializeEx(None,COINIT_MULTITHREADED); }
    let (tx,rx) = channel();
    apple_album_motion("Taylor Swift","1989 (Taylor's Version)",tx,&AtomicBool::new(false))?;
    let MotionEvent::Url(url) = rx.try_recv().expect("expected an editorial asset for test album") else { panic!("source unavailable") };
    assert!(url.starts_with("https://") && (url.contains(".m3u8") || url.contains(".mp4")));
    Ok(())
}

fn public_motion(id: u64) -> Result<String> {
    let local = user_country().to_lowercase();
    let regions: Vec<&str> = if local == "us" { vec!["us"] } else { vec![local.as_str(), "us"] };
    let mut any_ok = false;
    for region in regions {
        let page = format!("https://music.apple.com/{region}/album/{id}");
        let Ok(html) = http_get_text(&page, Duration::from_secs(6)) else { continue };
        any_ok = true;
        if let Some(url) = motion_url(&html) && !url.is_empty() {
            // Resolve best HLS variant here on the worker thread, never on the backdrop UI thread.
            return Ok(best_hls(&url).unwrap_or(url));
        }
    }
    if any_ok { Ok(String::new()) } else { Err(Error::from_hresult(HRESULT(0x80004005u32 as i32))) }
}

fn motion_url(html: &str) -> Option<String> {
    for key in [
        r#""videoArtwork""#,
        r#""tallVideoArtwork""#,
        r#""motionDetailSquare""#,
        r#""motionSquareVideo1x1""#,
        r#""motionDetailTall""#,
        r#""motionTallVideo3x4""#,
    ] {
        for (offset,rest) in html.match_indices(key).take(16) {
            let at = offset+rest.len();
            let Some(block) = html[at..].trim_start().strip_prefix(':') else { continue };
            if let Some(url) = motion_block(block.trim_start()) { return Some(url) }
        }
    }
    None
}

fn motion_block(block: &str) -> Option<String> {
    if !block.starts_with('{') { return None }
    let mut depth = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (i,c) in block.char_indices() {
        if escaped { escaped=false; continue }
        if quoted && c == '\\' { escaped=true; continue }
        if c == '"' { quoted = !quoted; continue }
        if quoted { continue }
        if c == '{' { depth+=1 }
        if c == '}' {
            depth-=1;
            if depth==0 {
                let body = block[..i].replace(r"\/","/").replace(r"\u0026","&").replace("&amp;","&");
                return body.split('"').find(|url| {
                    let Some((host,_)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else { return false };
                    let path = url.split('?').next().unwrap_or("");
                    (host.ends_with(".mzstatic.com") || host.ends_with(".itunes.apple.com")) &&
                    (path.ends_with(".m3u8") || path.ends_with(".mp4"))
                }).map(str::to_owned)
            }
        }
    }
    None
}

#[test]
fn apple_motion_variants() {
    assert_eq!(motion_url(r#"{"videoArtwork": null,"tallVideoArtwork" : {"url":"https://v.mzstatic.com/t.mp4"}}"#).as_deref(),Some("https://v.mzstatic.com/t.mp4"));
    assert_eq!(motion_url(r#"{"tallVideoArtwork":{"url":"https://v.mzstatic.com/t.mp4"},"videoArtwork":{"url":"https://v.mzstatic.com/s.mp4?a=b\u0026c=d"}}"#).as_deref(),Some("https://v.mzstatic.com/s.mp4?a=b&c=d"));
    assert_eq!(motion_url(r#"{"videoArtwork":null,"preview":"https://v.mzstatic.com/other.mp4"}"#),None);
}

#[test]
fn motion_is_not_preview() {
    assert!(motion_url(r#"{"videoArtwork":null,"preview":"https://x.mzstatic.com/a.mp4"}"#).is_none());
    assert!(motion_url(r#"{"videoArtwork":{"url":"https://x.mzstatic.com/a.m3u8"}}"#).is_some());
    assert!(motion_url(r#"{"motionDetailSquare":{"video":"https://x.mzstatic.com/sq.m3u8"}}"#).as_deref() == Some("https://x.mzstatic.com/sq.m3u8"));
    assert!(motion_url(r#"{"videoArtwork":{"url":"https://x.invalid/a.mp4"}}"#).is_none());
}

#[cfg(test)]
#[test]
#[ignore = "online: public album motion artwork, requires Direct3D and Media Foundation"]
fn live_editorial_video() -> Result<()> {
    unsafe { let _ = CoInitializeEx(None,COINIT_MULTITHREADED); }
    let id = std::env::var("VIEWBAR_MOTION_TEST_ID").unwrap_or_else(|_| "1708308989".into()).parse::<u64>().unwrap();
    let url = public_motion(id)?;
    assert!(!url.is_empty(),"album {id}: no editorial video in page");
    let gpu = Gpu::new(640,360)?;
    let mut clip = Clip::default();
    clip.show(&gpu,Some(url));
    let before = Instant::now();
    let mut times = Vec::new();
    while before.elapsed() < Duration::from_secs(12) {
        clip.step(&gpu,0.03,true);
        let Some(p) = &clip.player else { break };
        if p.last>=0 && times.last()!=Some(&p.last) { times.push(p.last); }
        if times.len() >= 5 { break }
        std::thread::sleep(Duration::from_millis(30));
    }
    let shape = clip.image().map(|(t,_)| (t.w,t.h));
    println!("album={id} native={shape:?} frame_ticks={} elapsed_ms={}",times.len(),before.elapsed().as_millis());
    assert!(times.len()>=5 && shape.is_some());
    clip.show(&gpu,None);
    assert!(clip.image().is_none());
    Ok(())
}

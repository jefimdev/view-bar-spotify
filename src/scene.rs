//! O desenho do fundo 3D: paisagem ou efeito, nome da musica com anel e esferas, painel inclinado, capa em bloco e relogio.
//! Cada parte e pintada uma vez e so de novo quando muda; por quadro, a placa de video apenas move as imagens prontas.
use crate::{cover::{self, Pic}, design::*, gfx::*, gpu::*, media::{self, Do, Repeat, Snap}, t, tf, theme::Rgb, title, widget::Hit};
use std::{f64::consts::PI, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}, mpsc::*}, time::{Duration, Instant}};
use windows::{Win32::{Globalization::*, Graphics::{Direct2D::ID2D1PathGeometry, Direct3D11::ID3D11ShaderResourceView}, System::{Registry::*, SystemInformation::GetLocalTime}}, core::*};
use windows_numerics::Matrix3x2;

const PW: f64 = 884.0; // painel, distancia da camera e barra de tarefas, em unidades do desenho
const PH: f64 = 446.0;
const NEAR: f64 = 1500.0;
const BAR: f64 = 48.0;
const HERO: (f64, f64) = (1560.0, 468.0);
const PAD: f64 = 6.0; // folga em volta de cada peca: a borda sai lisa
const X: f64 = 388.0;
const SOFT: f64 = 200.0 / 255.0;
const FAINT: f64 = 26.0 / 255.0;
const LINE: f64 = 56.0 / 255.0;
const BLACK: Rgb = Rgb(0, 0, 0);
const PURPLE: Rgb = Rgb(0xA9, 0x28, 0xFF);
const LOOKS: [(TitleFx, Fx); 3] = [(TitleFx::Neon, Fx::Neon), (TitleFx::Flame, Fx::Flame), (TitleFx::Chrome, Fx::Chrome)];
const ORBS: [[f64; 6]; 4] = [[150.0, 84.0, 40.0, 0.8, 13.0, 26.0], [1492.0, 424.0, 54.0, 0.62, 17.0, 38.0], [1424.0, 66.0, 20.0, 1.05, 10.0, 18.0], [74.0, 410.0, 24.0, 0.9, 11.0, 20.0]];
// botoes: lugar no painel e tamanho
const BUTTONS: [(Hit, f64, f64); 5] = [(Hit::Shuffle, 4.0, 62.0), (Hit::Prev, 91.0, 62.0), (Hit::Play, 178.0, 84.0), (Hit::Next, 287.0, 62.0), (Hit::Repeat, 374.0, 62.0)];

type P3 = [f64; 3];
fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb { let m = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t) as u8; Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2)) }
fn f4(c: Rgb) -> [f32; 4] { [c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0, 1.0] }
fn rot_x(p: P3, a: f64) -> P3 { let (s, c) = a.to_radians().sin_cos(); [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c] }
fn rot_y(p: P3, a: f64) -> P3 { let (s, c) = a.to_radians().sin_cos(); [p[0] * c + p[2] * s, p[1], p[2] * c - p[0] * s] }

/// Mais viva: a media da capa costuma sair apagada para uma tela inteira.
fn vivid(c: Rgb) -> Rgb {
    let g = (c.0 as f64 + c.1 as f64 + c.2 as f64) / 3.0;
    let v = |v: u8| (g + (v as f64 - g) * 1.45).clamp(0.0, 255.0) as u8;
    Rgb(v(c.0), v(c.1), v(c.2))
}

/// Cor de contraste: a mesma vivacidade, do outro lado do circulo de cores.
fn opposite(c: Rgb) -> Rgb {
    let (r, g, b) = (c.0 as f64, c.1 as f64, c.2 as f64);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if d < 14.0 { return mix(c, WHITE, 0.32) }
    let h = if d == 0.0 { 0.0 } else if max == r { ((g - b) / d + 6.0) % 6.0 } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    let h = (h + 0.55) % 6.0;
    let f = |n: f64| { let k = (n + h) % 6.0; (255.0 * (1.0 - 0.72 * k.min(4.0 - k).clamp(0.0, 1.0))) as u8 };
    mix(c, Rgb(f(5.0), f(3.0), f(1.0)), 0.55)
}

#[derive(Clone, Copy, Default)]
struct Colors { a: Rgb, m: Rgb, d: Rgb, edge: Rgb, hill: Rgb, warm: Rgb }
impl Colors {
    /// A partir de uma so: viva, media e escura.
    fn of(a: Rgb) -> Colors { Self::of_with(a, None) }
    fn of_with(a: Rgb, secondary: Option<Rgb>) -> Colors {
        let (m, d) = (mix(a, Rgb(10, 10, 10), 0.58), mix(a, Rgb(6, 6, 6), 0.91));
        Colors { a, m, d, edge: mix(a, WHITE, 0.35), hill: mix(d, m, 0.45), warm: secondary.unwrap_or_else(|| opposite(a)) }
    }
}

struct Shapes { planet_hills: [ID2D1PathGeometry; 2], icons: [ID2D1PathGeometry; 7] }

/// Imagens prontas do painel.
struct Panel { shadow: Sprite, back: Sprite, glass: Sprite, text: Sprite, wave: Sprite, seek: Sprite, bar: Sprite, cube: Target }

/// O que mudou e precisa ser pintado de novo.
#[derive(Default)]
struct Dirty { colors: bool, text: bool, seek: bool, bar: bool, wave: bool, clock: bool, any: bool }

/// O que cobre o fundo: nada, uma previa desenhada na cena ou o video do Spotify atras dela.
pub enum Cover<'a> { None, Clip(&'a Tex, f64), Behind, Wallpaper }

type Rows = Vec<(i64,String)>;

fn verse_score(rows: &Rows, seconds: f64, delta: f64, backing: &[bool]) -> Option<f64> {
    if rows.len()<2 || rows.len()>4000 || rows.windows(2).any(|p| p[0].0 > p[1].0)
        || rows.windows(17).any(|p| p[0].0==p[16].0) || !delta.is_finite() || delta > 4.0 { return None }
    let duration = if seconds>0.0 { (seconds*1e7) as i64 } else { i64::MAX };
    if rows.last()?.0 > duration.saturating_add(10_000_000) { return None }
    let mut voiced = 0usize;
    let mut exact = 0usize;
    for (i,(start,s)) in rows.iter().enumerate() {
        if s.trim().is_empty() { continue }
        voiced+=1;
        let parts = timed_words(s);
        let next = rows.get(voice_group_end(rows,i)).map_or(duration,|v| v.0);
        let end = if backing.get(i).copied().unwrap_or(false) { duration } else { next };
        if parts.iter().filter(|v| !v.1.trim().is_empty()).count() >= 2 &&
            parts[0].0 >= *start && parts[0].0 <= next && parts.last()?.0 <= end { exact+=1 }
    }
    if voiced == 0 { return None }
    let ratio = exact as f64 / voiced as f64;
    let word_tier = if exact >= 4 || exact * 2 >= voiced { 1000.0 } else { 300.0 * ratio };
    Some(word_tier + 400.0 * ratio + voiced.min(60) as f64 - delta * 20.0)
}

#[test]
fn choose_synced_voices() {
    let v = lyric_lines("[00:01]<00:01>A<00:02>B<00:03>\n[00:01]C\n[00:04]D");
    let plain = lyric_lines("[00:01]A\n[00:02]B\n[00:03]C");
    assert!(verse_score(&v,5.0,0.0,&[])>verse_score(&plain,5.0,0.0,&[]));
    assert!(verse_score(&v,5.0,5.0,&[]).is_none());
    assert!(verse_score(&v,1.0,0.0,&[]).is_none());
}

fn remote_ttml(template: &str, title: &str, artist: &str, album: &str, seconds: f64) -> Result<crate::ttml::Vocals> {
    use windows::Foundation::Uri;
    if !template.starts_with("https://") || !template.contains("{title}") || !template.contains("{artist}") { return Ok(Default::default()) }
    let encode = |v:&str| Uri::EscapeComponent(&HSTRING::from(v)).map(|v|v.to_string_lossy());
    let url = template.replace("{title}",&encode(title)?).replace("{artist}",&encode(artist)?)
        .replace("{album}",&encode(album)?).replace("{duration}",&seconds.round().to_string());
    let uri = Uri::CreateUri(&HSTRING::from(url.as_str()))?;
    if !uri.UserName()?.is_empty() || !uri.Password()?.is_empty() { return Ok(Default::default()) }
    let data = crate::clip::http_get_text(&url, Duration::from_secs(6))?;
    crate::ttml::voices(&data)
}

#[derive(Clone,Debug)]
struct VerseCandidate {
    vocals: crate::ttml::Vocals,
    duration: f64,
    album_fit: i8,
    raw_cache: Option<(&'static str, String, String)>,
}

impl From<Rows> for VerseCandidate {
    fn from(rows: Rows) -> Self { Self { vocals:rows.into(), duration:0.0, album_fit:0, raw_cache: None } }
}

impl VerseCandidate {
    fn rank(&self, seconds: f64) -> Option<f64> {
        let delta = if self.duration>0.0 && seconds>0.0 { (self.duration-seconds).abs() } else { 0.0 };
        let rank = verse_score(&self.vocals.rows,seconds,delta,&self.vocals.backing)?;
        // Unverified title+duration fallbacks (`album_fit <= -2`) must never outrank a verified artist match.
        let identity_bonus = if self.album_fit <= -2 { -10_000.0 } else { 15.0 * self.album_fit as f64 };
        Some(rank + identity_bonus)
    }
}

fn choose_verse(candidates: &[VerseCandidate], duration: f64) -> Option<(usize, f64)> {
    let mut best = None;
    for (i,candidate) in candidates.iter().enumerate() {
        let Some(rank) = candidate.rank(duration) else { continue };
        if best.is_none_or(|(_,s)| rank>s) { best=Some((i,rank)) }
    }
    best
}

#[test]
fn choose_recording_after_metadata_arrives() {
    let mut long: VerseCandidate = lyric_lines("[00:01]X\n[00:04]Y").into();
    long.duration=105.0;
    let mut other = long.clone();
    other.duration=100.0;
    let mut exact=other.clone();
    exact.album_fit=1;
    let candidates=[long,other,exact];
    assert_eq!(choose_verse(&candidates,100.0).unwrap().0,2);
    assert_eq!(choose_verse(&candidates,105.0).unwrap().0,0);
    assert_eq!(choose_verse(&candidates,115.0),None);
    assert_eq!(choose_verse(&candidates,0.0).unwrap().0,2);
    // Verified artist match (even 2 lines) must strictly beat an unverified fallback (`album_fit = -2`).
    let verified = VerseCandidate { vocals: lyric_lines("[00:01]A\n[00:04]B").into(), duration: 100.0, album_fit: 1, raw_cache: None };
    let mut many_lines = String::new();
    for i in 0..60 { many_lines.push_str(&format!("[00:{:02}]L{i}\n", i % 60)); }
    let fallback = VerseCandidate { vocals: lyric_lines(&many_lines).into(), duration: 100.0, album_fit: -2, raw_cache: None };
    assert_eq!(choose_verse(&[verified, fallback], 100.0).unwrap().0, 0);
}

// Only strip explicit collaborator separators: an ampersand can be part of a band's name.
fn strip_artist_noise(raw: &str) -> &str {
    let mut s = raw.trim();
    for suffix in [" - topic", " – topic", " — topic", " - official", " – official", " — official", " - officiel", " official", " officiel", " vevo"] {
        if s.len() > suffix.len() && s.is_char_boundary(s.len() - suffix.len()) && s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix) {
            s = s[..s.len() - suffix.len()].trim_end();
        }
    }
    if s.len() > 4 && s.is_char_boundary(s.len() - 4) && s[s.len() - 4..].eq_ignore_ascii_case("VEVO") && s[..s.len() - 4].chars().next_back().is_some_and(char::is_alphanumeric) {
        s = &s[..s.len() - 4];
    }
    s
}

/// Return the clean primary artist name, stripping YouTube/VEVO/SoundCloud noise suffixes
/// such as `" - Topic"`, `"VEVO"`, `" - Official"`, and trailing collaborator lists.
pub(crate) fn primary_artist(artist: &str) -> &str {
    let s = strip_artist_noise(artist);
    let lower = s.to_ascii_lowercase();
    let end = [",", ";", " feat.", " feat ", " featuring ", " ft.", " ft "]
        .iter().filter_map(|separator| lower.find(separator)).min().unwrap_or(s.len());
    strip_artist_noise(&s[..end])
}

#[test]
fn cleans_youtube_and_vevo_artist_noise() {
    assert_eq!(primary_artist("Drake - Topic"), "Drake");
    assert_eq!(primary_artist("Madvillain – Topic"), "Madvillain");
    assert_eq!(primary_artist("Madvillain — Topic"), "Madvillain");
    assert_eq!(primary_artist("DrakeVEVO"), "Drake");
    assert_eq!(primary_artist("PNLVEVO"), "PNL");
    assert_eq!(primary_artist("SiaVEVO"), "Sia");
    assert_eq!(primary_artist("AVEVO"), "A");
    assert_eq!(primary_artist("BeyoncéVEVO"), "Beyoncé");
    assert_eq!(primary_artist("VEVO"), "VEVO");
    assert_eq!(primary_artist("a - Topic"), "a");
    assert_eq!(primary_artist("Élodie - Topic"), "Élodie");
    assert_eq!(primary_artist("PNL Official"), "PNL");
    assert_eq!(primary_artist("Damso Officiel"), "Damso");
    assert_eq!(primary_artist("Artist Officiel"), "Artist");
    assert_eq!(primary_artist("Drake - Topic, Wizkid"), "Drake");
    assert_eq!(primary_artist("Ninho feat. Damso"), "Ninho");
    assert_eq!(primary_artist("Simon & Garfunkel"), "Simon & Garfunkel");
}

fn artist_matches(requested: &str, returned: &str) -> bool {
    let (a,b) = (requested.trim().to_lowercase(),returned.trim().to_lowercase());
    if a.is_empty() || b.is_empty() { return false }
    if a == b { return true }
    let (first_a,first_b) = (primary_artist(&a),primary_artist(&b));
    // Do not equate two differently credited collaborations with each other.
    first_a == first_b && !first_a.is_empty() && ((first_a == a) != (first_b == b))
}

#[test]
fn lyric_artist_collaborations() {
    assert!(artist_matches("Artiste, Invitée", "Artiste"));
    assert!(artist_matches("ARTISTE", "Artiste feat. Invitée"));
    assert!(artist_matches("Artiste featuring Invitée", "artiste"));
    assert!(!artist_matches("Artiste, Alice", "Artiste, Bob"));
    assert!(!artist_matches("Artiste", "Artiste Junior"));
    assert!(!artist_matches("Simon & Garfunkel", "Simon"));
    assert!(!artist_matches("", ""));
}

fn request_verses(m: &Snap, cancel: Arc<AtomicBool>, want_exact: bool, want_primary: bool, want_fallback: bool) -> Receiver<VerseCandidate> {
    enum Source { Search { exact: bool, primary: bool }, Fallback, CachedTtml, Unison, NetEase, Ttml(String) }
    let (tx, rx) = channel();
    let mut servers = vec![Source::CachedTtml, Source::Unison, Source::NetEase, Source::Search { exact: false, primary: false }];
    if want_primary && primary_artist(&m.artist) != m.artist.trim() && !primary_artist(&m.artist).is_empty() {
        servers.push(Source::Search { exact: false, primary: true });
    }
    if want_exact && !m.album.is_empty() && m.end > 0 {
        servers.push(Source::Search { exact: true, primary: false });
    }
    if want_fallback && m.end > 0 && !m.title.trim().is_empty() {
        servers.push(Source::Fallback);
    }
    let mut urls = Vec::new();
    for key in ["lyrics_ttml_1", "lyrics_ttml_2", "lyrics_ttml_3"] {
        if let Some(url) = crate::settings::text(key) && url.starts_with("https://") && !urls.contains(&url) {
            urls.push(url.clone());
            servers.push(Source::Ttml(url));
        }
    }
    let (title, artist, album, duration) = (m.title.clone(), m.artist.clone(), m.album.clone(), m.end as f64 / 1e7);
    let gen_now = crate::cache::generation();
    // Run all lyric providers in parallel through one coordinator thread with shared cancellation.
    let _ = std::thread::Builder::new().spawn(move || {
        use windows::Win32::System::Com::*;
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        std::thread::scope(|scope| {
            for server in &servers {
                let tx = tx.clone();
                let cancel = cancel.clone();
                let (title, artist, album) = (title.clone(), artist.clone(), album.clone());
                scope.spawn(move || {
                    if cancel.load(Relaxed) { return }
                    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                    let rows = match server {
                        Source::Search { exact, primary } => {
                            let query_artist = if *primary { primary_artist(&artist) } else { &artist };
                            search_lines(&title, &artist, &album, duration, *exact, query_artist)
                        }
                        Source::Fallback => search_by_title_duration(&title, duration),
                        Source::CachedTtml => cached_ttml_feed(&title, &artist, &album, duration, gen_now).map(|vocals| vec![VerseCandidate { vocals, duration: 0.0, album_fit: 0, raw_cache: None }]),
                        Source::Unison => unison_feed(&title, &artist, &album, duration, gen_now).map(|vocals| vec![VerseCandidate { vocals, duration: 0.0, album_fit: 0, raw_cache: None }]),
                        Source::NetEase => netease_feed(&title, &artist, &album, duration),
                        Source::Ttml(url) => remote_ttml(url, &title, &artist, &album, duration).map(|vocals| vec![VerseCandidate { vocals, duration: 0.0, album_fit: 0, raw_cache: None }]),
                    };
                    if cancel.load(Relaxed) { return }
                    if let Ok(rows) = rows {
                        for candidate in rows {
                            if cancel.load(Relaxed) { break }
                            if !candidate.vocals.rows.is_empty() && tx.send(candidate).is_err() { break }
                        }
                    }
                });
            }
        });
    });
    rx
}

pub(crate) fn parse_cached_lrc(raw: &str) -> crate::ttml::Vocals {
    let rows = lyric_lines(raw);
    let n = rows.len();
    crate::ttml::Vocals { rows, backing: vec![false; n], opposite: vec![false; n] }
}

fn clean_lyric_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut stack: Vec<(char, usize)> = Vec::new();
    for (i, ch) in s.char_indices() {
        match ch {
            '(' | '[' => {
                stack.push((ch, out.len()));
                out.push(ch);
            }
            ')' | ']' => {
                let want = if ch == ')' { '(' } else { '[' };
                if let Some(pos) = stack.iter().rposition(|(c, _)| *c == want) {
                    let (_, start) = stack.remove(pos);
                    stack.truncate(pos);
                    let inside = out[start + 1..].trim().to_lowercase();
                    let strip = ["freestyle", "official", "oficial", "lyrics", "lyric", "audio", "video", "clip", "explicit", "hd", "4k", "feat", "ft"]
                        .iter()
                        .any(|k| inside == *k || inside.starts_with(&format!("{k} ")) || inside.starts_with(&format!("{k}.")));
                    if strip {
                        out.truncate(start);
                        while out.ends_with(' ') { out.pop(); }
                    } else {
                        out.push(ch);
                    }
                } else {
                    out.push(ch);
                }
            }
            _ => { let _ = i; out.push(ch); }
        }
    }
    out.trim().to_string()
}

#[test]
fn clean_lyric_title_preserves_editions() {
    assert_eq!(clean_lyric_title("Song (Remix)"), "Song (Remix)");
    assert_eq!(clean_lyric_title("Song (Live)"), "Song (Live)");
    assert_eq!(clean_lyric_title("Song (Freestyle)"), "Song");
    assert_eq!(clean_lyric_title("Song [Official Audio]"), "Song");
    assert_eq!(clean_lyric_title("Song (Official Video) (Live)"), "Song (Live)");
    assert_eq!(clean_lyric_title("Song (feat. Guest)"), "Song");
    assert_eq!(clean_lyric_title("Song (Explicit)"), "Song");
}

/// Last-resort LRCLIB fallback for unofficial re-uploads / freestyles where the uploader
/// name differs from the official artist. Requires exact cleaned title and duration within 1.5 s,
/// and scores below any official artist match (`album_fit = -2`).
fn search_by_title_duration(title: &str, seconds: f64) -> Result<Vec<VerseCandidate>> {
    use windows::{Data::Json::JsonArray, Foundation::Uri};
    if seconds <= 0.0 || !seconds.is_finite() { return Ok(vec![]) }
    let clean = clean_lyric_title(title);
    if clean.chars().count() < 4 { return Ok(vec![]) }
    let q = Uri::EscapeComponent(&HSTRING::from(clean.as_str()))?.to_string_lossy();
    let url = format!("https://lrclib.net/api/search?q={q}");
    let data = crate::clip::http_get_text(&url, Duration::from_secs(6))?;
    if data.len() > 4_000_000 { return Ok(vec![]) }
    let list = JsonArray::Parse(&HSTRING::from(data))?;
    let mut best = Vec::new();
    for i in 0..list.Size()?.min(25) {
        let Ok(item) = list.GetObjectAt(i) else { continue };
        let field = |k: &HSTRING| item.GetNamedString(k).map(|s| s.to_string_lossy()).unwrap_or_default();
        if !clean_lyric_title(&field(h!("trackName"))).eq_ignore_ascii_case(&clean) { continue }
        let duration = item.GetNamedNumber(h!("duration")).unwrap_or_default();
        if !duration.is_finite() || duration <= 0.0 || (duration - seconds).abs() > 1.5 { continue }
        let rows = lyric_lines(&field(h!("syncedLyrics")));
        if rows.len() >= 2 {
            best.push(VerseCandidate { vocals: rows.into(), duration, album_fit: -2, raw_cache: None });
        }
    }
    Ok(best)
}

#[test]
fn lyric_title_cleanup_handles_freestyle() {
    assert_eq!(clean_lyric_title("Binks To Binks Part. 2 (Freestyle)"), "Binks To Binks Part. 2");
    assert_eq!(clean_lyric_title("Song (Official Audio)"), "Song");
    assert_eq!(clean_lyric_title("Song (Remix)"), "Song (Remix)");
}

fn unison_feed(title: &str, artist: &str, album: &str, _seconds: f64, expected_gen: u64) -> Result<crate::ttml::Vocals> {
    use windows::{Data::Json::JsonObject, Foundation::Uri};
    let who = primary_artist(artist);
    if title.trim().is_empty() || who.trim().is_empty() { return Ok(Default::default()) }
    let cache_key = format!("{who}\t{title}\t{album}");
    if let Some(cached) = crate::cache::get("unison", &cache_key)
        && let Ok(vocals) = crate::ttml::voices(&cached)
        && !vocals.rows.is_empty()
    {
        return Ok(vocals);
    }
    let escape = |s: &str| Uri::EscapeComponent(&HSTRING::from(s));
    let url = format!(
        "https://unison.betterlyrics.org/lyrics?artist={}&song={}",
        escape(who)?.to_string_lossy(),
        escape(title)?.to_string_lossy(),
    );
    let body = crate::clip::http_get_text(&url, Duration::from_secs(6))?;
    if body.len() > 2_000_000 { return Err(Error::empty()) }
    let root = JsonObject::Parse(&HSTRING::from(body))?;
    let data = root.GetNamedObject(h!("data"))?;
    let ret_song = data.GetNamedString(h!("song")).map(|s| s.to_string_lossy()).unwrap_or_default();
    let ret_artist = data.GetNamedString(h!("artist")).map(|s| s.to_string_lossy()).unwrap_or_default();
    if !ret_song.is_empty() && ret_song.to_lowercase() != title.trim().to_lowercase() { return Ok(Default::default()) }
    if !ret_artist.is_empty() && !artist_matches(artist, &ret_artist) { return Ok(Default::default()) }
    let raw = data.GetNamedString(h!("lyrics"))?.to_string_lossy();
    let fmt = data.GetNamedString(h!("format")).map(|s| s.to_string_lossy()).unwrap_or_default();
    let vocals = if fmt.eq_ignore_ascii_case("ttml") || raw.trim_start().starts_with('<') {
        crate::ttml::voices(&raw)?
    } else {
        lyric_lines(&raw).into()
    };
    if !vocals.rows.is_empty() && (fmt.eq_ignore_ascii_case("ttml") || raw.trim_start().starts_with('<')) {
        crate::cache::set_if_gen("unison", &cache_key, &raw, expected_gen);
    }
    Ok(vocals)
}

fn fmt_tag(ms: i64) -> String {
    let ticks = ms.max(0).saturating_mul(10_000);
    format!("<{:02}:{:02}.{:07}>", ticks / 600_000_000, ticks / 10_000_000 % 60, ticks % 10_000_000)
}

fn is_netease_credit(s: &str) -> bool {
    let t = s.trim();
    t.starts_with('{')
        || ["作词", "作曲", "编曲", "制作人", "混音", "母带", "录音", "监制", "出品", "词:", "曲:"]
            .iter()
            .any(|k| t.contains(k))
}

pub(crate) fn parse_netease_yrc(yrc: &str) -> crate::ttml::Vocals {
    let mut rows = Vec::new();
    for raw in yrc.lines() {
        let line = raw.trim();
        let Some(after) = line.strip_prefix('[').and_then(|s| s.split_once(']')) else { continue };
        let Some((start_s, _)) = after.0.split_once(',') else { continue };
        let Ok(line_start_ms) = start_s.parse::<i64>() else { continue };
        let mut rest = after.1;
        let mut words: Vec<(i64, i64, String)> = Vec::new();
        while let Some((meta, tail)) = rest.strip_prefix('(').and_then(|s| s.split_once(')')) {
            let mut parts = meta.split(',');
            let (Some(ws), Some(wd)) = (parts.next().and_then(|v| v.parse::<i64>().ok()), parts.next().and_then(|v| v.parse::<i64>().ok())) else {
                words.clear();
                break;
            };
            // Only split at the next YRC timing tuple `(digits,digits,...)`, never on lyric parens like `(yeah)`.
            let mut n = tail.len();
            for (idx, _) in tail.match_indices('(') {
                let candidate = &tail[idx + 1..];
                if let Some(close) = candidate.find(')') {
                    let inside = &candidate[..close];
                    let mut p = inside.split(',');
                    if p.next().is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                        && p.next().is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                        && p.next().is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                        && p.next().is_none()
                    {
                        n = idx;
                        break;
                    }
                }
            }
            let txt = &tail[..n];
            if !txt.is_empty() {
                words.push((ws, wd.max(1), txt.to_string()));
            }
            rest = &tail[n..];
        }
        if words.is_empty() { continue }
        let plain_line: String = words.iter().map(|w| w.2.as_str()).collect();
        if plain_line.trim().is_empty() || is_netease_credit(&plain_line) { continue }
        // Merge duplicate or zero-advance timestamps so timed_words() accepts every line strictly.
        let mut out = String::new();
        let mut prev_ms = -1i64;
        let mut last_end = line_start_ms;
        let n_words = words.len();
        for (idx, (ws, wd, txt)) in words.iter().enumerate() {
            let start = (*ws).max(prev_ms + if prev_ms >= 0 { 1 } else { 0 });
            if start > prev_ms {
                out.push_str(&fmt_tag(start));
                prev_ms = start;
            }
            out.push_str(txt);
            let word_end = start + (*wd).max(10);
            last_end = last_end.max(word_end);
            // Emit an explicit end timestamp on every audible gap (> 50 ms) after this word.
            if let Some((next_ws, _, _)) = words.get(idx + 1) && idx + 1 < n_words && *next_ws > word_end + 50 {
                out.push_str(&fmt_tag(word_end));
                prev_ms = word_end;
            }
        }
        if last_end <= prev_ms { last_end = prev_ms + 100 }
        out.push_str(&fmt_tag(last_end));
        let start_ticks = line_start_ms.max(0).saturating_mul(10_000);
        if !timed_words(&out).is_empty() {
            rows.push((start_ticks, out));
        }
    }
    rows.sort_by_key(|r| r.0);
    let n = rows.len();
    crate::ttml::Vocals { rows, backing: vec![false; n], opposite: vec![false; n] }
}

fn netease_feed(title: &str, artist: &str, album: &str, seconds: f64) -> Result<Vec<VerseCandidate>> {
    use windows::{Data::Json::JsonObject, Foundation::Uri};
    let who = primary_artist(artist);
    if title.trim().is_empty() || who.trim().is_empty() { return Ok(vec![]) }
    let cache_key = format!("{who}\t{title}\t{album}");
    fn parse_dur_body(cached: &str) -> (f64, &str) {
        if let Some(rest) = cached.strip_prefix("#dur=") && let Some((ds, text)) = rest.split_once('\n') {
            (ds.trim().parse::<f64>().unwrap_or(0.0), text)
        } else {
            (0.0, cached)
        }
    }
    if let Some(cached) = crate::cache::get("yrc", &cache_key) {
        let (cached_dur, body) = parse_dur_body(&cached);
        if seconds <= 0.0 || cached_dur <= 0.0 || (cached_dur - seconds).abs() <= 4.0 {
            let vocals = parse_netease_yrc(body);
            if !vocals.rows.is_empty() {
                return Ok(vec![VerseCandidate { vocals, duration: cached_dur, album_fit: 0, raw_cache: None }]);
            }
        }
    }
    if let Some(cached) = crate::cache::get("lrc", &cache_key) {
        let (cached_dur, body) = parse_dur_body(&cached);
        if seconds <= 0.0 || cached_dur <= 0.0 || (cached_dur - seconds).abs() <= 4.0 {
            let vocals = parse_cached_lrc(body);
            if !vocals.rows.is_empty() {
                return Ok(vec![VerseCandidate { vocals, duration: cached_dur, album_fit: 0, raw_cache: None }]);
            }
        }
    }
    let term = Uri::EscapeComponent(&HSTRING::from(format!("{title} {who}")))?.to_string_lossy();
    let url = format!("https://music.163.com/api/search/get?s={term}&type=1&limit=8");
    let body = crate::clip::http_get_text(&url, Duration::from_secs(4))?;
    if body.len() > 2_000_000 { return Ok(vec![]) }
    let songs = JsonObject::Parse(&HSTRING::from(body))?.GetNamedObject(h!("result"))?.GetNamedArray(h!("songs"))?;
    let mut best = Vec::new();
    let mut matched = Vec::new();
    let title_lo = title.trim().to_lowercase();
    let album_lo = album.to_lowercase();
    for i in 0..songs.Size()?.min(8) {
        let Ok(song) = songs.GetObjectAt(i) else { continue };
        let name = song.GetNamedString(h!("name")).map(|s| s.to_string_lossy()).unwrap_or_default();
        if name.to_lowercase() != title_lo { continue }
        let artists_ok = song.GetNamedArray(h!("artists")).ok().is_some_and(|arr| {
            let joined: Vec<String> = (0..arr.Size().unwrap_or(0))
                .filter_map(|j| arr.GetObjectAt(j).ok()?.GetNamedString(h!("name")).ok().map(|s| s.to_string_lossy()))
                .collect();
            artist_matches(artist, &joined.join(", "))
                || joined.iter().any(|a| artist_matches(artist, a))
        });
        if !artists_ok { continue }
        let id = song.GetNamedNumber(h!("id")).unwrap_or(0.0) as u64;
        if id == 0 { continue }
        let dur_s = song.GetNamedNumber(h!("duration")).unwrap_or(0.0) / 1000.0;
        if seconds > 0.0 && dur_s > 0.0 && (dur_s - seconds).abs() > 4.0 { continue }
        let record = song.GetNamedObject(h!("album")).ok()
            .and_then(|al| al.GetNamedString(h!("name")).ok().map(|s| s.to_string_lossy()))
            .unwrap_or_default();
        let album_fit = if album.is_empty() || record.is_empty() { 0 } else if album_lo == record.to_lowercase() { 1 } else { -1 };
        matched.push((id, dur_s, album_fit));
        if matched.len() >= 2 { break }
    }
    for (id, dur_s, album_fit) in matched {
        let ly_url = format!("https://music.163.com/api/song/lyric?id={id}&lv=1&yv=1&tv=-1");
        let Ok(data) = crate::clip::http_get_text(&ly_url, Duration::from_secs(4)) else { continue };
        if data.len() > 2_000_000 { continue }
        let Ok(json) = JsonObject::Parse(&HSTRING::from(data)) else { continue };
        if let Ok(yrc_raw) = json.GetNamedObject(h!("yrc")).and_then(|o| o.GetNamedString(h!("lyric"))) {
            let yrc = yrc_raw.to_string_lossy();
            let vocals = parse_netease_yrc(&yrc);
            if vocals.rows.len() >= 2 {
                let payload = format!("#dur={dur_s:.2}\n{yrc}");
                best.push(VerseCandidate { vocals, duration: dur_s, album_fit, raw_cache: Some(("yrc", cache_key.clone(), payload)) });
                continue;
            }
        }
        if let Ok(lrc_raw) = json.GetNamedObject(h!("lrc")).and_then(|o| o.GetNamedString(h!("lyric"))) {
            let raw_lrc = lrc_raw.to_string_lossy();
            let rows = lyric_lines(&raw_lrc);
            if rows.len() >= 2 {
                let payload = format!("#dur={dur_s:.2}\n{raw_lrc}");
                best.push(VerseCandidate { vocals: rows.into(), duration: dur_s, album_fit, raw_cache: Some(("lrc", cache_key.clone(), payload)) });
            }
        }
    }
    Ok(best)
}

#[test]
fn netease_yrc_parses_word_timing() {
    let raw = "[0,1000](0,1000,0) 作词 : Test Author\n\
[30150,2610](30150,240,0)I've (30390,210,0)been (30600,120,0)here\n\
[32820,2000](32820,540,0)All (33360,400,0)night";
    let v = parse_netease_yrc(raw);
    assert_eq!(v.rows.len(), 2);
    let words = timed_words(&v.rows[0].1);
    assert!(words.len() >= 4, "expected 3 timed words + end tag, got {words:?}");
    assert_eq!(words[0].1, "I've ");
    assert!(verse_score(&v.rows, 60.0, 0.0, &v.backing).unwrap() > 1000.0);
    // Parentheses inside sung lyrics must not abort parsing of the line.
    let paren = parse_netease_yrc("[1000,1500](1000,400,0)Hey (1400,500,0)(yeah) (1900,300,0)now");
    assert_eq!(paren.rows.len(), 1);
    assert!(paren.rows[0].1.contains("(yeah)"));
    // Preserve explicit end timestamp across short mid-line silence (> 50 ms).
    let gap = parse_netease_yrc("[1000,3500](1000,100,0)X (4000,200,0)Y");
    assert_eq!(gap.rows.len(), 1);
    assert!(gap.rows[0].1.contains("<00:01.1000000>"), "expected end tag at 1.1s: {}", gap.rows[0].1);
    let short_gap = parse_netease_yrc("[1000,1000](1000,100,0)A (1200,100,0)B");
    assert!(short_gap.rows[0].1.contains("<00:01.1000000>"), "short 100ms gap must keep end tag: {}", short_gap.rows[0].1);
}

#[cfg(test)]
fn parse_ttml_json(body: &str) -> Result<crate::ttml::Vocals> {
    use windows::Data::Json::JsonObject;
    let ttml = JsonObject::Parse(&HSTRING::from(body))?.GetNamedString(h!("ttml"))?.to_string_lossy();
    crate::ttml::voices(&ttml)
}

fn cached_ttml_feed(title: &str, artist: &str, album: &str, seconds: f64, expected_gen: u64) -> Result<crate::ttml::Vocals> {
    use windows::Foundation::Uri;
    let who = primary_artist(artist);
    let cache_key = format!("{who}\t{title}\t{album}");
    if let Some(cached) = crate::cache::get("ttml", &cache_key)
        && let Ok(vocals) = crate::ttml::voices(&cached)
        && !vocals.rows.is_empty()
    {
        return Ok(vocals);
    }
    let escape = |s: &str| Uri::EscapeComponent(&HSTRING::from(s));
    let mut url = format!("https://lyrics-api.boidu.dev/getLyrics?s={}&a={}", escape(title)?.to_string_lossy(), escape(who)?.to_string_lossy());
    if !album.is_empty() {
        url.push_str(&format!("&al={}", escape(album)?.to_string_lossy()));
    }
    if seconds > 0.0 && seconds.is_finite() {
        url.push_str(&format!("&d={:.0}", seconds));
    }
    let text = crate::clip::http_get_text(&url, Duration::from_secs(6))?;
    if text.len() > 2_000_000 { return Err(Error::empty()) }
    let obj = windows::Data::Json::JsonObject::Parse(&HSTRING::from(&text))?;
    if let Ok(ret_t) = obj.GetNamedString(h!("title")).or_else(|_| obj.GetNamedString(h!("track"))) {
        let rt = ret_t.to_string_lossy();
        if !rt.trim().is_empty() && rt.trim().to_lowercase() != title.trim().to_lowercase() { return Ok(Default::default()) }
    }
    if let Ok(ret_a) = obj.GetNamedString(h!("artist")) {
        let ra = ret_a.to_string_lossy();
        if !ra.trim().is_empty() && !artist_matches(artist, &ra) { return Ok(Default::default()) }
    }
    if seconds > 0.0 && let Ok(ret_d) = obj.GetNamedNumber(h!("duration")) {
        if ret_d.is_finite() && ret_d > 0.0 && (ret_d - seconds).abs() > 4.0 { return Ok(Default::default()) }
    }
    let ttml = obj.GetNamedString(h!("ttml"))?.to_string_lossy();
    let vocals = crate::ttml::voices(&ttml)?;
    if !vocals.rows.is_empty() {
        let last_ok = seconds <= 0.0 || vocals.rows.last().is_none_or(|(ts, _)| *ts <= ((seconds + 10.0) * 1e7) as i64);
        if last_ok {
            crate::cache::set_if_gen("ttml", &cache_key, &ttml, expected_gen);
        }
    }
    Ok(vocals)
}

fn search_lines(title: &str, artist: &str, album: &str, seconds: f64, exact: bool, query_artist: &str) -> Result<Vec<VerseCandidate>> {
    use windows::{Data::Json::JsonArray, Foundation::Uri};
    let escape = |s: &str| Uri::EscapeComponent(&HSTRING::from(s));
    let query = format!("track_name={}&artist_name={}",escape(title)?.to_string_lossy(),escape(query_artist)?.to_string_lossy());
    let url = if exact {
        format!("https://lrclib.net/api/get-cached?{query}&album_name={}&duration={:.0}",escape(album)?.to_string_lossy(),seconds)
    } else { format!("https://lrclib.net/api/search?{query}") };
    let data = crate::clip::http_get_text(&url, Duration::from_secs(6))?;
    if data.len()>4_000_000 { return Ok(vec![]) }
    let list = if exact { JsonArray::Parse(&HSTRING::from(format!("[{data}]")))? } else { JsonArray::Parse(&HSTRING::from(data))? };
    let mut best = vec![];
    for i in 0..list.Size()?.min(50) {
        let Ok(item) = list.GetObjectAt(i) else { continue };
        let field = |key: &HSTRING| item.GetNamedString(key).map(|s| s.to_string_lossy()).unwrap_or_default();
        if field(h!("trackName")).to_lowercase() != title.to_lowercase() || !artist_matches(artist,&field(h!("artistName"))) { continue }
        let duration = item.GetNamedNumber(h!("duration")).unwrap_or_default();
        if !duration.is_finite() || duration <= 0.0 { continue }
        let record = field(h!("albumName"));
        let album_fit = if album.is_empty() || record.is_empty() { 0 } else if album.to_lowercase()==record.to_lowercase() { 1 } else { -1 };
        let raw_lrc = field(h!("syncedLyrics"));
        let rows = lyric_lines(&raw_lrc);
        if rows.len() >= 2 {
            let lrc_key = format!("{}\t{title}\t{album}", primary_artist(artist));
            let payload = format!("#dur={duration:.2}\n{raw_lrc}");
            best.push(VerseCandidate { vocals: rows.into(), duration, album_fit, raw_cache: Some(("lrc", lrc_key, payload)) });
        }
    }
    Ok(best)
}

// Standard cubic ease-out for line scrolling and opacity cross-fades.
fn lyric_ease(progress: f64) -> f64 {
    let u = 1.0 - progress.clamp(0.0, 1.0);
    1.0 - u * u * u
}

#[test]
fn ease_monotonic() {
    assert!(lyric_ease(0.0)<0.001 && lyric_ease(1.0)==1.0);
    for i in 1..101 { assert!(lyric_ease(i as f64/100.0)>=lyric_ease((i-1) as f64/100.0)) }
}

// Minimum gap between vocal lines (in 100 ns units) to show interlude dots.
// Never infer a vocal end time when a provider only supplies line start times.
const INSTRUMENTAL_MIN: i64 = 30_000_000;

fn add_interludes(v: crate::ttml::Vocals) -> crate::ttml::Vocals {
    let mut result = crate::ttml::Vocals::default();
    let mut finish = Some(0_i64);
    let mut group_at = None;
    for (i,(at,text)) in v.rows.into_iter().enumerate() {
        if group_at != Some(at) {
            if let Some(end) = finish && at.saturating_sub(end) >= INSTRUMENTAL_MIN && !text.trim().is_empty() {
                result.rows.push((end,String::new()));
                result.backing.push(false);
                result.opposite.push(false);
            }
            group_at = Some(at);
            finish = Some(at);
        }
        let marks = timed_words(&text);
        if !text.trim().is_empty() {
            finish = match (finish,marks.last()) {
                (Some(t),Some((end,""))) => Some(t.max(*end)),
                _ => None,
            };
        } else { finish = None }
        result.rows.push((at,text));
        result.backing.push(v.backing.get(i).copied().unwrap_or(false));
        result.opposite.push(v.opposite.get(i).copied().unwrap_or(false));
    }
    result
}

#[test]
fn instrumental_uses_last_voice() {
    let v = lyric_lines("[00:05]<00:05>A<00:06>\n[00:05]<00:05>B<00:07>\n[00:10]C\n[00:20]D");
    let r = add_interludes(crate::ttml::Vocals { rows:v,backing:vec![false,true,false,false],opposite:vec![true,true,false,false] });
    assert_eq!(r.rows.iter().map(|r| r.0/10000000).collect::<Vec<_>>(),[0,5,5,7,10,20]);
    assert_eq!(r.backing,[false,false,true,false,false,false]);
    assert_eq!(r.opposite,[false,true,true,false,false,false]);
    assert_eq!(add_interludes(lyric_lines("[00:02]A\n[00:06]B").into()).rows.len(),2);
    assert_eq!(add_interludes(lyric_lines("[00:03]\n[00:08]B").into()).rows.len(),2);
}

fn dot_group(seconds: f64, duration: f64) -> (f64,f64) {
    let fade_in = (seconds/0.5).clamp(0.0,1.0);
    let remaining = duration-seconds;
    let fade_out = (remaining/0.12).clamp(0.0,1.0);
    let size = if seconds < 0.25 { (seconds/0.25).max(0.0) }
        else { 1.0+0.1*((seconds-0.25)/(duration-0.37).max(0.001)).clamp(0.0,1.0) };
    (size*fade_out,fade_in*fade_out)
}

#[test]
fn dot_group_edges() {
    assert_eq!(dot_group(0.0,4.0),(0.0,0.0));
    assert_eq!(dot_group(0.25,4.0),(1.0,0.5));
    assert_eq!(dot_group(4.0,4.0),(0.0,0.0));
}

fn interlude_dot(time: f64, index: usize) -> (f64,f64,f64) {
    let t = (time * 3.0 - index as f64).clamp(0.0,1.0);
    let wave = (t * std::f64::consts::PI).sin();
    let scale = 0.8 + 0.2*t + 0.08*wave;
    let lift = -0.10*wave;
    (scale,lift,0.35+0.65*t)
}

#[test]
fn dots_in_order() {
    assert_eq!(interlude_dot(0.0,0),(0.8,0.0,0.35));
    assert!(interlude_dot(0.25,0).2 > interlude_dot(0.25,1).2);
    let (s,l,o) = interlude_dot(1.0,2);
    assert!((s-1.0).abs()<1e-6 && l.abs()<1e-6 && (o-1.0).abs()<1e-6);
}

fn vocal_glow(t: f64) -> f64 {
    (t / 0.2).min(1.0).min((1.0-t)/0.35).max(0.0)
}

#[test]
fn glow_keys() {
    for (t,v) in [(0.0,0.0),(0.2,1.0),(0.65,1.0),(1.0,0.0)] { assert!((vocal_glow(t)-v).abs()<1e-6) }
}

fn vocal_pose(t: f64) -> (f64,f64) {
    let wave = (t.clamp(0.0,1.0) * std::f64::consts::PI).sin();
    (1.0 + 0.05*wave, -0.018*wave)
}

#[test]
fn vocal_peak() {
    assert!((vocal_pose(0.5).0-1.05).abs()<1e-6);
    let (s,y) = vocal_pose(1.0);
    assert!((s-1.0).abs()<1e-6 && y.abs()<1e-6);
}

#[test]
fn syllable_boundaries() {
    assert_eq!(timed_words(" <00:01.00>É<00:01.35>té<00:02.00>"), [(10000000,"É"),(13500000,"té"),(20000000,"")]);
    assert!(timed_words("<00:01>a<00:02>b<bad").is_empty());
}

// Line-advance scroll window timing, in Windows 100 ns units.
fn scroll_window(rows: &[(i64,String)], head: usize) -> (i64,i64) {
    let duration = (bloom_scroll(rows,head)*1e7).round() as i64;
    let Some((at,_)) = rows.get(head) else { return (0,0) };
    if head == 0 { return (*at,*at) }
    let previous = voice_group(rows,head);
    let mut finish = rows[previous].0;
    for (_,text) in &rows[previous..head] {
        let marks = timed_words(text);
        if let Some((end,"")) = marks.last().copied() { finish = finish.max(end) }
        else { finish = *at; break }
    }
    let start = at.saturating_sub(duration).max(finish.min(*at));
    (start,start.saturating_add(duration))
}

// Standard smoothstep curve for active-line scale transitions.
fn bloom_scale_curve(fraction: f64) -> f64 {
    let t = fraction.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn bloom_scale(rows: &[(i64,String)], index: usize, pos: i64) -> f64 {
    let at = rows[index].0;
    let first = rows.partition_point(|r|r.0 < at);
    let next = voice_group_end(rows,index);
    let begin = scroll_window(rows,first).0.min(at);
    let rise = bloom_scale_curve((pos.saturating_sub(begin) as f64-1_500_000.0)/5_000_000.0);
    let fall = if next < rows.len() {
        let leave = scroll_window(rows,next).0.max(at);
        bloom_scale_curve((pos.saturating_sub(leave) as f64-500_000.0)/3_500_000.0)
    } else { 0.0 };
    0.98+0.02*rise*(1.0-fall)
}

#[test]
fn bloom_scale_timing() {
    let v = lyric_lines("[00:01]<00:01>A<00:02>\n[00:04]B\n[00:04]C\n[00:06]D");
    assert_eq!(bloom_scale(&v,1,34000000),0.98);
    assert_eq!(bloom_scale(&v,1,39000000),1.0);
    assert_eq!(bloom_scale(&v,2,39000000),1.0);
    assert_eq!(bloom_scale(&v,2,64000000),0.98);
    assert_eq!(bloom_scale_curve(0.0),0.0);
    assert_eq!(bloom_scale_curve(0.5),0.5);
    assert_eq!(bloom_scale_curve(1.0),1.0);
    for i in 1..101 { assert!(bloom_scale_curve(i as f64/100.0)>=bloom_scale_curve((i-1) as f64/100.0)) }
}

// Wrap at syllable boundaries only when there is no intervening word break.
fn wrap_vocals(words: &[(i64,&str)], widths: &[f64]) -> Vec<(f64,usize)> {
    let mut result = Vec::with_capacity(words.len());
    let (mut x,mut line) = (0.0,0);
    for (j,(_,word)) in words.iter().enumerate() {
        let start = j==0 || words[j-1].1.ends_with(char::is_whitespace);
        let mut needed = widths[j];
        if start && !word.ends_with(char::is_whitespace) {
            for k in j+1..words.len() {
                needed += widths[k];
                if words[k].1.ends_with(char::is_whitespace) { break }
            }
        }
        if x > 0.0 && widths[j] > 0.0 && x+needed > 1120.0 {
            x=0.0; line+=1;
        }
        result.push((x,line));
        x+=widths[j];
    }
    result
}

#[test]
fn wrapped_syllables_stay_together() {
    let w = [(0,"a "),(1,"ab"),(2,"cd "),(3,"")];
    assert_eq!(wrap_vocals(&w,&[1000.0,90.0,80.0,0.0]),[(0.0,0),(0.0,1),(90.0,1),(170.0,1)]);
}

fn scroll_focus(rows: &[(i64,String)], line: usize, pos: i64) -> (usize,f64,f64) {
    if line == 0 { return (0,0.0,0.0) }
    let mut head = voice_group(rows,line);
    if line < rows.len() && pos >= scroll_window(rows,line).0 { head = line }
    let (begin,end) = scroll_window(rows,head);
    let remaining = (end.saturating_sub(pos) as f64 / (end-begin).max(1) as f64).clamp(0.0,1.0);
    (head,(head-voice_group(rows,head)) as f64,remaining)
}

#[test]
fn bloom_seek_and_pause() {
    let v = lyric_lines("[00:01]<00:01>A<00:02>\n[00:04]B\n[00:06]C");
    assert_eq!(scroll_focus(&v,1,32000000).0,0);
    assert_eq!(scroll_focus(&v,1,36250000),(1,1.0,0.5));
    assert_eq!(scroll_focus(&v,2,40000000).2,0.0);
    assert_eq!(scroll_focus(&v,3,60000000).2,1.0);
}

fn bloom_scroll(rows: &[(i64,String)], start: usize) -> f64 {
    if start == 0 || start >= rows.len() { return 0.75 }
    let previous = voice_group(rows,start);
    let mut end = rows[previous].0;
    for (_,v) in &rows[previous..start] {
        let w = timed_words(v);
        let Some((stamp,"")) = w.last().copied() else { return 0.45 };
        end = end.max(stamp);
    }
    let gap = rows[start].0.saturating_sub(end) as f64/10000.0;
    (450.0+300.0*((gap-200.0)/550.0).clamp(0.0,1.0)).round()/1000.0
}

#[test]
fn bloom_gap() {
    let v = lyric_lines("[00:01]<00:01>A<00:02>\n[00:01]<00:01>B<00:02.95>\n[00:03]<00:03>C<00:04>\n[00:05]D");
    assert_eq!(bloom_scroll(&v,2),0.45);
    assert_eq!(bloom_scroll(&v,3),0.75);
}

// Inactive backing rows collapse smoothly and stop accepting clicks.
// A background voice belongs to the lead group, not to an opposite-aligned duet.
fn backing_visibility(stamp: i64, stop: i64, pos: i64) -> (f64,f64) {
    let entered = pos.saturating_sub(stamp) as f64 / 1e7;
    let left = pos.saturating_sub(stop) as f64 / 1e7;
    let ease_out = |v:f64| 1.0-(1.0-v.clamp(0.0,1.0)).powi(3);
    let extent = ease_out(entered/0.5)*(1.0-ease_out(left/0.3));
    let opacity = ease_out((entered-0.1)/0.35)*(1.0-ease_out(left/0.12));
    (extent,opacity)
}

#[test]
fn backing_collapse() {
    assert_eq!(backing_visibility(10_000_000,30_000_000,0),(0.0,0.0));
    assert_eq!(backing_visibility(10_000_000,30_000_000,20_000_000),(1.0,1.0));
    let (space,alpha) = backing_visibility(10_000_000,30_000_000,31_500_000);
    assert!(space>0.0 && alpha==0.0);
    assert_eq!(backing_visibility(10_000_000,30_000_000,33_000_000),(0.0,0.0));
}

fn timed_background_active(text: &str, pos: i64) -> bool {
    let words = timed_words(text);
    matches!((words.first(),words.last()),
        (Some((start,_)),Some((end,""))) if *start <= pos && pos < *end)
}

#[test]
fn background_singing_across_next_line() {
    let line = "<00:01>Echo <00:05>continues<00:07>";
    assert!(!timed_background_active(line,9_999_999));
    assert!(timed_background_active(line,55_000_000));
    assert!(!timed_background_active(line,70_000_000));
    let rows = lyric_lines(&format!("[00:01]Lead\n[00:01]{line}\n[00:05]Next"));
    assert!(verse_score(&rows,10.0,0.0,&[false,true,false]).unwrap()
        > verse_score(&rows,10.0,0.0,&[]).unwrap());
}

fn voice_group_end(rows: &[(i64,String)], index: usize) -> usize {
    rows.get(index).map_or(rows.len(), |row| rows.partition_point(|r| r.0 <= row.0))
}

fn voice_group(rows: &[(i64,String)], end: usize) -> usize {
    if end == 0 { return 0 }
    let stamp = rows[end-1].0;
    rows[..end].partition_point(|r| r.0 < stamp)
}

#[test]
fn more_than_two_simultaneous_voices() {
    let v = lyric_lines("[00:01]<00:01>A<00:02>B<00:03>\n[00:01]Echo one\n[00:01]Echo two\n[00:05]Next");
    assert!(verse_score(&v,10.0,0.0,&[]).is_some());
    assert_eq!(voice_group(&v,3),0);
    assert_eq!(voice_group_end(&v,0),3);
    assert_eq!(voice_group_end(&v,1),3);
    assert_eq!(voice_group_end(&v,2),3);
    assert_eq!(bloom_scale(&v,0,20_000_000),bloom_scale(&v,2,20_000_000));
    assert_eq!(scroll_focus(&v,3,20_000_000).0,0);
    let excessive = vec![(10_000_000,"X".to_string());17];
    assert!(verse_score(&excessive,10.0,0.0,&[]).is_none());
}

#[test]
fn simultaneous_voices() {
    let v = lyric_lines("[00:01]a\n[00:01]b\n[00:03]c");
    assert_eq!(voice_group(&v,0),0);
    assert_eq!(voice_group(&v,2),0);
    assert_eq!(voice_group(&v,3),2);
}

// Right-to-left lines align right and sweep backward. Base direction follows
// the first strong letter, ignoring timestamps, neutral punctuation and numbers.
fn verse_rtl(s: &str) -> bool {
    for ch in s.chars() {
        match ch {
            '\u{200f}' | '\u{061c}' => return true,
            '\u{200e}' => return false,
            c if c.is_alphabetic() => return matches!(c as u32,
                0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc |
                0x10800..=0x10fff | 0x1e800..=0x1eeff),
            _ => {}
        }
    }
    false
}

fn lyric_bounds(paired: bool, rtl: bool, extent: f64, offset: f64, width: f64, amount: f64) -> (f64,f64) {
    let edge = if paired ^ rtl { 1160.0-extent } else { 40.0 };
    if rtl { (edge+extent-offset-width,edge+extent-offset-width*amount) }
    else { (edge+offset,edge+offset) }
}

#[test]
fn right_to_left_sweep() {
    assert!(verse_rtl("123 (אבג)"));
    assert!(verse_rtl("… العربية"));
    assert!(!verse_rtl("Été"));
    assert!(!verse_rtl("東京"));
    assert_eq!(lyric_bounds(false,true,300.0,0.0,100.0,0.25),(1060.0,1135.0));
    assert_eq!(lyric_bounds(true,true,300.0,100.0,200.0,1.0),(40.0,40.0));
    assert_eq!(lyric_bounds(true,false,300.0,100.0,200.0,0.25),(960.0,960.0));
}

fn timed_words(mut s: &str) -> Vec<(i64,&str)> {
    let mut out = vec![];
    s = s.trim_start();
    while let Some((tag, tail)) = s.strip_prefix('<').and_then(|v| v.split_once('>')) {
        let Some((m,sec)) = tag.split_once(':') else { return vec![] };
        let (Ok(m),Ok(sec)) = (m.parse::<u32>(),sec.parse::<f64>()) else { return vec![] };
        if !(0.0..60.0).contains(&sec) { return vec![] }
        let n = tail.find('<').unwrap_or(tail.len());
        out.push((((m as f64 * 60.0 + sec)*1e7).round() as i64,&tail[..n]));
        s = &tail[n..];
    }
    if !s.is_empty() { return vec![] }
    if out.len() < 2 || out.windows(2).any(|p| p[0].0 >= p[1].0) { out.clear() }
    out
}

#[test]
fn karaoke_marks() {
    assert_eq!(timed_words("<00:01.2>A <00:02>B"), [(12000000,"A "),(20000000,"B")]);
    assert!(timed_words("<00:05>A<00:01>B").is_empty());
}

fn lyric_position(ticks: i64, duration: i64, advance_ms: i32) -> i64 {
    ticks.saturating_add(i64::from(advance_ms)*10_000).clamp(0,duration.max(0))
}

#[test]
fn sync_adjustment() {
    assert_eq!(lyric_position(20_000_000,100_000_000,100),21_000_000);
    assert_eq!(lyric_position(20_000_000,100_000_000,-100),19_000_000);
    assert_eq!(lyric_position(0,100_000_000,-100),0);
    assert_eq!(lyric_position(100_000_000,100_000_000,100),100_000_000);
}

fn lyric_lines(text: &str) -> Vec<(i64, String)> {
    const MAX_LYRIC_BYTES: usize = 512 * 1024;
    let offset = text.lines().filter_map(|row| row.trim_start_matches('\u{feff}').trim().strip_prefix("[offset:")?.strip_suffix(']')?.trim().parse::<i64>().ok()).next_back().unwrap_or(0).saturating_mul(10000);
    let mut lines = Vec::new();
    let mut total_bytes = 0usize;
    for row in text.lines() {
        let mut rest = row.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
        let mut stamps = Vec::new();
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|v| v.split_once(']')) {
            let Some((m, sec)) = tag.split_once(':') else { break };
            let (Ok(m), Ok(sec)) = (m.parse::<u32>(), sec.parse::<f64>()) else { break };
            if !(0.0..60.0).contains(&sec) { break }
            stamps.push(((m as f64 * 60.0 + sec) * 10_000_000.0).round() as i64);
            rest = tail;
        }
        let Some(&first) = stamps.first() else { continue };
        let words = timed_words(rest);
        for stamp in stamps {
            if lines.len() >= 4000 || total_bytes >= MAX_LYRIC_BYTES { break }
            let at = stamp.saturating_sub(offset).max(0);
            let value = if words.is_empty() || (at == first && offset == 0) { rest.trim().to_owned() } else {
                let mut adjusted: Vec<(i64,String)> = Vec::new();
                for (t,v) in &words {
                    let at = t.saturating_add(stamp.saturating_sub(first)).saturating_sub(offset).max(0);
                    if let Some(last) = adjusted.last_mut() && last.0 == at { last.1.push_str(v); }
                    else { adjusted.push((at,(*v).to_owned())); }
                }
                if adjusted.len() == 1 { adjusted.remove(0).1 }
                else { adjusted.iter().map(|(t,v)| format!("<{:02}:{:02}.{:07}>{v}",t/600000000,t/10000000%60,t%10000000)).collect() }
            };
            total_bytes = total_bytes.saturating_add(value.len());
            lines.push((at,value));
        }
        if lines.len() >= 4000 || total_bytes >= MAX_LYRIC_BYTES { break }
    }
    lines.sort_by_key(|l| l.0);
    lines
}

#[test]
fn lyric_timestamps_allow_indentation() {
    let v = lyric_lines("  [00:01]First\n\t[00:02]Second");
    assert_eq!(v,vec![(10000000,"First".into()),(20000000,"Second".into())]);
}

#[test]
fn offset_with_bom_is_applied() {
    let v = lyric_lines("\u{feff}[offset:+1000]\n[00:02]Example");
    assert_eq!(v,vec![(10000000,"Example".into())]);
}

#[test]
fn offset_fully_clamped_line_remains_readable() {
    let v = lyric_lines("[offset:+5000]\n[00:01]<00:01>A<00:02>B<00:03>");
    assert_eq!(v,vec![(0,"AB".into())]);
}

#[test]
fn offset_merges_clamped_syllables() {
    let v = lyric_lines("[offset:+3000]\n[00:01]<00:01>A<00:02>B<00:04>C<00:05>");
    assert_eq!(timed_words(&v[0].1),[(0,"AB"),(10000000,"C"),(20000000,"")]);
}

#[test]
fn offset_clamps_before_start() {
    let v = lyric_lines("[offset:+2000]\n[00:01]<00:01>A<00:03>B<00:04>");
    assert_eq!(v[0].0,0);
    assert_eq!(timed_words(&v[0].1),[(0,"A"),(10000000,"B"),(20000000,"")]);
}

#[test]
fn repeat_sync() {
    let v = lyric_lines("[00:02][00:12]<00:02>A<00:02.30>B<00:03>\n[offset:+150]");
    assert_eq!(v[0].0,18500000);
    assert_eq!(timed_words(&v[1].1)[1].0,121500000);
    assert_eq!(lyric_lines("[offset:-250]\n[00:00]x")[0].0,2500000);
}

#[test]
fn lyric_lines_caps_expanded_bytes() {
    let mut big = String::new();
    let chunk = "A".repeat(400);
    for i in 0..2000 {
        big.push_str(&format!("[{:02}:{:02}]{chunk}\n", i / 60, i % 60));
    }
    let rows = lyric_lines(&big);
    let total: usize = rows.iter().map(|(_, s)| s.len()).sum();
    assert!(total <= 512 * 1024 + 512, "expanded lyrics exceeded cap: {total}");
    assert!(rows.len() < 2000);
}

#[test]
fn lyric_timing() {
    let list = lyric_lines("[00:02.50][00:04]B\n[ar:test]\n[00:01]A");
    assert_eq!(list.iter().map(|l| l.0).collect::<Vec<_>>(), [10000000,25000000,40000000]);
}

fn same_release(old: &Snap, new: &Snap) -> bool {
    !new.album.trim().is_empty() && !new.album_by().is_empty() &&
    old.id == new.id && old.album.trim().eq_ignore_ascii_case(new.album.trim()) &&
    artist_matches(old.album_by(), new.album_by())
}

#[test]
fn album_loop_lifetime() {
    let mut a = Snap::visual_fixture(0);
    a.artist = "Artist".into();
    a.album = "Record".into();
    a.title = "A".into();
    let mut b = a.clone();
    b.title = "B".into();
    assert!(same_release(&a,&b));
    b.artist = "Artist, Guest".into();
    assert!(same_release(&a,&b));
    a.artist = "Artist, Other".into();
    assert!(!same_release(&a,&b));
    a.album_artist = "Album Artist".into();
    b.album_artist = "Album Artist".into();
    assert!(same_release(&a,&b));
    b.album_artist = "Other Album Artist".into();
    assert!(!same_release(&a,&b));
    a.album_artist.clear(); b.album_artist.clear();
    a.artist = "Artist".into();
    b.album = "Record (Deluxe)".into();
    assert!(!same_release(&a,&b));
    b.album.clear();
    assert!(!same_release(&b,&b));
}

// Render and hit-test in one coordinate system. Never stretch a verse under a dragged player.
fn fit_verses(w: f64, h: f64, panel: Option<(f64,f64,f64,f64)>) -> (f64,f64,f64) {
    let edge = w*0.025;
    let mid = h*0.48;
    let fit = |l:f64,t:f64,r:f64,b:f64| {
        let scale = ((r-l)/1200.0).min((b-t)/900.0).max(0.0);
        let x = l+(r-l-1200.0*scale)*0.5;
        let y = (mid-450.0*scale).clamp(t,(b-900.0*scale).max(t));
        (x,y,scale)
    };
    let Some((l,t,r,b))=panel else { return fit(w*0.105,h*0.01,w-edge,h*0.95) };
    let mut best = fit(w*0.105,h*0.01,l-edge,h*0.95);
    let other = fit(r+edge,h*0.01,w-edge,h*0.95);
    if other.2 > best.2 { best=other }
    if best.2 < h/1450.0 {
        for option in [fit(w*0.105,h*0.01,w-edge,t-h*0.02),fit(w*0.105,b+h*0.02,w-edge,h*0.95)] {
            if option.2 > best.2*1.10 { best=option }
        }
    }
    best
}

#[test]
fn lyric_panel_exclusion() {
    let resolutions = [
        (1280.0, 720.0),   // 16:9 HD
        (1366.0, 768.0),   // Laptop
        (1600.0, 900.0),   // 16:9
        (1920.0, 1080.0),  // 16:9 Full HD
        (1920.0, 1200.0),  // 16:10
        (2560.0, 1080.0),  // 21:9 Ultrawide
        (2560.0, 1440.0),  // 16:9 QHD
        (3440.0, 1440.0),  // 21:9 WQHD
        (3840.0, 2160.0),  // 16:9 4K
        (5120.0, 1440.0),  // 32:9 Super Ultrawide
        (1080.0, 1920.0),  // 9:16 Portrait
    ];
    for (w, h) in resolutions {
        for (u, v) in [(0.5, 0.5), (0.15, 0.3), (0.7, 0.7), (0.5, 0.92), (0.85, 0.18)] {
            let (l, t, r, b) = (w * u - h * 0.28, h * v - h * 0.17, w * u + h * 0.28, h * v + h * 0.17);
            let (x, y, k) = fit_verses(w, h, Some((l, t, r, b)));
            assert!(k > 0.0, "{w}x{h} ({u},{v}): k={k}");
            assert!(x >= -0.01 && y >= -0.01 && x + 1200.0 * k <= w + 0.01 && y + 900.0 * k <= h + 0.01, "{w}x{h}: out of bounds");
            assert!(x + 1200.0 * k <= l + 0.01 || x >= r - 0.01 || y + 900.0 * k <= t + 0.01 || y >= b - 0.01, "{w}x{h}: overlaps panel");
        }
    }
}

pub struct Scene {
    art_rx: Option<Receiver<Option<Pic>>>, online_pic: Option<Pic>, art_asked: bool,
    verse_candidates: Vec<VerseCandidate>, verse_selected: Option<usize>, verse_duration: i64, backing: Vec<bool>, opposite: Vec<bool>, fetch: Option<Receiver<VerseCandidate>>, requested: bool, asked_exact: bool, asked_fallback: bool, asked_primary: bool, fetch_retry: Option<Instant>, verse: Option<Sprite>, verse_hover: Option<usize>, verse_hover_boxes: Vec<(f64,f64,f64,f64,usize)>, verse_hits: Vec<(f64,f64,f64,f64,i64)>, verse_heights: Vec<Option<f64>>, advance_ms: i32, scroll_head: usize, scroll_rows: f64, shift: f64, word_tick: i64,
    motion_start: Option<Instant>, motion_play_elapsed: f64, motion_is_album: bool, motion_fallback_started: bool, pub animate: bool, motion_cfg: bool, pub motion_player: crate::clip::Clip, motion_rx: Option<Receiver<crate::clip::MotionEvent>>, motion_failed: bool,
    lyrics: bool, lyrics_cfg: bool, saved_fx: TitleFx, offset_cfg: Option<i32>, lines: Vec<(i64,String)>, line: usize,
    browser_check_rx: Option<Receiver<(String, std::result::Result<Option<(String, String, String)>, ()>)>>, browser_check_key: String, browser_check_retry: Option<Instant>, browser_is_song: bool, browser_canon: Option<(String, String, String)>,
    track_cancel: Arc<AtomicBool>, lyrics_cancel: Arc<AtomicBool>, place_key: String, wall_key: String, wall_dirty: bool, cover_sig_id: u64,
    w: f64, h: f64, k: f64, p: f64, n: f64, pub middle: bool,
    o: Option<Design>, m: Arc<Snap>, shapes: Shapes, face: String,
    c: Colors, from: Rgb, to: Rgb, to_secondary: Option<Rgb>, fade: f64, dirty: Dirty,
    panel: Option<Panel>, land: Vec<Sprite>, sky: Option<Sprite>, low: Target, orb: Option<Sprite>, ring: Option<Sprite>, shock: Option<Sprite>, aura: Option<Sprite>, clock: Option<(Sprite, f64, f64)>, wall_sample: Option<Rgb>,
    image: Option<(Tex, f64, f64, f64, f64)>, solid: Rgb, mode: Mode,
    word: Option<Tex>, look: usize, art: u32, arts: (Sender<(u32, usize, Pic)>, Receiver<(u32, usize, Pic)>), making: Option<String>, busy: bool,
    faces: [Option<Tex>; 2], track: String, shown: u32, seen: bool,
    time: [String; 2], clock_text: [String; 2], done: f64, toast: Option<(String, Instant)>, toast_queue: std::collections::VecDeque<String>, state: String,
    hero_at: (f64, f64), pub centre: (f64, f64), hot: Hit,
    x: f64, y: f64, t: f64, live: f64, tunnel_alpha: f64, cover_fade: f64, scrub: Option<f64>, spin: f64, spin_to: f64, amp: f64, veil: f64, pulse: f64, bass: f64, mid: f64, high: f64, energy_avg: f64, drop: f64, drop_cool: f64, eco_battery: bool, spectrum: [f32; crate::volume::BANDS], age: f64, turn: f64, force: f64, last: Vec<f32>,
    orbit: f64, tilt: (f64, f64), float: f64, lift: (f64, f64),
}

#[derive(Clone, Copy, PartialEq)]
enum Mode { Land, Smoke, Liquid, Picture, Solid }

impl Scene {
    pub fn new(gpu: &Gpu) -> Result<Scene> {
        let (w, h) = (gpu.w as f64, gpu.h as f64);
        let k = (w / 1920.0).min(h / 1080.0);
        let p = |s| gpu.g.path(s);
        let shapes = Shapes {
            planet_hills: [p("M0,900 V560 L110,470 L230,610 L340,560 L480,690 L620,610 L760,700 L900,720 L1080,620 L1200,690 L1350,540 L1470,610 L1600,500 V900 Z")?, p("M0,900 V690 L160,640 L330,760 L520,800 L800,830 L1100,790 L1290,730 L1430,660 L1600,720 V900 Z")?],
            icons: [p("M3,7 H7 L16,17 H21 M3,17 H7 L16,7 H21 M18,4 L21,7 L18,10 M18,14 L21,17 L18,20")?, p("M19,5 V19 L8,12 Z M5,5 V19")?, p("M7,5 H10 V19 H7 Z M14,5 H17 V19 H14 Z")?, p("M8,5 V19 L19,12 Z")?, p("M5,5 V19 L16,12 Z M19,5 V19")?, p("M4,12 V9 Q4,6 7,6 H20 M17,3 L20,6 L17,9 M20,12 V15 Q20,18 17,18 H4 M7,15 L4,18 L7,21")?, p("M11,10.5 L12.5,9.5 V14.5")?],
        };
        // fumaca nao tem detalhe fino: desenhada menor e esticada, custa bem menos
        let cut = 0.6 / k.max(1.0);
        let low = gpu.target((w * cut) as u32, (h * cut) as u32, false)?;
        let init_motion = crate::settings::text("art_motion").as_deref() == Some("sim");
        let init_lyrics = crate::settings::lyrics();
        Ok(Scene {
            art_rx: None, online_pic: None, art_asked: false,
            verse_candidates: vec![], verse_selected: None, verse_duration: -1, backing: vec![], opposite: vec![], fetch: None, requested: false, asked_exact: false, asked_fallback: false, asked_primary: false, fetch_retry: None, verse: None, verse_hover: None, verse_hover_boxes: vec![], verse_hits: vec![], verse_heights: vec![], advance_ms: 0, scroll_head: 0, scroll_rows: 1.0, shift: 0.0, word_tick: -1, motion_start: None, motion_play_elapsed: 0.0, motion_is_album: false, motion_fallback_started: false, motion_player: Default::default(), motion_rx: None, motion_failed: false, animate: init_motion, motion_cfg: init_motion,
            lyrics: init_lyrics, lyrics_cfg: init_lyrics, saved_fx: TitleFx::Every, offset_cfg: crate::settings::text("lyrics_offset_ms").and_then(|v| v.parse::<i32>().ok()), lines: vec![], line: 0,
            browser_check_rx: None, browser_check_key: String::new(), browser_check_retry: None, browser_is_song: false, browser_canon: None,
            track_cancel: Arc::new(AtomicBool::new(false)), lyrics_cancel: Arc::new(AtomicBool::new(false)), place_key: "fundo_lugar".into(), wall_key: String::new(), wall_dirty: false, cover_sig_id: 0,
            w, h, k, p: k, n: k, middle: true, o: None, m: Default::default(), shapes, face: gpu.g.font(&["Segoe UI Variable Display".into(), "Segoe UI".into()]),
            c: Colors::of(PURPLE), from: PURPLE, to: PURPLE, to_secondary: None, fade: 1.0, dirty: Dirty::default(),
            panel: None, land: vec![], sky: None, low, orb: None, ring: None, shock: None, aura: None, clock: None, wall_sample: None, image: None, solid: BLACK, mode: Mode::Smoke,
            word: None, look: 0, art: 0, arts: channel(), making: None, busy: false, faces: [None, None], track: "?".into(), shown: u32::MAX, seen: false,
            time: Default::default(), clock_text: Default::default(), done: 0.0, toast: None, toast_queue: Default::default(), state: String::new(), hero_at: (0.0, 0.0), centre: (w / 2.0, h / 2.0), hot: Hit::None,
            x: 0.0, y: 0.0, t: 0.0, live: 0.0, tunnel_alpha: 0.0, cover_fade: 1.0, scrub: None, spin: 0.0, spin_to: 0.0, amp: 0.0, veil: 0.0, pulse: 0.0, bass: 0.0, mid: 0.0, high: 0.0, energy_avg: 0.0, drop: 0.0, drop_cool: 0.0, eco_battery: false, spectrum: [0.0; crate::volume::BANDS], age: 9.0, turn: 34.0, force: 1.0, last: vec![], orbit: 0.0, tilt: (0.0, 0.0), float: 0.0, lift: (0.0, 0.0),
        })
    }

    fn o(&self) -> &Design { self.o.as_ref().expect("design") }
    pub fn set_place_key(&mut self, key: String) { self.place_key = key; }
    pub fn has_fx(&self) -> bool { self.o.as_ref().is_some_and(|o| o.fx != TitleFx::Off) }
    pub fn has_visible_lyrics(&self) -> bool { self.lyrics && self.extras_allowed() && !self.lines.is_empty() && self.m.can_seek }
    pub fn tunnel_visible(&self) -> bool {
        let face_idx = (self.spin_to / 180.0).round() as usize % 2;
        self.tunnel_alpha > 0.005 && (self.motion_player.image().is_some() || self.faces[face_idx].is_some())
    }
    fn browser_extras_on(&self) -> bool {
        self.m.is_browser()
            && self.m.is_song_length()
            && crate::settings::browser_extras()
    }
    fn music(&self) -> bool {
        self.m.id.is_some()
            && !self.m.title.is_empty()
            && (self.m.spotify()
                || self.m.is_music_app()
                || (self.browser_extras_on() && self.browser_is_song))
    }
    pub fn has_music(&self) -> bool { self.music() }
    fn extras_allowed(&self) -> bool { self.music() }
    pub fn has_panel(&self) -> bool { self.music() && self.o().panel }
    /// Onde o painel recebe o mouse, em pixels: esquerda, topo, direita, embaixo.
    pub fn area(&self) -> (f64, f64, f64, f64) {
        let (x, y) = ((PW / 2.0 + 26.0) * self.p, (PH / 2.0 + 26.0) * self.p);
        (self.centre.0 - x, self.centre.1 - y, self.centre.0 + x, self.centre.1 + y)
    }

    /// Separate screen-pixel hit rectangles for the player card and visible
    /// lyric lines so desktop icons in the gap between them stay clickable.
    pub fn hit_rects(&self) -> Vec<(f64, f64, f64, f64)> {
        let mut rects = vec![];
        if self.has_panel() {
            rects.push(self.area());
        }
        if self.lyrics && self.extras_allowed() && !self.lines.is_empty() && self.m.can_seek {
            let (ox, oy, k) = self.verse_rect();
            let pad = 6.0;
            for &(x, y, w, h, _) in &self.verse_hits {
                let (cx0, cy0) = (x.clamp(0.0, 1200.0), y.clamp(0.0, 900.0));
                let (cx1, cy1) = ((x + w).clamp(0.0, 1200.0), (y + h).clamp(0.0, 900.0));
                if cx1 > cx0 && cy1 > cy0 {
                    rects.push((ox + cx0 * k - pad, oy + cy0 * k - pad, ox + cx1 * k + pad, oy + cy1 * k + pad));
                }
            }
        }
        rects
    }

    /// Bounding union of the player card and visible lyrics hit boxes in screen pixels.
    pub fn hit_area(&self) -> (f64, f64, f64, f64) {
        let rects = self.hit_rects();
        let Some(&(mut l, mut t, mut r, mut b)) = rects.first() else { return self.area() };
        for &(rl, rt, rr, rb) in &rects[1..] {
            l = l.min(rl);
            t = t.min(rt);
            r = r.max(rr);
            b = b.max(rb);
        }
        (l, t, r, b)
    }

    // ---------- escolhas do usuario ----------

    /// Poe na tela as escolhas do usuario. So refaz o que mudou.
    pub fn apply(&mut self, gpu: &Gpu, d: Design) {
        if d.fx != TitleFx::Off { self.saved_fx = d.fx; }
        let old = self.o.replace(d.clone());
        let new = |f: fn(&Design) -> i32| old.as_ref().is_none_or(|o| f(o) != f(&d));
        // 100% = painel com um terco da largura da tela e nome com dois tercos
        (self.p, self.n) = (self.k * 0.7 * d.panel_size as f64 / 100.0, self.k * 0.85 * d.name_size as f64 / 100.0);
        if new(|d| d.panel_size) || new(|d| d.panel as i32) { self.panel = None }
        if new(|d| d.name_size) { (self.orb, self.ring) = (None, None) }
        if new(|d| d.orbs as i32) || new(|d| d.ring as i32) { (self.orb, self.ring) = (None, None) }
        if new(|d| d.panel_solid) { self.dirty.colors = true }
        if new(|d| d.clock_size) || new(|d| d.clock as i32) { self.clock = None }
        if old.as_ref().is_some_and(|o| o.color != d.color) { self.recolor(false) }
        if new(|d| d.fx as i32) { self.make_word() }
        if old.as_ref().is_none_or(|o| o.ring_text != d.ring_text) { self.ring = None }
        if old.as_ref().is_none_or(|o| (o.scenery, &o.file, o.fit, o.blur, o.fx) != (d.scenery, &d.file, d.fit, d.blur, d.fx)) { self.scenery(gpu) }
        let move_panel = old.as_ref().is_none_or(|o| {
            o.place != d.place
                || o.panel_size != d.panel_size
                || o.panel != d.panel
                || o.name_size != d.name_size
                || o.name_x != d.name_x
                || o.name_y != d.name_y
        });
        self.arrange(move_panel);
        self.dirty.any = true;
    }

    /// Position the 3D title and panel. Only moves `self.centre` when `move_panel` is true
    /// (initial layout, explicit drag/reset, or size/offset edits), so toggling 3D or lyrics
    /// never teleports the panel across the desktop.
    fn arrange(&mut self, move_panel: bool) {
        let (k, n, p, fx) = (self.k, self.n, self.p, self.has_fx());
        let o = self.o();
        let (edge, free) = (64.0 * k, self.h - BAR * k);
        let top = 70.0 * n;
        let name = if fx { (if o.ring { 484.0 } else { 360.0 } - 70.0) * n } else { 0.0 };
        let panel = if o.panel { PH * p } else { 0.0 };
        let gap = if name > 0.0 && panel > 0.0 { 56.0 * k } else { 0.0 };
        if move_panel {
            let saved_place = if self.place_key == "fundo_lugar" {
                o.place
            } else {
                crate::settings::text(&self.place_key).and_then(|s| {
                    let (x, y) = s.split_once(',')?;
                    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
                })
            };
            let y = ((free - name - gap - panel) / 2.0).max(edge / 2.0);
            let axis = if self.middle { self.w / 2.0 } else { self.w - edge - (if fx { 715.0 * n } else { 0.0 }).max(PW / 2.0 * p) };
            let at = (axis - HERO.0 / 2.0 * n + self.w * o.name_x as f64 / 100.0, y - top + self.h * o.name_y as f64 / 100.0);
            let to = saved_place.map_or((axis, y + name + gap + PH * p / 2.0), |(x, y)| (x as f64, y as f64));
            self.hero_at = at;
            self.move_to(to);
        } else if fx {
            let min_hx = edge - 20.0 * n;
            let max_hx = (self.w - edge - HERO.0 * n).max(min_hx);
            let hx = (self.centre.0 - HERO.0 / 2.0 * n + self.w * o.name_x as f64 / 100.0).clamp(min_hx, max_hx);
            let panel_top = self.centre.1 - PH * p / 2.0;
            let hy = (panel_top - gap - name - top + self.h * o.name_y as f64 / 100.0).max(16.0 * k - top);
            self.hero_at = (hx, hy);
            self.dirty.any = true;
        }
    }

    pub fn move_to(&mut self, c: (f64, f64)) {
        let (x, y) = ((PW / 2.0 + 10.0) * self.p, (PH / 2.0 + 10.0) * self.p);
        self.centre = (c.0.clamp(x, x.max(self.w - x)), c.1.clamp(y, y.max(self.h - y - BAR * self.k)));
        self.dirty.any = true;
    }

    pub fn reset_place(&mut self) {
        if let Some(o) = &mut self.o { o.place = None }
        self.arrange(true);
        self.toast(tf("Position reset", "Posição restaurada", "Position réinitialisée").into());
    }

    /// Update the idle clock's wallpaper-matched color (from static or live wallpaper renderers).
    pub fn set_wall_color(&mut self, color: Option<Rgb>) {
        let Some(next) = color else { return };
        if self.music() || self.o.as_ref().is_some_and(|o| o.color.is_some()) { return }
        let changed = self.wall_sample.is_none_or(|prev| {
            (prev.0 as i32 - next.0 as i32).abs()
                + (prev.1 as i32 - next.1 as i32).abs()
                + (prev.2 as i32 - next.2 as i32).abs() > 18
        });
        if changed {
            self.wall_sample = Some(next);
            self.recolor(false);
        }
    }

    fn recolor(&mut self, still: bool) {
        let pal = if self.music() {
            self.online_pic.as_ref().or(self.m.cover.as_deref()).and_then(Pic::palette)
        } else {
            None
        };
        let wall_color = if !self.music() {
            self.wall_sample.or_else(|| {
                reg(w!("Control Panel\\Desktop"), w!("WallPaper"))
                    .and_then(|f| Pic::file(&f, 160))
                    .or_else(|| Pic::file(&format!("{}\\Microsoft\\Windows\\Themes\\TranscodedWallpaper", std::env::var("APPDATA").unwrap_or_default()), 160))
                    .and_then(|p| p.vivid())
            })
        } else {
            None
        };
        let neutral = Rgb(190, 196, 206);
        let base = self.o().color
            .or(pal.map(|(p, _)| vivid(p)))
            .or_else(|| if self.music() { self.m.color.map(vivid) } else { wall_color.map(vivid) })
            .unwrap_or(neutral);
        let to = cover::readable(base, BLACK);
        let secondary = if self.o().color.is_some() { None } else { pal.and_then(|(_, s)| s).map(|c| cover::readable(vivid(c), BLACK)) };
        (self.from, self.to, self.to_secondary, self.fade) = (self.c.a, to, secondary, if still { 1.0 } else { 0.0 });
        if still || secondary.is_some() || !self.music() { self.c = Colors::of_with(to, secondary); self.dirty.colors = true }
        self.ring = None;
    }

    // ---------- fundo ----------

    fn current_wall_key(&self) -> String {
        let p = reg(w!("Control Panel\\Desktop"), w!("WallPaper"))
            .filter(|f| !f.is_empty() && std::path::Path::new(f).is_file())
            .unwrap_or_else(|| format!("{}\\Microsoft\\Windows\\Themes\\TranscodedWallpaper", std::env::var("APPDATA").unwrap_or_default()));
        let meta = std::fs::metadata(&p).ok();
        let len = meta.as_ref().map_or(0, |m| m.len());
        let mt = meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        format!("{p}|{len}|{mt}")
    }

    fn scenery(&mut self, gpu: &Gpu) {
        let o = self.o.clone().expect("design");
        let wide = self.w as u32;
        let orig_dims = if o.scenery == Scenery::Image { Pic::orig_size(&o.file) } else { None };
        let img = match o.scenery {
            Scenery::Image => Pic::file(&o.file, wide),
            // como o WinRust: destaque do Windows, slides ou arquivo apagado
            Scenery::Original => {
                self.wall_key = self.current_wall_key();
                reg(w!("Control Panel\\Desktop"), w!("WallPaper")).and_then(|f| Pic::file(&f, wide)).or_else(|| Pic::file(&format!("{}\\Microsoft\\Windows\\Themes\\TranscodedWallpaper", std::env::var("APPDATA").unwrap_or_default()), wide))
            }
            Scenery::Cover => self.online_pic.as_ref().or(self.m.cover.as_deref()).map(|c| {
                if o.blur <= 0 {
                    c.wide(wide.min(c.w as u32) as usize)
                } else {
                    let target_w = (640.0 - 5.76 * o.blur as f64).clamp(64.0, 640.0) as usize;
                    c.wide(target_w.min(c.w)).blur()
                }
            }),
            Scenery::Land => None,
        };
        if o.scenery == Scenery::Image && img.is_none() && !o.file.trim().is_empty() {
            self.toast(tf("Picture not found", "Imagem não encontrada", "Image introuvable").into());
        }
        let img = match img {
            Some(i) if o.blur > 0 && matches!(o.scenery, Scenery::Image | Scenery::Original) => {
                Some(i.wide((640.0 - 5.6 * o.blur as f64).clamp(64.0, 640.0) as usize).blur())
            }
            i => i,
        };
        let (w, h) = (self.w, self.h);
        self.mode = match (&img, o.scenery) {
            (Some(_), Scenery::Cover) => Mode::Liquid,
            (Some(_), _) => Mode::Picture,
            (None, Scenery::Original) => Mode::Solid,
            _ if o.scenery == Scenery::Land => Mode::Land,
            _ if o.fx != TitleFx::Off => Mode::Smoke,
            _ => Mode::Land,
        };
        self.image = img.and_then(|i| {
            let fit = if o.scenery == Scenery::Image { o.fit } else { Fit::Fill };
            let (iw, ih) = (i.w as f64, i.h as f64);
            let (dw, dh) = match (fit, orig_dims) {
                (Fit::Real, Some((ow, oh))) => (ow as f64, oh as f64),
                _ => (iw, ih),
            };
            let k = match fit {
                Fit::Fill => (w * 1.04 / iw).max(h * 1.04 / ih),
                Fit::Real => dw / iw.max(1.0),
                Fit::Whole => (w / iw).min(h / ih),
            };
            let _ = dh;
            Some((gpu.picture(&i).ok()?, (w - iw * k) / 2.0, (h - ih * k) / 2.0, iw * k, ih * k))
        });
        // sem imagem, o Windows usa uma cor lisa
        let rgb: Vec<u8> = reg(w!("Control Panel\\Colors"), w!("Background")).unwrap_or_default().split(' ').filter_map(|v| v.parse().ok()).collect();
        if let [r, g, b] = rgb[..] { self.solid = Rgb(r, g, b) }
        (self.land, self.sky) = (vec![], None);
        self.dirty.any = true;
    }

    fn paint_land(&mut self, gpu: &Gpu) -> Result<()> {
        let s = (self.w / 1600.0).max(self.h / 900.0) * 1.1;
        if self.sky.is_none() {
            self.sky = Some(gpu.sprite(4.0, self.h, 1.0, false)?);
            for _ in 0..3 { self.land.push(gpu.sprite(1600.0, 900.0, s, false)?) }
        }
        let c = self.c;
        gpu.paint(self.sky.as_ref().unwrap(), |g| g.fill(rc(0.0, 0.0, 4.0, self.h), 0.0, g.linear(pt(0.0, 0.0), pt(0.0, self.h), &[(0.0, c.d, 1.0), (0.75, mix(c.m, c.d, 0.25), 1.0), (1.0, mix(c.a, c.d, 0.35), 1.0)])));
        gpu.paint(&self.land[0], |g| {
            let r = rc(320.0, 60.0, 1000.0, 1000.0);
            g.fill(r, 500.0, g.radial(pt(820.0, 60.0), 1000.0, 1000.0, pt(820.0, 60.0), &[(0.0, c.m, 1.0), (0.45, c.d, 1.0)]));
            g.line(rc(318.5, 58.5, 1003.0, 1003.0), 501.5, g.linear(pt(0.0, 0.0), pt(1.0, 0.0), &[(0.0, c.a, 1.0)]), 3.0);
        });
        for (i, color) in [c.hill, c.d].into_iter().enumerate() { gpu.paint(&self.land[i + 1], |g| g.shape(&self.shapes.planet_hills[i], 0.0, 0.0, 1.0, color, 1.0, None)) }
        Ok(())
    }

    // ---------- nome da musica ----------

    fn make_word(&mut self) {
        self.art += 1;
        let Some(o) = &self.o else { return };
        if o.fx == TitleFx::Off || self.m.title.is_empty() { return }
        self.look = if o.fx == TitleFx::Every { (self.look + 1) % 3 } else { LOOKS.iter().position(|l| l.0 == o.fx).unwrap_or(0) };
        self.making = Some(self.m.title.clone());
    }

    /// O mapa do nome fica pronto em outra tarefa, uma de cada vez: a cena nao para.
    fn next_word(&mut self, gpu: &Gpu) {
        if let Ok((art, look, map)) = self.arts.1.try_recv() {
            self.busy = false;
            if art == self.art && let Ok(t) = gpu.picture(&map) { (self.word, self.look, self.age) = (Some(t), look, 0.0) }
        }
        if !self.busy && let Some(title) = self.making.take() {
            let (tx, art, look) = (self.arts.0.clone(), self.art, self.look);
            self.busy = std::thread::Builder::new().spawn(move || {
                unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
                let map = title::make(&title, look == 2).unwrap_or(Pic { w: 1, h: 1, px: vec![0; 4] });
                let _ = tx.send((art, look, map));
            }).is_ok();
        }
    }

    /// Faixa de texto do anel: artista e album repetidos ate dar a volta.
    fn paint_ring(&mut self, gpu: &Gpu) -> Result<()> {
        let (wide, m) = (4020.0, &self.m);
        let mut one = if m.artist.is_empty() { m.title.clone() } else { m.artist.clone() };
        if !m.album.is_empty() && m.album != m.title { one += &format!("  ★  {}", m.album) }
        if !self.o().ring_text.is_empty() { one = self.o().ring_text.clone() }
        let one = one.to_uppercase() + "  ★  ";
        let s = gpu.sprite(wide, 54.0, (self.n * 1.25).min(1.0), true)?;
        let color = mix(self.c.warm, WHITE, 0.35);
        gpu.paint(&s, |g| {
            let text = g.words(&one, "Segoe UI", 40.0, 900, None, 1e4, 1.0);
            let w = text.as_ref().map_or(wide, |t| t.width.max(1.0));
            // cada repeticao ocupa uma fatia igual, para a emenda da volta nao aparecer
            let times = (wide / w).round().max(1.0);
            let slot = wide / times;
            for i in 0..times as usize { g.moved(Matrix3x2 { m11: (slot / w).min(1.25) as f32, m12: 0.0, m21: 0.0, m22: 1.0, m31: (i as f64 * slot) as f32, m32: 0.0 }, || g.write(&text, 0.0, 0.0, color, 1.0, true)) }
        });
        self.ring = Some(s);
        Ok(())
    }

    /// Esfera de metal com halo.
    fn paint_orb(&mut self, gpu: &Gpu) -> Result<()> {
        if self.orb.is_none() { self.orb = Some(gpu.sprite(108.0, 108.0, self.n.max(0.5), true)?) }
        let c = self.c;
        gpu.paint(self.orb.as_ref().unwrap(), |g| {
            let mid = pt(54.0, 54.0);
            g.fill(rc(0.0, 0.0, 108.0, 108.0), 54.0, g.radial(mid, 54.0, 54.0, mid, &[(0.3, c.a, 0.5), (1.0, c.a, 0.0)]));
            let metal = [(0.0, WHITE, 1.0), (0.16, mix(c.a, WHITE, 0.55), 1.0), (0.45, mix(c.a, BLACK, 0.72), 1.0), (0.74, Rgb(10, 9, 14), 1.0), (0.93, mix(c.warm, BLACK, 0.15), 1.0), (1.0, mix(c.warm, WHITE, 0.5), 1.0)];
            g.fill(rc(27.0, 27.0, 54.0, 54.0), 27.0, g.radial(mid, 54.0 * 0.56, 54.0 * 0.56, pt(27.0 + 54.0 * 0.34, 27.0 + 54.0 * 0.26), &metal));
        });
        Ok(())
    }

    /// Smooth anti-aliased expanding ring used on sudden beat drops.
    fn paint_shock(&mut self, gpu: &Gpu) -> Result<()> {
        if self.shock.is_none() { self.shock = Some(gpu.sprite(512.0, 512.0, 1.0, true)?) }
        let c = self.c;
        gpu.paint(self.shock.as_ref().unwrap(), |g| {
            let mid = pt(256.0, 256.0);
            g.fill(rc(0.0, 0.0, 512.0, 512.0), 256.0, g.radial(mid, 256.0, 256.0, mid, &[
                (0.76, c.a, 0.0),
                (0.88, c.edge, 0.55),
                (0.93, WHITE, 0.72),
                (0.97, c.warm, 0.35),
                (1.0, c.a, 0.0),
            ]));
        });
        Ok(())
    }

    /// Subtle side-edge radial aura that breathes with music energy without covering the center clip.
    fn paint_aura(&mut self, gpu: &Gpu) -> Result<()> {
        if self.aura.is_none() { self.aura = Some(gpu.sprite(256.0, 256.0, 1.0, false)?) }
        let c = self.c;
        gpu.paint(self.aura.as_ref().unwrap(), |g| {
            let mid = pt(128.0, 128.0);
            g.fill(rc(0.0, 0.0, 256.0, 256.0), 128.0, g.radial(mid, 128.0, 128.0, mid, &[
                (0.0, c.a, 0.65),
                (0.45, c.warm, 0.25),
                (1.0, c.a, 0.0),
            ]));
        });
        Ok(())
    }

    // ---------- painel ----------

    fn make_panel(&self, gpu: &Gpu) -> Result<Panel> {
        let s = |w: f64, h: f64| gpu.sprite(w + 2.0 * PAD, h + 2.0 * PAD, self.p * 1.25, false);
        let side = (480.0 * self.p).ceil() as u32;
        let p = Panel { shadow: gpu.sprite(PW + 80.0, PH + 60.0, 0.25, false)?, back: s(PW, PH)?, glass: s(PW, PH)?, text: s(440.0, 134.0)?, wave: s(440.0, 120.0)?, seek: s(440.0, 62.0)?, bar: s(440.0, 88.0)?, cube: gpu.target(side, side, true)? };
        gpu.paint(&p.shadow, |g| { let (w, h) = (PW + 80.0, PH + 60.0); let c = pt(w / 2.0, h / 2.0); g.fill(rc(0.0, 0.0, w, h), 0.0, g.radial(c, w / 2.0, h / 2.0, c, &[(0.35, BLACK, 170.0 / 255.0), (1.0, BLACK, 0.0)])) });
        Ok(p)
    }

    pub fn set_battery(&mut self, on_battery: bool) {
        self.eco_battery = on_battery;
    }

    fn paint_wave(&self, gpu: &Gpu, p: &Panel) {
        let n = crate::volume::BANDS;
        let slot = 434.0 / (n - 1) as f64;
        let accent = self.c.a;
        let warm = self.c.warm;
        let peak_col = mix(self.c.edge, WHITE, 0.68);
        let active = self.amp * (self.o().beat as f64 / 100.0).clamp(0.0, 1.5);
        let punch = self.drop * 0.52;
        let mid_y = PAD + 60.0;
        gpu.paint(&p.wave, |g| {
            // Subtle center guide line anchors the bars cleanly during quiet intros.
            g.rect(rc(PAD + 2.0, mid_y - 0.75, 436.0, 1.5), 0.75, WHITE, 0.08);
            for i in 0..n {
                // Sweet-spot height (~18..52 px on normal parts), soaring up to 112 px on drops.
                let level = (self.spectrum[i] as f64 + punch) * active;
                let h = (6.0 + level * 52.0).min(112.0);
                let cx = PAD + i as f64 * slot + 3.0;
                let dist_center = ((i as f64 - (n - 1) as f64 * 0.5).abs() / ((n - 1) as f64 * 0.5)).clamp(0.0, 1.0);
                let base_col = mix(accent, warm, dist_center * 0.35);
                let intensity = ((level - 0.45) / 1.10).clamp(0.0, 1.0);
                let col = if intensity > 0.0 { mix(base_col, peak_col, intensity) } else { base_col };
                if intensity > 0.12 {
                    g.rect(rc(cx - 5.2, mid_y - h * 0.5 - 2.0, 10.4, h + 4.0), 5.2, col, intensity * 0.50);
                }
                let alpha = (0.80 + intensity * 0.20).clamp(0.0, 1.0);
                g.rect(rc(cx - 3.0, mid_y - h * 0.5, 6.0, h), 3.0, col, alpha);
            }
        });
    }

    pub fn set_spectrum(&mut self, bands: &[f32; crate::volume::BANDS]) {
        let mut changed = false;
        for i in 0..crate::volume::BANDS {
            if (bands[i] - self.spectrum[i]).abs() > 0.006 {
                changed = true;
                break;
            }
        }
        if changed {
            self.spectrum = *bands;
            self.dirty.wave = true;
            self.dirty.any = true;
        }
    }

    fn paint_glass(&self, gpu: &Gpu, p: &Panel) {
        let (c, solid) = (self.c, self.o().panel_solid as f64 / 100.0);
        let (r, a, low) = (rc(PAD, PAD, PW, PH), pt(PAD, PAD), pt(PAD, PAD + PH));
        // cantos opostos do retangulo, como no degrade de 0,0 a 1,1 de uma caixa
        let end = { let k = 2.0 * PW * PH / (PW * PW + PH * PH); pt(PAD + PH * k, PAD + PW * k) };
        gpu.paint(&p.back, |g| {
            g.fill(r, 44.0, g.linear(a, end, &[(0.0, c.m, 0.75 * solid), (1.0, c.m, 0.55 * solid)]));
            g.line(r, 44.0, g.linear(a, low, &[(0.0, c.a, 0.2), (1.0, c.a, 0.7)]), 1.5);
        });
        gpu.paint(&p.glass, |g| {
            g.fill(r, 44.0, g.linear(a, end, &[(0.0, mix(c.m, c.d, 0.35), 0.95 * solid), (0.45, c.d, 0.95 * solid), (1.0, mix(c.m, c.d, 0.7), 0.93 * solid)]));
            g.line(r, 44.0, g.linear(a, low, &[(0.0, WHITE, LINE)]), 1.5);
        });
    }

    fn paint_text(&self, gpu: &Gpu, p: &Panel) {
        gpu.paint(&p.text, |g| {
            // Keep state/toast text clear of the lyrics toggle icon at PAD + 385.
            let state = g.words(&self.state, &self.face, 21.0, 400, None, 356.0, 1.0);
            let title = g.words(&self.m.title, &self.face, 44.0, 600, None, 440.0, 1.0);
            let artist = g.words(&self.m.artist, &self.face, 25.0, 400, None, 440.0, 1.0);
            let high = |t: &Option<Text>, n: f64| t.as_ref().map_or(n, |t| t.height());
            let y = PAD + high(&state, 28.0);
            g.rect(rc(PAD, PAD + (high(&state, 28.0) - 15.0) / 2.0 + 4.0, 11.0, 11.0), 5.5, Rgb(61, 220, 132), if self.m.playing { 1.0 } else { 0.3 });
            let (icon, icon_col, icon_alpha) = if self.lyrics {
                ("♫ ≡", self.c.a, 1.0)
            } else if self.has_fx() {
                ("3D", self.c.a, 0.95)
            } else {
                ("♫ ≡", WHITE, 0.45)
            };
            let label = g.words(icon, &self.face, 20.0, 700, None, 60.0, 1.0);
            g.write(&label, PAD + 385.0, PAD, icon_col, icon_alpha, true);
            g.write(&state, PAD + 22.0, PAD, WHITE, SOFT, false);
            g.write(&title, PAD, y + 2.0, WHITE, 1.0, false);
            g.write(&artist, PAD, y + 2.0 + high(&title, 58.0), WHITE, SOFT, false);
        });
    }

    fn paint_seek(&self, gpu: &Gpu, p: &Panel) {
        gpu.paint(&p.seek, |g| {
            let bar = |w: f64, a: f64| g.rect(rc(PAD, PAD + 18.0, w, 6.0), 3.0, WHITE, a);
            bar(440.0, LINE);
            bar(self.done, 1.0);
            g.rect(rc(PAD + (self.done - 9.0).clamp(0.0, 422.0), PAD + 12.0, 18.0, 18.0), 9.0, WHITE, 1.0);
            let [now, end] = [0, 1].map(|i| g.words(&self.time[i], &self.face, 19.0, 400, None, 200.0, 1.0));
            if let (Some(n), Some(e)) = (&now, &end) {
                let y = PAD + 61.0 - n.height();
                let w = e.width;
                g.write(&now, PAD, y, WHITE, SOFT, true);
                g.write(&end, PAD + 440.0 - w, y, WHITE, SOFT, true);
            }
        });
    }

    fn paint_bar(&self, gpu: &Gpu, p: &Panel) {
        let (m, a) = (&self.m, self.c.a);
        gpu.paint(&p.bar, |g| {
            for (hit, x, size) in BUTTONS {
            let i = &self.shapes.icons;
            let (on, can) = state(m, hit);
            let (hot, o) = (self.hot == hit, if can { 1.0 } else { 0.35 });
            let grow = if hot { 1.1 } else { 1.0 };
            let (cx, cy, s) = (PAD + x + size / 2.0, PAD + 44.0, size * grow);
            let r = rc(cx - s / 2.0, cy - s / 2.0, s, s);
            if hit == Hit::Play {
                g.fill(r, s / 2.0, g.linear(pt(0.0, cy - s / 2.0), pt(0.0, cy + s / 2.0), &[(0.0, a, 0.4 * o), (1.0, a, 0.3 * o)]));
                g.line(r, s / 2.0, g.linear(pt(0.0, 0.0), pt(1.0, 0.0), &[(0.0, a, o)]), 2.5 * grow);
            } else {
                g.rect(r, 19.0 * grow, WHITE, o * if hot { 62.0 / 255.0 } else { FAINT });
                g.line(r, 19.0 * grow, g.linear(pt(0.0, 0.0), pt(1.0, 0.0), &[(0.0, WHITE, LINE * o)]), 1.0);
            }
            let icon = |n: usize, size: f64, fill: bool| {
                let (k, c) = (size * grow / 24.0, if on { a } else { WHITE });
                let (x, y) = (cx - size * grow / 2.0, cy - size * grow / 2.0);
                if fill { g.shape(&i[n], x, y, k, WHITE, o, None) }
                g.shape(&i[n], x, y, k, c, o, Some(2.0));
            };
            match hit {
                Hit::Shuffle => icon(0, 28.0, false),
                Hit::Prev => icon(1, 28.0, true),
                Hit::Play => icon(if m.playing { 2 } else { 3 }, 34.0, true),
                Hit::Next => icon(4, 28.0, true),
                _ => { icon(5, 28.0, false); if m.repeat == Repeat::One { icon(6, 28.0, false) } }
            }
            }
        });
    }

    fn paint_clock(&mut self, gpu: &Gpu) -> Result<()> {
        let k = self.k * self.o().clock_size as f64 / 100.0;
        let right = matches!(self.o().clock, Corner::LowRight | Corner::TopRight);
        let hour = gpu.g.words(&self.clock_text[0], &self.face, 78.0, 700, Some(82.0), 1e4, 1.0);
        let day = gpu.g.words(&self.clock_text[1], &self.face, 20.0, 600, None, 1e4, 1.0);
        let (a, b) = (hour.as_ref().map_or(0.0, |t| t.width), day.as_ref().map_or(0.0, |t| t.width));
        let (w, h) = (a.max(b) + 32.0, 96.0 + day.as_ref().map_or(27.0, |t| t.height()));
        let hx = if right { w - 16.0 - a } else { 12.0 };
        let dx = if right { w - 16.0 - b } else { 12.0 };
        let accent = self.c.a;
        let warm = self.c.warm;
        let dark = self.c.d;
        if self.clock.as_ref().is_none_or(|c| (c.1, c.2) != (w, h)) { self.clock = Some((gpu.sprite(w, h, k, false)?, w, h)) }
        gpu.paint(&self.clock.as_ref().unwrap().0, |g| {
            // Vivid cover-matched glow halo behind the 3D clock
            for (d, alpha) in [(9.0, 0.14), (5.5, 0.22), (2.5, 0.34)] {
                g.write(&hour, hx - d, 6.0, accent, alpha, true);
                g.write(&hour, hx + d, 6.0, warm, alpha, true);
                g.write(&hour, hx, 6.0 - d, accent, alpha, true);
                g.write(&hour, hx, 6.0 + d, warm, alpha, true);
            }
            // Real multi-layer 3D extrusion matching the title style & cover colors
            for step in (1..=6).rev() {
                let s = step as f64 * 1.15;
                let col = mix(warm, dark, step as f64 / 7.0);
                g.write(&hour, hx + s, 6.0 + s * 1.25, col, 0.92, true);
            }
            g.write(&hour, hx, 6.0, WHITE, 1.0, true);
            g.write(&day, dx + 1.5, 92.5, dark, 0.7, true);
            g.write(&day, dx, 91.0, warm, 0.95, true);
        });
        Ok(())
    }

    // ---------- estado ----------

    /// Le o player atual. Com animacao, a capa gira para a musica nova.
    pub fn show_media(&mut self, gpu: &Gpu, m: Arc<Snap>, still: bool) {
        let first = !std::mem::replace(&mut self.seen, true);
        let key = |m: &Snap| (m.playing, m.shuffle, m.repeat, m.can_shuffle, m.can_repeat, m.can_prev, m.can_next);
        if first || key(&m) != key(&self.m) { self.dirty.bar = true }
        let keep_art = same_release(&self.m, &m) && self.motion_is_album;
        let same_img = m.id == self.m.id && m.title == self.m.title && m.artist == self.m.artist && m.cover.is_some() && self.m.track == m.track;
        self.m = m;
        self.dirty.any = true;
        self.show_state();
        let id = format!("{}\x1f{}\x1f{}\x1f{}", self.m.id.as_deref().unwrap_or(""), self.m.title, self.m.artist, self.m.album);
        let prev_parts: Vec<&str> = self.track.split('\x1f').collect();
        let same_player = prev_parts.first().copied() == Some(self.m.id.as_deref().unwrap_or(""));
        let same_name = same_player && prev_parts.len() >= 3 && prev_parts[1] == self.m.title && prev_parts[2] == self.m.artist;
        let late_album = same_name && prev_parts.get(3).copied() == Some("") && !self.m.album.is_empty();
        let song = id != self.track && !late_album;
        if !keep_art && song {
            self.track_cancel.store(true, Relaxed);
            self.track_cancel = Arc::new(AtomicBool::new(false));
            self.lyrics_cancel.store(true, Relaxed);
            self.lyrics_cancel = Arc::new(AtomicBool::new(false));
            self.motion_rx = None; self.motion_failed = false; self.motion_is_album = false; self.motion_fallback_started = false;
            self.motion_start = None; self.motion_play_elapsed = 0.0; self.motion_player.show(gpu, None);
            self.art_rx = None;
            self.online_pic = None;
            self.art_asked = false;
        } else if song {
            self.track_cancel.store(true, Relaxed);
            self.track_cancel = Arc::new(AtomicBool::new(false));
            self.lyrics_cancel.store(true, Relaxed);
            self.lyrics_cancel = Arc::new(AtomicBool::new(false));
        } else if late_album && !self.motion_player.loading_or_playing() && self.motion_rx.is_none() {
            self.art_asked = false;
        }
        if song {
            self.fetch = None;
            self.requested = false;
            self.asked_exact = false;
            self.asked_fallback = false;
            self.asked_primary = false;
            self.fetch_retry = None;
            self.verse = None;
            self.verse_hover = None; self.verse_hover_boxes.clear(); self.verse_hits.clear(); self.verse_heights.clear();
            self.verse_candidates.clear(); self.verse_selected = None; self.verse_duration = -1; self.backing.clear(); self.opposite.clear(); self.lines.clear();

            self.scroll_head = 0;
            self.scroll_rows = 0.0;
            self.shift = 0.0;
            self.line = 0;
            self.word = None;
            // Preserve global lyrics_offset_ms across track changes so Settings/hotkey adjustments stick.
            self.offset_cfg = crate::settings::text("lyrics_offset_ms").and_then(|v| v.parse::<i32>().ok());
            self.advance_ms = self.offset_cfg.unwrap_or(0).clamp(-5000, 5000);
            self.browser_is_song = false;
            self.browser_canon = None;
            self.browser_check_rx = None;
            self.browser_check_retry = None;
            self.browser_check_key.clear();
            self.cover_sig_id = 0;
        }
        self.show_time();
        if (keep_art || late_album || same_img) && !song && self.shown == self.m.track {
            self.track = id;
            return
        }
        if !song && same_img && self.cover_sig_id == self.m.track as u64 {
            self.track = id;
            return
        }
        (self.track, self.shown, self.cover_sig_id) = (id, self.m.track, self.m.track as u64);
        self.dirty.text = true;
        if song { self.spin_to += 180.0; self.cover_fade = if still { 1.0 } else { 0.0 }; if still { self.spin = self.spin_to } }
        let f = (self.spin_to / 180.0).round() as usize % 2;
        // Native artwork from SMTC/Spotify always takes precedence over online fallback covers.
        if self.m.cover.is_some() { self.online_pic = None; }
        self.faces[f] = self.m.cover.as_deref().or(self.online_pic.as_ref()).and_then(|c| gpu.picture(c).ok());
        self.recolor(still);
        if song { self.make_word() }
        if self.o().scenery == Scenery::Cover { self.scenery(gpu) }
    }

    fn show_state(&mut self) {
        if self.toast.as_ref().is_some_and(|t| t.1 <= Instant::now()) {
            self.toast = self.toast_queue.pop_front().map(|text| (text, Instant::now() + Duration::from_millis(3000)));
        }
        let s = self.toast.as_ref().map_or_else(|| if self.m.playing { t("Now playing", "Tocando agora") } else { t("Paused", "Em pausa") }.into(), |t| t.0.clone());
        if s != self.state { self.state = s; self.dirty.text = true }
    }

    pub fn toast(&mut self, text: String) {
        self.toast_queue.clear();
        self.toast = Some((text, Instant::now() + Duration::from_millis(1500)));
        self.show_state();
    }

    pub fn toast_many(&mut self, items: Vec<String>) {
        self.toast_queue = items.into();
        self.toast = self.toast_queue.pop_front().map(|text| (text, Instant::now() + Duration::from_millis(3000)));
        self.show_state();
    }

    fn verse_position(&self) -> i64 {
        lyric_position((self.m.part()*self.m.end as f64) as i64,self.m.end,self.advance_ms)
    }

    pub fn adjust_sync(&mut self, direction: i32) -> bool {
        if !self.lyrics || self.lines.is_empty() { return false }
        self.advance_ms = (self.advance_ms+direction.signum()*50).clamp(-5000,5000);
        self.offset_cfg = Some(self.advance_ms);
        crate::settings::set("lyrics_offset_ms", Some(&self.advance_ms.to_string()));
        self.dirty.any = true;
        self.show_time();
        self.toast(format!("Lyrics {:+} ms",self.advance_ms));
        true
    }

    pub(crate) fn scrub_value(&self) -> Option<f64> { self.scrub }
    pub fn set_scrub(&mut self, frac: Option<f64>) {
        let next = frac.map(|f| f.clamp(0.0, 1.0));
        if next != self.scrub {
            self.scrub = next;
            let part = self.scrub.unwrap_or_else(|| self.m.part());
            let time = [media::clock((self.m.end as f64 * part) as i64), media::clock(self.m.end)];
            let done = (440.0 * part * 2.0).round() / 2.0;
            if time != self.time || done != self.done {
                (self.time, self.done, self.dirty.seek, self.dirty.any) = (time, done, true, true);
            }
        }
    }

    /// Poll background browser song-check results immediately so verified web tracks
    /// reveal the 3D backdrop on the very next frame rather than waiting for the slow timer.
    pub fn lookup_snap(&self) -> Arc<Snap> {
        if let Some((ct, ca, cal)) = &self.browser_canon {
            let mut copy = (*self.m).clone();
            copy.title = ct.clone();
            copy.artist = ca.clone();
            if copy.album.trim().is_empty() && !cal.is_empty() {
                copy.album = cal.clone();
            }
            Arc::new(copy)
        } else {
            self.m.clone()
        }
    }

    pub fn poll_browser_check(&mut self) -> bool {
        let Some(rx) = &self.browser_check_rx else { return false };
        match rx.try_recv() {
            Ok((key, Err(()))) => {
                self.browser_check_rx = None;
                if key == self.browser_check_key {
                    self.browser_check_retry = Some(Instant::now() + Duration::from_secs(15));
                }
                false
            }
            Ok((key, Ok(canon))) => {
                self.browser_check_rx = None;
                self.browser_check_retry = None;
                let ok = canon.is_some();
                if key == self.browser_check_key && (self.browser_is_song != ok || self.browser_canon != canon) {
                    self.browser_is_song = ok;
                    self.browser_canon = canon;
                    if ok {
                        self.requested = false;
                        if !self.motion_player.loading_or_playing() && self.motion_rx.is_none() {
                            self.art_asked = false;
                        }
                        self.recolor(false);
                    }
                    self.dirty.any = true;
                    self.dirty.text = true;
                    return true;
                }
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.browser_check_rx = None;
                self.browser_check_retry = Some(Instant::now() + Duration::from_secs(10));
                false
            }
            Err(TryRecvError::Empty) => false,
        }
    }

    pub fn show_time(&mut self) {
        let want_lyrics = crate::settings::lyrics();
        if want_lyrics != self.lyrics_cfg {
            self.lyrics_cfg = want_lyrics;
            if want_lyrics != self.lyrics {
                self.lyrics = want_lyrics;
                if self.lyrics && self.lines.is_empty() && self.fetch.is_none() { self.requested = false }
                if !self.lyrics {
                    self.lyrics_cancel.store(true, Relaxed);
                    self.lyrics_cancel = Arc::new(AtomicBool::new(false));
                    self.fetch = None;
                    self.verse_hits.clear(); self.verse_hover = None; self.verse_hover_boxes.clear();
                }
                self.dirty.text = true;
                self.dirty.any = true;
            }
        }
        let want_motion = crate::settings::text("art_motion").as_deref() == Some("sim");
        if want_motion != self.motion_cfg {
            self.motion_cfg = want_motion;
            if want_motion != self.animate {
                self.animate = want_motion;
                self.dirty.any = true;
            }
        }
        self.poll_browser_check();
        if self.browser_check_retry.is_some_and(|t| t <= Instant::now()) {
            self.browser_check_retry = None;
            self.browser_check_key.clear();
        }
        if self.m.id.is_some() && !self.m.spotify() && !self.m.is_music_app() && self.browser_extras_on() && !self.m.title.is_empty() && !self.m.artist.is_empty() {
            let key = format!("{}\n{}", self.m.title, self.m.artist);
            if key != self.browser_check_key {
                self.browser_check_key = key.clone();
                if let Some(canon) = crate::clip::cached_browser_song(&self.m.title, &self.m.artist) && !canon.2.is_empty() {
                    self.browser_is_song = true;
                    self.browser_canon = Some(canon);
                    self.browser_check_rx = None;
                    self.requested = false;
                    if !self.motion_player.loading_or_playing() && self.motion_rx.is_none() {
                        self.art_asked = false;
                    }
                    self.recolor(false);
                    self.dirty.any = true;
                    self.dirty.text = true;
                } else {
                    self.browser_is_song = false;
                    self.browser_canon = None;
                    let (tx, rx) = channel();
                    self.browser_check_rx = Some(rx);
                    let (title, artist) = (self.m.title.clone(), self.m.artist.clone());
                    let cancel = self.track_cancel.clone();
                    if std::thread::Builder::new().spawn(move || {
                        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
                        let canon = crate::clip::resolve_browser_song_cancel(&title, &artist, &cancel);
                        let _ = tx.send((key, canon));
                    }).is_err() {
                        self.browser_check_rx = None;
                        self.browser_check_retry = Some(Instant::now() + Duration::from_secs(10));
                    }
                }
            }
        }
        let part = self.m.part();
        let pos = self.verse_position();
        if self.fetch_retry.is_some_and(|t| t <= Instant::now()) && self.lines.is_empty() && self.fetch.is_none() {
            self.fetch_retry = None;
            self.requested = false;
        }
        let lookup = self.lookup_snap();
        let new_exact = self.requested && !self.asked_exact && !lookup.album.is_empty() && lookup.end > 0;
        let new_fallback = self.requested && !self.asked_fallback && lookup.end > 0 && !lookup.title.trim().is_empty();
        if self.lyrics && self.music() && self.extras_allowed() && (!self.requested || new_exact || new_fallback) && self.fetch.is_none() && !self.m.title.is_empty() && !self.m.artist.is_empty() && (self.lines.is_empty() || new_exact) {
            self.requested = true;
            let want_exact = !self.asked_exact && !lookup.album.is_empty() && lookup.end > 0;
            let want_primary = !self.asked_primary;
            let want_fallback = !self.asked_fallback && lookup.end > 0 && !lookup.title.trim().is_empty();
            self.asked_exact |= want_exact;
            self.asked_primary |= want_primary;
            self.asked_fallback |= want_fallback;
            self.fetch = Some(request_verses(&lookup, self.lyrics_cancel.clone(), want_exact, want_primary, want_fallback));
        }
        let raw_off = crate::settings::text("lyrics_offset_ms").and_then(|v| v.parse::<i32>().ok());
        if raw_off != self.offset_cfg {
            self.offset_cfg = raw_off;
            let clamped = raw_off.unwrap_or(0).clamp(-5000, 5000);
            if clamped != self.advance_ms {
                self.advance_ms = clamped;
                self.dirty.any = true;
            }
        }
        let mut changed = self.verse_duration != self.m.end;
        self.verse_duration = self.m.end;
        let mut finished = false;
        if let Some(rx) = &self.fetch {
            let mut done = false;
            loop {
                match rx.try_recv() {
                    Ok(candidate) => {
                        // Each provider is bounded; retain alternatives for late or corrected duration metadata.
                        if self.verse_candidates.len() < 200 {
                            self.verse_candidates.push(candidate);
                            changed = true;
                        }
                    },
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => { done = true; break }
                }
            }
            if done { self.fetch = None; finished = true; }
        }
        if changed {
            let selected = choose_verse(&self.verse_candidates,self.m.end as f64/1e7).map(|(i,_)|i);
            if selected != self.verse_selected {
                self.verse_selected = selected;
                self.verse_hover = None; self.verse_hover_boxes.clear(); self.verse_hits.clear(); self.verse_heights.clear();
                let rows = selected.map(|i| add_interludes(self.verse_candidates[i].vocals.clone())).unwrap_or_default();
                self.backing = rows.backing;
                self.opposite = rows.opposite;
                self.lines = rows.rows;
                self.word_tick = -1;
                self.dirty.any = true;
                if let Some(idx) = selected && let Some((kind, ref key, ref payload)) = self.verse_candidates[idx].raw_cache {
                    let (k, p, gen_now) = (key.clone(), payload.clone(), crate::cache::generation());
                    let _ = std::thread::Builder::new().spawn(move || {
                        crate::cache::set_if_gen(kind, &k, &p, gen_now);
                    });
                }
                if !self.lines.is_empty() {
                    let is_word = self.lines.iter().any(|(_, s)| timed_words(s).iter().filter(|w| !w.1.trim().is_empty()).count() >= 2);
                    self.toast(if is_word {
                        tf("Lyrics · word sync", "Letras · por palavra", "Paroles · mot à mot")
                    } else {
                        tf("Lyrics · line sync", "Letras · por linha", "Paroles · ligne par ligne")
                    }.into());
                }
            }
        }
        if finished && self.lyrics && self.music() && self.lines.is_empty() {
            self.fetch_retry = Some(Instant::now() + Duration::from_secs(20));
            self.toast(tf("No synced lyrics", "Sem letras sincronizadas", "Pas de paroles synchronisées").into());
        }
        let line = self.lines.partition_point(|l| l.0 <= pos);
        if self.lyrics && self.line != line {
            self.line = line;
            self.dirty.any = true;
        }
        let shown_part = self.scrub.unwrap_or(part);
        let time = [media::clock((self.m.end as f64 * shown_part) as i64), media::clock(self.m.end)];
        let done = (440.0 * shown_part * 2.0).round() / 2.0;
        if time != self.time || done != self.done { (self.time, self.done, self.dirty.seek) = (time, done, true) }
        self.show_state();
    }

    pub fn show_clock(&mut self) {
        let (mut hour, mut day, mut month) = ([0; 40], [0; 60], [0; 60]);
        let text = unsafe {
            let now = GetLocalTime();
            GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&now), None, Some(&mut hour));
            GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(&now), w!("dddd"), Some(&mut day), None);
            let mut form = [0; 80]; // "24 de dezembro", "December 24": cada idioma tem o seu
            GetLocaleInfoEx(PCWSTR::null(), LOCALE_SMONTHDAY, Some(&mut form));
            GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(&now), PCWSTR(form.as_ptr()), Some(&mut month), None);
            let s = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]);
            [s(&hour), format!("{}, {}", s(&day), s(&month))]
        };
        if self.o().scenery == Scenery::Original && self.image.is_some() {
            let k = self.current_wall_key();
            if !self.wall_key.is_empty() && k != self.wall_key {
                self.wall_key = k;
                self.wall_dirty = true;
                self.dirty.any = true;
            }
        }
        if text != self.clock_text { (self.clock_text, self.dirty.clock) = (text, true) }
    }

    /// Um quadro. mx e my vao de -1 a 1; force 0 = parado. Sem musica, tudo assenta e o desenho para de gastar.
    pub fn step(&mut self, dt: f64, mx: f64, my: f64, force: f64, beat: f64, covered: bool) {
        if self.lyrics && !self.lines.is_empty() {
            let pos = self.verse_position();
            let position = self.lines.partition_point(|r| r.0 <= pos);
            if position != self.line { self.line = position; self.dirty.any = true }
            let state = scroll_focus(&self.lines,position,pos);
            if state != (self.scroll_head,self.scroll_rows,self.shift) {
                (self.scroll_head,self.scroll_rows,self.shift) = state;
                self.dirty.any = true;
            }
            let in_transition = self.line > 0 && pos.saturating_sub(self.lines[self.line-1].0) < 6_500_000;
            let overlapping_backing = self.lines[..self.line].iter().enumerate().rev().take(6)
                .any(|(i,row)| self.backing.get(i).copied().unwrap_or(false) && timed_background_active(&row.1,pos));
            if in_transition || overlapping_backing || self.line > 0 && self.lines[voice_group(&self.lines,self.line)..self.line].iter().any(|r| r.1.trim_start().starts_with('<') || r.1.trim().is_empty()) {
                let tick = pos / 330000;
                if tick != self.word_tick { self.word_tick = tick; self.dirty.any = true }
            }
        }
        let near = |v: f64, to: f64, by: f64| if (to - v).abs() < 0.0008 { to } else { v + (to - v) * by };
        let on = |v: f64| if force > 0.0 { v } else { 0.0 };
        let soft = |s: f64| 1.0 - (-dt * s).exp();
        let play = if self.m.playing && force > 0.0 { 1.0 } else { 0.0 };
        self.force = force;
        let tunnel_want = !covered && force > 0.0 && self.m.playing && self.music() && self.extras_allowed()
            && crate::settings::text("music_tunnel").as_deref() == Some("sim");
        let next_ta = (self.tunnel_alpha + if tunnel_want { dt * 3.0 } else { -dt * 3.5 }).clamp(0.0, 1.0);
        if (next_ta - self.tunnel_alpha).abs() > 0.001 {
            self.tunnel_alpha = next_ta;
            self.dirty.any = true;
        } else {
            self.tunnel_alpha = if tunnel_want { 1.0 } else { 0.0 };
        }
        if self.cover_fade < 1.0 {
            self.cover_fade = (self.cover_fade + dt * 2.2).min(1.0);
            self.dirty.any = true;
        }
        self.live = near(self.live, play, soft(3.2));
        // Derive 3 smooth audio energy bands from the real 34-band spectrum:
        // bass (center kicks/808s), mid (vocals/snare/instruments), high (hi-hats/sparkle).
        let avg = |range: std::ops::Range<usize>| {
            let len = range.len().max(1) as f64;
            range.map(|i| self.spectrum[i] as f64).sum::<f64>() / len
        };
        let (raw_bass, raw_mid, raw_high) = if self.m.playing && force > 0.0 {
            let b = avg(14..20);
            let m = (avg(7..14) + avg(20..27)) * 0.5;
            let h = (avg(0..7) + avg(27..34)) * 0.5;
            (b, m, h)
        } else {
            (0.0, 0.0, 0.0)
        };
        let beat_k = (self.o().beat as f64 / 100.0).clamp(0.0, 1.5) * if self.eco_battery { 0.35 } else { 1.0 };
        self.bass = near(self.bass, raw_bass * beat_k, soft(16.0));
        self.mid = near(self.mid, raw_mid * beat_k, soft(11.0));
        self.high = near(self.high, raw_high * beat_k, soft(14.0));
        // Optional drop shockwave: off by default so quiet tracks never flash or ripple.
        // When enabled, triggers only on genuine quiet-to-loud jumps with a 9 s cooldown.
        let drop_enabled = crate::settings::text("drop_wave").as_deref() == Some("sim");
        let instant_energy = raw_bass * 0.65 + raw_mid * 0.25 + raw_high * 0.10;
        self.drop_cool = (self.drop_cool - dt).max(0.0);
        if drop_enabled && self.m.playing && force > 0.0 && beat_k > 0.05 {
            let rise = instant_energy - self.energy_avg;
            if instant_energy > 1.35 && rise > 0.65 && self.drop_cool <= 0.0 {
                self.drop = (rise * 1.4 * beat_k).clamp(0.45, 0.9);
                self.drop_cool = 9.0;
            }
            let rate = if instant_energy > self.energy_avg { 0.85 } else { 0.2 };
            self.energy_avg += (instant_energy - self.energy_avg) * soft(rate);
        } else {
            self.energy_avg = near(self.energy_avg, 0.0, soft(1.5));
            if !drop_enabled { self.drop = 0.0; }
        }
        self.drop *= (-dt * 4.2).exp();
        if self.drop < 0.005 { self.drop = 0.0 }
        // Music energy gently speeds up shaders, smoke, liquid & tunnel drift.
        if self.live > 0.0 {
            self.t = (self.t + dt * (1.0 + self.mid * 0.45 + self.high * 0.35 + self.drop * 0.85)) % 3600.0;
        }
        (self.x, self.y) = (near(self.x, on(mx), soft(3.2)), near(self.y, on(my), soft(3.2)));
        self.spin = if force > 0.0 { near(self.spin, self.spin_to, soft(4.5)) } else { self.spin_to };
        if self.spin == self.spin_to && self.spin >= 360.0 { self.spin -= 360.0; self.spin_to -= 360.0 }
        let (sway, t) = (force * self.live, self.t);
        let calm_sway = sway.min(1.25);
        let (bass_c, mid_c, high_c) = (self.bass.min(1.0), self.mid.min(1.0), self.high.min(1.0));
        self.tilt = (
            (self.y * 1.8 * force).clamp(-2.8, 2.8) + (t * 0.27).cos() * (0.4 + mid_c * 0.35) * calm_sway + (bass_c * 0.45 + self.drop * 0.8) * calm_sway,
            (self.x * 2.2 * force).clamp(-3.2, 3.2) + (t * 0.32).sin() * (0.55 + high_c * 0.35) * calm_sway,
        );
        self.float = (t * 0.55).sin() * (2.6 + mid_c * 1.4) * calm_sway - (bass_c * 2.2 + self.drop * 4.0) * calm_sway;
        self.turn = 22.0 + self.spin + (t * 0.45).sin() * (1.8 + mid_c * 1.2) * calm_sway;
        self.lift = ((t * 0.7 + 1.0).sin() * 4.0 * sway, (self.spin * PI / 180.0).sin().abs() * 95.0);
        if self.fade < 1.0 {
            self.fade = (self.fade + dt * 1.6).min(1.0);
            self.c = Colors::of_with(mix(self.from, self.to, self.fade), self.to_secondary);
            self.dirty.colors = true;
        }
        let energy = beat.max(self.bass * 0.9 + self.high * 0.2).max(self.drop);
        self.pulse = if force > 0.0 && (self.has_fx() || self.tunnel_alpha > 0.0 || self.veil > 0.0) { energy * (0.65 + force * 0.35).min(1.2) * beat_k } else { 0.0 };
        self.age = (self.age + dt).min(9.0);
        if self.motion_player.image().is_none() && self.motion_start.is_some() && self.m.playing {
            self.motion_play_elapsed += dt;
        }
        if self.live > 0.0 { self.orbit = (self.orbit + dt * 9.0 * (1.0 + self.mid * 0.95 + self.drop * 1.8) * self.o().ring_speed as f64 / 100.0) % 360.0 }
        self.veil = near(self.veil, if covered { 1.0 } else { 0.0 }, if force > 0.0 { soft(3.0) } else { 1.0 });
        self.amp = near(self.amp, play, soft(4.0));
    }

    /// Pinta de novo o que mudou.
    fn prepare(&mut self, gpu: &Gpu) -> Result<()> {
        self.next_word(gpu);
        let d = std::mem::take(&mut self.dirty);
        if self.o().clock == Corner::Hidden { self.clock = None } else if d.clock || d.colors || self.clock.is_none() { self.paint_clock(gpu)? }
        if self.mode == Mode::Land && (d.colors || self.sky.is_none()) { self.paint_land(gpu)? }
        if self.music() && (d.colors || self.shock.is_none()) { self.paint_shock(gpu)? }
        if self.music() && (d.colors || self.aura.is_none()) { self.paint_aura(gpu)? }
        if self.music() && self.has_fx() {
            if self.o().orbs && (d.colors || self.orb.is_none()) { self.paint_orb(gpu)? }
            if self.o().ring && self.ring.is_none() { self.paint_ring(gpu)? }
        }
        if !self.has_panel() { self.panel = None; return Ok(()) }
        let new = self.panel.is_none();
        if new { self.panel = Some(self.make_panel(gpu)?) }
        let p = self.panel.as_ref().unwrap();
        if new || d.colors { self.paint_glass(gpu, p) }
        if new || d.colors || d.bar { self.paint_bar(gpu, p) }
        if new || d.colors || d.text || d.bar { self.paint_text(gpu, p) }
        if new || d.colors || d.wave || (self.amp > 0.001 && self.amp < 0.999) { self.paint_wave(gpu, p) }
        if new || d.seek { self.paint_seek(gpu, p) }
        Ok(())
    }

    // ---------- desenho ----------

    fn rect(&self, x: f64, y: f64, w: f64, h: f64, uv: [f32; 2]) -> [V; 6] {
        let p = |x: f64, y: f64| [(x / self.w * 2.0 - 1.0) as f32, (1.0 - y / self.h * 2.0) as f32, 0.0, 1.0];
        quad([p(x, y), p(x + w, y), p(x + w, y + h), p(x, y + h)], uv)
    }

    fn rect_square(&self, x: f64, y: f64, w: f64, h: f64, tex: &Tex) -> [V; 6] {
        let side = tex.w.min(tex.h).max(1) as f32;
        let (uw, vh) = (side / tex.w.max(1) as f32, side / tex.h.max(1) as f32);
        let (u0, v0) = ((1.0 - uw) * 0.5, (1.0 - vh) * 0.5);
        let p = |x: f64, y: f64| [(x / self.w * 2.0 - 1.0) as f32, (1.0 - y / self.h * 2.0) as f32, 0.0, 1.0];
        quad_uv([p(x, y), p(x + w, y), p(x + w, y + h), p(x, y + h)], u0, v0, u0 + uw, v0 + vh)
    }

    /// Ponto do espaco do painel (origem no centro dele) depois da inclinacao.
    fn lean(&self, p: P3) -> P3 { let p = rot_y(rot_x(p, self.tilt.0), self.tilt.1); [p[0], p[1] + self.float, p[2]] }

    /// Ponto do painel, contado do canto de cima, na tela.
    fn spot(&self, x: f64, y: f64, z: f64) -> (f64, f64) {
        let p = self.lean([x - PW / 2.0, PH / 2.0 - y, z]);
        let k = self.p / (1.0 - p[2] / NEAR);
        (self.centre.0 + p[0] * k, self.centre.1 - p[1] * k)
    }

    fn piece(&self, x: f64, y: f64, w: f64, h: f64, z: f64) -> [V; 6] {
        let p = |x: f64, y: f64| project(self.lean([x - PW / 2.0, PH / 2.0 - y, z]), self.centre, self.p, (self.w, self.h));
        quad([p(x, y), p(x + w, y), p(x + w, y + h), p(x, y + h)], [1.0, 1.0])
    }

    fn stop_motion(&mut self, gpu: &Gpu) {
        self.motion_rx = None;
        self.motion_start = None;
        self.motion_player.show(gpu, None);
        self.art_rx = None;
        self.art_asked = false;
        self.online_pic = None;
        let f = (self.spin_to / 180.0).round() as usize % 2;
        self.faces[f] = self.m.cover.as_ref().and_then(|c| gpu.picture(c).ok());
        self.recolor(false);
        if self.o().scenery == Scenery::Cover { self.scenery(gpu) }
        self.dirty.any = true;
    }

    /// false quando nada mudou desde o ultimo quadro: nada a mostrar.
    pub fn draw(&mut self, gpu: &Gpu, cover: Cover, _background_video: Option<&Tex>, clip_new: bool) -> Result<bool> {
        if self.wall_dirty {
            self.wall_dirty = false;
            if self.o().scenery == Scenery::Original {
                self.scenery(gpu);
            }
        }
        if (!self.animate || !self.extras_allowed()) && (self.motion_player.loading_or_playing() || self.motion_rx.is_some() || self.art_rx.is_some() || self.online_pic.is_some()) {
            self.stop_motion(gpu);
        }
        let covers = match &cover { Cover::None => 0.0, Cover::Clip(_, a) => 1.0 + a, Cover::Behind => 3.0, Cover::Wallpaper => 4.0 };
        if self.animate && self.music() && !self.art_asked && self.extras_allowed() && !self.m.album_by().is_empty() && !self.m.title.is_empty() {
            let (tx, rx) = channel();
            self.art_asked = true;
            self.motion_failed = false;
            self.motion_fallback_started = false;
            self.motion_is_album = false;
            self.art_rx = Some(rx);
            let (motion, answer) = channel();
            self.motion_rx = Some(answer);
            let lookup = self.lookup_snap();
            let mut have_motion = false;
            if let Some(local) = crate::clip::local_motion(&lookup.title, lookup.album_by(), &lookup.album) {
                have_motion = true;
                self.motion_is_album = false;
                let _ = motion.send(crate::clip::MotionEvent::Url(local));
            } else if let Some(cached) = crate::clip::cached_motion(&lookup.title, lookup.album_by(), &lookup.album) {
                have_motion = true;
                self.motion_is_album = !lookup.album.trim().is_empty();
                let _ = motion.send(crate::clip::MotionEvent::Url(cached));
            }
            if !have_motion {
                self.motion_fallback_started = true;
                let primary = motion.clone();
                let current = lookup.clone();
                let cancel = self.track_cancel.clone();
                let _ = std::thread::Builder::new().spawn(move || {
                    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
                    let failure = primary.clone();
                    if crate::clip::apple_album_motion(current.album_by(), &current.album, primary, &cancel).is_err() {
                        let _ = failure.send(crate::clip::MotionEvent::SourceUnavailable);
                    }
                });
            }
            if !have_motion || lookup.cover.is_none() {
                let m = lookup;
                let cancel = self.track_cancel.clone();
                let _ = std::thread::Builder::new().spawn(move || {
                    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
                    let _ = tx.send(crate::clip::artwork(&m.title, &m.artist, &m.album, m.cover.is_some(), motion, cancel).ok());
                });
            }
        }
        if self.motion_player.image().is_some() {
            self.motion_start = None;
            self.motion_play_elapsed = 0.0;
        } else if self.motion_start.is_some() && (self.motion_play_elapsed > 10.0 || !self.motion_player.loading_or_playing()) {
            self.motion_player.show(gpu, None);
            self.motion_start = None;
            self.motion_play_elapsed = 0.0;
            self.motion_failed = true;
            if self.animate && !self.motion_fallback_started && self.extras_allowed() {
                self.motion_fallback_started = true;
                let (motion, answer) = channel();
                self.motion_rx = Some(answer);
                let (tx, rx) = channel();
                self.art_rx = Some(rx);
                let lookup = self.lookup_snap();
                let cancel = self.track_cancel.clone();
                let primary = motion.clone();
                let current = lookup.clone();
                let _ = std::thread::Builder::new().spawn(move || {
                    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
                    if crate::clip::apple_album_motion(current.album_by(), &current.album, primary.clone(), &cancel).is_err() {
                        let _ = primary.send(crate::clip::MotionEvent::SourceUnavailable);
                    }
                });
                let cancel2 = self.track_cancel.clone();
                let _ = std::thread::Builder::new().spawn(move || {
                    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
                    let _ = tx.send(crate::clip::artwork(&lookup.title, &lookup.artist, &lookup.album, lookup.cover.is_some(), motion, cancel2).ok());
                });
            }
        }
        if self.animate && !self.motion_player.loading_or_playing() && let Some(rx) = &self.motion_rx {
            match rx.try_recv() {
                Ok(crate::clip::MotionEvent::Url(url)) => {
                    self.motion_is_album = !url.starts_with("file:///") && !self.m.album.trim().is_empty();
                    self.motion_player.show(gpu, None);
                    self.motion_player.show(gpu, Some(url));
                    self.motion_start = Some(Instant::now());
                    self.motion_play_elapsed = 0.0;
                }
                Ok(crate::clip::MotionEvent::SourceUnavailable) => self.motion_failed = true,
                Err(TryRecvError::Disconnected) => {
                    self.motion_rx = None;
                    self.toast(if self.motion_failed {
                        tf("Motion source unavailable", "Fonte de capa indisponível", "Source pochette indisponible")
                    } else {
                        tf("No motion artwork", "Sem capa animada", "Pas de pochette animée")
                    }.into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.art_rx && let Ok(pic) = rx.try_recv() {
            self.art_rx = None;
            // Never overwrite a real native cover from Spotify/SMTC with a guessed online image.
            if self.animate && self.m.cover.is_none() && let Some(pic) = pic && let Ok(tex) = gpu.picture(&pic) {
                self.online_pic = Some(pic);
                let f = (self.spin_to / 180.0).round() as usize % 2;
                self.faces[f] = Some(tex);
                self.recolor(false);
                if self.o().scenery == Scenery::Cover { self.scenery(gpu) }
                self.dirty.any = true;
            }
        }
        let still = self.dirty.any || self.dirty.colors || self.dirty.text || self.dirty.seek || self.dirty.bar || self.dirty.clock;
        let now: Vec<f32> = [self.x, self.y, if self.live > 0.0 { self.t } else { 0.0 }, self.live, self.spin, self.fade, self.veil, self.pulse, self.amp, self.age.min(0.95), covers].map(|v| v as f32).to_vec();
        let loading_lyrics = self.lyrics && self.extras_allowed() && self.fetch.is_some() && self.lines.is_empty() && self.music();
        let singing = self.lyrics && self.extras_allowed() && !self.lines.is_empty() && self.music();
        if loading_lyrics {
            if self.verse.is_none() { self.verse = Some(gpu.sprite(1200.0, 900.0, self.k, false)?) }
            let pulse = 0.06 + 0.05 * (self.t * 3.2).sin().abs();
            gpu.paint(self.verse.as_ref().unwrap(), |g| {
                for (row, (w, off)) in [(680.0, 0.0), (540.0, 0.6), (760.0, 1.2), (610.0, 1.8), (480.0, 2.4)].into_iter().enumerate() {
                    let a = (pulse + 0.03 * (self.t * 3.2 - off).sin().max(0.0)).min(0.18);
                    g.rect(rc(40.0, 240.0 + row as f64 * 92.0, w, 40.0), 14.0, WHITE, a);
                }
            });
        }
        if singing && (self.dirty.any || self.verse.is_none()) {
            if self.verse.is_none() { self.verse = Some(gpu.sprite(1200.0, 900.0, self.k, false)?) }
            let pos = self.verse_position() as f64;
            let lead = self.scroll_head;
            let first = self.line.saturating_sub(6).min(lead);
            let last = (self.line+6).min(self.lines.len());
            let mut offsets = vec![0.0];
            self.verse_heights.resize(self.lines.len(),None);
            let is_bg = |index:usize| self.backing.get(index).copied().unwrap_or(false);
            let reveal = |i:usize| {
                let row = &self.lines[i];
                let words = timed_words(&row.1);
                let begin = words.first().map_or(row.0,|word|word.0);
                let end = words.last().filter(|word|word.1.is_empty()).map_or_else(
                    || self.lines.get(voice_group_end(&self.lines,i)).map_or(self.m.end,|r|r.0),
                    |word|word.0);
                backing_visibility(begin,end,pos as i64)
            };
            for (index,(row,slot)) in self.lines[first..last].iter().zip(&mut self.verse_heights[first..last]).enumerate() {
                let height = slot.get_or_insert_with(|| {
                let w = timed_words(&row.1);
                let double = if w.is_empty() {
                    gpu.g.words(&row.1,&self.face,50.0,700,Some(59.09),1120.0,2.0).is_some_and(|t|t.height()>65.0)
                } else {
                    let widths: Vec<_> = w.iter().map(|z| gpu.g.words(z.1,&self.face,50.0,700,None,10000.0,1.0).map_or(0.0,|t|t.width)).collect();
                    wrap_vocals(&w,&widths).last().is_some_and(|z|z.1>0)
                };
                    if is_bg(first+index) { if double { 122.0 } else { 78.0 } }
                    else if is_bg(first+index+1) { if double { 126.0 } else { 66.0 } }
                    else if double { 180.0 } else { 120.0 }
                });
                let i = first+index;
                let h = if is_bg(i) { *height*reveal(i).0 }
                    else if is_bg(i+1) && self.lines[i+1].0 == row.0 { *height + 54.0*(1.0-reveal(i + 1).0) }
                    else { *height };
                offsets.push(offsets.last().copied().unwrap()+h);
            }
            let at = |i:usize| offsets[i.saturating_sub(first).min(offsets.len()-1)];
            let advance = at(lead)-at(lead.saturating_sub(self.scroll_rows as usize));
            let mut hits = Vec::new();
            let mut hover_boxes = Vec::new();
            gpu.paint(self.verse.as_ref().unwrap(), |g| {
                for i in first..last {
                    let rel = i as f64 - lead as f64;
                    let lag = rel.abs().min(4.0)*0.045;
                    let progress = ((1.0-self.shift-lag)/(1.0-lag)).clamp(0.0,1.0);
                    let y = 397.0 + at(i)-at(lead) + advance*(1.0-lyric_ease(progress));
                    let row = &self.lines[i];
                    let focus_scale = bloom_scale(&self.lines,i,pos as i64);
                    let words = timed_words(&row.1);
                    let rtl = if words.is_empty() { verse_rtl(&row.1) } else { words.iter().find(|w| w.1.chars().any(char::is_alphabetic)).is_some_and(|w|verse_rtl(w.1)) };
                    let bg = is_bg(i);
                    let base_active = i >= voice_group(&self.lines,self.line) && i < self.line;
                    let dim_fast = crate::settings::text("lyrics_dim_fast").as_deref() == Some("sim");
                    let word_done = dim_fast && !bg && base_active && matches!(words.last(), Some((end_ts, "")) if pos as i64 > *end_ts + 2_500_000);
                    let active = (base_active && !word_done)
                        || bg && timed_background_active(&row.1,pos as i64);
                    let paired = !bg && i > 0 && self.lines[i-1].0 == row.0;
                    let opposite = paired || self.opposite.get(i).copied().unwrap_or(false);
                    let (open,brightness) = if bg { reveal(i) } else { (1.0,1.0) };
                    if brightness <= 0.001 { continue }
                    let y = y - 21.0*(1.0-open);
                    let font = if bg { 35.0*(0.8+0.2*open) } else { 50.0 };
                    let leading = font*1.20;
                    let visual = if bg { rel-1.0 } else { rel };
                    let next_stop = self.lines.get(voice_group_end(&self.lines,i)).map_or(self.m.end,|n| n.0);
                    let stop = if bg { words.last().filter(|word|word.1.is_empty()).map_or(next_stop,|word|word.0.min(self.m.end)) } else { next_stop };
                    if row.1.trim().is_empty() {
                        if active && let Some(next) = self.lines.get(i+1) && next.0-row.0 >= INSTRUMENTAL_MIN {
                            let (group,visibility) = dot_group((pos-row.0 as f64)/1e7,(next.0-row.0) as f64/1e7);
                            if visibility<=0.0 { continue }
                            let fraction = ((pos-row.0 as f64)/(next.0-row.0) as f64).clamp(0.0,1.0);
                            for j in 0..3 {
                                let (scale,lift,opacity) = interlude_dot(fraction,j);
                                let d = 19.0*scale*group;
                                g.rect(rc(40.0+38.0*j as f64-d*0.5,y+30.0+lift*50.0-d*0.5,d,d),d*0.5,WHITE,opacity*visibility);
                            }
                        }
                        continue
                    }
                    if active && brightness >= 0.98 && !words.is_empty() && words[0].0 >= row.0.saturating_sub(5_000_000) && words.last().unwrap().0 <= stop.max(row.0).saturating_add(15_000_000) {
                        let stop = stop.max(words.last().unwrap().0);
                        let measure = |v: &str| g.words(v,&self.face,font,700,None,10000.0,1.0);
                        let widths: Vec<_> = words.iter().map(|w| measure(w.1).map_or(0.0, |t| t.width)).collect();
                        let layout = wrap_vocals(&words,&widths);
                        if layout.last().is_some_and(|v| v.1 < 2) && widths.iter().all(|w| *w <= 1120.0) {
                            let mut extent = [0.0f64;2];
                            for (&(x,n),width) in layout.iter().zip(&widths) { extent[n]=x+width; }
                            if rtl {
                                // Shape each complete run once so Arabic letters stay joined across timing boundaries.
                                for n in 0..=layout.last().unwrap().1 {
                                    let start = layout.partition_point(|p| p.1<n);
                                    let limit = layout.partition_point(|p| p.1<=n);
                                    let run: String = words[start..limit].iter().map(|w| w.1).collect();
                                    let span = extent[n].ceil()+4.0;
                                    let x = if opposite { 40.0 } else { 1160.0-span };
                                    let y = y + n as f64*leading;
                                    let text = g.words(&run,&self.face,font,700,None,span,1.0);
                                    let Some(shape) = text.as_ref() else { continue };
                                    shape.lyric_rtl();

                                    let mut unit = 0u32;
                                    for j in start..limit {
                                        let (stamp,part) = words[j];
                                        let from = shape.caret_x(unit).unwrap_or(span);
                                        unit += part.encode_utf16().count() as u32;
                                        if part.is_empty() { continue }
                                        let to = shape.caret_x(unit).unwrap_or(0.0);
                                        let end = words.get(j+1).map(|w| w.0).unwrap_or(stop);
                                        let f = ((pos-stamp as f64)/(end-stamp).max(1) as f64).clamp(0.0,1.0);
                                        let edge = to;
                                        hits.push((x+from.min(to),y,(from-to).abs(),leading,stamp));
                                        g.clip(rc(x+from.min(edge),y,(from-edge).abs(),80.0),|| {
                                            for d in [1.0,2.0,4.0] {
                                                g.write(&text,x,y-d,WHITE,0.07*vocal_glow(f),false);
                                                g.write(&text,x,y+d,WHITE,0.07*vocal_glow(f),false);
                                            }
                                            g.lyric_sweep(&text,x,y,from,to,f,font,false)
                                        });
                                    }
                                }
                                continue
                            }
                            for (j,(stamp,v)) in words.iter().enumerate() {
                                let (offset,n) = layout[j];
                                let y = y + n as f64*leading;
                                let (x,_) = lyric_bounds(opposite,rtl,extent[n],offset,widths[j],1.0);
                                if !v.is_empty() { hits.push((x,y,widths[j],leading,*stamp)); }
                                let end = words.get(j+1).map(|w| w.0).unwrap_or(stop);
                                let f = ((pos - *stamp as f64)/(end-stamp).max(1) as f64).clamp(0.0,1.0);
                                let (scale,lift) = vocal_pose(f);
                                // Emphasize sustained syllables with a smooth per-letter wave.
                                let letters = v.chars().count();
                                if letters > 1 && letters <= 24 && end-stamp >= 8_000_000 && v.chars().all(|c| c.is_ascii() || ('À'..='ÿ').contains(&c)) {
                                    let natural = v.chars().map(|ch| measure(&ch.to_string()).map_or(0.0,|t|t.width)).sum::<f64>();
                                    let ratio = widths[j]/natural.max(1.0);
                                    let mut cursor = x;
                                    for (idx,ch) in v.chars().enumerate() {
                                        let local = (f*letters as f64-idx as f64).clamp(0.0,1.0);
                                        let wave = (local * std::f64::consts::PI).sin();
                                        let bump = 1.0 + 0.14 * wave;
                                        let label = ch.to_string();
                                        let width = measure(&label).map_or(0.0,|t|t.width);
                                        let glyph = g.words(&label,&self.face,font*bump,700,None,10000.0,1.0);
                                        let offset = -0.025 * wave;
                                        let top = y + font*(0.8*(1.0-bump)+offset);
                                        let glow = vocal_glow(local);
                                        for d in [1.0,2.0,4.0] {
                                            g.write(&glyph,cursor,top-d,WHITE,0.075*glow,true);
                                            g.write(&glyph,cursor,top+d,WHITE,0.075*glow,true);
                                        }
                                        g.lyric_sweep(&glyph,cursor,top,0.0,width*bump,local,font*bump,true);
                                        cursor += width*ratio;
                                    }

                                    continue
                                }
                                let size = font*scale;
                                let text = g.words(v,&self.face,size,700,None,10000.0,1.0);
                                let y = y + lift*font + (font-size)*0.8;
                                { let x = x + widths[j]*(1.0-scale)*0.5;
                                let glow = vocal_glow(f);
                                if glow > 0.0 {
                                    for d in [1.0,2.0,4.0] {
                                        g.write(&text,x,y-d,WHITE,0.07*glow,true);
                                        g.write(&text,x,y+d,WHITE,0.07*glow,true);
                                    }
                                }
                                g.lyric_sweep(&text,x,y,0.0,widths[j]*scale,f,size,true);
                                }

                            }
                            continue
                        }
                    }
                    let clean = if words.is_empty() { row.1.clone() } else { words.iter().map(|w| w.1).collect() };

                    // Inactive line opacity scales smoothly away from the active row.
                    // Upcoming word-timed lines stay at the sweep starting opacity (0.35)
                    // so they never flash bright white before resetting to dim when read.
                    let fade = lyric_ease(progress);
                    let distance = (visual-f64::from(u8::from(paired))+self.scroll_rows*(1.0-fade)).abs();
                    let opacity = if bg { 0.34 } else if rel < 0.0 { 0.46 } else { 0.52 };
                    let hovered = self.verse_hover == Some(i);
                    let upcoming_timed = !active && !words.is_empty() && rel >= 0.0 && !hovered;
                    let alpha = if hovered {
                        brightness
                    } else if upcoming_timed {
                        let base = 0.35 * (1.0 - (distance / 4.5).powi(2)).max(0.0);
                        brightness * base
                    } else {
                        brightness*(opacity + (1.0-opacity)*(1.0-distance).max(0.0)) * (1.0-(distance/4.5).powi(2)).max(0.0)
                    };
                    // Lay out at fixed `font` and `leading`, then apply `focus_scale` as a GPU/2D
                    // transform so words near the right margin never re-wrap mid-animation.
                    let text = g.words(&clean,&self.face,font,700,Some(leading),1120.0,2.0);
                    if rtl && let Some(t) = &text { t.lyric_rtl() }
                    let width = text.as_ref().map_or(0.0,|t|t.width).min(1120.0);
                    let visible_left = if opposite ^ rtl { 1160.0-width } else { 40.0 };
                    // RTL text is drawn at the right edge of its fixed-width layout.
                    let left = if rtl { visible_left - (1120.0-width) } else { visible_left };
                    let text_h = text.as_ref().map_or(leading, |t| t.height());
                    if alpha > 0.06 && text.is_some() {
                        hover_boxes.push((visible_left,y,width,text_h,i));
                        hits.push((visible_left,y,width,text_h,words.first().map_or(row.0,|w|w.0)));
                    }
                    let blur = if hovered { 0.0 } else { (distance-1.0).max(0.0)*1.25 };
                    if blur > 0.05 && g.lyric_blur(&text,left,y,alpha,blur).is_ok() { continue }
                    let anchor = pt(if opposite ^ rtl { 1160.0 } else { 40.0 }, y + text_h * 0.5);
                    let sf = focus_scale as f32;
                    g.moved(Matrix3x2::scale_around(sf, sf, anchor), || {
                        if active && !bg {
                            for d in [1.5, 3.0, 5.0] {
                                let a = 0.055;
                                g.write(&text, left - d, y, WHITE, a, false);
                                g.write(&text, left + d, y, WHITE, a, false);
                                g.write(&text, left, y - d, WHITE, a, false);
                                g.write(&text, left, y + d, WHITE, a, false);
                            }
                        }
                        g.write(&text,left,y,WHITE,alpha,false);
                    });
                }
            });
            self.verse_hover_boxes = hover_boxes;
            self.verse_hits = hits;
        }
        self.prepare(gpu)?;
        if !still && !clip_new && now == self.last && self.age >= 0.95 { return Ok(false) }
        self.last = now;

        let (o, c) = (self.o(), self.c);
        let f = self.force.min(1.6);
        let all = Const { cold: f4(c.a), hot: f4(c.warm), mid: f4(c.m), t: [self.t as f32, self.pulse as f32, (self.x * f) as f32, (self.y * f) as f32], k: [1.0, 0.0, 0.0, 0.0] };
        let k = |a: f64| Const { k: [a as f32, 0.0, 0.0, 0.0], ..all };
        let img = |t: &Tex, v: &[V], a: f64| if a > 0.0 { gpu.draw(Fx::Image, Some(&t.srv), v, &k(a), true) };
        // efeito desenhado menor e depois esticado
        let small = |fx: Fx, map: Option<&ID3D11ShaderResourceView>, part: f64| {
            let (w, h) = (self.low.tex.w, self.low.tex.h);
            let (pw, ph) = (((w as f64 * part) as u32).max(1), ((h as f64 * part) as u32).max(1));
            gpu.begin(Some(&self.low), Some([0.0; 4]), Some((pw, ph)));
            gpu.draw(fx, map, &full([1.0, 1.0]), &all, false);
            [(pw as f32 - 0.5) / w as f32, (ph as f32 - 0.5) / h as f32]
        };
        let smoke = o.clip_smoke as f64 / 100.0 * self.veil;
        // as duas usam o mesmo alvo pequeno: a do fundo entra na tela antes de a outra ser desenhada
        let hidden = matches!(cover, Cover::Behind | Cover::Wallpaper) || matches!(cover, Cover::Clip(_, a) if a >= 1.0);
        let under = match self.mode { _ if hidden => None, Mode::Smoke => Some(small(Fx::Smoke, None, 1.0)), Mode::Liquid => Some(small(Fx::Liquid, self.image.as_ref().map(|i| &i.0.srv), 2.0 / 3.0)), _ => None };
        gpu.begin(None, Some(if matches!(cover, Cover::Behind | Cover::Wallpaper) { [0.0; 4] } else { [0.0, 0.0, 0.0, 1.0] }), None);
        let (dx, dy) = (-self.x * f, -self.y * 0.45 * f);
        if !hidden {
            if let Some(uv) = under { img(&self.low.tex, &full(uv), 1.0) }
            match self.mode {
                Mode::Land => if let Some(sky) = &self.sky {
                    img(&sky.tex, &full([1.0, 1.0]), 1.0);
                    let s = (self.w / 1600.0).max(self.h / 900.0) * 1.1;
                    for (l, depth) in self.land.iter().zip([12.0, 24.0, 46.0]) { img(&l.tex, &self.rect((self.w - 1600.0 * s) / 2.0 + dx * depth, (self.h - 900.0 * s) / 2.0 + dy * depth, 1600.0 * s, 900.0 * s, [1.0, 1.0]), 1.0) }
                },
                Mode::Picture => if let Some((t, x, y, w, h)) = &self.image { img(t, &self.rect(x + dx * 14.0, y + dy * 14.0, *w, *h, [1.0, 1.0]), 1.0) },
                Mode::Solid => gpu.draw(Fx::Flat, None, &full([1.0, 1.0]), &Const { cold: f4(self.solid), ..k(1.0) }, true),
                _ => {}
            }
            if o.dim > 0 { gpu.draw(Fx::Flat, None, &full([1.0, 1.0]), &Const { cold: [0.0; 4], ..k(o.dim as f64 / 100.0) }, true) }
        }
        if matches!(cover,Cover::Wallpaper) && o.dim > 0 {
            gpu.draw(Fx::Flat,None,&full([1.0,1.0]),&Const { cold:[0.0;4], ..k(o.dim as f64/100.0) },true);
        }
        // Native 3D Music Tunnel: opt-in (off by default), full-bleed on ultrawide with cover crossfade.
        let tunnel_on = !matches!(cover, Cover::Behind | Cover::Clip(..)) && self.tunnel_alpha > 0.005;
        if tunnel_on {
            let ta = self.tunnel_alpha;
            let face_idx = (self.spin_to / 180.0).round() as usize % 2;
            let prev_idx = (face_idx + 1) % 2;
            let draw_tunnel_tex = |tex: &Tex, weight: f64| {
                let w = weight * ta;
                if w <= 0.005 { return }
                // Full-bleed background fill prevents hard vertical edges on ultrawide (21:9) displays.
                let cover_scale = (self.w / tex.w.max(1) as f64).max(self.h / tex.h.max(1) as f64) * 1.10;
                let bw = tex.w as f64 * cover_scale;
                let bh = tex.h as f64 * cover_scale;
                img(tex, &self.rect((self.w - bw) / 2.0 + dx * 16.0, (self.h - bh) / 2.0 + dy * 10.0, bw, bh, [1.0, 1.0]), 0.36 * w);

                let phase = (self.t * 0.18).fract();
                let layers = 5usize;
                let base_size = self.w.max(self.h) * 0.80;
                let aspect = (tex.w as f64 / tex.h.max(1) as f64).clamp(0.5, 2.0);
                let strength = (if singing { 0.22 } else { 0.36 }) * w;
                for i in 0..layers {
                    let d = (i as f64 + phase) / layers as f64;
                    let scale = 0.42 + d.powf(1.55) * 1.56 + (self.pulse * 0.07 + self.drop * 0.14) * d;
                    let tw = base_size * scale * aspect.max(1.0);
                    let th = base_size * scale / aspect.min(1.0);
                    let fade_in = (d / 0.30).min(1.0);
                    let fade_out = ((1.0 - d) / 0.34).min(1.0);
                    let alpha = (fade_in * fade_out * strength).clamp(0.0, 1.0);
                    let px = (self.w - tw) / 2.0 + dx * 20.0 * (1.0 - d);
                    let py = (self.h - th) / 2.0 + dy * 14.0 * (1.0 - d);
                    img(tex, &self.rect(px, py, tw, th, [1.0, 1.0]), alpha);
                }
            };
            let current = self.motion_player.image().map(|v| v.0).or(self.faces[face_idx].as_ref());
            let prev = if self.cover_fade < 1.0 { self.faces[prev_idx].as_ref() } else { None };
            if current.is_some() || prev.is_some() {
                gpu.draw(Fx::Flat, None, &full([1.0, 1.0]), &Const { cold: f4(c.d), ..k(ta) }, true);
                if let Some(p_tex) = prev {
                    draw_tunnel_tex(p_tex, 1.0 - self.cover_fade);
                }
                if let Some(c_tex) = current {
                    draw_tunnel_tex(c_tex, if prev.is_some() { self.cover_fade } else { 1.0 });
                }
                // Optional focal center cover behind the lyrics & 3D scene during the Music Tunnel.
                // Keep sub-pixel coordinates (no `.round()`) so beat pulse and parallax glide smoothly.
                if crate::settings::text("tunnel_center").as_deref() != Some("nao") {
                    let cs = self.h * 0.36 + self.pulse * 6.0 + self.drop * 22.0;
                    let cx = (self.w - cs) / 2.0 + dx * 8.0;
                    let cy = (self.h - cs) / 2.0 + dy * 6.0;
                    gpu.draw(Fx::Flat, None, &self.rect(cx - 4.0, cy - 4.0, cs + 8.0, cs + 8.0, [1.0, 1.0]), &Const { cold: f4(c.edge), ..k(0.28 * ta) }, true);
                    let center_a = if singing { 0.80 } else { 0.96 };
                    if let Some(p_tex) = prev {
                        img(p_tex, &self.rect_square(cx, cy, cs, cs, p_tex), center_a * ta * (1.0 - self.cover_fade));
                    }
                    if let Some(c_tex) = current {
                        img(c_tex, &self.rect_square(cx, cy, cs, cs, c_tex), center_a * ta * if prev.is_some() { self.cover_fade } else { 1.0 });
                    }
                }
            }
        }
        if let Cover::Clip(t, a) = &cover {
            let (w, h) = (t.w as f64, t.h as f64);
            let zoom = 1.0 + self.bass * 0.032 + self.drop * 0.045;
            let s = (self.w / w).max(self.h / h) * zoom;
            let px = (self.w - w * s) / 2.0 + dx * (6.0 + self.mid * 10.0) + (self.t * 17.0).sin() * self.drop * 5.0;
            let py = (self.h - h * s) / 2.0 + dy * (4.0 + self.high * 6.0) + (self.t * 23.0).cos() * self.drop * 3.5;
            img(t, &self.rect(px, py, w * s, h * s, [1.0, 1.0]), *a);
        }
        // Subtle reactive corner aura (concert atmosphere on the outer edges only, never hiding the clip center).
        if self.music() && let Some(aura) = &self.aura {
            let glow_l = ((self.bass * 0.24 + self.drop * 0.28) * self.live).clamp(0.0, 0.38);
            let glow_r = ((self.high * 0.22 + self.mid * 0.14 + self.drop * 0.24) * self.live).clamp(0.0, 0.34);
            let sz = self.h * (0.72 + self.bass * 0.18 + self.drop * 0.22);
            if glow_l > 0.01 {
                img(&aura.tex, &self.rect(-sz * 0.45, self.h * 0.12 - sz * 0.2 + dy * 24.0, sz, sz, [1.0, 1.0]), glow_l);
            }
            if glow_r > 0.01 {
                img(&aura.tex, &self.rect(self.w - sz * 0.55, self.h * 0.55 - sz * 0.4 - dy * 24.0, sz, sz, [1.0, 1.0]), glow_r);
            }
        }
        // Expanding drop shockwave ring + brief tasteful accent flash on quiet-to-loud drops.
        if !self.eco_battery && self.drop > 0.01 {
            let p = 1.0 - self.drop;
            if let Some(shock) = &self.shock {
                let r = self.h * (0.30 + p * 0.95);
                let cx = self.w * 0.5 + dx * 10.0;
                let cy = self.h * 0.5 + dy * 8.0;
                img(&shock.tex, &self.rect(cx - r, cy - r, r * 2.0, r * 2.0, [1.0, 1.0]), (self.drop * 0.52).clamp(0.0, 0.52));
            }
            gpu.draw(Fx::Flat, None, &full([1.0, 1.0]), &Const { cold: f4(c.a), ..k(self.drop * 0.09) }, true);
        }
        // Subtle clip veil & edge fog reacting to bass/highs without hiding the video.
        if self.veil > 0.0 {
            let v = self.veil;
            let tint_a = (v * o.clip_tint as f64 / 100.0 * (0.7 + 0.45 * self.bass + 0.25 * self.high)).clamp(0.0, 0.85);
            let vig_a = (v * (o.clip_dim as f64 / 75.0).min(0.65)) as f32;
            gpu.draw(Fx::Veil, None, &full([1.0, 1.0]), &Const { k: [1.0, (v * o.clip_dim as f64 / 100.0) as f32, tint_a as f32, vig_a], ..all }, true);
            if smoke > 0.0 {
                let uv = small(Fx::Fog, None, 2.0 / 3.0);
                gpu.begin(None, None, None);
                img(&self.low.tex, &full(uv), (smoke * (0.75 + 0.35 * self.bass + 0.2 * self.high)).min(0.65));
            }
        }
        if (singing || loading_lyrics) && let Some(s) = &self.verse {
            let (x,top,scale) = self.verse_rect();
            let dim_a = if matches!(cover, Cover::Clip(..) | Cover::Behind) { 0.08 } else { 0.20 };
            gpu.draw(Fx::Flat,None,&full([1.0,1.0]),&Const { cold:[0.0;4], ..k(dim_a) },true);
            img(&s.tex,&self.rect(x,top,1200.0*scale,900.0*scale,[1.0,1.0]),1.0);
        } else if self.music() && self.has_fx() { self.draw_hero(gpu, &all) }
        if let Some(p) = &self.panel { self.draw_panel(gpu, p, &all, self.motion_player.image().map(|v| v.0)) }
        if !(singing || loading_lyrics) && let Some((s, w, h)) = &self.clock {
            let z = self.k * o.clock_size as f64 / 100.0;
            let (w, h, edge) = (w * z, h * z, 64.0 * self.k);
            let (right, low) = (matches!(o.clock, Corner::LowRight | Corner::TopRight), matches!(o.clock, Corner::LowRight | Corner::LowLeft));
            let (x, y) = (if right { self.w - edge - w } else { edge }, if low { self.h - BAR * self.k - edge - h } else { edge });
            img(&s.tex, &self.rect(x.round(), y.round(), s.tex.w as f64, s.tex.h as f64, [1.0, 1.0]), 1.0);
        }
        Ok(true)
    }

    /// Nome da musica com o efeito, um anel 3D girando por tras e pela frente dele e esferas soltas em volta.
    fn draw_hero(&self, gpu: &Gpu, all: &Const) {
        let (o, t, n, force, sway) = (self.o(), self.t, self.n, self.force, self.force * self.live);
        let come = 1.0 - (1.0 - (self.age / 0.9).min(1.0)).powi(3);
        let glow = 0.35 + 0.65 * come;
        let at = (self.hero_at.0 + self.x * 12.0 * force, self.hero_at.1 + ((t * 0.5).sin() * 6.0 * sway + (1.0 - come) * 26.0 + self.y * 6.0 * force) * self.k);
        let mid = (at.0 + HERO.0 / 2.0 * n, at.1 + HERO.1 / 2.0 * n);
        let mut ring = vec![];
        if let (true, Some(_)) = (o.ring, &self.ring) {
            let (ax, ay) = (10.5 + self.y * 3.0 * force.min(1.0) + (t * 0.4).sin() * 1.2 * sway, self.x * 6.0 * force);
            let v = |i: usize, s: f64| {
                let a = 2.0 * PI * i as f64 / 96.0;
                let p = rot_y(rot_x(rot_y([640.0 * a.sin(), s * 27.0, 640.0 * a.cos()], -self.orbit), ax), ay);
                V { p: project(p, mid, n, (self.w, self.h)), uv: [i as f32 / 96.0, if s > 0.0 { 0.0 } else { 1.0 }], e: p[2] as f32 }
            };
            for i in 0..96 { let q = [v(i, 1.0), v(i, -1.0), v(i + 1, 1.0), v(i + 1, -1.0)]; ring.extend([0, 1, 3, 0, 3, 2].map(|j| q[j])) }
        }
        let half = |side: f32, light: f64| if let Some(r) = &self.ring { gpu.draw(Fx::Image, Some(&r.tex.srv), &ring, &Const { k: [(light * glow) as f32, side, 0.0, 0.0], ..*all }, true) };
        half(-1.0, 0.5);
        if let Some(w) = &self.word {
            let (kx, ky) = (((t * 0.3).sin() * 0.8 * sway).to_radians().tan(), (self.x * 1.6 * force).to_radians().tan());
            let (hw, hh) = (HERO.0 / 2.0 * n, HERO.1 / 2.0 * n);
            let p = |x: f64, y: f64| { let (x, y) = (mid.0 + x + y * kx, mid.1 + y + x * ky); [(x / self.w * 2.0 - 1.0) as f32, (1.0 - y / self.h * 2.0) as f32, 0.0, 1.0] };
            gpu.draw(LOOKS[self.look].1, Some(&w.srv), &quad([p(-hw, -hh), p(hw, -hh), p(hw, hh), p(-hw, hh)], [1.0, 1.0]), &Const { k: [(come * glow) as f32, 0.0, 0.0, 0.0], ..*all }, true);
        }
        half(1.0, 1.0);
        if let (true, Some(s)) = (o.orbs, &self.orb) {
            for (idx, [x, y, size, speed, reach, depth]) in ORBS.into_iter().enumerate() {
                let react = match idx % 3 { 0 => self.bass, 1 => self.mid, _ => self.high };
                let sz = size * (1.0 + react * 0.28);
                let (mx, my) = (self.x * depth * force + (t * speed * 0.7).cos() * self.high * 14.0, (t * speed + depth).sin() * (reach + react * 16.0) + self.y * depth * force);
                gpu.draw(Fx::Image, Some(&s.tex.srv), &self.rect(at.0 + (x - sz + mx) * n, at.1 + (y - sz + my) * n, sz * 2.0 * n, sz * 2.0 * n, [1.0, 1.0]), &Const { k: [(glow * (0.85 + 0.25 * react)).min(1.0) as f32, 0.0, 0.0, 0.0], ..*all }, true);
            }
        }
    }

    fn draw_panel(&self, gpu: &Gpu, p: &Panel, all: &Const, art_video: Option<&Tex>) {
        // o bloco da capa primeiro, a parte, para as bordas sairem lisas
        let m = |q: P3| { let q = rot_y(rot_x(q, 3.0), self.turn); self.lean([q[0] * 0.86 - 244.0, q[1] * 0.86 + self.lift.0, q[2] * 0.86 + 60.0 + self.lift.1]) };
        let side = p.cube.tex.w as f64;
        let c = m([0.0; 3]);
        let z = self.p / (1.0 - c[2] / NEAR);
        let corner = ((self.centre.0 + c[0] * z - side / 2.0).round(), (self.centre.1 - c[1] * z - side / 2.0).round());
        let v = |q: P3, uv: [f64; 2]| V { p: project(m(q), (self.centre.0 - corner.0, self.centre.1 - corner.1), self.p, (side, side)), uv: uv.map(|v| v as f32), e: 0.0 };
        let rim: Vec<(f64, f64)> = [(1.0, 1.0, 0), (-1.0, 1.0, 90), (-1.0, -1.0, 180), (1.0, -1.0, 270)].into_iter().flat_map(|(x, y, from)| (0..=10).map(move |i| { let a = ((from + i * 9) as f64).to_radians(); (x * 124.0 + 28.0 * a.cos(), y * 124.0 + 28.0 * a.sin()) })).collect();
        let n = rim.len();
        // so o que esta de frente para a camera; num bloco convexo isso basta
        let front = |t: &[V; 3]| { let q = t.map(|v| (v.p[0] / v.p[3], v.p[1] / v.p[3])); (q[1].0 - q[0].0) * (q[2].1 - q[0].1) - (q[2].0 - q[0].0) * (q[1].1 - q[0].1) > 0.0 };
        gpu.begin(Some(&p.cube), Some([0.0; 4]), None);
        let mut tri = vec![];
        for i in 0..n {
            let (a, b) = (rim[i], rim[(i + 1) % n]);
            let q = [[a.0, a.1, 27.0], [a.0, a.1, -27.0], [b.0, b.1, -27.0], [b.0, b.1, 27.0]].map(|q| v(q, [0.0, 0.0]));
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] { if front(&t) { tri.extend(t) } }
        }
        gpu.draw(Fx::Flat, None, &tri, &Const { cold: f4(self.c.edge), ..*all }, true);
        for (f, dir) in [(0, 1.0), (1, -1.0)] {
            tri.clear();
            let q = |p: (f64, f64)| v([p.0 * dir, p.1, 27.0 * dir], [0.5 + p.0 / 304.0, 0.5 - p.1 / 304.0]);
            for i in 0..n { let t = [q((0.0, 0.0)), q(rim[i]), q(rim[(i + 1) % n])]; if front(&t) { tri.extend(t) } }
            let img = art_video.filter(|_| self.animate && f == (self.spin_to/180.0).round() as usize % 2).or(self.faces[f].as_ref());
            let cut = img.map_or([1.0, 1.0], |t| { let s = t.w.min(t.h) as f32; [s / t.w as f32, s / t.h as f32] });
            gpu.draw(Fx::Face, img.map(|t| &t.srv), &tri, &Const { mid: f4(self.c.d), k: [1.0, if img.is_some() { 1.0 } else { 0.0 }, cut[0], cut[1]], ..*all }, true);
        }
        gpu.end(&p.cube);
        gpu.begin(None, None, None);

        // de tras para a frente
        let put = |s: &Sprite, x: f64, y: f64, w: f64, h: f64, z: f64| gpu.draw(Fx::Image, Some(&s.tex.srv), &self.piece(x - PAD, y - PAD, w + 2.0 * PAD, h + 2.0 * PAD, z), all, true);
        gpu.draw(Fx::Image, Some(&p.shadow.tex.srv), &self.piece(-40.0, 40.0, PW + 80.0, PH + 60.0, -70.0), all, true);
        put(&p.back, 0.0, 0.0, PW, PH, -34.0);
        put(&p.glass, 0.0, 0.0, PW, PH, 0.0);
        // margem de 56 dos lados e 44 em cima e embaixo; capa e controles com o mesmo respiro
        put(&p.text, X, 44.0, 440.0, 134.0, 52.0);
        put(&p.wave, X, 150.0, 440.0, 120.0, 44.0);
        put(&p.seek, X, 246.0, 440.0, 62.0, 40.0);
        put(&p.bar, X, 316.0, 440.0, 88.0, 50.0);
        gpu.draw(Fx::Image, Some(&p.cube.tex.srv), &self.rect(corner.0, corner.1, side, side, [1.0, 1.0]), all, true);
    }

    // ---------- mouse ----------

    pub fn toggle_at(&mut self, gpu: &Gpu, (x,y): (f64,f64)) -> bool {
        let (u,v) = self.spot(198.0, 223.0, 60.0);
        let (a,b) = self.spot(X + 407.0, 58.0, 52.0);
        if (x-u).abs() < 130.0*self.p && (y-v).abs() < 132.0*self.p {
            self.animate = !self.animate;
            self.motion_cfg = self.animate;
            if !self.animate {
                self.stop_motion(gpu);
            }
            self.dirty.any = true;
            crate::settings::set("art_motion", Some(if self.animate { "sim" } else { "nao" }));
            self.toast(if self.animate {
                tf("Motion artwork ON", "Capa animada ligada", "Pochette animée activée")
            } else {
                tf("Motion artwork OFF", "Capa animada desligada", "Pochette animée coupée")
            }.into());
        } else if (x-a).abs() < 26.0*self.p && (y-b).abs() < 30.0*self.p {
            // 3-way view cycle: Lyrics -> 3D Title -> Clean (panel only) -> Lyrics.
            let next_fx = if self.saved_fx == TitleFx::Off { TitleFx::Every } else { self.saved_fx };
            let msg = if self.lyrics {
                // Step 2: Lyrics OFF, 3D Title ON.
                self.lyrics = false;
                self.lyrics_cfg = false;
                self.lyrics_cancel.store(true, Relaxed);
                self.lyrics_cancel = Arc::new(AtomicBool::new(false));
                self.fetch = None;
                self.verse_hits.clear();
                self.verse_hover = None;
                self.verse_hover_boxes.clear();
                let mut d = self.o().clone();
                d.fx = next_fx;
                next_fx.save();
                crate::settings::set("lyrics", Some("nao"));
                self.apply(gpu, d);
                tf("3D title ON", "Título 3D ligado", "Titre 3D activé")
            } else if self.has_fx() {
                // Step 3: 3D Title OFF -> Clean (panel only).
                let mut d = self.o().clone();
                if d.fx != TitleFx::Off { self.saved_fx = d.fx; }
                d.fx = TitleFx::Off;
                TitleFx::Off.save();
                self.apply(gpu, d);
                tf("Panel only", "Apenas painel", "Panneau seul")
            } else {
                // Step 1: Lyrics ON.
                self.lyrics = true;
                self.lyrics_cfg = true;
                if self.lines.is_empty() && self.fetch.is_none() { self.requested = false }
                crate::settings::set("lyrics", Some("sim"));
                self.scroll_head = 0;
                self.scroll_rows = 0.0;
                self.shift = 0.0;
                self.line = 0;
                if self.lines.is_empty() {
                    tf("Lyrics · Searching", "Letras · Buscando", "Paroles · Recherche")
                } else {
                    tf("Lyrics ON", "Letras ligadas", "Paroles activées")
                }
            };
            self.dirty.text = true;
            self.show_time();
            self.dirty.any = true;
            self.toast(msg.into());
        } else { return false }
        true
    }

    fn button(&self, x: f64, y: f64) -> Hit {
        if !self.has_panel() { return Hit::None }
        for (hit, bx, size) in BUTTONS {
            let (y0, y1) = (316.0 + 44.0 - size / 2.0, 316.0 + 44.0 + size / 2.0);
            let (a, b) = (self.spot(X + bx, y0, 50.0), self.spot(X + bx + size, y1, 50.0));
            if x >= a.0 && x <= b.0 && y >= a.1 && y <= b.1 && state(&self.m, hit).1 { return hit }
        }
        Hit::None
    }

    /// true quando ha algo para clicar embaixo do ponteiro.
    pub fn hover(&mut self, p: Option<(f64, f64)>) -> bool {
        let next = p.and_then(|v|self.verse_local(v)).and_then(|(u,v)| {
            self.verse_hover_boxes.iter().rev().find(|&&(x,y,w,h,_)|u>=x && u<x+w && v>=y && v<y+h).map(|h| h.4)
        });
        if next != self.verse_hover { self.verse_hover = next; self.dirty.any = true; }
        let hit = p.map_or(Hit::None, |(x, y)| if self.has_panel() { self.button(x, y) } else { Hit::None });
        if hit != self.hot { (self.hot, self.dirty.bar) = (hit, true) }
        hit != Hit::None || p.is_some_and(|p| self.target(p).is_some())
    }

    fn verse_rect(&self) -> (f64,f64,f64) {
        fit_verses(self.w,self.h,self.has_panel().then(||self.area()))
    }

    // Hit-test pointer coordinates against rendered lyric bounds in texture space.
    fn verse_local(&self, (x,y): (f64,f64)) -> Option<(f64,f64)> {
        if !self.lyrics || !self.music() || self.lines.is_empty() || self.m.end <= 0 || !self.m.can_seek { return None }
        let (l,t,r,b) = self.area();
        if self.has_panel() && x>=l && x<=r && y>=t && y<=b { return None }
        let (left,top,k) = self.verse_rect();
        if k<=0.0 { return None }
        let (u,v) = ((x-left)/k,(y-top)/k);
        if !(0.0..1200.0).contains(&u) || !(0.0..900.0).contains(&v) { return None }
        Some((u,v))
    }

    pub fn verse_target(&self, point: (f64,f64)) -> Option<Do> {
        let (u,v) = self.verse_local(point)?;
        let (_,_,_,_,stamp) = self.verse_hits.iter().rev().find(|&&(a,b,w,h,_)| u>=a && u<a+w && v>=b && v<b+h)?;
        let ticks = stamp.saturating_sub(i64::from(self.advance_ms)*10_000).clamp(0,self.m.end);
        Some(Do::Seek(ticks as f64/self.m.end as f64))
    }

    /// Horizontal seek fraction (0.0..=1.0) ignoring vertical drift while scrubbing.
    pub fn seek_x(&self, x: f64) -> f64 {
        let (a, b) = (self.spot(X, 264.0, 40.0), self.spot(X + 440.0, 264.0, 40.0));
        ((x - a.0) / (b.0 - a.0).max(1.0)).clamp(0.0, 1.0)
    }

    /// Fraction (0.0..=1.0) along the seek bar at screen point `(x, y)` if inside the bar hit zone.
    pub fn seek_at(&self, (x, y): (f64, f64)) -> Option<f64> {
        if !self.has_panel() || !self.m.can_seek || self.m.end <= 0 { return None }
        let (a, b) = (self.spot(X - 8.0, 254.0, 40.0), self.spot(X + 448.0, 292.0, 40.0));
        (x >= a.0 && x <= b.0 && y >= a.1 && y <= b.1).then(|| self.seek_x(x))
    }

    pub fn target(&self, (x, y): (f64, f64)) -> Option<Do> {
        if let Some(action) = self.verse_target((x,y)) { return Some(action) }
        match self.button(x, y) { Hit::Shuffle => return Some(Do::Shuffle), Hit::Prev => return Some(Do::Prev), Hit::Play => return Some(Do::Toggle), Hit::Next => return Some(Do::Next), Hit::Repeat => return Some(Do::Repeat), _ => {} }
        self.seek_at((x, y)).map(Do::Seek)
    }

    /// Onde cada controle aparece na tela, para o teste clicar no lugar certo.
    #[cfg(debug_assertions)]
    pub fn spots(&self) -> String {
        let mut s: Vec<String> = BUTTONS.iter().map(|(h, x, z)| { let p = self.spot(X + x + z / 2.0, 360.0, 50.0); format!("{h:?}={:.0},{:.0}", p.0, p.1) }).collect();
        let p = self.spot(X + 330.0, 267.0, 40.0);
        s.push(format!("Seek={:.0},{:.0}", p.0, p.1));
        s.join(";")
    }
}

/// Aceso e disponivel agora.
fn state(m: &Snap, hit: Hit) -> (bool, bool) {
    match hit { Hit::Shuffle => (m.shuffle, m.can_shuffle), Hit::Repeat => (m.repeat != Repeat::Off, m.can_repeat), Hit::Prev => (false, m.can_prev), Hit::Next => (false, m.can_next), _ => (false, true) }
}

/// Camera a 1500 do plano, olhando para "at"; s = pixels por unidade no plano.
fn project(p: P3, at: (f64, f64), s: f64, size: (f64, f64)) -> [f32; 4] {
    let w = 1.0 - p[2] / NEAR;
    [((at.0 * w + p[0] * s) / size.0 * 2.0 - w) as f32, (w - (at.1 * w - p[1] * s) / size.1 * 2.0) as f32, 0.0, w as f32]
}

fn reg(key: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut b = [0u16; 520];
    let mut n = size_of_val(&b) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()? };
    Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]))
}

#[cfg(test)]
#[test]
#[ignore = "requires Windows Direct3D and a desktop session"]
fn render_lyric_frames() -> Result<()> {
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None,windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let gpu = Gpu::new(1920,1080)?;
    let blur_test = gpu.sprite(300.0,100.0,1.0,false)?;
    let mut scene = Scene::new(&gpu)?;
    let sample = |sigma: f64| -> Result<(usize,u8)> {
        let mut painted = false;
        gpu.paint(&blur_test,|g| {
            let t = g.words("Test","Segoe UI",40.0,700,None,260.0,1.0);
            painted = g.lyric_blur(&t,10.0,10.0,1.0,sigma).is_ok();
        });
        assert!(painted);
        gpu.begin(None,Some([0.0;4]),None);
        gpu.draw(Fx::Image,Some(&blur_test.tex.srv),&scene.rect(0.0,0.0,300.0,100.0,[1.0,1.0]),
            &Const { cold:[0.0;4],hot:[0.0;4],mid:[0.0;4],t:[0.0;4],k:[1.0,0.0,0.0,0.0] },true);
        let img = gpu.photo()?;
        let channel = img.px.chunks_exact(4).map(|p|p[0]);
        Ok((channel.clone().filter(|c| *c>4).count(),channel.max().unwrap()))
    };
    let sharp = sample(0.0)?;
    let soft = sample(3.0)?;
    assert!(sharp.0>100 && soft.0>sharp.0 && soft.1<sharp.1,"{sharp:?} {soft:?}");
    scene.apply(&gpu,Design::load());
    scene.move_to((960.0,540.0));
    let rtl = gpu.g.words("العربية",&scene.face,50.0,700,None,1120.0,1.0).unwrap();
    rtl.lyric_rtl();
    assert!(rtl.caret_x(0).unwrap() > rtl.caret_x(2).unwrap());
    assert!(rtl.caret_x(2).unwrap() > rtl.caret_x(7).unwrap());
    scene.requested = true;
    scene.animate = false;
    scene.lyrics = true;
    // Simulate results arriving before duration, then the player correcting metadata.
    let mut unknown = Snap::visual_fixture(0);
    unknown.end = 0;
    scene.m = Arc::new(unknown);
    let (early, answers) = channel();
    scene.fetch = Some(answers);
    let mut first: VerseCandidate = lyric_lines("[00:01]First\n[00:04]First again").into();
    first.duration = 15.0;
    let mut second: VerseCandidate = lyric_lines("[00:01]Second\n[00:04]Second again").into();
    second.duration = 10.0;
    early.send(first).unwrap();
    early.send(second).unwrap();
    drop(early);
    scene.show_time();
    assert_eq!(scene.lines[0].1,"First");
    scene.m = Arc::new(Snap::visual_fixture(0));
    scene.show_time();
    assert_eq!(scene.lines[0].1,"Second");
    let mut corrected = Snap::visual_fixture(0);
    corrected.end = 150_000_000;
    scene.m = Arc::new(corrected);
    scene.show_time();
    assert_eq!(scene.lines[0].1,"First");
    scene.verse_candidates.clear(); scene.verse_selected = None; scene.verse_duration = -1; scene.lines.clear();
    scene.m = Arc::new(Snap::visual_fixture(0));
    let (reply,answers) = channel();
    scene.fetch = Some(answers);
    reply.send(lyric_lines("[00:01]A\n[00:04]B\n[00:06]C").into()).unwrap();
    scene.show_time();
    assert_eq!(scene.lines.len(),3);
    let rich = crate::ttml::voices(r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
    <p begin="1s" end="3s"><span begin="1s" end="2s">Alpha </span><span begin="2s" end="3s">Beta</span></p>
    <p begin="4s" end="6s">אבג<span ttm:role="x-bg"><span begin="4s" end="5s">ال</span><span begin="5s" end="6s">عربية</span></span></p>
    <p begin="6s" end="9s"><span begin="6s" end="7s">Alpha Beta Gamma Delta Epsilon Zeta Eta Theta </span><span begin="7s" end="9s">Iota Kappa Lambda Mu Nu Xi</span></p>
    </div></body></tt>"#)?;
    reply.send(VerseCandidate { vocals:rich.clone(),duration:10.0,album_fit:0,raw_cache:None }).unwrap();
    reply.send(lyric_lines("[00:01]A\n[00:04]B\n[00:06]C").into()).unwrap();
    drop(reply);
    scene.show_time();
    assert_eq!(scene.lines,rich.rows);
    assert_eq!(scene.backing,[false,false,true,false]);
    assert!(scene.fetch.is_none());
    struct RestoreOffset(Option<String>);
    impl Drop for RestoreOffset {
        fn drop(&mut self) { crate::settings::set("lyrics_offset_ms", self.0.as_deref()); }
    }
    let _restore_offset = RestoreOffset(crate::settings::text("lyrics_offset_ms"));
    scene.m = Arc::new(Snap::visual_fixture(39900000));
    assert!(scene.adjust_sync(1));
    assert_eq!(scene.line,3);
    assert!(scene.adjust_sync(-1));
    assert_eq!(scene.line,1);
    let mut previous = Vec::new();
    for pos in [15000000,25000000,36250000,43000000,46000000,65000000] {
        scene.m = Arc::new(Snap::visual_fixture(pos));
        scene.show_time();
        scene.step(0.03,0.0,0.0,0.0,0.0,false);
        scene.dirty.any = true;
        assert!(scene.draw(&gpu,Cover::None,None,true)?);
        assert!(scene.verse.is_some());
        if pos == 15000000 || pos == 65000000 {
            assert!(!scene.verse_hits.iter().any(|r| r.4==50000000));
        }
        if pos == 46000000 {
            assert_eq!(scene.verse_heights[1],Some(66.0));
            assert_eq!(scene.verse_heights[2],Some(78.0));
            assert!(scene.verse_hits.iter().any(|r| r.4==50000000 && r.3<45.0));
        }
        if pos == 15000000 {
            let (x,y,scale) = scene.verse_rect();
            let &(a,b,w,h,_) = scene.verse_hits.iter().find(|p|p.4==20000000).unwrap();
            let pixel = (x+(a+w*0.5)*scale,y+(b+h*0.5)*scale);
            assert!(matches!(scene.verse_target(pixel),Some(Do::Seek(v)) if (v-0.2).abs()<0.00001));
            assert!(scene.verse_target((x+2.0,y+2.0)).is_none());
            let &(l,t,w,h,idx) = scene.verse_hover_boxes.iter().find(|v|v.4==1).unwrap();
            let point = (x+(l+w*0.5)*scale,y+(t+h*0.5)*scale);
            let before = gpu.photo()?;
            assert!(scene.hover(Some(point)),"point={point:?} panel={:?} boxes={:?}",scene.area(),scene.verse_hover_boxes);
            assert_eq!(scene.verse_hover,Some(idx));
            assert!(scene.draw(&gpu,Cover::None,None,false)?);
            let after = gpu.photo()?;
            let lit = |pic: &Pic| pic.px.chunks_exact(1920*4).skip((y+t*scale) as usize).take((h*scale) as usize)
                .flat_map(|r| r[((x+l*scale) as usize)*4..((x+(l+w)*scale) as usize)*4].chunks_exact(4))
                .map(|px| px[0].min(px[1]).min(px[2]) as u64).sum::<u64>();
            assert!(lit(&after)>lit(&before));
            scene.hover(None);
            assert!(scene.verse_hover.is_none());
            scene.advance_ms = 100;
            assert!(matches!(scene.target(pixel),Some(Do::Seek(v)) if (v-0.19).abs()<0.00001));
            scene.advance_ms = 0;
            scene.lyrics = false;
            assert!(scene.verse_target(pixel).is_none());
            scene.lyrics = true;
        }
        let pic = gpu.photo()?;
        let panel: Vec<_> = pic.px.chunks_exact(1920*4).skip(240).take(550).flat_map(|r| r[300*4..1600*4].chunks_exact(4).map(|p| p[0].min(p[1]).min(p[2]))).collect();
        assert!(panel.iter().filter(|v| **v > 190).count() > 100,"missing text {pos}");
        assert_ne!(panel,previous);
        previous = panel;
    }
    scene.lines = add_interludes(lyric_lines("[00:04]A\n[00:05]B").into()).rows;
    scene.verse_heights.clear();
    scene.backing.clear();
    scene.m = Arc::new(Snap::visual_fixture(20000000));
    scene.show_time();
    scene.step(0.03,0.0,0.0,0.0,0.0,false);
    scene.dirty.any = true;
    assert!(scene.draw(&gpu,Cover::None,None,true)?);
    let (left,top,k) = scene.verse_rect();
    let pic = gpu.photo()?;
    for j in 0..3 {
        let x = (left+k*(40.0+38.0*j as f64)) as usize;
        let y = (top+k*427.0) as usize;
        let dots = pic.px.chunks_exact(1920*4).skip(y-15).take(30).flat_map(|r|r[4*(x-13)..4*(x+13)].chunks_exact(4)).filter(|p| p[0].min(p[1]).min(p[2]) > 75).count();
        assert!(dots>8,"missing interlude dot {j}");
    }
    scene.lyrics = false;
    let mut m = Snap::visual_fixture(0);
    m.album = "Album".into();
    scene.show_media(&gpu,Arc::new(m.clone()),true);
    let (_tx,rx) = channel();
    scene.motion_rx = Some(rx);
    scene.art_asked = true;
    scene.motion_is_album = true;
    m.title = "Another".into();
    scene.show_media(&gpu,Arc::new(m.clone()),true);
    assert!(scene.motion_rx.is_some() && scene.art_asked);
    // Track-specific local motion must NOT leak across songs of the same album.
    scene.motion_is_album = false;
    m.title = "Third".into();
    scene.show_media(&gpu,Arc::new(m.clone()),true);
    assert!(scene.motion_rx.is_none() && !scene.art_asked, "track-scoped motion leaked across album");
    let (_tx2,rx2) = channel();
    scene.motion_rx = Some(rx2);
    scene.art_asked = true;
    scene.motion_is_album = true;
    scene.lines = lyric_lines("[00:01]old\n[00:02]old");
    m.album = "Another release".into();
    scene.show_media(&gpu,Arc::new(m),true);
    assert!(scene.motion_rx.is_none() && !scene.art_asked);
    assert!(scene.lines.is_empty(),"lyrics from the prior album must be cleared");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "requires Windows Direct3D and a desktop session"]
fn singer_alignment_renders() -> Result<()> {
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None,windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let gpu = Gpu::new(1920,1080)?;
    let mut scene = Scene::new(&gpu)?;
    let mut design = Design::load();
    design.panel = false;
    scene.apply(&gpu,design);
    scene.requested = true;
    scene.animate = false;
    scene.lyrics = true;
    scene.m = Arc::new(Snap::visual_fixture(15_000_000));
    for (text,opposite,right) in [("Synthetic voice",false,false),("Synthetic voice",true,true),
        ("صوت تجريبي",false,true),("صوت تجريبي",true,false)] {
        scene.lines = vec![(10_000_000,text.into()),(50_000_000,"Next".into())];
        scene.backing = vec![false,false];
        scene.opposite = vec![opposite,false];
        scene.verse_heights.clear();
        scene.verse_hover = None;
        scene.show_time();
        scene.step(0.03,0.0,0.0,0.0,0.0,false);
        scene.dirty.any = true;
        assert!(scene.draw(&gpu,Cover::None,None,true)?);
        let &(x,y,w,h,_) = scene.verse_hits.iter().find(|r|r.4==10_000_000).expect("first lyric hit box");
        assert!(if right { x+w>1100.0 } else { x<80.0 },"text={text} opposite={opposite} box={x},{y},{w},{h}");
        let (left,top,k) = scene.verse_rect();
        let point=(left+(x+w/2.0)*k,top+(y+h/2.0)*k);
        assert!(matches!(scene.verse_target(point),Some(Do::Seek(v)) if (v-0.1).abs()<0.00001));
        let pic = gpu.photo()?;
        let x0=(left+x*k).max(0.0) as usize;
        let x1=(left+(x+w)*k).min(1919.0) as usize;
        let y0=(top+y*k).max(0.0) as usize;
        let y1=(top+(y+h)*k).min(1079.0) as usize;
        let bright=pic.px.chunks_exact(1920*4).skip(y0).take(y1-y0)
            .flat_map(|row|row[4*x0..4*x1].chunks_exact(4))
            .filter(|px| px[0].min(px[1]).min(px[2]) > 160).count();
        assert!(bright>20,"missing rendered glyphs for {text}, opposite={opposite}: {bright}");
    }
    scene.lines = vec![(10_000_000,"Lead voice".into()),(10_000_000,"Echo one".into()),
        (10_000_000,"Echo two".into()),(50_000_000,"Next".into())];
    scene.backing = vec![false,true,true,false];
    scene.opposite = vec![false;4];
    scene.verse_heights.clear();
    scene.show_time();
    scene.step(0.03,0.0,0.0,0.0,0.0,false);
    scene.dirty.any = true;
    assert!(scene.draw(&gpu,Cover::None,None,true)?);
    assert_eq!(scene.verse_hits.iter().filter(|r|r.4==10_000_000).count(),3,"each simultaneous voice must be clickable");
    let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:m="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s" end="4s"><span begin="1s" end="2s">Lead </span><span begin="2s" end="3s">voice</span><span m:role="x-bg"><span begin="1s" end="2s">Echo </span><span begin="2s" end="3s">one</span></span><span m:role="x-bg"><span begin="1.5s" end="2.5s">Echo </span><span begin="2.5s" end="3.5s">two</span></span></p><p begin="5s" end="6s">Next</p></div></body></tt>"#;
    let parsed = crate::ttml::voices(ttml)?;
    assert_eq!(parsed.backing,[false,true,true,false]);
    scene.lines = parsed.rows; scene.backing = parsed.backing; scene.opposite = parsed.opposite;
    scene.m = Arc::new(Snap::visual_fixture(22_000_000));
    scene.verse_heights.clear(); scene.show_time(); scene.step(0.03,0.0,0.0,0.0,0.0,false);
    scene.dirty.any = true;
    assert!(scene.draw(&gpu,Cover::None,None,true)?);
    assert!(scene.verse_hits.iter().any(|r|r.4==15_000_000),"second backing voice lost its own timestamp");
    assert!(scene.verse_hits.iter().any(|r|r.4==25_000_000),"second backing voice lost its next timestamp");
    let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:m="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s" end="4s"><span begin="1s" end="3s">Lead </span><span begin="3s" end="4s">line</span><span m:role="x-bg"><span begin="1s" end="6s">Echo </span><span begin="6s" end="7s">late</span></span></p><p begin="5s" end="8s">Next line</p></div></body></tt>"#;
    let parsed = crate::ttml::voices(ttml)?;
    scene.lines = parsed.rows; scene.backing = parsed.backing; scene.opposite = parsed.opposite;
    scene.m = Arc::new(Snap::visual_fixture(55_000_000));
    scene.verse_heights.clear(); scene.show_time(); scene.step(0.03,0.0,0.0,0.0,0.0,false);
    scene.dirty.any = true;
    assert!(scene.draw(&gpu,Cover::None,None,true)?);
    assert!(scene.verse_hits.iter().any(|r|r.4==60_000_000),"overlapping backing must keep syllable targets after the next line");
    let last_tick = scene.word_tick;
    scene.m = Arc::new(Snap::visual_fixture(56_000_000));
    scene.step(0.03,0.0,0.0,0.0,0.0,false);
    assert!(scene.word_tick>last_tick && scene.dirty.any,"overlapping backing must keep animating");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "requires Windows Direct3D and a desktop session"]
fn live_wallpaper_transparency() -> Result<()> {
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None,windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let gpu = Gpu::new(640,360)?;
    let mut scene = Scene::new(&gpu)?;
    let mut design = Design::load();
    design.panel = false; design.clock = Corner::Hidden; design.fx = TitleFx::Off; design.dim = 0;
    scene.apply(&gpu,design);
    assert!(scene.draw(&gpu,Cover::Wallpaper,None,true)?);
    let transparent = gpu.photo()?;
    assert!(transparent.px.chunks_exact(4).all(|p|p[3] == 0),"live wallpaper should show through the empty scene");
    assert!(scene.draw(&gpu,Cover::None,None,true)?);
    let opaque = gpu.photo()?;
    assert!(opaque.px.chunks_exact(4).all(|p|p[3] == 255),"ordinary background should remain opaque");
    Ok(())
}

#[test]
fn remote_ttml_json_parses_word_ttml() {
    let body = r#"{"ttml":"<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\"><body><div><p begin=\"1s\" end=\"3s\"><span begin=\"1s\" end=\"2s\">Hello </span><span begin=\"2s\" end=\"3s\">world</span></p></div></body></tt>"}"#;
    let vocals = parse_ttml_json(body).expect("valid ttml json");
    assert!(!vocals.rows.is_empty());
    assert!(vocals.rows[0].1.contains('<'), "expected word-timed tags");
}

#[cfg(test)]
#[test]
#[ignore = "requires Windows Direct3D and a desktop session"]
fn hit_area_includes_visible_lyrics() -> Result<()> {
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None,windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let gpu = Gpu::new(1920,1080)?;
    let mut scene = Scene::new(&gpu)?;
    scene.apply(&gpu, Design::load());
    scene.lyrics = true;
    let mut fixture = Snap::visual_fixture(0);
    fixture.id = Some("Spotify.exe".into());
    fixture.title = "Test".into();
    scene.m = Arc::new(fixture);
    scene.lines = vec![(0, "Test lyric".into()), (10_000_000, "Next".into())];
    let base = scene.area();
    let (ox, oy, k) = scene.verse_rect();
    scene.verse_hits = vec![(100.0, 200.0, 500.0, 60.0, 0)];
    let union = scene.hit_area();
    assert!(union.0 <= base.0.min(ox + 100.0 * k) + 0.01);
    assert!(union.1 <= base.1.min(oy + 200.0 * k) + 0.01);
    assert!(union.2 >= base.2.max(ox + 600.0 * k) - 0.01);
    assert!(union.3 >= base.3.max(oy + 260.0 * k) - 0.01);
    let rects = scene.hit_rects();
    assert_eq!(rects.len(), 2, "card and lyric line must stay separate hit rects");
    assert_eq!(rects[0], base);
    scene.lyrics = false;
    assert_eq!(scene.hit_area(), base);
    assert_eq!(scene.hit_rects(), vec![base]);
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "requires Windows Direct3D and a desktop session"]
fn motion_source_status_notice() -> Result<()> {
    struct RestoreExtras(Option<String>);
    impl Drop for RestoreExtras {
        fn drop(&mut self) { crate::settings::set("other_player_extras", self.0.as_deref()); }
    }
    let _restore_extras = RestoreExtras(crate::settings::text("other_player_extras"));
    crate::settings::set("other_player_extras", Some("nao"));
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None,windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let gpu = Gpu::new(1920,1080)?;
    let mut scene = Scene::new(&gpu)?;
    let mut design = Design::load(); design.panel = false;
    scene.apply(&gpu,design);
    scene.m = Arc::new(Snap::visual_fixture(0));
    scene.animate = true; scene.art_asked = true;
    let (sender,receiver) = channel();
    scene.motion_rx = Some(receiver);
    sender.send(crate::clip::MotionEvent::SourceUnavailable).unwrap(); drop(sender);
    let _ = scene.draw(&gpu,Cover::None,None,false)?;
    let _ = scene.draw(&gpu,Cover::None,None,false)?;
    assert!(scene.toast.as_ref().is_some_and(|toast|toast.0.contains("source unavailable")));
    scene.motion_failed = false;
    let (sender,receiver) = channel(); scene.motion_rx = Some(receiver); drop(sender);
    let _ = scene.draw(&gpu,Cover::None,None,false)?;
    assert!(scene.toast.as_ref().is_some_and(|toast|toast.0.contains("No motion artwork")));
    // Regression: empty-album tracks (Spotify Web) must never reset `art_asked` on repeated WM_MEDIA updates.
    let mut web = Snap::visual_fixture(0);
    web.id = Some("firefox.exe".into());
    web.album.clear();
    let web = Arc::new(web);
    scene.show_media(&gpu, web.clone(), true);
    scene.art_asked = true;
    scene.show_media(&gpu, web, true);
    assert!(scene.art_asked, "repeated WM_MEDIA on empty-album web track must not re-search motion artwork");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "online album artwork lookup and Media Foundation render, Windows desktop"]
fn live_cover_panel() -> Result<()> {
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None,windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let gpu = Gpu::new(1920,1080)?;
    let mut scene = Scene::new(&gpu)?;
    let mut opt = Design::load();
    opt.panel = true;
    scene.apply(&gpu,opt);
    scene.lyrics = false;
    scene.animate = true;
    let mut meta = Snap::visual_fixture(0);
    meta.id = Some("SpotifyTest.exe".into());
    meta.title = "Test · no song match".into();
    meta.artist = "Taylor Swift".into();
    meta.album = "1989 (Taylor's Version)".into();
    meta.playing = true;
    scene.show_media(&gpu,Arc::new(meta.clone()),true);
    scene.move_to((960.0,540.0));
    let before = Instant::now();
    let mut samples = vec![];
    while before.elapsed() < Duration::from_secs(14) {
        let changed = scene.motion_player.step(&gpu,0.03,true);
        scene.step(0.03,0.0,0.0,0.0,0.0,false);
        let _ = scene.draw(&gpu,Cover::None,None,changed)?;
        if let Some((_,a)) = scene.motion_player.image() && a >= 0.98 && changed {
            let (x,y) = scene.spot(198.0,223.0,60.0);
            let pic = gpu.photo()?;
            let square: Vec<_> = pic.px.chunks_exact(1920*4).skip(y as usize-60).take(120)
                .flat_map(|r| r[(x as usize-60)*4..(x as usize+60)*4].iter().copied()).collect();
            samples.push(square);
            if samples.len()>=8 && samples.last() != samples.first() { break }
        }
        std::thread::sleep(Duration::from_millis(32));
    }
    println!("cover frames={} elapsed_ms={} native={:?}",samples.len(),before.elapsed().as_millis(),scene.motion_player.image().map(|(t,_)|(t.w,t.h)));
    assert!(samples.len()>=8);
    let delta = samples.first().unwrap().iter().zip(samples.last().unwrap()).filter(|(a,b)|a!=b).count();
    println!("changed channels inside cover: {delta}");
    assert!(delta>50);
    let at = scene.spot(198.0,223.0,60.0);
    meta.title = "Test · next track".into();
    scene.show_media(&gpu, Arc::new(meta.clone()),true);
    assert!(scene.motion_player.image().is_some(),"lost live cover on album transition");
    assert_eq!(scene.spot(198.0,223.0,60.0),at);
    meta.album = "Different edition".into();
    scene.show_media(&gpu, Arc::new(meta),true);
    assert!(scene.motion_player.image().is_none(),"old video leaked to next release");
    Ok(())
}

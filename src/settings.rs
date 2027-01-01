//! settings.ini ao lado do programa, no mesmo formato da versao em C#. O widget aberto percebe a mudanca sozinho.
use std::{cell::RefCell, fs, path::PathBuf, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, System::Threading::*}, core::w};

pub fn dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default()
}

fn file() -> PathBuf { dir().join("settings.ini") }

#[derive(Default)]
struct Cache { hash: u64, len: Option<u64>, seen: Option<Instant>, all: Vec<(String, String)> }

thread_local!(static CACHE: RefCell<Cache> = RefCell::default());
static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn content_hash(s: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// None quando o arquivo existe mas esta ocupado: quem chama fica com o que ja sabia.
fn load_raw() -> Option<String> {
    match fs::read_to_string(file()) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    }
}

fn parse_ini(t: &str) -> Vec<(String, String)> {
    t.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect()
}

pub fn text(key: &str) -> Option<String> {
    CACHE.with_borrow_mut(|c| {
        // Check disk at most every 50 ms; hash content so same-tick same-length edits (e.g. sim/nao) never slip past.
        if c.seen.is_none_or(|s| s.elapsed() > Duration::from_millis(50)) {
            c.seen = Some(Instant::now());
            if let Some(raw) = load_raw() {
                let len = Some(raw.len() as u64);
                let hash = content_hash(&raw);
                if hash != c.hash || len != c.len {
                    c.all = parse_ini(&raw);
                    c.hash = hash;
                    c.len = len;
                }
            }
        }
        c.all.iter().rev().find(|p| p.0 == key).map(|p| p.1.clone())
    })
}

pub fn bump_counter(key: &str) -> u64 {
    unsafe {
        let Ok(turn) = CreateMutexW(None, false, w!("ViewBarSpotify.rust.settings")) else {
            return 1;
        };
        if !matches!(WaitForSingleObject(turn, 1000), WAIT_OBJECT_0 | WAIT_ABANDONED) {
            let _ = CloseHandle(turn);
            return 1;
        }
        let next = load_raw()
            .map(|r| parse_ini(&r).into_iter().rev().find(|(k, _)| k == key).and_then(|(_, v)| v.parse::<u64>().ok()).unwrap_or(0))
            .unwrap_or(0)
            .wrapping_add(1);
        let _ = write(&[(key, Some(&next.to_string()))]);
        let _ = ReleaseMutex(turn);
        let _ = CloseHandle(turn);
        next
    }
}

pub fn set(key: &str, value: Option<&str>) { set_many(&[(key, value)]) }

/// O widget e o fundo gravam o mesmo arquivo: um de cada vez, e o arquivo novo entra inteiro no lugar do antigo.
pub fn set_many(values: &[(&str, Option<&str>)]) {
    let _ = try_set_many(values);
}

pub fn try_set_many(values: &[(&str, Option<&str>)]) -> bool {
    unsafe {
        let Ok(turn) = CreateMutexW(None, false, w!("ViewBarSpotify.rust.settings")) else {
            crate::log("settings.ini mutex unavailable");
            return false;
        };
        let locked = matches!(WaitForSingleObject(turn, 1000), WAIT_OBJECT_0 | WAIT_ABANDONED);
        if !locked {
            let _ = CloseHandle(turn);
            crate::log("settings.ini mutex timeout");
            return false;
        }
        let ok = write(values);
        let _ = ReleaseMutex(turn);
        let _ = CloseHandle(turn);
        ok
    }
}

/// Update only targeted keys while preserving user comments, blank lines, and sections.
fn rewrite_ini(raw: &str, values: &[(&str, Option<&str>)]) -> String {
    let mut lines: Vec<String> = raw.trim_start_matches('\u{feff}').lines().map(|l| l.to_string()).collect();
    for (key, value) in values {
        let mut updated = false;
        let clean_v = value.map(|v| v.replace(['\r', '\n'], " "));
        let mut out = Vec::with_capacity(lines.len() + 1);
        for line in lines.drain(..) {
            if let Some((k, _)) = line.split_once('=') && k.trim() == *key {
                if let Some(ref v) = clean_v {
                    if !updated {
                        out.push(format!("{key}={v}"));
                        updated = true;
                    }
                    // Drop any duplicate occurrences of the same key so text() and write() always agree.
                }
            } else {
                out.push(line);
            }
        }
        if !updated && let Some(v) = clean_v {
            // Insert new top-level keys before any `[section]` header so they stay in global scope.
            if let Some(sec_idx) = out.iter().position(|l| l.trim_start().starts_with('[')) {
                out.insert(sec_idx, format!("{key}={v}"));
            } else {
                out.push(format!("{key}={v}"));
            }
        }
        lines = out;
    }
    let mut s = lines.join("\r\n");
    if !s.is_empty() { s.push_str("\r\n"); }
    s
}

fn write(values: &[(&str, Option<&str>)]) -> bool {
    for _ in 0..10 {
        if let Some(raw) = load_raw() {
            let t = rewrite_ini(&raw, values);
            let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let new = dir().join(format!("settings.{}.{seq}.tmp", std::process::id()));
            if fs::write(&new, t).and_then(|_| fs::rename(&new, file())).is_ok() {
                CACHE.with_borrow_mut(|c| (c.hash, c.len, c.seen) = (0, None, None));
                return true;
            }
            let _ = fs::remove_file(&new);
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    crate::log("settings.ini was not saved");
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rewrite_ini_preserves_comments_and_dedups_keys() {
        let input = "# user comment\r\n\r\na=1\r\nb=old\r\nb=dup\r\n";
        let out = rewrite_ini(input, &[("b", Some("new")), ("c", Some("3")), ("a", None)]);
        assert!(out.contains("# user comment\r\n\r\n"));
        assert!(!out.contains("a="));
        assert_eq!(out.matches("b=").count(), 1);
        assert!(out.contains("b=new\r\n"));
        assert!(out.contains("c=3\r\n"));
    }
}

fn is(key: &str, v: &str) -> bool { text(key).as_deref() == Some(v) }
pub fn glass() -> bool { !is("estilo", "padrao") }
pub fn set_glass(on: bool) { set("estilo", Some(if on { "glass" } else { "padrao" })) }
pub fn lyrics() -> bool { is("lyrics", "sim") }
pub fn browser_extras() -> bool { !is("other_player_extras", "nao") }
/// Ondas e progresso na cor da capa.
pub fn cover_color() -> bool { !is("cor", "barra") }
/// Cartao com a capa grande ao passar o mouse.
pub fn preview() -> bool { !is("previa", "nao") }
/// Mostrar tambem navegadores e outros players; o Spotify tem prioridade.
pub fn others() -> bool { !is("outros", "nao") }
pub fn hotkeys() -> bool { !is("atalhos", "nao") }
/// So a capa e as ondas; abre com o mouse em cima.
pub fn compact() -> bool { is("compacto", "sim") }
/// Segundos sem tocar ate sumir; 0 = nunca.
pub fn hide_after() -> u64 { text("sumir").and_then(|v| v.parse().ok()).unwrap_or(30) }

#[derive(Clone, Copy, PartialEq)]
pub enum Where { All, Primary, Others }
pub fn place() -> Where {
    match text("monitores").as_deref() { Some("principal") => Where::Primary, Some("outros") => Where::Others, _ => Where::All }
}

fn offset_key(bar: usize) -> String { if bar == 0 { "posicao".into() } else { format!("posicao{}", bar + 1) } }
/// Distancia ate a bandeja, se o usuario arrastou o widget naquela barra.
pub fn offset(bar: usize) -> Option<i32> { text(&offset_key(bar))?.parse().ok() }
pub fn set_offset(bar: usize, v: Option<i32>) { set(&offset_key(bar), v.map(|v| v.to_string()).as_deref()) }

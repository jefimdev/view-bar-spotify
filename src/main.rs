//! View Bar Spotify, por jefimdev: o que esta tocando, dentro da barra do WinRust.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod cache; mod ttml; mod app; mod backdrop; mod bars; mod clip; mod cover; mod customize; mod design; mod gfx; mod gpu; mod hotkeys; mod media; mod mirror; mod scene; mod settings; mod theme; mod title; mod volume; mod widget;

use std::{io::Write, sync::OnceLock};
use windows::{Win32::{Globalization::GetUserDefaultUILanguage, System::Threading::*, UI::HiDpi::*}, core::*};

/// Portuguese on Portuguese Windows; French on French Windows; English otherwise.
pub fn tf<'a>(en: &'a str, pt: &'a str, fr: &'a str) -> &'a str {
    static LANG: OnceLock<u16> = OnceLock::new();
    match *LANG.get_or_init(|| unsafe { GetUserDefaultUILanguage() } & 0x3FF) {
        0x16 => pt,
        0x0C => fr,
        _ => en,
    }
}

/// Portugues quando o Windows esta em portugues; ingles no resto.
pub fn t<'a>(en: &'a str, pt: &'a str) -> &'a str {
    tf(en, pt, en)
}

pub fn write_diag() -> (std::path::PathBuf, String) {
    let (path, report, _) = write_diag_checked();
    (path, report)
}

pub fn write_diag_checked() -> (std::path::PathBuf, String, bool) {
    let (bytes, files) = cache::stats();
    let cache_label = if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    };
    let max_mb = cache::max_bytes() / (1024 * 1024);
    let monitors = backdrop::monitors_summary();
    let desktop_found = backdrop::desktop().is_some();
    let failed_hotkeys = hotkeys::failed();
    let hk_line = if failed_hotkeys.is_empty() { "none".into() } else { failed_hotkeys.join(", ") };
    let report = format!(
        "View Bar Spotify v{}\nWinRust desktop: {}\nMonitors:\n{}\nCache: {} ({} files, quota {} MB)\nHotkey conflicts: {}\nSettings:\n  estilo={}\n  compacto={}\n  previa={}\n  sumir={}\n  outros={}\n  atalhos={}\n  cache_max_mb={}\n  fundo={}\n  fundo_tipo={}\n  fundo_efeito={}\n  backdrop_monitor={}\n  video_source={}\n  lyrics={}\n  lyrics_offset_ms={}\n  art_motion={}\n  music_tunnel={}\n  tunnel_center={}\n  other_player_extras={}\n  card_lyrics_lines={}\n  drop_wave={}\n  icons_hidden={}\n  parked_mini_h={}\n",
        env!("CARGO_PKG_VERSION"),
        desktop_found,
        monitors,
        cache_label,
        files,
        max_mb,
        hk_line,
        settings::text("estilo").unwrap_or_else(|| "glass".into()),
        settings::text("compacto").unwrap_or_else(|| "nao".into()),
        settings::text("previa").unwrap_or_else(|| "sim".into()),
        settings::text("sumir").unwrap_or_else(|| "30".into()),
        settings::text("outros").unwrap_or_else(|| "sim".into()),
        settings::text("atalhos").unwrap_or_else(|| "sim".into()),
        settings::text("cache_max_mb").unwrap_or_else(|| "250".into()),
        settings::text("fundo").unwrap_or_else(|| "calmo".into()),
        settings::text("fundo_tipo").unwrap_or_else(|| "original".into()),
        settings::text("fundo_efeito").unwrap_or_else(|| "rodizio".into()),
        settings::text("backdrop_monitor").unwrap_or_else(|| "primary".into()),
        settings::text("video_source").unwrap_or_else(|| "spotify".into()),
        settings::text("lyrics").unwrap_or_else(|| "nao".into()),
        settings::text("lyrics_offset_ms").unwrap_or_else(|| "0".into()),
        settings::text("art_motion").unwrap_or_else(|| "nao".into()),
        settings::text("music_tunnel").unwrap_or_else(|| "nao".into()),
        settings::text("tunnel_center").unwrap_or_else(|| "sim".into()),
        settings::text("other_player_extras").unwrap_or_else(|| "sim".into()),
        settings::text("card_lyrics_lines").unwrap_or_else(|| "1".into()),
        settings::text("drop_wave").unwrap_or_else(|| "nao".into()),
        settings::text("icons_hidden").unwrap_or_else(|| "0".into()),
        settings::text("parked_mini_h").unwrap_or_else(|| "none".into()),
    );
    let path = settings::dir().join("diag.txt");
    let ok = match std::fs::write(&path, &report) {
        Ok(()) => true,
        Err(e) => {
            log(&format!("diag write failed: {e}"));
            false
        }
    };
    (path, report, ok)
}

fn print_diag() -> bool {
    let (_, report, ok) = write_diag_checked();
    println!("{report}");
    ok
}

/// errors.log next to the program, rotated to errors.log.1 above ~58 KB. Never stores track or folder names.
pub fn log(text: &str) {
    let path = settings::dir().join("errors.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 58_000) {
        let bak = settings::dir().join("errors.log.1");
        let _ = std::fs::rename(&path, &bak);
    }
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = writeln!(f, "{when} v{} {text}", env!("CARGO_PKG_VERSION")); }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    if args.iter().any(|a| a == "--diag") {
        if !print_diag() { std::process::exit(1); }
        return;
    }
    let back = if let Some(i) = args.iter().position(|a| a == "--fundo") {
        match args.get(i + 1).and_then(|p| p.parse::<u32>().ok()).filter(|&p| p > 0) {
            Some(pid) => Some(pid),
            None => {
                log("invalid --fundo parent pid");
                std::process::exit(1);
            }
        }
    } else {
        None
    };
    let mon_override = args.iter().position(|a| a == "--mon").and_then(|i| args.get(i + 1).and_then(|p| p.parse::<usize>().ok()));
    unsafe {
        if args.iter().any(|a| a == "--close") {
            if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, w!("ViewBarSpotify.rust.close")) {
                let _ = SetEvent(e);
                let _ = windows::Win32::Foundation::CloseHandle(e);
            }
            return;
        }
        if let Some(i) = args.iter().position(|a| a == "--style") {
            match args.get(i + 1).map(|s| s.as_str()) {
                Some("glass") => settings::set_glass(true),
                Some("padrao" | "bar" | "default") => settings::set_glass(false),
                Some(_) => log("ignored invalid --style value"),
                None => log("ignored --style without value"),
            }
        }
        if back.is_none() && !bars::single(w!("ViewBarSpotify.rust")) { return }
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    let born = std::time::Instant::now();
    std::panic::set_hook(Box::new(move |p| {
        if back.is_some() { backdrop::restore_icons_after_panic(); }
        if let Some(l) = p.location() { log(&format!("panic {}:{}", l.file().rsplit(['\\', '/']).next().unwrap_or(""), l.line())) }
        // fecha e abre de novo, so se ja durou 1 min, para nao virar um ciclo
        if back.is_none() && born.elapsed().as_secs() > 60 && let Ok(exe) = std::env::current_exe() { let _ = std::process::Command::new(exe).spawn(); }
        std::process::exit(1);
    }));
    if let Err(e) = back.map_or_else(app::run, |pid| backdrop::run(pid, mon_override)) {
        log(&format!("start {:?}", e.code()));
        std::process::exit(1);
    }
}

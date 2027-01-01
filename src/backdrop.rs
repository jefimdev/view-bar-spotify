//! Fundo 3D atras dos icones, num processo proprio ("--fundo"): so ele usa a placa de video, e a memoria volta quando e desligado.
//! Duas janelas dentro da area de trabalho: a cena, do tamanho do monitor, e uma invisivel sobre o painel, que recebe o mouse
//! (o WinRust entrega cliques a janelas menores que o monitor e deixa o resto para os icones).
use crate::{app::ask_name, clip::*, design::*, gpu::*, log, media::{self, Do}, mirror::{Mirror, dpi_at}, scene::{Cover, Scene}, settings, t, volume};
use std::{cell::RefCell, sync::atomic::{AtomicIsize, Ordering}, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, Graphics::{DirectComposition::IDCompositionTarget, Gdi::*}, System::{LibraryLoader::GetModuleHandleW, StationsAndDesktops::*, Threading::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}, core::*};

const CLASS: PCWSTR = w!("ViewBarSpotifyFundo");
const WM_MEDIA: u32 = WM_APP + 1;
const WM_VOLUME: u32 = WM_APP + 2;
#[cfg(debug_assertions)]
const WM_TEST: u32 = WM_APP + 3;
const FRAME: usize = 1;
const CHECK: usize = 2;

struct Back {
    #[cfg(debug_assertions)] test_cinema: Option<bool>,
    cinema: bool, icons_visible: bool, owns_icons: bool, hidden_icons: std::cell::Cell<Option<HWND>>, wallpaper_live: bool,
    overlay_wall: Option<HWND>, overlay_pic: HWND, overlay_mouse: HWND, overlay_target: IDCompositionTarget,
    desktop: HWND, host: HWND, picture: HWND, mouse: HWND, parent: HANDLE, stop_event: HANDLE, pid: u32,
    gpu: Gpu, target: IDCompositionTarget, scene: Scene, clip: Clip, videos: Videos, mirror: Mirror, pulse: volume::Pulse,
    wide: i32, high: i32, mon_pos: (i32, i32), mon_key: String, scale: i32, hz: u32, on_battery: bool, origin: POINT, corner: (i32, i32),
    motion: Motion, design: Design, covered: bool, last: Instant, frames: u32, ticks: u32, wheel: i32, sync_wheel: i32,
    artist: String, title: String, since: Instant, down: (f64, f64), down_at: Instant, grab: (f64, f64), hit: Option<Do>, pressed: bool, dragging: bool, drag_panel: bool, drag_seek: bool, hand: bool,
    forced: Option<bool>, count: u32, #[cfg(debug_assertions)] counted: Instant, photo: Option<String>,
    notice_pending: bool, hit_sig: u64, icons_restore_pending: bool,
}

thread_local!(static BACK: RefCell<Option<Back>> = const { RefCell::new(None) });
thread_local!(static MON_OVERRIDE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) });
// Accessible even if a panic occurs while BACK is mutably borrowed.
static HIDDEN_ICONS: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn restore_icons_if_hidden() -> bool {
    if settings::text("icons_hidden").as_deref() != Some("1") { return true }
    if let Some(d) = desktop() && let Some(lv) = child(d, w!("SysListView32"), PCWSTR::null()) {
        let ok = unsafe { ShowWindowAsync(lv, SW_SHOWNOACTIVATE) }.as_bool();
        if ok || unsafe { IsWindowVisible(lv).as_bool() } {
            settings::set_many(&[("icons_hidden", None), ("icons_visible", None)]);
            return true;
        }
        return false;
    }
    false
}

pub(crate) fn clear_saved_positions() {
    let mut keys: Vec<(&str, Option<&str>)> = vec![("fundo_lugar", None), ("nome_x", None), ("nome_y", None)];
    let owned: Vec<String> = enum_monitors()
        .into_iter()
        .filter_map(|(r, dev)| {
            if r.left == 0 && r.top == 0 { None } else { Some(place_setting_key(&dev)) }
        })
        .collect();
    for k in &owned {
        keys.push((k.as_str(), None));
    }
    settings::set_many(&keys);
}

fn device_id_for(device: &str) -> String {
    if device.is_empty() { return String::new() }
    let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let name = HSTRING::from(device);
    if unsafe { EnumDisplayDevicesW(PCWSTR(name.as_ptr()), 0, &mut dd, 0) }.as_bool() {
        let end = dd.DeviceID.iter().position(|&c| c == 0).unwrap_or(dd.DeviceID.len());
        let id = String::from_utf16_lossy(&dd.DeviceID[..end]).trim().to_string();
        if !id.is_empty() { return id }
    }
    device.to_string()
}

pub(crate) fn mon_stable_key(device: &str) -> String {
    let raw = device_id_for(device);
    let mut h = 0xcbf29ce484222325u64;
    for b in raw.to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:08x}")
}

pub(crate) fn place_setting_key(device: &str) -> String {
    format!("fundo_lugar_{}", mon_stable_key(device))
}

pub(crate) fn restore_icons_after_panic() {
    let raw = HIDDEN_ICONS.swap(0,Ordering::SeqCst);
    if raw == 0 { return }
    let window = HWND(raw as _);
    // Do not touch a recycled handle or a different desktop.
    if desktop().and_then(|d|child(d,w!("SysListView32"),PCWSTR::null())) == Some(window) {
        unsafe { let _ = ShowWindowAsync(window,SW_SHOWNOACTIVATE); }
        settings::set("icons_hidden", None);
    }
}

fn child(parent: HWND, class: PCWSTR, title: PCWSTR) -> Option<HWND> { unsafe { FindWindowExW(Some(parent), None, class, title).ok() } }
/// Pede ao WinRust para olhar de novo quais janelas estao no fundo.
fn refresh(desktop: HWND) { unsafe { SendMessageTimeoutW(desktop, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_ABORTIFHUNG, 1000, None); } }
fn screen() -> (i32, i32) { unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } }

fn enum_monitors() -> Vec<(RECT, String)> {
    unsafe extern "system" fn cb(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(data.0 as *mut Vec<(RECT, String)>);
            let mut info = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
            if GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
                let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
                out.push((info.monitorInfo.rcMonitor, String::from_utf16_lossy(&info.szDevice[..end])));
            }
        }
        true.into()
    }
    let mut list = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut list as *mut _ as isize)); }
    if list.is_empty() {
        let (w, h) = screen();
        list.push((RECT { left: 0, top: 0, right: w, bottom: h }, String::new()));
    }
    list
}

pub(crate) fn monitor_count() -> usize {
    enum_monitors().len()
}

fn friendly_monitor_name(device: &str) -> Option<String> {
    if device.is_empty() { return None }
    let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let name = HSTRING::from(device);
    let ok = unsafe { EnumDisplayDevicesW(PCWSTR(name.as_ptr()), 0, &mut dd, 0) }.as_bool();
    if !ok { return None }
    let end = dd.DeviceString.iter().position(|&c| c == 0).unwrap_or(dd.DeviceString.len());
    let s = String::from_utf16_lossy(&dd.DeviceString[..end]).trim().to_string();
    if s.is_empty()
        || s.eq_ignore_ascii_case("Generic PnP Monitor")
        || s.eq_ignore_ascii_case("Generic Non-PnP Monitor")
        || s.eq_ignore_ascii_case("Moniteur Plug-and-Play générique")
        || s.eq_ignore_ascii_case("Monitor Genérico PnP")
    {
        None
    } else {
        Some(s)
    }
}

/// Real connected monitor entries for the Settings screen selector, plus `All`.
/// Each entry is `(display_label, settings_value)`.
pub(crate) fn monitor_choices() -> Vec<(String, String)> {
    let list = enum_monitors();
    let mut out = Vec::with_capacity(list.len() + 1);
    for (i, (r, dev)) in list.iter().enumerate() {
        let primary = r.left == 0 && r.top == 0;
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let hz = refresh_hz(dev);
        let name = friendly_monitor_name(dev);
        let detail = match name {
            Some(n) => format!("{n} · {w}×{h}"),
            None => format!("{w}×{h} @ {hz}Hz"),
        };
        let label = if primary {
            format!("{} ({detail})", crate::tf("Primary", "Principal", "Principal"))
        } else {
            format!("{} {} ({detail})", crate::tf("Screen", "Tela", "Écran"), i + 1)
        };
        let val = if primary { "primary".to_string() } else { format!("dev:{}", mon_stable_key(dev)) };
        out.push((label, val));
    }
    if list.len() > 1 {
        out.push((crate::tf("All screens", "Todas as telas", "Tous les écrans").to_string(), "all".to_string()));
    } else {
        out.push((crate::tf("All screens (1 connected)", "Todas as telas (1 conectada)", "Tous les écrans (1 connecté)").to_string(), "all".to_string()));
    }
    out
}

fn target_monitor() -> (RECT, String) {
    let list = enum_monitors();
    if let Some(idx) = MON_OVERRIDE.get()
        && idx >= 1
        && let Some(m) = list.get(idx - 1)
    {
        return m.clone();
    }
    if let Some(raw) = settings::text("backdrop_monitor") {
        let trimmed = raw.trim();
        if let Some(dev_key) = trimmed.strip_prefix("dev:")
            && let Some(m) = list.iter().find(|(_, d)| mon_stable_key(d) == dev_key)
        {
            return m.clone();
        }
        if let Ok(idx) = trimmed.parse::<usize>()
            && idx >= 1
            && let Some(m) = list.get(idx - 1)
        {
            return m.clone();
        }
    }
    list.iter().find(|(r, _)| r.left == 0 && r.top == 0).cloned().unwrap_or_else(|| list[0].clone())
}

fn refresh_hz(device: &str) -> u32 {
    if device.is_empty() { return 60 }
    let mut dm = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let name = HSTRING::from(device);
    let ok = unsafe { EnumDisplaySettingsW(PCWSTR(name.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool();
    if ok && dm.dmDisplayFrequency >= 30 && dm.dmDisplayFrequency <= 600 { dm.dmDisplayFrequency } else { 60 }
}

pub(crate) fn monitors_summary() -> String {
    enum_monitors().into_iter().enumerate().map(|(i, (r, dev))| {
        format!("  [{}] {}x{} at ({},{}) @ {} Hz", i + 1, r.right - r.left, r.bottom - r.top, r.left, r.top, refresh_hz(&dev))
    }).collect::<Vec<_>>().join("\n")
}

fn frame_pace(hz: u32, on_battery: bool) -> (u32, u32) {
    if on_battery { return (33, 0) }
    if hz <= 60 { return (10, 12) }
    let step = (1000 / hz.clamp(60, 600)).max(4);
    (step.saturating_sub(2).max(4), step.saturating_sub(1).max(4))
}

fn is_on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut ps = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut ps) }.is_ok() && ps.ACLineStatus == 0
}

#[test]
fn frame_pace_values() {
    assert_eq!(frame_pace(60, true), (33, 0));
    assert_eq!(frame_pace(60, false), (10, 12));
    assert_eq!(frame_pace(120, false), (6, 7));
    assert_eq!(frame_pace(144, false), (4, 5));
}

fn covers_monitor(r: RECT, left: i32, top: i32, wide: i32, high: i32) -> bool {
    let margin_x = wide / 20;
    let margin_y = high / 20;
    wide > 0 && high > 0
        && r.left <= left + margin_x && r.top <= top + margin_y
        && i64::from(r.right) >= i64::from(left) + i64::from(wide) * 19 / 20
        && i64::from(r.bottom) >= i64::from(top) + i64::from(high) * 19 / 20
}

#[cfg(test)]
fn covers_primary(r: RECT, wide: i32, high: i32) -> bool {
    covers_monitor(r, 0, 0, wide, high)
}

#[test]
fn wallpaper_coverage_respects_monitor_position() {
    assert!(covers_primary(RECT { left:0,top:0,right:1920,bottom:1080 },1920,1080));
    assert!(covers_primary(RECT { left:-1920,top:0,right:1920,bottom:1080 },1920,1080));
    assert!(!covers_primary(RECT { left:1920,top:0,right:3840,bottom:1080 },1920,1080));
    assert!(!covers_primary(RECT { left:0,top:0,right:800,bottom:600 },1920,1080));
    // Ultrawide, 4K, 720p, and portrait secondary monitor checks.
    assert!(covers_primary(RECT { left:0,top:0,right:2560,bottom:1080 },2560,1080));
    assert!(covers_primary(RECT { left:0,top:0,right:3440,bottom:1440 },3440,1440));
    assert!(covers_primary(RECT { left:0,top:0,right:3840,bottom:2160 },3840,2160));
    assert!(covers_primary(RECT { left:0,top:0,right:1280,bottom:720 },1280,720));
    assert!(covers_primary(RECT { left:0,top:0,right:1080,bottom:1920 },1080,1920));
    assert!(!covers_primary(RECT { left:0,top:-1080,right:1920,bottom:0 },1920,1080));
    // Secondary monitor at x = 1920.
    assert!(covers_monitor(RECT { left:1920,top:0,right:3840,bottom:1080 },1920,0,1920,1080));
    assert!(!covers_monitor(RECT { left:0,top:0,right:1920,bottom:1080 },1920,0,1920,1080));
}

// Inspect window hierarchy, not process names: wallpaper applications can use
// different renderer processes and can replace their windows at runtime.
fn live_wallpaper(desktop: HWND, mon_pos: (i32, i32), wide: i32, high: i32) -> bool {
    unsafe {
        let mut shell_pid = 0;
        GetWindowThreadProcessId(desktop,Some(&mut shell_pid));
        let ours = GetCurrentProcessId();
        let full = |h: HWND| {
            let mut pid = 0; GetWindowThreadProcessId(h,Some(&mut pid));
            if pid == 0 || pid == shell_pid || pid == ours || !IsWindowVisible(h).as_bool() { return false }
            let mut class = [0u16;80];
            let n = GetClassNameW(h,&mut class).max(0) as usize;
            if String::from_utf16_lossy(&class[..n]) == "ViewBarSpotifyFundo" { return false }
            let mut r = RECT::default();
            GetWindowRect(h,&mut r).is_ok() && covers_monitor(r,mon_pos.0,mon_pos.1,wide,high)
        };
        let mut window = GetWindow(desktop,GW_CHILD).unwrap_or_default();
        while !window.is_invalid() {
            if full(window) { return true }
            let mut class = [0u16;80];
            let n = GetClassNameW(window,&mut class).max(0) as usize;
            if String::from_utf16_lossy(&class[..n]) == "WorkerW" {
                let mut nested = GetWindow(window,GW_CHILD).unwrap_or_default();
                while !nested.is_invalid() {
                    if full(nested) { return true }
                    nested = GetWindow(nested,GW_HWNDNEXT).unwrap_or_default();
                }
            }
            window = GetWindow(window,GW_HWNDNEXT).unwrap_or_default();
        }
        false
    }
}

/// Detects a top-level live wallpaper window sitting above `desktop` for
/// third-party renderers that do not attach inside WinRust's `rs-wpe-wall`
/// container. Matches only full-primary, non-topmost `WS_EX_TOOLWINDOW |
/// WS_EX_NOACTIVATE` windows from another process, skips the GPU overlay
/// (`CEF-OSC-WIDGET`), and stops at the first normal program window so the
/// backdrop can never sit above an application.
fn overlay_wallpaper(desktop: HWND, mon_pos: (i32, i32), wide: i32, high: i32) -> Option<HWND> {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    unsafe {
        let mut shell_pid = 0;
        GetWindowThreadProcessId(desktop, Some(&mut shell_pid));
        let ours = GetCurrentProcessId();
        let mut found = None;
        let mut h = GetWindow(desktop, GW_HWNDPREV).unwrap_or_default();
        while !h.is_invalid() {
            if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() {
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, size_of::<u32>() as u32);
                if cloaked != 0 {
                    h = GetWindow(h, GW_HWNDPREV).unwrap_or_default();
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                let is_wall_style = (ex & WS_EX_TOOLWINDOW.0) != 0
                    && (ex & WS_EX_NOACTIVATE.0) != 0
                    && (ex & WS_EX_TOPMOST.0) == 0;
                if pid != 0 && pid != shell_pid && pid != ours {
                    let mut class = [0u16; 80];
                    let n = GetClassNameW(h, &mut class).max(0) as usize;
                    let cls = String::from_utf16_lossy(&class[..n]);
                    let shell_class = matches!(cls.as_str(), "ViewBarSpotifyFundo" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "topbar" | "topbar_second" | "Progman" | "WorkerW" | "CEF-OSC-WIDGET");
                    let mut r = RECT::default();
                    let has_rect = GetWindowRect(h, &mut r).is_ok();
                    if is_wall_style {
                        if !shell_class && has_rect && covers_monitor(r, mon_pos.0, mon_pos.1, wide, high) {
                            found = Some(h);
                        }
                    } else if !shell_class
                        && (ex & WS_EX_TOPMOST.0) == 0
                        && (ex & WS_EX_TRANSPARENT.0) == 0
                        && has_rect
                        && r.right - r.left > 100
                        && r.bottom - r.top > 100
                        && GetWindowTextLengthW(h) > 0
                    {
                        break;
                    }
                }
            }
            h = GetWindow(h, GW_HWNDPREV).unwrap_or_default();
        }
        found
    }
}

/// A area de trabalho do WinRust; sem ela nao ha onde abrir.
pub fn desktop() -> Option<HWND> { unsafe { FindWindowW(w!("Progman"), w!("rs-desktop")).ok() } }

pub fn run(pid: u32, mon_override: Option<usize>) -> Result<()> {
    MON_OVERRIDE.set(mon_override);
    unsafe {
        let Some(desktop) = desktop() else { return Ok(()) }; // o widget tenta de novo em alguns segundos
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: CLASS, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() });
        refresh(desktop);
        // The scene belongs above all wallpaper hosts but below desktop icons.
        // A WorkerW may contain a full-screen live renderer above its children.
        let host = desktop;
        let (mon, mon_dev) = target_monitor();
        let (wide, high) = (mon.right - mon.left, mon.bottom - mon.top);
        let mut origin = POINT { x: mon.left, y: mon.top }; // monitor corner inside desktop client space
        let _ = ScreenToClient(host, &mut origin);
        let style = WS_CHILD | WS_CLIPSIBLINGS;
        let picture = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("View Bar Spotify backdrop"), WS_CHILD, origin.x, origin.y, wide, high, Some(host), None, Some(inst), None)?;
        // 1 de 255: o olho nao ve, o mouse acerta
        let mouse = CreateWindowExW(WS_EX_LAYERED, CLASS, w!("View Bar Spotify mouse"), style, 0, 0, 10, 10, Some(host), None, Some(inst), None)?;
        SetLayeredWindowAttributes(mouse, COLORREF(0), 1, LWA_ALPHA)?;
        let over_ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let overlay_pic = CreateWindowExW(over_ex | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("View Bar Spotify overlay backdrop"), WS_POPUP, mon.left, mon.top, wide, high, None, None, Some(inst), None)?;
        let _ = SetLayeredWindowAttributes(overlay_pic, COLORREF(0), 255, LWA_ALPHA);
        let overlay_mouse = CreateWindowExW(over_ex, CLASS, w!("View Bar Spotify overlay mouse"), WS_POPUP, mon.left, mon.top, 10, 10, None, None, Some(inst), None)?;
        let _ = SetLayeredWindowAttributes(overlay_mouse, COLORREF(0), 1, LWA_ALPHA);
        let is_primary_mon = mon.left == 0 && mon.top == 0;
        let mon_key = if is_primary_mon { "fundo_lugar".to_string() } else { place_setting_key(&mon_dev) };
        let stop_event = CreateEventW(None, true, false, &HSTRING::from(crate::app::stop_name(std::process::id()))).unwrap_or_default();

        let gpu = Gpu::new(wide as u32, high as u32)?;
        let target = gpu.place(picture)?;
        let overlay_target = gpu.place(overlay_pic)?;
        gpu.move_to(None, &target)?;
        let owns_icons = MON_OVERRIDE.get().is_none_or(|idx| idx == 1);
        let icons_restore_pending = if owns_icons { !restore_icons_if_hidden() } else { false };
        let mut scene = Scene::new(&gpu)?;
        scene.set_place_key(mon_key.clone());
        scene.middle = child(desktop, w!("SysListView32"), PCWSTR::null()).is_none_or(|h| !IsWindowVisible(h).as_bool()); // sem icones, fica no meio
        let design = Design::load();
        scene.apply(&gpu, design.clone());
        scene.show_clock();
        let notice_pending = settings::text("v2_notice").as_deref() != Some("1");
        let now = Instant::now();
        let hz = refresh_hz(&mon_dev);
        let on_battery = is_on_battery();
        let mut b = Back {
            desktop, host, picture, mouse, parent: OpenProcess(PROCESS_SYNCHRONIZE, false, pid).unwrap_or_default(), stop_event, pid,
            gpu, target, scene, clip: Clip::default(), videos: Videos::new(), mirror: Mirror::new(desktop, mon, owns_icons), pulse: Default::default(),
            wide, high, mon_pos: (mon.left, mon.top), mon_key, scale: dpi_at(mon.left, mon.top), hz, on_battery, origin, corner: (0, 0),
            motion: Motion::load(), design, covered: false, last: now, frames: 0, ticks: 0, wheel: 0, sync_wheel: 0,
            artist: String::new(), title: String::new(), since: now, down: (0.0, 0.0), down_at: now, grab: (0.0, 0.0), hit: None, pressed: false, dragging: false, drag_panel: false, drag_seek: false, hand: false,
            #[cfg(debug_assertions)] test_cinema: None,
            cinema: false, icons_visible: settings::text("icons_visible").as_deref() == Some("1"), owns_icons, hidden_icons: Default::default(), wallpaper_live: false,
            overlay_wall: None, overlay_pic, overlay_mouse, overlay_target,
            forced: None, count: 0, #[cfg(debug_assertions)] counted: now, photo: None, notice_pending, hit_sig: 0, icons_restore_pending,
        };
        b.sync_overlay();
        b.place_picture();
        b.place_mouse();
        BACK.set(Some(b));
        let to = mouse.0 as isize;
        let post = move |m: u32, l: isize| { let _ = PostMessageW(Some(HWND(to as _)), m, WPARAM(0), LPARAM(l)); };
        media::start(300, move |_| post(WM_MEDIA, 0));
        #[cfg(debug_assertions)]
        if media::testing() { std::thread::spawn(move || for l in std::io::stdin().lines().map_while(std::result::Result::ok) { post(WM_TEST, Box::into_raw(Box::new(l)) as isize) }); }
        SetTimer(Some(mouse), FRAME, frame_pace(hz, on_battery).0, None);
        SetTimer(Some(mouse), CHECK, 500, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 { DispatchMessageW(&msg); }
        if let Some(mut b) = BACK.take() {
            b.pulse.run(false);
            b.mirror.close(&b.gpu, &b.target);
            b.clip.show(&b.gpu, None);
            b.mirror.end();
            b.cinema = false;
            b.layers();
            if !b.stop_event.is_invalid() { let _ = CloseHandle(b.stop_event); }
            let desktop = b.desktop;
            let _ = DestroyWindow(b.overlay_mouse);
            let _ = DestroyWindow(b.overlay_pic);
            let _ = DestroyWindow(b.mouse);
            let _ = DestroyWindow(b.picture);
            drop(b);
            refresh(desktop);
        }
        std::process::exit(0)
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY && BACK.with(|b| b.try_borrow().is_ok_and(|b| b.as_ref().is_some_and(|b| b.picture == h))) { unsafe { PostQuitMessage(0) } } // a area de trabalho foi reiniciada
    if msg == WM_LBUTTONDBLCLK {
        let handled = BACK.with(|b| {
            let Ok(mut state) = b.try_borrow_mut() else { return false };
            let Some(b) = state.as_mut() else { return false };
            if (h != b.picture && h != b.overlay_pic) || !b.cinema || b.icons_visible { return false }
            b.icons_visible = true;
            settings::set("icons_visible", Some("1"));
            b.layers(); b.place_mouse();
            true
        });
        if handled { return LRESULT(0) }
    }
    let done = BACK.with(|b| b.try_borrow_mut().ok().and_then(|mut b| b.as_mut().filter(|b| b.mouse == h || b.overlay_mouse == h).and_then(|b| b.handle(h, msg, wp, lp))));
    done.unwrap_or_else(|| unsafe { DefWindowProcW(h, msg, wp, lp) })
}

impl Back {
    fn over_panel(&self, (x,y): (f64,f64)) -> bool {
        let (l,t,r,b) = self.scene.area();
        self.scene.has_panel() && x >= l && x <= r && y >= t && y <= b
    }

    fn use_overlay(&self) -> bool {
        self.overlay_wall.is_some() || self.wallpaper_live
    }

    fn active_mouse(&self) -> HWND {
        if self.use_overlay() { self.overlay_mouse } else { self.mouse }
    }

    fn cursor_local(&self) -> (f64, f64) {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            ((pt.x - self.mon_pos.0) as f64, (pt.y - self.mon_pos.1) as f64)
        } else {
            self.down
        }
    }

    fn handle(&mut self, h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let here = |s: &Back| {
            if s.pressed && !media::testing() {
                s.cursor_local()
            } else {
                ((s.corner.0 + lp.0 as i16 as i32) as f64, (s.corner.1 + (lp.0 >> 16) as i16 as i32) as f64)
            }
        };
        let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        match msg {
            WM_TIMER if wp.0 == FRAME => self.frame(),
            WM_TIMER => self.check(),
            WM_MEDIA => {
                let had = self.scene.has_panel();
                self.scene.show_media(&self.gpu, media::snap(), self.covered || self.motion == Motion::Still);
                if !self.pressed && had != self.scene.has_panel() { self.place_mouse() }
                self.show_clip();
            }
            WM_VOLUME => self.scene.toast(if lp.0 < 0 { t("No audio", "Sem áudio").into() } else { format!("Volume {:.0}%", lp.0 as f64 / 10.0) }),
            #[cfg(debug_assertions)]
            WM_TEST => self.test(*unsafe { Box::from_raw(lp.0 as *mut String) }),
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)), // nao tira o foco do programa em uso
            WM_SETCURSOR => { unsafe { SetCursor(LoadCursorW(None, if self.hand { IDC_HAND } else { IDC_ARROW }).ok()); } return Some(LRESULT(1)) }
            WM_MOUSEMOVE => {
                let p = here(self);
                if self.pressed && self.drag_seek {
                    // Live knob & timestamp preview while scrubbing the progress bar.
                    self.scene.set_scrub(Some(self.scene.seek_x(p.0)));
                } else if self.pressed && self.drag_panel && (self.dragging || far(p, self.down) > 5.0) {
                    self.dragging = true;
                    self.scene.move_to((self.grab.0 + p.0 - self.down.0, self.grab.1 + p.1 - self.down.1));
                } else if !self.pressed { self.hand = self.scene.hover(Some(p)) }
            }
            WM_LBUTTONDBLCLK if (wp.0 & 0x0008) != 0 && self.over_panel(here(self)) => {
                settings::set(&self.mon_key, None);
                self.scene.reset_place();
                self.place_mouse();
            }
            WM_LBUTTONDBLCLK if self.cinema && self.scene.target(here(self)).is_none() && (!self.over_panel(here(self)) || self.icons_visible) => {
                self.icons_visible = !self.icons_visible;
                settings::set("icons_visible", if self.icons_visible { Some("1") } else { None });
                self.layers(); self.place_mouse();
            }
            WM_LBUTTONDOWN if self.cinema && !self.icons_visible && !self.over_panel(here(self)) && self.scene.verse_target(here(self)).is_none() => {}
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let start = if !media::testing() {
                    self.cursor_local()
                } else {
                    ((self.corner.0 + lp.0 as i16 as i32) as f64, (self.corner.1 + (lp.0 >> 16) as i16 as i32) as f64)
                };
                (self.down, self.down_at, self.grab, self.pressed, self.dragging) = (start, Instant::now(), self.scene.centre, true, false);
                self.hit = self.scene.target(self.down);
                self.drag_seek = matches!(self.hit, Some(Do::Seek(_))) && self.scene.seek_at(self.down).is_some();
                self.drag_panel = self.hit.is_none() && self.over_panel(self.down);
                unsafe { SetCapture(h); }
            }
            WM_LBUTTONUP if self.pressed => {
                let end = if !media::testing() { self.cursor_local() } else { ((self.corner.0 + lp.0 as i16 as i32) as f64, (self.corner.1 + (lp.0 >> 16) as i16 as i32) as f64) };
                let click = !self.dragging && far(end, self.down) < 25.0;
                let was_hit = self.hit.take();
                let was_drag = self.dragging;
                unsafe { let _ = ReleaseCapture(); }
                self.drop(false);
                if !was_drag && let Some(Do::Seek(start_frac)) = was_hit {
                    // Scrubbing the progress bar allows drag even > 25 px; lyric seeks keep their exact timestamp.
                    if self.scene.seek_at(self.down).is_some() {
                        media::send(Do::Seek(self.scene.seek_x(end.0)));
                    } else if click {
                        media::send(Do::Seek(start_frac));
                    }
                } else if click {
                    if let Some(d) = was_hit {
                        media::send(d);
                    } else if self.scene.toggle_at(&self.gpu, self.down) {
                        self.show_clip();
                    }
                }
            }
            WM_CAPTURECHANGED => {
                // Keep `self.pressed` alive whenever the physical left button is still held
                // (even before moving past the 3 px drag threshold); `frame()` finishes the drag
                // cleanly via `GetCursorPos()` / `GetAsyncKeyState(VK_LBUTTON)`.
                let still_held = !media::testing() && unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
                if lp.0 != h.0 as isize && !(self.pressed && still_held) {
                    self.drop(true);
                }
            }
            WM_RBUTTONUP => unsafe { if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(ask_name(self.pid))) { let _ = SetEvent(e); let _ = CloseHandle(e); } },
            WM_MOUSEWHEEL if wp.0 & 4 != 0 => {
                let mut point = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                if unsafe { ScreenToClient(self.host,&mut point) }.as_bool()
                    && self.over_panel(((point.x-self.origin.x) as f64,(point.y-self.origin.y) as f64)) {
                    self.sync_wheel += (wp.0 >> 16) as i16 as i32;
                    let steps = self.sync_wheel / 120;
                    self.sync_wheel %= 120;
                    for _ in 0..steps.unsigned_abs() { self.scene.adjust_sync(steps); }
                }
            }
            WM_MOUSEWHEEL => {
                self.wheel += (wp.0 >> 16) as i16 as i32;
                let n = self.wheel / 24;
                self.wheel -= n * 24;
                if n != 0 && let Some(app) = media::snap().process() {
                    let to = self.active_mouse().0 as isize;
                    std::thread::spawn(move || {
                        let v = volume::change(&app, n as f32 * 0.01).map_or(-1, |v| (v * 1000.0).round() as isize);
                        unsafe { let _ = PostMessageW(Some(HWND(to as _)), WM_VOLUME, WPARAM(0), LPARAM(v)); }
                    });
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn drop(&mut self, commit_seek: bool) {
        let was_seek = self.drag_seek;
        self.pressed = false;
        self.drag_panel = false;
        self.drag_seek = false;
        self.hit = None;
        if commit_seek && was_seek && let Some(frac) = self.scene.scrub_value() {
            media::send(Do::Seek(frac));
        }
        self.scene.set_scrub(None);
        if !std::mem::take(&mut self.dragging) { return }
        settings::set(&self.mon_key, Some(&format!("{:.0},{:.0}", self.scene.centre.0, self.scene.centre.1)));
        self.place_mouse();
    }

    // WinRust puts SysListView32 beside WorkerW, not inside it.
    // Only the designated icon owner toggles global SysListView32 state in multi-monitor mode.
    fn layers(&self) {
        if !self.owns_icons { return }
        let icons = child(self.desktop,w!("SysListView32"),PCWSTR::null());
        unsafe {
            if self.cinema && !self.icons_visible {
                if let Some(h) = icons && IsWindowVisible(h).as_bool() && ShowWindowAsync(h, SW_HIDE).as_bool() {
                    self.hidden_icons.set(Some(h));
                    HIDDEN_ICONS.store(h.0 as isize, Ordering::SeqCst);
                    settings::set("icons_hidden", Some("1"));
                }
            } else if let Some(h) = self.hidden_icons.take() {
                if Some(h) == icons {
                    let ok = ShowWindowAsync(h, SW_SHOWNOACTIVATE).as_bool();
                    if ok || IsWindowVisible(h).as_bool() {
                        HIDDEN_ICONS.store(0, Ordering::SeqCst);
                        settings::set("icons_hidden", None);
                    } else {
                        self.hidden_icons.set(Some(h));
                    }
                } else {
                    HIDDEN_ICONS.store(0, Ordering::SeqCst);
                    settings::set("icons_hidden", None);
                }
            }
        }
    }

    fn place_picture(&self) {
        unsafe {
            if self.use_overlay() {
                // Keep our child window hidden while a live wallpaper renderer occupies Progman
                // so we never fight `rs-wpe-wall` for Z-order.
                if IsWindowVisible(self.picture).as_bool() {
                    let _ = ShowWindow(self.picture, SW_HIDE);
                }
                return;
            }
            let after = child(self.desktop,w!("SysListView32"),PCWSTR::null()).unwrap_or(self.mouse);
            if GetWindow(self.picture,GW_HWNDPREV).ok() != Some(after) || !IsWindowVisible(self.picture).as_bool() {
                let _ = SetWindowPos(self.picture,Some(after),0,0,0,0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }

    fn sync_overlay(&mut self) {
        let prev_anchor = self.overlay_wall.or_else(|| self.wallpaper_live.then_some(self.desktop));
        let next_wall = overlay_wallpaper(self.desktop, self.mon_pos, self.wide, self.high);
        let next_live = live_wallpaper(self.desktop, self.mon_pos, self.wide, self.high);
        let was_on = self.use_overlay();
        self.overlay_wall = next_wall;
        self.wallpaper_live = next_live;
        let now_on = self.use_overlay();
        let next_anchor = self.overlay_wall.or_else(|| self.wallpaper_live.then_some(self.desktop));
        let changed = next_anchor != prev_anchor;
        unsafe {
            if was_on != now_on {
                if !self.mirror.on() {
                    if now_on {
                        let _ = self.gpu.move_to(Some(&self.target), &self.overlay_target);
                    } else {
                        let _ = self.gpu.move_to(Some(&self.overlay_target), &self.target);
                    }
                }
                if !now_on {
                    let _ = ShowWindow(self.overlay_mouse, SW_HIDE);
                    let _ = ShowWindow(self.overlay_pic, SW_HIDE);
                }
                self.place_mouse();
            }
            if let Some(wall) = next_anchor {
                let mut above = GetWindow(wall, GW_HWNDPREV).unwrap_or_default();
                while !above.is_invalid() && (above == self.overlay_pic || above == self.overlay_mouse) {
                    above = GetWindow(above, GW_HWNDPREV).unwrap_or_default();
                }
                let need_z = changed
                    || GetWindow(self.overlay_pic, GW_HWNDPREV).ok() != Some(self.overlay_mouse)
                    || GetWindow(self.overlay_pic, GW_HWNDNEXT).ok() != Some(wall)
                    || !IsWindowVisible(self.overlay_pic).as_bool();
                if need_z {
                    let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER;
                    let mouse_flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                    let anchor = if above.is_invalid() { Some(HWND_TOP) } else { Some(above) };
                    let _ = SetWindowPos(self.overlay_mouse, anchor, 0, 0, 0, 0, mouse_flags);
                    let _ = SetWindowPos(self.overlay_pic, Some(self.overlay_mouse), 0, 0, 0, 0, flags);
                }
            }
        }
    }

    fn hit_signature(rects: &[(f64, f64, f64, f64)], fullscreen: bool) -> u64 {
        let mut sig = 0xcbf29ce484222325u64;
        for &(rl, rt, rr, rb) in rects {
            for v in [rl as i32, rt as i32, rr as i32, rb as i32] {
                sig ^= v as u64;
                sig = sig.wrapping_mul(0x100000001b3);
            }
        }
        sig ^ (fullscreen as u64)
    }

    fn place_mouse(&mut self) {
        // Keep the input window scoped to the panel and visible lyrics so it never
        // covers the whole monitor (WinRust drops clicks on full-monitor child windows).
        let (l, t, r, b) = self.scene.hit_area();
        let (x, y) = ((l as i32).max(0), (t as i32).max(0));
        let (w, mut h) = ((r as i32).min(self.wide) - x, (b as i32).min(self.high) - y);
        if w >= self.wide && h >= self.high && !self.use_overlay() {
            h = (self.high - 1).max(0);
        }
        let show = self.scene.has_panel() || self.scene.has_visible_lyrics();
        let flags = SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        let rects = self.scene.hit_rects();
        self.hit_sig = Self::hit_signature(&rects, false);
        unsafe {
            let active = if self.use_overlay() {
                let _ = ShowWindow(self.mouse, SW_HIDE);
                let _ = SetWindowPos(self.overlay_mouse, None, self.mon_pos.0 + x, self.mon_pos.1 + y, w.max(0), h.max(0), flags | SWP_NOZORDER | SWP_NOOWNERZORDER);
                self.overlay_mouse
            } else {
                let _ = ShowWindow(self.overlay_mouse, SW_HIDE);
                let _ = SetWindowPos(self.mouse, Some(HWND_TOP), self.origin.x + x, self.origin.y + y, w.max(0), h.max(0), flags);
                self.mouse
            };
            if rects.len() <= 1 || w <= 0 || h <= 0 {
                let _ = SetWindowRgn(active, None, false);
            } else {
                let mut combined = HRGN::default();
                for &(rl, rt, rr, rb) in &rects {
                    let (a, b, c, d) = ((rl as i32 - x).clamp(0, w), (rt as i32 - y).clamp(0, h), (rr as i32 - x).clamp(0, w), (rb as i32 - y).clamp(0, h));
                    if c > a && d > b {
                        let part = CreateRectRgn(a, b, c, d);
                        if !part.is_invalid() {
                            if combined.is_invalid() {
                                combined = part;
                            } else {
                                let _ = CombineRgn(Some(combined), Some(combined), Some(part), RGN_OR);
                                let _ = DeleteObject(part.into());
                            }
                        }
                    }
                }
                if !combined.is_invalid() {
                    if SetWindowRgn(active, Some(combined), false) == 0 {
                        let _ = DeleteObject(combined.into());
                    }
                } else {
                    let _ = SetWindowRgn(active, None, false);
                }
            }
        }
        self.corner = (x, y);
        if !self.use_overlay() {
            refresh(self.desktop);
        }
    }

    /// Full Spotify desktop video first when available; falls back to online preview
    /// for Spotify (desktop or web) and other supported music players.
    fn show_clip(&mut self) {
        let m = media::snap();
        let extras = self.scene.has_music();
        let want_mirror = self.design.clip && self.motion != Motion::Still && m.id.is_some() && m.spotify();
        let want_preview = self.design.clip && self.motion != Motion::Still && m.id.is_some() && extras;
        self.mirror.set(want_mirror, want_mirror && !self.covered && (m.playing || self.mirror.on()));
        if self.covered { return }
        if m.artist != self.artist || m.title != self.title {
            (self.artist, self.since, self.title) = (m.artist.clone(), Instant::now(), m.title.clone());
            self.clip.show(&self.gpu, None);
        }
        // Prefer Spotify's full video first when using the desktop app.
        let target = if self.use_overlay() { &self.overlay_target } else { &self.target };
        if want_mirror && self.mirror.found().is_some() {
            if self.mirror.on() {
                if self.mirror.follow() { return }
            } else {
                self.clip.show(&self.gpu, None);
                if self.mirror.open(&self.gpu, CLASS, target, self.mon_pos) { return }
            }
        }
        if self.mirror.on() { self.mirror.close(&self.gpu, target) }
        let fast_preview = settings::text("video_source").as_deref() == Some("best");
        let ready = fast_preview || !m.spotify() || self.since.elapsed() > Duration::from_secs(6);
        let lookup = self.scene.lookup_snap();
        let url = if want_preview && ready { self.videos.get(&lookup) } else { None };
        if !want_preview || ready || url.is_some() || !m.playing { self.clip.show(&self.gpu, url) }
    }

    // ---------- quadros ----------

    fn frame(&mut self) {
        let elapsed = self.last.elapsed();
        let min_ms = frame_pace(self.hz, self.on_battery).1;
        if min_ms > 0 && elapsed < Duration::from_millis(min_ms as u64) { return }
        let dt = elapsed.as_secs_f64().min(0.1);
        self.last = Instant::now();
        self.frames += 1;
        // a janela Personalizar mostra a mudanca enquanto arrasta
        if self.frames.is_multiple_of(4) && !self.pressed {
            let d = Design::load();
            if d != self.design { self.design = d.clone(); self.scene.apply(&self.gpu, d); self.place_mouse(); self.show_clip() }
        }
        if self.scene.poll_browser_check() {
            if !self.pressed { self.place_mouse(); }
            self.show_clip();
        }
        // Keep active panel dragging or seeking locked to the physical mouse button & cursor
        // even if a transient shell message drops Win32 capture or throttles `WM_MOUSEMOVE`.
        if self.pressed && !media::testing() {
            let held = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            let p = self.cursor_local();
            if !held {
                if self.dragging || self.down_at.elapsed() > Duration::from_millis(200) {
                    unsafe { let _ = ReleaseCapture(); }
                    self.drop(true);
                }
            } else if self.drag_seek {
                self.scene.set_scrub(Some(self.scene.seek_x(p.0)));
            } else if self.drag_panel {
                let far = (p.0 - self.down.0).hypot(p.1 - self.down.1);
                if self.dragging || far > 3.0 {
                    self.dragging = true;
                    self.scene.move_to((self.grab.0 + p.0 - self.down.0, self.grab.1 + p.1 - self.down.1));
                }
            }
        }
        let playing = media::snap().playing;
        let new = self.clip.step(&self.gpu, dt, playing) | self.scene.motion_player.step(&self.gpu,dt,playing && self.motion != Motion::Still);
        self.mirror.step(dt);
        let mut p = POINT::default();
        unsafe { let _ = GetCursorPos(&mut p); }
        let lx = p.x - self.mon_pos.0;
        let ly = p.y - self.mon_pos.1;
        let inside = lx >= 0 && ly >= 0 && lx < self.wide && ly < self.high;
        let at = |v: i32, n: i32| if inside { v as f64 * 2.0 / n as f64 - 1.0 } else { 0.0 };
        let force = match self.motion { Motion::Strong => 2.2, Motion::Still => 0.0, _ => 1.0 };
        let beat = self.pulse.step(dt);
        self.scene.set_battery(self.on_battery);
        self.scene.set_spectrum(self.pulse.bands());

        let tunnel_hides_icons = !self.mirror.on()
            && !(self.design.clip && self.clip.image().is_some())
            && playing
            && self.scene.tunnel_visible()
            && self.motion != Motion::Still
            && settings::text("music_tunnel").as_deref() == Some("sim")
            && settings::text("hide_icons_tunnel").as_deref() == Some("sim");
        let cinema = self.mirror.on() || (self.design.clip && self.clip.image().is_some()) || tunnel_hides_icons;
        #[cfg(debug_assertions)]
        let cinema = self.test_cinema.unwrap_or(cinema);
        if cinema != self.cinema && !self.pressed {
            self.cinema = cinema;
            self.icons_visible = false;
            if self.owns_icons { settings::set("icons_visible", None); }
            self.layers(); self.place_mouse();
        }
        let clip = self.clip.image().filter(|_| self.design.clip);
        self.scene.step(dt, at(lx, self.wide), at(ly, self.high), force, beat, self.mirror.on() || clip.is_some());
        let cover = if self.mirror.on() { Cover::Behind }
            else if let Some((t,a)) = clip { Cover::Clip(t,a) }
            else if self.design.scenery == Scenery::Original && (self.wallpaper_live || self.overlay_wall.is_some()) { Cover::Wallpaper }
            else { Cover::None };
        match self.scene.draw(&self.gpu, cover, None, new) {
            Ok(false) => {}
            r => {
                if !self.pressed {
                    let rects = self.scene.hit_rects();
                    if Self::hit_signature(&rects, false) != self.hit_sig {
                        self.place_mouse();
                    }
                }
                if let Some(f) = self.photo.take() && let Ok(p) = self.gpu.photo() { let _ = std::fs::write(f, p.px); }
                if let Err(e) = r.and_then(|_| self.gpu.show()) { log(&format!("backdrop {:?}", e.code())); unsafe { PostQuitMessage(0) } } // a placa de video reiniciou: o widget abre outro
                self.count += 1;
            }
        }
    }

    /// Duas vezes por segundo: coberto por janelas? configuracao mudou? o widget ainda esta aberto?
    fn check(&mut self) {
        unsafe {
            let (mon, _) = target_monitor();
            let mon_setting = settings::text("backdrop_monitor").unwrap_or_else(|| "primary".into());
            let wrong_mode = MON_OVERRIDE.get().is_some() && mon_setting != "all";
            let stop_now = !self.stop_event.is_invalid() && WaitForSingleObject(self.stop_event, 0) == WAIT_OBJECT_0;
            if stop_now || wrong_mode || WaitForSingleObject(self.parent, 0) != WAIT_TIMEOUT || Motion::load() == Motion::Off || !IsWindow(Some(self.host)).as_bool() || (mon.right - mon.left, mon.bottom - mon.top) != (self.wide, self.high) || (mon.left, mon.top) != self.mon_pos || crate::mirror::dpi_at(self.mon_pos.0, self.mon_pos.1) != self.scale { return PostQuitMessage(0) }
        }
        if self.icons_restore_pending && self.owns_icons {
            self.icons_restore_pending = !restore_icons_if_hidden();
        }
        let shared_icons_vis = settings::text("icons_visible").as_deref() == Some("1");
        if shared_icons_vis != self.icons_visible && !self.pressed {
            self.icons_visible = shared_icons_vis;
            self.layers();
            self.place_mouse();
        }
        if self.ticks.is_multiple_of(30) { crate::cache::flush_prune(); }
        // Do not restack or hide capture windows while the user is dragging the panel.
        if self.cinema && !self.icons_visible && !self.pressed { self.layers(); }
        if !self.pressed {
            self.sync_overlay();
            self.place_picture();
        }
        let covered = !self.seen();
        if self.ticks.is_multiple_of(4) {
            self.on_battery = is_on_battery();
            self.hz = refresh_hz(&target_monitor().1);
        }
        if covered != self.covered {
            (self.covered, self.last) = (covered, Instant::now());
            if covered {
                self.clip.step(&self.gpu, 0.0, false);
                self.scene.motion_player.step(&self.gpu, 0.0, false);
            }
            self.show_clip();
            unsafe { if covered { let _ = KillTimer(Some(self.mouse), FRAME); } else { SetTimer(Some(self.mouse), FRAME, frame_pace(self.hz, self.on_battery).0, None); } }
        } else if !covered && self.ticks.is_multiple_of(8) {
            unsafe { SetTimer(Some(self.mouse), FRAME, frame_pace(self.hz, self.on_battery).0, None); }
        }
        let playing = media::snap().playing;
        self.pulse.run(!covered && playing && self.motion != Motion::Still); // sem musica, ninguem le o som
        if covered { return }
        if self.notice_pending && self.scene.has_panel() {
            self.notice_pending = false;
            settings::set("v2_notice", Some("1"));
            self.scene.toast_many(vec![
                crate::tf("New: Lyrics, Motion, Tunnel", "Novo: Letras, Capa, Túnel", "Nouveau : Paroles, Pochette, Tunnel").into(),
                crate::tf("Toggle in Settings…", "Ajuste em Configurações…", "Réglable dans Paramètres…").into(),
                crate::tf("Lyrics & motion go online", "Letras e capa usam internet", "Paroles et pochettes en ligne").into(),
            ]);
        }
        self.motion = Motion::load();
        self.scene.show_time();
        self.show_clip();
        if !self.pressed {
            let rects = self.scene.hit_rects();
            let sig = Self::hit_signature(&rects, false);
            let (l, t, r, b) = self.scene.hit_area();
            let (nx, ny) = ((l as i32).max(0), (t as i32).max(0));
            let (nw, nh) = ((r as i32).min(self.wide) - nx, (b as i32).min(self.high) - ny);
            let mut wr = RECT::default();
            let active = self.active_mouse();
            if sig != self.hit_sig || unsafe { GetWindowRect(active, &mut wr) }.is_ok()
                && (((wr.right - wr.left) - nw).abs() > 8 || ((wr.bottom - wr.top) - nh).abs() > 8
                    || (nx - self.corner.0).abs() > 8 || (ny - self.corner.1).abs() > 8)
            {
                self.place_mouse();
            }
        }
        self.ticks += 1;
        if self.ticks.is_multiple_of(2) { self.scene.show_clock() }
        // Re-sample the live or static desktop wallpaper every ~3 s while idle so the clock
        // always matches wallpaper changes (including animated wallpaper apps).
        if !self.pressed && !self.scene.has_music() && self.ticks.is_multiple_of(6) && let Some(col) = self.sample_wallpaper_color() {
            self.scene.set_wall_color(Some(col));
        }
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
            let at = WindowFromPoint(p);
            if !self.pressed && !media::testing() && at != self.mouse && at != self.overlay_mouse { self.scene.hover(None); }
        }
    }

    /// Sample sparse uncovered desktop/live-wallpaper pixels to theme the idle clock
    /// automatically when any static or animated wallpaper changes.
    fn sample_wallpaper_color(&self) -> Option<crate::theme::Rgb> {
        unsafe {
            let hdc = GetDC(None);
            if hdc.is_invalid() { return None }
            let mut samples = Vec::with_capacity(60);
            let (ox, oy, w, h) = (self.mon_pos.0, self.mon_pos.1, self.wide, self.high);
            for gy in 0..6 {
                for gx in 0..10 {
                    let lx = (2 * gx + 1) * w / 20;
                    let ly = (2 * gy + 1) * (h - 90).max(60) / 12;
                    // Skip the active clock corner so the clock never samples its own text.
                    let skip_corner = match self.design.clock {
                        Corner::LowRight => lx > w * 3 / 4 && ly > h * 3 / 4,
                        Corner::LowLeft => lx < w / 4 && ly > h * 3 / 4,
                        Corner::TopRight => lx > w * 3 / 4 && ly < h / 4,
                        Corner::TopLeft => lx < w / 4 && ly < h / 4,
                        Corner::Hidden => false,
                    };
                    if skip_corner { continue }
                    let pt = POINT { x: ox + lx, y: oy + ly };
                    let hit = WindowFromPoint(pt);
                    if hit.is_invalid() { continue }
                    let root = GetAncestor(hit, GA_ROOT);
                    let is_wall = root == self.desktop
                        || self.overlay_wall.is_some_and(|w| root == w)
                        || root == self.overlay_pic;
                    if !is_wall { continue }
                    let px = GetPixel(hdc, pt.x, pt.y);
                    if px.0 != CLR_INVALID {
                        let c = px.0;
                        samples.push(((c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8));
                    }
                }
            }
            ReleaseDC(None, hdc);
            (samples.len() >= 4).then(|| crate::cover::vivid_samples(&samples)).flatten()
        }
    }

    /// Alguma parte do monitor ainda mostra a area de trabalho?
    fn seen(&self) -> bool {
        if let Some(f) = self.forced { return f }
        unsafe {
            // bloqueado, a area de trabalho em uso e outra: ninguem ve
            let Ok(d) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) else { return false };
            let _ = CloseDesktop(d);
            (0..54).any(|i| {
                let (x, y) = (i % 9, i / 9);
                let h = WindowFromPoint(POINT {
                    x: self.mon_pos.0 + (2 * x + 1) * self.wide / 18,
                    y: self.mon_pos.1 + (2 * y + 1) * (self.high - 40) / 12,
                });
                if h.is_invalid() { return false }
                let root = GetAncestor(h, GA_ROOT);
                root == self.desktop
                    || self.overlay_wall.is_some_and(|w| root == w)
                    || root == self.overlay_pic
                    || root == self.overlay_mouse
            })
        }
    }

    /// Comandos dos testes, pela entrada padrao.
    #[cfg(debug_assertions)]
    fn test(&mut self, line: String) {
        match line.as_str() {
            #[cfg(debug_assertions)]
            "cinema-on" => self.test_cinema = Some(true),
            #[cfg(debug_assertions)]
            "cinema-off" => self.test_cinema = Some(false),
            #[cfg(debug_assertions)]
            "cinema-panic" => panic!("synthetic backdrop panic"),
            "ver" => self.forced = Some(true),
            "cobrir" => self.forced = Some(false),
            "quadros" => { println!("QUADROS {:.1}", self.count as f64 / self.counted.elapsed().as_secs_f64()); (self.count, self.counted) = (0, Instant::now()) }
            "pontos" => println!("PONTOS {},{} {}", self.corner.0, self.corner.1, self.scene.spots()),
            "estado" => { let m = media::snap(); println!("ESTADO {} | tocando {} | aleatorio {} | repetir {:?} | parte {:.2} | espelho {} | previa {:?} | coberto {}", m.title, m.playing, m.shuffle, m.repeat, m.part(), self.mirror.on(), self.clip.image().map(|i| (i.0.w, i.0.h, i.1)), self.covered) }
            l => if let Some(f) = l.strip_prefix("foto ") { self.photo = Some(f.into()); self.scene.move_to(self.scene.centre) },
        }
    }
}

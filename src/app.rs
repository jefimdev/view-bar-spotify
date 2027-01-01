//! Liga tudo: janelas, avisos do Windows, atalhos e o que cada item do menu faz.
use crate::{backdrop, bars, cover, customize, design::*, gfx::*, hotkeys, media::{self, Snap}, settings, theme::{self, Rgb, Theme}, volume, widget::*};
use std::{cell::RefCell, process::{Child, Command}, sync::{Arc, atomic::{AtomicIsize, AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, Graphics::{Direct2D::*, Gdi::*}, System::{LibraryLoader::GetModuleHandleW, Threading::*}, UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*}}, core::*};

const WM_MEDIA: u32 = WM_APP + 1;
const WM_VOLUME: u32 = WM_APP + 2;
const WM_KEEP: u32 = WM_APP + 3;
const WM_PICK: u32 = WM_APP + 4;
const WM_KEYS: u32 = WM_APP + 5;
const FRAME: usize = 1;
const SLOW: usize = 2;
const RIDE: usize = 3; // olha onde a barra esta: ela desce e sobe com uma animacao curta
const MENU_WATCH: usize = 4;

pub struct Icons { pub prev: ID2D1PathGeometry, pub next: ID2D1PathGeometry, pub play: ID2D1PathGeometry, pub pause: ID2D1PathGeometry, pub arrow: ID2D1PathGeometry, pub note: ID2D1PathGeometry, pub logo: [ID2D1PathGeometry; 3], pub shuffle: Option<Text>, pub repeat: Option<Text>, pub once: Option<Text> }

pub struct App {
    pub gfx: Gfx, pub m: Arc<Snap>, pub theme: Theme, pub accent: Rgb, pub glass: bool, pub font: String, pub icons: Icons,
    last_frame: Instant, pub hidden: bool, pub pulse: volume::Pulse, main: HWND, wheel: i32, riding: bool,
    // janelas emprestadas para fora durante o uso delas
    card: RefCell<Card>, menu: RefCell<Menu>, menu_on: bool, menu_was_down: bool, back: Back,
    vol_seq: AtomicU64, vol_shown: u64,
}

/// O processo do fundo 3D (suporta 1 ou todos os monitores).
#[derive(Default)]
struct Back { children: Vec<(usize, Child)>, stopping: Vec<(Child, Instant)>, mode: String, opened: Option<Instant>, next: Option<Instant>, quick: u32, looked: Option<Instant> }

static MAIN: AtomicIsize = AtomicIsize::new(0);
fn tell(msg: u32) { unsafe { let _ = PostMessageW(Some(HWND(MAIN.load(Relaxed) as _)), msg, WPARAM(0), LPARAM(0)); } }
/// O movimento do fundo mudou: abre agora, se for o caso.
pub fn keep() { tell(WM_KEEP) }
/// Abre a escolha de imagem, fora de qualquer outra tarefa da janela.
pub fn pick() { tell(WM_PICK) }
/// Re-register global hotkeys immediately after editing them in Settings.
pub fn reload_hotkeys() { tell(WM_KEYS) }
pub fn ask_name(pid: u32) -> String { format!("ViewBarSpotify.rust.personalizar.{pid}") }
pub fn stop_name(pid: u32) -> String { format!("ViewBarSpotify.rust.stop.{pid}") }

fn signal_stop(child_pid: u32) {
    unsafe {
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(stop_name(child_pid))) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
        }
    }
}

thread_local!(static ALL: RefCell<Option<(App, Vec<Widget>)>> = const { RefCell::new(None) });

pub fn post_close(h: HWND) { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }

fn window(class: PCWSTR, title: PCWSTR, active: bool) -> Result<HWND> {
    let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if active { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE };
    unsafe { CreateWindowExW(ex, class, title, WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None) }
}

impl App {
    fn new(main: HWND, card: HWND, menu: HWND, sub: HWND) -> Result<App> {
        let g = Gfx::new()?;
        let p = |s| g.path(s);
        let fluent = g.font(&["Segoe Fluent Icons".into(), "Segoe MDL2 Assets".into()]);
        let sign = |s| g.text(s, &fluent, 13.0, false, None, 50.0, 1.0);
        let icons = Icons {
            prev: p("M0,0 H1.6 V9 H0 Z M9,0 V9 L2.4,4.5 Z")?, next: p("M0,0 V9 L6.6,4.5 Z M7.4,0 H9 V9 H7.4 Z")?,
            play: p("M0,0 V11 L9.5,5.5 Z")?, pause: p("M0,0 H3 V11 H0 Z M6,0 H9 V11 H6 Z")?, arrow: p("M0,0 L3.5,3.5 L0,7")?,
            note: p("M7,2 L17,0.5 V13.5 A3,2.6 0 1 1 15,11 V5 L9,6 V16 A3,2.6 0 1 1 7,13.5 Z")?,
            logo: [p("M4.2,7.2 Q10.5,5.2 16,8.2")?, p("M4.9,10.6 Q10.2,9 14.9,11.5")?, p("M5.5,13.8 Q10,12.5 13.8,14.6")?],
            shuffle: sign("\u{E8B1}"), repeat: sign("\u{E8EE}"), once: sign("\u{E8ED}"),
        };
        let mut a = App { gfx: g, m: Default::default(), theme: Theme::default(), accent: Rgb(0, 0, 0), glass: false, font: String::new(), icons, last_frame: Instant::now(), hidden: false, pulse: volume::Pulse::default(), main, wheel: 0, riding: false, card: Card::new(card).into(), menu: Menu::new(menu, sub).into(), menu_on: false, menu_was_down: false, back: Back::default(), vol_seq: AtomicU64::new(0), vol_shown: 0 };
        a.look();
        Ok(a)
    }

    /// Le o estilo escolhido e as cores da barra; true quando algo mudou.
    fn look(&mut self) -> bool {
        let (t, glass) = (theme::load(), settings::glass());
        let accent = if settings::cover_color() { self.m.color.map(|c| cover::readable(c, t.bg)) } else { None }.unwrap_or(t.accent);
        if t == self.theme && glass == self.glass && accent == self.accent { return false }
        self.font = self.gfx.font(&t.fonts);
        (self.theme, self.glass, self.accent) = (t, glass, accent);
        true
    }

    /// Abre o fundo 3D quando ligado, e de novo se a area de trabalho reiniciar. Ele fecha sozinho ao ser desligado.
    fn keep_backdrop(&mut self, now: bool) {
        let b = &mut self.back;
        // Drain gracefully stopping backdrop processes; force-kill only after 1.5 s if hung.
        let mut still_stopping = Vec::with_capacity(b.stopping.len());
        for (mut c, since) in b.stopping.drain(..) {
            match c.try_wait() {
                Ok(Some(_)) | Err(_) => {}
                Ok(None) if since.elapsed() >= Duration::from_millis(1500) => { let _ = c.kill(); let _ = c.wait(); }
                Ok(None) => still_stopping.push((c, since)),
            }
        }
        b.stopping = still_stopping;

        if !now && b.looked.is_some_and(|l| l.elapsed() < Duration::from_secs(9)) { return }
        b.looked = Some(Instant::now());
        if Motion::load() == Motion::Off {
            let t = Instant::now();
            for (_, c) in b.children.drain(..) {
                signal_stop(c.id());
                b.stopping.push((c, t));
            }
            b.mode.clear();
            return;
        }
        let want_mode = settings::text("backdrop_monitor").unwrap_or_else(|| "primary".into());
        if b.mode != want_mode {
            let t = Instant::now();
            let mut drained: Vec<Child> = Vec::new();
            for (_, c) in b.children.drain(..) {
                signal_stop(c.id());
                drained.push(c);
            }
            // Wait up to 120 ms total across all exiting children so replacements release ownership smoothly.
            let wait_until = Instant::now() + Duration::from_millis(120);
            while !drained.is_empty() && Instant::now() < wait_until {
                drained.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
                if !drained.is_empty() {
                    std::thread::sleep(Duration::from_millis(15));
                }
            }
            for c in drained {
                b.stopping.push((c, t));
            }
            b.mode = want_mode.clone();
            b.quick = 0;
            b.next = None;
        }
        let target_count = if want_mode == "all" { backdrop::monitor_count().max(1) } else { 1 };
        let mut alive = Vec::with_capacity(b.children.len());
        let mut died = false;
        for (idx, mut c) in b.children.drain(..) {
            if matches!(c.try_wait(), Ok(None)) {
                if want_mode == "all" && idx > target_count {
                    signal_stop(c.id());
                    b.stopping.push((c, Instant::now()));
                } else {
                    alive.push((idx, c));
                }
            } else {
                died = true;
            }
        }
        b.children = alive;
        let missing: Vec<usize> = if want_mode == "all" {
            (1..=target_count).filter(|idx| !b.children.iter().any(|(i, _)| i == idx)).collect()
        } else if b.children.is_empty() {
            vec![0]
        } else {
            vec![]
        };
        if missing.is_empty() { return }
        if died && !now {
            b.quick = if b.opened.is_some_and(|o| o.elapsed() < Duration::from_secs(30)) { b.quick + 1 } else { 0 };
            b.next = (b.quick > 0).then(|| Instant::now() + Duration::from_secs((5u64 << b.quick.min(6)).min(300)));
            if b.quick == 3 { crate::log("backdrop closes right after opening") }
        }
        if now { (b.quick, b.next) = (0, None) }
        if b.next.is_some_and(|n| n > Instant::now()) || backdrop::desktop().is_none() { return }
        b.opened = Some(Instant::now());
        if let Ok(exe) = std::env::current_exe() {
            let pid_s = std::process::id().to_string();
            for idx in missing {
                let spawn = if want_mode == "all" {
                    Command::new(&exe).args(["--fundo", &pid_s, "--mon", &idx.to_string()]).spawn()
                } else {
                    Command::new(&exe).args(["--fundo", &pid_s]).spawn()
                };
                if let Ok(c) = spawn.inspect_err(|_| crate::log("backdrop: start")) {
                    b.children.push((idx, c));
                }
            }
        }
    }

    pub fn menu_open(&self) -> bool { self.menu_on }
    pub fn backdrop_on_primary(&self) -> bool { self.back.children.iter().any(|(i, _)| *i == 0 || *i == 1) }
    pub fn stop_backdrops(&mut self) {
        for (_, c) in self.back.children.drain(..) {
            signal_stop(c.id());
            self.back.stopping.push((c, Instant::now()));
        }
    }
    pub fn card_of(&self, w: usize) -> bool { self.card.borrow().owner == Some(w) }
    pub fn card_hover(&self) -> bool { self.card.borrow().hover }
    pub fn close_card(&self, w: usize) { let mut c = self.card.borrow_mut(); if c.owner == Some(w) { c.close() } }
    pub fn open_card(&mut self, w: usize) { self.card.borrow_mut().owner.replace(w); }

    pub fn open_player(&self) {
        if self.m.spotify() { link(w!("spotify:")) } else if let Some(p) = self.m.process() { bars::focus_matching(&p, &self.m.title) }
    }

    fn change_volume(&self, step: f32) {
        let (Some(app), main) = (self.m.process(), self.main.0 as isize) else { return };
        let seq = self.vol_seq.fetch_add(1, Relaxed) + 1;
        std::thread::spawn(move || {
            let v = volume::change(&app, step).map_or(-1, |v| (v * 1000.0) as isize);
            unsafe { let _ = PostMessageW(Some(HWND(main as _)), WM_VOLUME, WPARAM(seq as usize), LPARAM(v)); }
        });
    }
}

fn link(to: PCWSTR) { unsafe { ShellExecuteW(None, w!("open"), to, None, None, SW_SHOWNORMAL); } }

fn screen(h: HWND) -> RECT {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi); }
    mi.rcMonitor
}

/// Desenha o que precisa e marca o proximo quadro; parado e escondido, nada fica marcado.
fn frame(a: &mut App, all: &mut [Widget]) {
    let dt = a.last_frame.elapsed().as_secs_f64().clamp(0.004, 0.1);
    a.last_frame = Instant::now();
    let eq_on = a.m.playing && !a.hidden && all.iter().any(|w| w.shown && w.has_eq());
    a.pulse.run(eq_on);
    if eq_on { let _ = a.pulse.step(dt); }
    let mut next = all.iter_mut().map(|w| w.frame(a)).min().unwrap_or(u32::MAX);
    let mut c = a.card.borrow_mut();
    if let Some(w) = c.owner {
        // o cartao abre no quadro seguinte ao pedido, ja com o lugar da pilula
        c.place(w, all[w].pill_rect());
        c.draw(a);
        next = next.min(if c.moving() { 15 } else { 500 });
    }
    drop(c);
    unsafe { if next == u32::MAX { let _ = KillTimer(Some(a.main), FRAME); } else { SetTimer(Some(a.main), FRAME, next.max(10), None); } }
    // so com um widget aparecendo; ja marcado, fica como esta: marcar de novo recomeca a espera
    let shown = all.iter().any(|w| w.shown);
    if std::mem::replace(&mut a.riding, shown) != shown { unsafe { if shown { SetTimer(Some(a.main), RIDE, 40, None); } else { let _ = KillTimer(Some(a.main), RIDE); } } }
}

/// Leva cada widget com a barra dele. Devagar com ela parada; no ritmo mais rapido de um timer enquanto ela anda.
fn ride(a: &mut App, all: &mut [Widget]) {
    let mut moving = false;
    for w in all.iter_mut() { moving |= w.ride(a); }
    unsafe { SetTimer(Some(a.main), RIDE, if moving { 10 } else { 40 }, None); }
}

fn make_bars(a: &mut App, all: &mut Vec<Widget>) {
    while all.len() < (1 + bars::others().len()).min(4) {
        let Ok(h) = window(w!("ViewBarSpotify"), w!("View Bar Spotify"), false) else { return };
        let mut w = Widget::new(all.len(), h);
        w.on_media(a); // uma barra criada depois ja encontra a musica tocando
        all.push(w);
    }
}

fn act(a: &mut App, all: &mut [Widget], owner: usize, what: Act) {
    match what {
        Act::Motion(m) => { m.save(); a.keep_backdrop(true) }
        Act::Lyrics => { let on = settings::lyrics(); settings::set("lyrics", Some(if on { "nao" } else { "sim" })); }
        Act::Tunnel => { let on = settings::text("music_tunnel").as_deref() == Some("sim"); settings::set("music_tunnel", if on { None } else { Some("sim") }); }
        Act::ToggleIcons => {
            let cur = settings::text("icons_visible").as_deref() == Some("1");
            settings::set("icons_visible", if cur { None } else { Some("1") });
        }
        Act::ClearCache => crate::cache::clear(),
        Act::Reset3d => backdrop::clear_saved_positions(),
        Act::Custom => customize::open(),
        Act::Restart => {
            a.stop_backdrops();
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).spawn();
            }
            unsafe { PostQuitMessage(0) }
        }
        Act::Reset => all[owner].set_offset(None),
        Act::Hide => {
            a.hidden = true;
            for w in all.iter_mut() { w.place(a) }
        }
        Act::Quit => {
            a.stop_backdrops();
            unsafe { PostQuitMessage(0) }
        }
        Act::Credits => link(w!("https://github.com/jefimdev/view-bar-spotify")),
    }
    relook(a, all);
    for w in all { w.fit_width(a); w.place(a) }
}

fn relook(a: &mut App, all: &mut [Widget]) { if a.look() { for w in all { w.restyle(a) } } }

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_PICK { customize::pick_image(); return LRESULT(0) }
    // uma chamada nossa ao Windows pode voltar aqui no meio: essas ficam com o tratamento normal
    let done = ALL.with(|c| c.try_borrow_mut().ok().and_then(|mut c| c.as_mut().and_then(|(a, all)| handle(a, all, h, msg, wp, lp))));
    done.unwrap_or_else(|| unsafe { DefWindowProcW(h, msg, wp, lp) })
}

fn handle(a: &mut App, all: &mut Vec<Widget>, h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let ok = Some(LRESULT(0));
    let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
    let track = || unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); };
    if h == a.main {
        match msg {
            WM_MEDIA => { a.m = media::snap(); relook(a, all); for w in all.iter_mut() { w.on_media(a) } }
            WM_VOLUME => {
                let seq = wp.0 as u64;
                if seq >= a.vol_shown {
                    a.vol_shown = seq;
                    let v = (lp.0 >= 0).then_some(lp.0 as f32 / 1000.0);
                    for w in all.iter_mut() { w.show_volume(a, v) }
                }
            }
            WM_KEEP => {
                a.keep_backdrop(true);
                relook(a, all);
                for w in all.iter_mut() { w.fit_width(a); w.place(a) }
            }
            WM_KEYS => hotkeys::start(a.main),
            WM_TIMER if wp.0 == SLOW => {
                crate::cache::flush_prune();
                a.keep_backdrop(false);
                make_bars(a, all);
                if !all.iter().any(|w| w.shown) { return ok }
                relook(a, all);
            }
            WM_TIMER if wp.0 == RIDE => { ride(a, all); return ok }
            WM_TIMER if wp.0 == MENU_WATCH => {
                if !a.menu_on {
                    unsafe { let _ = KillTimer(Some(a.main), MENU_WATCH); }
                    return ok;
                }
                let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_MBUTTON.0 as i32) < 0 };
                let rising = down && !a.menu_was_down;
                a.menu_was_down = down;
                if rising {
                    let mut p = POINT::default();
                    let inside = unsafe { GetCursorPos(&mut p) }.is_ok() && a.menu.borrow().contains(p);
                    if !inside {
                        a.menu.borrow_mut().close();
                        a.menu_on = false;
                        unsafe { let _ = KillTimer(Some(a.main), MENU_WATCH); }
                    }
                }
                return ok;
            }
            WM_TIMER => {}
            WM_HOTKEY => match wp.0 {
                1 => { a.hidden = !a.hidden; for w in all.iter_mut() { w.place(a) } }
                2 | 3 => a.change_volume(if wp.0 == 2 { 0.05 } else { -0.05 }),
                4 => {
                    let next = if Motion::load() == Motion::Off { Motion::Calm } else { Motion::Off };
                    next.save();
                    a.keep_backdrop(true);
                }
                5 => {
                    let on = settings::lyrics();
                    settings::set("lyrics", Some(if on { "nao" } else { "sim" }));
                }
                6 => {
                    let on = settings::text("music_tunnel").as_deref() == Some("sim");
                    settings::set("music_tunnel", if on { None } else { Some("sim") });
                }
                7 | 8 if settings::lyrics() => {
                    let cur = settings::text("lyrics_offset_ms").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                    let next = (cur + if wp.0 == 7 { 50 } else { -50 }).clamp(-5000, 5000);
                    settings::set("lyrics_offset_ms", Some(&next.to_string()));
                }
                _ => {}
            },
            _ => return None,
        }
        frame(a, all);
        return ok;
    }
    if let Some(i) = all.iter().position(|w| w.hwnd == h) {
        let w = &mut all[i];
        match msg {
            WM_MOUSEMOVE => { track(); w.mouse_move(a, x, y) }
            WM_MOUSELEAVE if wp.0 == 0 && media::testing() => {} // nos testes o mouse de verdade nao esta aqui
            WM_MOUSELEAVE => w.mouse_leave(a),
            WM_LBUTTONDOWN => { w.mouse_down(a, x, y); unsafe { SetCapture(h); } }
            WM_LBUTTONUP => { w.mouse_up(a, x, y); unsafe { let _ = ReleaseCapture(); } track() }
            WM_CAPTURECHANGED => w.mouse_up(a, i32::MIN / 4, 0),
            WM_MOUSEWHEEL => {
                // 5% por clique; touchpad e roda fina mandam pedacos, que somam ate dar 1%
                a.wheel += (wp.0 >> 16) as i16 as i32;
                let n = a.wheel / 24;
                a.wheel -= n * 24;
                if n != 0 { a.change_volume(n as f32 * 0.01) }
            }
            WM_RBUTTONUP => {
                a.close_card(i);
                let pill = w.pill_rect();
                a.menu_on = true;
                a.menu_was_down = false;
                a.menu.borrow_mut().open(a, i, pill, screen(h));
                unsafe { SetTimer(Some(a.main), MENU_WATCH, 40, None); }
            }
            WM_SETCURSOR => return Some(LRESULT(1)),
            _ => return None,
        }
        frame(a, all);
        return ok;
    }
    let card = a.card.borrow().hwnd == h;
    if card {
        let mut c = a.card.borrow_mut();
        let owner = c.owner;
        match msg {
            WM_MOUSEMOVE => { track(); c.hot = c.hit(x, y); if std::mem::replace(&mut c.hover, true) { drop(c); frame(a, all); return ok } }
            WM_MOUSELEAVE if wp.0 == 0 && media::testing() => {}
            WM_MOUSELEAVE => { c.hover = false; c.hot = Hit::None }
            WM_LBUTTONDOWN => { c.mouse_down(x, y); return ok }
            WM_LBUTTONUP => { c.mouse_up(x, y); return ok }
            _ => return None,
        }
        let on = c.hover;
        drop(c);
        if let Some(i) = owner { all[i].set_over(a, on) }
        frame(a, all);
        return ok;
    }
    let (root, sub, owner) = { let m = a.menu.borrow(); (m.root.hwnd == h, m.sub.hwnd == h, m.owner) };
    if !root && !sub { return None }
    let mut close = false;
    let picked = {
        let mut m = a.menu.borrow_mut();
        match msg {
            WM_MOUSEMOVE => { m.mouse_move(a, sub, y, screen(h)); None }
            // o submenu nao pode virar a janela ativa: o menu fecharia (WM_ACTIVATE abaixo) antes de o clique chegar.
            // WS_EX_NOACTIVATE nao basta quando a janela ativa, o proprio menu, e do mesmo programa
            WM_MOUSEACTIVATE if sub => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_LBUTTONDOWN => { m.mouse_down(); None }
            WM_LBUTTONUP => m.click(sub, y),
            WM_KEYDOWN => m.key(a, wp.0 as u32, screen(h)),
            WM_CLOSE => { close = true; None }
            WM_ACTIVATE if root && wp.0 as u16 == 0 => { close = true; None }
            _ => return None,
        }
    };
    if picked.is_some() || close {
        a.menu.borrow_mut().close();
        a.menu_on = false;
        unsafe { let _ = KillTimer(Some(a.main), MENU_WATCH); }
    }
    if let (Some(p), Some(o)) = (picked, owner) { act(a, all, o, p); frame(a, all) }
    ok
}

pub fn run() -> Result<()> {
    unsafe {
        let class = w!("ViewBarSpotify");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(None)?.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        let pid = std::process::id();
        let close = CreateEventW(None, false, false, w!("ViewBarSpotify.rust.close"))?; // antes de tudo, para nenhum "off" se perder
        let close_pid = CreateEventW(None, false, false, &HSTRING::from(format!("ViewBarSpotify.rust.close.{pid}")))?;
        let main = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("View Bar Spotify main"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)?;
        MAIN.store(main.0 as isize, Relaxed);
        let ask = CreateEventW(None, false, false, &HSTRING::from(ask_name(pid)))?; // o botao direito no painel do fundo 3D pede a janela Personalizar
        let mut a = App::new(main, window(class, w!("View Bar Spotify card"), false)?, window(class, w!("View Bar Spotify menu"), true)?, window(class, w!("View Bar Spotify submenu"), false)?)?;
        let mut all = vec![];
        make_bars(&mut a, &mut all);
        a.keep_backdrop(true);
        backdrop::restore_icons_if_hidden();
        if Motion::load() == Motion::Off { std::thread::spawn(crate::mirror::rescue); }
        ALL.set(Some((a, all)));
        hotkeys::start(main);
        let to = main.0 as isize;
        media::start(192, move |_| { let _ = PostMessageW(Some(HWND(to as _)), WM_MEDIA, WPARAM(0), LPARAM(0)); });
        SetTimer(Some(main), SLOW, 2000, None);
        let mut msg = MSG::default();
        loop {
            match MsgWaitForMultipleObjects(Some(&[close, close_pid, ask]), false, INFINITE, QS_ALLINPUT) {
                WAIT_OBJECT_0 => break,
                r if r.0 == WAIT_OBJECT_0.0 + 1 => break,
                r if r.0 == WAIT_OBJECT_0.0 + 2 => customize::open(),
                WAIT_FAILED => { crate::log("MsgWaitForMultipleObjects failed"); break }
                _ => {}
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { finish() }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        finish()
    }
}

/// Solta as janelas e o desenho enquanto o Windows ainda esta inteiro, e sai sem esperar a tarefa da musica.
fn finish() -> ! {
    let all = ALL.with(|c| c.borrow_mut().take());
    drop(all);
    std::process::exit(0)
}

//! Modern sidebar Settings window drawn in Direct2D inside the main widget process.
//! Every change writes to `settings.ini` and applies live on the desktop and taskbar.
use crate::{app, backdrop, design::*, gfx::*, settings, t, tf, theme::Rgb, widget::TITLES};
use std::cell::RefCell;
use windows::{Win32::{Foundation::*, Graphics::{Direct2D::{ID2D1Bitmap, ID2D1PathGeometry}, Dwm::*, Gdi::*}, System::{Com::*, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::CF_UNICODETEXT, Registry::*}, UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, Shell::{Common::COMDLG_FILTERSPEC, *}, WindowsAndMessaging::*}}, core::*};

const CLASS: PCWSTR = w!("ViewBarSpotifyCustomize");
const WIN_W: f64 = 700.0;
const WIN_H: f64 = 580.0;
const SIDE_W: f64 = 196.0;
const TOP_H: f64 = 74.0;
const PAD_X: f64 = 24.0;
const TAB_COUNT: usize = 4;

const REPO_URL: &str = "https://github.com/jefimdev/view-bar-spotify";
const CREATOR_URL: &str = "https://github.com/jefimdev";
const CONTRIB_URL: &str = "https://github.com/3rgoune";
const AVATAR_JEFIM_URL: &str = "https://avatars.githubusercontent.com/u/100502601?v=4";
const AVATAR_CONTRIB_URL: &str = "https://avatars.githubusercontent.com/u/154807031?v=4";
const TIMER_LIVE: usize = 2;
const WM_AVATAR: u32 = WM_APP + 10;

// Clean vector icons in 24x24 space (M/L/H/V/Q/A/Z only, matching gfx::Gfx::path).
const GITHUB_SVG: &str = "M12,1.5 Q17.2,1.5 20.2,4.8 Q22.8,7.9 22.5,12.5 Q22.2,16.8 19.3,19.7 Q17.4,21.6 15.2,22.3 Q14.6,22.4 14.5,21.8 L14.5,18.9 Q14.5,17.4 13.7,16.6 Q16.6,16.3 18.0,15.0 Q19.3,13.6 19.3,10.7 Q19.3,8.9 18.1,7.6 Q18.5,6.2 17.9,4.7 Q16.7,4.5 14.7,5.9 Q13.4,5.5 12.0,5.5 Q10.6,5.5 9.3,5.9 Q7.3,4.5 6.1,4.7 Q5.5,6.2 5.9,7.6 Q4.7,8.9 4.7,10.7 Q4.7,13.6 6.0,15.0 Q7.4,16.3 10.3,16.6 Q9.6,17.3 9.5,18.6 Q8.4,19.1 7.4,18.9 Q6.7,18.7 6.2,17.8 Q5.6,16.8 4.6,16.7 Q4.3,16.7 4.4,17.0 Q4.9,17.4 5.5,18.3 Q6.1,19.5 7.1,19.9 Q8.2,20.3 9.5,20.0 L9.5,21.8 Q9.4,22.4 8.8,22.3 Q6.6,21.6 4.7,19.7 Q1.8,16.8 1.5,12.5 Q1.2,7.9 3.8,4.8 Q6.8,1.5 12,1.5 Z";
const ICON_GENERAL: &str = "M4,7 H12 M16,7 H20 M14,4.5 V9.5 M4,17 H8 M12,17 H20 M10,14.5 V19.5 M4,12 H16 M18,9.5 V14.5";
const ICON_MUSIC: &str = "M9,18 V6 L19,4 V16 M9,18 A2.5,2.5 0 1 1 6.5,15.5 A2.5,2.5 0 0 1 9,18 M19,16 A2.5,2.5 0 1 1 16.5,13.5 A2.5,2.5 0 0 1 19,16";
const ICON_VISUALS: &str = "M12,3 L14.4,9.6 L21,12 L14.4,14.4 L12,21 L9.6,14.4 L3,12 L9.6,9.6 Z";
const ICON_ABOUT: &str = "M12,3 A9,9 0 1 1 11.99,3 Z M12,11 V16.5 M12,7.4 V8.0";

type List = Vec<(String, String)>;
enum Kind {
    Head,
    Note,
    Choice(&'static str, List),
    Num(&'static str, i32, i32, i32, &'static str),
    Switch(&'static str),
    SwitchOff(&'static str),
    Write(&'static str, usize),
    Push(Run),
    Link(&'static str, &'static str, Badge),
}
#[derive(Clone, Copy)]
enum Badge { None, GitHub, Avatar(&'static str, &'static str) }
#[derive(Clone, Copy)]
enum Run { Places, Pick, Restore, ClearCache }
struct Item { tab: usize, kind: Kind, name: &'static str, desc: &'static str, y: f64, h: f64, grp_first: bool, grp_last: bool }

#[derive(Clone, Copy, PartialEq)]
enum CreditHit { Repo, Creator }

struct Icons {
    arrow: ID2D1PathGeometry,
    gh: ID2D1PathGeometry,
    tabs: [ID2D1PathGeometry; TAB_COUNT],
}

struct Win {
    hwnd: HWND, g: Gfx, font: String, dark: bool, base_accent: Rgb, cur_accent: Rgb, phase: f64, scale: f64, w: f64, h: f64,
    tab: usize, scroll: f64, total: f64, icons: Icons,
    items: Vec<Item>, focus: Option<usize>, keys: bool, drop: Option<(usize, usize)>, drop_scroll: usize, drag: Option<usize>,
    bar: Option<f64>, over: (f64, f64), hand: bool, wait: Vec<(&'static str, Option<String>)>, first_wait: Option<std::time::Instant>, cfg_sig: u64,
    cover_track: u32, cover_bmp: Option<ID2D1Bitmap>,
    avatar_jefim: Option<ID2D1Bitmap>, avatar_contrib: Option<ID2D1Bitmap>,
    surface: RefCell<Option<Surface>>,
    cache_sz: RefCell<(Option<std::time::Instant>, String)>,
}
thread_local!(static WIN: RefCell<Option<Win>> = const { RefCell::new(None) });

fn hwnd() -> Option<HWND> { WIN.with(|w| w.try_borrow().ok().and_then(|w| w.as_ref().map(|w| w.hwnd))) }

fn open_url(url: &str) {
    let wide = HSTRING::from(url);
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide.as_ptr()), None, None, SW_SHOWNORMAL); }
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round().clamp(0.0, 255.0) as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn tab_label(idx: usize) -> &'static str {
    match idx {
        0 => tf("General", "Geral", "Général"),
        1 => tf("Music", "Música", "Musique"),
        2 => tf("Visuals", "Visuais", "Visuels"),
        _ => tf("About", "Sobre", "À propos"),
    }
}

fn tab_sub(idx: usize) -> &'static str {
    match idx {
        0 => tf("Backdrop mode, displays and taskbar widget", "Modo do fundo, telas e barra", "Fond de bureau, écrans et widget"),
        1 => tf("Synced lyrics, artwork, video and Music Tunnel", "Letras, capas, clipes e túnel", "Paroles, pochettes, clips et Tunnel"),
        2 => tf("Wallpaper, audio reactivity, panel and clock", "Papel de parede, áudio, painel e relógio", "Fond, réactivité audio, panneau et horloge"),
        _ => tf("Project links, authors and credits", "Projeto, autores e créditos", "Liens du projet, auteurs et crédits"),
    }
}

/// "Imagem" sem arquivo escolhido, ou escolhida de novo, abre a escolha.
pub fn set_scenery(v: Scenery) {
    let file = settings::text("fundo_imagem").unwrap_or_default();
    if v == Scenery::Image && (Scenery::load() == v || !std::path::Path::new(&file).is_file()) { app::pick() } else { v.save() }
    if let Some(h) = hwnd() { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

pub fn pick_image() {
    let file = unsafe {
        (|| -> Result<String> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetTitle(&HSTRING::from(t("Choose a picture", "Escolha uma imagem")))?;
            let name = HSTRING::from(t("Pictures", "Imagens"));
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif;*.tif;*.tiff") }])?;
            d.Show(hwnd())?;
            let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            Ok(s)
        })()
    };
    if let Ok(f) = file && !f.is_empty() { settings::set_many(&[("fundo_imagem", Some(&f)), ("fundo_tipo", Some("imagem"))]) }
    WIN.with_borrow_mut(|w| { if let Some(w) = w { w.layout(); } });
    if let Some(h) = hwnd() { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

fn avatar_path(key: &str) -> std::path::PathBuf {
    settings::dir().join("cache").join("avatars").join(format!("{key}.img"))
}

fn load_avatar_bmp(g: &Gfx, key: &str, scale: f64) -> Option<ID2D1Bitmap> {
    let bytes = std::fs::read(avatar_path(key)).ok()?;
    let px = (64.0 * scale).round().clamp(32.0, 128.0) as u32;
    let pic = crate::cover::Pic::decode_raw(&bytes, px).ok()?;
    g.bitmap(&pic)
}

fn fetch_avatars_async(hwnd: HWND) {
    use std::sync::Mutex;
    static LAST_TRY: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if let Ok(mut last) = LAST_TRY.lock() {
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let target = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        crate::ttml::keep_mta_alive();
        let dir = settings::dir().join("cache").join("avatars");
        let _ = std::fs::create_dir_all(&dir);
        let mut updated = false;
        for (key, url) in [("jefimdev", AVATAR_JEFIM_URL), ("3rgoune", AVATAR_CONTRIB_URL)] {
            let p = avatar_path(key);
            if p.is_file() {
                if let Ok(b) = std::fs::read(&p) && crate::cover::Pic::decode_raw(&b, 64).is_ok() {
                    continue;
                }
                let _ = std::fs::remove_file(&p);
            }
            let Ok(bytes) = crate::clip::http_get_bytes(url, std::time::Duration::from_secs(6), 2_000_000) else { continue };
            if crate::cover::Pic::decode_raw(&bytes, 64).is_err() { continue }
            let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let tmp = p.with_extension(format!("{}.{seq}.tmp", std::process::id()));
            if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &p).is_ok() {
                updated = true;
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        if updated {
            unsafe { let _ = PostMessageW(Some(HWND(target as _)), WM_AVATAR, WPARAM(0), LPARAM(0)); }
        }
    });
}

fn dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)).is_ok().then_some(v) }
}

pub fn open() {
    unsafe {
        if let Some(h) = hwnd() {
            if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
            WIN.with(|w| {
                if let Ok(mut state) = w.try_borrow_mut() && let Some(win) = state.as_mut() {
                    win.refresh_monitors();
                    win.layout();
                }
            });
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(h);
            let _ = InvalidateRect(Some(h), None, false);
            return;
        }
        let Ok(inst) = GetModuleHandleW(None) else { return };
        RegisterClassW(&WNDCLASSW { style: CS_DROPSHADOW, lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        let mut room = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut room as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let title = HSTRING::from(tf("View Bar Spotify · Settings", "View Bar Spotify · Configurações", "View Bar Spotify · Paramètres"));
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, &title, WS_POPUP | WS_CLIPCHILDREN, room.left, room.top, 100, 100, None, None, Some(inst.into()), None) else { return };
        let (Ok(g), scale) = (Gfx::new(), GetDpiForWindow(h) as f64 / 96.0) else { let _ = DestroyWindow(h); return };
        let dark = dword(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme")) == Some(0);
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &(dark as i32) as *const _ as _, 4);
        let round_pref = 2i32; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round_pref as *const _ as _, 4);
        let a = dword(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).unwrap_or(0xFF9E5DF5);
        let base_accent = crate::cover::readable(Rgb(a as u8, (a >> 8) as u8, (a >> 16) as u8), if dark { Rgb(20, 22, 29) } else { WHITE });
        let (Ok(arrow), Ok(gh), Ok(ig), Ok(im), Ok(iv), Ok(ia)) = (
            g.path("M0,0 L4,4 L8,0"),
            g.path(GITHUB_SVG),
            g.path(ICON_GENERAL),
            g.path(ICON_MUSIC),
            g.path(ICON_VISUALS),
            g.path(ICON_ABOUT),
        ) else { let _ = DestroyWindow(h); return };
        let icons = Icons { arrow, gh, tabs: [ig, im, iv, ia] };
        let font = g.font(&["Segoe UI Variable Text".into(), "Segoe UI".into()]);
        let mut win = Win {
            hwnd: h, g, font, dark, base_accent, cur_accent: base_accent, phase: 0.0, scale, w: 0.0, h: 0.0, tab: 0, scroll: 0.0, total: 0.0, icons,
            items: items(), focus: None, keys: false, drop: None, drop_scroll: 0, drag: None, bar: None, over: (-1.0, -1.0), hand: false, wait: vec![], first_wait: None, cfg_sig: 0,
            cover_track: u32::MAX, cover_bmp: None, avatar_jefim: None, avatar_contrib: None,
            surface: RefCell::new(None), cache_sz: RefCell::new((None, String::new())),
        };
        win.cur_accent = win.target_accent();
        win.refresh_cover();
        win.refresh_avatars();
        WIN.set(Some(win));
        SetTimer(Some(h), TIMER_LIVE, 80, None);
        let (w, high) = (((WIN_W * scale) as i32).min(room.right - room.left - 32).max(480), ((WIN_H * scale) as i32).min(room.bottom - room.top - 48).max(360));
        let x = room.left + ((room.right - room.left) - w) / 2;
        let y = room.top + ((room.bottom - room.top) - high) / 2;
        let _ = SetWindowPos(h, Some(HWND_TOP), x, y, w, high, SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(h);
    }
}

fn items() -> Vec<Item> {
    use Kind::*;
    let i3 = |tab: usize, kind: Kind, en: &'static str, pt: &'static str, fr: &'static str| Item { tab, kind, name: tf(en, pt, fr), desc: "", y: 0.0, h: 0.0, grp_first: false, grp_last: false };
    let d3 = |tab: usize, kind: Kind, en: &'static str, pt: &'static str, fr: &'static str, den: &'static str, dpt: &'static str, dfr: &'static str| Item { tab, kind, name: tf(en, pt, fr), desc: tf(den, dpt, dfr), y: 0.0, h: 0.0, grp_first: false, grp_last: false };
    let l3 = |v: &[(&'static str, &'static str, &'static str, &'static str)]| -> List {
        v.iter().map(|(e, p, f, k)| (tf(e, p, f).to_string(), (*k).to_string())).collect()
    };
    let monitors = backdrop::monitor_choices();
    vec![
        // ── Tab 0: General ───────────────────────────────────────────────────
        i3(0, Head, "Desktop backdrop", "Fundo do desktop", "Fond de bureau"),
        d3(0, Choice("fundo", l3(&[
            ("Off", "Desligado", "Désactivé", "desligado"),
            ("Subtle motion", "Movimento suave", "Mouvement doux", "calmo"),
            ("Dynamic", "Dinâmico", "Dynamique", "forte"),
            ("Static (low power)", "Estático (eco)", "Statique (éco)", "parado"),
        ])), "Backdrop mode", "Modo do fundo", "Mode du fond",
            "Turns the desktop music view on or off", "Liga ou desliga o fundo musical", "Active ou coupe la vue musicale bureau"),
        d3(0, Choice("backdrop_monitor", monitors), "Screen", "Tela", "Écran",
            "Choose which display shows the backdrop", "Escolha em qual tela mostrar", "Choisit l'écran qui affiche le fond"),
        d3(0, Choice("theme_preset", l3(&[
            ("Default", "Padrão", "Par défaut", "default"),
            ("Minimal", "Minimal", "Minimal", "minimal"),
            ("Glass", "Glass", "Glass", "glass"),
            ("Cinema", "Cinema", "Cinéma", "cinema"),
            ("Cover Match", "Cor da capa", "Couleur pochette", "cover_match"),
        ])), "Visual preset", "Estilo visual", "Style visuel",
            "Quick look preset without changing wallpaper", "Estilo rápido sem mudar o fundo", "Style rapide sans changer le fond d'écran"),

        i3(0, Head, "Taskbar widget", "Widget da barra", "Widget barre des tâches"),
        d3(0, Choice("estilo", l3(&[
            ("Match bar", "Padrão da barra", "Assorti à la barre", "padrao"),
            ("Glass", "Glass", "Glass", "glass"),
        ])), "Widget style", "Estilo do widget", "Style du widget",
            "Glass pill or match your taskbar colors", "Pílula Glass ou cores da barra", "Pilule Glass ou couleurs de la barre"),
        d3(0, SwitchOff("compacto"), "Compact mode", "Modo compacto", "Mode compact",
            "Show only cover and bars until hovered", "Só capa e ondas até passar o mouse", "Affiche juste pochette et barres"),
        d3(0, Switch("previa"), "Hover preview card", "Prévia ao passar o mouse", "Carte au survol",
            "Popup card with controls when hovering", "Cartão com controles ao passar o mouse", "Mini carte au survol du widget"),
        d3(0, Choice("sumir", l3(&[
            ("10 seconds", "10 segundos", "10 secondes", "10"),
            ("30 seconds", "30 segundos", "30 secondes", "30"),
            ("1 minute", "1 minuto", "1 minute", "60"),
            ("Never", "Nunca", "Jamais", "0"),
        ])), "Hide when idle", "Sumir sem tocar após", "Masquer si inactif",
            "Hide taskbar pill after pausing playback", "Esconde a pílula após pausar", "Masque la pilule après la pause"),
        d3(0, Switch("outros"), "Support other music apps", "Outros players de música", "Autres lecteurs audio",
            "Show media from apps other than Spotify", "Mostra outros apps além do Spotify", "Affiche d'autres applis que Spotify"),
        i3(0, Note,
            "Widget placement is automatic: above bottom docks, below top docks, inside full-width taskbars.",
            "A posição do widget é automática: acima da barra inferior, abaixo da superior, dentro da barra cheia.",
            "La position du widget est automatique : au-dessus en bas, en dessous en haut, dans la barre pleine largeur."),
        i3(0, Push(Run::Places), "Reset positions", "Voltar posições ao padrão", "Réinitialiser les positions"),

        // ── Tab 1: Music ─────────────────────────────────────────────────────
        i3(1, Head, "Lyrics", "Letras", "Paroles"),
        d3(1, SwitchOff("lyrics"), "Show synced lyrics", "Mostrar letras sincronizadas", "Afficher les paroles",
            "Scrolling lyrics synced to the current song", "Letras sincronizadas com a música", "Paroles défilantes synchronisées"),
        d3(1, SwitchOff("lyrics_dim_fast"), "Dim finished line immediately", "Escurecer frase ao terminar", "Assombrir dès la fin",
            "Fade finished lines faster after singing", "Apaga rápido a frase após cantar", "Estompe vite la ligne terminée"),
        d3(1, Choice("card_lyrics_lines", l3(&[
            ("1 line", "1 linha", "1 ligne", "1"),
            ("3 lines", "3 linhas", "3 lignes", "3"),
        ])), "Hover card lyrics", "Letras no cartão", "Paroles au survol",
            "Lines shown inside the taskbar hover card", "Linhas mostradas no cartão de prévia", "Nombre de lignes dans la carte"),
        d3(1, Num("lyrics_offset_ms", 0, -5000, 5000, " ms"), "Sync offset", "Ajuste de tempo", "Décalage synchro",
            "Shift lyrics earlier or later if out of sync", "Adianta ou atrasa as letras", "Avance ou retarde les paroles"),

        i3(1, Head, "Artwork & music video", "Capa e clipe", "Pochette et clip vidéo"),
        d3(1, SwitchOff("art_motion"), "Animated album cover", "Capa animada", "Pochette animée",
            "Looping video artwork inside the panel", "Capa em vídeo dentro do painel", "Pochette animée dans le panneau"),
        d3(1, Switch("clipe"), "Music video background", "Clipe no fundo", "Clip en arrière-plan",
            "Play the official music video on desktop", "Toca o clipe oficial no fundo", "Joue le clip vidéo en arrière-plan"),
        d3(1, Choice("video_source", l3(&[
            ("Full video first", "Clipe inteiro primeiro", "Clip complet d'abord", "spotify"),
            ("Immediate preview while loading", "Prévia imediata ao carregar", "Aperçu immédiat au chargement", "best"),
        ])), "Video priority", "Prioridade de vídeo", "Priorité vidéo",
            "Wait for Spotify video or show preview right away", "Espera o Spotify ou mostra prévia logo", "Attend Spotify ou affiche l'aperçu aussitôt"),
        d3(1, Num("clipe_escurecer", 36, 0, 90, "%"), "Video dim", "Escurecer vídeo", "Assombrir le clip",
            "Darken the video so text stays legible", "Escurece o vídeo para melhor leitura", "Assombrit la vidéo pour la lisibilité"),
        d3(1, Num("clipe_cor", 12, 0, 100, "%"), "Album color tint", "Cor da capa", "Teinte pochette",
            "Subtle album color wash over the video", "Toque da cor da capa sobre o vídeo", "Légère teinte de la pochette"),
        d3(1, Num("clipe_fumaca", 28, 0, 100, "%"), "Edge smoke", "Fumaça nas bordas", "Vignettage bords",
            "Soft dark fade around the screen edges", "Escurece suavemente as bordas", "Dégradé sombre sur les bords"),

        i3(1, Head, "Music Tunnel", "Túnel musical", "Tunnel musical"),
        d3(1, SwitchOff("music_tunnel"), "Music Tunnel background", "Ativar túnel musical", "Fond Tunnel musical",
            "Zooming cover tunnel when no video plays", "Túnel de capas quando não há clipe", "Tunnel de pochettes sans clip"),
        d3(1, Switch("tunnel_center"), "Center cover in tunnel", "Capa central no túnel", "Pochette au centre",
            "Keep a crisp square cover in the middle", "Mantém a capa nítida no centro", "Garde la pochette nette au centre"),
        d3(1, SwitchOff("hide_icons_tunnel"), "Hide icons in tunnel", "Ocultar ícones no túnel", "Masquer les icônes",
            "Temporarily hide desktop icons in tunnel", "Esconde os ícones durante o túnel", "Masque les icônes pendant le tunnel"),

        i3(1, Head, "Web players", "Navegadores", "Lecteurs web"),
        d3(1, Switch("other_player_extras"), "Enable extras for browsers", "Ativar extras no navegador", "Activer sur navigateur",
            "Lyrics, panel and clips for web music sites", "Letras, painel e clipes em sites de música", "Paroles, panneau et clips sur le web"),
        i3(1, Note,
            "Spotify Desktop and music apps work automatically. Enable this for Spotify Web, YouTube Music or SoundCloud.",
            "Spotify e apps de música funcionam sozinhos. Ative para Spotify Web, YouTube Music ou SoundCloud.",
            "Spotify et les applis musique marchent seuls. Activez pour Spotify Web, YouTube Music ou SoundCloud."),

        // ── Tab 2: Visuals ───────────────────────────────────────────────────
        i3(2, Head, "Wallpaper", "Papel de parede", "Fond d'écran"),
        d3(2, Choice("fundo_tipo", l3(&[
            ("Your wallpaper", "Seu papel de parede", "Votre fond d'écran", "original"),
            ("Album art (blurred)", "Capa desfocada", "Pochette floutée", "capa"),
            ("Scenery", "Paisagem", "Paysage", "paisagem"),
            ("Custom picture", "Imagem própria", "Image perso", "imagem"),
        ])), "Background type", "Tipo", "Type",
            "Fallback backdrop when no clip is playing", "Fundo usado quando não há clipe", "Fond utilisé quand il n'y a pas de clip"),
        i3(2, Note,
            "Shown when a track has no video and Music Tunnel is off.",
            "Usado quando a música não tem clipe e o túnel está desligado.",
            "Affiché quand un titre n'a pas de clip et que le Tunnel est coupé."),
        d3(2, Choice("fundo_ajuste", l3(&[
            ("Fill the screen", "Preencher a tela", "Remplir l'écran", "preencher"),
            ("Show it whole", "Mostrar inteira", "Tout afficher", "ajustar"),
            ("Actual size", "Tamanho real", "Taille réelle", "real"),
        ])), "Picture fit", "Tamanho da imagem", "Ajustement image",
            "How your custom image fills the display", "Como a imagem preenche a tela", "Comment l'image remplit l'écran"),
        d3(2, Num("fundo_escurecer", 0, 0, 90, "%"), "Darken", "Escurecer", "Assombrir",
            "Dark overlay over the background wallpaper", "Camada escura sobre o fundo", "Voile sombre sur le fond d'écran"),
        d3(2, Num("fundo_desfoque", 0, 0, 100, "%"), "Blur", "Desfocar", "Flou",
            "Soft blur on image or album-art background", "Desfoque suave no fundo", "Flou doux sur le fond"),
        i3(2, Push(Run::Pick), "Choose picture…", "Escolher imagem…", "Choisir une image…"),

        i3(2, Head, "Audio & effects", "Áudio e efeitos", "Audio et effets"),
        d3(2, Num("ritmo", 100, 0, 150, "%"), "Audio reactivity", "Reação ao som", "Réactivité audio",
            "Strength of glow, ring and visualizer reaction", "Força do brilho, anel e ondas", "Intensité de la réaction au son"),
        d3(2, SwitchOff("drop_wave"), "Drop shockwave", "Onda nos graves", "Onde de choc (basses)",
            "Pulse ring and flash on big bass drops", "Anel e brilho em quedas fortes", "Vague et flash sur les gros drops"),
        d3(2, Choice("fundo_efeito", TITLES.iter().zip(["desligado", "neon", "chama", "cromado", "rodizio"]).map(|(s, k)| (tf(s.0, s.1, s.2).to_string(), k.to_string())).collect()), "3D title effect", "Efeito do título", "Effet titre 3D",
            "Floating 3D track title above the panel", "Título 3D flutuando acima do painel", "Titre 3D flottant au-dessus du panneau"),
        d3(2, Num("nome_tamanho", 100, 50, 130, "%"), "Title size", "Tamanho do título", "Taille du titre",
            "Scale of the floating 3D title", "Escala do título 3D", "Taille du titre 3D"),
        d3(2, Switch("anel"), "Orbiting ring", "Anel girando", "Anneau en orbite",
            "Spinning text ring around the 3D title", "Anel de texto girando no título", "Anneau de texte autour du titre 3D"),
        d3(2, Num("anel_velocidade", 100, 0, 300, "%"), "Ring speed", "Velocidade do anel", "Vitesse anneau",
            "Rotation speed of the orbiting ring", "Velocidade de rotação do anel", "Vitesse de rotation de l'anneau"),
        d3(2, Write("anel_texto", 60), "Ring text", "Texto do anel", "Texte de l'anneau",
            "Leave empty to show the artist name", "Vazio mostra o nome do artista", "Vide = affiche le nom de l'artiste"),
        d3(2, Switch("esferas"), "Metal spheres", "Esferas de metal", "Sphères métal",
            "Floating chrome spheres near the title", "Esferas cromadas perto do título", "Sphères chromées près du titre"),

        i3(2, Head, "Panel & clock", "Painel e relógio", "Panneau et horloge"),
        d3(2, Switch("painel"), "Show desktop panel", "Mostrar painel", "Afficher le panneau",
            "Main player card on your desktop", "Cartão principal na área de trabalho", "Carte lecteur principale sur le bureau"),
        d3(2, Num("painel_tamanho", 85, 60, 170, "%"), "Panel size", "Tamanho do painel", "Taille du panneau",
            "Overall size of the desktop player card", "Escala do cartão principal", "Taille globale du panneau"),
        d3(2, Num("painel_solidez", 70, 15, 100, "%"), "Panel opacity", "Opacidade", "Opacité",
            "How transparent or solid the card looks", "Transparência do cartão", "Transparence du panneau"),
        d3(2, Choice("relogio", l3(&[
            ("Bottom right", "Inferior direito", "Bas droit", "inferiordireito"),
            ("Bottom left", "Inferior esquerdo", "Bas gauche", "inferioresquerdo"),
            ("Top right", "Superior direito", "Haut droit", "superiordireito"),
            ("Top left", "Superior esquerdo", "Haut gauche", "superioresquerdo"),
            ("Hidden", "Oculto", "Masqué", "oculto"),
        ])), "Clock corner", "Canto do relógio", "Coin de l'horloge",
            "Where the wallpaper-matched clock sits", "Posição do relógio no fundo", "Position de l'horloge sur le bureau"),
        d3(2, Num("relogio_tamanho", 100, 50, 200, "%"), "Clock size", "Tamanho do relógio", "Taille horloge",
            "Scale of the desktop clock", "Escala do relógio", "Taille de l'horloge"),

        i3(2, Head, "Maintenance", "Manutenção", "Maintenance"),
        i3(2, Push(Run::ClearCache), "Clear cache (deletes cache/)", "Limpar cache (apaga cache/)", "Vider le cache (supprime cache/)"),
        i3(2, Push(Run::Restore), "Restore defaults", "Restaurar padrão", "Réinitialiser"),
        i3(2, Note,
            "Restore defaults keeps your wallpaper file, backdrop mode, and custom hotkeys.",
            "Restaurar padrão mantém seu papel de parede, modo do fundo e atalhos.",
            "Réinitialiser conserve votre fond d'écran, le mode et vos raccourcis."),

        // ── Tab 3: About & Credits ───────────────────────────────────────────
        i3(3, Head, "Project", "Projeto", "Projet"),
        i3(3, Link("github.com/jefimdev/view-bar-spotify", REPO_URL, Badge::GitHub), "View Bar Spotify", "View Bar Spotify", "View Bar Spotify"),

        i3(3, Head, "Authors", "Autores", "Auteurs"),
        i3(3, Link("Creator & maintainer · github.com/jefimdev", CREATOR_URL, Badge::Avatar("jefimdev", "J")), "jefimdev", "jefimdev", "jefimdev"),
        i3(3, Link("Contributor · github.com/3rgoune", CONTRIB_URL, Badge::Avatar("3rgoune", "3")), "3rgoune", "3rgoune", "3rgoune"),

        i3(3, Head, "Services & open-source credits", "Serviços e projetos", "Services et crédits"),
        i3(3, Link("Syllable-synced lyrics (Unison License)", "https://github.com/better-lyrics/unison", Badge::None), "Unison", "Unison", "Unison"),
        i3(3, Link("Open synced lyrics database", "https://lrclib.net", Badge::None), "LRCLIB", "LRCLIB", "LRCLIB"),
        i3(3, Link("Cached TTML synced lyrics mirror", "https://lyrics-api.boidu.dev", Badge::None), "lyrics-api.boidu.dev", "lyrics-api.boidu.dev", "lyrics-api.boidu.dev"),
        i3(3, Link("Fallback synced lyrics & covers", "https://music.163.com", Badge::None), "NetEase Music", "NetEase Music", "NetEase Music"),
        i3(3, Link("Motion artwork, previews & covers", "https://music.apple.com", Badge::None), "Apple Music", "Apple Music", "Apple Music"),
        i3(3, Link("Track matching & album covers", "https://www.deezer.com", Badge::None), "Deezer", "Deezer", "Deezer"),
        i3(3, Link("Track & album artwork", "https://www.theaudiodb.com", Badge::None), "TheAudioDB", "TheAudioDB", "TheAudioDB"),
        i3(3, Link("Desktop shell integration", "https://github.com/HuhDept/WinRust", Badge::None), "WinRust", "WinRust", "WinRust"),
    ]
}

fn normal(key: &str) -> &'static str {
    match key {
        "fundo" => "calmo", "fundo_tipo" => "original", "fundo_ajuste" => "preencher", "fundo_efeito" => "rodizio",
        "backdrop_monitor" => "primary", "theme_preset" => "default", "card_lyrics_lines" => "1",
        "video_source" => "spotify", "estilo" => "glass", "sumir" => "30", "relogio" => "inferiordireito",
        _ => "",
    }
}

fn item_key(k: &Kind) -> Option<&'static str> {
    match k {
        Kind::Choice(key, _) | Kind::Num(key, ..) | Kind::Switch(key) | Kind::SwitchOff(key) | Kind::Write(key, _) => Some(*key),
        _ => None,
    }
}

fn is_grouped(k: &Kind) -> bool {
    !matches!(k, Kind::Head | Kind::Note | Kind::Push(_))
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        if let Some(w) = WIN.take() && !w.wait.is_empty() { w.flush_all(); app::keep(); }
        return LRESULT(0)
    }
    let done = WIN.with(|w| w.try_borrow_mut().ok().and_then(|mut w| w.as_mut().and_then(|w| w.handle(msg, wp, lp))));
    done.unwrap_or_else(|| unsafe { DefWindowProcW(h, msg, wp, lp) })
}

impl Win {
    fn target_accent(&self) -> Rgb {
        let snap = crate::media::snap();
        if let Some(c) = snap.color {
            let bg = if self.dark { Rgb(18, 20, 26) } else { WHITE };
            crate::cover::readable(c, bg)
        } else {
            self.base_accent
        }
    }

    fn accent(&self) -> Rgb {
        self.cur_accent
    }

    fn refresh_avatars(&mut self) {
        if self.avatar_jefim.is_none() {
            self.avatar_jefim = load_avatar_bmp(&self.g, "jefimdev", self.scale);
        }
        if self.avatar_contrib.is_none() {
            self.avatar_contrib = load_avatar_bmp(&self.g, "3rgoune", self.scale);
        }
    }

    fn settings_sig(&self) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        for k in ["fundo", "lyrics", "clipe", "music_tunnel", "fundo_tipo", "fundo_efeito", "anel", "painel", "relogio", "previa", "backdrop_monitor"] {
            for b in self.text(k).bytes().chain([0]) {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
        h
    }

    fn step_live(&mut self) -> bool {
        let mut dirty = false;
        let sig = self.settings_sig();
        if sig != self.cfg_sig {
            self.cfg_sig = sig;
            self.layout();
            dirty = true;
        }
        let prev_track = self.cover_track;
        self.refresh_cover();
        if self.cover_track != prev_track { dirty = true; }
        let target = self.target_accent();
        let next = mix(self.cur_accent, target, 0.14);
        if next != self.cur_accent {
            self.cur_accent = next;
            dirty = true;
        }
        if crate::media::snap().playing {
            self.phase = (self.phase + 0.09) % std::f64::consts::TAU;
            dirty = true;
        }
        dirty
    }

    fn refresh_cover(&mut self) {
        let snap = crate::media::snap();
        if snap.track == self.cover_track { return }
        self.cover_track = snap.track;
        self.cover_bmp = snap.cover.as_ref().and_then(|c| {
            self.g.bitmap(&c.small((32.0 * self.scale).round().max(32.0) as usize))
        });
    }

    fn refresh_monitors(&mut self) {
        let choices = backdrop::monitor_choices();
        for it in &mut self.items {
            if let Kind::Choice("backdrop_monitor", ref mut list) = it.kind {
                *list = choices;
                break;
            }
        }
    }

    fn text(&self, key: &str) -> String { self.wait.iter().find(|w| w.0 == key).map_or_else(|| settings::text(key).unwrap_or_default(), |w| w.1.clone().unwrap_or_default()) }
    fn later(&mut self, key: &'static str, v: Option<String>) {
        self.wait.retain(|w| w.0 != key);
        self.wait.push((key, v));
        if self.first_wait.is_none() { self.first_wait = Some(std::time::Instant::now()); }
        if self.first_wait.is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(120)) {
            self.flush();
        } else {
            unsafe { SetTimer(Some(self.hwnd), 1, 80, None); }
        }
    }
    fn flush_all(&self) { if !self.wait.is_empty() { settings::set_many(&self.wait.iter().map(|(k, v)| (*k, v.as_deref())).collect::<Vec<_>>()) } }
    fn flush(&mut self) {
        unsafe { let _ = KillTimer(Some(self.hwnd), 1); }
        self.first_wait = None;
        self.flush_all();
        let refresh_app = self.wait.iter().any(|w| matches!(w.0, "fundo" | "backdrop_monitor" | "estilo" | "compacto" | "previa" | "sumir" | "outros" | "theme_preset"));
        let keys = self.wait.iter().any(|w| w.0.starts_with("hotkey_"));
        self.wait.clear();
        if refresh_app { app::keep() }
        if keys { app::reload_hotkeys() }
    }
    fn clear(&mut self, keys: &[&'static str]) {
        self.wait.retain(|w| !keys.contains(&w.0));
        settings::set_many(&keys.iter().map(|k| (*k, None)).collect::<Vec<_>>());
        app::keep();
    }

    fn index(&self, key: &str, list: &List) -> usize {
        let v = self.text(key).to_lowercase();
        let f = |v: &str| list.iter().position(|l| l.1 == v);
        f(&v).or_else(|| f(normal(key))).unwrap_or(0)
    }
    fn number(&self, key: &str, n: i32, min: i32, max: i32) -> i32 { self.text(key).parse::<i32>().map_or(n, |v| v.clamp(min, max)) }

    fn is_visible(&self, it: &Item) -> bool {
        if it.tab != self.tab { return false }
        let back_on = self.text("fundo").to_lowercase() != "desligado";
        let back_still = self.text("fundo").to_lowercase() == "parado";
        let preview_on = self.text("previa") != "nao";
        let lyrics_on = self.text("lyrics") == "sim";
        let clip_on = !back_still && self.text("clipe") != "nao";
        let tunnel_on = !back_still && self.text("music_tunnel") == "sim";
        let scenery = self.text("fundo_tipo").to_lowercase();
        let scenery = if scenery.is_empty() { "original" } else { scenery.as_str() };
        let fx_val = self.text("fundo_efeito").to_lowercase();
        let fx_on = fx_val != "desligado";
        let ring_on = self.text("anel") != "nao";
        let panel_on = self.text("painel") != "nao";
        let clock_on = self.text("relogio").to_lowercase() != "oculto";

        match it.tab {
            0 => {
                if matches!(item_key(&it.kind), Some("backdrop_monitor" | "theme_preset")) {
                    return back_on;
                }
                if matches!(it.kind, Kind::Push(Run::Places)) {
                    return back_on;
                }
                true
            }
            1 => {
                if !back_on {
                    return matches!(it.kind, Kind::Head) && it.name == tf("Web players", "Navegadores", "Lecteurs web")
                        || matches!(item_key(&it.kind), Some("other_player_extras"))
                        || matches!(it.kind, Kind::Note);
                }
                if back_still {
                    if matches!(it.kind, Kind::Head) && (it.name == tf("Music Tunnel", "Túnel musical", "Tunnel musical") || it.name == tf("Artwork & music video", "Capa e clipe", "Pochette et clip vidéo")) {
                        return false;
                    }
                    if matches!(item_key(&it.kind), Some("art_motion" | "clipe" | "video_source" | "clipe_escurecer" | "clipe_cor" | "clipe_fumaca" | "music_tunnel" | "tunnel_center" | "hide_icons_tunnel")) {
                        return false;
                    }
                }
                match item_key(&it.kind) {
                    Some("lyrics_dim_fast" | "lyrics_offset_ms") => lyrics_on,
                    Some("card_lyrics_lines") => lyrics_on && preview_on,
                    Some("video_source" | "clipe_escurecer" | "clipe_cor" | "clipe_fumaca") => clip_on,
                    Some("tunnel_center" | "hide_icons_tunnel") => tunnel_on,
                    _ => true,
                }
            }
            2 => {
                if !back_on {
                    return (matches!(it.kind, Kind::Head) && it.name == tf("Maintenance", "Manutenção", "Maintenance"))
                        || matches!(it.kind, Kind::Push(Run::ClearCache | Run::Restore))
                        || matches!(it.kind, Kind::Note) && it.name == tf(
                            "Restore defaults keeps your wallpaper file, backdrop mode, and custom hotkeys.",
                            "Restaurar padrão mantém seu papel de parede, modo do fundo e atalhos.",
                            "Réinitialiser conserve votre fond d'écran, le mode et vos raccourcis.",
                        );
                }
                if matches!(it.kind, Kind::Push(Run::Pick)) {
                    return scenery == "imagem";
                }
                match item_key(&it.kind) {
                    Some("fundo_ajuste") => scenery == "imagem",
                    Some("fundo_desfoque") => matches!(scenery, "imagem" | "capa" | "original"),
                    Some("nome_tamanho" | "anel" | "esferas") => fx_on,
                    Some("anel_velocidade" | "anel_texto") => fx_on && ring_on,
                    Some("painel_tamanho" | "painel_solidez") => panel_on,
                    Some("relogio_tamanho") => clock_on,
                    _ => true,
                }
            }
            _ => true,
        }
    }

    fn choose(&mut self, i: usize, n: usize) {
        let Kind::Choice(key, list) = &self.items[i].kind else { return };
        let (key, v) = (*key, list[n.min(list.len() - 1)].1.clone());
        if key == "fundo_tipo" {
            self.wait.retain(|w| w.0 != "fundo_tipo");
            set_scenery(match v.as_str() { "imagem" => Scenery::Image, "capa" => Scenery::Cover, "original" => Scenery::Original, _ => Scenery::Land });
        } else if key == "theme_preset" {
            self.wait.retain(|w| !crate::design::STYLE_KEYS.contains(&w.0) && w.0 != "theme_preset");
            apply_preset(&v);
            settings::set("theme_preset", Some(&v));
            app::keep();
        } else {
            self.later(key, Some(v));
        }
        self.layout();
    }

    fn slide(&mut self, i: usize, to: i32) {
        let Kind::Num(key, n, min, max, _) = self.items[i].kind else { return };
        let v = to.clamp(min, max);
        self.later(key, (v != n).then(|| v.to_string()));
    }

    fn write(&mut self, i: usize, s: String) {
        let Kind::Write(key, max) = self.items[i].kind else { return };
        let s: String = s.chars().filter(|c| !c.is_control()).take(max).collect();
        self.later(key, (!s.trim().is_empty()).then_some(s));
    }

    fn act(&mut self, i: usize) {
        match &self.items[i].kind {
            Kind::Switch(key) => { let key = *key; let on = self.text(key) != "nao"; self.later(key, on.then(|| "nao".into())); self.layout() }
            Kind::SwitchOff(key) => { let key = *key; let on = self.text(key) == "sim"; self.later(key, (!on).then(|| "sim".into())); self.layout() }
            Kind::Choice(key, list) => { let n = self.index(key, list); self.drop_scroll = 0; self.drop = if self.drop.is_some() { None } else { Some((i, n)) } }
            Kind::Push(Run::Places) => {
                backdrop::clear_saved_positions();
                settings::set_many(&[("posicao", None), ("posicao2", None), ("posicao3", None), ("posicao4", None)]);
                self.wait.retain(|w| !matches!(w.0, "fundo_lugar" | "nome_x" | "nome_y" | "posicao" | "posicao2" | "posicao3" | "posicao4"));
                app::keep();
            }
            Kind::Push(Run::ClearCache) => {
                crate::cache::clear();
                self.cache_sz.borrow_mut().0 = None;
            }
            Kind::Push(Run::Restore) => {
                let mut reset: Vec<&'static str> = KEYS.to_vec();
                reset.push("theme_preset");
                self.clear(&reset);
                self.layout();
            }
            Kind::Push(Run::Pick) => app::pick(),
            Kind::Link(_, url, _) => open_url(url),
            _ => {}
        }
    }

    fn content_x(&self) -> f64 { SIDE_W + PAD_X }
    fn content_w(&self) -> f64 { (self.w - SIDE_W - 2.0 * PAD_X).max(200.0) }
    fn content_h(&self) -> f64 { (self.h - TOP_H - 12.0).max(1.0) }
    fn ctrl_x(&self) -> f64 { self.content_x() + (self.content_w() * 0.48).clamp(185.0, 235.0) }

    fn tab_rect(&self, idx: usize) -> (f64, f64, f64, f64) {
        (14.0, 74.0 + idx as f64 * 40.0, SIDE_W - 28.0, 34.0)
    }

    fn close_rect(&self) -> (f64, f64, f64, f64) {
        (self.w - PAD_X - 28.0, 18.0, 28.0, 28.0)
    }

    fn hit_close(&self, p: (f64, f64)) -> bool {
        let (x, y, w, h) = self.close_rect();
        p.0 >= x && p.0 < x + w && p.1 >= y && p.1 < y + h
    }

    fn hit_tab(&self, p: (f64, f64)) -> Option<usize> {
        (0..TAB_COUNT).find(|&i| {
            let (x, y, w, h) = self.tab_rect(i);
            p.0 >= x && p.0 < x + w && p.1 >= y && p.1 < y + h
        })
    }

    // Bottom of the left sidebar: GitHub icon + creator link only.
    fn credit_rects(&self) -> ((f64, f64, f64, f64), (f64, f64, f64, f64)) {
        let cy = self.h - 32.0;
        let ix = 16.0;
        let jw = self.g.text("jefimdev", &self.font, 11.2, true, None, 100.0, 1.0).map_or(48.0, |t| t.width.ceil());
        let jx = ix + 24.0;
        (
            (ix - 2.0, cy - 3.0, 20.0, 22.0),
            (jx - 2.0, cy - 3.0, jw + 4.0, 22.0),
        )
    }

    fn hit_credit(&self, p: (f64, f64)) -> Option<CreditHit> {
        let inside = |r: (f64, f64, f64, f64)| p.0 >= r.0 && p.0 < r.0 + r.2 && p.1 >= r.1 && p.1 < r.1 + r.3;
        let (r_repo, r_cr) = self.credit_rects();
        if inside(r_repo) { Some(CreditHit::Repo) }
        else if inside(r_cr) { Some(CreditHit::Creator) }
        else { None }
    }

    fn layout(&mut self) {
        let mut y = 2.0;
        let cw = self.content_w();
        let indices: Vec<usize> = (0..self.items.len()).filter(|&i| self.is_visible(&self.items[i])).collect();
        for it in &mut self.items {
            it.y = -1000.0; it.h = 0.0; it.grp_first = false; it.grp_last = false;
        }
        for pos in 0..indices.len() {
            let i = indices[pos];
            let prev_g = pos > 0 && is_grouped(&self.items[indices[pos - 1]].kind);
            let next_g = pos + 1 < indices.len() && is_grouped(&self.items[indices[pos + 1]].kind);
            let cur_g = is_grouped(&self.items[i].kind);
            if cur_g && prev_g { y += 0.0 }
            else if pos > 0 { y += match self.items[i].kind { Kind::Head => 18.0, Kind::Note => 8.0, _ => 8.0 } }
            let h = match self.items[i].kind {
                Kind::Head => 24.0,
                Kind::Note => 4.0 + self.g.text(self.items[i].name, &self.font, 11.2, false, Some(15.5), cw - 8.0, 10.0).map_or(15.5, |t| t.rows() * 15.5),
                Kind::Push(_) => 40.0,
                Kind::Link(..) => 54.0,
                _ => if self.items[i].desc.is_empty() { 48.0 } else { 56.0 },
            };
            self.items[i].y = y;
            self.items[i].h = h;
            self.items[i].grp_first = cur_g && !prev_g;
            self.items[i].grp_last = cur_g && !next_g;
            y += h + if matches!(self.items[i].kind, Kind::Head) { 4.0 } else { 0.0 };
        }
        self.total = y + 24.0;
        self.scroll = self.scroll.clamp(0.0, (self.total - self.content_h()).max(0.0));
    }

    fn control(&self, i: usize) -> (f64, f64, f64, f64) {
        let it = &self.items[i];
        let y = TOP_H + it.y - self.scroll;
        let cx = self.content_x();
        let cw = self.content_w();
        let rx = self.ctrl_x();
        let rw = (cx + cw - 16.0 - rx).max(110.0);
        match it.kind {
            Kind::Push(_) => (cx, y + 2.0, cw, 36.0),
            Kind::Link(..) => (cx, y, cw, it.h),
            Kind::Switch(_) | Kind::SwitchOff(_) => (cx + cw - 16.0 - 40.0, y + (it.h - 22.0) / 2.0, 40.0, 22.0),
            _ => (rx, y + (it.h - 30.0) / 2.0, rw, 30.0),
        }
    }
    fn rail(&self, i: usize) -> (f64, f64) { let (x, _, w, _) = self.control(i); (x + 8.0, (w - 16.0 - 60.0).max(50.0)) }
    fn list_rect(&self, i: usize, n: usize) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = self.control(i);
        let high = (n as f64 * 32.0 + 10.0).min(self.content_h() - 16.0);
        (x, if y + h + high > self.h - 14.0 && y - TOP_H > high { y - high - 5.0 } else { y + h + 5.0 }, w, high)
    }
    fn row_hit(&self, p: (f64, f64)) -> Option<usize> {
        if p.0 < SIDE_W || p.1 < TOP_H || p.1 >= self.h - 8.0 { return None }
        let cx = self.content_x();
        let cw = self.content_w();
        (0..self.items.len()).find(|&i| {
            let it = &self.items[i];
            if it.tab != self.tab || it.h <= 0.0 || matches!(it.kind, Kind::Head | Kind::Note) { return false }
            let y = TOP_H + it.y - self.scroll;
            p.0 >= cx && p.0 < cx + cw && p.1 >= y && p.1 < y + it.h
        })
    }
    fn at(&self, p: (f64, f64)) -> Option<usize> {
        if p.0 < SIDE_W || p.1 < TOP_H || p.1 >= self.h - 8.0 { return None }
        (0..self.items.len()).find(|&i| {
            let it = &self.items[i];
            if it.tab != self.tab || it.h <= 0.0 || matches!(it.kind, Kind::Head | Kind::Note) { return false }
            if matches!(it.kind, Kind::Switch(_) | Kind::SwitchOff(_)) {
                let cx = self.content_x();
                let cw = self.content_w();
                let y = TOP_H + it.y - self.scroll;
                return p.0 >= cx && p.0 < cx + cw && p.1 >= y && p.1 < y + it.h;
            }
            let (x, y, w, h) = self.control(i);
            p.0 >= x && p.0 < x + w && p.1 >= y && p.1 < y + h
        })
    }

    fn draw(&self, s: &Surface) {
        let (dark, a, g) = (self.dark, self.accent(), &self.g);
        let a_soft = mix(a, WHITE, 0.28);
        let snap = crate::media::snap();
        let live = snap.color.is_some();
        let tint_k = if live { if dark { 0.06 } else { 0.045 } } else { 0.0 };
        let breath = if snap.playing { (self.phase.sin() * 0.5 + 0.5) * 0.06 } else { 0.0 };
        let (side_bg, main_bg, card_bg, list_bg, ink) = if dark {
            (
                mix(Rgb(12, 13, 17), a, tint_k * 0.9),
                mix(Rgb(17, 19, 25), a, tint_k),
                mix(Rgb(24, 26, 34), a, tint_k * 0.55),
                mix(Rgb(27, 30, 39), a, tint_k * 0.5),
                WHITE,
            )
        } else {
            (
                mix(Rgb(244, 246, 250), a, tint_k * 0.8),
                mix(Rgb(252, 253, 255), a, tint_k * 0.5),
                WHITE,
                WHITE,
                Rgb(20, 22, 29),
            )
        };
        let pill_bg = if dark { mix(Rgb(35, 38, 49), a, tint_k * 0.6) } else { Rgb(232, 236, 244) };
        let cx = self.content_x();
        let cw = self.content_w();
        let word = |s: &str, x: f64, y: f64, alpha: f64, max: f64| {
            let t = g.text(s, &self.font, 12.2, false, None, max, 1.0);
            let h = t.as_ref().map_or(16.0, |t| t.height());
            g.write(&t, x, y - h / 2.0, ink, alpha, false);
            t.map_or(0.0, |t| t.width.min(max))
        };
        let _ = g.paint(s, self.scale, |g| {
            // ── Base layers tinted subtly with current track color ───────────
            g.rect(rc(0.0, 0.0, self.w + 1.0, self.h + 1.0), 0.0, main_bg, 1.0);
            g.rect(rc(0.0, 0.0, SIDE_W, self.h + 1.0), 0.0, side_bg, 1.0);

            // Soft ambient radial glows breathing smoothly with playback
            if let Some(glow) = g.radial(pt(self.w - 90.0, -10.0), 380.0, 250.0, pt(self.w - 90.0, -10.0), &[(0.0, a, (if dark { 0.18 } else { 0.10 }) + breath), (1.0, a, 0.0)]) {
                g.fill(rc(SIDE_W, 0.0, self.w - SIDE_W, 280.0), 0.0, Some(glow));
            }
            if let Some(sglow) = g.radial(pt(60.0, self.h - 70.0), 190.0, 180.0, pt(60.0, self.h - 70.0), &[(0.0, a, (if dark { 0.17 } else { 0.09 }) + breath * 0.7), (1.0, a, 0.0)]) {
                g.fill(rc(0.0, self.h - 240.0, SIDE_W, 240.0), 0.0, Some(sglow));
            }

            // Crisp sidebar divider
            g.rect(rc(SIDE_W - 1.0, 0.0, 1.0, self.h), 0.0, ink, if dark { 0.06 } else { 0.08 });

            // ── Clean Sidebar Title (no icon badge) ──────────────────────────
            let bt = g.text("View Bar Spotify", &self.font, 14.5, true, None, SIDE_W - 36.0, 1.0);
            g.write(&bt, 18.0, 20.0, ink, 0.98, false);
            let vt = g.text(&format!("v{}", env!("CARGO_PKG_VERSION")), &self.font, 10.5, false, None, SIDE_W - 36.0, 1.0);
            g.write(&vt, 18.0, 41.0, a_soft, 0.85, false);

            // ── Left Sidebar Navigation ──────────────────────────────────────
            let hover_tab = self.hit_tab(self.over);
            for ti in 0..TAB_COUNT {
                let (tx, ty, tw, th) = self.tab_rect(ti);
                let active = ti == self.tab;
                let hovered = hover_tab == Some(ti);
                if active {
                    g.rect(rc(tx, ty, tw, th), 9.0, a, if dark { 0.16 } else { 0.12 });
                    g.border(rc(tx, ty, tw, th), 9.0, a, if dark { 0.34 } else { 0.28 });
                    g.rect(rc(tx - 6.0, ty + 8.0, 3.0, th - 16.0), 1.5, a, 1.0);
                } else if hovered {
                    g.rect(rc(tx, ty, tw, th), 9.0, ink, if dark { 0.055 } else { 0.05 });
                }
                let ic = if active { a_soft } else { ink };
                let ia = if active { 1.0 } else if hovered { 0.85 } else { 0.52 };
                g.shape(&self.icons.tabs[ti], tx + 11.0, ty + (th - 15.0) / 2.0, 15.0 / 24.0, ic, ia, Some(1.9));
                let tc = ink;
                let lbl = g.text(tab_label(ti), &self.font, 12.6, active, None, tw - 40.0, 1.0);
                if let Some(l) = &lbl {
                    g.write(&lbl, tx + 34.0, ty + (th - l.height()) / 2.0, tc, if active { 0.98 } else if hovered { 0.88 } else { 0.65 }, false);
                }
            }

            // ── Sidebar Now Playing Mini-Card ────────────────────────────────
            let np_r = rc(14.0, self.h - 94.0, SIDE_W - 28.0, 48.0);
            g.rect(np_r, 10.0, ink, if dark { 0.035 } else { 0.04 });
            g.border(np_r, 10.0, ink, if dark { 0.07 } else { 0.08 });
            let art_r = rc(22.0, self.h - 86.0, 32.0, 32.0);
            if let Some(bmp) = &self.cover_bmp {
                g.picture(bmp, art_r, 7.0, 1.0);
            } else {
                g.rect(art_r, 7.0, a, 0.22);
                let dot_a = if snap.playing { 1.0 } else { 0.45 };
                g.rect(rc(34.0, self.h - 74.0, 8.0, 8.0), 4.0, a, dot_a);
            }
            let np_title = if snap.title.is_empty() { tf("Idle", "Parado", "En attente").to_string() } else { snap.title.clone() };
            let np_artist = if snap.title.is_empty() { tf("Nothing playing", "Nada tocando", "Aucune musique").to_string() } else { snap.artist.clone() };
            let nt = g.text(&np_title, &self.font, 11.0, true, None, SIDE_W - 84.0, 1.0);
            g.write(&nt, 62.0, self.h - 85.0, ink, 0.92, false);
            let na = g.text(&np_artist, &self.font, 10.0, false, None, SIDE_W - 84.0, 1.0);
            g.write(&na, 62.0, self.h - 69.0, ink, 0.52, false);

            // ── Sidebar Footer: Clickable GitHub + Creator only ──────────────
            let (r_repo, r_cr) = self.credit_rects();
            let f_hot = self.hit_credit(self.over);
            let fy = self.h - 32.0;
            g.shape(
                &self.icons.gh,
                r_repo.0 + 2.0,
                fy + 1.0,
                14.5 / 24.0,
                if f_hot == Some(CreditHit::Repo) { a_soft } else { ink },
                if f_hot == Some(CreditHit::Repo) { 1.0 } else { 0.72 },
                None,
            );
            let jt = g.text("jefimdev", &self.font, 11.2, true, None, 100.0, 1.0);
            g.write(&jt, r_cr.0 + 2.0, fy + 1.0, if f_hot == Some(CreditHit::Creator) { a_soft } else { ink }, if f_hot == Some(CreditHit::Creator) { 1.0 } else { 0.8 }, false);

            // ── Content Header ───────────────────────────────────────────────
            let title_t = g.text(tab_label(self.tab), &self.font, 21.0, true, None, self.w - SIDE_W - 80.0, 1.0);
            g.write(&title_t, cx, 16.0, ink, 0.98, false);
            let sub_t = g.text(tab_sub(self.tab), &self.font, 11.8, false, None, self.w - SIDE_W - 80.0, 1.0);
            g.write(&sub_t, cx, 43.0, ink, 0.52, false);
            g.rect(rc(cx, TOP_H - 1.0, cw, 1.0), 0.0, ink, if dark { 0.06 } else { 0.08 });

            // Sleek circular close button
            let (clx, cly, clw, clh) = self.close_rect();
            let over_close = self.hit_close(self.over);
            g.rect(rc(clx, cly, clw, clh), 14.0, if over_close { Rgb(232, 65, 80) } else { ink }, if over_close { 0.92 } else { 0.06 });
            let xl = g.text("×", &self.font, 17.0, false, None, clw, 1.0);
            if let Some(l) = &xl {
                g.write(&xl, clx + (clw - l.width) / 2.0, cly + (clh - l.height()) / 2.0 - 1.0, if over_close { WHITE } else { ink }, if over_close { 1.0 } else { 0.72 }, true);
            }

            // ── Scrollable Grouped Section Cards ─────────────────────────────
            let ch = self.content_h();
            let hot_ctrl = if self.drop.is_none() { self.at(self.over) } else { None };
            let hot_row = if self.drop.is_none() { self.row_hit(self.over) } else { None };

            g.clip(rc(SIDE_W, TOP_H, self.w - SIDE_W, ch + 4.0), || {
                // Pass 1: paint unified rounded group container backgrounds & borders
                let mut grp_start: Option<f64> = None;
                let mut grp_end: f64 = 0.0;
                let flush_grp = |s: &mut Option<f64>, e: f64| {
                    if let Some(sy) = s.take() {
                        let gr = rc(cx, sy, cw, (e - sy).max(1.0));
                        g.rect(gr, 12.0, card_bg, 1.0);
                        g.border(gr, 12.0, ink, if dark { 0.065 } else { 0.09 });
                        // Subtle top specular inner sheen on dark cards
                        if dark {
                            g.rect(rc(cx + 12.0, sy + 0.5, cw - 24.0, 1.0), 0.5, WHITE, 0.045);
                        }
                    }
                };
                for it in &self.items {
                    if it.tab != self.tab || it.h <= 0.0 { continue }
                    let top = TOP_H + it.y - self.scroll;
                    if is_grouped(&it.kind) {
                        if it.grp_first { flush_grp(&mut grp_start, grp_end); grp_start = Some(top); }
                        grp_end = top + it.h;
                        if it.grp_last { flush_grp(&mut grp_start, grp_end); }
                    } else {
                        flush_grp(&mut grp_start, grp_end);
                    }
                }
                flush_grp(&mut grp_start, grp_end);

                // Pass 2: paint rows, subtle dividers, and sleek controls
                for (i, it) in self.items.iter().enumerate() {
                    if it.tab != self.tab || it.h <= 0.0 { continue }
                    let top = TOP_H + it.y - self.scroll;
                    if top > self.h || top + it.h < TOP_H - 12.0 { continue }
                    let (x, y, w, h) = self.control(i);
                    let mid = y + h / 2.0;
                    let over = hot_ctrl == Some(i);
                    let over_r = hot_row == Some(i);

                    // Hairline divider between grouped rows
                    if is_grouped(&it.kind) && !it.grp_first {
                        g.rect(rc(cx + 16.0, top, cw - 32.0, 1.0), 0.0, ink, if dark { 0.055 } else { 0.07 });
                    }
                    // Soft row hover tint inside unified cards
                    if is_grouped(&it.kind) && over_r && matches!(it.kind, Kind::Switch(_) | Kind::SwitchOff(_) | Kind::Link(..)) {
                        let rad = if it.grp_first && it.grp_last { 11.0 } else { 0.0 };
                        let pad = if it.grp_first || it.grp_last { 1.0 } else { 0.0 };
                        g.rect(rc(cx + pad, top + pad, cw - 2.0 * pad, it.h - 2.0 * pad), rad, ink, if dark { 0.04 } else { 0.035 });
                    }

                    let field = |fx: f64, fw: f64| {
                        g.rect(rc(fx, y, fw, h), 8.0, pill_bg, if dark { 0.72 } else { 0.85 });
                        g.border(rc(fx, y, fw, h), 8.0, if over { a } else { ink }, if over { 0.58 } else { 0.09 });
                    };
                    let label_pair = |g: &Gfx, max_nw: f64| {
                        if it.desc.is_empty() {
                            let t = g.text(it.name, &self.font, 12.8, false, Some(16.5), max_nw, 2.0);
                            let rows = t.as_ref().map_or(1.0, |t| t.rows().min(2.0));
                            g.write(&t, cx + 16.0, top + (it.h - rows * 16.5) / 2.0, ink, 0.92, false);
                        } else {
                            let t = g.text(it.name, &self.font, 12.6, false, Some(16.0), max_nw, 1.0);
                            g.write(&t, cx + 16.0, top + 10.5, ink, 0.94, false);
                            let d = g.text(it.desc, &self.font, 10.6, false, Some(14.0), max_nw, 1.0);
                            g.write(&d, cx + 16.0, top + 29.0, ink, 0.48, false);
                        }
                    };
                    let name = |g: &Gfx| {
                        let max_nw = (self.ctrl_x() - cx - 22.0).max(90.0);
                        label_pair(g, max_nw);
                    };
                    let toggle = |on: bool| {
                        let tr = rc(x, mid - 11.0, 40.0, 22.0);
                        if on {
                            // Subtle outer glow when active
                            g.rect(rc(x - 2.0, mid - 13.0, 44.0, 26.0), 13.0, a, 0.16);
                            let tg = g.linear(pt(x, mid), pt(x + 40.0, mid), &[(0.0, a, 1.0), (1.0, a_soft, 1.0)]);
                            g.fill(tr, 11.0, tg);
                        } else {
                            g.rect(tr, 11.0, pill_bg, 0.95);
                            g.border(tr, 11.0, ink, if dark { 0.16 } else { 0.22 });
                        }
                        let kx = if on { x + 21.0 } else { x + 3.0 };
                        g.rect(rc(kx, mid - 8.0, 16.0, 16.0), 8.0, WHITE, 1.0);
                        if !on { g.border(rc(kx, mid - 8.0, 16.0, 16.0), 8.0, Rgb(0, 0, 0), 0.12) }
                    };

                    match &it.kind {
                        Kind::Head => {
                            let ht = g.text(&it.name.to_uppercase(), &self.font, 10.2, true, None, cw, 1.0);
                            g.write(&ht, cx + 6.0, top + 6.0, ink, 0.48, false);
                        }
                        Kind::Note => {
                            let nt = g.text(it.name, &self.font, 11.2, false, Some(15.5), cw - 12.0, 10.0);
                            g.write(&nt, cx + 6.0, top + 2.0, ink, 0.48, false);
                        }
                        Kind::Choice(key, list) => {
                            name(g); field(x, w);
                            word(&list[self.index(key, list)].0, x + 11.0, mid, 0.96, w - 34.0);
                            g.shape(&self.icons.arrow, x + w - 20.0, mid - 2.0, 1.0, if over { a_soft } else { ink }, if over { 0.95 } else { 0.55 }, Some(1.4));
                        }
                        Kind::Num(key, n, min, max, unit) => {
                            name(g);
                            let v = self.number(key, *n, *min, *max);
                            let (rx, rw) = self.rail(i);
                            let frac = ((v - min) as f64 / (max - min) as f64).clamp(0.0, 1.0);
                            let at = rx + rw * frac;
                            g.rect(rc(rx - 4.0, mid - 2.0, rw + 8.0, 4.0), 2.0, ink, if dark { 0.14 } else { 0.12 });
                            let sg = g.linear(pt(rx, mid), pt(at.max(rx + 1.0), mid), &[(0.0, a, 1.0), (1.0, a_soft, 1.0)]);
                            g.fill(rc(rx - 4.0, mid - 2.0, (at - rx + 4.0).max(0.0), 4.0), 2.0, sg);
                            let active_drag = over || self.drag == Some(i);
                            if active_drag {
                                g.rect(rc(at - 11.0, mid - 11.0, 22.0, 22.0), 11.0, a, 0.22);
                            }
                            let r = if active_drag { 7.5 } else { 6.5 };
                            g.rect(rc(at - r, mid - r, 2.0 * r, 2.0 * r), r, WHITE, 1.0);
                            g.border(rc(at - r, mid - r, 2.0 * r, 2.0 * r), r, a, 1.0);

                            // Compact value pill badge
                            let val_s = if v > 0 && *min < 0 { format!("+{v}{unit}") } else { format!("{v}{unit}") };
                            let br = rc(x + w - 52.0, mid - 11.0, 52.0, 22.0);
                            g.rect(br, 6.0, ink, if dark { 0.055 } else { 0.05 });
                            let lt = g.text(&val_s, &self.font, 11.2, true, None, 48.0, 1.0);
                            if let Some(l) = &lt { g.write(&lt, br.left as f64 + (52.0 - l.width) / 2.0, mid - l.height() / 2.0, ink, 0.84, true) }
                        }
                        Kind::Switch(key) => {
                            label_pair(g, x - cx - 28.0);
                            toggle(self.text(key) != "nao");
                        }
                        Kind::SwitchOff(key) => {
                            label_pair(g, x - cx - 28.0);
                            toggle(self.text(key) == "sim");
                        }
                        Kind::Write(key, _) => {
                            name(g); field(x, w);
                            let sv = self.text(key);
                            let full = g.text(&sv, &self.font, 12.2, false, None, 1e4, 1.0);
                            let wide = full.as_ref().map_or(0.0, |t| t.width);
                            let shift = (wide - (w - 22.0)).max(0.0);
                            g.clip(rc(x + 8.0, y, w - 16.0, h), || { if let Some(l) = &full { g.write(&full, x + 10.0 - shift, mid - l.height() / 2.0, ink, 0.98, true) } });
                            if self.focus == Some(i) {
                                g.rect(rc(x + 10.5 + wide - shift, mid - 8.0, 1.0, 16.0), 0.0, ink, 1.0);
                                g.rect(rc(x + 2.0, y + h - 2.0, w - 4.0, 2.0), 1.0, a, 1.0);
                            }
                        }
                        Kind::Push(run) => {
                            let danger = matches!(run, Run::Restore);
                            let tint = if danger { Rgb(235, 82, 95) } else { a };
                            g.rect(rc(x, y, w, h), 10.0, if over { tint } else { card_bg }, if over { if dark { 0.16 } else { 0.1 } } else { 1.0 });
                            g.border(rc(x, y, w, h), 10.0, if over { tint } else { ink }, if over { 0.45 } else if dark { 0.08 } else { 0.1 });
                            let owned;
                            let label = if matches!(run, Run::ClearCache) {
                                let mut c = self.cache_sz.borrow_mut();
                                if c.0.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2)) {
                                    c.0 = Some(std::time::Instant::now());
                                    c.1 = crate::cache::size_label();
                                }
                                owned = format!("{}  ·  {}", it.name, c.1);
                                owned.as_str()
                            } else { it.name };
                            let tc = if over && danger { Rgb(255, 130, 140) } else if over { a_soft } else { ink };
                            let t = g.text(label, &self.font, 12.5, true, None, w - 16.0, 1.0);
                            if let Some(l) = &t { g.write(&t, x + (w - l.width) / 2.0, mid - l.height() / 2.0, tc, if over { 1.0 } else { 0.9 }, true) }
                        }
                        Kind::Link(sub, _, badge) => {
                            let mut tx = cx + 16.0;
                            match badge {
                                Badge::GitHub => {
                                    g.rect(rc(tx, mid - 16.0, 32.0, 32.0), 10.0, if over { a } else { ink }, if over { 0.2 } else { 0.07 });
                                    g.shape(&self.icons.gh, tx + 6.5, mid - 9.5, 19.0 / 24.0, if over { a_soft } else { ink }, 0.94, None);
                                    tx += 44.0;
                                }
                                Badge::Avatar(key, ch_s) => {
                                    let bmp = if *key == "jefimdev" { &self.avatar_jefim } else { &self.avatar_contrib };
                                    if let Some(b) = bmp {
                                        g.picture(b, rc(tx, mid - 16.0, 32.0, 32.0), 16.0, 1.0);
                                        g.border(rc(tx, mid - 16.0, 32.0, 32.0), 16.0, if over { a } else { ink }, if over { 0.65 } else { 0.16 });
                                    } else {
                                        g.rect(rc(tx, mid - 16.0, 32.0, 32.0), 16.0, a, if over { 0.3 } else { 0.18 });
                                        g.border(rc(tx, mid - 16.0, 32.0, 32.0), 16.0, a, 0.45);
                                        let lt = g.text(ch_s, &self.font, 13.5, true, None, 24.0, 1.0);
                                        if let Some(l) = &lt { g.write(&lt, tx + (32.0 - l.width) / 2.0, mid - l.height() / 2.0, a_soft, 1.0, true) }
                                    }
                                    tx += 44.0;
                                }
                                Badge::None => {}
                            }
                            let title_txt = if it.name == "View Bar Spotify" {
                                format!("View Bar Spotify  ·  v{}", env!("CARGO_PKG_VERSION"))
                            } else { it.name.to_string() };
                            let tt = g.text(&title_txt, &self.font, 12.8, true, None, cx + cw - tx - 46.0, 1.0);
                            g.write(&tt, tx, top + 10.0, if over { a_soft } else { ink }, 0.96, false);
                            let st = g.text(sub, &self.font, 11.0, false, None, cx + cw - tx - 46.0, 1.0);
                            g.write(&st, tx, top + 28.0, ink, 0.52, false);
                            let arr = g.text("↗", &self.font, 13.5, false, None, 24.0, 1.0);
                            if let Some(l) = &arr { g.write(&arr, cx + cw - 16.0 - l.width, mid - l.height() / 2.0, if over { a_soft } else { ink }, if over { 1.0 } else { 0.38 }, true) }
                        }
                    }
                    if self.keys && self.focus == Some(i) {
                        g.line(rc(x - 2.0, y - 2.0, w + 4.0, h + 4.0), 9.0, g.linear(pt(0.0, 0.0), pt(1.0, 0.0), &[(0.0, a, 1.0)]), 1.5);
                    }
                }
            });

            // Thin minimalist scrollbar
            if self.total > ch {
                let (sy, sh) = self.thumb();
                let wide = if self.over.0 > self.w - 14.0 || self.bar.is_some() { 5.0 } else { 3.0 };
                g.rect(rc(self.w - 5.0 - wide, TOP_H + sy, wide, sh), wide / 2.0, ink, if self.bar.is_some() { 0.45 } else { 0.24 });
            }

            // Crisp outer hairline border
            g.border(rc(0.5, 0.5, self.w - 1.0, self.h - 1.0), 10.0, ink, if dark { 0.12 } else { 0.11 });

            // Elevated Dropdown Popover with layered soft shadow
            if let Some((i, n)) = self.drop && let Kind::Choice(key, list) = &self.items[i].kind {
                let (x, y, w, h) = self.list_rect(i, list.len());
                for (pad, alpha) in [(8.0, 0.10), (4.0, 0.14), (1.5, 0.18)] {
                    g.rect(rc(x - pad, y - pad + 4.0, w + 2.0 * pad, h + 2.0 * pad), 11.0 + pad * 0.4, Rgb(0, 0, 0), alpha);
                }
                g.rect(rc(x, y, w, h), 10.0, list_bg, 1.0);
                g.border(rc(x, y, w, h), 10.0, ink, if dark { 0.16 } else { 0.14 });
                let now = self.index(key, list);
                g.clip(rc(x + 1.0, y + 5.0, w - 2.0, h - 10.0), || {
                    let visible = ((h - 10.0) / 32.0).floor().max(1.0) as usize;
                    let start = self.drop_scroll.min(list.len().saturating_sub(visible));
                    for (slot, (j, l)) in list.iter().enumerate().skip(start).enumerate() {
                        let top = y + 5.0 + slot as f64 * 32.0;
                        if top + 32.0 > y + h { break }
                        if j == n { g.rect(rc(x + 5.0, top + 1.0, w - 10.0, 30.0), 7.0, a, if dark { 0.16 } else { 0.1 }) }
                        if j == now { g.rect(rc(x + 9.0, top + 13.0, 6.0, 6.0), 3.0, a_soft, 1.0) }
                        word(&l.0, x + 22.0, top + 16.0, if j == n || j == now { 1.0 } else { 0.85 }, w - 32.0);
                    }
                });
            }
        });
    }

    fn thumb(&self) -> (f64, f64) {
        let ch = self.content_h();
        let h = (ch * ch / self.total).max(32.0);
        (self.scroll / (self.total - ch).max(1.0) * (ch - h), h)
    }

    fn show(&mut self, i: usize) {
        let it = &self.items[i];
        let ch = self.content_h();
        if it.y < self.scroll { self.scroll = (it.y - 10.0).max(0.0) }
        if it.y + it.h > self.scroll + ch - 10.0 { self.scroll = it.y + it.h - ch + 10.0 }
        self.layout();
    }

    fn is_hand(&self, p: (f64, f64)) -> bool {
        if self.drop.is_some() { return self.row(p).is_some() }
        self.hit_close(p) || self.hit_tab(p).is_some() || self.hit_credit(p).is_some()
            || self.at(p).is_some_and(|i| !matches!(self.items[i].kind, Kind::Write(..)))
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let p = ((lp.0 as i16) as f64 / self.scale, ((lp.0 >> 16) as i16) as f64 / self.scale);
        match msg {
            WM_PAINT => unsafe {
                self.refresh_cover();
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(self.hwnd, &mut ps);
                let (w, h) = ((self.w * self.scale).round() as i32, (self.h * self.scale).round() as i32);
                if w > 0 && h > 0 {
                    let need_new = self.surface.borrow().as_ref().is_none_or(|s| s.w != w || s.h != h);
                    if need_new {
                        *self.surface.borrow_mut() = Surface::new(w, h).ok();
                    }
                    if let Some(s) = self.surface.borrow().as_ref() {
                        self.draw(s);
                        let _ = BitBlt(dc, 0, 0, w, h, Some(s.dc()), 0, 0, SRCCOPY);
                    }
                }
                let _ = EndPaint(self.hwnd, &ps);
                return Some(LRESULT(0));
            },
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, if self.hand { IDC_HAND } else { IDC_ARROW }).ok()); }
                return Some(LRESULT(1));
            }
            WM_GETMINMAXINFO => { let m = unsafe { &mut *(lp.0 as *mut MINMAXINFO) }; m.ptMinTrackSize = POINT { x: 480, y: 360 }; return Some(LRESULT(0)) }
            WM_SIZE => { (self.w, self.h) = ((lp.0 & 0xFFFF) as f64 / self.scale, ((lp.0 >> 16) & 0xFFFF) as f64 / self.scale); if self.w > 0.0 { self.layout() } }
            WM_DPICHANGED => {
                self.scale = (wp.0 & 0xFFFF) as f64 / 96.0;
                self.cover_track = u32::MAX;
                self.avatar_jefim = None;
                self.avatar_contrib = None;
                *self.surface.borrow_mut() = None;
                self.refresh_avatars();
                let r = unsafe { *(lp.0 as *const RECT) };
                unsafe { let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); let _ = GetClientRect(self.hwnd, &mut RECT::default()); }
                self.layout();
            }
            WM_AVATAR => self.refresh_avatars(),
            WM_TIMER if wp.0 == TIMER_LIVE => {
                if !self.step_live() { return Some(LRESULT(0)) }
            }
            WM_TIMER => self.flush(),
            WM_ACTIVATE => {}
            WM_MOUSEWHEEL => {
                let delta = (wp.0 >> 16) as i16 as f64 / 120.0;
                if let Some((i, _)) = self.drop && let Kind::Choice(_, list) = &self.items[i].kind {
                    let (_, _, _, h) = self.list_rect(i, list.len());
                    let visible = ((h - 10.0) / 32.0).floor().max(1.0) as usize;
                    let max_scroll = list.len().saturating_sub(visible);
                    if delta < 0.0 {
                        self.drop_scroll = (self.drop_scroll + 1).min(max_scroll);
                    } else if delta > 0.0 {
                        self.drop_scroll = self.drop_scroll.saturating_sub(1);
                    }
                } else {
                    self.scroll -= delta * 60.0;
                    self.layout();
                }
            }
            WM_MOUSEMOVE => {
                self.over = p;
                self.hand = self.is_hand(p);
                if let Some(i) = self.drag { self.drag_to(i, p.0) }
                if let Some(from) = self.bar {
                    let ch = self.content_h();
                    let (_, h) = self.thumb();
                    self.scroll = (p.1 - TOP_H - from) / (ch - h).max(1.0) * (self.total - ch);
                    self.layout();
                }
                if let Some((i, _)) = self.drop && let Some(n) = self.row(p) { self.drop = Some((i, n)) }
            }
            WM_LBUTTONDOWN => {
                self.keys = false;
                if let Some((i, _)) = self.drop.take() {
                    if let Some(n) = self.row_of(i, p) { self.choose(i, n) }
                } else if self.hit_close(p) {
                    unsafe { let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                    return Some(LRESULT(0));
                } else if let Some(fh) = self.hit_credit(p) {
                    match fh {
                        CreditHit::Repo => open_url(REPO_URL),
                        CreditHit::Creator => open_url(CREATOR_URL),
                    }
                } else if let Some(ti) = self.hit_tab(p) {
                    if ti != self.tab {
                        self.tab = ti;
                        self.scroll = 0.0;
                        self.focus = None;
                        self.drop = None;
                        if ti == 0 { self.refresh_monitors() }
                        if ti == 3 && (self.avatar_jefim.is_none() || self.avatar_contrib.is_none()) {
                            fetch_avatars_async(self.hwnd);
                        }
                        self.layout();
                    }
                } else if p.1 < TOP_H && p.0 >= SIDE_W || (p.0 < SIDE_W && p.1 < 70.0) {
                    unsafe {
                        let _ = ReleaseCapture();
                        SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
                    }
                    return Some(LRESULT(0));
                } else if p.0 > self.w - 14.0 && p.1 >= TOP_H && self.total > self.content_h() {
                    let (y, h) = self.thumb();
                    let rel = p.1 - TOP_H;
                    self.bar = Some(if rel >= y && rel < y + h { rel - y } else { h / 2.0 });
                    unsafe { SetCapture(self.hwnd); }
                } else {
                    self.focus = self.at(p);
                    if let Some(i) = self.focus {
                        match self.items[i].kind {
                            Kind::Num(..) => { self.drag = Some(i); unsafe { SetCapture(self.hwnd); } self.drag_to(i, p.0) }
                            Kind::Push(_) => {}
                            _ => self.act(i),
                        }
                    }
                }
            }
            WM_LBUTTONUP => {
                if self.drag.take().is_some() | self.bar.take().is_some() { unsafe { let _ = ReleaseCapture(); } }
                else if let Some(i) = self.focus && matches!(self.items[i].kind, Kind::Push(_)) && self.at(p) == Some(i) { self.act(i); self.focus = None }
            }
            WM_CAPTURECHANGED => (self.drag, self.bar) = (None, None),
            WM_KEYDOWN => self.key(wp.0 as u16),
            WM_CHAR => {
                // Decode UTF-16 surrogate pairs so emojis and supplementary chars type intact.
                thread_local! { static HIGH_SURROGATE: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) }; }
                let u = wp.0 as u16;
                let c = if (0xD800..=0xDBFF).contains(&u) {
                    HIGH_SURROGATE.set(Some(u));
                    return Some(LRESULT(0));
                } else if (0xDC00..=0xDFFF).contains(&u) {
                    let Some(hi) = HIGH_SURROGATE.take() else { return Some(LRESULT(0)) };
                    let cp = 0x10000 + (((hi as u32 - 0xD800) << 10) | (u as u32 - 0xDC00));
                    char::from_u32(cp)?
                } else {
                    HIGH_SURROGATE.set(None);
                    char::from_u32(u as u32)?
                };
                if let Some(i) = self.focus && let Kind::Write(key, _) = self.items[i].kind {
                    let mut s = self.text(key);
                    match c { '\u{8}' => { s.pop(); } '\u{16}' => s += &paste(), c if c.is_control() => return Some(LRESULT(0)), c => s.push(c) }
                    self.write(i, s);
                }
            }
            _ => return None,
        }
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
        if msg == WM_ACTIVATE { None } else { Some(LRESULT(0)) }
    }

    fn row_of(&self, i: usize, p: (f64, f64)) -> Option<usize> {
        let Kind::Choice(_, list) = &self.items[i].kind else { return None };
        let (x, y, w, h) = self.list_rect(i, list.len());
        let visible = ((h - 10.0) / 32.0).floor().max(1.0) as usize;
        let start = self.drop_scroll.min(list.len().saturating_sub(visible));
        if p.0 >= x && p.0 < x + w && p.1 >= y + 5.0 && p.1 < y + h - 5.0 {
            let idx = start + ((p.1 - y - 5.0) / 32.0) as usize;
            (idx < list.len()).then_some(idx)
        } else { None }
    }
    fn row(&self, p: (f64, f64)) -> Option<usize> { self.row_of(self.drop?.0, p) }

    fn drag_to(&mut self, i: usize, x: f64) {
        let Kind::Num(_, _, min, max, _) = self.items[i].kind else { return };
        let (rx, rw) = self.rail(i);
        self.slide(i, min + ((x - rx) / rw * (max - min) as f64).round() as i32);
    }

    fn key(&mut self, k: u16) {
        let k = VIRTUAL_KEY(k);
        if let Some((i, n)) = self.drop {
            let Kind::Choice(_, list) = &self.items[i].kind else { return };
            let last = list.len() - 1;
            let (_, _, _, h) = self.list_rect(i, list.len());
            let visible = ((h - 10.0) / 32.0).floor().max(1.0) as usize;
            let max_scroll = list.len().saturating_sub(visible);
            match k {
                VK_UP => {
                    let next = n.saturating_sub(1);
                    if next < self.drop_scroll { self.drop_scroll = next; }
                    self.drop = Some((i, next));
                }
                VK_DOWN => {
                    let next = (n + 1).min(last);
                    if next >= self.drop_scroll + visible {
                        self.drop_scroll = (next + 1 - visible).min(max_scroll);
                    }
                    self.drop = Some((i, next));
                }
                VK_RETURN | VK_SPACE => { self.drop = None; self.choose(i, n) }
                VK_ESCAPE | VK_TAB => self.drop = None,
                _ => {}
            }
            return;
        }
        match k {
            VK_TAB => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                if ctrl {
                    let next_tab = (self.tab + if back { 3 } else { 1 }) % 4;
                    self.tab = next_tab;
                    self.scroll = 0.0;
                    self.focus = None;
                    self.drop = None;
                    if next_tab == 0 { self.refresh_monitors() }
                    if next_tab == 3 && (self.avatar_jefim.is_none() || self.avatar_contrib.is_none()) {
                        fetch_avatars_async(self.hwnd);
                    }
                    self.layout();
                    return;
                }
                let valid: Vec<usize> = (0..self.items.len()).filter(|&i| self.items[i].tab == self.tab && self.items[i].h > 0.0 && !matches!(self.items[i].kind, Kind::Head | Kind::Note)).collect();
                if valid.is_empty() { return }
                let pos = self.focus.and_then(|f| valid.iter().position(|&v| v == f)).unwrap_or(if back { 0 } else { valid.len() - 1 });
                let next = valid[(pos + if back { valid.len() - 1 } else { 1 }) % valid.len()];
                (self.focus, self.keys) = (Some(next), true);
                self.show(next);
            }
            VK_ESCAPE => unsafe { let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); },
            VK_PRIOR | VK_NEXT => { self.scroll += if k == VK_NEXT { self.content_h() * 0.8 } else { -self.content_h() * 0.8 }; self.layout() }
            _ => if let Some(i) = self.focus {
                match (&self.items[i].kind, k) {
                    (Kind::Num(key, n, min, max, _), VK_LEFT | VK_RIGHT) => { let v = self.number(key, *n, *min, *max); self.slide(i, v + if k == VK_RIGHT { 1 } else { -1 }) }
                    (Kind::Choice(key, list), VK_LEFT | VK_RIGHT) => { let n = self.index(key, list); self.choose(i, if k == VK_RIGHT { n + 1 } else { n.saturating_sub(1) }) }
                    (Kind::Write(..), _) => {}
                    (_, VK_SPACE | VK_RETURN) => self.act(i),
                    _ => {}
                }
            },
        }
    }
}

fn paste() -> String {
    unsafe {
        if OpenClipboard(None).is_err() { return String::new() }
        let s = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() { return None }
            let mut n = (0..GlobalSize(g) / 2).take(200).take_while(|i| *p.add(*i) != 0).count();
            if n > 0 && (0xD800..=0xDBFF).contains(&*p.add(n - 1)) {
                n -= 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        });
        let _ = CloseClipboard();
        s.unwrap_or_default()
    }
}

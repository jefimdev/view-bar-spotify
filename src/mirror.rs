//! Clipe inteiro, no tempo da musica: o Windows mostra ao vivo, na tela toda, o pedaco da janela do Spotify onde o video toca
//! (o mesmo recurso das miniaturas do Alt+Tab). Nada e gravado nem copiado; quem toca o video e o Spotify.
//! O Windows so faz isso em janela solta, entao sao duas logo acima da area de trabalho, que deixam o mouse passar:
//! a do video e, por cima, uma transparente com o nome e o painel.
//! Para a imagem ficar nitida, o video vai para o miniplayer do proprio Spotify, aumentado e guardado fora da tela.
use crate::{gpu::Gpu, log, media, volume};
use std::{sync::{Arc, Mutex, mpsc::*}, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, Graphics::{DirectComposition::IDCompositionTarget, Dwm::*, Gdi::*}, System::{Com::*, Variant::VARIANT}, UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}, core::*};

/// Janela do Spotify e o lugar do video dentro dela.
#[derive(Clone, Copy, PartialEq)]
pub struct Spot { window: isize, x: i32, y: i32, w: i32, h: i32 }

#[derive(Default)]
struct Shared { look: bool, want: bool, spot: Option<Spot> }

pub struct Mirror {
    desktop: HWND, w: i32, h: i32, shared: Arc<Mutex<Shared>>, stop: Option<Sender<()>>, done: Option<Receiver<()>>,
    video: HWND, over: HWND, target: Option<IDCompositionTarget>, thumb: isize, now: Option<Spot>, light: f64,
}

const PASS: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0); // mouse atravessa, fora do Alt+Tab, sem foco

impl Mirror {
    pub fn new(desktop: HWND, mon: RECT, owns_mirror: bool) -> Mirror {
        let (w, h) = (mon.right - mon.left, mon.bottom - mon.top);
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (stop, done) = if owns_mirror {
            let ((stop, end), (tx, done), s) = (channel(), channel(), shared.clone());
            std::thread::spawn(move || {
                unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
                match Finder::new(end, mon) { Ok(mut f) => f.search(&s), Err(e) => log(&format!("mirror {:?}", e.code())) }
                let _ = tx.send(());
            });
            (Some(stop), Some(done))
        } else {
            (None, None)
        };
        Mirror { desktop, w, h, shared, stop, done, video: HWND::default(), over: HWND::default(), target: None, thumb: 0, now: None, light: 0.0 }
    }

    /// Onde o video esta agora, ou None: sem clipe, em modo audio, minimizado ou fora da vista.
    pub fn found(&self) -> Option<Spot> { self.shared.lock().unwrap().spot }
    /// want: o clipe esta ligado, visivel ou nao; desligado, o miniplayer volta ao normal.
    /// look: procura so quando alguem ve; parado, o ultimo lugar continua valendo.
    pub fn set(&self, want: bool, look: bool) { let mut s = self.shared.lock().unwrap(); (s.want, s.look) = (want, look) }
    pub fn on(&self) -> bool { self.target.is_some() }

    /// Abre as janelas e passa a cena para cima do video. false se o Windows recusar.
    pub fn open(&mut self, gpu: &Gpu, class: PCWSTR, from: &IDCompositionTarget, mon_pos: (i32, i32)) -> bool {
        let make = |name: PCWSTR, ex: WINDOW_EX_STYLE| unsafe {
            let h = CreateWindowExW(PASS | ex, class, name, WS_POPUP, mon_pos.0, mon_pos.1, self.w, self.h, None, None, None, None).ok()?;
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            Some(h)
        };
        (self.video, self.over) = (make(w!("View Bar Spotify video"), WINDOW_EX_STYLE(0)).unwrap_or_default(), make(w!("View Bar Spotify over video"), WS_EX_NOREDIRECTIONBITMAP).unwrap_or_default());
        self.light = 0.0;
        if let Ok(t) = gpu.place(self.over) && gpu.move_to(Some(from), &t).is_ok() {
            self.target = Some(t);
            if self.follow() { return true }
        }
        self.close(gpu, from);
        false
    }

    /// Acompanha o video quando a janela do Spotify muda e mantem as duas janelas coladas na area de trabalho.
    pub fn follow(&mut self) -> bool {
        let (Some(s), true) = (self.found(), self.on()) else { return false };
        unsafe {
            if self.thumb == 0 || self.now.is_none_or(|n| n.window != s.window) {
                if self.thumb != 0 { let _ = DwmUnregisterThumbnail(std::mem::take(&mut self.thumb)); }
                match DwmRegisterThumbnail(self.video, HWND(s.window as _)) { Ok(t) => self.thumb = t, Err(_) => return false }
            }
            if self.now != Some(s) { self.now = Some(s); self.draw() }
            let prev = |h| GetWindow(h, GW_HWNDPREV).unwrap_or_default();
            let mut above = prev(self.desktop);
            if above != self.video || prev(self.video) != self.over {
                while !above.is_invalid() && (above == self.video || above == self.over) { above = prev(above) }
                let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER;
                let _ = SetWindowPos(self.over, Some(above), 0, 0, 0, 0, flags);
                let _ = SetWindowPos(self.video, Some(self.over), 0, 0, 0, 0, flags);
            }
        }
        true
    }

    /// Um quadro da cena: o video entra aos poucos.
    pub fn step(&mut self, dt: f64) {
        if self.thumb == 0 || self.light >= 1.0 { return }
        self.light = (self.light + dt / 0.8).min(1.0);
        self.draw();
    }

    fn draw(&self) {
        let Some(s) = self.now else { return };
        // cobre a tela em qualquer formato, cortando o que sobra
        let grow = (self.w as f64 / s.w as f64).max(self.h as f64 / s.h as f64);
        let (w, h) = (self.w as f64 / grow, self.h as f64 / grow);
        let (x, y) = (s.x as f64 + (s.w as f64 - w) / 2.0, s.y as f64 + (s.h as f64 - h) / 2.0);
        let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: 1 | 2 | 4 | 8 | 16, rcDestination: RECT { left: 0, top: 0, right: self.w, bottom: self.h }, rcSource: RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }, opacity: (255.0 * self.light) as u8, fVisible: true.into(), fSourceClientAreaOnly: false.into() };
        unsafe { let _ = DwmUpdateThumbnailProperties(self.thumb, &p); }
    }

    /// Devolve a cena para a janela dela e fecha as duas.
    pub fn close(&mut self, gpu: &Gpu, to: &IDCompositionTarget) {
        unsafe {
            if self.thumb != 0 { let _ = DwmUnregisterThumbnail(self.thumb); }
            let _ = gpu.move_to(self.target.as_ref(), to);
            (self.thumb, self.now, self.target) = (0, None, None);
            for h in [std::mem::take(&mut self.over), std::mem::take(&mut self.video)] { if !h.is_invalid() { let _ = DestroyWindow(h); } }
        }
    }

    /// Espera o miniplayer do Spotify voltar ao normal antes de sair.
    pub fn end(&mut self) {
        self.stop = None;
        if let Some(done) = self.done.take() {
            let _ = done.recv_timeout(Duration::from_millis(1500));
        }
    }
}

// ---------- achar o video ----------

struct Finder { ui: IUIAutomation, walk: IUIAutomationTreeWalker, page: IUIAutomationCondition, to_video: IUIAutomationCondition, press: IUIAutomationCondition, cache: IUIAutomationCacheRequest, names: regex_lite::Regex, end: Receiver<()>, mon: RECT, w: i32, h: i32, mini: HWND, was: RECT, last_parked_h: Option<i32> }

// textos do Spotify nos 74 idiomas dele: nem a pagina nem o botao tem outro sinal que a acessibilidade mostre
const PAGES: [&str; 9] = ["Spotify MiniPlayer", "I-Spotify MiniPlayer", "Kichezaji kidogo cha Spotify", "Spotify አነስተኛ ማጫወቻ", "Spotifyमिनीप्लेयर", "Spotify मिनिप्लेयर", "Spotify ମିନିପ୍ଲେୟାର୍\u{200d}", "Spotify ਮਿੰਨੀਪਲੇਅਰ", "Spotify منی پلیئر"];
const BUTTON: &str = concat!("mini.?(player|pleyer|plejer|r?rep|lect|leit|speler|spelar|a[fv]spiller|soit|lejátszó|odtwarz|p[rř]ehr|predvaj|oynat)",
    "|reproductor en miniatura|lecteur réduit|(pemutar|pemain) mini|smáspilar|mažaj.{1,3} leistuv|mažąjį leistuv|sīkatskaņot|kichezaji kidogo|phát thu nhỏ|sidlali esincane",
    "|мини.?пле|мініпрогр|አነስተኛ አጫዋች|المشغ.{1,3}ل ال.?صغ|مینی.?پخش|منی پلیئر|מיני.?נגן|मिन[िी]प्ले|মিনিপ্লে|મિનિપ્લે|ਮਿੰਨੀਪਲੇ|ମିନିପ୍ଲେ|மினிபிளே|మినీప్లే|ಮಿನಿಪ್ಲೇ|മിനിപ്ലേ|มินิเพล|ミニプレ|미니플레|迷你播放");

/// O botao "Mudar para video" do Spotify, texto exato em cada idioma.
const TO_VIDEO: [&str; 66] = [
    "Skakel oor na video", "ወደ ቪድዮ ቀይር", "تبديل للفيديو", "حوّل للفيديو", "تبديل إلى فيديو", "الانتقال إلى الفيديو", "Videoya keçin",
    "Превключете към видео", "वीडियो में बदलीं", "ভিডিওতে সুইচ করুন", "Prebaci na videozapis", "Canvia a vídeo", "Přepnout na video",
    "Skift til video", "Zu Video wechseln", "Αλλαγή σε βίντεο", "Switch to video", "Cambiar a video", "Cambiar a vídeo", "Lülitu videole",
    "Aldatu bideora", "تغییر دادن به پخش تصویری", "Vaihda videoon", "Lumipat sa video", "Passer à la vidéo", "વીડિયો પર સ્વિચ કરો", "מעבר לווידאו",
    "वीडियो पर स्विच करें", "Váltás videóra", "Beralih ke video", "Skipta yfir í vídeó", "Passa a video", "ビデオに切り替える", "ವೀಡಿಯೊಗೆ ಬದಲಿಸಿ", "동영상으로 전환",
    "Įjungti vaizdą", "Pārslēgties uz video", "Префрли се на видео", "വീഡിയോയിലേക്ക് മാറുക", "व्हिडिओवर स्विच करा", "Bertukar kepada video",
    "Bytt til video", "भिडियो प्रयोग गर्नुहोस्", "Overschakelen naar video", "ଭିଡିଓକୁ ସ୍ୱିଚ୍ କରନ୍ତୁ", "ਵੀਡੀਓ 'ਤੇ ਸਵਿੱਚ ਕਰੋ", "ویڈیو تے سوئچ کرو",
    "Przełącz na wideo", "Mudar para vídeo", "Comută la video", "Переключиться на видеорежим", "Prepnúť na video", "Preklopi na videoposnetek",
    "Pređi na video sadržaj", "Växla till video", "Badili utumie video", "வீடியோவுக்கு மாற்று", "వీడియోకి మారండి", "สลับเป็นวิดีโอ", "Videoya geç",
    "Перейти на відео", "ویڈیو پر سوئچ کریں", "Chuyển sang phát video", "切换至视频", "切換至影片", "Shintshela kuvidiyo",
];

const TRIES: u8 = 3; // pedidos de video por musica
const POPUP: i32 = (WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0) as i32;
fn rect(h: HWND) -> Option<RECT> { let mut r = RECT::default(); unsafe { GetWindowRect(h, &mut r).ok()? }; Some(r) }
/// Janela do Spotify sem os botoes de minimizar e maximizar.
fn small(h: HWND) -> bool { unsafe { GetWindowLongW(h, GWL_STYLE) & POPUP == 0 } }
fn monitor_at(l: i32, t: i32, r: i32, b: i32) -> HMONITOR { unsafe { MonitorFromRect(&RECT { left: l, top: t, right: r, bottom: b }, MONITOR_DEFAULTTONULL) } }
fn dpi(m: HMONITOR) -> i32 { let (mut x, mut y) = (96, 96); unsafe { let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y); } x as i32 }
fn bounds(m: HMONITOR) -> RECT { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; unsafe { let _ = GetMonitorInfoW(m, &mut i); } i.rcMonitor }
/// Escala do monitor no ponto informado (fallback: monitor principal).
pub fn dpi_at(x: i32, y: i32) -> i32 {
    let m = monitor_at(x, y, x + 1, y + 1);
    let d = if !m.is_invalid() { dpi(m) } else { dpi(monitor_at(0, 0, 1, 1)) };
    d.max(72)
}

impl Finder {
    fn new(end: Receiver<()>, mon: RECT) -> Result<Finder> {
        let (w, h) = (mon.right - mon.left, mon.bottom - mon.top);
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let any = |names: &[&str]| ui.CreateOrConditionFromNativeArray(&names.iter().map(|n| ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(*n)).map(Some)).collect::<Result<Vec<_>>>()?);
            let (page, to_video) = (any(&PAGES)?, any(&TO_VIDEO)?);
            let press = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            let cache = ui.CreateCacheRequest()?;
            cache.AddProperty(UIA_NamePropertyId)?;
            cache.AddProperty(UIA_ClassNamePropertyId)?;
            Ok(Finder { walk: ui.RawViewWalker()?, ui, page, to_video, press, cache, names: regex_lite::Regex::new(BUTTON).map_err(|_| Error::empty())?, end, mon, w, h, mini: HWND::default(), was: RECT::default(), last_parked_h: crate::settings::text("parked_mini_h").and_then(|v| v.parse::<i32>().ok()) })
        }
    }

    /// Espera; true quando e hora de sair.
    fn over(&self, ms: u64) -> bool { !matches!(self.end.recv_timeout(Duration::from_millis(ms)), Err(RecvTimeoutError::Timeout)) }

    fn search(&mut self, shared: &Mutex<Shared>) {
        let mut found: Option<(HWND, IUIAutomationElement)> = None;
        let (mut lost, mut idle, mut tried) = (9, 0, false);
        // Only adopt a window previously parked by us if UIA confirms it really hosts Spotify MiniPlayer.
        let p = parked();
        self.mini = if !p.is_invalid() && self.mini_page(p).is_some() { p } else { HWND::default() };
        let mut n = 0u32;
        let (mut song, mut tries, mut last, mut saw_video) = (String::new(), 0, Instant::now(), false);
        while !self.over(500) {
            let (want, look) = { let s = shared.lock().unwrap(); (s.want, s.look) };
            idle = if want { 0 } else { idle + 1 };
            if idle == 6 { shared.lock().unwrap().spot = None; self.give_back(); (found, tried) = (None, false) }
            if !self.mini.is_invalid() && n.is_multiple_of(4) { self.park() } // um monitor entrou, saiu ou mudou de escala
            n += 1;
            if !look { continue }
            let mut spot = found.as_ref().and_then(|(h, b)| self.measure(*h, b));
            // a procura completa custa uns 80 ms: logo que o video some e, depois, a cada 2 s
            if spot.is_none() && (lost < 4 || n % 4 == 1) {
                found = None;
                let all = windows();
                let mini = all.iter().copied().find(|h| small(*h) && self.mini_page(*h).is_some());
                if let Some(m) = mini { self.adopt(m) }
                for h in mini.map_or(all, |m| vec![m]) {
                    let b = if Some(h) == mini { self.mini_page(h).and_then(|p| self.player(p, 6)) } else { self.frame(h) };
                    if let Some(b) = b && let Some(s) = self.measure(h, &b) { (found, spot) = (Some((h, b)), Some(s)); break }
                }
                // depois de uma musica sem clipe o Spotify fica no audio, mesmo quando a seguinte tem: pede o video de novo.
                // Poucas vezes por musica, e nenhuma depois que ele apareceu: quem voltar para o audio fica no audio
                let m = media::snap();
                let now = format!("{}\t{}", m.title, m.artist);
                if now != song { (song, tries, saw_video) = (now, 0, false) }
                if spot.is_none() && !saw_video && lost >= 2 && m.playing && tries < TRIES && (tries == 0 || last.elapsed() > Duration::from_secs(6)) && self.ask_video(mini) { (tries, last) = (tries + 1, Instant::now()) }
            }
            if spot.is_some() { saw_video = true; tries = TRIES; }
            // uma vez por video: se a pessoa fechar o miniplayer, fica fechado
            if spot.is_some() && !tried {
                tried = true;
                if let Some(h) = found.as_ref().map(|f| f.0) && !small(h) && self.enlarge(h).unwrap_or(false) {
                    found = None;
                    spot = None;
                }
            }
            // na troca de musica o quadro some por um instante
            lost = if spot.is_none() { lost + 1 } else { 0 };
            if spot.is_some() || lost > 2 { shared.lock().unwrap().spot = spot }
            if lost == 8 { tried = false }
        }
        shared.lock().unwrap().spot = None;
        self.give_back();
    }

    /// Aperta "Mudar para video". false se o botao nao existe: a musica nao tem clipe ou ja esta no video.
    fn ask_video(&self, mini: Option<HWND>) -> bool {
        unsafe {
            for h in mini.map_or_else(windows, |m| vec![m]) {
                let Ok(all) = self.ui.ElementFromHandle(h).and_then(|e| e.FindAll(TreeScope_Descendants, &self.to_video)) else { continue };
                for i in 0..all.Length().unwrap_or(0) {
                    let Ok(press) = all.GetElement(i).and_then(|b| b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)) else { continue };
                    let front = GetForegroundWindow();
                    if press.Invoke().is_err() { continue }
                    // se o Spotify pegar o foco, ele volta para onde a pessoa estava
                    for _ in 0..20 {
                        if self.over(25) { break }
                        let f = GetForegroundWindow();
                        if f != front && windows().contains(&f) { focus(front); break }
                    }
                    return true;
                }
            }
        }
        false
    }

    fn mini_page(&self, h: HWND) -> Option<IUIAutomationElement> { unsafe { self.ui.ElementFromHandle(h).ok()?.FindFirst(TreeScope_Descendants, &self.page).ok() } }

    /// O quadro de video dentro do miniplayer.
    fn player(&self, e: IUIAutomationElement, deep: u32) -> Option<IUIAutomationElement> {
        unsafe {
            if e.CurrentClassName().is_ok_and(|c| String::from_utf16_lossy(&c).contains("VideoPlayer")) { return Some(e) }
            if deep == 0 { return None }
            let mut c = self.walk.GetFirstChildElement(&e).ok();
            while let Some(k) = c {
                if let Some(f) = self.player(k.clone(), deep - 1) { return Some(f) }
                c = self.walk.GetNextSiblingElement(&k).ok();
            }
        }
        None
    }

    /// Nomes lidos de uma vez: um botao que some no meio da leitura nao derruba a busca.
    fn buttons(&self, h: HWND) -> Option<Vec<IUIAutomationElement>> {
        unsafe {
            let all = self.ui.ElementFromHandle(h).ok()?.FindAllBuildCache(TreeScope_Descendants, &self.press, &self.cache).ok()?;
            Some((0..all.Length().ok()?).filter_map(|i| all.GetElement(i).ok()).collect())
        }
    }

    /// O quadro do video e o que envolve os botoes desenhados sobre a imagem e tem formato de video; com a capa ele e quadrado.
    fn frame(&self, h: HWND) -> Option<IUIAutomationElement> {
        unsafe {
            for b in self.buttons(h)? {
                if !b.CachedClassName().is_ok_and(|c| String::from_utf16_lossy(&c).contains("over-media")) { continue }
                let mut e = b;
                for _ in 0..7 {
                    let Ok(up) = self.walk.GetParentElement(&e) else { break };
                    e = up;
                    if e.CurrentBoundingRectangle().is_ok_and(video_like) { return Some(e) }
                }
            }
        }
        None
    }

    fn measure(&self, h: HWND, b: &IUIAutomationElement) -> Option<Spot> {
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() { return None }
            let (w, r) = (rect(h)?, b.CurrentBoundingRectangle().ok()?);
            if !video_like(r) { return None }
            // rolado para fora da vista: o que se veria no lugar e outra coisa
            let (mut top, mut low, mut e) = (r.top, r.bottom, b.clone());
            while let Ok(up) = self.walk.GetParentElement(&e) {
                e = up;
                if let Ok(p) = e.CurrentBoundingRectangle() && p.bottom - p.top > 60 {
                    if p.right <= r.left || p.left >= r.right { return None }
                    (top, low) = (top.max(p.top), low.min(p.bottom));
                }
                if e.CurrentControlType().is_ok_and(|t| t == UIA_DocumentControlTypeId) { break } // dali para fora sao janelas do Spotify, e uma delas as vezes informa o lugar errado
            }
            if low - top < r.bottom - r.top - 3 { return None }
            const EDGE: i32 = 4; // cantos arredondados
            Some(Spot { window: h.0 as isize, x: r.left - w.left + EDGE, y: r.top - w.top + EDGE, w: r.right - r.left - 2 * EDGE, h: r.bottom - r.top - 2 * EDGE })
        }
    }

    // ---------- miniplayer grande ----------

    /// Lugar do miniplayer grande: fora da tela, com uma tira a vista (sem nada a vista, o Spotify para de desenhar).
    /// A tira fica no monitor do fundo, na borda sem outro monitor ao lado: noutro, uma janela maximizada a taparia e o video pararia.
    fn place(&self) -> (i32, i32, i32, i32) {
        // 77 e 24: rodape e margens do miniplayer em volta do video. A tira e a borda invisivel da janela e mais um pouco; tudo cresce com a escala
        let (ox, oy) = (self.mon.left, self.mon.top);
        let size = |d: i32| unsafe { ((self.h - 77 * d / 96) * 16 / 9 + 24 * d / 96, GetSystemMetricsForDpi(SM_CXSIZEFRAME, d as u32) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d as u32) + 2 * d / 96) };
        let free = |l, t, r, b| monitor_at(l, t, r, b).is_invalid();
        let (w, s) = size(dpi_at(ox, oy));
        if free(ox + self.w, oy, ox + self.w + w, oy + self.h) { return (ox + self.w - s, oy, w, self.h) }
        if free(ox - w, oy, ox, oy + self.h) { return (ox + s - w, oy, w, self.h) }
        if w <= self.w && free(ox, oy - self.h, ox + w, oy) { return (ox, oy + s - self.h, w, self.h) }
        // cercado de monitores: a borda direita do ultimo deles
        let (top, right, high) = unsafe { (GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
        let last = monitor_at(right - 1, top, right, top + high);
        let lb = bounds(last);
        let lh = (lb.bottom - lb.top).max(200);
        let ld = dpi(last);
        let (lw, ls) = unsafe { ((lh - 77 * ld / 96) * 16 / 9 + 24 * ld / 96, GetSystemMetricsForDpi(SM_CXSIZEFRAME, ld as u32) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, ld as u32) + 2 * ld / 96) };
        (right - ls, lb.top, lw, lh)
    }

    /// Aperta o botao de miniplayer do Spotify e guarda a janela que abre.
    fn enlarge(&mut self, main: HWND) -> Option<bool> {
        unsafe {
            for b in self.buttons(main)? {
                if !b.CachedName().is_ok_and(|n| self.names.is_match(&String::from_utf16_lossy(&n).to_lowercase())) { continue }
                let Ok(press) = b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) else { continue };
                let (front, above) = (GetForegroundWindow(), GetWindow(main, GW_HWNDPREV).unwrap_or_default());
                let before = windows(); // menus e avisos ja abertos nao sao o miniplayer
                press.Invoke().ok()?;
                for _ in 0..120 {
                    if self.over(25) { break }
                    let Some(h) = windows().into_iter().find(|w| !before.contains(w) && small(*w) && self.mini_page(*w).is_some()) else { continue };
                    self.was = rect(h).filter(|r| !guarded(*r)).unwrap_or_default(); // guardado: o Spotify lembrou o lugar
                    self.mini = h;
                    self.park();
                    // o miniplayer nasce com o foco; ele volta para onde a pessoa estava
                    if !front.is_invalid() && front != h {
                        for _ in 0..4 {
                            if self.over(25) { break }
                            if GetForegroundWindow() == h { focus(front); break }
                        }
                    }
                    // o botao tambem traz o Spotify para a frente das outras janelas
                    if front != main && !above.is_invalid() && GetWindowLongW(above, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 == 0 { let _ = SetWindowPos(main, Some(above), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE); }
                    return Some(true);
                }
                return Some(false);
            }
        }
        None
    }

    /// Miniplayer ja aberto: so mexe se foi este fundo que o guardou, agora ou antes de reiniciar.
    fn adopt(&mut self, h: HWND) {
        let Some(r) = rect(h) else { return };
        if self.mini != h && guarded(r) && self.mini_page(h).is_some() { (self.mini, self.was) = (h, RECT::default()) }
        if self.mini == h && windows().contains(&h) && small(h) { self.park() }
    }

    fn park(&mut self) {
        if self.mini.is_invalid() || !windows().contains(&self.mini) || !small(self.mini) { return }
        let p = self.place();
        if self.last_parked_h != Some(p.3)
            && crate::settings::try_set_many(&[("parked_mini_h", Some(&p.3.to_string()))])
        {
            self.last_parked_h = Some(p.3);
        }
        // indo para um monitor de outra escala, o Spotify refaz o proprio tamanho: confere e repete. SENDCHANGING: sem isso ele limita o tamanho
        for _ in 0..3 {
            match rect(self.mini) { Some(r) if (r.left, r.top, r.right - r.left, r.bottom - r.top) != p => unsafe { let _ = SetWindowPos(self.mini, Some(HWND_BOTTOM), p.0, p.1, p.2, p.3, SWP_NOACTIVATE | SWP_NOSENDCHANGING); }, _ => return }
        }
    }

    /// Devolve o miniplayer ao tamanho de antes e o fecha; o video volta para a janela do Spotify.
    fn give_back(&mut self) {
        let h = self.mini;
        if h.is_invalid() {
            if self.last_parked_h.is_some() && crate::settings::try_set_many(&[("parked_mini_h", None)]) {
                self.last_parked_h = None;
            }
            return;
        }
        let still_alive = unsafe { IsWindow(Some(h)).as_bool() };
        let restored = if !still_alive {
            true
        } else if self.mini_page(h).is_some() {
            put_back(h, self.was)
        } else {
            false
        };
        if restored {
            self.mini = HWND::default();
            if self.last_parked_h.is_some() && crate::settings::try_set_many(&[("parked_mini_h", None)]) {
                self.last_parked_h = None;
            }
        }
    }
}

fn video_like(r: RECT) -> bool { let (w, h) = ((r.right - r.left) as f64, (r.bottom - r.top) as f64); w >= 200.0 && h > 0.0 && w / h > 1.6 && w / h < 1.95 }

/// Only nudge focus when `to` is valid so idle/screensaver timers aren't disturbed needlessly.
fn focus(to: HWND) {
    if to.is_invalid() { return }
    unsafe { mouse_event(MOUSEEVENTF_MOVE, 0, 0, 0, 0); let _ = SetForegroundWindow(to); }
}

fn put_back(h: HWND, was: RECT) -> bool {
    unsafe {
        if h.is_invalid() || !IsWindow(Some(h)).as_bool() || !windows().contains(&h) || !small(h) { return false }
        let (w, z) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let r = if was.right > was.left { was } else { RECT { left: w - 360, top: z - 400, right: w - 40, bottom: z - 90 } };
        let moved = SetWindowPos(h, Some(HWND_BOTTOM), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_ASYNCWINDOWPOS).is_ok();
        let closed = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
        moved || closed
    }
}

/// Miniplayer que ficou guardado na beira da tela.
fn parked() -> HWND { windows().into_iter().find(|h| small(*h) && rect(*h).is_some_and(guarded)).unwrap_or_default() }

/// Exact monitor height (or persisted parked height before a monitor unplug) marks a parked miniplayer.
fn guarded(r: RECT) -> bool {
    let saved_h = crate::settings::text("parked_mini_h").and_then(|v| v.parse::<i32>().ok());
    unsafe {
        let mon = bounds(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST));
        let mh = mon.bottom - mon.top;
        let rh = r.bottom - r.top;
        mon != r && ((mh > 0 && rh == mh) || saved_h.is_some_and(|sh| sh > 0 && rh == sh))
    }
}

/// Com o fundo desligado: devolve o miniplayer que uma execucao encerrada a forca deixou guardado.
pub fn rescue() {
    let h = parked();
    if h.is_invalid() { return }
    // Verify the rescued window really hosts Spotify MiniPlayer before sending WM_CLOSE.
    let verified = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        (|| -> Result<bool> {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let conds: Vec<Option<IUIAutomationCondition>> = PAGES.iter()
                .map(|n| ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(*n)).map(Some))
                .collect::<Result<_>>()?;
            let page = ui.CreateOrConditionFromNativeArray(&conds)?;
            Ok(ui.ElementFromHandle(h)?.FindFirst(TreeScope_Descendants, &page).is_ok())
        })().unwrap_or(false)
    };
    if verified && put_back(h, RECT::default()) {
        crate::settings::set("parked_mini_h", None);
    }
}

fn windows() -> Vec<HWND> {
    struct Look { pids: Vec<u32>, all: Vec<HWND> }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let look = &mut *(l.0 as *mut Look);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if look.pids.contains(&pid) && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() {
                let mut name = [0; 64];
                let n = GetClassNameW(h, &mut name) as usize;
                if String::from_utf16_lossy(&name[..n]) == "Chrome_WidgetWin_1" { look.all.push(h) }
            }
        }
        true.into()
    }
    // nos testes, so a janela de mentira que o teste abriu: o Spotify da pessoa fica em paz
    let pids = if media::testing() { std::env::var("VIEWBAR_TESTE").ok().and_then(|v| v.parse().ok()).filter(|p| *p > 1).into_iter().collect() } else { volume::pids("Spotify") };
    let mut look = Look { pids, all: vec![] };
    if !look.pids.is_empty() { unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut look as *mut _ as isize)); } }
    look.all
}

#[cfg(test)]
mod tests {
    #[test]
    fn button_names() {
        let r = regex_lite::Regex::new(super::BUTTON).unwrap();
        for s in ["Abrir minireprodutor", "Open Miniplayer", "Miniplayer öffnen", "ミニプレイヤーを開く", "Открыть Мини-плеер", "미니플레이어 열기"] { assert!(r.is_match(&s.to_lowercase()), "{s}") }
        for s in ["Reproduzir", "Tela cheia", "Minimizar", "Play"] { assert!(!r.is_match(&s.to_lowercase()), "{s}") }
    }
}

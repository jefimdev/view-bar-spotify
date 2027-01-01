//! Volume so do player atual: a mesma barra dele no Mixer de volume do Windows.
use windows::{Win32::{Foundation::CloseHandle, Media::Audio::*, System::{Com::*, Diagnostics::ToolHelp::*}}, core::*};

pub fn pids(name: &str) -> Vec<u32> {
    let mut all = vec![];
    unsafe {
        let mut my_sess = 0u32;
        let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(windows::Win32::System::Threading::GetCurrentProcessId(), &mut my_sess);
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut p).is_ok();
        while ok {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&p.szExeFile[..n]).to_lowercase().strip_suffix(".exe") == Some(&name.to_lowercase()) {
                let mut sess = 0u32;
                if my_sess == 0 || (windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(p.th32ProcessID, &mut sess).is_ok() && sess == my_sess) {
                    all.push(p.th32ProcessID);
                }
            }
            ok = Process32NextW(snap, &mut p).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    all
}

/// Adjust volume per matching audio session independently (preferring active sessions so
/// inactive/other-device sessions at different levels are never overwritten blindly).
/// Synchronized across widget and backdrop processes via a named mutex.
pub fn change(app: &str, step: f32) -> Option<f32> {
    use windows::Win32::System::Threading::*;
    let pids = pids(app);
    if pids.is_empty() { return None }
    let result;
    unsafe {
        let Ok(mtx) = CreateMutexW(None, false, w!("ViewBarSpotify.rust.volume")) else { return None };
        if !matches!(WaitForSingleObject(mtx, 1000), windows::Win32::Foundation::WAIT_OBJECT_0 | windows::Win32::Foundation::WAIT_ABANDONED) {
            let _ = CloseHandle(mtx);
            return None;
        }
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let res = (|| -> Option<f32> {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
            let mut active: Vec<ISimpleAudioVolume> = vec![];
            let mut fallback: Vec<ISimpleAudioVolume> = vec![];
            for d in 0..list.GetCount().ok()? {
                let Ok(sessions) = list.Item(d).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|m| m.GetSessionEnumerator()) else { continue };
                for i in 0..sessions.GetCount().unwrap_or(0) {
                    let Ok(s) = sessions.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                    if !s.GetProcessId().is_ok_and(|p| pids.contains(&p)) { continue }
                    let Ok(v) = s.cast::<ISimpleAudioVolume>() else { continue };
                    if s.GetState().ok() == Some(AudioSessionStateActive) {
                        active.push(v);
                    } else {
                        fallback.push(v);
                    }
                }
            }
            let targets = if !active.is_empty() { active } else { fallback };
            let mut out = None;
            for v in targets {
                let Ok(now) = v.GetMasterVolume() else { continue };
                if !now.is_finite() { continue }
                let to = ((now + step) * 100.0).round().clamp(0.0, 100.0) / 100.0;
                if v.SetMasterVolume(to, std::ptr::null()).is_ok() {
                    out.get_or_insert(to);
                }
            }
            out
        })();
        result = res;
        let _ = ReleaseMutex(mtx);
        let _ = CloseHandle(mtx);
    }
    result
}

/// Real-time audio spectrum & beat detector using Windows WASAPI loopback (read-only peak/FFT,
/// never records or writes audio to disk), with automatic fallback to `IAudioMeterInformation`.
pub const BANDS: usize = 34;

pub struct Pulse {
    shared: std::sync::Arc<Shared>,
    slow: f64,
    level: f64,
    bands: [f32; BANDS],
    gain: f32,
}

impl Default for Pulse {
    fn default() -> Self {
        Self {
            shared: std::sync::Arc::new(Shared::default()),
            slow: 0.0,
            level: 0.0,
            bands: [0.0; BANDS],
            gain: 0.25,
        }
    }
}

struct Shared {
    now: std::sync::atomic::AtomicU32,
    raw_bands: [std::sync::atomic::AtomicU32; BANDS],
    on: std::sync::atomic::AtomicBool,
    alive: std::sync::atomic::AtomicBool,
    fft_ok: std::sync::atomic::AtomicBool,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            now: std::sync::atomic::AtomicU32::new(0),
            raw_bands: std::array::from_fn(|_| std::sync::atomic::AtomicU32::new(0)),
            on: std::sync::atomic::AtomicBool::new(false),
            alive: std::sync::atomic::AtomicBool::new(false),
            fft_ok: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl Pulse {
    pub fn run(&self, on: bool) {
        use std::sync::atomic::Ordering::{Acquire, Release};
        self.shared.on.store(on, Release);
        if !on || self.shared.alive.swap(true, Acquire) { return }
        let s = self.shared.clone();
        std::thread::spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            loop {
                match run_loopback(&s) {
                    LoopbackEnd::DeviceChanged => {
                        if s.on.load(Acquire) { continue }
                    }
                    LoopbackEnd::Stopped => {}
                    LoopbackEnd::Failed => {
                        s.fft_ok.store(false, Release);
                        let mut all = vec![];
                        let mut last_proc = String::new();
                        for i in 0.. {
                            if !s.on.load(Acquire) { break }
                            // Periodically retry WASAPI loopback FFT so switching headphones restores full spectrum.
                            if i > 0 && i % 200 == 0 { break }
                            let cur_proc = crate::media::snap().process().unwrap_or_default();
                            if i % 90 == 0 || cur_proc != last_proc {
                                last_proc = cur_proc.clone();
                                all = if cur_proc.is_empty() { vec![] } else { meters(&cur_proc).unwrap_or_default() };
                            }
                            let top = all.iter().filter_map(|m| unsafe { m.GetPeakValue().ok() }).filter(|v| v.is_finite()).fold(0f32, f32::max);
                            s.now.store(top.to_bits(), Release);
                            std::thread::sleep(std::time::Duration::from_millis(25));
                        }
                    }
                }
                s.now.store(0, Release);
                for b in &s.raw_bands { b.store(0, Release); }
                s.fft_ok.store(false, Release);
                s.alive.store(false, Release);
                // Guard against pause->play arriving while the loopback thread was exiting.
                if s.on.load(Acquire) && !s.alive.swap(true, Acquire) {
                    continue;
                }
                break;
            }
        });
    }

    /// Update beat (`0..=1`) and smoothed 34-band spectrum. Fast attack, smooth release.
    pub fn step(&mut self, dt: f64) -> f64 {
        use std::sync::atomic::Ordering::Relaxed;
        let dt_f = dt.clamp(0.001, 0.1) as f32;
        let raw_v = f32::from_bits(self.shared.now.load(Relaxed)) as f64;
        let v = if raw_v.is_finite() && raw_v >= 0.0 { raw_v } else { 0.0 };
        self.slow += (v - self.slow) * (1.0 - (-dt * 0.9).exp());
        let to = if self.slow < 0.004 { 0.0 } else { ((v / self.slow - 0.75) * 1.15).clamp(0.0, 1.0) };
        self.level += (to - self.level) * (1.0 - (-dt * if to > self.level { 18.0 } else { 5.0 }).exp());
        if !self.level.is_finite() || self.level < 0.002 { self.level = 0.0 }

        if self.shared.fft_ok.load(Relaxed) {
            let mut max_raw = 0.0f32;
            let mut raw = [0.0f32; BANDS];
            for i in 0..BANDS {
                let x = f32::from_bits(self.shared.raw_bands[i].load(Relaxed));
                let x = if x.is_finite() && x >= 0.0 { x } else { 0.0 };
                raw[i] = x;
                if x > max_raw { max_raw = x }
            }
            // Sweet-spot dynamic ceiling: lively normal playback (~0.4..1.0) with real headroom up to 2.6 on drops.
            let target_gain = max_raw.max(0.05);
            if target_gain > self.gain {
                self.gain += (target_gain - self.gain) * (1.0 - (-dt_f * 2.8).exp());
            } else {
                self.gain += (target_gain - self.gain) * (1.0 - (-dt_f * 0.45).exp());
            }
            if !self.gain.is_finite() || self.gain < 0.05 { self.gain = 0.05 }
            let inv = 1.0 / self.gain;
            for (i, slot) in self.bands.iter_mut().enumerate() {
                let norm = (raw[i] * inv * 1.45).max(0.0);
                let target = norm.powf(0.78).clamp(0.0, 2.6);
                let rate = if target > *slot { 38.0 } else { 8.5 };
                *slot += (target - *slot) * (1.0 - (-dt_f * rate).exp());
                if !slot.is_finite() || *slot < 0.003 { *slot = 0.0 }
            }
        } else {
            // Peak-meter fallback: subtle center-weighted motion driven by real peak level.
            let amp = (v * 1.8).clamp(0.0, 1.0) as f32;
            for i in 0..BANDS {
                let d = ((i as f32 - 16.5).abs() / 16.5).clamp(0.0, 1.0);
                let target = amp * (1.0 - 0.62 * d);
                let rate = if target > self.bands[i] { 18.0 } else { 6.0 };
                self.bands[i] += (target - self.bands[i]) * (1.0 - (-dt_f * rate).exp());
                if !self.bands[i].is_finite() { self.bands[i] = 0.0 }
            }
        }
        self.level
    }

    pub fn bands(&self) -> &[f32; BANDS] { &self.bands }

    pub fn bands_11(&self) -> [f32; 11] {
        let mut out = [0.0f32; 11];
        for (i, slot) in out.iter_mut().enumerate() {
            let a = i * BANDS / 11;
            let b = ((i + 1) * BANDS / 11).max(a + 1).min(BANDS);
            let sum: f32 = self.bands[a..b].iter().sum();
            *slot = (sum / (b - a) as f32).clamp(0.0, 2.4);
        }
        out
    }
}

/// Pure-Rust in-place radix-2 Cooley-Tukey FFT on a power-of-two window.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (w_re, w_im) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (ur, ui) = (re[i + k], im[i + k]);
                let (vr, vi) = (
                    re[i + k + len / 2] * cr - im[i + k + len / 2] * ci,
                    re[i + k + len / 2] * ci + im[i + k + len / 2] * cr,
                );
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + len / 2] = ur - vr;
                im[i + k + len / 2] = ui - vi;
                let next_cr = cr * w_re - ci * w_im;
                ci = cr * w_im + ci * w_re;
                cr = next_cr;
            }
        }
        len <<= 1;
    }
}

/// Map a 2048-sample real audio window (~23.4 Hz bin resolution at 48 kHz) to 34 spectrum bars
/// arranged with bass in the center fanning outward toward mids and highs.
const FFT_N: usize = 2048;
const FFT_MASK: usize = FFT_N - 1;

fn spectrum_from_window(samples: &[f32; FFT_N], sample_rate: f32) -> ([f32; BANDS], f32) {
    let mut re = [0.0f32; FFT_N];
    let mut im = [0.0f32; FFT_N];
    for i in 0..FFT_N {
        let hann = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (FFT_N - 1) as f32).cos());
        re[i] = samples[i] * hann;
    }
    fft(&mut re, &mut im);
    let mut mag = [0.0f32; FFT_N / 2];
    for (k, m) in mag.iter_mut().enumerate().skip(1) {
        *m = (re[k] * re[k] + im[k] * im[k]).sqrt() / (FFT_N as f32 * 0.5);
    }
    let bin_hz = (sample_rate / FFT_N as f32).max(1.0);
    let sample_at = |hz: f32| -> f32 {
        let pos = (hz / bin_hz).clamp(1.0, (FFT_N / 2 - 2) as f32);
        let lo = pos.floor() as usize;
        let frac = pos - lo as f32;
        mag[lo] * (1.0 - frac) + mag[lo + 1] * frac
    };
    let f_min = 45.0f32;
    let f_max = (sample_rate * 0.45).clamp(4000.0, 14000.0);
    let ratio = (f_max / f_min).powf(1.0 / BANDS as f32);
    let mut raw = [0.0f32; BANDS];
    for (b, slot) in raw.iter_mut().enumerate() {
        let lo_hz = f_min * ratio.powi(b as i32);
        let hi_hz = lo_hz * ratio;
        let center_hz = (lo_hz * hi_hz).sqrt();
        let mut peak = sample_at(center_hz);
        let k0 = (lo_hz / bin_hz).ceil().clamp(1.0, (FFT_N / 2 - 1) as f32) as usize;
        let k1 = (hi_hz / bin_hz).floor().clamp(0.0, (FFT_N / 2 - 1) as f32) as usize;
        if k1 >= k0 {
            for &m in &mag[k0..=k1] {
                if m > peak { peak = m }
            }
        }
        // Balanced perceptual tilt so mids & highs dance cleanly alongside kicks without flattening.
        let frac = b as f32 / BANDS as f32;
        let tilt = 1.0 + frac * 2.8 + frac * frac * 1.5;
        *slot = peak * tilt;
    }
    // Bass energy (first 5 log bands ~ 45–170 Hz) drives the beat pulse directly.
    let bass = raw[..5].iter().sum::<f32>() / 5.0;
    // Arrange bands with bass near the center fanning outward toward treble on both edges.
    let mut out = [0.0f32; BANDS];
    for (b, &val) in raw.iter().enumerate() {
        let slot = if b % 2 == 0 {
            16usize.saturating_sub(b / 2)
        } else {
            (17 + b / 2).min(BANDS - 1)
        };
        out[slot] = val;
    }
    (out, bass)
}

const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

fn sample_format_is_float(fmt_ptr: *const WAVEFORMATEX) -> bool {
    unsafe {
        let fmt = *fmt_ptr;
        if fmt.wFormatTag == 3 { return true }
        if fmt.wFormatTag == 0xFFFE && fmt.cbSize >= 22 {
            let ext = &*(fmt_ptr as *const WAVEFORMATEXTENSIBLE);
            let sub = std::ptr::addr_of!(ext.SubFormat).read_unaligned();
            return sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
        }
        false
    }
}

fn sample_format_is_pcm(fmt_ptr: *const WAVEFORMATEX) -> bool {
    unsafe {
        let fmt = *fmt_ptr;
        if fmt.wFormatTag == 1 { return true }
        if fmt.wFormatTag == 0xFFFE && fmt.cbSize >= 22 {
            let ext = &*(fmt_ptr as *const WAVEFORMATEXTENSIBLE);
            let sub = std::ptr::addr_of!(ext.SubFormat).read_unaligned();
            return sub == KSDATAFORMAT_SUBTYPE_PCM;
        }
        false
    }
}

enum LoopbackEnd { Stopped, DeviceChanged, Failed }

fn run_loopback(shared: &Shared) -> LoopbackEnd {
    use std::sync::atomic::Ordering::Relaxed;
    unsafe {
        let Ok(enumerator): Result<IMMDeviceEnumerator> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return LoopbackEnd::Failed };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else { return LoopbackEnd::Failed };
        let initial_dev_id = device.GetId().ok().and_then(|p| { let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s });
        let Ok(client) = device.Activate::<IAudioClient>(CLSCTX_ALL, None) else { return LoopbackEnd::Failed };
        let Ok(fmt_ptr) = client.GetMixFormat() else { return LoopbackEnd::Failed };
        if fmt_ptr.is_null() { return LoopbackEnd::Failed }
        let fmt = *fmt_ptr;
        let sr = fmt.nSamplesPerSec.max(8000) as f32;
        let ch = fmt.nChannels.max(1) as usize;
        let bits = fmt.wBitsPerSample;
        let is_float = sample_format_is_float(fmt_ptr);
        let is_pcm = sample_format_is_pcm(fmt_ptr);
        let init_res = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            1_000_000,
            0,
            fmt_ptr,
            None,
        );
        CoTaskMemFree(Some(fmt_ptr as *const _));
        if init_res.is_err() || (!is_float && !is_pcm) { return LoopbackEnd::Failed }
        let Ok(capture) = client.GetService::<IAudioCaptureClient>() else { return LoopbackEnd::Failed };
        if client.Start().is_err() { return LoopbackEnd::Failed }

        shared.fft_ok.store(true, Relaxed);
        let mut ring = [0.0f32; FFT_N];
        let mut write = 0usize;
        let mut ordered = [0.0f32; FFT_N];
        let mut quiet_ticks = 0u32;
        let mut loop_ticks = 0u32;
        let mut end = LoopbackEnd::Stopped;
        while shared.on.load(Relaxed) {
            loop_ticks = loop_ticks.wrapping_add(1);
            // Re-check default output endpoint roughly every 2 s so switching headphones reconnects immediately.
            if loop_ticks.is_multiple_of(125) && let Some(ref orig_id) = initial_dev_id {
                let cur_id = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()
                    .and_then(|d| d.GetId().ok())
                    .and_then(|p| { let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s });
                if cur_id.as_ref() != Some(orig_id) {
                    end = LoopbackEnd::DeviceChanged;
                    break;
                }
            }
            let Ok(mut pkt) = capture.GetNextPacketSize() else {
                end = LoopbackEnd::Failed;
                break;
            };
            let mut got_nonzero = false;
            while pkt > 0 {
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                if capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() {
                    end = LoopbackEnd::Failed;
                    break;
                }
                let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null();
                if !silent { got_nonzero = true; }
                for f in 0..frames as usize {
                    let mono = if silent {
                        0.0
                    } else if is_float && bits == 32 {
                        let ptr = data as *const f32;
                        let mut sum = 0.0f32;
                        for c in 0..ch {
                            let s = *ptr.add(f * ch + c);
                            if s.is_finite() { sum += s; }
                        }
                        sum / ch as f32
                    } else if is_pcm && bits == 32 {
                        let ptr = data as *const i32;
                        let mut sum = 0.0f32;
                        for c in 0..ch { sum += *ptr.add(f * ch + c) as f32 / 2_147_483_648.0; }
                        sum / ch as f32
                    } else if is_pcm && bits == 24 {
                        let ptr = data as *const u8;
                        let mut sum = 0.0f32;
                        for c in 0..ch {
                            let idx = (f * ch + c) * 3;
                            let b0 = *ptr.add(idx) as i32;
                            let b1 = *ptr.add(idx + 1) as i32;
                            let b2 = *ptr.add(idx + 2) as i8 as i32;
                            sum += (b0 | (b1 << 8) | (b2 << 16)) as f32 / 8_388_608.0;
                        }
                        sum / ch as f32
                    } else if is_pcm && bits == 16 {
                        let ptr = data as *const i16;
                        let mut sum = 0.0f32;
                        for c in 0..ch { sum += *ptr.add(f * ch + c) as f32 / 32768.0; }
                        sum / ch as f32
                    } else {
                        0.0
                    };
                    ring[write] = if mono.is_finite() { mono } else { 0.0 };
                    write = (write + 1) & FFT_MASK;
                }
                let _ = capture.ReleaseBuffer(frames);
                match capture.GetNextPacketSize() {
                    Ok(n) => pkt = n,
                    Err(_) => { end = LoopbackEnd::Failed; break; }
                }
            }
            if !matches!(end, LoopbackEnd::Stopped) { break }
            if got_nonzero {
                quiet_ticks = 0;
                for (i, slot) in ordered.iter_mut().enumerate() { *slot = ring[(write + i) & FFT_MASK]; }
                let (spec, bass) = spectrum_from_window(&ordered, sr);
                shared.now.store(if bass.is_finite() { bass } else { 0.0 }.to_bits(), Relaxed);
                for i in 0..BANDS {
                    let s = if spec[i].is_finite() { spec[i] } else { 0.0 };
                    shared.raw_bands[i].store(s.to_bits(), Relaxed);
                }
            } else {
                quiet_ticks = quiet_ticks.saturating_add(1);
                if quiet_ticks > 2 {
                    ring = [0.0; FFT_N];
                    write = 0;
                    shared.now.store(0, Relaxed);
                    for b in &shared.raw_bands { b.store(0, Relaxed); }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        let _ = client.Stop();
        end
    }
}

#[test]
fn pulse_step_ignores_nan_and_inf() {
    use std::sync::atomic::Ordering::Relaxed;
    let mut p = Pulse::default();
    p.shared.fft_ok.store(true, Relaxed);
    p.shared.now.store(f32::NAN.to_bits(), Relaxed);
    p.shared.raw_bands[0].store(f32::INFINITY.to_bits(), Relaxed);
    p.shared.raw_bands[1].store(f32::NAN.to_bits(), Relaxed);
    let beat = p.step(0.016);
    assert!(beat.is_finite() && beat >= 0.0);
    assert!(p.gain.is_finite() && p.gain >= 0.05);
    assert!(p.bands().iter().all(|b| b.is_finite() && *b >= 0.0));
}

#[test]
fn bands_11_includes_last_spectrum_band() {
    let mut p = Pulse::default();
    p.bands[BANDS - 1] = 1.0;
    assert!((p.bands_11()[10] - 0.25).abs() < 1e-6);
}

#[test]
fn spectrum_reacts_to_sine_tone() {
    let sr = 48000.0f32;
    let mut low = [0.0f32; FFT_N];
    let mut high = [0.0f32; FFT_N];
    let mut mid_bass = [0.0f32; FFT_N];
    for i in 0..FFT_N {
        let t = i as f32 / sr;
        low[i] = (2.0 * std::f32::consts::PI * 95.0 * t).sin();
        mid_bass[i] = (2.0 * std::f32::consts::PI * 190.0 * t).sin();
        high[i] = (2.0 * std::f32::consts::PI * 4500.0 * t).sin();
    }
    let (low_spec, low_bass) = spectrum_from_window(&low, sr);
    let (mid_spec, _) = spectrum_from_window(&mid_bass, sr);
    let (high_spec, high_bass) = spectrum_from_window(&high, sr);
    assert!(low_bass > high_bass * 3.0, "sub-bass tone (95 Hz) should strongly energize low end");
    let low_center: f32 = low_spec[13..21].iter().sum();
    let high_edges: f32 = high_spec[..5].iter().sum::<f32>() + high_spec[BANDS - 5..].iter().sum::<f32>();
    assert!(low_center > 0.1 && high_edges > 0.1);
    let peak_idx = |spec: &[f32; BANDS]| spec.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
    assert_ne!(peak_idx(&low_spec), peak_idx(&mid_spec), "95 Hz and 190 Hz must peak in distinct bands");
    let bass_vals = [low_spec[16], low_spec[17], low_spec[15], low_spec[18], low_spec[14]];
    let spread = bass_vals.iter().copied().fold(0.0f32, f32::max) - bass_vals.iter().copied().fold(f32::INFINITY, f32::min);
    assert!(spread > 0.05, "bass bands should distinguish 95 Hz instead of returning identical values: {bass_vals:?}");
}

fn meters(app: &str) -> Option<Vec<Endpoints::IAudioMeterInformation>> {
    let pids = pids(app);
    let mut all = vec![];
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
        for d in 0..list.GetCount().ok()? {
            let Ok(sessions) = list.Item(d).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|m| m.GetSessionEnumerator()) else { continue };
            for i in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(s) = sessions.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                if s.GetProcessId().is_ok_and(|p| pids.contains(&p)) && let Ok(m) = s.cast() { all.push(m) }
            }
        }
    }
    Some(all)
}

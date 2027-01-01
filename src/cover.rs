//! Capa: abre, reduz e acha a cor mais viva.
use crate::theme::Rgb;
use windows::{Win32::{Graphics::Imaging::*, System::Com::*}, core::*};

/// Imagem BGRA.
pub struct Pic { pub w: usize, pub h: usize, pub px: Vec<u8> }

impl Pic {
    /// Reduz ja na leitura: uma capa enorme nunca fica inteira na memoria.
    pub fn decode(bytes: &[u8], height: u32) -> Result<Pic> {
        Self::decode_raw(bytes, height).map(Pic::trim_bars)
    }

    /// Decode without black-bar cropping (for avatars and icons).
    pub fn decode_raw(bytes: &[u8], height: u32) -> Result<Pic> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let s = wic.CreateStream()?;
            s.InitializeFromMemory(bytes)?;
            let frame = wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 { return Err(Error::empty()) }
            let mut to = h.min(height).max(1);
            let mut tw = ((w as u64 * to as u64 / h as u64) as u32).max(1);
            let max_w = height.saturating_mul(4).max(1);
            if tw > max_w {
                tw = max_w;
                to = ((h as u64 * tw as u64 / w as u64) as u32).max(1);
            }
            let nbytes = (tw as usize).checked_mul(to as usize).and_then(|p| p.checked_mul(4)).filter(|&n| n <= 64 << 20).ok_or_else(Error::empty)?;
            let small = wic.CreateBitmapScaler()?;
            small.Initialize(&frame, tw, to, WICBitmapInterpolationModeFant)?;
            let c = wic.CreateFormatConverter()?;
            c.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let mut px = vec![0; nbytes];
            c.CopyPixels(std::ptr::null(), tw * 4, &mut px)?;
            Ok(Pic { w: tw as usize, h: to as usize, px })
        }
    }

    /// Crop symmetric solid near-black pillarbox/letterbox bars baked into video thumbnails
    /// while leaving normal dark or full-bleed square album covers untouched.
    pub fn trim_bars(self) -> Pic {
        if self.w < 40 || self.h < 40 || self.px.len() < self.w * self.h * 4 { return self }
        let is_black = |x: usize, y: usize| {
            let i = (y * self.w + x) * 4;
            self.px[i].max(self.px[i + 1]).max(self.px[i + 2]) <= 22
        };
        let luma = |x: usize, y: usize| {
            let i = (y * self.w + x) * 4;
            (self.px[i] as f64 * 0.114) + (self.px[i + 1] as f64 * 0.587) + (self.px[i + 2] as f64 * 0.299)
        };
        let col_black = |x: usize| (0..self.h).filter(|&y| is_black(x, y)).count() * 100 >= self.h * 96;
        let row_black = |y: usize| (0..self.w).filter(|&x| is_black(x, y)).count() * 100 >= self.w * 96;
        let col_mean = |x: usize| (0..self.h).map(|y| luma(x, y)).sum::<f64>() / self.h as f64;
        let row_mean = |y: usize| (0..self.w).map(|x| luma(x, y)).sum::<f64>() / self.w as f64;

        let max_x = self.w * 26 / 100;
        let min_x = (self.w * 3 / 100).max(2);
        let mut left = 0;
        while left < max_x && col_black(left) { left += 1 }
        let mut right = 0;
        while right < max_x && col_black(self.w - 1 - right) { right += 1 }
        let (x0, x1) = if left >= min_x && right >= min_x
            && (left as isize - right as isize).unsigned_abs() <= (self.w / 12).max(4)
            && self.w - left - right >= self.w * 48 / 100
            && col_mean(left.min(self.w - 1)) >= 28.0
            && col_mean((self.w - 1 - right).min(self.w - 1)) >= 28.0
        {
            (left, self.w - right)
        } else {
            (0, self.w)
        };

        let max_y = self.h * 26 / 100;
        let min_y = (self.h * 3 / 100).max(2);
        let mut top = 0;
        while top < max_y && row_black(top) { top += 1 }
        let mut bot = 0;
        while bot < max_y && row_black(self.h - 1 - bot) { bot += 1 }
        let (y0, y1) = if top >= min_y && bot >= min_y
            && (top as isize - bot as isize).unsigned_abs() <= (self.h / 12).max(4)
            && self.h - top - bot >= self.h * 48 / 100
            && row_mean(top.min(self.h - 1)) >= 28.0
            && row_mean((self.h - 1 - bot).min(self.h - 1)) >= 28.0
        {
            (top, self.h - bot)
        } else {
            (0, self.h)
        };

        if x0 == 0 && x1 == self.w && y0 == 0 && y1 == self.h { return self }
        let (nw, nh) = (x1 - x0, y1 - y0);
        let aspect = nw as f64 / nh.max(1) as f64;
        if !(0.5..=2.0).contains(&aspect) { return self }
        let mut px = Vec::with_capacity(nw * nh * 4);
        for y in y0..y1 {
            let start = (y * self.w + x0) * 4;
            px.extend_from_slice(&self.px[start..start + nw * 4]);
        }
        Pic { w: nw, h: nh, px }
    }

    /// Read image dimensions from file header without decoding pixels.
    pub fn orig_size(path: &str) -> Option<(u32, u32)> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let frame = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            (w > 0 && h > 0).then_some((w, h))
        }
    }

    /// Abre um arquivo de imagem, reduzido quando e bem mais largo que o pedido.
    pub fn file(path: &str, width: u32) -> Option<Pic> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let frame = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 { return None }
            let to = (width as f64 * 1.1).max(1.0) as u32;
            let (mut tw, mut th) = if w > to { (to, ((h as u64 * to as u64 / w as u64) as u32).max(1)) } else { (w, h) };
            let max_h = to.saturating_mul(2).max(1);
            if th > max_h {
                th = max_h;
                tw = ((w as u64 * th as u64 / h as u64) as u32).max(1);
            }
            let nbytes = (tw as usize).checked_mul(th as usize).and_then(|p| p.checked_mul(4)).filter(|&n| n <= 128 << 20)?;
            let small = wic.CreateBitmapScaler().ok()?;
            small.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
            let c = wic.CreateFormatConverter().ok()?;
            c.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            let mut px = vec![0; nbytes];
            c.CopyPixels(std::ptr::null(), tw * 4, &mut px).ok()?;
            Some(Pic { w: tw as usize, h: th as usize, px })
        }
    }

    /// Reduz para uma largura, pela media dos pixels.
    pub fn wide(&self, to: usize) -> Pic {
        if self.w == 0 || self.h == 0 || self.px.len() < self.w * self.h * 4 {
            return Pic { w: 1, h: 1, px: vec![0; 4] };
        }
        let w = to.clamp(1, self.w);
        let h = (self.h * w / self.w).max(1);
        let mut px = vec![255; w * h * 4];
        for y in 0..h { for x in 0..w {
            let (x0, x1, y0, y1) = (x * self.w / w, (x + 1) * self.w / w, y * self.h / h, (y + 1) * self.h / h);
            for c in 0..4 {
                let mut sum = 0usize;
                for v in y0..y1 { for u in x0..x1 { sum += self.px[(v * self.w + u) * 4 + c] as usize } }
                px[(y * w + x) * 4 + c] = (sum / ((x1 - x0) * (y1 - y0))) as u8;
            }
        } }
        Pic { w, h, px }
    }

    /// Desfoca bastante. Soma que desliza: entra um pixel e sai outro, em vez de somar os 15 de novo.
    pub fn blur(self) -> Pic {
        if self.w == 0 || self.h == 0 || self.px.len() < self.w * self.h * 4 {
            return self;
        }
        let (w, h, r) = (self.w, self.h, 7isize);
        let (mut a, mut b) = (self.px.clone(), self.px);
        for pass in 0..6 {
            let (n, step, lines, next) = if pass % 2 == 0 { (w, 4, h, w * 4) } else { (h, w * 4, w, 4) };
            for l in 0..lines { for c in 0..4 {
                let at = |i: isize| a[l * next + c + i.clamp(0, n as isize - 1) as usize * step] as i32;
                let mut sum: i32 = (-r..=r).map(at).sum();
                for i in 0..n as isize {
                    b[l * next + c + i as usize * step] = (sum / (2 * r as i32 + 1)) as u8;
                    sum += at(i + r + 1) - at(i - r);
                }
            } }
            std::mem::swap(&mut a, &mut b);
        }
        Pic { w, h, px: a }
    }

    /// Reduz pela media dos pixels, cortando o centro quando nao e quadrada: sem isso, desenhos finos ficam serrilhados.
    pub fn small(&self, size: usize) -> Pic {
        if self.w == 0 || self.h == 0 || self.px.len() < self.w.saturating_mul(self.h).saturating_mul(4) {
            return Pic { w: 1, h: 1, px: vec![0; 4] };
        }
        let side = self.w.min(self.h);
        let size = size.clamp(1, side);
        let (left, top) = ((self.w - side) / 2, (self.h - side) / 2);
        let mut px = vec![0u8; size * size * 4];
        for y in 0..size { for x in 0..size {
            let (x0, x1, y0, y1) = (x * side / size, (x + 1) * side / size, y * side / size, (y + 1) * side / size);
            let area = (x1 - x0) * (y1 - y0);
            for c in 0..4 {
                let mut sum = 0usize;
                for v in y0..y1 { for u in x0..x1 { sum += self.px[((top + v) * self.w + left + u) * 4 + c] as usize } }
                px[(y * size + x) * 4 + c] = (sum / area) as u8;
            }
        } }
        Pic { w: size, h: size, px }
    }

    fn hue_bins(s: &Pic) -> ([[f64; 4]; 24], usize) {
        let mut bins = [[0f64; 4]; 24];
        let mut opaque_count = 0usize;
        for &[b, g, r, a] in s.px.as_chunks::<4>().0 {
            if a < 16 { continue }
            opaque_count += 1;
            let af = a as f64 / 255.0;
            // Un-premultiply PBGRA before hue/saturation binning.
            let (bf, gf, rf) = ((b as f64 / af).min(255.0), (g as f64 / af).min(255.0), (r as f64 / af).min(255.0));
            let (max, min) = (rf.max(gf).max(bf), rf.min(gf).min(bf));
            let d = max - min;
            if max < 40.0 || d / max < 0.25 { continue }
            let hue = if max == rf { ((gf - bf) / d + 6.0) % 6.0 } else if max == gf { (bf - rf) / d + 2.0 } else { (rf - gf) / d + 4.0 };
            let k = (hue * 4.0) as usize % 24;
            let weight = (d / max) * (max / 255.0) * af;
            for (i, v) in [1.0, rf, gf, bf].into_iter().enumerate() { bins[k][i] += v * weight }
        }
        (bins, opaque_count)
    }

    /// Most vivid dominant color from the cover; falls back to the average tone for gray, black, or white covers (None only if empty/transparent).
    pub fn vivid(&self) -> Option<Rgb> {
        if self.w == 0 || self.h == 0 || self.px.len() < self.w.saturating_mul(self.h).saturating_mul(4) { return None }
        let s = self.small(40);
        let (bins, opaque) = Self::hue_bins(&s);
        if opaque == 0 { return None }
        let b = bins.iter().fold(bins[0], |a, b| if b[0] > a[0] { *b } else { a });
        if b[0] < opaque as f64 * 0.02 {
            let (mut sr, mut sg, mut sb) = (0usize, 0usize, 0usize);
            for &[bl, g, r, a] in s.px.as_chunks::<4>().0 {
                if a < 16 { continue }
                let af = a as f64 / 255.0;
                sr += (r as f64 / af).min(255.0) as usize;
                sg += (g as f64 / af).min(255.0) as usize;
                sb += (bl as f64 / af).min(255.0) as usize;
            }
            return Some(Rgb((sr / opaque) as u8, (sg / opaque) as u8, (sb / opaque) as u8));
        }
        (b[0] > 0.0).then(|| Rgb((b[1] / b[0]).round() as u8, (b[2] / b[0]).round() as u8, (b[3] / b[0]).round() as u8))
    }

    /// Primary dominant color plus an optional distinct secondary accent from the cover.
    pub fn palette(&self) -> Option<(Rgb, Option<Rgb>)> {
        if self.w == 0 || self.h == 0 || self.px.len() < self.w.saturating_mul(self.h).saturating_mul(4) { return None }
        let s = self.small(40);
        let (bins, opaque) = Self::hue_bins(&s);
        if opaque == 0 { return None }
        let best_i = bins.iter().enumerate().max_by(|a, b| a.1[0].total_cmp(&b.1[0]))?.0;
        let primary_bin = bins[best_i];
        if primary_bin[0] < opaque as f64 * 0.02 || primary_bin[0] <= 0.0 {
            return self.vivid().map(|v| (v, None));
        }
        let primary = Rgb((primary_bin[1] / primary_bin[0]).round() as u8, (primary_bin[2] / primary_bin[0]).round() as u8, (primary_bin[3] / primary_bin[0]).round() as u8);
        let secondary = bins.iter().enumerate()
            .filter(|(i, _)| {
                let d = (*i as isize - best_i as isize).unsigned_abs();
                d.min(24 - d) >= 3
            })
            .max_by(|a, b| a.1[0].total_cmp(&b.1[0]))
            .filter(|(_, b)| b[0] >= primary_bin[0] * 0.18 && b[0] > 0.0)
            .map(|(_, b)| Rgb((b[1] / b[0]).round() as u8, (b[2] / b[0]).round() as u8, (b[3] / b[0]).round() as u8));
        Some((primary, secondary))
    }
}

fn light(c: Rgb) -> f64 { (0.299 * c.0 as f64 + 0.587 * c.1 as f64 + 0.114 * c.2 as f64) / 255.0 }

/// Adjusts a color's lightness so it remains clearly readable against `bg`.
pub fn readable(mut c: Rgb, bg: Rgb) -> Rgb {
    let dark = light(bg) < 0.5;
    let bg_l = light(bg);
    for _ in 0..12 {
        let l = light(c);
        if (l - bg_l).abs() >= 0.25 && if dark { l >= 0.45 } else { l <= 0.45 } { break }
        let step = |v: u8| if dark { (v as f64 + (255.0 - v as f64) * 0.14) as u8 } else { (v as f64 * 0.86) as u8 };
        c = Rgb(step(c.0), step(c.1), step(c.2));
    }
    c
}

/// Extract the most vivid dominant color from sparse RGB samples (e.g. live desktop wallpaper pixels),
/// falling back to the average tone when the wallpaper is mostly monochrome/gray.
pub fn vivid_samples(samples: &[(u8, u8, u8)]) -> Option<Rgb> {
    if samples.is_empty() { return None }
    let mut bins = [[0f64; 4]; 24];
    for &(r, g, b) in samples {
        let (rf, gf, bf) = (r as f64, g as f64, b as f64);
        let (max, min) = (rf.max(gf).max(bf), rf.min(gf).min(bf));
        let d = max - min;
        if max < 40.0 || d / max < 0.25 { continue }
        let hue = if max == rf { ((gf - bf) / d + 6.0) % 6.0 } else if max == gf { (bf - rf) / d + 2.0 } else { (rf - gf) / d + 4.0 };
        let k = (hue * 4.0) as usize % 24;
        let weight = d / max * max / 255.0;
        for (i, v) in [1.0, rf, gf, bf].into_iter().enumerate() { bins[k][i] += v * weight }
    }
    let best = bins.iter().fold(bins[0], |a, b| if b[0] > a[0] { *b } else { a });
    if best[0] < samples.len() as f64 * 0.04 {
        let n = samples.len();
        let (sr, sg, sb) = samples.iter().fold((0usize, 0usize, 0usize), |acc, &(r, g, b)| (acc.0 + r as usize, acc.1 + g as usize, acc.2 + b as usize));
        return Some(Rgb((sr / n) as u8, (sg / n) as u8, (sb / n) as u8));
    }
    Some(Rgb((best[1] / best[0]).round() as u8, (best[2] / best[0]).round() as u8, (best[3] / best[0]).round() as u8))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trim_bars_removes_pillarbox_only() {
        // 100x100 with 12px black pillarbox bars on left & right over a bright center.
        let (w, h) = (100usize, 100usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 12..88 {
                let i = (y * w + x) * 4;
                px[i] = 180; px[i + 1] = 180; px[i + 2] = 180; px[i + 3] = 255;
            }
        }
        let cropped = Pic { w, h, px }.trim_bars();
        assert_eq!((cropped.w, cropped.h), (76, 100));
        // Solid dark cover must stay untouched.
        let dark = Pic { w, h, px: [10, 10, 10, 255].repeat(w * h) }.trim_bars();
        assert_eq!((dark.w, dark.h), (100, 100));
    }
    #[test]
    fn vivid_samples_picks_accent_or_average() {
        let mixed = vec![(20, 20, 20), (20, 20, 20), (230, 50, 40), (220, 45, 35)];
        let c = vivid_samples(&mixed).unwrap();
        assert!(c.0 > 180 && c.1 < 90, "expected warm red accent, got {c:?}");
        let gray = vec![(90, 90, 90); 10];
        assert_eq!(vivid_samples(&gray), Some(Rgb(90, 90, 90)));
        assert_eq!(vivid_samples(&[]), None);
    }
    fn flat(b: u8, g: u8, r: u8) -> Pic { Pic { w: 80, h: 60, px: [b, g, r, 255].repeat(80 * 60) } }
    #[test]
    fn colors() {
        assert_eq!(flat(20, 40, 200).vivid(), Some(Rgb(200, 40, 20)));
        assert_eq!(flat(120, 120, 120).vivid(), Some(Rgb(120, 120, 120)));
        assert!(light(readable(Rgb(30, 0, 60), Rgb(0, 0, 0))) >= 0.45);
        let s = flat(1, 2, 3).small(24);
        assert_eq!((s.w, s.h, &s.px[..4]), (24, 24, &[1u8, 2, 3, 255][..]));
        // Two-tone image extracts both primary and distinct secondary color.
        let mut two = vec![0u8; 80 * 60 * 4];
        for (idx, p) in two.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (b, g, r) = if idx < 80 * 40 { (20, 200, 30) } else { (220, 40, 30) };
            p.copy_from_slice(&[b, g, r, 255]);
        }
        let pal = Pic { w: 80, h: 60, px: two }.palette().expect("two-tone palette");
        assert!(pal.1.is_some(), "expected distinct secondary color");
        // Transparent premultiplied pixels must stay transparent after downscaling.
        let trans = Pic { w: 2, h: 2, px: vec![0; 16] };
        assert_eq!(trans.small(1).px, [0, 0, 0, 0]);
    }
}

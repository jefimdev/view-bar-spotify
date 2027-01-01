//! Tudo o que a janela Personalizar muda no fundo 3D. As chaves sao as mesmas da versao em C#. Porcentagens: 100 e o normal.
use crate::{settings::{self, text}, theme::Rgb};

/// Opcoes de uma lista: o nome no settings.ini e a posicao na lista valem para todas.
macro_rules! list {
    ($name:ident, $normal:ident, $key:literal, $($v:ident = $s:literal),*) => {
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub enum $name { $($v),* }
        impl $name {
            pub fn load() -> $name { match text($key).unwrap_or_default().to_lowercase().as_str() { $($s => $name::$v,)* _ => $name::$normal } }
            #[allow(dead_code)] // nem toda lista e gravada por aqui
            pub fn save(self) { settings::set($key, Some(match self { $($name::$v => $s),* })) }
        }
    };
}
list!(Motion, Calm, "fundo", Off = "desligado", Calm = "calmo", Strong = "forte", Still = "parado");
list!(Scenery, Original, "fundo_tipo", Land = "paisagem", Image = "imagem", Cover = "capa", Original = "original");
list!(TitleFx, Every, "fundo_efeito", Off = "desligado", Neon = "neon", Flame = "chama", Chrome = "cromado", Every = "rodizio");
list!(Fit, Fill, "fundo_ajuste", Fill = "preencher", Whole = "ajustar", Real = "real");
list!(Corner, LowRight, "relogio", LowRight = "inferiordireito", LowLeft = "inferioresquerdo", TopRight = "superiordireito", TopLeft = "superioresquerdo", Hidden = "oculto");

pub fn flag(key: &str) -> bool { text(key).as_deref() != Some("nao") }
pub fn num(key: &str, normal: i32, min: i32, max: i32) -> i32 { text(key).and_then(|v| v.parse::<i32>().ok()).map_or(normal, |v| v.clamp(min, max)) }
pub fn hex(s: &str) -> Option<Rgb> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 { return None }
    u32::from_str_radix(s, 16).ok().map(|v| Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

#[derive(Clone, PartialEq)]
pub struct Design {
    pub scenery: Scenery, pub file: String, pub fit: Fit, pub dim: i32, pub blur: i32,
    pub fx: TitleFx, pub name_size: i32, pub name_x: i32, pub name_y: i32, pub ring: bool, pub ring_text: String, pub ring_speed: i32, pub orbs: bool, pub beat: i32,
    pub panel: bool, pub panel_size: i32, pub panel_solid: i32, pub clock: Corner, pub clock_size: i32,
    pub clip: bool, pub clip_dim: i32, pub clip_tint: i32, pub clip_smoke: i32, pub color: Option<Rgb>, pub place: Option<(i32, i32)>,
}

/// Keys cleared by "Restore defaults". Wallpaper file and backdrop mode are kept.
pub const KEYS: [&str; 36] = [
    "estilo", "fundo_tipo", "fundo_ajuste", "fundo_escurecer", "fundo_desfoque",
    "fundo_efeito", "nome_tamanho", "nome_x", "nome_y", "anel", "anel_texto",
    "anel_velocidade", "esferas", "ritmo", "drop_wave", "painel", "painel_tamanho",
    "painel_solidez", "relogio", "relogio_tamanho", "clipe", "clipe_escurecer",
    "clipe_cor", "clipe_fumaca", "fundo_cor", "fundo_lugar", "music_tunnel",
    "tunnel_center", "hide_icons_tunnel", "video_source", "lyrics", "lyrics_dim_fast",
    "lyrics_offset_ms", "card_lyrics_lines", "art_motion", "other_player_extras",
];

impl Design {
    pub fn load() -> Design {
        Design {
            scenery: Scenery::load(), file: text("fundo_imagem").unwrap_or_default(), fit: Fit::load(), dim: num("fundo_escurecer", 0, 0, 90), blur: num("fundo_desfoque", 0, 0, 100),
            fx: TitleFx::load(), name_size: num("nome_tamanho", 100, 50, 130), name_x: num("nome_x", 0, -50, 50), name_y: num("nome_y", 0, -50, 50),
            ring: flag("anel"), ring_text: text("anel_texto").unwrap_or_default(), ring_speed: num("anel_velocidade", 100, 0, 300), orbs: flag("esferas"), beat: num("ritmo", 100, 0, 150),
            panel: flag("painel"), panel_size: num("painel_tamanho", 85, 60, 170), panel_solid: num("painel_solidez", 70, 15, 100),
            clock: Corner::load(), clock_size: num("relogio_tamanho", 100, 50, 200),
            clip: flag("clipe"), clip_dim: num("clipe_escurecer", 36, 0, 90), clip_tint: num("clipe_cor", 12, 0, 100), clip_smoke: num("clipe_fumaca", 28, 0, 100),
            color: text("fundo_cor").and_then(|s| hex(&s)),
            place: text("fundo_lugar").and_then(|s| { let (x, y) = s.split_once(',')?; Some((x.trim().parse().ok()?, y.trim().parse().ok()?)) }),
        }
    }
}

/// Pure visual-style keys touched by theme presets. Never includes wallpaper,
/// lyrics, tunnel, motion artwork, or network/privacy preferences.
pub(crate) const STYLE_KEYS: [&str; 12] = [
    "estilo", "cor", "fundo_cor", "fundo_efeito", "anel", "esferas",
    "painel_tamanho", "painel_solidez", "relogio",
    "clipe_escurecer", "clipe_cor", "clipe_fumaca",
];

/// Apply a cohesive look preset while clearing stale style overrides and leaving
/// wallpaper, lyrics, tunnel, and network/privacy preferences untouched.
pub fn apply_preset(name: &str) {
    let mut vals: Vec<(&str, Option<&str>)> = STYLE_KEYS.iter().map(|k| (*k, None)).collect();
    match name {
        "default" => settings::set_many(&vals),
        "minimal" => {
            vals.extend([
                ("estilo", Some("padrao")), ("fundo_efeito", Some("desligado")),
                ("anel", Some("nao")), ("esferas", Some("nao")), ("painel_tamanho", Some("90")),
                ("painel_solidez", Some("88")), ("relogio", Some("oculto")),
            ]);
            settings::set_many(&vals);
        }
        "glass" => {
            vals.extend([
                ("estilo", Some("glass")), ("fundo_efeito", Some("neon")),
                ("anel", Some("sim")), ("esferas", Some("sim")),
                ("painel_solidez", Some("72")), ("relogio", Some("inferiordireito")),
            ]);
            settings::set_many(&vals);
        }
        "cinema" => {
            vals.extend([
                ("estilo", Some("glass")), ("fundo_efeito", Some("desligado")),
                ("clipe_escurecer", Some("42")), ("clipe_fumaca", Some("52")),
                ("painel_tamanho", Some("88")), ("painel_solidez", Some("68")), ("relogio", Some("oculto")),
            ]);
            settings::set_many(&vals);
        }
        "cover_match" => {
            vals.extend([
                ("cor", Some("capa")), ("fundo_cor", None), ("fundo_efeito", Some("rodizio")),
                ("anel", Some("sim")), ("esferas", Some("sim")),
                ("clipe_cor", Some("40")), ("painel_solidez", Some("88")),
            ]);
            settings::set_many(&vals);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_list_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for k in KEYS { assert!(seen.insert(k), "duplicate key {k}"); }
    }

    #[test]
    fn keys_include_resettable_v21_toggles() {
        for k in ["fundo_tipo", "music_tunnel", "hide_icons_tunnel", "drop_wave", "fundo_efeito"] {
            assert!(KEYS.contains(&k), "missing {k} in KEYS");
        }
    }

    #[test]
    fn hex_parses_valid_colors_only() {
        assert_eq!(hex("#ff8800"), Some(Rgb(255, 136, 0)));
        assert_eq!(hex("00aaff"), Some(Rgb(0, 170, 255)));
        assert_eq!(hex("#fff"), None);
        assert_eq!(hex("zzzzzz"), None);
    }
}

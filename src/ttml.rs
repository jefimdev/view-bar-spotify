//! Rust TTML reader supporting syllable timing, multi-voice duets, and
//! backing vocals. Windows XML handles namespace declarations, entity decoding
//! and mixed content in document order.
use windows::{
    Data::Xml::Dom::{IXmlNode, XmlDocument, XmlLoadSettings},
    core::*,
};

fn ticks(s: &str) -> Option<i64> {
    let v = s.trim();
    let seconds = if let Some(ms) = v.strip_suffix("ms") {
        ms.parse::<f64>().ok()? / 1000.0
    } else if let Some(hours) = v.strip_suffix('h') {
        hours.parse::<f64>().ok()? * 3600.0
    } else if let Some(minutes) = v.strip_suffix('m') {
        minutes.parse::<f64>().ok()? * 60.0
    } else {
        let mut parts = v.strip_suffix('s').unwrap_or(v).rsplit(':');
        let sec = parts.next()?.parse::<f64>().ok()?;
        let min = parts.next().map(str::parse::<u32>).transpose().ok()?;
        let hour = parts.next().map(str::parse::<u32>).transpose().ok()?;
        if !sec.is_finite()
            || sec < 0.0
            || parts.next().is_some()
            || min.is_some() && sec >= 60.0
            || hour.is_some() && min? >= 60
        {
            return None;
        }
        sec + min.unwrap_or(0) as f64 * 60.0 + hour.unwrap_or(0) as f64 * 3600.0
    };
    (0.0..=86400.0)
        .contains(&seconds)
        .then(|| (seconds * 1e7).round() as i64)
}

fn attr(node: &IXmlNode, key: &str) -> String {
    node.Attributes()
        .and_then(|m| m.GetNamedItem(&HSTRING::from(key)))
        .and_then(|v| v.InnerText())
        .map(|v| v.to_string_lossy())
        .unwrap_or_default()
}

fn metadata(node: &IXmlNode, key: &str) -> String {
    let ns = HSTRING::from("http://www.w3.org/ns/ttml#metadata");
    windows::Foundation::PropertyValue::CreateString(&ns)
        .and_then(|namespace| {
            node.Attributes()?
                .GetNamedItemNS(&namespace, &HSTRING::from(key))
        })
        .and_then(|value| value.InnerText())
        .map(|value| value.to_string_lossy())
        .unwrap_or_default()
}

fn role(node: &IXmlNode) -> String {
    metadata(node, "role")
}

// A paragraph inherits its vocal agent from enclosing div/body elements.
fn inherited_agent(node: &IXmlNode) -> String {
    let mut current = Some(node.clone());
    while let Some(n) = current {
        let agent = metadata(&n, "agent");
        if !agent.is_empty() {
            return agent;
        }
        if n.NodeName()
            .ok()
            .is_some_and(|name| name.to_string_lossy().rsplit(':').next() == Some("body"))
        {
            break;
        }
        current = n.ParentNode().ok();
    }
    String::new()
}

#[derive(Default)]
struct Voice {
    words: Vec<(i64, i64, String)>,
    plain: String,
    space: bool,
}

impl Voice {
    fn push(&mut self, value: &str, time: Option<(i64, i64)>) {
        let clean = value.split_whitespace().collect::<Vec<_>>().join(" ");
        let gap = self.space || value.starts_with(char::is_whitespace);
        self.space = value.ends_with(char::is_whitespace);
        if clean.is_empty() {
            self.space |= gap;
            return;
        }
        if gap && !self.plain.is_empty() {
            self.plain.push(' ');
            if let Some(w) = self.words.last_mut() {
                w.2.push(' ')
            }
        }
        self.plain.push_str(&clean);
        if let Some((a, b)) = time {
            if let Some(last) = self.words.last_mut()
                && (last.0, last.1) == (a, b)
            {
                last.2.push_str(&clean)
            } else {
                self.words.push((a, b, clean))
            }
        }
    }

    fn row(self, begin: Option<i64>, end: Option<i64>) -> Option<(i64, String)> {
        if self.plain.is_empty() {
            return None;
        }
        let first = begin.or_else(|| self.words.first().map(|w| w.0))?;
        let full: String = self.words.iter().map(|w| w.2.as_str()).collect();
        if self.words.is_empty()
            || full != self.plain
            || self.words.windows(2).any(|p| p[0].1 > p[1].0)
        {
            return Some((first, self.plain));
        }
        let mark = |t: i64| {
            format!(
                "<{:02}:{:02}.{:07}>",
                t / 600000000,
                t / 10000000 % 60,
                t % 10000000
            )
        };
        let mut line = String::new();
        let mut last = None;
        for (start, stop, s) in self.words {
            if start < first || stop <= start || end.is_some_and(|t| stop > t) {
                return Some((first, self.plain));
            }
            if let Some(t) = last && t < start {
                line.push_str(&mark(t));
            }
            let clamped_start = last.map_or(start, |t| start.max(t));
            if clamped_start >= stop {
                line.push_str(&s);
                continue;
            }
            line.push_str(&mark(clamped_start));
            line.push_str(&s);
            last = Some(stop);
        }
        line.push_str(&mark(last?));
        Some((first, line))
    }
}

fn visit(
    node: &IXmlNode,
    voices: &mut Vec<Voice>,
    voice: usize,
    stamp: (Option<i64>, Option<i64>),
    timed_text: bool,
) -> Result<()> {
    let nodes = node.ChildNodes()?;
    for i in 0..nodes.Length()? {
        let n = nodes.Item(i)?;
        let name = n.NodeName()?.to_string_lossy();
        match name.rsplit(':').next().unwrap_or("") {
            "#text" | "#cdata-section" => voices[voice].push(
                &n.InnerText()?.to_string_lossy(),
                if timed_text { stamp.0.zip(stamp.1) } else { None },
            ),
            "span" => {
                let role = role(&n);
                if role
                    .split_whitespace()
                    .any(|r| matches!(r, "x-translation" | "x-roman" | "x-romanization"))
                {
                    continue;
                }
                let background = role.split_whitespace().any(|r| r == "x-bg");
                // A background vocal has its own time window and can extend
                // beyond the paragraph's lead vocal.
                let parent = if background && voice == 0 {
                    (None, None)
                } else {
                    stamp
                };
                let start = ticks(&attr(&n, "begin")).or(parent.0);
                let end = ticks(&attr(&n, "end"))
                    .or_else(|| start?.checked_add(ticks(&attr(&n, "dur"))?))
                    .or(parent.1);
                let clamped_start = match (start, parent.0) {
                    (Some(a), Some(lo)) => Some(a.max(lo)),
                    (a, _) => a,
                };
                let clamped_end = match (end, parent.1) {
                    (Some(b), Some(hi)) => Some(b.min(hi)),
                    (b, _) => b,
                };
                if let (Some(a), Some(b)) = (clamped_start, clamped_end)
                    && b <= a
                {
                    continue;
                }
                let index = if background && voice == 0 {
                    // Each sibling x-bg span renders as its own backing vocal row.
                    if voices.len() >= 16 {
                        continue;
                    }
                    voices.push(Voice::default());
                    voices.len() - 1
                } else {
                    voice
                };
                visit(&n, voices, index, (clamped_start, clamped_end), true)?;
            }
            "br" => voices[voice].space = true,
            _ => {}
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct Vocals {
    pub rows: Vec<(i64, String)>,
    pub backing: Vec<bool>,
    pub opposite: Vec<bool>,
}

impl From<Vec<(i64, String)>> for Vocals {
    fn from(rows: Vec<(i64, String)>) -> Self {
        Self {
            rows,
            backing: vec![],
            opposite: vec![],
        }
    }
}

/// Keeps the process-wide Windows MTA alive across short-lived worker threads so
/// WinRT activation factories cached by `windows-core` (e.g. `XmlLoadSettings`,
/// `XmlDocument`, `HttpClient`) are never freed and reused as dangling pointers.
pub(crate) fn keep_mta_alive() {
    static MTA: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    let _ = MTA.get_or_init(|| unsafe {
        match windows::Win32::System::Com::CoIncrementMTAUsage() {
            Ok(cookie) => cookie.0 as isize,
            Err(_) => 0,
        }
    });
}

pub fn voices(body: &str) -> Result<Vocals> {
    if body.len() > 2_000_000 {
        return Ok(Vocals::default());
    }
    keep_mta_alive();
    let opts = XmlLoadSettings::new()?;
    opts.SetProhibitDtd(true)?;
    opts.SetResolveExternals(false)?;
    opts.SetMaxElementDepth(48)?;
    opts.SetElementContentWhiteSpace(true)?;
    let doc = XmlDocument::new()?;
    doc.LoadXmlWithSettings(&HSTRING::from(body), &opts)?;
    let nodes = doc.SelectNodes(h!("//*[local-name()='body']//*[local-name()='p']"))?;
    let agents = doc.SelectNodes(h!("//*[local-name()='head']//*[local-name()='agent']"))?;
    let mut agent_ids = Vec::new();
    for i in 0..agents.Length()?.min(256) {
        let node = agents.Item(i)?;
        let id = attr(&node, "xml:id");
        if !id.is_empty() && !agent_ids.contains(&id) {
            agent_ids.push(id);
        }
    }
    let primary_agent = if agent_ids.iter().any(|id| id == "v1") {
        Some("v1".to_string())
    } else {
        agent_ids.iter().find(|id| *id != "v2" && *id != "v2000" && *id != "v1000").cloned()
    };
    let mut opposite_agents = Vec::new();
    for id in agent_ids {
        if id == "v2" || id == "v2000" {
            opposite_agents.push(id);
        } else if id != "v1" && id != "v1000" && primary_agent.as_deref() != Some(id.as_str()) {
            opposite_agents.push(id);
        }
    }
    let mut rows = vec![];
    for i in 0..nodes.Length()?.min(4000) {
        let n = nodes.Item(i)?;
        if role(&n)
            .split_whitespace()
            .any(|r| matches!(r, "x-translation" | "x-roman" | "x-romanization"))
        {
            continue;
        }
        let begin = ticks(&attr(&n, "begin"));
        let end = ticks(&attr(&n, "end")).or_else(|| begin?.checked_add(ticks(&attr(&n, "dur"))?));
        if begin.zip(end).is_some_and(|(a, b)| b <= a) {
            continue;
        }
        let background = role(&n).split_whitespace().any(|r| r == "x-bg");
        let mut voices = vec![Voice::default()];
        if background {
            voices.push(Voice::default());
        }
        let opposite = opposite_agents.contains(&inherited_agent(&n));
        visit(
            &n,
            &mut voices,
            usize::from(background),
            (begin, end),
            false,
        )?;
        let earliest_back = voices
            .iter()
            .skip(1)
            .flat_map(|voice| voice.words.iter().map(|w| w.0))
            .min();
        let latest_back = voices
            .iter()
            .skip(1)
            .flat_map(|voice| voice.words.iter().map(|w| w.1))
            .max();
        let group_begin = match (begin, earliest_back) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let group_end = end.map(|value| latest_back.map_or(value, |last| value.max(last)));
        let mut voices = voices.into_iter();
        let main = voices
            .next()
            .expect("main voice")
            .row(group_begin, group_end);
        let group_begin = main.as_ref().map(|line| line.0).or(group_begin);
        if let Some(line) = main {
            rows.push((line, false, opposite));
        }
        for back in voices {
            if let Some(line) = back.row(group_begin, group_end) {
                rows.push((line, true, opposite));
            }
        }
    }
    rows.sort_by_key(|r| (r.0.0, r.1));
    let mut vocals = Vocals::default();
    for (row, backing, opposite) in rows {
        vocals.rows.push(row);
        vocals.backing.push(backing);
        vocals.opposite.push(opposite);
    }
    Ok(vocals)
}

#[test]
fn sync_units() {
    assert_eq!(ticks("1:02:03.125"), Some(37231250000));
    assert_eq!(ticks("900ms"), Some(9000000));
    assert_eq!(ticks("1.5m"), Some(900000000));
    assert_eq!(ticks("0.5h"), Some(18000000000));
    assert_eq!(ticks("1ss"), None);
    assert_eq!(ticks("1:65"), None);
    assert_eq!(ticks("NaN"), None);
    assert_eq!(ticks("1:-0.5"), None);
    assert_eq!(ticks("1:inf"), None);
}

#[test]
fn mixed_voices() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let data = voices(
        r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s" end="4s"><span begin="1s" end="2s">A</span> <span begin="2s" end="3s">B</span><span ttm:role="x-bg"><span begin="2.5s" end="3.5s">C</span></span></p><p begin="4s" end="6s">D &amp; E</p></div></body></tt>"#,
    )?;
    assert_eq!(data.backing, [false, true, false]);
    let rows = data.rows;
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0].1,
        "<00:01.0000000>A <00:02.0000000>B<00:03.0000000>"
    );
    assert_eq!(
        rows[1],
        (10000000, "<00:02.5000000>C<00:03.5000000>".into())
    );
    assert_eq!(rows[2].1, "D & E");
    assert!(voices("<!DOCTYPE tt><tt/>").is_err());
    Ok(())
}

#[test]
fn duration_attributes() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let data = voices(
        r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s" dur="3s"><span begin="1s" dur="1s">Hi </span><span begin="2s" dur="1s">there</span></p></div></body></tt>"#,
    )?;
    assert_eq!(
        data.rows[0].1,
        "<00:01.0000000>Hi <00:02.0000000>there<00:03.0000000>"
    );
    Ok(())
}

#[test]
fn child_inherits_end() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s" end="4s"><span begin="1s" end="4s"><span begin="2s">Hi</span></span></p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.rows[0].1, "<00:02.0000000>Hi<00:04.0000000>");
    Ok(())
}

#[test]
fn child_duration_inherits_start() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s" end="4s"><span begin="1s" end="4s"><span dur="2s">Hi</span></span></p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.rows[0].1, "<00:01.0000000>Hi<00:03.0000000>");
    Ok(())
}

#[test]
fn span_inherits_paragraph_end() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s" end="4s"><span begin="2s">Hi</span></p><p begin="5s" end="8s">plain</p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.rows[0].1, "<00:02.0000000>Hi<00:04.0000000>");
    assert_eq!(v.rows[1].1, "plain");
    Ok(())
}

#[test]
fn span_is_limited_by_parent() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s" end="4s"><span begin="0.5s" end="6s">Hi</span></p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.rows[0].1, "<00:01.0000000>Hi<00:04.0000000>");
    Ok(())
}

#[test]
fn span_outside_parent_is_not_visible() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s" end="4s"><span begin="2s" end="3s">Hi</span><span begin="5s" end="6s">gone</span></p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.rows[0].1, "<00:02.0000000>Hi<00:03.0000000>");
    Ok(())
}

#[test]
fn rejects_empty_or_inverted_paragraphs() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="4s" end="2s">bad</p><p begin="3s" dur="0s">bad</p><p begin="5s" end="6s">ok</p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.rows, vec![(50000000, "ok".into())]);
    Ok(())
}

#[test]
fn metadata_prefix_is_not_fixed() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:meta="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s" end="4s"><span begin="1s" end="2s">Hi</span><span meta:role="x-bg x-extra"><span begin="2s" end="3s">Echo</span></span></p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.backing, [false, true]);
    assert!(v.rows[1].1.contains("Echo"));
    Ok(())
}

#[test]
fn translation_paragraph_is_not_a_second_singer() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:m="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s">Hi</p><p begin="1s" m:role="x-translation">Bonjour</p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.rows, vec![(10000000, "Hi".into())]);
    Ok(())
}

#[test]
fn backing_paragraph_is_marked() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:m="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s">Hi</p><p begin="1s" m:role="x-bg">Echo</p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.backing, [false, true]);
    assert_eq!(v.rows[1].1, "Echo");
    Ok(())
}

#[test]
fn singer_alignment_and_inheritance() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:m="http://www.w3.org/ns/ttml#metadata"><head><metadata><m:agent xml:id="v1"/><m:agent xml:id="v2"/><m:agent xml:id="v2000"/></metadata></head><body m:agent="v1"><div m:agent="v2"><p begin="1s">Other</p><p begin="2s" m:agent="v1">Lead</p></div><div m:agent="v2000"><p begin="3s">Third</p></div><div m:agent="unknown"><p begin="4s">Unknown</p></div></body></tt>"#;
    let v = voices(xml)?;
    assert_eq!(v.opposite, [true, false, true, false]);
    Ok(())
}

#[test]
fn separate_background_vocals_keep_timing() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:m="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s" end="4s"><span begin="1s" end="2s">Lead </span><span begin="2s" end="3s">voice</span><span m:role="x-bg"><span begin="1s" end="2s">Echo </span><span begin="2s" end="3s">one</span></span><span m:role="x-bg"><span begin="1.5s" end="2.5s">Echo </span><span begin="2.5s" end="3.5s">two</span></span></p></div></body></tt>"#;
    let vocals = voices(xml)?;
    assert_eq!(vocals.backing, [false, true, true]);
    assert_eq!(
        vocals.rows[0].1,
        "<00:01.0000000>Lead <00:02.0000000>voice<00:03.0000000>"
    );
    assert_eq!(
        vocals.rows[1].1,
        "<00:01.0000000>Echo <00:02.0000000>one<00:03.0000000>"
    );
    assert_eq!(
        vocals.rows[2].1,
        "<00:01.5000000>Echo <00:02.5000000>two<00:03.5000000>"
    );
    Ok(())
}

#[test]
fn child_duration_inherits_paragraph_begin_without_end() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1s"><span dur="1s">X</span></p></div></body></tt>"#;
    let data = voices(xml)?;
    assert_eq!(data.rows[0].1, "<00:01.0000000>X<00:02.0000000>");
    Ok(())
}

#[test]
fn background_can_extend_beyond_lead() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:m="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="2s" end="4s"><span begin="2s" end="3s">Lead </span><span begin="3s" end="4s">line</span><span m:role="x-bg"><span begin="1s" end="2s">Early </span><span begin="4s" end="5s">late</span></span></p></div></body></tt>"#;
    let data = voices(xml)?;
    assert_eq!(data.backing, [false, true]);
    assert_eq!(data.rows[0].0, 10_000_000);
    assert_eq!(data.rows[1].0, 10_000_000);
    assert_eq!(
        data.rows[1].1,
        "<00:01.0000000>Early <00:02.0000000><00:04.0000000>late<00:05.0000000>"
    );
    Ok(())
}

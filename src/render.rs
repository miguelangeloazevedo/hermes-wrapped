//! HTML rendering: the slide deck is a pure function of the stats JSON.
//!
//! Slides are rendered server-side from the serialised `Wrapped` document.
//! Every figure on a slide is a `<span class="n" data-k=POINTER data-f=FMT>`
//! whose text is `format(FMT, json.pointer(POINTER))`, so tests can prove that
//! each shown number equals the JSON. The share card reads only the anonymous
//! `ShareCard` subset, embedded on its own.

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

use crate::stats::Wrapped;

const SHELL: &str = include_str!("../templates/deck.html");
const CSS: &str = include_str!("../templates/deck.css");
const JS: &str = include_str!("../templates/deck.js");

/// The Runciter lockups, byte copies of the brand files, shipped in every
/// build. Embedded untouched as base64 `data:` URIs so each keeps its own
/// `<style>` and wordmark font. Shown at the bottom of every slide and drawn
/// on every share-card colourway. Not optional.
pub const LOGO_ON_DARK: &[u8] = include_bytes!("../assets/logo/lockup-horizontal-on-dark.svg");
pub const LOGO_ON_LIGHT: &[u8] = include_bytes!("../assets/logo/lockup-horizontal-on-light.svg");
/// Display and mono faces (SIL OFL 1.1, subset woff2), see assets/fonts.
pub const FONT_DISPLAY: &[u8] = include_bytes!("../assets/fonts/anton/Anton-Regular.subset.woff2");
pub const FONT_MONO: &[u8] =
    include_bytes!("../assets/fonts/spacemono/SpaceMono-Bold.subset.woff2");

/// The logo placed at the bottom of every slide. Its artwork comes from the
/// slide's `data-logo` variant through a CSS background `data:` URI.
pub const LOGO_MARK: &str = "<i class=\"logo\" role=\"img\" aria-label=\"Runciter\"></i>";

/// Standard base64 with padding.
pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        o.push(A[(n >> 18) as usize & 63] as char);
        o.push(A[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        o.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    o
}

/// Fonts and logo artwork as CSS: two `@font-face` rules and two custom
/// properties holding the untouched logo files as `data:` URIs.
pub fn assets_css() -> String {
    format!(
        "@font-face{{font-family:\"Anton\";src:url(data:font/woff2;base64,{}) format(\"woff2\");font-weight:400;font-display:block}}\
         @font-face{{font-family:\"Space Mono\";src:url(data:font/woff2;base64,{}) format(\"woff2\");font-weight:700;font-display:block}}\
         :root{{--logo-on-dark:url(\"data:image/svg+xml;base64,{}\");--logo-on-light:url(\"data:image/svg+xml;base64,{}\")}}",
        base64(FONT_DISPLAY),
        base64(FONT_MONO),
        base64(LOGO_ON_DARK),
        base64(LOGO_ON_LIGHT)
    )
}

/// Palette tokens. Every slide and share colourway is built from these.
pub mod pal {
    pub const INK: &str = "#14101F";
    pub const CREAM: &str = "#FFF3E0";
    pub const PINK: &str = "#FF4FA3";
    pub const YELLOW: &str = "#E8FF3D";
    pub const VIOLET: &str = "#5B2BFF";
    pub const TANGERINE: &str = "#FF6B1A";
    pub const MINT: &str = "#3DFFB0";
    pub const SKY: &str = "#5CC8FF";
    pub const BERRY: &str = "#D1005F";
    /// The lockups' own artwork colours (on-dark is cream, on-light is ink).
    pub const LOGO_LIGHT_ART: &str = "#ECE7DD";
    pub const LOGO_DARK_ART: &str = "#0E0F17";
}

/// One full-bleed colour scheme: background, text, highlight figure, stat
/// card and card text, and two shape colours. Text is checked for WCAG AA
/// against the background, both shape colours and its card.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Theme {
    pub name: &'static str,
    pub bg: &'static str,
    pub fg: &'static str,
    pub hl: &'static str,
    pub card: &'static str,
    pub cfg: &'static str,
    pub a1: &'static str,
    pub a2: &'static str,
}

use pal::*;
pub const T_PINK: Theme = Theme {
    name: "pink",
    bg: PINK,
    fg: INK,
    hl: INK,
    card: INK,
    cfg: PINK,
    a1: YELLOW,
    a2: MINT,
};
pub const T_YELLOW: Theme = Theme {
    name: "yellow",
    bg: YELLOW,
    fg: INK,
    hl: INK,
    card: INK,
    cfg: YELLOW,
    a1: PINK,
    a2: SKY,
};
pub const T_MINT: Theme = Theme {
    name: "mint",
    bg: MINT,
    fg: INK,
    hl: INK,
    card: INK,
    cfg: MINT,
    a1: TANGERINE,
    a2: PINK,
};
pub const T_TANGERINE: Theme = Theme {
    name: "tangerine",
    bg: TANGERINE,
    fg: INK,
    hl: INK,
    card: INK,
    cfg: TANGERINE,
    a1: CREAM,
    a2: YELLOW,
};
pub const T_CREAM: Theme = Theme {
    name: "cream",
    bg: CREAM,
    fg: INK,
    hl: INK,
    card: INK,
    cfg: CREAM,
    a1: PINK,
    a2: SKY,
};
pub const T_VIOLET: Theme = Theme {
    name: "violet",
    bg: VIOLET,
    fg: CREAM,
    hl: YELLOW,
    card: CREAM,
    cfg: VIOLET,
    a1: INK,
    a2: BERRY,
};
pub const T_INK: Theme = Theme {
    name: "ink",
    bg: INK,
    fg: CREAM,
    hl: YELLOW,
    card: CREAM,
    cfg: INK,
    a1: VIOLET,
    a2: BERRY,
};

pub const THEMES: [Theme; 7] = [
    T_PINK,
    T_YELLOW,
    T_MINT,
    T_TANGERINE,
    T_CREAM,
    T_VIOLET,
    T_INK,
];

/// The four share-card colourways, in button order.
pub const WAYS: [(&str, Theme); 4] = [
    ("Pink", T_PINK),
    ("Violet", T_VIOLET),
    ("Acid", T_YELLOW),
    ("Ink", T_INK),
];

/// Each slide's colour, by key. Neighbours never share a colour.
pub fn theme_for(key: &str) -> Theme {
    match key {
        "cover" | "profiles" => T_PINK,
        "sources" | "cost" | "biggest_day" => T_YELLOW,
        "activity" | "skills" | "platforms" => T_MINT,
        "hours" | "tools" => T_TANGERINE,
        "models" | "clock" => T_INK,
        "providers" | "projects" | "share" | "first_prompt" => T_CREAM,
        _ => T_VIOLET,
    }
}

/// WCAG relative luminance of `#RRGGBB`.
pub fn luminance(hex: &str) -> f64 {
    let h = hex.trim_start_matches('#');
    let ch = |i: usize| {
        let c = u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
}

/// WCAG contrast ratio between two `#RRGGBB` colours.
pub fn contrast(a: &str, b: &str) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Which lockup a background takes: the file whose artwork contrasts more.
pub fn logo_variant(bg: &str) -> &'static str {
    if contrast(bg, LOGO_DARK_ART) >= contrast(bg, LOGO_LIGHT_ART) {
        "on-light"
    } else {
        "on-dark"
    }
}

/// Anton advance widths in em, for sizing figures to the frame width.
fn anton_em(text: &str) -> f64 {
    text.chars()
        .map(|c| match c {
            '1' => 0.331,
            '0'..='9' => 0.494,
            ',' | '.' | ':' | ' ' => 0.236,
            '$' => 0.462,
            '%' => 1.057,
            'M' | 'W' | 'm' | 'w' => 0.746,
            'I' | 'i' | 'l' | '-' | '\'' => 0.3,
            _ => 0.5,
        })
        .sum()
}

/// Font size in cqw so the longest word of `text` fills `width` cqw.
fn fit_cqw(text: &str, width: f64, cap: f64) -> f64 {
    let longest = text.split_whitespace().map(anton_em).fold(0.0, f64::max);
    if longest <= 0.0 {
        return cap;
    }
    ((width / longest * 10.0).floor() / 10.0).min(cap)
}

/// Number and text formats used on slides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    /// Integer with thousands separators.
    Int,
    /// Integer as-is (years).
    Raw,
    /// One decimal with thousands separators.
    F1,
    /// Share 0..1 shown as a percentage with one decimal.
    Pct,
    /// Integer percent (already 0..100).
    PctInt,
    /// US dollars, two decimals.
    Usd,
    /// Compact K, M, B, T with one decimal.
    Compact,
    /// Hour of day as HH:00.
    Hour,
    /// ISO date shown as `D Mon YYYY`.
    Date,
    /// ISO date shown as `D Mon`.
    DayMonth,
    /// Plain text.
    Text,
}

impl Fmt {
    pub fn code(self) -> &'static str {
        match self {
            Fmt::Int => "int",
            Fmt::Raw => "raw",
            Fmt::F1 => "f1",
            Fmt::Pct => "pct",
            Fmt::PctInt => "pcti",
            Fmt::Usd => "usd",
            Fmt::Compact => "compact",
            Fmt::Hour => "hour",
            Fmt::Date => "date",
            Fmt::DayMonth => "daymonth",
            Fmt::Text => "text",
        }
    }
    pub fn from_code(s: &str) -> Option<Fmt> {
        Some(match s {
            "int" => Fmt::Int,
            "raw" => Fmt::Raw,
            "f1" => Fmt::F1,
            "pct" => Fmt::Pct,
            "pcti" => Fmt::PctInt,
            "usd" => Fmt::Usd,
            "compact" => Fmt::Compact,
            "hour" => Fmt::Hour,
            "date" => Fmt::Date,
            "daymonth" => Fmt::DayMonth,
            "text" => Fmt::Text,
            _ => return None,
        })
    }
}

fn group(int_part: &str) -> String {
    let (sign, digits) = match int_part.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", int_part),
    };
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{sign}{out}")
}

fn fixed(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    match s.split_once('.') {
        Some((i, f)) => format!("{}.{f}", group(i)),
        None => group(&s),
    }
}

pub fn compact(v: f64) -> String {
    let a = v.abs();
    let (d, suffix) = if a >= 1e12 {
        (1e12, "T")
    } else if a >= 1e9 {
        (1e9, "B")
    } else if a >= 1e6 {
        (1e6, "M")
    } else if a >= 1e3 {
        (1e3, "K")
    } else {
        return fixed(v, 0);
    };
    format!("{:.1}{suffix}", v / d)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Format a JSON value for display. `None` when the value is missing or of
/// the wrong type, so callers can skip it instead of printing junk.
pub fn format(fmt: Fmt, v: &Value) -> Option<String> {
    let num = || v.as_f64().filter(|f| f.is_finite());
    Some(match fmt {
        Fmt::Int => fixed(num()?, 0),
        Fmt::Raw => format!("{}", num()? as i64),
        Fmt::F1 => fixed(num()?, 1),
        Fmt::Pct => format!("{}%", fixed(num()? * 100.0, 1)),
        Fmt::PctInt => format!("{}%", fixed(num()?, 0)),
        Fmt::Usd => format!("${}", fixed(num()?, 2)),
        Fmt::Compact => compact(num()?),
        Fmt::Hour => format!("{:02}:00", num()? as u32),
        Fmt::Date | Fmt::DayMonth => {
            let s = v.as_str()?;
            let d = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
            use chrono::Datelike;
            let dm = format!("{} {}", d.day(), MONTHS[d.month0() as usize]);
            if fmt == Fmt::Date {
                format!("{dm} {}", d.year())
            } else {
                dm
            }
        }
        Fmt::Text => v.as_str()?.to_string(),
    })
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// JSON safe to embed inside a `<script>` element.
fn script_json<T: Serialize>(v: &T) -> Result<String> {
    Ok(serde_json::to_string(v)?
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026"))
}

/// The anonymous subset the share card reads. Only counts, hours, model
/// names and personality: never projects, repos, profiles, boards, paths,
/// prompts or names.
#[derive(Debug, Serialize, PartialEq)]
pub struct ShareCard {
    pub year: i64,
    pub personality: Option<String>,
    pub tagline: Option<String>,
    pub hours_with_ai: Option<f64>,
    pub sessions: u64,
    pub tokens: Option<u64>,
    pub active_days: Option<u64>,
    pub longest_streak: Option<u64>,
    pub top_model: Option<String>,
    pub peak_hour: Option<u64>,
}

pub fn share_card(j: &Value) -> ShareCard {
    let s = |p: &str| j.pointer(p).and_then(Value::as_str).map(String::from);
    let u = |p: &str| j.pointer(p).and_then(Value::as_u64);
    ShareCard {
        year: j.pointer("/meta/year").and_then(Value::as_i64).unwrap_or(0),
        personality: s("/personality/primary/name"),
        tagline: s("/personality/primary/tagline"),
        hours_with_ai: j.pointer("/hours/total").and_then(Value::as_f64),
        sessions: u("/sources/total_sessions").unwrap_or(0),
        tokens: u("/tokens/total"),
        active_days: u("/activity/active_days"),
        longest_streak: u("/activity/longest_streak/days"),
        top_model: s("/models/top/model"),
        peak_hour: j
            .pointer("/clock")
            .filter(|c| c.get("prompts").and_then(Value::as_u64).unwrap_or(0) > 0)
            .and_then(|c| c.get("peak_hour"))
            .and_then(Value::as_u64),
    }
}

/// Builds one slide's markup from the JSON document.
struct S<'a> {
    j: &'a Value,
    html: String,
}

impl<'a> S<'a> {
    fn new(j: &'a Value) -> Self {
        S {
            j,
            html: String::new(),
        }
    }
    fn get(&self, p: &str) -> Option<&'a Value> {
        self.j.pointer(p).filter(|v| !v.is_null())
    }
    /// A figure bound to a JSON pointer; empty when the value is missing.
    fn n(&self, p: &str, f: Fmt) -> String {
        match self.get(p).and_then(|v| format(f, v)) {
            Some(t) => format!(
                "<span class=\"n\" data-k=\"{}\" data-f=\"{}\">{}</span>",
                esc(p),
                f.code(),
                esc(&t)
            ),
            None => String::new(),
        }
    }
    fn has(&self, p: &str, f: Fmt) -> bool {
        self.get(p).and_then(|v| format(f, v)).is_some()
    }
    fn push(&mut self, s: &str) {
        self.html.push_str(s);
    }
    fn kicker(&mut self, label: &str) {
        self.push(&format!("<p class=\"kicker\">{}</p>", esc(label)));
    }
    fn big(&mut self, p: &str, f: Fmt, unit: &str) {
        let n = self.n(p, f);
        let u = if unit.is_empty() {
            String::new()
        } else {
            format!("<span class=\"unit\">{}</span>", esc(unit))
        };
        // The headline figure fills the frame width on one line: size it by
        // its Anton advance widths (the unit is set at 0.42 em).
        let text = self.get(p).and_then(|v| format(f, v)).unwrap_or_default();
        let em = anton_em(&text) + 0.42 * anton_em(unit) + if unit.is_empty() { 0.0 } else { 0.04 };
        let size = if em > 0.0 {
            ((84.0 / em * 10.0).floor() / 10.0).min(56.0)
        } else {
            40.0
        };
        self.push(&format!(
            "<p class=\"big\" style=\"--fs:{size}cqw\"><span class=\"ln\">{n}{u}</span></p>"
        ));
    }
    /// A figure bound to a JSON pointer inside SVG text.
    fn tn(&self, p: &str, f: Fmt) -> String {
        match self.get(p).and_then(|v| format(f, v)) {
            Some(t) => format!(
                "<tspan class=\"n\" data-k=\"{}\" data-f=\"{}\">{}</tspan>",
                esc(p),
                f.code(),
                esc(&t)
            ),
            None => String::new(),
        }
    }
    /// Text set in display type, sized so its longest word fits the frame.
    fn title(&mut self, p: &str) {
        let n = self.n(p, Fmt::Text);
        let text = self
            .get(p)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_uppercase();
        let size = fit_cqw(&text, 84.0, 22.0);
        self.push(&format!(
            "<p class=\"title\" style=\"--fs:{size}cqw\">{n}</p>"
        ));
    }
    /// Rotating ring text around a circle. `body` is SVG text content.
    fn ring(&mut self, id: &str, class: &str, body: &str) {
        self.push(&ring(id, class, body));
    }
    /// A grid of labelled figures; entries whose value is missing are dropped.
    /// Numeric figures carry `--fit`, the size at which they fill the card.
    fn stats(&mut self, items: &[(&str, &str, Fmt)]) {
        let kept: Vec<&(&str, &str, Fmt)> =
            items.iter().filter(|(_, p, f)| self.has(p, *f)).collect();
        // Three short figures share one row; text values keep two columns.
        let three = kept.len() == 3 && !kept.iter().any(|(_, _, f)| matches!(f, Fmt::Text));
        let room = if three { 20.0 } else { 33.0 };
        let cells: Vec<String> = kept
            .iter()
            .enumerate()
            .map(|(i, (label, p, f))| {
                let text = self.get(p).and_then(|v| format(*f, v)).unwrap_or_default();
                let fit = if matches!(f, Fmt::Text | Fmt::Date | Fmt::DayMonth) {
                    String::new()
                } else {
                    let em = anton_em(&text).max(0.1);
                    format!(";--fit:{:.1}cqw", (room / em * 10.0).floor() / 10.0)
                };
                format!(
                    "<div class=\"stat\" style=\"--i:{i}{fit}\"><span class=\"l\">{}</span>{}</div>",
                    esc(label),
                    self.n(p, *f)
                )
            })
            .collect();
        if !cells.is_empty() {
            let class = if three { "stats three" } else { "stats" };
            self.push(&format!("<div class=\"{class}\">{}</div>", cells.join("")));
        }
    }
    /// Ranked bars over an array: `name_key` labels, `val_key` sizes and shows.
    fn bars(&mut self, arr: &str, name_key: &str, val_key: &str, f: Fmt, max_items: usize) {
        let Some(items) = self.get(arr).and_then(Value::as_array) else {
            return;
        };
        let rows: Vec<(usize, f64)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| {
                let name = it.get(name_key)?.as_str()?;
                if name.is_empty() {
                    return None;
                }
                Some((i, it.get(val_key)?.as_f64()?))
            })
            .take(max_items)
            .collect();
        let max = rows.iter().map(|r| r.1).fold(0.0, f64::max);
        if rows.is_empty() || max <= 0.0 {
            return;
        }
        let mut h = String::from("<ol class=\"bars\">");
        for (r, (i, v)) in rows.into_iter().enumerate() {
            let w = (v / max).clamp(0.02, 1.0);
            h.push_str(&format!(
                "<li style=\"--w:{w:.3};--i:{r}\"><span class=\"bl\">{}</span><span class=\"bv\">{}</span></li>",
                self.n(&format!("{arr}/{i}/{name_key}"), Fmt::Text),
                self.n(&format!("{arr}/{i}/{val_key}"), f),
            ));
        }
        h.push_str("</ol>");
        self.push(&h);
    }
    fn label(&mut self, text: &str) {
        self.push(&format!("<p class=\"sub\">{}</p>", esc(text)));
    }
}

pub struct Slide {
    pub key: &'static str,
    pub theme: Theme,
    pub html: String,
}

fn num(j: &Value, p: &str) -> f64 {
    j.pointer(p).and_then(Value::as_f64).unwrap_or(0.0)
}

fn present(j: &Value, p: &str) -> bool {
    j.pointer(p).is_some_and(|v| !v.is_null())
}

/// A static display word split into letters that rise one by one, with a
/// slightly irregular stagger.
fn kinetic(word: &str, start: usize) -> String {
    const JITTER: [u32; 7] = [0, 14, 5, 19, 8, 16, 3];
    let mut h = String::from("<span class=\"ln\">");
    for (i, c) in word.chars().enumerate() {
        let k = start + i;
        let dl = 34 * k as u32 + JITTER[k % 7];
        h.push_str(&format!(
            "<span class=\"ch\" style=\"--dl:{dl}ms\">{}</span>",
            esc(&c.to_string())
        ));
    }
    h.push_str("</span>");
    h
}

/// Rotating ring text: `body` set on a circular path.
fn ring(id: &str, class: &str, body: &str) -> String {
    format!(
        "<svg class=\"ring {class}\" viewBox=\"0 0 200 200\" aria-hidden=\"true\"><defs><path id=\"{id}\" d=\"M100,100m-84,0a84,84 0 1,1 168,0a84,84 0 1,1 -168,0\"/></defs><text><textPath href=\"#{id}\" textLength=\"527\" lengthAdjust=\"spacing\">{body}</textPath></text></svg>"
    )
}

/// A multi-point star in a 100 x 100 box.
fn star_path(points: usize, inner: f64) -> String {
    let mut d = String::new();
    for i in 0..points * 2 {
        let r = if i % 2 == 0 { 50.0 } else { 50.0 * inner };
        let a = std::f64::consts::PI * i as f64 / points as f64 - std::f64::consts::FRAC_PI_2;
        d.push_str(&format!(
            "{}{:.2},{:.2}",
            if i == 0 { "M" } else { "L" },
            50.0 + r * a.cos(),
            50.0 + r * a.sin()
        ));
    }
    d.push('Z');
    d
}

const BLOB_A: &str =
    "M58,3C80,6 99,24 96,48C93,70 99,90 74,97C50,104 30,92 15,80C0,67 -1,44 9,27C19,10 37,0 58,3Z";
const BLOB_B: &str = "M47,1C66,3 75,17 88,26C101,36 101,58 90,74C79,90 61,101 42,97C23,93 4,83 2,62C0,41 12,30 20,18C28,6 32,0 47,1Z";

/// One decorative shape: kind, loop motion, centre x and y in percent of the
/// frame, width in cqw, colour token, parallax depth, loop seconds.
type Shape = (
    &'static str,
    &'static str,
    f64,
    f64,
    f64,
    &'static str,
    f64,
    f64,
);

fn shape(sh: &Shape, k: usize) -> String {
    let (kind, motion, x, y, w, col, d, t) = *sh;
    let svg =
        match kind {
            "circle" => "<svg aria-hidden=\"true\" viewBox=\"0 0 100 100\"><circle cx=\"50\" cy=\"50\" r=\"50\"/></svg>"
                .to_string(),
            "half" => "<svg aria-hidden=\"true\" viewBox=\"0 0 100 50\"><path d=\"M0,50A50,50 0 0 1 100,50Z\"/></svg>"
                .to_string(),
            "blob" => format!("<svg aria-hidden=\"true\" viewBox=\"0 0 100 100\"><path d=\"{BLOB_A}\"/></svg>"),
            "blob2" => format!("<svg aria-hidden=\"true\" viewBox=\"0 0 100 100\"><path d=\"{BLOB_B}\"/></svg>"),
            "spark" => format!(
                "<svg aria-hidden=\"true\" viewBox=\"0 0 100 100\"><path d=\"{}\"/></svg>",
                star_path(4, 0.3)
            ),
            _ => {
                let n: usize = kind.trim_start_matches("star").parse().unwrap_or(12);
                let inner = if n >= 20 {
                    0.84
                } else if n >= 12 {
                    0.74
                } else {
                    0.56
                };
                format!(
                    "<svg aria-hidden=\"true\" viewBox=\"0 0 100 100\"><path d=\"{}\"/></svg>",
                    star_path(n, inner)
                )
            }
        };
    format!(
        "<i class=\"sh m-{motion}\" style=\"left:{x}%;top:{y}%;width:{w}cqw;--d:{d};--c:var(--{col});--t:{t}s;--k:{k}\"><b>{svg}</b></i>"
    )
}

/// The giant shapes behind each slide. They bleed off the edges, loop at
/// low cost and drift with the pointer.
fn shapes(key: &str) -> &'static [Shape] {
    match key {
        "cover" => &[
            ("star16", "spin", 84.0, 15.0, 96.0, "a1", 1.2, 48.0),
            ("blob", "morph", 4.0, 88.0, 84.0, "a2", 0.7, 22.0),
            ("spark", "spin-r", 8.0, 5.0, 26.0, "a2", 1.6, 14.0),
        ],
        "sources" => &[
            ("circle", "bob", 94.0, 90.0, 74.0, "a1", 0.8, 7.0),
            ("star8", "spin", 4.0, 12.0, 54.0, "a2", 1.4, 30.0),
        ],
        "activity" => &[
            ("half", "rock", 50.0, 108.0, 116.0, "a1", 0.6, 11.0),
            ("star12", "spin-r", 96.0, 7.0, 46.0, "a2", 1.5, 26.0),
        ],
        "hours" => &[
            ("circle", "bob", -6.0, 13.0, 66.0, "a1", 0.9, 8.0),
            ("star20", "spin", 100.0, 82.0, 84.0, "a2", 1.3, 40.0),
        ],
        "models" => &[
            ("star24", "spin", 50.0, 40.0, 136.0, "a1", 0.8, 60.0),
            ("circle", "bob", 94.0, 97.0, 42.0, "a2", 1.6, 6.0),
        ],
        "providers" => &[
            ("blob2", "morph", 100.0, 17.0, 74.0, "a1", 1.1, 20.0),
            ("half", "rock", 0.0, 94.0, 74.0, "a2", 0.7, 10.0),
        ],
        "tokens" => &[
            ("star10", "spin", 92.0, 11.0, 72.0, "a2", 1.3, 34.0),
            ("circle", "bob", 0.0, 96.0, 92.0, "a1", 0.6, 9.0),
        ],
        "cost" => &[
            ("spark", "spin-r", 10.0, 9.0, 44.0, "a1", 1.5, 18.0),
            ("blob", "morph", 98.0, 92.0, 84.0, "a2", 0.7, 24.0),
        ],
        "profiles" => &[
            ("circle", "bob", 100.0, 8.0, 64.0, "a1", 1.0, 7.0),
            ("star12", "spin", -4.0, 93.0, 74.0, "a2", 0.8, 30.0),
        ],
        "skills" => &[
            ("blob2", "morph", 0.0, 6.0, 64.0, "a1", 1.2, 18.0),
            ("half", "rock", 98.0, 97.0, 74.0, "a2", 0.7, 12.0),
        ],
        "projects" => &[
            ("star16", "spin-r", 98.0, 93.0, 84.0, "a1", 0.8, 44.0),
            ("circle", "bob", -6.0, 20.0, 42.0, "a2", 1.4, 6.0),
        ],
        "tools" => &[
            ("half", "rock", 50.0, -3.0, 104.0, "a1", 0.6, 12.0),
            ("star8", "spin", 92.0, 95.0, 54.0, "a2", 1.4, 26.0),
        ],
        "kanban" => &[
            ("blob", "morph", 97.0, 8.0, 68.0, "a2", 1.2, 21.0),
            ("star20", "spin", 3.0, 96.0, 74.0, "a1", 0.8, 40.0),
        ],
        "clock" => &[
            ("circle", "bob", 50.0, 109.0, 146.0, "a1", 0.5, 12.0),
            ("star12", "spin", 93.0, 7.0, 38.0, "a2", 1.6, 22.0),
        ],
        "biggest_day" => &[
            ("star24", "spin", 82.0, 28.0, 112.0, "a1", 0.9, 54.0),
            ("circle", "bob", 4.0, 95.0, 52.0, "a2", 1.4, 7.0),
        ],
        "platforms" => &[
            ("circle", "bob", 97.0, 13.0, 74.0, "a2", 1.0, 8.0),
            ("blob2", "morph", 3.0, 91.0, 74.0, "a1", 0.7, 20.0),
        ],
        "personality" => &[
            ("star20", "spin", 50.0, 44.0, 156.0, "a2", 0.7, 64.0),
            ("spark", "spin-r", 12.0, 10.0, 30.0, "a1", 1.7, 14.0),
            ("spark", "spin", 90.0, 86.0, 24.0, "a1", 1.9, 12.0),
        ],
        "share" => &[
            ("star16", "spin", 50.0, 42.0, 164.0, "a1", 0.6, 70.0),
            ("half", "rock", 0.0, 101.0, 64.0, "a2", 1.2, 10.0),
        ],
        _ => &[
            ("circle", "bob", 96.0, 92.0, 64.0, "a1", 0.9, 8.0),
            ("star8", "spin", 6.0, 8.0, 40.0, "a2", 1.4, 28.0),
        ],
    }
}

/// Build every slide that has data, in deck order.
pub fn slides(j: &Value) -> Vec<Slide> {
    let mut out: Vec<Slide> = Vec::new();
    let mut add = |key: &'static str, s: S| {
        out.push(Slide {
            key,
            theme: theme_for(key),
            html: s.html,
        })
    };

    // 1. Cover: the showpiece.
    {
        let mut s = S::new(j);
        if present(j, "/meta/name") {
            let n = s.n("/meta/name", Fmt::Text);
            s.push(&format!("<p class=\"kicker\">{n}</p>"));
        }
        s.push(&format!(
            "<h1 class=\"mega\">{}{}</h1>",
            kinetic("HERMES", 0),
            kinetic("WRAPPED", 6)
        ));
        let year = s.n("/meta/year", Fmt::Raw);
        s.push(&format!(
            "<p class=\"year\"><span class=\"ln\">{year}</span></p>"
        ));
        s.push("<div class=\"go-row\">");
        s.stats(&[("Sessions", "/sources/total_sessions", Fmt::Int)]);
        let y = s.tn("/meta/year", Fmt::Raw);
        s.push(&format!(
            "<div class=\"sticker\">{}<button type=\"button\" class=\"go\" id=\"go\">{}</button></div>",
            ring(
                "ring-cover",
                "",
                &format!("HERMES WRAPPED \u{2022} {y} \u{2022} HERMES WRAPPED \u{2022} {y} \u{2022} ")
            ),
            esc("Let's go")
        ));
        s.push("</div><p class=\"credit\">Presented by</p>");
        add("cover", s);
    }

    // 2. Sources scanned.
    if num(j, "/sources/total_sessions") > 0.0 || num(j, "/sources/kanban_cards") > 0.0 {
        let mut s = S::new(j);
        s.kicker("Sessions");
        s.big("/sources/total_sessions", Fmt::Int, "");
        let mut items: Vec<(&str, &str, Fmt)> = Vec::new();
        for (label, p) in [
            ("Hermes", "/sources/hermes_sessions"),
            ("Claude Code", "/sources/claude_sessions"),
            ("Codex", "/sources/codex_sessions"),
            ("Profiles", "/sources/hermes_profiles"),
            ("Kanban cards", "/sources/kanban_cards"),
            ("Boards", "/sources/kanban_boards"),
        ] {
            if num(j, p) > 0.0 {
                items.push((label, p, Fmt::Int));
            }
        }
        items.push(("Sources", "/sources/scanned", Fmt::Int));
        s.stats(&items);
        add("sources", s);
    }

    // First prompt (only present with --show-first-prompt).
    if present(j, "/first_prompt/text") {
        let mut s = S::new(j);
        s.kicker("First prompt");
        let t = s.n("/first_prompt/text", Fmt::Text);
        s.push(&format!("<blockquote class=\"quote\">{t}</blockquote>"));
        s.stats(&[("Date", "/first_prompt/date", Fmt::Date)]);
        add("first_prompt", s);
    }

    // 3. Active days, calendar, streak.
    if num(j, "/activity/active_days") > 0.0 {
        let mut s = S::new(j);
        s.kicker("Active days");
        s.big("/activity/active_days", Fmt::Int, "");
        s.push(&format!(
            "<p class=\"sub\">of {}</p>",
            s.n("/activity/days_in_year", Fmt::Int)
        ));
        s.push(&heatmap(j));
        s.stats(&[
            (
                "Longest streak, days",
                "/activity/longest_streak/days",
                Fmt::Int,
            ),
            ("From", "/activity/longest_streak/start", Fmt::DayMonth),
            ("To", "/activity/longest_streak/end", Fmt::DayMonth),
        ]);
        add("activity", s);
    }

    // 4. Hours with AI (wall-clock union) and agent-hours.
    if present(j, "/hours") {
        let mut s = S::new(j);
        s.kicker("Hours with AI");
        s.big("/hours/total", Fmt::F1, "h");
        s.stats(&[
            ("Per active day", "/hours/avg_per_active_day", Fmt::F1),
            ("Longest session", "/hours/longest_session_hours", Fmt::F1),
        ]);
        s.push("<div class=\"split\">");
        s.kicker("Agent-hours");
        s.push(&format!(
            "<p class=\"mid\">{}</p>",
            s.n("/hours/agent_hours", Fmt::F1)
        ));
        let mut items: Vec<(&str, &str, Fmt)> =
            vec![("Per active day", "/hours/agent_avg_per_active_day", Fmt::F1)];
        for (label, p) in [
            ("Hermes", "/hours/agent_hours_by_origin/hermes"),
            ("Claude Code", "/hours/agent_hours_by_origin/claude_code"),
            ("Codex", "/hours/agent_hours_by_origin/codex"),
        ] {
            if num(j, p) > 0.0 {
                items.push((label, p, Fmt::F1));
            }
        }
        s.stats(&items);
        s.push("</div>");
        add("hours", s);
    }

    // 5. Top model and mix.
    if present(j, "/models") {
        let mut s = S::new(j);
        s.kicker("Top model");
        s.title("/models/top/model");
        s.stats(&[
            ("Sessions", "/models/top/sessions", Fmt::Int),
            ("Share", "/models/top/session_share", Fmt::Pct),
            ("Models", "/models/distinct", Fmt::Int),
        ]);
        s.bars("/models/mix", "model", "session_share", Fmt::Pct, 5);
        s.ring(
            "ring-models",
            "hero-ring",
            "TOP MODEL \u{2022} TOP MODEL \u{2022} TOP MODEL \u{2022} TOP MODEL \u{2022} ",
        );
        add("models", s);
    }

    // 6. Providers and subscriptions.
    if present(j, "/providers") {
        let mut s = S::new(j);
        s.kicker("Providers");
        s.bars("/providers/mix", "provider", "session_share", Fmt::Pct, 5);
        let mut items: Vec<(&str, &str, Fmt)> = Vec::new();
        for (label, p) in [
            ("Subscription", "/providers/subscription_sessions"),
            ("Metered", "/providers/metered_sessions"),
            ("Unknown", "/providers/unknown_sessions"),
        ] {
            if num(j, p) > 0.0 {
                items.push((label, p, Fmt::Int));
            }
        }
        s.stats(&items);
        add("providers", s);
    }

    // 7. Tokens.
    if num(j, "/tokens/total") > 0.0 {
        let mut s = S::new(j);
        s.kicker("Tokens");
        s.big("/tokens/total", Fmt::Compact, "");
        s.push(&format!(
            "<p class=\"sub\">{}</p>",
            s.n("/tokens/total", Fmt::Int)
        ));
        s.stats(&[
            ("Input", "/tokens/input", Fmt::Compact),
            ("Output", "/tokens/output", Fmt::Compact),
            ("Cache read", "/tokens/cache_read", Fmt::Compact),
            ("Cache write", "/tokens/cache_write", Fmt::Compact),
            ("Reasoning", "/tokens/reasoning", Fmt::Compact),
        ]);
        add("tokens", s);
    }

    // 8. Cost.
    if present(j, "/cost") {
        let mut s = S::new(j);
        s.kicker("Estimated cost");
        s.big("/cost/estimated_usd", Fmt::Usd, "");
        let mut items: Vec<(&str, &str, Fmt)> = vec![
            ("Actual", "/cost/actual_usd", Fmt::Usd),
            ("API price, notional", "/cost/notional_api_usd", Fmt::Usd),
        ];
        for (label, p) in [
            ("Estimated sessions", "/cost/estimated_sessions"),
            ("Included sessions", "/cost/included_sessions"),
        ] {
            if num(j, p) > 0.0 {
                items.push((label, p, Fmt::Int));
            }
        }
        s.stats(&items);
        add("cost", s);
    }

    // 9. Profiles and delegation.
    if present(j, "/profiles") {
        let mut s = S::new(j);
        s.kicker("Agents");
        s.big("/profiles/distinct", Fmt::Int, "");
        s.bars("/profiles/top", "profile", "sessions", Fmt::Int, 5);
        s.stats(&[
            (
                "Child sessions",
                "/profiles/delegation/child_sessions",
                Fmt::Int,
            ),
            ("Child share", "/profiles/delegation/child_share", Fmt::Pct),
            (
                "Delegate calls",
                "/profiles/delegation/delegate_calls",
                Fmt::Int,
            ),
        ]);
        add("profiles", s);
    }

    // 10. Skills.
    if present(j, "/skills") && num(j, "/skills/loads_total") > 0.0 {
        let mut s = S::new(j);
        s.kicker("Skills");
        s.big("/skills/distinct_used", Fmt::Int, "");
        s.bars("/skills/top", "name", "count", Fmt::Int, 5);
        s.stats(&[
            ("Loads", "/skills/loads_total", Fmt::Int),
            ("Installed", "/skills/installed", Fmt::Int),
        ]);
        add("skills", s);
    }

    // 11. Projects by agent-hours (real names, page only).
    if present(j, "/projects") {
        let mut s = S::new(j);
        s.kicker("Projects");
        s.big("/projects/distinct", Fmt::Int, "");
        if j.pointer("/projects/top")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
        {
            s.label("Agent-hours");
        }
        s.bars("/projects/top", "name", "agent_hours", Fmt::F1, 5);
        add("projects", s);
    }

    // 12. Tools.
    if present(j, "/tools") {
        let mut s = S::new(j);
        s.kicker("Tool calls");
        // The headline is the message-level count the bars rank, so no bar
        // can exceed it. Sources with only session totals fall back to those.
        if num(j, "/tools/counted_calls") > 0.0 {
            s.big("/tools/counted_calls", Fmt::Int, "");
        } else {
            s.big("/tools/total_calls", Fmt::Int, "");
        }
        s.bars("/tools/top", "name", "count", Fmt::Int, 5);
        s.stats(&[("Distinct tools", "/tools/distinct", Fmt::Int)]);
        add("tools", s);
    }

    // 13. Kanban.
    if present(j, "/kanban") && num(j, "/kanban/cards_total") > 0.0 {
        let mut s = S::new(j);
        s.kicker("Kanban cards");
        s.big("/kanban/created", Fmt::Int, "");
        s.stats(&[
            ("Done", "/kanban/done", Fmt::Int),
            ("Blocked", "/kanban/blocked", Fmt::Int),
            ("Open", "/kanban/open", Fmt::Int),
            ("Boards", "/kanban/boards_count", Fmt::Int),
            ("Busiest board", "/kanban/busiest_board", Fmt::Text),
        ]);
        s.bars("/kanban/boards", "board", "created", Fmt::Int, 5);
        add("kanban", s);
    }

    // 14. Clock.
    if num(j, "/clock/prompts") > 0.0 {
        let mut s = S::new(j);
        s.kicker("Peak hour");
        s.big("/clock/peak_hour", Fmt::Hour, "");
        s.push(&columns(j, "/clock/hours", 24, None));
        s.push(&columns(
            j,
            "/clock/weekdays",
            7,
            Some("/clock/weekday_labels"),
        ));
        s.stats(&[
            ("Peak day", "/clock/peak_weekday", Fmt::Text),
            ("Night owl", "/clock/night_owl_score", Fmt::PctInt),
            ("Early bird", "/clock/early_bird_score", Fmt::PctInt),
            ("Prompts", "/clock/prompts", Fmt::Int),
        ]);
        add("clock", s);
    }

    // 15. Biggest day.
    if present(j, "/biggest_day") {
        let mut s = S::new(j);
        s.kicker("Biggest day");
        let wd = s
            .get("/biggest_day/weekday")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_uppercase();
        let size = fit_cqw(&format!("{wd} 00 MAR"), 84.0, 18.0);
        s.push(&format!(
            "<p class=\"title\" style=\"--fs:{size}cqw\">{} {}</p>",
            s.n("/biggest_day/weekday", Fmt::Text),
            s.n("/biggest_day/date", Fmt::Date)
        ));
        s.big("/biggest_day/hours", Fmt::F1, "h");
        s.stats(&[
            ("Agent-hours", "/biggest_day/agent_hours", Fmt::F1),
            ("Sessions", "/biggest_day/sessions", Fmt::Int),
            ("Prompts", "/biggest_day/prompts", Fmt::Int),
            ("Tokens", "/biggest_day/tokens", Fmt::Compact),
        ]);
        add("biggest_day", s);
    }

    // 16. Platforms.
    if present(j, "/platforms") {
        let mut s = S::new(j);
        s.kicker("Platforms");
        s.bars("/platforms/mix", "platform", "share", Fmt::Pct, 6);
        add("platforms", s);
    }

    // 17. Personality.
    if present(j, "/personality") {
        let mut s = S::new(j);
        s.kicker("Your agent personality");
        let name = s
            .get("/personality/primary/name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_uppercase();
        let size = fit_cqw(&name, 84.0, 30.0);
        s.push(&format!(
            "<p class=\"persona\" style=\"--fs:{size}cqw\"><span class=\"ln\">{}</span></p>",
            s.n("/personality/primary/name", Fmt::Text)
        ));
        s.push(&format!(
            "<p class=\"tagline\">{}</p>",
            s.n("/personality/primary/tagline", Fmt::Text)
        ));
        let mut items: Vec<(&str, &str, Fmt)> =
            vec![("Score", "/personality/primary/score", Fmt::Int)];
        let sec = j
            .pointer("/personality/secondary")
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        const SEC: [&str; 2] = [
            "/personality/secondary/0/name",
            "/personality/secondary/1/name",
        ];
        for p in SEC.iter().take(sec) {
            items.push(("Also", p, Fmt::Text));
        }
        s.stats(&items);
        s.ring(
            "ring-personality",
            "hero-ring",
            "YOUR AGENT PERSONALITY \u{2022} YOUR AGENT PERSONALITY \u{2022} ",
        );
        add("personality", s);
    }

    // 18. Share card: a hero moment.
    {
        let mut s = S::new(j);
        s.kicker("Share");
        let mut sw = String::new();
        for (i, (label, t)) in WAYS.iter().enumerate() {
            sw.push_str(&format!(
                "<button type=\"button\" data-cw=\"{i}\" aria-label=\"{label}\" style=\"--sw:var(--{})\"></button>",
                t.name
            ));
        }
        s.push(&format!(
            "<div class=\"share\"><div class=\"card\"><canvas id=\"card\" width=\"1080\" height=\"1920\"></canvas><i class=\"sheen\"></i></div>\
             <div class=\"cw\" role=\"radiogroup\">{sw}</div><button type=\"button\" id=\"dl\">Download PNG</button></div>"
        ));
        add("share", s);
    }
    out
}

/// Year calendar: one block per month, Monday-first weeks, five intensity
/// levels from wall-clock hours.
fn heatmap(j: &Value) -> String {
    use chrono::{Datelike, NaiveDate};
    let year = j.pointer("/meta/year").and_then(Value::as_i64).unwrap_or(0) as i32;
    let mut by_day = std::collections::HashMap::new();
    let mut max = 0.0f64;
    if let Some(cal) = j.pointer("/activity/calendar").and_then(Value::as_array) {
        for d in cal {
            let (Some(date), Some(h)) = (
                d.get("date").and_then(Value::as_str),
                d.get("hours").and_then(Value::as_f64),
            ) else {
                continue;
            };
            let s = d.get("sessions").and_then(Value::as_f64).unwrap_or(0.0);
            // Active days with under 0.1 h still show as active.
            let v = h.max(if s > 0.0 { 0.01 } else { 0.0 });
            max = max.max(v);
            by_day.insert(date.to_string(), v);
        }
    }
    let mut h = String::from("<div class=\"cal\">");
    for m in 1..=12u32 {
        let Some(first) = NaiveDate::from_ymd_opt(year, m, 1) else {
            continue;
        };
        h.push_str(&format!(
            "<div class=\"mo\" style=\"--i:{}\"><span>{}</span><div class=\"days\">",
            m - 1,
            MONTHS[(m - 1) as usize]
        ));
        for _ in 0..first.weekday().num_days_from_monday() {
            h.push_str("<i class=\"x\"></i>");
        }
        let mut d = first;
        while d.month() == m && d.year() == year {
            let v = by_day
                .get(&d.format("%Y-%m-%d").to_string())
                .copied()
                .unwrap_or(0.0);
            let lvl = if v <= 0.0 || max <= 0.0 {
                0
            } else {
                ((v / max * 4.0).ceil() as u32).clamp(1, 4)
            };
            h.push_str(&format!("<i class=\"l{lvl}\"></i>"));
            d = match d.succ_opt() {
                Some(n) => n,
                None => break,
            };
        }
        h.push_str("</div></div>");
    }
    h.push_str("</div>");
    h
}

/// Vertical bars for a fixed-size count array (hours or weekdays).
fn columns(j: &Value, p: &str, n: usize, labels: Option<&str>) -> String {
    let vals: Vec<f64> = (0..n)
        .map(|i| num(j, &format!("{p}/{i}")))
        .collect::<Vec<_>>();
    let max = vals.iter().cloned().fold(0.0, f64::max);
    let mut h = format!("<div class=\"cols c{n}\">");
    for (i, v) in vals.iter().enumerate() {
        let pct = if max > 0.0 { v / max * 100.0 } else { 0.0 };
        let lab = match labels {
            Some(lp) => j
                .pointer(&format!("{lp}/{i}"))
                .and_then(Value::as_str)
                .map(esc)
                .unwrap_or_default(),
            None if i % 6 == 0 => format!("{i:02}"),
            None => String::new(),
        };
        h.push_str(&format!(
            "<div class=\"col\" style=\"--i:{i}\"><i style=\"--h:{:.3}\"></i><span>{lab}</span></div>",
            pct / 100.0
        ));
    }
    h.push_str("</div>");
    h
}

/// Render the whole page from the stats document.
pub fn render(w: &Wrapped) -> Result<String> {
    render_json(&serde_json::to_value(w)?)
}

/// Palette tokens and per-colourway scheme classes, generated from `THEMES`
/// so the page, the canvas and the contrast tests share one source.
pub fn theme_css() -> String {
    const NAMES: [(&str, &str); 9] = [
        ("ink", INK),
        ("cream", CREAM),
        ("pink", PINK),
        ("yellow", YELLOW),
        ("violet", VIOLET),
        ("tangerine", TANGERINE),
        ("mint", MINT),
        ("sky", SKY),
        ("berry", BERRY),
    ];
    let var = |hex: &str| {
        NAMES
            .iter()
            .find(|(_, h)| *h == hex)
            .map(|(n, _)| format!("var(--{n})"))
            .unwrap_or_else(|| hex.to_string())
    };
    let mut c = String::from(":root{");
    for (n, h) in NAMES {
        c.push_str(&format!("--{n}:{h};"));
    }
    c.push('}');
    for t in THEMES {
        c.push_str(&format!(
            ".t-{}{{--bg:{};--fg:{};--hl:{};--card:{};--cfg:{};--a1:{};--a2:{}}}",
            t.name,
            var(t.bg),
            var(t.fg),
            var(t.hl),
            var(t.card),
            var(t.cfg),
            var(t.a1),
            var(t.a2)
        ));
    }
    c
}

/// A share-card colourway for the canvas, with its logo variant.
#[derive(Serialize)]
struct Way {
    label: &'static str,
    #[serde(flatten)]
    theme: Theme,
    logo: &'static str,
}

/// Render the page from a serialised stats document.
pub fn render_json(j: &Value) -> Result<String> {
    let deck = slides(j);
    let mut body = String::new();
    for (i, s) in deck.iter().enumerate() {
        let deco: String = shapes(s.key)
            .iter()
            .enumerate()
            .map(|(k, sh)| shape(sh, k))
            .collect();
        body.push_str(&format!(
            "<section class=\"slide t-{}{}\" data-key=\"{}\" data-logo=\"{}\" aria-label=\"{}\">\
             <div class=\"stage\"><div class=\"shapes\" aria-hidden=\"true\">{deco}</div><div class=\"inner\">{}</div>{LOGO_MARK}</div></section>\n",
            s.theme.name,
            if i == 0 { " on" } else { "" },
            s.key,
            logo_variant(s.theme.bg),
            i + 1,
            s.html
        ));
    }
    let year = j.pointer("/meta/year").and_then(Value::as_i64).unwrap_or(0);
    let share = script_json(&share_card(j))?;
    let ways: Vec<Way> = WAYS
        .iter()
        .map(|(label, t)| Way {
            label,
            theme: *t,
            logo: logo_variant(t.bg),
        })
        .collect();
    let ways = script_json(&ways)?;
    let title = format!("Hermes Wrapped {year}");
    let css = format!("{}{}\n{CSS}", assets_css(), theme_css());
    Ok(fill(
        SHELL,
        &[
            ("title", &title),
            ("css", &css),
            ("slides", &body),
            ("share", &share),
            ("ways", &ways),
            ("js", JS),
        ],
    ))
}

/// Single-pass `{{key}}` substitution: inserted values are never rescanned,
/// so data text that happens to contain `{{js}}` stays literal.
fn fill(tpl: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(tpl.len() + vars.iter().map(|v| v.1.len()).sum::<usize>());
    let mut rest = tpl;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find("}}") {
            Some(e) => {
                let key = &after[..e];
                match vars.iter().find(|v| v.0 == key) {
                    Some(v) => out.push_str(v.1),
                    None => out.push_str(&rest[i..i + 2 + e + 2]),
                }
                rest = &after[e + 2..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

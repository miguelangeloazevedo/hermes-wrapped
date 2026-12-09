//! The slide deck: every figure shown equals the stats JSON, slides skip on
//! empty data, the share card stays anonymous, the page is self-contained.

use hermes_wrapped::context::{Context, Tz};
use hermes_wrapped::model::Collected;
use hermes_wrapped::render::{self, format, share_card, Fmt};
use hermes_wrapped::{demo, stats};
use serde_json::Value;
use std::path::PathBuf;

fn ctx() -> Context {
    Context::new(2026, Tz::Utc, PathBuf::from("/home/test"))
}

fn demo_json() -> Value {
    let c = ctx();
    serde_json::to_value(stats::compute(&c, demo::collect(&c))).unwrap()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Every bound figure in a slide: (pointer, format code, shown text).
/// SVG `<tspan>` figures (ring text) count the same as HTML spans.
fn figures(html: &str) -> Vec<(String, String, String)> {
    let html = &html
        .replace("<tspan ", "<span ")
        .replace("</tspan>", "</span>");
    let mut out = Vec::new();
    let mut rest = html.as_str();
    let open = "<span class=\"n\" data-k=\"";
    while let Some(i) = rest.find(open) {
        rest = &rest[i + open.len()..];
        let k_end = rest.find('"').unwrap();
        let key = unescape(&rest[..k_end]);
        rest = &rest[k_end..];
        let f_tag = "\" data-f=\"";
        assert!(rest.starts_with(f_tag), "malformed figure span");
        rest = &rest[f_tag.len()..];
        let f_end = rest.find('"').unwrap();
        let fmt = rest[..f_end].to_string();
        rest = &rest[f_end + 2..];
        let t_end = rest.find("</span>").unwrap();
        out.push((key, fmt, unescape(&rest[..t_end])));
        rest = &rest[t_end..];
    }
    out
}

/// Text left on a slide once figures, tags and chart axes are removed.
fn residual_text(html: &str) -> String {
    let mut s = html
        .replace("<tspan ", "<span ")
        .replace("</tspan>", "</span>");
    // Drop figure spans whole.
    while let Some(i) = s.find("<span class=\"n\"") {
        let j = i + s[i..].find("</span>").unwrap() + "</span>".len();
        s.replace_range(i..j, " ");
    }
    // Drop chart axis blocks (hour ticks 00, 06, 12, 18 are axis labels).
    while let Some(i) = s.find("<div class=\"cols") {
        let j = i + s[i..].find("</div></div>").unwrap();
        let mut end = j;
        // Each column closes with </div>; the block closes after the last one.
        while s[end..].starts_with("</div>") {
            end += "</div>".len();
        }
        s.replace_range(i..end, " ");
    }
    // Strip tags.
    let mut out = String::new();
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    unescape(&out)
}

#[test]
fn every_slide_number_equals_the_json() {
    let j = demo_json();
    let slides = render::slides(&j);
    let keys: Vec<&str> = slides.iter().map(|s| s.key).collect();
    assert_eq!(
        keys,
        [
            "cover",
            "sources",
            "activity",
            "hours",
            "models",
            "providers",
            "tokens",
            "cost",
            "profiles",
            "skills",
            "projects",
            "tools",
            "kanban",
            "clock",
            "biggest_day",
            "platforms",
            "personality",
            "share"
        ]
    );
    let mut total = 0;
    for s in &slides {
        let figs = figures(&s.html);
        if s.key != "share" {
            assert!(!figs.is_empty(), "slide {} shows no figures", s.key);
        }
        for (key, code, shown) in figs {
            let v = j
                .pointer(&key)
                .unwrap_or_else(|| panic!("{}: pointer {key} not in JSON", s.key));
            let f = Fmt::from_code(&code).unwrap();
            let want = format(f, v).unwrap();
            assert_eq!(shown, want, "{}: {key}", s.key);
            total += 1;
        }
        // No figure may appear on a slide unless it is bound to the JSON.
        let rest = residual_text(&s.html);
        assert!(
            !rest.chars().any(|c| c.is_ascii_digit()),
            "slide {} has an unbound number in {rest:?}",
            s.key
        );
    }
    assert!(total > 80, "only {total} figures bound");
}

#[test]
fn headline_hours_is_wall_clock_union_and_agent_hours_is_separate() {
    let j = demo_json();
    let hours = render::slides(&j)
        .into_iter()
        .find(|s| s.key == "hours")
        .unwrap();
    let figs = figures(&hours.html);
    // The first and biggest figure is the union total.
    assert_eq!(figs[0].0, "/hours/total");
    assert!(figs.iter().any(|f| f.0 == "/hours/agent_hours"));
    let union = j.pointer("/hours/total").unwrap().as_f64().unwrap();
    let agent = j.pointer("/hours/agent_hours").unwrap().as_f64().unwrap();
    assert!(union <= agent);
    // Max 24 h per active day.
    let days = j
        .pointer("/activity/active_days")
        .unwrap()
        .as_f64()
        .unwrap();
    assert!(union <= days * 24.0);
    assert!(hours.html.contains("Hours with AI") && hours.html.contains("Agent-hours"));
}

#[test]
fn page_is_self_contained_and_clean() {
    let c = ctx();
    let w = stats::compute(&c, demo::collect(&c));
    let html = render::render(&w).unwrap();
    assert!(html.starts_with("<!doctype html>"));
    for bad in ["http://", "https://", "<link", " src=", "@import", "{{"] {
        assert!(!html.contains(bad), "page contains {bad}");
    }
    for junk in ["undefined", "NaN", ">null<", "\u{2014}", "\u{2013}"] {
        assert!(!visible(&html).contains(junk), "page contains {junk:?}");
    }
    for dash in ["\u{2014}", "\u{2013}"] {
        assert!(!html.contains(dash));
    }
    assert_eq!(html.matches("<section class=\"slide").count(), 18);
    assert_eq!(html.matches("<button type=\"button\" data-cw=").count(), 4);
}

#[test]
fn every_slide_and_the_share_card_carry_the_logo() {
    // Independent encoder, so the check does not trust the renderer's own.
    fn b64(b: &[u8]) -> String {
        let a = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut o = String::new();
        for c in b.chunks(3) {
            let mut n = [0u8; 3];
            n[..c.len()].copy_from_slice(c);
            let v = u32::from_be_bytes([0, n[0], n[1], n[2]]);
            for k in 0..4 {
                if k <= c.len() {
                    o.push(a[(v >> (18 - 6 * k)) as usize & 63] as char);
                } else {
                    o.push('=');
                }
            }
        }
        o
    }
    let root = env!("CARGO_MANIFEST_DIR");
    let dark = std::fs::read(format!("{root}/assets/logo/lockup-horizontal-on-dark.svg")).unwrap();
    let light =
        std::fs::read(format!("{root}/assets/logo/lockup-horizontal-on-light.svg")).unwrap();
    assert_eq!(
        render::LOGO_ON_DARK,
        &dark[..],
        "the binary embeds the asset as is"
    );
    assert_eq!(
        render::LOGO_ON_LIGHT,
        &light[..],
        "the binary embeds the asset as is"
    );
    let c = ctx();
    for w in [
        stats::compute(&c, demo::collect(&c)),
        stats::compute(&c, Collected::default()),
    ] {
        let html = render::render(&w).unwrap();
        // Both original files, byte for byte, as data: URIs.
        for f in [&dark, &light] {
            let uri = format!("data:image/svg+xml;base64,{}", b64(f));
            assert_eq!(
                html.matches(&uri).count(),
                1,
                "logo file not embedded exactly"
            );
        }
        assert!(!html.contains("rlogo"));
        // Every slide places it at the bottom of its stage, in the variant
        // that contrasts with its background.
        let sections: Vec<&str> = html.split("<section class=\"slide").skip(1).collect();
        assert!(!sections.is_empty());
        for s in &sections {
            let s = &s[..s.find("</section>").unwrap()];
            assert!(
                s.ends_with(&format!("</div>{}</div>", render::LOGO_MARK)),
                "slide without the logo: {}",
                &s[..60.min(s.len())]
            );
            let theme = &s[s.find(" t-").unwrap() + 3..];
            let theme = &theme[..theme.find(|c: char| !c.is_ascii_lowercase()).unwrap()];
            let t = render::THEMES.iter().find(|t| t.name == theme).unwrap();
            let v = if matches!(t.name, "violet" | "ink") {
                "on-dark"
            } else {
                "on-light"
            };
            assert!(
                s.contains(&format!("data-logo=\"{v}\"")),
                "{theme} takes {v}"
            );
        }
        // The share card draws it on every colourway.
        assert!(html.contains("drawLogo(ctx, W, H, w.logo);"));
        assert!(html.contains("data-key=\"share\""));
    }
}

#[test]
fn every_colour_pairing_passes_wcag_aa() {
    use render::{contrast, THEMES};
    for t in THEMES {
        // Text and figures on the slide colour and on both shape colours,
        // which can sit under any line of text.
        for (what, fg) in [("fg", t.fg), ("hl", t.hl)] {
            for (on, bg) in [("bg", t.bg), ("a1", t.a1), ("a2", t.a2)] {
                let r = contrast(fg, bg);
                assert!(r >= 4.5, "{} {what} on {on}: {r:.2}", t.name);
            }
        }
        let r = contrast(t.cfg, t.card);
        assert!(r >= 4.5, "{} card text: {r:.2}", t.name);
        // The lockup picked for the slide contrasts at least 3:1 (graphics).
        let art = if render::logo_variant(t.bg) == "on-light" {
            render::pal::LOGO_DARK_ART
        } else {
            render::pal::LOGO_LIGHT_ART
        };
        assert!(contrast(art, t.bg) >= 3.0, "{} logo", t.name);
    }
}

/// The page without its `<style>` and `<script>` blocks.
fn visible(html: &str) -> String {
    let mut s = html.to_string();
    for (open, close) in [("<style>", "</style>"), ("<script", "</script>")] {
        while let Some(i) = s.find(open) {
            let j = i + s[i..].find(close).unwrap() + close.len();
            s.replace_range(i..j, "");
        }
    }
    s
}

#[test]
fn empty_data_skips_slides_cleanly() {
    let c = ctx();
    let w = stats::compute(&c, Collected::default());
    let j = serde_json::to_value(&w).unwrap();
    let keys: Vec<&str> = render::slides(&j).iter().map(|s| s.key).collect();
    assert_eq!(keys, ["cover", "share"]);
    let html = render::render(&w).unwrap();
    let body = visible(&html);
    for junk in ["undefined", "NaN", ">null<"] {
        assert!(!body.contains(junk), "empty page contains {junk}");
    }
    let card = share_card(&j);
    assert_eq!(card.hours_with_ai, None);
    assert_eq!(card.personality, None);
    assert_eq!(card.peak_hour, None);
}

#[test]
fn share_card_is_anonymous() {
    let j = demo_json();
    let card = share_card(&j);
    let text = serde_json::to_string(&card).unwrap();
    let mut keys: Vec<String> = serde_json::from_str::<serde_json::Map<String, Value>>(&text)
        .unwrap()
        .keys()
        .cloned()
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "active_days",
            "hours_with_ai",
            "longest_streak",
            "peak_hour",
            "personality",
            "sessions",
            "tagline",
            "tokens",
            "top_model",
            "year"
        ]
    );
    for (name, _) in demo::PROJECTS.iter().chain(demo::PROFILES) {
        assert!(!text.contains(name), "share card leaks {name}");
    }
    for c in ['/', '\\', '@', '~'] {
        assert!(!text.contains(c), "share card holds {c:?}");
    }
    // Figures match the stats document.
    assert_eq!(
        card.hours_with_ai,
        j.pointer("/hours/total").unwrap().as_f64()
    );
    assert_eq!(
        Some(card.sessions),
        j.pointer("/sources/total_sessions").unwrap().as_u64()
    );
    assert_eq!(card.tokens, j.pointer("/tokens/total").unwrap().as_u64());
    assert_eq!(
        card.longest_streak,
        j.pointer("/activity/longest_streak/days").unwrap().as_u64()
    );
    // The embedded share data is exactly this subset.
    let c = ctx();
    let html = render::render(&stats::compute(&c, demo::collect(&c))).unwrap();
    let start = html.find("id=\"share-data\">").unwrap() + "id=\"share-data\">".len();
    let end = start + html[start..].find("</script>").unwrap();
    let embedded: Value = serde_json::from_str(&html[start..end]).unwrap();
    assert_eq!(embedded, serde_json::to_value(&card).unwrap());
}

#[test]
fn hostile_text_is_escaped_and_never_expands_the_template() {
    let mut c = ctx();
    c.name = Some("</script><b>{{js}}</b> & 'x'".into());
    let w = stats::compute(&c, demo::collect(&c));
    let html = render::render(&w).unwrap();
    assert!(html.contains("&lt;/script&gt;&lt;b&gt;{{js}}&lt;/b&gt; &amp; &#39;x&#39;"));
    assert_eq!(html.matches("<script>").count(), 1);
}

#[test]
fn demo_is_deterministic_and_synthetic() {
    let a = demo_json();
    let b = demo_json();
    for p in [
        "/hours",
        "/tokens",
        "/models",
        "/projects",
        "/activity/calendar",
    ] {
        assert_eq!(a.pointer(p), b.pointer(p), "{p}");
    }
    assert_eq!(a.pointer("/first_prompt"), Some(&Value::Null));
    let projects = a.pointer("/projects/top").unwrap().as_array().unwrap();
    for p in projects {
        let name = p["name"].as_str().unwrap();
        assert!(demo::PROJECTS.iter().any(|(n, _)| *n == name), "{name}");
    }
}

#[test]
fn formats() {
    use serde_json::json;
    assert_eq!(format(Fmt::Int, &json!(1234567)).unwrap(), "1,234,567");
    assert_eq!(format(Fmt::F1, &json!(3336.5)).unwrap(), "3,336.5");
    assert_eq!(format(Fmt::Pct, &json!(0.0951)).unwrap(), "9.5%");
    assert_eq!(format(Fmt::Usd, &json!(1631.344)).unwrap(), "$1,631.34");
    assert_eq!(
        format(Fmt::Compact, &json!(1_314_736_635u64)).unwrap(),
        "1.3B"
    );
    assert_eq!(format(Fmt::Hour, &json!(7)).unwrap(), "07:00");
    assert_eq!(
        format(Fmt::Date, &json!("2026-12-14")).unwrap(),
        "14 Dec 2026"
    );
    assert_eq!(
        format(Fmt::DayMonth, &json!("2026-10-05")).unwrap(),
        "5 Oct"
    );
    assert_eq!(format(Fmt::Int, &json!(null)), None);
    assert_eq!(format(Fmt::Text, &json!(3)), None);
}

/// `--public` drops every named list from the page, keeps the slides.
#[test]
fn public_mode_page_has_no_names() {
    let mut j = demo_json();
    let names: Vec<String> = [
        "/projects/top",
        "/profiles/top",
        "/skills/top",
        "/kanban/boards",
    ]
    .iter()
    .flat_map(|p| {
        j.pointer(p)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    })
    .filter_map(|row| {
        ["name", "profile", "board"]
            .iter()
            .find_map(|k| row.get(*k).and_then(Value::as_str).map(str::to_owned))
    })
    .filter(|n| n.len() > 3 && n != "default")
    .collect();
    assert!(!names.is_empty());
    hermes_wrapped::public::redact(&mut j);
    let html = render::render_json(&j).unwrap();
    for n in &names {
        assert!(
            !html.contains(n.as_str()),
            "{n} leaked into the public page"
        );
    }
    for key in ["profiles", "skills", "projects", "kanban"] {
        assert!(
            html.contains(&format!("data-key=\"{key}\"")),
            "{key} slide dropped"
        );
    }
}

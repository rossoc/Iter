//! Task 446, R3: the page behind a message bubble of the bottom chat reads blurred, not sharp, in
//! headless Chrome: collapsed and expanded, light and dark.
//!
//! Runs only when asked, as task 179's shots: with `ITER_BLUR_SHOTS` unset the test does nothing
//! and passes. Set it to the folder the screenshots go to (relative to the repository root, or
//! absolute):
//!
//! ```text
//! ITER_BLUR_SHOTS=design/446-shots/blur cargo test -p iter-web voice_blur_tests
//! ```
//!
//! In a child process with a scratch `$HOME` (`testutil::isolated_with`) it renders `/projects`
//! through the real router, opens the bottom chat as voice.js would (`data-open`, the section
//! shown, `data-expanded` for the expanded one), puts two empty bubbles in its list (no text, only
//! no-break spaces and line breaks, so only the page behind shows in them) and a fixed layer of
//! 4px black and white stripes over the whole page under `#voice`. Chrome (the shots' flags: a
//! scratch `--user-data-dir`, `--use-mock-keychain`, `--password-store=basic`) dumps the bubbles'
//! boxes, then screenshots the window at 1280x900. Beside the chat the stripes are sharp (their
//! grey level varies by about 127); behind a blurred bubble (a 32px blur of 4px stripes) they are
//! one even grey: the level inside the bubble varies by [`BLURRED`] at most. Unblurred, the 88%
//! fill lets 12% of the stripes through (a variation of about 15).

use super::shots_tests::{CHROME, DEFAULT_CHROME, dark, light, local, shoot, target};
use super::testutil::{get, isolated_with};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};
use topcoat::router::StatusCode;

const SHOTS: &str = "ITER_BLUR_SHOTS";
/// The most the grey level behind a bubble may vary (a standard deviation, 0 to 255).
const BLURRED: f64 = 3.0;
/// The least it varies beside the chat, where the stripes are sharp: the check's own sanity.
const SHARP: f64 = 60.0;

/// The stripes over the page, under `#voice` (z-index 45), and the script that writes each
/// bubble's box on `<html data-rects>` for `--dump-dom`: `x,b,w,h;...`, `b` its top's distance
/// from the window's bottom (`--dump-dom`'s window is shorter than the screenshot's, and the chat
/// is pinned to the bottom).
const STRIPES: &str = "<div style=\"position:fixed;inset:0;z-index:44;\
    background:repeating-linear-gradient(90deg,#000 0 4px,#fff 4px 8px)\"></div>";
const RECTS: &str = "<script>addEventListener('load',()=>{document.documentElement.dataset.rects=\
    [...document.querySelectorAll('.voice-bubble')].map(b=>{const r=b.getBoundingClientRect();\
    return [r.x,innerHeight-r.y,r.width,r.height].map(Math.round).join(',')}).join(';')})</script>";

/// An empty bubble: four lines of no-break spaces, no text.
fn bubble(who: &str) -> String {
    let line = "\u{a0}".repeat(48);
    format!("<li class=\"voice-bubble {who}\">{line}\n{line}\n{line}\n{line}</li>")
}

/// `html` with the start tag that contains `marker` changed by `f`.
fn edit_tag(html: &str, marker: &str, f: impl Fn(&str) -> String) -> String {
    let at = html
        .find(marker)
        .unwrap_or_else(|| panic!("no `{marker}` in the page"));
    let start = html[..at].rfind('<').expect("the tag's start");
    let end = at + html[at..].find('>').expect("the tag's end");
    format!("{}{}{}", &html[..start], f(&html[start..end]), &html[end..])
}

/// The page with the bottom chat open (`expanded` or not), two empty bubbles, the stripes and
/// the script that dumps the bubbles' boxes.
fn fixture(page: &str, expanded: bool) -> String {
    let html = edit_tag(page, "id=\"voice\"", |t| format!("{t} data-open=\"\""));
    let html = edit_tag(&html, "id=\"voice-chat\"", |t| {
        let t = t.replace(" hidden=\"\"", "").replace(" hidden", "");
        if expanded {
            format!("{t} data-expanded=\"\"")
        } else {
            t
        }
    });
    let list = "data-voice-list=\"\" aria-label=\"Conversation\">";
    assert!(html.contains(list), "no bottom chat list in the page");
    let html = html.replacen(
        list,
        &format!("{list}{}{}", bubble("iter"), bubble("user")),
        1,
    );
    let body = html.find("<body").expect("<body>");
    let open = body + html[body..].find('>').expect("<body>'s end") + 1;
    let html = format!("{}{STRIPES}{}", &html[..open], &html[open..]);
    html.replacen("</body>", &format!("{RECTS}</body>"), 1)
}

/// The bubbles' boxes in the page (left, top from the bottom, width, height), from Chrome's
/// `--dump-dom` after load.
fn rects(chrome: &str, profile: &Path, html: &Path) -> Vec<[u32; 4]> {
    let out = Command::new(chrome)
        .args([
            "--headless=new",
            "--use-mock-keychain",
            "--password-store=basic",
            "--disable-gpu",
            "--hide-scrollbars",
            "--no-first-run",
            "--no-default-browser-check",
            "--force-prefers-reduced-motion",
            "--force-device-scale-factor=1",
            "--window-size=1280,900",
            "--dump-dom",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("file://{}", html.display()))
        .output()
        .expect("Chrome dumps the page");
    let dom = String::from_utf8_lossy(&out.stdout);
    let at = dom
        .find("data-rects=\"")
        .expect("the bubbles' boxes in the dump")
        + 12;
    let value = &dom[at..at + dom[at..].find('"').expect("the attribute's end")];
    value
        .split(';')
        .filter(|r| !r.is_empty())
        .map(|r| {
            let n: Vec<u32> = r.split(',').map(|x| x.parse().expect("a number")).collect();
            [n[0], n[1], n[2], n[3]]
        })
        .collect()
}

/// A decoded PNG: width, height and the grey level of each pixel (8-bit RGB or RGBA,
/// not interlaced, as Chrome writes them).
struct Grey {
    width: usize,
    height: usize,
    level: Vec<f64>,
}

fn decode(png: &[u8]) -> Grey {
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "a PNG");
    let (mut at, mut idat) = (8, Vec::new());
    let (mut width, mut height, mut channels) = (0, 0, 0);
    while at + 8 <= png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = &png[at + 4..at + 8];
        let data = &png[at + 8..at + 8 + len];
        match kind {
            b"IHDR" => {
                width = u32::from_be_bytes(data[0..4].try_into().unwrap()) as usize;
                height = u32::from_be_bytes(data[4..8].try_into().unwrap()) as usize;
                assert_eq!(data[8], 8, "8 bits a channel");
                channels = match data[9] {
                    2 => 3,
                    6 => 4,
                    c => panic!("colour type {c}"),
                };
                assert_eq!(data[12], 0, "not interlaced");
            }
            b"IDAT" => idat.extend_from_slice(data),
            _ => {}
        }
        at += 12 + len;
    }
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&idat[..])
        .read_to_end(&mut raw)
        .expect("the pixels inflate");
    let stride = width * channels;
    let mut prev = vec![0u8; stride];
    let mut level = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let mut cur = row[1..].to_vec();
        for i in 0..stride {
            let a = if i >= channels { cur[i - channels] } else { 0 };
            let b = prev[i];
            let c = if i >= channels { prev[i - channels] } else { 0 };
            let add = match row[0] {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = (
                        (p - i16::from(a)).abs(),
                        (p - i16::from(b)).abs(),
                        (p - i16::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                f => panic!("filter {f}"),
            };
            cur[i] = cur[i].wrapping_add(add);
        }
        for px in cur.chunks(channels) {
            level.push(
                0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2]),
            );
        }
        prev = cur;
    }
    Grey {
        width,
        height,
        level,
    }
}

impl Grey {
    /// How much the grey level varies (its standard deviation) over columns `xs` of rows `ys`.
    fn spread(&self, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> f64 {
        let values: Vec<f64> = ys
            .filter(|y| *y < self.height)
            .flat_map(|y| xs.clone().filter(|x| *x < self.width).map(move |x| (x, y)))
            .map(|(x, y)| self.level[y * self.width + x])
            .collect();
        let n = values.len().max(1) as f64;
        let mean = values.iter().sum::<f64>() / n;
        (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt()
    }
}

#[test]
fn the_page_behind_a_bubble_reads_blurred() {
    let Some(value) = std::env::var_os(SHOTS) else {
        return;
    };
    if isolated_with(
        module_path!(),
        "the_page_behind_a_bubble_reads_blurred",
        None,
        &[],
    ) {
        return;
    }
    let out = target(&value);
    std::fs::create_dir_all(&out).expect("the shots folder");
    let home = PathBuf::from(std::env::var_os("HOME").expect("the scratch home"));
    let dir = home.join("blur");
    std::fs::create_dir_all(&dir).expect("the pages folder");
    let chrome = std::env::var(CHROME).unwrap_or_else(|_| DEFAULT_CHROME.into());
    let profile = home.join("chrome");
    let css = get("/style.css");
    assert_eq!(css.status, StatusCode::OK, "the stylesheet");
    let page = get("/projects");
    assert_eq!(page.status, StatusCode::OK, "/projects");
    let page = local(&page.body);
    let mut wrong = Vec::new();
    for (theme, sheet) in [("light", light(&css.body)), ("dark", dark(&css.body))] {
        let themed = dir.join(theme);
        std::fs::create_dir_all(&themed).expect("the theme's folder");
        std::fs::write(themed.join("style.css"), &sheet).expect("style.css");
        for (state, expanded) in [("collapsed", false), ("expanded", true)] {
            let name = format!("bubbles-{theme}-{state}");
            let html = themed.join(format!("{name}.html"));
            std::fs::write(&html, fixture(&page, expanded)).expect("the page");
            let png = out.join(format!("{name}.png"));
            if let Err(e) = shoot(&chrome, &profile, &html, &png) {
                wrong.push(e);
                continue;
            }
            let grey = decode(&std::fs::read(&png).expect("the shot"));
            let boxes = rects(&chrome, &profile, &html);
            if boxes.len() != 2 {
                wrong.push(format!("{name}: {} bubbles laid out, not 2", boxes.len()));
            }
            for (who, [x, up, w, h]) in ["iter", "user"].iter().zip(boxes) {
                let (x, w, h) = (x as usize, w as usize, h as usize);
                let y = grey.height.saturating_sub(up as usize);
                // its lower half: without voice.js the chat's tools sit on the first bubble's top
                let rows = y + h / 2..(y + h).saturating_sub(10);
                let inside = grey.spread(x + 10..(x + w).saturating_sub(10), rows.clone());
                let beside = grey.spread(8..200, rows);
                if beside < SHARP {
                    wrong.push(format!(
                        "{name}: beside the chat the stripes vary by {beside:.1}, not sharp"
                    ));
                }
                if inside > BLURRED {
                    wrong.push(format!(
                        "{name}, the {who} bubble at {x},{y} ({w}x{h}): the page behind it \
                         varies by {inside:.1} (beside it {beside:.1}): not blurred"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The fixture opens the chat and fills it as the check needs; the decoder reads a PNG.
#[test]
fn the_blur_fixture_and_decoder_read_right() {
    let page = "<html><body class=\"b\"><div id=\"voice\" class=\"voice\"><section \
                id=\"voice-chat\" class=\"voice-chat\" hidden=\"\"><ol class=\"voice-list\" \
                data-voice-list=\"\" aria-label=\"Conversation\"></ol></section></div></body></html>";
    for expanded in [false, true] {
        let html = fixture(page, expanded);
        assert!(html.contains("<div id=\"voice\" class=\"voice\" data-open=\"\">"));
        assert!(!html.contains("hidden"));
        assert_eq!(html.contains("data-expanded"), expanded);
        assert_eq!(html.matches("class=\"voice-bubble ").count(), 2);
        assert!(html.contains(&format!("<body class=\"b\">{STRIPES}")));
        assert!(html.contains(&format!("{RECTS}</body>")));
    }
    // a 2x1 RGB PNG, black then white, filter 1 (sub)
    let raw = [1u8, 0, 0, 0, 255, 255, 255];
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut z, &raw).unwrap();
    let idat = z.finish().unwrap();
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut c = (data.len() as u32).to_be_bytes().to_vec();
        c.extend_from_slice(kind);
        c.extend_from_slice(data);
        c.extend_from_slice(&[0; 4]);
        c
    };
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0]));
    png.extend(chunk(b"IDAT", &idat));
    png.extend(chunk(b"IEND", &[]));
    let g = decode(&png);
    assert_eq!((g.width, g.height), (2, 1));
    assert!(g.level[0] < 0.5 && (g.level[1] - 255.0).abs() < 0.5);
    assert!((g.spread(0..2, 0..1) - 127.5).abs() < 0.5);
}

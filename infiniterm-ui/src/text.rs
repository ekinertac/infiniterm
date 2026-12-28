//! Shaped text for the chrome: one call that shapes a string in one font
//! and colour and returns the line, since every label, badge and status
//! item is that. gpui shapes per call; the strings here are short.
use gpui::{point, App, Bounds, Font, Hsla, Pixels, ShapedLine, SharedString, TextRun, Window};

pub fn shape(window: &Window, text: &str, size: Pixels, font: &Font, color: Hsla) -> ShapedLine {
    window.text_system().shape_line(
        SharedString::from(text.to_string()),
        size,
        &[TextRun {
            len: text.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
        None,
    )
}

/// How much a run's colour is made more transparent to keep it apart from
/// the run before it (`separate_font_runs`): 0.5%, which no eye sees.
const FONT_RUN_NUDGE: f32 = 0.995;

/// Makes every run whose font differs from the run before it start a font
/// run of its own in gpui's shaper. Call it on a line's runs before
/// `shape_line`.
///
/// gpui 0.2.2's `layout_line` merges a run into the font run before it when
/// the colour, underline and strikethrough match, without comparing fonts: a
/// bold run after a normal run of the same colour was drawn in the normal
/// font, and a normal run after a bold one in bold. In a terminal, Claude
/// Code's bold sentences lost their weight and a selection inside one moved
/// the bold past it; a page's bold and an editor's italic words were hit the
/// same way (Ekin, 2026-12-29). Such a run's colour is made a hair more
/// transparent, which gpui counts as a change.
pub fn separate_font_runs(runs: &mut [TextRun]) {
    for i in 1..runs.len() {
        let (before, rest) = runs.split_at_mut(i);
        let (prev, run) = (&before[i - 1], &mut rest[0]);
        if run.font != prev.font
            && run.color == prev.color
            && run.underline == prev.underline
            && run.strikethrough == prev.strikethrough
        {
            run.color.a *= FONT_RUN_NUDGE;
        }
    }
}

/// Paints `text` inside `bounds`, vertically centred, `pad` from the left.
pub fn paint_in(
    window: &mut Window,
    cx: &mut App,
    line: &ShapedLine,
    bounds: Bounds<Pixels>,
    pad: Pixels,
) {
    let height = bounds.size.height;
    let _ = line.paint(
        point(bounds.origin.x + pad, bounds.origin.y),
        height,
        window,
        cx,
    );
}

/// The ellipsis the label rules cut with.
pub const ELLIPSIS: char = '\u{2026}';

/// Shortens `text` from the END until `measure` says it fits `room`, with an
/// ellipsis where it was cut. Returns `text` unchanged when it already fits.
///
/// The card labels ellipsise the HEAD by preference, because the last path
/// segment is what tells two cards apart. This is the fallback for a label
/// that has no head to give: an agent's session name is one long phrase with
/// no slash in it, and before this it simply ran off the card and over the
/// neighbours.
///
/// Binary search over the character boundaries, so a long label costs a
/// handful of shaping calls rather than one per character.
pub fn elide(text: &str, room: f32, measure: impl Fn(&str) -> f32) -> String {
    if measure(text) <= room || text.is_empty() {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |n: usize| -> String {
        let mut s: String = chars[..n].iter().collect();
        s.push(ELLIPSIS);
        s
    };
    // Nothing fits, not even one character and the ellipsis.
    if measure(&cut(0)) > room {
        return String::new();
    }
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&cut(mid)) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    cut(lo)
}

/// Shortens `text` from the START until `measure` says it fits `room`, with an
/// ellipsis where it was cut, so the end survives: a file name keeps its
/// extension. Returns `text` unchanged when it already fits, and nothing when
/// not even the ellipsis and one character fit.
pub fn elide_start(text: &str, room: f32, measure: impl Fn(&str) -> f32) -> String {
    if measure(text) <= room || text.is_empty() {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let keep = |n: usize| -> String {
        let mut s = String::from(ELLIPSIS);
        s.extend(chars[chars.len() - n..].iter());
        s
    };
    if measure(&keep(0)) > room {
        return String::new();
    }
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&keep(mid)) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    keep(lo)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The row from Ekin's screenshot: normal, bold, bold selected (another
    // colour), bold, normal. Each run whose font differs from the one before
    // and whose colour matches it is nudged, so gpui starts a font run there;
    // runs with the same font, or already a different colour, are left alone.
    #[test]
    fn a_font_change_in_one_colour_starts_its_own_font_run() {
        let normal = gpui::font("Menlo");
        let bold = Font {
            weight: gpui::FontWeight::BOLD,
            ..normal.clone()
        };
        let ink = gpui::hsla(0., 0., 0.9, 1.);
        let sel = gpui::hsla(0.1, 0.9, 0.5, 1.);
        let run = |font: &Font, color: Hsla| TextRun {
            len: 3,
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let mut runs = vec![
            run(&normal, ink),
            run(&bold, ink),
            run(&bold, sel),
            run(&bold, ink),
            run(&normal, ink),
            run(&normal, ink),
        ];
        separate_font_runs(&mut runs);
        let alpha: Vec<f32> = runs.iter().map(|r| r.color.a).collect();
        assert_eq!(alpha[0], 1.);
        assert!(alpha[1] < 1., "bold after normal in one colour");
        assert_eq!(alpha[2], 1., "a colour change already splits");
        assert_eq!(alpha[3], 1., "after the selection's colour");
        assert!(alpha[4] < 1., "normal after bold in one colour");
        assert_eq!(alpha[5], 1., "same font as before: left alone");
        for i in 1..runs.len() {
            let (a, b) = (&runs[i - 1], &runs[i]);
            assert!(
                a.font == b.font || a.color != b.color,
                "runs {} and {i}",
                i - 1
            );
        }
    }

    // A fake measure: every character is ten wide, so the arithmetic in the
    // test is the arithmetic a reader can do.
    fn measure(s: &str) -> f32 {
        s.chars().count() as f32 * 10.
    }

    #[test]
    fn elide_start_keeps_the_end() {
        assert_eq!(elide_start("scan", 100., measure), "scan");
        assert_eq!(
            elide_start("long_file_name.rs", 70., measure),
            "\u{2026}ame.rs"
        );
        assert_eq!(elide_start("scan", 5., measure), "");
    }

    #[test]
    fn what_fits_is_left_alone() {
        assert_eq!(elide("scan", 100., measure), "scan");
        assert_eq!(elide("scan", 40., measure), "scan");
        assert_eq!(elide("", 0., measure), "");
    }

    #[test]
    fn what_does_not_fit_is_cut_with_an_ellipsis() {
        // Room for five characters, one of which is the ellipsis.
        assert_eq!(elide("scan network", 50., measure), "scan…");
        assert_eq!(elide("scan network", 20., measure), "s…");
    }

    // A width that cannot hold even one character plus the ellipsis gets
    // nothing rather than a lone ellipsis pretending to be a label.
    #[test]
    fn a_hopeless_width_gets_nothing() {
        assert_eq!(elide("scan", 5., measure), "");
    }

    // Characters, never bytes: a cut inside a multi-byte character would
    // panic, and every one of these labels can hold one.
    #[test]
    fn it_cuts_on_characters() {
        assert_eq!(elide("◐ ağ taraması", 50., measure), "◐ ağ…");
    }
}

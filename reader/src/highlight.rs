// Highlights: which words, which ink, and what one key does to them.
// A word has one ink or none, and the newest wins. The book stores the name of an ink. Its color lives here, one shade per theme.

use crate::Theme;

/// Pastel highlighters, in the order H goes through them.
const INKS: [(&str, u32); 5] = [
    ("yellow", 0x00FF_F1A6),
    ("orange", 0x00FF_D2A6),
    ("purple", 0x00DC_C6F8),
    ("blue", 0x00BC_DCFA),
    ("green", 0x00C2_ECC2),
];

/// A span of bytes in the words. Those never change, so neither does this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub from: usize,
    pub to: usize,
    pub ink: usize,
}

impl Highlight {
    /// One line in the book, such as `yellow 13059-13120`.
    pub fn line(&self) -> String {
        format!("{} {}-{}", INKS[self.ink].0, self.from, self.to)
    }

    pub fn read(line: &str, words: &str) -> Option<Self> {
        let (name, span) = line.trim().split_once(' ')?;
        let (from, to) = span.split_once('-')?;
        let (from, to) = (from.parse().ok()?, to.parse().ok()?);
        let ink = INKS.iter().position(|(known, _)| *known == name)?;
        let fits = from < to && words.is_char_boundary(from) && words.is_char_boundary(to);
        fits.then_some(Self { from, to, ink })
    }
}

/// The ink on one letter, if any.
pub fn ink_at(highlights: &[Highlight], at: usize) -> Option<usize> {
    let one = highlights.iter().find(|one| one.from <= at && at < one.to)?;
    Some(one.ink)
}

/// An ink as it looks on the page. On black it sits behind white letters, so it is
/// dimmed. A dimmed pastel is mostly gray, because a pastel is mostly white, so some of
/// that white comes out first.
pub fn shade(ink: usize, theme: Theme) -> u32 {
    let color = INKS[ink].1;
    if theme == Theme::Light {
        return color;
    }
    let channels = [16, 8, 0].map(|shift| (color >> shift) & 255);
    let [r, g, b] = channels;
    let most = r.max(g).max(b);
    let white = r.min(g).min(b) * WHITE / 100;
    let [r, g, b] =
        channels.map(|channel| (channel - white) * most * DIM / ((most - white) * 255));
    r << 16 | g << 8 | b
}

/// Puts an ink on these words, or takes theirs off. Whatever was there gives way, and
/// keeps the words on either side. The newest is last.
pub fn lay(
    highlights: &[Highlight],
    from: usize,
    to: usize,
    ink: Option<usize>,
    words: &str,
) -> Vec<Highlight> {
    let mut all = Vec::with_capacity(highlights.len() + 2);
    for one in highlights {
        for (start, end) in [(one.from, one.to.min(from)), (one.from.max(to), one.to)] {
            if start >= end {
                continue;
            }
            // Beside another ink a leftover space closes the gap. Beside plain words it
            // would stick out.
            let cut = (start, end) != (one.from, one.to);
            let Some(bare) = trim(start, end, words) else {
                continue;
            };
            let (from, to) = if cut && ink.is_none() { bare } else { (start, end) };
            all.push(Highlight { from, to, ink: one.ink });
        }
    }
    if let Some(ink) = ink {
        let mut new = Highlight { from, to, ink };
        // Two of the same ink that touch are one.
        all.retain(|one| {
            let joins = one.ink == ink && (one.to == new.from || one.from == new.to);
            if joins {
                new.from = new.from.min(one.from);
                new.to = new.to.max(one.to);
            }
            !joins
        });
        all.push(new);
    }
    all
}

/// The same span without the spaces and italic marks at its ends. None if that is all
/// there was.
fn trim(from: usize, to: usize, words: &str) -> Option<(usize, usize)> {
    let text = &words[from..to];
    let from = from + text.len() - text.trim_start_matches(blank).len();
    let to = from + text.trim_matches(blank).len();
    (from < to).then_some((from, to))
}

fn blank(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{2039}' || ch == '\u{203a}'
}

/// How bright the strongest channel of an ink is on a black page.
const DIM: u32 = 116;
/// The percent of an ink's white that a black page takes out.
const WHITE: u32 = 68;

/// The next notch: every ink in its fixed order, then plain, then the first again.
fn next(ink: Option<usize>) -> Option<usize> {
    let after = ink.map_or(0, |ink| ink + 1);
    (after < INKS.len()).then_some(after)
}

/// One set of words going round the inks as H is pressed. It starts from the ink the
/// words already have, and plain is one more place on the ring.
pub struct Cycle {
    from: usize,
    to: usize,
    /// The highlights before the first press. Every stop is laid over these, so passing
    /// through an ink leaves nothing behind.
    before: Vec<Highlight>,
    ink: Option<usize>,
}

impl Cycle {
    /// Words that do not all share one ink count as plain, so they start at the first.
    pub fn on_words(from: usize, to: usize, words: &str, highlights: &[Highlight]) -> Option<Self> {
        // A drag often catches a space at the end. Ink should not.
        let (from, to) = trim(from, to, words)?;
        let ink = ink_at(highlights, from);
        let shared = words[from..to]
            .char_indices()
            .all(|(index, ch)| blank(ch) || ink_at(highlights, from + index) == ink);
        Some(Self {
            from,
            to,
            before: highlights.to_vec(),
            ink: ink.filter(|_| shared),
        })
    }

    /// The highlight at this byte, for a click without a selection.
    pub fn on_click(at: usize, words: &str, highlights: &[Highlight]) -> Option<Self> {
        let one = highlights
            .iter()
            .find(|one| one.from <= at && at < one.to)
            .or_else(|| highlights.iter().find(|one| one.to == at))?;
        Self::on_words(one.from, one.to, words, highlights)
    }

    pub fn touches(&self, from: usize, to: usize) -> bool {
        self.from < to && from < self.to
    }

    pub fn press(&mut self, words: &str, highlights: &mut Vec<Highlight>) {
        self.ink = next(self.ink);
        *highlights = lay(&self.before, self.from, self.to, self.ink, words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &str = "‹One› two three four five";

    fn on(text: &str) -> (usize, usize) {
        let from = WORDS.find(text).unwrap();
        (from, from + text.len())
    }

    fn ink(text: &str, ink: usize) -> Highlight {
        let (from, to) = on(text);
        Highlight { from, to, ink }
    }

    fn select(text: &str, all: &[Highlight]) -> Cycle {
        let (from, to) = on(text);
        Cycle::on_words(from, to, WORDS, all).unwrap()
    }

    /// The words under each highlight, in the order of the book.
    fn seen(all: &[Highlight]) -> Vec<(&str, usize)> {
        let mut all = all.to_vec();
        all.sort_by_key(|one| one.from);
        assert!(all.windows(2).all(|two| two[0].to <= two[1].from), "two overlap");
        all.iter().map(|one| (&WORDS[one.from..one.to], one.ink)).collect()
    }

    #[test]
    fn h_always_goes_to_the_next_place_on_the_ring() {
        let ring = [Some(0), Some(1), Some(2), Some(3), Some(4), None];
        for (place, start) in ring.into_iter().enumerate() {
            let before: Vec<_> = start.map(|index| ink("two", index)).into_iter().collect();
            // Selected with a stray space, and clicked when there is something to click.
            let click = Cycle::on_click(on("two").0 + 1, WORDS, &before);
            assert_eq!(click.is_some(), start.is_some());
            for mut cycle in [Some(select("two ", &before)), click].into_iter().flatten() {
                let mut all = before.clone();
                for step in 1..=12 {
                    cycle.press(WORDS, &mut all);
                    assert!(all.len() <= 1, "presses piled up");
                    assert_eq!(ink_at(&all, on("two").0), ring[(place + step) % 6]);
                }
                assert_eq!(all, before, "it did not come full circle");
            }
        }
    }

    #[test]
    fn a_new_ink_takes_its_words_and_the_old_one_keeps_the_rest() {
        // Part of a highlight moves on from the ink it has.
        let mut all = vec![ink("two three four", 0)];
        let mut cycle = select("three", &all);
        cycle.press(WORDS, &mut all);
        assert_eq!(seen(&all), [("two ", 0), ("three", 1), (" four", 0)]);
        for _ in 0..4 {
            cycle.press(WORDS, &mut all);
        }
        assert_eq!(seen(&all), [("two", 0), ("four", 0)], "part of it was erased");

        // Words that differ all start at the first ink.
        let mut all = vec![ink("two three", 3)];
        select("three four", &all).press(WORDS, &mut all);
        assert_eq!(seen(&all), [("two ", 3), ("three four", 0)]);
        select("‹One› two three four five", &all).press(WORDS, &mut all);
        assert_eq!(seen(&all), [("One› two three four five", 0)]);
    }

    #[test]
    fn passing_through_an_ink_does_not_swallow_its_neighbors() {
        let start = vec![ink("two ", 0), ink(" four", 1)];
        let mut all = start.clone();
        let mut cycle = select("three", &all);
        cycle.press(WORDS, &mut all);
        assert_eq!(seen(&all), [("two three", 0), (" four", 1)], "same ink joins");
        cycle.press(WORDS, &mut all);
        assert_eq!(seen(&all), [("two ", 0), ("three four", 1)]);
        for _ in 0..4 {
            cycle.press(WORDS, &mut all);
        }
        assert_eq!(seen(&all), seen(&start));
    }

    #[test]
    fn a_leftover_space_is_not_a_highlight() {
        let mut all = vec![ink("two three", 0)];
        for text in ["two", "three"] {
            let (from, to) = on(text);
            all = lay(&all, from, to, Some(3), WORDS);
        }
        assert_eq!(seen(&all), [("two", 3), ("three", 3)]);
        let (from, to) = on(" ");
        assert!(Cycle::on_words(from, to, WORDS, &all).is_none());
    }

    #[test]
    fn a_line_in_the_book_reads_back() {
        for index in 0..INKS.len() {
            let one = ink("‹One› two", index);
            assert_eq!(Highlight::read(&one.line(), WORDS), Some(one));
        }
        for bad in ["", "yellow", "mauve 1-5", "yellow 5-3", "yellow 1-6", "yellow 0-999"] {
            assert_eq!(Highlight::read(bad, WORDS), None, "{bad}");
        }
    }

    #[test]
    fn letters_read_well_on_every_ink() {
        let light = |color: u32| -> f64 {
            [(16, 0.2126), (8, 0.7152), (0, 0.0722)]
                .map(|(shift, weight)| {
                    let channel = ((color >> shift) & 255) as f64 / 255.0;
                    weight * channel.powf(2.2)
                })
                .iter()
                .sum()
        };
        for theme in [Theme::Dark, Theme::Light] {
            for index in 0..INKS.len() {
                let (one, two) = (light(shade(index, theme)), light(theme.ink()));
                let contrast = (one.max(two) + 0.05) / (one.min(two) + 0.05);
                assert!(contrast >= 4.5, "{} in {theme:?}: {contrast:.1}", INKS[index].0);
            }
        }
    }
}

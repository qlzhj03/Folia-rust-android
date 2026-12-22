// Grapheme-level lyric data: grapheme ranges, per-grapheme timing and word spans counted in graphemes.

use std::ops::Range;
use std::sync::OnceLock;

use folia_core::Line;
use icu_segmenter::{GraphemeClusterSegmenter, GraphemeClusterSegmenterBorrowed};

use crate::layout::segmenter;

/// The compiled-data grapheme segmenter is stateless, so one instance serves every line.
fn grapheme_segmenter() -> &'static GraphemeClusterSegmenterBorrowed<'static> {
    static SEGMENTER: OnceLock<GraphemeClusterSegmenterBorrowed<'static>> = OnceLock::new();
    SEGMENTER.get_or_init(GraphemeClusterSegmenter::new)
}

/// Byte ranges of the user-perceived characters of `text` (`splitLyricGraphemes`).
pub fn graphemes(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::with_capacity(text.chars().count());
    let mut previous = 0;
    for boundary in grapheme_segmenter().segment_str(text) {
        if boundary > previous {
            ranges.push(previous..boundary);
            previous = boundary;
        }
    }
    ranges
}

/// How many graphemes `text` holds, without materialising the ranges.
fn grapheme_count(text: &str) -> usize {
    let mut count = 0;
    let mut previous = 0;
    for boundary in grapheme_segmenter().segment_str(text) {
        if boundary > previous {
            count += 1;
            previous = boundary;
        }
    }
    count
}

/// When one grapheme is sung, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphemeTiming {
    pub start: f64,
    pub end: f64,
}

/// Per-grapheme timing of `line.text` (`buildLineGraphemeTimeline`): each timed word is found in the line and split
/// evenly over its graphemes; graphemes before a word take its start, ones no word covers take the last time reached.
pub fn grapheme_timeline(line: &Line) -> Vec<GraphemeTiming> {
    let ranges = graphemes(&line.text);
    if ranges.is_empty() {
        return Vec::new();
    }
    if line.words.is_empty() {
        return even(ranges.len(), line.start, line.end);
    }
    let count = ranges.len();
    // Every slot below `cursor` gets written; the untouched tail takes the last time reached.
    let mut timeline = vec![GraphemeTiming { start: line.start, end: line.start }; count];
    let mut cursor = 0;
    let mut last = line.start;
    for word in &line.words {
        let pieces = grapheme_count(&word.text);
        if pieces == 0 {
            continue;
        }
        let start = find(&line.text, &ranges, pieces, &word.text, cursor).unwrap_or(cursor);
        let end = (start + pieces).min(count);
        for slot in &mut timeline[cursor..start] {
            *slot = GraphemeTiming { start: word.start, end: word.start };
        }
        let unit = (word.end - word.start).max(0.0) / pieces as f64;
        // Only the first `end - start` graphemes fit on the line; a word past its end still moves the cursor.
        for offset in 0..end.saturating_sub(start) {
            let timing = GraphemeTiming {
                start: word.start + unit * offset as f64,
                end: if offset + 1 == pieces { word.end } else { word.start + unit * (offset + 1) as f64 },
            };
            timeline[start + offset] = timing;
            last = last.max(timing.end);
        }
        cursor = cursor.max(end);
    }
    for slot in &mut timeline[cursor..] {
        *slot = GraphemeTiming { start: last, end: last };
    }
    timeline
}

fn even(count: usize, start: f64, end: f64) -> Vec<GraphemeTiming> {
    let unit = (end - start).max(0.0) / count as f64;
    (0..count)
        .map(|index| GraphemeTiming {
            start: start + unit * index as f64,
            end: if index + 1 == count { end } else { start + unit * (index + 1) as f64 },
        })
        .collect()
}

/// First run of `len` line graphemes at or after `from` whose text is exactly `target`.
///
/// Grapheme ranges are contiguous, so a run whose text equals the word has the same grapheme count as the word.
fn find(text: &str, ranges: &[Range<usize>], len: usize, target: &str, from: usize) -> Option<usize> {
    if len > ranges.len() {
        return None;
    }
    (from..=ranges.len() - len).find(|&index| {
        let start = ranges[index].start;
        let end = ranges[index + len - 1].end;
        &text[start..end] == target
    })
}

/// One segmenter word of a line, as a grapheme range. `blank` is whitespace, punctuation or symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordSpan {
    pub start: usize,
    pub end: usize,
    pub blank: bool,
}

/// The line cut into words counted in graphemes (`segmentWords` over `Intl.Segmenter`'s word granularity).
pub fn word_spans(text: &str) -> Vec<WordSpan> {
    let mut spans = Vec::new();
    let mut previous = 0;
    let mut cursor = 0;
    for (boundary, kind) in segmenter().segment_str(text).iter_with_word_type() {
        let segment = &text[previous..boundary];
        previous = boundary;
        let length = grapheme_count(segment);
        if length == 0 {
            continue;
        }
        spans.push(WordSpan { start: cursor, end: cursor + length, blank: !kind.is_word_like() });
        cursor += length;
    }
    spans
}

#[cfg(test)]
mod equivalence {
    //! The allocation-lean implementations must reproduce the earlier per-grapheme results byte for byte.

    use std::ops::Range;

    use folia_core::{Line, Word};
    use icu_segmenter::GraphemeClusterSegmenter;

    use super::{GraphemeTiming, grapheme_timeline, graphemes};

    const CORPUS: [&str; 14] = [
        "",
        " ",
        "a",
        "夜色渐渐沉入窗外的街道",
        "👨‍👩‍👧‍👦 家的样子 🇨🇳",
        "e\u{0301}\u{0301}x",
        "한글 테스트",
        "ภาษาไทยทดสอบ",
        "don't stop — it's 2024/12/09 12:34",
        "Hello, world!",
        "……「引号」《书名》",
        "a\u{200d}b\ttab\nline",
        "\u{feff}zero width",
        "𝄞 音乐符号 𝄞",
    ];

    fn reference_graphemes(text: &str) -> Vec<Range<usize>> {
        let boundaries: Vec<usize> = GraphemeClusterSegmenter::new().segment_str(text).collect();
        boundaries.windows(2).map(|pair| pair[0]..pair[1]).filter(|range| !range.is_empty()).collect()
    }

    fn even(count: usize, start: f64, end: f64) -> Vec<GraphemeTiming> {
        let unit = (end - start).max(0.0) / count as f64;
        (0..count)
            .map(|index| GraphemeTiming {
                start: start + unit * index as f64,
                end: if index + 1 == count { end } else { start + unit * (index + 1) as f64 },
            })
            .collect()
    }

    fn reference_timeline(line: &Line) -> Vec<GraphemeTiming> {
        let ranges = reference_graphemes(&line.text);
        if ranges.is_empty() {
            return Vec::new();
        }
        if line.words.is_empty() {
            return even(ranges.len(), line.start, line.end);
        }
        let texts: Vec<&str> = ranges.iter().map(|range| &line.text[range.clone()]).collect();
        let mut timeline: Vec<Option<GraphemeTiming>> = vec![None; texts.len()];
        let mut cursor = 0;
        let mut last = line.start;
        for word in &line.words {
            let word_ranges = reference_graphemes(&word.text);
            if word_ranges.is_empty() {
                continue;
            }
            let pieces: Vec<&str> = word_ranges.iter().map(|range| &word.text[range.clone()]).collect();
            let start = (cursor..=texts.len().saturating_sub(pieces.len()))
                .find(|&index| index + pieces.len() <= texts.len() && texts[index..index + pieces.len()] == *pieces)
                .unwrap_or(cursor);
            let end = (start + pieces.len()).min(texts.len());
            for slot in timeline.iter_mut().take(start).skip(cursor) {
                *slot = Some(GraphemeTiming { start: word.start, end: word.start });
            }
            let timings = even(pieces.len(), word.start, word.end);
            for (offset, timing) in timings.iter().take(end.saturating_sub(start)).enumerate() {
                timeline[start + offset] = Some(*timing);
                last = last.max(timing.end);
            }
            cursor = cursor.max(end);
        }
        timeline.into_iter().map(|timing| timing.unwrap_or(GraphemeTiming { start: last, end: last })).collect()
    }

    fn line(text: &str, words: &[(&str, f64, f64)]) -> Line {
        Line {
            text: text.to_owned(),
            start: 1.0,
            end: 4.0,
            words: words.iter().map(|&(text, start, end)| Word { text: text.to_owned(), start, end }).collect(),
            ..Line::default()
        }
    }

    fn word_split(text: &str) -> Vec<(String, f64, f64)> {
        let chars: Vec<char> = text.chars().collect();
        let unit = 3.0 / chars.len().max(1) as f64;
        chars
            .iter()
            .enumerate()
            .map(|(index, _)| (chars[index].to_string(), 1.0 + unit * index as f64, 1.0 + unit * (index + 1) as f64))
            .collect()
    }

    #[test]
    fn graphemes_match_the_boundary_windows() {
        for text in CORPUS {
            assert_eq!(graphemes(text), reference_graphemes(text), "text {text:?}");
        }
    }

    #[test]
    fn timelines_match_the_slot_by_slot_builder() {
        for text in CORPUS {
            // No words, one word per grapheme, whitespace words, and words that are not in the line at all.
            let cases = [
                line(text, &[]),
                line(text, &word_split(text).iter().map(|(w, s, e)| (w.as_str(), *s, *e)).collect::<Vec<_>>()),
                line(text, &[(text, 1.0, 4.0)]),
                line(text, &[("missing", 1.5, 2.0), (text, 2.0, 3.0)]),
                line(text, &[("", 1.2, 1.4)]),
                line(text, &[("a", 1.0, 1.1), ("a", 1.2, 1.3), ("a", 1.4, 3.9)]),
            ];
            for case in cases {
                assert_eq!(grapheme_timeline(&case), reference_timeline(&case), "text {text:?} words {:?}", case.words);
            }
        }
    }

    #[test]
    fn timelines_keep_words_past_the_line_end_out_of_the_timeline() {
        let text = "ab";
        let case = line(text, &[("a", 1.0, 1.5), ("b", 1.5, 2.0), ("zzz", 2.0, 3.0)]);
        let timings = grapheme_timeline(&case);
        assert_eq!(timings.len(), 2);
        assert_eq!(timings, reference_timeline(&case));
    }
}

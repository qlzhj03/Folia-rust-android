//! CPU-side cost of the lyric pipeline, measured on the host in the same `release` profile the APK uses.
//!
//! Run with `cargo run --release -p folia-lyrics --example perf_lyrics`.
//! Everything here is pure CPU: no wgpu device, no Android, no JNI.

use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;

use folia_core::Line;
use folia_lyrics::{Format, grapheme_timeline, graphemes, layout_units, word_spans};

const CJK: [&str; 8] = [
    "夜色渐渐沉入窗外的街道",
    "我们沿着旧电车轨道走了很久",
    "风把纸灯吹得轻轻摇晃",
    "你说这座城市正在慢慢忘记我们",
    "雨落在霓虹灯下像碎掉的星星",
    "我把没说完的话留在了桥上",
    "远处的钟声敲过十二点以后",
    "所有声音都沉进了水面",
];

fn lrc(lines: usize) -> String {
    let mut s = String::from("[ti:示例歌曲]\n[ar:示例歌手]\n[al:示例专辑]\n");
    let mut t = 1.0_f64;
    for i in 0..lines {
        s.push_str(&format!("[{:02}:{:05.2}]{}\n", (t / 60.0) as u32, t % 60.0, CJK[i % CJK.len()]));
        t += 4.3;
    }
    s
}

fn enhanced_lrc(lines: usize) -> String {
    let mut s = String::from("[ti:示例歌曲]\n[ar:示例歌手]\n");
    let mut t = 1.0_f64;
    for i in 0..lines {
        s.push_str(&format!("[{:02}:{:05.2}]", (t / 60.0) as u32, t % 60.0));
        for ch in CJK[i % CJK.len()].chars() {
            s.push_str(&format!("<{:02}:{:06.3}>{}", (t / 60.0) as u32, t % 60.0, ch));
            t += 0.22;
        }
        s.push('\n');
        t += 1.2;
    }
    s
}

fn vtt(lines: usize) -> String {
    let mut s = String::from("WEBVTT\n\n");
    let mut t = 1.0_f64;
    for i in 0..lines {
        let m = (t / 60.0) as u32;
        let end = t + 3.1;
        s.push_str(&format!(
            "{:02}:{:06.3} --> {:02}:{:06.3}\n{}\n\n",
            m,
            t % 60.0,
            (end / 60.0) as u32,
            end % 60.0,
            CJK[i % CJK.len()]
        ));
        t += 4.3;
    }
    s
}

fn ttml(lines: usize) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tt xmlns=\"http://www.w3.org/ns/ttml\" \
         xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\" itunes:timing=\"Word\"><head></head><body><div>\n",
    );
    let mut t = 1.0_f64;
    for i in 0..lines {
        let begin = t;
        let end = t + 3.4;
        s.push_str(&format!("<p begin=\"{begin:.2}s\" end=\"{end:.2}s\" ttm:agent=\"v1\">"));
        let step = 3.4 / CJK[i % CJK.len()].chars().count() as f64;
        for (n, ch) in CJK[i % CJK.len()].chars().enumerate() {
            let sb = begin + step * n as f64;
            s.push_str(&format!("<span begin=\"{sb:.2}s\" end=\"{:.2}s\">{ch}</span>", sb + step));
        }
        s.push_str("</p>\n");
        t += 4.3;
    }
    s.push_str("</div></body></tt>\n");
    s
}

fn emoji_line() -> Line {
    Line {
        text: "👨‍👩‍👧‍👦 家的样子 🇨🇳 한글 테스트 e\u{0301}".to_owned(), start: 1.0, end: 4.0, ..Line::default()
    }
}

fn timed_line(text: &str) -> Line {
    let mut words = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let unit = 3.0 / chars.len() as f64;
    for (index, ch) in chars.iter().enumerate() {
        words.push(folia_core::Word {
            text: ch.to_string(),
            start: 1.0 + unit * index as f64,
            end: 1.0 + unit * (index + 1) as f64,
        });
    }
    Line { words, start: 1.0, end: 4.0, text: text.to_owned(), ..Line::default() }
}

struct Bench<'a, W: Write> {
    out: &'a mut W,
    rounds: u32,
}

impl<W: Write> Bench<'_, W> {
    fn run<T>(&mut self, name: &str, iters: u32, mut body: impl FnMut() -> T) -> io::Result<()> {
        for _ in 0..3 {
            black_box(body());
        }
        let mut samples = Vec::with_capacity(self.rounds as usize);
        for _ in 0..self.rounds {
            let start = Instant::now();
            for _ in 0..iters {
                black_box(body());
            }
            samples.push(start.elapsed().as_secs_f64() * 1e9 / f64::from(iters));
        }
        samples.sort_by(f64::total_cmp);
        let median = samples[samples.len() / 2];
        let best = samples[0];
        writeln!(self.out, "  {name:<30} median {median:>10.0} ns   best {best:>10.0} ns")?;
        self.out.flush()
    }
}

fn main() -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    let lrc_text = lrc(80);
    let enhanced = enhanced_lrc(80);
    let vtt_text = vtt(80);
    let ttml_text = ttml(80);
    writeln!(
        stdout,
        "input sizes: lrc {} B, enhanced {} B, vtt {} B, ttml {} B",
        lrc_text.len(),
        enhanced.len(),
        vtt_text.len(),
        ttml_text.len()
    )?;

    let mut bench = Bench { out: &mut stdout, rounds: 7 };

    writeln!(bench.out, "\n[detect + parse, one 80-line song = one song switch]")?;
    bench.run("detect(lrc)", 2000, || Format::detect(&lrc_text))?;
    bench.run("detect(ttml)", 2000, || Format::detect(&ttml_text))?;
    bench.run("parse lrc", 300, || folia_lyrics::parse(Format::Lrc, &lrc_text, "", ""))?;
    bench.run("parse enhanced lrc", 200, || folia_lyrics::parse(Format::EnhancedLrc, &enhanced, "", ""))?;
    bench.run("parse vtt", 300, || folia_lyrics::parse(Format::Vtt, &vtt_text, "", ""))?;
    bench.run("parse ttml", 150, || folia_lyrics::parse(Format::Ttml, &ttml_text, "", ""))?;

    let lyrics = folia_lyrics::parse(Format::Lrc, &lrc_text, "", "");
    let line = &lyrics.lines[4];
    let emoji = emoji_line();
    let timed = timed_line(CJK[3]);

    writeln!(bench.out, "\n[per-line grapheme work, {} lines in this song]", lyrics.lines.len())?;
    bench.run("graphemes(line, 12 cjk)", 100_000, || graphemes(&line.text))?;
    bench.run("graphemes(emoji/zwj)", 100_000, || graphemes(&emoji.text))?;
    bench.run("word_spans(line)", 50_000, || word_spans(&line.text))?;
    bench.run("word_spans(emoji/zwj)", 50_000, || word_spans(&emoji.text))?;
    bench.run("grapheme_timeline(line)", 50_000, || grapheme_timeline(&timed))?;
    bench.run("layout_units(line, true)", 50_000, || layout_units(&timed, true))?;

    writeln!(bench.out, "\n[what a style pays when it opens a song]")?;
    bench.run("timeline+spans over all lines", 40, || {
        let mut total = 0usize;
        for line in &lyrics.lines {
            total += grapheme_timeline(line).len();
            total += word_spans(&line.text).len();
            total += layout_units(line, true).len();
        }
        total
    })?;
    bench.run("graphemes over all lines", 200, || {
        let mut total = 0;
        for line in &lyrics.lines {
            total += graphemes(&line.text).len();
        }
        total
    })?;

    writeln!(bench.out, "\n[detect/parse cost per format, repeated to show the constant factor]")?;
    bench.run("detect(vtt)", 2000, || Format::detect(&vtt_text))?;
    bench.run("detect(enhanced)", 1000, || Format::detect(&enhanced))?;
    Ok(())
}

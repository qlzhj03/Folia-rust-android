//! Per-frame CPU cost of the 3D cover wall kernel (`daily_spatial`), measured on the host.
//!
//! Run with `cargo run --release -p folia-spatial --example perf_wall`.
//! `step` is the whole per-frame contract the JNI layer calls: viewport, queued commands,
//! springs/layout, projection into the flat frame ABI and the hit-test snapshot.

use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;

use folia_spatial::daily_spatial::{self, FLOATS};

struct Bench<'a, W: Write> {
    out: &'a mut W,
}

impl<W: Write> Bench<'_, W> {
    fn run<T>(&mut self, name: &str, iters: u32, mut body: impl FnMut() -> T) -> io::Result<()> {
        for _ in 0..5 {
            black_box(body());
        }
        let mut samples = Vec::with_capacity(7);
        for _ in 0..7 {
            let start = Instant::now();
            for _ in 0..iters {
                black_box(body());
            }
            samples.push(start.elapsed().as_secs_f64() * 1e9 / f64::from(iters));
        }
        samples.sort_by(f64::total_cmp);
        let median = samples[samples.len() / 2];
        let best = samples[0];
        let budget = median / 16_666_666.0 * 100.0;
        writeln!(
            self.out,
            "  {name:<34} median {median:>9.0} ns  best {best:>9.0} ns  {budget:>5.1}% of a 60 Hz frame"
        )?;
        self.out.flush()
    }
}

fn main() -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    let mut bench = Bench { out: &mut stdout };
    let mut out = vec![0.0_f32; FLOATS];

    for (w, h, label) in [(400.0_f32, 890.0_f32, "portrait 400x890"), (1024.0, 600.0, "landscape 1024x600")] {
        for count in [96_usize, 1024, 4096] {
            let id = daily_spatial::create();
            if !daily_spatial::command(id, 0, count as i32, 0., 0.) {
                continue;
            }
            // Settle every spring so the measurement is the steady-state frame, not the intro.
            for _ in 0..240 {
                daily_spatial::step(id, 1.0 / 60.0, w, h, &mut out);
            }
            writeln!(bench.out, "\n{label}, {count} songs, settled")?;
            bench.run("step(dt=0)", 400, || daily_spatial::step(id, 0.0, w, h, &mut out))?;
            bench.run("step(1/60 animating)", 400, || daily_spatial::step(id, 1.0 / 60.0, w, h, &mut out))?;
            writeln!(bench.out, "{label}, {count} songs, gestures")?;
            let mut t = 0.0_f32;
            bench.run("drag (op 4) + step", 400, || {
                t += 1.0;
                let ok = daily_spatial::command(id, 4, 0, 6.0 * t.sin(), 6.0 * t.cos());
                black_box(ok);
                daily_spatial::step(id, 1.0 / 60.0, w, h, &mut out)
            })?;
            bench.run("fling (op 5) + step", 400, || {
                t += 1.0;
                let ok = daily_spatial::command(id, 5, 0, 900.0 * t.sin(), 900.0 * t.cos());
                black_box(ok);
                daily_spatial::step(id, 1.0 / 60.0, w, h, &mut out)
            })?;
            bench.run("pinch (op 12) + step", 400, || {
                t += 1.0;
                let ok = daily_spatial::command(id, 12, 0, 1.0 + 0.002 * t.sin(), 0.);
                black_box(ok);
                daily_spatial::step(id, 1.0 / 60.0, w, h, &mut out)
            })?;
            bench.run("hit-test only", 2000, || daily_spatial::hit(id, 200.0, 400.0))?;
            let mode_ok = daily_spatial::command(id, 30, 1, 0., 0.);
            black_box(mode_ok);
            for _ in 0..240 {
                daily_spatial::step(id, 1.0 / 60.0, w, h, &mut out);
            }
            bench.run("step(1/60) other mode", 400, || daily_spatial::step(id, 1.0 / 60.0, w, h, &mut out))?;
            daily_spatial::release(id);
        }
    }
    Ok(())
}

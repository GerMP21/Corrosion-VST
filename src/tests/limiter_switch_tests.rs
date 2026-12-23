
use super::{BlockSetup, Corrosion, LIMITER_THRESHOLD};

const BLOCK: usize = 512;

fn block(mode: i32) -> BlockSetup {
    BlockSetup {
        sample_rate: 48_000,
        width: 1.0,
        limiter_mode: mode,
        limiter_threshold: LIMITER_THRESHOLD,
    }
}

/// Runs `blocks` blocks in `mode` through the plugin's limiter, the
/// input sample `i` given by `input(i)`, as `process_block` does (the
/// mode followed at each block's start).
fn run(
    plugin: &mut Corrosion,
    mode: i32,
    start: usize,
    blocks: usize,
    input: impl Fn(usize) -> f32,
) -> Vec<f32> {
    let mut out = Vec::new();
    for b in 0..blocks {
        plugin.follow_limiter_mode(mode);
        for i in 0..BLOCK {
            let x = input(start + b * BLOCK + i);
            out.push(plugin.limit_frame(x, x, &block(mode)).0);
        }
    }
    out
}

fn sine(i: usize) -> f32 {
    0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin()
}

/// Spec "Hard to Lookahead after a pause": after a second of silence in
/// Hard, switching back to Lookahead plays none of the tone the
/// Lookahead line held when it was last used.
#[test]
fn switching_back_to_lookahead_replays_no_old_audio() {
    let mut plugin = Corrosion::default();
    run(&mut plugin, 1, 0, 20, sine);
    run(&mut plugin, 0, 0, 94, |_| 0.0);
    let back = run(&mut plugin, 1, 0, 1, |_| 0.0);
    let worst = back[..48].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert_eq!(worst, 0.0, "the first 48 samples replayed audio at {worst}");
}

fn rms(xs: &[f32]) -> f32 {
    (xs.iter().map(|x| x * x).sum::<f32>() / xs.len() as f32).sqrt()
}

/// Spec "No dropout on the switch": a held tone keeps its level across
/// a Hard → Lookahead switch (2 ms before against 2 ms after, within
/// 3 dB), and the switch steps no further than the tone does.
#[test]
fn switching_to_lookahead_leaves_no_gap() {
    let mut plugin = Corrosion::default();
    let before = run(&mut plugin, 0, 0, 20, sine);
    let after = run(&mut plugin, 1, 20 * BLOCK, 4, sine);
    let db = 20.0 * (rms(&after[..96]) / rms(&before[before.len() - 96..])).log10();
    assert!(
        db.abs() <= 3.0,
        "the level moved {db:.2} dB over the switch"
    );
    let step = |xs: &[f32]| {
        xs.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let steady = step(&before[before.len() - 960..]);
    let mut joined = vec![before[before.len() - 1]];
    joined.extend_from_slice(&after[..960]);
    let switch = step(&joined);
    assert!(
        switch <= 1.5 * steady,
        "largest step {switch:.4} over the switch, {steady:.4} steady"
    );
}

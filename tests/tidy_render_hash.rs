//! Sound-neutral proof for `m10-m18-tidy-dead-code-and-docs` (and
//! `tidy-review-nits`): a render hash
//! of damaged, stereo friction and hit notes, compared by hand against a
//! clean worktree (hashes aren't portable across libm, so not asserted).
//! Run with `-- --ignored --nocapture`.

use corrosion::offline::{render_preset, OfflineNote};
use corrosion::presets::Preset;

fn hash(frames: &[(f32, f32)]) -> u64 {
    frames
        .iter()
        .flat_map(|&(l, r)| [l, r])
        .fold(0xcbf2_9ce4_8422_2325, |h, s| {
            (h ^ u64::from(s.to_bits())).wrapping_mul(0x0100_0000_01b3)
        })
}

#[test]
#[ignore]
fn print_tidy_render_hashes() {
    for (exciter, name) in [(1, "bow"), (2, "hand strike"), (4, "hard mallet")] {
        let mut preset = Preset::from_params("Tidy", &corrosion::CorrosionParams::default());
        preset.exciter = exciter;
        preset.damage = 6.0;
        preset.rust = 1.5;
        preset.width = 1.5;
        preset.extra.internal_rattle = 0.8;
        let notes = [
            OfflineNote::on(0, 48, 1.0),
            OfflineNote::on(2_400, 55, 0.8),
            OfflineNote::off(48_000, 48),
            OfflineNote::off(52_000, 55),
        ];
        let frames = render_preset(&preset, &notes, 48_000, 2.0);
        println!("HASH {name}: {:#018x}", hash(&frames));
    }

    // `tidy-review-nits`: a Specialty exciter (the ADSR), a Drone friction
    // note (the looping MSEG) and the post chain with every Space mode and
    // the quality modes (the `from_int` mappings).
    let base = || Preset::from_params("Tidy", &corrosion::CorrosionParams::default());
    let held = [OfflineNote::on(0, 48, 0.8), OfflineNote::off(72_000, 48)];
    for (exciter, name) in [
        (13, "pneumatic jet"),
        (14, "electromagnetic hum"),
        (16, "particle rain"),
    ] {
        let mut preset = base();
        preset.exciter = exciter;
        let frames = render_preset(&preset, &held, 48_000, 2.0);
        println!("HASH {name}: {:#018x}", hash(&frames));
    }
    for (exciter, name) in [(1, "bow drone"), (9, "stiff point drone")] {
        let mut preset = base();
        preset.exciter = exciter;
        preset.play_mode = 2; // Drone (`PlayMode::Drone`)
        let frames = render_preset(&preset, &held, 48_000, 2.0);
        println!("HASH {name}: {:#018x}", hash(&frames));
    }
    for space in 0..=4 {
        for quality in [0, 1, 2, 3, 7] {
            let mut preset = base();
            preset.exciter = 4;
            preset.extra.space_mode = space;
            preset.extra.space_amount = 0.6;
            preset.extra.spread_width = 0.7;
            preset.quality_mode = quality;
            let frames = render_preset(&preset, &held, 48_000, 2.0);
            println!(
                "HASH space {space} quality {quality}: {:#018x}",
                hash(&frames)
            );
        }
    }
}

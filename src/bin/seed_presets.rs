//! Factory preset seeder for Corrosion.
//!
//! `cargo run --release --bin seed_presets` writes the factory bank built by
//! `corrosion::presets::factory` to `presets/factory/`:
//! - the curated folders (`bass`, `lead`, `chords`, `drones`, `percussion`),
//! - `drums`, ten Kit-mode drum kits (`per-key-kits`),
//! - `experimental/<exciter>/<object>.corrosion-preset`, one per pair.
//!
//! Every preset is levelled by an offline render (a held middle C, 2 s,
//! through the plugin's output path) to the bank's target loudness and
//! checked against the quality floor; a drum kit's pads are levelled one by
//! one, each held alone on its key. The Output and seed of every preset are
//! written to `src/presets/factory/levels.rs`, so the library builds the same
//! bank without rendering.
//!
//! The run starts from those stored seeds and levels and changes only what
//! moved (`factory::reseed`), so on an unchanged tree it writes nothing, on
//! any platform. An experimental preset is re-drawn with another seed (up to
//! `MAX_SEED_TRIES`) when no level brings it to the floor; a curated preset
//! that fails stops the run, to be fixed by hand.
//!
//! `--check` prints what would change, writes nothing and exits with 1 if
//! anything would. `--redraw bow/taut_cable` re-draws that experimental
//! preset (repeatable).
//!
//! `--target` prints the median RMS of the curated presets at Output 0 dB,
//! from which `TARGET_RMS` was chosen, and writes nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use clap::Parser;
use corrosion::presets::factory::reseed::{
    knife_edge_warning, plan, redraw_order, Action, Measured, LEVEL_BAND_DB,
};
use corrosion::presets::factory::{
    curated_presets, drum_kits, experimental_entry, level, level_instability_db, level_pad,
    measure_floor, measure_floor_at, pad_alone, pad_off_db, stored_level, stored_pad_level,
    FactoryPreset, EXCITER_COUNT, MAX_SEED_TRIES, OBJECT_COUNT,
};
use corrosion::presets::PRESET_EXTENSION;
use corrosion::Object;

#[derive(Parser)]
struct Args {
    /// Print the curated presets' median RMS at Output 0 dB and exit.
    #[arg(long)]
    target: bool,
    /// Print what would change, write nothing, and exit with 1 if anything
    /// would.
    #[arg(long)]
    check: bool,
    /// Re-draw this experimental preset (`bow/taut_cable`). Repeatable.
    #[arg(long, value_name = "EXCITER/OBJECT")]
    redraw: Vec<String>,
}

/// A preset as it will be written, and what happened to it.
struct Levelled {
    entry: FactoryPreset,
    try_index: u32,
    /// What changed and why; empty when the stored draw and level stay.
    changes: Vec<String>,
    warning: Option<String>,
    result: Result<(), String>,
}

/// Measure `entry` (at its stored level) against a fresh levelling, and
/// return the measurements with the Output that levelling chose.
/// `always_stability` measures the instability even when nothing depends on
/// it, for the knife-edge warning.
fn measure(entry: &FactoryPreset, always_stability: bool) -> (Measured, f32) {
    let mut fresh = entry.preset.clone();
    let relevelled = level(&mut fresh).check();
    let off_db = 20.0 * (entry.preset.output / fresh.output).log10();
    let needed = always_stability || off_db.abs() > LEVEL_BAND_DB;
    let measured = Measured {
        off_db,
        instability_db: if needed {
            level_instability_db(&entry.preset)
        } else {
            0.0
        },
        stored: measure_floor(&entry.preset).check(),
        relevelled,
    };
    (measured, fresh.output)
}

fn seed_curated(mut entry: FactoryPreset) -> Levelled {
    let mut changes = Vec::new();
    let mut result = Ok(());
    if let Some(stored) = stored_level(&entry.relative_path()) {
        entry.preset.output = stored.output;
        let (measured, output) = measure(&entry, false);
        match plan(&measured, false) {
            Action::Keep => {}
            Action::Relevel(why) => {
                changes.push(format!("Output {} → {output}: {why}", stored.output));
                entry.preset.output = output;
            }
            Action::Redraw(why) => result = Err(why),
        }
    } else {
        result = level(&mut entry.preset).check();
        changes.push(format!("new, Output {}", entry.preset.output));
    }
    Levelled {
        entry,
        try_index: 0,
        changes,
        warning: None,
        result,
    }
}

fn seed_kit(mut entry: FactoryPreset) -> Levelled {
    let path = entry.relative_path();
    let mut changes = Vec::new();
    let mut failures = Vec::new();
    let mut keys = Vec::new();
    for pad in entry.preset.kit.iter_mut().flat_map(|kit| &mut kit.pads) {
        let stored = stored_pad_level(&path, pad.key);
        pad.level_db = stored.unwrap_or(pad.level_db);
        keys.push((pad.key, stored));
    }
    for (key, stored) in keys {
        if stored.is_some()
            && pad_off_db(&entry.preset, key).abs() <= LEVEL_BAND_DB
            && measure_floor_at(&pad_alone(&entry.preset, key), key)
                .check()
                .is_ok()
        {
            continue;
        }
        if let Err(why) = level_pad(&mut entry.preset, key).check() {
            failures.push(format!("pad {key}: {why}"));
        }
        let pad = entry.preset.kit.as_ref().and_then(|kit| kit.pad(key));
        let level_db = pad.map_or(0.0, |pad| pad.level_db);
        if stored != Some(level_db) {
            changes.push(match stored {
                Some(old) => format!("pad {key} {old} → {level_db} dB"),
                None => format!("pad {key} new, {level_db} dB"),
            });
        }
    }
    Levelled {
        entry,
        try_index: 0,
        changes,
        warning: None,
        result: if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        },
    }
}

fn seed_experimental(exciter: i32, object: Object, redraws: &[String]) -> Levelled {
    let path = experimental_entry(exciter, object, 0).relative_path();
    let stored = stored_level(&path);
    let mut reason = String::from("new");
    if let Some(stored) = stored {
        let mut entry = experimental_entry(exciter, object, stored.try_index);
        entry.preset.output = stored.output;
        let (measured, output) = measure(&entry, true);
        let mut changes = Vec::new();
        match plan(&measured, redraws.contains(&path)) {
            Action::Redraw(why) => reason = why,
            action => {
                if let Action::Relevel(why) = action {
                    changes.push(format!("Output {} → {output}: {why}", stored.output));
                    entry.preset.output = output;
                }
                return Levelled {
                    entry,
                    try_index: stored.try_index,
                    changes,
                    warning: knife_edge_warning(measured.instability_db),
                    result: Ok(()),
                };
            }
        }
    }
    let mut last = None;
    for try_index in redraw_order(stored.map(|s| s.try_index), MAX_SEED_TRIES) {
        let mut entry = experimental_entry(exciter, object, try_index);
        let result = level(&mut entry.preset).check().and_then(|()| {
            knife_edge_warning(level_instability_db(&entry.preset)).map_or(Ok(()), Err)
        });
        let done = result.is_ok();
        let from = stored.map_or(String::new(), |s| format!("try {} → ", s.try_index));
        last = Some(Levelled {
            changes: vec![format!(
                "{from}try {try_index}, Output {}: {reason}",
                entry.preset.output
            )],
            entry,
            try_index,
            warning: None,
            result,
        });
        if done {
            break;
        }
    }
    last.expect("at least one try")
}

/// Run `jobs` on all cores, keeping their order.
fn parallel<T: Sync, R: Send>(jobs: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let mut results: Vec<(usize, R)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(job) = jobs.get(i) else {
                            return done;
                        };
                        done.push((i, f(job)));
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("levelling thread"))
            .collect()
    });
    results.sort_by_key(|r| r.0);
    results.into_iter().map(|r| r.1).collect()
}

fn print_target() {
    let mut levels: Vec<(f32, String)> = parallel(&curated_presets(), |entry| {
        let mut entry = entry.clone();
        entry.preset.output = 1.0;
        (measure_floor(&entry.preset).rms, entry.relative_path())
    });
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (rms, path) in &levels {
        println!("{rms:.5}  {path}");
    }
    if !levels.is_empty() {
        let n = levels.len();
        let median = if n % 2 == 1 {
            levels[n / 2].0
        } else {
            0.5 * (levels[n / 2 - 1].0 + levels[n / 2].0)
        };
        println!("median RMS at Output 0 dB: {median:.5}");
    }
}

fn levels_source(levelled: &[Levelled]) -> String {
    let mut source = String::from(
        "//! Stored levels, written by `cargo run --release --bin seed_presets`.\n\
         //! Do not edit. (relative path, seed try, Output)\n\n\
         use super::StoredLevel;\n\n\
         // A measured level can look like a named constant (0.318 ≈ 1/π).\n\
         #[allow(clippy::approx_constant)]\n\
         #[rustfmt::skip]\n\
         const LEVELS: &[(&str, u32, f32)] = &[\n",
    );
    for l in levelled {
        source += &format!(
            "    (\"{}\", {}, {:?}),\n",
            l.entry.relative_path(),
            l.try_index,
            l.entry.preset.output
        );
    }
    source += "];\n\n\
        /// The stored level of the preset at `path` (relative to `presets/factory`).\n\
        pub(super) fn stored(path: &str) -> Option<StoredLevel> {\n    \
            LEVELS\n        \
                .iter()\n        \
                .find(|(p, _, _)| *p == path)\n        \
                .map(|&(_, try_index, output)| StoredLevel { try_index, output })\n\
        }\n\n\
        #[rustfmt::skip]\n\
        const PAD_LEVELS: &[(&str, u8, f32)] = &[\n";
    for l in levelled {
        if let Some(kit) = &l.entry.preset.kit {
            for pad in &kit.pads {
                source += &format!(
                    "    (\"{}\", {}, {:?}),\n",
                    l.entry.relative_path(),
                    pad.key,
                    pad.level_db
                );
            }
        }
    }
    source += "];\n\n\
        /// The stored level (dB) of the pad on `key` of the kit at `path`.\n\
        pub(super) fn stored_pad(path: &str, key: u8) -> Option<f32> {\n    \
            PAD_LEVELS\n        \
                .iter()\n        \
                .find(|(p, k, _)| *p == path && *k == key)\n        \
                .map(|&(_, _, level)| level)\n\
        }\n";
    source
}

/// The preset files under `dir`.
fn preset_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            files.extend(preset_files(&path)?);
        } else if path.extension().is_some_and(|e| e == PRESET_EXTENSION) {
            files.push(path);
        }
    }
    Ok(files)
}

/// Whether the file at `path` holds `text`, whatever its line endings (a
/// Windows checkout may have converted them).
fn holds(path: &Path, text: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|now| now.replace("\r\n", "\n") == text)
}

/// The relative path `name` stands for: `bow/taut_cable`, with or without
/// the folder and the extension.
fn experimental_path(name: &str) -> String {
    let name = name.trim_start_matches("experimental/");
    let name = name.trim_end_matches(&format!(".{PRESET_EXTENSION}"));
    format!("experimental/{name}.{PRESET_EXTENSION}")
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();
    if args.target {
        print_target();
        return Ok(());
    }
    let pairs: Vec<(i32, Object)> = (1..=EXCITER_COUNT)
        .flat_map(|e| (0..OBJECT_COUNT).map(move |o| (e, Object::from_int(o))))
        .collect();
    let redraws: Vec<String> = args.redraw.iter().map(|n| experimental_path(n)).collect();
    for redraw in &redraws {
        let known = |&(e, o): &(i32, Object)| experimental_entry(e, o, 0).relative_path();
        if !pairs.iter().any(|pair| known(pair) == *redraw) {
            eprintln!("No experimental preset {redraw}");
            std::process::exit(2);
        }
    }

    let mut levelled = parallel(&curated_presets(), |e| seed_curated(e.clone()));
    levelled.extend(parallel(&drum_kits(), |e| seed_kit(e.clone())));
    levelled.extend(parallel(&pairs, |&(e, o)| {
        seed_experimental(e, o, &redraws)
    }));

    let mut failures = Vec::new();
    for l in &levelled {
        let path = l.entry.relative_path();
        if let Some(warning) = &l.warning {
            println!("warning: {path}: {warning}");
        }
        if let Err(why) = &l.result {
            failures.push(format!("{path} (seed try {}): {why}", l.try_index));
        }
    }
    if !failures.is_empty() {
        eprintln!(
            "Presets below the quality floor, nothing written:\n  {}",
            failures.join("\n  ")
        );
        std::process::exit(1);
    }

    // Write only what differs, so an unchanged preset's file isn't touched.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("presets/factory");
    std::fs::create_dir_all(&dir)?;
    let mut changed = 0;
    let mut wanted = Vec::new();
    for l in &levelled {
        let file = l.entry.path_under(&dir);
        let json = serde_json::to_string_pretty(&l.entry.preset).map_err(std::io::Error::other)?;
        if !l.changes.is_empty() || !holds(&file, &json) {
            changed += 1;
            let why = if l.changes.is_empty() {
                "its definition changed, same level".into()
            } else {
                l.changes.join("; ")
            };
            println!("{}: {why}", l.entry.relative_path());
            if !args.check {
                l.entry.preset.save(&file)?;
            }
        }
        wanted.push(file);
    }
    for file in preset_files(&dir)? {
        if !wanted.contains(&file) {
            changed += 1;
            println!("{}: no longer in the bank", file.display());
            if !args.check {
                std::fs::remove_file(&file)?;
            }
        }
    }
    let levels = root.join("src/presets/factory/levels.rs");
    let source = levels_source(&levelled);
    let levels_differ = !holds(&levels, &source);
    if levels_differ && !args.check {
        std::fs::write(&levels, source)?;
    }

    let kept = levelled.len() - levelled.iter().filter(|l| !l.changes.is_empty()).count();
    println!("{kept} of {} presets keep their level", levelled.len());
    if changed == 0 && !levels_differ {
        println!("Nothing to change");
    } else if args.check {
        println!("{changed} preset files would change, levels.rs: {levels_differ}");
        std::process::exit(1);
    } else {
        println!("{changed} preset files changed, levels.rs: {levels_differ}");
    }
    Ok(())
}

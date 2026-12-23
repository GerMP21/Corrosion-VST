# Design: add-release-snap

## Context

See proposal.md for why. Current code (`dev`, 2026-11-26):
- `Voice::note_off` (`src/voice/mod.rs:1476-1484`) only marks the voice inactive and releases the force envelope; since `fix-inert-controls` the friction exciters keep running and the MSEG release (`MSEG::release`, `src/dsp/envelopes/mod.rs:236`, ramping from `release_level`) fades their force.
- While held, a friction exciter pushes the object with a one-signed (static) force component as well as the stick/slide texture, so the object sits deflected. The voice-mix DC blocker (`block-voice-mix-dc`, 10 Hz high-pass) removes that deflection from the output while held, so the held note sounds quiet. When the push goes, the object rings free from the deflection: the snap. A step in the static force is a broadband kick; the faster the push goes, the louder the ring.
- The numbers disagree by measuring point, and must be re-measured before anything else:
  - `reorganize-factory-presets` (design, "The failures came from the release") measured at the plugin output: default patch Plate + Corrugated Drag −48.1 → −17.6 dB (+30.5 dB), Pipe + Corrugated Drag +25.2 dB, Plate + Bow +16.9 dB; bank Bowed Cable Sub +15 dB, Bow · Taut Cable +37 dB.
  - `fix-inert-controls` (design, task 2.4) measured tail over held at the voice (`bow_release_db`, `src/voice/mod.rs:4357`, before the voice-mix DC blocker, so the held energy includes the deflection) and found −11.7 dB for Plate + Corrugated Drag at the default MSEG Release. Those figures can't be compared with the first set.
- The five friction exciters are Bow, Stiff Point Scrape, Heavy Grinding, Corrugated Drag and Tension Rise (`ExciterType::family`, `src/params.rs:958`). The backlog names the first, second and fourth as snapping; Tension Rise's tail is louder than its held note at long releases (+4.3 dB at MSEG Release 1 s) for a different reason (its tension keeps rising), and Heavy Grinding's static push is small.

## Goals / Non-Goals

**Goals:**
- One control that bounds the snap, with today's sound exactly reachable.
- The factory bank checks released notes, not only held ones.

**Non-Goals:**
- Changing MSEG Release's meaning, or the Hit and Specialty releases (C1's specialty release is `fix-specialty-adsr-release`).
- Removing the snap by default without the maintainer's say.

## Decisions

### 1. Separate the static push from the texture at note-off

At note-off the voice splits the friction force into a slow part (a one-pole low-pass of the force, about 20 Hz, tracked while held) and the rest. From note-off on, the rest follows the MSEG release as today; the slow part is withdrawn over an extra ease time `T = (1 − snap)² · T_max` with `T_max` around 1.5 s (a raised-cosine ramp, so it has no corner). At Release Snap 1, `T = 0` and the code path is skipped entirely, which gives bit-identity by construction (proved by render hashes, Decision 4).

*Alternatives:*
- **Lengthen MSEG Release for the slow part only by scaling MSEG Release:** couples two controls and still steps at short releases.
- **An output gain bound after note-off (a governor on the tail):** bounds the level but squashes the ring's shape and pumps; it treats the symptom.
- **Remove the voice-mix DC blocker's role:** the deflection would be audible as DC while held; rejected by `block-voice-mix-dc`.

`T_max` and the cutoff are set in task 1 so the Release Snap 0 bound (spec) holds on every object with margin; the first measurement may show that a ramp alone isn't enough on Taut Cable (a high-Q low mode). If so, stop and report before choosing a stronger mechanism.

### 2. Where the control lives

A host parameter `release_snap` (FloatParam 0–1, linear), drawn as a fader in the friction envelope (MSEG) panel next to MSEG Release, shown only for the friction family (`FIXED_CONTROLS` with `Family(Friction)`). It is read at note-off, like MSEG Release (a held note picks up the value it has when released). It joins `VoiceControls`, the kit pad's per-pad values (`KitPad` stores every voice parameter by ID) and the randomizer's friction parameters.

### 3. The default (decide by ear)

- **Recommended: 1.** Nothing moves: default patch, bank and old state render as today; the bank's new released-note bound is met by giving the offending presets a lower value.
- **Alternative: a bounded default (e.g. 0.5).** New instances and Init ease back; the migration then matters (state without the field gets 1). Under this choice the spec's "Older state keeps its snap" is unchanged, and a scenario "the default patch's friction notes are no more than 6 dB louder after note-off" is added to `friction-release`.

Task 1 renders A/B clips (Release Snap 1, 0.5, 0 on Bowed Cable Sub, Plate + Corrugated Drag, Stiff Point on Plate) for the maintainer; implementation of the default waits on that choice.

### 4. Proving "unchanged at 1"

A test-only switch `Voice::release_snap_enabled` (the pattern of `governor_enabled`) compares the new and old paths sample for sample on all 16 exciters; plus a one-off `print_48k_exciter_render_hashes` comparison against a clean worktree, recorded in Measurements.

### 5. Migrations

- Presets: `migrate_preset_json` (`src/presets/mod.rs`) inserts `release_snap: 1.0` when absent (schema stays "4", additive field).
- Projects: `Plugin::filter_state` (`src/lib.rs`) inserts the same when the state has parameters but no `release_snap` (the pattern of `migrate_host_diode_stage`; an empty state is left to the defaults).
- If the default is 1, both migrations are no-ops in effect but are still written, so a later default change can't silently move old state.

### 6. The bank

`src/presets/factory/measure.rs` gains a held-then-released render; the bank test asserts the released-note bound (spec). Curated friction presets that fail get a hand-chosen Release Snap; `experimental.rs` draws Release Snap in a range that passes (e.g. 0–0.6 for Bow, Stiff Point and Corrugated Drag on high-Q objects), redrawing on failure as it already does for the floor. The seeder rewrites every file (new field) and `levels.rs`.

## Risks / Trade-offs

- [The split misses objects whose deflection sits in a mode near 20 Hz] → measure the worst object in task 1; lower the cutoff or raise `T_max`; report if neither holds.
- [Presets voiced around the snap lose character] → only presets that fail the bound get a lower value; their before/after is listed in Measurements and the maintainer listens.
- [CPU: one more one-pole per friction voice] → negligible; checked within noise with `scripts/bench_ratios.py 5`.
- [The fix-inert-controls voice-level numbers mislead] → all bounds are measured at the plugin output.

## Migration Plan

Additive parameter; migrations above. Rollback is reverting the change and reseeding.

## Open Questions

- `T_max` and the low-pass cutoff (task 1 measurement; doesn't change the spec).

## Measurements

Base: `908d6de` on `dev` (2026-12-23), gnu, 48 kHz, C4, through the plugin's output path. The prototype is Decision 1 (`SnapEase` in `src/voice/mod.rs`), active only in tests; the ignored tests are at the end of `src/presets/factory/tests.rs`.

### Tasks 1.1 and 1.2: today's snap

- **Held 1 s, as the spec says, the snap doesn't show.** The last held second is the whole note, attack included, so no friction exciter on any object is more than 4.9 dB louder after note-off (Heavy Grinding on Coil Spring), and most are quieter. Plate with Corrugated Drag, +30.5 dB in the proposal, is −12.2 dB: BODY 0, the Env Amount blend and the 2 ms loop glide came in between.
- **Held 3 s, once the note has settled, it does.** The table compares the 0.5 s tail with the last held second, and the loudest 50 ms of the 2 s after note-off with the last 100 ms held, which is closer to what a player hears. Default patch: Bow up to +29.6 dB (Chain), Corrugated Drag up to +19.3 dB (I-Beam), Stiff Point only on Industrial Cog (+9.3 dB). Heavy Grinding and Tension Rise don't snap.
- **Bank, held 3 s, velocity 100.** Friction presets over 6 dB by either measure: Pipe Bow Lead, Bowed Spring Lead (+43.7 dB), Bowed Beam Lead, and the experimental Stiff Point on Coil Spring and Corrugated Drag on Plate, which Release Snap doesn't change. Held 2 s, tail over last second, velocity 100 or 127: also Bowed Cable Sub (+11.6 dB at 127), Cable Echo Pad and Bow on Taut Cable at the eased settings.
- **Presets that aren't friction also jump:** six experimental Felt Mallet presets by +22 to +35 dB, and three Pneumatic Jet ones by +9 to +12 dB. For Felt Mallet the likely cause is that a hit now rests on Env Amount's flat push until note-off (`scope-gesture-modifiers`), so letting go frees the object there too. Release Snap doesn't act on them, so "every non-kit preset within 6 dB" can't be met by this control.

Case is `default <exciter> <object>` (1 Bow, 9 Stiff Point, 10 Heavy Grinding, 11 Corrugated Drag, 12 Tension Rise) or a bank preset with its exciter; bank rows only when today's value is over 6 dB. Three values per cell are Release Snap 1, 0.5 and 0.

| Case | Held end dBFS | Tail/last second: 1, 0.5, 0 | Loudest 50 ms/last 100 ms: 1, 0.5, 0 |
|---|---|---|---|
| default 1 Pipe | -58.1 | +14.8 +0.3 -5.4 | +24.6 +4.7 -0.7 |
| default 1 Plate | -52.1 | +5.0 -8.1 -11.6 | +12.2 -1.4 -2.2 |
| default 1 Tank | -26.4 | -1.5 -1.7 -1.8 | +4.1 -0.1 -0.2 |
| default 1 Chain | -71.9 | +22.4 +6.7 -11.2 | +29.6 +8.8 -2.0 |
| default 1 IBeam | -51.2 | +11.2 -1.8 -4.8 | +21.2 +2.7 -0.4 |
| default 1 TautCable | -16.2 | +3.5 +4.6 +6.1 | +0.8 +1.7 +5.1 |
| default 1 CoilSpring | -64.5 | +15.9 +0.9 -7.3 | +25.6 +5.3 -1.3 |
| default 1 SheetMetal | -0.8 | -0.1 -0.0 -0.0 | -0.0 +0.0 +0.0 |
| default 1 IndustrialCog | -0.8 | -0.1 -0.1 -0.1 | -0.1 -0.0 -0.0 |
| default 9 Pipe | -5.0 | -11.5 -11.5 -11.5 | -2.2 -2.2 -2.2 |
| default 9 Plate | -1.0 | -1.1 -1.1 -1.1 | -0.1 -0.1 -0.1 |
| default 9 Tank | -19.5 | -10.6 -11.3 -11.3 | -1.7 -2.0 -2.0 |
| default 9 Chain | -2.1 | -6.6 -6.6 -6.6 | -0.0 -0.0 -0.0 |
| default 9 IBeam | -0.8 | -0.1 -0.1 -0.1 | +0.0 +0.0 +0.0 |
| default 9 TautCable | -5.2 | -11.4 -11.4 -11.4 | -2.1 -2.1 -2.1 |
| default 9 CoilSpring | -1.3 | -0.2 -0.2 -0.2 | -0.0 -0.0 -0.0 |
| default 9 SheetMetal | -0.7 | -0.1 -0.1 -0.1 | -0.0 -0.0 -0.0 |
| default 9 IndustrialCog | -33.2 | +3.9 -8.9 -10.0 | +9.3 -1.3 -1.9 |
| default 10 Pipe | -9.3 | +0.7 +0.7 +0.7 | +4.3 +4.3 +4.3 |
| default 10 Plate | -26.3 | -4.9 -4.9 -4.9 | +4.2 +4.2 +4.2 |
| default 10 Tank | -0.8 | -0.0 -0.0 -0.0 | +0.0 +0.0 +0.0 |
| default 10 Chain | -21.3 | -7.3 -7.3 -7.3 | -1.5 -1.4 -1.4 |
| default 10 IBeam | -1.8 | -1.4 -1.4 -1.4 | -0.5 -0.5 -0.5 |
| default 10 TautCable | -2.6 | +0.5 +0.5 +0.5 | +0.3 +0.3 +0.3 |
| default 10 CoilSpring | -9.1 | -4.4 -4.4 -4.4 | -0.9 -0.9 -0.9 |
| default 10 SheetMetal | -20.7 | -14.4 -13.4 -12.0 | -3.3 -3.3 -3.3 |
| default 10 IndustrialCog | -1.0 | -0.6 -0.6 -0.6 | -0.3 -0.3 -0.3 |
| default 11 Pipe | -41.1 | +2.6 -9.0 -11.0 | +9.5 -1.8 -2.2 |
| default 11 Plate | -20.7 | -11.4 -11.6 -11.6 | -2.1 -2.2 -2.2 |
| default 11 Tank | -24.8 | -1.4 -1.7 -1.8 | +4.2 -0.1 -0.2 |
| default 11 Chain | -49.7 | +2.3 -9.4 -11.6 | +9.3 -1.8 -2.2 |
| default 11 IBeam | -47.5 | +10.3 -2.7 -5.8 | +19.3 +1.4 -1.0 |
| default 11 TautCable | -3.6 | +3.2 +4.0 +4.6 | +0.5 +0.8 +1.4 |
| default 11 CoilSpring | -40.3 | -1.1 -6.9 -7.4 | +3.9 -1.8 -1.9 |
| default 11 SheetMetal | -0.8 | -0.1 -0.1 -0.0 | -0.0 -0.0 -0.0 |
| default 11 IndustrialCog | -0.8 | -0.1 -0.1 -0.1 | +0.1 +0.1 +0.1 |
| default 12 Pipe | -3.1 | +0.8 +0.8 +0.8 | +1.0 +1.0 +1.0 |
| default 12 Plate | -10.3 | -4.7 -4.7 -4.7 | +2.3 +2.3 +2.3 |
| default 12 Tank | -6.1 | +2.2 +2.2 +2.2 | +0.6 +0.6 +0.6 |
| default 12 Chain | -10.3 | -1.9 -1.9 -1.9 | +1.9 +1.9 +1.9 |
| default 12 IBeam | -7.1 | +0.2 +0.2 +0.2 | +3.8 +3.8 +3.8 |
| default 12 TautCable | -3.5 | -1.0 -1.0 -1.0 | -0.7 -0.7 -0.7 |
| default 12 CoilSpring | -4.3 | -3.8 -3.8 -3.8 | -0.6 -0.6 -0.6 |
| default 12 SheetMetal | -1.4 | +1.4 +1.4 +1.4 | +0.3 +0.3 +0.3 |
| default 12 IndustrialCog | -0.9 | -0.0 -0.0 -0.0 | +0.1 +0.1 +0.1 |
| lead/pipe_bow_lead.corrosion-preset [1] | -41.2 | +16.3 +1.5 -5.1 | +26.6 +6.5 -0.4 |
| lead/bowed_spring_lead.corrosion-preset [1] | -58.0 | +32.2 +16.5 -5.5 | +43.7 +23.0 +2.4 |
| lead/bowed_beam_lead.corrosion-preset [1] | -40.3 | +15.9 +1.0 -4.8 | +25.8 +5.8 -0.4 |
| experimental/felt_mallet/pipe.corrosion-preset [3] | -65.0 | +5.4 +5.4 +5.4 | +22.3 +22.3 +22.3 |
| experimental/felt_mallet/tank.corrosion-preset [3] | -39.1 | +12.9 +12.9 +12.9 | +22.4 +22.4 +22.4 |
| experimental/felt_mallet/chain.corrosion-preset [3] | -87.9 | +3.7 +3.7 +3.7 | +34.5 +34.5 +34.5 |
| experimental/felt_mallet/i_beam.corrosion-preset [3] | -49.5 | +22.2 +22.2 +22.2 | +29.4 +29.4 +29.4 |
| experimental/felt_mallet/taut_cable.corrosion-preset [3] | -54.2 | +21.9 +21.9 +21.9 | +31.3 +31.3 +31.3 |
| experimental/felt_mallet/coil_spring.corrosion-preset [3] | -66.5 | -11.8 -11.8 -11.8 | +29.7 +29.7 +29.7 |
| experimental/stiff_point_scrape/coil_spring.corrosion-preset [9] | -20.2 | +1.5 +1.5 +1.5 | +8.1 +8.1 +8.1 |
| experimental/corrugated_drag/plate.corrosion-preset [11] | -30.8 | +4.0 +4.2 +2.8 | +7.0 +7.5 +6.9 |
| experimental/pneumatic_jet/pipe.corrosion-preset [13] | -27.6 | +0.9 +0.9 +0.9 | +11.7 +11.7 +11.7 |
| experimental/pneumatic_jet/i_beam.corrosion-preset [13] | -25.1 | +1.5 +1.5 +1.5 | +9.1 +9.1 +9.1 |
| experimental/pneumatic_jet/coil_spring.corrosion-preset [13] | -24.1 | +2.8 +2.8 +2.8 | +10.4 +10.4 +10.4 |

### Task 1.3: the prototype against the spec's bound

Decision 1 with a 20 Hz cutoff and `T_max` 1.5 s removes the snap wherever there is one: at Release Snap 0 the loudest 50 ms after note-off is at most 2.4 dB over the held level (Bowed Spring Lead, from +43.7 dB), and under it on the default Pipe, Plate, Chain, I-Beam and Coil Spring. *As built (prototype):* the ease adds `slow · max(ramp − envelope/held envelope, 0)`, so it only ever holds the push longer than MSEG Release does.

**The bound and the monotonic sweep don't hold on Taut Cable.** Bow at 0 is +6.1 dB over the held second (today +3.5), Corrugated Drag +4.6 dB (today +3.2), and the tail gets louder as Release Snap falls. It isn't a snap: the cable's level grows for as long as something pushes it (held, the default Bow note climbs from −24 to −2 dBFS between 2 and 6 s, all of it at 263 Hz), so a longer push is more growth. No ramp avoids that; only a shorter one limits it. Heavy Grinding and Tension Rise also stay 0 to 5 dB over at 0, with nothing static to ease.

Loudest 50 ms after note-off over the last 100 ms held (dB), at Release Snap 0, by `T_max`:

| Case | 0 (today) | 0.1 s | 0.2 s | 0.3 s | 0.5 s | 1.5 s |
|---|---|---|---|---|---|---|
| Bow · Pipe | +24.6 | +24.9 | +17.4 | +8.9 | +1.8 | −0.7 |
| Bow · Chain | +29.6 | +29.9 | +22.3 | +13.6 | +4.3 | −2.0 |
| Bow · I-Beam | +21.2 | +21.5 | +13.9 | +5.8 | +0.9 | −0.4 |
| Bow · Coil Spring | +25.6 | +25.9 | +18.4 | +9.8 | +2.0 | −1.3 |
| Bow · Taut Cable | +0.8 | +0.7 | +1.1 | +1.5 | +2.1 | +5.1 |
| Corrugated Drag · I-Beam | +19.3 | +19.7 | +12.2 | +4.0 | −0.1 | −1.0 |
| Bowed Cable Sub | +0.5 | +0.8 | +1.0 | +1.1 | +1.6 | +3.5 |
| Pipe Bow Lead | +26.6 | +26.9 | +19.4 | +10.9 | +3.3 | −0.4 |
| Bowed Spring Lead | +43.7 | +44.0 | +36.5 | +27.8 | +18.3 | +2.4 |
| Bowed Beam Lead | +25.8 | +26.0 | +18.4 | +9.9 | +2.8 | −0.4 |

An ease no longer than the default MSEG Release (0.1 s) does nothing, because the ramp falls no later than the envelope.

**Stopped here for the maintainer** (task 1.3's rule). **Decided (2026-12-23):** default 1; the spec measures after a 3 s hold, leaves Taut Cable out of the bound and the sweep, and bounds only the friction presets in the bank; the Felt Mallet and Pneumatic Jet jumps go to `docs/BACKLOG.md`.

### As built

- **Release Snap scales the amount eased, not the ease's length (changes Decision 1).** With `T = (1 − snap)² · T_max` the sweep on Pipe wasn't monotonic (15.75 dB at 0.75, 14.85 at 1), and a ramp shorter than MSEG Release does nothing. Now a share `1 − snap²` of the slow push leaves over a fixed 1.5 s. Release Snap 0 is the same as in the prototype, so the clips the maintainer heard still hold.
- The value is read at note-on, not at note-off (Decision 2): MSEG Release already is.
- The kit pads' values are migrated too, in preset files. A host-saved kit pad without the field takes the parameter's default, also 1.
- Bit-identity at 1 is proved by the 16 exciter render hashes against a clean worktree of `908d6de` (all equal) and by a test that the ease's state is never touched at 1, not by a `release_snap_enabled` switch.
- The bank bound is a test in `tests.rs`; the seeder doesn't render the release, and levels don't move (they come from held notes).
- Experimental presets don't draw Release Snap; the only pair over the bound, Bow · Coil Spring, takes 0 (`RELEASE_EASED`).
- The clip plays the default Bow on Pipe, not on Taut Cable, which doesn't snap.
- No screenshot was retaken: they show Hand Strike, whose panel has no Snap fader.

Tail over the last held second (dB, C4, velocity 100, held 3 s) by Release Snap:

| Default patch | 0 | 0.25 | 0.5 | 0.75 | 0.9 | 1 |
|---|---|---|---|---|---|---|
| Bow · Pipe | −5.4 | −3.5 | +3.7 | +10.0 | +13.1 | +14.8 |
| Bow · Plate | −11.6 | −10.9 | −5.8 | +0.2 | +3.2 | +5.0 |
| Bow · Chain | −11.2 | −1.2 | +10.4 | +17.4 | +20.6 | +22.4 |
| Bow · I-Beam | −4.8 | −4.0 | +0.8 | +6.5 | +9.5 | +11.2 |
| Bow · Coil Spring | −7.3 | −4.6 | +4.2 | +10.9 | +14.1 | +15.9 |
| Bow · Taut Cable | +6.1 | +5.9 | +5.4 | +4.4 | +3.7 | +3.5 |
| Corrugated Drag · I-Beam | −5.8 | −5.2 | −0.3 | +5.6 | +8.5 | +10.3 |
| Stiff Point · Industrial Cog | −10.0 | −8.6 | −4.7 | −0.2 | +2.3 | +3.9 |

Bank presets now at Release Snap 0 (1 → 0, velocity 100 / 127):

| Preset | Velocity 100 | Velocity 127 |
|---|---|---|
| Bowed Cable Sub | +2.4 → +4.7 | +15.5 → −2.4 |
| Pipe Bow Lead | +16.3 → −5.1 | +24.2 → −4.9 |
| Bowed Spring Lead | +32.2 → −5.5 | +18.7 → −6.6 |
| Bowed Beam Lead | +15.9 → −4.8 | +23.2 → −4.7 |
| Bow · Coil Spring | +0.5 → −2.7 | +6.5 → −4.8 |

Of 511 clips three changed (the `exciter-presets/bow` clip and the singing-bowed-lead recipe's two), and three were added (514). Benchmarks, medians of 5: bent / plain 1.066× (bound 1.1), dynamics / static 1.395× (bound 1.6). These don't isolate the ease, which isn't run at 1.

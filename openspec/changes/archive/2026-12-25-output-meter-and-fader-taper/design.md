# Design

## Context

The signal path at the end of the plugin:

```
voices → … → diode stage → Output gain (0 to +40 dB) → limiter → host
               │                                   ▲          ▲
          red dot (DiodeMeter)                  before      after
```

- `process_block` (`src/lib.rs`) already holds both signals for each sample: `render_frame_unlimited` gives the one before the limiter, `limit_frame` the one after.
- The signal after the limiter never exceeds Analog Ceiling (0.966, −0.3 dBFS, by default). A meter of that signal alone sits at the top for any loud sound and says nothing about how far past it the sound is.
- `vfader_global` (`src/gui/editor/header.rs`) maps `min + share · (max − min)` for drawing, dragging and clicking. Width and Body are linear parameters, so only Output is wrong.

Where Output lands, computed from the two mappings:

| Level | Fader today | Output's taper |
|---|---|---|
| −20 dB | 0.1 % | 44 % |
| 0 dB | 1 % | 57 % |
| +6 dB | 2 % | 62 % |
| +20 dB (default) | 10 % | 76 % |
| +40 dB | 100 % | 100 % |

At UI Scale 75 % the track is about 59 points tall. Even with the taper, one point near 0 dB is about 2.3 dB, too coarse to set a level by hand.

## Goals / Non-Goals

**Goals:**

- The OUTPUT fader agrees with the parameter, the host and the Wiki.
- The player sees how loud the plugin is and when the output limiter cuts.
- Sound and layout don't move, and the audio thread stays free of locks and allocation.

**Non-Goals:**

- RMS or LUFS: the host has those. The backlog says "peak/RMS"; this narrows it to peak.
- Moving or changing the diode dot, or the limiter itself.

## Decisions

### D1. The fader uses the parameter's own mapping

`vfader_global` draws `unmodulated_normalized_value()` and sets `preview_plain(share)`, as `industrial_fader_text` already does for parameters drawn over their own range. The `min` and `max` arguments go. Width and Body are linear, so they don't move.

*Alternative:* a dB-linear fader. It would disagree with the host's automation lane.

### D2. The value goes under the fader

OUTPUT, WIDTH and BODY get their value in the accent colour under the track, as other controls have. OUTPUT reads in dB. The header must not grow: if the text doesn't fit under the track at every UI Scale, shorten the track rather than the header, and record it here.

The number is the control's setting, not the measured peak. There is room for one number, and nothing else shows the setting.

### D3. Shift-drag moves a header fader ten times finer

Dragging stays absolute (the fader goes to the pointer). With Shift held the fader moves from where it is by a tenth of the pointer's travel, about 0.2 dB per point near 0 dB. Pressing or releasing Shift mid-drag continues from the current value, without a jump. Only the header's faders get it.

### D4. What the meter measures

- **Bars:** the peak after the limiter, left and right, on a dB scale from −60 to 0 dBFS. This is what the host receives.
- **Red:** the output limiter is cutting: the signal before the limiter exceeds Analog Ceiling by more than 0.1 dB. The bars are `SAFETY_YELLOW` otherwise, and brighten from yellow to full red at 6 dB over, the diode dot's scale.

Comparing the peak before the limiter with the ceiling works the same in Hard and Lookahead. Comparing before with after wouldn't: Lookahead delays the signal by 48 samples.

*Alternative:* show the signal before the limiter, over 0 dB. Rejected: the bars would show a level that never leaves the plugin.

### D5. Where it goes

Two thin bars, one on each side of the OUTPUT track, inside the fader's existing cell. At rest they are dim, so the meter's place is visible in silence.

*Alternative:* a horizontal meter in the "CORROSION ENGINE" strip, which has far more room. Rejected as the first choice: it is at the other end of the window from the fader that fixes the level. If the bars turn out unreadable at UI Scale 50 %, stop and ask the maintainer with both rendered.

### D6. How it gets to the editor

`DiodeMeter` is one `AtomicU32` updated with `fetch_max` and cleared by the reader. The output meter is three of the same cell: left peak, right peak, and dB over the ceiling. Move that cell into a small shared type and build both meters on it; the diode meter's behaviour doesn't change.

`process_block` keeps the block's maxima in locals and publishes once per block. Nothing in the signal path reads them, so the output is bit-identical.

### D7. How it moves

Instant rise, then a fall of 20 dB per second, as the dot. The red falls the same way, so a one-sample overshoot stays visible. The editor asks for repaints only while a bar is above −60 dB or red. When the window opens, the editor discards what was published while it was closed.

### D8. Web app

The engine's `Report` gains three `f32` (24 → 36 bytes) and `apply_report` republishes them. Engine and editor ship together, so the format needs no version.

### D9. CUTOFF follows its taper too

Added when the change was applied: offered "apply the proposal" and "include CUTOFF as well", the maintainer answered "both".

Knobs now work in shares of their travel (`share_of`, `value_at_share`). A knob whose `min..max` is its parameter's whole range uses the parameter's own mapping. That changes only CUTOFF: every other knob's parameter is linear. The only other skewed parameter, Position Wander Rate, already had a fader that follows it.

## As built

- **Where the meter lives:** the shared cell, both meters and the per-block peak follower are in `src/dsp/meters.rs`; the bars are in `src/gui/editor/output_meter.rs`.
- **Red (D4):** the colour starts 40 % of the way from yellow to red as soon as the excess passes 0.1 dB, then goes to full red at 6 dB. From pure yellow, a cut of 1 dB would have been hard to tell from none.
- **Value text (D2):** it fits under the track at every UI Scale without shortening it. OUTPUT reads with one decimal ("+20.0 dB"), "-inf dB" at the bottom.
- **Shift (D3):** a Shift-click without a drag does nothing, so a fine drag that never moves doesn't jump to the pointer.

## Measurements

- **Tests on the old code:** the new fader tests failed in 6 cases (all OUTPUT's place, the values and Shift) and passed in 2 (WIDTH and BODY stay where they were; the cells have room).
- **Renders:** 48 output hashes (12 presets, Hard and Lookahead, Output ×1 and ×4) equal to a clean worktree of the base commit.
- **CPU** (medians of 5, base → change; this machine's noise is ±10–15 %): `plugin_output_path_sixteen_voices` 51.8 → 51.0 ms (0.98×), its Render twin 117.0 → 105.1 ms (0.90×), `voice_manager_sixteen_voices` 13.4 → 11.8 ms (0.88×, code this change doesn't touch). Nothing over 1.25×.
- **Look:** the header photographed in Chromium with the editor 540, 810 and 1080 px wide (50, 75 and 100 %), at rest, playing and limiting. The bars, their colours and the values read at all three; at 50 % rounding to whole pixels makes one bar a pixel wider than the other. D5's alternative wasn't needed.
- **Visual check against the old references:** 0.059–0.081 % of pixels differ, under the 0.2 % limit; the references were retaken anyway.
- **Report:** 24 → 36 bytes.
- **Not checked:** the editor in a DAW window.

## Risks / Trade-offs

- **The OUTPUT fader jumps on screen for everyone.** The sound doesn't, and the value under it says why. Troubleshooting mentions it.
- **Muscle memory:** the same mouse movement now changes the level by a different amount. That is the fix.
- **The bars are small** at low UI Scales. D5 has the fallback.
- **Four reference images and several Wiki screenshots change.** Check that only the header moved.
- **Real-time cost:** a few comparisons per sample. Measure it with `scripts/bench_baseline.py`.

## Open Questions

None. CUTOFF's taper was open here; D9 closes it.

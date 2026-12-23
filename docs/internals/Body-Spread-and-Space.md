# Body Spread and Space

The middle of the post chain: a small modal "body" that resonates under the sound, a mid/side stage that sets width and proximity, and the Space section (a room, a spring tank or an echo). All three are cheap, real-time-safe approximations; their names (FEM, HRTF) describe the intent, not the algorithm. For where they sit in the chain, see [Post Chain](Post-Chain).

```mermaid
flowchart LR
    in["L, R after the Lorenz drive"] --> sum["(L + R) / 2"] --> body["FemBodyResonator<br/>8 modes"] --> amt["× body_amount<br/>BODY / 5, 20 ms smoother"]
    in --> add(("+ to L and R"))
    amt --> add
    add --> spread["HrtfSpread<br/>delayed, filtered mid + side × (1 + w)"]
    spread --> mode{"Space Mode"}
    mode -->|"Off"| out["to the diode stage"]
    mode -->|"Factory"| fac["FactoryReverb on (L+R)/2, stereo tail"]
    mode -->|"Spring"| spr["SpringReverb, one per channel"]
    mode -->|"Echo"| echo["FactoryEcho, stereo"]
    fac --> wet(("dry + wet × Space Amount"))
    spr --> wet
    echo --> wet
    spread --> wet
    wet --> out
```

The same flow as a list (`PostProcessingChain::process`):

1. The body runs on the mono sum of the driven channels; its output times the smoothed BODY mix is added to both channels.
2. `HrtfSpread::process` rebuilds both channels from the delayed, filtered mid and the side scaled by `1 + w`, fading in from the dry input over Spread Width 0–0.05.
3. With Space Mode Off, the signal goes straight on. Otherwise the selected processor runs, and its wet output times the smoothed Space Amount is added to the full dry signal (it is not a dry/wet crossfade). For 20 ms after a mode change the outgoing processor runs too, crossfading out.

## The FEM body

`FemBodyResonator` (`src/dsp/post_processing/fem_body.rs`) is **not a finite-element model**: it is a bank of eight fixed two-pole resonators, a stand-in for the resonances of a chassis or cabinet the object sits in.

### Mode frequencies

The base frequencies are 220, 380, 550, 720, 890, 1060, 1230 and 1400 Hz. `update_mode_frequencies` scales them all by

`f = base × (0.7 + 0.6·material) / (0.5 + 1.0·volume)`

| Control | Parameter | Range, default | Effect |
|---|---|---|---|
| Material | Chassis Material | 0–1, 0.5 | ×0.7 to ×1.3 on frequency; also the decay and output gain below |
| Volume | Chassis Volume | 0–1, 0.5 | ÷0.5 to ÷1.5: a bigger chassis rings lower |

At the defaults the factor is exactly 1. The lowest mode is about 314 Hz at volume 0.2 and 169 Hz at 0.8 (`larger_chassis_moves_the_body_peak_lower_in_the_output`). Volume only retunes: it applies no gain of its own (`volume_applies_no_output_gain`), though lower modes ring with more resonant gain, so a larger chassis sounds slightly louder.

### The resonator

Per mode, every sample:

`y[n] = 0.05·x + (2 − ω² − d)·y[n−1] − (1 − d)·y[n−2]`, with `ω = 2π·f/fs`

- `1 − d` is the squared pole radius, and `d = 0.01 + 0.005·material + 0.002·i` per 48 kHz sample (mode `i` from 0). Higher modes and harder materials decay faster. At the default material the lowest mode's amplitude falls 60 dB in roughly 23 ms (derived from `d = 0.0125`): the body is a short, dense coloration, not a ringing tail.
- Each mode's state is clamped to ±10; the output is `Σ y_i·(0.8 + 0.4·material)/(i + 1)`, clamped to ±1. Both clamps are guards against a runaway mode, not the protection stage (the diode stage is that; see [Post-Chain](Post-Chain#traps)), but a loud input reaches them, so they shape it.
- The per-mode constants (`feedback = 2 − ω² − decay`, `feedback_delayed = 1 − decay`, `inv_index = 1/(i + 1)` and the material gain) are computed when Material, Volume or the rate change (`update_coefficients`), not per sample. They are computed in the order the per-sample code used, so the output is bit-identical to it (`precomputed_coefficients_match_the_per_sample_arithmetic`, at 44.1, 48 and 96 kHz).
- **Sample-rate rule.** `d` is converted with `rate::smoother(d, ratio)` and the input gain is `0.05·ratio²` (`ratio = 48 000/fs`), so the body has the same level and ring time at any rate (`body_sounds_the_same_at_any_sample_rate`: peak within 1 dB and ring time within 10 % at 44.1 and 96 kHz). Both are exactly the 48 kHz values at 48 kHz. See [Sample Rate Rule](Sample-Rate-Rule).

### The BODY mix

The header's BODY control (0–5, default 0) becomes `body_mix = BODY / 5` in `begin_block`. `PostProcessingChain` smooths it per sample (τ 20 ms; the first set after `new` or `reset` snaps). Chassis Volume and Material only tune the body; BODY alone sets its level, so at BODY 0 Chassis Volume changes nothing (`body_zero_ignores_chassis_volume`), and the body contribution scales linearly with the amount (`body_level_tracks_body_amount`).

**The body's ±1 clamp, and why BODY defaults to 0.** `FemBodyResonator::process` clamps each mode to ±10 and its summed output to ±1, a safety guard. The clamp comes before `body_mix`, so BODY scales a body that may already be clipped. A long-ringing note fed in hot (Pipe, I-Beam, Taut Cable struck at velocity 100 or more) holds the body at the clamp for seconds: on the old default note (BODY 2.62, Pipe C4) it sat there 86 %, 80 %, 71 %, 55 % and 21 % of each half second for the first 2.5 s. The clamped body is a near-square wave at constant level about 20 dB over the dry note, so the mix stops decaying (0.2 dB down at 1 s, against 6.4 dB with BODY 0) until the note falls under the clamp. Lowering BODY lowers that plateau with everything else rather than removing it (BODY 0.5 is still flat); only BODY 0, a quieter input or a faster-decaying object lets the note fade. `default-patch-decay` set the default patch to BODY 0 and Output +20 dB (the level the body used to add) rather than change the engine: 202 of the 214 factory presets have BODY > 0 and their sound includes the clamp, so the bank keeps it. The default note's decay is pinned by `the_default_note_decays_from_its_strike` (`src/tests/default_patch_tests.rs`).

**At BODY 0 the body rests.** While BODY and its smoothed value are both 0, the chain doesn't run the body at all and adds nothing (`body_zero_matches_no_body`). On the sample the smoothed value reaches 0 it clears the body's ringing (`body_resting`), so raising BODY again starts the body from rest, as a freshly reset one would (`raising_body_starts_from_rest`). Before, the body kept ringing on the signal at BODY 0 and came in with that state: on a held note the two differ by about −36 dB in the first 50 ms after BODY rises, and nobody hears the difference (judged by ear). Above 0 the output is bit-identical (`body_two_is_bit_identical_to_the_per_sample_body`).

## The HRTF spread

`HrtfSpread` (`src/dsp/post_processing/hrtf_spread.rs`) is named after head-related transfer functions but uses none: no HRIR convolution, no interaural time difference. It is a mid/side widener: Spread Width scales the side up, and the mid takes a little near-field colour.

Per frame, at every Width (the delay and the filters always run, so their state is current whenever Width leaves 0):

1. `mid = (L + R)/2`, `side = (L − R)/2`.
2. The mid is delayed by `floor(floor(fs·0.001)·width)` whole samples, up to 1 ms at full width. The **same** delayed mid feeds both channels, so it is not a time difference between the ears. No interpolation: moving Width steps the delay by whole samples.
3. Proximity filters on the delayed mid: `lpf = (1 − a)·lpf + a·mid`, `hpf = (1 − b)·hpf + b·(mid − lpf)`, with `a = 0.2` and `b = 0.5` at 48 kHz (a low-pass corner near 1.7 kHz), converted to the host rate with `rate::smoother` in `set_sample_rate` so the corners stay in hertz. At 48 kHz the coefficients are exactly 0.2/0.8 and 0.5/0.5, so the output is bit for bit what it was before the conversion.
4. `mid' = (lpf·(0.5 + 0.3p) + hpf·(0.3 + 0.2p)) / 0.65`, where `p` is Listener Proximity. The low-pass passes DC and the high-pass doesn't, so the mix's low-frequency gain is `0.5 + 0.3p`; dividing by its value at the default proximity, 0.65 (`MID_LEVEL`), keeps a mono bass note at its dry level there.
5. `side' = side·(1 + w)`, where `w` is Spread Width: 1 at 0, 1.5 at the default 0.5, 2 (+6 dB) at 1. `out_L = mid' + side'`, `out_R = mid' − side'`. There is no crossfeed.
6. Clamp to ±1.5 per channel, in the mono and the stereo path: a guard, not the protection stage ([Post-Chain](Post-Chain#traps)). A wide, loud mix can reach it.

Consequences, worked out from those formulas:

- **Raising Spread Width widens the image and never narrows it.** The side-to-mid ratio of stereo noise rises with every step of Width (`spread_width_never_narrows_the_image`), a pure side passes at exactly `1 + w` (`the_side_rises_with_width`), and a mono input stays mono (`spread_keeps_a_mono_input_mono`). A 100 Hz mono tone keeps its level within 1 dB across the range at the default proximity (`spread_keeps_the_mono_low_end_level`).
- **It can only scale the side that is there.** The voice mix reaching the stage is close to mono (on the default patch its side sits about 60 dB under its mid; on the bank's wider presets 15–50 dB), because the voices' stereo comes from the header WIDTH control. Spread doubles that side at most; most of a preset's width comes from WIDTH before the mix and Space after the stage.
- **Before 2026-12-05 the stage narrowed.** The side was scaled by `1 − w/2` and then crossfed by `0.3·w`, a net `(1 − w/2)·(1 − 0.6·w)` (0.53 at the default, 0.2 at 1), and the mid wasn't levelled, so a bass note dropped 3.75 dB as soon as Width left 0. Saved projects and automation can't get that sound back; the factory bank was re-levelled for the new stage.
- **Width fades in from 0.** The processed spread is not the input even at tiny Widths: its mid has the proximity tilt (and away from the default proximity, a low-end gain of `(0.5 + 0.3·p)/0.65`), so a hard switch at Width 0 would jump. Below 0.05 the stage returns `dry + (processed − dry) · fade`, with `fade` a smoothstep of `width / 0.05`; at 0 it is the input, at 0.05 and above it is the processed spread alone (no factory preset sits below 0.05). Width 0.001 is within 0.1 dB of Width 0 (`width_is_continuous_from_zero`), and coming back from 0 shows no burst of old delay or filter state (`leaving_width_zero_starts_from_current_state`; it used to peak 7.9 dB high). Width itself is still set once per block.
- **Proximity near Nyquist.** The converted filters keep their corners, but their response in the top bands still differs a little between rates, because the 48 kHz one-poles are warped there: at 96 kHz, 0.52 dB at 12.5 kHz and 0.99 dB at 16 kHz, under 0.25 dB below 10 kHz (before the conversion, 3.7 dB). See [Sample Rate Rule](Sample-Rate-Rule#where-the-rule-is-applied).
- **Buffer sizing.** `DELAY_CAPACITY` is 256 samples, which holds the 1 ms delay up to 192 kHz (192 samples) (`full_width_delay_is_one_millisecond_at_every_rate`).

## Space

### Mode selection and the wet mix

`SpaceMode` is Off, Factory, Spring or Echo (parameter values 0–3). `PostProcessingChain::process_space(mode, …)` runs one processor and returns its wet pair; the chain adds `wet × space_amount` to the dry signal.

**Space Amount** (0–1, default 0) goes through the same 20 ms one-pole as BODY (`space_amount`, `space_amount_target`, `space_amount_primed`), so automating it glides instead of stepping once per block; while it is static the smoothed value equals the target, so the output is bit-identical to an unsmoothed one.

**A Space Mode change crossfades and then clears.** Only the selected processor runs, to keep Space's CPU cost to one processor; the others would otherwise hold their tails forever. So when the mode changes, the old mode becomes `space_fading_out` and both run for 20 ms (`space_fade_length`, rate-converted), the new wet rising linearly from 0 and the old one falling to 0. When the fade ends, the old processor's buffers are cleared (`clear_space`: the processors' `reset`, which only fills preallocated buffers), so a mode selected again always starts from silence. Off counts as a mode whose wet is 0. A change during a fade clears the mode already fading out at once (it is under its fade gain anyway), so at most two processors ever run. The first mode set after `new()`/`reset()` snaps without a fade, so a preset or project loads without fading its room in. Clearing the Echo, the largest (about 338 k samples), in one go costs about 57 µs in the block where it happens (median, release build): about 0.5 % of a 512-sample block at 48 kHz, so it isn't spread over several blocks (`print_space_change_block_cost`).

Tests: `factory_re_entered_after_silence_starts_silent` (it came back at 0.15 RMS from silence), `switching_away_from_a_ringing_spring_fades_out` (no step larger than the tail's own; the old switch stepped 18 times larger), `echo_does_not_replay_old_repeats`, `space_amount_glides_after_the_first_set`, `the_first_space_amount_snaps`, and `space_mode_changes_are_alloc_free` in `tests/no_alloc.rs`.

### Factory room

`FactoryReverb` is a Schroeder reverb with a mono input (the chain feeds it `(L + R)/2`) and a stereo tail: two `RoomChannel`s, each four combs into two all-passes, the right one's delays all `STEREO_SPREAD_48K` = 48 samples (1 ms at 48 kHz, scaled with the rate and Size) longer than the left's. The left channel is exactly the room as it was when it was mono (`static_settings_are_bit_identical` still holds on it); the right decorrelates from it, Freeverb style. On an impulse the two tails correlate at 0.009 (the old room: 1), the wet level is the same within 0.02 dB and the right channel's 30 dB decay is 3 % longer (0.636 s against 0.617 s at the defaults), at every rate (`the_factory_room_tail_is_stereo`, `the_stereo_factory_room_keeps_level_and_decay`, `the_stereo_factory_decay_holds_at_every_rate`). The eight comb lengths are all distinct at every size (`factory_combs_stay_distinct_at_every_size`).

- **Four parallel combs**, delays `COMB_DELAYS_48K = [1553, 1657, 1789, 1913]` samples at 48 kHz (32–40 ms), mutually prime, times `size_scale = 0.5 + 1.5·size` (Factory Size 0–1, default 0.5 → 1.25) and `fs/48 000`. Feedback `(0.7 + 0.28·impedance)·(1 − 0.3·clutter)`: 0.49 to 0.98, about 0.76 at the defaults (Wall Impedance 0.5, Machinery Clutter 0.3). The comb outputs are averaged (×0.25).
- **Two series all-passes**, 200 and 300 samples at 48 kHz, coefficient 0.5, not scaled by size.
- Output × size. Below size 0.001 the reverb outputs 0 and doesn't advance.
- Each comb is a ring over its whole buffer: written at `comb_write` and read `comb_delays` samples back, so changing the length doesn't move what is stored. Size glides (see [Delay-length glides](#delay-length-glides)).
- Delays are always rebuilt from the 48 kHz constants (`update_delays`), never from the previous lengths, so repeated per-block updates can't compound (`factory_delays_stable_across_repeated_updates`). Decay time doesn't depend on the sample rate (`factory_decay_does_not_depend_on_the_sample_rate`).
- The comment on `COMB_DELAYS_48K` calls a scale of 1 "size 0.5's neutral scale"; the formula gives 1.25 at size 0.5 (1.0 at size 1/3).

### Spring tank

`SpringReverb` is one recirculating delay line with a one-pole "dispersion" low-pass in the loop. The chain runs one per channel (`spring_left`, `spring_right`), so each tail comes from its own input.

- Delay: `floor(0.08·fs) × (0.5 + tank)`: 40–120 ms (Spring Tank Size 0–1, default 0.5 → 80 ms).
- Loop: `state = state·(1 − c) + delayed·c`, then `write = input + state·(0.6 + 0.35·tension)` (Spring Tension: feedback 0.6–0.95).
- Dispersion coefficient `c = 0.5 + 0.4·s + (s − 0.5)·r`, with `r = 0.7` below 0.5 and 0.2 above (Spring Wire Stiffness `s`): 0.15 (dark) at 0, 0.7 at the default 0.5, 1.0 (passes everything) at 1. That is its 48 kHz value; `update_delay` (run with the parameters and the sample rate) converts it once with `rate::smoother` into `dispersion_coeff`, so the corner stays in hertz at every rate and the 48 kHz output is bit-identical to before (`spring_is_bit_identical_at_48k`). The first echo leaves the delay line before the filter; from the second on, each pass goes through it once.
- Output: the delay line's output times `tank × 0.7`, so the first echo arrives one full delay after the input (`spring_echo_arrives_after_full_delay`). Below tank 0.001 it outputs 0.
- The line is a ring over the whole buffer, written at `delay_index` and read `delay_length` back; Tank Size glides (below).

### Echo

`FactoryEcho` is a stereo feedback delay with a slow modulation, two independent lines (no ping-pong).

- **Delay** `(0.02 + 0.78·delay_time) × fs`: 20–800 ms (Delay Time default 0.25 → 215 ms).
- **Tempo sync.** When Sync Rate is at or above `SYNC_OFF_BELOW` (0.05) and the host reports a tempo, `sync_rate_to_delay_time` (`src/lib.rs`) picks one of `SYNC_DIVISIONS` (1/16 to 2/1), halves a division longer than 0.8 s until it fits (`fit_on_the_beat`: 1/1 at 120 BPM plays as 0.5 s) and converts it back to the 0–1 Delay Time scale.
- **Modulation.** Machinery Movement `m` (smoothed, τ 20 ms, `ECHO_MOVEMENT_SMOOTHING_SECONDS`) drives a sine LFO at `0.05 + 2·m` Hz with depth ±`10 %·m` of the delay. Unmodulated, the delay is rounded to a whole sample and read directly; modulated, it is read with 4-point Hermite interpolation, so the sweep glides instead of repeating or skipping samples (`echo_modulation_glides`, `unmodulated_echo_is_a_single_sample`). Smoothing the depth keeps a knob move from jumping the read head (`changing_machinery_movement_does_not_tick`).
- **High Frequency Damping** is a one-pole low-pass inside the loop, cutoff `20 000 × (1500/20 000)^amount` Hz (about 5.5 kHz at the default 0.5, 1.5 kHz at 1), coefficient from the cutoff in hertz so the tone is the same at every rate; bypassed at 0. Each repeat is darker than the last.
- **Levels.** Wet = filtered read × `ECHO_WET_GAIN` 0.7; the line is written with `input + wet × 0.45`, so each repeat is 0.315× (about −10 dB) of the last before damping. There is no feedback control.
- **Delay Time glides** (below): the read head follows the knob, or the synced division, instead of jumping to it.

### Delay-length glides

Echo Delay Time, Factory Size and Spring Tank Size set a delay length. Jumping a read head to a new position clicks: the signal there has a different phase, and a Size step is also a gain step. So each of the three follows its control through a glide, like a tape machine's varispeed:

- **The law.** Per sample, `current += clamp((target − current)·k, ±max)`, with `k` a 50 ms one-pole (`DELAY_GLIDE_SECONDS`, `delay_glide_coeff`, defined in seconds so it is the same at every rate). `max` caps the read head's speed at one sample per sample on the longest line it moves: the Echo's delay itself, the Spring's delay (`floor(0.08·fs)` samples per unit of Tank Size) and the longest Factory comb (1913 × 1.5 × `fs/48 000` per unit of Size). So the read head moves between standing still and twice real time: a pitch shift of at most an octave while it moves. Small moves take about 50 ms; a full Delay Time sweep (37 440 samples at 48 kHz) takes about 0.8 s under the cap, then 0.7 s more of the one-pole's tail.
- **Exact settling.** Within 1e-3 samples of the target (`DELAY_GLIDE_SNAP_SAMPLES`) the glide snaps to it, and the line reads its whole-sample delay through exactly the static code path, so a settled delay is bit-identical to one that never moved. The glide state is `f64` (`delay_current`, `size_current`, `tank_current`): in `f32` the one-pole's step near 29 000 samples falls under half an `f32` step a few samples short of the target and stalls there, never snapping.
- **Reading while it moves.** The Echo reads through its Hermite interpolator; the Factory combs and the Spring read with linear interpolation (`read_linear`; inside a feedback loop the difference only lasts as long as the glide). Size and Tank Size also scale the wet output, and that gain follows the glided value.
- **First value.** The first sample after `new()`, `reset()` (including the clear after a Space mode change) or a sample-rate change takes the target at once (`delay_primed`, `size_primed`, `tank_primed`), so a preset or project loads at its setting. Because `set_sample_rate` re-primes, the plugin must call it only when the rate changes, which it does; called every block, it made every automated change jump at the next block (`delay_time_automation_glides_through_the_plugin`, `size_automation_glides_through_the_plugin` check the glides through the plugin's own block setup).
- **Measured** (203 Hz sine; largest wet step in the second after a jump against the steady signal): Delay Time 0.25 → 0.75 went from 11.6× to under 2.5×; 1/8 → 1/4 at 120 BPM from 47×; Factory Size 0.2 → 0.8 and Tank Size 0.2 → 0.8 now stay within 2.5× of the larger steady state, before or after (1.4–1.9×; about 22× and 5× before). A full Delay Time sweep never moves the delay more than one sample per sample (`echo_read_speed_is_capped`), the delay settles exactly within 2 s (`echo_settles_to_the_exact_delay`), and static renders of each mode at 0.1 / 0.5 / 0.9 match stored hashes (`static_settings_are_bit_identical`). The tests use 203 Hz rather than 200 Hz because both echo jumps are whole numbers of 200 Hz cycles, which would hide a jump. `render_echo_glide_auditions` (ignored) writes WAVs of the glide and of a two-head crossfade for comparison.

### Buffer sizing for 192 kHz

Every delay is defined in time at 48 kHz and scaled by `fs / 48 000`. Buffers are boxed slices allocated in `new()` (never on the audio thread) and sized for `space::MAX_SAMPLE_RATE` = 192 kHz by `capacity_for(max_at_48k) = max × 4 + 8`:

| Buffer | Longest delay at 48 kHz | Capacity (samples) | Count |
|---|---|---|---|
| Factory comb (`COMB_CAPACITY`) | 1913 × 2 | 15 312 | 4 |
| Factory all-pass (`ALLPASS_CAPACITY`) | 300 | 1 208 | 2 |
| Spring (`SPRING_CAPACITY`) | 3840 × 1.5 | 23 048 | 2 (one per channel) |
| Echo (`ECHO_CAPACITY`) | 38 400 × 1.1 (0.8 s + 10 % modulation) | 168 968 | 2 |

About 1.8 MB of `f32` in all, the echo 1.35 MB of it. The clamps on the computed lengths are guards that never bind at supported rates; tests check the full delay at 48, 96 and 192 kHz (`echo_reaches_its_full_delay_at_every_rate`, `spring_delay_does_not_depend_on_the_sample_rate`).

## Traps

- **The Factory room takes a mono input.** Its tail is stereo, but a hard-panned source still fills both sides of the room equally: it reverberates the sum, as Freeverb does. Spring and Echo keep left and right apart from the input on.

*History:* the rate scaling of the Space section is explained in [its change](https://github.com/GerMP21/Corrosion-VST/tree/main/openspec/changes/archive/2026-11-08-h10-scale-space-effects-with-sample-rate); the echo interpolation and spread tidy-up in [this one](https://github.com/GerMP21/Corrosion-VST/tree/main/openspec/changes/archive/2026-11-09-m07-m08-interpolate-echo-and-tidy-spread).

## Source files

- [`src/dsp/post_processing/fem_body.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/dsp/post_processing/fem_body.rs): `FemBodyResonator`, the eight-mode body and its rate tests.
- [`src/dsp/post_processing/hrtf_spread.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/dsp/post_processing/hrtf_spread.rs): `HrtfSpread`, the mid/side widener with proximity filters.
- [`src/dsp/post_processing/space.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/dsp/post_processing/space.rs): `SpaceMode`, `MAX_SAMPLE_RATE`, `FactoryReverb`, `SpringReverb`, `FactoryEcho` and their tests.
- [`src/dsp/post_processing/post_chain.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/dsp/post_processing/post_chain.rs): the BODY mix, Space routing and the routing tests.
- [`src/dsp/utils/rate.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/dsp/utils/rate.rs): `ratio` and `smoother`, used by the body.
- [`src/lib.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/lib.rs): `body_mix`, `sync_rate_to_delay_time` and `fit_on_the_beat`.

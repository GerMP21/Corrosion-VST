# Envelopes and Modulation

Every exciter's force is multiplied by a force envelope, and which envelope depends on the exciter's family: a one-shot AR for struck models, a linear ADSR for the specialty models, a six-stage looping MSEG for the friction models. The six Gesture Modifiers shape all three with the same laws. The envelope shapes how hard the exciter pushes, not the output level: the object answers that push and rings on after it ends.

The same envelope also moves the strike point (Position Envelope), and a slow sine moves it too (Position Wander). That is all the modulation there is in the engine: there is no LFO, no modulation matrix and no tempo sync on any of these. The only tempo-synced thing in Corrosion is the Echo's Sync in the post chain ([Body, Spread and Space](Body-Spread-and-Space)).

## Which family gets which envelope

`Voice::configure_envelope` runs at note-on and picks by `ExciterType::family()` ([Exciters](Exciters#families-and-their-envelopes)):

```mermaid
flowchart TD
    N["note-on"] --> F{"ExciterFamily"}
    F -- Hit --> A["One-shot AR<br/>Attack, Release<br/>(OneShotEnvelopePhase)"]
    F -- Specialty --> D["Linear ADSR<br/>Attack, Decay, Sustain, Release<br/>(AdsrPhase)"]
    F -- Friction --> M["MSEG, 6 stages, loopable<br/>(dsp::envelopes::MSEG)"]
    G["the six Gesture Modifiers<br/>(EnvShape for AR and ADSR)"] --> A
    G --> D
    G --> M
    A --> O["envelope level 0..1"]
    D --> O
    M --> O
    O --> X["× exciter force"]
    O --> P["× Position Envelope → strike point"]
```

The same, as a table:

| Family | Envelope | Lives in | Host controls |
|---|---|---|---|
| Hit | one-shot AR | fields on `Voice` (`one_shot_*`, `env_shape`) | Attack (`env_attack`, 0.001–2 s, 0.05), Release (`env_release`, 0.01–5 s, 0.5), and the Gesture Modifiers |
| Specialty | linear ADSR | fields on `Voice` (`adsr_*`, `env_shape`) | Attack, Decay (`env_decay`, 0.01–5 s, 0.3), Sustain (`env_sustain`, 0–1, 0.7), Release, and the Gesture Modifiers |
| Friction | `MSEG` | `src/dsp/envelopes/mod.rs` | Onset Time and Level, MSEG Attack, Hold, MSEG Decay, MSEG Sustain, MSEG Release, Release Snap ([its own ease](Friction-Exciters#release-snap), outside the MSEG), Loop, Start, End, and the Gesture Modifiers |

Attack and Release are shared by the Hit and Specialty families. The envelopes are plain fields and a struct inside each `Voice`, rebuilt at note-on without allocating. All three advance once per sample in `Voice::process_force_envelope`. Their times are seconds at any host rate: the MSEG caches its step `1 / rate` in `set_sample_rate`, which the voice calls when it builds a friction note's MSEG and again in `Voice::set_rate` if the host rate changes while it plays (`mseg_times_its_stages_in_seconds_at_96_khz`).

## The Gesture Modifiers on the AR and the ADSR: `EnvShape`

The AR and the ADSR read the six Gesture Modifiers through `EnvShape`, built at note-on in `configure_envelope` with the MSEG's laws (`vs = 0.5 + 0.5·velocity`): the AR's peak `p = 0.5 + 0.5·vtp`, a time scale `ts = global · (1 − vtt·(1 − vs))` on every stage's step, a gain `(1 − vtl) + vtl·vs`, Env Amount `a`, and Curve. Each sample the envelope's own (linear) level is bent by Curve, blended with a flat gate `g` as `shaped = a·level + (1 − a)·g`, and output as `clamp(shaped · gain, 0, 1)`. `g` rises with the attack, then stays 1 while the key is held. Release ramps from the shaped level at note-off (`env_last_shaped`), so the flat share fades with the envelope.

**Neutral values.** At Env Amount 1, Vel To Peak 1, Global Time 1, Vel To Level 0, Vel To Time 0 and Curve 0 every operation is an exact identity (`x·1`, `x + 0`, a straight segment returns the level untouched), so the AR and the ADSR are bit-identical to the envelopes from before the modifiers reached them. `neutral_modifiers_leave_the_ad_bit_identical` and `..._adsr_...` compare against in-test copies of those envelopes, at three velocities and with note-offs in every stage. Old presets and projects load at these values ([Presets and Migrations](Presets-and-Migrations)).

**The ADSR's peak is relative to Sustain.** `EnvShape::adsr_peak` gives `1 − (1 − S)·(1 − vtp)`: Sustain at Vel To Peak 0 (no overshoot, so no Decay), 1.0 at 1, 0.85 at the defaults (Vel To Peak 0.5, Sustain 0.7). Why not the AR's law: its default peak, 0.75, sat on the default Sustain, 0.7, and Env Decay stopped changing the note (the control-response check caught it). The formula is written so the neutral value gives exactly 1.0, keeping the neutral ADSR bit-identical. With Sustain 0 and Vel To Peak 0 the peak is 0; it is floored at 1e-6 so the Attack's step and gate stay finite (the note is then only Env Amount's flat push, if any).

**Curve is asymmetric on these attacks.** A strike's contact lands in the first milliseconds of the Attack, and the envelope scales its force, so a slow-starting bend all but silenced it (Hand Strike −60 dB, Drumstick and Tension Snap −16 dB at Curve −1). `EnvShape::bend_attack` therefore bends the Attack only for Curve above 0 (a fast start, about +3 dB on Hand Strike); below 0 Curve bends the falls only (the AR's fall, Decay, Release). The MSEG bends every segment both ways.

**Trap: on hits, the modifiers mostly change how hard the note is struck.** Anything that changes the Attack's first milliseconds moves the strike level: on Hand Strike on Plate, Global Time 0.3 against 3 is 14 dB, Vel To Peak 0 against 1 about 4 dB. The parameter defaults (Vel To Peak 0.5, Vel To Level 1, Vel To Time 0.15) are not neutral, so a default Hit or Specialty note is 0.3–3.4 dB quieter at velocity 100 than with the neutral values, and velocity now scales it.

## Hit: the one-shot AR

A struck model only needs its force to start and stop. The AR rises linearly from 0 to the peak over Attack, then falls linearly to 0 over Release (`Fall`), **whether or not the key is still held** (there is no sustain); both stage times run from the peak to 0. Below Env Amount 1 the note then rests at the flat share `1 − a` (`Rest`) until note-off, which keeps the voice alive. The Felt Mallet doesn't rest: when its fall ends it goes straight to `Release` from the flat share, key held or not. Felt left leaning on the object muted the note within a second (on a default Tank at Env Amount 0.9 the second second was at −92 dBFS, against −42 now and at 1) and made it ring when the push went away. The other struck models have lost contact by then, or barely touch, so their push isn't heard that way. A note-off in any stage but Idle and `Release` moves to `Release`, which falls from the shaped level at the fall's slope `p·ts / Release`; at Env Amount 1 that is exactly the old jump from the rise to the fall.

- **Attack sampled at sample centres.** The first step is half a step (`one_shot_first_step`), so a short attack has the same area at every rate (`hit_attack_has_the_same_area_at_every_rate`).
- Minimums: Attack and Release are floored at 1 ms in `configure_envelope`.
- **Trap:** the AR multiplies everything the model does, including late events (Drumstick re-strikes, Metal Chain links, Wire Brush impulses) and the first contact itself: at Attack 50 ms a body touching 10 ms in pushes at a fifth of its force. The strike ends when the AR does, after Attack + Release. See [Hit Exciters](Hit-Exciters).

## Specialty: the linear ADSR

Attack rises linearly from 0 to the peak, Decay moves linearly to Sustain, Sustain holds while the key is down, Release falls to 0.

- Decay's slope is `(peak − sustain) / decay` per second, so Decay is the time from the peak to Sustain; with Sustain above a low peak it rises.
- Release is the time **from the level at note-off** to 0, whatever the stage and the Sustain level. `release_force_envelope` stores the shaped level in `adsr_release_from` as it moves Attack, Decay or Sustain to Release, and Release falls at `adsr_release_from / release` per second, as the MSEG ramps from its `release_level`.
- A note released in Sustain releases from the Sustain level, so its slope is `sustain / release`, the same value the ADSR used before Release started from the note-off level.
- A note released at level 0 (on its first sample, or with Sustain 0 after Decay ended) goes Idle on the next sample.
- `note_off` moves the ADSR to Release itself; the Sustain stage just holds the level.

Why it matters: the slope used to come from the Sustain level alone. With Sustain 0 a note released during Attack or Decay never fell, so its exciter kept blowing, humming or raining and the voice never stopped rendering (it could only be stolen). Released above a low Sustain, the release took `Release · level / Sustain`, ten times Release at Sustain 0.1.

Tests:
- `sustain_zero_released_in_decay_reaches_silence_in_release`: every specialty exciter, Sustain 0, released in Decay, is silent within Release + 10 ms.
- `sustain_zero_notes_end_after_release`: through `VoiceManager`, Pipe C4, Sustain 0, released at 0.1 s and at 1 s, nothing is left sounding 20 s later.
- `release_from_above_a_low_sustain_lasts_the_release_time`: Sustain 0.1, released in Decay, silent 0.45–0.55 s after note-off (Release 0.5 s).
- `a_note_released_in_sustain_is_bit_identical`: the envelope of a note released in Sustain matches the old slope bit for bit.
- `a_note_released_in_sustain_is_in_release_on_the_next_sample`: the Sustain stage needs no note-off check of its own.
- `a_longer_release_keeps_the_jet_blowing`: Release reaches the sound.

## Friction: the six-stage MSEG

```mermaid
stateDiagram-v2
    [*] --> Onset: trigger(v)
    Onset --> Attack: after Onset Time<br/>(0 → Onset Level)
    Attack --> Hold: after MSEG Attack<br/>(Onset Level → peak)
    Hold --> Decay: after Hold
    Decay --> Sustain: after MSEG Decay<br/>(peak → MSEG Sustain)
    Sustain --> Release: gate off
    Decay --> Release: gate off, at stage end
    Release --> Idle: after MSEG Release<br/>(current level → 0)
    Idle --> [*]
```

The same, as a list (`Stage` and `MSEG::process_sample`):

| Stage | From | To | Length | Curve |
|---|---|---|---|---|
| Onset | 0 | Onset Level (`mseg_onset_level`, 0–1, 0.01) | Onset Time (`mseg_onset`, 0.001–1 s, 0.01) | Curve |
| Attack | Onset Level | peak, `0.5 + 0.5·Vel To Peak` | MSEG Attack (0.001–2 s, 0.05) | Curve |
| Hold | peak | peak | Hold (0–2 s, 0.02) | linear |
| Decay | peak | MSEG Sustain (0–1, 0.5) | MSEG Decay (0.01–5 s, 0.3) | Curve |
| Sustain | MSEG Sustain | — | until the gate closes | — |
| Release | the level at the gate's closing | 0 | MSEG Release (0.01–5 s, 0.1) | Curve |

- **Gate.** `trigger` opens it, `release()` closes it. Closing it in any stage jumps to Release, starting from the current level (`release_level`), so releasing mid-Attack doesn't first jump to Sustain (`release_starts_from_the_current_level`).
- **Transitions.** A stage ends when its time is up (Onset also when its time is 0). Several zero-length stages can end in one sample; `process_sample` resolves them in a loop capped at `MAX_TRANSITIONS` (8); the longest legitimate chain is four. Each new stage starts at `step`, not 0; a stage restarted by a loop through a glide (below) has its clock held at 0 during the glide, and it starts counting after it.
- **Curve** (`apply_curve`, `curve_tension`, −1 to 1): `t^(1 + |c|)` for negative `c` (slow start), `1 − (1 − t)^(1 + c)` for positive (fast start), linear near 0. The voice sets the same curve on Onset, Attack, Decay and Release.
- **Output:** `clamp(shaped · gain, 0, 1)`, with `gain = (1 − vtl) + vtl · (0.5 + 0.5·v)` and `shaped = a · level + (1 − a) · g` while the gate is held (`a` is Env Amount). `g` is a flat gate: it rises with the Onset stage (`stage_time / t_onset`, or 1 at once if Onset is 0) and is 1 from then on. So Env Amount is the envelope's **depth**: at 1, `shaped` is exactly `level` (bit-identical to the old `level · gain · env_amount` law, proved by `env_amount_one_matches_the_gain_law`); at 0 the force is a steady push that ignores the stages. At note-off `release_level` stores the shaped value, and Release and Idle use the level as it is, so Release ramps from where the blend was and ends without a step. Velocity is a pure gain, so at Env Amount 1 a zero level is silent at any velocity; below 1 the held floor is `(1 − a) · gain`.
- **Peak level.** Despite its name, Vel To Peak doesn't read velocity: it sets the peak to `0.5 + 0.5·velocity_to_peak` (0.75 at the default 0.5). Velocity reaches the level through Vel To Level.

### Looping

Both looping modes work on the same **region**: the stages from the loop's **start** stage up to the one before its **end** stage. With the gate held, when a stage would hand over to the end stage, Forward goes back to the start stage, and Ping-Pong turns around and plays the region backward ([Ping-Pong](#ping-pong)); both are decided in `advance_stage`. The end stage itself is never played while the gate is held. Stage indices follow the host parameters: 0 Onset, 1 Attack, 2 Hold, 3 Decay, 4 Sustain, 5 Release; Onset and Release are never looped, so 0 acts as 1 and 5 as 4 (`set_loop` and `loop_region` clamp to 1–4, for both modes).

| Loop | Region | What repeats |
|---|---|---|
| Off | none | play once, hold Sustain |
| Forward, start < end | start … end − 1 | e.g. the default 3 → 4 repeats Decay: a ramp from the peak down to Sustain, then a 2 ms glide back up, every MSEG Decay plus 2 ms (a sawtooth) |
| Forward, start ≥ end | empty | as Off (`start_after_end_matches_loop_off`) |
| Ping-Pong, start < end | start … end − 1, forward then backward | e.g. the default 3 → 4 plays Decay from the peak down to Sustain, then Decay backward from Sustain up to the peak, and again: a triangle, one MSEG Decay per slope. 1 → 3 swings Attack and Hold between Onset Level and the peak |
| Ping-Pong, start ≥ end | empty | as Off (`degenerate_pingpong_matches_loop_off`) |

A Forward loop restarts Attack from Onset Level and Decay from the peak, but it doesn't jump there: it glides over 2 ms ([The loop restart glide](#the-loop-restart-glide)). Ping-Pong never restarts a stage from its start level: it turns where the levels already meet, so it has nothing to glide over. Closing the gate leaves either loop at once: `release()` moves any stage, a running glide or a backward stage to Release from the current level.

**Safety.** A loop whose stages all have zero length would hand over (or, in Ping-Pong, turn) forever within one sample. The transition cap stops it there; `every_loop_configuration_is_bounded` runs every mode (Ping-Pong included) × start × end, with normal and zero-length stages, on a thread with a deadline, and requires output in [0, 1] and Idle after release. `loop_start_at_sustain_does_not_recurse` and `tests/mseg_loop_safety.rs` (through `VoiceManager`) guard the start-at-Sustain case that once hung the audio thread; `default_and_drone_loops_never_hit_transition_cap` checks the normal loops stay under the cap; `loop_output_matches_golden` pins the output bit-for-bit on Linux (it depends on the platform's `powf`).

*History:* [the loop-recursion fix](https://github.com/GerMP21/Corrosion-VST/tree/main/openspec/changes/archive/2026-10-05-fix-mseg-loop-recursion) and [the velocity-gain fix](https://github.com/GerMP21/Corrosion-VST/tree/main/openspec/changes/archive/2026-10-05-fix-mseg-velocity-scaling).

### The loop restart glide

A restarted stage begins at its own start level: Attack at Onset Level, Decay at the peak. The loop arrives there from wherever the stage before it ended, which for the default 3 → 4 loop is MSEG Sustain. Going straight to the start level, as the MSEG used to, is a one-sample step in the force, once per pulse: 0.5 → 0.75 at the defaults, a step of 0.25 before the velocity gain (0.223 at velocity 100). The object rings on a step like that, and it was heard as a click or a kick on every pulse of a Drone note. So the MSEG glides there instead:

```mermaid
stateDiagram-v2
    direction LR
    Decay --> Glide: Decay ends, gate held<br/>(Forward 3 → 4)
    Glide --> Decay: after 2 ms<br/>(Sustain level → peak, linear)
    Glide --> Release: gate off<br/>(from the glide's level)
    Decay --> Release: gate off
```

The same, step by step (the default Forward 3 → 4 loop; other Forward regions work the same way with their own stages):

1. Decay falls from the peak to MSEG Sustain over MSEG Decay.
2. When it ends with the gate held, `advance_stage` sets the stage back to Decay and, if Decay's start level (`stage_start_level`) differs from the current level, starts a glide: `glide_from` is the current level, `glide_to` the start level, and `glide_len` = `glide_left` = `round(LOOP_RESTART_GLIDE / dt)` samples. `LOOP_RESTART_GLIDE` is 2 ms: 96 samples at 48 kHz, 88 at 44.1 kHz, 384 at 192 kHz.
3. While `glide_left` is above 0, `process_sample` returns the glide before anything else (`glide_sample`): `from + (to − from)·t`, with `t` rising by `1 / glide_len` per sample and reaching 1 on the glide's last sample. The restarted stage's clock doesn't run meanwhile.
4. After the glide, Decay runs from its start, exactly as it did after the old jump.
5. A note-off during the glide (`release()`) ends it, and Release starts from the level the glide had reached. `trigger` ends it too.

- **Only when the level changes.** A restart whose start level equals the current level takes no glide and renders bit for bit as the jump did (`a_restart_without_a_level_change_is_unchanged`). A Forward 2 → 3 loop, which repeats Hold at the peak, never glides.
- **Every Forward loop glides:** Drone's forced loop and a preset's own Forward loop in any note mode. Ping-Pong never restarts a stage, so it never glides ([Ping-Pong](#ping-pong)).
- **The period grows by the glide; the depth doesn't change.** At the Drone defaults the pulse goes from 0.305 s to 0.307 s at velocity 100 (MSEG Decay 0.3 s, slowed a little by Vel To Time, plus 2 ms).
- **The glide runs in real time.** Its length comes from `dt` alone, so Global Time and Vel To Time don't stretch or shrink it. On a fast loop the glide can be most of the period: MSEG Decay 0.01 s at Global Time 10 is 1 ms of Decay against the glide's 2 ms.
- **Why 2 ms.** It takes the largest step on the Drone presets from 0.223 to 0.0023. Longer glides were rendered and rejected by ear: the old step's kick re-gripped the bow or the drag on every pulse, and a slower return lets it settle, so the friction drones lost level and character (Chain Drag Drone −6.7 dB at 5 ms and −9.7 dB at 10 ms, Bowed Beam Drone −0.7 and −4.0 dB). Even at 2 ms the bowed chords play a few dB quieter; the factory bank's levelling took that back ([Factory Bank](Factory-Bank)).
- **Real-time safe.** The glide is four plain fields on `MSEG` (`glide_left`, `glide_len`, `glide_from`, `glide_to`); nothing allocates.
- `MSEG::set_restart_glide` (test-only) sets another length; 0 brings the jump back, which the tests use as the reference.

Tests: `loop_restart_glides_to_the_peak` (the MSEG's own default loop, Sustain 0.5 to peak 1.0, rises over exactly 96 samples at 48 kHz with no step larger than 0.5 / 96), `the_restart_glide_lasts_the_same_time_at_every_rate` (44.1, 48, 96 and 192 kHz), `release_during_a_glide_starts_from_the_glide_level` (the step at note-off is under 0.01, and the envelope is Idle within Release plus 512 samples), `a_restart_without_a_level_change_is_unchanged`, and in `src/tests/mod.rs` `drone_loop_restart_has_no_step` (a held Drone Bow note on a Plate rises 0.5 → 0.75 over 2–20 ms, never in one sample). `loop_output_matches_golden`'s hashes were re-captured when the glide arrived: every looping case changed, and loop Off kept its hash.

### Ping-Pong

Forward always comes back to the start stage's start level, so every pass begins with a rise (or fall) to that level, however short the glide makes it. Ping-Pong gives a loop without that return: it plays the region forward, then the same stages in reverse order, each one **backward**, then forward again, for as long as the gate is held. A stage played backward runs from its end level to its start level over its own time, so the envelope turns exactly where it already is and never steps. With the default 3 → 4 region that is a triangle between the peak and MSEG Sustain instead of Forward's sawtooth.

```mermaid
stateDiagram-v2
    direction LR
    state "Attack, forward<br/>Onset Level → peak" as AF
    state "Hold, forward<br/>at the peak" as HF
    state "Hold, backward<br/>at the peak" as HB
    state "Attack, backward<br/>peak → Onset Level" as AB
    Onset --> AF: after Onset Time
    AF --> HF: after MSEG Attack
    HF --> HB: Hold ends, next is the end stage (Decay)<br/>turn, loop_backward set
    HB --> AB: after Hold<br/>(previous_stage)
    AB --> AF: back at the start stage<br/>turn, loop_backward cleared
    AF --> Release: gate off
    HF --> Release: gate off
    HB --> Release: gate off
    AB --> Release: gate off<br/>(from the current level)
```

The same, step by step, for Ping-Pong 1 → 3 (Loop Start Attack, Loop End Decay):

1. Onset, Attack and Hold play as usual.
2. Hold ends with the gate held. The next stage would be Decay, the end stage, so the MSEG turns: it sets `loop_backward` and plays Hold again, backward (still flat at the peak).
3. Backward Hold ends; the MSEG steps to the previous stage, Attack, and plays it backward, from the peak down to Onset Level.
4. Backward Attack ends at the start stage, so the MSEG turns again: it clears `loop_backward` and plays Attack again, forward, from Onset Level up to the peak. Then back to step 2.
5. A note-off in any of these stages goes to Release from the current level. Decay and Sustain are never entered while the gate is held.

How it works (`MSEG::process_sample` and `MSEG::advance_stage`):

- **One flag.** `loop_backward: bool` on `MSEG` says the region is playing backward. `trigger` and `release()` clear it. Nothing else is added and nothing allocates.
- **A backward stage is the stage mirrored in time.** `process_sample` replaces `progress` with `1 − progress` before the curve, so the level is `start + (target − start)·curve(1 − progress)`: it begins at the stage's end level and arrives at its start level after the stage's own time. The curve is mirrored too: a backward Attack with a slow-start curve ends slowly, like a swell played in reverse, not like a Decay.
- **Walking the region.** With Ping-Pong, the gate held and a non-empty region, `advance_stage` decides before the usual stage order:
  - going forward, if `next_stage(stage)` is the end stage, it sets `loop_backward` and keeps the stage;
  - going backward, at the start stage it clears `loop_backward` and keeps the stage; anywhere else it moves to `previous_stage(stage)`.
  - Otherwise the usual order applies (Onset → Attack → Hold → Decay), which is how the envelope first reaches the region.
  `next_stage` is the gate-held order (Decay hands over to Sustain); `previous_stage` goes back one stage inside a region (Attack is the first stage a region can hold).
- **Turns repeat the boundary stage.** The region `s … e−1` plays `s → … → e−1 → (e−1)← → … → s← → s → …`, where ← is backward. A backward stage ends at its own start level, which is where the stage before it ended, and at the bottom the start stage then begins from that same level; so the level at each turn equals the level just before it, within one sample's change. Each re-entered stage starts at `step`, like every transition. A one-stage region, such as the default 3 → 4, swings: Decay down over MSEG Decay, Decay backward up over MSEG Decay, with Decay's curve mirrored on the way up (MSEG Decay 0.3 s: 0.3 s down, 0.3 s up, a 0.6 s period, against Forward's 0.302 s).
- **Only Attack, Hold and Decay ever run backward.** Sustain can be the end stage but never inside a region, and a backward Hold is still flat. So 1 → 3 sits at the peak for two Hold times at the top of each swing, and 2 → 4 holds the peak for two Hold times, then swings down to Sustain and back.
- **No restart, no glide.** Ping-Pong turns at the point where Forward would restart, so it never reaches the restart branch and `glide_left` stays 0.
- **Same region rules as Forward.** `loop_region` reads the same Loop Start and Loop End for both modes, with the same clamping; start ≥ end is no loop, as with Loop Off.
- **Bounded.** A region whose stages all have zero length would turn forever within one sample; `MAX_TRANSITIONS` stops it, as for Forward.
- **Where it runs.** Only the friction exciters use the MSEG, so Loop Mode only reaches them, and Drone mode forces Forward 3 → 4 whatever Loop Mode says ([Drone mode](#drone-mode)), so Ping-Pong never runs in Drone mode. Off and Forward are untouched by it: their rows of `loop_output_matches_golden` kept their hashes.

It used to be a placeholder: Ping-Pong ignored Loop Start and Loop End and looped Decay → Sustain exactly like Forward 3 → 4 (its golden hash was Forward 3 → 4's). Presets and projects that store Ping-Pong now play the forward-and-backward loop; the parameter, its range and its values didn't change, so nothing is migrated.

**Trap: a triangle can stall a bow.** Ping-Pong was chosen by ear over removing the mode, after A/B renders of a held C4 (velocity 100, 6 s, full post chain, 48 kHz) against the old loop, which was Forward 3 → 4 with its 2 ms restart glide. The level swing below is the largest change between consecutive 10 ms RMS windows of the held part.

| Patch | Old loop (Forward 3 → 4) | Ping-Pong |
|---|---|---|
| Default patch, Bow, Ping-Pong 3 → 4 | −11.4 dBFS, swing 7.4 dB | −28.6 dBFS, swing 25.4 dB |
| Default patch, Bow, Ping-Pong 1 → 3 | −11.4 dBFS, swing 7.4 dB | −9.6 dBFS, swing 17.1 dB |

With 3 → 4 the default Bow note drops 17 dB and pulses hard. The triangle never kicks the force back up to the peak at once, and on the slow way up the bow settles and holds the object almost still: the same physics as a Drone note without its forced loop (−13 dB on Bowed Beam Drone) or with a slower restart glide ([The loop restart glide](#the-loop-restart-glide)). With 1 → 3, the force swings between Onset Level and the peak, the note is 1.8 dB louder than with the old loop, and it flutters: at the default MSEG Attack (0.05 s) and Hold (0.02 s) a cycle takes about 0.14 s. The quick climb is what keeps the bow gripping; a slow swell stalls it again (the same render with MSEG Attack 0.3 s is −31.3 dBFS, 1 s is −45.9 dBFS). So on a bow, Ping-Pong wants short stages; Forward is the loop with a kick.

In the factory bank, 9 experimental presets store Ping-Pong, all friction (Bow 1, Corrugated Drag 2, Heavy Grinding 3, Stiff Point Scrape 2, Tension Rise 1). Three are in Drone mode and render identically (`corrugated_drag/plate`, `heavy_grinding/chain`, `tension_rise/sheet_metal`). The six in Tonal move little within the 6 s render, since most have MSEG Decays of 1–2.5 s and turn late: `bow/tank` (Loop 1 → 5, so Attack, Hold and Decay swing) −2.2 dB, the two Stiff Point Scrape presets −0.7 and −0.9 dB, the other three within 0.2 dB. Re-seeding moved only two stored levels, `heavy_grinding/plate` (2 → 4, MSEG Decay 0.28 s; +0.10 dB) and `heavy_grinding/tank` (3 → 4; 0.00 dB). The other four reach their first turn 2.1–3.5 s into the note (their stages before it, at their Global Time and Vel To Time), after the seeder's 2 s floor render ([Factory Bank](Factory-Bank)).

Tests:
- `default_pingpong_is_a_triangle`: peak 1, Sustain 0.5, linear curves, MSEG Decay 0.3 s at 48 kHz; after the first Decay the level is 0.5, 0.75, 1, 0.75 and 0.5 at 0.38, 0.53, 0.68, 0.83 and 0.98 s, 1 at 1.28 s and 0.5 at 1.58 s, each within 0.01, and no step is larger than one sample's slope, 0.5 / (0.3 · 48 000), plus 1 %.
- `pingpong_honours_start_and_end`: 1 → 3 held for 2 s plays Onset, Attack, Hold, Hold backward, Attack backward, Attack, Hold, Hold backward, and never enters Decay or Sustain.
- `pingpong_differs_from_forward`: Ping-Pong 3 → 4 and Forward 3 → 4 render different hashes, and Forward's largest one-sample change (its restart glide) is more than 20 times Ping-Pong's.
- `degenerate_pingpong_matches_loop_off`: Ping-Pong 3 → 1 renders the same hash as loop Off.
- `pingpong_releases_from_a_backward_stage`: released 0.1 s into a backward Decay, the step at note-off is under 0.01 and the envelope is Idle within Release plus 512 samples.

`loop_output_matches_golden`'s `pingpong` row was re-pinned for this; the Off, Forward and scrape rows kept their hashes.

### Drone mode

`note_setup` (in `src/lib.rs`) forces `loop_mode = Forward`, start 3, end 4 for every note in Drone mode, whatever the preset stores (`drone_mode_forces_mseg_loop_on`). Only the friction models use the MSEG, so Drone changes nothing for Hit and Specialty models. The point: in Tonal with the loop off, a held friction note sits at a constant MSEG Sustain, the push is nearly constant and the object is held almost still; the Decay loop keeps the force moving.

So a Drone friction note pulses at the MSEG Decay's rate: the force falls from the peak (0.75 at the default Vel To Peak) to MSEG Sustain (0.5) over MSEG Decay, then glides back up over 2 ms ([The loop restart glide](#the-loop-restart-glide)); about 0.307 s per pulse at the defaults and velocity 100. Two alternatives were rendered and turned down by ear:

- **Dropping the forced loop.** A held bow then sits nearly still: Bowed Beam Drone fell 13 dB (−16.5 → −29.5 dBFS), and Grinding Beam lost its pulse.
- **A longer glide** (5 or 10 ms). The friction drones lost level, as above.

`drone_loop_restart_has_no_step` checks the pulse through the plugin's own note setup: between 0.5 and 0.75, back up in 2–20 ms.

### The Gesture Modifiers

Six host parameters configure the MSEG (`set_velocity_response`, `set_env_amount`, `set_global_time_scale`, `set_curves`, and the peak), and the AR and the ADSR through `EnvShape` (above):

| Control | Range, default | Effect |
|---|---|---|
| Env Amount (`env_amount`) | 0–1, 1 | the envelope's depth: blends a flat push (0) with the stages (1), see Output above. Lower is usually **louder**: the flat push holds full force while the default envelope sits at Sustain 0.5 (Bow · Plate +9.4 dB, Corrugated Drag · Pipe +13.6 dB at 0 against 1) |
| Vel To Peak (`velocity_to_peak`) | 0–1, 0.5 | the peak level, `0.5 + 0.5·x` on the MSEG and the AR, `1 − (1 − S)·(1 − x)` on the ADSR (no velocity involved) |
| Global Time (`global_time_scale`) | 0.1–10, 1 | multiplies the envelope's **speed**: 10 runs every stage ten times faster, 0.1 ten times slower |
| Vel To Level (`velocity_to_level`) | 0–1, 1 | how much velocity scales the level |
| Vel To Time (`velocity_to_time`) | 0–1, 0.15 | how much soft notes slow the envelope down: speed × `1 − x·(1 − (0.5 + 0.5·v))` |
| Curve (`curve_tension`) | −1–1, 0 | the stage curve above |

The editor draws the Gesture Modifiers panel for all 16 models, and they act on all of them. The guide's clips for these six controls render on the base patch (Hand Strike), so they show the strike-level effect described above. `gesture_modifiers_act_on_struck_and_specialty_notes` checks that each one changes a Hand Strike note and a Pneumatic Jet note by the control-response floor (Vel To Peak on the jet with Sustain 0.3: at the default 0.7 it only shapes the first 350 ms).

The MSEG also has three preset constructors, `hit_envelope`, `scrape_envelope` and `tension_rise_envelope`; nothing outside the module's tests uses them.

## Position Envelope

Position Envelope (`position_envelope`, 0–1, default 0) moves the strike point with the force envelope: every sample, before the resonator prepares the sample, the voice sets `envelope_offset = amount · envelope · 0.5` (`set_envelope_offset`), which `InteractionState::update_position` adds to Strike Position before the wander and the clamp ([Interaction Bus and Contact](Interaction-Bus-and-Contact#the-effective-position)). A strike or a bow swell then sweeps the contact point, and the timbre with it.

- At 0 the voice never touches the offset per sample (`set_position_envelope_amount` clears it once), so the output is bit-identical to a voice without the feature (`zero_position_envelope_leaves_the_position_alone`).
- It is live on held notes, through `update_live_controls`.
- Tests: `force_envelope_moves_the_strike_position`, `position_envelope_is_audible_without_wander`.

## Position Wander

Position Wander adds a slow sine to the strike point: `sin(phase) · amount`, with the phase advancing by `2π · rate / fs` per sample.

| Control | Range, default | Note |
|---|---|---|
| Pos Wander (`position_wander`) | 0–1, 0 | `InteractionState::set_position_wander` uses **half the value** as the depth (0–0.5), so the whole range acts (`the_top_of_the_wander_range_acts`); it used to clamp the value at 0.5, and the top half did nothing |
| Wander Rate (`position_wander_rate`) | 0.1–5 Hz, 0.1 | clamped again to 0.1–5 in `set_interaction_params` |

- It is a deterministic sine, not noise: the phase starts at 0 at every note-on (the bus is reset with the bank), so every note wanders the same way.
- Both are live on held notes; the phase continues across changes.
- The `VoiceControls` doc comment calls it "randomized movement"; it is a sine.
- `wander_period_follows_wander_rate` checks the rate.
- **Migration.** Presets and DAW projects saved before Wander Rate existed load the rate their Position Envelope used to set, `legacy_wander_rate(pe) = 0.1 + 4.9·pe`, with Position Envelope 0 ([Presets and Migrations](Presets-and-Migrations)).
- **Migration of the depth.** Presets, kit pads and DAW projects saved before the depth became half the value have their Pos Wander doubled on load (`legacy_position_wander(v) = min(2v, 1)`), the depth they had: exact in floating point, so they sound bit-identical. A marker (`extra.position_wander_full_range` in presets, the persisted `position-wander-full-range` field in host state) says a value is already on the new scale ([Presets and Migrations](Presets-and-Migrations)). Host automation can't be migrated: old Pos Wander automation now drifts half as far.

## Live versus note-on

The envelopes are configured at note-on from the `VoiceControls` snapshot and don't follow later parameter changes: moving MSEG Decay affects the next note. Live on held notes, once per block: Position Envelope, Pos Wander, Wander Rate and the other interaction controls, and Pressure ([Parameters](Parameters)).

## Source files

- [`src/dsp/envelopes/mod.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/dsp/envelopes/mod.rs): `MSEG`, `Stage`, `LoopMode`, `LOOP_RESTART_GLIDE`: the six stages, looping (Forward's restart glide, Ping-Pong's backward walk with `next_stage` and `previous_stage`) and the transition cap, curves, velocity response, and their tests.
- [`src/voice/envelope.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/voice/envelope.rs): `configure_envelope`, `process_force_envelope` and `release_force_envelope` (the AR, the ADSR and the MSEG wiring), `EnvShape`, `SnapEase`.
- [`src/voice/mod.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/voice/mod.rs): Position Envelope and the live controls.
- [`src/dsp/interaction.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/dsp/interaction.rs): the effective strike position and the wander sine.
- [`src/lib.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/lib.rs): `note_setup`, which builds the controls and forces the Drone loop.
- [`src/tests/mod.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/src/tests/mod.rs): `drone_mode_forces_mseg_loop_on` and `drone_loop_restart_has_no_step`.
- [`tests/mseg_loop_safety.rs`](https://github.com/GerMP21/Corrosion-VST/blob/main/tests/mseg_loop_safety.rs): a bow note whose loop starts at Sustain renders in bounded time.

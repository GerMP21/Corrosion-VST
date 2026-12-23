# Design: bow-stick-slip

## Context

See proposal.md for why. Current code (`dev`, 2026-11-26):
- `BowExciter::process_sample(resonator_velocity)` (`src/dsp/exciters/bow.rs:98-129`) computes `v_rel = bow_velocity − resonator_velocity`, maps `|v_rel|` through a Stribeck curve (smoothstep below `stribeck_speed = 0.01 + 0.02·speed·slip_curve`, exponential fall-off above it at `slide_falloff`, `:116-117`) and returns `pressure · μ · sign(v_rel)`. It never solves against the surface: the force doesn't know how the surface will answer it, so there is no sticking branch, only a curve evaluated at the current relative speed.
- The voice calls it with the resonator's velocity (`src/voice/mod.rs:1771`) and scales the force by `EXCITER_DRIVE_LEVEL[1] = 2.1664e-02` (`:638`), the governor and Pressure (`force_scale`, `:1675`).
- The surface moves at 0.0002–0.007 against a bow at about 0.94 (`fix-inert-controls` design, task 2.3), so `|v_rel|` never drops under `stribeck_speed` and the bow always slides.
- `fix-inert-controls` (task 2.3) scaled the seen surface speed by ×200, ×300 and ×1000. At ×1000 the bow stuck and slipped, but all 12 bowed chord presets failed their character (−16 to −35 dB, a ~20 Hz subharmonic, partials up to 600 cents off), Glass Sheet Lead fell −10.7 dB off pitch and 6 experimental Bow presets rose 8–14 dB. A gain on the seen velocity alone moves every preset into the high-force corner of the playable region at once: the bow force wasn't rescaled with it.
- Hand Strike already solves a contact against the surface with `contact_prediction` (`src/voice/mod.rs:1660`, the resonator's predicted next-sample response to a force), so the bus can provide what a friction solve needs.
- The Bow's Roughness ripple aliases (its phase advances by the bow speed per 48 kHz sample, `bow.rs:126`); that fix is in `fix-internals-wiki-findings`, which lands first.

## Goals / Non-Goals

**Goals:**
- Helmholtz-like stick-slip, one slip per period, at the defaults and in the bank.
- The bowed presets keep their folder character after re-voicing.

**Non-Goals:**
- A bowed-string waveguide or a torsional model; the resonator stays modal.
- Keeping the old sliding bow as a mode (Decision 4 records the alternative).
- Changing the other friction exciters (Stiff Point Scrape, Corrugated Drag, Heavy Grinding, Tension Rise).

## Decisions

### 1. Solve the friction curve against the surface's admittance

Each sample the bow takes the surface's free velocity `v_free` (where the surface would move with no bow force) and its admittance `Y` (how much one unit of force moves it this sample) from the resonator's contact prediction, and finds the force `F` and contact velocity `v_c = v_free + Y·F` that satisfy `F = N · μ(v_b − v_c) · sign(v_b − v_c)` (the McIntyre–Schumacher–Woodhouse intersection). If the line meets the curve's sticking branch (`|F| ≤ N·μ_static` with `v_c = v_b`), the contact sticks; otherwise it takes the slipping solution, keeping the previous branch when there are three intersections (hysteresis). The solve is closed-form per branch (the curve is piecewise: a vertical sticking segment and a hyperbolic sliding branch), so the work is bounded and allocation-free.

*Alternatives:* a gain on the seen surface velocity (tried in `fix-inert-controls`; it sticks, but the force isn't rescaled, so presets go raucous); a Newton iteration on the smooth Stribeck curve (unbounded iterations on the audio thread, and no hysteresis).

### 2. Map Bow Pressure and Bow Speed into the playable region

Schelleng's diagram bounds the bow force that gives Helmholtz motion between `F_min ∝ v_b / β²` and `F_max ∝ v_b / β` for a bow at relative position `β` along the object. The bow already has a position: the strike position (`strike-position`). Bow Pressure is mapped onto that interval for the current Bow Speed and position (log-spaced from just under `F_min` to just over `F_max`), with the default inside it; the top of the knob crosses `F_max` into the raucous regime on purpose. The object's "characteristic impedance" in those bounds comes from the bank's admittance at the contact, computed at note-on.

*Alternative:* leave the mapping linear and only re-voice presets. That puts the default patch's bow wherever the old numbers land; the experiment showed that is mostly raucous.

### 3. Units and drive

The bow's speed is expressed in the surface's units (so `v_b` is of the order of the surface velocities, 1e-3) rather than seeing the surface ×1000; the friction force is then re-scaled so that `EXCITER_DRIVE_LEVEL[1]` puts the median bowed note at the common exciter level (`exciters_play_at_a_common_level`, `default_notes_do_not_overdrive_the_voice`). The level is found with `print_exciter_overdrive` as before.

### 4. No legacy bow mode (decide)

- **Recommended:** replace the model. User presets and projects with a Bow sound different; the Wiki and the release notes say so.
- **Alternative:** a Bow Model selector (Sliding / Stick-slip), with preset and host migrations sending old state to Sliding. It keeps user sounds but adds a control whose only purpose is history, and doubles the Bow's tests. Under this alternative the spec gains "Older state keeps the sliding bow" and the default becomes Stick-slip.

### 5. Voicing by ear (decide)

The bowed presets are re-voiced after the model lands: Bow Pressure, Bow Speed, Slip Curve, Rosin Grip and the strike position first, the object controls only if needed. Task group 1 renders before/after clips of four representative presets (Bowed Cable Sub, Pipe Bow Lead, Sheet Bow Organ, Bowed Beam Drone) at the default patch's mapping for the maintainer before the remaining presets are touched.

## Risks / Trade-offs

- [The contact prediction is a one-sample linearisation; with very stiff objects the stick branch may chatter] → hysteresis plus a minimum stick time of one sample; measure on Industrial Cog and Chain, the stiffest banks.
- [CPU: the solve adds a few multiply-adds and a branch per sample per bowed voice] → measured with `scripts/bench_ratios.py 5` on 16 bowed voices; report if above 1.05×.
- [Rate dependence: the per-sample admittance changes with the rate] → the solve uses the prediction for the current rate; covered by the spec's three-rate scenario.
- [User presets with Bow move] → stated in the proposal and in the Wiki; not migratable unless Decision 4's alternative is chosen.
- [Release snap changes] → the static deflection under a sticking bow differs; `add-release-snap` comes after and measures the final model.

## Migration Plan

No parameter changes; presets reseeded. Rollback is reverting the change and reseeding.

## Open Questions

- The exact Bow Pressure taper inside the playable region (found while re-voicing; doesn't change the spec).

## Decision (2026-12-23): keep the sliding bow

The maintainer chose to keep today's bow, on the numbers of task 1.3 (no clips were rendered). Going on would have meant a different resonator model for bowed notes, which is a non-goal here, and then re-voicing 22 presets.

*As built:*
- The prototype (`BowExciter::process_contact`, its switches, `ModalResonator::contact_fundamental_hz`) and its measurement tests (`src/voice/bow_tests.rs`) were removed. They are in commit `2b78ad9` if the question is reopened. `process_sample` is unchanged, so the sound is too: no reseed, no clips.
- `the_default_bow_always_slides` (`src/voice/mod.rs`) pins the spec: 0 sticking samples over 2 s on four objects at C2, C3 and C4. It fails if the bow sees the surface ×1000, the old `fix-inert-controls` experiment.
- The Wiki's Bow page said the uneven grip keeps the object singing. It now says that the bow slides and what gives the sound its grain.
- `add-release-snap` was waiting for this change's final bow model: that model is today's.

## Measurements

Base: `0b417f2` on `dev` (2026-12-09). Its prerequisites are in: `fix-internals-wiki-findings` (Bow ripple in Hz, closed in `e17fe4b`) and `decide-drone-loop-step` (closed in `51fed60`).

### Task 1.2: today's sliding bow (default controls, velocity 100, window 1.0–1.5 s, 48 kHz)

`print_bow_stick_fraction` (`src/voice/bow_tests.rs`). "Strongest (cents)" is the strongest peak's distance from the *played* key, folded to an octave. "Subharmonic dB" is the strongest peak under 0.9 × f0, relative to f0.

| Object | Note | Stick % | f0 Hz | Strongest (cents) | Subharmonic dB | Level dBFS |
|---|---|---|---|---|---|---|
| Taut Cable | C2 | 0.0 | 66.8 | +36 | −86.2 | −5.5 |
| Taut Cable | C3 | 0.0 | 132.2 | +18 | −95.8 | −14.0 |
| Taut Cable | C4 | 0.0 | 263.0 | +9 | −90.9 | −21.2 |
| Pipe | C2 | 0.0 | 67.0 | +42 | −94.8 | −9.5 |
| Pipe | C3 | 0.0 | 134.0 | +42 | −90.9 | −15.5 |
| Pipe | C4 | 0.0 | 268.1 | +42 | −99.4 | −21.5 |
| I-Beam | C2 | 0.0 | 46.3 | −600 | −90.4 | −5.3 |
| I-Beam | C3 | 0.0 | 92.5 | −600 | −98.2 | −12.2 |
| I-Beam | C4 | 0.0 | 185.0 | −600 | −97.1 | −18.2 |
| Plate | C2 | 0.0 | 130.8 | +0 | −81.7 | −15.8 |
| Plate | C3 | 0.0 | 261.6 | +598 | −78.0 | −21.8 |
| Plate | C4 | 0.0 | 2616.3 | +598 | −16.8 | −27.9 |

The bow never sticks, as the design said. The objects' own pitch offsets show up even with the sliding bow: Pipe +42 c, I-Beam −600 c, Plate up to a tritone (its lowest reached mode is not at the key). So the spec's "pitch" check has to compare against each object's own fundamental at that key, not the played key.

### Task 1.3: the prototype (Decisions 1 and 3, test-only switch)

As built for the prototype: `BowExciter::process_contact(prediction, y_ref)` solves the MSW intersection in closed form against the voice's contact prediction:
- The admittance is `Y = compliance · velocity_scale`. It already carries the envelope, the governor and Pressure.
- The friction law is `μ(u) = μd + (μs − μd)·v0/(v0 + |u|)`, with `μs = 0.4 + 0.3·rosin`, `μd = 0.2 + 0.1·rosin` and `v0 = 0.2 · v_b`.
- Each slip side gives a quadratic; the solver takes the nearest root, with stick/slip hysteresis.
- The bow speed is `Bow Speed × 2e-3`, in the surface's units.
- The normal force is `ratio · v_b / (Y_ref · Δμ)`. `Y_ref` is the admittance without the envelope, governor or Pressure, so the ratio is a dimensionless position in Schelleng's region.
- Optionally there is a "hair" one-pole on the applied force, at `hair × f0`.

Default controls (strike position 0.5, Bow Pressure as the ratio):

| Object | Note | Stick % | Slips/s | Slip interval (periods) | f0 Hz | Subharmonic dB | Level dBFS |
|---|---|---|---|---|---|---|---|
| Taut Cable | C2 | 32.5 | 298 | 0.093 | 26.8 | −0.2 | −4.1 |
| Taut Cable | C3 | 28.2 | 1004 | 0.052 | 51.6 | −21.9 | −4.9 |
| Taut Cable | C4 | 40.7 | 1712 | 0.011 | 21.4 | — | −7.5 |
| Pipe | C2 | 26.4 | 404 | 0.037 | 18.5 | — | −3.5 |
| Pipe | C3 | 33.7 | 968 | 0.057 | 53.7 | −25.9 | −5.5 |
| Pipe | C4 | 53.4 | 1326 | 0.015 | 24.5 | −8.2 | −8.2 |
| I-Beam | C2 | 17.1 | 472 | 0.036 | 20.4 | — | −3.7 |
| I-Beam | C3 | 24.9 | 902 | 0.269 | 248.0 | −17.2 | −3.5 |
| I-Beam | C4 | 32.7 | 1802 | 0.029 | 51.2 | −15.4 | −6.0 |
| Plate | C2 | 56.8 | 364 | 0.043 | 25.2 | −3.0 | −7.8 |
| Plate | C3 | 65.5 | 740 | 0.236 | 246.3 | −22.8 | −10.7 |
| Plate | C4 | 56.7 | 1478 | 0.090 | 195.6 | −5.4 | −22.1 |

The stick fractions are in the spec's 20–90 % band (except I-Beam C2, at 17 %). But nothing slips once per period: the slip rate locks to a high mode (≈ 1 kHz on Taut Cable and Pipe C3), and the note's lowest strong peak sits at 18–54 Hz (noise and rattle, not a pitch). The "subharmonic within 20 dB" bound fails in 8 of 12 cells. Task 1.3's gate does not hold.

What else was tried, all on C3:
- **Force ratio 0.05–4** (Taut Cable, Plate, at position 0.5). The slip rate stays locked near 1 kHz on Taut Cable at every ratio. Plate reaches one slip per period (0.99) only at ratio 0.1, at −25 dBFS. From ratio 2 up, both go raucous (sub −2 to −5 dB).
- **Strike position 0.12 instead of 0.5.** At 0.5 the strike weight of every even mode is 0, so the bow can't drive the octave. At 0.12, Taut Cable is pitched at 134 Hz (sub −35 to −42 dB) for ratios 0.1–0.4, but it slips 5–6 times per period (interval 0.16–0.19 periods). Pipe locks to 1.3 kHz (one slip per *that* period, sub −22 dB). I-Beam and Plate don't settle.
- **Governor off.** Taut Cable at position 0.12, ratio 0.2: regular stick runs of 12–19 samples every 97–100 samples (≈ 490 Hz, the 4th mode), against a period of 366 samples. With the governor on, its gain falls to 0.25–0.27 and the stick bursts turn irregular.
- **4× modes** (mode count scale 4). No better.
- **Hair filter at 3 × f0 and 6 × f0.** It lowers the slip rate (Taut Cable C3 1004 → 340 slips/s), but it does not reach one per period, and the low peaks get worse (sub −2 to −10 dB in most cells).

Why it doesn't hold, as far as the numbers show:
- A bowed string gets one slip per period because its reflections return in phase after one period, and all its partials are harmonic and comparably damped.
- These banks are sparse: 8 modes at C3 on the default patch, with gains falling as about 1/n^1.3, and long, similar decays (≈ 1.9 s on Taut Cable).
- Several objects are inharmonic (I-Beam, Plate, Pipe's offset).
- The contact's one-sample admittance is dominated by the high modes. So the friction loop locks onto whichever high mode gives the fastest restoring response, not onto the period.
- The drive governor, which bounds the voice's pre-clamp level, then modulates the force inside the loop.

# Corrosion Architecture (current state)

This document describes the **as-built** structure, signal flow, and engineering
contracts of the Corrosion industrial physical-modeling synthesizer. It is
written against the code in `src/` as of 2026-11-14 and is intended to be accurate
to what actually ships, not to the aspirational DSP described in
`docs/original-specs/`. Where the implementation is a deliberate approximation
of a spec, that is called out explicitly.

> Companion documents:
> - [Corrosion Internals](https://github.com/GerMP21/Corrosion-VST/wiki) — the repository's GitHub Wiki, written in `docs/internals/`: a detailed, readable explanation of how every part works, page by page, each naming its source files. This file stays the as-built record with history and measurements; the wiki explains.
> - `FABLE-CODE-REVIEW-2026-11-14.md` (repository root) — the current code review of the plugin; its open findings are tracked in `docs/BACKLOG.md`. The earlier reviews, every finding closed, are `docs/archive/FABLE-CODE-REVIEW-2026-07-07.md` (each fixed finding names its OpenSpec change) and `docs/archive/CODE-REVIEW-2026-05-27.md`.
> - `docs/original-specs/` — DSP design notes (some aspirational; see status banners).
> - `docs/PRD.md` — product requirements (MVP-era, see its status section).
> - `docs/BACKLOG.md` — open work only.
> - `openspec/specs/` — the requirements of every archived change.

---

## 1. Signal Chain

The audio path is a strict per-sample loop inside the host `process()` callback
(`src/lib.rs`). The exciter↔resonator interaction is per-sample by design; the
global post chain is **also** per-sample today (see §9).

At a glance (the detailed chain is in the diagram further down):

```mermaid
flowchart TB
    IN["MIDI notes<br/>host or editor keyboard"]
    VM["VoiceManager<br/>16 voices"]
    EXC["Exciter<br/>1 of 16 models"]
    RES["Modal resonator<br/>1 of 9 objects"]
    MIX["Voice mix<br/>DC blocker, master drive"]
    POST["Post chain<br/>filter, drive, body, spread, space"]
    CLIP["Diode clipper"]
    LIM["Output gain and limiter"]
    OUT["Stereo output"]

    IN --> VM --> EXC
    EXC -->|"force"| RES
    RES -->|"motion"| EXC
    RES --> MIX --> POST --> CLIP --> LIM --> OUT
```

Below the host API the path is one function, `Corrosion::process_block`:
`begin_block` (per-buffer setup: drive and output-gain smoother targets,
limiter configuration, post-chain parameters with macro biases, live controls
of held voices), then for each sample the MIDI events due at it,
`render_frame_unlimited` (voices → mix DC blocker → master drive → post chain → output gain) and
`limit_frame`. `process()` calls it with the host's buffer and events, and
`offline::PresetRenderer` / `offline::render_preset` with a real plugin
instance holding a preset, in 512-sample blocks. So `render_presets`, the audition WAVs in `output/` and the
preset level checks hear exactly what the plugin outputs
(`h13-render-presets-through-post-chain`). `reset()` starts the master-drive
smoother at Drive plus the Violence bias, where `begin_block` aims it.

**The voice mix carries no DC** (`block-voice-mix-dc`). Each mode is a
coupled-form resonator whose output has a non-zero gain at 0 Hz, so a
one-signed force (a bow's pressure, a mallet's long contact) leaves a static
deflection under the ringing: up to ~47 % of a bowed patch's output power,
and a felt mallet's ~60 ms thump. `dsp::StereoDcBlocker`, a second-order
Butterworth high-pass at 10 Hz (`VOICE_MIX_DC_CUTOFF_HZ`, bilinear with a
prewarped cutoff, `f64` coefficients and state), removes it from the voices'
stereo sum before the master drive, so the drives and the clipper see a
centred signal. It costs 0.05 dB at 30 Hz; a held bow keeps under 2 % of its
RMS as DC and a felt mallet's largest 20 ms mean drops 16.6 dB. It is rated
in `initialize` and `begin_block` and cleared by `reset()` and the panic
clear. DC that later stages create (the asymmetric drives and the diode
curve) is theirs to handle.

The flowchart below is the same chain at a glance (GitHub renders it); the
text diagram after it has the same stages, for reading in a terminal.

```mermaid
%%{init: {"theme": "base", "themeVariables": {"fontFamily": "JetBrains Mono, ui-monospace, monospace", "fontSize": "12px", "primaryColor": "#EDEAE3", "primaryTextColor": "#111111", "primaryBorderColor": "#111111", "lineColor": "#111111", "clusterBkg": "transparent", "clusterBorder": "#111111", "edgeLabelBackground": "#F7F5F0"}}}%%
flowchart TD
    midi(["MIDI Note Event"]):::io
    vm["<b>VoiceManager</b> (MAX_VOICES = 16)<br/>16 fixed voices · steal tails, then held notes ≥ 100 ms<br/>only is_rendering() voices are summed"]:::accent
    midi --> vm
    vm -->|per active voice| env

    subgraph perVoice["Per Active Voice"]
        env["<b>Force envelope</b><br/>AR · ADSR · MSEG"]:::plain
        exc["<b>Exciter (1/16)</b><br/>family dispatch"]:::accent
        bus["<b>Interaction Bus</b><br/>spatial coefficients"]:::plain
        res["<b>ModalResonator</b><br/>N second-order modes<br/>+ per-mode strike coeffs"]:::plain
        shape["<b>rattle (damage)</b><br/>+ velocity highpass boost · clamp / denormal"]:::plain
        env --> exc
        exc <-->|"force / displacement / velocity"| bus
        bus --> res
        res --> shape
    end

    sum["<b>Σ voices</b><br/>sum active voices"]:::plain
    dc["<b>StereoDcBlocker</b><br/>10 Hz 2nd-order Butterworth · L &amp; R"]:::plain
    drive["<b>apply_drive()</b><br/>master / exciter drive · L &amp; R"]:::accent
    shape --> sum
    sum --> dc
    dc --> drive
    drive --> filt

    subgraph post["PostProcessingChain"]
        filt["<b>Ladder filter</b><br/>per channel"]:::plain
        lorenz["<b>Lorenz drive</b><br/>per channel"]:::plain
        body["<b>FEM body</b><br/>on (L+R)/2 · × BODY / 5"]:::plain
        add(("#43;")):::plain
        spread["<b>HRTF spread</b>"]:::plain
        space["<b>Space</b><br/>Factory | Spring | Echo"]:::plain
        quality{"Quality mode?"}:::accent
        clip["<b>OversampledClipper (per ch.)</b><br/>diode stage"]:::accent
        filt --> lorenz
        lorenz --> add
        lorenz -->|"mono sum"| body
        body -->|"added to L and R"| add
        add --> spread
        spread --> space
        space --> clip
        quality -.->|"Eco 1× · Normal 4× · High 8× · Render 16×"| clip
    end

    out_gain["<b>× output_gain → Hard clamp or Lookahead limiter</b><br/>both at ±Analog Ceiling (default 0.9661 ≈ −0.3 dBFS)"]:::accent
    out(["Stereo Output"]):::io
    clip --> out_gain
    out_gain --> out

    classDef io fill:#FEF3C7,stroke:#D97706,stroke-width:1.5px,color:#D97706,font-weight:bold
    classDef accent fill:#FEF3C7,stroke:#D97706,stroke-width:1.5px,color:#111111
    classDef plain fill:#EDEAE3,stroke:#111111,stroke-width:1px,color:#111111
    style perVoice fill:none,stroke:#111111,stroke-width:1px,stroke-dasharray:5 3,color:#555555
    style post fill:none,stroke:#D97706,stroke-width:1.5px,stroke-dasharray:5 3,color:#D97706
    linkStyle 3 stroke:#D97706,color:#D97706
    linkStyle 17 stroke:#D97706,stroke-dasharray:3 2
```

```text
MIDI Note Event
      │
      ▼
┌──────────────────┐
│  VoiceManager     │  16 fixed voices; steal tails, then held notes ≥100 ms
│ (MAX_VOICES = 16) │  only voices with `is_rendering()` are summed
└────────┬──────────┘
         │  per active voice:
         ▼
┌──────────────────┐   force/displacement/velocity   ┌──────────────────┐
│   Exciter (1/16) │◀────────────────────────────────│  Interaction Bus  │
│  family dispatch │────────────────────────────────▶│  spatial coeffs    │
└──────────────────┘                                  └─────────┬─────────┘
                                                                │
                                                                ▼
                                                  ┌──────────────────────────┐
                                                  │     ModalResonator        │
                                                  │  N second-order modes      │
                                                  │  + per-mode strike coeffs  │
                                                  └─────────────┬─────────────┘
                                                                │
                          rattle (damage) + velocity highpass boost + clamp/denormal
                                                                │
                              Σ voices  ─────────────────────────┘
                                       │
                                       ▼
                         StereoDcBlocker (10 Hz, 2nd-order Butterworth, L & R)
                                       │
                                       ▼
                         apply_drive() (master/exciter drive, L & R)
                                       │
                                       ▼
┌─────────────────────────────────────────────────────────────────────┐
│                       PostProcessingChain                              │
│  L/R: ladder filter → Lorenz drive (one per channel) ───┐             │
│  FEM body on (L+R)/2, × BODY amount, added to both ─────┤             │
│  → HRTF spread → Space(Factory|Spring|Echo) →            │             │
│  OversampledClipper (per channel, half-band IIR 1/4/8/16×)            │
└─────────────────────────────────────────────────────────────────────┘
                                       │
                                       ▼
                        × output_gain → Hard clamp or Lookahead limiter
                                       │  both at ±Analog Ceiling (default 0.9661 ≈ −0.3 dBFS)
                                       ▼
                                 Stereo Output
```

### Per-Sample Voice Loop (`Voice::process_sample[_stereo]`)

Both entry points run one pipeline, `Voice::render_frame`, generic over `Frame`
(`f32` or `(f32, f32)`), and the resonator's run `ModalResonator::run_modes`,
generic over `ModeSum`; each compiles to its own loop
(`merge-mono-stereo-render-paths`, review O7).

1. **Render gate** — return early if `!rendering` (idle/decayed voices cost nothing).
2. **Force envelope** — one of three families (see §6): one-shot AR (Hit), ADSR
   (Specialty), or 6-stage MSEG (Friction).
3. **Exciter** — selected model is fed the resonator's current displacement and
   velocity (`get_displacement()` / `get_velocity()`), producing a force.
4. **Resonator** — force is distributed across modes by strike-position
   coefficients and the coupling blend, then each second-order mode is advanced.
5. **Damage rattle** — amplitude-gated noise injected when `damage > 0`; in the stereo path each channel draws its own noise at the same gain (`m17-decorrelate-damage-rattle`, 2026-12-05), the mono path one stream.
6. **Velocity highpass boost** — velocity-scaled spectral lift.
7. **Clamp + denormal flush** — output bounded to [-1, 1]; `DENORMAL_FLUSH` trick.
8. **Peak-hold / tail tracking** — drives voice stealing and tail deactivation
   (`TAIL_ENERGY_THRESHOLD = 1e-4`, `TAIL_DEACTIVATE_FRAMES = 4800`).

---

## 2. Module Map

```text
src/
  lib.rs              Plugin trait impls, MIDI routing, apply_drive, output limiter,
                      per-sample post-chain parameter updates; `filter_state` migrations
  tests/              Unit tests of lib.rs, one file per module
  params.rs           CorrosionParams: 150 host parameters
  params/
    constructors.rs   One constructor per parameter (`<id>_param`)
    enums.rs          ExciterType (16), Object (9), QualityMode (Eco/Normal/High/Render),
                      PlayMode, and the parameters shown as names, factors or units
  voice/
    mod.rs            Voice: 16 exciter slots + ModalResonator + 3 envelope models,
                      VoiceControls snapshot, midi_to_hz, tail/rendering lifecycle
    envelope.rs       Force envelopes (AD, ADSR, MSEG wiring), EnvShape, SnapEase
    expression.rs     Bend, tuning, address, choke, pressure, mod wheel
    render.rs         Per-sample pipeline: exciter dispatch, governor, rattle, render_frame
    manager.rs        VoiceManager: 16-voice pool, tiered stealing (tails → held ≥100 ms → oldest), idle gating
  dsp/
    mod.rs            Re-exports
    interaction.rs    BidirectionalInteractionBus, InteractionState,
                      mode_coefficient_1d, sine_harmonics (the moving-position
                      recurrence), fundamental lock, wander
    transforms.rs     Newtypes: SizeScale, RustAmount, DamageAmount,
                      ThicknessAmount, HeatAmount, SludgeAmount (bounded/sanitized)
    profile.rs        ModalModeSpec + transform methods (scaled_for_size, corroded,
                      thickened, heated, sludge_loaded, damaged, retuned, adjusted_for_controls)
    profiles/         Per-object modal mode tables (pipe, plate, tank, chain, ibeam,
                      taut_cable, coil_spring, sheet_metal, industrial_cog)
    resonators/       core.rs (ModalResonator, SecondOrderMode, ResonatorCore trait,
                      ResonatorCoefficients, CharacterParams) + per-object
                      ResonatorAlgorithm generators (sole resonator path)
    envelopes/        mod.rs: 6-stage MSEG, Stage, LoopMode
    exciters/         16 exciters (bow, hand_strike, felt_mallet, hard_mallet,
                      drumstick, wire_brush, metal_pipe, metal_chain, stiff_point,
                      heavy_grinding, corrugated_drag, tension_rise, other_specialty
                      [pneumatic_jet, electromagnetic_hum, tension_snap, particle_rain])
    post_processing/  ladder_filter, lorenz_drive, fem_body, hrtf_spread, space
                      (FactoryReverb/SpringReverb/FactoryEcho), oversampled_clipper
                      (diode stage) + half_band (polyphase IIR), lookahead_limiter,
                      post_chain (PostProcessingChain + PostQualityMode)
    utils/            budget (mode-count estimates), body, contact (implicit contact
                      solver), dc_blocker (voice mix), deterministic_excitation,
                      noise (xorshift32), rate (48 kHz-reference conversions)
  gui/
    controls.rs       Control tables, slot specs, selector options and `help_for`
                      (ⓘ text) with no egui dependency, so the CI lane and the guide
                      exporter reach them
    palette.rs        Editor colours as `[u8; 3]`, mirrored by web/theme/tokens.css
    file_dialog.rs    Import/Export's system file dialogs (`rfd`, plugin GUI only;
                      XDG portal then zenity on Linux, no GTK): own thread polled
                      per frame (modal on the main thread on macOS); an empty answer
                      under 250 ms means no dialog was shown
    fonts.rs          The editor's fonts (`replace-editor-fonts`): Inter for the
                      interface, IBM Plex Sans SemiBold for the brand block, and
                      Corrosion Icons, a 5-glyph TrueType font built in code for
                      the triangles egui draws as text (the submenu arrow ⏵);
                      `UI_EM_SCALE`; files and licenses in assets/fonts/
    editor/           The editor's parts: widgets, header, browser, exciter_column,
                      resonator_column, processing_column, keyboard, tests
    editor.rs         egui editor: window, layout, UI scale (50–150 % in 5 % steps, `UI_SCALE_CHOICES`; the original five keep indices 0–4, the added steps are 5–20; default 75%: 810×630,
                      of which 54 are the keyboard strip;
                      a change asks the host to resize; the layout never exceeds the
                      window's width), quality,
                      play and limiter mode selectors, a macro strip (Mass,
                      Corrosion, Violence, Brightness), resonator Brightness,
                      Thickness, and Sync (shows "Off" or its division).
                      `editor_covers_every_parameter` renders the editor
                      headlessly for every exciter, object and space mode, and
                      fails if a parameter has no control and isn't on
                      `HOST_ONLY_PARAMS` (with its reason).
  gui_notes.rs        Editor keyboard → audio thread: EditorNotes (lock-free SPSC
                      ring, release-all flag, held-note mask), NoteSender (GUI side),
                      EditorNoteState (audio side); no GUI dependency
  kit/                Kit mode: KitPad / KitState (stored pads), Pad, seqlock KitTable
  guide/              Guide data exporter (parameters.json, models.json), clip plan
                      (clip_plan.rs, RECIPES), control-response measurement
                      (control_response.rs)
  web/                Browser host (`web-host` / `web-gui` features): WebEngine,
                      command/report protocol, editor-side bridge
  presets/
    mod.rs            Preset save/load + sanitization + JSON migrations; user presets:
                      recursive listing (UserPreset, ≤ 4 levels), folders, save into a
                      subfolder (never outside the user folder), open_folder;
                      import_preset_files (copies files that load, numbered on a
                      name clash, never overwrites) and export_preset (what Save
                      writes, to any path)
    browser.rs        In-memory user preset store (the web app's, same folder rules)
    factory/          The factory bank in code (reorganize-factory-presets):
      mod.rs          bank(), layout, levelling (TARGET_RMS 0.13), quality floor
      curated.rs      60 hand-designed presets (bass, lead, chords, drones, percussion)
      drums.rs        10 factory drum kits (12 GM pads each)
      experimental.rs 16 × 9 generated presets, seeded, varied by parameter ID
      levels.rs       Output and seed try per preset, written by seed_presets
      reseed.rs       What the seeder keeps, re-levels and re-draws
      measure.rs      Offline measurement helpers (FFT, peaks, flatness, RMS windows)
      character.rs    Folder character checks
      tests.rs        Bank tests: counts, grid, determinism, variation, disk equality,
                      floor, character
  offline/
    mod.rs            OfflineRenderer, comparison/rust/damage suites,
                      AliasingReport + analyze_post_chain_aliasing (DFT residual proxy)
    preset.rs         render_preset: a preset through the plugin's own output
                      path (Corrosion::process_block, 512-sample blocks)
  randomizer/
    mod.rs            Parameter randomization helpers
  bin/
    render.rs         CLI: --suite family|rust|damage|all|aliasing
    render_presets.rs CLI: preset batch renderer → stereo WAVs via offline::render_preset
                      (walks --preset-dir's subfolders: the default renders the whole factory bank)
    seed_presets.rs   Levels and writes the factory bank and levels.rs
    export_guide_data.rs   Writes the guide's parameters.json and models.json
    render_guide_clips.rs  Renders the guide's clips and clips.json
```


### Factory bank

`presets::factory` builds every factory preset in code; `seed_presets` only levels and writes them. The bank tests build the same presets, so they don't depend on the files, and one test checks the files on disk equal the code byte for byte.

- **Layout.** `presets/factory/<folder>/<slug>.corrosion-preset`. The curated folders are `bass`, `lead`, `chords`, `drones` and `percussion` (12 each). Experimental presets are at `experimental/<exciter>/<object>`. The folder is the category: there's no category field in the file.
- **Experimental generator.** It draws every parameter except output, quality mode, limiter mode, ceiling and UI scale (`EXPERIMENTAL_FIXED_IDS`), from playable ranges. The seed is SplitMix64 over (exciter, object, seed try), mixed with a hash of the parameter ID. Values are written by parameter ID into the preset JSON and parsed back, which clamps them like a loaded file. The exciter slot and object character lists mirror the editor's panels, and a GUI-lane test keeps them equal. Continuous exciters play in Drone mode half the time.
- **Levelling.** One render of a held middle C (2 s, velocity 100) at Output 1 gives the gain to `TARGET_RMS`. The level before the limiter scales with Output. A second render of the same note at velocity 127 caps Output, so its 99th-percentile sample sits at 0.995 × the ceiling. The quality floor then checks: finite samples, RMS within ±6 dB of the target, and ≤ 1 % of samples over the ceiling at both velocities. The velocity-127 note must also sit no more than 12 dB under the target. An experimental preset that fails is re-drawn with the next seed (up to 8 tries). A curated one stops the seeder. The chosen Output and seed try go to `levels.rs`, so `bank()` reproduces the files without rendering.
- **Character checks** (`character.rs`), on offline renders through the plugin's output path:
  - bass: ≥ 70 % of the energy under 500 Hz at C2;
  - lead and chords: the strongest peak within 50 cents of C3, C4 or C5;
  - chords: the first six partials within 15 cents of harmonics, ≥ −20 dB at 2 s, flatness < 0.1;
  - drones: the 8th second within 6 dB of the 2nd;
  - percussion: ≤ −30 dB at 1.5 s while held.
- **Browser.** The editor walks the embedded `include_dir!` tree into entries with a display folder (`["Experimental", "Bow"]`). A pure `menu_tree` turns them into nested `ui.menu_button` submenus. The arrows step within the current preset's folder. The user list is re-read when the menu or the Save folder selector opens, because the editor state outlives the window. **Import…** and **Export…** (`add-preset-import-export`, plugin only: the web app has its own Open preset… and Download preset) open the system file dialog through `gui::file_dialog`, disabled while one is open; Import copies into the Save row's folder and loads the last preset, Export names the preset after the chosen file. Import and the user-folder scan refuse files over `MAX_PRESET_FILE_BYTES` (4 MB) from their size, before reading them, and count them as skipped (`harden-preset-file-input`, review N11; a full 128-pad kit is about 0.5 MB). A missing dialog (some Linux desktops have no portal or zenity) shows a message pointing to Open folder.

---

## 3. Real-Time Safety Contract

The audio callback guarantees:

- **No heap allocation** — covers note-on (every object × quality mode × exciter),
  voice stealing, note-off tails, live expression, and `reset()`. Each voice's
  `ModalResonator` preallocates `MAX_MODES` (largest profile × 4 scale cap × 2
  damage companions = 96) and `rebuild_in_place` refills it at note-on; streaming
  exciters (wire brush, metal chain, particle rain) preallocate to their clamps.
  Verified by `tests/no_alloc.rs` in **debug** builds only — the checking
  allocator is installed under `debug_assertions`, so `--release` runs pass
  vacuously. The non-Windows build enables nih_plug's `assert_process_allocs`
  feature (`Cargo.toml` target cfg); on Windows CI turns it on for `no_alloc`
  alone, and `the_checker_is_armed` proves the checker is installed (§10).
- **No locks / blocking / I/O / logging** in `process()`.
- **Fixed voice array** — 16 `Voice` instances (`MAX_VOICES`), each owning all 16 exciter structs
  so dispatch is a `match` on an integer (no trait objects, no allocation).
- **Bounded loops** — modal banks have fixed sizes; MSEG stages are bounded.
- **Denormal protection** — `DENORMAL_FLUSH` add/subtract at the voice boundary;
  resonator coefficients clamp `decay_seconds` to `f32::EPSILON`.
- **NaN/Inf guards** — every voice output is checked with `is_finite()` and
  flushed to zero before leaving the voice.
- **NaN-safe stealing** — within its stealing tier (released tails, then pedal-held
  notes, then held notes past the 100 ms protection window), a non-finite `peak_hold` sorts as the
  quietest voice (`comparable_peak_hold`), so a corrupted voice is reclaimed rather
  than panicking. Young held notes are ordered by age only.

Post-chain parameters are applied once per buffer (`apply_post_chain_params`,
called from `begin_block`); the filter, drive, echo and diode smoothers glide
between them at audio rate. The chain's and the output limiters'
`set_sample_rate` run only when the host rate changes (`post_chain_rate`,
`limiter_rate`, cleared in `initialize` and `reset`;
`trim-post-chain-per-sample-work`, review O1). Called every block, they cost
every stage's `exp()`/`tan()` rebuild and re-primed the Space delay glides,
so automated Delay Time, Factory Size and Tank Size jumped at the next block
(14.1× and 4.5× the steady step through `begin_block`, now under 2.5×). The
filter refreshes its coefficients itself when Component Tolerance changes, so
back at 0 the exact cutoff applies in that block (the old per-block call ran
before the new tolerance arrived and left the drifted cutoff one more block).

---

## 4. Voice Lifecycle

```text
Idle ──note_on──▶ Active(rendering) ──note_off──▶ Tail(rendering) ──peak<thr for 4800 frames──▶ Idle(!rendering)
                       │                               │
                       └─ steal if pool exhausted      └─ resonator decays naturally; exciter released
```

- **note_on**: snapshot parameters into `VoiceControls`, rebuild the resonator
  via the algorithmic generator configured by the object's character params
  (see §5), configure interaction params, trigger the selected exciter, init the
  envelope. Sets both `active` and `rendering` true.
- **note_off**: clears `active`, releases the exciter and force envelope; the
  resonator tail keeps `rendering` true until it decays.
- **Tail deactivation**: when `!active` and `peak_hold < TAIL_ENERGY_THRESHOLD`
  for `TAIL_DEACTIVATE_FRAMES`, both `active` and `rendering` go false and the
  voice stops costing CPU. (`is_rendering()` is the idle-CPU optimization.)
- **Stealing**: `VoiceManager` prefers a free (`!is_rendering`) slot. If none,
  it steals by tier (`steal_index`): released tails, then pedal-held notes, then
  held keys at least 100 ms old (`STEAL_PROTECTION_SECONDS`), each giving up the
  quietest `peak_hold` (NaN counts as quietest, the oldest loses ties), then
  younger held keys, oldest first.
- **Sustain pedal** (`VoiceManager::set_sustain`, CC64 ≥ 64): a key-up while
  the pedal is down marks the voice `pedal_held` instead of releasing it, so it
  stays `active`; lifting the pedal releases every pedal-held voice. A re-strike
  of a pedal-held note releases the older instance. Stealing tiers are released
  tails, then pedal-held notes, then held keys past the protection time, then
  younger held keys. CC123 (`all_notes_off`) releases every held key through the
  same key-up path, so the pedal still applies.
- **All Sound Off** (CC120): `Corrosion::start_panic` fades the output over
  `PANIC_FADE_SECONDS` (5 ms) in `render_frame_unlimited` (an out-of-line branch,
  skipped when idle), then clears voices (`VoiceManager::silence`, which keeps
  pedal, mod wheel, bend and pressure), the post chain and the lookahead
  limiters in place. CC121 lifts the pedal and returns mod wheel, bend and
  channel pressure to rest (`m13-sustain-pedal-and-panic`).
- **Note addressing** (`m12-per-note-expression`): each voice stores the host's
  `voice_id` and `channel` from its note-on (`VoiceManager::note_on_addressed`,
  `NoteAddress`). Note-off, `PolyPressure`, `PolyTuning` and `Choke` share one
  rule: the voice with the event's voice ID, or, when the event has none or no
  voice has it, key and channel (note-off: the oldest held voice; pressure: the
  first sounding voice; tuning and choke: every sounding voice on that key).
  The plugin sends no voice-terminated event, so a host may reuse an ID while
  the old note's tail still sounds: among voices with the same ID, the held
  note wins over a tail, then the newest.
  Per-note tuning is stored on the voice and added to the channel bend before
  `pitch_bend_semitones_to_factor` (±24 semitones together), so it retunes
  through the same exact path and a held value is skipped like a held bend.
  A choke releases the note and fades the voice linearly over
  `CHOKE_FADE_FRAMES` (96 at 48 kHz, 2 ms at any rate), then resets it to idle;
  the fade is an out-of-line branch in the per-sample voice loop. Channel MPE
  is out of scope: channel bend, pressure and CC1 stay global.
- **Object per note** (`handle_note_event`): in Tonal and Drone note modes the
  Object parameter picks the object, through `note_setup` (profile, size, rust,
  damage, exciter and `VoiceControls` from the live parameters). In **Kit** mode
  the key's pad does (see "Kit mode" below); a key without a pad is silent.
  (The old Kit mode's 10-note object slots, `note_to_kit_object`, were removed
  by `per-key-kits`.)

---

## 5. Resonator Model

`ModalResonator` holds `Vec<SecondOrderMode>`. Each mode is a damped
two-pole resonator, run in coupled (complex one-pole) form:

```text
z[n] = p·z[n-1] + g·x[n],   y[n] = Im z[n]
p = r·e^{iω},   g = b0·(sin ω / ω)·(cot ω + i)
ω = 2π·f / sample_rate
r = exp(−1 / (decay_seconds · sample_rate))
b0 = gain · (48 000 / sample_rate)²
```

Its impulse response, `(b0/ω)·rⁿ·sin(ω(n+1))`, has the direct-form biquad's
poles (`ResonatorCoefficients`: `a1 = −2r·cos ω`, `a2 = r²`). The ring
amplitude is `b0/ω`, the continuous oscillator's, rather than the discrete
`b0/sin ω`, so a mode's level doesn't depend on the rate and doesn't blow up
next to Nyquist (`resolve-exciter-tradeoffs`). The coupled form is used for
two reasons:
- Retuning a mode (sheet warp, cable drop, pitch bend) rotates its state
  without changing its magnitude, so it can't pump energy in. In direct form
  the sheet warp diverged.
- The frequency comes from `r·sin ω`, not `−2r·cos ω ≈ −2`, so low,
  long-ringing modes stay accurate in f32 up to 192 kHz. The coefficients are
  computed in f64.

The `(48 000 / fs)²` input scale keeps the level independent of the host
sample rate: the mode stands in for a force-driven oscillator, whose
discretized force term scales with `dt²`. Without it, a force lasting a fixed
time rang the mode at a level ∝ fs² (+12 dB at 96 kHz). At 48 kHz the factor
is exactly 1. `decay_seconds` is a 1/e time constant (T60 ≈ 6.9·τ).

**Top of the band.** A mode's output is weighted by `band_fade`: 1 below
0.9·top, 0 at or above the top, raised-cosine in between, where the top is
`min(20 kHz, 0.45·fs)` (18–20 kHz at 44.1 kHz and above). It is evaluated
from the mode's current frequency, so a mode retuned across it fades instead
of switching on or off. (It replaced a hard cut at the top, which clicked on
retune and hid the contact runaway that implicit contact now fixes.)

**Unsoundable modes are pruned.** At note-on, after the material transforms
and before the bank is filled, every mode that can never sound is dropped
(`h11-prune-unsoundable-modes`):
- its frequency is at or above `PRUNE_MAX_FREQUENCY_HZ` = 80 kHz, the band top
  (20 kHz) at the lowest pitch a note can be tuned to (×0.25). Object dynamics
  only raise pitch, so such a mode can't reach the band during the note. The
  limit is in hertz, so the bank is the same at every sample rate;
- or its decay time constant is under `PRUNE_MIN_DECAY_SECONDS` = 0.1 ms (gone
  in about five samples at 48 kHz). The generators' negative decay formulas
  (Pipe's `1.5 − 0.15·n`, Plate's `0.4 − 0.02·(m + n)`) land here after their
  `max(ε)` rescue.

The prune compacts the preallocated spec buffer in place (no allocation), and
each kept mode keeps its brightness weight from the full bank, so dropping
modes doesn't re-tilt the ones that stay. A pitch bend never rebuilds the bank,
so a bent note keeps every mode it started with. At normal sizes only Pipe and
SheetMetal lose modes; small sizes push the other objects' upper modes past
80 kHz too.

**Bank normalization.** At note-on, after the material transforms, every bank
is scaled to one strike level (`STRIKE_LEVEL_REF`, the default Pipe C4
patch's), whatever the object, pitch, quality mode, damage or character
settings. Relative mode gains, and so the timbre, are kept.
- The level is estimated as `‖A‖_1.3`, with `A_i = |w_i · fade_i · b0_i / ω_i|`:
  mode i's ring amplitude under a one-sample impulse, weighted by the
  strike-position coefficient `w_i` that `process_sample` applies.
- The p = 1.3 norm sits between the incoherent (p = 2) and the coherent (p = 1)
  sum of the modes, and tracks the measured peak within about 4 dB.
- It is O(modes) and allocation-free (`normalize_strike_level`).
- Live damping and brightness, and a non-default strike position, act after
  normalization, so they still change the level as they should.

The resonator is built by a single path (algorithmic), then transformed:

- **Algorithmic generator**: each object's `ResonatorAlgorithm`
  (`PipeResonator`, `PlateResonator`, … `IndustrialCogResonator`), configured by
  that object's curated **character** params, generates the modal bank for the
  MIDI pitch.
- **Transform chain**: the generated modes then run the same transforms in order
  (rust → thickness → heat → sludge → damage) plus `res_damping`/`res_brightness`.

Coefficients are cached and rebuilt on sample-rate change. Transformation macros
and character params are applied at note-on and stay fixed for the duration of the
note; the Cable/Sheet **dynamic hooks** are the exception (see below).

> **Approved change (decided 2026-05, implemented 2026-05-27).** The former dual
> path was consolidated: the **algorithmic path is now the only path**,
> `complex_algo` was removed, and a **curated set of 14 per-object "character"
> parameters** is exposed (Pipe Diameter, Plate Aspect/Stiffness, Tank
> Volume/Cavity Mix, Chain Link Mass/Instability, IBeam Shear, Cable Braid/Tension
> Drop, Spring Dispersion/Slosh, Sheet Thinness, Cog Dissonance). Profile tables
> are kept as `mode_count`/budget/test metadata only and no longer drive sound.
> The two generator pitch gaps (Chain ignored the note; Tank's cavity was a fixed
> Hz) are fixed, and the per-sample dynamic hooks (`TautCable` amplitude→pitch,
> `SheetMetal` warp) run in `ModalResonator::process_sample[_stereo]`, scaling each
> mode from its immutable base frequency (allocation-free). The default object
> timbres changed as a result.

Nine object profiles ship: **Pipe, Plate, Tank, Chain, IBeam, TautCable,
CoilSpring, SheetMetal, IndustrialCog**.

---

## 6. Exciter System

Sixteen exciters dispatch by integer (`ExciterType`, IDs 1–16). Each owns its
DSP state and is fed the resonator's contact displacement/velocity each sample so
the interaction is genuinely bidirectional (not feed-through). Families drive the
force-envelope choice:

| Family | Members | Envelope |
|---|---|---|
| Hit | HandStrike, FeltMallet, HardMallet, Drumstick, WireBrush, MetalPipe, MetalChain | one-shot AR |
| Friction | Bow, StiffPoint, HeavyGrinding, CorrugatedDrag, TensionRise | 6-stage MSEG (loopable) |
| Specialty | PneumaticJet, ElectromagneticHum, TensionSnap, ParticleRain | ADSR |

Corrugated Drag keeps its contact as a ridge phase in `[0, 1)`, advanced by
`v_rel · step / spacing` and wrapped, with `1 / spacing` set with the parameters
(`rate-invariant-spread-and-ridge-wrap`, review R5). It used to accumulate an
unwrapped `f32` position (about 340 a second), which lost the per-sample step
within minutes: the ridge rate drifted, then stopped on long drones. The change
moved the nine Corrugated Drag presets by rounding (re-levelled).

The specialty ADSR is linear. Its Release falls from the level the note had at
note-off (`adsr_release_from`) to 0 over Env Release, whatever the stage and the
Sustain level, as the MSEG's Release ramps from its `release_level`
(`fix-specialty-adsr-release`, review C1). The slope used to come from the
Sustain level: with Sustain 0 a note released during Attack or Decay never fell
and its voice never ended, and above a low Sustain the release took
`Release · level / Sustain`. Notes released in Sustain are bit-identical
(`a_note_released_in_sustain_is_bit_identical`). The Sustain stage's own
note-off check, unreachable since `note_off` moves the ADSR to Release, is gone
(review N6).

The six Gesture Modifiers shape the AR and the ADSR too (`scope-gesture-modifiers`,
2026-12-06; they used to configure only the MSEG while the panel showed for every
exciter). `EnvShape`, built at note-on, carries the MSEG's laws: time scale
`global · (1 − vtt·(1 − vs))` on every stage's step, gain `(1 − vtl) + vtl·vs`, Env
Amount's blend with a flat gate that rises over the Attack and holds while the key
is down (a hit then rests at `1 − a` after its fall, in a new `Rest` phase, until
note-off; a Felt Mallet instead releases by itself, `let-the-felt-mallet-leave`,
2026-12-23, because it muted the held note and rang at note-off), and Release from the shaped level at note-off. The AR's peak is
`0.5 + 0.5·vtp`; the ADSR's is `1 − (1 − S)·(1 − vtp)`, relative to Sustain, because
with the AR's law the default peak (0.75) sat on the default Sustain (0.7) and Env
Decay stopped acting (maintainer). Curve bends the falls, and the attacks only above
0: a strike's contact lands in the Attack's first milliseconds, and a slow-starting
bend silenced it (Hand Strike −60 dB at Curve −1). At neutral values (Env Amount 1,
Vel To Peak 1, Global Time 1, Vel To Level 0, Vel To Time 0, Curve 0) both envelopes
are bit-identical to the old ones (`neutral_modifiers_leave_the_ad_bit_identical`,
`..._adsr_...`); old presets, kit pads and projects with a Hit or Specialty exciter
load at those values (`migrate_gesture_modifiers`, `migrate_host_gesture_modifiers`,
marker `gesture_modifiers_all_families`). At the defaults a Hit or Specialty note
at velocity 100 is 0.3–3.4 dB quieter and follows velocity; 132 factory presets and
every kit pad were re-levelled, Beam Anvil's Damping went 0.7 → 0.8 to keep its
decay, and every guide clip was regenerated. BREAKING for the six parameters'
automation on Hit and Specialty patches.

The friction MSEG's onset stage rises from 0 to **Onset Level**
(`mseg_onset_level`, 0–1, default 0.01) over **Onset Time** (`mseg_onset`,
0.001–1 s). Onset Time used to set the level too, clamped to 0–1; the new
default keeps that level, so default notes are bit-identical
(`m01-m04-m05-clarify-parameters`). Presets (`migrate_preset_json`) and saved
host state (`Plugin::filter_state`) without Onset Level get
`legacy_onset_level(mseg_onset)`, the level they had.

The MSEG's Forward loops (a preset's own, and the Forward Decay → Sustain loop
that Drone mode forces on every friction note in `note_setup`) restart their
start stage **through a glide**
(`decide-drone-loop-step`, 2026-12-05, review R6; option A at 2 ms, chosen by
ear by the maintainer). A restarted stage starts at its own start level (Decay
at the peak, Attack at Onset Level), and the MSEG used to jump there in one
sample: a step of 0.25 at the defaults (Sustain 0.5 → peak 0.75; 0.223 in the
force of the Drone presets at velocity 100), every pulse of a Drone note,
heard as a click at each pulse. Now `advance_stage` starts a linear glide from
the current level to that start level over `LOOP_RESTART_GLIDE` = 2 ms, a
duration (96 samples at 48 kHz, 88 at 44.1 kHz, 384 at 192 kHz; Global Time
and Vel To Time don't scale it), then the stage runs from its start as before.
Largest step on the Drone presets 0.223 → 0.0023; the pulse keeps its rate
and depth, and its period grows by the glide (0.305 → 0.307 s at the Drone
defaults). A restart with no level change takes no glide and is bit-identical
to the jump; a note-off during a glide releases from the glide's level.
Rejected by ear: 5 and 10 ms glides, which let the bow or drag settle between
pulses (Chain Drag Drone −6.7 / −9.7 dB, Bowed Beam Drone −0.7 / −4.0 dB), and
dropping Drone's forced loop (a held bow sits nearly still: Bowed Beam Drone
−16.5 → −29.5 dBFS). 28 presets re-levelled at their committed seed tries (bowed chords
+2.0 to +4.8 dB of Output, Chain Drag Drone +4.8 dB); Beam Bow Chorale's bow
speed 0.6 → 0.7 so its chord stays harmonic (an I-Beam mode near 2.56 kHz came
back 31 cents off the series at 0.6); no kit moved; 22 guide clips re-encoded;
`loop_output_matches_golden` re-captured (loop Off kept its hash). Not
BREAKING: no parameter changes meaning, looped notes sound slightly different.
Tests: `loop_restart_glides_to_the_peak`,
`the_restart_glide_lasts_the_same_time_at_every_rate`,
`release_during_a_glide_starts_from_the_glide_level`,
`a_restart_without_a_level_change_is_unchanged`,
`drone_loop_restart_has_no_step`.

Loop Mode **PingPong** plays the loop region forward, then backward, then
forward again while the gate is held (`mseg-pingpong-loop`, 2026-12-05; the
maintainer chose "implement" over removing the mode, after A/B clips). It used
to ignore Loop Start and Loop End and loop Decay → Sustain exactly like Forward
3 → 4. Now it plays the stages from Loop Start up to the one before Loop End,
then the same stages in reverse order, each played backward: mirrored in time,
from its end level to its start level over its own time and curve. A
`loop_backward` flag on `MSEG` (cleared by `trigger` and `release`) makes
`process_sample` use `1 − progress`, and `advance_stage` walks the region with
`next_stage` / `previous_stage`; each turn repeats the boundary stage
(`s → … → e−1 → (e−1)← → … → s← → s`), so it turns where the levels already
meet: no jump, no restart, no glide. The default 3 → 4 region is a triangle
between the peak and MSEG Sustain, one MSEG Decay per slope; 1 → 3 swings
Attack and Hold and never enters Decay or Sustain while held. Same numbering,
clamping (0 acts as 1, 5 as 4) and empty region (start ≥ end, as Off) as
Forward; release from a backward stage ramps from the current level; the
`MAX_TRANSITIONS` cap still bounds zero-length regions. Off and Forward are
bit-identical (their `loop_output_matches_golden` rows kept their hashes; the
`pingpong` row was re-pinned). Drone mode still forces Forward 3 → 4, so
PingPong never runs there, and only the friction exciters run the MSEG.
A/B renders (C4 held 6 s at velocity 100, full post chain, 48 kHz, against the
old Forward 3 → 4 loop): the **default Bow patch with PingPong 3 → 4 drops
17 dB** (−11.4 → −28.6 dBFS) and pulses hard (largest 10 ms level change
7.4 → 25.4 dB), because the triangle never kicks the bow back to the peak at
once and the bow stalls on the slow way up (the physics of Drone without its
forced loop); with 1 → 3 it is 1.8 dB louder (−9.6 dBFS) and flutters
(about 0.14 s per cycle at the default MSEG Attack and Hold). Of the 9
friction presets that store PingPong (all experimental), 3 are in Drone mode
and render identically; the 6 Tonal ones move −2.2 dB (`bow/tank`) to +0.1 dB
over 6 s, and the reseed moved two stored levels (`heavy_grinding/plate`
+0.10 dB, `heavy_grinding/tank` 0.00 dB): the rest reach their first turn
after the seeder's 2 s floor render. One guide clip re-encoded
(`params/loop_mode/max`). Not BREAKING: same parameter, range and values; old
projects and presets with PingPong play the new loop. Tests:
`default_pingpong_is_a_triangle`, `pingpong_honours_start_and_end`,
`pingpong_differs_from_forward`, `degenerate_pingpong_matches_loop_off`,
`pingpong_releases_from_a_backward_stage`.

**Env Amount** is the MSEG's depth (`env-amount-flat-envelope`, 2026-12-05;
the maintainer chose the blend over keeping the gain, after A/B clips). It used
to be a gain on the output, `clamp(level · gain, 0, 1) · env_amount`, so at 0
the five friction exciters made no sound. Now, while the gate is held, the
level is shaped first, `shaped = a · level + (1 − a) · g`, and then velocity's
gain applies, `clamp(shaped · gain, 0, 1)`; `g` is a flat gate that rises with
the Onset stage (1 at once if Onset is 0) and is 1 from then on. At note-off
`release_level` stores the shaped value, so Release ramps from the blend and
ends without a step. At Env Amount 1 the output is bit-identical (every loop
mode × start × end, held and released, against the old law kept behind
`MSEG::legacy_env_gain`; all 16 exciters' 48 kHz render hashes). Below 1 the
note gets louder, not quieter, because the flat push holds full force while the
default envelope sits at Sustain 0.5: at Env Amount 0, Bow · Plate is +9.4 dB
and Corrugated Drag · Pipe +13.6 dB over 1 (C4, velocity 100, full chain). The
45 experimental friction presets below 1 were re-levelled at their committed
tries, all to a lower Output (30 by less than 3 dB, `bow/taut_cable`
−21.7 dB); no curated preset or kit moved (all at 1). Two guide clips
re-encoded (the Gentle Release recipe). Not BREAKING for automation (same range
and default), but a sweep down now flattens the force instead of fading it, and
old projects and presets below 1 sound louder. Tests: `flat_share_at_zero_level`,
`env_amount_zero_is_a_flat_push`, `full_velocity_gives_the_stage_level`,
`velocity_scales_level_multiplicatively`, `env_amount_one_matches_the_gain_law`,
`bow_at_env_amount_zero_is_audible`.

The per-exciter DSP models implement the formulas in
`docs/original-specs/exciter-algorithms.md` (Kelvin–Voigt, Hertzian contact,
micro-bouncing, Poisson impulse clusters, Stribeck friction, etc.).

### Global exciter controls

Three host parameters act on every exciter on top of its dedicated controls
(`h06-wire-global-exciter-controls`). Each is neutral at its default, where a
note renders bit-identically to one that ignores it
(`default_global_controls_are_bit_identical`).

| Control | Default | Factor | Applies | Acts on |
|---|---|---|---|---|
| Pressure | 0.5 | `2^((p − 0.5)·4)`: −12 dB to +12 dB | live, smoothed ~10 ms | every exciter's force, through `Voice::force_scale` |
| Speed | 0.5 | `2^((s − 0.5)·2)`: ×0.5 to ×2 | note-on | motion speeds: Bow Speed, Scrape/Grind/Drag/Pull Speed, ParticleRain Flow Rate; WireBrush and MetalChain spreads are divided by it |
| Roughness | 0.3 | `r / 0.3`: ×0 to ×3.33 | note-on | grit and randomness: Bow Rosin Grip, WireBrush Amplitude Randomization, MetalChain Internal Rattle, HeavyGrinding Surface Grit, TensionRise Slip Stochasticity, PneumaticJet Turbulence Chaos, ParticleRain Mass Variance |

- **Pressure** is part of `force_scale`, so contact exciters see it in their
  prediction and the drive governor still bounds the voice. It reaches held
  notes through `update_live_controls`.
- **Speed and Roughness** scale a copy of `VoiceControls` before the
  per-exciter dispatch (`apply_global_exciter_controls`). Each scaled value is
  clamped to its host parameter's range. Exciters with no motion or grit
  parameter are inert to them: HandStrike, FeltMallet, HardMallet, Drumstick
  and MetalPipe for both;
  PneumaticJet, ElectromagneticHum and TensionSnap for Speed; StiffPoint,
  CorrugatedDrag, ElectromagneticHum and TensionSnap for Roughness.
- `maximum_global_controls_do_not_overdrive_the_voice` plays every exciter on
  every object at C2/C4/C6, velocity 127, with all three at 1: no pre-clamp
  sample exceeds 1.0.

### Drive levels and the drive governor

Each exciter's force is scaled by a drive level (`EXCITER_DRIVE_LEVEL` in
`voice/mod.rs`), set so its median note over every object at C2/C4/C6
(velocity 127, default controls) peaks at about 0.35 before the voice clamp.
`print_exciter_overdrive` measures the medians and suggests the levels, and
`exciters_play_at_a_common_level` keeps every median within 6 dB of the
others. Louder notes are handled per voice by the drive governor, instead of
turning an exciter down everywhere (`resolve-exciter-tradeoffs`).

The governor scales the exciter force (never the output), so a note stays
clean:

- **Ring bound.** The resonator tracks `B = Σ w_i·|z_i|`, with
  `w_i = fade_i·(1 + boost·|H_hp(ω_i)|)`, where `H_hp` is the voice's
  brightness high-pass. With no more force, no later sample (either stereo
  channel) can exceed `B`, so it is known on the strike sample itself, before
  the output peaks. It also tracks `per_force`, how much one unit of force can
  raise `B`. `B` is summed exactly on every 8th tracked sample; in between it
  grows by `per_force·|f|`.
- **Smooth gain.** A follower on `B` (1 ms attack, 200 ms release) gives a
  gain of `(0.7 / level)^8` above 0.7. The gain depends only on the current
  level, so a long ring can't wind it down.
- **Ceiling.** Each sample's force is capped so that `B` stays under 0.9.
  Contact exciters see the same cap in their prediction
  (`ContactPrediction::limit`).

`default_notes_do_not_overdrive_the_voice` checks all 16 exciters, and
`excess_drive_is_reduced_not_clipped` drives each exciter's loudest note 12 dB
over: its peak stays under 1.0 and within 3 dB of the default-drive peak.

### Implicit contact

Every exciter whose force depends on the resonator's position solves its
contact together with the resonator's response to this sample's force,
instead of reacting to the previous sample: HandStrike, FeltMallet,
HardMallet, Drumstick, MetalPipe, MetalChain, HeavyGrinding, ParticleRain and
TensionSnap.
- `ModalResonator::contact_prediction` gives this sample's contact
  displacement as `free + compliance·F`;
- `dsp::utils::contact::solve_force` finds the force that satisfies the
  contact law.

The voice scales the compliance by everything it multiplies the force by
(envelope, drive level, governor gain) and passes the governor's force cap,
so the exciter sees its force's real effect. `contact_is_stable_without_the_governor`
plays every exciter 12 dB over its drive with the governor off.

- **Strikes come to rest.** HardMallet leaves after its rebound, and
  Drumstick goes inactive at its bounce limit or below its rest velocity.
- **Length units.** A position-driven exciter can't push the surface further
  than its own travel. HandStrike, MetalPipe and ParticleRain see the
  resonator in their own units (`ContactPrediction::in_units`; `HAND_SCALE`,
  `PIPE_SCALE`, `RAIN_SCALE`), so at their drive levels their contact stays
  force-limited and their output follows the drive.
- Bow, StiffPoint, CorrugatedDrag, TensionRise and PneumaticJet read the
  resonator's velocity explicitly: their friction and flow laws aren't
  monotone, which the solver needs, and none of them runs away.
- **The jet saturates, it doesn't stall.** PneumaticJet's force goes as
  `v² − chaos·v³` of the relative air velocity, held at its peak above the
  knee `2/(3·chaos)` (computed in `set_parameters`), so more air pressure or
  velocity never silences it (`fix-pneumatic-jet-saturation`).
- **Releasing a friction exciter snaps the object free.** Bow, StiffPoint and
  CorrugatedDrag hold a static deflection while in contact (the voice-mix DC
  blocker hides it); at note-off the push fades over MSEG Release and the
  object rings out from it: held 3 s on the default patch, the 0.5 s tail is
  up to +22 dB over the last held second (Bow · Chain). Kept as a feature.
- **Release Snap scales it** (`add-release-snap`, default 1). `SnapEase` in
  the voice tracks the force's part below 20 Hz while held; after note-off a
  share `1 − snap²` of it leaves as a 1.5 s raised cosine instead of with the
  MSEG, so the snap keeps `snap²` of its size. At 1 the code never runs
  (16 exciter render hashes equal). At 0 no friction exciter's tail is louder
  than the held second, except on Taut Cable, which grows for as long as it
  is pushed (+3.5 → +6.1 dB). State without the field loads at 1. Five bank
  presets that jumped by more than 6 dB at velocity 100 or 127 store 0, and a
  bank test holds every friction preset to that bound.

### Controls that reach the sound (`fix-inert-controls`)

Every sound-shaping control changes its note by at least the floor: 1 dB in level, 10 % in ring, 1 dB in band shape, width or envelope. Each is measured in its own context (`src/guide/control_response.rs`), and `every_sound_shaping_control_changes_its_note` guards this. High Frequency Damping and Diode Softness are accepted under the floor (`UNDER_FLOOR`, with their reasons). Most fixes are an identity at the control's default, so default notes render bit-identical; the exceptions are noted per item.

**Exciters**
- **Stiff Point Scrape:** the chatter rings the force (ring gain 2).
- **Metal Chain:** the links strike the object. The dent grows with Chain Mass (`IMPACT_DENT`), so the chain is audible at Internal Rattle 0.
- **Felt Mallet:** the core stiffens past `CORE_ONSET`.
- **Hard Mallet:** gives back `(0.46/damping)` on the way out.
- **Hand Strike:** keeps flesh on landing, set by Flesh Stiffness.
- **Heavy Grinding:** tearing scales with `√pressure`.
- **Drumstick:** after the first contact and its micro-bounces, the stick re-strikes Micro Bounce Limit − 1 times. Flights start at 40 ms × Restitution and shorten by Restitution each time. Each re-strike is a real Hertzian contact that lands on its scheduled frame, so its timing is the same at any rate.
- **Bow:** Slip Curve also sets how far the grip carries into sliding: the fall-off is `10·(0.485/slip)²`. The bow never sticks (`the_default_bow_always_slides`). Real stick-slip was prototyped and declined (`bow-stick-slip`, 2026-12-23): solved against the surface, the contact stuck 17–66 % of the time but slipped at a high mode's rate instead of once per period, and 8 of 12 object and key pairs had a low peak within 20 dB of the fundamental.

**Releases**
- Note-off no longer zeroes the friction and specialty exciters' force. Release and MSEG Release now shape the tail, and the friction exciters' release snap follows MSEG Release.

**Object and post chain**
- **Chaos Depth:** swings the level (`CHAOS_SPREAD`, `CHAOS_SWING`).
- **Braid Stiffness:** stretches the cable's partials quadratically.
- **Wire Stiffness:** widens the spring's dispersion around its default.
- **Component Tolerance:** drifts the filter cutoff (a 0.3 s random walk, 30 % deep).

### Noise

Every random source uses `dsp::utils::noise::Noise`, a xorshift32 generator
that is white and uniform in [−1, 1). The voice reseeds each consumer at
note-on from `note_seed(note, velocity, start_frame)`, salted per consumer.
Per-sample noise forces go through `rate::white_noise`. Random event
parameters (impulse times, link drops, TensionRise's break threshold) are
drawn once per event, so their statistics don't depend on the rate.

### Sub-sample events

Short events land between samples at their true time: a `rate::EventSplitter`
puts `early·A` of an event's area on this sample and the rest on the next.
The event's area and centre of mass then match continuous time (one sample
late). This covers WireBrush impulses, MetalChain impacts (the links follow
their exact fall), TensionSnap and TensionRise spikes, and ParticleRain
spawns (aged by their fraction of the sample). HandStrike scales its landing
sample by the part of the step it was still in contact, and takes its force
at mid-step. The Hit envelope's attack is sampled at sample centres.
`dsp::exciters::event_timing_tests` checks each at 44.1, 48 and 96 kHz.

### Sample-rate rule

Every voice, idle ones included, is rated for the host rate before it plays:
`Plugin::initialize` passes `BufferConfig::sample_rate` to
`VoiceManager::set_sample_rate`, and `begin_block` does again when the rate
changes. A note-on therefore builds its bank's coefficients once, at the host
rate, and its exciter starts at that rate; each exciter's `trigger` also
restarts its per-note state, so a note doesn't depend on what the voice played
before (`m03-m20-start-at-host-rate-and-report-latency`).

Per-sample constants in the exciters, the voice (output high-pass, peak decay,
tail frame count), the resonator's velocity and dynamics trackers and the FEM
body are **48 kHz references**. Each is converted to the host rate through
`dsp::utils::rate`, with `ratio = 48 000 / fs`:

| Constant | Conversion |
|---|---|
| decay or one-pole pole `c` | `c^ratio` (`rate::decay`) |
| smoother step `x += (t − x)·k` | `1 − (1 − k)^ratio` (`rate::smoother`) |
| integration step, acceleration, rate | `× ratio` (`rate::step`) |
| frame count | `/ ratio` (`rate::frames`) |
| one-sample force spike | amplitude `/ ratio`, so it keeps its area (`rate::impulse`) |
| per-sample white noise | amplitude `/ √ratio` (`rate::white_noise`) |

Every conversion is exactly the identity at 48 kHz. Exciters cache their converted
constants in `set_sample_rate`, which the voice calls when the rate changes.
One exception was defined in hertz instead: the Bow's roughness ripple used a
48 kHz phase step (`rate::step`), so at about 45 kHz it folded to a different
pitch at every rate (942 / 2 959 / 45 041 Hz at 44.1 / 48 / 96 kHz). It is now
`3150 · bow speed` Hz (`RIPPLE_HZ_PER_SPEED`; 2 956 Hz on the default patch),
the same at every rate and under Nyquist at the top speed
(`fix-internals-wiki-findings`, chosen by the maintainer over keeping the
folded 48 kHz pitch). It moved four bowed leads (re-levelled +4.9 to +14.6 dB
of Output) and Beam Bow Chorale (bow speed 0.6, by ear).
The resonator reports velocity in 48 kHz-sample units, which is what the
exciters' contact laws assume. New per-sample code should follow the same
rule.

Levels match 48 kHz within 1.5 dB at 44.1 and 96 kHz for every exciter, with
no exceptions (`every_exciter_has_the_same_level_at_any_sample_rate`). The test
compares the expected level, mean power over four velocities and 32 note
seeds each: a noise-driven exciter's single note varies by several dB from its
seed alone. Struck attacks peak within 10 % of the 48 kHz time over the whole
note.

---

## 7. Interaction Bus

`BidirectionalInteractionBus` / `InteractionState` implement the spec in
`docs/original-specs/exciter-resonator-interaction.md`:

- Per-mode 1D strike coefficients `c_n(P) = sin((n+1)·π·P)`.
- `fundamental_anchor` clamps `c_0` to a minimum so the pitch never fully nulls.
- `coupling_stiffness` blends feed-forward (`0`) ↔ position-weighted (`1`) force.
- **Effective strike position**, every sample:
  `clamp(strike_position + position_envelope · envelope · 0.5 + wander, 0, 1)`
  (`h09-route-envelope-to-strike-position`).
  - **Position Envelope** moves the strike point with the note's force envelope
    (0..1, set by the voice each sample before the resonator prepares the
    sample), so a strike or a bow swell sweeps the contact point and the
    timbre. At 0 the voice never touches the offset, and the output is
    bit-identical to before the routing existed.
  - **Wander** (`position_wander`, depth = half the value, so 0–1 gives ±0–0.5;
    until `fix-internals-wiki-findings` the depth was the value clamped at 0.5
    and the top half was dead; older presets, pads and projects are doubled on
    load behind a marker, bit-identically; **BREAKING** for its automation)
    adds a bounded sine drift at **Wander Rate**
    (`position_wander_rate`, 0.1–5 Hz, default 0.1), independent of Position
    Envelope. Presets and saved host state (DAW projects, through
    `Plugin::filter_state`) that predate Wander Rate load the rate their
    Position Envelope used to set (`0.1 + position_envelope · 4.9`), with
    Position Envelope 0.
  - The strike weights are cached on the effective position, so they are
    recomputed only while it moves. While it moves (wander, Position
    Envelope), they come from an `f64` Chebyshev recurrence for `sin(n·θ)`
    (one `sin` and one `cos` per sample instead of one `sin` per mode),
    within 3e-8 of exact at 96 modes, where the per-mode `f32` formula drifts
    to 3.7e-5; the first sample of a move and a still or block-stepped
    position keep `mode_coefficient_1d`, bit-identical
    (`trim-post-chain-per-sample-work`, review O4). Wandering output moves
    −107 dB; `voice_manager_sixteen_voices_wander` 0.946× (median of 5).
- The resonator reports summed displacement and a first-difference velocity back
  to the exciter each sample.

---

## 8. Transformations

`profile.rs` implements all six transforms from
`docs/original-specs/transformation-algorithms.md`, applied to mode specs:

| Transform | Effect (implemented) |
|---|---|
| Size | `f /= scale`, `decay *= scale`, low-mode gain tilt |
| Rust | damping increase: `decay /= 1 + rust·(0.2 + 0.54·w²)`, `gain /= 1 + rust·0.6·w^1.5` (`w` = mode position, 0 fundamental → 1 top); never reaches zero, highs die first, the fundamental always rings (`fix-rust-damage-heat-response`) |
| Thickness | stiffness `√(1 + (t−0.5)·0.15·n²)` raises/inharmonicizes partials |
| Heat | pitch drop (`·(1 − heat·0.05)`), spectral darkening (`gain /= 1 + heat·2·w^1.5`, `decay /= 1 + heat·0.5·w`) and a thermal warble (pitch dynamic, up to about ±8 cents at Heat 1, two LFOs at 0.37 and 0.83 Hz) |
| Sludge | mass loading `f·√(1/(1+sludge))` + broadband damping |
| Damage | mode splitting into detuned pairs, driven by a saturating amount `3·(1 − e^(−d/3))` so the fundamental keeps its note and no decay reaches zero, + amplitude-gated rattle (in the voice; independent noise per channel in the stereo path since `m17-decorrelate-damage-rattle`; it sits 47–60 dB under the note) |

Velocity expressiveness (force `V^1.5`, brightness, decay) is applied in the
exciters and envelope velocity response.

---

## 9. Post-Processing Chain

`PostProcessingChain` runs, per channel, ladder filter → Lorenz drive. It then adds
the FEM body resonance (run once on the mono sum, mixed at BODY / 5) to both channels,
followed by HRTF spread → Space → oversampled clipper. Chassis Volume only retunes the
body. Every quality mode runs every stage (C5, `fix-post-chain-body-routing`). These are
**lightweight, real-time-safe approximations** of the high-fidelity algorithms in
`docs/original-specs/post-processing.md`; the module docstrings say as much, and
the table below gives the gap per stage.

> **Decision (2026-05-28).** The approximations described here are the shipped
> contract. The original-specs files are aspirational design notes; promoting
> any single stage to its full PDE/FDTD / HRIR description would be a feature
> proposal, not a finish-the-partial task. The cutoff/drive smoothers added in
> the P1 sweep live inside `LadderFilter` and `LorenzDrive` and ramp at
> audio rate (~20 ms tau) with first-call snap so static-config flows are
> unchanged.

Stage summary (as implemented):

| Stage | Reality |
|---|---|
| Ladder filter | 4-pole ladder, soft transistor clip, hash-noise "tolerance" — not a Newton-Raphson WDF circuit (`LadderFilter` in `ladder_filter.rs`; named `WdfLadderFilter` / `wdf_filter.rs` until `fix-internals-wiki-findings`). With Component Tolerance on and the cutoff and resonance still, the drifted `tan` is refreshed every 4 samples (every 50 ms window within 0.046 dB of a per-sample refresh; 16 moved one window 0.119 dB; `trim-post-chain-per-sample-work`, review O3) |
| Lorenz drive | real Lorenz attractor state used as a mild gain modulator + soft tube curve. The tube curve is linear to 0.5, then `0.5 + u/(1 + u²)` (`u = |x| − 0.5`): it peaks at 1.0 for an input of 1.5 and folds back to 0.845 at 3 and 0.712 at the ±5 clamp. The fold is intended: the maintainer kept it by ear over a monotonic `tanh` shoulder (`decide-lorenz-foldback`, 2026-12-04, review R8), and `tube_curve_folds_back_as_documented` pins it. It aliases, because the drive runs at the host rate. Only chords or a hot input reach it: no factory preset passes 1.5 with a single note (bank peak 1.12; at velocity 127, 206 of 214 presets render identically with the monotonic curve). Bias Starvation starves the input gain to 0.3 while the attractor's `z` is above `38 − 22·starvation` (starved about 5 % of the time at 0.1, 87 % at 1, switching at every value), through a 5 ms one-pole follower so it sags rather than clicks; at 0 the stage is bit-identical to no starvation (`m06-m09-smooth-starvation-and-oversample-clipper`) |
| FEM body | 8 fixed modal resonators — not a finite-element mesh. Per-mode constants precomputed when Material, Volume or the rate change, bit-identical to the old per-sample arithmetic; at BODY 0 (target and smoothed) the body isn't run and its ringing is cleared, so raising BODY starts it from rest (−36 dB difference in the first 50 ms on a held note, inaudible by the maintainer's ear; `trim-post-chain-per-sample-work`, review O2). Each mode is clamped to ±10 and the sum to ±1 before the × BODY / 5 mix, so a hot, long-ringing note holds the body at the clamp: a near-square wave at constant level about 20 dB over the dry note. On the old default patch (BODY 2.62, Output 0 dB) the Pipe C4 note sat at the clamp 86 → 21 % of each half second for 2.5 s and fell 0.2 dB in its first second (6.4 dB at BODY 0); lowering BODY only scales the plateau. `default-patch-decay` (2026-12-06, maintainer's option over re-voicing 202 presets for a quieter body input) made the default BODY 0 and Output +20 dB: C2–C5 at velocity 100 fall 6.4 dB in the first second at the old loudness within 0.4 dB, and the first peak of a hard strike now reaches the diode and the limiter (pre-limiter 1.33 at velocity 127). The factory bank keeps BODY 2.62 where its presets don't set it (`BANK_BASE_BODY`), so no preset moved; presets and host states without `body`/`output` load the old values (`migrate_default_patch`, `migrate_host_default_patch`) |
| HRTF spread | mid (L+R) delayed ≤1 ms with Width, common to both channels (not an ITD), through 1-pole LP/HP proximity shaping (steps 0.2 / 0.5 at 48 kHz, rate-converted with `rate::smoother` since `rate-invariant-spread-and-ridge-wrap`, bit-identical at 48 kHz), levelled ×1/0.65 so the mono low end keeps its level at the default proximity, plus the undelayed side ×(1 + Width), no crossfeed (`widen-hrtf-spread`, 2026-12-05; before it the side fell as `(1 − w/2)(1 − 0.6w)` and Spread narrowed) — not HRIR convolution; one delay buffer (`m07-m08-interpolate-echo-and-tidy-spread`) |
| Factory reverb | 4 comb + 2 allpass (Schroeder) per channel — not 3D FDTD. Stereo tail from the mono sum since `smooth-quality-switch-and-stereo-factory` (review O10, maintainer's choice by ear): the right channel's combs and all-passes run 48 samples (1 ms at 48 kHz) longer, Freeverb style; the left is the old mono room bit for bit. Impulse L/R correlation 0.009 (was 1), wet level within 0.02 dB, right T30 +3 % |
| Delay-length glides | Echo Delay Time (and the synced division), Factory Size and Spring Tank Size glide instead of jumping (`glide-delay-length-controls`, review O5): a 50 ms one-pole on the delay (or on Size / Tank, for the longest comb or the tank line), capped at one sample per sample, so the read head runs between 0× and 2× real time (tape-like, at most an octave of pitch while moving); read through the echo's Hermite or linear interpolation (combs, spring) while moving, and snapped to the exact whole-sample delay within 1e-3 samples, so static renders are bit-identical (checked at 44.1 / 48 / 96 kHz against a clean tree, and by stored libm-free hashes). Glide state in `f64` (an `f32` one-pole stalls a few samples short). The Factory combs and the Spring line became full-buffer rings read at `write − delay`. Size and Tank's wet gain follows the glide. The first value after `new`/`reset`/a rate change applies at once. (Until `trim-post-chain-per-sample-work` the plugin re-sent the rate every block, which re-primed the glides, so in the plugin they jumped at the next block; fixed there.) Glide vs a 30 ms two-head crossfade judged by ear for the echo: glide (maintainer, 2026-12-02). Post-chain benchmarks within noise (0.99–1.05×). |
| Space Mode / Space Amount | only the selected processor runs; a mode change crossfades the outgoing and incoming wets linearly over 20 ms, then clears the outgoing processor's buffers, so no tail is cut and none replays when the mode is chosen again; Space Amount goes through BODY's 20 ms one-pole; both snap on their first set after `new`/`reset` (`smooth-space-and-width`, review R1/R2). Clearing the Echo in one go costs about 57 µs in its block. The spread fades from dry to processed over Spread Width 0–0.05 with its delay and filters always running (R3); bit-identical from 0.05 up, and the bank's 214 renders are unchanged |
| Spring reverb | one delay line + 1-pole dispersion per channel — not a helical PDE; the dispersion step (0.15 / 0.7 / 1.0 at Wire Stiffness 0 / 0.5 / 1, at 48 kHz) is rate-converted once per parameter change (`rate-invariant-spread-and-ridge-wrap`) |
| Factory echo | modulated stereo delay; Machinery Movement's depth is smoothed (τ 20 ms) so knob changes don't jump the delay; unmodulated reads are whole samples, modulated reads use 4-point Hermite interpolation (no zipper); High Frequency Damping is a one-pole low-pass in the feedback loop (20 kHz bypassed at 0 → 1.5 kHz at 1), so each repeat is darker; wet level fixed at 0.7 (`m07-m08-interpolate-echo-and-tidy-spread`) |
| Safety clamps (guards) | Several stages clamp silently, and they shape loud signals: the filter's transistor saturator after each of its four stages (linear to ±0.7, then soft, capped at ±1; `ladder_filter.rs`), the Lorenz drive's tube input at ±5 and its wet and output at ±1 (the output clamp acts on the dry share too once Drive Amount is above 0.001; `lorenz_drive.rs`), the FEM body's mode states at ±10 and its output at ±1 (`fem_body.rs`), and the HRTF spread's output at ±1.5 per channel (`hrtf_spread.rs`, both the mono and the stereo path). They are guards against runaway states, not the protection stage: the diode stage below is the designed clipper, the one with a knee, asymmetry and oversampling. A voice mix above ±1 has already been reshaped by these clamps before it reaches it (`tidy-review-nits`, review N10) |
| Oversampled clipper (diode stage) | per-polarity tanh-knee diode curve (see "Diode stage" below) run at 4/8/16× through cascaded 2× polyphase half-band IIR stages (`half_band.rs`: elliptic design, 9/5/4/4 all-pass coefficients, flat to 22/48 of the host rate, 93–107 dB stop band), up → curve → down → 2 Hz DC blocker; Eco runs the same curve at the host rate. The limit is the ceiling ÷ 1.3 in every mode, so the filters' overshoot stays under the output limiter. The half-bands delay low frequencies by 4–5 samples (not reported as latency) (`m06-m09-smooth-starvation-and-oversample-clipper`, `add-asymmetric-diode-stage`). A Quality change while audio runs crossfades the old and new oversampling over 3 ms (the stages both share keep their memory; the old configuration runs from a preallocated copy) instead of clearing the filters, which clicked up to 6.8× the signal's own step; now within 1.04× (`smooth-quality-switch-and-stereo-factory`, review O9) |

### Quality modes (`QualityMode` → `PostQualityMode`)

**Two timings** (M14): the post chain reads the mode every block, so the
clipper's oversampling changes at once; each voice's mode count is taken at
note-on (`VoiceControls.mode_count_scale`), so sounding notes keep theirs until
they end. Switching Eco ↔ Render mid-note therefore changes the clipper
immediately and the modal density only for new notes. This is kept by choice
(maintainer, 2026-12-04, `m14-quality-reaches-held-notes`): a prototype that
faded a held note's extra modes out on a downward switch cut a 16-voice drone's
render time from 0.301 s to 0.188 s per 2 s, but changed Chain's timbre (−16 dB
difference) while Pipe and I-Beam didn't change audibly (−50 to −54 dB); it was
removed. `held_notes_keep_their_mode_count_on_a_quality_change` pins the
behaviour.

| Mode | Clipper | Clips from | Alias, 5 kHz at 2× ceiling | Delay at 1 kHz |
|---|---|---|---|---|
| Eco | 1× (curve at the host rate) | ceiling ÷ 1.3 | −19.7 dB | −0.015 samples (the DC blocker's lead) |
| Normal (default) | 4× (2 half-band stages) | ceiling ÷ 1.3 | −67.0 dB | 4.2 samples |
| High | 8× (3 stages) | ceiling ÷ 1.3 | −94.2 dB | 4.7 samples |
| Render | 16× (4 stages) | ceiling ÷ 1.3 | −105.0 dB | 5.0 samples |

Alias figures at the defaults (Softness 0.5, Asymmetry 0.25). At Softness 0
(a hard knee, what migrated projects get) they are −50.7 dB Normal and
−75.5 dB Render.

The mapping is wired end-to-end (param → `set_quality_mode` →
`PostQualityMode::clipper_oversample_factor` → `set_oversample_factor`), and
every mode runs the same stages. Below its threshold the clipper is flat
(0.000 dB to 20 kHz at 48 kHz in every mode). The alias figures hold through
the default hard clamp too (`clipper_alias_bounds_hold`,
`clipper_alias_bounds_hold_through_the_hard_clamp`; bounds −40 dB Normal,
−60 dB Render). No fixed margin can keep every overshoot under the clamp: with
extreme drive in the top octaves, peaks reach 1.7× the curve's threshold and
the clamp clips them.

### Output gain and parameter names

**Output** (`output_param`, shared by the live parameters and
`Preset::into_params`) stores the linear gain, 0 to +40 dB, so presets and
host state keep their level. It's shown and typed in dB
(`v2s_f32_gain_to_db` / `s2v_f32_gain_to_db`, −inf at gain 0), with a
gain-skewed taper (`gain_skew_factor(−60, 40)`): −10 dB at the middle of the
travel, 0 dB at 0.575, −20 to +6 dB across 0.189 (it was 0.010 and 0.019 with
the linear range). Host automation of Output recorded before the change maps
to different gains (BREAKING, not migratable). The header's OUTPUT fader follows
the same taper since `output-meter-and-fader-taper`; until then it was linear
in gain, with 0 dB at 1 % of its travel. The CUTOFF knob had the same fault
(linear in Hz over a skewed parameter) and was fixed with it.

**Output meter** (`output-meter-and-fader-taper`): `process_block` follows the
peaks of each frame after the limiter and before it (`dsp::OutputPeaks`) and
publishes three values per block to `dsp::OutputMeter`: left and right output
peaks, and the dB by which the signal before the limiter exceeds Analog
Ceiling. The editor draws two bars beside the OUTPUT fader, −60 to 0 dBFS,
instant rise and 20 dB/s fall, yellow until the excess passes 0.1 dB and fully
red at 6 dB. It shares its cell type with `DiodeMeter` (`src/dsp/meters.rs`).
The web engine's `Report` carries the three values (36 bytes). Renders are
bit-identical to the version without it.

Every parameter's display name is unique (`parameter_names_are_unique`), and
`into_params` builds them with the live names
(`into_params_uses_the_live_names_and_output_range`): Resonator / Macro
Brightness, Brush / Spring Wire Stiffness, Onset Time / Onset Level
(`m01-m04-m05-clarify-parameters`).

**One constructor per parameter** (`m10-m18-tidy-dead-code-and-docs`, M15):
each parameter is built by a function in `params/constructors.rs` or `params/enums.rs`,
taking its value
(`<id>_param(value)`, e.g. `ui_scale_param`, `filter_cutoff_param`, plus the
older shared builders such as `exciter_param` and `output_param`), which sets
its name, range, clamp and formatters. `CorrosionParams::default()` calls it
with the default and `Preset::into_params` with the preset's value, so a
preset-built parameter displays exactly like the live one
(`preset_built_parameters_display_like_the_live_ones` checks every parameter
of every factory preset). A new parameter needs one such function, used in
both places.

### Output protection

The **Analog Ceiling** parameter (0.5–1.0, default 0.9661 ≈ **−0.3 dBFS**) is
the output ceiling. The diode stage limits at it ÷ 1.3 in every quality
mode (headroom for the half-bands' overshoot and the DC blocker's tilt), and after output gain
the selected limiter stops at it: **Hard** (default) is
`apply_output_limiter(sample, ceiling)`, a clamp to `±ceiling`; **Lookahead**
uses it as its threshold (`h07-hard-limiter-honors-analog-ceiling`). The Lookahead limiter's delay (`LOOKAHEAD_LIMITER_SAMPLES`) is reported to the host as latency in `initialize`, from the restored Limiter Mode, and again whenever the mode changes (`Corrosion::latency_change`). A mode change crossfades the two paths over the 48-sample delay, and the Lookahead lines are fed while Hard is in use, so a switch neither replays old audio nor drops out (`fix-internals-wiki-findings`; before, the first 48 samples after Hard → Lookahead replayed what the line held when last used). So no
output sample exceeds the ceiling, whatever the gain or mode
(`hard_mode_stays_under_a_low_ceiling`,
`both_limiter_modes_reach_the_same_ceiling`). `LIMITER_THRESHOLD = 0.9661` is
the ceiling's default, used by offline tools and tests that render without the
parameter.

### Diode stage (`add-asymmetric-diode-stage`)

`OversampledClipper` is the diode stage. For each polarity with limit `L` and
knee width `w`, the curve is linear below `K = L·(1 − w)` and
`K + (L − K)·tanh((x − K)/(L − K))` above it: slope 1 at `K`, never past `L`.

- **Limit:** `L = ceiling / 1.3` in every mode (`CEILING_HEADROOM`). 1.3 is
  the smallest swept value that keeps a 5 kHz tone at twice the ceiling under
  it (0.987×) and holds the alias bounds at Softness 0. At 7 kHz the
  half-bands still overshoot to 1.21×, which the output limiter clamps.
- **Diode Softness** sets `w = 0.8·softness` (`KNEE_WIDTH`): the knee starts
  14 dB under `L` at 1, 4.4 dB at the default 0.5, and is a hard clip at 0.
- **Diode Asymmetry** (`diode_asymmetry`, default 0.25) lowers the negative
  limit to `L·2^(−a)` and firms its knee to `w·(1 − a/2)`.
- **DC blocker:** a 2 Hz one-pole high-pass per channel after the
  down-sampling, weighted by `min(1, a/0.05)`; bypassed and cleared at
  `a = 0`, so a symmetric curve is unfiltered and bit-identical. It filters
  the whole signal, so it also removes DC that the asymmetric drive curves
  before it leave. With the voices' own offset gone
  (`block-voice-mix-dc`), it changes factory presets' RMS by at most 0.4 dB.
- **Smoothing:** Softness and Asymmetry glide with τ 20 ms. The per-polarity
  constants are recomputed only while they move. Both snap before the first
  sample and on `reset()`, so a preset loaded before playback doesn't glide.
- **tanh:** a 513-point table on [0, 8] with linear interpolation, built in
  `new()`: error 2.3e-5, monotonic, 0.63× libm's cost, and the same on gnu
  and musl.
- **Meter:** the clipper tracks its curve's input and output peaks per host
  block. `process_block` publishes the reduction in dB at the end of each
  block, so the plugin and the web engine both feed it (until
  `fix-internals-wiki-findings` only `Plugin::process` did, and the web app's
  dot never lit), to `DiodeMeter` (an
  `AtomicU32` holding the maximum since the editor last read it). The editor
  takes it every frame and brightens the Brickwall Limiter panel's red dot
  from 30 % to full `DANGER_RED` over 0.1–6 dB, releasing at 20 dB/s. It
  repaints only while the dot is above rest.
- **CPU:** the output path is 1.030× Normal and 1.003× Render against m06
  (median of 5).
- **Migration:** preset JSON and host state without `diode_asymmetry` get
  Softness 0 and Asymmetry 0 (`migrate_diode_stage`,
  `migrate_host_diode_stage`). That is a hard clip at `L`, about 0.15 dB under
  the old curve's top. Host automation of Softness is BREAKING.

---

### Editor inline help (`add-parameter-tooltips`)

Every widget helper (`industrial_knob[_text]`, `industrial_fader[_text]`, `industrial_vfader`, `vfader_global`) paints its label with `paint_label_with_badge`: the label plus a painted ⓘ badge (1 physical px circle and "i" in `MUTED_GREY`; the editor's fonts have no U+24D8). Only the badge's own hover area shows the tooltip. The text comes from `help_for(label)`, one table keyed by display label, so slot help follows the selected exciter or object. When a control's behaviour changes, update its entry. `industrial_combo` shows `selector_help(label, selected)` for the selected option: a **trial**, removable by deleting that function and the marked block. `every_drawn_control_has_help` and `every_slot_spec_has_help` check coverage; the hover tests check that the badge, not the knob, opens the tooltip; `help_follows_the_selected_exciter` / `_object`, `selector_help_describes_the_selection` and `badge_scales_with_the_ui` cover the other scenarios. Because help is keyed by label, a slot label shared between models shares its tooltip: `shared_slot_labels_are_reviewed` fails unless such a label is listed in `SHARED_SLOT_LABELS` (today only "Mallet Mass") after checking it means the same in each model.

### Editor fonts (`replace-editor-fonts`)

The editor draws with its own fonts, and no Corrosion build embeds egui's default ones (Ubuntu Light, Noto Emoji, Hack, an emoji icon font):

- **Inter 4.1 Regular** (`assets/fonts/`, OFL 1.1) is the proportional and the monospace family.
- **IBM Plex Sans 1.1.0 SemiBold** (OFL 1.1) is the `brand` family. It sets the header's "CORROSION" and its two subtitle lines (`fonts::brand_family()`).
- **Corrosion Icons** is the last fallback of every family. It is a TrueType font that `fonts::icon_font()` builds in code: `.notdef` plus four triangles at U+23F4–U+23F7, with Inter's em, ascender and descender. egui draws `⏵` on submenus (the preset browser's folders) and Inter has no such glyph.

`fonts::install` sets them once per context: in `create_editor`'s build closure (each time the window opens), and in the web app's eframe creation closure (`corrosion::gui::install_fonts`). The editor's tests use `editor_test_context()`, which does the same. A context without them panics on its first layout ("FontFamily::Name(\"brand\") is not bound to any fonts").

**Sizes.** `font_size()` multiplies every editor size by `fonts::UI_EM_SCALE` (0.9525). That is Ubuntu Light's cap height over Inter's (0.693 / 0.7275 em), so capitals stay as tall as they were, and rows stay within 0.3 % of their old height (1.153 against 1.149 em). The layout's tuned size fractions still hold. IBM Plex Sans gets a glyph `FontTweak` of 1.042 on top, so the brand's capitals match too. Its rows are taller (1.3 em), which egui doesn't scale.

**Keeping the default fonts out.** `nih_plug_egui` depends on egui-baseview with its default features, which include `default_fonts`, and a dependent can't switch a transitive default feature off. So:
- `vendor/egui-baseview` (patched in through `[patch."https://github.com/BillyDM/egui-baseview.git"]`; see its `PATCHED.md`) drops `default_fonts` from its defaults;
- `nih_plug_egui` is used with `default-features = false, features = ["opengl"]`;
- the root `egui` and `web/editor`'s `egui` and `eframe` are used without default fonts.

`scripts/third_party_notices.py` fails if `epaint_default_fonts` reaches any shipped build (`FORBIDDEN`).

**Coverage.** `gui::fonts::tests`:
- `every_drawn_character_has_a_glyph` checks the editor's non-ASCII labels and units and egui's arrows in each family;
- `the_icon_font_draws_the_submenu_arrow` checks that `⏵` comes from Corrosion Icons, not the replacement glyph;
- `the_icon_font_is_well_formed` checks every table checksum and the file checksum.

### Editor keyboard (`add-editor-keyboard`)

`render_window_body` puts the panels in a vertical scroll view and pins the keyboard strip (`render_keyboard_strip`, C2–C6, MIDI 36–84 since `per-key-kits`) under it, so the strip stays in view.
- The window is 72 points taller than the 768-point layout height at 100 % (`BASE_EDITOR_HEIGHT` vs `BASE_LAYOUT_HEIGHT`; `height_pct` uses the latter, so the panels did not move).
- The mouse plays the key under the pointer while the button is down on the strip, with velocity 0.25–1.0 from the key's top to its bottom; black keys are hit-tested first.
- The computer keys `A W S E D F T G Y H U J K` play notes 60–72 by letter (egui-baseview reports no physical key), or 36–48 in Kit mode (`NoteSender::set_key_base`; a held key releases the note it started).

**When the keys are live.** They play only while the window is focused, the pointer is over the editor (`PointerState::has_pointer`), and no text field has focus (`wants_keyboard_input`; only the preset-name field takes focus).
- baseview reports focus loss only on macOS. On Windows and X11 the pointer leaving (`PointerGone`) stands in for it: it releases everything the strip holds.
- It also removes the mapped keys from egui's `keys_down`. egui never clears that set and marks a press of a key still in it as a repeat, so after a key-up lost to another window the next press would be ignored.
- X11 auto-repeat arrives as a key-up and key-down pair in one frame, unflagged; `key_actions` turns such a pair into one repeat.

**Path to the voices.** `NoteSender` (GUI) tracks which source holds each note (mouse, key), so a note held by both stops when both let go. It pushes `EditorNoteEvent`s into `EditorNotes`, a 256-slot `AtomicU32` ring; producers are serialised by a mutex the audio thread never takes. When the ring is full, events wait in a GUI-side `VecDeque` and are retried each frame, so none is lost.
- `Corrosion::process_block` drains the ring after `begin_block` through `handle_note_event`, as channel-0 notes with no voice ID at the block's first sample, before the host's events.
- After the block, it publishes `voice_manager.active_notes()` as a 128-bit mask for the highlights.
- nih-plug-egui keeps the editor state between openings, so a close is seen on the audio side: `process()` watches `editor_state.is_open()`, and on the open → closed edge `EditorNoteState` sends a note-off for every note the editor turned on (host notes are untouched). The strip forgets its holders when the window reopens.
- `editor_note_drain_is_alloc_free` covers the drain.

### Kit mode (`per-key-kits`)

**Data.** `src/kit/`.
- `KitPad { key, tune, level_db, values }` is the stored pad: the plain value of every parameter except `NON_PAD_PARAMS` (post chain, master, quality, sync, UI), keyed by parameter ID. `KitPad::from_params` snapshots the live parameters (modulated values, so the macros' voice-side bias is in the pad); `KitPad::params` rebuilds a `CorrosionParams` by overlaying the values on the default preset.
- **Untrusted input** (`harden-preset-file-input`, review R7 and N9): `level_db` is clamped to `PAD_LEVEL_DB_RANGE` (−60…+72 dB) on deserialize, in `from_params` and in `build`, so `"level_db": 800` can no longer make an infinite gain (the factory pads span +0.1…+56.7 dB and are unchanged). `KitPad::params` returns a `Result` and skips stored values that aren't finite (a `1e40` in the file loads that parameter at its default); `try_build`/`build` return `Result`/`Option`, and `KitTable::load` leaves the key of a pad the loader rejects empty, logs it, and loads the rest. The editor's load and store paths treat it like an empty key. Before, the loader's failure was an `expect` that panicked in `initialize` or on the GUI thread.
- `KitState { pads }` is the kit: a `#[persist = "kit"]` field of `CorrosionParams` (`Arc<RwLock<KitState>>`, saved with the project) and the optional `kit` field of a preset file (schema "4"; absent means no pads).
- `Pad` is the audio-side form, built once per pad by `KitPad::build`: the `NoteSetup` that `note_setup` returns for the pad's parameters, the tune, and the level as a linear gain.

**Pad table.** `KitTable` (`params.kit_table`): 128 seqlock slots (`AtomicU32` sequence + `UnsafeCell<MaybeUninit<Option<Pad>>>`). Writers (GUI, preset load, state restore) are serialised by a mutex the audio thread never takes; a reader copies the slot with volatile reads and retries up to 4 times while the sequence is odd or changes, then plays nothing. `KitTable::load(&KitState)` replaces every slot.
- nih-plug calls `initialize()` again after restoring state, so `initialize` rebuilds the table from `params.kit`; nothing deserialises on the audio thread.

**Note-on.** In Kit mode `handle_note_event` reads the key's pad and calls `Pad::play` → `VoiceManager::note_on_pad`, which shares `start_voice` with `note_on_addressed`:
- The voice starts at note `key + tune` into the mode bank, so a pad renders bit-identically to a live note at that pitch; `Voice::mark_pad` then sets the voice's note back to the key, so note-offs, chokes and expression still match it.
- `pad_voice` makes `update_live_controls` return early: knob moves don't reach pad voices. `pad_gain` multiplies the voice output after its clamp (mono and stereo paths), so the post chain sees the pad's level; it compresses above about −20 dB of pad level (the diode knee).
- Quality follows the live setting at note-on (`mode_count_scale`). `pad_note_ons_are_alloc_free_while_pads_are_assigned` covers real-time safety; a pad note-on costs the same as a live one (0.89–0.97×).

**Editor.** In Kit mode `render_window_body` takes `KIT_BAR_BASE_HEIGHT` (24 points at 100 %) from the scroll view for the kit bar (`render_kit_bar`: KEY, Tune, Assign, Clear, Full keyboard); the window keeps its size.
- `KitEditor { selected, full_keyboard, last_auditioned }`. A fresh press selects a key (`select_kit_key`), and a key with a pad loads its sound into the editor through the `ParamSetter` (`load_pad`, skipping the macros, `PAD_MACRO_PARAMS`, which also move post-chain controls).
- Assign stores `KitPad::from_params` with tune = `last_auditioned − key` (0 if none). `last_auditioned` is set by any editor note outside Kit mode and by selecting a pad (key + its tune); empty keys in Kit mode play nothing and don't set it.
- Keys outside `KIT_ZONE` (36–59) are painted `KIT_LOCKED_*` and filtered out of the mouse and computer keys unless Full keyboard is on; pads get a `KIT_PAD_BAND` band, the selected key an outline.

**Migration.** A preset (`migrate_old_kit_mode`) or project (`migrate_host_old_kit_mode` in `filter_state`) with Note Mode (formerly Play Mode) Kit and no `kit` field loads as Tonal. Host automation can't be migrated (BREAKING).

**Factory kits.** `src/presets/factory/drums.rs`: ten kits, 12 GM pads each, role-tuned (kicks −12, snares and claps +12, side sticks +24, hats +48, cymbals +36, toms 0). The seeder levels each pad alone with `level_pad` (bisecting its gain to the bank's target moved by the pad's role, `role_level_db`: kick +2 dB, hats and ride −4, crash −2, by ear, `converge-drum-pad-levels`; capped for headroom at velocity 127) and stores the levels in `levels.rs` (`PAD_LEVELS`, range `PAD_LEVEL_RANGE_DB` −40…+60 dB: one-shot hats put little energy in the floor's 2 s window). `every_drum_pad_meets_the_quality_floor` and `drum_kits_have_drum_character` check them.

### Web app (`add-web-app`)

The plugin also runs in a browser, with the same engine and editor, as two WebAssembly instances that share nothing:

```
 Main thread                                   AudioWorklet thread
┌───────────────────────────────┐ command     ┌──────────────────────────────┐
│ web/editor (eframe, canvas)   │ batches     │ web/engine (no JS glue)      │
│  WebEditor + EditorBridge     │────────────▶│  WebEngine: process_block    │
│  (own CorrosionParams mirror) │◀────────────│  per 128-frame quantum       │
│ web/www/app.js: MIDI, BPM,    │ reports     │                              │
│  session, IndexedDB, files    │ (32 ms)     │                              │
└───────────────────────────────┘             └──────────────────────────────┘
```

- **Workspace.** `web/` is a Cargo workspace of its own. Its `[patch]` points NIH-plug at `web/vendor/nih-plug` (fetched at the revision `Cargo.lock` pins by `web/scripts/fetch-nih-plug.sh`, plus `nih-plug-public-setters.patch`, which makes `ParamPtr::set_normalized_value` and `update_smoother` public). The plugin's builds never see the patch. Corrosion's `web-host` (engine) and `web-gui` (editor) features need it, so they build only there. Both workspaces also patch `nih_log` (NIH-plug's logger) to `vendor/nih_log`: 0.3.1 with the unmaintained `atty` (RUSTSEC-2021-0145) replaced by `std::io::IsTerminal`, the only change (`vendor/nih_log/PATCHED.md`). Drop it once a nih_log release no longer uses `atty`.
- **wasm32 in the plugin crate.** NIH-plug's default features (VST3) are off on `wasm32`, and the VST3 and CLAP exports are `cfg(not(target_arch = "wasm32"))`. `Corrosion::prepare` is what `initialize` does without a host context; the web engine calls it too.
- **Engine.** `src/web/mod.rs::WebEngine` plays the host: `prepare` at the page's rate, parameters by index in `param_map()` order, MIDI through `NoteEvent::from_midi` into a 512-event queue played at the next block's first sample, `process_block` into preallocated 1024-frame buffers, `load_preset`. `web/engine` exports it as C-ABI functions over a `Handle` (inbox, report buffer). The worklet (`web/www/engine-worklet.js`) gets the wasm bytes and compiles them itself: Chromium drops a `WebAssembly.Module` posted to a worklet.
- **Protocol.** `src/web/protocol.rs`: `[tag u8][len u32 LE][payload]` frames (`Param`, `Midi`, `EditorNoteOn/Off`, `ReleaseEditorNotes`, `Tempo`, `Kit` JSON) and a 24-byte `Report` (diode meter peak, voices, held-note mask). `WebEngine::apply` decodes without allocating; a kit rebuilds the pad table.
- **Editor side.** `src/web/editor_side.rs`: `WebGuiContext` is NIH-plug's `GuiContext` over the editor's own parameters, queuing what each parameter took; `EditorBridge` batches a frame (parameters, the keyboard's notes from its `EditorNotes` ring, a release-all, the kit when `KitTable::generation()` moves) and applies reports. With `web-gui`, `src/gui/editor.rs` compiles on plain `egui` without baseview, and `WebEditor` draws `render_page_body` in a `CentralPanel`: the panels and the strip with no scroll view, scaled to the page's width (`page_scale`). The page sets the canvas height to `content_height()` in CSS px (points × `pixels_per_point` ÷ `devicePixelRatio`), so only the page scrolls. Every frame the canvas's drawing buffer is set to its CSS size × `devicePixelRatio` when it differs (`fix-web-canvas-dpr`): eframe takes the buffer from `devicePixelContentBoxSize` and egui's scale from `devicePixelRatio`, and headless Chromium's ratio emulation reports them inconsistently, which cut the editor off at 938 / 704 CSS px (ratio 1.5 / 2) in the screenshots; `web/scripts/dpr.cjs` checks ratios 1, 1.5 and 2 in CI's `web` job. The wheel goes to eframe only over a popup (`wants_wheel`), and `focus()` doesn't scroll the page. The randomizer's seed comes from the page (`SystemTime::now` panics on `wasm32-unknown-unknown`).
- **Presets and session.** On wasm the editor keeps user presets in `presets::browser` (an in-memory store with the folder rules and overwrite confirmation of the user preset folder) instead of a folder; the page loads it from IndexedDB and stores what the editor saves. "Open folder" isn't drawn. The session is the current sound as preset JSON, autosaved to `localStorage`. The loaded preset's name (`CorrosionParams::loaded_preset`, `show-loaded-preset-name`) is kept beside it; in a DAW it is the persisted field `loaded-preset`, and state without it clears the name (`forget_host_loaded_preset`).
- **Cost.** wasm runs 1.3–2.1× slower than native; the heaviest factory preset with 16 voices takes about 61 % of a 128-frame block in V8 with `simd128` (design.md of `add-web-app`). The worklet reports its load (from `Date.now()`: worklets have no `performance.now()`).
- **Tests.** `web/engine/tests/`: `engine.rs` (notes, parameters, the offline renderer on seven presets), `bridge.rs` (each command, the report, the synced echo following the page tempo), `no_alloc.rs`. `web/scripts/smoke.cjs`, `dpr.cjs` and `features.cjs` drive the built app in headless Chromium; `visual.cjs` compares four views of the editor with `tests/fixtures/visual/` (a channel more than 16 away on more than 0.2 % of the pixels fails; `add-test-infrastructure`); `site.cjs` checks the site shell (below). Each takes the site's base URL.
- **Site** (`add-site-shell`). The host serves the whole site at `https://corrosion-vst.org`, as static assets:

  | Path | Source | What |
  |---|---|---|
  | `/` | `web/site/index.html`, `home.css` | home page |
  | `/play/` | `web/www/` + the two wasm builds | the web app (relative asset paths, so it moved unchanged) |
  | `/wiki/`, `/wiki/es/` | `web/guide/` (Astro Starlight) | the Corrosion Wiki ("Wiki de Corrosion"), the user guide in English and Spanish (below) |
  | `/theme/tokens.css` | `web/theme/tokens.css` | shared design tokens |
  | any other | `web/site/404.html` | themed 404 |

  `web/scripts/build.sh` assembles `web/dist` in this layout and stamps the build commit into each page's `#build`. The host redirects a directory to its trailing-slash form (`/play` → `/play/`) and answers unknown paths with the nearest `404.html`; `web/scripts/serve.cjs` follows the same two rules for CI and local checks. `site/_headers` covers every path (one-hour revalidating cache, `nosniff`).
- **Guide** (`add-user-guide`; shown to readers as "Corrosion Wiki" / "Wiki de Corrosion", `refine-wiki-naming-and-clips`). `web/guide/` is an Astro Starlight project (exact pins and lockfile; Node ≥ 22.23.4), `base: '/wiki'`, built by `npm run build` straight into `web/dist/wiki/`. English is the root locale (`src/content/docs/`), Spanish mirrors it under `src/content/docs/es/`. It's dark-only (the theme provider is overridden to always set `data-theme="dark"`, the theme switch is empty, `src/styles/guide.css` maps Starlight's variables to `web/theme/tokens.css`), with Pagefind search per language, the header linking back to `/` and `/play/`, and its own `wiki/404.html`. `sidebar.mjs` is the sitemap. Pages declare what they document in `covers:` front matter; pages not yet written show `<Stub />`. Components: `ParamReference` (one card per parameter, anchored by ID, `/wiki/reference/<panel>/#<id>`), `Clips` (buttons over one shared lazy `Audio`; every row opens with a caption, the control's editor label or its unique host name when two parameters share a label, or what a set compares, and each parameter button's title and accessible name give the value it plays, choices by option name, all from `src/lib/clip-labels.mjs`, which `npm run check` also uses to fail on an uncaptioned row or two rows on a page sharing a caption over different clips), `Stub`, `SiteLinks`; their UI strings are in `src/content/i18n/`.
  - **Data from the plugin.** `src/gui/controls.rs` holds the editor's control tables, `FIXED_CONTROLS`, the selector option lists and `help_for` without egui, so the CI lane reaches them. `corrosion::guide` builds `web/guide/src/data/parameters.json` (every host parameter in editor order: display range, default, unit, fixed controls or per-model slots, options, ⓘ help) and `models.json` (models, modes, factory folders and presets, drum kits, kit facts); `cargo run --bin export_guide_data` writes them, and `guide::tests::guide_data_equals_the_files_on_disk` fails on drift, naming the parameter. `parameters.es.json` is hand-written Spanish help keyed by ID.
  - **Clips.** `src/guide/clip_plan.rs` plans every clip: Min/Mid/Max per sound-shaping parameter over the base patch (Hand Strike on Plate, Space off, Render quality, C3 at velocity 100, note-off at 2 s; every clip renders `RELEASE_TAIL` (2 s; `DEMO_RELEASE_TAIL`, 4 s, for the home demos) past its last note-off and is cut sooner where its tail falls 60 dB under its peak (`trim_to_silence`, 50 ms fade at either cut), so releases are heard and silences dropped; velocity pairs, long notes and a 120 BPM Echo Sync demo where the effect needs them), exclusions and quiet points with reasons, exciters compared on Tank and objects with Felt Mallet, a representative preset per model, the drum kits and the home demos (`HOME_DEMOS`: a preset per curated folder, as notes, triads or a held note). `render_guide_clips` renders through `offline::render_preset_at_tempo`, levels each set (its reference at `TARGET_RMS`, peaks ≤ −1 dBFS) and writes WAVs and `clips.json`; `scripts/build-guide-clips.sh` encodes them with `opusenc --bitrate 48` into `web/guide/public/clips/` (committed; regenerate after a plan change or an engine-wide sound change). `guide_clip_plan_covers_every_parameter` and `guide_clip_manifest_is_complete_and_audible` (CI lane) fail on an unplanned parameter, a missing or silent clip, or a fingerprint that no longer matches the plan.
  - **Checks.** `npm run check` (`scripts/check.mjs`): EN/ES twins with the same heading levels, coverage of every model, mode, factory folder, feature and reference panel in both languages, Spanish text for every parameter, slot and option, clip references against `clips.json`; `--complete` also rejects `<Stub />` (turned on by `write-user-guide-content`). `starlight-links-validator` fails the build on a broken internal link. CI's `guide` job runs `npm ci`, the check and the build.
- **Theme.** The plugin's palette is `src/gui/palette.rs` (`[u8; 3]` constants, no egui), which the editor's `Color32` constants are built from. `web/theme/tokens.css` repeats it as CSS custom properties (`--charcoal` … `--thumb-border`) plus roles (`--bg`, `--surface`, `--text`, `--accent`, …), type and spacing; the home page, the app's page chrome and the guide use only these. `gui::palette::tests::site_theme_matches_editor_palette` (CI lane) fails, naming the colour, when the two differ. The site is dark-only.
- **Deploy.** The host runs the deploy build script in `web/scripts/` (installs Rust, the wasm32 target and the pinned prebuilt wasm-bindgen when missing, and Node 22.23.4 when the image's is older; then `build.sh`, which also builds the guide) and serves `web/dist` as static assets. It deploys from `main` only: its deploy check fails or is skipped on `dev` and on pull requests from `dev`, which is expected, not a broken build. The `web` CI job runs the same build script on every branch. Domain: `corrosion-vst.org` only. The old `preview.corrosion-vst.org` answers every request with a 301 to `https://corrosion-vst.org/play/`. Browser storage is per origin, so sessions and presets saved at `preview.` don't follow.

## 10. Build, Test, and QA Infrastructure

| Component | Purpose |
|---|---|
| `.github/workflows/ci.yml` | Runs on `dev`, `main`, `web`, fork pull requests and by hand (`extend-ci-windows-linux-macos`). `checks` on Linux (fmt, clippy `-D warnings`, musl tests, gnu GUI lane, `no_alloc`, docs with warnings denied, benchmarks compiled, renderer smoke and WAV check), Windows MSVC and macOS (clippy, tests, GUI lane, renderer smoke, `no_alloc`; on Windows that step turns on nih-plug's `assert_process_allocs`, which `Cargo.toml` leaves off there, and `the_checker_is_armed` proves the checker is installed on every platform). `bundle`: native VST3 and CLAP per platform with `scripts/bundle.sh` (macOS universal, ad-hoc signed), `scripts/check_bundle.sh`, clap-validator and pluginval. `nightly`: replaces the rolling `nightly` pre-release after a fully green run on main (`needs: [bundle, web, guide]` since `fix-test-and-ci-scripts`; it used to wait only for `bundle`). `web`: the web workspace's fmt, clippy (native and wasm), engine/bridge/no_alloc tests, the deploy build script, and the page in headless Chromium. `guide`: the guide's `npm ci`, `npm run check` and build (Node 22.23.4) |
| `scripts/verify-local.sh` | CI's Linux `checks` job (fmt, clippy, tests, GUI lane, `no_alloc`, docs with warnings denied, bench compile, render smoke) plus notices and a Linux bundle; its header names what it skips (validators, web, guide, Windows/macOS) |
| `scripts/validate-plugins.sh` | optional `pluginval` + `clap-validator` wrapper |
| `scripts/check_wav.py` / `analyze_wav.py` / `check_clicks.py` | offline artifact validation |
| `tests/daw/reaper-smoke.sh` | REAPER on Linux loads the CLAP, renders a note, saves, reopens and reads a parameter back; exit 77 when skipped. Local, not in CI |
| `scripts/bench_baseline.py` | per-machine benchmark medians, saved in `~/.cache/corrosion-bench` and compared later (flags > 1.25×) |
| `benches/performance.rs` | Criterion harness (voice, dense excitation, post chain, idle, offline, the plugin's whole output path via `offline::PresetRenderer`) |
| `tests/` | integration tests: no_alloc (with `the_checker_is_armed`), automation_stress, preset_roundtrip, preset_loading, body, drive dynamics, stereo width, velocity brightness and expressivity, chain distinctness, limiter, damage rattle, bow, MSEG loop safety, post-chain default DC, tidy render hash, plugin metrics |
| `src/bin/render.rs` | offline QA renderer incl. `--suite aliasing` → `aliasing_report.txt` |

`.cargo/config.toml` defaults the target to `x86_64-pc-windows-gnu` (the maintainer's
Windows host); on Linux set `CARGO_BUILD_TARGET`. CI tests on `x86_64-unknown-linux-musl`,
and the Linux bundle/validator flow uses `x86_64-unknown-linux-gnu`.

---

## 11. Status of Previously-Claimed Work (verified in code)

| Feature | Status | Evidence |
|---|---|---|
| Quality modes (Eco/Normal/High/Render) | Implemented | `params/enums.rs` `QualityMode`, `post_chain.rs` `set_quality_mode`, `lib.rs` mapping |
| Configurable oversampling 1/4/8/16 | Implemented | `oversampled_clipper.rs` + `half_band.rs`: half-band IIR up/down (`m06-m09-smooth-starvation-and-oversample-clipper`) |
| Idle rendering optimization | Implemented | `Voice::rendering` flag + `is_rendering()` gating in `manager.rs` |
| Aliasing measurement | Implemented (DFT proxy) | `offline/mod.rs::analyze_post_chain_aliasing`, `render --suite aliasing` |
| Output ceiling −0.3 dBFS | Implemented | `analog_ceiling` (default 0.9661 = `LIMITER_THRESHOLD`) is the ceiling in both limiter modes |

---

## 12. Known Architectural Decisions & Gaps

- **Per-sample audio, per-buffer parameters.** The exciter↔resonator loop must
  be per-sample (bidirectional coupling), and the post chain runs per sample
  too; its parameters are set once per buffer (`begin_block`). Block processing
  of the post chain remains a possible optimization.
- **All exciters resident per voice.** Trades memory (~all 16 structs × 16 voices)
  for allocation-free, branch-only dispatch.
- **Resonator mode count scales with QualityMode.** Each profile reports a base
  mode count (roughly 6–12); the active QualityMode multiplies that at note-on
  (Eco 0.5× / Normal 1.0× / High 1.5× / Render 2.0×), clamped to ≥1 mode. The
  multiplier is snapshotted into `VoiceControls.mode_count_scale` and only
  re-evaluates on the next note-on.
- **Approximate post DSP.** The post/space/output stages are intentionally
  cheaper than `original-specs/post-processing.md`. Treat that spec as a design
  target, not a description of shipped behavior.
- **Only the clipper is oversampled.** The Lorenz drive and the ladder filter's
  soft clip run at the host rate, so their aliasing is part of the sound: the
  whole-chain aliasing harness (`render --suite aliasing`: Render, drive 2.5,
  a 9 kHz tone) measures −20.5 dB (2026-11-14), the drive's own figure, while
  the clipper alone reaches −67 dB Normal and −105 dB Render at its defaults
  (−50.7 / −75.5 dB at Softness 0).
- **Single algorithmic resonator path.** The former dual path was retired
  (implemented 2026-05-27, see §5): `complex_algo` is gone,
  the per-object algorithmic generators are the sole engine, 14 per-object
  character params are exposed, and the profile tables are demoted to
  `mode_count`/budget/test metadata.

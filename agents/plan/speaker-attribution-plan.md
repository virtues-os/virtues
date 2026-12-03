# Speaker attribution: labeling who said each line

**Status: PARKED 2026-09-29.** Nothing below is built. Transcripts write
`[Speaker]:` with no number, and old numbered tags are flattened where
narrators read them (`virtues-core/src/transcript.rs`). Work resumes only if
day articles still invent who said what. The benchmark tables are in
[`agents/record/speaker-attribution.md`](../record/speaker-attribution.md).

## The problem and the first step if it reopens

`transcription_resolution` sends each 5-minute chunk to the audio model, which
cannot tell whose voice is whose, so a narrator that names a speaker is
guessing. A prompt cannot fix it: the model kept the same confidence when
handed a synthetic decoy voice as a reference (2026-07-16).

Start by labeling whole chunks that are nearly one voice. That keeps
single-shot transcription and needs only enrollment, the embedder and the
speech mask.

## What was ruled out

- **Model timestamps.** On 300 s clips `gemini-3-flash` returned timelines
  ending at 177–191 s, and its speaker labels matched real voices at 52–72%
  purity, where 50% is chance.
- **The loudest or most frequent voice is the owner.** Another voice can
  recur as often and as loudly. Without enrollment nothing is labeled "You".
- **sherpa-onnx's `SpeakerEmbeddingExtractor` as a parity reference.** Its
  features gave ResNet34 an EER of 15.2% against 0.7% with the model's own
  front-end.
- **MarbleNet for boundaries.** It detects presence, and stays as the gate
  that skips silent chunks.
- **int8, CAM++ on the NPU, DiariZen, Sortformer.** The record says why.

## Design

Everything runs inside `transcription_resolution` in pure Rust, as `vad.rs`
does: symphonia decode, a filterbank front-end, tract.

- **Embedder.** WeSpeaker ResNet34 (VoxCeleb), 256-d, input `[1, 148, 80]`
  (1.5 s). 3D-Speaker CAM++ (EER 2.2%) is the fallback. tract 0.21.17 loads
  both and matches onnxruntime to about 1e-5. The file is 25 MB, too big for
  `include_bytes!`.
- **Front-end, pinned.** Kaldi fbank: 80 bins, 25/10 ms, povey window,
  pre-emphasis 0.97, DC removal, dither 0, `low_freq = 20`, `high_freq = 0`
  (Nyquist), `snip_edges = true`. Then subtract each bin's per-window mean;
  leaving that out costs 5 pt of EER on CAM++ and 14 pt on ResNet34. The
  parity reference is `kaldi-native-fbank` with these options.
- **Speech and overlap.** pyannote segmentation-3.0 (MIT, sherpa-onnx export)
  under tract, in non-overlapping 10 s windows. p_speech = 1 − p(nobody);
  p_overlap is the sum of the two-speaker classes (69% precision, 71% recall
  at p ≥ 0.2). The record gives the export preparation tract needs. Ship the
  prepared 5.9 MB file and the script that makes it.
- **Labeling.** Score 1.5 s windows at a 0.75 s hop, where p_speech ≥ 0.5,
  against every stored print. A frame is unsure where p_overlap ≥ 0.2, You
  where the owner cosine clears τ, otherwise other. Apply a 0.5 s median
  filter, drop You runs under 1 s, merge into turns. A turn is You only when
  80% of its windows clear τ, it is not mostly unsure, and the owner's best
  centroid beats every known other voice by 0.1.
- **Transcription.** One voice or no print: the single-shot call. Two or more
  voices: send the turns as ordered audio parts in one request, each after a
  text tag such as `[T7]`, and ask for `parts: [{id, text}]` beside the
  unchanged title, summary, entities and scene. The gateway took 39 and 42
  parts and returned one entry per part, at 76–92% of the single-shot word
  count and about 40% less cost. One part came back at 13 words per second:
  text bled across a boundary.
- **Writing labels.** Rewrite `text` as `[You]: …` / `[Speaker 2]: …` so no
  reader changes, and store `metadata.turns: [{id, start, end, voice, score,
  text}]`. A 30-minute cache of earlier chunks' centroids keeps `[Speaker 2]`
  one person through a conversation. The rule against "you said" in
  `skills/day-summary-eod/references/writer.md` changes with it.
- **Enrollment.** The server clusters its own audio, the app plays three
  4-second clips of each recurring voice, and you tap the ones that are
  yours. Clips are cut on request and never stored. The fallback is 30 s read
  aloud. A phone in a pocket records your voice as a separate cluster that a
  print from the open misses, so a print stores up to 5 centroids. A second
  centroid lets another recurring voice clear τ, so the voices you reject
  are stored as known others for the margin.
- **Storage.** `app_voiceprint (id, label, is_owner, model, centroids
  real[][], source, created_at, updated_at)`. The print is a biometric: it
  stays on your server, goes to no model or relay, and can be deleted in
  Settings. A model change means enrolling again.

## Measurements the record does not carry

AMI lapel benchmark, frame level:

| Rule | "You" while owner silent | More than 0.75 s from owner speech | "You" during crosstalk | Owner frames labeled You |
|---|---|---|---|---|
| No overlap gate | 7.7% | 2.6% | 20% | 83% |
| Unsure where p_overlap ≥ 0.2 | 4.7% | 1.3% | 7.8% | 67% |
| Unsure where p_overlap ≥ 0.1 | 3.3% | 0.8% | 6.0% | 63% |

The share of a turn's windows above τ is a second abstain signal; with the
overlap gate it lifts turn precision from 0.76 to 0.94. AMI has more overlap
than pocket audio, so these rates are an upper bound.

Time per call on a Dragon Q6A:

| Model | tract, one A78 | onnxruntime, one A78 | NPU, w8a16 |
|---|---|---|---|
| ResNet34, 1.5 s window | 206 ms | 219 ms | 2.2 ms |
| 3D-Speaker CAM++, 1.5 s window | 116 ms | 67 ms | broken |
| segmentation-3.0, 10 s window | 158 ms (A55: 757 ms) | 102 ms | not tried |

**The NPU path has to be rebuilt.** `virtues-qnnd` and the QAIRT fetch are no
longer in the code; only their removal is
(`virtues-core/src/cli/system_repairs.rs`). Measured: AI Hub's
`precompiled_qnn_onnx` zip holds `model.bin`, a raw context binary; input is
uint16 (scale 3.5e-4, zero point 34381); QAIRT `2.45.0.260326` loads
2.42-built binaries and 2.42 refuses 2.45 ones; w8a16 has EER 1.5%.

In a blind listening check on real audio, every error was a missed owner
label. One-off voices that clear τ were not measured.

## Gates before it ships

1. **Front-end parity.** A committed test fixes the EER on a labeled window
   set from AMI or VoxCeleb and fails when it drifts.
2. **Recall.** Turn-parts mode reaches 95% of the single-shot word count on
   30 multi-speaker chunks. Levers: pad parts to the nearest low-energy
   frame, keep unknown-voice turns, merge turns under 2 s. If it fails, stop.
3. **Bleed guard.** A part over a characters-per-second budget gets `""` and
   a flag.
4. **Attribution.** The owner labels about 50 turns from 3 conditions. Set τ
   so You frames more than 0.75 s from owner speech stay under 1%, with no
   floor on recall.
5. **Shadow week.** Write `metadata.shadow_turns` only, then compare.

## Order of work

1. Rerun both embedders on the server's own audio with the corrected
   front-end. The first comparison there used sherpa's features.
2. `speaker.rs`: front-end, embedder, windows to turns, the `app_voiceprint`
   migration (claim its number first), gate 1.
3. Enrollment: the clustering job, the question, the clip endpoint.
4. The turn-parts path with gates 2–4, then the shadow week.
5. Named voices, the centroid cache, a backfill you start.

## Open decisions

- Model delivery: a SHA-pinned fetch in the release build (recommended), Git
  LFS, or a download on first use.
- Storing prints of other people is a consent question nobody has answered.
- Licenses to confirm and record in
  `skills/transcription-resolution/src/assets/NOTICE`: 3D-Speaker and WeSpeaker
  are Apache-2.0, VoxCeleb is CC BY 4.0.
- A turn that fails τ: `[Speaker N]` (recommended) or `[Unclear]`.
- An overlapped turn: `[You and Speaker 2]`, `[Unclear]` or `[Speaker N]`.
  It never says `[You]` alone.
- Whether voices `scene` flags as `background_media` get their own label.

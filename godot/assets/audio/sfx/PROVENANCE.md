# Provenance — Portlight Bounty P0 Sound Cues (Cues 1–7)

Seven sound cues for `portlight-bounty` (`res://assets/audio/sfx/{id}.ogg`), replacing draft PR `#45` after Director ear audition on 2026-12-01 (audition page 3, `sha256: 649bc83135af2c7d883b4d442f7ee527606c942f33fde91259155cc98cc4839d`).

Generated 2026-12-01 locally with ComfyUI `0.45.0` and verified reproducible: regenerating all seven cues from their recorded recipes yielded identical decoded audio samples.

## Delivered Game Files

| Cue | Idea | Model | Seed | Length | Loudness | True peak | Bytes | SHA-256 |
|---|---|---|---|---|---|---|---|---|
| `sfx_ui_newgame_start.ogg` | bell-two | `stable_audio_3_small_sfx` | `20261201` | 1.80 s | -20.1 LUFS-M | -8.5 dBTP | 20,453 | `862f7a23595305758e949eacbc51f81cab61f0ec3dc60b48be0d9fe3421405e3` |
| `sfx_ui_port_open.ogg` | door-latch | `stable_audio_3_small_sfx` | `20261201` | 0.80 s | -20.1 LUFS-M | -1.5 dBTP | 11,546 | `2f49b802a99d12e16396d7da0aa0fa2cb78b92535afb2f7c27e138557ee36375` |
| `sfx_ui_contracts_open.ogg` | scroll | `stable_audio_3_small_sfx` | `20261204` | 0.80 s | -20.5 LUFS-M | -1.0 dBTP | 14,503 | `cb705b38c0374c8e843917db9e598dd4247d4533b0f7059394352d5b7379e542` |
| `sfx_ui_contract_accept.ogg` | quill-seal | `stable_audio_3_medium` | `20261201` | 0.66 s | -20.5 LUFS-M | -2.1 dBTP | 11,898 | `27c073237dc5bb2da8e811d8a82f3786e528af56fc5561d24a3919d45c6335b3` |
| `sfx_ui_trade_coin.ogg` | table | `stable_audio_3_small_sfx` | `20261204` | 0.80 s | -20.1 LUFS-M | -1.9 dBTP | 14,376 | `b3f103976dc3d9fdc28af5a02281d4f20310c198cabf3c9ce4672ac941ee8ffb` |
| `sfx_chart_sail_depart.ogg` | sail-fill | `stable_audio_3_small_sfx` | `20261202` | 1.80 s | -18.4 LUFS-M | -1.5 dBTP | 24,942 | `94b15e9f8c6dde82c4317d587c2964e7f9da2349f0128c8374aa074acbe9981f` |
| `sfx_chart_next_day.ogg` | bell-one | `stable_audio_3_small_sfx` | `20261202` | 1.80 s | -18.0 LUFS-M | -4.8 dBTP | 20,775 | `e7f73782a5d6842133e08431f1162cc192f704088ee480b8ef8d37eee620141e` |

- **Format:** Mono, 44.1 kHz, OGG Vorbis `q5` (`-ac 1 -ar 44100 -c:a libvorbis -q:a 5`).
- **Loudness:** EBU R 128 momentary (loudest 400 ms window): `-20 LUFS-M` for `sfx_ui`, `-18 LUFS-M` for `sfx_chart`; true peak `<= -1.0 dBTP`; at most `2 dB` of limiting (`alimiter` applied on `contracts_open`, `contract_accept`, and `sail_depart`).

## Models & Graph

- **Source:** `https://huggingface.co/Comfy-Org/stable-audio-3` at revision `75aad8836271cb5a5123fb58304fae5d3bb4b0f9` (repackaged from `stabilityai/stable-audio-3-small-sfx` and `stabilityai/stable-audio-3-medium`).
- **Checkpoints:**
  - `checkpoints/stable_audio_3_small_sfx.safetensors` (`sha256: ed9cf1b6172f1a8c2921a9560c21109ff3239524563ced9dce6dcdef41e2f515`)
  - `checkpoints/stable_audio_3_medium.safetensors` (`sha256: 48d9c65e290e7bcd5194e0633bfc2424a59ee9683f5c2d58762d997b7d8ce0b5`)
  - `text_encoders/t5gemma_b_b_ul2.safetensors` (`sha256: 1e1eba25be8872edb0d3c6335c6658fd6388e7b14b60da6e454e404cfcd8150e`)
- **Graph & Sampler:** `CheckpointLoaderSimple -> CLIPLoader (type stable_audio) -> CLIPTextEncode -> ConditioningStableAudio -> EmptyLatentAudio -> KSampler (lcm, simple, 8 steps, cfg 1, denoise 1) -> VAEDecodeAudio -> SaveAudio`.

## Per-Cue Recipes

- **`sfx_ui_newgame_start`** (`stable_audio_3_small_sfx`, seed `20261201`, 5 s): *"A brass ship's bell struck twice in quick succession, bright clear ring with a long natural decay, single isolated sound effect, close microphone, dry studio recording, clean and detailed, silent background"*; `atrim=0.0000:1.8000`, fade in 3 ms / fade out 250 ms at 1.55 s, `volume=-3.60dB`.
- **`sfx_ui_port_open`** (`stable_audio_3_small_sfx`, seed `20261201`, 3 s): *"An iron latch lifts and a heavy wooden door swings open, short creak, single isolated sound effect, close microphone, dry studio recording, clean and detailed, silent background"*; `atrim=0.0150:0.8150`, fade in 3 ms / fade out 250 ms at 0.55 s, `volume=11.00dB`.
- **`sfx_ui_contracts_open`** (`stable_audio_3_small_sfx`, seed `20261204`, 3 s): *"A parchment scroll unrolled quickly on a wooden desk, crisp dry paper rustle, single isolated sound effect, close microphone, dry studio recording, clean and detailed, silent background"*; `atrim=0.2150:1.0150`, fade in 3 ms / fade out 250 ms at 0.55 s, `volume=13.70dB`, `alimiter=0.8610`.
- **`sfx_ui_contract_accept`** (`stable_audio_3_medium`, seed `20261201`, 3 s): *"A quill pen scratches a short signature on parchment, then a wax seal is stamped down firmly, single isolated sound effect, close microphone, dry studio recording, clean and detailed, silent background"*; `atrim=0.0000:0.6600`, fade in 3 ms / fade out 120 ms at 0.54 s, `volume=9.80dB`, `alimiter=0.8610`.
- **`sfx_ui_trade_coin`** (`stable_audio_3_small_sfx`, seed `20261204`, 3 s): *"Three heavy gold coins counted quickly onto a wooden table, bright ringing clinks, single isolated sound effect, close microphone, dry studio recording, clean and detailed, silent background"*; `atrim=0.2750:1.0750`, fade in 3 ms / fade out 250 ms at 0.55 s, `volume=11.10dB`.
- **`sfx_chart_sail_depart`** (`stable_audio_3_small_sfx`, seed `20261202`, 5 s): *"A large canvas sail fills with wind and snaps taut, ropes creak, water rushes past a wooden hull, single isolated sound effect, close microphone, dry studio recording, clean and detailed, silent background"*; `atrim=0.5350:2.3350`, fade in 3 ms / fade out 250 ms at 1.55 s, `volume=9.20dB`, `alimiter=0.8610`.
- **`sfx_chart_next_day`** (`stable_audio_3_small_sfx`, seed `20261202`, 4 s): *"A single soft strike of a brass ship's bell at a distance over calm water, warm ring with a gentle decay, single isolated sound effect, close microphone, dry studio recording, clean and detailed, silent background"*; `atrim=0.1550:1.9550`, fade in 3 ms / fade out 250 ms at 1.55 s, `volume=11.10dB`.

## Licence & Attribution Notice

- **Powered by Stability AI.** Generated with `stabilityai/stable-audio-3-small-sfx` and `stabilityai/stable-audio-3-medium`, both published by Stability AI under the **Stability AI Community License Agreement** (last updated 2024-07-05; `license_name: stable-audio-community` verified directly on both upstream Hugging Face model cards on 2026-12-01). The repository owner holds an activated Stability AI Community License registration. Under the agreement, outputs are owned by the user and excluded from Derivative Works; no model weights are distributed in this repository.
- **Text encoder notice:** Both models use `t5gemma_b_b_ul2` redistributed under the **Gemma Terms of Use** (`https://ai.google.dev/gemma/terms`). Under Section 1.1(e), outputs are not deemed Model Derivatives; usage complies with Section 3.2 use restrictions.

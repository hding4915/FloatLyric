# Lyric Extractor Eval Set (Dev & Holdout)

Target metric: **`Shifted ≤0.5s ≥ 90%`** on every verified song across Tier-1 languages (`en`, `zh`, `ja`).
Audio and `.lrc` files stay local (`G:\FloatLyric\lyrics\`, `G:\FloatLyric\eval-extra\`, `G:\FloatLyric\eval-word-refs\`, and `%LOCALAPPDATA%\FloatLyric\extractor\`); only the track manifest is recorded here.

## Dev Set (15 verified songs: 7 en, 4 zh, 4 ja)

Used for head-to-head engine benchmarking and iterative tuning.
*(Note: `Queen - Bohemian Rhapsody` was excluded from automated scoring after both HuBERT CTC and Whisper independently agreed within 0.03–0.17 s while all available LRCLIB LRCs showed a 1.4 s splice offset in the opera/rock section against YouTube's 2011 Remaster.)*

### English (7)
- `G:\FloatLyric\lyrics\Alex Goot - Photograph.lrc`
- `G:\FloatLyric\lyrics\Bon Jovi - Wanted Dead Or Alive.lrc`
- `G:\FloatLyric\lyrics\HOYO-MiX - TruE.lrc`
- `G:\FloatLyric\lyrics\Owl City - Good Time.lrc`
- `G:\FloatLyric\lyrics\Pretty Patterns - VOIDS.lrc`
- `G:\FloatLyric\lyrics\Sān-Z - Stars Align.lrc`
- `G:\FloatLyric\lyrics\Wuthering Waves - Voyaging Star's Farewell.lrc`

### Chinese (4)
- `G:\FloatLyric\Wuthering Waves - 塵外客.lrc` (NetEase reference; do not use the extractor output in `lyrics\`)
- `G:\FloatLyric\lyrics\Wuthering Waves - Hear the Wind Sing.lrc`
- `G:\FloatLyric\lyrics\Wuthering Waves - Moon's Voice Ends, Heart's Light Shines.lrc`
- `G:\FloatLyric\lyrics\Wuthering Waves - Song of Xuanling.lrc`

### Japanese (4)
- `G:\FloatLyric\lyrics\Wuthering Waves - 絶やさぬスタートーチ.lrc`
- `G:\FloatLyric\eval-extra\YOASOBI - 夜に駆ける.lrc`
- `G:\FloatLyric\eval-extra\Kenshi Yonezu - Lemon.lrc`
- `G:\FloatLyric\eval-extra\Yorushika - ただ君に晴れ.lrc`

## Holdout Set (8 verified songs: 3 en, 3 zh, 2 ja)

Do **not** tune parameters against Holdout. Evaluate only after Dev reaches ≥ 90% on every verified song.
*(Tracks whose official studio audio is unavailable within 2 s in YouTube's top-10 Topic results—`Runaway`, `Catch Me If You Can`, `ラストティーン`, `Pretender`, `アイドル`—were replaced per ground-truth hygiene rules.)*

### English (3)
- `G:\FloatLyric\lyrics\Pretty Patterns - ATLAS.lrc`
- `G:\FloatLyric\lyrics\Wuthering Waves - Bury Me in Sunlight.lrc`
- `G:\FloatLyric\lyrics\Wuthering Waves - Eisodus.lrc`

### Chinese (3)
- `G:\FloatLyric\lyrics\Wuthering Waves - 心願吟.lrc`
- `G:\FloatLyric\eval-extra\Eric Chou - 你，好不好？.lrc`
- `G:\FloatLyric\eval-extra\Mayday - 突然好想你.lrc`

### Japanese (2)
- `G:\FloatLyric\eval-extra\Aimyon - マリーゴールド.lrc`
- `G:\FloatLyric\eval-extra\Kenshi Yonezu - KICK BACK.lrc`

## Word-Level References (NetEase `yrc`)

Saved once as enhanced LRC under `G:\FloatLyric\eval-word-refs\<Artist> - <Title>.lrc` so word-level eval (`eval.py --cached G:\FloatLyric\eval-word-refs\*.lrc`) runs offline and repeatably.

> **Language bias:** Dev word-level references lean English (4 of 5 Dev songs are English, 0 Chinese, 1 Japanese; Holdout has 2 Chinese and 0 Japanese), so Chinese and Japanese word accuracy is under-measured.

### Dev songs with word-level references (5/15: 4 en, 0 zh, 1 ja)
- `G:\FloatLyric\eval-word-refs\Alex Goot - Photograph.lrc` (en, NetEase id `28248876`)
- `G:\FloatLyric\eval-word-refs\Bon Jovi - Wanted Dead Or Alive.lrc` (en, NetEase id `1399052984`)
- `G:\FloatLyric\eval-word-refs\HOYO-MiX - TruE.lrc` (en, NetEase id `1971144922`)
- `G:\FloatLyric\eval-word-refs\Owl City - Good Time.lrc` (en, NetEase id `17706562`)
- `G:\FloatLyric\eval-word-refs\Kenshi Yonezu - Lemon.lrc` (ja, NetEase id `1466598056`)

### Dev songs without NetEase word timing (10/15: 3 en, 4 zh, 3 ja)
- English: `Pretty Patterns - VOIDS`, `Sān-Z - Stars Align`, `Wuthering Waves - Voyaging Star's Farewell`
- Chinese: `Wuthering Waves - 塵外客`, `Wuthering Waves - Hear the Wind Sing`, `Wuthering Waves - Moon's Voice Ends, Heart's Light Shines`, `Wuthering Waves - Song of Xuanling`
- Japanese: `Wuthering Waves - 絶やさぬスタートーチ`, `YOASOBI - 夜に駆ける` (only a Project Sekai cover has `yrc`, excluded), `Yorushika - ただ君に晴れ`

### Holdout songs with word-level references (2/8: 0 en, 2 zh, 0 ja)
- `G:\FloatLyric\eval-word-refs\Eric Chou - 你，好不好？.lrc` (zh, NetEase id `424264505`)
- `G:\FloatLyric\eval-word-refs\Mayday - 突然好想你.lrc` (zh, NetEase id `385781`)

### Holdout songs without NetEase word timing (6/8: 3 en, 1 zh, 2 ja)
- English: `Pretty Patterns - ATLAS`, `Wuthering Waves - Bury Me in Sunlight`, `Wuthering Waves - Eisodus`
- Chinese: `Wuthering Waves - 心願吟`
- Japanese: `Aimyon - マリーゴールド`, `Kenshi Yonezu - KICK BACK`

### Trust Threshold Tuning (2026-12-12)

Tuned `CTC_WORD_CONFIDENCE` on Dev only (`en`: `0.3 → 0.5`, `ja`: `0.05 → 0.01`; `zh` kept at `0.005` since Dev has no `zh` word references; Whisper `WORD_CONFIDENCE` kept at `0.3`):

| Split / Group | Before (`en:0.3, ja:0.05`) | After (`en:0.5, ja:0.01`) |
| --- | --- | --- |
| Dev `en` (4 songs) | 1085/1165 (93%), med 0.03s, **96%** ≤0.5s (min song 90%) | 975/1165 (84%), med 0.03s, **97%** ≤0.5s (min song 95%) |
| Dev `ja` (1 song) | 341/518 (66%), med 0.11s, **94%** ≤0.5s | 446/518 (86%), med 0.10s, **93%** ≤0.5s |
| Dev Overall (5 songs) | 1426/1683 (85%), med 0.04s, **95%** ≤0.5s | 1421/1683 (84%), med 0.04s, **96%** ≤0.5s |
| Holdout `zh` (2 songs, `zh:0.005`) | — | 598/677 (88%), med 0.07s, **97%** ≤0.5s (`你，好不好？` 99%, `突然好想你` 95%) |

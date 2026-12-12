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

Saved once as enhanced LRC (including trailing `<end>` tag from `yrc` last-word duration) under `G:\FloatLyric\eval-word-refs\<Artist> - <Title>.lrc` so word-level eval (`eval.py --cached ...`) runs offline and repeatably.

Hard gates for word-level optimization (#51): per-song `Word shifted ≤0.5s ≥ 90%`, per-language word `Coverage ≥ 80%`, and zero regression on the 23-song line-level Dev/Holdout above. Primary optimization targets: `Word shifted ≤0.2s` and `End shifted ≤0.5s`.

### Word Dev Set (15 verified songs: 5 en, 5 zh, 5 ja)

Stratified across slow ballad, mid-tempo pop, and fast rock/anime/rap per language.

#### English (5)
- `G:\FloatLyric\eval-word-refs\Alex Goot - Photograph.lrc` (en, mid-acoustic, NetEase id `28248876`)
- `G:\FloatLyric\eval-word-refs\Bon Jovi - Wanted Dead Or Alive.lrc` (en, rock-ballad, NetEase id `1399052984`)
- `G:\FloatLyric\eval-word-refs\HOYO-MiX - TruE.lrc` (en, slow-ballad, NetEase id `1971144922`)
- `G:\FloatLyric\eval-word-refs\Owl City - Good Time.lrc` (en, upbeat-pop, NetEase id `17706562`)
- `G:\FloatLyric\eval-word-refs\Linkin Park - Numb.lrc` (en, fast-rock, NetEase id `16686599`)

#### Chinese (5)
- `G:\FloatLyric\eval-word-refs\JJ Lin - 修煉愛情.lrc` (zh, slow-ballad, NetEase id `25727803`)
- `G:\FloatLyric\eval-word-refs\Eason Chan - 十年.lrc` (zh, slow-ballad, NetEase id `66842`)
- `G:\FloatLyric\eval-word-refs\G.E.M. - 光年之外.lrc` (zh, mid-power, NetEase id `449818741`)
- `G:\FloatLyric\eval-word-refs\Mayday - 倔強.lrc` (zh, fast-rock, NetEase id `386005`)
- `G:\FloatLyric\eval-word-refs\G.E.M. - 差不多姑娘.lrc` (zh, fast-rap, NetEase id `1379444316`)

#### Japanese (5)
- `G:\FloatLyric\eval-word-refs\Kenshi Yonezu - Lemon.lrc` (ja, mid-ballad, NetEase id `1466598056`)
- `G:\FloatLyric\eval-word-refs\YOASOBI - 優しい彗星.lrc` (ja, mid-pop, NetEase id `1809741562`)
- `G:\FloatLyric\eval-word-refs\LiSA - 紅蓮華.lrc` (ja, fast-anime, NetEase id `1360592706`)
- `G:\FloatLyric\eval-word-refs\LiSA - 炎.lrc` (ja, slow-ballad, NetEase id `1482909485`)
- `G:\FloatLyric\eval-word-refs\Aimer - 残響散歌.lrc` (ja, fast-anime, NetEase id `1897084229`)

### Word Holdout Set (9 verified songs: 3 en, 3 zh, 3 ja)

Do **not** tune parameters or inspect word-level errors on Word Holdout until Word Dev optimization is finalized. *(All 7 new Holdout tracks passed line-level hygiene at 92%–99% `Shifted ≤0.5s` without inspecting word-level scores.)*

#### English (3)
- `G:\FloatLyric\eval-word-refs\Adele - Someone Like You.lrc` (en, slow-ballad, NetEase id `16435049`)
- `G:\FloatLyric\eval-word-refs\Taylor Swift - Blank Space.lrc` (en, mid-pop, NetEase id `29572501`)
- `G:\FloatLyric\eval-word-refs\OneRepublic - Counting Stars.lrc` (en, fast-pop, NetEase id `26060065`)

#### Chinese (3)
- `G:\FloatLyric\eval-word-refs\Eric Chou - 你，好不好？.lrc` (zh, slow-ballad, NetEase id `424264505`)
- `G:\FloatLyric\eval-word-refs\Mayday - 突然好想你.lrc` (zh, mid-rock, NetEase id `385781`)
- `G:\FloatLyric\eval-word-refs\Eason Chan - 孤勇者.lrc` (zh, fast-pop, NetEase id `1901371647`)

#### Japanese (3)
- `G:\FloatLyric\eval-word-refs\Yuuri - ドライフラワー.lrc` (ja, slow-ballad, NetEase id `1905070116`)
- `G:\FloatLyric\eval-word-refs\Fujii Kaze - きらり.lrc` (ja, mid-fast, NetEase id `1930772313`)
- `G:\FloatLyric\eval-word-refs\YOASOBI - 怪物.lrc` (ja, fast-pop, NetEase id `1893590233`)

### Word Dev Baseline (2026-12-12, #51 Phase 1)

Measured via `eval.py --cached` on the 15-song Word Dev set (`CTC_WORD_CONFIDENCE`: `en:0.5, zh:0.005, ja:0.01`, `WORD_CONFIDENCE: 0.3`):

| Group / Song | Lang | Words (Cov) | Word offset | Word med | Word ≤0.2s | Word ≤0.3s | Word ≤0.5s | End ≤0.5s |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Alex Goot - Photograph | en | 440/462 (95%) | +0.08s | 0.03s | 98% | 100% | 100% | 58% |
| Bon Jovi - Wanted Dead Or Alive | en | 165/221 (75%) | +0.33s | 0.04s | 91% | 95% | 95% | 3% |
| HOYO-MiX - TruE | en | 112/145 (77%) | +0.09s | 0.04s | 91% | 95% | 95% | 50% |
| Owl City - Good Time | en | 258/337 (77%) | +0.06s | 0.03s | 95% | 95% | 97% | 74% |
| Linkin Park - Numb | en | 231/295 (78%) | +0.07s | 0.02s | 97% | 97% | 100% | 50% |
| JJ Lin - 修煉愛情 | zh | 434/434 (100%) | +0.04s | 0.07s | 87% | 95% | 100% | 21% |
| Eason Chan - 十年 | zh | 276/294 (94%) | +0.46s | 0.06s | 95% | 99% | 100% | 39% |
| G.E.M. - 光年之外 | zh | 338/397 (85%) | +0.07s | 0.07s | 91% | 96% | 99% | 52% |
| Mayday - 倔強 | zh | 413/429 (96%) | +0.19s | 0.07s | 88% | 95% | 98% | 78% |
| G.E.M. - 差不多姑娘 | zh | 709/747 (95%) | +0.06s | 0.04s | 97% | 97% | 98% | 79% |
| Kenshi Yonezu - Lemon | ja | 446/518 (86%) | +0.41s | 0.10s | 72% | 83% | 93% | 63% |
| YOASOBI - 優しい彗星 | ja | 360/424 (85%) | -0.68s | 0.09s | 79% | 87% | 94% | 79% |
| LiSA - 紅蓮華 | ja | 282/473 (60%) | +0.02s | 0.09s | 71% | 79% | 85% | 54% |
| LiSA - 炎 | ja | 309/361 (86%) | +0.02s | 0.09s | 74% | 82% | 91% | 32% |
| Aimer - 残響散歌 | ja | 263/349 (75%) | +0.03s | 0.09s | 73% | 82% | 90% | 86% |
| **en subtotal** | en | 1206/1460 (83%) | — | 0.03s | 95% | 97% | 98% | 49% |
| **zh subtotal** | zh | 2170/2301 (94%) | — | 0.06s | 92% | 96% | 99% | 56% |
| **ja subtotal** | ja | 1660/2125 (78%) | — | 0.09s | 74% | 83% | 91% | 63% |
| **Overall** | all | 5036/5886 (86%) | — | 0.05s | 87% | 92% | 96% | 56% |

### Word Timing Optimization (2026-12-12, #51 Phase 2)

Changes in `extractor/extractor/ctc.py`:
1. Added `_extend_end_rms` vocal-sustain RMS tracking in `align_ctc` (`rel=0.15, abs=0.012, max=2.0s, hang=0.08s`) so trailing `<end>` tags follow sustained vocal endings instead of stopping at the last CTC token spike.
2. Replaced `_map_words` linear stretching in `fuse_whisper_ctc` with `_clamp_words` (preserving CTC's frame-locked word starts and vocal-sustain `ce` on line-start consensus, without dropping when Whisper's word tags are absent).
3. Retuned `CTC_WORD_CONFIDENCE` on the 15-song Word Dev set (`en`: `0.5 → 0.4`, `zh`: `0.005`, `ja`: `0.01 → 0.003`).

| Split / Group | Words (Cov) | Word med | Word ≤0.2s | Word ≤0.3s | Word ≤0.5s | End ≤0.5s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Dev `en` (5 songs) | 1272/1460 (87%) | 0.03s | 94% | 96% | 97% (min 93%) | 76% |
| Dev `zh` (5 songs) | 2199/2301 (96%) | 0.03s | 97% | 98% | 99% (min 98%) | 90% |
| Dev `ja` (5 songs) | 1866/2125 (88%) | 0.04s | 82% | 87% | 93% (min 91%) | 85% |
| **Dev Overall (15)** | **5337/5886 (91%)** | **0.03s** | **91%** | **94%** | **96%** | **84%** |
| Holdout `en` (3 songs) | 1298/1373 (95%) | 0.03s | 95% | 98% | 99% (min 97%) | 91% |
| Holdout `zh` (3 songs) | 1033/1139 (91%) | 0.03s | 96% | 98% | 98% (min 98%) | 73% |
| Holdout `ja` (3 songs) | 1436/1573 (91%) | 0.03s | 92% | 95% | 97% (min 95%) | 94% |
| **Holdout Overall (9)** | **3767/4085 (92%)** | **0.03s** | **94%** | **97%** | **98%** | **87%** |

### Trust Threshold Tuning (2026-12-12, #49)

Tuned `CTC_WORD_CONFIDENCE` on the original 5-song Dev set (`en`: `0.3 → 0.5`, `ja`: `0.05 → 0.01`; `zh` kept at `0.005`; Whisper `WORD_CONFIDENCE` kept at `0.3`):

| Split / Group | Before (`en:0.3, ja:0.05`) | After (`en:0.5, ja:0.01`) |
| --- | --- | --- |
| Dev `en` (4 songs) | 1085/1165 (93%), med 0.03s, **96%** ≤0.5s (min song 90%) | 975/1165 (84%), med 0.03s, **97%** ≤0.5s (min song 95%) |
| Dev `ja` (1 song) | 341/518 (66%), med 0.11s, **94%** ≤0.5s | 446/518 (86%), med 0.10s, **93%** ≤0.5s |
| Dev Overall (5 songs) | 1426/1683 (85%), med 0.04s, **95%** ≤0.5s | 1421/1683 (84%), med 0.04s, **96%** ≤0.5s |
| Holdout `zh` (2 songs, `zh:0.005`) | — | 598/677 (88%), med 0.07s, **97%** ≤0.5s (`你，好不好？` 99%, `突然好想你` 95%) |

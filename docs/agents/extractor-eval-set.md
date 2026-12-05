# Lyric Extractor Eval Set (Dev & Holdout)

Target metric: **`Shifted ≤0.5s ≥ 90%`** on every verified song across Tier-1 languages (`en`, `zh`, `ja`).
Audio and `.lrc` files stay local (`G:\FloatLyric\lyrics\`, `G:\FloatLyric\eval-extra\`, and `%LOCALAPPDATA%\FloatLyric\extractor\`); only the track manifest is recorded here.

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

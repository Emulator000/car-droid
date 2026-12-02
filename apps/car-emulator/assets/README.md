# Assets

| Folder | What | Source | License |
| --- | --- | --- | --- |
| `fonts/` | Google Sans v14.000 static cuts (Regular, Medium, Text Regular), subset to Latin with fontTools pyftsubset | https://github.com/googlefonts/googlesans (release v14.000) | SIL Open Font License 1.1 (`fonts/OFL.txt`); see `fonts/TRADEMARKS.txt` — no affiliation with Google is implied |
| `icons/` | Material Symbols, Rounded, weight 400 | npm `@material-symbols/svg-400@0.49.0` | Apache-2.0 (`icons/LICENSE`) |

The Regular and Medium cuts are also embedded (via `include_bytes!`) by `crates/cardroid-screens` for the key's screens and branding, and `cardroid-key brand` writes the Regular cut into key images with `OFL.txt` beside it; the same license applies.

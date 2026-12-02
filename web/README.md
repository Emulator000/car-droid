# Car Droid web kit

The brand for the web: `tokens.css` (custom properties, generated from `assets/brand`),
`car-droid.js` (framework-free custom elements built on them), `fonts.css` and the gallery
`index.html`, the seed of a product site.

```html
<link rel="stylesheet" href="fonts.css">
<link rel="stylesheet" href="tokens.css">
<script type="module" src="car-droid.js"></script>

<cd-field shapes>…</cd-field>
<cd-wordmark size="28"></cd-wordmark>
<cd-button variant="primary|tonal|ghost" href="…">Label</cd-button>
<cd-panel tone="ink|paper|soft" shapes>…</cd-panel>
<cd-pill tone="ink|accent|soft|error">Label</cd-pill>
<cd-passenger-badge></cd-passenger-badge>
<cd-feature heading="…">Text</cd-feature>
<cd-car-frame rail ratio="16 / 9">…</cd-car-frame>
<cd-mark size="40" mono></cd-mark>
```

- **Palettes:** `data-palette="<id>"` on `<html>` switches to any palette of
  `assets/brand/palettes.json`; without it the active one applies.
- **Schemes:** light by default, dark when the system prefers it (unless `data-theme="light"`) or
  with `data-theme="dark"`.
- **Regenerate** after editing `assets/brand/tokens.json` or `palettes.json`:
  `cargo run -p cardroid-brand --example css > web/tokens.css` (a test fails when it drifts).
- **Fonts:** `fonts.css` loads Unbounded and Instrument Sans from Google Fonts; self-host them for
  production (`assets/brand/fonts/`, SIL OFL 1.1).
- **Try it:** serve the folder (`python3 -m http.server -d web`) and open `index.html`.

"Android Auto" may appear only as a compatibility statement ("Works with Android Auto"), never
in a name, a mark or a headline of Car Droid's.

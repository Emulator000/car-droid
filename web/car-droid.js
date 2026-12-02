// SPDX-License-Identifier: GPL-3.0-or-later
// Car Droid's web components: framework-free custom elements on web/tokens.css (generated from
// assets/brand). Every colour, size and font comes from the --cd-* custom properties, so a
// palette switch (data-palette on <html>) or a scheme switch (data-theme) restyles them all.
// See web/README.md.

// The monogram on its 100-unit grid (cardroid_brand::MONOGRAM_C / MONOGRAM_D).
const MONOGRAM_C = "M48 18H38A32 32 0 0 0 38 82H48V70H38A20 20 0 0 1 38 30H48Z";
const MONOGRAM_D = "M54 18H62A32 32 0 0 1 62 82H54Z";

const base = new CSSStyleSheet();
base.replaceSync(`
  :host { box-sizing: border-box; font-family: var(--cd-font-text); }
  *, *::before, *::after { box-sizing: inherit; }
  .display { font-family: var(--cd-font-display); }
`);

/** Defines a custom element whose shadow root holds `css` and the HTML `render` returns. */
function define(name, css, render, observed = []) {
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(css);
  customElements.define(name, class extends HTMLElement {
    static observedAttributes = observed;
    connectedCallback() { this.#draw(); }
    attributeChangedCallback() { if (this.shadowRoot) this.#draw(); }
    #draw() {
      const root = this.shadowRoot ?? this.attachShadow({ mode: "open" });
      root.adoptedStyleSheets = [base, sheet];
      root.innerHTML = render(this);
    }
  });
}

function monogramSvg(mono) {
  const c = mono ? "currentColor" : "var(--cd-palette-accent1)";
  const d = mono ? "currentColor" : "var(--cd-palette-accent2)";
  return `<svg viewBox="6 18 88 64" aria-hidden="true">
    <path style="fill:${c}" d="${MONOGRAM_C}"/><path style="fill:${d}" d="${MONOGRAM_D}"/></svg>`;
}

/** <cd-mark size="48" mono>: the CD monogram (accent 1 and 2, or currentColor when mono). */
define("cd-mark", `
  :host { display: inline-block; line-height: 0; }
  svg { width: var(--size); height: calc(var(--size) * 64 / 88); display: block; }
`, (el) => {
  el.style.setProperty("--size", `${parseFloat(el.getAttribute("size") ?? "40")}px`);
  el.setAttribute("role", "img");
  el.setAttribute("aria-label", "Car Droid");
  return monogramSvg(el.hasAttribute("mono"));
}, ["size", "mono"]);

/** <cd-wordmark size="40">: the mark and the name. */
define("cd-wordmark", `
  :host { display: inline-flex; align-items: center; gap: 0.35em; color: inherit; }
  svg { height: 0.9em; width: calc(0.9em * 88 / 64); }
  span { font-family: var(--cd-font-display); font-weight: var(--cd-weight-bold); letter-spacing: -0.01em; }
`, (el) => {
  el.style.fontSize = `${parseFloat(el.getAttribute("size") ?? "28")}px`;
  return `${monogramSvg(false)}<span>Car Droid</span>`;
}, ["size"]);

/** <cd-button variant="primary|tonal|ghost" href="…">Label</cd-button>: a pill button or link. */
define("cd-button", `
  :host { display: inline-block; }
  a, button {
    display: inline-flex; align-items: center; gap: var(--cd-space-2); min-height: 48px;
    padding: 0 var(--cd-space-6); border-radius: var(--cd-radius-full); border: 0; cursor: pointer;
    font: var(--cd-weight-semibold) var(--cd-type-label-size) / var(--cd-type-label-line-height) var(--cd-font-text);
    letter-spacing: var(--cd-type-label-letter-spacing); text-decoration: none;
    transition: transform var(--cd-duration-short) var(--cd-easing-standard), filter var(--cd-duration-short);
  }
  a:hover, button:hover { filter: brightness(1.06); }
  a:active, button:active { transform: scale(0.98); }
  a:focus-visible, button:focus-visible { outline: 2px solid var(--cd-palette-accent1); outline-offset: 3px; }
  .primary { background: var(--cd-palette-accent1); color: #fff; }
  .tonal { background: var(--cd-palette-accent2); color: var(--cd-palette-ink); }
  .ghost { background: transparent; color: inherit; box-shadow: inset 0 0 0 1.5px currentColor; }
  @media (prefers-reduced-motion: reduce) { a, button { transition: none; } }
`, (el) => {
  const variant = el.getAttribute("variant") ?? "primary";
  const href = el.getAttribute("href");
  return href
    ? `<a class="${variant}" href="${href}" part="control"><slot></slot></a>`
    : `<button class="${variant}" type="button" part="control"><slot></slot></button>`;
}, ["variant", "href"]);

/** <cd-pill tone="ink|accent|soft|error">Label</cd-pill>: a short label. */
define("cd-pill", `
  :host { display: inline-flex; align-items: center; gap: 6px; padding: 4px 12px; border-radius: var(--cd-radius-full);
    font: var(--cd-weight-semibold) 13px / 18px var(--cd-font-text); letter-spacing: 0.02em; }
  :host([tone="ink"]), :host(:not([tone])) { background: var(--cd-palette-ink); color: var(--cd-palette-accent2); }
  :host([tone="accent"]) { background: var(--cd-palette-accent1); color: #fff; }
  :host([tone="soft"]) { background: var(--cd-palette-accent2); color: var(--cd-palette-ink); }
  :host([tone="error"]) { background: var(--cd-error-container); color: var(--cd-on-error-container); }
`, () => `<slot></slot>`, ["tone"]);

/** <cd-passenger-badge>: the badge every place that plays video carries. */
define("cd-passenger-badge", `
  :host { display: inline-flex; align-items: center; gap: 8px; padding: 4px 12px 4px 8px; border-radius: var(--cd-radius-full);
    background: var(--cd-palette-ink); color: var(--cd-palette-accent2); font: var(--cd-weight-semibold) 13px / 18px var(--cd-font-text); }
  i { width: 10px; height: 10px; border-radius: 50%; background: var(--cd-palette-accent1); }
`, () => `<i aria-hidden="true"></i>For passengers only — drive safe!`);

const shapesCss = `
  .shapes { position: absolute; inset: 0; pointer-events: none; overflow: hidden; }
  .disc { position: absolute; border-radius: 50%; background: var(--cd-palette-accent2);
    width: calc(var(--w) * 0.30); aspect-ratio: 1; right: calc(var(--w) * -0.07); top: calc(var(--w) * -0.07); }
  .drop { position: absolute; background: var(--cd-palette-accent1); border-radius: 0 0 999px 999px;
    width: calc(var(--w) * 0.13); height: calc(var(--w) * 0.27); right: calc(var(--w) * 0.15); top: calc(var(--w) * -0.12); }
`;

/** <cd-field shapes>: a section on the brand's field, with the corner shapes when `shapes` is set. */
define("cd-field", `
  :host { display: block; position: relative; overflow: hidden; container-type: inline-size;
    background: var(--cd-palette-field); color: var(--cd-palette-paper); --w: 100cqw; }
  ${shapesCss}
  .content { position: relative; }
`, (el) => `${el.hasAttribute("shapes") ? `<div class="shapes" aria-hidden="true"><div class="drop"></div><div class="disc"></div></div>` : ""}
  <div class="content" part="content"><slot></slot></div>`, ["shapes"]);

/** <cd-panel tone="ink|paper|soft|surface" shapes>: a flat panel; `shapes` adds a disc in its corner. */
define("cd-panel", `
  :host { display: block; position: relative; overflow: hidden; border-radius: var(--cd-radius-xl); padding: var(--cd-space-6);
    background: var(--cd-surface-container); color: var(--cd-on-surface); }
  :host([tone="ink"]) { background: var(--cd-palette-ink); color: var(--cd-palette-paper); }
  :host([tone="paper"]) { background: var(--cd-palette-paper); color: var(--cd-palette-ink); }
  :host([tone="soft"]) { background: var(--cd-palette-accent2); color: var(--cd-palette-ink); }
  .disc { position: absolute; right: -40px; bottom: -70px; width: 180px; aspect-ratio: 1; border-radius: 50%; background: var(--cd-palette-accent1); }
  :host([tone="soft"]) .disc { background: var(--cd-palette-accent1); }
  :host([tone="paper"]) .disc { right: -30px; top: -30px; bottom: auto; width: 120px; }
  .content { position: relative; }
`, (el) => `${el.hasAttribute("shapes") ? `<div class="disc" aria-hidden="true"></div>` : ""}<div class="content"><slot></slot></div>`, ["tone", "shapes"]);

/** <cd-feature heading="…">Text</cd-feature>: a feature with a small shape marker. */
define("cd-feature", `
  :host { display: block; }
  .marker { width: 36px; height: 36px; position: relative; margin-bottom: var(--cd-space-4); }
  .marker::before { content: ""; position: absolute; left: 0; top: 0; width: 18px; height: 36px; border-radius: 18px 0 0 18px; background: var(--cd-palette-accent1); }
  .marker::after { content: ""; position: absolute; right: 0; top: 0; width: 15px; height: 36px; border-radius: 0 18px 18px 0; background: var(--cd-palette-accent2); }
  h3 { margin: 0 0 var(--cd-space-2); font: var(--cd-weight-bold) 20px / 26px var(--cd-font-display); letter-spacing: -0.01em; text-wrap: balance; }
  p { margin: 0; color: var(--cd-on-surface-variant); font: var(--cd-type-body-weight) var(--cd-type-body-size) / var(--cd-type-body-line-height) var(--cd-font-text); }
`, (el) => `<div class="marker" aria-hidden="true"></div><h3>${el.getAttribute("heading") ?? ""}</h3><p><slot></slot></p>`, ["heading"]);

/**
 * <cd-car-frame ratio="16/9" rail>: a car screen for screenshots or live mock-ups; `rail` draws
 * Car Droid's sidebar on the driver's side and puts the content beside it.
 */
define("cd-car-frame", `
  :host { display: block; }
  .bezel { padding: 10px; border-radius: 22px; background: #0b0c0e; box-shadow: var(--cd-shadow-raised); }
  .screen { position: relative; overflow: hidden; border-radius: 12px; aspect-ratio: var(--ratio); display: flex;
    background: var(--cd-palette-ink); color: var(--cd-palette-paper); container-type: inline-size; }
  .rail { width: 7.5cqw; background: color-mix(in srgb, var(--cd-palette-field) 55%, var(--cd-palette-ink)); display: flex; flex-direction: column;
    align-items: center; gap: 2cqw; padding-top: 2cqw; flex: none; }
  .clock { font: var(--cd-weight-bold) 1.8cqw / 1 var(--cd-font-display); }
  .dot { width: 3.6cqw; height: 3.6cqw; border-radius: 50%; background: color-mix(in srgb, var(--cd-palette-paper) 14%, transparent); }
  .dot.on { background: var(--cd-palette-accent2); }
  .dot.aa { background: var(--cd-palette-accent1); margin-top: auto; margin-bottom: 2cqw; }
  .content { flex: 1; min-width: 0; position: relative; }
`, (el) => {
  el.style.setProperty("--ratio", el.getAttribute("ratio") ?? "16 / 9");
  const rail = el.hasAttribute("rail")
    ? `<div class="rail" aria-hidden="true"><span class="clock">21:41</span><span class="dot on"></span><span class="dot"></span><span class="dot"></span><span class="dot aa"></span></div>`
    : "";
  return `<div class="bezel"><div class="screen">${rail}<div class="content"><slot></slot></div></div></div>`;
}, ["ratio", "rail"]);

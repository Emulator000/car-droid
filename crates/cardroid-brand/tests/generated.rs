// SPDX-License-Identifier: GPL-3.0-or-later
//! The generated files in the repository match the tokens and the active palette: regenerate
//! them with the examples after editing `assets/brand/tokens.json` or `palettes.json`.

use cardroid_brand::{
    IconLayer, active_palette, android_colours, android_icon, css, kotlin, mark_svg,
};

#[test]
fn committed_css_matches_the_tokens() {
    assert!(
        include_str!("../../../web/tokens.css") == css(),
        "web/tokens.css drifted: cargo run -p cardroid-brand --example css > web/tokens.css"
    );
}

#[test]
fn committed_kotlin_matches_the_tokens() {
    let committed = include_str!(
        "../../../apps/companion/core/src/main/kotlin/app/cardroid/core/brand/BrandTokens.kt"
    );
    assert!(
        committed == kotlin(),
        "BrandTokens.kt drifted: cargo run -p cardroid-brand --example kotlin > …/core/brand/BrandTokens.kt"
    );
}

#[test]
fn committed_mark_and_icon_match_the_palette() {
    assert!(
        include_str!("../../../assets/brand/mark.svg") == mark_svg(active_palette(), false),
        "assets/brand/mark.svg drifted: cargo run -p cardroid-brand --example mark > assets/brand/mark.svg"
    );
    assert!(
        include_str!("../../../assets/brand/icon.svg") == mark_svg(active_palette(), true),
        "assets/brand/icon.svg drifted: cargo run -p cardroid-brand --example icon > assets/brand/icon.svg"
    );
}

#[test]
fn committed_android_icon_matches_the_palette() {
    let res = "../../../apps/companion/app/src/main/res/drawable";
    for (layer, committed) in [
        (
            IconLayer::Background,
            include_str!(
                "../../../apps/companion/app/src/main/res/drawable/ic_launcher_background.xml"
            ),
        ),
        (
            IconLayer::Foreground,
            include_str!(
                "../../../apps/companion/app/src/main/res/drawable/ic_launcher_foreground.xml"
            ),
        ),
        (
            IconLayer::Monochrome,
            include_str!(
                "../../../apps/companion/app/src/main/res/drawable/ic_launcher_monochrome.xml"
            ),
        ),
    ] {
        assert!(
            committed == android_icon(active_palette(), layer),
            "{res}: the {layer:?} icon drifted: cargo run -p cardroid-brand --example android-icon"
        );
    }
}

#[test]
fn committed_android_colours_match_the_tokens() {
    let committed =
        include_str!("../../../apps/companion/app/src/main/res/values/brand_colours.xml");
    assert!(
        committed == android_colours(active_palette()),
        "res/values/brand_colours.xml drifted: cargo run -p cardroid-brand --example android-icon"
    );
    // The car shell's starting window takes the dark scheme's background, as the launcher does.
    assert!(committed.contains("<color name=\"brand_dark_background\">"));
}

#[test]
fn the_web_kit_draws_the_same_monogram() {
    let js = include_str!("../../../web/car-droid.js");
    for path in [cardroid_brand::MONOGRAM_C, cardroid_brand::MONOGRAM_D] {
        assert!(
            js.contains(path),
            "web/car-droid.js lacks the monogram path {path}"
        );
    }
    let page = include_str!("../../../web/index.html");
    for p in cardroid_brand::palettes() {
        assert!(
            page.contains(&format!("\"{}\"", p.id)),
            "index.html lacks palette {}",
            p.id
        );
    }
}

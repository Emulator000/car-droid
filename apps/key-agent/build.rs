//! Renders and encodes the default key screens (day and night, every size) into `OUT_DIR` and writes
//! `embedded_screens.rs`, the table `src/defaults.rs` includes. Stills only, to keep the
//! build short. `CARDROID_BRAND_TITLE` sets the title under the mark (`contrib/key/build.sh` takes
//! it from the key profile's brand.toml); empty, the screens carry no mark.

use std::fmt::Write as _;
use std::path::PathBuf;

use cardroid_keyagent::screens::{file_name, write_container};
use cardroid_screens::brand::DEFAULT_TITLE;
use cardroid_screens::{KINDS, SIZES, default_screen_titled};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARDROID_BRAND_TITLE");
    let title = std::env::var("CARDROID_BRAND_TITLE").unwrap_or_else(|_| DEFAULT_TITLE.to_owned());
    let title = Some(title.trim()).filter(|t| !t.is_empty());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let mut table =
        String::from("pub(crate) const EMBEDDED: &[(ScreenKind, u32, u32, bool, &[u8])] = &[\n");
    for kind in KINDS {
        for (w, h) in SIZES {
            for night in [false, true] {
                let screen = default_screen_titled(kind, w, h, night, title).unwrap_or_else(|e| {
                    panic!("cannot encode the default {} screen: {e}", kind.name())
                });
                let mut bytes = Vec::new();
                write_container(&screen, &mut bytes);
                let name = file_name(kind, w, h, night);
                let path = out.join(&name);
                std::fs::write(&path, bytes).expect("write a default screen");
                let variant = match kind.name() {
                    "waiting" => "Waiting",
                    "paused" => "Paused",
                    "error" => "Error",
                    "home" => "Home",
                    "home-aa-only" => "HomeAaOnly",
                    "starting" => "Starting",
                    other => panic!("no ScreenKind variant for the screen kind {other:?}"),
                };
                writeln!(
                    table,
                    "    (ScreenKind::{variant}, {w}, {h}, {night}, include_bytes!({:?})),",
                    path.to_str().expect("OUT_DIR is UTF-8")
                )
                .expect("write to a string");
            }
        }
    }
    table.push_str("];\n");
    std::fs::write(out.join("embedded_screens.rs"), table).expect("write the screen table");
}

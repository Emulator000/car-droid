// SPDX-License-Identifier: GPL-3.0-or-later
//! The companion app tests its side-channel code against bytes this crate encodes; the
//! committed copy must match the encoder.

#[allow(dead_code)]
#[path = "../examples/side_vectors.rs"]
mod generator;

const COMMITTED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../apps/companion/core/src/test/resources/side-vectors.txt"
);

#[test]
fn committed_vectors_match_the_encoder() {
    let committed = std::fs::read_to_string(COMMITTED).unwrap_or_else(|e| {
        panic!("{COMMITTED}: {e}; regenerate it with the side_vectors example")
    });
    assert_eq!(
        committed,
        generator::vectors(),
        "side-vectors.txt is stale: regenerate it with the side_vectors example"
    );
}

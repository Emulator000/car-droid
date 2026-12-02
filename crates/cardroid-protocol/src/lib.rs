//! Sans-IO Android Auto protocol core.
//!
//! Layers, each usable on its own: frames, a TLS link, typed protobuf messages.
//! Nothing here touches USB, sockets or an async runtime.

/// Protobuf types generated from `proto/` (schema from aasdk, GPL-3.0-or-later).
#[allow(clippy::all, clippy::pedantic, missing_docs, rustdoc::all)]
pub mod aap {
    include!(concat!(env!("OUT_DIR"), "/_.rs"));

    /// Types from `common.proto` (package `common`).
    pub mod common {
        include!(concat!(env!("OUT_DIR"), "/common.rs"));
    }
}

pub mod frame;
pub mod ids;
pub mod link;
pub mod message;
pub mod tls;
mod tls_openssl;

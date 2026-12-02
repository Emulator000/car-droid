//! Host-side tool for wireless Android Auto keys: flash layout discovery and backup
//! manifests (hardware-free parts).

pub mod error;
pub mod fel;
pub mod image;
pub mod layout;
pub mod lypack;
pub mod manifest;
pub mod memfs;
pub mod ops;
pub mod ota;
pub mod recipe;
pub mod vendor;
pub mod xfel;

pub use error::ImageError;
pub use fel::{FelBackend, FelError, FelInfo, FileBackend};
pub use image::{
    BuiltImage, SquashInfo, build_image, build_image_in_memory, pack_partition, put_partition,
    replace_partition, squash_info, unpack_partition,
};
pub use layout::{FlashLayout, LayoutError, Partition, known_magic, parse_partition_string};
pub use manifest::{BackupManifest, ManifestError, sha256_file, today_utc, utc_date};
pub use ops::{
    DriftPolicy, FlashPlan, OpsError, PartitionChange, RestoreReport, Span, WRITE_ALIGN, dump,
    flash, plan_flash, restore, verify_backup, write_spans,
};
pub use ota::{OtaEntry, unpack_ota};
pub use recipe::{Op, Recipe, apply};
pub use xfel::XfelBackend;

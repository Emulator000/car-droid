//! `cardroid-key`: back up, inspect and reflash the SPI NOR flash of Allwinner-based wireless
//! Android Auto keys over FEL. Every write goes through the verified-backup checks in
//! `cardroid_key::ops`; there is no raw write command.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use cardroid_key::{
    DriftPolicy, FelBackend, FlashLayout, FlashPlan, OpsError, PartitionChange, Recipe,
    XfelBackend, apply, dump, flash, known_magic, pack_partition, replace_partition, restore,
    unpack_ota, unpack_partition, verify_backup,
};
use cardroid_keyagent::pairing::{Pairing, pairing_uri};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "cardroid-key", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Identify the chip in FEL mode and its flash
    Probe,
    /// Read the flash three times and store a verified backup
    Dump {
        /// Name of the backup, stored as `<date>-<label>`
        #[arg(long)]
        label: String,
        /// Directory that holds the backups
        #[arg(long, default_value = "backup")]
        backup_root: PathBuf,
    },
    /// Check a backup directory against its manifest and hash
    Verify { dir: PathBuf },
    /// Print the partition layout found in a flash image
    Layout { image: PathBuf },
    /// Write the partitions of a new image that differ from what is on the key
    Flash {
        /// Verified backup of the connected key
        #[arg(long)]
        backup: PathBuf,
        /// Full flash image to write
        #[arg(long)]
        image: PathBuf,
        /// Read the key and show what would be written, then stop
        #[arg(long)]
        dry_run: bool,
        /// Write without asking for confirmation
        #[arg(long)]
        yes: bool,
        /// Write the new image's content into partitions that changed on the key since the
        /// backup while the new image keeps the backup's content there
        #[arg(long, conflicts_with = "keep_drifted")]
        revert_drifted: bool,
        /// Leave such partitions as they are on the key
        #[arg(long)]
        keep_drifted: bool,
    },
    /// Extract a SquashFS partition of a flash image into a work directory
    Unpack {
        image: PathBuf,
        /// Partition to extract (as listed by `layout`)
        #[arg(long)]
        partition: String,
        /// Directory that receives `<partition>/` and its bookkeeping files
        #[arg(long)]
        workdir: PathBuf,
    },
    /// Apply a patch recipe to an unpacked partition
    Patch {
        #[arg(long)]
        workdir: PathBuf,
        /// Partition to patch; the recipe must name the same one
        #[arg(long)]
        partition: String,
        /// Recipe file (TOML)
        #[arg(long)]
        recipe: PathBuf,
    },
    /// Turn your own pictures into the screens the key shows on the car
    Screens {
        /// Directory with `waiting.png`, `paused.png`, `error.png`, their `-night` variants,
        /// or sequences `<kind>[-night]-000.png`, `-001.png`, ...
        #[arg(long)]
        images: PathBuf,
        /// Directory that receives the `.cardroidscr` files (pass it to `cardroid-key-agent --screens`)
        #[arg(long)]
        out: PathBuf,
        /// Frames per second of sequences (a single picture is a still)
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u8).range(1..))]
        fps: u8,
    },
    /// Build a full new image in one step: a vendor update package's parts written over the
    /// base image (when given), then the recipe applied to its partition (never touches a
    /// device)
    Image {
        /// Image to start from: a verified backup's flash.bin, or an image built earlier
        #[arg(long)]
        base: PathBuf,
        /// The recipe; its `put` sources sit next to it (a directory staged by
        /// contrib/key/build.sh)
        #[arg(long)]
        recipe: PathBuf,
        /// The vendor's update package (update.img): its parts are written first, so the image
        /// is the vendor's version plus the recipe's changes
        #[arg(long, requires = "vendor_profile")]
        vendor_update: Option<PathBuf>,
        /// The key profile's vendor.toml, which says where each part of the package goes
        #[arg(long)]
        vendor_profile: Option<PathBuf>,
        /// The new image (never the base, never inside a backup directory)
        #[arg(long)]
        out: PathBuf,
    },
    /// Put a raw file (a vendor kernel or filesystem, for example from an update package) into
    /// one partition and write a new full image (never touches a device)
    Replace {
        /// Image to start from
        image: PathBuf,
        /// Partition to fill; a recognisable partition takes only a file of the same kind
        #[arg(long)]
        partition: String,
        /// The raw contents, at most the partition's size (the rest is filled with 0xFF)
        #[arg(long)]
        file: PathBuf,
        /// The new image (never the input, never inside a backup directory)
        #[arg(long)]
        out: PathBuf,
    },
    /// Render a key profile's branding (brand.toml): its pictures, the font and the font's
    /// licence, at their paths in the partition
    Brand {
        /// The profile's brand.toml (for example profiles/keys/smartbox/brand.toml)
        #[arg(long)]
        profile: PathBuf,
        /// Directory that receives the files at their paths inside the partition
        #[arg(long)]
        out: PathBuf,
    },
    /// Rebuild a partition and write a new full image (never touches a device)
    Pack {
        /// Image the partition was unpacked from
        image: PathBuf,
        #[arg(long)]
        partition: String,
        #[arg(long)]
        workdir: PathBuf,
        /// Where to write the new image
        #[arg(long)]
        out: PathBuf,
    },
    /// Extract the files of a vendor OTA package (update.img)
    UnpackOta {
        update_img: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Write a verified backup back to the key
    Restore {
        /// Verified backup of the connected key
        #[arg(long)]
        backup: PathBuf,
    },
    /// Show the QR code the companion app scans to pair with a key
    PairingQr {
        /// The key's pairing token (local/key/<profile>/pairing.token, or the desk agent's)
        #[arg(long)]
        token: PathBuf,
        /// Address of a desk agent; leave it out for a key (the phone's Wi-Fi gateway)
        #[arg(long)]
        host: Option<String>,
        /// Side-channel port
        #[arg(long, default_value_t = 5289)]
        port: u16,
    },
}

#[cfg(not(any(windows, target_os = "macos")))]
const FEL_HINT: &str = "No FEL device found. To enter FEL mode, short the KEY pads on the \
board while plugging the key in, and make sure the udev rule is installed \
(contrib/udev/71-allwinner-fel.rules).";
#[cfg(windows)]
const FEL_HINT: &str = "No FEL device found. To enter FEL mode, short the KEY pads on the \
board while plugging the key in. Windows talks to it only through the WinUSB driver: install it \
once with Zadig (https://zadig.akeo.ie: Options > List All Devices, the device with USB ID \
1F3A EFE8, WinUSB, Install Driver; see docs/development.md).";
#[cfg(target_os = "macos")]
const FEL_HINT: &str = "No FEL device found. To enter FEL mode, short the KEY pads on the \
board while plugging the key in.";

/// First 8 hex digits followed by an ellipsis: unique ids are never printed in full.
fn short_id(id: &str) -> String {
    format!("{}…", id.chars().take(8).collect::<String>())
}

/// Like the error's Display, but with unique ids truncated.
fn describe(e: &OpsError) -> String {
    match e {
        OpsError::UniqueIdMismatch { expected, found } => format!(
            "backup belongs to chip {}, but the connected chip is {}",
            short_id(expected),
            short_id(found)
        ),
        OpsError::Step { step, source } => format!("{step} failed: {}", describe(source)),
        OpsError::PartlyWritten { backup, source } => format!(
            "{}; the key is partly written: run `cardroid-key restore --backup {}` to write the \
             backup back",
            describe(source),
            backup.display()
        ),
        other => other.to_string(),
    }
}

fn drift_policy(revert_drifted: bool, keep_drifted: bool) -> DriftPolicy {
    if revert_drifted {
        DriftPolicy::Revert
    } else if keep_drifted {
        DriftPolicy::Keep
    } else {
        DriftPolicy::Refuse
    }
}

fn print_changes(changes: &[PartitionChange]) {
    for c in changes {
        println!(
            "  {:<12} offset {:#010x}  size {:#x}",
            c.name, c.offset, c.size
        );
    }
}

/// Everything `flash` is about to do, before it writes anything.
fn print_plan(plan: &FlashPlan) {
    println!("partitions to write (they differ from what is on the key):");
    print_changes(&plan.partitions);
    if !plan.drifted.is_empty() {
        let fate = match plan.drift {
            DriftPolicy::Revert => "rewritten with the new image's content",
            _ => "left as they are on the key",
        };
        println!("changed on the key since the backup ({fate}):");
        print_changes(&plan.drifted);
    }
    println!(
        "writes, widened to whole 64 KiB blocks (bytes outside the partitions above keep what \
         is on the key):"
    );
    for s in &plan.spans {
        println!(
            "  offset {:#010x}  size {:#x}  ({})",
            s.offset,
            s.size,
            s.partitions.join(", ")
        );
    }
}

/// `y` or `yes`, in any case, confirms; anything else (including no answer) does not.
fn answer_is_yes(line: &str) -> bool {
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn ask_to_write() -> bool {
    use std::io::Write;
    print!("write this to the key? [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).is_ok() && answer_is_yes(&line)
}

fn run_flash(
    backup: &Path,
    image: &Path,
    dry_run: bool,
    yes: bool,
    drift: DriftPolicy,
) -> Result<()> {
    let mut be = backend()?;
    println!("reading the whole key to compare it with the new image...");
    let mut approved = false;
    let plan = {
        let mut confirm = |plan: &FlashPlan| {
            print_plan(plan);
            approved = !dry_run && (yes || ask_to_write());
            approved
        };
        ops(flash(&mut be, backup, image, drift, &mut confirm))?
    };
    if plan.spans.is_empty() {
        println!("the key already holds the new image: nothing to write");
        if !plan.drifted.is_empty() {
            println!("changed on the key since the backup, left as they are:");
            print_changes(&plan.drifted);
        }
    } else if approved {
        println!("wrote and read back {} block range(s)", plan.spans.len());
    } else if dry_run {
        println!("dry run: nothing written");
    } else {
        println!("nothing written");
    }
    Ok(())
}

fn ops<T>(r: Result<T, OpsError>) -> Result<T> {
    r.map_err(|e| anyhow::anyhow!(describe(&e)))
}

/// Today's date in the local time zone, as `date +%F` gives it; where there is no `date`
/// (Windows), the UTC date.
#[cfg(not(unix))]
fn today() -> Result<String> {
    Ok(cardroid_key::today_utc())
}

#[cfg(unix)]
fn today() -> Result<String> {
    let out = std::process::Command::new("date")
        .arg("+%F")
        .output()
        .context("running `date`")?;
    let date = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || date.len() != 10 {
        bail!("cannot determine today's date");
    }
    Ok(date)
}

fn backend() -> Result<XfelBackend> {
    let bin = XfelBackend::locate().context(
        "xfel not found: set CARDROID_XFEL, put it on PATH or build it into local/tools/xfel/ \
         (see docs/development.md)",
    )?;
    Ok(XfelBackend::new(bin))
}

fn probe() -> Result<ExitCode> {
    let mut be = backend()?;
    match be.info() {
        Ok(info) => {
            println!("chip:      {} (id {:#010x})", info.chip_name, info.chip_id);
            println!("unique id: {}", short_id(&info.unique_id));
            println!("flash:     {} bytes", info.flash_size);
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => {
            eprintln!("{FEL_HINT}\n({e})");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn print_layout(image: &Path) -> Result<()> {
    let data = std::fs::read(image).with_context(|| format!("reading {}", image.display()))?;
    let layout = FlashLayout::discover(&data)?;
    println!("flash size: {} bytes", layout.flash_size);
    for p in &layout.partitions {
        let magic = layout
            .slice(&data, &p.name)
            .and_then(known_magic)
            .unwrap_or("-");
        println!(
            "{:<12} offset {:#010x}  size {:>10}  {}",
            p.name, p.offset, p.size, magic
        );
    }
    Ok(())
}

/// Refuse an output path that would overwrite the input image or land inside a backup
/// directory (one with a `manifest.toml`): backups stay as they were verified.
fn check_pack_output(input: &Path, out: &Path) -> Result<()> {
    if std::fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_symlink()) {
        bail!("--out is a symlink: give the real path of the new image");
    }
    let canon_out = match out.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            let name = out.file_name().context("--out has no file name")?;
            let parent = match out.parent() {
                Some(p) if !p.as_os_str().is_empty() => p,
                _ => Path::new("."),
            };
            parent
                .canonicalize()
                .with_context(|| format!("resolving the directory of {}", out.display()))?
                .join(name)
        }
    };
    if input.canonicalize().is_ok_and(|i| i == canon_out) {
        bail!("--out is the input image: write the new image to a different file");
    }
    // A hard link (or bind mount) is the same file under another name: compare inodes with
    // the input and, when the input lives in a backup directory, with every file there.
    if let Ok(out_meta) = std::fs::metadata(&canon_out) {
        let same = |m: &std::fs::Metadata| same_file(m, &out_meta);
        if std::fs::metadata(input).is_ok_and(|m| same(&m)) {
            bail!("--out is the input image: write the new image to a different file");
        }
        if let Some(dir) = input
            .canonicalize()
            .ok()
            .and_then(|i| i.parent().map(Path::to_path_buf))
            && dir.join("manifest.toml").exists()
            && let Ok(files) = std::fs::read_dir(&dir)
            && files
                .flatten()
                .any(|f| f.metadata().is_ok_and(|m| same(&m)))
        {
            bail!("--out is a file of the backup {}", dir.display());
        }
    }
    for dir in canon_out.ancestors().skip(1) {
        if dir.join("manifest.toml").exists() {
            bail!(
                "--out is inside the backup directory {}: backups are never modified",
                dir.display()
            );
        }
    }
    Ok(())
}

/// Whether two files are one (a hard link): the same device and inode on Unix. Windows'
/// equivalent (volume serial and file index) is not in stable Rust, so there only files of the
/// same size and modification time count as one: a false match refuses an output, never
/// overwrites one.
#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.len() == b.len()
        && a.modified()
            .ok()
            .is_some_and(|t| b.modified().ok() == Some(t))
}

fn read_image(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("reading {}", path.display()))
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Cmd::Probe => return probe(),
        Cmd::Dump { label, backup_root } => {
            let mut be = backend()?;
            let (dir, m) = ops(dump(&mut be, &backup_root, &label, &today()?))?;
            println!("backup:    {}", dir.display());
            println!("chip:      {}", m.chip_name);
            println!("unique id: {}", short_id(&m.unique_id));
            println!("sha256:    {}", m.sha256);
            println!("confirmed by {} identical reads", m.reads);
        }
        Cmd::Verify { dir } => {
            let m = ops(verify_backup(&dir))?;
            println!("backup ok: {} ({} bytes)", m.label, m.flash_size);
            println!("chip:      {}", m.chip_name);
            println!("unique id: {}", short_id(&m.unique_id));
            println!("sha256:    {}", m.sha256);
        }
        Cmd::Layout { image } => print_layout(&image)?,
        Cmd::Flash {
            backup,
            image,
            dry_run,
            yes,
            revert_drifted,
            keep_drifted,
        } => run_flash(
            &backup,
            &image,
            dry_run,
            yes,
            drift_policy(revert_drifted, keep_drifted),
        )?,
        Cmd::Unpack {
            image,
            partition,
            workdir,
        } => {
            let data = read_image(&image)?;
            let layout = FlashLayout::discover(&data)?;
            let info = unpack_partition(&data, &layout, &partition, &workdir)?;
            println!(
                "unpacked {partition} into {} ({}, block size {})",
                workdir.join(&partition).display(),
                info.compression,
                info.block_size
            );
        }
        Cmd::Patch {
            workdir,
            partition,
            recipe,
        } => {
            let r = Recipe::load(&recipe)?;
            if r.partition != partition {
                bail!(
                    "the recipe is for partition `{}`, not `{partition}`",
                    r.partition
                );
            }
            let dir = recipe.parent().unwrap_or(Path::new("."));
            for line in apply(&r, &workdir.join(&partition), dir)? {
                println!("{line}");
            }
        }
        Cmd::Pack {
            image,
            partition,
            workdir,
            out,
        } => {
            check_pack_output(&image, &out)?;
            let mut data = read_image(&image)?;
            let layout = FlashLayout::discover(&data)?;
            let max = layout
                .get(&partition)
                .with_context(|| format!("partition `{partition}` not found"))?
                .size;
            let info = cardroid_key::squash_info(
                layout
                    .slice(&data, &partition)
                    .context("partition lies outside the image")?,
            )?;
            let fs = pack_partition(&workdir, &partition, &info, max)?;
            replace_partition(&mut data, &layout, &partition, &fs)?;
            std::fs::write(&out, &data).with_context(|| format!("writing {}", out.display()))?;
            println!(
                "wrote {} ({partition}: {} of {max} bytes used)",
                out.display(),
                fs.len()
            );
        }
        Cmd::Screens { images, out, fps } => {
            let written = cardroid_screens::convert_dir(&images, &out, fps)?;
            for path in &written {
                println!("wrote {}", path.display());
            }
            if written.is_empty() {
                println!(
                    "no pictures found in {}: the agent keeps its built-in screens",
                    images.display()
                );
            }
        }
        Cmd::Image {
            base,
            recipe,
            vendor_update,
            vendor_profile,
            out,
        } => build_new_image(
            &base,
            &recipe,
            vendor_update.as_deref(),
            vendor_profile.as_deref(),
            &out,
        )?,
        Cmd::Replace {
            image,
            partition,
            file,
            out,
        } => {
            check_pack_output(&image, &out)?;
            let mut data = read_image(&image)?;
            let layout = FlashLayout::discover(&data)?;
            let bytes =
                std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
            cardroid_key::put_partition(&mut data, &layout, &partition, &bytes)?;
            std::fs::write(&out, &data).with_context(|| format!("writing {}", out.display()))?;
            let max = layout.get(&partition).map_or(0, |p| p.size);
            println!(
                "wrote {} ({partition}: {} of {max} bytes from {})",
                out.display(),
                bytes.len(),
                file.display()
            );
        }
        Cmd::Brand { profile, out } => {
            let brand = cardroid_screens::brand::BrandProfile::load(&profile)?;
            for path in cardroid_screens::brand::write_brand(&brand, &out)? {
                println!("wrote {}", path.display());
            }
        }
        Cmd::UnpackOta { update_img, out } => {
            let data = read_image(&update_img)?;
            for e in unpack_ota(&data, &out)? {
                println!("{:>12}  {}", e.size, e.name);
            }
        }
        Cmd::Restore { backup } => {
            let mut be = backend()?;
            let report = ops(restore(&mut be, &backup))?;
            if report.bootloader_differs {
                eprintln!(
                    "warning: this key's bootloader differed from the backup's: is it the same \
                     key? The backup was written anyway, since restore is the way back."
                );
            }
            println!("restored {} and verified it", backup.display());
        }
        Cmd::PairingQr { token, host, port } => print_pairing_qr(&token, host, port)?,
    }
    Ok(ExitCode::SUCCESS)
}

/// `cardroid-key pairing-qr`: the link as a QR code only, never as text (it holds the token).
fn print_pairing_qr(token_file: &Path, host: Option<String>, port: u16) -> Result<()> {
    use qrcode::QrCode;
    use qrcode::render::unicode::Dense1x2;

    let token = std::fs::read(token_file)
        .with_context(|| format!("pairing token file {}", token_file.display()))?;
    if token.is_empty() {
        bail!("pairing token file {} is empty", token_file.display());
    }
    let uri = pairing_uri(&Pairing { host, port, token });
    let code = QrCode::new(uri.as_bytes())
        .map_err(|e| anyhow::anyhow!("cannot make the QR code: {e:?}"))?;
    // Light modules as blocks: reads right on a dark terminal background.
    let picture = code
        .render::<Dense1x2>()
        .dark_color(Dense1x2::Light)
        .light_color(Dense1x2::Dark)
        .build();
    println!("{picture}");
    println!("Scan this with the companion app. It holds the key's secret token: do not share it.");
    Ok(())
}

/// Removes a scratch directory when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `cardroid-key image`: base image, then the vendor package's parts, then the recipe.
fn build_new_image(
    base: &Path,
    recipe_path: &Path,
    vendor_update: Option<&Path>,
    vendor_profile: Option<&Path>,
    out: &Path,
) -> Result<()> {
    check_pack_output(base, out)?;
    let work = out.with_extension("work");
    if work.exists() {
        bail!(
            "{} exists (left by an earlier run?): remove it first",
            work.display()
        );
    }
    std::fs::create_dir_all(&work).with_context(|| format!("creating {}", work.display()))?;
    let _scratch = Scratch(work.clone());
    let data = read_image(base)?;
    let layout = FlashLayout::discover(&data)?;
    let mut parts = Vec::new();
    if let (Some(update), Some(profile)) = (vendor_update, vendor_profile) {
        let profile = cardroid_key::vendor::VendorProfile::load(profile)?;
        let package = read_image(update)?;
        let unpacked = work.join("vendor");
        unpack_ota(&package, &unpacked)
            .with_context(|| format!("reading the vendor package {}", update.display()))?;
        parts = profile.parts_in(&unpacked)?;
        for (partition, bytes) in &parts {
            println!("vendor: {} bytes into {partition}", bytes.len());
        }
    }
    let recipe = Recipe::load(recipe_path)?;
    let recipe_dir = match recipe_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let part_refs: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(partition, bytes)| (partition.as_str(), bytes.as_slice()))
        .collect();
    let built = cardroid_key::build_image(
        &data,
        &layout,
        &part_refs,
        &recipe,
        recipe_dir,
        &work.join("tree"),
    )?;
    for line in &built.log {
        println!("recipe: {line}");
    }
    std::fs::write(out, &built.image).with_context(|| format!("writing {}", out.display()))?;
    println!(
        "wrote {} ({}: {} of {} bytes used, {} free)",
        out.display(),
        recipe.partition,
        built.used,
        built.max,
        built.max - built.used
    );
    Ok(())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_truncated_everywhere() {
        assert_eq!(short_id("0123456789abcdef0123456789abcdef"), "01234567…");
        let e = OpsError::Step {
            step: "checking device".into(),
            source: Box::new(OpsError::UniqueIdMismatch {
                expected: "0123456789abcdef0123456789abcdef".into(),
                found: "fedcba9876543210fedcba9876543210".into(),
            }),
        };
        let text = describe(&e);
        assert!(text.contains("01234567…") && text.contains("fedcba98…"));
        assert!(!text.contains("0123456789abcdef"));
        assert!(!text.contains("fedcba9876543210"));
    }

    fn parse_flash(extra: &[&str]) -> Result<Cmd, clap::Error> {
        let mut args = vec!["cardroid-key", "flash", "--backup", "b", "--image", "i"];
        args.extend_from_slice(extra);
        Cli::try_parse_from(args).map(|cli| cli.command)
    }

    #[test]
    fn flash_flags_parse() {
        let flags = |cmd: Cmd| match cmd {
            Cmd::Flash {
                dry_run,
                yes,
                revert_drifted,
                keep_drifted,
                ..
            } => (dry_run, yes, revert_drifted, keep_drifted),
            _ => panic!("not flash"),
        };
        assert_eq!(
            flags(parse_flash(&[]).unwrap()),
            (false, false, false, false)
        );
        assert_eq!(
            flags(parse_flash(&["--yes"]).unwrap()),
            (false, true, false, false)
        );
        assert_eq!(
            flags(parse_flash(&["--dry-run"]).unwrap()),
            (true, false, false, false)
        );
        assert_eq!(
            flags(parse_flash(&["--revert-drifted", "--yes"]).unwrap()),
            (false, true, true, false)
        );
        assert_eq!(
            flags(parse_flash(&["--keep-drifted"]).unwrap()),
            (false, false, false, true)
        );
        assert!(parse_flash(&["--revert-drifted", "--keep-drifted"]).is_err());
        assert_eq!(drift_policy(false, false), DriftPolicy::Refuse);
        assert_eq!(drift_policy(true, false), DriftPolicy::Revert);
        assert_eq!(drift_policy(false, true), DriftPolicy::Keep);
    }

    #[test]
    fn only_y_confirms() {
        for (answer, ok) in [
            ("y\n", true),
            ("Y\n", true),
            ("yes\n", true),
            ("\n", false),
            ("n\n", false),
            ("", false),
            ("yep\n", false),
        ] {
            assert_eq!(answer_is_yes(answer), ok, "{answer:?}");
        }
    }

    #[test]
    fn partly_written_says_how_to_restore() {
        let e = OpsError::PartlyWritten {
            backup: PathBuf::from("backup/2026-11-30-key"),
            source: Box::new(OpsError::ReadBackMismatch {
                name: "rootfs".into(),
            }),
        };
        let text = describe(&e);
        assert!(text.contains("partly written"), "{text}");
        assert!(
            text.contains("cardroid-key restore --backup backup/2026-11-30-key"),
            "{text}"
        );
    }

    #[test]
    fn pack_refuses_to_overwrite_its_input() {
        let d = tempfile::tempdir().unwrap();
        let img = d.path().join("flash.bin");
        std::fs::write(&img, b"x").unwrap();
        assert!(check_pack_output(&img, &img).is_err());
        let alias = d.path().join(".").join("flash.bin");
        assert!(check_pack_output(&img, &alias).is_err());
        assert!(check_pack_output(&img, &d.path().join("new.bin")).is_ok());
    }

    #[test]
    fn pack_refuses_to_write_into_a_backup_directory() {
        let d = tempfile::tempdir().unwrap();
        let backup = d.path().join("backup");
        std::fs::create_dir(&backup).unwrap();
        std::fs::write(backup.join("manifest.toml"), b"").unwrap();
        let img = d.path().join("in.bin");
        std::fs::write(&img, b"x").unwrap();
        assert!(check_pack_output(&img, &backup.join("new.bin")).is_err());
        assert!(check_pack_output(&img, &d.path().join("new.bin")).is_ok());
    }

    #[test]
    fn pack_refuses_a_hard_link_to_its_input() {
        let d = tempfile::tempdir().unwrap();
        let img = d.path().join("flash.bin");
        std::fs::write(&img, b"x").unwrap();
        let link = d.path().join("link.bin");
        std::fs::hard_link(&img, &link).unwrap();
        assert!(check_pack_output(&img, &link).is_err());
        // a hard link to a file of the backup the input lives in
        let backup = d.path().join("b");
        std::fs::create_dir(&backup).unwrap();
        std::fs::write(backup.join("manifest.toml"), b"m").unwrap();
        std::fs::write(backup.join("flash.bin"), b"y").unwrap();
        std::fs::write(backup.join("other"), b"z").unwrap();
        let alias = d.path().join("alias");
        std::fs::hard_link(backup.join("other"), &alias).unwrap();
        assert!(check_pack_output(&backup.join("flash.bin"), &alias).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn pack_refuses_a_symlink_output() {
        let d = tempfile::tempdir().unwrap();
        let img = d.path().join("flash.bin");
        std::fs::write(&img, b"x").unwrap();
        let link = d.path().join("out.bin");
        std::os::unix::fs::symlink(d.path().join("missing"), &link).unwrap();
        assert!(check_pack_output(&img, &link).is_err());
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! The flasher's steps over `cardroid_key`'s operations: identify the chip in recovery mode,
//! back it up (or pick its earlier backup), build the new image from that backup and the
//! profile's payload, review the plan, flash. Each step refuses to run out of order, and the
//! flash refuses a backup of another chip, as the CLI does.

use std::path::{Path, PathBuf};

use cardroid_key::{
    BackupManifest, DriftPolicy, FelBackend, FelInfo, FlashLayout, FlashPlan, OpsError, Recipe,
    build_image, dump, flash, verify_backup,
};

use crate::profiles::KeyProfile;

/// Why a step stopped.
#[derive(Debug, thiserror::Error)]
pub enum WizardError {
    #[error(
        "the key in recovery mode is a {found} with {size} MiB of flash, not this profile's {expected}"
    )]
    UnexpectedChip {
        found: String,
        size: u64,
        expected: String,
    },
    #[error("first find the key in recovery mode")]
    NotIdentified,
    #[error("first make or choose a backup of this key")]
    NoBackup,
    #[error("this backup belongs to another key")]
    OtherKey,
    #[error("first build the new firmware")]
    NotBuilt,
    #[error("first review what will be written")]
    NotReviewed,
    #[error("the payload for this key is missing ({0})")]
    NoPayload(PathBuf),
    #[error(transparent)]
    Ops(#[from] OpsError),
    #[error(transparent)]
    Image(#[from] cardroid_key::ImageError),
    #[error(transparent)]
    Layout(#[from] cardroid_key::LayoutError),
    #[error("{0}: {1}")]
    Io(String, std::io::Error),
    #[error("vendor update: {0}")]
    Vendor(String),
}

/// One key's way through the flasher.
#[derive(Debug)]
pub struct Session {
    pub profile: KeyProfile,
    /// The chip found in recovery mode.
    pub info: Option<FelInfo>,
    /// The verified backup of that chip.
    pub backup: Option<PathBuf>,
    /// The new image built from it.
    pub image: Option<PathBuf>,
    /// The reviewed plan for that image on that key.
    pub plan: Option<FlashPlan>,
    /// Where each key's own files are kept (`~/CarDroid/keys`): when set, the build makes them
    /// once for this chip and stages them beside the payload; without it the payload is used as
    /// it is (a payload staged by `contrib/key/build.sh`, which already holds them).
    pub keys: Option<PathBuf>,
}

/// What happens to partitions that changed on the key since its backup while the new image keeps
/// the backup's content there (what the key learned from the car): they stay as they are.
pub const DRIFT: DriftPolicy = DriftPolicy::Keep;

impl Session {
    pub fn new(profile: KeyProfile) -> Self {
        Self {
            profile,
            info: None,
            backup: None,
            image: None,
            plan: None,
            keys: None,
        }
    }

    /// Keeps each key's own files under `root` (see [`Session::keys`]).
    pub fn with_keys(mut self, root: PathBuf) -> Self {
        self.keys = Some(root);
        self
    }

    /// Identifies the chip in recovery mode and checks it is this profile's key.
    pub fn probe(&mut self, be: &mut dyn FelBackend) -> Result<FelInfo, WizardError> {
        let info = be.info().map_err(OpsError::from)?;
        if !self.profile.matches_chip(&info.chip_name, info.flash_size) {
            return Err(WizardError::UnexpectedChip {
                found: info.chip_name,
                size: info.flash_size / (1024 * 1024),
                expected: self.profile.chip.clone(),
            });
        }
        self.info = Some(info.clone());
        Ok(info)
    }

    fn info(&self) -> Result<&FelInfo, WizardError> {
        self.info.as_ref().ok_or(WizardError::NotIdentified)
    }

    /// Reads the whole flash three times into a verified backup under `root`, named
    /// `<date>-<profile>`.
    pub fn back_up(
        &mut self,
        be: &mut dyn FelBackend,
        root: &Path,
        date: &str,
    ) -> Result<PathBuf, WizardError> {
        self.info()?;
        std::fs::create_dir_all(root)
            .map_err(|e| WizardError::Io(root.display().to_string(), e))?;
        let (dir, _) = dump(be, root, &self.profile.id, date)?;
        self.use_backup(&dir)?;
        Ok(dir)
    }

    /// Takes an earlier backup of this key: verified, and of this very chip.
    pub fn use_backup(&mut self, dir: &Path) -> Result<BackupManifest, WizardError> {
        let uid = self.info()?.unique_id.clone();
        let manifest = verify_backup(dir)?;
        if manifest.unique_id != uid {
            return Err(WizardError::OtherKey);
        }
        self.backup = Some(dir.to_path_buf());
        self.image = None;
        self.plan = None;
        Ok(manifest)
    }

    /// Builds the new firmware under `out`: the backup's flash, the vendor package's parts written
    /// into their partitions when there is one (`vendor`), then the profile's recipe applied from
    /// its payload. Touches nothing on the key.
    pub fn build(&mut self, out: &Path, vendor: Option<&Path>) -> Result<PathBuf, WizardError> {
        let backup = self.backup.clone().ok_or(WizardError::NoBackup)?;
        if !self.profile.payload_ready() {
            return Err(WizardError::NoPayload(self.profile.payload.clone()));
        }
        let manifest = verify_backup(&backup)?;
        let io = |what: &Path, e| WizardError::Io(what.display().to_string(), e);
        let base_path = backup.join(&manifest.image);
        let base = std::fs::read(&base_path).map_err(|e| io(&base_path, e))?;
        let layout = FlashLayout::discover(&base)?;
        let recipe = Recipe::load(&self.profile.recipe())?;
        std::fs::create_dir_all(out).map_err(|e| io(out, e))?;
        let work = out.join(format!("{}.work", self.profile.id));
        let _ = std::fs::remove_dir_all(&work);
        let parts = match vendor {
            Some(package) => crate::vendor::parts(&self.profile, package, &work),
            None => Ok(Vec::new()),
        };
        let parts = match parts {
            Ok(p) => p,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&work);
                return Err(e);
            }
        };
        // The recipe reads the payload, with this key's own files beside it when kept apart.
        let recipe_dir = match &self.keys {
            Some(root) => {
                let staged = work.join("payload");
                let made = crate::keys::key_files(root, &self.info()?.unique_id)
                    .and_then(|key| crate::keys::stage(&self.profile.payload, &key, &staged));
                if let Err(e) = made {
                    let _ = std::fs::remove_dir_all(&work);
                    return Err(e);
                }
                staged
            }
            None => self.profile.payload.clone(),
        };
        let refs: Vec<(&str, &[u8])> = parts
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let built = build_image(
            &base,
            &layout,
            &refs,
            &recipe,
            &recipe_dir,
            &work.join("tree"),
        );
        let _ = std::fs::remove_dir_all(&work);
        let built = built?;
        let image = out.join(format!("{}-car-droid.bin", self.profile.id));
        std::fs::write(&image, &built.image).map_err(|e| io(&image, e))?;
        self.image = Some(image.clone());
        self.plan = None;
        Ok(image)
    }

    /// What flashing would write, read from the key now; writes nothing.
    pub fn review(&mut self, be: &mut dyn FelBackend) -> Result<FlashPlan, WizardError> {
        let backup = self.backup.clone().ok_or(WizardError::NoBackup)?;
        let image = self.image.clone().ok_or(WizardError::NotBuilt)?;
        let plan = flash(be, &backup, &image, DRIFT, &mut |_| false)?;
        self.plan = Some(plan.clone());
        Ok(plan)
    }

    /// Writes the reviewed plan.
    pub fn flash(&mut self, be: &mut dyn FelBackend) -> Result<FlashPlan, WizardError> {
        let backup = self.backup.clone().ok_or(WizardError::NoBackup)?;
        let image = self.image.clone().ok_or(WizardError::NotBuilt)?;
        let reviewed = self.plan.clone().ok_or(WizardError::NotReviewed)?;
        // The key is read again: write only if it still holds what was reviewed.
        let plan = flash(be, &backup, &image, DRIFT, &mut |now| {
            now.spans == reviewed.spans
        })?;
        Ok(plan)
    }
}

/// The verified backups under `root` of the chip `unique_id`, newest first.
pub fn backups_for(root: &Path, unique_id: &str) -> Vec<(PathBuf, BackupManifest)> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, BackupManifest)> = entries
        .flatten()
        .map(|e| e.path())
        .filter_map(|dir| verify_backup(&dir).ok().map(|m| (dir, m)))
        .filter(|(_, m)| m.unique_id == unique_id)
        .collect();
    out.sort_by(|a, b| b.1.created.cmp(&a.1.created));
    out
}

/// Today's date (UTC) as `YYYY-MM-DD`, for a backup's name.
pub fn today() -> String {
    cardroid_key::today_utc()
}

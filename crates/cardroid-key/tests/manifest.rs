use cardroid_key::{BackupManifest, ManifestError, sha256_file};

fn sample(dir: &std::path::Path) -> BackupManifest {
    let data = vec![0xA5u8; 4096];
    std::fs::write(dir.join("flash.bin"), &data).unwrap();
    BackupManifest {
        tool_version: "0.1.0".into(),
        label: "test".into(),
        created: "2026-11-30T10:00:00Z".into(),
        chip_id: 0x1859,
        chip_name: "synthetic".into(),
        unique_id: "00112233".into(),
        flash_size: data.len() as u64,
        image: "flash.bin".into(),
        sha256: sha256_file(&dir.join("flash.bin")).unwrap(),
        reads: 2,
    }
}

#[test]
fn manifest_round_trips_and_writes_sha256_file() {
    let dir = tempfile::tempdir().unwrap();
    let m = sample(dir.path());
    m.write(dir.path()).unwrap();
    assert_eq!(BackupManifest::load(dir.path()).unwrap(), m);
    let line = std::fs::read_to_string(dir.path().join("flash.bin.sha256")).unwrap();
    assert_eq!(line, format!("{}  flash.bin\n", m.sha256));
    m.verify(dir.path()).unwrap();
}

#[test]
fn manifest_verify_detects_tampering() {
    let dir = tempfile::tempdir().unwrap();
    let m = sample(dir.path());
    m.write(dir.path()).unwrap();
    let mut data = std::fs::read(dir.path().join("flash.bin")).unwrap();
    data[10] ^= 1;
    std::fs::write(dir.path().join("flash.bin"), &data).unwrap();
    assert!(matches!(
        m.verify(dir.path()),
        Err(ManifestError::HashMismatch { .. })
    ));
}

//! A key profile's `vendor.toml`: where the vendor's update packages come from and how their
//! parts map onto the flash.

use std::path::Path;

use cardroid_key::vendor::VendorProfile;

#[test]
fn parses_the_smartbox_profile() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/keys/smartbox/vendor.toml");
    let profile = VendorProfile::load(&path).unwrap();
    assert!(
        profile.version_url.starts_with("https://"),
        "{}",
        profile.version_url
    );
    assert!(profile.version_url.ends_with("/version.json"));
    assert_eq!(profile.tested_version, "25092511.2809.2");
    let parts: Vec<(&str, &str)> = profile
        .parts
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(parts, [("customer", "customer"), ("kernel", "boot")]);
}

#[test]
fn parts_in_reads_each_part_for_its_partition() {
    let profile = VendorProfile::parse(
        "version_url = \"https://example.com/v.json\"\ntested_version = \"1\"\n\
         [parts]\nkernel = \"boot\"\ncustomer = \"customer\"\n",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("kernel"), "K").unwrap();
    std::fs::write(dir.path().join("customer"), "C").unwrap();
    std::fs::write(dir.path().join("sw-description"), "S").unwrap();
    let parts = profile.parts_in(dir.path()).unwrap();
    assert_eq!(
        parts,
        vec![
            ("customer".to_owned(), b"C".to_vec()),
            ("boot".to_owned(), b"K".to_vec())
        ]
    );
    std::fs::remove_file(dir.path().join("kernel")).unwrap();
    let err = profile.parts_in(dir.path()).unwrap_err().to_string();
    assert!(err.contains("kernel"), "{err}");
}

#[test]
fn refuses_odd_profiles() {
    let with = |parts: &str| {
        VendorProfile::parse(&format!(
            "version_url = \"https://example.com/v.json\"\ntested_version = \"1\"\n[parts]\n{parts}"
        ))
    };
    assert!(with("kernel = \"boot\"\n").is_ok());
    assert!(with("\"../kernel\" = \"boot\"\n").is_err());
    assert!(with("").is_err(), "a profile maps at least one part");
    assert!(with("kernel = \"boot\"\nother = 1\n").is_err());
}

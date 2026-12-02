use cardroid_key::FelError;
use cardroid_key::xfel::{check_output, parse_sid, parse_spinor, parse_version};

#[test]
fn parses_xfel_version() {
    let out = "AWUSBFEX ID=0x00188600(V851/V853) dflag=0x44 dlength=0x08 scratchpad=0x00040400\n";
    assert_eq!(
        parse_version(out).unwrap(),
        (0x0018_8600, "V851/V853".to_string())
    );
}

#[test]
fn parses_sid() {
    let out = "0123456789abcdef0123456789ABCDEF\n";
    assert_eq!(parse_sid(out).unwrap(), "0123456789abcdef0123456789abcdef");
}

#[test]
fn parses_spinor_size() {
    let out = "Found spi nor flash 'SFDP' with 16777216 bytes\n";
    assert_eq!(parse_spinor(out).unwrap(), 16_777_216);
}

#[test]
fn garbage_is_a_parse_error() {
    for f in [
        |s: &str| parse_version(s).map(|_| ()),
        |s: &str| parse_sid(s).map(|_| ()),
        |s: &str| parse_spinor(s).map(|_| ()),
    ] {
        for s in [
            "",
            "ERROR: No FEL device found!",
            "ID=0x(",
            "ID=0xZZ(x)",
            "abc",
            "with  bytes",
        ] {
            assert!(matches!(f(s), Err(FelError::Parse(_))), "input {s:?}");
        }
    }
}

#[test]
fn cant_write_with_exit_zero_is_an_error() {
    let r = check_output("Can't write spi nor flash\n", "", true);
    assert!(matches!(r, Err(FelError::Tool(m)) if m.contains("Can't write")));
}

#[test]
fn cant_read_with_exit_zero_is_an_error() {
    let r = check_output("", "Can't read spi nor flash\n", true);
    assert!(matches!(r, Err(FelError::Tool(m)) if m.contains("Can't read")));
}

#[test]
fn error_line_is_an_error() {
    assert!(check_output("ERROR: No FEL device found!\n", "", true).is_err());
    assert!(check_output("", "", false).is_err());
}

#[test]
fn clean_output_is_ok() {
    assert!(check_output("Found spi nor flash 'SFDP' with 16777216 bytes\n", "", true).is_ok());
}

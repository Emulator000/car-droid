//! Checks a vendor `raa.crt` container without showing what is in it: prints the issuer and
//! subject organisation, the validity, the key type and size, and whether the key belongs to
//! the certificate. Never prints the certificate, the key or the raw bytes.
//!
//! `cargo run -p key-agent --example raa_check -- <path to raa.crt>`

use anyhow::{Context, Result, bail};
use key_agent::vendor_cert::decode_raa;
use openssl::nid::Nid;
use openssl::pkey::{Id, PKey};
use openssl::x509::{X509, X509NameRef};

fn organisation(name: &X509NameRef) -> String {
    let orgs: Vec<String> = name
        .entries_by_nid(Nid::ORGANIZATIONNAME)
        .map(|e| e.data().to_string().unwrap_or_else(|_| "<not text>".into()))
        .collect();
    if orgs.is_empty() {
        "<none>".into()
    } else {
        orgs.join(", ")
    }
}

fn main() -> Result<()> {
    let Some(path) = std::env::args_os().nth(1) else {
        bail!("usage: raa_check <path to raa.crt>");
    };
    let bytes = std::fs::read(&path).with_context(|| format!("cannot read {path:?}"))?;
    let container = decode_raa(&bytes).with_context(|| format!("{path:?}"))?;
    println!(
        "container: certificate {} bytes, key {} bytes, header dates {} .. {}",
        container.cert_der.len(),
        container.key_der.len(),
        container.not_before,
        container.not_after
    );
    let cert = X509::from_der(&container.cert_der).context("the certificate is not X.509")?;
    println!("certificate: X.509 v{}", cert.version() + 1);
    println!("issuer organisation: {}", organisation(cert.issuer_name()));
    println!(
        "subject organisation: {}",
        organisation(cert.subject_name())
    );
    println!("validity: {} .. {}", cert.not_before(), cert.not_after());
    let key = PKey::private_key_from_pkcs8(&container.key_der)
        .context("the private key is not PKCS#8")?;
    let kind = match key.id() {
        Id::RSA => "RSA".to_owned(),
        Id::EC => "EC".to_owned(),
        other => format!("{other:?}"),
    };
    println!("key: {kind} {} bits", key.bits());
    let matches = cert.public_key().is_ok_and(|public| public.public_eq(&key));
    println!(
        "key matches certificate: {}",
        if matches { "yes" } else { "no" }
    );
    let usable = container.to_tls_material().is_ok();
    println!(
        "usable as TLS material: {}",
        if usable { "yes" } else { "no" }
    );
    Ok(())
}

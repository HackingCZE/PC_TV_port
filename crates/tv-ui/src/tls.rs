//! Per-address HTTPS identity. The temporary CA key never leaves memory.
use openssl::{
    asn1::{Asn1Integer, Asn1Time},
    bn::{BigNum, MsbOption},
    ec::{EcGroup, EcKey},
    hash::MessageDigest,
    nid::Nid,
    pkey::{PKey, Private},
    x509::{
        X509, X509NameBuilder,
        extension::{
            AuthorityKeyIdentifier, BasicConstraints, ExtendedKeyUsage, KeyUsage,
            SubjectAlternativeName, SubjectKeyIdentifier,
        },
    },
};
use std::{error::Error, fs, io::Write, net::Ipv4Addr, path::Path};
use tiny_http::SslConfig;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn issue(
    name: &str,
    ip: Ipv4Addr,
    issuer: Option<(&X509, &PKey<Private>)>,
) -> Result<(X509, PKey<Private>)> {
    let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1)?;
    let key = PKey::from_ec_key(EcKey::generate(&group)?)?;
    let mut subject = X509NameBuilder::new()?;
    subject.append_entry_by_nid(Nid::COMMONNAME, name)?;
    let subject = subject.build();
    let mut cert = X509::builder()?;
    cert.set_version(2)?;
    let mut serial = BigNum::new()?;
    serial.rand(128, MsbOption::ONE, false)?;
    cert.set_serial_number(Asn1Integer::from_bn(&serial)?.as_ref())?;
    cert.set_subject_name(&subject)?;
    cert.set_issuer_name(issuer.map_or(subject.as_ref(), |(ca, _)| ca.subject_name()))?;
    cert.set_pubkey(&key)?;
    cert.set_not_before(Asn1Time::days_from_now(0)?.as_ref())?;
    cert.set_not_after(
        Asn1Time::days_from_now(if issuer.is_some() { 365 } else { 366 })?.as_ref(),
    )?;
    if let Some((ca, _)) = issuer {
        cert.append_extension(BasicConstraints::new().critical().build()?)?;
        cert.append_extension(KeyUsage::new().critical().digital_signature().build()?)?;
        cert.append_extension(ExtendedKeyUsage::new().server_auth().build()?)?;
        let san = SubjectAlternativeName::new()
            .dns(name)
            .ip(&ip.to_string())
            .build(&cert.x509v3_context(Some(ca), None))?;
        cert.append_extension(san)?;
        let id = AuthorityKeyIdentifier::new()
            .keyid(true)
            .build(&cert.x509v3_context(Some(ca), None))?;
        cert.append_extension(id)?;
    } else {
        cert.append_extension(BasicConstraints::new().critical().ca().pathlen(0).build()?)?;
        cert.append_extension(
            KeyUsage::new()
                .critical()
                .key_cert_sign()
                .crl_sign()
                .build()?,
        )?;
    }
    let id = SubjectKeyIdentifier::new()
        .build(&cert.x509v3_context(issuer.map(|(ca, _)| ca.as_ref()), None))?;
    cert.append_extension(id)?;
    cert.sign(issuer.map_or(&key, |(_, k)| k), MessageDigest::sha256())?;
    Ok((cert.build(), key))
}

pub fn identity(dir: &Path, label: &str, ip: Ipv4Addr) -> Result<(SslConfig, Vec<u8>)> {
    fs::create_dir_all(dir)?;
    let path = dir.join("phone-identity.pem");
    let host = format!("{label}.local");
    if let Ok(pem) = fs::read(&path)
        && let Ok(chain) = X509::stack_from_pem(&pem)
        && let [server, ca] = chain.as_slice()
        && let Ok(key) = PKey::private_key_from_pem(&pem)
        && server.public_key()?.public_eq(&key)
        && server.verify(ca.public_key()?.as_ref())?
        && server.not_after() > Asn1Time::days_from_now(1)?.as_ref()
        && let Some(san) = server.subject_alt_names()
        && san.iter().any(|entry| entry.dnsname() == Some(&host))
        && san
            .iter()
            .any(|entry| entry.ipaddress() == Some(ip.octets().as_slice()))
    {
        return Ok((
            SslConfig {
                certificate: server.to_pem()?,
                private_key: key.private_key_to_pem_pkcs8()?,
            },
            ca.to_pem()?,
        ));
    }
    let (ca, signer) = issue(&format!("PC TV for {host}"), ip, None)?;
    let (server, key) = issue(&host, ip, Some((&ca, &signer)))?;
    let config = SslConfig {
        certificate: server.to_pem()?,
        private_key: key.private_key_to_pem_pkcs8()?,
    };
    let root = ca.to_pem()?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&config.certificate)?;
    file.write_all(&root)?;
    file.write_all(&config.private_key)?;
    file.persist(path)?;
    Ok((config, root))
}

#[test]
fn phone_tls_reuses_only_the_matching_identity() {
    let dir = tempfile::tempdir().unwrap();
    let ip = Ipv4Addr::new(192, 168, 1, 111);
    let (first, ca) = identity(dir.path(), "pctv", ip).unwrap();
    assert_eq!(
        identity(dir.path(), "pctv", ip).unwrap().0.certificate,
        first.certificate
    );
    assert!(
        !String::from_utf8(ca.clone())
            .unwrap()
            .contains("PRIVATE KEY")
    );
    assert_ne!(identity(dir.path(), "den", ip).unwrap().1, ca);
    let meta = fs::metadata(dir.path().join("phone-identity.pem")).unwrap();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077,
        0
    );
}

use portalapp::{create, target, unpack, Manifest, Result};
use std::{
    fs,
    io::{self, Cursor, Write},
};
use zip::{write::SimpleFileOptions, ZipWriter};

fn example() -> Result<(Manifest, Vec<u8>)> {
    let root = tempfile::tempdir()?;
    let worker = root.path().join("worker");
    fs::write(&worker, b"sample executable")?;
    let file = create(
        "oxylayer",
        "0.4.1".parse()?,
        &target(),
        "v1",
        "0.1.0-beta.1".parse()?,
        &worker,
        root.path(),
    )?;
    assert_eq!(
        file.file_name().unwrap().to_str().unwrap(),
        format!("oxylayer-0.4.1-{}.portalapp", target())
    );
    let bytes = fs::read(file)?;
    let mut payload = Vec::new();
    let manifest = unpack(Cursor::new(&bytes), &mut payload)?;
    assert_eq!(payload, b"sample executable");
    Ok((manifest, bytes))
}

#[test]
fn compatibility_checks_are_independent() -> Result<()> {
    let (m, _) = example()?;
    let host = "0.1.0-beta.1".parse()?;
    m.compatible("oxylayer", "v1", &host)?;
    assert!(m.compatible("other", "v1", &host).is_err());
    assert!(m.compatible("oxylayer", "v2", &host).is_err());
    assert!(m
        .compatible("oxylayer", "v1", &"0.1.0-beta.0".parse()?)
        .is_err());
    let mut other = m;
    other.target = if cfg!(target_os = "linux") {
        "macos-universal"
    } else {
        "linux-x86_64"
    }
    .into();
    other.entrypoint = "bin/worker".into();
    other.validate()?;
    assert!(other.compatible("oxylayer", "v1", &host).is_err());
    Ok(())
}

fn modified(m: &Manifest, payload: &[u8]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("manifest.json", SimpleFileOptions::default())?;
    zip.write_all(&serde_json::to_vec(m)?)?;
    zip.start_file(&m.entrypoint, SimpleFileOptions::default())?;
    zip.write_all(payload)?;
    Ok(zip.finish()?.into_inner())
}

#[test]
fn reject_unsafe_paths_wrong_sizes_and_tampering() -> Result<()> {
    let (mut m, bytes) = example()?;
    let rejects = |bytes: &[u8]| unpack(Cursor::new(bytes), io::sink()).is_err();
    assert!(rejects(&bytes[..bytes.len() - 1]));
    assert!(rejects(&modified(&m, b"sample executablE")?));
    assert!(rejects(&modified(&m, b"short")?));
    m.format_version = 2;
    assert!(rejects(&modified(&m, b"sample executable")?));
    m.format_version = 1;
    m.entrypoint = "../worker".into();
    assert!(rejects(&modified(&m, b"sample executable")?));
    Ok(())
}

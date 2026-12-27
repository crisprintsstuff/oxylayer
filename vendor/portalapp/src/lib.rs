//! Portable, single-worker tool archives. Archive paths never become filesystem paths.
#![forbid(unsafe_code)]
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const MAX_WORKER: u64 = 512 * 1024 * 1024;
pub const MAX_ARCHIVE: u64 = MAX_WORKER + 1024 * 1024;
const MAX_MANIFEST: u64 = 16 * 1024;
const MANIFEST: &str = "manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format_version: u32,
    pub tool_id: String,
    pub version: Version,
    pub target: String,
    pub protocol: String,
    pub min_portal: Version,
    pub entrypoint: String,
    pub size: u64,
    pub sha256: String,
}

fn entrypoint(target: &str) -> &'static str {
    if target.starts_with("windows-") {
        "bin/worker.exe"
    } else {
        "bin/worker"
    }
}

pub fn target() -> String {
    let arch = if cfg!(target_os = "macos") {
        "universal"
    } else {
        std::env::consts::ARCH
    };
    format!("{}-{arch}", std::env::consts::OS)
}

pub fn asset_name(tool: &str, version: &Version, target: &str) -> String {
    format!("{tool}-{version}-{target}.portalapp")
}

impl Manifest {
    pub fn validate(&self) -> Result<()> {
        if self.format_version != 1 {
            return Err("Unsupported .portalapp format".into());
        }
        if self.tool_id.is_empty()
            || self.tool_id.len() > 64
            || !self.tool_id.starts_with(|c: char| c.is_ascii_lowercase())
            || !self
                .tool_id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("Invalid tool ID".into());
        }
        if !matches!(
            self.target.as_str(),
            "windows-x86_64" | "macos-universal" | "linux-x86_64"
        ) || self.entrypoint != entrypoint(&self.target)
        {
            return Err("Unsupported tool target or entrypoint".into());
        }
        if self.version.to_string().len() > 64
            || self.min_portal.to_string().len() > 64
            || self.protocol.len() > 16
            || self
                .protocol
                .strip_prefix('v')
                .is_none_or(|v| v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err("Invalid package version or protocol".into());
        }
        if !(1..=MAX_WORKER).contains(&self.size)
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("Invalid worker size or checksum".into());
        }
        Ok(())
    }

    pub fn compatible(&self, id: &str, protocol: &str, portal: &Version) -> Result<()> {
        self.validate()?;
        if self.tool_id != id {
            return Err("This tool is not supported by this Portal build".into());
        }
        if self.target != target() {
            return Err(format!(
                "This package requires {}. Choose {}.",
                self.target,
                target()
            )
            .into());
        }
        if self.protocol != protocol {
            return Err("Incompatible worker protocol".into());
        }
        if self.min_portal > *portal {
            return Err(format!("Requires OxyPortal {} or later", self.min_portal).into());
        }
        Ok(())
    }
}

/// Hash exactly the declared number of bytes and refuse trailing data.
pub fn copy_hash(mut source: impl Read, mut output: impl Write, size: u64) -> Result<String> {
    let mut digest = Sha256::new();
    let mut buf = [0; 65536];
    let mut total = 0;
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Err("Package larger than expected".into());
        }
        digest.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    if total != size {
        return Err("Incomplete package".into());
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn pack(spec: Manifest, mut worker: impl Read + Seek, out: impl Write + Seek) -> Result<Manifest> {
    let size = worker.seek(SeekFrom::End(0))?;
    if !(1..=MAX_WORKER).contains(&size) {
        return Err("Invalid worker size".into());
    }
    worker.rewind()?;
    let mut zip = ZipWriter::new(out);
    let manifest = Manifest {
        size,
        entrypoint: entrypoint(&spec.target).into(),
        ..spec
    };
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    zip.start_file(&manifest.entrypoint, options)?;
    let sha256 = copy_hash(worker, &mut zip, size)?;
    let manifest = Manifest { sha256, ..manifest };
    manifest.validate()?;
    zip.start_file(MANIFEST, options)?;
    serde_json::to_writer_pretty(&mut zip, &manifest)?;
    zip.finish()?;
    Ok(manifest)
}

pub fn create(
    tool: &str,
    version: Version,
    target: &str,
    protocol: &str,
    min_portal: Version,
    worker: &Path,
    directory: &Path,
) -> Result<std::path::PathBuf> {
    let spec = Manifest {
        format_version: 1,
        tool_id: tool.into(),
        version,
        target: target.into(),
        protocol: protocol.into(),
        min_portal,
        entrypoint: String::new(),
        size: 0,
        sha256: String::new(),
    };
    std::fs::create_dir_all(directory)?;
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    let manifest = pack(spec, std::fs::File::open(worker)?, temp.as_file_mut())?;
    let path = directory.join(asset_name(tool, &manifest.version, target));
    temp.as_file_mut().rewind()?;
    if unpack(temp.as_file_mut(), io::sink())? != manifest {
        return Err("Package verification failed".into());
    }
    temp.persist(&path)?;
    Ok(path)
}

/// The caller supplies a private, temporary destination and must discard it on error.
pub fn unpack(mut source: impl Read + Seek, mut out: impl Write) -> Result<Manifest> {
    // Bound the central directory before the ZIP reader allocates its index.
    // Version 1 uses classic single-disk ZIP with no archive comment.
    let length = source.seek(SeekFrom::End(0))?;
    if !(22..=MAX_ARCHIVE).contains(&length) {
        return Err("Invalid package size".into());
    }
    source.seek(SeekFrom::End(-22))?;
    let mut end = [0u8; 22];
    source.read_exact(&mut end)?;
    let directory_size = u32::from_le_bytes(end[12..16].try_into()?) as u64;
    let directory_start = u32::from_le_bytes(end[16..20].try_into()?) as u64;
    if &end[..4] != b"PK\x05\x06"
        || end[4..12] != [0, 0, 0, 0, 2, 0, 2, 0]
        || end[20..] != [0, 0]
        || directory_size > 65536
        || directory_start + directory_size != length - 22
    {
        return Err("Invalid .portalapp ZIP directory".into());
    }
    source.rewind()?;
    let mut zip = ZipArchive::new(source)?;
    if zip.len() != 2
        || zip.has_duplicate_names()
        || zip.offset() != 0
        || zip.has_overlapping_entries()?
    {
        return Err("Expected one manifest and one worker".into());
    }
    for i in 0..2 {
        let file = zip.by_index(i)?;
        if !file.is_file()
            || file.is_symlink()
            || file.encrypted()
            || !matches!(
                file.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || file.name_raw() != file.name()?.as_bytes()
        {
            return Err("Invalid package member".into());
        }
    }
    let header = zip.by_name(MANIFEST)?;
    if header.size() > MAX_MANIFEST {
        return Err("Manifest exceeds size limit".into());
    }
    let mut bytes = Vec::new();
    let len = header.size();
    header.take(MAX_MANIFEST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != len {
        return Err("Incorrect manifest length".into());
    }
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    manifest.validate()?;
    let file = zip.by_name(&manifest.entrypoint)?;
    if file.size() != manifest.size || copy_hash(file, &mut out, manifest.size)? != manifest.sha256
    {
        return Err("Worker checksum or size mismatch".into());
    }
    Ok(manifest)
}

//! Offline conversion of released desktop VERA 20K player saves.
rust_i18n::i18n!("locales/core", fallback = "zh-CN");

mod releases;
mod schema;
mod storage;
mod version;
mod wire;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rust_i18n::t;
pub use storage::{Header, header};
pub use version::Version;

#[derive(Debug, Clone)]
pub struct Save {
    pub path: PathBuf,
    pub head: Header,
    pub version: Version,
    pub size: u64,
}

impl Save {
    /// Read just the browser metadata on the UI thread. A full decode and
    /// a second identity check are performed on the conversion worker.
    pub fn inspect(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let file = File::open(&path).with_context(|| t!("save.open"))?;
        let meta = file.metadata().with_context(|| t!("save.metadata"))?;
        ensure!(meta.is_file(), t!("save.choose_file"));
        ensure!(
            meta.len() <= storage::MAX_BYTES as u64,
            t!("storage.too_large")
        );
        let head = storage::inspect(file, meta.len() as usize)?;
        let version = Version::from_layout(head.layout)?;
        Ok(Self {
            path,
            head,
            version,
            size: meta.len(),
        })
    }

    fn read(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(&self.path)
            .with_context(|| t!("save.open"))?
            .take(storage::MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .with_context(|| t!("save.read"))?;
        ensure!(
            bytes.len() as u64 == self.size && header(&bytes)? == self.head,
            t!("save.changed")
        );
        Ok(bytes)
    }

    pub fn suggested_path(&self, target: Version) -> PathBuf {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let name = format!("{stem}_v{target}");
        let mut path = self.path.with_file_name(format!("{name}.sav"));
        for n in 2..=10000 {
            if !path.exists() {
                break;
            }
            path.set_file_name(format!("{name}_{n}.sav"));
        }
        path
    }
}

pub struct Migration {
    pub bytes: Vec<u8>,
    /// Names of fields and variants removed or adapted for an older
    /// target. Includes empty/default values.
    pub omitted: BTreeSet<&'static str>,
}

pub fn check_reference(src: &Header, to: Version, reference: &Header) -> Result<()> {
    ensure!(
        reference.layout == to.layout(),
        t!("save.reference_version", to = to)
    );
    ensure!(reference.map_hash == src.map_hash, t!("save.reference_map"));
    ensure!(reference.rules_hash != 0, t!("save.reference_hash"));
    Ok(())
}

/// The two oldest games recompute a content-dependent digest on load.
/// Only a matching save produced with the target game and assets can
/// supply this offline. Later releases recognize the converted-save marker,
/// except for offline profiles that require the writer's original digest.
pub fn migrate(bytes: &[u8], to: Version, reference: Option<&[u8]>) -> Result<Migration> {
    let head = header(bytes)?;
    let from = Version::from_layout(head.layout)?;
    let rules_hash = if from == to {
        head.rules_hash
    } else if to.requires_rules() {
        let reference = reference.with_context(|| t!("save.reference_required"))?;
        let other = header(reference).with_context(|| t!("save.reference_invalid"))?;
        check_reference(&head, to, &other)?;
        wire::convert(&storage::decode(reference, &other)?, &other, to)
            .with_context(|| t!("save.reference_validation"))?;
        other.rules_hash
    } else {
        0
    };
    let mut converted = wire::convert(&storage::decode(bytes, &head)?, &head, to)?;
    if from == to {
        return Ok(Migration {
            bytes: bytes.to_vec(),
            omitted: converted.removed,
        });
    }
    let out = &mut converted.bytes;
    if to < Version::OFFLINE_PROFILES || !converted.keep_rules_hash {
        out[head.rules_offset..head.rules_offset + 8].copy_from_slice(&rules_hash.to_le_bytes());
    }
    let result = header(out)?;
    ensure!(result.layout == to.layout(), t!("save.output_version"));
    wire::convert(out, &result, to).with_context(|| t!("save.output_validation"))?;
    if head.compressed && to.supports_zlib() {
        converted.bytes = storage::encode(out, true)?;
    }
    Ok(Migration {
        bytes: converted.bytes,
        omitted: converted.removed,
    })
}

pub struct Report {
    pub path: PathBuf,
    pub size: usize,
    pub omitted: BTreeSet<&'static str>,
}

/// Publish only a complete, validated file. No overwrite, even if a
/// competing process created the destination after the file dialog.
pub fn migrate_file(
    src: &Save,
    to: Version,
    reference: Option<&Save>,
    output: &Path,
) -> Result<Report> {
    ensure!(
        !output
            .try_exists()
            .with_context(|| t!("save.check_destination"))?,
        t!("save.destination_exists")
    );
    let other = reference.map(Save::read).transpose()?;
    let result = migrate(&src.read()?, to, other.as_deref())?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent).with_context(|| t!("save.create"))?;
    temp.write_all(&result.bytes)
        .with_context(|| t!("save.write"))?;
    temp.as_file().sync_all().with_context(|| t!("save.sync"))?;
    temp.persist_noclobber(output)
        .with_context(|| t!("save.publish"))?;
    Ok(Report {
        path: output.to_path_buf(),
        size: result.bytes.len(),
        omitted: result.omitted,
    })
}

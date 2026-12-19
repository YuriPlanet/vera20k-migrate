//! Non-recursive index of game saves. Keep directory I/O off the egui frame.
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui::Context;
use rust_i18n::t;
use vera20k_migrate::{Save, Version, check_reference};

use crate::locations;

#[derive(Default)]
pub struct Catalog {
    pub folders: Vec<PathBuf>,
    pub missing: Vec<PathBuf>,
    pub saves: Vec<Save>,
    pub skipped: usize,
    pub errors: Vec<String>,
}

impl Catalog {
    fn scan(paths: Vec<PathBuf>, custom: bool) -> Self {
        let mut catalog = Self::default();
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for path in paths {
            let files = match path.read_dir() {
                Ok(files) => files,
                Err(e) if !custom && e.kind() == ErrorKind::NotFound => {
                    catalog.missing.push(path);
                    continue;
                }
                Err(e) => {
                    catalog.errors.push(format!("{} · {e}", path.display()));
                    continue;
                }
            };
            // The launcher's configured executable and the installer often
            // point at the same directory. Retain the original display path.
            if !seen.insert(path.canonicalize().unwrap_or_else(|_| path.clone())) {
                continue;
            }
            catalog.folders.push(path);
            for entry in files {
                let Ok(entry) = entry else {
                    catalog.skipped += 1;
                    continue;
                };
                let path = entry.path();
                if !path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("sav") || ext.eq_ignore_ascii_case("bin")
                }) {
                    continue;
                }
                match entry.file_type() {
                    Ok(kind) if !kind.is_file() => continue,
                    Err(_) => catalog.skipped += 1,
                    Ok(_) => match Save::inspect(path) {
                        Ok(save) => {
                            let modified = entry.metadata().and_then(|m| m.modified()).ok();
                            entries.push((save, modified));
                        }
                        Err(_) => catalog.skipped += 1,
                    },
                }
            }
        }
        // Migrations preserve the game timestamp. Use the file modification
        // time to keep new copies ahead of the originals in a tie.
        entries.sort_unstable_by(|(a, ma), (b, mb)| {
            b.head
                .timestamp
                .cmp(&a.head.timestamp)
                .then_with(|| mb.cmp(ma))
                .then_with(|| a.path.cmp(&b.path))
        });
        catalog.saves = entries.into_iter().map(|(s, _)| s).collect();
        catalog
    }

    pub fn matching(
        &self,
        filter: Option<Version>,
        reference: Option<(&Save, Version)>,
    ) -> Vec<&Save> {
        self.saves
            .iter()
            .filter(|save| match reference {
                Some((src, target)) => {
                    save.version == target && check_reference(&src.head, target, &save.head).is_ok()
                }
                None => filter.is_none_or(|v| v == save.version),
            })
            .collect()
    }
}

#[derive(Default)]
pub struct Library {
    pub catalog: Catalog,
    pub custom: Option<PathBuf>,
    pub filter: Option<Version>,
    pub notice: Option<String>,
    worker: Option<Receiver<Catalog>>,
}

impl Library {
    pub fn new() -> Self {
        let mut library = Self::default();
        match locations::remembered() {
            Ok(path) => library.custom = path,
            Err(e) => library.notice = Some(format!("{e:#}")),
        }
        library
    }

    pub fn folder(&self) -> Option<&Path> {
        self.catalog.folders.first().map(PathBuf::as_path)
    }

    pub fn set_folder(&mut self, ctx: &Context, path: Option<PathBuf>) {
        self.notice = locations::remember(path.as_deref())
            .err()
            .map(|e| format!("{e:#}"));
        self.custom = path;
        self.filter = None;
        self.catalog = Catalog::default();
        self.refresh(ctx);
    }

    pub fn scanning(&self) -> bool {
        self.worker.is_some()
    }

    pub fn refresh(&mut self, ctx: &Context) {
        let custom = self.custom.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        // Replacing the receiver prevents a previous directory's result
        // from appearing after the user has selected a different one.
        self.worker = None;
        match std::thread::Builder::new()
            .name("save-library".into())
            .spawn(move || {
                let catalog = match custom {
                    Some(path) => Catalog::scan(vec![locations::save_dir(&path)], true),
                    None => Catalog::scan(locations::candidates(), false),
                };
                let _ = tx.send(catalog);
                ctx.request_repaint();
            }) {
            Ok(_) => self.worker = Some(rx),
            Err(e) => self.catalog.errors = vec![t!("errors.scan_start", error = e).into_owned()],
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        let Some(worker) = &self.worker else { return };
        match worker.try_recv() {
            Ok(catalog) => self.catalog = catalog,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(160));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.catalog.errors = vec![t!("errors.scan_interrupted").into_owned()];
            }
        }
        self.worker = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::ZlibDecoder;
    use std::fs;
    use std::io::Read;

    fn sample(name: &str, timestamp: u64) -> Vec<u8> {
        let f = fs::File::open(format!("tests/fixtures/{name}.sav.zlib")).unwrap();
        let mut bytes = Vec::new();
        ZlibDecoder::new(f).read_to_end(&mut bytes).unwrap();
        let offset = vera20k_migrate::header(&bytes).unwrap().rules_offset + 16;
        bytes[offset..offset + 8].copy_from_slice(&timestamp.to_le_bytes());
        bytes
    }

    #[test]
    fn scans_once_without_recursion_and_filters_by_header() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let other = root.join("another game");
        fs::create_dir_all(&other)?;
        let old = sample("v0.4.0", 50);
        let new = sample("kratos-aircraft-pitch", 10);
        fs::write(root.join("0.5.1.SAV"), &old)?;
        fs::write(root.join("other.Bin"), &new)?;
        fs::write(root.join("other.sav.bak"), &new)?;
        fs::write(root.join("bad.sav"), [])?;
        fs::write(root.join("unknown.sav"), {
            let mut unknown = new.clone();
            unknown[12..16].fill(0);
            unknown
        })?;
        fs::create_dir(root.join("backups.bin"))?;
        fs::write(root.join("backups.bin/ignore.sav"), &old)?;
        fs::write(other.join("other.Bin"), &new)?;

        let catalog = Catalog::scan(
            vec![root.into(), root.join("."), other, root.join("missing")],
            false,
        );
        assert!(catalog.errors.is_empty());
        assert_eq!(catalog.missing, [root.join("missing")]);
        assert_eq!(catalog.folders.len(), 2);
        assert_eq!(catalog.skipped, 2);
        assert_eq!(catalog.saves.len(), 3);
        assert_eq!(catalog.saves[0].version, Version::FIRST);
        assert_eq!(catalog.matching(Some(Version::LAST), None).len(), 2);
        let mut src = catalog.saves[1].clone();
        assert_eq!(
            catalog
                .matching(Some(Version::LAST), Some((&src, Version::FIRST)))
                .len(),
            1
        );
        src.head.map_hash ^= 1;
        assert!(
            catalog
                .matching(None, Some((&src, Version::FIRST)))
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn missing_custom_directory_is_reported_and_never_created() {
        let tmp = tempfile::tempdir().unwrap();
        let absent = tmp.path().join("saves");
        let catalog = Catalog::scan(vec![absent.clone()], true);
        assert!(catalog.saves.is_empty() && !catalog.errors.is_empty());
        assert!(!absent.exists());
    }
}

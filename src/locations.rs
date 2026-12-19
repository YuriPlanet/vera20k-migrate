//! Locate likely game working directories without scanning drives.
use std::env;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rust_i18n::t;

fn absolute_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn data_home() -> Option<PathBuf> {
    if cfg!(windows) {
        absolute_env("APPDATA")
            .or_else(|| absolute_env("USERPROFILE").map(|p| p.join("AppData/Roaming")))
    } else if cfg!(target_os = "macos") {
        Some(absolute_env("HOME")?.join("Library/Application Support"))
    } else {
        absolute_env("XDG_DATA_HOME")
            .or_else(|| absolute_env("HOME").map(|p| p.join(".local/share")))
    }
}

fn local_home() -> Option<PathBuf> {
    if cfg!(windows) {
        absolute_env("LOCALAPPDATA")
            .or_else(|| absolute_env("USERPROFILE").map(|p| p.join("AppData/Local")))
    } else {
        data_home()
    }
}

fn config_home() -> Option<PathBuf> {
    if cfg!(any(windows, target_os = "macos")) {
        data_home()
    } else {
        absolute_env("XDG_CONFIG_HOME").or_else(|| absolute_env("HOME").map(|p| p.join(".config")))
    }
}

fn launcher_root(config: &Path) -> Option<PathBuf> {
    const LIMIT: u64 = 1024 * 1024;
    let file = fs::File::open(config).ok()?;
    let mut bytes = Vec::new();
    if file.take(LIMIT + 1).read_to_end(&mut bytes).ok()? as u64 > LIMIT {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let exe = json.get("executable")?.as_str()?;
    if exe.contains('\0') || !Path::new(exe).is_absolute() {
        return None;
    }
    Path::new(exe).parent().map(Path::to_owned)
}

#[cfg(windows)]
fn installer_root() -> Option<PathBuf> {
    // The per-user Inno Setup AppId is fixed in .github/release/windows/vera20k.iss.
    let key = windows_registry::CURRENT_USER
        .open(concat!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\",
            "{9C9BFC32-A7B8-48ED-A428-72333354BDDB}_is1"
        ))
        .ok()?;
    ["Inno Setup: App Path", "InstallLocation"]
        .into_iter()
        .filter_map(|name| key.get_string(name).ok().map(PathBuf::from))
        .find(|path| path.is_absolute())
}

/// The launcher starts the game in its persistent "play" directory.
/// Return paths even before the player has created their first save.
pub fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut add = |root: &Path| {
        let path: PathBuf = root.join("saves").components().collect();
        if path.is_absolute() && !paths.contains(&path) {
            paths.push(path);
        }
    };
    if let Some(data) = data_home() {
        add(&data.join("com.vera20k.launcher/play"));
    }
    if let Some(config) = config_home()
        && let Some(root) = launcher_root(&config.join("com.vera20k.launcher/launcher.json"))
    {
        add(&root);
    }
    #[cfg(windows)]
    if let Some(root) = installer_root() {
        add(&root);
    }
    if let Some(home) = local_home() {
        if cfg!(windows) {
            add(&home.join("Programs/VERA20K"));
        }
        add(&home.join("VERA20k"));
    }
    if let Ok(cwd) = env::current_dir() {
        add(&cwd);
    }
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        add(parent);
    }
    paths
}

/// Keep the game-specific part visible even under long user profile paths.
pub fn directory_label(path: &Path) -> String {
    let homes: &[(&str, &str)] = if cfg!(windows) {
        &[("APPDATA", "%APPDATA%"), ("LOCALAPPDATA", "%LOCALAPPDATA%")]
    } else {
        &[("HOME", "~")]
    };
    for &(name, short) in homes {
        if let Some(root) = absolute_env(name)
            && let Ok(relative) = path.strip_prefix(root)
        {
            return Path::new(short).join(relative).display().to_string();
        }
    }
    path.display().to_string()
}

fn loose_save(file: &Path) -> bool {
    let Some(ext) = file.extension() else {
        return false;
    };
    if ext.eq_ignore_ascii_case("sav") {
        return file.is_file();
    }
    // Install folders also contain unrelated .bin files.
    let mut magic = [0; 8];
    ext.eq_ignore_ascii_case("bin")
        && file.is_file()
        && fs::File::open(file)
            .and_then(|mut f| f.read_exact(&mut magic))
            .is_ok()
        && &magic == b"VERA20K\0"
}

/// A manually picked folder may be the game root or an archive of loose saves.
pub fn save_dir(path: &Path) -> PathBuf {
    let nested = path.join("saves");
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("saves"))
        || !nested.is_dir()
    {
        return path.to_owned();
    }
    if let Ok(entries) = path.read_dir()
        && entries.flatten().any(|e| loose_save(&e.path()))
    {
        return path.to_owned();
    }
    nested
}

pub fn settings_dir() -> Result<PathBuf> {
    let root = if cfg!(windows) {
        local_home()
    } else {
        config_home()
    };
    Ok(root
        .with_context(|| t!("settings.no_home"))?
        .join("vera20k-migrate"))
}

pub fn remembered() -> Result<Option<PathBuf>> {
    read_path(&settings_dir()?.join("save-dir.txt")).with_context(|| t!("settings.read_folder"))
}

pub fn remember(path: Option<&Path>) -> Result<()> {
    store_path(&settings_dir()?.join("save-dir.txt"), path)
        .with_context(|| t!("settings.store_folder"))
}

fn read_path(file: &Path) -> Result<Option<PathBuf>> {
    match fs::read_to_string(file) {
        Ok(text) => {
            let path = PathBuf::from(text);
            ensure!(path.is_absolute(), t!("settings.invalid_folder"));
            Ok(Some(path))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn store_path(file: &Path, path: Option<&Path>) -> Result<()> {
    let Some(path) = path else {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    };
    ensure!(path.is_absolute(), t!("settings.absolute"));
    let text = path.to_str().with_context(|| t!("settings.encoding"))?;
    write_setting(file, text)
}

pub fn write_setting(file: &Path, text: &str) -> Result<()> {
    let dir = file.parent().with_context(|| t!("settings.no_home"))?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_are_unique_absolute_save_folders() {
        let dirs = candidates();
        assert!(dirs.contains(&env::current_dir().unwrap().join("saves")));
        for (index, dir) in dirs.iter().enumerate() {
            assert!(dir.is_absolute() && dir.ends_with("saves"));
            assert!(!dirs[..index].contains(dir));
        }
    }

    #[test]
    fn launcher_config_only_accepts_an_absolute_executable_path() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let config = tmp.path().join("launcher.json");
        assert_eq!(launcher_root(&config), None);
        let root = tmp.path().join("游戏 目录");
        let value =
            serde_json::json!({ "executable": root.join("vera20k.exe"), "retail": tmp.path() });
        fs::write(&config, value.to_string())?;
        assert_eq!(launcher_root(&config), Some(root));
        for invalid in [
            "{",
            r#"{"executable":null}"#,
            r#"{"executable":"relative/game"}"#,
        ] {
            fs::write(&config, invalid)?;
            assert_eq!(launcher_root(&config), None);
        }
        fs::write(&config, format!("{value}{}", " ".repeat(1024 * 1024)))?;
        assert_eq!(launcher_root(&config), None);
        Ok(())
    }

    #[test]
    fn accept_game_root_and_explicit_save_folders() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        assert_eq!(save_dir(root), root);
        let nested = root.join("saves");
        fs::create_dir_all(nested.join("saves"))?;
        fs::create_dir(root.join("folder.sav"))?;
        fs::write(root.join("data.bin"), b"installation files")?;
        assert_eq!(save_dir(root), nested);
        assert_eq!(save_dir(&nested), nested);
        for name in ["save_tick2.bin", "存档.SAV"] {
            let file = root.join(name);
            fs::write(&file, b"VERA20K\0")?;
            assert_eq!(save_dir(root), root);
            fs::remove_file(file)?;
        }
        Ok(())
    }

    #[test]
    fn replace_and_forget_a_custom_directory() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("settings/save-dir.txt");
        assert_eq!(read_path(&file)?, None);
        for folder in ["游戏 目录", "移动硬盘"] {
            let path = tmp.path().join(folder);
            store_path(&file, Some(&path))?;
            assert!(store_path(&file, Some(Path::new("relative"))).is_err());
            assert_eq!(read_path(&file)?, Some(path));
        }
        store_path(&file, None)?;
        store_path(&file, None)?;
        assert_eq!(read_path(&file)?, None);
        fs::write(&file, "../saves")?;
        assert!(read_path(&file).is_err());
        Ok(())
    }
}

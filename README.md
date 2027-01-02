# VERA 20K Save Migrator

**English** · [简体中文](README.zh-CN.md)

Migrate saves between any two VERA 20K desktop releases from **0.4.0 to 0.5.5**. The app works offline and saves the result as a new file.

![Save Migrator](docs/preview-en.png)

## Download

On [GitHub Releases](https://github.com/YuriPlanet/vera20k-migrate/releases), choose `x64` for Intel or AMD processors, or `arm64` for Apple silicon and other ARM64 processors.

| Platform | Filename suffix | Run after extracting |
| --- | --- | --- |
| Windows | `windows-*.zip` | `vera20k-migrate.exe` |
| macOS | `macos-*.zip` | `VERA 20K Save Migrator.app` |
| Linux | `linux-*.tar.gz` | `./vera20k-migrate` |

## Migrate a save

1. Choose a recent save, filter by version under **Saves**, or drop a `.sav` or `.bin` file into the window.
2. Select the **Target version**. For migrations to **0.4.0 or 0.4.1**, click **Choose reference** and select a save created in the target version with the same map, mods and rules.
3. Check the output path and click **Migrate**. Load the new file in the target game with the original map and mods.

If your saves are missing, drop the game folder into the window or use **Saves → Choose folder**. Press `F5` to refresh or select **Auto-detect** to resume automatic discovery.

**Keep the original save.** Downgrading can discard data that the older version cannot use. Upgrading again cannot restore it.

Before downgrading from 0.5.5, have players take back any seats under computer control. Let pending `HandOver` and `Presence` commands finish, then save again.

If a downgrade to 0.5.3 or earlier stops at `ModuleSource.ModLayer`, the save references a stacked mod layer or a message for that layer. Load the original save in its source version with the same mods.

## Build and test

Requires Rust 1.95 or later.

```sh
cargo build --release --locked
cargo test --locked
```

[Save format](docs/FORMAT.md) · [Release workflow](.github/workflows/release.yml) · [GPLv3](LICENSE) · [Credits](docs/FORMAT.md#来源与许可)

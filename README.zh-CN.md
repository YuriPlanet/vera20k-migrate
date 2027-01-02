# VERA 20K 存档迁移助手

[English](README.md) · **简体中文**

支持 VERA 20K 桌面正式版 **0.4.0 至 0.5.5** 任意版本间的存档升级和降级。全程离线处理，结果另存为新文件。

![存档迁移助手](docs/preview.png)

## 下载

在 [GitHub Releases](https://github.com/YuriPlanet/vera20k-migrate/releases) 下载对应版本。英特尔或 AMD 处理器选择 `x64`，苹果芯片或其他 64 位 ARM 处理器选择 `arm64`。

| 平台 | 文件名后缀 | 解压后运行 |
| --- | --- | --- |
| Windows | `windows-*.zip` | `vera20k-migrate.exe` |
| macOS | `macos-*.zip` | `VERA 20K Save Migrator.app` |
| Linux | `linux-*.tar.gz` | `./vera20k-migrate` |

## 迁移存档

1. 从[存档列表](docs/library.png)选择存档，或直接拖入 `.sav` 或 `.bin` 文件。
2. 选择**目标版本**。迁移到 **0.4.0 或 0.4.1** 时，先在目标版本中用相同的地图、模组和规则保存一局，再将其选为参考存档。
3. 确认输出路径，点击**开始迁移**。在目标版本中使用原来的地图和模组读取新存档。

找不到存档时，拖入游戏目录或点击 **存档列表 → 选择目录**。按 `F5` 刷新，点击**恢复自动**可清除自定义目录设置。

**请保留原存档。** 降级可能丢失旧版不支持的数据，再次升级也无法恢复。

从 0.5.5 降级前，请让玩家收回电脑代管的席位，等排队的 `HandOver` 和 `Presence` 指令执行完毕后再存档。

如果降级到 0.5.3 或更早版本时提示 `ModuleSource.ModLayer`，说明存档中仍有旧版无法识别的叠加模组或相关消息。请使用原版本和原有模组读取原存档。

## 构建与测试

需要 Rust 1.95 或更高版本。

```sh
cargo build --release --locked
cargo test --locked
```

[存档格式](docs/FORMAT.md) · [发布流程](.github/workflows/release.yml) · [GPLv3](LICENSE) · [来源与许可](docs/FORMAT.md#来源与许可)

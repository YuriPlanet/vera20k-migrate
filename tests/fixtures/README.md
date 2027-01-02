# 存档测试样本

样本来自 [VERA 20K 0.5.5 的测试目录](https://github.com/YuriPlanet/vera20k/tree/47d10a14c04746fc26b6b0786b43d6d20e329e82/tools/save_compatibility/fixtures)，已与上游 `SHA256SUMS` 核对。

`*.sav.zlib` 保存原始样本，`*.golden.zlib` 保存由 0.5.5 引擎转换并通过 `GameSnapshot::load_with_resources` 验证的字节。两种文件都使用 Python 的 `zlib.compress(data, 9)` 压缩整个文件以节省仓库空间。游戏内的可选压缩只处理正文，测试会单独构建这种格式。

`tests/matrix.rs` 的 `SAMPLES` 按版本顺序为每个布局选取一份使用同一地图的存档。部分样本来自写出相同布局的开发提交，版本判断使用布局号。单位、光效、动画序列样本另测，以保留各自不同的地图摘要。

0.5.2 使用 `E6BC4DF9.sav`。测试在内存中替换该样本的选择优先级、额外阵营计数和排队指令，并向 `v0.4.9-units.sav` 的第二张状态表插入炸弹，覆盖非空值和跨表迁移。

0.5.3 使用 `8FD1415D.sav`。测试会对照 0.5.2 样本检查默认值，并替换排队指令来覆盖运输机配载和草稿。

0.5.4 使用 `BCC82534.sav`。测试对照 0.5.3 样本检查冰面炸弹、阵营权限和多模组消息的转换，并在不同的 INI 中插入同名节，检查离线对局规则摘要的保留条件。

0.5.5 使用 `B43DEA87.sav`。测试检查文件头中的构建版本、电脑接管状态与排队指令、武器扩展和激光轨迹，并将四份旧版样本的升级结果与 0.5.5 引擎的输出逐字节比对。

## 重新生成

运行 `cargo test --test matrix` 可直接使用仓库中的样本。若要重建预期输出，在引擎仓库检出提交 `47d10a14c04746fc26b6b0786b43d6d20e329e82`，在 `src/sim/snapshot_crate/Cargo.toml` 文件末尾添加以下配置。

```toml
[[bin]]
name = "fixture-upgrade"
path = "fixture_upgrade.rs"
```

在同一目录创建 `fixture_upgrade.rs`。

```rust
use vera20k_sim_snapshot::sim::snapshot::{GameSnapshot, migration, storage};

fn main() {
    std::thread::Builder::new().stack_size(32 * 1024 * 1024).spawn(|| {
        for name in std::env::args().skip(1) {
            let bytes = storage::decode(&std::fs::read(&name).unwrap()).unwrap();
            let h = GameSnapshot::read_metadata(&bytes).unwrap();
            let result = migration::migrate_named(bytes, &h.description).unwrap();
            GameSnapshot::load_with_resources(&result).unwrap();
            std::fs::write(format!("{name}.converted"), result).unwrap();
        }
    }).unwrap().join().unwrap();
}
```

在引擎根目录运行以下命令。

```sh
cargo run --locked -p vera20k-sim-snapshot --bin fixture-upgrade -- tools/save_compatibility/fixtures/v0.4.0-alpha.sav tools/save_compatibility/fixtures/v0.4.0-sequence.sav tools/save_compatibility/fixtures/v0.4.9-units.sav tools/save_compatibility/fixtures/classified-cameos.sav
```

在迁移工具根目录用 Python 执行以下代码，按当前文件名重新打包。将变量 `engine` 指向刚才使用的独立引擎检出。

```python
import hashlib
from pathlib import Path
import zlib

engine = Path("../vera20k")
source = engine / "tools/save_compatibility/fixtures"
sums = dict(reversed(line.split()) for line in (source / "SHA256SUMS").read_text().splitlines())
for out in Path("tests/fixtures").glob("*.zlib"):
    file = out.stem.replace(".golden", ".sav.converted")
    data = (source / file).read_bytes()
    if file.endswith(".sav"):
        assert hashlib.sha256(data).hexdigest() == sums[file]
    out.write_bytes(zlib.compress(data, 9))
```

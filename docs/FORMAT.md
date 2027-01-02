# 维护存档格式

工具依据文件头中的布局编号识别桌面正式版，支持范围从 0.4.0 开始。编译时会嵌入 `schemas/` 下的三份文本，日常构建、迁移和测试都可以独立于游戏源码进行。只有更新布局和复核测试样本时才需要上游仓库。

## 文件和职责

| 文件 | 用途 |
| --- | --- |
| [src/releases.rs](../src/releases.rs) 和 [src/version.rs](../src/version.rs) | 按发布时间登记版本和布局编号，定义压缩、规则摘要、单位状态表等格式分界点。 |
| [schemas/snapshot.txt](../schemas/snapshot.txt) | 上游 `GameSnapshot` 的完整类型描述。字段与枚举变体的顺序决定读写顺序。 |
| [schemas/changes.txt](../schemas/changes.txt) | 从上游布局历史生成，记录各字段和枚举变体首次进入正式版的版本。 |
| [schemas/supplement.txt](../schemas/supplement.txt) | 与历次发布源码逐项核对后，补充上游历史未登记的差异。0.5.3 已补录此前的全部条目，此表暂为空。 |
| [src/schema.rs](../src/schema.rs) | 合并上述描述和版本信息，解析类型、字段及缺省字节。 |
| [src/wire.rs](../src/wire.rs) | 遍历正文，处理增删字段、枚举转换、状态搬移和字段宽度变化。 |
| [src/storage.rs](../src/storage.rs) 和 [src/lib.rs](../src/lib.rs) | 处理文件头、压缩、参考存档、输出复查和文件写入。 |

两份变更表均以空格分隔。每行依次写首次出现的版本、类型名、字段名和可选的十六进制缺省字节。枚举变体在名称前加 `@`。下面三行分别展示普通字段、枚举变体和带缺省字节的字段。

```text
0.4.1 AlphaShape anim_listener
0.4.5 WeaponSlot @BunkerAir
0.4.8 Seldom auto_death_timer ffffffff00000000
```

省略缺省字节时，按照目标类型的结构写零值。计时器示例写入小端的 `-1i32` 和 `0i32`，表示尚未启动。未登记的成员按 0.4.0 已存在处理，但仍受外层字段的版本限制。两张表不能重复登记同一成员。

## 复现 0.5.5 的布局

本节命令从迁移工具仓库根目录运行。假设 `../vera20k` 是包含上游提交 `47d10a14c04746fc26b6b0786b43d6d20e329e82` 的 Git 仓库。可用以下命令在独立目录检出该版本，保留原仓库的工作区。

```sh
git clone --local --no-checkout ../vera20k target/format-engine
git -C target/format-engine checkout --detach 47d10a14c04746fc26b6b0786b43d6d20e329e82
```

在仓库根目录用 Python 3 执行以下代码。使用字节流接收上游 `src/bin/snapshot-layout.rs` 的标准输出，避免终端改变编码和换行。上游 `src/sim/snapshot.rs` 中的 `layout_id` 对描述的原始字节计算 SHA-256，将前四个字节按小端整数读取并置最高位。0.5.5 的结果是 `0xB43DEA87`。

```python
from hashlib import sha256
from pathlib import Path
from subprocess import check_output

def describe(*args):
    return check_output(
        ["cargo", "run", "--locked", "-p", "vera20k-core", "--no-default-features",
         "--bin", "snapshot-layout", "--", *args],
        cwd="target/format-engine",
    )

data = describe("--describe")
layout = int.from_bytes(sha256(data).digest()[:4], "little") | 0x80000000
assert layout == int(describe()) == 0xB43DEA87
Path("schemas/snapshot.txt").write_bytes(data)
```

[tools/changes.py](../tools/changes.py) 通过 `git show` 从指定提交的 `src/sim/snapshot/migration/history.rs` 提取布局表和祖先遍历函数，从 `src/sim/snapshot/migration.rs` 提取 Kratos 和 Phobos 的缺省字节，再和 [tools/changes.rs](../tools/changes.rs) 一起用 `rustc` 编译运行。它只统计各正式版继承的变化，排除尚未合并的分支。如果只想复核现有变更表，可直接运行第二条命令。

```sh
python tools/changes.py ../vera20k
python tools/changes.py ../vera20k --check
```

## 接入下一版

1. 核对正式版标签对应的提交，在独立检出中运行上面的布局导出代码，将断言中的编号换成该版本原生存档偏移 `12..16` 的小端 `u32`。检查文件魔数、封装版本和规则兼容标记是否仍匹配。如果两个版本共用编号，文件头只能确定布局，需检查两者的存档语义是否也相同。
2. 更新 `tools/changes.py` 中的 `REVISION`，向 `src/releases.rs` 的 `RELEASES` 追加版本，再生成变更表。保留旧版条目。若生成器报告字段移除或默认值冲突，先查清历史分支和版本差异，再扩展转换逻辑。
3. 比较新旧类型描述，并检查自定义序列化、枚举顺序和标志位的含义。对上游历史漏记的新增成员，核对实际发布版本和默认值后写入 `supplement.txt`。若上游已补录，移除对应补充项。字段重排、已有类型变宽、枚举中间插入变体等情况需要在 `wire.rs` 显式处理。
4. 按[样本说明](../tests/fixtures/README.md)加入新版本的真实写入样本，更新 [tests/matrix.rs](../tests/matrix.rs) 中的 `SAMPLES`。为有变化的可选字段和集合分别准备空值、非空值，覆盖升级、降级和不兼容状态。运行 `cargo test --locked`。
5. 用对应目标版本的 `GameSnapshot::load_with_resources` 验证解压后的迁移结果。对于依赖地图、模组或规则的场景，再用匹配的游戏资源实际读档并推进模拟。单靠结构解析无法验证这些资源。

## 需要单独核对的兼容边界

- 封装版本 2 的前 16 字节依次为 `VERA20K\0`、封装版本和布局编号。0.4.4 起可在明文头后写入 `VERAZL1\0`、正文原始长度（小端 `u64`）和 zlib 流。正文包含快照后的客户端附加数据。
- 迁移到 0.4.0 或 0.4.1 时，目标游戏会严格核对规则摘要。工具需要同版本、同地图、同模组的原生参考存档。工具能核对布局、地图摘要、参考正文和非零规则摘要，无法从文件头判断模组资源是否完全一致。0.4.2 起识别转换标记 `rules_hash = 0`。可对照各版本的 `src/app/persistence/resource_load.rs`。
- 0.4.6 将六种单位状态从 `GameEntity` 内的可选字段移至快照末尾的 `ManagerStores`，按稳定单位编号关联。同时建筑供电状态和工厂交付标志扩充了取值范围。上游历史将这些变化记为 `ManagerStores` 和 `Value`，生成器留给 `wire.rs` 处理。
- 0.5.1 引入宽覆盖物编号。降级时需同时核对 `OverlayCell.overlay_id_high` 和 `GeneralBuildingTypes.overlay_walls`，避免高位丢失后指向其他对象。上游以 `Widened` 标记墙体编号的宽度变化，由 `wire.rs` 处理。
- 0.5.2 的 `WeaponSlots.select_at_front` 在升级时填 `None`，沿用旧版选择顺序。`StoredPlanningState.extra_house_charges` 和 `Bomb.seen_by_extra` 初始为空，保留原有的 32 个阵营计数和 64 位可见性。额外计数必须非负，并去掉末尾的零。降级时丢弃扩展部分。跨越 0.4.6 时，炸弹行在单位字段和状态表之间搬移的同时也要转换字段。
- 0.5.2 增加了 `Command.SelectGesture`。固定 111 字节的 `CommandRecord` 也增加了扩展地图坐标（目标类型 `0x8B`）和编队批次（`0x37` 中的 `0x84`）。旧版无法执行这些指令，工具会拒绝降级。可在源版本完成或取消相应操作后重新存档。核对时参见上游 `src/sim/command.rs`、`src/sim/world/planning.rs` 和 `src/sim/planning_batch.rs`。
- 0.5.3 引入运输机配载、回放起点和多武器设置。升级时按引擎默认值写入空配载、空回放数据和未启用的多武器设置。降级时移除这些字段。若仍有运输机指令排队，工具会拒绝降级。指令可以是 `Command.DropshipLoadout` 或 `Command.DropshipDraft`，也可以是 `CommandRecord` 的操作码 `0x38` 或 `0x39`。
- 0.5.3 新增八种 `Stat` 修饰符。降级到 0.4.2 至 0.5.2 时，目标版本保留扩展模块但无法识别这些修饰符，工具遇到它们会拒绝降级。0.4.0 和 0.4.1 没有 `Simulation.ext_modules` 字段，降级时会连同修饰符一起移除整个字段。
- 0.5.4 扩展了指挥官的协同进攻、运输和前哨状态，新增冰面炸弹及弹丸的冰面目标。升级时这些状态为空或零，`HouseClaim.bot_policy` 默认为 `Compatibility`，`by_mod_layer` 为空。降级时移除这些新增字段。
- 0.5.4 的多模组来源 `ModuleSource.ModLayer` 无法映射到旧版。目标版本需要保留的字段中若有此来源，或排队的模块消息指向叠加层，工具会拒绝降级。`Command.ModuleMessage` 和操作码为 `0x34` 的 `CommandRecord` 都用 128 至 159 表示叠加层。
- 迁移到 0.5.4 及以后版本时，若 `ProcessedRulesLayers.ini` 包含 `VERA20K.MatchCheat.v1` 节（忽略 ASCII 大小写），则按引擎的 `migrate_named` 保留原规则摘要。引擎读档时仍会核对摘要和玩家席位。其他存档沿用普通转换标记。
- 0.5.5 在明文头的 `compatibility` 后增加 `build_version`，先写小端 `u64` 字节数，再写 UTF-8 文本。压缩标记跟在文本之后。布局编号仍决定读写格式。升级时按 `migrate_named` 写入目标版本号，降级到旧版时删除整个字段，同版复制保留原文。
- 0.5.5 在 `manager_stores` 之后、客户端附加数据之前保存 `saved_laser_trails`，旧存档升级时填 `None`。新增的 Kratos 附加效果和 Phobos 武器状态按引擎默认值填充，包括 1.0 倍属性系数和未指定武器的 `-1` 编号。降级时移除这些字段，并清除 `RulePolicy.flags` 中的 `VERA_PLAYER_HARVEST`（`1 << 35`）。升级不会改变原有采矿收益规则。
- 0.5.5 新增电脑代管。若 `HouseState.stand_in` 非空，直接删除会丢失玩家席位，工具会拒绝降级。排队的 `Command.HandOver` 和 `Command.Presence` 以及对应的 `CommandRecord` 操作码 `0x3A`、`0x3B` 也会阻止降级。

## 来源与许可

布局描述、历史表及测试样本来自 [YuriPlanet/vera20k](https://github.com/YuriPlanet/vera20k/tree/47d10a14c04746fc26b6b0786b43d6d20e329e82)。上游许可和附加条款见 [LICENSE-GPL](https://github.com/YuriPlanet/vera20k/blob/47d10a14c04746fc26b6b0786b43d6d20e329e82/LICENSE-GPL) 和 [LEGAL.md](https://github.com/YuriPlanet/vera20k/blob/47d10a14c04746fc26b6b0786b43d6d20e329e82/LEGAL.md)。

本项目按正式版整理上游变更历史，补充版本差异并实现双向转换。项目许可见 [LICENSE](../LICENSE)。

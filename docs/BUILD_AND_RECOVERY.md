# WWO 构建与恢复

[返回游戏介绍](../README.md) · [Rust 宿主](../rust/strategic-host/README.md) · [运行与迁移记录](RUST_HOST_RUNTIME_REVIEW.md)

## 构建与恢复

Windows x64 使用 Rust MSVC 工具链、MSVC C++ Build Tools 和 Windows SDK。正式构建由 [Main validation](../.github/workflows/main-validation.yml) 执行。本机在固定工作树运行 `./rust/strategic-host/tools/wwo-cargo.ps1 check --bin wwo-map-lab`，也可调用 `build`、`test` 或 `run`。入口复用同一个 Cargo target，串行构建。超限时回收对应配置的工程产物，保留共享依赖。dev/test 关闭调试信息、PDB 和增量编译。需要调试器时加 `-DebugSymbols`，使用独立的 `dev-debug` 配置目录。

需要重建 Windows 正式二进制时，在仓库根目录运行以下命令。

```powershell
cargo build --release --locked --manifest-path rust/strategic-host/Cargo.toml --bin wwo-map-lab --bin wwo-formal-state
```

将阶段资源恢复到新构建 EXE 旁的 `data/`。在仓库根目录用以下命令打包人口数据，指定 EXE 旁的 `data` 或游戏 `--data` 指定的运行目录。

```powershell
./rust/strategic-host/tools/package_population.ps1 -DataDirectory <运行目录>
```

独立恢复用 `wwo-map-lab.exe --play --data <运行目录>` 启动。Windows 游戏按 `--data`、`%LOCALAPPDATA%\WWO-Rust-Candidate\runtime.json` 的 `data_directory`、`WWO_DATA_DIR`、EXE 同级 `data/` 的顺序选择。无 `--data` 时，配置文件存在但无效会报错。配置中的路径须为绝对路径。双击时若设置了 `program_directory`，当前 EXE 须是该目录的 `wwo-map-lab.exe`。状态工具使用 `WWO_DATA_DIR` 或 EXE 同级 `data/`。

共享本地构建命令默认使用固定工作树的 `data/`。人口清单 `data/historical_population_1900/runtime-manifest.json` 声明新开局版本、市场校准版本和各版所需文件。生成新版人口资料时同步更新清单，旧存档按保存的版本读取对应文件。版本化开局数据和 F7 参考表均随人口包离线使用。

[Rust Windows 阶段资源包](https://github.com/ryoumiyahayato/wwo/releases/tag/rust-native-windows-20261115) 保存实跑的预览 EXE、运行数据、压缩地貌和训练高程。Release 标签固定阶段源码版本。附件说明登记来源、恢复目录及回读状态。

- 基础预览解开运行 TAR 到空目录，启动 `WWO-Country-Records.exe`。
- Z7 候选再解开 Z0–Z6 TAR 到同一目录，将 `7.qpk` 放入 `data/worldcrs84quad-15s-v2/`，运行随包 `Play-WWO-WorldCRS84Quad-Compact.cmd`。地图画面验收使用 [全球地貌验收规程](../rust/strategic-host/README.md#全球地图验收)。
- 正式地图按 [水文资源恢复步骤](../rust/strategic-host/README.md#正式水文资源) 装入同一 `data/`。
- 历史 Godot 资源按 [R57 归档与恢复清单](archive/main-wwo-r57-g21-20261024/inventory.json) 及 [恢复工具](../tools/archive/restore_main_resources.py) 处理。

### 全球玩法二级政区

从私有草稿归档下载 `global-admin2-1900-political-blocks.zip`。使用正式区域底座恢复新版目录和 WCM 政治块。在已有行政增量的安装中，第二条命令的输入改用备份的 `regional-2026-11-14-pre-administrative`，输出指向新的数据目录。

```powershell
gh release download wwo-global-admin2-1900-20261129 --repo ryoumiyahayato/wwo --pattern global-admin2-1900-political-blocks.zip --dir "$assets"
python rust/strategic-host/tools/package_map_release.py "$data/maps/regional-2026-11-14" "$data" --install-admin-delta "$assets/global-admin2-1900-political-blocks.zip"
```

### #297 R8 地图候选

在独立 `data/` 恢复正式界面、旗纹、人口和水文资源。区域底座为未装行政增量的 `data/maps/regional-2026-11-14/`，来自上面的基础运行 TAR。可复用正式恢复点已恢复的地图和界面，人口使用当前源码打包的版本。[正式恢复点](https://github.com/ryoumiyahayato/wwo/releases/tag/wwo-rust-archive-20261124-97ebaf1003)

1. 用现有安装入口应用行政政治块增量。从仓库根目录运行下列命令。`$data` 和 `$assets` 分别指向恢复的 `data/` 和下载目录。安装会重组 WCM 并将原底座保存在 `data/maps/regional-2026-11-14-pre-administrative/`。[行政 ZIP](https://github.com/ryoumiyahayato/wwo/releases/assets/804904561)

   ```powershell
   python rust/strategic-host/tools/package_map_release.py "$data/maps/regional-2026-11-14" "$data" --install-admin-delta "$assets/batch6-admin-1900-political-blocks.zip"
   ```

2. 将城市 R3 底包、R6、R7 和 R8 依序解到同一 `data/`。逐次覆盖 `city-models/catalogue.json` 与 ZIP 内的同名文件。R6 目录仍引用 R3 中的 519 个伦敦和巴黎页，复用已安装的 R5 时可直接从 R6 开始。城市包沿用现有 QWG。[R3](https://github.com/ryoumiyahayato/wwo/releases/assets/804376939) · [R6](https://github.com/ryoumiyahayato/wwo/releases/assets/804835347) · [R7](https://github.com/ryoumiyahayato/wwo/releases/assets/805186299) · [R8](https://github.com/ryoumiyahayato/wwo/releases/assets/805267689)
3. 将旧近景材质 `terrain-detail-v1.qdt` 放到 `data/worldcrs84quad-15s-v2-hydrology/`。普通入口自动读取。缺失时地貌回退，F10 报资源缺失。[QDT 原件](https://github.com/ryoumiyahayato/wwo/releases/assets/757980970)
4. 用 #297 对应的 `wwo-map-lab.exe --play --data <运行目录>` 启动，指向装好资源的 `data/`。

### #298 第七批城市资源

本批使用 `1900-opening-v1` 冻结名录的第七批 38 城。R9 程序页共有 8,818 个 WCB 分片和 5,899,150 条建筑放置记录。恢复沿用 #297 R8 的区域底座、地貌和水文资源。

1. 按 [#297 R8 地图候选](#297-r8-地图候选) 将基础资源恢复到独立 `data/`。
2. 将 `issue298-batch7-city-runtime-delta.zip`（74,800,911 字节）解到同一 `data/`。覆盖 `city-models/catalogue.json`，保留底包中其余文件。增量含全部目录条目、本批生成和旧城交接所需的 WCB 与规划文件。`legacy_source` 继续指向底包中的旧城原件，供后续重建使用。[第七批运行增量](https://github.com/ryoumiyahayato/wwo/releases/assets/805506108)
3. 用 #298 对应的 `wwo-map-lab.exe --play --data <已恢复的 data 目录>` 启动。

### #299 第八批城市资源

本批使用 `1900-opening-v1` 冻结名录的第八批 99 城。R10 程序页共有 7,533 个 WCB 分片和 4,548,315 条建筑放置记录。

1. 按 [#298 第七批城市资源](#298-第七批城市资源) 将 R9 安装到独立 `data/`。
2. 将 `issue299-batch8-city-runtime-delta.zip`（54,569,521 字节）解到同一 `data/`。覆盖 `city-models/catalogue.json`，保留底包中的文件。合并目录继续引用 R9 及其底包中的页和规划文件。[第八批运行增量](https://github.com/ryoumiyahayato/wwo/releases/assets/805527447)
3. 用 `wwo-map-lab.exe --play --data <已恢复的 data 目录>` 启动。

### #300 第九批城市资源

本批使用 `1900-opening-v1` 冻结名录的第九批 163 城。R11 程序页共有 6,265 个 WCB 分片和 3,187,829 条建筑放置记录。合并目录覆盖冻结名录的 300 城。

1. 按 [#299 第八批城市资源](#299-第八批城市资源) 将 R10 安装到独立 `data/`。
2. 将 `issue300-batch9-city-runtime-delta.zip`（39,204,559 字节）解到同一 `data/`。覆盖 `city-models/catalogue.json`，保留底包中的文件。合并目录继续引用 R10 及其底包中的页和规划文件。[第九批运行增量](https://github.com/ryoumiyahayato/wwo/releases/assets/805548932)
3. 用 `wwo-map-lab.exe --play --data <已恢复的 data 目录>` 启动。

### R12/R13 城市交通运行资源

本批按 `1900-opening-v1` 冻结名录重建 45 城。柏林和马赛使用 R13，其余 43 城使用 R12。增量含 5,908 个新生成 WCB、4,256,987 条建筑放置记录、62 个旧城交接 WCB 和 45 份规划。完整目录覆盖 300 城。规划保留交通参照的来源和坐标角色，按可建地块模拟站前场地、工场、临水仓储和接入道路。

1. 按 [#300 第九批城市资源](#300-第九批城市资源) 将 R11 恢复到独立 `data/`。
2. 将 `city-transport-runtime-r12-r13.zip`（56,942,024 字节）解到同一 `data/`。用包内 `city-models/catalogue.json` 作为完整索引。索引继续引用 R11 的城市页、规划和 `legacy_source` 原件。[城市交通运行增量](https://github.com/ryoumiyahayato/wwo/releases/assets/805721484)
3. 用 `wwo-map-lab.exe --play --data <已恢复的 data 目录>` 启动。

## 恢复 R68 源码

在现有仓库旁恢复归档工作树。

```powershell
git fetch origin tag archive/godot-r68-source-20261120
git worktree add --detach ../wwo-r68-candidate archive/godot-r68-source-20261120
```

归档含旧场景、GDScript、着色器、候选导出入口及历史回归。旧 `.display` 编码用 `tools/map/build_geographic_foundation.py --compile-display --godot <Godot> --r68-project <归档目录>`。Rust 的 R68 对照与界面字形重建见 [宿主文档](../rust/strategic-host/README.md#r68-对照)。

## 阶段提交

1. 每完成一个可验证阶段，先本地运行相关检查，在同一轮提交并推送源码、配置、测试和报告。施工中的改动留在开发分支。使用短期分支和 PR，按 [Main validation](../.github/workflows/main-validation.yml) 完成检查后合入 `main`。
2. 大型运行资源、必要原件及发布包使用私有附件。记录版本、来源、对应提交和存储服务提供的完整性信息。玩家存档、凭据、私人资料及可重建缓存不得进入 Git 或附件。
3. 普通 PR 合并后核对远端 `main` 和必需 CI。正式发布、运行资源打包或存档格式改变、重建环境时，使用固定验证目录从云端冷恢复。优先使用能访问的既有 CI 构建和归档附件。报告提交 ID、资源状态、实际恢复结果和仅在本机的内容。

代码合并、资源归档和正式候选提升分别记录。长期开发规则见 [AGENTS.md](../AGENTS.md)。

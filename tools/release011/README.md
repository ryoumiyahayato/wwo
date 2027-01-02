# WWO 0.11 Windows x64 独立包准备说明

本目录是工具候选，不是游戏发行包。固定快照：`926d19df85f4abc1f88f3e801dc6cb4e50927ea9` （`candidate/v164-consolidated-20270102`）；盘点时 main 仍为 `ffbab151ee1a8bba598d98e2179426fe0956c435`。这份候选不改游戏、工作流或编号器，不需要 Cargo/联网/安装 Python 给玩家，不触及存档。本轮没有 Release EXE、发行 ZIP、领号、上传 Release、干净机启动或游戏验收。0.11 版本整理在候选已完成，当前 Local 6 可玩 EXE 不是 0.11 Build 001。

下文的候选盘点、缺件和用例记录均指上述快照。当前工具修订单列于“构建输入与分卷”，实际收集结果以指定输入的 `plan` 报告为准。

## 构建输入与分卷

`plan` 和 `pack` 均要求 `terrain` 组包含 16 个文件。原盘点的 15 件全部保留。按[宿主的正式水文资源说明](../../rust/strategic-host/README.md#正式水文资源)，将归档附件 `regional-land-cover-rural.qsc` 保存为 `data/worldcrs84quad-15s-v2-hydrology/regional-land-cover.qsc`。区域覆盖和 `landscape-cover-v2.qsc` 都必须随包。缺件时计划报告列出路径，打包停止。

`climate` 组从打包器所在仓库读取 `data/resource-geography/cru-cl-2.rgba.zst`，按原路径随包提供 CRU CL 2.0 的机读衍生库。该项单独登记，许可说明见包内 `licenses/Geography-Transport.md`。游戏仍读取 EXE 内嵌数据。

ZIP 根目录的 `README-START.txt` 使用正式构建收据中的版本名。玩家完整解压后先阅读 `licenses` 下的许可，再双击 `wwo-map-lab.exe`。当前宿主通过同目录的 `MANIFEST.json`、`Play-WWO.cmd` 或成套数据识别独立包。双击 EXE 时直接使用同级 `data`，跳过旧 `runtime.json` 和 `WWO_DATA_DIR`。开发时显式传入的 `--data` 仍优先。未识别为独立包的安装保留原配置逻辑。

个人存档默认位于 `%LOCALAPPDATA%\WWO-Rust-Candidate\profiles\Release011\formal-world`。直接启动 EXE 时可用 `WWO_RUST_PROFILE` 指定档案。`Play-WWO.cmd` 固定使用 `Release011`。人口资料查询使用本次启动的数据目录，角色开局偏好写入当前档案。实现见 [desktop_start.rs](../../rust/strategic-host/src/desktop_start.rs)、[host/config.rs](../../rust/strategic-host/src/host/config.rs) 和 [native_start.rs](../../rust/strategic-host/src/native_start.rs)。

在正式源码树内使用打包器。它按 Rust 内嵌的 `data/resource-geography/gaez-crops.json` 核对 34 个代码。每个代码分别列雨养和重力灌溉。报告的 `gaez_bands` 记录 68 项的实物及来源审核状态，`city_catalogue` 记录城市、规划、无规划城市及瓦片数。城市目录须含 303 条和 23,303 个不同的 WCB。London、Paris 无规划。其余 301 条分别核对 GeoJSON 的 `wwo.city_id`。

打包器路径用本机绝对路径或不含 `..` 的相对路径。报告父目录须已存在。报告和发行目录放在 data、GAEZ、DLL、告知目录之外。拒绝重解析点，不覆盖原文件。CI 收据必须保留原 `short_commit` 和 `run`。工具检查文件版本与产品版本、原始文件名、PE 机器类型、应用与 DLL 标志，再递归读取普通和延迟导入。ZIP 中 `MANIFEST.json` 的 `files` 列出载荷，`index_files` 列出两个索引文件。`SHA256SUMS.txt` 覆盖除自身之外的所有文件。包外摘要覆盖完整 ZIP。

仅在正式包获准并完成后分卷。使用 Windows PowerShell 5.1，在本目录运行下列命令。将路径替换为正式 ZIP 和同名 `.zip.sha256` 所在目录。

```powershell
powershell.exe -NoProfile -File .\WWO-Parts.ps1 -Mode Split -Directory "D:\发行目录"
powershell.exe -NoProfile -File .\WWO-Parts.ps1 -Mode Verify -Directory "D:\发行目录"
```

- 仅处理 `WWO-0.11-Build001-Windows-x64.zip`。按原始字节拆为 `.zip.part001` 起的连续分卷，每卷最多 1,932,735,283 字节。分卷在同目录生成。保留完整 ZIP 和原摘要。
- `.zip.parts.sha256` 第一行是原 ZIP 摘要，其后按卷号记录每卷 SHA-256。清单最后写入。中断后若缺清单或校验失败，禁止分发该批分卷。
- 向玩家提供所有分卷、两份摘要、`WWO-Parts.ps1` 和 [分卷使用说明](分卷使用说明.txt)。默认合并脚本所在目录的分卷。脚本在合并时逐卷校验，核对拼接字节和回读 ZIP 后才改为正式文件名。已有 ZIP 时停止。仅复核分卷用 `-Mode Verify`。

## 从正式入口倒查（原候选盘点，地貌和启动规则已按上节修订）

以 rust/strategic-host/src 为下列行号基准。① main.rs:127–169，Windows 直接打开或 `--play` → host/config.rs:33–41,115–138 → NativeSession::start → formal_bootstrap/opening.rs:40–48,739,867：从实际 data 创建正式世界及读取同版本存档。② host/config.rs:164–230 检查图像、UI、就业表、人口、地图、地貌包；host.rs:389–430、472 进入正式地图、城市、资源图，未接入的工具不作为游戏依赖。③ 一些资源在玩家选图/城市/战斗时才读，进主菜单并非完整性证明。

|资源及状态|文件选择、用途、注意|源码|
|---|---|---|
|区域地图，外置|data/maps/regional-2026-11-14/world.json、political-flags.json、两张版本封装 .png.wwo、清单 638 个 .wcm（首个 world.wcm、282 个 r68-surface）。按清单，非整个历史地图源仓。地图也用于经济/行政区与邻接。|map_release.rs:18–80,135–150；formal_ai/borders.rs:69–80|
|地貌、水体、近景，外置|data/worldcrs84quad-15s-v2-hydrology/index.json，0..7.qpk，water-geometry.qwg，hydrology-color.qhw，river-centrelines.qhl，river-topology.u32，landscape-cover-v2.qsc，terrain-detail-v1.qdt 共15件。水体输入同时约束交通和世界。部分高精度图层即使允许降级，正式包也不能缺。|terrain.rs:366–485,542–612；host/config.rs:133–137,217–229；host/events.rs:1015–1035|
|城市模型、地图叠加，外置|city-models/catalogue.json 按 cities[].tiles[].file 取 .wcb，按 cities[].plan 取 .geojson；规划也是地块、工业建设容量的实际输入。city-overlays/catalogue.json 按 tiles[].path 取 .wcm。程序可能跳过失效分片，但打包须拒绝。|city_models.rs:785–855；city_plan.rs:875–888；formal_enterprise/construction.rs:354–384；map_release.rs:150–184|
|人口与资料查询，外置|historical_population_1900/runtime-manifest.json 的所有版本 opening / demography / social，以及 cities、geography、population、demography 四个 .jsonl.gz、structure_coverage_1900.json、sources.json、collections/pop_traits/{traits.jsonl,sources.json}。当前及市场标定版本不得缺；全量已登记版本防止漏掉祖先。金融/工业/科技/组织/军事等大量数据则已随 include 宏进入 EXE，不能笼统把全部 data/ 或源码打包。|formal_population/opening.rs:36–108,115–176；historical.rs:92–208,223–232；tools/package_population.ps1|
|桌面资源，外置|type.json/png、hud-art.json/png、hud-type.json/png、hud-geography.json、map-symbols.json、messages-en-r68.json、economic-structure-r68.json。materials 三张图与说明；menu-themes/catalogue.json 按 id 取四图，原版另取 menu-painting.png。实际字体图集与系统字体回退区别见下。|host.rs:304–340；formal_ui.rs:316–354；host/events.rs:978–1015；render.rs:2463–2464；menu_theme.rs:31–60；state.rs:76|
|作物适宜性，外置，当前缺整层|34 种作物代码由 gaez-crops.json 内嵌，两种可能情景。资源地图仅把实际存在雨养图层的作物列为可选；有重力灌溉时才列该项。data/resource-geography/gaez-v4/{code}-{r,g}.u8.z 在共享目录未见。导入工具会跳过源端 404，不等于每个组合一定有实物或许可。缺全部时不能称功能完整，不影响全局启动。|host.rs:472；resource_map.rs:116,209–218,924–949,987；resource_geography/agriculture/suitability.rs:45–78；tools/import_gaez_suitability.py|
|陆战车辆可选美术，外置/回退|正式选中战斗 → prepare_battle → data/models/kestrel_scout.glb；缺失回退程序模型，不意味着陆战整体坏。已知旧本机保留同名源文件，但未证明版本、可再分发性；完整画质目标不以程序回退冒充。continuous/assets、ridgevale 是独立训练工具，不在此包。|host.rs:1256–1283；battle_render.rs:314–327；battlefield_terrain.rs:84–109；bin/wwo-formal-state.rs|
|已嵌入|WGSL、历史旗帜/涂装、头像、地标、部分交通/植被/产业模型、气候/资源栅格、正式经济/组织/技术基础资料等在编译期装入；不要从玩家机器找 Cargo 路径，不要复制其整个仓库。权利审核必须同时覆盖 EXE 内素材。|render.rs:545,1810,3032；battle_render.rs:243；build.rs:74–204；resource_geography.rs:209,317；l0_seasons.rs:91；landmarks.rs:8–37；formal_bootstrap 与 embedded Cargo 路径依赖|
|字体/图形与音频|UI 有位图/内嵌补充字库；国名字体可从 Windows Fonts 取楷体或拉丁衬线（不能从开发机抄商业字体）。正式桌面使用 Vulkan 后端、图形驱动及系统组件，不是 WARP 测试渲染；不能靠 PE 静态导入表宣称 GPU 驱动齐备。在扫描到的正式宿主/依赖未找到外置曲库或音效文件播放器；volume 配置不是已接线音乐，不纳入私有/许可未知音频。|ui/country_labels/fonts.rs:12–32；formal_ui/system_glyphs.rs；host.rs:328–345；render.rs:2841–2860；interface.rs:69,98|
|配置、读写、外部路径|原候选双击 EXE 时，旧 runtime.json 可改向绝对路径，program_directory 检查可拒绝现目录。当前独立包已修复这一冲突，见上节。WWO_ISOLATED_LOCAL_ROOT 是编译期本机覆写。启动器固定同级 data（CLI+WWO_DATA_DIR 两种途径）、独立 Release011 档案名，不复制或删除旧配置。%LOCALAPPDATA% 等可写目录仍需正常 Windows 权限。原候选角色偏好 WWO/character_quick_opening_v2.json 属个人数据，排除在发行输入外。|host/config.rs:33–41,119–139；desktop_start.rs:10–43,214–251；main.rs:129–139；formal_character/levers.rs:181–202|
|不随正式包|根目录普通 political-flags*.png/json、galactic-chart.png 是旧/非版本化视图分支；标准正式读 .wwo。land-objects.json / land-layout.rgba.z 为 land-test 情形；formal-france-opening.json.z 未发现正式入口读取。debug-resources 的 F10 热替换落空以嵌入 shader 为准。不得附带 .git、源代码、target、观察器、模拟/存档、日志、截图、私人配置和凭据。|host.rs:389–411,437–448；host/events.rs:465–506,968–1015；render.rs:3144–3162|

**状态边界。** 代码/目录核查不等于所有玩家操作已重现。附 source-input-sites.csv 是静态索引，包含测试、观察器、宏模板和运行时文件操作，不能据行数认定所有项都是正式外置文件。程序化宏与编译生成资源不具有逐一外置副本。CLI 工具、旧版和不可达文件均不添加为发行负担。将来改数据调用点必须同步修订收集器。

## 现有资源与发行障碍

共享来源有 36,117 个文件、6,321,974,387 逻辑字节。约 4.102 GiB 的地貌和水体（按文件实际和）、目录内约 0.881 GiB 的城市模型和图层、约 0.648 GiB 的区域地图（另详逐类盘点）。另一旧安装缺 6/7.qpk、qhw、qdt 等，不能取代此套。上一次可玩版 PE32+ x64 导入 USER32/KERNEL32/GDI32/bcryptprimitives/同步API/OpenGL32/OLE/IMM32/SHELL32/DWMAPI/UXTHEME/NTDLL、VCRUNTIME140 与 UCRT API，没有 delay-import；只是 Local 6 证据。正式 EXE 尚未生成，其所有普通/延迟导入由工具静态读取，非 Windows 自带项要有可合法 app-local 配发的匹配 x64 DLL 和递归依赖；不从 System32 自动收集，图形厂商驱动另列系统前提。

按本机首/中/尾分段、按类加权的 DEFLATE 6 抽样，共享数据预计 4,173,862,962 字节（3.887 GiB），不是实际 ZIP、不含最终 EXE、VC 运行库、新补图层与许可文件，也没有把每件共享资料都视为必需。现有 EXE 约 0.255 GiB 逻辑大小，故整包约 4 GiB 量级；最后以正式输入生成的压缩包为准。GitHub 官方规定单一 Release asset 小于 2 GiB；不能直接上传约 4 GiB 的同名单文件。单体 ZIP 应保持指定名称，后续需明确分卷传输/重组方案，重组后验证原 ZIP SHA-256，或批准可重新下载单体且权限匹配的托管方式；不删资源凑限额。参见 https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases 。

版权不能从本机持有文件推定。仓内 assets/licenses/r52 的 HydroSHEDS PDF 与第三方声明涉及成品内使用限制；r53/r55 声明标注 Internal preview only；应逐来源搞清对应到本版的 QWG、QPK、城市和地标/EXE 内嵌物，以及适用告知。源码 data/menu-themes/catalogue.json 中五幅画标为 CC0，assets/fonts/map/SourceHan-LICENSE.txt 提供 OFL，data/world_map/city_detail/LICENSE.json 提供 GeoNames attribution；单项说明不能替其他素材背书。必须审查 GAEZ 官方 FAO–IIASA 资料与产品/使用条款后再把可分发栅格纳入，不能用其他数据替代。保留本机 Kestrel 源件、资料版权、VC++ redistributable 与依赖库许可均待确认。没有把未知许可改成已批准。

## 工具操作

标准 Python 3.10+，Windows x64 发布主机作最终元数据核对。全程不联网，不调用 Cargo 不读 Git 凭据、不创建 GitHub Release、不领号。路径参数只供构建机定位，不进入游戏包。**不要运行 pack，本轮只做准备**。

1. 盘点：`python -B prepare_windows_release.py plan --data "<共享 data>" --report plan.json`。仅收集明确文件/目录清单引用；缺件、相对路径越界、重解析点、缺许可、无正式 EXE 等不能被写成通过。输出路径须不存在。两种模式均不会修改源目录。对于现有版权受限音频，不读取、不打包。没有输入的动态可选车模/GAEZ 由计划明确指出。
2. 后续构建阶段再加入 `--game <wwo-map-lab.exe> --receipt <CI生成的build.json> --source-sha <可信正式源40位SHA> --binary-sha256 <经独立核对的完整64位摘要> --number 1`。工具比较 Win32 VERSIONINFO/内部 clean|release 标识/CI票据；旧 Local、validation 或人工改名均不能发。只输入生产 EXE，不含 wwo-formal-state.exe。设置 `--dlls <专门的redistributable目录>`，仅加载递归 PE 导入所需要的非系统 DLL。用 `--vehicle <已核权原件> --gaez <目录> --gaez-policy <JSON>` 提供两种外置专题能力。资源清单动态目录引用包括地图、人口、城市/规划、菜单画等。
3. `plan --hash` 指纹覆盖准发资产及重复字节；不自动删同内容别名（有些名字是调用约定）。按计划的分组 SHA，将每组确定的来源、允许再分发、署名/许可说明登记到 `--rights <JSON> --notices <专门的声明目录>`。可以让多组引用不同的公告文件，每组声明只对本批确切文件与哈希有效。不得为了让检查通过填写没有证据的“批准”。政策模板参见 POLICY.md。
4. 单独授权的正式任务才将 `plan` 改为 `pack` 并指定 `--output <新发行目录>`；参数同上。生成 `WWO-0.11-Build001-Windows-x64.zip` 和同名 .sha256。仅按快照逐流读取并写入，输入变化、非白名单文件、路径冲突及发行收据不符均拦截；压缩后逐项读回并比 SHA。ZIP 内提供 build.json、MANIFEST.json、SHA256SUMS.txt、许可告知及 Play-WWO.cmd。整体摘要在包外；ZIP 的清单不自含自己的哈希。输出采用同卷 NTFS 硬链接原子占位，不需玩家机器支持硬链接；不要用不支持硬链接的 FAT/exFAT 当发布器工作输出盘。读回失败没有正式归档。若发布两个硬链接中的任一步失败，清理仅属本次暂存文件的输出链接，保留他人先存文件；系统突然断电仍须以 ZIP 与外部校验同时存在、摘要吻合为准。本次未发布，未修改已有 workflow；将来旧 CI “单 EXE/附带工具”的 stage 不应作为新 ZIP 发布入口。
5. 干净机复核时，从获准介质重新下载、重组（若分卷）、验签或核对摘要，解到非固定盘符含空格或中文的路径。在没有源码、Cargo、旧 data 和 runtime.json 的环境中双击 wwo-map-lab.exe 开局，查看城市图层和适宜性，进入可达陆战画面，退出后重启并续档。保留开发机已有的绝对路径配置和旧档，复核双击 EXE 与 Play-WWO.cmd 均从解压目录读取 data。最终观察跟踪工具记录包外文件打开，区分系统组件及个人写入与漏装的运行资产。本阶段未执行以上验收。

### 原候选的核查回执
固定候选的静态源索引覆盖取回的宿主及两个本地依赖共 1,107 个 Rust 文件（含工具源码）；529 处嵌入/宏、208 处读取/定位候选，另人工核对上表可达路径。不能用这两个计数代替完整游戏验证。

本机只读解析共享正式 data 的当前目录：638 个地图 tile；303 个 city、301 条 plan 及 23,303 条 city tile file；83 个城市 ground overlay；人口 current=45、market_calibration=4、125 条版本清单引用对应 119 个唯一文件；5 幅菜单画（4 个 menu-themes PNG 和根目录原画）。上述声明的每一项均存在，没有越界路径。市模文件夹实存 34,835 个 WCB 和 384 个 GeoJSON，与当前索引不等；收集资产采用声明路径而非整个目录。差额本身不构成删除授权，不说明其他档案无人使用。未运行游戏、没有在 Windows 执行此 Python 打包器。云端 15 个合成本地工具用例通过；其中 PE32+ 带正常导入与 delay-import 的假文件只用于解析测试，未执行它。另含 JSON 转义、重复斜杠、各盘符、UTF-16、跨块私人路径识别，二进制可读路径与偶然字节区分，以及正常 URL/相对路径的反例和第二输出链接失败时的清理与现有文件保护。没有生成实际 ZIP。

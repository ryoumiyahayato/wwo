# WWO 第 2 波 2-B：1900 初始思潮

正式数据为 `data/world_map/historical/ideologies_1900.json`，配套 JSON Schema 同目录。53 个国家默认值、64 条政区覆写；117 条分布均为非负整数且严格合计 10000 bps。

## 口径与范围

按 `political_units_1900.json` 在 1900-01-01 有效的 `independent_state` 精确取 53 国；缺失 0、额外 0。沿用其保加利亚、桑给巴尔、刚果自由邦分类，不重新裁定主权。该名单没有独立大洋洲条目。资料中的 1900 年后事件不作为已发生事实。

数值是历史语境下的游戏初始接受倾向估计，均按 100 bps 粗粒度设置，不是民调、选举比例或民族统计。思潮在史实中可以交叠；五系互斥归一化是游戏抽象。每条有理由与来源引用；部分小国只有登记资料和宽泛历史背景，明确为低置信度设计先验。全国基线不是从选择性地区覆写反算的人口加权平均。

64 条覆写覆盖英、法、德、俄、清、日、美各 8 条，巴西、墨西哥各 4 条。全部 ID 命中正式注册表，并独立核验所属国家。柏林独立区、鲁尔下级区、伦敦行政郡尚未进入当前注册表，因此使用实际已注册的勃兰登堡、莱茵省／威斯特伐利亚、米德尔塞克斯等范围。清朝江苏／广东为省级参考，不冒充上海／广州的单独城市或租界分布。俄国农业区称村社，不称仍有农奴制。

## 只读 Rust API

`formal_bootstrap::ideology::IdeologyCatalog::load()` 显式加载静态目录，不依赖人口包或地图运行资源。调用方可保存实例并重复查询；主循环、AI、战斗、经济及存档均无接入改动。

```rust
use wwo_map_lab::formal_bootstrap::ideology::{IdeologyCatalog, MatchLevel};
let catalog = IdeologyCatalog::load()?;
let profile = catalog.query("british_isles_1900", "administrative_region:uk_constituent_ireland").unwrap();
assert_eq!(profile.match_level, MatchLevel::DistrictOverride);
let shares = profile.distribution.normalized(); // [0,1]，顺序见 IDEOLOGIES
let bps = profile.distribution.basis_points();  // 精确整数份额
let dominant = profile.dominant;
# Ok::<(), std::io::Error>(())
```

同国精确政区覆写优先，否则回退所请求国家基线。不存在的国家返回 `None`；未配置、未知或另一国的政区返回所请求国家基线。接受原始 polity ID 与 `state:` 前缀。不自动沿父区继承。并列主导按保守、自由、民族、社会主义、军国顺序决定。

## 政策参考映射

保守→`conservative`，自由→`liberal`，民族→`regional`，社会主义→`labor`，军国→`military`。复制原 `state_politics_1900.json` 对应力量的五维数值并校验一致，不执行政策转换。`trade` 正值指开放，保护贸易政策为 -55；`tax` 仅保持原目录财政立场，不擅自解释为边际税率或反转符号。来源还含 `military_mobilization` 第六维，本任务按要求只映射前五维。民族／区域映射仅作参考，不将所有民族运动视为相同政策。

| 思潮 | trade | tax | labor | social_spending | public_order |
| --- | ---: | ---: | ---: | ---: | ---: |
| conservative | 45 | 35 | -45 | -20 | 65 |
| liberal | 40 | -20 | 20 | 55 | 10 |
| nationalist | 20 | 0 | 10 | 30 | 20 |
| socialist | -10 | -40 | 80 | 85 | -20 |
| militarist | 0 | 20 | -15 | -25 | 80 |

## 可复现验证与图

```sh
python -m pip install 'jsonschema>=4.18,<5' matplotlib
python tools/world_data/audit_wave2_b_ideology.py --plots
cargo test --manifest-path rust/strategic-host/Cargo.toml --release --locked --lib ideology
```

绘图需 Noto Sans CJK 等中文字体。PNG 均为 220 dpi，写入 `local-artifacts/world-data-audit/wave2/`：

- `wave2_b_53_countries_ideology_profile.png`：3960 × 5720。
- `wave2_b_global_ideology_and_overrides.png`：5280 × 5060。
- 同目录 `wave2_b_ideology_report.json` 含完整覆盖、校验和均值结果。

本次 JSON Schema、守恒、整数范围、ID 白名单、唯一性、所属国家与政策映射检查通过。7 项 Rust 测试覆盖全部基线、全部覆写、优先与回退、跨国隔离、非法数据拒绝、并列主导及政策参考。同一份源码已在 Windows 正式宿主执行 `cargo test --release --locked --lib ideology`，7/7 通过，正式游戏与状态工具构建通过（[本次验证运行](https://github.com/ryoumiyahayato/wwo/actions/runs/46269325592)）。Linux 完整宿主受既有 winit 平台 feature 配置限制，本地另以只引用同一源码文件的临时 serde 测试包运行 7/7。完成本次专项验证后恢复原 `Main validation` 工作流，不为后续所有 PR 增加常驻专项门禁；出图与校验脚本供本任务复现使用。

全球底图复用仓库 CShapes 2.0 快照（1900-03-12），确认所有 53 国几何有效期覆盖开局日；不将国家默认色传播至属地。沿用 Schvitz et al. (2022)、CC BY-NC-SA 4.0 署名与许可。绘图不引入现代国界。

## 53 国覆盖报告

全球均值按 53 国等权，排除地区覆写以避免重复计入，不是全球人口加权结果。

| 保守 | 自由 | 民族 | 社会主义 | 军国 |
| ---: | ---: | ---: | ---: | ---: |
| 38.21% | 23.36% | 20.26% | 6.53% | 11.64% |

| 国家 | 正式 polity_id | 保守 / 自由 / 民族 / 社会主义 / 军国（%） | 覆写数 |
| --- | --- | --- | ---: |
| 美利坚合众国 | `united_states_1900` | 28 / 36 / 17 / 11 / 8 | 8 |
| 海地共和国 | `haiti_1900` | 38 / 18 / 24 / 2 / 18 | 0 |
| 多米尼加共和国 | `dominican_republic_1900` | 30 / 22 / 22 / 2 / 24 | 0 |
| 墨西哥合众国 | `mexican_republic` | 34 / 27 / 15 / 6 / 18 | 4 |
| 危地马拉共和国 | `guatemala_1900` | 30 / 30 / 13 / 2 / 25 | 0 |
| 洪都拉斯共和国 | `honduras_1900` | 34 / 27 / 15 / 2 / 22 | 0 |
| 萨尔瓦多共和国 | `el_salvador_1900` | 32 / 34 / 14 / 3 / 17 | 0 |
| 尼加拉瓜共和国 | `nicaragua_1900` | 28 / 34 / 15 / 3 / 20 | 0 |
| 哥斯达黎加共和国 | `costa_rica_1900` | 30 / 43 / 14 / 5 / 8 | 0 |
| 哥伦比亚共和国 | `republic_of_colombia_1900` | 42 / 25 / 14 / 3 / 16 | 0 |
| 委内瑞拉合众国 | `venezuela_1900` | 28 / 24 / 18 / 3 / 27 | 0 |
| 厄瓜多尔共和国 | `ecuador_1900` | 32 / 35 / 16 / 3 / 14 | 0 |
| 秘鲁共和国 | `peru_1900` | 40 / 29 / 15 / 4 / 12 | 0 |
| 巴西合众国 | `brazil_1900` | 36 / 33 / 13 / 8 / 10 | 4 |
| 玻利维亚共和国 | `bolivia_1900` | 32 / 34 / 17 / 3 / 14 | 0 |
| 巴拉圭共和国 | `paraguay_1900` | 38 / 23 / 18 / 2 / 19 | 0 |
| 智利共和国 | `chile_1900` | 30 / 37 / 15 / 10 / 8 | 0 |
| 阿根廷共和国 | `argentina_1900` | 28 / 39 / 13 / 14 / 6 | 0 |
| 乌拉圭东岸共和国 | `uruguay_1900` | 29 / 38 / 16 / 10 / 7 | 0 |
| 大不列颠及爱尔兰联合王国 | `british_isles_1900` | 32 / 34 / 15 / 12 / 7 | 8 |
| 尼德兰王国 | `kingdom_of_netherlands` | 39 / 33 / 12 / 11 / 5 | 0 |
| 比利时王国 | `kingdom_of_belgium` | 35 / 29 / 10 / 22 / 4 | 0 |
| 卢森堡大公国 | `grand_duchy_of_luxembourg` | 43 / 28 / 12 / 12 / 5 | 0 |
| 法兰西第三共和国 | `country_fra` | 25 / 34 / 18 / 17 / 6 | 8 |
| 瑞士联邦 | `swiss_confederation` | 28 / 40 / 14 / 15 / 3 | 0 |
| 西班牙王国 | `kingdom_of_spain` | 38 / 23 / 17 / 16 / 6 | 0 |
| 葡萄牙王国 | `kingdom_of_portugal` | 38 / 28 / 17 / 10 / 7 | 0 |
| 德意志帝国 | `german_empire` | 32 / 19 / 16 / 17 / 16 | 8 |
| 奥匈帝国 | `austria_hungary` | 29 / 20 / 29 / 14 / 8 | 0 |
| 意大利王国 | `kingdom_of_italy` | 32 / 27 / 18 / 16 / 7 | 0 |
| 塞尔维亚王国 | `kingdom_of_serbia` | 30 / 21 / 31 / 5 / 13 | 0 |
| 黑山公国 | `principality_of_montenegro` | 38 / 10 / 34 / 1 / 17 | 0 |
| 希腊王国 | `kingdom_of_greece` | 28 / 27 / 32 / 4 / 9 | 0 |
| 保加利亚公国 | `principality_of_bulgaria` | 27 / 24 / 33 / 7 / 9 | 0 |
| 罗马尼亚王国 | `kingdom_of_romania` | 34 / 26 / 25 / 6 / 9 | 0 |
| 俄罗斯帝国 | `russian_empire` | 45 / 10 / 18 / 12 / 15 | 8 |
| 瑞典—挪威联合王国 | `sweden_norway_union` | 31 / 28 / 25 / 12 / 4 | 0 |
| 丹麦王国 | `kingdom_of_denmark` | 34 / 32 / 12 / 18 / 4 | 0 |
| 利比里亚共和国 | `republic_of_liberia` | 41 / 22 / 25 / 2 / 10 | 0 |
| 刚果自由邦 | `congo_free_state` | 30 / 5 / 45 / 2 / 18 | 0 |
| 桑给巴尔苏丹国 | `sultanate_of_zanzibar` | 50 / 12 / 26 / 1 / 11 | 0 |
| 埃塞俄比亚帝国 | `ethiopian_empire` | 42 / 8 / 35 / 1 / 14 | 0 |
| 摩洛哥苏丹国 | `moroccan_sultanate` | 57 / 7 / 26 / 1 / 9 | 0 |
| 卡扎尔波斯 | `persia_qajar` | 52 / 15 / 24 / 2 / 7 | 0 |
| 奥斯曼帝国 | `ottoman_empire` | 42 / 12 / 29 / 5 / 12 | 0 |
| 马斯喀特和阿曼苏丹国 | `sultanate_of_muscat_oman` | 60 / 8 / 20 / 1 / 11 | 0 |
| 阿富汗酋长国 | `emirate_of_afghanistan` | 60 / 4 / 22 / 1 / 13 | 0 |
| 大清帝国 | `qing_empire` | 49 / 12 / 28 / 1 / 10 | 8 |
| 大韩帝国 | `korean_empire` | 45 / 15 / 30 / 1 / 9 | 0 |
| 大日本帝国 | `empire_of_japan` | 35 / 19 / 21 / 4 / 21 | 8 |
| 不丹王国 | `kingdom_of_bhutan` | 76 / 2 / 15 / 0 / 7 | 0 |
| 尼泊尔王国 | `kingdom_of_nepal` | 69 / 3 / 16 / 0 / 12 | 0 |
| 暹罗王国 | `kingdom_of_siam` | 60 / 13 / 20 / 1 / 6 | 0 |

# WWO 7-B 人口建模范围与来源核对

**53 个目标主权国的人口全部映射到正式市场；全球人口另有 26 个统计根、71,090,457 人未进入宏观市场。** 两种覆盖口径应同时披露。

本核对依据 `0aea4beb2441` 的真实 365 天运行（终点 1901-01-01）及正式源数据，用于范围审计，不是最终十年验收。完整逐根数据、53国清单和函数来源见同目录 `wave7_b_population_scope_sources.json`。

## 覆盖计数

| 口径 | 结果 |
|---|---:|
| 政治目录中 `status=sovereign` 的目标 | 53 |
| 目标映射到正式经济单位且人口覆盖100% | 53 / 53 |
| `CountryInputs` 经济单位 | 61 |
| 真实运行的非重叠国家级人口统计根 | 87 |
| 无宏观市场的额外统计根 | 26 |
| 额外未建模人口 | 71,090,457 |
| 开局全球人口市场映射率 | 95.203238% |
| 本次365天终点全球人口市场映射率 | 95.210587% |

## 为什么政治控制关系不能直接替代经济映射

政治目录已给出殖民地、附属地和占领区的控制方。但是人口源保留了独立统计范围：荷属东印度与欧洲荷兰分开，台湾与日本本土分开，奥匈本体排除另列的波斯尼亚—黑塞哥维那。波黑统计合计还明确没有分别为两个地图单元分配人口。

`Population::parent_unit` 对这些独立统计根返回自身；`market_unit_for_population` 只接受已有宏观市场的人口根。经济crosswalk只有澳洲六殖民地合计和卢森堡旧名映射。这26根均没有自身的 `CountryInputs`，也没有通向宗主国经济根的既有别名。

将这些人口直接放入宗主国市场，需要新增生产参数、市场范围及真实运输可达性假设。本核对没有作这种修改，也没有为其强行生成自然增长。额外人口在本次365天运行中保持开局数值，不能把这种静止状态称作人口健康。

“独立统计根”表示单独计数的人口范围，不表示政治主权独立。

## 26 个未建模统计根

以下全部人口市场覆盖率均为0%，均无自身经济参数记录。政治名称和控制方来自正式政治目录；波黑使用正式人口源的合计范围。

| 人口统计根 | 名称 | 既有控制方 | 人口 |
|---|---|---|---:|
| `cshapes_gw_850` | 荷属东印度 | 尼德兰王国 | 44,363,679 |
| `cshapes_gw_840` | 菲律宾群岛 | 美利坚合众国 | 6,961,339 |
| `cshapes_gw_780` | 英属锡兰 | 大不列颠及爱尔兰联合王国 | 3,469,224 |
| `taiwan_under_japan` | 日治台湾 | 大日本帝国 | 2,796,343 |
| `cshapes_gw_580` | 法属马达加斯加 | 法兰西第三共和国 | 2,644,620 |
| `cshapes_gw_561` | 开普殖民地 | 大不列颠及爱尔兰联合王国 | 2,265,556 |
| `beylicate_of_tunis` | 突尼斯贝伊国 | 法兰西第三共和国 | 1,713,013 |
| `statistical_area:bosnia_herzegovina_1900` | 波斯尼亚和黑塞哥维那占领区合计 | 奥匈帝国 | 1,668,263 |
| `cshapes_gw_6` | 波多黎各 | 美利坚合众国 | 960,208 |
| `cshapes_gw_562` | 纳塔尔殖民地 | 大不列颠及爱尔兰联合王国 | 929,970 |
| `cshapes_gw_51` | 牙买加 | 大不列颠及爱尔兰联合王国 | 742,520 |
| `cshapes_gw_590` | 毛里求斯殖民地 | 大不列颠及爱尔兰联合王国 | 373,995 |
| `cshapes_gw_570` | 巴苏陀兰 | 大不列颠及爱尔兰联合王国 | 305,255 |
| `cshapes_gw_52` | 特立尼达和多巴哥 | 大不列颠及爱尔兰联合王国 | 266,739 |
| `colony_of_newfoundland` | 纽芬兰殖民地 | 大不列颠及爱尔兰联合王国 | 218,307 |
| `cshapes_gw_66` | 马提尼克 | 法兰西第三共和国 | 212,734 |
| `cshapes_gw_53` | 巴巴多斯 | 大不列颠及爱尔兰联合王国 | 193,861 |
| `cshapes_gw_338` | 马耳他殖民地 | 大不列颠及爱尔兰联合王国 | 182,672 |
| `cshapes_gw_585` | 留尼汪 | 法兰西第三共和国 | 173,254 |
| `cshapes_gw_4` | 夏威夷领地 | 美利坚合众国 | 151,193 |
| `cshapes_gw_402` | 佛得角 | 葡萄牙王国 | 146,008 |
| `cshapes_gw_950` | 斐济殖民地 | 大不列颠及爱尔兰联合王国 | 120,255 |
| `iceland_under_denmark` | 冰岛 | 丹麦王国 | 78,086 |
| `cshapes_gw_3` | 阿拉斯加领地 | 美利坚合众国 | 62,288 |
| `cshapes_gw_31` | 巴哈马 | 大不列颠及爱尔兰联合王国 | 54,404 |
| `cshapes_gw_80` | 英属洪都拉斯 | 大不列颠及爱尔兰联合王国 | 36,671 |

## 主要来源与代码入口

- [data/world_map/historical/political_units_1900.json](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/data/world_map/historical/political_units_1900.json)：151个政治单元的status、名称、controller_id；本核对选status=sovereign的53个目标。
- [data/alpha/historical_world_economy_1900/countries_compact.json](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/data/alpha/historical_world_economy_1900/countries_compact.json)：61个经济单位及income、农业、工业、矿产参数。
- [data/world_map/historical/major_economy_polity_crosswalk_1900.json](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/data/world_map/historical/major_economy_polity_crosswalk_1900.json)：仅澳洲六殖民地合计和卢森堡历史旧名两个显式映射。
- [rust/strategic-host/src/formal_bootstrap/historical_places.rs](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/rust/strategic-host/src/formal_bootstrap/historical_places.rs)：load_population_bindings；authority单独解释政治控制，不能替代经济映射。
- [rust/strategic-host/src/formal_bootstrap/opening.rs](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/rust/strategic-host/src/formal_bootstrap/opening.rs)：load_countries生成CountryInputs，人口新版本不自动扩充经济参数表。
- [rust/strategic-host/src/formal_population.rs](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/rust/strategic-host/src/formal_population.rs)：initialize_historical将standalone加入全球分母；parent_unit返回分区的统计根或standalone根自身。
- [rust/strategic-host/src/formal_bootstrap.rs](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/rust/strategic-host/src/formal_bootstrap.rs)：market_unit_for_population仅在该人口根已有宏观market时返回映射。
- [rust/strategic-host/src/formal_population/opening.rs](https://github.com/ryoumiyahayato/wwo/blob/0aea4beb24413254235462a4b08c6aa91c851485/rust/strategic-host/src/formal_population/opening.rs)：OpeningAssets::open/opening_groups从runtime-manifest加载当前opening及inherits链；HistoricalOpening保留standalone和collective_scope。
- 正式运行资源 `data/historical_population_1900/runtime-manifest.json`：通过 `versions[current_version].opening` 及 `inherits` 链得到实际人口组。本侧录保留来源ID、定位和范围，不猜测未重新读取的版本号或资源文件名。
- 真实运行证据：`/tmp/wwo-wave7-b-evidence/0aea.summary.json` 的 `population_unit_endpoints`、`initial` 和 `final`。人口覆盖值来自运行结果，未用政治控制关系重算。

## 人口范围的主要原始来源定位

| 统计范围 | 来源ID | 源文件/定位 |
|---|---|---|
| `cshapes_gw_850` | `ft_world_v5` | Country series!DA103 and Country series!DA104; Appendix I, printed pp. 73-74 |
| `kingdom_of_netherlands` | `nl_cbs_census_1899_age_marital` | collections/netherlands_census_1899/observations.jsonl |
| `cshapes_gw_840` | `ph_us_census_1900_plehn` | collections/philippines_opening_1900/geography_crosswalk.csv |
| `cshapes_gw_780` | `ceylon_gazette_5741_q1_1900` | collections/eastern/ceylon_opening.json |
| `taiwan_under_japan` | `ft_world_v5` | collections/japan_taiwan/observations.jsonl |
| `empire_of_japan` | `ft_world_v5` | Country series!DH103 and Country series!DH104; Appendix I, printed pp. 79 |
| `statistical_area:bosnia_herzegovina_1900` | `bosnia_herzegovina_admin_population_1910` | collections/bosnia_herzegovina_population/observations.jsonl |
| `austria_hungary` | `ah_census_fassmann_table7` | collections/austria_hungary/austria_hungary_opening.json |

后续运行应重新读取当次CSV/summary确认覆盖数。本文件保留已完成运行的审计来源，不将其当作尚未执行的730天或3652天结果。

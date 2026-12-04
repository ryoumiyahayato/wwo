# WWO 第 1 波 · 任务 1-A 数据验收

基于 main `f9768c2d`，沿用 PR #362。统计日为 1900-01-01；国家集合沿用仓库既有注册名单，不重新判定历史主权地位。

| 指标 | 扩容前 | 扩容后 |
| --- | ---: | ---: |
| 主权国家覆盖 | 19/53（35.8%） | 53/53（100%） |
| 南非共和国（交战国，另计） | 1 | 1 |
| 政体合计 | 20 | 54 |
| JSON 历史人物 | 40 | 156 |
| Rust 既有内嵌人物 | 3 | 3 |
| 开局历史人物合计 | 43 | 159 |
| 企业/厂址 | 8 | 66 |
| 企业洲别覆盖 | 4 | 6 |

此前“20 国”包含南非共和国，因此不能写成扩容前 20/53 主权国家。新增 116 位人物仅限体制内在任人物；未加入在野革命家、反对党领袖或独立实业家。

## ID 与数据完整性

[`wave1_a_validation.json`](wave1_a_validation.json) 是完整可机器读取的结果，含正式注册集合及逐国人数。532 处外部 ID 引用全部通过：120 个 polity、54 个 organization、120 个 district、66 个 recipe、172 个商品引用。非法 ID、缺失字段、人口绑定错误、图表元数据错误均为 0。

正式权威集合为 151 个 polity、55 个可生成政府组织、9729 个 district、38 个配方、67 个商品。政府组织集合依据既有 Rust 注册规则推导；现代 prototype 国家及经济 profile 别名不能授权正式 polity。五份注册/目录数据未修改。person 与企业 key 是既有加载器接收的新内容键，不充当外部注册 ID。

两份开局 JSON 的顶层、条目及既有可选字段结构保持不变。新增人的逐人来源、企业的洲别/行业/近似坐标及人口前置数据来源在 `data/world_map/historical/wave1_a_audit_metadata.json`；原有 8 家企业条目和 50 国经济数据行完整保留。

## 实体企业分布

| 洲别 | 欧洲 | 亚洲 | 非洲 | 北美洲 | 南美洲 | 大洋洲 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 企业数 | 30 | 12 | 3 | 11 | 5 | 5 |

| 行业 | 矿冶 | 铁路 | 航运 | 军工 | 纺织 | 农产加工 | 化工与机械 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 企业数 | 14 | 14 | 7 | 12 | 8 | 2 | 9 |

无银行、银行配方或金融商品。既有工业加载器拒绝无投入配方，因此矿业企业选取冶炼/炼油业务，农业选取加工业务。运输企业使用既有运输经营或机车工场配方。新增企业按每日 1 批、14 日投入库存校准，非历史实测产能。

## 人口前置数据与边界

现有政府加载器要求人物归属有效人口账户。为补齐 11 个已经注册但没有人口绑定的主权国家，在 `countries_compact.json` 补充人口锚点，合计 7,480,976 人；原有 50 行不变。补充国家为海地、多米尼加、危地马拉、洪都拉斯、萨尔瓦多、尼加拉瓜、哥斯达黎加、厄瓜多尔、黑山、阿曼、不丹。

这些行保留 `formal_simulation_allowed=false`，不升级为既有 50 国高细节经济档案。现有 Rust 加载器仍将其用于人口和宏观市场基础输入，因此开局人口单位/市场数为 61。非人口字段明确标为低置信度统一校准；零代表未校准能力，不能解释为历史上不存在。不丹和阿曼人口为低置信度回推，其他锚点也有宽区间，均非精确的 1900 普查。来源目录用仓库既有生成器同步更新。

人物驻地是既有注册节点的开局归属代理，不断言全部人物当天身处首都。荷兰阿姆斯特丹、摩洛哥拉巴特、不丹廷布等代理与历史办公地点差异在元数据中明确说明。厂址图使用近似城市坐标；现代海岸轮廓仅供定位。合法劳力池不保证现有年龄/职业数据提供足够工业劳力，新增厂址实际首日开工仍须 Rust 环境验证。

## 验证结果与复现

已通过：

```bash
python tools/audit_wave1_a.py --require-targets --output local-artifacts/world-data-audit/wave1/wave1_a_validation.json
python -m unittest discover -s tests/tools -v
python tools/audit_1900_world_economy_compact.py
python tools/audit_1900_commodity_economy.py
python tools/audit_1900_economy_integration.py
python tools/provenance/generate_historical_provenance.py --check
python tools/plot_wave1_a.py
git diff --check
```

Python 共 40 项测试通过，其中本轮 18 项包含非法 ID、错国组织、错配方商品、缺失字段、错误类型、重复人物、重复 JSON 键、非法人口绑定等负例。来源目录校验为 12 个来源、219 条事实。

已尝试以下命令，但环境返回 `cargo: command not found`（127）：

```bash
cargo test --manifest-path rust/strategic-host/Cargo.toml historical_opening_government_members_and_industry_settle
```

因此 Rust bootstrap、PR #353 的工业结算回归和实际游戏开局 **NOT_RUN**，不宣称全绿。仅更新 Rust 测试的规模/人口断言及新增企业结算边界；原有八家首日满负荷断言保留。Rust 核心逻辑、政府/工业加载器、注册规则和配方均未修改。

## 两张 PNG

由 matplotlib 生成，需安装 matplotlib、numpy 与中文字体；可通过 `--font` 指定字体。

- [`wave1_a_53_countries_figures.png`](wave1_a_53_countries_figures.png)：3360 × 5040，54 政体均至少 1 人，53/53 主权国家无空缺。
- [`wave1_a_enterprises_distribution.png`](wave1_a_enterprises_distribution.png)：4320 × 3120，六大洲 × 七类实体行业热力图及全球厂址散点图；同城点位允许重叠。

## 任务 1-C · 1900 年全球具名铁路

| 指标 | 基线 `407245ff` | 补全后 |
| --- | ---: | ---: |
| 正式铁路段数 | 1 | 239 |
| 运行铁路段数，含原型 | 10 | 239 |
| 有正式交通端点的冻结城市 | 47 / 298 | 131 / 298 |
| 有正式铁路端点的冻结城市 | 0 / 298 | 115 / 298 |
| 铁路运营图连通分量 | 1 | 21 |
| 铁路与 58 条海运航线的运营图连通分量 | 2 | 9 |
| 加入全部 298 城后的海陆图连通分量 | 271 | 182 |

接入率沿用 #336 的城区半径与最近城市匹配，保留巴黎和纽约的既有交接。统计用同一冻结名单与前后两次 `wwo-formal-state export-city-transport-nodes` 导出，剔除原型。海陆图以正式铁路和蒸汽船航线为边，保留沿途站点和港口作为中间节点，未命中端点的城市各为一个分量。正式交通端点接入率也计入运行导出中的内河端点。

- [`wave1_c_global_rail_shipping_map.png`](wave1_c_global_rail_shipping_map.png) 展示 239 段正式铁路和全部 58 条海运航线。航线采用示意航路点。
- [`wave1_c_city_coverage_before_after.png`](wave1_c_city_coverage_before_after.png) 展示 298 城的正式交通端点和铁路端点接入变化。

在更新后的工作树运行 `python tools/world_map/audit_wave1_c_rail.py <基线端点.json> <补全后端点.json>` 可复现。线路来源和 1900 年以后通车的区段见[铁路数据说明](../../../data/alpha/historical_transport_network_1900/RAIL.md)。

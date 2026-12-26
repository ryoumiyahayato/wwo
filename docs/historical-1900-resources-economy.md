# 1900 年资源、生产、市场和交通

以下资料以 1900 年 1 月 1 日为参照。开局只使用正式表中已有字段。附表存于 [历史资料目录](../data/staging/historical_1900/)，没有自动导入。表内日期和单位以原统计口径为准。年流量、年均价、装机规模和期末存量分开，不将 1900 全年资料作为元旦已知库存。

## 开局读取范围

- [地区表](../data/world_map/historical/district_resources_1900.json) 的面积、岸线和矿点分别由 `formal_macro/resources.rs`、`resource_geography/endowments.rs` 与 `mineral_lifecycle/opening.rs` 处理。面积会影响背景生产和部分人口分配权重。L0 自然属性单独取自 `district_natural_traits_1900.json`。其 `zero_mapped` 等类别描述原始覆盖，保留旧义。CRU CL 2.0 的 1961–1990 气候常值不提供 1900 年实际旱涝记录。
- 矿产目录的发现时间、商业投产、开局可用比例和产量分开。普通矿同一区同一商品共用一个矿账。缺少专门校准的普通矿点在现有读取器中会获得全额日上限，不能把地质发现直接写成新增开采点。金银只绑定 `mineral_lifecycle/opening.rs` 所列八个 ID。按满产年数折出的浅深层总量是模拟参数。
- [企业表](../data/world_map/historical/industrial_enterprises_1900.json) 进入 `formal_enterprise/industry.rs` 与 `tech_v2/opening_loader.rs`。部分企业共用的日产批数、预备投入天数及人口劳力池不代表各厂实测产能、库存或雇员数。
- [经济体表](../data/alpha/historical_world_economy_1900/countries_compact.json) 由 `formal_bootstrap/opening.rs` 读取人口、收入、置信度、农工业指数及五种备货权重。人口和货币另有读取处。商品和家庭需求分别见 `commodity_market_1900.json` 和 `household_demand_1900.json`。外层 `historical_world_economy_1900.json` 与 `historical_household_budgets_1900.json` 未见对应正式宿主直接读取。
- `transport/historical.rs` 读取 [运输表](../data/alpha/historical_transport_network_1900/) 的国内、海运、河运、具名铁路、口岸、身份和接驳记录。另有 `data/formal/build494` 与 `build495` 的车站及市场、`data/transport_v2` 的运载参数。地图上已有港名不必然代表存在经营线路。

## 原全零地区的后续处理

保留 [X1 原始逐区资料](batch-x1-district-resource-evidence.tsv) 与 [X1 计算口径](batch-x1-district-resource-audit.md)。原 405 区含已补 18 区、荒漠 33 区、高山 13 区、重复 10 区、罗马城内圣座 1 区，另有 213 区具独立陆地、117 区未确认独立陆地。后三类零值不能作矿产不存在的结论。[X2 五项指数](economy/1900-zero-resource-indices-audit.md) 另计。区域市场代理不等同于主权，一个市场的备货也不能反推各区地表。

### 火地岛阿根廷部分

`admin_id=1465` 的 5,605 个独立陆地中心均未落入正值区轮廓，原定位在本区内。X1 的 LUH2 林地估计 503.20850904 km²，HYDE 与 LUH2 同格管理牧场较小值合计 0.21688220 km²。[候选值](../data/staging/historical_1900/resources/district_area_candidates.tsv) 沿用 X1 向下取两位小数，林地 503.20 km²、牧场 0.21 km²。两者是模型估算，无法从史料得出精确面积下界。该地虽被粗气候层归为极地，南部山麓和比格尔海峡沿岸有实地林带，十九世纪末已有畜牧。资料未确认对应的耕地和可渔采岸段。保留这两项零值，邻接碎片 1464 与 2392 不按同一史料外推。

- [《大英百科全书》第十一版，Tierra del Fuego，正文第 2–3 段](https://en.wikisource.org/wiki/1911_Encyclop%C3%A6dia_Britannica/Tierra_del_Fuego) 记载十九世纪末阿根廷一侧牛羊占地约 120 平方英里，并描述林带、树种和畜牧经营。畜群活动范围含粗放放牧，不能当作管理牧场直接填入。
- [哈伯顿牧场经营方，Historia，Harberton 节](https://www.estanciaharberton.com/es/historia) 记载 1886 年授地与设场。[阿根廷国家公园管理局，Biodiversidad，Ecosistema 和 Flora](https://www.argentina.gob.ar/parquesnacionales/tierradelfuego/biodiversidad) 用于定位南部林带，不用现代保护区面积倒推 1900 年。
- 未改变正式资源量或冻结表。WWOB 的 `wwo_rust_formal_world_binary_v2` 头只区分 Legacy 和 Batch X（`formal_bootstrap.rs` 的 `EconomicOpening`）。`formal_save_delta.rs` 的 `expand` 从选定基底继承省略字段；仅 Legacy 使用 `pre_batch_x_zeros.json` 回退。冻结表读取器不限定条数，但加行无法隔离变更前后的 Batch X 版本。地区可用性、人口和市场分配都读取这些面积。未运行存档回放。

## 农地与灌溉

[HYDE 分区资料](../data/staging/historical_1900/resources/hyde_1900_by_territory.tsv) 覆盖 151 个统计范围。按 [CShapes 2.0 仓内 1900-03-12 快照](../data/world_map/historical/cshapes_1900_snapshot.json) 将 5′ 网格中心落入唯一范围的来源格计入，排除重叠和未归属的中心。150 个范围有陆地观测；马尔代夫 `cshapes_gw_781` 缺有效中心。三个罗得西亚范围是 1 月 29 日后快照，不能据此推回元旦法定身份。代表点法对小岛、边界和狭长地区可能偏差很大，不作主权或地区面积实测。

各 `_ha` 列按来源的分格面积求和，保留到 0.01 公顷，空栏为无来源格。零值表示该层在所取格内的模型结果。格数列列出区内中心和来源有效中心。`land_area` 为土地可用面积背景；`tot_irri` 与 `tot_rainfed` 为灌溉和雨养耕地；`tot_rice`、`ir_rice` 和 `rf_rice` 为其中稻地及水旱分项。放牧地 `grazing` 包括管理牧场 `pasture`、转化放牧地 `conv_rangeland` 和天然放牧地 `rangeland`。总数与分项不可叠加。没有将面积直接换算为收获量、灌溉水量或在役农场。

- [Klein Goldewijk 等，HYDE 3.2.1，1900 基准层及辅助层](https://doi.org/10.17026/DANS-25G-GEZ3)，CC BY 3.0。[仓内来源与转换口径](../data/resource-geography/README.md)。
- [Schvitz 等，CShapes 2.0，2022](https://icr.ethz.ch/data/cshapes/)。[边界许可](../data/world_map/historical/CShapes-2.0-ATTRIBUTION.md) 限制商业使用。分区派生附表按 [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) 保留于资料目录，不用于商业发布。

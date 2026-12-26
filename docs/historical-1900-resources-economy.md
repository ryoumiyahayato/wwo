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

## 新西兰官方年鉴

[1900 年版](https://www3.stats.govt.nz/New_Zealand_Official_Yearbooks/1900/NZOYB_1900.html) 和 [1901 年版](https://www3.stats.govt.nz/New_Zealand_Official_Yearbooks/1901/NZOYB_1901.html) 由新西兰统计部门提供。表内链接定位原节，保留原地区和统计年度。空格、点线和排印含混处不算零。只摘取事实，不复制年鉴版面。以下文件名均相对于历史资料目录。

- [小麦产量](../data/staging/historical_1900/resources/wheat_1893_1897.tsv) 包括 41 个统计区，单位千蒲式耳，1893–1897 年。匈牙利和奥地利分列，俄国与波兰合列而高加索另列，奥斯曼在欧洲、亚细亚和叙利亚的范围也分列。只能按原统计区比较，`task_id` 用于检索，不保证与开局政体同境。
- [农地](../data/staging/historical_1900/resources/nz_county_cultivation_1899.tsv) 取 1899 年 11 月 15 日，Whakatane 与 Opotiki 为合并单元。[牲畜](../data/staging/historical_1900/resources/nz_county_stock_1899.tsv) 的羊含羔羊，取 4 月；其他取 11 月，奶牛是牛总数子项。East Taupo 和 Rotorua 的羊数在数字版均为 34,025，保留原报值不加总。[气象](../data/staging/historical_1900/resources/nz_weather_1899.tsv) 取标题明确为 1899 年的六站逐月表，含查塔姆群岛。只记气温极值、雨日、雨量、气压和主风向，未用比较表中误印的 1399 年，也不据雨量独断洪旱。
- [省区乳品设施](../data/staging/historical_1900/industry/nz_dairy_1899.tsv) 取 1899 年 10 月，专营与兼营分列。[煤炭](../data/staging/historical_1900/industry/nz_coal_1899.tsv) 分矿区与煤种记录同一产量，不能相加。累计产量不能当储量。原吨制照录，未换作公吨。[具名厂址](../data/staging/historical_1900/industry/nz_establishments.tsv) 中，莫图罗阿冷冻厂有铁路支线，理论日冻 400 只羊，实际仅处理乳品。黄油箱和乳酪箱是接收及转运数。菲茨罗伊腌肉厂按上季实际加工记录。两厂都没有写入模拟企业名册。
- [价格](../data/staging/historical_1900/economy/nz_prices_1899.tsv) 和 [工资](../data/staging/historical_1900/economy/nz_wages_1899.tsv) 根据 1899 年九个省区年均报价，原价和便士并列。1 英镑等于 20 先令或 240 便士。保留原蒲式耳重量、批零单位、日周月年薪、食宿和计件口径。塔拉纳基羊羔肉按原列的四分体报价；奥塔哥进口奶酪的 1/6- 原文未完，未换算。尼尔森鞋匠的计薪期存疑，收割工仅有脚注且单位不同，未替两列定值。马尔伯勒普工星号所指合作工种另有日均 6 先令 6 便士，不以其覆盖 7 先令主值。
- [银行、贸易及财政](../data/staging/historical_1900/economy/nz_bank_trade_fiscal.tsv) 区分账户余额与存取流量，含铸币与不含铸币贸易并列。1894 年生活费用含非必需开支，不能充作 1900 年最低口粮成本。[贸易](../data/staging/historical_1900/economy/australasian_trade_1898.tsv) 包含殖民地间贸易与转口，未合计。[公债](../data/staging/historical_1900/economy/australasian_debt_1898_1899.tsv) 使用未扣偿债基金的合计额。
- [政府铁路](../data/staging/historical_1900/transport/australasian_state_railways_1898_1899.tsv) 分营业里程、在建里程、列车英里、收支和车辆。南澳及其北领地分报；1899 年塔斯马尼亚包括 7.5 英里政府运营的私线。不能直接替换全部铁路里程。[邮运](../data/staging/historical_1900/transport/nz_mail_delivery_1899.tsv) 记录伦敦发往四港的平均交邮天数，包含中转。[包裹](../data/staging/historical_1900/transport/nz_international_parcels_1899.tsv) 的伦敦项含第三国邮局。[通信](../data/staging/historical_1900/transport/nz_communications.tsv) 中 1900 年 3 月的电话、电报数据仅供近年参考。线路英里与导线英里不可混用。

## 具名矿产的开局状态和投产时间

以下四处修订只涉及地质目录、对应只读汇总或地区矿产投产史，保留原来的情景日上限、可用比例和开局产出。统计期内即使有生产，也不能把年量平摊为开局日的实绩。

- 阿拉斯加 `9636` 的 `history:kennecott-occurrence` 专指 Bonanza 矿体一带。[NPS 历史学家 Geoffrey Bleakley，第 1 页](https://www.nps.gov/wrst/learn/historyculture/upload/Forgotten-Mining-Camps-of-the-Wrangells.pdf#page=1) 区分了科齐纳河的 Ahtna 报矿、1899 年漂砾线索与 1900 年 7 月找到该露头。[国家史迹申报表第 8 节及续页](https://npgallery.nps.gov/NRHP/GetAsset/NHLS/78003420_text) 记 7 月圈定矿权、1911 年 4 月 8 日首列铜货外运。发现年保留 1900，元旦状态改为地质存在，地区铜矿只读计数同步由已发现一条移到地质一条。商业年份取铁路出货年，不将早期勘探当批量生产。此判断不适用于整个铜河流域。[NPS 瓦尔迪兹道路史](https://www.nps.gov/wrst/learn/historyculture/the-valdez-trail.htm) 记载 Ahtna 早在俄属时期就向 Nuchek 交易者运铜。
- 西苏门答腊 `4389` 的翁比林，[ICOMOS 2019 年评估，第 134 页](https://whc.unesco.org/archive/2019/whc19-43com-inf8B1-en.pdf) 确认 1892 年开始露天采煤，经铁路送至埃马港。殖民时期有日薪工、定期契约工和被迫服役的囚工，不能将三类工人都计为自由劳动力。后来的深井、矿校和峰值产量未用于开局。
- 新西兰 `6648` 的布伦纳，[新西兰遗产名录 7051](https://www.heritage.org.nz/list-details/7051/Brunner-Mine-Industrial-Site) 记载 Poutini Ngāi Tahu 已用独木舟运煤销售，1864 年省政府开办具名矿场，1866 年建焦炉。[Te Ara](https://teara.govt.nz/en/coal-and-coal-mining/page-3) 记载 1876 年铁路取代驳船。1899 年格雷茅斯矿区产煤 154,647 吨，涵盖更多矿场。
- 新西兰 `6645` 的莫图罗阿，[Te Ara](https://teara.govt.nz/en/oil-and-gas/page-4) 记载 1866 年在 20 米深处见油，最初数年仅取出数桶。[1900 年年鉴，塔拉纳基油井](https://www3.stats.govt.nz/New_Zealand_Official_Yearbooks/1900/NZOYB_1900.html#idsect1_1_159231) 记载个别井的间歇出油和作业中断，暂不能定首次商业年份。原先以见油年作商业年份的条目改为空值。

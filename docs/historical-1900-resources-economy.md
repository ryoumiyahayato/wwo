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

## 金银生产、工业使用、铸造与持有

美国财政部铸币局 [1899 历年贵金属生产报告](https://archive.org/details/annualreportofdi1899unit_e5s3)（华盛顿，1900，财政部文件 2209）按印本页码定位。附表用 `gold`、`silver` 对应 `mineral_lifecycle/opening.rs` 的贵金属键。两种金属并无通常商品市场的同名库存槽。矿产估值、铸币面值与存量分列，不能据美元总值换算开局货币或每日可采量。

- [全球产量](../data/staging/historical_1900/industry/precious_metal_output_1899.tsv) 按第 394 页表 XXVI，59 个有数值的统计区与金属组合。纯金属重量用千克，`value_usd` 为原列金值或银的商业价值，银另列按美国银元折算的铸造价值。原脚注 a 是铸币局估算，b 是含纽芬兰 1897 年产量的合报，c、d、e 分别沿用 1898、1897、1896 年数。未注年份按表年登记。第 44–46 页说明若干数值是根据出口和铸造等估得，缺报处不能视为无生产。非洲、澳大拉西亚、中美洲、英属东印度及加拿大与纽芬兰的合报不拆分给单一政体。
- [工业使用量](../data/staging/historical_1900/industry/precious_metal_consumption_1899.tsv) 摘取第 44 页 15 个具名统计区共 29 项。原表在缺少 1899 年复函时沿用 1898 年数字。新料与回收料的扣除口径各国不一。英格兰、瑞典等按原表命名范围保留。珠宝等用途不能视作最终家庭消费。
- [铸币](../data/staging/historical_1900/economy/world_coinage_1899.tsv) 取第 391 页表 XXV 的 41 个有值统计区。第 48 页说明包括国内外旧币重铸、旧银器、首饰等。英国、澳大拉西亚分别统计；印度单列 1899/1900 财年并用每卢比 0.3244 美元，覆盖表头的一般换算。俄国、奥匈的美元折算按原表铸造率。这些数不是实际汇兑报价。香港、列支敦士登等为报表所归属的铸币，不证明铸造工厂所在地或当年当地新增的货币净额。
- [美国元旦货币](../data/staging/historical_1900/economy/us_monetary_stock_1900.tsv) 取第 34–35 页金银锭、硬币、纸币和凭证 11 项，按国库内外分栏。政府金银锭用成本，纽约私人银锭用市值。国库外含银行等机构持有部分，不能当作居民现金。凭证及其支持金属可能交叠，未加总为货币供应量。[银锭存量](../data/staging/historical_1900/economy/us_silver_stock_1900.tsv) 取第 26 页四家机构的购银余额和第 34 页纽约一处私人保管量。按纯银金衡盎司列重，四家公营机构对应 1890 年 7 月 14 日购银法。该表题将法令年误排作 1900，同页前表与第 35 页均作 1890。这些细项已含于上层统计，不能再加。
- [阿拉斯加砂矿与石英矿](../data/staging/historical_1900/industry/alaska_placer_and_quartz_1899.tsv) 第 51–52、58、69 页。金银收纳量为标准成色金衡盎司，与纯金属盎司不同。地区 9636 不含加拿大克朗代克。石英矿按企业回报，砂矿为扣除石英矿后的余额。部分诺姆矿区产值为作者估计，溪谷、支沟是子项。雇工日薪另包膳食，3 美元奖金限连续服务并在季末发放。冬季封冻妨碍诺姆海运。矿区全年有产量不能确定元旦实采。
- [育空河船队](../data/staging/historical_1900/transport/yukon_fleet_1899.tsv) 与 [道森邮运](../data/staging/historical_1900/transport/yukon_post_1899.tsv) 取第 57–59 页转录的美国驻道森领事报告。六家公司的下游客货船是 1899 年报告所列预期安排，另有船只冰封，不作元旦可用船数。邮运从加拿大道森到阿拉斯加斯卡圭，平均 15 天、单次最快纪录 10 天。反方向邮件延滞严重，未套用相同速度。两端只对应地区 9704 与 9636，正式站港表未找到同名节点。

## 运营企业与厂址

[企业沿革](../data/staging/historical_1900/industry/enterprise_history.tsv) 按 [企业主表](../data/world_map/historical/industrial_enterprises_1900.json) 的 `sites.key`、`organization:{key}`、原地区及生产方式关联。前期改四项企业名称、相关企业引文和历史校准文字。[企业名称副本](../data/world_map/historical/display_names_zh.json) 使用相同键。沿革表中的厂址是开局厂址，企业在别处的业务按事件另记。资料列的是特定年份的观察或回溯，不把同一公司跨地区的厂房、仓容和雇员都配给一个厂址。后于元旦的事件单独标期。

- 蒙特利尔皇家磨坊所属企业采用加拿大传记辞典的 [Ogilvie Milling Company](https://www.biographi.ca/en/bio/ogilvie_william_watson_12E.html) 通称。[马尼托巴大学档案](https://archives.lib.umanitoba.ca/collections/complete_holdings/ead/html/Ogilvie.shtml) 载 A.W. Ogilvie & Co. 与 W.W. Ogilvie Milling Co. 的两家业务在 1902 年出售，合伙创办者为兄弟。档案中 1886 年每日 5,500 桶为公司各厂总产能；[法文传记](https://www.biographi.ca/fr/bio/ogilvie_william_watson_12F.html) 与英文一致，皇家磨坊当时日能力 2,100 桶，附属筒仓 20 万蒲式耳。仓容不能作库存。
- 普雷斯顿棉企 1887 年合并为 Horrockses, Crewdson & Co.，沿革依据英文维基所引 Lancashire Archives DP/376/2 第 42 页，未见档案原件。[索尔泰尔馆藏](https://www.saltairecollection.org/story-of-saltaire/preserving-saltaire/) 所述 1892 年接管、1893 年收购及 1898 年股权转让均保留 Sir Titus Salt (Bart) Sons and Co. Ltd 的企业身份。1900 年 7 月才更换董事长。1899 年毛料仓库扩建得到同意，未推定当年已竣工。
- 石川岛 1893 年已改用東京石川島造船所。川崎 1896 年改组，现存厂址与 1902 年才完成的干船坞分开。日本邮船的创立与启航相隔两日，航线目的地不推定为直达。德国关税同盟煤矿的 5,355 人覆盖 1900 年三个井区，不作 1 月 1 日在班人数。
- [普尔曼博物馆公司史](https://www.pullman-museum.org/theCompany/) 称 1899 年更名，[同馆时间表](https://www.pullman-museum.org/theCompany/timeline.html) 称 1900 年，并注明收购 Wagner Palace Car Co. 的日期为元旦。[英文维基](https://en.wikipedia.org/wiki/Pullman_Company) 将改组系于 1900 年 1 月 1 日。同期董事会与转交公告详见下文普尔曼公司和瓦格纳交割。

## 日本、澳洲与新西兰的铁路

[具名铁路表](../data/alpha/historical_transport_network_1900/named_rail.json) 由 `transport/historical.rs` 读取。按分段的两个端点修订 14 条日期和引文。旧表用营运年份的年底作最晚界限，有几处还混用了相邻区间的通车年份。另将两条线路的货运、典礼说明移到史源字段。所有日期都早于开局。端点、城市坐标、时间、成本、运力与风险参数保持原值。[区间资料](../data/staging/historical_1900/transport/rail_operations_pacific.tsv) 中普通行程、庆典专车、速度纪录和车站异名分别登记。根据原有站点 ID 对照，不能据此把城市坐标当作车站位置。

- 日本国立国会图书馆公开的《官报》[第 1855 号](https://dl.ndl.go.jp/info:ndljp/pid/2945102/6)（1889 年 9 月 3 日，铁道局广告）载神户至兵库 9 月 1 日接通。1888 年 12 月 23 日只通至兵库。新录 [神户与姬路双向时刻](../data/staging/historical_1900/transport/sanyo_timetable_1889.tsv) 18 班，以上午、下午换算 24 小时制。[客票价目](../data/staging/historical_1900/transport/sanyo_fares_1889.tsv) 为日元的百分之一，单位钱。神户至兵库单列，其余八项以神户或兵库为起点。阿彌陀等用当时站名。时刻和票价均限本期公告，不能直接沿用至元旦。
- [第 2312 号](https://dl.ndl.go.jp/info:ndljp/pid/2945571/3) 载三石至冈山 1891 年 3 月 18 日开始营运。[第 3279 号](https://dl.ndl.go.jp/info:ndljp/pid/2946544/4) 预告糸崎至广岛 1894 年 6 月 10 日开通，[广岛站沿革](https://ja.wikipedia.org/wiki/広島駅) 亦载该日。[新增区间七段](../data/staging/historical_1900/transport/sanyo_extension_1894.tsv) 共 46 英里 22 链，一英里 80 链，表中两列相加时须换算。糸崎原称三原，通往当时新命名的三原站。里程未覆盖冈山至糸崎旧段。史源为日本大藏省印刷局编《官报》，国立国会图书馆数字馆藏，公开领域标记 PDM。
- 上野至仙台采日文维基所引《仙台駅百年史》第 24 页判断，1887 年 12 月 15 日通车。仙台经盛冈至青森按[日本国土交通省年表](https://www.mlit.go.jp/common/000227427.pdf)所载上野至青森全通日。新桥至横滨的货运与开通式分别在 1873、1872 年。
- 澳大利亚依 NSWrail.net [南线](https://www.nswrail.net/lines/show.php?name=NSW:main_south) 和 [北线](https://www.nswrail.net/lines/show.php?name=NSW:main_north) 区间表及英文维基所引遗产登记和线路史。悉尼至奥尔伯里比跨墨累河早两年多。昆士兰线 1887 年已达瓦兰加拉，1888 年新南威尔士线到达边界，1889 年霍克斯伯里河大桥才使悉尼方向陆路连续。本站英文维基信息框与正文的二月日期冲突，采用登记史正文和昆士兰南线正文一致的 14 日。瑟维斯顿两侧以相接日计，未把后来的梅尔顿捷径前推。
- 新西兰[官方百科](https://teara.govt.nz/en/railways/page-2)载基督城至但尼丁通于 1878 年、但尼丁至因弗卡吉尔通于 1879 年 1 月。日据英文维基铁路史，其中后者引 1 月 23 日《新西兰先驱报》。惠灵顿至朗伯恩，[官方历史网](https://nzhistory.govt.nz/manawatu-rail-link-opened)载 11 月 3 日钉最后一颗道钉，正式典礼日期依英文维基转引 11 月 29 日《晚邮报》。此处两份新西兰报刊未核得原版。

## 马来半岛与海峡殖民地

### 统计范围与经济表

[Federico、Tena-Junguito 的世界人口重建](https://doi.org/10.21950/3SK54X) 第五版（CC BY 4.0）在 [Country series](../data/historical_population_1900/collections/world/raw/world_2026.xlsx) 的 CW2–3 标作 British Malaya、Malaysia and Singapore。CW103、CW104 是 1899、1900 两年名义年中人口，分别约 1,852.190 和 1,893.045 千人。原 [世界账户](../data/historical_population_1900/world_accounts.json) 按 184/365 插至元旦，列 1,872,786 人，范围 1,640,030–2,105,541，质量 D。另有 CX 文莱、DX 英属北婆罗洲、DY 砂拉越，DZ 暹罗的元旦估算为 7,285,011，质量 E。列名中的现代地名不足以划定各年边界。原[对照表](../data/historical_population_1900/collections/world/series_crosswalk.tsv) 将 CW 对应至三个政体，[研究附录](https://hdl.handle.net/10016/45843) 第 65、90 页的定位沿用原库，本次未取得全文，未判定北部诸邦在哪一列。

[经济表](../data/alpha/historical_world_economy_1900/countries_compact.json) 的 `population_allocations` 将同一 `ft_british_malaya` 按[政治单元表](../data/world_map/historical/political_units_1900.json) 的面积作最大余数分摊。既有面积分别为 68,719.7、19,111.8、3,601.28 平方公里。马来联邦 `cshapes_gw_821` 分得 1,407,562 人，柔佛 `cshapes_gw_822` 分得 391,460 人，海峡殖民地 `cshapes_gw_827` 仅 73,764 人。这种方法低估港市人口密度。[1901 年普查汇编](../data/staging/historical_1900/population/malaya_scope.tsv)中海峡殖民地 573,598、马来联邦 678,595，另估柔佛 200,000。相加与开局重建总量相差 420,593 人。年份、估计法和边界同时有差。[英暹条约](https://history.state.gov/historicaldocuments/frus1909/d498) 第一条所列吉兰丹、登嘉楼、吉打、玻璃市的权利移转发生于 1909 年，不能用上述差额推算这四邦人口或把它们计入 1900 年英国属地。

三行经济表都用人均产出 600（2011 年国际元）、城镇占比 10%、农业指数 10、工业指数 1 和 `rural_subsistence`，综合置信度 1,000 基点。港口和商船指数均为零。[运输表](../data/alpha/historical_transport_network_1900/transport_compact.json) 中两项依次为 13/4、0/0、52/17，柔佛经外埠新加坡。这两套指数没有统一的实物换算。1899 年的吨位和税收不能直接替换。人口、产出及物资权重参与存档基底，保留原值。

### 交通

- [英国殖民部名录 1901 年卷](https://archive.org/details/ldpd_11897910_001) 第 272、276 页、[Belfield 1902 年手册](https://archive.org/details/handbookoffedera01belf) 第 61 页、[1900 年远东通商口岸年鉴](https://archive.org/details/cu31924014072791) 第 265–276 页、[Jennings 旅行指南](https://archive.org/details/jennings-guide-to-singapore-penang-malac) 第 34–46 页及 [1901 年《霹雳政府公报》第 14 卷](https://archive.org/details/perak-govt-gazette-1901v14) 互校。[区间与统计范围](../data/staging/historical_1900/transport/malaya_rail_scope.tsv) 分开列出设施、年度总计和各版本差异。公报按 PDF 页序 527、557、707、871 定位，分别为行政报告第 48 节、附录 G 第 49 页、铁路报告与联邦报告第 9 节。
- 威省线由霹雳铁路经营，联邦报告将线路归殖民地另计。1899 年 11 月 1 日票价表所载北赖至大山脚 7 英里、Krian River 至 Parit Buntar 3 英里，与[财务表](../data/staging/historical_1900/transport/perak_rail_accounts_1899.tsv)当年营业 10 英里相符。年报正文按次年 23 英里减当年新增 14 得 9 英里，财务表次年作 24 英里。两种口径对应 14.484096 和 16.093440 公里，换算位数不表示原始测量精度。采用开局已有营业及计价里程 10 英里。蒸汽渡轮计入收支、不计里程。威省净收益按财务表脚注记负数。马来联邦雪兰莪里程仍有前后年度差异，联邦总里程暂缺校准。
- 柔佛麻坡线依远东年鉴及 [The Muar State Railway](https://web.archive.org/web/20080316042220/http://searail.mymalaya.com/Johore/MSR.htm) 所述 1890 年 8 英里及 1894 年延线 3 英里。新山[早期木轨铁路](https://web.archive.org/web/20080316042220/http://searail.mymalaya.com/Johore/JWR.htm)已废止，不计后来联邦干线。[列车资料](../data/staging/historical_1900/transport/muar_operations.tsv) 为首期编组、订购与后续班次，首期所列车费没有独立生效日，均不能视作元旦车辆清册。
- 两处紧凑表同步修正 `rail_route_km`。柔佛取 18、海峡殖民地取 16，`rail_lower_km` 和 `rail_upper_km` 沿原表取整后乘 0.85、1.15 再取整，分别 15–21、14–18。此为设定的范围。正式运输里程由 `transport/historical.rs` 读取，影响交通服务需求，未改变开局经济基底字段、港口、站点或运输参数。

### 财政、贸易与通信

[年度收支与贸易](../data/staging/historical_1900/economy/malaya_accounts_1899.tsv) 中殖民地与市政分开，联邦与各邦分开。雪兰莪手册第 75 页进出口额与名录第 276 页不合，保留异文。后者四邦合计与手册第 9 页联邦数字相合。[邦间借款](../data/staging/historical_1900/economy/malaya_public_loans_1899.tsv) 只有原表明记连息的两笔标明含息。币种为当地银元。[货币与储蓄](../data/staging/historical_1900/economy/straits_money.tsv) 中银行券年平均数不与政府纸币期末数相加，法偿规则采取名录编纂时所载口径，尚未据各项具体法规逐日还原。

[货种](../data/staging/historical_1900/economy/straits_trade_1899.tsv) 和[贸易对象](../data/staging/historical_1900/economy/straits_partners_1899.tsv) 包括转口。殖民地主要港埠自由贸易，按注册吨征灯塔费。1 担（pikul）合 100 斤或 133⅓ 英磅，匹、箱、吨不按同值折算。商品 ID 表示种类关系，空白表示未找到同口径商品。[气候](../data/staging/historical_1900/resources/straits_climate.tsv) 将长期均值与 1899 年记录分开。各表中 `district_candidates` 仅指今日地区底图的近似索引，未按现代行政区分摊。

[邮费](../data/staging/historical_1900/transport/straits_postage.tsv)、[船籍、进出港与邮电](../data/staging/historical_1900/transport/straits_communication.tsv)、[邮船、电缆和陆线](../data/staging/historical_1900/transport/straits_links.tsv) 采用殖民部名录第 271–273 页。未列具体年代的描述标 1901 年卷，不能据此认定元旦班次。港口船籍与进出港流量口径相异，后者不含本地传统船只。新加坡港用既有运输节点，`related_segment` 表示同方向关系，往马尼拉的航班经西贡。

## 各国与殖民地的铁路里程

[取值及出处](../data/staging/historical_1900/transport/rail_opening_lengths.tsv) 逐项列原数、单位、参考期和取整值。38 个统计区中，法属印度、葡属印度只有独立史料行，其余 36 个经济体同步更新经济和运输两张紧凑表的三个铁路里程字段。优先用原始本国统计单位，1 英里折 1.609344 公里。如原表已列公里且无更直接的本国表，用其公里数。沿用上节所述模拟上下界。年度资料只给出年份时保留年精度。两端日期间里程相同用作近似，未假定各日无变化。

- [英国贸易委员会殖民地统计摘要合订本](https://archive.org/details/statisticalabstr3638grea) 第 37 卷（1900 年，表 25，第 202–211 页）、第 38 卷（1901 年，Cd. 751，表 26，第 216–225 页）。[官民里程与收支](../data/staging/historical_1900/transport/british_possessions_railways_1899.tsv) 标明卷次和印刷页。以新版为主。第 37 卷印度、锡兰和第 38 卷毛里求斯的 Rx 是十卢比单位。空金额表示未采得同口径金额，较早版与较晚版不相加。
- 塞拉利昂 1899 年 5 月 1 日公开客货营业，仅取至松戈的首段。延至 Rotifunk 在 1900 年，见[英维铁路史所列里程](https://en.wikipedia.org/wiki/Sierra_Leone_Government_Railway)。拉各斯在两卷脚注中均明确有 60 英里开放交通，旧版另记政府尚未接收。[殖民部名录](https://archive.org/details/ldpd_11897910_001) 导言第 xxix 页说明此后客货已达阿贝奥库塔，第 194 页所述通向伊巴丹的铺轨进度不作当日营业里程。开普殖民地官营 1,990 英里亦见名录第 118 页。战时线路可能无法通行，不用营业长度表示可输送量。
- 加拿大同年官民划分因租赁调整 169 英里，合计不变。统计截至 6 月，暂保留原开局估值。英属圭亚那 36 英里之外的 18½ 英里在名录中明确从 1897 年初营业，后延线与西海岸线不另加。名录与统计摘要收支统计期间可能相差一个季度，1900 年 3 月报表无法证明 60½ 英里在元旦已全数通车。另见[线路沿革](https://en.wikipedia.org/wiki/Rail_transport_in_Guyana)。牙买加私营线由政府接管的年份为 1900，参见[历史概述](https://en.wikipedia.org/wiki/Rail_transport_in_Jamaica)。纽芬兰按政府所有、租给公司经营登记。
- 澳大利亚各殖民地分别查报表，详见下节。新西兰次年 3 月的数值单列。
- [外国统计摘要合订本](https://archive.org/details/statisticalabstr2930grea) 第 29 卷（1903 年，Cd. 1796，表 24–25，第 252–273 页）、第 30 卷（1904 年，Cd. 2202，表 25，第 260–261 页）。[分国数据](../data/staging/historical_1900/transport/international_railways_1899.tsv) 中共同记载标两卷，有异分别列出。比利时从第 29 卷境内表取值，舍邻国境内 28 公里。德国不含窄轨的财政年度数、仅指欧洲部分的俄国里程、葡萄牙不含地方窄轨的里程、奥匈两部之和、埃及国有铁路等，均不足以直接替换全年末全境数。瑞挪两国年结日期不同。保加利亚、塞尔维亚旧历年终在公历元旦之后。中国 1899 栏未报数，不能据此作零。
- [英国统计摘要第 48 卷](https://archive.org/details/op1254312-1001) 表 72 及[美国统计摘要 1900 年卷](https://fraser.stlouisfed.org/docs/publications/stat_abstract/sa_1900.pdf) 表 100–101 均以英里计。英国 21,700 英里与外国摘要一致。美国原表引 Poor’s Railroad Manual，列 190,833.41 英里，外国摘要列 190,818 英里，采用本国汇总。两者与截至 6 月底的年度量分列。
- [英属印度统计摘要合订本](https://archive.org/details/india.history.resource.108757) 第 37 卷表 116–117，第 136–138 页。修订后全印 23,504 英里，含标准宽轨 13,461、米轨 9,404、特殊轨距 639。原表的 5 英尺 6 英寸是印度当地标准。与旧版的差别涉及新增特殊轨距线和扣除加尔各答港务局铁路。先扣除表中外属线路再用作英印含土邦境内的营业里程。葡属和法属部分只计此表单列的线路。
- 国内网络等级 `network_class` 影响接驳费与运力。早期生成工具曾依里程分级，但原始运输表已存在手动差异，尤其澳大利亚各殖民地沿用全澳等级。更正里程后纽芬兰等地也不必然匹配早期等级界限。等级、线路容量、成本、风险、置信度与港口指数保持原值。

### 缅甸、印度土邦与英印统计边界

[英印铁路明细](../data/staging/historical_1900/transport/india_railways_1899.tsv) 依英印第 37 卷表 117 的 1899 年末栏，保留有里程的线路。原表国家线路 18,153 英里、担保公司 1,304、受助公司 1,400、土邦铁路 2,573，合计 23,430 英里，另有外属 74。星号表示公司经营，空白不据此推断国营。Bengal Central、Bengal and North Western 两条属于公司，原表为统计方便归入国家线路。Bhopal–Itarsi 分两类列出 13 与 44 英里，不能按名称去重。

- 国家线路中的 Burma 993 英里系公司经营。Southern Mahratta 1,458 英里含迈索尔段及 Guntakal 至迈索尔边境段。各土邦线路是原统计分类，不能视作各土邦境内所有铁路。Jodhpur–Hyderabad 所指信德海得拉巴，未关联德干海得拉巴土邦。另列的 Nizam’s 和 Hyderabad–Godavari Valley 才与后者相关。`related_task_ids` 仅提示地区关联，不能按每个 ID 再累加。
- 正式运输表的 `river:irrawaddy` 覆盖仰光、卑谬、曼德勒，归 `cshapes_gw_750`。缅甸、各土邦无另一个正式铁路总量行。经济人口表还将 `ft_aden_and_socotra` 56,085 人、`ft_bahrein_ottoman_empire` 66,589 人记入这一市场。英印普查比较区域也排除若干边区，铁路、居民和市场三种范围不宜等同。

### 澳大利亚六殖民地

[铁路分段与范围](../data/staging/historical_1900/transport/australia_rail_scope.tsv) 及[营业资料](../data/staging/historical_1900/transport/australia_rail_traffic.tsv) 取各殖民地官方统计册、铁路局年报和 T. A. Coghlan 的《A Statistical Account of the Seven Colonies of Australasia, 1899–1900》。澳大利亚统计册部分扫描件标 CC BY-NC-ND 4.0。此处引用原始公共统计事实和页码，不附影印件。以每英里 80 链计算，不按城市或人口分配。原先按人口拆分的六项合计 22,000 公里，本次逐辖区取整合计 20,649 公里。手册第 641 页的 12,995 英里汇总含晚至 1900 年 6 月的报告及若干非正线长度，与元旦口径不相同。

| 殖民地 | 最接近开局的营业英里或估值 | 折合公里 | 口径 |
| --- | ---: | ---: | --- |
| 新南威尔士 | 2,820 | 4,538 | 1900 年册第 960 页 12 月底季报 2,736 加民营 84。到 Manilla 的支线已通，至 Gravesend 的续段次年 2 月才通。手册的民营 85 另含 Warwick Farm 赛马场一英里。 |
| 西澳 | 1,632 | 2,626 | 两期年中官营数相同，暂取 1,355。手册第 640 页明确排除不对外营业的矿业、木材等专线，另取 Midland 277。Great Southern 早已收归政府。 |
| 南澳 | 1,881.95 | 3,029 | 1899 年册表 65 印刷合计前部缺字。逐系统小计 236 英里 72 链、252 英里 36 链、1,008 英里 24 链、215 英里 78 链及 10 英里，另计 12 月 16 日收购的 Glenelg 12 英里 66 链，得 1,736 英里 36 链。表 68 记 1,737 英里。另加北领地 145½ 英里。 |
| 维多利亚 | 3,149.5 | 5,069 | 1899 年册第 261 页年中开通 3,143½ 减停运 56。另计统计册排除、铁路局第 13 表收入的 Dookie 至 Katamatite 17 英里。9、11 月新开两段 26½ 和 18½。1900 年 3 月延线与当年恢复营业的路段未计。 |
| 昆士兰 | 2,800 | 4,506 | 英国摘要与新西兰年鉴年末数字相同。未加 Mareeba 至 Chillagoe 民营在建里程。 |
| 塔斯马尼亚 | 547.25 | 881 | 1899 年册第 226 页全岛 12 月 31 日在营 547¼，全年平均工作里程 545。在建 48½ 英里及霍巴特、齐汉市内轨道分别列出。 |

[南澳车辆](../data/staging/historical_1900/transport/south_australia_rail_stock.tsv) 依同册表 66，范围不含 Palmerston。1,600 毫米轨距的 164 台机车包括两台起重机车和两台货运动力车。维多利亚和南澳共有的 30 辆客车只列一行。轨距列按最接近毫米登记。新南威尔士营业资料只取 1899 年第四季度，塔斯马尼亚为全年，后者货吨含矿物。

## X1 未定区的实地定位线索

[旧表](batch-x1-district-resource-evidence.tsv) 的 330 个未决区对应 73 个游戏市场。[区位表](../data/staging/historical_1900/resources/district_footprint_context.tsv) 的 `admin_id` 沿用资源表。原点、登记范围、干地代表点和当地生产证据各自独立。市场栏沿用资源表的结算归属，登记与法定栏原样取[正式二级政区包](https://github.com/ryoumiyahayato/wwo/releases/tag/untagged-3af6a70830bd1f7420f8)的 `world.json` 中 `admin.registration` 与 `admin_state`。法定栏 189 个空值，不能解释成无主地。坐标为东经、北纬十进制度，负值分别为西经、南纬，保留小数供定位，精度受原轮廓简化与栅格分辨率限制。

- 旧点按[正式水陆资料 QWG](https://github.com/ryoumiyahayato/wwo/releases/tag/global-shoreline-audit-20261120) 分类，279 个陆地、35 个海洋、16 个内水。另按 `world.wcm` 政区层的 16,384 × 8,192 网格定位，85 个归本区、192 个归其他区、53 个没有区号（0）。159 个点与至少一条已有正值区轮廓相交。80 个旧点同时在自身轮廓内、属本区网格、属陆地且未触及正值区。水面信息来自 QWG，区号不决定水陆。水陆层也不能还原 1900 年潮位或河道。
- 轮廓按原环并集处理，对自交环分解取面。与[地区资源表](../data/world_map/historical/district_resources_1900.json)四项面积及岸长中已有任一正值的轮廓相交，按交集的并集去重。[分区交叠](../data/staging/historical_1900/resources/district_overlap_components.tsv) 计 24 区、32 对，逐对面积不能相加，例如罗斯和克罗马蒂同时碰到多套边界。用平均半径 6,371.0088 km 球面，沿经纬线性插值边积分，数字保留到 0.000001 km² 以区分窄片和共边计算误差。交界上的舍入零碎片不列。面积包括水面，不能换算成耕地、林地、牧场或采集岸段。
- 在余下面的各连通片取内部代表点及九等分纬带中线截段的中点，记录抽到的陆地、海洋、内水**点数**，相同点在片内去重。点数无面积权重。代表点优先选原区栅格中心，须同时在余下面内且为干地。对旧表有独立干地的区，截段未取得这一中心时再定位余下面范围的本区干地中心。其次留本区的非中心干地点，最后留未获本区栅格号的干地点。在同类中优先取面积较大的片。代表点仅供查找沿岸、绿洲和农地等地点，不指认当时设施，也不移动原点。

| X1 情形 | 余面内本区干地中心 | 本区干地非中心点 | 干地点无区号或属其他区 | 仅抽到水 | 轮廓已覆盖 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 213 个有独立干地中心 | 201 | 4 | 7 | 0 | 1 |
| 117 个无独立干地中心 | 0 | 0 | 105 | 12 | 0 |

后两组干地点合计 112 个，97 个落在他区格内，15 个无号。仅抽到水的 12 区仍缺更细的同期岸线资料。阿曼 `6673` 的原点触及 `9512`，后者覆盖约 16,924.46 km² 轮廓，余面在上述精度下为零。旧表的 3 个独立干地中心不能证明另有 14.17 km 可采岸段。其余 212 区有过独立格记录，其中 11 区没找到同时落入余面的本区干地中心。以上均不将资料缺口写成真实资源零。

[代表点周围的 HYDE 1900 估计](../data/staging/historical_1900/resources/district_reference_hyde.tsv) 只收 201 个归本区的陆地中心所处的 194 个不同 5′ 来源格。向南从 90°N 起算行，向东从 180°W 起算列，首行为 0、首列为 0。181 格有本底土地观测。以公顷记整格估计，来源及分项同上文“农地与灌溉”。多个区共一来源格时列出所有区号。跨区地块、海岸像元及灌溉分布还需地方史料，不按代表点赋给某区。

329 个原轮廓是 [Natural Earth 5.1.2](https://github.com/nvkelso/natural-earth-vector/tree/v5.1.2) 的 2022 年地理替代，公有领域。第 520 区取 [OS/DCLG 历史郡界](https://docs.os.uk/os-downloads/products/areas-and-zones-portfolio/boundary-line/boundary-line-downloads)（约 1888/1890 年，苏格兰参照 1940 年测绘），OGL v3.0。Contains OS data © Crown copyright and database right 2026. Ordnance Survey Historic County Boundaries.

相交区与落点索引沿用上述发布包的 `administrative_sources` 各源、年代及许可，资料附表不含原图层。包括 [Kessler 与 Markevich, Electronic Repository of Russian Historical Statistics, XVIII–XXI centuries, Version I, 2020](https://ristat.org/)，[IISH, Russian Empire Historical GIS Maps (1897), Rombert Stapel](https://doi.org/10.34894/NQOASN)，[Victor Gay, Mapping the Third Republic, Historical Methods 54(4), 189–207, 2021, TRF-GIS v2.0](https://doi.org/10.7910/DVN/98ERPB)（CC BY 4.0），[CODH、筑波大学及国土交通省，1920-12-31](https://doi.org/10.20676/00000447)（CC BY 4.0），[加拿大自然资源部，1898](https://open.canada.ca/data/dataset/e88ce995-b69a-4595-a752-bb06b061b5a3)（加拿大开放政府许可），IBGE《Evolução da Divisão Territorial do Brasil》1900 年复原，[Arabia 1900](https://www.gutenberg.org/cache/epub/63928/pg63928-images.html#Arabia)。涉及 [Newberry Library, Atlas of Historical County Boundaries](https://publications.newberry.org/ahcb/)（CC BY-NC-SA 2.5）、[Lurtz、García Villa 与 Dillow, Digital Administrative Atlas of Mexico in 1900](https://doi.org/10.7281/T1/2QCZXM)（CC BY-NC 4.0）和上文 CShapes 的派生资料限非商业，保留原许可与适用的相同方式共享条件。

## 香港、九龙和租借新界

[《The Chronicle and Directory for China, Japan, Corea, Indo-China, Straits Settlements, Malay States, Siam, Netherlands India, Borneo, the Philippines etc.》1900 年版](https://archive.org/details/directorychina1900) 以下简称《行名录》。另据殖民政府 [《Historical and Statistical Abstract of the Colony of Hong Kong 1841–1920》1922 年版](https://archive.org/details/hist-stat-abstract-hk-1922/page/n42/mode/1up) 第 31–32 页和 [《Colonial Office List》1901 年版](https://archive.org/details/ldpd_11897910_001/page/180/mode/1up) 第 179–182 页。目录的出版年份只说明当时已有记载。未标开工日的设施不能据此推定元旦产量。

- [19 个未决区的地点线索](../data/staging/historical_1900/resources/hong_kong_district_localities.tsv) 对应 `gap:hong_kong`，原结算市场均为 `qing_empire`。香港岛、1860 年《北京条约》割让的九龙范围、1898 年租借部分要分开。《行名录》第 306–307 页记 1860 年和原定接收日期，政府汇编第 32 页记 1899 年 4 月 16 日大埔升旗、11 月 13 日结束在深圳的占领。九龙寨城的条约例外、1899 年 5 月英军行动与英方随后单方面管辖主张均不推广至整个九龙城区。现代区名只作查找线索，不把填海后的岸线及分割的现行辖区视为当年行政、厂址或产权边界。
- [土地与生计](../data/staging/historical_1900/resources/hong_kong_land_use.tsv) 区分稻菜、林木与植树、花岗石开采、深水湾耐火黏土及其加工、渔船使用港湾和渔村。筲箕湾、香港仔、大屿山、南丫等有文字证据，未见与具体岸段等长的捕捞权或产量。[蓄水](../data/staging/historical_1900/resources/hong_kong_storage.tsv) 中大潭扩建年份、黄泥涌完工库容均有异文。黄泥涌在《行名录》第 302 页为 2,700 万加仑，在政府汇编为 3,399.4 万加仑，后者与全市 1897、1899 报告总容量差额相符。优先用官方总数描述系统蓄水能力，不能把分项、扩建增量和总容量相加或作元旦存水量。[香港天文台观测](../data/staging/historical_1900/resources/hong_kong_weather.tsv) 摘取香港天文台发布的 1899 各月均值、月雨量、12 月 31 日和元旦单日值。月表最高最低温为日高低温月均值，单日气温为当日极值。缺露点、湿度和云量时不插补。
- [企业](../data/staging/historical_1900/industry/hong_kong_companies.tsv) 分出总经理行及代理，[厂址](../data/staging/historical_1900/industry/hong_kong_facilities.tsv) 保留原地名。无公司名的活动不另造业主。青洲英坭在澳门列有厂址，政府汇编又记鹤园 1899 年开产，未由前者推断两厂同时满负荷生产。[工厂史](../data/staging/historical_1900/industry/hong_kong_works_history.tsv) 将扫杆埔纱厂 1899 年 6 月 1 日开工、当月 1.2 万在转纱锭与名义 5 万锭分列。九龙起重机的 70 吨只指起重能力。
- [船坞和滑道](../data/staging/historical_1900/transport/hong_kong_docks.tsv) 长、入口宽、槛上或龙骨墩上水深均按英尺，保留潮位和长度基准。[出入港](../data/staging/historical_1900/transport/hong_kong_shipping.tsv) 为 1898 年载货、压载分项，原列吨数属船舶吨位，不能读成货重。《行名录》第 309 页的载货与压载出入吨位合计 16,879,487，和《Colonial Office List》第 181 页 17,265,780 不合，保留来源差异，不混合计算。前者分项与同页旗籍表的统计边界也待核。[通信及航线](../data/staging/historical_1900/transport/hong_kong_services.tsv) 用 `maritime_corridors_1900.json` 中已有的港口键定位。1901 版德国北德意志劳合和奥地利劳合合述月班，保留 1900 版不来梅邮运两周一班的分航线口径。西江轮船的 tri weekly 按一周三班解读，英格兰来信约 31 天指全程。山顶缆车不计入干线铁路。
- [汇兑、货币和财政](../data/staging/historical_1900/economy/hong_kong_money.tsv) 把英镑旧制每元 1 先令 11 又 7/16 便士等按每先令 12 便士转写。英国输入辅币的累计面值、留存率估计与六大银行发行的流通券是不同口径。原报列香港的国际铸币量不表示造币厂仍在本地营业。自由港每年约五千万英镑的贸易额属估计，不能作为海关实录或政府收入。

## 共同的开局经济参数

[市场参数分区表](../data/staging/historical_1900/economy/market_assumptions_by_unit.tsv) 将 [151 个经济单元](../data/alpha/historical_world_economy_1900/countries_compact.json) 按 `entity_id` 对应到 [国内交通](../data/alpha/historical_transport_network_1900/transport_compact.json)、[信用附表](../data/formal/build494/credit.json) 及下文美国财政部的同名货币统计行。[同值分组](../data/staging/historical_1900/economy/market_shared_inputs.tsv) 按所列字段逐列组合，保留至少两行同值的 26 组，三种分组可交叉。按经济单元定位，不代表政府或货币区与之同境。

- [原始经济目录](../data/alpha/historical_world_economy_1900.json) 的范围和汇总仍描述最初 50 个经济体与 8 项余量。现在链接的是扩展过的 151 行表，不能叠加原来另计的荷属东印度、英属非洲和马来亚等人口。Rust 读表入口为 `formal_bootstrap/opening.rs:1290–1335`，没有按原目录的 4,500 基点门槛或 `formal_simulation_allowed` 筛除市场。
- 96 行共用每人 600（2011 年国际元口径）、农业指数 10、工业 1、总体置信度 1,000 基点，并带城镇占比 1,000 基点及 `rural_subsistence` 模板。共同低置信度设定来自压缩表 `common_methods.wave1_a_additions`。埃塞俄比亚、尼泊尔与利比里亚也记 600，但组合和来源组不同。原分档由 `tools/build_1900_world_economy_estimates.py` 的 `budget_id` 按收入划分，不能据此断言用同一模板的 104 个市场居民消费结构相同。
- 原生成资料 `RESOURCE` 无专项记录时取煤 25、铁矿 30、铜矿 20、石油 5、木材 30，当前有 39 行取此组合。另有 28 行五值全零。两组都不能当成矿山调查。新市场零值反映缺校准，地区物理量和开采资格另有出处。原表的钢产量、折煤能耗由 `formal_population/workforce.rs:98–123` 作 1900 年参考值，开局存货取独立的分类指数。锻钢、钢材、钢轨重量、原煤产出和折煤能耗各自独立。
- 96 行原表的内河公里、港口和商船指数均为零。实际国内交通表中其中 76 行港口指数非零，7 行内河公里非零；`transport/historical.rs` 将港口指数用于接驳和容量分配。港口数量、船舶吨位或水运货重没有与该指数同义的原始计量单位，暂保留两套值。可直接按史实改的是同辖境、同截点、同统计范围的营业铁路长度，见前述铁路分表。

[商品与住户单位](../data/staging/historical_1900/economy/catalogue_and_household_units.tsv) 交叉列出 [67 个商品或服务](../data/alpha/commodity_market_1900.json) 与 [住户需求](../data/alpha/household_demand_1900.json)。单位、重量、每百万人每日量、基础生丁价、收入弹性基点及目标天数由各地共享。40 种列入住户分档（13 生存、15 普通、12 富裕）。其余空栏表示住户表没有这个键。五类住户共同使用 `formal_household/demand.rs` 的七天储蓄摊用期。阶层偏好、保留天数、阈值见原表，均为游戏假定。目录基础价相同的组合有七组，例如玉米和木材同为 95，不能据此合并单位或套用一地零售价。

`formal_macro.rs:438–468` 先用基础价与需求、产能指数给出开局量。随后 `formal_bootstrap/opening.rs:652–669` 与 `formal_macro/local.rs:981–1045` 按地区篮子、作坊投入产出和企业订购等处理部分存量和报价，重汇地方仓库。因而共同输入不能说明实际开局市场完全同价、同库存。旧 `build494/wages.json` 经 `formal_bootstrap/bulk_trade/startup_494.rs` 作首批原料询价和七日支付能力参考，不能将该列解释为个人日工资或普查年薪。

## 货币统计与政府账户

美国财政部 [《Annual Report of the Secretary of the Treasury》1900 财年卷](https://fraser.stlouisfed.org/title/annual-report-secretary-treasury-state-finances-194/annual-report-secretary-treasury-state-finances-fiscal-year-ended-june-30-1900-5546) 的造币局报告第 283–287 页另列两组原始估计。两表数值按原报美元，点线留空，`source_row` 为第 284–285 页横跨两页的行号。各表的来源脚注分别编号。

- [1900 年元旦货币存量](../data/staging/historical_1900/economy/treasury_money_stock_1900.tsv) 按 36 组统计区分别记原报本位与货币单位、银金重量比、估计人口、金、无限法偿银、有限法偿银、银总额和无金属覆盖纸币。银总额和两分项择一使用。本位沿用美国造币局分类，未推定实际兑付能力。金本位分类下仍有银币存量，未列某项也不证明当地没有流通。美国金项包括夏威夷 400 万美元。芬兰、挪威和瑞典单列。南非共和国独立列项，不由表中缩进推断元旦英国管辖。
- 货币表 `a` 为经美国代表取得的报告，`b` 为造币局估计，`c` 取 1900-01-06 伦敦《Statist》，`d` 取 C. Cramer Frey，`g` 取 1900-01-05《L’Économiste Européen》，`h` 取 1900 年 2 月巴黎《Bulletin de Statistique》，`i` 取纽约《Bankers’ Magazine》1900 年 6 月第 823 页及日本银行 1899 年报，`j` 取英印 1900 年财政商业统计第 194 页。同一格两来源并列时记 `ab`。第 27 行 `e` 指南美金本位归类排除玻利维亚、哥伦比亚和厄瓜多尔，不能据此确定每国金额。第 36 行 `f` 合列亚丁、丕林、锡兰、香港、纳闽及海峡殖民地，不能拿 2.42 亿美元银额代替新加坡的库存。南美、中美、澳大拉西亚及此合计行不作单国匹配。
- [第 286–287 页](https://fraser.stlouisfed.org/docs/publications/treasar/AR_TREASURY_1900.pdf#page=435) 记西班牙以官方银额替代往年非官方估计。英印金项只指新币法下收存的金，1899 年 9 月 15 日法令按 15 卢比兑 1 金镑，银项更换折价使估算美元值下降，不能全作流出。
- [欧洲发行行及国库](../data/staging/historical_1900/economy/treasury_european_banks_1899.tsv) 按另表 23 组单位列金铸币及金块，附 1892、1898 年末值。脚注 `a` 仅英格兰银行发行部。`b` 苏格兰、爱尔兰还含辅银，来源同 `f` 的 1900-01-05 及 02-16《L’Économiste Européen》。`c`、`g`、`h` 分别为 12 月 23、22、15 日。`d` 为法国财政部 1900-02-01《Bulletin de Statistique》，`e` 为 1900-01-06《Economist》与《Statist》。意大利三行合计，俄国含国库，德国战争基金另列。希腊行名照录，未将其指向后来成立的同名央行。机构子集与上表国别金项不可相加。

[货币开局](1900-opening-money-and-bakehouses.md) 引用全球总数。当前 `formal_macro/opening_money.rs` 把金属五分之一留作备付，按市场人口及收入权重分配；没有按上述 36 组估算逐国派款。45 个信用发行方的 `formal_currency/banknotes/sovereign.rs:31–52` 仅从 `build494/credit.json` 取 `issuer`、`regime` 和 `rediscount_window`。其中 10 行明示再贴现，另 35 行缺省。K、G、Q、P、L、M 分组及 `gold`、`silver`、`circulating`、`expected` 均不能由上述持有量直接更新。

`formal_finance.rs:70–82,703–709` 未单设政策时取国内 10 基点、进口 500 基点，危机免税、条约及双边规则另见 `formal_trade/bilateral_rules.rs`。不能把财政收入除进口额当成这些税率。旧说明的国库 28 天与当前 `formal_bootstrap/opening.rs:802–856` 有差异。后者在辖区分配前先比较 90 天周转额按国内率计算的目标与当地流通额二十分之一，再考虑政府的 90 天指定开支。只是资金目标，不能据此复原各国年度财政收支、法定税率或即期国库余额。以上共同参数及储备机制均未改动。

## 1899–1900 年煤铁与机车

[美地质调查局统计](../data/staging/historical_1900/industry/iron_coal_steel_1899_1900.tsv) 保留《Mineral Resources of the United States》1900 年卷第 91 页的美国明细与 1901 年卷第 113–114 页的国际栏。两年均为全年。未注明进出口、消费或装运时为生产。英制长吨 2,240 磅，美制短吨 2,000 磅，公吨 1,000 千克，钉子以每桶 100 磅计。机车数、车辆数与商品重量不等价。古巴装运量、美国自古巴进口量口径有别。合计和子项不可相加，尤其是美国独立工厂与其中的具名厂、美国生铁与所含镜铁和锰铁、煤与各煤种。空栏为表中无数。任务键仅给检索范围，例如苏门答腊不代表全荷属东印度，瑞典不含挪威，亚洲土耳其不含整个帝国。煤与褐煤合报的行保留原范围，不能直接折为煤当量。

[钢产量异文与修订](../data/staging/historical_1900/industry/steel_output_1900.tsv) 中四条 `reference` 对应压缩经济表的 `steel_output_tonnes`。每磅按 0.45359237 千克折算，取最近整公吨。其余行保留原统计对象供对照。压缩表中生产的共用方法加列了钢铁年报，未改动折煤能耗、产能指数、置信度或旧版统计快照。该列仅在 `formal_population/workforce.rs` 的 `historical_production_reference` 中作为年度参考读取，不能用 1900 年全年产量推定元旦库存、单日产能或当日已知信息。

- 美国的 10,188,329 长吨含转炉、平炉、坩埚及其他钢。美国《Statistical Abstract》1901 年版第 366 页表 91 分列后两项。加拿大的 23,577 长吨据地质调查局 1901 年卷第 109 页为转炉和平炉钢锭与铸件。
- 法国采用 1901 年卷第 113 页的各类钢合计。转炉与平炉合计 1,565,164 公吨，与 Swank《Iron and Steel, Iron Ore, and Coal Statistics》第 27 页经 Pinget 修订的数字一致，另有其他钢 30,377 公吨。比利时采用该书第 31 页和英国《Statistical Abstract for the Principal and Other Foreign Countries》第 30 号第 329 页相符的 655,199 公吨。原报 654,827 公吨并列留存。
- 英国另表仅大不列颠，坩埚等含估计且不含铸钢件。德卢合表的 6,361,650 公吨为成品及半成品，6,645,869 公吨为钢锭及铸件。俄国覆盖范围、意奥工序及西班牙其余工艺未明，均未调整。
- 法国《Annuaire statistique de la France》1901 年卷第 206 页表 II 把钢按钢轨、商用及特种材、板材统计。其 [制品产量与均价](../data/staging/historical_1900/industry/france_metallurgy_output_1900.tsv) 为 1,226,537 公吨成品钢，另列生铁、熟铁。原报法郎价值与均价分别照录，空栏不倒算。钢类合计和各工艺分项重叠。[投入及设备](../data/staging/historical_1900/industry/france_metallurgy_inputs_1900.tsv) 中 239 家在产厂为全行业合计，工人为平均人数，动力按原书公制马力。熟铁原料数末位欠清，未录。
- 费城鲍尔温机车厂沿用厂名，1896 年合伙商号与年产见[企业沿革](../data/staging/historical_1900/industry/enterprise_history.tsv)。[海外采购](../data/staging/historical_1900/industry/baldwin_locomotives_1899.tsv) 据《History of the Baldwin Locomotive Works, 1831–1902》第 88 页。英国三笔为合同，法国与阿尔及利亚两笔为订单。巴伐利亚两台样车明确于秋季制造，均未据此推定交付或营业量。

## 英国属地的财政、通信、船运与贸易

英国贸易委员会[第 38 号属地统计摘要](https://archive.org/details/statisticalabstr3638grea/page/n638/mode/1up) 于 1901 年编印，以下年数与脚注只适用于本号。影印合订本须加 639 才是网页叶号。各表按刊载统计区，`task_id` 作关联键。独立统计的地区不可并入相邻市场，也不依据统计表的排列推定主权。

- [计账汇率](../data/staging/historical_1900/economy/british_possessions_sterling.tsv) 抄自第 7 页。旧便士 240 折一英镑，分数栏保留精确比例。卢比、银元及金元的换算只适用于本书。香港及纳闽银元取 50 便士，香港本地报表 1899 年平均行情为 23.5 便士，两者用途不同。毛里求斯及塞舌尔的本币金额以十卢比为一单位，毛里求斯公债特注原报英镑。
- [45 个辖区的公共账目](../data/staging/historical_1900/economy/british_possessions_accounts.tsv) 取表 2 至表 6 的 1899 及 1900 两栏。按原注补年界，无明确注记时只留印刷年份。次年 3 月底结算的英印、新西兰、牙买加、英属圭亚那补录 1898 栏至 1899 年 3 月底。表 3 总支出排除表 4，表 4 有些地区包括全部借款支出。表 5 按进出口税，海关总收入、包税权或特许费等例外见行注。表 6 主栏公债余额与注 a 的另列票据分开。不能将债务余额和年度收支相加，也不能把拨款、海关或移民基金分项再计作独立收入。无数字的破折号留空，两年均无数字的不另录行。英属圭亚那、直布罗陀和马耳他 1900 年海关栏污损。塞舌尔债务的币种未定。
- [电报和电话](../data/staging/historical_1900/transport/british_possessions_communications.tsv) 据表 27、28。一般取年末线路英里，注明 `wire_mile` 者为导线长度。次年 3 月及 6 月止的另取上一个年度。新西兰、英属圭亚那、牙买加和纽芬兰等地的铁路、海缆、政府专线收录范围各自不同。电话表排除与电报共线的部分。黄金海岸同线电话 28 英里不另计，百慕大政府电话计入电报，私人公司的里程未知。海峡殖民地注明计入 1,205 英里电缆，不能另加。
- [船舶进出吨位](../data/staging/historical_1900/transport/british_possessions_ship_tonnage.tsv) 各列依次来自表 7 至 11，对页脚注需同读。一般排除沿海运输，澳洲各殖民地之间的航运仍在内，香港排除中式帆船。海峡殖民地按船籍和总表均不含辖内互航，且不含军舰、运输船和游艇。帆船及蒸汽船两表含辖内互航，所以不能代替总表。该地 1899 年总数尾数可参照[第 37 号第 19 页](https://archive.org/details/statisticalabstr3638grea/page/n332/mode/1up)。加拿大海外贸易与美加湖河运输分别记录。进港与出港都会登记，英国船、外国船和按动力分组的吨位分别与总量有重叠。
- [经苏伊士运河的蒸汽船和货值](../data/staging/historical_1900/transport/suez_steam_trade.tsv) 据表 12。英印按次年 3 月底，其余按表列年度。海峡殖民地和纳塔尔不含金银条块及铸币价值。锡兰专列补煤停靠船次，不与第一行相加。同一船如停靠多个殖民地会在各地分别登记。只关联合适的既有运河段 `sea:eg_port_said__eg_suez`，不分配到未列明的单个港口、船队或航次。

- [贸易额](../data/staging/historical_1900/economy/british_possessions_trade.tsv) 据表 13–18，第 32–43 页。42 个统计区各分进出口，取 1899 栏。英印、牙买加和英属圭亚那截至次年 3 月，再列 1898 栏供比较。每项链接右页，左页另有部分脚注。总额通常含金银条块和铸币，英国项通常也含，两者与金银项交叉。英国项是当地报告的对英贸易。毛里求斯和塞舌尔按第 7 页用十卢比。没有数字或未分报的栏留空，香港无报表，直布罗陀和马耳他报表不全。
- 英属新几内亚出口总额不含黄金，金银项另用澳洲从当地输入黄金的价值。纳塔尔把南非内陆经港转运的黄金列为出口且不列进口，另有经港运往内陆的货物列为进口。加拿大金银出口栏未计与含金石英合报的金粉、金块。澳洲各地含殖民地间贸易。安提瓜出口总额数字污损处可对照第 37 号第 37 页。特立尼达含多巴哥，同书第 192 页还说明转船范围。

这些表比较的是辖区年度流量、期末债务或设备长度。它们与国库初始余额、港口容量、船队存量、运价或信息时延没有直接换算关系。

## 毛里求斯、罗德里格斯岛和塞舌尔

下列 `mauritius_*.tsv` 取[毛里求斯政府《1899 年蓝皮书》](https://archive.org/details/blue-book-mauritius-1899)及[英国《殖民部名录》1900 版](https://archive.org/details/colonial-office-list-1900/page/n247/mode/1up)第 155–158 页、[1901 版](https://archive.org/details/ldpd_11897910_001/page/216/mode/1up)第 216–218 页。以蓝皮书章节和影印叶号定位。名录中未写明基准日的存量按版次保留，不当作元旦确数。两版与蓝皮书的合计、分项和转载不重复计量。除前述铁路总里程外，以下是历史资料，未接入游戏。价格用卢比或分，1 卢比为 100 分。印刷省略号只在金额中明确表示整数的地方按整数解读，其余缺项不作零。

### 庄园、农作物和地区全零项

- [庄园用地](../data/staging/historical_1900/resources/mauritius_estate_land.tsv)、[分作物面积](../data/staging/historical_1900/resources/mauritius_estate_crops.tsv)、[牲畜](../data/staging/historical_1900/resources/mauritius_livestock.tsv)据 X1–4。原书声明 X1–6 系据部分庄园经理申报的近似数。1 arpent 约合 1.05 英亩。庄园耕地 80,967.89 arpents，另列分成租佃 4,573.86。登记甘蔗 72,318.77 仅是庄园内种植面积。豆类含木豆、菜豆、豌豆、扁豆，香辛料列姜、蒜、番红花或姜黄，Vacoas 作袋料。仅录有数作物，Bénarès 靛蓝与全岛茶园脚注另列。未耕地分牧场、林地与荒地。牲畜分庄园和住户所有。原表合计独列。
- [庄园经营](../data/staging/historical_1900/industry/mauritius_estates.tsv)、[设备](../data/staging/historical_1900/industry/mauritius_equipment.tsv)和[引种](../data/staging/historical_1900/industry/mauritius_cane_research.tsv)同据 X1–6。年末约有 109 处在耕庄园，其中约 24 处全部或部分分成租佃。X3 记 152 台蔗磨，末两栏才是肥料厂和蒸馏厂数。农业商会前会长 Fred Nash 估计 1899 年糖收成 162,000 吨，未注吨制，另列动态结晶工艺在三处庄园的应用。大型糖厂产五千吨以上是建议。不能按设备数、甘蔗面积、出口量或建议规模任一项推算单厂产能。
- [分区地点线索](../data/staging/historical_1900/resources/mauritius_district_locators.tsv)沿用前述公开版 WCM、QWG 和边界，逐点区分原书测站、旧址、宅邸和聚落代表点。Pamplemousses 的 6197、6198 及 Rivière du Rempart 的 6206、6207 两组均为 X1 全零，历史同名区的庄园、农地、牧地、林地和设备均有正数。前两区中可定位 6198 的皇家阿尔弗雷德天文台、植物园及 Beau Plan 糖厂旧址。另两区中 Grand Gaube 有水厂预算，但聚落点落海，Goodlands 仅有现代定位。地区有生产活动，尚无根据按现代切片分配面积。1900 年前 Poudre d’Or 工厂停产线索与同名铁路站并存。
- Grand Port 另有非零片区 6194，6195 有 Rose Belle 地名证据。Port Louis 港点落在 6201，6204 原锚点也归 6201，保留归属疑问。未把港务数据、区统计量或同一植物园的另一坐标重复计给零值片区。英法维基的现代地点及二手历史记载在表内按条引注，未取得原著的留为线索。
- [环境与供水](../data/staging/historical_1900/resources/mauritius_environment.tsv)把淡水泉、供水工程、作物适宜性、渔牧业及野生动物分开。罗德里格斯岛虽适合多种作物，名录仍称交通、劳力制约种植。Amirantes 同列塞舌尔关联，St. Brandon 单列。Mare aux Vacoas 系统日供水能力 350 万加仑，另列 1892 年起过滤延伸工程的估价，不按此计算农田灌溉量。
- [两地气候](../data/staging/historical_1900/resources/mauritius_observatories.tsv)、[月度气象](../data/staging/historical_1900/resources/mauritius_monthly_weather.tsv)、[日照、气旋和旱情](../data/staging/historical_1900/resources/mauritius_weather_events.tsv)据名录及蓝皮书 EE1–3、16。测站原报海拔 179 英尺，气压计水银槽 180.86 英尺，名录标 181 英尺。通风房间内年均温 73.5°F，两书相同。草坪百叶箱年均温分别为 75.0 和 74.3°F，原样分列。Curepipe 年均温为近似数，铁路最高点与气象记录海拔不同。测站 1899 年 1 月偏旱、3 月气旋过境，庄园报告所指全季有充足降雨不能取代逐月观测。

### 劳动、物价与支付

- [劳动报酬](../data/staging/historical_1900/economy/mauritius_labour.tsv)按 X5 分年、日、单日任务。年工另列供餐、食宿和医疗，家仆无计件制。[物价](../data/staging/historical_1900/economy/mauritius_prices.tsv)取 X7 四个月均价和单独报价，小麦无报价，牛肉每 150 公斤，羊肉每公斤，糖为截至 1899 年 8 月 1 日的一年各等级扣折让均价。面包、黄油和茶的半公斤据[1898 年 X6](https://archive.org/details/blue-book-mauritius-1898/page/n459/mode/1up)和[1900 年 X5](https://archive.org/details/blue-book-mauritius-1900/page/n450/mode/1up)同栏辨读。相关商品 ID 只作检索，不视为统一品级或全岛零售价。
- [年出口](../data/staging/historical_1900/economy/mauritius_exports.tsv)据两版名录，糖列重量和估价，不同于收成。1898 年香草、肥皂同值即原书所列。[银行、通货和市财政](../data/staging/historical_1900/economy/mauritius_money.tsv)保留两版差异。[当地银行报表](../data/staging/historical_1900/economy/mauritius_banking_return.tsv)据 U1、FF1，Bank of Mauritius Ltd. 实缴 125,500 镑同后版，前版多 50 镑。政府储蓄银行据 FF1 列 1836 年第 13 号条例和 1837 年 5 月 1 日，名录两版均称 1865 年设立，沿革待厘清。1899 年末余额 2,885,942 卢比两处相合。另列年内存、取、投资、收入和含利息支出，利率自当年 1 月 1 日调低至 3%。
- 政府纸币按 U1 的发行批次估数与名录年末流通数分列。1876 年批次估计 3,900,250 卢比，名录 1899 年末 3,606,000 卢比，不强行调平。[法偿种类](../data/staging/historical_1900/economy/mauritius_tender.tsv)据 U2，印度银卢比 180 格令、成色 11/12，银辅币按比例。英国铜币同组上限半卢比，1877 年公告银铜辅币同组上限五卢比。政府纸币于发行处例外。未注明的限制留空。
- [伦敦汇票](../data/staging/historical_1900/economy/mauritius_exchange.tsv)按 U1 见票后 90 日，溢价为百分数，年均报价保留 1 先令以外的便士和分数。不可按英国属地摘要的统计折算替代实际报价。[邮政汇款](../data/staging/historical_1900/economy/mauritius_postal_orders.tsv)按 II2 区分开出、兑付及原币。英镑按镑、先令、便士分列在同格，霍巴特原表略写照录。相关地点不是当地全部跨境汇款。

### 铁路、港务与通信

- [营业铁路](../data/staging/historical_1900/transport/mauritius_rail_lines.tsv)按本地年报 HH1 的四条官营线，合计 105 英里，1900 版第 156 页、1901 版第 216–217 页同数。Midland 多处坡度 1 比 27。[铁路、道路和港务](../data/staging/historical_1900/transport/mauritius_infrastructure.tsv)分客运、糖运和其他货运。1899 年上缴收入 1,876,302 卢比，不含政府运输，计入后为 1,954,652.83。营业开支 1,254,133，另列利息。第 38 号英国属地摘要列 104 英里、183,465 和 125,413 十卢比，收入差额无法仅用政府运输解释。取当地明细更新同一开局统计项，取整至 169 公里。HH1 明载当年未建新路，全岛无可航运河。373 英里仅指政府养护的干路。
- [车站票价](../data/staging/historical_1900/transport/mauritius_passenger_fares.tsv)与[延长线费距](../data/staging/historical_1900/transport/mauritius_fare_distances.tsv)据 A32–33 合列。包期票表的距离、普通客票的经由均照原表，Pailles 一等往返印 26 分。Moka–Flacq 延长线逐站费距合计 13 英里，端到端 12 英里，不能相加为营业里程。[通勤月票](../data/staging/historical_1900/transport/mauritius_industrial_train.tsv)据 A34，仅限工作日早晨到达 Port Louis 的第一班普通列车及晚上离开的末班，不可升等。
- [铁路包裹](../data/staging/historical_1900/transport/mauritius_parcel_rates.tsv)据 A31。鲜货含鲜肉、鱼、牡蛎、蟹、禽蛋、果蔬，原表排除私人市场。Port Louis 中央站附近限重 20 磅的预付送达另加 25 分。[铁路货类](../data/staging/historical_1900/transport/mauritius_rail_goods.tsv)按 A37–39 节录。第一类两端自装卸，最低三吨，否则按第二类或第一类三吨起算。机器单件逾一至四吨加五成，逾四至十吨加倍，再重另议。铁路运糖到港的庄园有部分进货优惠，不能按商品类别直接定价。
- [港费](../data/staging/historical_1900/transport/mauritius_port_dues.tsv)据 A23–24 的 1890 年第 3 号、1897 年第 21 号条例等。引航、拖带、锚地、换泊、器具租用、灯费分开，原文界点未涵盖的吨位不插值。军运和政府船、百吨以下船、浮标处少量作业、仅停靠未入关等豁免条件应逐条参见 A23。正式运输表的 `sea:114`、`sea:115` 仅用于关联 Port Louis，不代表收费航程或新设站点。
- [邮轮航线](../data/staging/historical_1900/transport/mauritius_mail_steamers.tsv)区分原有邮运、班期和洽谈中的合同。1899 年已有经科伦坡联络伦敦的邮件。1900 年版仍说新合同拟于元旦生效，1901 年版确证四周一班的科伦坡直航，不据此回推另两条途经塞舌尔的航程已在元旦开通。
- [邮政收支](../data/staging/historical_1900/economy/mauritius_post_finance.tsv)、[邮件量估计](../data/staging/historical_1900/transport/mauritius_estimated_mail.tsv)和[费率](../data/staging/historical_1900/transport/mauritius_post_rates.tsv)据 II1–2。内部电报收发人姓名地址十词内免费，超出计费。五十词以上每增十词或不足十词交替加十二和十三分。名录 1900 版将澳大利亚殖民地另列，费率表保留蓝皮书原组名，不外推给单一地区。[邮包费](../data/staging/historical_1900/transport/mauritius_parcel_post.tsv)据名录 1900 年版第 157 页，经法国另计投寄日汇兑费用。
- [通信设施](../data/staging/historical_1900/transport/mauritius_communications.tsv)按 1899 年报为 60 个邮局，两版名录农村分局分别为 60、59 个，另有 Port Louis 总局。海缆补助合同起止日期与实际启用日期分开。名录记 1893 年 11 月经塞舌尔、桑给巴尔和亚丁通欧洲，II2 所列补贴段止于桑给巴尔。
- [毛里求斯与塞舌尔海缆资费](../data/staging/historical_1900/transport/mauritius_seychelles_cable.tsv)据 II3–5，按目的地、发报地及路径分别以分每词计。直接报价不证明物理直连。西非两栏分别经亚丁和马耳他、经开普敦，圣赫勒拿及阿森松首栏经圣文森特。亚洲以后两地共用一对报价。英国直达每词 375 分与两版名录的 415 分有别。南北罗得西亚按原收费区名，开局地图管辖标识另列。波斯湾各站及马来诸邦范围未定，关联 ID 留空。各地名关联均不据资费划分主权或推定该地所有聚落通电报。

## 旧版重制与现表的差异

- 运输身份表 [map_identities.json](../data/alpha/historical_transport_network_1900/map_identities.json) 的 `polities` 按 [political_units_1900.json](../data/world_map/historical/political_units_1900.json) 同步阿拉斯加区、夏威夷群岛、冈比亚殖民地及保护地、英属中非保护地、不丹、柔佛苏丹国和拉各斯殖民地及保护地、贝专纳兰保护地、达荷美及属地九处中文名称。旧地图包中的称谓会随重新提取而回退。`transport/historical.rs` 的 `import_map_identities` 在身份尚未登记时使用第二列标签。该列不参与首府名称派生枢纽键，未动 `places` 或日期区间。

下列为数据来源和可能回退的项目。生成工具未改动，未执行。

- [旧估计工具](../tools/build_1900_world_economy_estimates.py) 仍从 `BASE` 的 50 个经济体产生外层三份文件及 8 个剩余人口集合。[压缩工具](../tools/compact_1900_world_economy_estimates.py) 以尚含 `countries`、`domestic_networks` 的外层文件为输入，按当时字段写两张紧凑表。现存外层文件已经拆表。按旧版重新生成再压缩会覆盖现有扩展与来源信息，不能还原 151 个经济体、人口分配和 Batch X 校准。外层经济文件的 `coverage_summary` 仍指旧快照，重制还会丢失 `scope` 中的区别说明。
- 钢铁以 [钢产量异文与修订](../data/staging/historical_1900/industry/steel_output_1900.tsv) 的 `reference` 行、`rounded_tonnes` 和经济体键定位四处年度参考。旧估计工具直接从 `steel_mt` 计算公吨和产能指数。保留的旧产能设定与更新后的钢产量没有这种推导关系。
- 铁路以 [里程表](../data/staging/historical_1900/transport/rail_opening_lengths.tsv) 中具有对应经济行的 36 处及[马来半岛两处](../data/staging/historical_1900/transport/malaya_rail_scope.tsv)为准。经济表 `rows` 与运输表 `domestic_rows` 的同一 `entity_id` 下同时保存里程和两个模拟界限。旧工具按 `rail_km` 重算 `network_class`，会连带改变运行参数。另表 `named_rail.json` 的具名线路和通车史不从该总里程展开，按该表原键、引文与上文分段史料对应。
- [矿点绑定工具](../tools/resource_geography/bind_1900_occurrences.py) 依次读取 `sites-1900.json` 和 `mrds-1900.json`，以有效区间筛点，按传入图形顺序取最后一个相交地区，限登记地区和 14 类矿品，聚合 `development_status`。同一范围和边界顺序下，重制 [矿点汇总](../rust/strategic-host/src/mineral_lifecycle/occurrences_1900.json) 要保留具名目录中 Bonanza 的元旦状态。仅依 `discovered_on` 的年份与 1900 比较会把当年 7 月的发现提前到元旦。独立的地区表 `first_commercial_year` 不从该汇总产生，须保留上列四处开采史及各自的来源。该字段由 `resource_geography/endowments.rs` 读取，原有可用比例与日上限另列。
- 企业主表的商号、引文与校准文字也独立于旧经济生成工具。四处名称另有展示副本，键见[企业沿革](../data/staging/historical_1900/industry/enterprise_history.tsv)。恢复早期企业资料会造成主表和副本的名称差异。

## 法国合作社、工资与内河航运

[《Annuaire statistique de la France》1900 年卷](https://archive.org/details/annuaire-statistique-de-la-france_1900_20)为以下八表的主要来源。网页叶号为印刷页加 37。[1901 年卷](https://archive.org/details/annuaire-statistique-de-la-france_1901_21/page/n286/mode/1up)另载 1899 年主次线里程及货运周转量。两卷均属后出汇编。下列为历史候选，未改动开局市场和运输数。

- [消费合作社零售价](../data/staging/historical_1900/economy/france_cooperative_retail_1899.tsv)见第 313–314 页，按 1899 年季度、16 个省及全国栏保留有数的 377 行。面包、鲜肉、咸猪肉和黄油按公斤，马铃薯及煤按公担，葡萄酒和牛奶按升，价格为生丁。全国栏另列销量和当季报数社数，同一季八种商品重复列出社数。各季样本有别，不能推为全国居民总消费。[第 313 页影印](https://archive.org/details/annuaire-statistique-de-la-france_1900_20/page/n350/mode/1up)第一季销量行左端作 452 家，原录 451 已订正。第三季末栏煤量读作 51,064 公担，末位与上方煤价中的 4 同形。原注指《Bulletin de l’Office du travail》1899 年第 490、1056、1136 页及 1900 年第 413 页，未得原刊复核。商品键只示相关品类。
- [矿工与建筑业工资](../data/staging/historical_1900/economy/france_mine_building_wages.tsv)见第 528–529 页，共 23 行。1896–1899 年法国三类矿业平均年薪按法郎，1899 年巴黎十一工种按每小时法郎。第 528 页注称矿业据《Statistique de l’industrie minérale》，巴黎建筑工 1899 年据工资单，另引 1900 年 1 月《Bulletin de l’Office du travail》。不得用假定工时倒算全年所得。
- [河段与运河](../data/staging/historical_1900/transport/france_inland_reaches.tsv)见第 225–229 页。1899 年载货船筏数、平均装载吨数、实运吨数、吨公里分列。连续航行可能在多段登记。同名河道分段保留，以两端及城市段定位。[第 226 页末行](https://archive.org/details/annuaire-statistique-de-la-france_1900_20/page/n263/mode/1up)摩泽尔河 Frouard 至德国边境载货船筏数读作 1,442，实运 304,256 公吨另见[法国公共工程部 1903 年内河统计第 329 页](https://archive.org/details/statistiquedelan1902fran/page/n756/mode/1up)的 1899 栏。其他模糊末位待对照航运原报。
- [里程](../data/staging/historical_1900/transport/france_inland_lengths.tsv)与[干线](../data/staging/historical_1900/transport/france_inland_lines.tsv)见第 229–230 页。1899 年有通行记录的河湖 7,284 公里、运河 4,851 公里，按线路分主线 6,007 公里和次线 6,128 公里。汽船所经 4,557 公里是子集。1898 年另列。两种分类各合 12,135 公里，表中 candidate_frequented_km 只表示当年通行，不能代表法定可航长度。两张正式紧凑表保留 8,500 公里。
- [货种](../data/staging/historical_1900/transport/france_inland_cargo.tsv)和[沿线流向](../data/staging/historical_1900/transport/france_inland_flows.tsv)见第 231–232 页，分上下行，以吨公里计。1899 年合计 4,489,055,681 吨公里，与里程表及主次线表同量，不重复合计。沿线发到及过境不同于对外贸易。[国际水运](../data/staging/historical_1900/transport/france_inland_international.tsv)按第 232 页以法国为进出口方，记货重公吨，仅将分项关联比利时和德国。两国合计与货类总计均不分摊至各港。

### 法国水路的列名、实际使用与特许经营

公共工程部《Statistique de la navigation intérieure》以运输年度为准。[1898 年第一卷第 14–15 页](https://archive.org/details/statistiquedela01frangoog/page/n22/mode/1up)和[1902 年第 8–9 页](https://archive.org/details/statistiquedelan1902fran/page/n18/mode/1up)均说明，有些列名河段已弃用或只走海船。资料库标为 1899 年的[第二卷](https://archive.org/details/statistiquedela00frangoog)书名页明载货运统计年为 1898 年。

- [里程分类](../data/staging/historical_1900/transport/france_inland_classification.tsv)按列名和当年通行两组，各分仅可浮运与可通船。两年列名全长均为 16,687 公里，其中列为可通船的分别为 13,762 与 13,756 公里。当年有通行记录的可通船段为 11,481 与 11,669 公里，另有浮运段 788 与 607 公里。1899 年合数 12,135 仍缺同年两类拆分。原生成表列名为 navigable_waterway_km，未见指定包含仅浮运河段或仅海运段，不能按前后年插值。1898 年国营河湖原印 7,498 公里，与特许 10、合计 7,418 和国营全网 12,014 不相容，保留原印。
- [特许水路](../data/staging/historical_1900/transport/france_inland_concessions.tsv)抄两表注 A，九项均两年同数。巴黎三运河合报 120 公里。Lunel 与 Sambre à l’Oise 的特许段分别为 9 和 67 公里，1899 年通行统计的对应水道各为 11 和 71 公里。related_reaches_1899 仅作对读，不能将整条航道货流归给特许段，也不由两年特许表推定元旦经营者。

## 开普、贝专纳兰与布拉瓦约

[具名铁路](../data/alpha/historical_transport_network_1900/named_rail.json)中两段原用同一个 1897 年 10 月末日期。[分段时序](../data/staging/historical_1900/transport/bechuanaland_rail.tsv)按照实际到达各终点的营业段分别修订 opened_on。原来两端地点、编号和运输参数均保留。布拉瓦约按现表终点 cshapes_gw_552 关联，元旦管辖另参 map_authority:gw_552。马弗京在开普境内，英国贝专纳兰并入开普后与保护地分开。开通史不能证明围城期间仍有贯通列车。

- [英维铁路史](https://en.wikipedia.org/wiki/Rail_transport_in_Botswana)所引[博茨瓦纳铁路公司年表](https://www.botswanarailways.co.bw/timeline)载通至马弗京、Palapye、弗朗西斯敦分别在 1894 年 10 月、1897 年 5 月和 9 月。后两者指工程完工。[Peter Roberts 线路史](https://www.tothevictoriafalls.com/vfpages/railway/bulawayo.html)另载 Mochudi 至 Palapye 正式开放于 7 月 1 日，续至弗朗西斯敦 101 英里于 9 月 1 日开通。故 Kimberley 至 Francistown 取 1897-09-01。
- Francistown 至 Bulawayo 的首列施工车 10 月 19 日抵达，铁路公司年表明确记 1897-11-04 开放交通，[典礼史](https://www.tothevictoriafalls.com/vfpages/railway/bulopening.html)也记同日。罗得斯 1898 年 4 月 28 日致殖民部的[第一封信](https://archive.org/details/correspondencewi00brit/page/n7/mode/1up)称上年 11 月初完工。[德维](https://de.wikipedia.org/wiki/Schienenverkehr_in_Botswana)将沿线建设系于布尔战争期间，与当时书信不符。
- [1900 年殖民部名录第 219–220 页](https://archive.org/details/colonial-office-list-1900/page/n331/mode/1up)分别说明开普官铁经营和铁路公司改名。1899 年 6 月 1 日是董事会决定日期，[另有 7 月 1 日之说](https://en.wikipedia.org/wiki/National_Railways_of_Zimbabwe)。改名前后共用 organization:bechuanaland_railway。Vryburg 至 Bulawayo 579 或 588 英里均跨多个辖区，未将整线加到保护地国内营业里程。
- [车费与账目](../data/staging/historical_1900/economy/bechuanaland_rail_accounts.tsv)中 GBP_s_d 依次为镑、先令、便士。火车接驳马车的广告出现在全线通车前。罗得斯书信所载为替北延计划筹款时引用的路段收益，月均、年化和付息后余款不累加，不能推为 1899 年实收或政府财政收入。

## 巴苏陀兰、贝专纳兰保护地与斯威士兰

依据《殖民部名录》[1900 年版第 216–219 页](https://archive.org/details/colonial-office-list-1900/page/n326/mode/1up)、[1901 年版第 260–263 页](https://archive.org/details/ldpd_11897910_001/page/260/mode/1up)。版次只表示资料见于该版，未指明统计日的字段不作元旦确数。后版所用的 Orange River Colony 不回填元旦名录。

- 巴苏陀兰[畜群与农具](../data/staging/historical_1900/resources/basutoland_stock.tsv)按 1875 和 1891 年原分类，畜群按头只、犁耙和车辆按件。1897 年牛群损失估计不能直接从 1891 年普查数扣减。[环境](../data/staging/historical_1900/resources/basutoland_environment.tsv)将 1895–96 绝对极值与 1898–99 平均极值分开。没有用年雨量或放牧上山的记录折算耕作面积。
- [产品及矿业](../data/staging/historical_1900/industry/basutoland_production.tsv)按 1900 版第 216 页区分铁铜迹象与供应本地的两处在采煤矿。后版省略矿数。Dornan 的[地质研究](https://archive.org/details/geologyofbasutol00dorn/page/n3/mode/1up)题头为《Geological Magazine》1908 年第 524–525 期，非目录所标 1900 年。第 58 页记 Molteno 煤层和 Mohale’s Hoek 采煤。缺开局矿址和商品年产证据，不能定为两矿之一。经济表巴苏陀兰五个资源指数均为零，其中煤不能解读为没有开采。未按矿数调整市场备货，也未给普通矿点增加默认日上限。
- [年度收支](../data/staging/historical_1900/economy/southern_africa_protectorate_accounts.tsv)把巴苏陀兰截至六月的实报与贝专纳兰保护地截至三月的预算分开。后者两年均列铁路补贴 2 万英镑，已在支出预算内。1900 年 3 月止预算与 42,000 英镑核定补助并不能调平，不推算其他补贴或借款。
- [贸易](../data/staging/historical_1900/economy/basutoland_trade.tsv)为不同年界全期，出口属估算。主要往来地为开普和奥兰治一带，未按国别拆分。[财政金融](../data/staging/historical_1900/economy/basutoland_finance.tsv)保留政府邮政储蓄及以物交纳的记述，未将关税入账和开普拨款当两笔独立收入。
- [巴苏陀兰交通和通信](../data/staging/historical_1900/transport/basutoland_services.tsv)中无铁路和无可航水道均为两版明载，与正式两表相符。Maseru 支线开通在 1905 年。1900 版列两站通电，后版列七站，未据此判定其余五站的启用日。经 Bloemfontein 的邮车原报 bi-weekly，未改写为确定班次。
- [斯威士兰战时生产与流通](../data/staging/historical_1900/industry/swaziland_wartime.tsv)采 D. Hugh Gillis, The Kingdom of Swaziland: Studies in Political History，1999 年第 114–116 页。金矿发现年另取[英维](https://en.wikipedia.org/wiki/Piggs_Peak)及[德维](https://de.wikipedia.org/wiki/Piggs_Peak)，原引地方报纸与辞典未核。Piggs Peak 矿业公司撤离的是家属，不能据此判定全部工人撤出或停产。商号留货、被掠与个别家庭迁畜均缺具体存量。

## 关岛的口岸税则、土地和报酬

[Joseph Wheeler, Report on the Island of Guam](https://archive.org/details/reportonislandof00whee)，美国陆军部副官长办公室第 123 号文件，1900 年。第 36–37 页说明税则日期和实地访问时的征收情况。第 39–47 页转录总督令、公告和货物税则。此处用 gap:guam，不能直接充作美国全国政策或邻近德属岛群的税率。

- [外国进口税目](../data/staging/historical_1900/economy/guam_foreign_import_tariff.tsv)据第 42–46 页保留 161 条。1899 年 11 月 3 日起，依从价百分数或每单位墨西哥分记录，原表每元折一百分。毛毯同时按磅收 22 分和从价 30%。活株列禁入，园艺种子免税。铁制镀锡板每磅 1.5 分，另列 Tin plates 每磅 1.25 分。同一商品的不同加工、包装或品级分列，related_commodity_id 只提示相关商品。免税及禁入行均未以数值零代替法律类别。
- [进出口和补给规则](../data/staging/historical_1900/economy/guam_trade_rules.tsv)同读第 1、2、6、8 号令。美国领土来货原则免税，酒类例外。即使税目列价，仍须另看进口与购销许可。椰干进口从价 20%，出口外国港每吨 3 比索，运美国港免税。牛、猪、禽、蛋、米、玉米、甘薯禁出口与在港补给许可分列。仓内关税基点及双边规则未改。
- [土地与劳动](../data/staging/historical_1900/economy/guam_land_and_labour.tsv)区分缺乏谋生职业者的最低饲养要求和实际畜群。元旦起按年领取养犬证，但没有记载费额。禁债役公告元旦签署，2 月 22 日生效。第 10 号令至 1 月 5 日才取代旧地税，[分级税额](../data/staging/historical_1900/economy/guam_land_tax.tsv)按公顷年额，[运输不便区](../data/staging/historical_1900/economy/guam_land_tax_relief.tsv)按地区减免。税区与聚落可能不同界，相关键沿用[人口表](../data/staging/historical_1900/population/pacific_local_reports.tsv)。第 37 页称访问时尚未征收地税，口述未改良山地每公顷 10 分与第 47 页第六类明文 5 分有异，保留法令数字。
- [报价和教师月薪](../data/staging/historical_1900/economy/guam_prices_wages.tsv)据第 14–17 页。访问时点为 1900 年 2 月。日本及英国为报告中提及的转售市场，未核当地成交。墨西哥银币、金元和以物支付不能直接换算为其他市场的基础生丁价。

### 关岛椰园、季风与运输

把 Wheeler 第 6–17、28–31、34 页与 [W. E. Safford《关岛有用植物》](https://archive.org/details/usefulplantsofis00saffrich/page/n8/mode/1up)对读。后书为史密森学会美国国家博物馆《美国国家植物标本馆丛刊》第九卷，1905 年 4 月发行。以下沿用 gap:guam，保留原地名异写，未改运行参数。

- [道路港池与行程](../data/staging/historical_1900/transport/guam_routes.tsv)分列实访、航海指南、通行条件与拟建工程。Wheeler 第 6–8 页以 2 月 6 日抵岛、10 日离岛计，第 51 页另述 8 日至 12 日，具体日程从正文。旅程总长含重合路段，不相加为公路总里程。阿普拉港四大船同时在泊仅为观察，优选锚地 22 噚不能充作进港航道水深。卡布拉斯铁路为提议。Safford 第 135 页引 1901 年海军部长报告第一部分第 82–83 页，农业区干道全建与两年分期投入是两种方案。
- [土地水源](../data/staging/historical_1900/resources/guam_land_water.tsv)及[生产和劳力](../data/staging/historical_1900/industry/guam_production.tsv)区分适用木材、实际加工与生计活动。Safford 第 242 页的[椰园树数](../data/staging/historical_1900/industry/guam_coconut_plantations.tsv)为五名经营者各自所辖地块合计，未列调查日期、树龄和结果株数。每株年产椰干 25–30 磅是一般较好收成，不能推算企业实产。当地行距 5–6 米，作者建议 7–10 米。
- [1900 年两次风灾](../data/staging/historical_1900/resources/guam_storm_losses.tsv)按地点记录。5 月水毁三桥，11 月后椰干停产与停止出口分见第 44、242 页，不能倒推元旦。[阿加尼亚海军站逐月观测](../data/staging/historical_1900/resources/guam_agana_weather_1902.tsv)据第 41–43 页 Cleveland Abbe Jr. 汇编。温度与雨量双单位照印，4 月 3.87 英寸与 98.04 毫米换算不合。雨日按超越各阈值累计，风向天数含半日，原表点线留空。单站 1902 年记录不能替代多年均值。
- [1903 年商品来路、椰干与现币](../data/staging/historical_1900/economy/guam_trade_1903.tsv)分列财政年度和原文单记年份。[随后工价与零售](../data/staging/historical_1900/economy/guam_later_quotes.tsv)据第 136 页来信，1904 年 3 月粮价与无确切日期的工价分别记录。后者未给工时，前者米袋无重量，不用于折算 1900 年实际工资。

### 法属几内亚海关、商路和农业

据科纳克里海关主管 Famechon 为 1900 年世界博览会编写的 [Notice sur la Guinée française](https://archive.org/details/noticesurlaguin00fameuoft/page/n12/mode/1up)。第 141 页说明 1900 年接收原法属苏丹辖圈的变化。1899 年报表所列 Haut-Niger 是该报的贸易统计区，和元旦新辖境应分别使用。以下均用 cshapes_gw_438。

- [科纳克里船次](../data/staging/historical_1900/transport/conakry_calls_1899.tsv)据第 164、166 页。第 162 页特别指出，船次、船吨和船员涵盖所有航次，装卸吨数仅含对外贸易。分别按船组和起讫地、船旗列示，年计同为进港 3,425、出港 3,348，外贸卸货 31,549 吨、装货 6,019 吨。第 166 页英国船进港船吨放大读作 135,686，按船旗各行合计超过表印 289,030 达 800，未逆算修改。第 164 页部分小字笔画缺损，待另印本。» 与不计的内运吨数均留空，按备注区分。
- [定班、加班与转运](../data/staging/historical_1900/transport/conakry_services.tsv)及[河口接驳与内陆商站](../data/staging/historical_1900/transport/guinea_agent_network.tsv)以出版时叙述为限。两家共营班次不拆为各自全额，安特卫普月班仍属拟议。橡胶可开往安特卫普的直达提单而在汉堡转船。五家企业的组织键供跨表关联，未据此新建运行航线。正式港口与商船指数 11、3 没有与船次、货吨一一换算的史料依据。
- [1899 年外贸](../data/staging/historical_1900/economy/guinea_trade_1899.tsv)按来源国和目的国、海关辖区分列，共用一组总计。Mellacorée 出口十位模糊，待另版。第 149、152 页说明港口工程材料、11–12 月备货及次年初出货的跨年差异。出口按官价，橡胶每公斤 5 法郎与科纳克里均价 6.50 法郎有别。[价格、运费及课税](../data/staging/historical_1900/economy/guinea_prices_and_duties.tsv)区分 1897 年间接进口特别税、1900 年 1 月 15 日才开征的新消费税。[1899 年海关实收](../data/staging/historical_1900/economy/guinea_customs_receipts.tsv)含航运和没收项，不能直接除以贸易额作税率。
- [作物和牲畜](../data/staging/historical_1900/industry/guinea_crops_and_livestock.tsv)区分 Nunez 河谷花生实收与全境棕仁出口量。富塔牛群外销受税额上调影响，出口头数不能填为存栏，母牛禁运生效日未明。矿产、水系与各商品海关细目另续。

### 达荷美及属地的栈桥、内河与海运

[1900 年世界博览会《Le Dahomey et dépendances》](https://archive.org/details/dahomeyetdpenda01gietgoog)，第 12–15、19–22、29–30、477–478、486–489 页。按 cshapes_gw_434 的正式全名同步运输备用标签，短名仍为达荷美，Kotonou 与正式港口键 Cotonou 对读。该扫描本后半缺页，各表按数字页定位。

- [科托努栈桥和港费](../data/staging/historical_1900/transport/dahomey_wharf.tsv)区分 1891 年 12 月开工安排与 1893 年 3 月 7 日通商。承建者 Daydé et Pillé 与经营公司分别记述。引桥双线轨距 80 厘米，装卸平台四轨四吊车，海轮仍需小艇转驳。[陆路、内河和铁路](../data/staging/historical_1900/transport/dahomey_routes.tsv)将桥上轨道与 700 公里规划干线分开。潟湖和湖泊的长度、Mono 河通航点距海的深入距离、Ouémé 河汛期可达纬度都不能直接转成全国通航里程。现有水运零值不能解释为当地无航运。
- [1899 年分港和船旗](../data/staging/historical_1900/transport/dahomey_shipping_1899.tsv)为同一批船次，含沿岸运行，勿将船吨作装卸货吨数。[邮运](../data/staging/historical_1900/transport/dahomey_mail_service.tsv)中 Chargeurs réunis 自 1899 年 8 月 11 日增开非补贴船后合为月班，与第 29 页法国方向共每月两班分开。波尔多开船日期和几内亚海关主管所述一致。
- [分舱客票](../data/staging/historical_1900/transport/dahomey_passages.tsv)均以科托努为目的港。[海运价目](../data/staging/historical_1900/transport/dahomey_freight.tsv)接于该公司客票之后，去程一般每立方米或 700 公斤、回程每立方米或 1,000 公斤。袋米、锅、象牙、贵重物、无价样品和议价项目分别记录。回程棕榈油、橡胶运价与第 484 页出口成本示例有别。第 489 页明确运费随承运人和批量变化，表价不能替代实际成交或双边运价。

### X1 西瓦与西奈半岛南部

[地点与轮廓](../data/staging/historical_1900/resources/egypt_x1_localities.tsv)以六个现代地名中心对照原区轮廓，另用[阿拉伯语达哈卜条目](https://ar.wikipedia.org/wiki/دهب)的粗坐标 34.50°E、28.50°N 确认与英文条目指同一海岸片。9480 是上层覆盖，不能再计一份土地。现场证据分别见[土地水源](../data/staging/historical_1900/resources/egypt_x1_land_water.tsv)、[矿业](../data/staging/historical_1900/industry/egypt_x1_mines.tsv)、[西瓦交易](../data/staging/historical_1900/economy/siwa_oasis.tsv)与[商路港口](../data/staging/historical_1900/transport/egypt_x1_routes.tsv)。三地原资源点均在本区干地，与正值区轮廓无面交叠，但不能把聚落位置移作资源点。

- 3112 的西瓦绿洲据 [Arthur Silva White 1898 年旅程，1899 年刊](https://archive.org/details/fromsphinxtoora00whitgoog)第 141–144、155–158 页。泉灌有轮次，椰枣和橄榄以树计税，谷物不足自给。丰年外销逾万驼与输埃约三万英担口径重叠。树数不能代替耕地面积，X1 的 LUH2 与 HYDE 同格取小合计 480.5693913 平方公里覆盖整区，远超能从绿洲记述确认的范围。巴哈里亚绿洲中心落在 3119，未把该地调查转入西瓦。
- 3135 的达哈卜独立海岸片约 397.64 平方公里，未登记法定归属，khedivate_of_egypt 为既有市场键。[埃及地调 Hume 东南西奈卷](https://archive.org/details/topographyandge00skilgoog)第 65、201 页记三片枣林、两井、小块园地与近岸捕捞，1899 年 4 月 5 日有现场天气记录。X1 同格取小只得 0.00234288 平方公里，向下保留两位会消失。现有零值不等于无生产，不能改按整条海岸计算。
- 3136 的图尔及西部山地据 [Barron 西奈西部卷](https://archive.org/details/topographyandge00barrgoog)序、第 15、209–210 页，调查自 1898 年 10 月中至 1899 年 3 月末，1907 年刊。[Baedeker 1885 年第二版](https://archive.org/details/egypthand00karl)第 495 页补费兰灌园制度。X1 同格取小 1.50486723 平方公里，缺同界总面积，不能从果园笔记确认。马加拉山 1899 年初仍采绿松石，塞拉比特已弃。绿松石不能借铜矿或磷矿键入账，未新增矿种或改地区面积。

### 日本煤、铜与石油的开采时间

`industry/japan_mine_chronology.tsv` 按正式矿名和行政区号列 20 条，逐项分开许可、开坑、实际采掘及改用新技术。正式 `data/world_map/historical/district_resources_1900.json` 只补两处矿点的 `first_commercial_year` 并将夕张的来源改至市史。矿点位置、上限、可用比例、开局量和存档键未动。

- 从[夕張炭鉱](https://ja.wikipedia.org/wiki/夕張炭鉱)追至[夕张市年表](https://www.city.yubari.lg.jp/soshiki/2/1062.html)。1888 年发现露头，1889 年设采炭所，1890 年 4 月开始开坑，1892 年 3 月才明确载有采煤，采用 1892 年。11 月开通的追分至夕张铁路和 1897 年新夕张工程分别登记。原引[研究论文](https://rissho.repo.nii.ac.jp/record/6616/files/Taotao%20Bi%20Matsui_Weakness%20in%20Japan%27s%20Civil%20Society%20in%20the%20Postwar%20Era%20The%20Yubari%20city%20Case%20Study.pdf#page=3)留作煤田背景。
- [住友史料](https://www.sumitomo.gr.jp/history/chronology/06/)与[别子铜山年表](https://ja.wikipedia.org/wiki/別子銅山)所记开山、获许可及开始采矿同在 1691 年，按该年登记。[矿山局沿革页 20–21](https://archive.org/details/bub_gb_p4lBAAAAIAAJ/page/n32/mode/2up)另述幕府供资及外销。住友所载约 70 万吨覆盖至 1973 年的整个开采期。
- [新津油田条目](https://ja.wikipedia.org/wiki/新津油田)所引[新潟市石油之世界馆年表第 2 页](https://www.city.niigata.lg.jp/akiha/shisetsu/yoka/bunka/sekiyunosekai.files/niitsuyudenkaihatushi.pdf#page=2)分列 1613 年得准采油、1615 年取得权利，尚欠首次商业销售依据。1874 年手掘二号井的日产量只属初次出油。日文表列 1893 年末上野昌治等以新法钻井成功，接列中野贯一在金津采用该法，后项没有单独纪年。[英文展览说明](https://www.city.niigata.lg.jp/info/bunka/sekiyu-sekaikan/home-english/exhibition-room-e.html)概述为 1894 年传入，两个口径均保留。

### 1902 年日本矿山局主要矿山表

[农商务省矿山局《Sketch of the Mining Industry in Japan》](https://archive.org/details/bub_gb_O2XUAAAAMAAJ/page/n28/mode/2up)印页 19–22 的四组表，按矿或油田转入 `industry/japan_principal_mines_1902.tsv`。共 80 行，金银铜铅 33、锑铁锰硫 11、煤 28、油田 8。按原表所属地分出 Formosa 的 Kinkaseki、Zuihō、Botankō 三矿到 `taiwan_under_japan`，余 77 行列 `empire_of_japan`。英文矿名和特许权人沿用当时拼法，拆行合并、省略号同前者承上，原横线及未给的栏位留空。青森锰矿字样按印页 21 作 Iwasaei，汉字对应待考。

表列门槛分别为金 2,000 盎司、银 50,000 盎司、铜和铅各 500 公吨、铁 10,000 公吨、锑 100 公吨、锰矿石和硫各 1,000 公吨、煤 100,000 公吨、原油 10,000 桶。带星号的 Ōmori、Hisaichi、Hiragane、Hosokura 按合计价值入选，记作 `combined_value`。砂金另标，市之川同栏的锑 154 公吨、粗锑 51 公吨分列。油田只报原油桶数。

足尾、别子分别产铜 6,762 和 4,739 公吨，夕张产煤 425,943 公吨、列工人 4,025 人，釜石的 20,060 公吨按铁计，新津 186,439 桶为油田总量。原表是 1902 年主要矿山实绩，矿业权人、年度产量与列报劳工均按该表保留。开局矿点的设计上限、1900 年实际产量、开局劳力和库存仍各自独立。

### 加拿大西部煤矿的开采、实产、销运和工资

[莱斯布里奇地方史线索](https://en.wikipedia.org/wiki/History_of_Lethbridge)与[阿尔伯塔能源史时间轴](https://www.history.alberta.ca/energyheritage/coal/early-coal-history-to-1900/default.aspx)区分 1874 年舍兰矿和 1882 年高尔特矿。[市史《Lethbridge: Its Coal Industry》印页 14](https://archive.org/details/lethbridge-its-coal-industry/page/n14/mode/1up)载 1882 年 10 月 13 日开掘，至 12 月已由西北骑警运煤至麦克劳德堡。正式 `district_resources_1900.json` 莱斯布里奇高尔特煤矿补投产年 1882，来源改为该页。

- `industry/canada_galt_chronology.tsv` 8 行，另据[加拿大传记辞典](https://www.biographi.ca/en/bio/galt_alexander_tilloch_12E.html)登记铁路。开局经营者为 Alberta Railway & Coal Co.，一、二号平硐 1893 年已关。`industry/canada_galt_output.tsv` 收市史印页 35 的 1883–1903 年 21 个年值，矿群号 0003 包括多个井口。1899 年 173,676 公吨，1900、1901 年均印 150,030 公吨。档案 PDF 第 36 幅影像重复印页 34，取[原扫描第 35 叶](https://archive.org/download/lethbridge-its-coal-industry/coal_jp2.zip/coal_jp2%2Fcoal_0035.jp2)辨字。
- [不列颠哥伦比亚省 1899 年矿务报告印页 829–835](https://cmscontent.nrs.gov.bc.ca/geoscience/publicationcatalogue/AnnualReport/BCGS_AR1899.pdf#page=314)说明煤矿条例第 53 条下需矿主同意公开明细。惠灵顿和联合矿拒绝，故 `industry/canada_bc_press_coal.tsv` 11 行和 `transport/canada_bc_press_shipments.tsv` 12 行据报刊月报汇编分列。1899 年报刊汇总产量 1,166,251 吨，官方全岛申报 1,203,199 长吨 15 英担。年报在月表之外另列 Extension 外运 11,386 吨。照录各栏及原合计，未用差额分摊。
- `industry/canada_bc_coal_returns.tsv` 37 行保留吨、英担两栏。1899、1900 年年报明列吨重 2,240 磅，早期 [1874 年印页 17](https://cmscontent.nrs.gov.bc.ca/geoscience/publicationcatalogue/AnnualReport/BCGS_AR1874.pdf#page=16)照原表 tons。全岛与单矿有包含关系。1899 年全岛矿用煤含炼焦和机车，1900 年炼焦另列。原表未分报的目的地不另赋值。
- `economy/canada_bc_colliery_wages.tsv` 22 行按当时报表的井上、井下、工种和列报分组保留工资区间，单一报价上下界相同，不据旧分类推断个体身份。另见 1899 年印页 829 全岛劳工栏井下 2,499、井上 868、印刷合计 3,317，三数不合，未据此按矿分配。
- `industry/canada_bc_operations.tsv` 10 行。1899 年旧惠灵顿矿一号井改抽水、三号和六号井采毕。[1900 年报印页 953、961–962](https://cmscontent.nrs.gov.bc.ca/geoscience/publicationcatalogue/AnnualReport/BCGS_AR1900.pdf#page=281)列 R. Dunsmuir & Sons 的旧矿仅五号井生产，当年实产 100,792 长吨 13 英担，秋季收尾。另有同称 Wellington 的 Extension 矿，不能并为旧矿。[罗伯特·邓斯缪尔传](https://www.biographi.ca/en/bio/dunsmuir_robert_11E.html)记 1869 年发现煤层，[地方条目](https://en.wikipedia.org/wiki/Wellington,_British_Columbia)另列 1871 年租约和 1872 年土地授予，尚待最早商业出煤记录。旧矿年报实绩未改为设计上限或开局现货。

### 1902 年矿权表与既有人物、组织及矿区的对应

`industry/japan_mine_links_1902.tsv` 从上表按任务、年、分表、矿名关联 28 行，未增加产量观测。三菱 10、三井 7、住友 2、田中 2、藤田 3、官营制铁所 1；另 3 行只关联矿地。其余矿名、雇主或个人未强配。对应范围如下。

- `family_group_id` 取正式 `civic_organizations_1900.json`，`related_enterprise_key` 取正式 `industrial_enterprises_1900.json`。[三菱社史](https://www.mitsubishi.com/en/profile/history/outline/)记 1893 年改组合资会社，[分业年表](https://ja.wikipedia.org/wiki/三菱合資会社)列 1918 年才分出三菱矿业。大阪制炼所和新居滨炼铜厂各是本企业的厂址，矿山未按厂址移位。[三井矿业沿革](https://ja.wikipedia.org/wiki/三井鉱山)有数次组织变更，Mitsui Co. 仅关联家族系统。[住友友纯](https://ja.wikipedia.org/wiki/住友友純)1893 年承吉左卫门之名，忠隈煤矿与别子铜矿分开。
- `operating_organization_id`、两个人物栏及 `historical_record_id` 分取相邻 `organizations`、`characters`、`technology`、`milestones` 目录中的 `japan_iron_mining.json`。金瓜石与釜石同用田中长兵卫通名，[父子袭名](https://ja.wikipedia.org/wiki/田中長兵衛_(2代目))分两时点，未以袭名日推定矿权登记日。瑞芳和金瓜石可对读[矿山局后报印页 156–159](https://archive.org/details/bub_gb_p4lBAAAAIAAJ/page/n173/mode/2up)，二濑另见[印页 280](https://archive.org/details/bub_gb_p4lBAAAAIAAJ/page/n297/mode/1up)。官营制铁所所辖矿山与八幡高炉各记。
- `deposit_id`、`component_working_id` 对应 `data/resource-geography/sites-1900.json`。据[国土交通省宫原井资料](https://www.mlit.go.jp/tagengo-db/common/001928504.pdf)，三池矿群的宫原一号井深 150 米，1898 年开凿，二号井深 156.9 米，1901 年才开。矿群产量不赋给一号井。另有 7 行以校准矿名与区号定位到 `district_resources_1900.json`，其中釜石、筑丰和高岛存在单矿或矿区范围差异。关联表只作史料对照，未改变开局实体和绑定。

### 昆士兰煤田、新南威尔士科巴尔和塔斯马尼亚莱尔山

- `industry/queensland_ipswich_output.tsv` 18 行。昆士兰地质调查第 147 号[附表二印页 29](https://archive.org/details/geologyofwestmor1461came/page/n32/mode/1up)列伊普斯威奇煤田 1860–1882 年合计、1883–1898 年逐年和全期合计。1898 年 310,444 吨，价值 103,927 英镑。总值按原报，不拆成煤场报价。全表起点不足以确定商业开矿年，[市区伍登德线索](https://en.wikipedia.org/wiki/Ipswich,_Queensland)与雷德班克等矿址仍待分辨。
- `industry/new_south_wales_cobar_operations.tsv` 13 行。新南威尔士地质调查第 17 号 [Andrews 第一卷印页 3](https://archive.org/details/reportoncobarcop17andr/page/n20/mode/1up)区分 1869 年发现与 1871 年首次发运。[印页 16](https://archive.org/details/reportoncobarcop17andr/page/n39/mode/1up)记首批三吨矿石经劳斯运至阿德莱德，随后有组织开采，年末利恩带六名矿工接办。[分矿史印页 101–102](https://archive.org/details/reportoncobarcop17andr/page/n182/mode/2up)把露头发现放在 1870 年洪水后，与总述有异。1876 年两矿合并才称大科巴尔，投产年按前身矿点首运；1889 年停工、1893 年分成经营另记。正式 `district_resources_1900.json` 大科巴尔矿补 1871 年并换用上述印页 3，原[新南威尔士项目附件](https://majorprojects.planningportal.nsw.gov.au/prweb/PRRestService/mp/01/getContent?AttachRef=SSD-10419%2120210212T073529.391+GMT#page=48)留作矿区背景。1900 年买矿是既有经营者取得所有权，月份未明。
- `industry/new_south_wales_cobar_output.tsv` 37 行，按[印页 108](https://archive.org/details/reportoncobarcop17andr/page/n193/mode/1up)截到 1903 年，次年才合并切斯尼。首行原题 1871–1876，随后列截至 1876 年底的半年，不自行划开首段。1889 年栏按 8 月 3 日和脚注所称八个月并存，缺年不补零。原印矿石量、折铜吨数和百分数各列，含原表对 1881 年下半年品位、1887 年下半年日期的订正。1899 年矿石 123,834 吨、折铜 3,746 吨，1900 年分别为 114,465 和 3,475 吨，不作为精铜出厂量。
- `industry/tasmania_mount_lyell_leases.tsv` 30 行，J. W. Gregory [1905 年专著印页 19–20](https://archive.org/details/mountlyellminin00greggoog/page/n31/mode/2up)所录 1900 年 6 月 5 日矿租名录。租约年份可早于现持有公司成立，面积为英亩、路得和平方杆。带星三家矿址在达尔文山，表内面积没有赋给莱尔山单点。
- `industry/tasmania_mount_lyell_operations.tsv` 5 行和 `transport/tasmania_mount_lyell_rail.tsv` 4 行。印页 17–19 分开 1891 年送样、1893 年公司成立、1895 年熔炼建议和 1896 年首炉运行。后述日均处理矿石约千吨未给 1900 年分年量，亦不能定首次商业采矿年。[1898 年出版物印页 7–8](https://archive.org/details/mountlyellminest00russiala/page/n16/mode/2up)所说十炉全开仍属展望。矿山铁路 1896 年通至金河码头，1899 年再到斯特拉恩。

### 达荷美及属地的商人、种植经营、劳务和商品报价

Brunet 与 Giethlen 的 [1900 年地志附录印页 533–535](https://archive.org/details/dahomeyetdpenda01gietgoog/page/n535/mode/1up)列各地主要商人。前一页行政会写有 1 月 1 日，商人名录没有同样的日款。以下将无月日的当时资料列为 `reported_1900`，没有把商人、农场或价格指定到元旦当天。

- `industry/dahomey_merchant_directory.tsv` 12 个地点或地区组、84 个名录条目，分开行业及原书所用商人组别，保留 Porto-Novo、Whydah、Agoué 等处本地商人姓名。每地列一次的商号仍可能经营多个站点。共同列名的种植者、同一商号和联合地区照原书成组，未按行数推算人数、分店数或资本。缩写 Fabre (C.) 和 C.-F. Fabre、各处的 Layet 等不强配。
- `industry/dahomey_merchant_agents.tsv` 3 行补代理关系，Montaignac、Baudry 仅同册同地商人姓氏可通到前页行政会，保留候选。Maurice Olivier, Armand et Cie 连同 Deleuze 代理关系按原文列出，不拆逗号处的商号，不关联 A. Olivier。Armandon、Badou、Paraïso 等亦未因同姓就绑定人员。
- `industry/dahomey_farm_and_concession.tsv` 8 行。印页 [423](https://archive.org/details/dahomeyetdpenda01gietgoog/page/n434/mode/1up)列 Allada 两位种植者的试种、畜养及运输。印页 [431](https://archive.org/details/dahomeyetdpenda01gietgoog/page/n441/mode/1up)列 Ouémé 左岸特许 136,000 公顷、Dogba 商站、野生橡胶、棉作及棕榈产品交易。特许地不能全算农地或公司自营种植园。
- `economy/dahomey_land_and_labor.tsv` 6 行。印页 431–433 区分临时许可年费与正式土地费，农工每月 10–15 法郎另有实物权益，铁路土工需求 2,200 人并涉及村落徭役。
- `economy/dahomey_import_prices.tsv` 21 行。印页 [463–464、466](https://archive.org/details/dahomeyetdpenda01gietgoog/page/n472/mode/1up)分酒精度、包装、批售、销价和消费税，保留原列近似税额。波多诺伏王国常销汉堡岩盐每 20 公斤 1.85 法郎，波波地区与达荷美本地常销海盐每 25 公斤 2.50 法郎。各自消费税按每千公斤 14 或 6 法郎计。1897–1899 年织物数字为全境年度进口额。缺印页 465，未据前后页补商品。

### 美国两州煤矿、炼焦与诺福克装船

美国地质调查局《Mineral Resources of the United States, 1900》[印页 452](https://archive.org/details/mineralresources1900dayd/page/n457/mode/1up)将波卡洪塔斯煤区的开发与外运分别定在 1881、1883 年。正式 `district_resources_1900.json` 中 `Pocahontas / Virginia coal` 依首次商品外运补 `first_commercial_year` 为 1883 及原报链接，原[阿巴拉契亚地质资料](https://pubs.usgs.gov/of/1997/of97-447/Appalachian.htm)保留作地理参照。县界两侧井下相通，矿口设在弗吉尼亚 Tazewell 的产出照原报全归该县。西弗吉尼亚的 `New River / West Virginia coal` 范围更广，其商业年仍待独立资料。两处上限、开局产出与份额均未动。

- `industry/us_virginias_coal.tsv` 53 行，印页 [444](https://archive.org/details/mineralresources1900dayd/page/n449/mode/1up)、[449–450](https://archive.org/details/mineralresources1900dayd/page/n454/mode/1up)。1899、1900 年分县或县组、另列小矿及四个州年合计。各用途均为短吨，含矿上装运、本地销售及雇员使用、矿上动力供热与入焦炉用煤。产值、均价、平均开工日及平均用工随列。Tazewell 两年实产 844,027、970,866 短吨，吨均 0.54、0.90 美元。弗州 1900 年表中总量、分项与相邻页叙述未尽相合，包括全州均价表列 89 美分、文字 91 美分，保留原印。
- `industry/us_appalachian_districts.tsv` 为印页 453 四矿区 1886–1900 年 15 行，波卡洪塔斯一栏跨两州，1899、1900 年 6,033,344、6,901,637 短吨已含 Tazewell。`industry/us_pocahontas_accounts.tsv` 另录 7 条叙述，印页 452 称 1888、1889 年分别 1,376,010、2,292,288 吨，与次页表不同。1883 年 Tazewell 和 Mercer 合产 105,805 吨，[后出行业册印页 9](https://archive.org/details/storyofpocahonta00poca/page/n16/mode/1up)所述同年 60,828 吨未明确同一边界，均不拆到单一矿场。
- `industry/us_flat_top_coke.tsv` 为[印页 530](https://archive.org/details/mineralresources1900dayd/page/n535/mode/1up)西弗吉尼亚 Flat Top 1886–1900 年 15 行，分厂、已建炉和在建炉、用煤、焦炭实产、炉边价值与收率。1900 年 38 厂含 Tug River 一厂，用煤 1,952,274 短吨，产焦 1,208,838 短吨，不能并入煤产量。
- `transport/us_appalachian_coal_routes.tsv` 6 行，印页 452–453 所列四区外运铁路及卡纳瓦河，未分派线路运量。`transport/us_lamberts_point_shipments.tsv` 11 行，按[印页 352–353](https://archive.org/details/mineralresources1900dayd/page/n357/mode/1up) William Lamb 所报 1890–1900 年外销、船燃、沿海、本地与总量列**长吨**。`transport/us_lamberts_point_queue.tsv` 1 行，1900 年 1 月 15 日铁路供煤延迟，码头各类船共 91 艘，可容 155,985 吨，非实际装运量。目的地有国家和港口交叉称谓，未按地名分摊。

### 埃及红海山区 3134 及相邻沿海地带

依据 C. E. Stewart [1888 年红海石油调查](https://archive.org/details/reportonpetrole00algoog/page/n7/mode/1up)及埃及公共工程部测量局 T. Barron、W. F. Hume [1902 年东部沙漠中段地质报告](https://archive.org/details/topographyandge00humegoog/page/n7/mode/1up)。后者有早期转述、1896–1898 年野外观察和后出分析，分开使用。各表页码为原印页。现代定位摘自 [GeoNames EG](https://download.geonames.org/export/dump/EG.zip)，按 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 引用，选取地名和坐标与既有行政轮廓对读。

- `resources/egypt_red_sea_locators.tsv` 17 行。四处棕榈林附近的井名参照点都在 `modern_admin1_fallback:EGY-1556:khedivate_of_egypt` 与上层 9480，附带区域不另计资源。Jebel Zeit 山丘与港湾、Jemsa 油田位置不能互代。海岸港湾参照在 3132，两个 Jemsa 点在既有轮廓外，均未并入 3134。
- `resources/egypt_red_sea_land_water.tsv` 17 行。地质报告[印页 76–82](https://archive.org/details/topographyandge00humegoog/page/n144/mode/1up)、[98–100](https://archive.org/details/topographyandge00humegoog/page/n166/mode/1up)、254–255、294。沿线 150 公里见到四处棕榈林，Kufra 山麓一处明确为人栽。Mellaha 井旁约 0.75 平方公里为混生植被，附近咸水遭骆驼拒饮。Dokhan 井有牧人饮畜，Um Disi 有骆驼喜食的 bsilla。Abu Nakhla 井水质量在两报告中描述有别。已有栽植、畜饮地点和饲草证据，仍缺耕作、牧用面积和实际利用海岸长度，X1 继续待定。
- `resources/egypt_red_sea_water_samples.tsv` 6 行，按[印页 293–294](https://archive.org/details/topographyandge00humegoog/page/n361/mode/1up)分四处谷井泉及两处山中雨水池。1896 年 12 月下旬或 1897 年 10 月取样，延至 1901 年 5 月分析。原报说明保存期间成分可能变化，水样小，雨池仅部分测定。单位为十万分数，食盐折值与氯不相加。
- `resources/egypt_red_sea_assays.tsv` 10 行为[印页 260](https://archive.org/details/topographyandge00humegoog/page/n328/mode/1up) Alford 每吨金银试样结果，分本尼威特及余格令，横线留空，原印零保留。矿脉重复出现的行分列。Jasus 为含铅 50% 的小样，不能当全矿品位。’Aradia 旧采场及 Hammama 的叙述差别另记。
- `industry/egypt_red_sea_borings.tsv` 16 行，`industry/egypt_red_sea_workings.tsv` 9 行。Stewart 印页 3–6、11–12 与地质报告[印页 267–274](https://archive.org/details/topographyandge00humegoog/page/n335/mode/1up)所载 de Bay 井号、深度互有差异。保留先后三个深度的试钻经历、同名异井组和 Dixon Bey 岩层记录，不能累加成井数。试泵混合液、撇油估计、硫矿残迹及已弃井均不能据作 1900 年商业实产。
- `transport/egypt_red_sea_mine_access.tsv` 6 行。区分 Stewart 见到的港口工场短轨、拟议驼运供水和船运给养、调查时仍存的 Jemsa 运硫轻轨。缺轨距、里程及开局在用证明，未增正式运营网。

### 奥斯曼利比亚东部绿洲 5334 与费赞西谷 5344

`resources/libya_oasis_locators.tsv` 9 行。八处现代地名坐标取 [GeoNames LY](https://download.geonames.org/export/dump/LY.zip)，按 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 列出原标识及与旧轮廓的对应，另有 Rohlfs 在 Battifal 测得的北纬 28°56′22″、东经 21°44′10″。同名现代油田不作绿洲。按旅程前后村序保留异写与候选，不以单点外推整个耕地范围。

- `resources/libya_oasis_estimates.tsv` 8 行涉及四个绿洲。É. Reclus [1886 年《Nouvelle géographie universelle》卷十一印页 34](https://archive.org/details/bub_gb_4_cQAAAAIAAJ/page/n40/mode/1up)列 Aoudjila、Djalo、Ouâdi、Lechkerreh 估计面积、居民及棕榈株数，面积栏四数均带问号，末两地棕榈数亦有问号。F. Minutilli [1912 年《La Tripolitania》印页 352](https://archive.org/details/MinutilliTripolitania/page/n355/mode/1up)明引 Reclus，Ouâdi 的 1,080 人印作 1,000，仍归同一来源组。绿洲含沙丘和荒地。原表任何一行均不能用作 1900 年有效耕地。
- `resources/libya_oasis_uses.tsv` 24 行。东部留盐水灌园、跨绿洲取饮水、割汁采枣、盐场和牲畜资料。G. Rohlfs [1879 年旅程印页 259–260](https://archive.org/details/kufrareisevontri00rohl/page/n280/mode/1up)亲见 Battifal 水坑边骆驼啃食灯心草，属季节性行旅观测。西谷根据 [H. Barth 卷一印页 142–148](https://archive.org/details/Travelsdiscoverv118Bart)所记 1850 年 Moghras、Ugrefe、Jerma、Tewiwa 和 Tekertiba 沿线水井、谷田、林带、畜牧与成对驴力汲水装置，并列 Reclus 印页 102–103、108 和 Minutilli 印页 386、404–405 的树胶、水井、棕榈。早期见闻与后出转述未连续覆盖到开局，X1 两地只增利用证据。
- `economy/libya_audjila_palm_holdings.tsv` 13 行。按 Rohlfs [印页 220 脚注](https://archive.org/details/kufrareisevontri00rohl/page/n239/mode/1up)列宗教机构名下棕榈。明列 500 株、8 株、无树各一处，其余分“多”和未详。正文笼统说各处均有可观树产，与脚注不合处留细项。没有把持有数再加到全绿洲数上。
- `economy/libya_oasis_contracts.tsv` 7 行。印页 212 载 Djalo 宿营园租预付与口头答应补付，232 载 Audjila 采购，241 载 Bengasi 经纪人。[印页 251–252](https://archive.org/details/kufrareisevontri00rohl/page/n272/mode/1up)合同把护送酬金 18,000 皮阿斯特与租驼每头至 Uadai 的 1,000 皮阿斯特分列，印页 255–256 记已付约款，未换算成市价或全年运费。
- `transport/libya_oasis_caravans.tsv` 10 行。印页 258–261 每包 100 Pfd、通常两包一驼，长箱另收，另列途中驼群、七月宿站与抵达日。Reclus 所列四个向导目的地和 Barth 所记朝觐人群经行均无年流量，不设固定驮运线。

### 新喀里多尼亚市场、矿区生产与接运

`cshapes_gw_930` 对应经济表第 139 行。Jean Carol [《La Nouvelle-Calédonie minière et agricole》1900 年版](https://archive.org/details/enqutescolonial00carogoog/page/n88/mode/1up)及 Ph. Delord [1899 年实地旅记](https://archive.org/details/monvoyagedenqut00parigoog/page/n84/mode/1up)可与 [1902 年《La colonisation et le bagne》](https://archive.org/details/lacolonisatione00cologoog/page/n15/mode/1up)、Henri Barré [1906 年马赛殖民展汇编](https://archive.org/details/lescoloniesfran01unkngoog/page/n279/mode/1up)对读。年份不明处保留版次。商业总额、矿区地亩、月产、强制劳动人数均未转成居民人均国际元、城镇比例、钢产量或港口指数。人物以原书拼法保留，经营者未自动等同后继公司。

- `economy/new_caledonia_prices.tsv` 10 行，`economy/new_caledonia_pay.tsv` 7 行。努美阿普通时期每打蛋 1–2 法郎，布拉伊 0.60–0.75 法郎。当地咖啡收获季男女周薪、爪哇籍男女月薪、雇方对管理部门的一次性缴款、雇员月薪及雇方全年含口粮和签约费摊销等费用分列。不同年代和工种不可拼作同一户预算。
- `resources/new_caledonia_crops.tsv` 13 行，包括迪亚奥小麦试种、咖啡初产及盛产树龄、好田豆类单次收成及复种、当地块根食物、甘蔗加工与木薯和烟草补贴。未将试验产量乘上全部耕地。
- `industry/new_caledonia_operations.tsv` 29 行。Pilou 铜矿掘进月出矿 400–500 吨、现场存矿 15,000–20,000 吨、轨道和设备齐备后预期月出 5,000–6,000 吨各有不同含义。Népoui-Mouéo 当时报月出矿 3,000 吨，另有矿地、含量和作业方法。Barré 在 1900 年 Le Nickel 和 Société d’Exploitation Minière 名下分别列 1,400、350 名服刑劳工。前者与合同人日折算上限接近，后文另列实际派工异文，未加到全行业工人合计上。
- `industry/new_caledonia_ore_returns.tsv` 12 行，1900–1903 年三类矿业。1900 年镍矿石报 130,500 吨、铬矿石 13,000 吨。1903 年镍矿活动面积印页 275 正文作 113,000 公顷，276 表作 11,300 公顷。277 所列钴矿产量原印单位为吨，量级与前期及后附外运表相差很大，未擅改单位或采用作开局值。`industry/new_caledonia_nickel_groups.tsv` 按 Glasser 调查经 Barré 转述的东、西岸 14 组特许地登记，1901–1902 年在采不能倒推到开局。
- `transport/new_caledonia_mine_access.tsv` 23 行。Delord 于 1899 年 8 月 17 日见 Marguerite-Elise 载镍矿石 2,000 吨候拖，同页矿用轨道所接矿名原印 Néponi。Carol 写 Népoui，以 Feillet 站距锚地 27 公里、约 20 公里索道和 150 公里骡径分记。Decauville 月设计运量 15,000–20,000 吨。1902 年书中另述首府窄轨，但[汇编印页 281](https://archive.org/details/lescoloniesfran01unkngoog/page/n285/mode/1up)载公共铁路 1901 年 10 月 17 日才开工，1905 年 1 月 1 日始营至 Dumbéa。未用矿山接运线或后出线路替换正式开局营业里程。
- `economy/new_caledonia_` 下列六张同名前缀表各 7 行，按[印页 284–287](https://archive.org/details/lescoloniesfran01unkngoog/page/n288/mode/1up)保留 1898–1904 年连续序列。`trade.tsv` 为进出口总额，`import_origins.tsv`、`export_destinations.tsv` 为主要贸易伙伴，`import_goods.tsv`、`export_goods.tsv` 为主要商品，货值单位千法郎。外国合计包含所列外国伙伴，德国缺数留空。1904 年进出口总计与两项相加有差异，照原印。`export_tonnage.tsv` 为三种矿石和咖啡的公吨数。1899 年镍矿出口 101,908 吨、5,543 千法郎，1900 年 100,318 吨、5,879 千法郎。这些量不等于金属产量，货值除以重量也无法直接替代矿口报价。

### 蒂奥矿区的工人、合同、费用及矿务异文

- 经[新喀里多尼亚镍业史法语条目](https://fr.wikipedia.org/wiki/Histoire_du_nickel_en_Nouvelle-Cal%C3%A9donie)追至[努美阿学区史地教材第 14 页资料 25](https://histoire-geo.ac-noumea.nc/IMG/pdf/histoire_nickel.pdf#page=14)所收 E. Glasser 1904 年报告影印摘表。`industry/new_caledonia_thio_workers.tsv` 按 1902 年蒂奥四个矿场或矿群的七类工人及总计列 8 行，原表合计 869 人，符号留空。`economy/new_caledonia_thio_wages.tsv` 7 行为同页日薪区间，沿用原报分类名以便查表。工资组与人数分组不同，例如 361 名日本人并未依当时合同状态细分，不能据此合算工资总额或视作开局人数。
- `industry/new_caledonia_nickel_labor.tsv` 12 行及 `economy/new_caledonia_nickel_contracts.tsv` 2 行。Yann Bencivengo [2023 年文第 12 段](https://journals.openedition.org/ephaistos/11874)指出理论合同人日最多相当于约 1,300–1,400 人，实际派工范围 600–1,150 人，最后一名服刑劳工于 1900 年离开公司工地。[2014 年文第 35 段](https://journals.openedition.org/jso/7144)所写 1901 年是合同结束年份。Barré 1900 年数保留作异文。另依[2012 年文第 16、28–34 段](https://journals.openedition.org/jso/6725)追到 1900 年 6 月 11 日董事会记录，约定月薪从 32 改至 38 法郎、每人船费从 7 改至 9 英镑。1900 年 2 月签约、此后五批个人合同起算月与约千人分批抵达分列。
- `industry/new_caledonia_mineral_accounts.tsv` 20 行。美国《The Mineral Industry》[卷九印页 85、478](https://archive.org/details/gri_33125014726935)分矿体累计产出与半年外运。[卷十印页 488、491–492](https://archive.org/details/gri_33125014726992)关于 1900、1901 年钴矿，一处列出口 2,437 和 2,872 公吨，另一处 Power 写产出 2,437 和 3,123 公吨。外运混配品位也不同于选后矿石。与 Barré 卷内两种量级均需继续对照，不能把其印页 277 的吨数擅除以千，亦不以装船量代原矿。另留 1901–1902 年炉、矿和产权变动。
- `economy/new_caledonia_nickel_costs.tsv` 14 行。卷九印页 477 的 1900 年估计与[卷十二印页 280、492](https://archive.org/details/gri_33125014727115)的后出成本及净利分列。输欧海运每装运吨、每干吨与每公斤所含镍三种表达仅算一笔。1901–1902 年 Le Nickel 净利 2,306,305 法郎，另存 Barré 所报 2,429,000 法郎，两数差异未确证为特定扣项。

### 英属新几内亚与斐济的同值市场参数

两地市场基表同用人均 600、农业 10、工业 1 的生计参数。下列英国殖民部名录原报分别记录海关货值、财政、行业、运能以及地方税费。缺同年同口径的地区增加值、价格平价和信用存量，保留为两地各自的候选资料，不据此换算市场参数。吨数按原表 tons 或 tonnage，未折公吨。

- `cshapes_gw_911` 七表共 58 行。以 `british_new_guinea_` 为前缀，`economy/customs` 11 行、`transport/shipping` 9 行分录[1900 年卷印页 30](https://archive.org/details/colonial-office-list-1900/page/n94/mode/1up)与[1901 年卷印页 62](https://archive.org/details/ldpd_11897910_001/page/n119/mode/1up)的跨年财政、贸易和航运。前两年船吨横线不补零。次卷重印十个黄金出口量时，上方表格已删去 1889–90 年，又另列 1899–1900 年一块。依首卷完整十年配对，1898–99 年为 12,012 盎司。独立块中的黄金 3,920 盎司、石英 208 吨另入 `industry/mining` 4 行中的两行，未当作同口径续数。
- [印页 27–29](https://archive.org/details/colonial-office-list-1900/page/n91/mode/1up)所列 `resources/rainfall` 4 行统计期各一至五年，起讫未明。莫尔兹比港四年均值 37 英寸。另录 `resources/commodities` 10 行、`economy/trade_values` 7 行和 `transport/routes` 13 行。1898 年报关出口黄金值 25,600 镑，区别于上述跨年重量。弗莱河汽艇可行超过 500 英里，普拉里河 120 英里，未列常班与全境法定航道总长。
- `cshapes_gw_950` 十一表共 107 行。以 `fiji_` 为前缀，`economy/assessment` 6 行、`produce_tax` 9 行及 `local_accounts` 10 行据[1900 年卷影印 n178–179](https://archive.org/details/colonial-office-list-1900/page/n178/mode/1up)及[1901 年卷印页 161–162](https://archive.org/details/ldpd_11897910_001/page/n242/mode/1up)。十七省实物税按省、区、村逐级分派，椰干和棉花按年招标，甘蔗与糖厂多年签约。1898、1899 年超额折现退还 8,241、18,684 镑，区别于净税额。苏瓦、莱武卡各镇及学校管理局收支各含年度合计，不含当地原住民区账。
- `economy/staples` 12 行及 `other_exports` 16 行记录糖、椰干、水果等商品出口，含制糖副产蒸馏酒。1899 年珠母贝吨数及玉米货值末位不清留空。[1901 年卷印页 163](https://archive.org/details/ldpd_11897910_001/page/n244/mode/1up)的 `economy/trade`、`finance` 和 `transport/entered_cleared` 各 10 行，伙伴合计与原印总额有出入者照录，1893 年支出包含旧垫款。英国贸易列与经澳新转运的说明可并存，未据此添加直航。
- `transport/vessels` 8 行。1898 年原页海事局发证 285 艘，按船主分 111 艘和 174 艘，合 3,410 吨。1899 年发证 174 艘，其中 70 艘及 104 艘。两港年末登记数另列，均与进出港累计吨位区分。`transport/connections` 8 行与 `economy/postage` 8 行另据[1900 年卷 n180](https://archive.org/details/colonial-office-list-1900/page/n180/mode/1up)及次卷印页 163。苏瓦至巴城电话 120 英里已建，三方维护仅按计划列出。

### 苏必利尔湖矿区的投产、原矿外运与港价

正式 `data/world_map/historical/district_resources_1900.json` 在 `united_states_1900` 两个既有矿点填入商业年及所据来源。原注、位置、上限、可用率和开局产量均不动。九张候选表共 200 行，以下省略文件名前缀 `us_lake_superior_` 及扩展名。

- `industry/chronology` 19 行。经[Jackson Mine](https://en.wikipedia.org/wiki/Jackson_Mine)追至 Swineford 1876 年矿业史[印页 98–101](https://archive.org/details/historyreviewofc00swinrich/page/100/mode/1up)。马凯特铁矿带 9659 采用 1848 年。Jackson 矿在 1846 年的小量开采及样条早于商业制坯。公司自 1847 年在 Carp River 建炉，1848 年 2 月 10 日出铁，首批铁坯售 E. B. Ward 用于轮船。售出日未记，取投产年。美国地质调查局 [1900 年卷印页 83–84](https://archive.org/details/mineralresources1900dayd/page/n88/mode/1up)称北部锻炉 1847 年已用矿，记 1850 年外运试料约十吨，地方史记约五吨。[Crowell 与 Murray 1911 年矿录印页 9](https://archive.org/details/ironoreslakesup06murrgoog/page/n12/mode/1up)同记 1848 年出铁，称 1852 年首运六桶，印页 23 写五桶。1856 年起定期发运，不能用以否定本地商品生产。
- 赫尔利矿区 9685 取 1885 年。[1883–84 年卷印页 267–268](https://archive.org/details/mineralresources83will/page/267/mode/1up)明确截至 1884 年仅界河以东密歇根州 Colby 矿发运 1,022 长吨，威斯康星州一侧仍待开发。[1911 年矿录印页 84](https://archive.org/details/ironoreslakesup06murrgoog/page/n87/mode/1up)将 Germania 矿定位于威州第 46 镇区东 2 区第 24、25 节，1883 年开矿，1885 年起发运 5,468 吨、翌年 19,734 吨。[1886 年卷印页 69](https://archive.org/details/mineralresources00dayd/page/69/mode/1up)分别记 5,634 与 20,069 吨。两版首运年相合，吨数并存。
- `industry/output` 12 行和 `transport/cumulative` 7 行取[1900 年卷印页 45–46](https://archive.org/details/mineralresources1900dayd/page/n50/mode/1up)，按长吨分全湖五矿带年度实产与累计外运。1900 年戈格比克 3,104,033 长吨含两州，不能全给威州。马凯特 3,945,068 长吨为全带年产。外运一般不含供当地炉料的部分。累计表含杂项和总计。
- `transport/early_shipments` 11 行按 1886 年卷主要矿山列数，含一行合计。另据 1911 年矿录印页 55、80、84–86、89–90 录 `transport/mine_shipments` 76 行至 1902 年，有数才列。两表有重叠。印页 80 在 Cary 下回列 Odanah，印页 90 又以 Ottawa 前身重列，只抄后一处。1891 年前表 121,318 吨而后表留空，未移填。后出矿录所记矿法、代理和线路未推定为开局状态。
- `resources/cargo` 23 行据[印页 48](https://archive.org/details/mineralresources1900dayd/page/n53/mode/1up)及[印页 51](https://archive.org/details/mineralresources1900dayd/page/n56/mode/1up)。铁、磷、硅石、锰取同一货品纵列上下两数，水分另列，均为百分数。Aurora 标为矿场对全季发运所作分析，排除标作 1901 年预估的样本。Melrose No. 2 水分末位缺墨留空。商品可混配，货名不直接等同矿井，不能视为矿床平均品位。
- `transport/rail_freight` 10 行和 `lake_freight` 14 行取[1911 年矿录印页 25–26](https://archive.org/details/ironoreslakesup06murrgoog/page/n28/mode/1up)。矿山至码头为美分每吨，港口至伊利湖为美元每吨。戈格比克至阿什兰 1898 年起 40 美分，阿什兰等湖头港至伊利湖 1899 年 0.95 美元、1900 年 1.05 美元。另录 `economy/ore_prices` 28 行，按[印页 41–42](https://archive.org/details/ironoreslakesup06murrgoog/page/n45/mode/1up)分四矿带两品类在下湖港的每吨报价，未以到港价替矿口价。原表没有给戈格比克单列报价。

### 洛杉矶市区油井、企业、储罐和井口价

`united_states_1900` 既有 `Los Angeles City / California oil` 位于 9640。八表共 303 行，以下省略 `us_los_angeles_` 前缀和扩展名。

- [市油田条目](https://en.wikipedia.org/wiki/Los_Angeles_City_Oil_Field)引至 Prutzman [1913 年加州矿务局第 63 号报告印页 201–204](https://archive.org/details/petroleuminsouth00prutrich/page/203/mode/1up)。西区 Dryden 井早在 1857 年开挖，曾从井中提取重油销售，未给首售日期。另据[1907 年美国地质调查局第 309 号报告印页 139–140](https://archive.org/details/santaclaravalley00eldr/page/140/mode/1up)所引 1854–55 年勘察，该地已有沥青间歇售卖。约 1890 年两组井间歇出油，1892 年中央区成井，1896 年 11 月东区成井。缺同一品类的首笔在地交易年，正式商业年仍留空。`industry/chronology` 17 行分录上述阶段及市界两侧井组。
- Watts [1897 年第 11 号报告印页 11–13](https://archive.org/details/oilgasyieldingfo00wattrich/page/11/mode/1up)据井主或代理申报，`industry/well_returns` 105 个具名表项，以页号和表内次序识别。包括个人、合伙和公司，Embody & Stack 连列两项。原表总产 729,695 桶。井深和初遇油砂深度为英尺，密度保留原表度 B。每栏内斜线表示依次列值，连字符表示区间，等号表示原表分组，空项不补。各栏记录长短不同，无法逐井配齐。产量 None、New 与空白分列，不按满年拆分。
- [同书印页 13–14](https://archive.org/details/oilgasyieldingfo00wattrich/page/14/mode/1up) `transport/pipelines` 两条，管径英寸与长度英里按冒号前后列出。`industry/storage` 10 行为 1896 年 5 月罐容，含合计 251,900 桶。管线附属罐容与储罐表存在交叠，不能相加。`industry/stocks` 7 行为实存，5 月 30 日场内 34,190 桶、场外 55,800 桶。地点 inside 和 outside 均以 Second-Street Park 油田为界。
- Watts [1900 年第 19 号报告印页 62–66](https://archive.org/details/oilandgasyieldi00wattgoog/page/n85/mode/1up)。`industry/field_returns` 4 行为三区及合计，1899 年实产 1,032,036 桶，1900 年 6 月 30 日生产井 663 口，不能以次年井数反推全年单井均产。西区两数为 270,000 桶与 175 井，Prutzman 后来把 175 井与 1899 年一起表述。`industry/operators` 150 行为 7 月名录，含两条仅报 7 月 5 日、20 日钻井的记录。以正文月份为准，Mc…arry 姓氏缺墨。联系地址不代表井位。与 1895 年旧表、三区合计及跨界井组均有重合，不当作新设企业数。
- `economy/prices` 8 行分别记录旧井沥青、Maltman 堆场沥青及原油。[美国地质调查局 1900 年卷印页 585](https://archive.org/details/mineralresources1900dayd/page/n590/mode/1up)给市区井口每桶均价 98.79 美分，Newhall、Puente 和 Whittier 合报 1.03 美元，全县 1 美元。县总产量包含市外油井，未据此替换市区产量。

### 美国利马等油区的持续开采、管输和油区账

正式 `data/world_map/historical/district_resources_1900.json` 的 `united_states_1900` 9672 利马油田补 `first_commercial_year` 1885 及出处。判据为经营者持续批量生产。[俄亥俄州地调 Orton 印页 61–63](https://archive.org/details/preliminaryrepo00ortogoog/page/61/mode/1up)分别记纸厂初井六天 200 桶而后减产，第二井稳定抽油。[1906 年艾伦县史第 179 页](https://archive.org/details/historyofallenco01mill/page/179/mode/1up)明确第二井经营者 Citizens’ Gas Company，1885 年 12 月实产 1,450 桶，1886 年第一季度日均 26 桶。[联邦地调 1889–90 年合卷第 319 页](https://archive.org/details/mineralresources89dayd/page/319/mode/1up)亦定利马开发始于 1885 年。1885 年送匹兹堡试炼 40 桶无交货月份、售款或月产归属。12 月产出的去向与库存不明。现有报价始于 1886 年初，不能反计上年营业额。开局产量、能力、份额均未动。

本组十表以 `us_oil_` 开头，原油用桶、金额用当时美元，按以下范围保留各次统计。

- `industry/beginnings` 21 行含[蒙彼利埃 1889 年两井](https://archive.org/details/mineralresources89dayd/page/348/mode/1up)，一封一产，后者有采石场炉用与整车销售记录，未定首售。另[创办史第 333–335 页](https://archive.org/details/mineralresources89dayd/page/333/mode/1up)区分科罗拉多早年 Oil Creek、Coal Creek 与 1883 年洛巴赫农场，1887 年整并和首次州报年产另记。[1887 年报第 456 页](https://archive.org/details/mineralresources87dayd/page/456/mode/1up)两企业 56,295、20,000 桶已含于州报。
- `industry/district_output` 43 行含利马 1886–90、俄亥俄三区与州计 1895–1900、科罗拉多 1887–1900。`industry/state_returns` 40 行与 `industry/field_returns` 8 行据[1900 年报第 540、545 页](https://archive.org/details/mineralresources1900dayd/page/n545/mode/1up)按州、合报区与跨州油区分别抄录。西弗吉尼亚 Petroleum 与 Volcano 轻油归普通油项，重油合报。肯塔基与田纳西未售未用部分在全国有价总数之外。1899 年报表所列利马 16,377,174 桶已含于俄亥俄及跨州 20,225,356 桶中。第 545 页的东南俄亥俄还含第 570 页单列的 Mecca-Belden。`industry/completions` 52 行为 1899、1900 两油区逐月及年计，干井已含于完钻井。
- [1889–90 年合卷第 320–323 页](https://archive.org/details/mineralresources89dayd/page/320/mode/1up)的 `industry/ohio_stocks` 11 行按年末存量记，管线与炼厂以原栏为准，Mecca-Belden 仅取可辨合计，管存变化不能直接折消费。`industry/ohio_accounts` 4 行为 1889 年三区及州合计，土地包括自有和租入，作者指出租金与地价混用可能低估，井具估值偏向可拆设备。`economy/ohio_payroll` 11 行将同一工资按职种与工序各列一次，未含包工钻井等外付，办公室两处重列。
- [1887 年卷第 451 页](https://archive.org/details/mineralresources87dayd/page/451/mode/1up)的 `economy/lima_prices` 7 行按调价顺序列每桶美分，`transport/lima_runs` 13 行按月列管线收油及年合计。年合计与后版产量同数，仅计一次。

### 比利时国营干线、法荷接轨与早期票价

`data/alpha/historical_transport_network_1900/named_rail.json` 中 `rail:be:` 七条只动 `opened_on` 与相应史源。按指定经由线两端可通的日期，跟随原有城市级端点。未动站对、坐标、耗时成本、风险或容量。下列里程分段或含支线，没有写入情景估值。

- [Ferrier，《Manuel du voyageur sur le chemin de fer belge》，1844 年，印页 VI–XVI](https://www.tassignon.be/trains/PDF/CFB_1844.pdf#page=10)，对读 BelRail [25](https://www.belrail.be/F/infrastructure/lignes/025.html)、[50](https://www.belrail.be/F/infrastructure/lignes/050.html)、[50A](https://www.belrail.be/F/infrastructure/lignes/050A.html)、[36](https://www.belrail.be/F/infrastructure/lignes/036.html) 与荷文 [Belgische spoorlijnen](https://sites.google.com/view/belgischespoorlijnen/spoorlijnen/21-30)。布鲁塞尔经梅赫伦至安特卫普按末段 1836-05-03，至根特按 Wetteren 至 Gent-Zuid 1837-09-28。根特至布鲁日 1838-08-12，布鲁日至奥斯坦德 1838-08-28。布鲁塞尔经鲁汶至列日按 Ans 至 Liège 1842-05-01，同书 7 月 17 日另列斜坡工程。不以现代直达线建设时间或勘验专车倒填。
- [法国桥路与矿务总局《Situation des travaux》1843–44 印页 438–439](https://archive.org/details/bub_gb_9shBAAAAcAAJ/page/438/mode/1up)直接区分鲁贝至科特赖克 1842 年 11 月营业、1843 年 6 月轨道完成、1843-07-06 里尔 Lion-d’Or 临时站营业及 1844-01-25 迁 Fives。根特至里尔原 1842 年界改用第三项。法文维基 [Fives 至边境线](https://fr.wikipedia.org/wiki/Ligne_de_Fives_%C3%A0_Mouscron_(fronti%C3%A8re)) 列 7 月 2 日，沿[车站条目](https://fr.wikipedia.org/wiki/Gare_de_Fives)追至主管机关年报，取明载里尔营业者。
- [安特卫普至罗森达尔线路史](https://www.lijn-12.be/geschiedenis.php)列 1854 年 4 月试车及 6 月 26 日典礼。[荷方终站](https://www.stationsweb.nl/station.asp?station=roosendaal)启用及[荷文线路分段](https://nl.wikipedia.org/wiki/Spoorlijn_12)过境至终站均为 7 月 3 日，取后者。列日至亚琛仍保留既有 1843 年界，10 月 15 日典礼与[比方 37 号线](https://www.belrail.be/F/infrastructure/lignes/037.html)末段 24 日口径有异，继续追两国实际营业文书。
- `transport/belgium_rail_sections.tsv` 33 行按原表月份、日及事件列出，共用段只列一次。印页栏将罗马数字写为阿拉伯数字。`transport/belgium_rail_extent.tsv` 5 行为同书 XVIII 页四方向含支线及全网 561.5 公里，另存原 lieues 舍入。`economy/belgium_rail_fares.tsv` 60 行取 XXXII、XXXIV 页四个出发站有向三等票价，每法郎百生丁，Frontière 沿表不补站名。均属 1844 年册，不推至 1900 年。
- `transport/belgium_lille_works.tsv` 3 行为法方印页 423–425 的三批四段土方和工程长度，未覆盖站场全口径。`economy/belgium_frontier_capital.tsv` 3 行为法国两线预算、支出与合计，设备未单列于原批款。以上两表归 `country_fra`。

### 德属新几内亚的庄园、经理部与商船

`cshapes_gw_912` 人均收入、农工指数与英属新几内亚沿用相同设定。以下十表以 `german_new_guinea_` 开头，按 [Sack 与 Clark 编译的公司和政府报告](https://openresearch-repository.anu.edu.au/bitstreams/95d5a626-7020-4180-ac7b-a3888c4c39cb/download#page=170)印页 152–157、174、200–202 以及穆通自述将产品、用地、运力和市场渠道分开。同名机构与分站沿用组织档。公司报告年度截至 1899 年 3 月，叙事与补报延续至其后数月，未将这些补报回移到 3 月。

- `resources/estate_land` 59 行。赫伯茨赫厄主园公司账 1898 年 7 月底种植 626.5 公顷，1899 年 11 月底 931 公顷。政府 1899 年 4 月 1 日所报 751.5 公顷含道路住宅地 8，排除 Kokopo 旧站。1900 年 4 月 1 日所报 968.5 与明细有出入，胡椒备地 3.25 尚未种植。拉卢姆 1899 年四站合计 1,010，次年约 1,050，未用分站倒算。基尼古南业主报 400，次年实测修正为 350。混栽只录一块，教会园总地、已种、产果面积分列。`resources/estate_stock` 27 行含公司按每公顷百株推计的 86,650 株椰树。1899 年 10 月畜群原合计 122，牛羊合数已达 122，另列 12 匹马，未擅改原合计。
- `industry/company_labour` 21 行，经理部 746 人中主园 544 人，船员、调往商站或勘察队人员均在内。补报新分配 96 人未直接加至实有。`industry/estate_labour` 15 行取政府分站数，技术人员和劳工分列。`industry/estate_works` 14 行。瓦朗戈伊锯木厂的锅炉和设备于 1899 年 11 月 15 日起运，补讯称已开工，未给确日，次年 4 月政府列册。另录在建船场及可用设施。
- `industry/estate_output` 17 行。公司账 1898 年两批棉花利物浦交货净重 56,478 磅，次年首批售 13,350 公斤，二批在途 39 包。椰干第二段原印 1899 年 9 月至同年 3 月 31 日，保留倒置。拉卢姆 200 吨椰干、90,602 公斤原棉据编者第 2 注暂系全园。赫伯茨赫厄 1899–1900 年度园产出口椰干 32.5 吨，另见棉花与木棉。`economy/herbertshohe_trade` 8 行，经理部易货椰干出口逾 270 吨为 1898 年 12 月至 1899 年 12 月，不能并入园产或与商店营业额累加。
- `transport/herbertshohe_services` 23 行。旧栈桥 90 米仍在，1899 年 11 月中船港完成一半，拟建新栈桥约 30 米。园内缆车与后报窄轨关系待定。Senta 七航次招募 300 人、遣返 194 人。Alexandra 调用期间因事故与船长病故不能照常使用。
- [《The New Guinea Memoirs of Jean Baptiste Octave Mouton》印页 118–120](https://openresearch-repository.anu.edu.au/bitstreams/4d8aa2b2-8752-4a2a-a096-1a811f908289/download#page=133)所述 `transport/muruna` 8 行只列航次顺序及实物贸易。同一双桅船购入称 45 吨，另报约 50 总吨。`economy/mouton_terms` 10 行区分穆通私人庄园、商栈与 1897 年合伙商行。编注 95 的园工通常月给五马克、远地工人常暂留一半工钱至期满折物的惯例未指定年度，1907 年部分工人十马克另列，未移植至元旦。

### 俾斯麦群岛与威廉皇帝地的贸易、关款与航务

继续使用 `german_new_guinea_` 前缀，十四表据[同书帝国报告印页 175–178、189–193、197–199、202–205](https://openresearch-repository.anu.edu.au/bitstreams/95d5a626-7020-4180-ac7b-a3888c4c39cb/download#page=193)。区分俾斯麦群岛及所罗门部分岛屿、威廉皇帝地和两者合报的旧保护地。新纳入的太平洋岛屿未并入旧保护地账。

- `economy/archipelago_exports` 8 行、`trade_measures` 14 行。1898–99 年资料多由商行填报，政府只掌握椰干、海参与酒类等税课品。302 吨海参估价每吨 400 马克，原刊金额约 120,000，合计 939,110 与所列七项有 800 马克之差。前两年问号为原表所缺。`imperial_trade` 45 行按 1899 年 4 月 1 日至次年 4 月 1 日两地分别录进出口。原报货物流经新加坡、巴达维亚和悉尼，未据港口判原产。俾斯麦群岛出口估值降至 907,282 马克，原报指发货间隔长，单年账不能代表实产。
- `economy/imperial_receipts` 38 行。1899 年 4–6 月分区实收表五月三项 1,452、1,129.60、30 与所印合计 1,301.60 不符，六月三项 183.50、6,228.62、200 与合计 6,432.12 也不符。旧保护地全年预算 75,000 马克，正文称多收 7,420.87，原印实收合计为 82,155.87，两种表述差 265 马克。保留月、季、年原数。政府船预算由 4 万变 7 万，驻站延期约省 1.5 万，均未计为实收。
- `industry/trading_districts` 16 行，1899 年 4 月含境外 Greenwich 一站。`company_stations` 51 行按 1900 年 4 月各商行与原列地名组合记员额，同岛不同商行分列。E、W、C、M、I、N 依原书 European、white、Chinese、Malay、Indonesian、native，后接人数。widow 为商人遗孀。Pokonien 与 Essau 合报，Akani 兼作种植园。`independent_traders` 6 行仅为商业往来。`trading_staff` 33 行列五处中心合报、驻站与船员、商行汇总。Forsayth 称十五站及四类商人数，分地行与该口径不强配。180 名劳工含派至船只及商站者。`resources/archipelago_stock` 3 行含 1900 年 4 月 2 日群岛 205 头牛，庄园牛只不再加计。
- `transport/shipping_returns` 12 行。赫伯茨赫厄进出船舶合计 40,648、60,263 登记吨，均含军舰。Matupi 表称一历年，起讫却印 1899 年 1 月 1 日至 1900 年 12 月 31 日，32,384 登记吨未折年。`commercial_fleet` 15 行，Nukumanu 船重见印页 191，遇险地与 1900 年 6 月见 205。船名与船队分项不按吨数硬配。`mail_contracts` 4 行按两年报分别列航班间隔，每十二周两条新线各一往返，开行确日待考。`postal_returns` 20 行按站年和全报历年分别列，后者部分局未齐，报刊订户与订阅份数分开。`roads` 17 行分已建、在建及拟延伸，部分仅供步行。公路工程使用征调劳力和服劳役的囚犯。

### 普尔曼公司和瓦格纳交割

[更名和接收](../data/staging/historical_1900/industry/us_pullman_chronology.tsv) 16 行均对应 `pullman`。圣路易斯联储 FRASER 藏《The Commercial and Financial Chronicle》[1899 年 10 月 28 日第 909 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_18991028.pdf#page=35) 载董事会提议采用 The Pullman Company，定 12 月 5 日表决。[12 月 9 日第 1197 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_18991209.pdf#page=33) 报周二股东通过改名、增资、购产，四人新当选董事，当时预计次年元旦接收。[1900 年 1 月 6 日第 40 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_19000106.pdf#page=40) 明载 12 月 30 日正午 Wagner Palace Car Co. 财产及业务正式转交 Pullman Company。[10 月 27 日第 862 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_19001027.pdf#page=34) 林肯在年报述及 12 月 30 日购入，同页另记元旦接手经营。开局中文据交割时使用的名称改为普尔曼公司。州登记日期未定，芝加哥厂、原主体键及劳工池不变。

[财务与车辆厂](../data/staging/historical_1900/industry/us_pullman_accounts.tsv) 33 行结合[上年报第 905 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_18991028.pdf#page=31)与第 862 页。两年均截至 7 月末，后期包含接手业务。1900 年各厂制品值 16,704,111 美元与租金 322,158 美元相加比所列合计少 1 美元，三项照录。不同州财产、公司收益及制品价值不能折成单厂日产车辆数。[工资](../data/staging/historical_1900/economy/us_pullman_payroll.tsv) 3 行分普尔曼当地平均名册和全公司制造营运人数。[运务](../data/staging/historical_1900/transport/us_pullman_service.tsv) 12 行分合同覆盖铁路、车辆运行、乘客、四续约和三新约。后期运行英里有一位印痕不清，数值留空。

### 南伯利恒钢厂的租约与经营主体

[原厂史线索](https://en.wikipedia.org/wiki/Bethlehem_Steel) 记述同系公司分别持产和经营，后续取得资产的时间不能提前到开局。[租约和证券](../data/staging/historical_1900/industry/us_bethlehem_lease.tsv) 20 行。FRASER 藏《The Commercial and Financial Chronicle》[1899 年 5 月 20 日第 975 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_18990520.pdf#page=31) 载铁公司给股东的租赁通告。[7 月 8 日第 77 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_18990708.pdf#page=29) 称 4 月出租，[第 78 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_18990708.pdf#page=30) 明载钢铁公司 6 月 26 日正式承租接管。主表 `bethlehem_steel` 沿用厂名、位置和经营者，仅换经营者依据。`organization:bethlehem_iron` 是出租人候选键。首期每股 1 美元，原定约 10 月再催缴同额，但[12 月 16 日第 1250 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_18991216.pdf#page=36) 报两股分列、钢铁公司实收仍为每股 1 美元。首次股息的登记日与应付日同属一次分配。

[两公司收支](../data/staging/historical_1900/industry/us_bethlehem_accounts.tsv) 18 行中铁公司截至 1899 年 4 月的 11 个月不作年化。其上期报表净利减现金股息比所列结转数多 1 美元，保留原印。期末未完订单不计已交货。[1900 年 6 月 23 日第 1251 页](https://fraser.stlouisfed.org/docs/publications/cfc/cfc_19000623.pdf#page=35) 所列钢铁公司全年经营收益 2,122,000 美元，付铁公司租金 450,000 美元，恰与 750 万美元股本按 6% 计租相符。钢铁公司股息和盈余另列。两期账主不同，不能据此推年增长或钢吨数。

### 阿根廷圣克鲁斯牧场与港口

Roberto J. Payró，《La Australia argentina》1898 年版，[第 98–101 页](https://archive.org/download/laaustraliaarge01payrgoog/laaustraliaarge01payrgoog.pdf#page=116) 解释据 Siewert 绘制的地图。图中直线圈定的是 Grünbein 特许地，不能当作每家牧场界址。[牧业表](../data/staging/historical_1900/resources/argentina_santa_cruz_stock.tsv) 50 行分 44 个编号及另列的 Rudd。第 15 号分羊、牛、母马，第 33、34、41 号分列不同经营人。第 6 号原印 12 只羊，第 13 号尚无牲畜，第 18 号无人居住。空白数据保留。两处 Hamilton y Saunders 不推定为可相加的两群。

[地名](../data/staging/historical_1900/resources/argentina_santa_cruz_locators.tsv) 11 行据 [GeoNames 阿根廷](https://download.geonames.org/export/dump/AR.zip)（[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)）抽取坐标与类别，另列既有轮廓相交编号，9371 为阿根廷政体备用范围。[X1 史证](../data/staging/historical_1900/resources/argentina_santa_cruz_x1.tsv) 7 行涉及两个由多片组成的区。

- 2392 的参考点靠近 Monte Dinero。[图 44 号](https://archive.org/download/laaustraliaarge01payrgoog/laaustraliaarge01payrgoog.pdf#page=119) Woods y Cía. 在这一带养羊超过一万只。图 24 号 Felton 的 18,000 只在加列戈斯河北，43 号山毛榉林和少量羊在西部。界标、同名居民点和山头不能确定各牧场覆盖面积。
- 1461 包括圣胡利安港点。[第 47–50 页](https://archive.org/download/laaustraliaarge01payrgoog/laaustraliaarge01payrgoog.pdf#page=63) 载霍普牧场距圣胡利安九里格，港区牧场产品直送英格兰。不能把全地 10 万只羊归给沿岸碎片。另据[西文地名条目](https://es.wikipedia.org/wiki/Cabo_Blanco_(Argentina))追至[当地报刊](https://www.tiemposur.com.ar/info-general/43741-salina-de-cabo-blanco-una-reserva-dormida)，1899 年特许与小量采盐、1901 年勘探要分开。盐田点在 1462 与 9371，只有同名聚落点在 1461，未用作该区开采证据。

[地方存栏与商行](../data/staging/historical_1900/economy/argentina_santa_cruz_returns.tsv) 7 行据[第 56 页](https://archive.org/download/laaustraliaarge01payrgoog/laaustraliaarge01payrgoog.pdf#page=72)。商行资本按原书 pesos，地方与牧场存栏可能重合。[道路、锚地与电报](../data/staging/historical_1900/transport/argentina_santa_cruz_links.tsv) 21 行。Funes 在圣胡利安测得内锚地低潮 9 至 10 噚。地线所需 10,600 根电杆含七地分配，运抵海岸的准备工作不代表电报线已通。两区有效牧场、林地和渔采岸长仍待分区证据。

### 法属索马里南岸、供水和铁路

三份同期材料分别为 Sylvain Vignéras [1900 年博览会官书](https://archive.org/details/noticesurlactef00vigngoog)、Maurice Bernard-Dutreil [1900 年 11 月巴黎大学法学论文](https://archive.org/details/IA41547226_0022) 和英国海军部 [1900 年领航书](https://archive.org/details/redseaadenpilot1900)。表内 edition 指出版年，未确切标日的叙述不回填元旦。法文官书的第 12 至 21 页在扫描件中重复，取最先出现的页。

- [13 个定位点](../data/staging/historical_1900/resources/djibouti_locators.tsv) 据 [GeoNames 吉布提数据](https://download.geonames.org/export/dump/DJ.zip)（[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)）选取名称、类别、坐标并附所属轮廓。9416 为政体备用范围。[X1 证据](../data/staging/historical_1900/resources/djibouti_x1.tsv) 8 行，[园圃](../data/staging/historical_1900/resources/djibouti_gardens.tsv) 10 行，[锚地](../data/staging/historical_1900/transport/djibouti_anchorages.tsv) 9 行。2889 对应南岸一带。古贝特入口海域有珠母贝，塔朱拉湾有船采建材珊瑚块，潜水调查和养殖计划不证明整段有产。航海资料显示多段近岸水深崖陡。2890 有谢贝莱车站定位，八公里外通泽拉路沿线的试种园没有足够地址。安布利井灌园、安巴达泉区参照点均落邻区。牧地、耕地与渔采岸长未改。
- [工场和设施](../data/staging/historical_1900/industry/djibouti_sites.tsv) 15 行，[价格和工人](../data/staging/historical_1900/economy/djibouti_local.tsv) 14 行。论文第 94–95 页水务公司兼制冰的业务与官书第 52–53 页 Société industrielle de Djibouti 对应，按同一运营方候选关联。1899 年 6 月起制冰，1900 年 3 月收入另记。每日约 600 立方米是可供水量，Comptoir 的两窑合计日产石灰 10 吨。5,000 吨为拟常备煤量。区域市场仍沿用 600 国际元、农业 10 和工业 1 的低置信度假设。地方产量、分类商户或工资无同口径的全区分母。
- [铁路](../data/staging/historical_1900/transport/djibouti_rail.tsv) 22 行。[法文条目](https://fr.wikipedia.org/wiki/Chemin_de_fer_djibouto-%C3%A9thiopien)与[论文第 77 页](https://archive.org/download/IA41547226_0022/IA41547226_0022.pdf#page=85)所述首段 108 公里于 1900 年 7 月 14 日通车，余程由商队接运。官书第 12 页约 110 公里施工进度不作元旦运营里程。官书记两桥位于第 20、52 公里，各 160 米，最大坡度不逾 25‰。论文第 79–80 页指第一桥在第 19 公里，总开口 156 米，线路坡度上限为 35‰。并存原口径，票价和运量预测亦分列。

### 吉布提海关 1899 年 5 至 12 月

Vignéras [第 56–64 页](https://archive.org/download/noticesurlactef00vigngoog/noticesurlactef00vigngoog.pdf#page=72) 的 Corrard 表和 Bernard-Dutreil [第 64–69 页](https://archive.org/download/IA41547226_0022/IA41547226_0022.pdf#page=72) 属同一期间的统计。海关自 5 月起定期登记，进口只计主要商品，零项杂货和武器等未入总额。下列四表 191 行以官书为主，不把复刊计作又一次交易。

- [商品和税价](../data/staging/historical_1900/economy/djibouti_customs_goods.tsv) 43 行，出口 7 项、A 组进口 25 项、B 组进口 11 项。A 组原题 Objets d’alimentation，下列木料、煤、石油、酒和烟草等按原表归组。进口栏为消费税，横线按原印保留。出口仅征皮张税，运法豁免。运法费率与税额分列。原表驳杂，如精糖 42,787 公斤、每公斤 0.43 法郎、总值 1,483.61 法郎，照印数收录，不能以列乘积改写。
- [往来地](../data/staging/historical_1900/economy/djibouti_customs_partners.tsv) 130 行仅转列有数值的格子。出口和 A 组按数量，B 组按法郎并含七列来源地合计。来源地多为装运口岸，不能据此指认制造国。正文第 60 页即另述经埃及来的酒。以第 59 页为准，叶烟印度数 3,554 不归入下行制成烟。论文复刊对印度列、奶酪法国数、也门椰枣及蔬菜罐头总数等另有异文。
- [分表和汇总](../data/staging/historical_1900/economy/djibouti_customs_totals.tsv) 8 行。官书 A 表末 1,668,974.54 与论文相同，官书第 63 页汇总却列 1,668,954.54，保留 20 法郎之差。印列进出口总计 2,889,785.26 法郎，不推全年贸易额或国内生产总值。
- [市价](../data/staging/historical_1900/economy/djibouti_quotations.tsv) 10 行。官书咖啡价注 1900 年 2 月 1 日，论文作 2 月 10 日，三种价格相同，暂按两次刊录留存，不认为独立观测。哈勒尔产地价格未单注日。25 匹一包的本色棉布两种币价是原书同笔报价。

### 吉布提、泽拉和亚丁的运费

- [商队](../data/staging/historical_1900/transport/djibouti_caravans.tsv) 31 行。[论文第 70 页脚注](https://archive.org/download/IA41547226_0022/IA41547226_0022.pdf#page=78) 载 1899 年第四季度吉布提与哈勒尔间商队用骆驼 2,488 头，不推唯一存栏。官书第 42–44 页名义全驮 224 公斤、实际不逾 200 公斤。论文按亚丁单位 15 frazlas 约 210 公斤。哈勒尔与绍阿同名单位重量不同。沿途 8% 税两书记收地有异，未作两次加收。
- [64 件货物的两路运费](../data/staging/historical_1900/transport/djibouti_zeila_estimate.tsv) 2 行来自[同一商人](https://archive.org/download/IA41547226_0022/IA41547226_0022.pdf#page=79)。实际经泽拉，改走吉布提预估少支 145 法郎。后者只有估价。两路各 16 驮按原报法郎和卢比并列，未用另一段的汇率代算。
- [海线、装卸和电报](../data/staging/historical_1900/transport/djibouti_sea_services.tsv) 22 行。[官书第 50–52 页](https://archive.org/download/noticesurlactef00vigngoog/noticesurlactef00vigngoog.pdf#page=66)、论文第 83–84 页、英国领航书第 366 页分别按每月船数、班次及邮船停靠间隔记 Messageries。英法运费与另付卸费分开。英国每吨下限官书记 35 法郎，论文记 33。Dwina 的 1,600 是登记吨位。
- [补煤和靠岸](../data/staging/historical_1900/transport/djibouti_bunkering.tsv) 10 行。Messageries 已在 Marabout 设煤栈并订政府供货约。[领航书第 366 页](https://archive.org/details/redseaadenpilot1900/page/366/mode/1up) 的港存 4,000 至 5,000 英制原报 tons 由驳船散装供应，与官书第 54 页新公司拟备 5,000 公吨分开。每吨 36 法郎为新公司期望售价，43 法郎为佩里姆岛及亚丁比较价。未把港存、再供煤、海关进口及亚丁旧年加煤量相加。

### 古拉拉、图阿特和提迪凯勒特的枣椰园

- [1891 年地志](https://archive.org/details/saharaalgrieng00depo)按区列举种植、灌溉及交换活动。[分区记录](../data/staging/historical_1900/resources/algeria_palms_1891.tsv) 28 行另附 3 项大区估数。Deporter 分别估 300 万、350 万、150 万株。原书大区数有取整，未依细项重算。第 20、27、34 页 Aouguerout、Charouin、Tamest 影印分别为 55 万、5 万、25 万。第 41 页 In-Salah 的盐沼当时未开采。
- [15 个参照点](../data/staging/historical_1900/resources/algeria_locators.tsv)取 [GeoNames DZ](https://download.geonames.org/export/dump/DZ.zip)，CC BY 4.0。旧区辖多个聚落，现点名只作定位。2976 内的 Aouguerout 地下引水、Timimoun 园作、Tamentit 棉田和枣园为原地生产证据。In-Salah 点落 3007，不能把三地树数尽归 2976。430 仅沿用旧图检索键，1899 年 12 月底法军进入 In-Salah，其他绿洲占领另有时间，不用后来行政区划判定开局归属。
- Martin 在[第 300–301 页](https://archive.org/download/lesoasissaharien00mart/lesoasissaharien00mart.pdf#page=320)称 1906 年各地议事会首次按地类、龄级和品种详细调查。[地类和龄级表](../data/staging/historical_1900/resources/algeria_palms_1906.tsv) 16 行，含原表小计和总计。gharsa 未结果，aardha 已收一二季，mekernefa 第三至五季，bekra 盛果，kebira 衰退，charefa 老树。总数 1,429,652 株含幼树、雄树等。第 306 页明言各区旱地漏报，两版不能据差额推死亡、砍伐或种植变化。
- [估产表](../data/staging/historical_1900/industry/algeria_date_yield_estimates.tsv) 13 行依[第 304–305 页](https://archive.org/download/lesoasissaharien00mart/lesoasissaharien00mart.pdf#page=324)。wet 合并园地和湿地，dry 指旱地，空格保留原表未计产的龄级。估产按雄树占三十分之一扣减，单位为公担。第 305 页盛果栏印 Tekra，前表和正文为 Bekra。古拉拉园地及湿地 aardha 原印 1,864.67，与三地合计 7,202.60 不相合，保留两数。全书估常年 212,815.82 公担，1905 年外运 14,000 驮。作者另估常年出口约 2 万公担、当地可用约 19.2 万公担。这些数不能作 1899 年实收或面积。

在这两批绿洲资料中，task_id 保留 430 旧图键，local_task_id 分别采用 `gap:gourara`、`gap:touat`、`gap:tidikelt`。以竖线联列的记录标明跨地、共同调查范围或过境关系，数值只计一次。依 Martin [第 194–195 页](https://archive.org/download/lesoasissaharien00mart/lesoasissaharien00mart.pdf#page=214)及[第 246 页](https://archive.org/download/lesoasissaharien00mart/lesoasissaharien00mart.pdf#page=266)定位，Teçabit 属古拉拉，1670 水册曾列图阿特。Sebâ 在图阿特名下，1891 地志却将 Sba 列古拉拉，故该书古拉拉总数关联两地而保留原书区域。当地分区键只对应地理范围，不把 1906 年官署管辖追溯到 1900 年。

### 三片绿洲的粮源、驼队和现价

以下均据 [Martin 第一卷](https://archive.org/details/lesoasissaharien00mart) 占领后的考察和各站报告，归入同地后年比较。缺确切观察年的树价和季节采矿以 1908 版标识。

- [三项采矿](../data/staging/historical_1900/resources/algeria_oases_extraction.tsv)中，硝石约 36 人七八月开采，全部年收仅约两驮。作者称可采地块少，取后多年方能再采。盐多供当地，不据此估制盐厂产能。[枣椰树价](../data/staging/historical_1900/economy/algeria_oases_tree_prices.tsv) 11 组，限园地或湿地初入盛果期的优株，Akabli 每株两 metkals 合四法郎，古拉拉上部一带可达四十法郎。
- [粮谷供给](../data/staging/historical_1900/economy/algeria_oases_grain.tsv) 16 行。1904 年图阿特冬粮为区长估计，余区及夏粮多为作者推算。古拉拉冬粮[同页](https://archive.org/download/lesoasissaharien00mart/lesoasissaharien00mart.pdf#page=329)正文 21,000 公担，表列 23,000 公担。1904 年驻军和图阿雷格人购买后的日均可用量与 1904–05 两年未扣驻军购买的日均量都写作 300 克，分列。
- [区际驮运](../data/staging/historical_1900/transport/algeria_oases_traffic.tsv) 8 行，1905 年古拉拉去图阿特缺报，最后两行同印 Tidikelt 至 Gourara，不改方向。单向 66 驴驮、179 骆驼驮，来回数由原作者加倍。[外来商队](../data/staging/historical_1900/transport/algeria_oases_caravans.tsv) 13 行，按来路的 1905 年表载南奥兰 9,383 头，年度大商队叙述另列 17,556 头，前表有商队缺规模。1906 年并列 9,150 和 840，后文仅以第一数估算饲料，两项不得合算为对应贸易表运力。
- [商队价格及货流](../data/staging/historical_1900/economy/algeria_oases_caravan_prices.tsv) 53 行，分 1906 年古拉拉到货、过境图阿特、带回货和停留消费。四品种椰枣共 9,250 驮。表中 25 公斤装黄油、原毛、干肉和咖啡的数量单价与总值存在出入，另有公斤价异文。载畜饲料的袋数单价也不能复现原估开支。均保留原印，驮重未统一换算。
- [以枣易货](../data/staging/historical_1900/economy/algeria_oases_barter.tsv)五项与现金价分列。[第 323–324 页](https://archive.org/download/lesoasissaharien00mart/lesoasissaharien00mart.pdf#page=345)称税款限期使卖者急需现钱，hamira 每驮上冬 30 法郎，本季 24 法郎。作者将进货现金表 316,000 法郎与实际交换折值约 400,000 法郎区别，后者减去带回货及消费约 338,000 法郎，估商队带走现金差额 62,000 法郎，另文记带来 58,000 法郎。这里不作收支平衡调整，也不据此改开局信用或一般物价。

### 阿尔及利亚铁路及突尼斯边境接续

- A.-P. Tuillier [1900 年巴黎大学论文第 56–57 页](https://archive.org/download/IA41550202_0097/IA41550202_0097.pdf#page=60)载 1899 年 8 月 1 日一般利益铁路共 2,905 公里。[六网及合计](../data/staging/historical_1900/transport/algeria_rail_1899.tsv) 9 行，工矿线 28 公里、有轨电车 95 公里另列。以该时点最近分网合计替换 `cshapes_gw_615` 经济紧凑表原 0 与运输紧凑表原 1,200。沿用前述有据里程的设定范围 85%–115% 取整为 2,469–3,341，两表一致，不改可信度或线路服务参数。
- Maurice Antoine Bernard [1913 年巴黎大学论文第 24–25 页](https://archive.org/download/lescheminsdefera00bern/lescheminsdefera00bern.pdf#page=40)列 1912 年末[33 段铁路和历年通车区间](../data/staging/historical_1900/transport/algeria_rail_sections.tsv)。1899 年以前各段与六网数相应，PLM 和 Franco-Algérienne 还各有 5 公里港口支线差。Tuillier 第 56 页前文提到 Aïn-Sefra 南延 84 公里开放，第 73 页又把直至 Duveyrier 的全线列作在建。Bernard 第 20、24 页列首段 1901 年营业，[Morton](https://alger-roi.fr/Alger/transports/chemin_fer/morton/developpement_gamt71.htm) 记 118 公里至 Duveyrier 于 1901 年 8 月 31 日开通。未证实较早军运与公众营业的界限，故保留六网明载总数，不另加减南延段。
- [阿尔及利亚与突尼斯联合统计](../data/staging/historical_1900/transport/algeria_rail_combined.tsv)仅作两地合报。[法国统计年鉴 1901 年卷第 446 页表 II](https://archive.org/details/annuaire-statistique-de-la-france_1901_21/page/n489/mode/1up)记 1899 年底 3,590 公里，年均 3,567 公里。两地合数不用于倒推突尼斯里程。
- [营业与验收时点](../data/staging/historical_1900/transport/algeria_rail_opening.tsv) 15 行。由[法文维基](https://fr.wikipedia.org/wiki/Ligne_d%27Alger_%C3%A0_Skikda)追至 Morton，另据 Bernard 第 13–16、22 页。四条正式线保留键、主体、两端和运行参数。阿尔及尔至奥兰全通 1871 年 5 月 1 日，至君士坦丁全通 1886 年 11 月 3 日。君士坦丁经 Kroub、Guelma 和 Duvivier 至苏克阿赫拉斯以末段 1881 年 6 月 30 日营业为准，替换原跨境年份。Guelma 至 Kroub 的月日有异，不影响末段判断。
- [1893 年第二卷第 166 页](https://archive.org/download/latunisieavante02faucgoog/latunisieavante02faucgoog.pdf#page=177)载苏克阿赫拉斯至 Ghardimaou 于 1884 年 9 月 22 日验收。正式日期取 Bernard 与 Morton 同载的 9 月 29 日营业接通。[法国外交部 1881–1890 年报告第 65 页](https://archive.org/download/rapportauprside02trgoog/rapportauprside02trgoog.pdf#page=76)明确突尼斯国内线早于 1884 年已到 Ghardimaou。1880 年 10 月 11 日验收记录笼统写突尼斯诸线，该国内线日期的后续修订见下文突尼斯国内线。

### 各地蔗糖、甜菜糖和出口量

[美国农业部 1901 年鉴第 764–765 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=856)的 Sugar crop 表跨两个印页，选取 1898–99、1899–1900、1900–01 三个榨季。单位为 2,240 磅的长吨。每行按原刊有数的榨季录值，缺栏不作零。蔗糖和美国甜菜糖用 Willett & Gray，欧洲甜菜糖用 Licht。糖重不能作原料重量、日榨能力或公历年产出。

- [糖业分区和汇编合计](../data/staging/historical_1900/industry/world_sugar_production.tsv)保留原列地理层级。圣克罗伊、爪哇只占所在政体的一部分。安提瓜和圣基茨合报，海地与多米尼加合报，两组均不拆。欧洲 Austria 未将匈牙利分列。美国甜菜糖按州和地区列至俄亥俄，威斯康星在这三季均无数。1899–1900 榨季威利特和格雷所列蔗糖总量 2,878,904 长吨，欧洲和美国甜菜糖各 5,518,048 与 72,944 长吨。全球合计与多个地区小计混入部分出口数，标为 mixed_total。
- [八地明确标明出口的记录](../data/staging/historical_1900/economy/world_sugar_exports.tsv)已从地别生产记录中分出。包括特立尼达、巴巴多斯、马提尼克、英属圭亚那、秘鲁、英属印度、菲律宾和斐济。斐济 1899–1900 榨季出口 31,000 长吨，[殖民部名录年度表](../data/staging/historical_1900/economy/fiji_staples.tsv)载 1899 年 28,403 吨，统计时间不同。暂不据汇编中的整数反推国内消费和工厂实绩。

### 各地玉米和小麦收获量

[玉米](../data/staging/historical_1900/industry/world_crops_maize.tsv)按[美国农业部 1901 年鉴第 697 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=789)，[小麦](../data/staging/historical_1900/industry/world_crops_wheat.tsv)按[第 705–706 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=797)。逐区取 1898、1899、1900 三年，单位蒲式耳。名称随原表，合计按原印，重复的洲别回顾不再计行。1899 是开局前收成参考，1900 全年数只作对读。原报缺少若干产区，洲合计不能覆盖未列地区。未把收获量当作耕地面积、可销售余粮或元旦库存。

- 玉米表的加拿大仅安大略，保加利亚与东鲁米利亚合报；小麦分列安大略、马尼托巴及其余加拿大，Bulgaria 单列但边界仍待分辨。罗马尼亚玉米 1898 年 101,907,000 蒲式耳，1899 年 27,721,000，1900 年 84,730,000。保留逐年变化，不据一年推存量或长期产能。
- 小麦表波斯尼亚与黑塞哥维那合报且已进入奥匈栏下，克罗地亚和斯拉沃尼亚亦在该组。1900 年奥匈合计原印 191,935,000，与各项不合。俄罗斯欧洲部分含俄属波兰、北高加索及芬兰，亚洲部分含西伯利亚、中亚、外高加索，不能反推布哈拉或希瓦。英国分岛，瑞典、挪威各列。南澳大利亚不再按面积分摊到北部地区。

### 各地燕麦、大麦和黑麦收获量

续用美国农业部 1901 年鉴国别收成表。逐行列 1898、1899、1900 年蒲式耳数，三种作物的蒲式耳不能直接相加推重量。[燕麦](../data/staging/historical_1900/industry/world_crops_oats.tsv)据[第 716–717 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=808)，欧洲总数取次页的洲别回顾。[大麦](../data/staging/historical_1900/industry/world_crops_barley.tsv)据[第 725–726 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=817)，[黑麦](../data/staging/historical_1900/industry/world_crops_rye.tsv)据[第 731–732 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=823)。

- 俄属欧洲限本部、俄属波兰、北高加索，俄属亚洲限西伯利亚和中亚。燕麦的亚洲总数恰与俄属亚洲同列同量。日本另见大麦和黑麦，突尼斯仅列大麦，1899 年 7,000,000 蒲式耳。作物表未列一地时不能视为绝收。
- 奥匈合计下仅见奥地利、匈牙利、克罗地亚及斯拉沃尼亚，不能沿用小麦表的波黑分项。黑麦在英国 1899、1900 年各报 2,000,000 蒲式耳，大不列颠与爱尔兰分栏均缺，未按 1898 年比例拆分。洲别和各级合计均照印，供逐级引用，不与下属行叠加。

### 啤酒花与亚麻原料

[啤酒花](../data/staging/historical_1900/industry/world_crops_hops.tsv)按[美国农业部 1901 年鉴第 759 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=851)逐年计 180 磅包。标题 1896–1900，实际有数到 1899 年，空栏不建观察行。美国 1899 年 235,300 包涵盖加利福尼亚、俄勒冈、华盛顿和纽约。澳大利亚只合维多利亚、塔斯马尼亚；比利时 1899 年 70,311 包明列包括荷兰，与 1898 年 30,630 包的统计区未必相同。英格兰单列。

[亚麻籽](../data/staging/historical_1900/industry/world_crops_flaxseed.tsv)计蒲式耳，[纤维](../data/staging/historical_1900/industry/world_crops_flax_fiber.tsv)计磅，据[第 761 页](https://archive.org/download/yoa1901/yoa1901.pdf#page=853)取 1898–1900 年。加拿大仅见马尼托巴籽，纤维仅欧洲有数。各行报告年份不总是收成时间，脚注逐格保留。塞尔维亚两种产品三年同用 1897 年数，意大利纤维取 1892–1895 年均值，荷兰后两年取 1896–1898 年均值。瑞典、比利时和保加利亚 1900 年用 1897–1899 年均值。美国籽和墨西哥、英属印度的末年籽是商业估算。合计保留原印，不依据同值推断生产停滞，也不换算成厂内可用原料。

### 非洲十三地贸易额

[分地进出口](../data/staging/historical_1900/economy/world_trade_africa.tsv)据美国商务劳工部统计局 1904 年 4 月 *Statistical Abstract of the World* [引言第 3725–3728 页](https://archive.org/download/statisticalabstr00unse_29/statisticalabstr00unse_29.pdf#page=11)及[第 3798–3803 页](https://archive.org/download/statisticalabstr00unse_29/statisticalabstr00unse_29.pdf#page=84)，各取 1898、1899、1900 年。保留汇编折算的当时美元和千位精度。进口、出口分列，不录差额。总贸易额、商品一般贸易和专门贸易是各自口径，不能相加。汇编的估价、兑换、报关范围随统计区而变，不能据此倒推出本币原报、开局人均收入或关税收入。

- 开普不含陆界贸易。专门进口按消费，专门出口包括南非钻石。1899 年专门进口 89,911,000，高于一般进口 74,803,000，照录两栏。南非黄金出口 67,230,000 已含在金银出口 69,255,000 内，不能视为开普矿山产出。纳塔尔含转运，海运进口含政府物资和铁路器材，后段出口还含陆路，陆路起年未明。埃及专门商品贸易与硬币分报。
- 法方十地中阿尔及利亚为专门贸易，其余仅标总贸易。刚果为法属刚果。马达加斯加自 1896 年起纳入本岛。马约特沿用原表范围，1899 年进口 108,000、出口 253,000，不延伸至全科摩罗。法属几内亚与达荷美不得同各港本币账叠加。西非法属内地转隶前后海关覆盖范围待对读，未把内陆产地归给经转港。

### 澳大拉西亚、菲律宾、新喀里多尼亚和塔希提

[贸易明细](../data/staging/historical_1900/economy/world_trade_oceania.tsv)按同一汇编[第 3788–3796 页](https://archive.org/download/statisticalabstr00unse_29/statisticalabstr00unse_29.pdf#page=74)的大洋洲分组。澳大利亚六殖民地逐地、另新西兰，各列 1898–1900 年商品、金、银和原列金银合计。分项因取整等原因未必与合计相合，不补差，不将殖民地间往来算成全澳对外贸易。金银进出含货币移动，不能直接填入开采量。

- 南澳大利亚排除北领地、殖民地间牲畜调运和部分未报墨累河贸易。西澳大利亚 1898 年银出口无数，1899 年银进口、1900 年金进口明记不足 1,000 美元，后两格按脚注保留上界。新西兰 1899、1900 年商品出口未计与南非战争有关的马匹、饲料等输送。
- 菲律宾在此原报分组，任务仍属东南亚。1894 年后至 1899 年才续，取美国陆军部岛务局历年数 1899、1900 两年，未按交战方分摊。法方新喀里多尼亚和塔希提按总贸易，塔希提不凭表名扩至法属大洋洲全域，两地均不与本地航运表或分商品表累加。

### 亚洲九个贸易统计区

[亚洲分栏](../data/staging/historical_1900/economy/world_trade_asia.tsv)据同书[第 3778–3785 页](https://archive.org/download/statisticalabstr00unse_29/statisticalabstr00unse_29.pdf#page=64)取 1898–1900 年当时美元。专栏只报一个方向时另一方向留空。各栏按原报相互包含，特别是总贸易与贵金属不得重计。原印分项与合计有出入者均未调平。

- 日本商品出口含外国货。清朝表的净进口与本国货出口配对，外国货复出口另列。1900 年净进口中组三位磨损，书影暂读 155,980,000，文字层读 155,950,000。原表本国货出口 117,499,000、逆差 38,481,000。保留异读，待海关本报对读。暹罗仅曼谷，银、铜合列，原表贵金属合计也用该栏。
- 锡兰商品与金银各列。英属印度各年 3 月 31 日止，商品为一般进口和本外货出口，题注含政府进出口，页脚又排除政府物资，未另补数。海峡殖民地未计各埠之间的贸易，1899 年总进口 134,311,000、总出口 113,104,000，不能归作新加坡一港或分摊给马来各邦。
- 荷印列私营及政府账，商品含金银锭而不含硬币。硬币进口分账，出口只给总数，1899 年硬币政府进口空白。政府商品进口 1899 年原印 1,821,600，保留百位。原书列爪哇、马都拉、苏拉威西、部分婆罗洲等，未按当时行政归属拆给岛内政体。法属印度与印度支那各一统计区，印度支那仅用三键联合检索，不推地方份额或单列交趾支那。

### 爪哇勒多克油田和潘奥兰矿权区

正式 `data/world_map/historical/district_resources_1900.json` 的 4341 区 Ledok / Cepu oil 补商业开采年 1894 和出处。对象指勒多克及芝布一带的油田。没有给单井指定首产日。[沿革](../data/staging/historical_1900/resources/indies_panolan_history.tsv)保留原有 [Widarsono 第 217 页](https://journal.lemigas.esdm.go.id/index.php/LPMGB/article/download/165/371/1289#page=3)所记勒多克 1893 年初钻。荷印《殖民报告》[1894 年第 260 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1894/page/260/mode/1up)载斯托普取得布洛拉开厂许可，[1895 年第 279 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1895/page/279/mode/1up)记多德雷赫特石油公司在潘奥兰区 1894 年底已从数井经六帕尔以上铁管每日输油约合 400 箱至当年建成的梭罗河岸工厂，且已依法申报开始开采。按连续送厂定年。此页只称潘奥兰区，[1896 年第 253 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1896/page/n262/mode/1up)定位同公司同区勒多克村附近 1895 年底七口自流井、销地和输油线，[1899 年附表 EEE 第 5 项](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1899/page/n702/mode/1up)明确潘奥兰当期产品来自勒多克村十二口井。村民过去也有开采所得，未追定当地首次取油。矿权 1895 年 6 月申请，1896 年 9 月 30 日授予，12 月 23 日生效，计提矿税另以 1894 年为授予年。

- [实产和销售](../data/staging/historical_1900/industry/indies_panolan_output.tsv)分原油、灯油、汽油和石蜡。1897 年灯油按上年收率推算的 514,628 箱与后报修订的 463,553 箱并列。1900 年[附表 DDD 第 6 项](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n601/mode/1up)载潘奥兰 1899 年原油 28,494,958 升。Tinawoen 属另一矿权，同厂炼油，合报灯油与每厂产出不可叠加。Ngareng 石蜡 1898 年尚试制，1899 年已常制蜡烛，日 13,000 支。原油升数不改游戏产能、开局值或市场参数。
- [劳工](../data/staging/historical_1900/industry/indies_panolan_workers.tsv)列 [1897 年附表 LLL 第 13 项](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1897/page/n688/mode/1up)两个人员栏和副经理约数，列报欧洲人 10、当地人 327，与分项不尽合，扩建临工单列。[税费](../data/staging/historical_1900/economy/indies_panolan_fees.tsv)分固定年费、净收益矿税、村内权利人补偿。1898 年矿税 21,870.40 盾于次年 5 月 25 日缴清，1899 年 20,370.51 盾至 1900 年 6 月底尚未缴。
- [油运](../data/staging/historical_1900/transport/indies_panolan_flows.tsv)分梭罗河、铁管、车运和蒸汽轻便铁路。Bangle 至布洛拉站第三条管线只获许可。潘奥兰经图班的 Babat 向泗水送油，与苏门答腊巨港的 Babat 矿权无涉。

### 苏门答腊巨港三处石油矿权

正式 `data/world_map/historical/district_resources_1900.json` 的 4354 区 Muara Enim / South Sumatra oil 补商业开采年 1900，更新出处与原有简史。原文 “South Palembang basin. The Kampong Minyak discovery in 1896 led to production in the late 1890s.” 所引 [Van Gorsel 印页 441](https://vangorselslist.com/pdf/Pioneers_samples_vol_4_feb2022_van_gorsel.pdf#page=47)载 1896 年发现、1897 年设公司，并把炼厂建造及大量产油置于 1890 年代。同期荷印原报把钻获、管线完工和炼售分开。沿用 [穆阿拉埃尼姆石油公司与穆阿拉普拉朱炼油厂](../data/staging/historical_1900/organizations/java_archaeology.json)两键。矿点原有 250 bp 为既有游戏可用比例，与商业年独立。开局可用性仍待厘定，开局产量 0、日上限、行政区绑定均未更改。

- [井和矿权](../data/staging/historical_1900/resources/indies_palembang_wells.tsv)据 [1899 年附表 EEE 第 7 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1899/page/n706/mode/1up)、[1900 年附表 DDD 第 6–7 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n605/mode/1up)。Moeara Enim 在 1898 年底有七井，1899 年新钻获三井。Babat 另计，1900 年 6 月底十四井仍待泵站和管道。第三处 Palembang 属 Sumatra-Palembang 公司，未并入前两处。
- [产量](../data/staging/historical_1900/industry/indies_palembang_oil.tsv)照录附表第 22、23 项 1899 年产量 Nihil、Id.。[正文第 171 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n178/mode/1up)说明已有原油，尚未能精炼。年底管道竣工，1900 年 1 月起产灯油 6,970 单位。[1901 年卷第 129 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1901/page/n138/mode/1up)列 1900 年 Moeara Enim 单项原油 173,900,000 升，灯油 63,530,000 升，Babat 仍无交货。按首个有持续供厂和明确年产的年份入目。Palembang 在 1898 年 11 月试馏，12 月产油。其 1899 年灯油 694,000 单位经公司更正为 725,241，不重计。
- [工人和医务](../data/staging/historical_1900/industry/indies_palembang_workers.tsv)另对照[第 163 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n170/mode/1up)。Bajoeng Lentjir 用工约 700 名华人、500 余名爪哇人，与矿权表工种人数不合，观察期及统计对象待厘清。[合同和付费](../data/staging/historical_1900/economy/indies_palembang_contracts.tsv)中的四个 marga 两处油泉权利补偿 15,000 盾为一笔。壳牌七年代销约只说明销售安排。[管线与船运](../data/staging/historical_1900/transport/indies_palembang_oil_routes.tsv)分列 140 公里管线、Babat 经 Kajoe Aroe 转铁驳的计划和另一公司实用的油轮。

### 兰卡特、达米安和古泰的油煤业

正式 `data/world_map/historical/district_resources_1900.json` 的 4381 区 Pangkalan Brandan / Sumatra petroleum 只换出处。[荷印 1894 年报告第 257 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1894/page/257/mode/1up)明载 1892 年开始上市，全年炼油 144,703 箱，次年 401,370 箱。原条所引[壳牌公司史](https://www.shell.com/who-we-are/our-history.html)另存于此。未改正式年份、矿点位置或模型参数。

- [矿权](../data/staging/historical_1900/resources/indies_langkat_koetei_rights.tsv)据 1900 年报告附表 DDD [第 10–11 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n609/mode/1up)、[第 14–15 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n613/mode/1up)。矿权面积单位 bouw，不是开采面积。Telaga Said 名义 500、后估约 1,500，Mathilde 草图约 22,900，附注按地图另估 15,000 至 16,000。两组各指同一矿权。Boekit Tinggi 所列转让在 1900 年 5 月才获政府同意。
- [产量、日流量及产能](../data/staging/historical_1900/industry/indies_langkat_koetei_output.tsv)兼用[第 170 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n177/mode/1up)。1899 年荷兰皇家石油公司正文 1,806,368 单位，附表引用公司报告 1,820,658，另列 Telaga Said 灯油 1,798,053 与 Boekit Mas 8,800 单位，每单位 37.8 升。首数百万位靠书脊，左右页对读。三处统计不合，次年所列分矿升数独立保存，不反算修正。年内仅用 Pangkallan Brandan 炼厂，Besitang 河畔炼厂停用。另有 Darat 新井因炼厂待扩暂封。亚齐 Peureula 仅有 1900 年回顾，授予矿权在 1901 年，不据后年产量上推元旦状态。
- 古泰两矿权 1899 年合报原油 30,987 吨、炼油 265 吨，巴厘巴板炼厂日 4,000 桶为产能。当地油矿所采煤自用；东婆罗洲公司的煤产量、含上年库存的可供量、实交量另列。[人员](../data/staging/historical_1900/industry/indies_langkat_koetei_labor.tsv)照原表分欧洲人员与工人。[第 164 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n171/mode/1up)古泰六家年末工人 1,322 人已含分矿的 189 和 963 人，年内登记合同的 639 人为其中部分。
- [收支与合同](../data/staging/historical_1900/economy/indies_langkat_koetei_terms.tsv)分实销、应缴下限、向苏丹按需供应的限额和勘察费用分期偿还。[槟榔屿及新加坡](../data/staging/historical_1900/transport/indies_langkat_straits.tsv)取[1894 年第 258 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1894/page/n271/mode/1up)的航行时间和 1892、1893 年领事到港箱数。新加坡两罐散装较装箱低 15 至 20 分，原报仅称 dollarcents，不换为美元。

### 南美九地进出口

[南美表](../data/staging/historical_1900/economy/world_trade_south_america.tsv)依同书[第 3770–3776 页](https://archive.org/download/statisticalabstr00unse_29/statisticalabstr00unse_29.pdf#page=56)。1898–1900 年分年及分栏取值，商品、金、银及金银合计分别抄录。哥伦比亚保留比索，其他地区为当时美元，列名配合币种栏读取。

- 哥伦比亚止于 1898 年，进口 11,083,000、出口 19,158,000 比索，原编者称 1891 年后多以金计价，未换美元。不计巴拿马、科隆两自由港。委内瑞拉止于 1898 年 6 月底，原表按五玻利瓦尔折一美元。
- 阿根廷 1898 年白银进出口印 94,000 与 68,000，逆差栏为 22,000，保留原数。巴西 1898 年为英国估计，1899 年缺报，1900 年巴西官方只报商品。智利和乌拉圭取专门贸易，智利比索从 1897 年改按 36.5 美分折算。
- 英属圭亚那含转运，1899 栏截至 1900 年 3 月底，金银出口 2,348,000 与商品出口 7,035,000 分列。荷、法属圭亚那只列总贸易。荷属西印度群岛同页右侧另标库拉索进口及其余出口，不并入苏里南。贸易值不代产值、金矿实产或市场收入。

### 北美与加勒比海进出口

[北美分栏](../data/staging/historical_1900/economy/world_trade_north_america.tsv)取同书[第 3757–3768 页](https://archive.org/download/statisticalabstr00unse_29/statisticalabstr00unse_29.pdf#page=43)、[第 3776 页](https://archive.org/download/statisticalabstr00unse_29/statisticalabstr00unse_29.pdf#page=62)。1898–1900 年当时美元，方向未列处留空。总贸易、商品及本外货分栏、金银及合计互有包含。美、加、纽芬兰和墨西哥按当年 6 月底止，牙买加为次年 3 月底止。

- 美国一般商品进口对应商品出口总额，另分本国货和外国货。贵金属自 1894 年含矿石内金银。1899 年金银出口合计字面暂读 93,841,111，十位磨损，异读 93,841,141 与分项合，待美国本报对读。加拿大消费进口和本国货出口配对，外国货出口含少量金砂等，与金银合计的本外金银锭、硬币范围不同。纽芬兰含拉布拉多，1899 年进口书影 6,258,060，文字层 6,258,000。
- 墨西哥原报进口金比索，出口银比索，黄金出口另按每比索 0.984 美元。哥斯达黎加三年各据不同年鉴，不作本地实物量。英属洪都拉斯、百慕大均有商品及金银。英属西印度合表含岛间贸易，未直接挂给单一政体。巴巴多斯、牙买加、特立尼达另有分表，特立尼达自 1889 年含多巴哥。
- 瓜德罗普、马提尼克、圣皮埃尔和密克隆按各自总贸易。荷属西印度表标题左为库拉索进口，右为其余出口，后者保留原统计栏，不给库拉索配算逆差。各地海关值仅作经济候选。

### 库拉索本岛进货、过境与五岛出口

荷兰《殖民报告》1900 年第三部分附表 [N](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n970/mode/1up)、[O](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n972/mode/1up)、[P](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n973/mode/1up)，同取 1897–1899 年。表 P 首页脚注解释了美国汇编第 3776 页的两列。本岛除磷酸钙外免征出口税，无法报出本岛出口，磷酸钙自 1895 年以来也未出口。阿鲁巴另有磷酸钙出口。美国表右栏 All other 不代表本岛，不与本岛进口相减。

- [本岛进口](../data/staging/historical_1900/economy/curacao_imports.tsv)逐货种抄原单位、荷盾值及每年总计。1899 年总额 1,922,917 盾，其中煤 3,823 个千公斤，货值 26,344 盾，不能当作煤矿开采或港口库存。若干行将桶、箱、包等并记，未作重量换算。原印无数字的引号不录。
- [本岛过境](../data/staging/historical_1900/transport/curacao_transit.tsv)只给件量。1899 年咖啡 194,403 袋，与同期进口 2,159 袋分开。本地仓储周转、船舶吨位与运力均无从由此得出。
- [其余五岛出口](../data/staging/historical_1900/economy/curacao_exports.tsv)分别为博奈尔、阿鲁巴、荷属圣马丁、圣尤斯特歇斯、萨巴，含运往本岛的货。博奈尔半分用盾的小数第三位，荷属圣马丁仅为岛上荷治区。统计键为库拉索及属岛，不向本岛或法属部分转记各岛出口。

### 荷属加勒比五岛货种去向

[逐货种外运](../data/staging/historical_1900/transport/curacao_outward_goods.tsv)取上表 P 第 1–4 页 1899 年有数量或金额的各行，是上文五岛出口的明细。去向为原表三年共用的一栏，照原列地点或沿用上行的同上号。多地未分配份额，保留广域与列举地点，不按其中某一地编航线。萨巴牛只的 Barbados of Cayenne 保留原文选择关系。

- 阿鲁巴磷酸钙 20,620.88 立方米、123,725.28 盾，列欧洲。不折吨重或认作同期产出。该岛旧铜在单位列为公斤，1899 数量格另印 10 桶，按当年格记。博奈尔骨料只给价值，硬木按原表平方米。
- 荷属圣马丁只有盐给出去向，五项牲畜有数量而未标金额。圣尤斯特歇斯各项均未报目的地。萨巴按欧洲种马铃薯、洋葱、牲畜等逐项保留与附近岛屿和圭亚那等地的往来。

### 帕拉马里博殖民储蓄银行

荷兰《殖民报告》苏里南部分 [1900 年正文第 13 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n679/mode/1up)载，1899 年初查出前出纳兼账房舞弊，1896 年及以前储户合计较往来账少报 56,082.11 盾，故取 1897 年起的记录。1902 年附表 f 又提示前期册数不确，未列替代明细。殖民储蓄银行与保管其部分现金的苏里南银行分开，半分按盾的第三位。全殖民地统计不分给具体城区。

- [存取和存折](../data/staging/historical_1900/economy/suriname_savings.tsv)按[1900 年附表 L](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n759/mode/1up)的 1897–99 年订正数。1899 年末 7,043 册，账面 496,562.55 盾，正文同额。存折不等于人数，年度流量不能解释全部余额变化。1900 年末余额、平均额和三项费用及收益按 [1902 年续报](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1902/page/n746/mode/1up)补齐。
- [分档笔数](../data/staging/historical_1900/economy/suriname_savings_bands.tsv)保留每次存取的原文金额档，未报数字处不录。1901 年附表 a 末档印 Boven 25000，前版及[次版](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1902/page/n743/mode/1up)均为 Boven 2500，1900 年该档按次版 6 笔。取款原表亦用 2,500。
- [返乡分项](../data/staging/historical_1900/economy/suriname_savings_special.tsv)据[1901 年正文第 13 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1901/page/n582/mode/1up)。1900 年返英属印度者带走 40,287.54 盾未列入全年提款。其收回存折 117 册已含在附表的 1,013 册中，另 896 册为其余收回数。
- [费用、现金与投资](../data/staging/historical_1900/economy/suriname_savings_investments.tsv)按附表 g。投资费用为总开支内数。1897 年本地现金末位模糊，未据合计倒填。1900 年 5% 移民公债抽中 3,700 盾，次年才收款，3% 国债总账按面值列。开局期未据其换算全国信用参数。

### 苏里南银行与抵押登记

[资产负债及损益](../data/staging/historical_1900/economy/suriname_bank_accounts.tsv)据《苏里南年鉴》[1900 年版印页 105](https://www.dbnl.org/tekst/_sur001190001_01/_sur001190001_01.pdf#page=196)、[1901 年版印页 108–109](https://www.dbnl.org/tekst/_sur001190101_01/_sur001190101_01.pdf#page=204)。主体为 Surinaamsche Bank，单列帕拉马里博与阿姆斯特丹者保留原账所属，不能把整行资产转记给一城。借贷、分项及小计按同年、同表、同侧和上级科目读取。1899 年末两侧各 3,950,427.905 盾，流通纸币 1,365,015 盾。股息 70,000 盾、营业税 1,750 盾，资产负债表小计 71,750，年鉴电子版损益表小计 71,751，原值并存。

- [准备及硬币](../data/staging/historical_1900/economy/suriname_bank_reserve.tsv)据[1900 年殖民报告第 11 页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n677/mode/1up)。1899 年金属储备平均 832,641.62 盾，较规定担保多 227,946.62。硬币输入 244,500 盾按荷兰银币与外币拆分，另有售与私人及流通引起的库存变化，未推算年末额。
- [抵押登记](../data/staging/historical_1900/economy/suriname_bank_mortgages.tsv)据同卷第 12 页。1899 年登记共 251 笔，年息 3% 至 12%，另列免息等内项。该行房屋、种植园及信用抵押在总数内，除少数例外为 5.5%。注销和部分注销分别记。年末存续本金 2,863,653.59 盾为全登记处口径。年鉴列该行不动产抵押利率面议，与已办抵押利率可并存。
- [贴现、质押与保管](../data/staging/historical_1900/economy/suriname_bank_terms.tsv)、[汇票买卖](../data/staging/historical_1900/economy/suriname_bank_exchange.tsv)、[各地最低额及期限](../data/staging/historical_1900/economy/suriname_bank_drafts.tsv)取两版年鉴一致的牌价和条件。阿姆斯特丹票据以高于平价为正，低于平价为负，买卖以银行为准。殖民地即期票按原币称呼，当地元不一律视作美元。原金与货物交银行承销的预支免息，未推广到普通质押。年鉴未给报价生效日，不等同元旦市场均价，也未据此改全国信用系数。

### 苏里南七处糖业经营地

荷兰[《殖民报告》1900 年苏里南附表 Q](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n820/mode/1up)、[附表 T](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n862/mode/1up)与[《苏里南年鉴》1901 年版第 197–213 页](https://www.dbnl.org/arch/_sur001190101_01/_sur001190101_01.pdf#page=201)均列 1899 年。各处按实产记录，无逐厂设计产能。空栏不推定为零。

- [糖业实产](../data/staging/historical_1900/industry/suriname_sugar.tsv)分原糖种类、酒、糖蜜、间作物、用工、总面积、年末耕作及年内收获范围。印表总数为真空锅糖 9,316,752 公斤、Muscovado 糖 250,000 公斤。Zoelen 与 Mariënburg 合报一处，710 公顷收获地含甘蔗 661 公顷。Nursery 并入 Waterloo、Hazard，未将其拆作第八处。
- [所有与经营](../data/staging/historical_1900/industry/suriname_sugar_directory.tsv)所据名录限年末耕作至少十公顷且当年有出产者。按原注次序区分业主、本地及外地管理人、园长。Meerzorg 由 P.M.S. Ruijs 持有，荷兰商社租入一部分续种蔗，咖啡与香蕉归业主经营的另一部分。名录只计常住工人，排除通勤者，不能与附表 Q 合并。Waterloo 名录总地 625 公顷，附表 Q 为 829。对照原刊影印，Waterloo 第 213 页业主首词为 Erven，电子重排作 Eeven。名字第二字母上缘缺墨，依电子版暂读 Rubert，Hazard 第 202 页明印 Erven Robert Kirke。第 200 页 de Eendracht 业主兼外地管理人印 W.H. Blauw，园长据影印读 S. Madejewski，电子版作 Madejewshi。Rust en Werk 的本地管理人后有缺字，未据此补任园长。Alliance 朗姆酒名录印 131,594 升，附表 Q 为 181,594 升。保留异文及各自总计。
- [经营类型汇总](../data/staging/historical_1900/industry/suriname_crop_groups.tsv)糖业一行包含七处，不另加前两表。可可经营组也产咖啡等，13,522.4 公顷不能视作可可单作。分组另含部分已种未收的租地或自有地。合计逐栏抄录，不以工人数代全境人口。

### 烟台通商口岸

中国海关总税务司[《十年报告 1892–1901》卷一](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=36)，烟台税务司 James W. Carrall 1901 年 12 月 31 日署。下列均按烟台港、市面或该地工厂归 `gap:chefoo`。山东全省盐务、内地矿场、全省帆船不并入口岸。

- 印页 48、51、55 的[净贸易](../data/staging/historical_1900/economy/china_chefoo_net_trade.tsv)、[丝货出口](../data/staging/historical_1900/economy/china_chefoo_silk_exports.tsv)、[汇市](../data/staging/historical_1900/economy/china_chefoo_exchange.tsv)各十年。1899 年净值 28,153,956 海关两，英镑为同值折算，进口洋货与土货分列。丝货 1892–94 年柞丝合栏，1895 年起分手缫与汽缫。空格包括原报省略号和未拆项目，总计按刊值。汇价为年均制钱，海关两与文中另举的漕平两分开。1897、1898 年每元 860、817 文，厂史概言 800 文。
- 第 53 页[轮帆船进出](../data/staging/historical_1900/transport/china_chefoo_shipping.tsv)十年。1899 年两向共 3,291 艘次、2,726,208 吨，不能据此推定在册船数、载货重量或航线单向运力。
- 第 69–70、80–81 页[缫丝与葡萄酒](../data/staging/historical_1900/industry/china_chefoo_mills.tsv)十二条。首厂租给 Sing Tai & Co. 后全汽开机，日产从 150 斤到两年内 200 斤。250 斤为 1900 年另订规章后所报，第二家汽厂仅能确定成文时已建成。Pioneer Wine Company 的 1893 年按海关原叙，中文商号与注册日期待本地档案。两种葡萄来源的库存各计一次。出口、实产、库存均未换算成设计产能。

### 青岛港与胶海关

[海关《十年报告》卷一胶海关篇](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=66)，E. Ohlmer 署 1901 年末。第 87、92 页明载 1899 年 7 月 1 日在青岛开关，兼管民船与轮船，所报进出口限进出中国者，排除在德租地内消费的货品。

- `gap:jiaozhou` 收青岛当地第 90–92、100–101 页[土地与工价](../data/staging/historical_1900/economy/china_jiaozhou_land_wages.tsv)、[市政设施和工场](../data/staging/historical_1900/industry/china_jiaozhou_utilities.tsv)及[港口工程](../data/staging/historical_1900/transport/china_jiaozhou_harbour.tsv)。1898 年 9 月 2 日开自由港，10 月 3 日起拍卖五日共售 105,390 平方米，均价每平方米一元。德文 [Deimling 1900 年 3 月演讲第 50 页](https://archive.org/download/bub_gb_TyBBAQAAMAAJ/bub_gb_TyBBAQAAMAAJ.pdf#page=12)同载两日。工资是报告期末按来源及工种的日薪或月薪，币名沿用原书。大港防波堤 1898 年冬开工，疏浚深度属目标，两座石码头在建。
- [胶济铁路](../data/staging/historical_1900/transport/china_jiaozhou_railway.tsv)按青岛管理机关及起点收跨界线路，第 121 页的 5,400 万马克为公司资本。1899 年 9 月动工，青岛至胶州 83 公里及胶州至高密两段分别于 1901 年 4 月 1 日、9 月 1 日营业。约 450 公里含博山支线，为计划全长，未计入两地开局营业里程。
- `qing_empire` 单列第 92、96–97 页胶海关[税厘](../data/staging/historical_1900/economy/china_kiaochow_customs.tsv)和[贸易净值](../data/staging/historical_1900/economy/china_kiaochow_net_trade.tsv)，均以海关两计，钱分厘顺次为小数位。1899 年只计下半年，税表末行为两年半总计，1901 年洋货进口含铁路材料 2,050,890 两。第 115 页[民船进出](../data/staging/historical_1900/transport/china_kiaochow_junks.tsv)按十六处往来港区分向，含海行舢板，省略号留空。不能把海州或上海方向船次计成对应租界流量。

### 青岛工场及筑港运输

[Deimling，《Die Kolonie Kiautschou in den ersten beiden Jahren ihrer Entwickelung》](https://archive.org/download/bub_gb_TyBBAQAAMAAJ/bub_gb_TyBBAQAAMAAJ.pdf#page=6)，德文印页 44、47、56、58–61。1898 年被派去测量的报告人回德后于 1900 年 3 月 29 日演讲。按见闻发生月份及报告最迟界限分别记，三月底已见不推出元旦即有。

- [工场及水源](../data/staging/historical_1900/industry/china_tsingtau_workshops.tsv)十一条。两处机械修配工场，一处汽锯厂，两处印刷厂，一座小电站。大型砖厂包含在未详总数的砖厂群里。1899 年夏井水供应不足，海泊河水源勘察和引水工程与海关稍后所述通水分期。小电站与上节原有电站可能同一，不另加装机数。
- [路料与港工](../data/staging/historical_1900/transport/china_tsingtau_works.tsv)十四条。1899 年 12 月、1900 年 1、3 月先后装运 4,200、4,800、4,800 吨路料，缺卸港日期。青岛及大埠头两端累计填筑逾 20 公里路堤，距营业尚远。大港堤料由工地轨道和民船分运，约十万车石料是总需求估计。小港预期 1900 年秋启用，后报已有实际靠泊，首日待考。

### 重庆通商口岸市价与船次

[《十年报告》卷一重庆篇](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=110)，W. C. Haines Watson 署 1901 年 12 月 31 日。以下按当地市场和运输服务列 `gap:chongqing`。

- 第 173 页附录一[土货年均价](../data/staging/historical_1900/economy/china_chongqing_prices.tsv)，1892–1901 年十四种共 137 个报价。麝香每斤，其余每担，列头仅两，未指定关平。废茧末三年未列。1899 年牛皮、黄丝、红糖各担均价 16、181、3.90 两，麝香每斤 270.30 两。不能用市价代替当地生产成本或全省物价。
- 第 169 页[租用民船](../data/staging/historical_1900/transport/china_chongqing_chartered_junks.tsv)各年进口和出口分列，1899 年进 1,894 艘次、76,009 吨，出 1,014 艘次、24,878 吨。[其他航运](../data/staging/historical_1900/transport/china_chongqing_river_traffic.tsv)分唐家沱站另报纳厘船、两组航道估计和全口概数。全口约五十万吨不能再加各分项。
- 第 170 页[民信局包裹与保费](../data/staging/historical_1900/economy/china_chongqing_postal_terms.tsv)，包裹多议价，票汇费率分川内外，银锭按票汇加倍。按过失、遭劫和武装劫杀信差区分赔偿，未引作川江货运保险。

### 重庆民信局与各路信价

重庆海关[附录二第 174–175 页](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=113)为 1901 年 12 月 31 日营业名录。正文第 170 页另记大清邮政自 1897 年 7 月开重庆至宜昌陆递，每周从重庆发一次，1901 年末扩设叙府、嘉定、成都、保宁四地支局，不与民信局合并。

- [七家信局](../data/staging/historical_1900/industry/china_chongqing_postal_hongs.tsv)照中英文合刊列局名、开设年、总号、业主及籍贯和代理所在。头两家总号在汉口，其余在重庆。第 2、7 家商号与东主首字暂读會、留，第 6 家字号中间一字未辨，三家均用表内序号对应。开设年指商号本身，分号启用年未列。
- [各局分号及递信](../data/staging/historical_1900/transport/china_chongqing_postal_branches.tsv)按原表顺序列 38 项。两家汉口总号都列重庆本地一行无递价，其余 36 项为每封制钱、途中日数及每月发递次数。表中按同上号展开，水行与陆行分列。信件可到付，转他局者寄件人先付首程，余程到付。保费与包裹见上节。

### 重庆工场、油栈及宜渝航运

[重庆海关篇第 133–139 页](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=92)及第 170、172 页。原报提醒，大宗土货常经厘卡，海关出口不能代替四川出产。

- [厂栈](../data/staging/historical_1900/industry/china_chongqing_works.tsv)分重庆商埠及城外服务该口岸的生产仓储点。1896 年纱厂已有认股申请 500 股、每股百两，但方案中止，不能作实收资本或已开工纱厂。同年另有英商猪鬃清理分拣厂投办。1899 年在对岸建煤油栈者为纽约标准石油公司，1900 年改由当地商人代理。不同于既有 `standard_oil_nj` 键所指新泽西主体。
- 两火柴厂所报年销逾 25 万两含邻省市场，不能倒算产量。另收[行帮抽扣、盒工工价与市价](../data/staging/historical_1900/economy/china_chongqing_match_trade.tsv)，每百盒工钱 40 文，每盒零售四至五文，计酬对象不同。
- [轮船航次与搬运](../data/staging/historical_1900/transport/china_chongqing_steamer_passages.tsv)。1898 年 Leechuan 需纤夫协助，1899 年 6 月 20 日抵达的 Pioneer 为原报首艘到埠商轮。七日约程含滞滩，实际行机 73 小时。后转军舰。民船抵口约十分之一有湿损，与宜渝段估算事故损失占货价一成是不同指标。

### 荷属加勒比诸岛矿业和阿鲁巴外运

荷兰《殖民报告》库拉索章[1899](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1899/page/n798/mode/1up)、[1900](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n945/mode/1up)、[1901](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1901/page/n798/mode/1up)三卷。沿用 `gap:curacao`，各行另列岛名。

- [矿区](../data/staging/historical_1900/resources/dutch_antilles_minerals.tsv)将 Santa Barbara 连年无磷矿出口、阿鲁巴 Cerro Colorado 和 Cerro Culebra 两矿经营、圣马丁荷属部分锰矿试运及铁矿试样分列。铁含量 55% 属送美样品。阿鲁巴金银铜独占权限岛西北半部。
- [阿鲁巴金矿](../data/staging/historical_1900/industry/dutch_antilles_gold.tsv)区分旧公司 1898 年 5 月停工、1899 年 12 月 27 日批准推迟开工及限制资本、1900 年 5 月恢复作业、6 月 16 日全部让渡。新公司雇约二百人。[1901 卷附表第 37 页注一](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1901/page/n828/mode/1up)更正正文未决事项，新公司当年仅整矿，未产金亦未出口，27½ once 天然金由旧公司运出，开采年不明。
- [萨巴硫矿](../data/staging/historical_1900/industry/dutch_antilles_saba.tsv)据附录 L² 第 30 页，分开土地、租约及硫矿权。1876 年 6 月停工，1889 或 1890 年费城公司受让并另作调查，至报告时占四分之三，John Godden 占四分之一，仍未复工。
- [磷矿船次和税费](../data/staging/historical_1900/economy/dutch_antilles_phosphate.tsv)与[阿鲁巴外运](../data/staging/historical_1900/transport/dutch_antilles_aruba_trade.tsv)的 1898、1900 两年及前表 1899 年磷矿数量重合。1898 年矿业正文 20,050.66 立方米，1901 卷贸易表为 20,051.20，保留两报。1899 船费末位影印偏糊，暂读 3,153.89 盾。贸易表只将目的地附在最新年，空值不推零，合计照录，1898 年总值在旧表亦见。1900 年芦荟树脂 373,375 公斤，附注二载免税前 13,200 公斤已纳税，所印 792 盾不作全年成交额。

### 天津租界供水、开发、财政与码头

海关《十年报告》[卷二天津篇](https://archive.org/download/CustomsDecennialReports18921901Vol2/Customs%2C%20Decennial_Rept_1892-1901%20vol%202.pdf#page=316)印页509起叙至1905年7月，署1905年9月1日。表以卷内成文时间解释“现今”及“上年”。七表以 `china_tientsin_` 起名，分列津海关辖区内的市政范围。租界用 `gap:tientsin`，华城总厂取 `qing_empire`。

* 产业 `works` 19行、`city_water` 5行、`water_directory` 8行。印页552–553，576–578。英界自来水1897年获约，1899年元旦售水，厂址在后来扩界内。海河取水经过沉淀、过滤入塔。25年后英局有权收购，以到期五年前盈利及前景经12地户议价，扩界局次之。法界仅议水管所有权。成文时19.8万两已发资本、日泵48万加仑的设计能力各自只计一次。华城另厂1903年4月1日才对外售水。日界接用两处分别记1905年、1903年春，暂存异文。法界照明1902年初供电，468千瓦在两次扩机后。德华银行1897年承接地价并辟路筑岸，1899年移权予 Deutsche Niederlassungs-Gesellschaft。英界公司董事及雇员据[1900年名录印页135](https://archive.org/details/directorychina1900/page/n203/mode/1up)，保留职衔和缩名，J. Stewart 与 J. A. Stewart 分列。
* 经济 `contracts` 6行、`municipal` 6行、`british_shares` 3行。印页552、574、576、578。英界水价初订上限每千加仑一元，扩界另印最低一元二角五分，均与实收均价有别。对清每亩75两地价与德华银行垫付为同笔。英原界五项收入仅为约占比，扩界分账，1899年首收2656两支4721两，后以1904年十万两借款及英局六万两市场债G的一半弥补。日界1902年收支用日元。
* 交通 `wharves` 3行。印页551、578。英界所述期间新建长度不含旧有设施。日界300英尺泊位在1904年夏建设，按同一工程只列一次。各处美元符号沿录 dollars，未认作美元本位。

### 开平矿务局、天津办事处及华北铁路

六表以 `china_kaiping_` 起名。[1900年名录印页123](https://archive.org/details/directorychina1900/page/n191/mode/1up) 明列開平礦務局驻德界河坝，`industry` 下 `office` 1行归 `gap:tientsin`。`directory` 27行含该局9职、唐矿11职、林西2职及船运3职，另列招商局天津2职。名录只说明部分任地，统一归清朝，塘沽码头、唐山总厂和各矿均不计入租界。公司用 `organization:cn_kaiping_mining`，与官商关系群体分列，招商局沿用 `china_merchants`。

[海关卷二印页538–539](https://archive.org/download/CustomsDecennialReports18921901Vol2/Customs%2C%20Decennial_Rept_1892-1901%20vol%202.pdf#page=332) 给出 `output` 8行。正式矿点9715[原论文第2节](https://www.frontiersin.org/journals/earth-science/articles/10.3389/feart.2023.1199142/full) 明载唐山投产1881，与海关吻合。林西另于1889开矿，1897、1898年公司产煤538520、731792吨，1899仅知更多，原文 tons 未另定吨制。1900受损积水，后另有英国注册及1901年2月资本合并。无单矿可比口径，不作正式开局产量。

`comparators` 4行与经济 `wages` 3行据 *The Mineral Industry* [1902卷印页137](https://archive.org/details/gri_33125014727057/page/137/mode/1up)、[1903卷印页65](https://archive.org/details/gri_33125014727115/page/65/mode/1up)。1902卷矿域沿线23英里及分工日薪以年报时点和原印分币列，1903卷开平产销70万吨只计一笔。另列山西估产和德方胶州地区1903新开矿井报数，后者未见矿址，不据地名推定租界内开采。

交通 `rail` 20行。据 P. H. Kent, [Railway Enterprise in China](https://archive.org/details/railwayenterpri00kent/page/31/mode/1up) 印页31–32、103，海关卷二印页589–591及卷一印页306。津唐1888年8月修到，常运较迟，10月李鸿章巡察，11月每日两车，81英里；滦河桥通后1894年春已可通山海关。马家堡支线1897年9月30日典礼与津卢正线分开。卢保80英里中的30英里用英国钢轨，其余汉阳，海关述至1899年1月已抵保定，10月1日经营权交接。尚未辨明首次营业日，既有1898年末上界待考。成文时华北干线558英里和侧线110英里不回推元旦。均未改正式运行时长或线路。

### 贝拉旧轨与公司分账

[1904年里斯本公司及政府铁路往来公文首件](https://archive.org/details/documentosoffic00mogoog/page/n5/mode/1up) 载1899年9月7日贝拉总督署站表，10月14日转函。交通 `mozambique_beira_stations` 15站以原名、停否、两种累计里程并列，重复号按上行展开。末站 Menini 距贝拉210英里、339公里，未将此站等同边界。表内 Dondo、Siluvu Hills、Gondolo、Chimoio、Vanduzi 不停，首站横线未赋停靠状态。

交通 `mozambique_beira_sections` 10行保留站表、[前监察长1898年调查](https://archive.org/details/lacompagniedemoz00bonn/page/53/mode/1up)、[12月15日伦敦备忘](https://archive.org/details/documentosoffic00mogoog/page/n15/mode/1up)与[Don Strack 1984年研究](https://utahrails.net/articles/central-africa-railroads.php)的各自起讫。贝拉至 Fontesvilla 分别作36、37、42、35英里。后出研究的222英里止于 Umtali，律师函首两段以边界为界且后段约数。1898年2月16日定期货运、1899年5月 Umtali 接轨换装、1900年8月1日改轨首车各异。各段及1899年11月约40英里改轨进度不合算，不回填葡属全境营业里程。

经济 `mozambique_beira_capital` 7行及 `mozambique_beira_obligations` 9行分列12月15、28日备忘及信函，印页13–14、17。Junction 股本首位印作残缺的“02.000”，未录数值。Beira Railway 六十万股无面值。三公司债券授权额、已出部分及票息分栏。改轨优先年费42500镑只从净收益支付，42/222与约八千镑是同一分担额。必要净收益、元旦利息延期安排、换券提议和清盘时应付款均非实收，未预设三家合并。辖区用 `gap:mozambique_company`，边外索尔兹伯里段及 Mashonaland Railway 本体用 `cshapes_gw_552`。

### 贝拉港及马尼卡沿线市场

`mozambique_port_` 十表归 `gap:mozambique_company`，跨境服务以贝拉为线索整条收录。前监察长 P. de Bonnefont de Varinay [1899年出版调查](https://archive.org/details/lacompagniedemoz00bonn/page/137/mode/1up) 印页53、137–150。无明日者记1898年调查，须与1899年9月站表及后续改轨分开。

* 交通 `timetable` 20行，1898年3月1日列车表保留钟面时间及 H 记号，往返各在 Manangebas 分列到发。`mail` 8行含 Umtali 换马车至 Salisbury。周三贝拉发车列车表作12时30分，邮运说明作12时10分。`communications` 20行含书信、印件、保价、铁路电报与欧洲海缆，金额区间照印，端点归属未推断。`rail_rates` 12行，旅客类别沿刊名，一等60磅自负风险行李免运，货物按2000磅或体积，另有整车、超长及活畜条款。
* 经济 `market` 12行及 `money` 7行。海岸旅馆、雇工和食物保留原报价与作者另列的法郎折值，1898年1月内陆马尼卡按单枚鸡蛋、瓶酒、75公斤袋米等列。官定每英镑4500 réis、私人市场约6000。1897年公司在非洲收支差为著者估计，银行两家为贝拉分支。
* 交通 `shipping` 3行及 `handling` 13行。1897年船数237、载货68296吨、登记吨原印合计282640吨，与汽帆分数和相差1吨，均照录。渡驳费、海关卸货费、获准借铁路小木码头装卸的附加费各有条件。欧洲至贝拉英德各档报价未指明计费重量，不与每吨港费合算。
* 经济 `trade` 13行与 `goods` 25行。1897年港务总值21695308法郎含进出口、复出口、转船和过境，各存明细与小计。过境含罗得西亚货，书中另述当地对罗得西亚转运征值百抽三。金锭原排“60 » 404”按60公斤404克列，出口不作矿场实产。

### 洛伦索马贵斯、马托拉与卡兰加海岸

葡属莫桑比克 `cshapes_gw_541` 七表 `mozambique_lm_` 取 G. Ivens Ferraz, [Descripção da Costa de Moçambique](https://archive.org/details/descripodacosta00ferrgoog/page/n15/mode/1up)，1902年里斯本版，印页6–7、16–17、30–37。未逐项注明调查年的以刊年登记，不把1902年列名的班轮、设施和费率倒推到1900年元旦。

* 交通 `arrivals` 9年为军舰、商船合计入港次数。印页36原表1892年27与151，合计印228，1896年33与401，合计印439，均有异。经济 `cargo` 5行收正文海运、卸货与过境价值，1892年正文另记261艘，1900年商船313艘与表中军商371艘各按范围保留。1896、1897年消费及转运合值已含德兰士瓦过境额。
* 交通 `steamers` 11行系班轮来港所需天数，来路各港属同一行，不能按分段相加，Union、Castle 沿用书中分列。`works` 16行分出1888年11月部分铁路营业、1889年解约时尚余8至9公里及1895年7月两线联结典礼。Lingham 支线所接第10公里是干线位置。58艘带篷驳船合4390吨，供大船靠泊的码头尚在建。
* 产业 `facilities` 15行含1895年高区配水、1896年11月电灯启用、木材及蒸汽磨坊、修船滑道、冷藏仓库、鲜货市场与373艘渔船及其分组。经济 `rates` 20行分别存引水、驳运、煤水和压舱报价。1898、1899年的13658及12202吨为帆船所装砂，河口盐田仅有制盐替砂的提议和预估成本上限。
* 资源 `coast` 16行列水源、滩岸、季节风雨等。印页35原述9月至3月为雨季，又称其余六个月，1月阴处31.5摄氏度原作平均最低，均待另报核读，不据此写入温度或农牧产能。卡兰加海岸约170海里及林波波河口另按地名分列，港名用于本段索引。

### 汉口各租界与江汉关货价

海关[卷一汉口篇](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=179)印页293–295、297、303–304，1901年12月31日署。七表以 `china_hankow_` 起名。

* `gap:hankow` 经济 `land` 7行、`municipal` 6行、交通 `bunds` 9行。原英界与扩界分列，外人居地已布置和布置中总数按原印1428489平方码，分区有约数、下限，不强合。英俄法德四段连续江岸两英里，法堤1901年5月启用，俄堤成文时刚竣工，英界十万两债券同年发行，多认购四成。1901年的已成工程及举债均不直接作开局存量。
* 同范围产业 `concession_works` 19行、经济 `factory_prices` 2行。原报称日界尚未开发，又记所在已有上海华商1897年7月所开火柴厂，按报告时地名索引，不以厂期推租界生效或日资。日约43万盒、1200工为成文叙述。英俄各两茶厂，三座在报告期前、第四座1893年8月开工，不推开工时的租界归属。砖茶、片茶分记压机、篮数上限及装篮量，未把日产篮数乘机数。
* `qing_empire` 经济 `egg_trade` 4行及 `port_rates` 8行。全口蛋白与蛋黄出口按担和海关两分年列，曾有五厂，不能全归报告时仍营业的法界一家。鸭蛋批发价、十年砖片茶合值及沪伦两线运价也记全口。伦敦运价逐格按镑、先令、便士，不与上海航线银两报价换算。

### 汉阳铁厂、大冶矿务和萍乡焦炭

`qing_empire` 六表 `china_wuhan_`。企业 `hanyang_iron_works`、`daye_iron_mine` 保留[汉阳铁厂旧引](https://wlt.hubei.gov.cn/bmdt/mtjj/202208/t20220823_4276216.shtml)和[湖北地方史《汉冶萍公司与黄石早期工业化》](https://wlt.hubei.gov.cn/bmdt/ztzl/zshb/201912/t20191226_1799389.shtml)直接记载。正式企业未设投产年，开局库存及每日容量以生产配方为单位。

* 产业 `daye` 12行、资源 `daye_inputs` 8行、交通 `daye` 5行。1890年7月铁山铺设局和征地，1893年机器露采投产，同年31公里运矿铁路建成。1896年盛宣怀承办，1908年三家合组才有汉冶萍公司。湖北铁政局七艘拖轮、每轮带驳两只，平均载矿350吨，日开一班。旧矿点2463是石鼓山和牛铁山白石熔剂，未据铁矿投产年反填。道士煤矿原文中间有空格，地名未补字。
* 产业 `hanyang` 17行，据海关[卷一印页304](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=188)、306。厂方六年累计生铁26800吨、铁轨22100吨等不可相加为原生金属，日能力80吨、曾达104吨与出口另记。月均用黄石港矿4500吨、含铁最高64%，非大冶单矿产量。日本煤与萍乡焦炭仍分供，另记毗邻兵工厂两项日产。
* 产业 `pingxiang` 5行、交通 `pingxiang` 2行。[岳州篇印页272](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=169) 明言江西煤经湖南醴陵、湘潭、湘江外运，至报告时已向汉阳独供焦炭，煤矿可年出汽煤30万吨，30英里至醴陵铁路在建。以岳州过往船估算的湖南煤外运量不归江西矿。[安源煤矿既有来源](https://xxgk.zmdsjw.gov.cn/sitesources/zmdjw/page_pc/lzyw/xwtt/article63ec293e87ed4767885188f61aa04793.html)及[中文维基所引党史原文存档](https://web.archive.org/web/20190520051502/http://www.zgdsw.org.cn/n/2013/1210/c369865-23800004.html)确证1898年创办，未定首个商业产年。1901年同期报告已见煤焦供应，不能把后出条目所说1906年当作全矿区此前尚无出产的凭据。正式2481仍留待考。

### 武昌织造、铸币和选矿，汉口煤油

`qing_empire` 八表 `china_wuhan_east_`，据海关卷一[印页295、297–299](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=180)及[305–306](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=188)。

* 产业 `output` 10行、`mint` 7行及 `plants` 14行。武昌棉纺厂1893年1月建成，1899年灰布14886匹、棉纱41162担，原省略号留空。千台织机工作能力和日报360匹不外推全年。铸币表按原印 Dollars 与 Small Coins 两列和年合计，未注明表内是枚数还是折值，机器能力另以两计，不将1898年另设局与1895年厂强合。L. Vrard & Co. 在英租界对岸，水口山锌铅矿与衡州府锑矿的年破碎量按武昌厂计。资源 `export_samples` 3行是出口样分析，并非矿床品位。
* 产业 `oil` 3行及交通 `river` 7行。丹水池油罐在租界下游约五英里，1901年壳牌与荷兰皇家分别有两罐，单罐容量按印页298加仑数分列，保留两家公司旧键。印页298另有约一万吨的笼统说法，不换算叠加。苏门答腊与婆罗洲来船分见印页295和298，单船最大进油量与储罐容量口径不同。
* 经济 `kerosene_prices` 7行及 `kerosene_imports` 44行。汉口现价按每十加仑汉口两，净进口量和海关两分美、俄、苏门答腊及装箱与散装。逐年、分项与十年合计照刊，各列省略号不补零，未作本地消费或企业销售额。

### 上海两租界、公用事业与码头捐

[海关卷一印页492–494](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=296)及510–511，上海篇末列1901年12月31日、1902年12月15日。与[1900年名录印页166](https://archive.org/details/directorychina1900/page/n234/mode/1up)、174–215、220–221，Darwent [1904年指南印页66](https://archive.org/details/shanghaihandbook00darw/page/66/mode/1up)、96互参。六表以 `china_shanghai_` 起名。公共租界 `gap:shanghai_int` 和法租界 `gap:shanghai_fr` 按地点与市政分列，边界变动前的工厂或旧水厂沿报告时地点索引。跨界海关、华城和地点未明的码头列 `qing_empire`。

* 经济 `municipal` 19行与 `capital_works` 11行。1899年5月公共租界扩界谈判结束，扩后32110亩，扩区外房估值269050上海两，首半年收入30508两。法界从1023亩增至2135亩，新地至1900年3月1日接收。法界1900年支出369157两含警费58881两，按纸本读数。工程授权、建成支出与公众捐建分开，南京路市场及操场1896年准发债15万两，1899年春建成造价209000两。
* 经济 `wharfage` 12行。1899年3月20日三方订约，4月1日海关接收。除鸦片、丝、茶、金银等专率外，税货取税额2%，免税货取申价值0.1%。上海道取本地贸易的一半并负全办费半数，余款法局取四分之一、公共租界取余，两局平摊余下办费。工部局首九月分收、历年分收与海关第一年全额和费用在时间和币制上不同。
* 产业 `utilities` 15行、`french_bund` 10行。上海自来水公司1883年供水，华城水厂1899年9月建成，法界1898年开工，1902年2月才给水。公共电灯1893年收归市营，1899年征求出让投标。法外滩企业列名录地址，不因同名或同一商号在香港另有代理而合并当地职员。
* 交通 `wharves` 11行分招商局总局、仓栈、码头与两局电车招标。金利源码头据名录179、221及指南96。1898年电车招标终被否决，不生成营业线。

### 杨树浦与浦东棉纺

`industry/china_shanghai_textile_{mills,operations}.tsv` 分开商号沿革、厂址及管理者与设备、用工和月产。海关[上海十年报告印513–517页](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=306)对读1900年《Directory & Chronicle》印184、188、192、193、195、211、213、216页和 [Darwent 印65–67页](https://archive.org/details/shanghaihandbook00darw/page/65/mode/1up)。按印492页扩界后的厂址定位，早年事件不追改辖界。杨树浦路纸厂以东依次见 Soy Chee、老公茂、怡和等，怡和棉纺与废丝另厂，水厂以东还有协隆。国际公司的厂在浦东，1899年元旦经营移交股东选出的董事会。十年报列华盛1894年开机、750台织机与65,000枚纱锭，手册说原厂27,000锭毁于1893年，新厂1895年开，保留异文。手册概估各厂四至六万锭与协隆拍卖前20,300锭有年代与范围差异。老公茂白班月产约1,200包，怡和1,500与约900人系不同班季。期末追记均不填作元旦实数。

`economy/china_shanghai_textile_{capital,market}.tsv` 录资本及股息、原棉及工资。原厂十年专利未随资产移入华盛，每包一两征收在外厂开工、华厂停交后失效。协隆1897年接收Yue Ching 资产，额定75万两而认缴571,600两，1901年12月11日拍卖所得415,756两已含地产和设备38万，另列华俄道胜银行透支近38万。原报银两与日薪分币不另猜衡兑标准。十年末上海纱厂印度棉估占一半与1900年中国棉收略逾常年一半分属需求、供给两项。通州厂股息只归通州。

### 上海缫丝与船坞

[《Directory & Chronicle》1900年印168–169页](https://archive.org/details/directorychina1900/page/n237/mode/1up)既记华盛现有建筑1895年完工，又报上海丝厂25家、8,000盆，五家外商管理。1898年不少厂断续开工。对照海关[十年报印511–513页](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=305)，`industry/china_shanghai_silk_plants.tsv` 另列期末28厂、7,800至7,900盆、约9,000担年产及杭州、绍兴、镇江、苏州厂数。上海样厂483盆、常开约470盆、月产约75担，已含每月开工两个星期日。未给厂名，不对应怡和等具名厂。虹口、新闸、极司非尔路等地的合计不可单归公共租界。

`economy/china_shanghai_silk_{pay,trade}.tsv` 分出样厂八类合计1,105人，末行40人中只工程和木工有月薪，剥茧皮按合同，原报圆符号仅照录为 dollar。出口与本地产量分列，375两是改在无锡等地缫制的假设售价。另以名录印168、175、184、201页编 `transport/china_shanghai_dock_dimensions.tsv` 和 `industry/china_shanghai_dock_works.tsv`，五处船坞各录总长或墩上长度、大潮深及进坞口宽等原项，虹口老坞与浦东新坞分开。

### 厦门英租界、厦门港和闽南

海关[十年报卷二印121、123页](https://archive.org/download/CustomsDecennialReports18921901Vol2/Customs%2C%20Decennial_Rept_1892-1901%20vol%202.pdf#page=79)与[1900年名录印265–267页](https://archive.org/details/directorychina1900/page/n343/mode/1up)对读。按英租界明文仅挂太古装卸争议及栈房。1896年7月改雇帮外工，没有留下装卸单价。1900年8月30日借用其中一座货栈是后证。鼓浪屿已有道路，档案未报精确英里。全港三座花岗石船坞中最大者长310宽60英尺。1897年新厦门船坞公司扩坞加长50英尺、中部加宽10英尺，可进3,000吨船，不确定名录中的最大坞就是该坞。

`resources/china_amoy_products.tsv`、`industry/china_amoy_firms.tsv`、`economy/china_amoy_market.tsv` 和 `transport/china_amoy_{shipping,post}.tsv` 另据印132、139–145页分记闽南海盐、樟树产区、原料和市价、存息与日圆、民信局和邮务。闽南制盐估249,000担一年，未见井盐依据。樟脑经收权要求押银六千两，逐担另税五圆。银行存息月千分之六至八，1896年后改年领，北方汇票手续费下限分数不清。1900年7月月给十五圆另供膳为遭拒招工条件。海船和内河帆船列载力，内河小轮1898年规章实施到1901年底共载2,155,675人次，未运货。邮区华函、全局邮件与汇票分别列件和金额，不相加。

### 广州沙面商号与珠江航运

[1900年名录印276–283页](https://archive.org/details/directorychina1900/page/n354/mode/1up)对照[海关卷二印184–185页](https://archive.org/download/CustomsDecennialReports18921901Vol2/Customs%2C%20Decennial_Rept_1892-1901%20vol%202.pdf#page=116)、188及195–197页。`industry/china_canton_{shameen,machinery}.tsv` 分录沙面有地址的商号、代理、冰栈及用电，广州贸易公司办事处在法租界，货栈在南区。名称含沙面的乳业公司和旅馆缺确址。城内两家电灯公司1899年分别清算与失败，后者继由外商买入，旧机转锯木。供电范围延及沙面不证明厂在沙面。花地油库1900年，未见元旦已罐装。`economy/china_canton_business.tsv` 另录沙面填筑、英法分担、中日战争公债及外轮所运茶丝，不含帆船经香港转运部分。

`transport/china_canton_{harbour,passengers,launches}.tsv` 区分沙面岸墙外泊地、栈桥舢板限数、1900年6月后淤积与黄沙拟建岸仓。广州口岸1892–1901年蒸船往返香港、澳门、沿海与西江分原报两类旅客，省略号均留缺。1898年起内河小轮按旗别，首年只有五个月。另表所记丈量小轮十年原合计385艘，不能当在用或新增船数。

### 广州湾海口、赤坎与拱北航运

1900年法国[《Notices sur l’Indo-Chine》印243–246页](https://archive.org/details/noticessurlindoc00nico_0/page/243/mode/1up)与[海关卷二拱北附表五印253页](https://archive.org/download/CustomsDecennialReports18921901Vol2/Customs%2C%20Decennial_Rept_1892-1901%20vol%202.pdf#page=156)及广州171、拱北237–238、244、248、北海409、426页对读。`resources/china_kwangchowwan_bay.tsv` 区分主港、东口、进港浅点与次道，法文原单位 brasse 照录，无统一潮位。当地声称港外有煤，未见采矿位置或产量，不据此立矿。

`economy/china_kwangchowwan_trade.tsv` 录赤坎与澳门、江门联系，花生及席类为出口品，运盐入湾及挂法国旗帆船出盐至澳门不能证明本地生产。香港报运的1900下半年592担、1901年974担合计1,566担为去向统计。`transport/china_kwangchowwan_{routes,lappa}.tsv` 分列海防邮线招标和北海1900年6月7日初到记录，始发港至终点按原报列停靠次序，未把北海抵达日当广州湾靠港日。1901年拱北关表52航次含往返，tonnage 栏按空载、载货船分列，非货重。通西江和越南北部铁路均为提议。

### X1 瓦尔格拉 3018

`resources/algeria_ouargla_{locators,x1,palms,assessment}.tsv` 沿用 [GeoNames 阿尔及利亚](https://download.geonames.org/export/dump/DZ.zip) 五处地名坐标（CC BY 4.0），现轮廓命中3018及备用9433。V. Largeau [《Le pays de Rirha》1879年印102–111页](https://archive.org/download/lepaysderirhaou00larggoog/lepaysderirhaou00larggoog.pdf#page=117)分别记载1877年8月两次水温气温、自流井和浅井、低畦漫灌、苜蓿及瓜类、无需灌溉的成树和四群季节性牧业。约64平方公里是按绿洲纵横跨度估算，含鲁伊萨特园地，不与粗格耕地上界85.48平方公里取小。未得1900年独立区块实种净面积，亦不能按迁牧终点给本区分配牧场。WWOB v2 在同一 Batch X 基底内不能识别写档早晚，省略字段会继承改变后的值，故保持正式量及绑定。

原书印106、109页民间估计按地区合计350,878株，瓦尔格拉本地221,035株，下分三组，牧民所属82,657株已含在地区口径内。印110页另一张是计税依据，空记号照留空，末行字形不清，仅录十组明细，绝不按总差反填。印111页作者另记差额110,946株，其中约12,000株为清真寺产业。`industry/algeria_ouargla_well_workers.tsv` 列三处井匠21人，维护约140井。`economy/algeria_ouargla_{prices,tax}.tsv` 列季价、单次购价、含战后摊款的1878年税与 Bonzom [1900年印25页](https://archive.org/download/durgimefiscalen00bonzgoog/durgimefiscalen00bonzgoog.pdf#page=51)固定征额，不能以夏冬比价替换全年市场系数。`transport/algeria_ouargla_flows.tsv` 据 [Broussais 1893年印9、30页](https://archive.org/details/projetdecheminde00brou/page/30/mode/1up)，分开实际羊毛、粮食、椰枣往来与两段铁路拟线。

### X1 阿哈加尔 3007

`resources/sahara_ahaggar_{locators,x1,herds}.tsv` 以 `gap:ahaggar` 为地方索引，430是旧底图市场，既有轮廓9395为备用。八处 [GeoNames 阿尔及利亚](https://download.geonames.org/export/dump/DZ.zip) 坐标（CC BY 4.0）只定位聚落或地形。对读 [Duveyrier 1864年印143、146–147、195页](https://archive.org/details/lestouaregdunor00duvegoog/page/143/mode/1up)、[1881年1月18日 Amguid 实地记述，1896年刊印235–236页](https://archive.org/details/deuxmissionsfra00berngoog/page/235/mode/1up)与 Benhazera [1905年5月3日至10月29日调查，1908年刊](https://archive.org/download/sixmoischezlest00benhgoog/sixmoischezlest00benhgoog.pdf#page=105)第十二章、印139、145、147、149、154–155页。记分别用井、廊渠和泉水的园区，有采无护枣椰，季牧与拟开园分列。Amadghôr 盐场早报中断，后报有外运，不能倒定1900年开采。黑石传闻不足以确认为煤。旧粗格耕地相交1.71平方公里无法对应具体园区，畜群估计不换面积。

`economy/sahara_ahaggar_terms.tsv` 分开分成、渠内大麦、冬夏口粮、园租及实物贡。每园租一 mitkal 与2.50法郎是同一报价，未明租期。按口述一量盐在阿伊尔可换七量高粱，到达梅尔古换三十至四十量，缺当地量器对照。`transport/sahara_ahaggar_caravans.tsv` 记录往返货种，加特至阿伊尔每驼35 mitkals 与87.50法郎同价。1905年经营与租价仅作后证。

### X1 贾奈特与加特 3004、5310

`resources/sahara_ajjer_{locators,x1}.tsv`、`economy/sahara_ajjer_market.tsv`、`transport/sahara_ajjer_caravans.tsv` 采用 [GeoNames DZ](https://download.geonames.org/export/dump/DZ.zip) 及 [LY](https://download.geonames.org/export/dump/LY.zip) 地名坐标（CC BY 4.0）。贾奈特归 `gap:ajjer`，430仅旧底图索引。加特、巴拉卡特按 `ottoman_empire` 检索。跨区商队和历史管辖不可按今界截分。

Duveyrier [印146](https://archive.org/details/lestouaregdunor00duvegoog/page/146/mode/1up)及347页分别载贾奈特附近赭石采集、泉灌和枣园，Benhazera 印117页追述井权。 [Foureau 印67、119–120页](https://archive.org/details/missionsaharienn00four/page/119/mode/1up)记1898年12月两地为商队聚集点，翌年1月从贾奈特返回者有枣和葡萄干出售。不能据运输证明葡萄干自产。加特见 [Bary 旅记印18、24–25、34、76、94页](https://archive.org/download/ledernierrappor00barygoog/ledernierrappor00barygoog.pdf#page=44)，1876年秋至1877年1月分别记载通行费、饥馑中优待价、绿洲果园、泉水与羊群。7枚塔勒与11.5里亚尔系同笔。3004的粗格耕地未获 HYDE 同格支持，5310约2.59平方公里的相交量也无当年园界可核，两者都未修改基底。

### X1 廷杜夫 2993

`resources/sahara_tindouf_{locators,x1}.tsv` 3、7 行，`economy/sahara_tindouf_market.tsv` 10 行，`transport/sahara_tindouf_caravans.tsv` 16 行。GeoNames DZ 地名承前，仅作轮廓检索，旧市场 430 和 `gap:tindouf` 并列，不由近代图界追定当时管辖。

Oscar Lenz 1880 年 5 月实地记录对读 [1884 德本卷二印 35–47](https://archive.org/details/timbuktureisedur02lenz/page/35/mode/1up)、[1886 法译卷二印 36–49](https://archive.org/details/timbouctouvoyage02lenz/page/36/mode/1up)。城低处井旁有枣椰、菜园，谷物仰赖输入。城东季节水情、牧群和传闻盐池分列。LUH2 粗格 3.8544703 平方公里及 HYDE 相交量 0.43193913 不能证明当地历史播种面积或持续用地。

向导议价两版均为 47 金密斯卡勒。购驼和伤驼换布属单次交易。商队传闻货值已遭原作者质疑。调查队另行，5 月 10 日首日十一小时含停歇两小时，后来为夜行。十八水囊与两桶共二十器，估可供八至十天，蒸发按德本印 41 的 fünfzigprocentigen 为 50%，法本印 42 作 5%，仅列异文。由[法](https://fr.wikipedia.org/wiki/Tindouf)、[英](https://en.wikipedia.org/wiki/Tindouf)条追旧城劫毁年 1894、1895、1896 三说，待原报定年。缺恢复经营证据，旧商路不折开局流量，地名点不代替园界。维持原图、资源及市场参数。

### 《1900 年行名录》印页和扫描顺序

Internet Archive 的 [directorychina1900](https://archive.org/details/directorychina1900) 在上海段夹入多组整页广告。按印刷页数字跳转会错开。以下为上述四门类实际取用的 52 个印刷页与原扫描页眉逐页对读结果。链接改用原书影编号。此表只列引页，不能用相同差值推及未列页面。

| 印页 | 书影编号 |
| --- | --- |
| 123、135 | n191、n203 |
| 166、168、169、174 | n234、n236、n237、n242 |
| 175、176、178、179、184、188 | n245、n246、n248、n249、n254、n258 |
| 192、193、195、198、199、200、201、203 | n266、n269、n271、n274、n275、n276、n277、n279 |
| 211、213、215、216 | n289、n291、n293、n294 |
| 265、266、267 | n343、n344、n345 |
| 276、277、278、279、280、282、283 | n354、n355、n356、n357、n358、n360、n361 |
| 302、305、306、307、308、309 | n380、n383、n384、n385、n386、n387 |
| 314、316、320、323 | n392、n394、n398、n401 |
| 329、330、331、332、333、335、353、355 | n407、n408、n409、n410、n411、n413、n431、n433 |

仅改来源定位，资源 3 表 34 行、产业 13 表 147 行、经济 3 表 18 行、交通 7 表 58 行，合计 26 表 257 行。香港原表 10 张 112 行，其余 16 张 145 行属本轮天津、开平、上海、厦门、广州材料。无新增记录。

### 突尼斯国内线、公司分网与旅费

`named_rail.json` 的 `rail:tn:ghardimaou_tunis` 原 1884-12-31 改 1881-05-12，只改日期和出处。原引[研究论文](https://dspace.ummto.dz/server/api/core/bitstreams/2248d6b2-946e-413a-9800-f634c6872944/content#page=25)和[SNCFT](https://www.sncft.com.tn/en/the-sncft/history/)。法文维基[公司](https://fr.wikipedia.org/wiki/Compagnie_des_chemins_de_fer_B%C3%B4ne-Guelma)和[本线](https://fr.wikipedia.org/wiki/Ligne_de_Tunis_%C3%A0_Ghardimaou)对 Jendouba 末段的表述不同。1880-10-11 验收记突尼斯诸线，[Bonzom 印125](https://archive.org/details/durgimefiscalen00bonzgoog/page/n150/mode/1up)引驻突工程师 de Fages 明记[条约签字时](https://mjp.univ-perp.fr/constit/tn1881.htm)国内 193 公里线已由 Bône-Guelma 经营。取有直接记录的营业最晚界，确切首班日期仍待查。1884 年 9 月阿方接通日期保持。

六表共用前缀 `tunisia_rail_`。

- 交通 `chronology` 9 行。另据 [Broadley 1882 卷二印73](https://archive.org/details/lastpunicwartun00broagoog/page/n90/mode/1up)、[123–124](https://archive.org/details/lastpunicwartun00broagoog/page/n141/mode/1up)，1881 年 9 月遇袭停运，10 月 25 日信仅预告恢复。巴黎 [1883 年经纪人年鉴印656](https://dfih.fr/issuers/1604/yearbook-ocr?source=annuaire_cac_1883)也明确 1882 年底尚缺 Ghrardimaou 至边界。
- 交通 `stations` 14 个沿线地点、`timetable` 4 班，产业 `corridor` 4 行，经济 `travel` 11 行。[Léon de Bisson 1881 印68–71](https://archive.org/details/latripolitainee00bissgoog/page/n83/mode/1up)及[印132](https://archive.org/details/latripolitainee00bissgoog/page/n149/mode/1up)明记直通和两向各两班，一班在 Béja 由晚续晨。Ghrardimaou 距 Tunis 记 190 公里，保留与工程师口径差异。距 Bône 还含乘车骑马段。三等票价照印保留逗点，行李额每人 30 公斤。旅馆价格、沿线经营、班时均为该版资料。
- 交通 `receipts` 27 行。[法外交部 1901 年报告印73–75](https://archive.org/details/rapportauprside00trgoog/page/n93/mode/1up)分旧网、宽轨新线、窄轨、轻轨、滨海及矿区线。Djedeïda–Bizerte 收入 613,163 法郎，包干营业费 448,920、政府余款 194,243 的和高 30,000，照印不倒算。旧网 226 公里仅为一组，原开局交通 200 公里与经济 0 的修正见下文，未用年报收入回算里程。

### 斯法克斯至加夫萨、迈特拉维矿运

`tunisia_gafsa_` 五表共用 `organization:tn_phosphates_rail_gafsa`。对读 [1903 巴黎经纪人年鉴](https://dfih.fr/issuers/2872/yearbook-ocr?source=annuaire_cac_1903)、Pierre Bodereau《La Capsa ancienne, la Gafsa moderne》1907 年[印128–134](https://archive.org/details/lacapsaancienne00bodegoog/page/n158/mode/1up)、[印137–138](https://archive.org/details/lacapsaancienne00bodegoog/page/n167/mode/1up)引董事会年报及 [The Mineral Industry 1900 卷印512–513](https://archive.org/details/gri_33125014726935/page/n556/mode/1up)。

- 产业 `concession` 9 行、经济 `accounts` 13 行。1896 年授予 de Robert，1897 年 4 月 3 日公司成立，5 月 22 日承接。资本股与利润份额分立，铁路承包价未包车辆等。斯法克斯出口货值与全公司利润口径有别。
- 交通 `line` 22 行。1898 年 12 月 24 日铺轨至迈特拉维，次年 4 月上旬具备行车条件，4 月 19 日首运磷矿，11 月 20 日为典礼。[法文维基公司条](https://fr.wikipedia.org/wiki/Compagnie_des_phosphates_et_des_chemins_de_fer_de_Gafsa)以典礼日作开通日、正线 242.2 公里，另称 1899 年通 Zebbeus 支线，待原报。Bodereau 引公共工程署初卷印307，正线至终点 243.325 公里，车站至干燥厂 1.5、干燥厂至矿 3.5 公里专线另计。
- 产业 `phosphates` 4 行，交通 `traffic` 3 行。1899 年产量报 70,000 公吨、铁路磷矿运量 70,018 吨，1900 年上半年产量 83,000 公吨、全年销售 171,298 吨、全年铁路运量 178,159 吨。客车已有，1899 年载客数未列。营业收入含内部矿运记账。印134 的 1901 年总收入中间数字字模不清、尾数 333，法外交部印75 作 1,744,332，未以差额推定前一年收入。

本批不直接替换地质储量、生产能力和铁路全境里程。

### 突尼斯全国铁路、分网与运价

[《巴黎统计学会杂志》1902 年印409 表 III](https://www.numdam.org/item/JSFS_1902__43__407_0.pdf#page=4) 明列突尼斯 1900 年度末营业 925 公里。采用这项同地独立合计作 1900 年 1 月 1 日近似，时间差一个年度。`beylicate_of_tunis` 两张紧凑表的三列里程，经济原 0、0、0，交通原 200、140、260，改 925、786、1,064。区间沿用 85% 和 115% 取整，非统计上下限。运输等级、港口、线路时间、成本、运力和风险均未改。

- `transport/tunisia_network_periods.tsv` 10 行。Hertel [1902 年印146](https://www.numdam.org/item/JSFS_1902__43__145_0.pdf#page=3) 的阿方一般利益铁路 1899 和 1900 年均长各 2,905 公里，佐证旧六网范围。同时见 [1900 年印354](https://www.numdam.org/item/JSFS_1900__41__353_0.pdf#page=3) 及 [1902 年印354](https://www.numdam.org/item/JSFS_1902__43__354_0.pdf#page=2) 两地合报。法国统计年鉴两地年末合计 3,590 与阿方 2,905 相差 685，未证实是否含当年新办的加夫萨等网，不能用差额作全境值。
- `transport/tunisia_network_sections.tsv` 22 行。[《La Tunisie, agriculture, industrie, commerce》1900 年第二版卷二印9–11](https://archive.org/download/latunisieagricul02assouoft/latunisieagricul02assouoft.pdf#page=19) 称当前营业标轨 339 公里、米轨 387 公里，合计 726，另有加夫萨 244。正文另述 33 公里近郊铁路、13 公里 Mornag 轻轨。合计未明列二者的归属，5 公里工矿线有专用支线依据。营业、已铺、计划和合计分列。年度末 925 未按上述数字拼算。
- 加夫萨干线 1899 年已经运货。[法外交部 1901 年报印73–77](https://archive.org/details/rapportauprside00trgoog/page/n93/mode/1up) 分网对比上年，第二网增建仍在筹资和规划。[Bône-Guelma 年表](https://fr.wikipedia.org/wiki/Compagnie_des_chemins_de_fer_B%C3%B4ne-Guelma) 所列 1899 年 Mokenine 等线之后至 1902 年才见 Pont-du-Fahs 至 Bou Arada 段。[加夫萨公司](https://fr.wikipedia.org/wiki/Compagnie_des_phosphates_et_des_chemins_de_fer_de_Gafsa)亦未列 1900 年新增干线。未排除小段及统计范围变化。另[铁路综述](https://fr.wikipedia.org/wiki/Transport_ferroviaire_en_Tunisie)记 1880 年 3 月 30 日到 Ghardimaou，无该日客货营业原证，仍留候选。
- `transport/tunisia_network_operation.tsv` 8 行、`economy/tunisia_network_tariff.tsv` 12 行。卷二印11–15 将行车最高速度与商业速度分列，新订机车不列在役。客运实际价、特许最高价、往返折扣及货运约定单价分开，大宗货另有特价。米轨新网拟沿用 Medjerda 费率。

### 五洲公共铁路营业长度

法国公共工程部《Chemins de fer du monde》，[《巴黎统计学会杂志》1902 年卷，印 407–410](https://www.numdam.org/item/JSFS_1902__43__407_0.pdf#page=2)。`transport/jsfs_rail_{europe,america,africa,asia,oceania}.tsv` 分别收 19、26、18、14、8 项，附各洲原报合计五行，共 90 行。逐项保留序号、原报首段开放年、1880、1890、1900 三期营业公里与日期。总则以 12 月 31 日为准，依可用统计尽量排除产业及矿山专线、纯军用线和电车等。双角号留空。塞尔维亚末期末位残损，未由大洲合计倒推。原报首段年与当地轨道铺筑、典礼或正式客货营业日期可能不同，不能直接用于具名线路。

印 408 注①加拿大三期及美国后两期截至 6 月 30 日，注②危地马拉及萨尔瓦多后两期、巴西、厄瓜多尔及秘鲁末期截至当年 1 月 1 日。印 410 日本含台湾，末期 4 月 1 日；大洋洲前五行后两期 7 月 1 日，新西兰后两期跨至次年 4 月 1 日。英国合并若干岛屿，欧洲与亚洲俄、土分列，德属、葡属等多处仅有合数。任务键用竖线并列只作定位，不分摊。突尼斯末期与上节同值同源。各洲合计涵盖本表分地行，不作新增运力。本次仅转录，各地仍按实地通车情况、既有本地统计和同域资料判断。

### 危地马拉、萨尔瓦多和厄瓜多尔的营业线路

[沿岸各国的营业和施工记录](../data/staging/historical_1900/transport/america_rail_pacific.tsv) 17 行，与 [JSFS 美洲表](../data/staging/historical_1900/transport/jsfs_rail_america.tsv) 第 6、9、20 项对读。三地两张紧凑表原里程及区间均为 0。以下沿用 85%–115% 设定范围取整，半数取偶。未改其他交通及经济参数。

- `guatemala_1900` 取 610 公里，范围 518–702。JSFS 印 408 注②截至 1900 年元旦。[《哥达年鉴》1900 印 917](https://archive.org/details/almanachdegotha00unse_81/page/n954/mode/1up) 载 1897 年 542 公里营业，另列在建量。[1903 年《政治家年鉴》印 782](https://archive.org/details/statesmansyearb01paxtgoog/page/782/mode/1up) 概称营业约 400 英里，首都至巴里奥斯港尚未全通。采用元旦全国数，不把东西岸间线路视为贯通。
- `el_salvador_1900` 取同注元旦 117 公里，范围 99–135。[《哥达年鉴》印 1076](https://archive.org/details/almanachdegotha00unse_81/page/n1113/mode/1up) 载 1897 年亦为 117。美国《商务关系》1900 卷一印 153–154 记旧程铁路中断，圣特克拉至拉塞瓦乘骡或马车。[《政治家年鉴》1903 印 1063](https://archive.org/details/statesmansyearb01paxtgoog/page/1063/mode/1up) 载 1900 年 4 月首都才接通港口路网。
- `ecuador_1900` 取[《哥达年鉴》印 757](https://archive.org/details/almanachdegotha00unse_81/page/n794/mode/1up) 营业 96 公里，范围 82–110。美国瓜亚基尔领事[1899 年卷一印 660](https://archive.org/details/commercialrelat05unkngoog/page/n666/mode/1up) 及[1900 年卷一印 832](https://archive.org/details/commercialrelat14unkngoog/page/n842/mode/1up) 均称全国只有杜兰至钦博旧窄轨营业，约 60 英里，折约 96.56 公里。后报明确新线遭滑坡后改道，铺轨工程及新特许均不等于新增营业长度。JSFS 的 1890 年和 1900 年均列 300 公里，与两份实地报告不合，保留异数。

### 波多黎各的铁路、接驳与灾后营业

H. K. Carroll 于 1899 年 10 月 6 日呈交的 [Report on the Island of Porto Rico](https://archive.org/details/reportonislandof00unit/page/n8/mode/1up)，印 38–39、156–159。四套记录分别为 S 圣胡安、W 西部、F 法资波多黎各铁路、N 阿尼亚斯科至阿尔托萨诺线。N 仅作线路，不杜撰法人。`transport/puerto_rico_rail_{segments,traffic,stock,fares,freight,speeds}.tsv` 依次 35、3、19、7、12、2 行；`economy/puerto_rico_rail_{accounts,finance}.tsv` 3、7 行。客货量、营收是 1897 年实绩，机车车辆按各自报表日期，未与运力指标等同。印 38 圣胡安至卡穆伊三等票 $4.95、$3.85、$2.75 在印 157 同数明列比索，另录每英里约 8、6、4½ 分和时速。印 5–6 定义每比索 100 分，约合美金六角。无明确币名的其他 $ 原样保留。印 158 普通货物每吨全程与所列每英里分价存在口径差，取圣胡安至卡穆伊全程报价，不反算。

[公司 1898 年 11 月 21 日六段申报](https://archive.org/details/reportonislandof00unit/page/n166/mode/1up) 的永久营业 165、临时营业 39，共 204 公里。Carroll 印 38 将北岸西岸等已通段合计 118 英里，另记圣胡安至卡罗利纳约 14 英里；公司 B1 从 Martín Peña 起计 14 公里，两项起点、单位不同。[Davis 1899 年 9 月 30 日报告印 43](https://archive.org/details/reportofbriggeng00puer/page/n50/mode/1up) 及[军政府截至 1900 年 4 月 30 日总结印 209](https://archive.org/details/reportofmilitary00puer/page/n328/mode/1up) 称环岛计划约 338 英里，已建 132 英里。前报确认八月飓风后损毁大部修复，已成部分在营。后报又载继续申领补贴遭拒。官方两份报告同一报告人，不重复作为独立旁证。

两条市郊蒸汽路原称 tramway，亦见 [Allen Morrison 地方交通史](https://www.tramz.com/pr/sj.html)。S 含侧线 7½ 英里，W 水陆接驳 10 公里中 3 公里走水路。另一路约 17 公里风灾后未复运，据印 159 工程师 Larrinaga 的首段里程对应 N。该工程师 1899 年 1 月称自 1897 年 12 月营业，印 157 又称 1898 年建，保留两说。Carroll 印 38 含市郊等全岛共 154 英里，[1899 年普查印 12](https://archive.org/details/reportoncensusof00unitiala/page/n17/mode/1up) 概称 159 英里，JSFS 1900 年末录 220 公里未列分段。两张正式表 `cshapes_gw_6` 原 0、0、0，采用有营业明细的 F 合计为开局近似，改 204、173、235；区间取沿用比例。全岛原报合计、分段和水陆接驳不相加。

### X1 卡拉哈里西界的泉谷和水路 2227、2226、6349

[帕萨格《Die Kalahari》](https://archive.org/details/diekalahariversu00pass/page/357/mode/1up) 印 20、317、353–358、365，观察期 1897 年 11 月。`resources/kalahari_sandfontein_{locators,x1}.tsv` 12、26 行，`transport/kalahari_sandfontein_journey.tsv` 8 行。按考察行程区分实地点、相邻地点和途中观察。地名取 [GeoNames NA](https://download.geonames.org/export/dump/NA.zip)、[BW](https://download.geonames.org/export/dump/BW.zip)（CC BY 4.0），沿用本库轮廓。study_admin_id 指要研究的地区，具体地名所在轮廓另列。邻区数值不分摊。

- [1890 年英德协定第三条第二项](https://archive.org/details/mapofafricabytre03hert/page/902/mode/1up) 的界线沿东经 20 度北上，至南纬 22 度折东，再沿东经 21 度北上。2227 的旧来源点 20.485°E、22.154°S 落在 2228。按 Olifantskloof、Sandfontein、Dabis、Stampriet 的顺序，2227 西段内同名农场与间歇水道对应谷地，排除沃尔维斯湾附近和奥兰治河畔的同名地。原记有泉坑、上游另一水源、砾层和灰华；原地没有可核的耕地面积。独立陆地约 330.53 平方公里，LUH2 候选耕地 0.038 平方公里无同格 HYDE 支持。途中褐铁质砂岩和邻地含镜铁矿片石英脉均无商业开采证明。
- 2226 和 6349 是经纬界线附近的细条，旧点及现有干地参照均为 2228，缺各自独立陆地格。邻近奥利凡茨峡谷有两池，里特方丹 1897 年 11 月两个水池合计约 2,500 平方米、水量至少 250 立方米，当地此前有牲畜饮水。两处分别在 2228、6348 一侧，未把泉池计作灌溉或牧地。三处均只补证，正式四类面积不变。

### X1 诺索布河谷 2229 与 2230

[赫茨莱特卷一印 179](https://archive.org/details/mapofafricabytr01hert/page/179/mode/1up) 引 1895 年 10 月 3 日枢密令及 11 月 16 日并入开普的公告，旧 Nosop 或 Oup 和 Molopo 河道界两侧分属贝专纳兰保护地、开普。布赖登 [1893 年印 141](https://archive.org/details/guncamerainsouth00bryd/page/141/mode/1up) 称多为干沟。帕萨格 [1904 年印 554、559](https://archive.org/details/diekalahariversu00pass/page/554/mode/1up) 提及 1894 年 Molopo 来水数周，且汇流区当时测绘不足。实地有季节性水源，不能认作常流灌溉。另对读南非国家公园的[河槽、军井和战后农地测划](https://www.sanparks.org/parks/kgalagadi/explore/natural-cultural-history)及[地名记录](https://www.sanparks.org/parks/kgalagadi/explore/natural-cultural-history/names-tell-a-story-2)。军井年代说法有别，均晚于开局。

- `resources/kalahari_nossob_{locators,x1}.tsv` 15、18 行。GeoNames BW 和 [ZA](https://download.geonames.org/export/dump/ZA.zip)（CC BY 4.0）仅作今地检索。2229 旧点在 2232，独立陆地四格约 21.36 平方公里；2230 旧点网格属本区，轮廓却在 9273。Unions End、Dikbaardskolk、Steenbokkop 三个水点在 2230 轮廓内，未确证 1900 年出水或种地。2230 两模型相交支持约 0.03 平方公里潜在耕地，缺实地对应，未写入正式面积。
- [霍德森 1912 年书印 22–23、32–34、45–46、53–54、58–59](https://archive.org/details/trekkinggreatth00nellgoog/page/n28/mode/1up) 记 1904 年出发的征税行程。`industry/kalahari_nossob_subsistence.tsv` 分瓜类栽培、采食与牲畜饮水 7 行，`economy/kalahari_nossob_hut_tax.tsv` 分欠缴、实物税、罚金和易物意向 7 行，`transport/kalahari_nossob_supply.tsv` 分牛车、途中供水、口粮 8 行。study_admin_ids 为路段相关研究区，竖线并列不重计。Kanye 等为远途起点，西行的 Kilemun、Setachwe 及河畔村庄没有精确对应到 2229；Lehututu 在 2232，不能把西行所见瓜地赋给诺索布河两岸全部地块。

### 德属西南非洲的预算、进口与农牧业

[鲁道夫·菲茨纳《Deutsches Kolonial-Handbuch》第一卷第二版](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n7/mode/1up)，柏林，1901 年。涉及 `cshapes_gw_565`。该市场目前人均 600 为 2011 年国际元，农业容量 10、工业 1，住户预算模板为 `rural_subsistence`。下表列同期可见的交易、生产和公共财政，原币总额、牧群头数不具备换算成这些参数的单位依据。

- `economy/southwest_africa_{budget,imports,exchange}.tsv` 分别 49、5、5 行。[印 166](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n179/mode/1up) 为 1895/96 至 1900/01 六年核定预算，单位千马克，原表横杠不作实收零值。前三年关税、行政等合报，后分列。1899/1900 收支各 7,479，收入中帝国拨款 6,909；次年度铁路经营预算收入 180，不计入上年。预算拨款不作货币存量。[印 148](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n161/mode/1up) 载 1899 年进口总额 8,941,154 马克，含四个来源分项，另列城镇赊销与内陆易货。
- `industry/southwest_africa_{crops,livestock}.tsv` 18、14 行。[印 142–145](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n155/mode/1up) 分采集、种植、加工、送样、牲畜饲养和季节。赫雷罗 1897 年春牛瘟前估有 30 万至 40 万头牛，另载保护地约保全 6 万至 8 万头，范围不一，不能差算死亡数或认作元旦存栏。

### 德西南工资与市价

[Fitzner 第一卷第二版](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n186/mode/1up) 印173–204页各地条目由书影录入 `economy/southwest_africa_{wages,prices,ration}.tsv`。沿用手册所记时段，逐地未列调查日，不能指定为1899年平均。德属地12处与英属沃尔维斯湾1处分账。27项工资及64项报价统一为芬尼，1 M. = 100 Pf.，书中英属地的折列价格也保留该币制。工资的 E、F、W 分别回指原文分类 Eingeborene、farbige、weiße，未分类不补。工种可兼数职，计件工列实际日挣区间，另供食物记 yes，未交代记 ?。弗兰茨丰泰因同地包食另付100芬尼、不包食付200芬尼、随行包食100–150芬尼，沃尔维斯湾女佣只记月薪上限。物价保留磅、英磅、公担、杯、瓶、码、肘尺等区别，implied 表示承前单位。戈克哈斯商户易货索价约为进价三倍，不作现金零售统一倍率。

另14项配给分坝工、农工及农场人均。斯皮茨科普耶斯农场仅说每人数量，不补周期。马林塔尔坝工日给咖啡80克，农工则按周发1磅，盐、火柴只证供应。长约月薪、短期日薪、另给膳食价值、实物配给各自存录，不按统一日数折年或替换区域总量与通用消费权重。印190页工资、米面咖啡公担价在 Kap Cross 条内，同页首段才属 Swakopmund。

### 德西南矿产与农场

[Fitzner 印145–147页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n159/mode/1up)及印176–177、190、192页，`resources/southwest_africa_{ore,farm_land}.tsv` 录12条矿产与16条土地水文，`industry/southwest_africa_{farm_works,crafts}.tsv` 录21条经营工程与4项手工业。另给前批工资、价格和配给表105条加 `subregion_id`，按同书同地名连至 `geography/southwest_africa_places.tsv`。沃尔维斯湾仍用自身任务，奥塔维矿区未并入 Otavifontein，印146页 Bersaba 与印186页 Berseba 暂存两种写法，农场在两站之间者不指派单站。

奥塔维铜有勘探与交通限制，不能把全市场铜参数零解释为无矿，也没有吨数可据以改写。钻石只到找矿，含银铅矿止于化验，奥万博铜加工不反推具体矿场。十字角的两条鸟粪记录和经营表同指一处，1895年起采，10万吨为估计矿藏，年租一万马克。1901年版所列马林塔尔农场约两万公顷包括灌区，拟先办两千公顷，周围六万公顷公共牧地为预留用途。蓄水能力、施工投入、拟于1902年4月1日竣工及后续鱼业磨坊分列。五年免息支持单列，未当作开局可用资金。斯皮茨科普耶斯十二万公顷为农场牧地面积，不等于实际载畜量。

### 德西南沿海与道路

[Fitzner 印158–160页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n171/mode/1up)、印190页。`transport/southwest_africa_maritime_{calls,distances,rates}.tsv` 分列7项挂港、5项航距和23项报价，`southwest_africa_roads.tsv` 另8项道路、水站。Woermann 每月25日离汉堡，一年12航次，约30天为赴当地用时；票含膳食，饮品仅含茶和咖啡，未满12岁半价，登岸另收。第6档货按量尺或重量二择，贵重物按值，另列三港卸货费。开普敦 Leutwein 每四周一班，十字角有需才停，货价保留先令便士斜线式及原计费单位。两表列沃尔维斯湾均归自身任务，区域票价不复制给各港。斯瓦科普蒙德往汉堡为经拉斯帕尔马斯全程，不能再加同页的分段距离。

道路区分改良、清石、供水和在建。奥阿斯山口长度以德国里记，未按英里换算。Quaipüts 与地方表 Kweipütz 音近，留原名。正式海路 `sea:096` 为斯瓦科普蒙德向开普敦，原报反向班船与费率不重写其行期与运力。

### 刚果自由邦与利比里亚

美国国务院外贸局 [Commercial Relations of the United States with Foreign Countries, 1900 I, 印130–132](https://archive.org/details/commercialrelat14unkngoog/page/n140/mode/1up) 转伦敦商报及驻外代表材料。刚果自由邦 `economy/kongo_commercial_trade.tsv` 34项原报美元。年度表从1896年起，1899出口总额7,022,360，去向表合计7,022,660，相差300；进口年度额和分国表总计均4,345,785，也不据分国行回填。1899橡胶5,469,946在大宗品表和印131页跨年表各列一次，同一出口额不叠加。不得据此计算生产量；同期报告称采集者被要求按采收量补种。

`transport/kongo_commercial_network.tsv` 12项区别运输能力与实际运输、在营与规划。1890年上游7艘约年运力1,200吨，报告期26艘17,000吨，资料未定第二组观察日。马塔迪到斯坦利潭承运船件，马尤姆贝轻铁路20英里仅为报道时已通段。利比里亚 `economy/liberia_commercial_trade.tsv` 7项贸易，1899年全国进口与蒙罗维亚应税进口、罗伯茨港半年数及美国财政部对向记录分列，全国出口未给，另列1896–97年。`industry/liberia_commercial_mining.tsv` 1家矿业协会股本，不作实缴或矿山生产。

### 德西南国铁分段营业

`transport/southwest_africa_rail_{schedule,opening,operations}.tsv` 15项早期线路与收费、31项分段记载、14项施工与运营资料。正式经济、交通两张紧凑表 `cshapes_gw_565` 铁路里程各由 0/0/0 改为 99/84/114 公里。中值只计有据通车的斯瓦科普蒙德至 Jakalswater，作为开局时已通线的保守估计。上下值沿用游戏比例。无其余字段、具名线或节点变动。

- 由[德文 Nonidas](https://de.wikipedia.org/wiki/Nonidas)与[英文 Karibib](https://en.wikipedia.org/wiki/Karibib)追查。[Dierks 编年史](https://www.klausdierks.com/Chronology/53.htm)记1897年9月开工、11月20日首10公里完工，次年[4月1日已开至 Jakkalswater](https://www.klausdierks.com/Chronology/54.htm)。[Fitzner 印190](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n203/mode/1up)作1898年开建、该年11月20日首段通车，月份日期重合、年份不同。Leutwein 印133与 Baltzer 印80同列1897年9月开工，不取 Fitzner 为单独定日依据。
- [Leutwein](https://archive.org/details/elfjahregouvern00leutgoog/page/133/mode/1up)记原目标即越过纳米布至 Jakalswater 牧地。[供水支线](https://www.stillgelegt.de/staatsbahn/099_wasserbahn1.htm)于1899年4月通至 Modderfontein，水车在站内交给国铁列车，5月1日该站开邮局。供水专线不加里程，邮局只旁证站务。Fitzner 印161作98.5公里，印192地名条取整百，[Wollmann 旧线](https://www.stillgelegt.de/staatsbahn/098_jakalswater.htm)作98.63，[工程军官 Gerding 印384](https://archive.org/details/bub_gb__MABAAAAYAAJ/page/n405/mode/1up)作99，线路均在本站转向卡里比布。取 Gerding 整公里。[SL 61 第9节](https://www.railwaystationlists.co.uk/pdfs/pdfafrica/namibiarlys.pdf#page=3)据后期图表也列99，不能单证开局营业。
- [美国国务院商业汇报印130](https://archive.org/details/commercialrelat14unkngoog/page/n140/mode/1up)转录英国商报，已成段每日两列，施工过 Dorstrivier，但未指明车行至此；十二月93英里亦仅预期。卡里比布首车据 Dierks 为1900年6月1日，Hughes 1901年8月回顾则只称数月前开放交通。全线首客车以 Leutwein 记1902年6月19日为准，Gerding 所报同年10月为计划。两类日车、1901拨款和竣工总耗均不折为开局运力或支出。

### 卡拉哈里北界与奥卡万戈

`resources/kalahari_kung_{locators,water}.tsv` 8项现代定位及22项界线、水土资料，`industry/kalahari_kung_land_use.tsv` 5项利用，`transport/kalahari_kung_travel.tsv` 6项行程。目标为 X1 的 6352，`outline_reference` 中 6351、6356、2235 只指邻近河段或行程的参照范围，不保证旧河槽、田地和营址都落在今天的单一区域。`task_id` 随旧图追溯。定位取 [GeoNames](https://download.geonames.org/export/dump/) 纳米比亚和博茨瓦纳地名资料，CC BY 4.0。

- [1890年英德协定第三条第二项](https://archive.org/details/mapofafricabytre03hert/page/902/mode/1up)在南纬22度至18度间以东经21度划分势力范围，另有通赞比西走廊宽度约定。6352轮廓约东经20.99330–20.99340度、南纬18.31839–18.31860度，在此南北线以西；登记市场571，旧来源点落在6351轮廓内，干地点网格又指6356。此处约240平方米且没有独立网格中心，不能按条约改绑、转入邻区资源或用面积余量作耕地。
- [Passarge 1904，印442–446、450页](https://archive.org/details/diekalahariversu00pass/page/444/mode/1up)与印456–457、464页，行期依印20–25页前后两次跨年叙述定位在1898年6月。手册式概述明载东经21度处沙地区宽约100公里；仅在局部河床有常水。Tshakujuwo 是 Tschakuyuwa 的地名候选，现代水道点尚在旧点以东约15公里。Mokwena 等的口述、作者对古流向的推断与实地所见沙塞断槽分列，不画贯通河道。Gani 吸水井、Jil ²noa 铁质泥炭、Kalädja 右岸耕地以及安达拉航行均只作周边证据。

### 米里克角至塞内加尔河口北岸

X1 的6168、6172。沿用430作旧市场索引，按鱼干贸易方向关联 `gap:trazra` 与 `gap:adrar`，不按今天海岸划定各部统属。`resources/mauritania_mirik_{locators,coast}.tsv` 13项定位和10项地貌水文，`industry/mauritania_mirik_fishing.tsv` 18项渔业，`economy/mauritania_mirik_exchange.tsv` 5项供应消费，`transport/mauritania_mirik_routes.tsv` 15项水陆距离和通航条件。

[1899年英国海军《Africa Pilot》I 第六版印207–209](https://archive.org/details/africapilotvol1-1899/page/n238/mode/1up)记米里克角至塔尼特湾沿岸旱季捕鱼晒鱼。按[印xxii](https://archive.org/details/africapilotvol1-1899/page/n25/mode/1up)里程为纬度一度六十分之一的海里，方位以磁方位为主，测深以普通大潮低水面为准。版本年份与逐项实测时间有别。6168约26平方公里，旧有8个陆地中心；[GeoNames](https://download.geonames.org/export/dump/MR.zip) 的 Iraïf 间歇湖在其内，但原报两片水面未具名、未定咸淡，不当淡水量。今 Tânît 湾与废聚落 Portendick 同约北纬18.58度，和领航书给出的两处间沙丘、航距与纬度次序不符。仅按原航段对读，不强合坐标。

[Donnet 1901 印19](https://archive.org/details/ensaharatraver00donn/page/n24/mode/1up)目击涉水撒网及鱼干供特拉扎。[Gruvel、Bouyat 1906 印30–31](https://archive.org/details/lespcheriesdela00unkngoog/page/n40/mode/1up)追记 Donnet 1896 年十处渔站和盐地，印120、175–176则按1905考察另列，不把后见小舟、哨所买卖或木棚建议写成开局设备。北段 Tidra 与 Kîji 现代岛点均在6165，保留同一渔区的联系，不转给6168。6172沿海只反映部分沙岸和河汊条件，不能由此概括内陆全区。两区原有渔业与土地值均无可直接代入的经营面积，基底不动。

### 勒弗里耶湾、白角与阿尔金岛

`mauritania_levrier_*` 收资源定位 6、岸地和用水 15、渔业与交换 6、航运 21。旧 430 仅为检索。GeoNames 毛里塔尼亚及西撒哈拉两份地名导出按 CC BY 4.0 摘录，点与轮廓对照后，Cansado 和北方 El ’Aïouej 井均在 6166、9395 相叠处，Bir Quendouz 则在 5631、9432 内。两井仅供异拼比对。白角岬点和海湾水面无对应陆区，1899 年英海军《Africa Pilot》卷一印 201 所记西班牙界旗在假白角附近，不能据此定整座半岛归属。阿尔金岛 6165 的干旱地表、清沙水池、停用鱼仓及进港条件另列。

英书印 201–205 在 Cansado 和 Rey 两岬间标 Repose bay，中央 4½–5 英寻指水深。法书《La Mauritanie》印 71–72 追述 1896 年 Ardent 号 Cansado 图和后来 Goéland 复测，分 Cansado 和 Repos 记可泊船吃水 7、3 米，不能按英书湾名替换。法书印 67–71 的天气、天然盐沼、捕鱼和水鱼交换是后期资料。Donnet 印 19 的 1876 年 Raphaël 试产失败，也不足以否定岸上居民继续制干鱼。盐沼拟建堤蒸发、后设航标与跨区淡水供给均不作为 6166 开局产量、耕地、水面或港能，旧轮廓和 WWOB 不动。

### Donnet 沿海行程中的易货与水陆换运

`mauritania_donnet_*` 分定位 3、地物 4、作业 5、易货和消费 13、运输 13。[《En Sahara》印 41](https://archive.org/details/ensaharatraver00donn/page/n46/mode/1up) 明记 1894 年 2 月 5 日在波尔多装行李。印 188、191、203–218 为该次行程。印 20 商路和印 299 饮食为作者概述，未假定遍历全部路线。按旧 430 检索，6168、6172、6165、6166 为沿线研究区，异拼位置未定处不指到具体地块。Adrar 方向仅记录贸易联系。GeoNames 所列 Jreïda 今村在 6170，未证等于旧 Portendik 旁 Tendagha 经营的 Jreid 盐沼。

[印 188](https://archive.org/details/ensaharatraver00donn/page/n193/mode/1up) 一峰驮驼与 [印 216–218](https://archive.org/details/ensaharatraver00donn/page/n221/mode/1up) 阿尔金岛一带转陆路的六峰驼都按每峰 30 匹 guinée 布计。两次交易分列，后一批合计 180 匹同付款前存量 250 匹、另以米计的全部棉布不能相加。没有每匹长度、货币比价与全市场代表性，不折为市场价格因子。印 204–205 船主受胁迫，缺正常运价。该地米里克角的作业棚、鱼笼和晒架补充前批涉水撒网与干鱼供应，居民渔船存在也不表示每一捕鱼群体都有船。

### 阿德拉尔谷地与伊吉勒盐沼

`mauritania_adrar_*` 8 条现代定位、12 条绿洲资源、15 条物产、4 条盐品展陈、12 条交换、7 条商运。以旧 430 检索，`gap:adrar` 联系历史商贸与征收。GeoNames 毛里塔尼亚导出 CC BY 4.0 里四城在 6181，两个 Oujeft 位置同属此区。6160 内的 Sebkhet ej Jill 盐沼与 Kediet ej Jill 山分开定位，塔奥代尼不归入本地。两区 X1 原先未映射耕地，现有资料能定位枣园、粮田和采盐，不能据林木株数、商品运量反推用地及旧 WWOB 份额。没有可直接对应伊吉勒盐沼的正式矿场行。

[Donnet 印 21–23](https://archive.org/details/ensaharatraver00donn/page/n26/mode/1up) 脚注明列 Vincent 所报 6 万株枣椰与三种粮食的驼载、公斤同值。其赴西缘在 1860 年，城情经阿塔尔居民 Mardochée 转述，作者又引 Panet 叙欣盖提田间灌渠。均不作 1899 年产量。正文另称伊吉勒岩盐年产可达 400 万公斤，未列对应年。[Poulet 1904 印 127–129](https://archive.org/details/lesmauresdelafri00poul/page/n152/mode/1up) 述阿塔尔城周枣园一园一井，每日两次汲水入池、沿渠灌溉。早期资料称当地无棕榈，差异或与时点、城内外所指有关。两段商路的原报方向与今城点不合，保留异文。

[1900 年世博会塞内加尔及苏丹馆报告印 46](https://archive.org/details/sngalsoudana00expo/page/n53/mode/1up) 为伊吉勒和塔奥代尼合述。[Poulet 印 162](https://archive.org/details/lesmauresdelafri00poul/page/n187/mode/1up) 另记一支商队 2,000 峰骆驼，付切盐者每 20 条一匹布，过境费、近 Tichitt 再付款和被夺 80 峰另计。原称上个六月，未硬定年份。不得从盐条合报重量、早年板长宽、粮食每驼折重推算全队价款或盐重。

### 塞内加尔沿河常例与萨赫勒商税

`economy/sahel_{coutumes,terms,duties,grazing,collections}.tsv` 依次 9、15、6、5、12 行，`transport/sahel_caravan_posts.tsv` 8 站。Poulet [印 133–134](https://archive.org/details/lesmauresdelafri00poul/page/n158/mode/1up) 区分 Fabert 带回未签文本与 1892 年 8 月 8 日 Bou El Mogdad 取得签名的文本，称后者由入货从价税 2½% 中支阿德拉尔年例。该书印 134 称 1898 年增至 800 匹，[印 155](https://archive.org/details/lesmauresdelafri00poul/page/n180/mode/1up) 另援引 1899 年 8 月 19 日部函。尚缺原约及部函，分别保留。表列八项共 37,175 法郎为作者所列年给，不能再叠加旧额、增额或视作逐年决算。仅记录原印的每匹 6 或 6.25 法郎折价，不按常例折率换算商队易货。右岸耕地 assaka 分配比例也不等于占实收粮食比例。

[印 157–159](https://archive.org/details/lesmauresdelafri00poul/page/n182/mode/1up) 萨赫勒四区的商队进口与放牧征收按 1897–1899 年分列，沿用 `geography/west_africa_transfers.tsv` 的四区开局键，不追改往年行政归属。表款按上下文记法郎，印 159 无单独货币标题。Kayes 放牧栏仅印 »，留空。Nioro 1899 年分项 104,488.04 与 33,577.42，原计 133,065.46，少 5,000。Goumbou 1897 年放牧数十位需另版核字，Sokolo 合计只印整数。未按合计倒算分项。

经济正式表 82、83 行均仍用人均 600、农业 10、工业 1、`rural_subsistence`。430 四区收税、433 沿河年例、牲畜计税单价和阿德拉尔单次交换既有地区差异，也分属不同时间、计量和收支主体。尤其牲畜计税依据每头 4–6 至 200 法郎不代表市场成交、家庭消费或可支配收入，不能直接覆盖该组默认值。

### 达喀尔至圣路易、卡伊至尼日尔河方向

`transport/senegambia_rail_{lengths,flows}.tsv` 17 项里程和营业记录、17 年客货量，`economy/senegambia_rail_{accounts,capital}.tsv` 9 行分账、19 项资本和经营数据。依据[两地治理分工](historical-1900-polities-population.md#法属西非的元旦改组与城镇口径)，旧苏丹部分划归塞内加尔民政，卡伊另管经费。圣路易是塞内加尔市镇和总督驻地，旧城市键仍挂 430。

- [哥达年鉴印 810](https://archive.org/details/almanachdegotha00unse_81/page/n847/mode/1up) 将营业里程分列 Sénégal 264、Soudan 159，未标各自日期。[Meyer 印 13](https://archive.org/details/dieeisenbahneni00meyegoog/page/n30/mode/1up) 明确沿海全线 264，与 JSFS 印 409 的 1890、1900 两年底相符。另有 [Néron 1927 页 3](https://entreprises-coloniales.fr/afrique-occidentale/Chemins_fer_AOF-1927.pdf#page=3) 263 的异报。[同书页 9](https://entreprises-coloniales.fr/afrique-occidentale/Chemins_fer_AOF-1927.pdf#page=9) 明列卡伊线 1899 年开放运输 179 公里，1900 年 231，与 JSFS 次年末 241 有异。Meyer 印 16 的 1901 年初 267 是修筑进度。
- 经济表第 82、83 行铁路三数原均为零，运输表 430 为 20、14、26，433 为 245、171、318，原中值和等于具名线情景 265，未见两区分段实测出处。现两张表同改 430 为 179、152、206，仅卡伊线；433 为 264、224、304，整条沿海线。两行原有 20、245 均不再计入。按本专题柔佛、海峡殖民地及跨国营业里程表同例，已查得历史营业值用 0.85、1.15 取整，旧交通估计的约三成浮动另存上文。交通服务 `formal_ai/civic_upkeep.rs` 依财政占比分派 `domestic_statistics` 的里程。具名线的 `profile_basis` 只说明行程估计，不另加里程。原端点、存档键、等级、置信度、时耗与运力不动。
- `rail:senegal:dakar_saint_louis` 原按年末 1885-12-31，引 Néron 页 1。现按[1886 年 12 月 25 日铁路报](https://www.entreprises-coloniales.fr/afrique-occidentale/Chfer_Dakar-Saint-Louis.pdf#page=6)所述全线交付营业与 Néron 页 3 “L'ouverture à l'exploitation a eu lieu le 6 juillet 1885.” 改 1885-07-06 及引文。[法语分段表](https://fr.wikipedia.org/wiki/Compagnie_du_chemin_de_fer_de_Dakar_à_Saint-Louis) 末段列 5 日，未定是否另指仪式。1884 已有部分客货，1900 年报回顾称 1886 年以来营业亦另存。
- [《La Cote de la Bourse et de la banque》1899 年 10 月 23 日及 1900 年 9 月 21 日](https://www.entreprises-coloniales.fr/afrique-occidentale/Chfer_Dakar-Saint-Louis.pdf#page=21) 记 1898 年营业盈余 277,804.58 法郎，按仲裁计算的净额 1,014,904.57 另列。Meyer 所报利润 83,612 不符同页收支，接近当年支出增额 83,612.55，不能调改。1899 年大会所报增资后 10,162 股，共 5,081,000 法郎。次年报 1899 年支出 1,930,492.08，较前增 432,805.39，比较年原文也作 1899。Néron 页 7 支出另作 1,936,492.08，两版都列营业盈余 121,940.68。客货量照后者页 4 转录，1899 年 236,003 人次、96,339 吨不作净运能。

### 达喀尔铁路公司分账、站场和运价

`economy/dakar_company_{balance,rates}.tsv` 31 行两期资产负债与 18 项价格、成本或往来，`transport/dakar_company_facilities.tsv` 20 项。沿用 `organization:sn_dakar_saint_louis`。La Cote 1900 年 9 月 21 日同篇 [PDF 23–25](https://www.entreprises-coloniales.fr/afrique-occidentale/Chfer_Dakar-Saint-Louis.pdf#page=23) 账表资本栏仍列 500 万法郎，与 1899 年 8 月特会所载认足资本 508.1 万分开，是否涉及入账时点未明。1899 年末转期资金格末位为 B，往来和担保垫款另有空格，未回填。计划中及施工中六项支出不作已建设施。年末累计铺碴 221 公里与同年 71.858 公里有包含关系。

[Salesses 1897 年 10 月 9、19 日两期](https://www.entreprises-coloniales.fr/afrique-occidentale/Chfer_Dakar-Saint-Louis.pdf#page=19) 记全线 12 站、5 停靠处，圣路易端车站当时在左岸郊区 Sor，迁过 Faidherbe 桥只是计划。N’Dande 车棚容 4 台机车。该转录本给长度 164 公里、分期 30、34、100，但同记三年年均进展 88 公里，含停站 10 小时，旅行时速 25–26 公里。待查原刊，不据此改上节多源的 264。货价分花生旧驼运、当时铁路及一般货物转运。1897 年 4 月所拟三类货均价 20 法郎每吨，Meyer 印 14 后称已减至同额，不能据此假定所有运段自 4 月同步降价。

### 塞内加尔砖厂、铁路工场与世博展团

`industry/senegal_exposition_{plants,workers,mentions,crafts}.tsv` 收设施和经营 11 条、展团 21 人、荣誉提名 7 条、工艺与经营 16 条。[1900 年世博会塞内加尔及苏丹馆报告印 60–62](https://archive.org/details/sngalsoudana00expo/page/n67/mode/1up) 记 1897 年 Bop’ N’Kion 砖厂、发电照明、达喀尔铁路维修和培训、军港承建。1897 年铁路公司制冰厂与 1901 年出版的报告所述制冰厂可能相同，未重复确立厂键。圣路易按历史市镇归 433，未改地点绑定。

[印 90](https://archive.org/details/sngalsoudana00expo/page/n97/mode/1up) 的第 95 类协作者提名用参展次序回指印 61–62，保留连字符、重音等异拼，七人均在 21 人之内。印 69–70 的 Kouma Diali 系 Sindon 村长和乐器制作者。展团职业、现场销售与荣誉均不能代表本地全部从业人数和营业额。印 64 明述圣路易金饰的原料来自 Falémé 及 Bouré，按消费地索引，不将两处产地全计入 433。印 66 所述廷巴克图两件挂毯及所费工时是展品说明，没有按件均分。

### 西非农商

美国《Commercial Relations》[1900 年印 126–127](https://archive.org/details/commercialrelat14unkngoog/page/n136/mode/1up) 与 [1901 年印 106–108](https://archive.org/details/commercialrelat02unkngoog/page/n113/mode/1up) 分列在 `economy/senegal_soudan_{foreign_trade,trade_goods}.tsv` 的 13 条地区收支与 31 条商品、国别及总额。前表跨年度，1898 年的旧苏丹和法属刚果分别保留原范围，几内亚 1900 年仅上半年。象牙海岸 1899 年两卷进出口不一，次卷按表上正文录 1,233,248 和 1,131,608 美元。细字待考的旧年金额和货物数量仅留暂读，未用汇率反算。达荷美德国来货和烟酒等商品分类不可加总。

`transport/senegal_soudan_tobacco.tsv` 10 条记戈雷达喀尔领区 1901 财年无直接申报出口美国与经欧转运问题。烟叶桶为净重约 800 磅，海运计费按 40 立方英尺，纽约直航距离只用作比较。[Meyer 印 14–15](https://archive.org/details/dieeisenbahneni00meyegoog/page/n31/mode/1up) 另给塞内加尔的法郎口径，`economy/senegal_soudan_senegal_francs.tsv` 15 条记录关税、进出口与本地产品子项。1901 年合计明示不含硬币输入。各年海关贸易不折为人均产值、国内消费或信用。

`industry/senegal_soudan_crops.tsv` 24 条按农业产品来源地索引。法国加工工序按实际地点列明。[展团报告印 38](https://archive.org/details/sngalsoudana00expo/page/n45/mode/1up) 花生写作「près de cent vingt-cinq millions de tonnes」，量级可疑，留空。Meyer 所记 1900 年生产超过 14 万 Tonnen 和出口 141,000 Tons 分开，不倒推国内消费。印 40、42、44 分列河岸林带、波多尔集散和波尔多分级，树胶与橡胶各记。卡萨芒斯与苏丹共见的采胶方式只列一次。大巴萨姆附近见金未报采量。达荷美内地种棉采用 Harris 在 Eibenstock 的转述。

### 里奥德奥罗

`resources/western_sahara_oro_{locators,land}.tsv` 的 17 个参照点和 17 条地貌、海况和物产记录用于 5631。按 [GeoNames EH](https://download.geonames.org/export/dump/EH.zip) 的地名和坐标，许可 CC BY 4.0，原干点附近有沙地、山丘，内点附近有间歇湖、旱谷和草场地名。现代名录的井泉不能直接定为开局可用。旧轮廓还与 9432 交叠，达赫拉市点另入 5630，巴尔巴斯角和湾口等点未入图。表中 5631 亦供检索相邻海岸，未将渔场算作内陆面积。610 只作沿海旧索引，1887 年海岸起讫参见 `geography/jurisdiction_candidates.tsv`，不按后定疆界推定内陆控制。未确定旧档 WWOB v2 下的耕地、采矿或可用淡水面积。

[英海军《Africa Pilot》卷一 1899 印 195–199](https://archive.org/details/africapilotvol1-1899/page/n226/mode/1up) 记内湾上游几无流出，辛特拉湾掘沙取水属传闻，驻堡饮水取自加那利。`transport/western_sahara_oro_shipping.tsv` 17 条区分月船、约四个月一次的过境轮船、换防、锚地及潮汐。1881 年大潮低水深 12 英尺和后报能取得 16 英尺不能直接比较为疏浚成效。

`industry/western_sahara_oro_fishery.tsv` 4 条及 `economy/western_sahara_oro_barter.tsv` 2 条区分加那利腌鱼、驻堡交易和 [Gruvel 与 Bouyat 1906 印 183](https://archive.org/details/lespcheriesdela00unkngoog/page/n239/mode/1up) 所记商队干鱼易货。印 152–153 分鱼种水深和饵料，印 223 所报 1904 年荷船捕获横跨 Noun 至 Blanc 两角，未按湾分。西班牙轮船公司若仅凭该书的“多年”，尚不能确定元旦在此营业。

### 加那利渔农

按 `gap:canary` 分岛登记。[Pérez del Toro 1881 印 166–173](https://archive.org/details/eltabacocanario00torogoog/page/n170/mode/1up) 在 Glass 旧文之后另引英国领事 Dundas 报告，部分估算源自 1864 年成立、旋因缺资放弃的企业。报告日期未详，年捕五千至八千吨涵盖群岛以南和非洲近海，不能作 1900 年岛产。船员按利润分成，常见载满天数、单艇日捕、合同和年均出口都是不同统计。`industry/canary_fishery_boats.tsv` 18 条、`resources/canary_fishery_grounds.tsv` 8 条、`economy/canary_fishery_sales.tsv` 3 条。[英海军 1899 印 168](https://archive.org/details/africapilotvol1-1899/page/n199/mode/1up) 圣克鲁斯条称 645 艘小帆船及艇，未与 Dundas 的 20 艘专门渔船并表。印 180 说明大加那利岛 Tanife 角以西盐场供应非洲岸外渔船。

[美国领事 Berliner 1901 年 6 月 30 日印 237–238](https://archive.org/details/commercialrelat02unkngoog/page/n244/mode/1up) 在 `industry/canary_farm_cane.tsv` 8 条中分列蔗作周期、地积、肥料和出糖估率，原文明确每 quintal 为 100 磅，仅限该文。糖税 70 比塞塔每百公斤所附美分折价有疑。`economy/canary_farm_exports.tsv` 3 条为 1900 年特内里费番茄、香蕉、马铃薯出口，保留吨、串、箱与美元，不以外销量当收成。

### 加那利燃料

Berliner 的三份报告记录不同口径。[1900 年 6 月 11 日印 260](https://archive.org/details/commercialrelat14unkngoog/page/n270/mode/1up) 的 `transport/canary_bunkers_clearances.tsv` 20 条离港年表排除沿海船，1886 读作轮船 533、帆船 75、合计 628，原列未调平。1890–1899 的煤量为船上燃料补给，每吨 2,240 磅。1899 年 246,709 吨不能顶替同年进口煤 206,709 吨。[1901 年 1 月 24 日印 267](https://archive.org/details/commercialrelat14unkngoog/page/n277/mode/1up) 的 `transport/canary_bunkers_arrivals.tsv` 11 条入港数含军舰、游艇和沿海船。两文分别以 1894–95 和 1893–94 年解释霍乱影响，与 1898 年战争分别记录。

`economy/canary_bunkers_imports.tsv` 20 条。1898 年煤 [8 月 29 日报告印 258](https://archive.org/details/commercialrelat14unkngoog/page/n268/mode/1up) 英国来货 138,480 吨，[印 262–263](https://archive.org/details/commercialrelat14unkngoog/page/n272/mode/1up) 与 [英版 1899 领航书印 168](https://archive.org/details/africapilotvol1-1899/page/n199/mode/1up) 均列 133,480 吨。1900 年领事私下获知 272,385 吨，舱单抄表只在英国栏读作 128,782½ 吨，按最后申报地分栏。另有美国煤一万吨订单。各数不得拼接。两岛石油包括向西非转运的部分，不直接用作当地能源消费。

`economy/canary_bunkers_{prices,branches}.tsv` 分列 20 条价格、卸率、信用条件、薪资变动和税制及 2 个西班牙银行分支。1900 年贸易年度报告在 1901 年 1 月署发，当时报价和八月前报分列，六月工资与市税变动来自次卷。`transport/canary_bunkers_facilities.tsv` 14 条区分在营市港铁路、计划延筑段、供煤站和海缆。特内里费 [1901 年 3 月 15 日开通电车的报道](https://archive.org/details/commercialrelat02unkngoog/page/n244/mode/1up) 晚于此前预计的一月竣工，不计元旦里程。

### 厄立特里亚铁路

`cshapes_gw_531` 在世界经济与运输两张紧凑表的铁路值及区间原均为 0。以 [Martini 官方报告卷一印 131](https://archive.org/details/relazionesullaco01erit/page/n132/mode/1up) 民政建立时马萨瓦至萨阿蒂 27 公里「era già in esercizio」为准，印 136 又载抵任时由私营公司承办。[卷三印 1822](https://archive.org/details/relazionesullaco03erit/page/n691/mode/1up) 记 1899 下令翻修，1901 与 1904 延伸。[英海军 1900 印 185](https://archive.org/details/redseaadenpilot1900/page/185/mode/1up) 约 17 英里，[Meyer 印 159](https://archive.org/details/dieeisenbahneni00meyegoog/page/n176/mode/1up) 26.9 公里，均与该区间吻合。两表同步取 **27 公里**，按既有 0.85 与 1.15 系数取整为 23–31 公里。港名、经济模型、置信度及其他绑定未动。

`transport/eritrea_rail_{route,bridges}.tsv` 17 条时点与里程、6 条桥孔规格，`economy/eritrea_rail_accounts.tsv` 10 条造价及经营条款。1887 年 10 月至 1888 年 3 月为施工，法方 JSFS 将起年列为 1898 且 1900 年末报 28 公里，未据此改首营日。[Romandini 第 3–4 页](https://web.archive.org/web/20060512173745/http://www.massimoromandini.it/download/1983.pdf#page=3) 述 Martini 到任后停用 Archico 小线，1900 年 3 月设铁路建设办公室，1901 年 10 月才正式开放经 Mai Atal 的续段。按卷三记述，新线从旧堡附近分出，不能机械加长。Dig-Digta 至 Ghinda 工程以 [卷一印 134](https://archive.org/details/relazionesullaco01erit/page/n135/mode/1up) 的 1902 年 4 月为先，另记 Romandini 所列 1903 年 4 月。旧线修补款二百万里拉按 1888–1907 年记。承办方向政府交客货收入 87% 和年补贴二十万里拉的条款未见生效日，不作元旦预算。卷一印 136 提及的 Puccini 附件 41 尚待取文。

### 马萨瓦

[1900 年《Red Sea and Gulf of Aden Pilot》印 480](https://archive.org/details/redseaadenpilot1900/page/480/mode/1up) 的观测点北纬 15°37′、东经 39°27′，`resources/eritrea_massawa_months.tsv` 录 12 月和原汇总一行。气压为归算至海平面及 32°F 的英寸汞柱。各统计取一至十一年，未见统一起止年。原风速栏未判定单位，风向日数六年，风暴、雾的横线保留。雨量年值 7.12 英寸按十一年，雨日 30 按三年。九月低温 66°F 带原疑号，十二月低温细字疑 68 或 63，暂空。各月和总列均未重算。

`resources/eritrea_massawa_{zones,local}.tsv` 分 6 个高程分区和 11 条地方物产。[Powell-Cotton 1902 附录 VI 印 518–521](https://archive.org/details/sportingtripthr00powe/page/518/mode/1up) 注明多数资料来自意军参谋长 Elia。印 520 说近两年有金矿开办，印 521 又说作者未获确切资料。海关金货还包括内陆商队，不定金矿投产年。`industry/eritrea_massawa_services.tsv` 5 条按[海军印 185](https://archive.org/details/redseaadenpilot1900/page/185/mode/1up) 区分井水供给、城内和海军设施各一部凝水器的产能、港煤库存及驳运能力。

`economy/eritrea_massawa_pay.tsv` 11 条将工种和来源分列。当地非熟练工日薪 1–3 法郎、欧洲熟练工 7–8 法郎，庄稼牲畜年值税 2–3%。名义日薪、计税比例、海关额不能替换 `rural_subsistence` 的 600 国际元人均产值及产业系数。`transport/eritrea_massawa_flows.tsv` 14 条按邮轮、货轮与煤船记 1899 年进口。意大利直航月班进口和那不勒斯每周通信分别记录。[印 521](https://archive.org/details/sportingtripthr00powe/page/521/mode/1up) 明示 1900 年仅马萨瓦至萨阿蒂 27 公里铁路通行，后接道路只修至 Sabargouma。

### 蒙巴萨

沿 `geography/east_africa_districts.tsv`：`eap_local_mombasa` 为东岸城，`eap_p12s1` 索引全岛及紧邻大陆，另有杜鲁马 `eap_p12s5` 和 Ganjoni `eap_local_ganjoni`。仅作地点检索，商港流量不算该城生产。[Hardinge 1897 印 7](https://archive.org/details/india.history.resource.106625/page/n8/mode/1up) 报当时商船用东港，西港铁路卸料码头在建。`transport/mombasa_facilities.tsv` 22 条区分铁栈桥、石码头、吊机、驳船、海陆电报及电话、铁路和市区轨道。[Newman 1898 印 127](https://archive.org/details/bananitransition00newm/page/n144/mode/1up) 连接大陆的桥长 1,732 英尺，不能将其直接等同于 [Meyer 印 142](https://archive.org/details/dieeisenbahneni00meyegoog/page/n159/mode/1up) 所报水道宽 500 米。1897 年 7 月约铺 60 英里只是工程进度。

[英海军《Africa Pilot》卷三 1897 印 492–497](https://archive.org/details/africapilot03greaiala/page/n525/mode/1up) 和 [1900 补遗印 32](https://archive.org/details/africapilotpart3supp1900/page/n66/mode/1up) 分别列入 `resources/mombasa_harbours.tsv` 20 条。东港大小潮潮升 11 和 8½ 英尺改报 12 和 8，西港及雷茨港锚底深度和流速分别记录。`industry/mombasa_workshops.tsv` 5 条包括 Smith Mackenzie 煤存约八百吨及铁路工场预期可承办的铸锻件规格。`economy/mombasa_goods.tsv` 9 条分季风船货、进出口种类和当地供给。`transport/mombasa_mail.tsv` 2 条分每月、每四周且均有回航停靠。

### 乌干达铁路账

[英国议会《Memoranda relating to the Uganda Railway》1902 印3–7](https://archive.org/download/india.history.resource.106630/106630.pdf#page=2)记载自蒙巴萨至维多利亚湖的跨区项目。以下四表首列联查旧501和500，全线账只计一次。1900年4月完成终勘，图件8月抵英，1901年12月20日轨抵湖岸，尚用临时绕线及桥梁。

- 经济 `victoria_rail_estimates.tsv` 原、修两估16行。1899年12月委员会估全线495万镑，1902年修至555万。交通 `victoria_rail_works.tsv` 34行及 `victoria_rail_stock.tsv` 14行拆出总工程师编制时的已支及余工。印6–7勘测、土方、桥工、轨道、站房、车辆原估分别为81179、842622、669695、1252686、371447、455707镑，与印5委员会各项有差，分开存。待供美国机车36台等未算在役。里程分别是路基工程量、材料需量和已建站房范围，均不据此设营业里程。
- [1900年4月30日下院议事录栏295–296](https://api.parliament.uk/historic-hansard/commons/1900/apr/30/uganda-railway-consolidated-fund)所列截至1899年底保护地物资4900吨，按铁路费率估价与全用人力的假设费用分存。经济 `victoria_rail_operations.tsv` 17行录1900、1901年普通运输收入、含政府货的扩大收入及包括铁路自运物料的运营支出。普通运输已包含在扩大收入中，后一收支的范围也不对等。年度平均运营391.70、507.57英里不回填元旦。

### 基库尤铁路

交通 `kikuyu_rail_progress.tsv` 22行列原报起讫、营业、施工及行政边界。经济 `kikuyu_rail_commissions.tsv` 3行列下院1900年3月8、22日答复的运料佣金，运费入基数，另聘船运代理的每吨6便士不入。

[Hardinge 1897 印22](https://archive.org/details/india.history.resource.106625/page/n23/mode/1up)将基库尤区列英属东非，凯东河以西的茂区属乌干达。[1902年令](https://archive.org/details/mapofafricabytr01hert/page/385/mode/1up)自4月1日才把乌干达东部省划入东非。1899年7月肯尼亚山考察队沿铁路到当时轨端内罗毕，称蒙巴萨出发需三日，先遣队遭铁路事故换装。年底[殖民部名录1900印296](https://archive.org/details/colonial-office-list-1900/page/n426/mode/1up)称已下基库尤崖、约380英里，未明确售票运货到何处。1900年5月7日下院讨论又称西坡未铺永久轨道。Eliot 印212回忆曾用索道克服约1500英尺高差。无法断言名录所记即临时线，也不以1899年9月350英里干线路基及30英里临时工程解释名录数。

[1900年4月30日下院答询](https://api.parliament.uk/historic-hansard/commons/1900/apr/30/uganda-railway-consolidated-fund)明确当时362英里实际运营，约583公里，后50英里路基和另155英里材料分列。[海军补遗印32](https://archive.org/details/africapilotpart3supp1900/page/n66/mode/1up)同报362英里。Meyer 印143所记1900年11月铺轨至326英里与此冲突，保留原文。1900年全线平均营业391.70英里含当年延伸，年底名录次卷印311又报约475英里已至茂坡。两者都不能单归501。

正式经济、交通紧凑表 `cshapes_gw_501` 铁路由两表全零改用 [JSFS 印409](https://www.numdam.org/item/JSFS_1902__43__407_0.pdf#page=4) 英属东非保护地1900年底营业582公里，系与四月营业数接近的邻期近似。沿用既例两侧15%取整为495–669。500不加年内续建段，未把旧0认作全年度无车。蒙巴萨市内电车不并入。

### 丕林岛

X1 的9244旧归账750。以 [GeoNames 也门点名库](https://download.geonames.org/export/dump/YE.zip) CC BY 4.0 对读原幅，Perim Island 77111、Mayyūn 72736、Murray Point 72450 及 Nimble Shoal 443302 同落9244，原点43.423°E、12.641°N在岛南部。按 `gap:perim` 与 `map_authority:arabia_aden_settlement_1900` 追索，政治归属及1901人口见政体线。海图上的港北礁、浅滩和全岛范围分开。

- 资源 `perim_island.tsv` 17项据[《印度帝国地名志》卷五印13–14](https://archive.org/details/imperialgazettee05grea/page/13/mode/1up)与[海军领航书1900印232–235](https://archive.org/details/redseaadenpilot1900/page/n380/mode/1up)。有粗草、矮灌和季节性港岸捕龟证据，未见逐地牧用、种植或可采岸段长度。旧片耕地候选0.03785391平方公里和海岸31.34629432公里均不启用。火山母岛与砂、珊瑚砾岩底土可并存，水沟也不能作常流水源。
- `perim_climate.tsv` 为同书[印481](https://archive.org/details/redseaadenpilot1900/page/n687/mode/1up)七年各月及汇总13行，原表未列首末年。观测位置12°39′N、43°26′E按整分记，较旧幅偏东，未落在岛形内，以原报岛名索引。气压折海面及32°F，全年行气压极差、气温最高最低跨七年，风速原表未明单位，烈风雾日皆横划未当零。年栏雨量1.77英寸，雨日4.1，保留印数。
- 产业 `perim_station.tsv` 12行。英维[岛史](https://en.wikipedia.org/wiki/Perim)称1881年个人获准，地名志的1883年为公司成立，未指定正式开业日期。威尔士煤为舶来库存，装煤最大速率与泵水速率不能当年产或冷凝器日产。交通 `perim_harbour.tsv`、`perim_lights.tsv`、`perim_cables.tsv` 共24行，按锚地、港标、灯高及通信方向分记。六处电缆通信沿亚丁费率，无逐词报价，不与既存毛里求斯出发资费重复。

### 鲁卜哈利中部

X1 的7454、7460分属旧市场750和特鲁西尔，沿用地图检索键。[洛里默1908年地理卷 Dhafrah](https://archive.org/details/in.ernet.dli.2015.206964/page/n436/mode/1up)承认各部对地名及范围说法不一。印892记北缘 Jafurah 少数苦井、稀疏牧地和冬季来往，印1594据阿曼荒漠边缘概述咸泉及雨后积水。均不作为某口内陆井的确证，后来沙特国界也不倒推1900管辖。

- [托马斯1932《Arabia Felix》附录三](https://archive.org/details/in.ernet.dli.2015.175783/page/n415/mode/1up)印371–373。资源 `rub_central_sands.tsv` 19行按原书地点概位、井深、长宽日程分地。经纬只定位区域，不能按天数算面积。`rub_central_waterholes.tsv` 31行为27个原名与[GeoNames 沙特点名库](https://download.geonames.org/export/dump/SA.zip) CC BY 4.0 的对读，保留同名多点及未定读。原幅同时有9507、9515等上层轮廓，均不另计资源。7460据 Qidan 组井及 Al Maharadh 概位，7454据 Hibak、Suwahib、Dakaka 等组。井名录不能证明各井1900年已用。
- 资源 `rub_central_reports.tsv` 16行，`rub_central_water_samples.tsv` 3行，交通 `rub_central_traverse.tsv` 6行。1930–31年行程与收集的口述分开。Shanna 自测地在50°45′E、19°N，井深正文13噚、表11噚。Buwah 留下停驼采食及在 Bahat Jamal 汲水的实地记述。该水相对甘甜，但[附录二印368–369](https://archive.org/details/in.ernet.dli.2015.175783/page/n413/mode/1up)化验110°C蒸干总固形物10.8克每升，最大水样仅250毫升，未作完整分析。Buwah 所获241克陨石不计镍铁矿。
- 1931年考察与1900年相隔三十余年。旱年荒地可能曾放牧，不能认定永久无牧用，也无连续耕牧面积与当时区界依据。原表两地LUH与HYDE耕地联合上限0.05358127、0.02267799平方公里不入正式量。

### 艾赫沃尔海岸

X1 的9269原点47.007°E、13.546°N落海，旧表另有11个独立陆地像元，不能判作全海或荒地。资源 `ahwar_locations.tsv` 对读 [GeoNames 也门](https://download.geonames.org/export/dump/YE.zip) CC BY 4.0 六点。按[领航书印419–420](https://archive.org/details/redseaadenpilot1900/page/n619/mode/1up)，Hauta 坐落 Ras Aulaki 岬，对应74980号岸村，落9269；向内陆约五英里的 Ahwar 城80105落9270和9505，河口点80103亦在两重轮廓上。东面渔村 Irka 79346 落9253。依据[1888年保护约第一条](https://archive.org/details/in.ernet.dli.2015.206824/page/n150/mode/1up)将 Ahwar 及其附属地联查 Lower Aulaki。旧市场750只供检索，邻近法德利和瓦希迪等地各归地方协定表原名。

资源 `ahwar_littoral.tsv` 20行、交通 `ahwar_routes.tsv` 23行、经济 `ahwar_markets.tsv` 5行据领航书1900版印417–423，由 Shukra 至 Bir Ali。所记内陆农业、可采购的鱼、近海鸟粪肥料与别村捕捞均不换成9269的0.18463257平方公里耕地或38.41013342公里渔岸。岸段低平沙质，有实地岸村证据，尚缺本段采捕活动范围。

经济 `ahwar_stipends.tsv` 18行取[艾奇逊第十三卷](https://archive.org/details/in.ernet.dli.2015.206824/page/n74/mode/1up)印50–55、64。1909刊本续编至1906年6月。当地通行费、罚款、按月或按年给津贴及全辖年收入估值分别存放。dollar 保留原文，不能直接按美元或印度卢比计。Irka 未明给付周期，1902年两次调整不能提前，亦未把法德利旧津贴视为1900年实领。

### 吕宋铁路的工资、设备和账目

[1900 年 7 月 2 日美国陆军部函及法律意见，Moore 汇编卷一印395–399](https://archive.org/details/adigestinternat01moorgoog/page/395/mode/1up) 所称 Manila Railway Company, Limited 是受让 Hett 权利的英国业主。1887 年 1 月 21 日王令指定的是 Hett。1885 年 4 月 9 日条款订特许 99 年，按营运段核付，8% 保证利息须扣毛收入的一半。公司从 1899 年 1 月 1 日起索款，美方意见否认条约自动建立同一合同，不能把该比率乘普查资产记作政府实际支出。普查的 Manila and Dagupan Railroad Company、Manila and Dagupan Railway Company, Limited 按该线联系同一业主，战时经营权另究。

- [1903 年菲律宾普查卷四印444–445](https://archive.org/details/ajb5834.0004.001.umich.edu/page/n501/mode/1up) 所报 **1902** 年均人数、工时和原币工资见 `economy/luzon_rail_wages.tsv`。原文仅称工资与美占前大致相同、1903 年变化不大。六部门同名工种分别保留。随业务需要和空栏两种情形分开。第二页工务铁匠日薪 1.12½ 墨西哥比索录作 1.125，道口看守月薪照印 2，18 名受薪官员薪额未报。不可将月薪按固定天数摊日或据此替换整个菲律宾市场的收入参数。
- [同卷印595–597](https://archive.org/details/ajb5834.0004.001.umich.edu/page/n672/mode/1up) 两条蒸汽线的 `transport/luzon_rail_operations.tsv`、`economy/luzon_rail_accounts.tsv` 各按业主分组。1902 年主干 121.79 英里与站内侧线、道岔 16.2 英里分列，29 站为战前叙述，设施和运量不回填战时。通多至马拉邦 4.35 英里仅客运，由马尼拉街车业主经营。账目按墨西哥银元，主干负债原含股本，资产含特许，客货分项未穷尽总收入，毛利非净利。表内 `within` 仅指同一业主对应总项。普查给出的 1888–1894 年工程起讫亦不能径作首次营业日期。

## 数量口径

截至吕宋铁路。分界为 `c8faa66`，只计 `data/staging/historical_1900` 下资源、产业、经济、交通四目录的 TSV 正文。分表及关联范围见各地各业小节。法国八张旧表的 704 行已含在左栏，其中零售与工资 400 行、内河 304 行。第一季报数社数从 451 改为 452，八个品类共用一个数。补登来源、原表订正及复读不另加行。

| 领域 | 分界时已有 | 接续新增 | 合计 |
|---|---:|---:|---:|
| 资源 | 22 表 1,239 行 | 82 表 1,111 行 | 104 表 2,350 行 |
| 产业 | 18 表 416 行 | 141 表 2,709 行 | 159 表 3,125 行 |
| 经济 | 33 表 2,310 行 | 175 表 3,127 行 | 208 表 5,437 行 |
| 交通 | 49 表 1,394 行 | 163 表 2,402 行 | 212 表 3,796 行 |
| 合计 | 122 表 5,359 行 | 561 表 9,349 行 | 683 表 14,708 行 |

表内有总分项、跨区流量、重复年度、估值异文、关联和分类。日本 28 行矿权对应仅联系 80 行矿产表及其他旧主体。达荷美 3 行代理关系附于 84 条名录。洛杉矶两版井主、同一航线正反向票价、分矿与装港数量、油区与各州合报均有交集。资源表包括旧有 330 区定位资料，本轮西瓦和西奈 3 区、红海 1 区、利比亚 2 区、阿根廷 2 区、法属索马里 2 区、撒哈拉绿洲 1 区、瓦尔格拉 1 区、阿哈加尔 1 区、贾奈特与加特 2 区、廷杜夫 1 区、卡拉哈里西界 3 区、诺索布河谷 2 区、卡拉哈里北界 1 区、米里克角南岸 2 区、勒弗里耶湾 1 区、阿德拉尔与伊吉勒 2 区、西属撒哈拉海岸 1 区、丕林岛 1 区、鲁卜哈利中部 2 区、艾赫沃尔海岸 1 区为其中 32 区补证，面积仍待定。表数与记录数不用于推计独立矿井、企业、地区或任务完成量。

正式对象按原键各计一次。分界前已有四处矿业时点、四家企业名称、四处年度钢产量参考、十四条具名铁路日期和三十八个经济单元铁路里程的修订。企业名副本和两张紧凑表同一里程不重计。分界后无新增或删除正式实体，补改 43 个已有对象、124 个字段，其中 41 个对象改事实或名称，2 个仅换引文。

| 领域 | 接续操作 | 对象口径 |
|---|---|---|
| 资源 | 补 10 处商业开采年，改 10 处出处及 1 处既有简史 | 夕张、别子、高尔特、科巴尔、波卡洪塔斯、马凯特、赫尔利、利马、勒多克、穆阿拉埃尼姆，按矿点计。别子沿用原出处，另有庞卡兰布兰丹仅换引文 |
| 产业 | 更正 1 家企业名称及出处，另 1 家仅改出处 | 普尔曼公司，中文展示副本另由政体线同步。伯利恒钢铁公司仅换承租运营出处 |
| 经济 | 同步 11 处铁路里程的 33 个字段，按交通对象计 | 矿点年份已计入资源。实产、工价和会计表留在候选 |
| 交通 | 补改 15 个日期及 15 个出处，同步 4 个备用名称，另改两表铁路里程 66 个字段 | 贝专纳兰 2 条、比利时 7 条、阿尔及利亚及突尼斯边境 4 条、突尼斯国内 1 条、达喀尔至圣路易 1 条，阿尔及利亚、突尼斯、危地马拉、萨尔瓦多、厄瓜多尔、波多黎各、德属西南非洲、塞内加尔、法属西非内陆领地、厄立特里亚、英属东非里程各计一个对象。名称为贝专纳兰保护地、达荷美及属地、西属撒哈拉海岸、拉希德酋长国，分别对应三条国家备用身份和一条地图区备用身份，未加线路 |

### 2026 年 12 月 27 日暂停位置

上列数字截至 B114。四领域均未完成，未测试、未验收。B115 尚在查证菲律宾 840 的战时铁路，未改两张里程表，未计入上表。下次获准接续时先追 1899 年 11 月至 1900 年初马尼拉至达古潘逐段修复、军运和民运的首末站。美军 [1900 年 8 月电文](https://archive.org/details/annualreports02unkngoog/page/n94/mode/1up) 述 122 英里线路遇袭情况，不足以证明元旦全线通车。[北吕宋军需报告印171](https://archive.org/details/reportmilitaryg01deptgoog/page/171/mode/1up) 另述 1900 年 8 月 15 日打拉河断线，以舟摆渡，约 9 月下旬建木墩桥。此为年内事件，不能倒推元旦。1902 年 121.79 英里约 196 公里仍为参考，马拉邦蒸汽街车分列。菲律宾普查卷四印446起另有各省 1903 年工价，农业现金工资和分成须区分。

其后续查鲁卜哈利 7444、7447、6678、6679 地块的独立范围及水源，保留原市场索引。继续逐地辨认 330 区未决证据，另汇总有数量却因存档基底或统计单位未能接入的资料，穿插各地矿业实产、企业、铁路零值及共用市场参数。现有候选未经正式接入，不得按记录行数折算完成量。

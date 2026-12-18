# Build 494 底层数据与物流节点重构实施方案

**状态：实施清单，不是已发布的游戏补丁。** 场景日 1900-01-01；父提交 [4469f19：全量体检](../audits/1900_gameplay_data_audit.md)。所有旧存量、余额、完工天数沿用该审计的有名底账；“目标”“候选”“停用”是新设计。没有改业务、运行 Cargo、运行模拟或动正式 EXE。

|交付指标|旧版/实际依据|494 方案与边界|
|---|---|---|
|物流|331 个库存/汇总市场（180 个城市市场、151 个汇总账）|不动原账。按经济辖域+城市合并别名、补真实城市后，369 个**规划节点**：一级 72、二级 249、三级 48；不把 369 当成已通车站数|
|最长近站|布尔日→巴黎 197.2 km|改本站 1.33 km；原 42 行中拟用同城站的最大直线距离 2.10 km（枫丹白露—Avon），不是道路里程，也不是新版本回放。规则上限 ≤5 km，超限须有真实分段|
|信用|45 个有券，30 个 AAA|英国、法国、德国 AAA；美国 AA+；俄 AA；日 A；奥匈 A+（平价非无限承兑）；清统一金券 NR、地方银票另账|
|生产|138 缺第一批；489 的 90 天自然运行中 80 家未完工|29 修接驳、12 直连订货、51 追溯迟到供应、9 条件迁址、36 核上游/待投产、1 历史厂定点修；没有把这 138 家一律写成破产|
|本金|348/503 自有可用金不足一周工资；其中 72 家自有余额 0|保 7 日**实际付款能力**，不是给 348 家发钱；有实付委托的 0 余额厂不重补；资金和首批原料分别过闸|

### 用哪份数据复核

- [固定版本的源数据目录](https://github.com/ryoumiyahayato/wwo/tree/08af024454eb06a3579b51eab3c8bae3aae6f789/data)：`historical_transport_network_1900/{named_rail,international_rail,gateway_positions,transport_compact,network_geometry,map_identities,river_hub_bindings}.json`，`world_map/{cities,ports,road_segments,shipping_routes,shipping_geometry}.json`，`world_map/historical/{government_offices_1900,political_units_1900}.json`，`historical_world_economy_1900/countries_compact.json`。245 条具名铁路＋1 条跨境行、172 个海运目录项、16 个河网走廊；目录存在≠当天能签足额舱位。
- 精确输入：489 `opening.json` SHA-256 `070634600f3e1f3ea7a23807d7f1b39e958493f5ef16a9fabcee4c87a5dfb31d`；`on/plants.tsv` `027b945fa79b988a72121242a965be14cf5eaf3cf2cce1b2fb1b7641421ff861`；正式区域目录 `5fb81a9710b480596067cc157548f8f97ced9265bb16b467c1cbc0e9e52fa809`；493 D0 准备金抽取 `e4dcca6e594c74cba09950c498a90e405240106a9aa57c5eb6c1cef2863f5051`。覆盖率是模拟价值，非历史金属重量。D90 是 489 实测，不是 494 验收。
- 查表：节点账清单按 `market:` 后缀；厂表按 `firm:` 后缀；表里的市名与规格 ID 不改原主键。文中“无证”是数据缺口，不等于 1900 年真实没有铁路、银票或供货。

## 1. 用城市当节点，不用汇总钱包当站台

**实现契约。** `city_node(economic_scope,city_key,tier,display_anchor,source,date_from,date_to)`；`physical_terminal(city_key,kind,lon,lat,admin_id,source,validity)`；`market_city_binding(market_id,city_key,role)`；`leg(from_terminal,to_terminal,mode,geometry_ref,minutes,cash_cost,capacity,operator,validity,source)`。三级只描述服务范围，不是交易跳数；不加第四级。首都/多区域核心为一级；煤铁、人口集中区、区域贸易港、多线交汇点为二级；单腹地地方集散为三级。归属是情景表，不按今天人口自动重排。允许同国多个一级、同城多站、同一站服务多本账，绝不重复库存。

- 本地接驳：场景经纬顺序 `[lon,lat]`，WGS84 大圆半径 6371.0088 km；城市/显示点/同城终端任两点应在一格尺度内，**先按距离验 ≤5000 米，再用正式 5×5 km 索引核格号、邻格和线段**。同格对角可超 5 km；跨格近点未必错。超距真码头、机场以外的历史车站不可拖拽进城：保留实体，补可收费/耗时/限容量的街路、驳船、进港腿；不能证明则暂不开边。海/铁路干线可远大于 5 km。
- 汇总账只记录负责城市，不赋货物从全国瞬移到该城的能力。未能定位每笔存货的原产/收货物理节点时标 `UNLOCATED`，不得报价发运。地区中心/港口不是机关所在国、地方实际主权或吞并的证明。三个目录单位 `cshapes_gw_552,5518,5519`（三者均用完整前缀）有效记录始于 1900-01-29，开局只保留旧账映射，须有 1 月 1 日前身与存货承接凭证才启用实体。
- 大国规划分布见下表。二级不凭国力指标均匀撒点：英国覆盖纺织、钢铁、威尔士煤运、苏格兰与爱尔兰；德国分莱茵—鲁尔、中德、萨克森、西里西亚、北海/波罗的海；美国分东北、五大湖、密西西比内河、西部铁路/太平洋；俄国保留欧洲核心与西伯利亚**分段**，不能在 1900 年凭“西伯利亚大铁路”自动直通；清依长江、沿海、北方已通铁路，不添加京汉或全线津浦。新增物理节点不新建货币、商品或国家市场。

|经济单位|一级|二级|三级|一级（规划）|二级（规划）|
|---|---|---|---|---|---|
|英|3|20|1|london、liverpool、glasgow|manchester、birmingham、edinburgh、newcastle、york、bristol、southampton、brighton、leeds、sheffield、cardiff、belfast、dublin、hull、bradford、nottingham、leicester、aberdeen、dundee、swansea|
|法|3|19|36|paris、lyon、marseille|lille、bordeaux、rouen、nantes、reims、toulouse、le_havre、saint_etienne、toulon、nancy、nice、tours、le_mans、orleans、bourges、amiens、caen、brest、dunkirk|
|德|3|22|0|berlin、hamburg、cologne|leipzig、munich、bremen、breslau、chemnitz、dortmund、dresden、dusseldorf、hanover、karlsruhe、kiel、magdeburg、mannheim、nuremberg、stettin、stuttgart、frankfurt、aachen、braunschweig、halle、mainz、ulm|
|美|5|22|0|washington、new_york、chicago、philadelphia、san_francisco|boston、baltimore、buffalo、detroit、new_orleans、st_louis、denver、omaha、sacramento、memphis、pittsburgh、cleveland、kansas_city、los_angeles、houston、albany、rochester、san_antonio、toledo、oakland、salt_lake_city、ogden|
|俄|4|17|0|st_petersburg、moscow、odessa、warsaw|irkutsk、kazan、nizhny_novgorod、omsk、riga、samara、astrakhan、vladivostok、chelyabinsk、krasnoyarsk、kurgan、novonikolayevsk、ufa、vilna、khabarovsk、samarkand、nikolsk_ussuriysky|
|清|4|18|0|beijing、shanghai、hankou、guangzhou|tianjin、nanjing、baoding、tangshan、shanhaiguan、chongqing、yingkou、yantai、zhenjiang、ningbo、fuzhou、xiamen、shantou、jiujiang、wuhu、yichang、wenzhou、wuzhou|
|日|2|6|0|tokyo、osaka|yokohama、kobe、nagoya、kyoto、hiroshima、nagasaki|
|奥匈|2|2|0|vienna、budapest|prague、trieste|

### 1.1 三层表如何取用
城市按经济辖域内的稳定历史城市别名去重。例如两个 Rosario 市场不删账，只共用一个城市；纽约州 Albany ≠ 西澳 Albany。列中的坐标是**城市参考点**，不是通过测绘的货台。GN 为[GeoNames 聚落数据](https://download.geonames.org/export/dump/)（CC BY 4.0，本方案只用于找城，不为历史日期背书）；地方史/时代名称修正候选须史证通过：Sitka 不照搬后来的 Juneau；达累斯萨拉姆不照搬 Dodoma；Zomba 不照搬 Lilongwe；摩洛哥选 Fez 商贸城而非推定唯一常驻王廷；不丹冬季选 Punakha；Bechuanaland 选辖域内 Francistown 作商业节点，不把境外行政机关 Mafeking 偷换为国内仓。少数旧拼写、新旧港名对应不构成改变主权。

按去重节点，**243** 个有至少一条仓库具名边（E；不等于已验证供货），**68** 个为具名历史线路/需核日期的候选（H），**58** 个尚无可独立指认的实体运输腿（U，不当作全球已互通）。这些未开通项完整列在附表，不用一条虚构国道消灭孤岛。候选运输程序只能读取 E 或通过来源、时刻、运价、容量、位置四项复验后的 H；U 保留非发运仓。汇总节点的同名城市经纬不能当作已有集货路线。

**路由口径。** 登记已有具名铁路（含 Chiasso 跨境行）、海运目录/非纯标牌海运、按河段归属绑定的内河；城间使用正反可服务方向、段时段价和有效期，不以节点端点连线冒充里程；`network_geometry` 的线路折点是概化几何而非勘测轨迹。地区道路需有具体端点、图形或同时代资料和参数。没有本国海港的陆国可沿核定国际铁路过境，不能默造海岸。刚果急流、未定位三角洲等已排除的水段继续断开。巴拿马运河、巴黎奥赛车站不得在本日启用。

**证据键。** FR98：[法国公共工程部铁路图（1896）](https://catalogue.bnf.fr/ark:/12148/cb40688719f)、[1898 铁路里程图](https://catalogue.bnf.fr/ark:/12148/cb40688720n)、[法国国家铁路站点数据](https://ressources.data.sncf.com/explore/dataset/liste-des-gares/information/)。GB99：[英国国家铁路博物馆收藏的 1899 年 5 月 Bradshaw 时刻表目录](https://www.railwaymuseum.org.uk/sites/default/files/2022-02/2022-01-20%20Timetables%20list.pdf#page=411)，英国增补是候选走廊，不代表单趟货班；Dublin–Liverpool 跨海，不画铁路。C99：[海关 1899 贸易册](https://books.google.com/books/about/Returns_of_Trade_and_Trade_Reports.html?id=QzBBAQAAMAAJ)与[海关季报馆藏](https://east.library.utoronto.ca/eal-news/new-resource-chinese-maritime-customs-service-customs%E2%80%99-gazette-1869-1924)，证明通商城市与沿江/沿海体系，不据此假称每对所列港已有直航。宜昌以上须另证可用季节、船型与转运；梧州走西江，不能连成沿海火车。

## 2. 银行券：先决定是什么票，再算国家能否担保

**发行权与评级对象分开。** 大类①有可识别的本国发行制度：K 国际核心、G 正常金平价结算、Q 过渡/平价管理、P 本国纸币但不承诺即时兑金；共 20 个登记主体。大类②不以现有“政府国库”作为统一国际签票人：L 地区/特许/多发行人或外币结算、M 以金属等流通；共 25 个。②不是按国力剥夺发券权：瑞士州行、瑞典/挪威两套银行、奥斯曼/波斯特许行、清商行保留真实债务人；银本位绝不自动翻译成英镑挂钩。小国只有找到法定平价、兑付契约、准备资产、有效日才可用 `anchor_currency_id`；没有就留空。票据所有人、发行组织、准许区域、标的、兑换单位、有效期、证据页须单独建档，不能只设 ISO 国家开关。

**双维评分（游戏设计，不是 1900 年的历史评级或实物准备金）。**
1. `H=floor(10000*gold/notes)`（bp，不含白银）。强度 `Y=population_value*gdp_pc_value/10^9`（仓库输入的十亿估算购买力单位，不是当年美元），`I=industrial_capacity_index`。不使用人口置信度再去惩罚低资料国；置信度另行展示。强度 S3：Y≥100 且 I≥40；否则 S2：Y≥70 或 (Y≥45 且 I≥25)；否则 S1：Y≥15 或 I≥30；其余 S0。表内 Y 仅显示两位；判档前不舍入。不按国名硬编码，制度键有起止日，强度随数据变。
2. 正常状态且财政信用 ≥9500 bp，H≥6500，通过资格 G 的经济保底（S0…S3）= BBB、A、AA、AA+；Y<5 再封顶 BBB。K 在这张表基础上仅 S3 且经同期外汇网络认定“关键货币”升到 AAA。Q 以同向**情景金覆盖压力指标**评价管理能力，沿用 G 的分数并封顶 A+，不写承诺即期兑金。美金虽达到 S3，1900 国际使用并非英镑，故 AA+；俄是大经济体但工业指数 20，得 AA。日本外汇报价稀薄，但已设日银与金本位，国内发行权不随外汇排名消失。
3. 档序低→高 C/B/BBB/A/A+/AA/AA+/AAA。K/G/Q 基准仅在 H≥6500、财政≥9500 且无压力时生效。H∈[5000,6500) 降一档；[4000,5000) 封顶 BBB；[2500,4000) 封顶 B；低于 2500 先走现版挤兑检查、非停兑也封顶 C。财政在 [9000,9500) 再降一档，[7500,9000) 封顶 B，<7500 或严重逾期封顶 C，危机/违约规则优先且不能获保底。有压力标记即禁止上调、最高 B。覆盖、财政、制度封顶取最弱项。
4. P 为本国纸币游戏信用观察档 B*（**不承诺金兑付、禁止按金券报价**）；无有效财政信用或实质违约仅可 C*/违约。L/M 的全国金券为 NR、不新增这种券；按已核当地银行、币制、银库存/明确兑价及其负债另评级，无逐券分母不得把表中银+金混算，也不给地方券一张虚假的 B。10 个无券库继续“未发行”，既非 NR 亦非 C。所有标签与经确认的交易价分离：本次不把 492 的报价函数换档，不重新定价已冻结的订单。
5. 升档需连续 30 个正常结算日越过门槛再加 200 bp 缓冲；降档遇违约/停兑当日生效，否则连续 7 日低于门槛；D0 按本表直接初始化。6500、5000、4000、2500 各测正负 1 bp。原挤兑黄金 <25%、战时财政压力另看金银合计 <25% 且附带原条件、恢复黄金 ≥40% 且危机原因消失不变。先保全金银券面的逐笔合计，禁止用重评级偷偷兑换或印钞。

**迁移合同。** 已流通的旧票是持票人资产，不能因 NR 被抹零。存量原币原账冻结新增发行，保留原债务与关联准备金，在同币种、同持有人、同数量、经核准的承接契约上逐笔置换；差额记录负债，不以主权名号调拨别家黄金。新开局切换与现有存档迁移分开。对银票应另设银本位风控；不能擅自套用本段旧金券危机规则到另一债务人。

**45 个有券主体。** 金/银/券=模拟价值最小单位。K/G/Q 仅 13 个有外部制度级游戏信用；7 个 P 是国内观察，余 25 个不赋全国金券评级。实际建议分布：AAA 3；AA+ 1；AA 1；A+ 1；A 5；NR 25；B* 7；BBB 2。10 个无券库：哥斯达黎加共和国、多米尼加共和国、厄瓜多尔共和国、萨尔瓦多共和国、洪都拉斯共和国、不丹王国、尼加拉瓜共和国、黑山公国、马斯喀特和阿曼苏丹国、桑给巴尔苏丹国。

|发行库键|主体|制度|金/银/券|金覆盖|Y / I / 强度|492 → 494|1900 开局制度注记或待证项|
|---|---|---|---|---|---|---|---|
|british_isles_1900|大不列颠及爱尔兰联合王国|K|5452/1362/7904|68.97%|191.32 / 71 / 3|B → AAA|英镑；英格兰银行及获准地方发行行，英格兰银行为基准，不把英国所有银行熔为一行。FX 100|
|country_fra|法兰西第三共和国|K|3798/949/4936|76.94%|133.32 / 45 / 3|A → AAA|法郎；法兰西银行；跛行复本位、金平价而非排除银币。FX 100|
|german_empire|德意志帝国|K|5234/1308/6738|77.67%|183.65 / 59 / 3|A → AAA|马克；帝国银行与尚存获准邦行，非垄断模板。FX 95|
|united_states_1900|美利坚合众国|G|10762/2690/16142|66.67%|377.17 / 85 / 3|B → AA+|美元；财政部/国民银行券制，不是联储。事实金平价；法定金本位 3 月 14 日才通过。FX 27|
|russian_empire|俄罗斯帝国|G|4261/1064/4366|97.59%|162.46 / 20 / 2|AAA → AA|金卢布；1897 改制，国家银行为主。FX 38|
|austria_hungary|奥匈帝国|Q|3084/770/3622|85.14%|108.22 / 31 / 2|A → A+|克朗；1892 立法、1896 起维持金平价，未承诺普遍法定金兑付|
|empire_of_japan|大日本帝国|G|1496/374/1533|97.58%|52.82 / 15 / 1|AAA → A|日元；日本银行，1897 转金。FX 0 不等于没有国内发券权|
|qing_empire|大清帝国|L|6560/1639/6313|103.91%|280.44 / 8 / 2|AAA → NR|两、元、银铜并行；通商银行等地方/商行券。无统一国家黄金券，保留经核发行地、持票人和兑付资产|
|argentina_1900|阿根廷共和国|Q|497/124/670|74.17%|17.57 / 46 / 1|B → A|1899 兑换法/兑换局；纸比索与金比索不可 1:1，财政制度不等于 D0 库存已到账|
|bolivia_1900|玻利维亚共和国|L|42/10/42|100.00%|1.86 / 12 / 0|AAA → NR|银玻利维亚诺；保留授权银行券候选，不造国家黄金券|
|brazil_1900|巴西合众国|P|534/133/540|98.88%|18.87 / 14 / 1|AAA → B*|米尔雷斯及纸币；不能把 1906 兑换机构提前|
|chile_1900|智利共和国|P|194/48/227|85.46%|6.94 / 30 / 1|A → B*|比索；1898 年恢复纸币，不套用法定金币面额当即期兑金|
|congo_free_state|刚果自由邦|L|96/23/89|107.86%|4.74 / 5 / 0|AAA → NR|刚果法郎金属/关联支付；不把 1909 才设的刚果银行提前，旧票另验|
|emirate_of_afghanistan|阿富汗酋长国|M|66/16/62|106.45%|2.90 / 7 / 0|AAA → NR|卢比金银币；不设 1900 全国政府纸券，旧负债单列|
|ethiopian_empire|埃塞俄比亚帝国|M|152/38/144|105.55%|6.71 / 6 / 0|AAA → NR|塔勒等金属；阿比西尼亚银行 1915 才有流通钞|
|grand_duchy_of_luxembourg|卢森堡大公国|L|16/3/19|84.21%|0.81 / 41 / 1|A → NR|本地授权发券与跨境币并行，不冒称无发券权；区分 BIL 与未成立的央行|
|guatemala_1900|危地马拉共和国|L|3/0/2|150.00%|1.08 / 1 / 0|AAA → NR|多家银行本地票与银币；具体面额、兑换协议待核|
|haiti_1900|海地共和国|L|2/0/1|200.00%|0.85 / 1 / 0|AAA → NR|海地银行/古德；须分特许行与国家库，日兑付待核|
|kingdom_of_belgium|比利时王国|G|684/170/905|75.58%|24.17 / 49 / 1|A → A|比利时法郎；国家银行自 1851 发券；拉丁货币同盟只规定铸币，不消灭本国纸券|
|kingdom_of_denmark|丹麦王国|G|221/55/281|78.64%|7.92 / 38 / 1|A → A|丹麦克朗；国家银行；斯堪的纳维亚货币同盟不等于共用一间发行行|
|kingdom_of_greece|希腊王国|P|99/24/105|94.28%|3.99 / 21 / 0|AAA → B*|德拉克马；国民银行纸券；1898 国际财政管制，不能把 1910 金汇兑倒填|
|kingdom_of_italy|意大利王国|P|1653/412/1817|90.97%|58.13 / 23 / 1|AAA → B*|里拉；意大利银行及并存授权行，恢复事实金平价晚于开局|
|kingdom_of_nepal|尼泊尔王国|M|70/17/66|106.06%|3.13 / 6 / 0|AAA → NR|卢比等金属；1945 才有尼泊尔政府正规纸币|
|kingdom_of_netherlands|尼德兰王国|G|558/139/752|74.20%|19.72 / 47 / 1|B → A|荷兰盾；荷兰银行；金银币并存、事实金平价，不是伦敦代发|
|kingdom_of_portugal|葡萄牙王国|P|236/58/246|95.93%|8.44 / 18 / 0|AAA → B*|米尔雷斯；葡萄牙银行，1891 之后不能按法定铸币表认定实际兑金|
|kingdom_of_romania|罗马尼亚王国|G|201/50/205|98.04%|7.20 / 15 / 0|AAA → BBB|列伊；罗马尼亚国家银行，1890 改金，区域券种|
|kingdom_of_serbia|塞尔维亚王国|L|66/16/66|100.00%|2.72 / 13 / 0|AAA → NR|第纳尔与金/银支付券需分层；不把以银兑付的本地券变成国家金券|
|kingdom_of_siam|暹罗王国|L|149/36/146|102.05%|6.56 / 10 / 0|AAA → NR|铢、银币、商业行票；政府现代钞 1902 启用，不删除此前商业票据|
|kingdom_of_spain|西班牙王国|P|947/236/1041|90.97%|33.37 / 25 / 1|AAA → B*|比塞塔；西班牙银行本国发券，不能把实际流通纸币当可随时兑金|
|korean_empire|大韩帝国|L|338/84/331|102.11%|14.52 / 9 / 0|AAA → NR|本地金属钱制及外币；第一银行后来的列岛外发行不可提前套全国|
|mexican_republic|墨西哥合众国|L|579/144/607|95.38%|20.49 / 18 / 1|AAA → NR|银比索；按州/银行与发行许可处理，1905 年改革不倒填|
|moroccan_sultanate|摩洛哥苏丹国|M|81/20/78|103.84%|3.54 / 9 / 0|AAA → NR|哈桑尼银币及外国币；不提前载入 1907 摩洛哥国家银行|
|orange_free_state|奥兰治自由邦|L|14/3/14|100.00%|0.70 / 18 / 0|AAA → NR|战时本地支付与金镑分列；保留财政票债权，禁止当和平可兑强币|
|ottoman_empire|奥斯曼帝国|L|653/163/644|101.39%|28.10 / 12 / 1|AAA → NR|奥斯曼镑与多币；特许奥斯曼银行保有实际发行权，不构造帝国政府万能券|
|paraguay_1900|巴拉圭共和国|L|7/1/6|116.66%|0.45 / 11 / 0|AAA → NR|纸比索及区域结算；具体可兑资产、发行实体未核，不推定外币挂钩|
|persia_qajar|卡扎尔波斯|L|178/44/173|102.89%|7.68 / 9 / 0|AAA → NR|银克朗；帝国波斯银行特许地方发行，不等于波斯国库黄金信用|
|peru_1900|秘鲁共和国|L|108/26/111|97.29%|4.68 / 16 / 0|AAA → NR|索尔与金镑改革过渡；1897–1901 的币制与具体券权分开，不补未来央行|
|principality_of_bulgaria|保加利亚公国|L|102/25/102|100.00%|4.09 / 14 / 0|AAA → NR|1899-11-13 金券兑金暂停，另核兑银券；不能给旧金券正常评级|
|republic_of_colombia_1900|哥伦比亚共和国|P|112/28/114|98.24%|4.95 / 14 / 0|AAA → B*|纸比索/战时纸币；千日战争期间按实际发行批次登记，不由名义金银比保证|
|republic_of_liberia|利比里亚共和国|L|4/0/3|133.33%|0.30 / 7 / 0|AAA → NR|美元/外币及本地旧财政票待核，不能由 3 单位券面推导顶级国际信用|
|south_african_republic|南非共和国|L|92/22/114|80.70%|4.19 / 32 / 1|A → NR|战争期南非共和国；金矿非兑现库，实际国家银行票权按记名/战争状态补核|
|sweden_norway_union|瑞典—挪威联合王国|L|580/144/709|81.80%|20.48 / 32 / 1|A → NR|瑞典与挪威本国各有银行/券；硬币同盟与纸券受理协议不能合成单一政府发券行|
|swiss_confederation|瑞士联邦|L|369/92/507|72.78%|13.20 / 46 / 1|B → NR|州行/获准私行保留，瑞士国家银行 1907 开业；州际券≠无纸币|
|uruguay_1900|乌拉圭东岸共和国|G|60/14/74|81.08%|2.72 / 38 / 1|A → BBB|金比索；乌拉圭共和国银行等本国票制；小规模不等于无权发行|
|venezuela_1900|委内瑞拉合众国|L|52/12/52|100.00%|2.34 / 14 / 0|AAA → NR|玻利瓦尔金银单位与获准商行券；外部金兑付未证实|

**货币证据如何读。** [美国铸币局 1900 年报告，“1900-01-01 外国硬币价值”，印页 304–305](https://fraser.stlouisfed.org/files/docs/publications/treasar/pages/59129_1900-1904.pdf#page=106)是当日硬币单位/法定标准，不证明某日某银行兑付了黄金。[Flandreau–Jobst 表 5](https://www.stats.ox.ac.uk/~snijders/FlandreauJobst2005.pdf#page=20)及[附表 1](https://www.stats.ox.ac.uk/~snijders/FlandreauJobst2005.pdf#page=25)支持英、法、德关键层，美国、俄国次层；相应 100/100/95/27/38，日、清为 0。该列是外汇报价网络指标，**不是黄金储备、成交额或债券信用分**。美国见[联储货币史](https://www.federalreservehistory.org/essays/cash-services)，俄日改革见[日本银行货币博物馆](https://www.imes.boj.or.jp/cm/english/history/content/)，奥匈见[BIS 货币制度史](https://www.bis.org/ifc/hmfs/hmfs_at.pdf#page=8)，清见[1897 通商银行资料](https://www.icbc.com.cn/SiteCollectionDocuments/ICBC/Resources/ICBC/grjr/download/2014/sryh_09.pdf#page=28)。
同一铸币集团不等于同一纸券：[比利时国家银行](https://www.nbb.be/en/banknotes-and-coins/history-euro-and-belgian-franc/brief-history-belgian-franc/1830-1914)、[瑞士国家银行](https://www.snb.ch/en/snb-explained/history)；[阿根廷 1899 法令及兑换局实际准备](https://www.nber.org/system/files/chapters/c8834/c8834.pdf#page=22)、[当时停止实兑与恢复时间的联储历史研究](https://fraser.stlouisfed.org/files/docs/historical/ny_publications/monetary_policy_1880-1914_195910.pdf#page=16)、[希腊央行：1898 财政管制](https://www.bankofgreece.gr/Publications/The_History_of_the_Bank_of_Greece_1928_to_2008.pdf#page=81)、[保加利亚 1899 兑金暂停](https://www.bankofalbania.org/rc/doc/v_bulgaria_1_15410.pdf#page=3)。后发国家不凭今天央行倒填：[暹罗银行券演变](https://www.bot.or.th/en/our-roles/banknotes/History-and-Series-of-Banknote-And-Commemorative/banknote-evolution.html)、[埃塞纸币始于 1915](https://nbe.gov.et/about-us/bank-notes/)、[尼泊尔首次政府正规纸币 1945](https://www.nrb.org.np/contents/uploads/2020/11/Special_Publications-Sixty_Years_Of_Nepal_Rastra_Bank-new.pdf#page=186)。个别小国本地票的许可证、实际兑率和发行量仍须补原始章程/当日账册；上表的“国内另核”是可执行禁入规则，不是声称发行权不存在。

## 3. 生产：首批可达与七天流动资金分别验

**分母。** 503 个在册厂中，138 家“厂存＋本地已观测货架”都不足一批，137 自动生成，1 历史厂。缺口按毫单位计：`max(0,lot_milli - stock_milli - floor(local_shelf*1000))`，不能把同一货架分给多家。直连单个实测货架够量 30 家，108 家未找到；后者 61 家仍有未采样货架、47 家已见量不足或无候选。不等于储量为零或全球缺货。历史 489 的 138 家首日完工均 0；其中 58 家后续曾完工。80 家 90 天未完工要优先核，但不能以“90 天未产”倒推仅由缺料造成。

|原料|缺一批厂|其中 90 天零完工|
|---|---|---|
|wheat|35|29|
|raw_cotton|39|9|
|oilseeds|39|24|
|wool|24|18|
|jute|1|0|

**分派顺序固定：H → R → D → T → M → U。** 一厂只记第一动作；工资压力、D90、负边际、未知货架都是正交标志。按旧接驳优先于直连，因此 D 仅 12 家，绝非与“直连已知供应 30 家”矛盾。M 只给自动厂：同国另一个拟二级物理市场有同配方、D1 实际完工的对照厂；按 D90 完工天数降序、再按市场键排序。如此找到的不是多余库存；须验证未被原厂、居民或其他拟迁厂占用的**新增**净余量。不同省农产或矿产不通过跨国/跨省复制来“补齐”。

|动作|首派原因|家数|其中 D90=0|其中现金不足 7 日|其中已见直连够料|
|---|---|---|---|---|---|
|R|先修城市接驳|29|27|0|18|
|D|直连签首批实物|12|8|11|12|
|T|从后来到账倒查首批供应|51|0|32|0|
|M|二级城有同配方实绩，优先评估迁址|9|9|6|0|
|U|无已证第一批，核上游/待投产|36|36|14|0|
|H|历史厂定点修|1|0|1|0|

- **R**：使用附表 B 的本城站和历史走廊替代旧“免费搭邻城”，再查到站时间、首批、运输单、运价。布尔日先对 Vierzon/Orléans 干线，不能把巴黎全城粮直接搬来；即使修路，面粉替代边际仍可能为负。
- **D**：按 `supplier_center,good,free_stock_milli,earliest_slot,delivered_cost` 枚举旧审计已证货架；只锁一笔真实卖方实物，核本地货架可买部分、整批运力、现金、交期及优先需求，再转 `ready`。表给实际足量候选数；原导出没有唯一 D0 成交卖方，不伪造卖方 ID。
- **T**：查观察期第一张成功生产单，逆查采购、来源、运输及到账，记录可达天数。若 1900 开局已存在相同货主/可预约班次，按承诺日排产；若后续才生产出上游或才获付款授权，首日为 `awaiting_inputs`，禁止提前记货。
- **M**：附表逐行给实际对照厂与二级城。只能在正式开局种子生成前改自动厂**候选**地址，带原劳动池、所在组织、工资、仓点、货币逐项复核；不能移动已营业历史厂，不能让迁入厂吃掉同配方原厂库存。没有额外足量供给则退 U。
- **U**：优先核本国同原料上游（棉作/轧棉→纺织、羊毛集货→毛纺、油籽→油榨、可售小麦→面粉）；依期初真实农业、当地消费/种用/订单扣除后的可售余量与最便宜合规路径。找不到真实路径则只登记项目、没有工资承诺或生产占位，不预置虚拟农场或一堆料。
- **H**：`peruvian_corporation` 保留利马原址。黄麻一批需 60、厂存 0、本地仅 52，缺 8 毫；自有现款 0 不等于无工资支付人。优先用既有港路实订黄麻和委托本厂首班，不为了 8 毫虚构秘鲁黄麻产地。

**通用首批闸门。** 收集所有首班配方输入；先扣本厂可用存货（已付款待入账与已在库同物料不得双记），按每个上游货架扣在途预占、主粮保护、同日优先订单；验证许可证、换装、容量、交期、到厂运价税费后一次预占所有不足料。再验劳动、工资付款人、真实终端订单和交货净收入。任一失败全部释放同批预占，以 `NO_MATERIAL/NO_PATH/NO_CAPACITY/NO_PAYER/NO_DEMAND/NEGATIVE_MARGIN` 等**首个**故障码保留项目，次因另记；不能把钱、铁路线、首批原料互作替代。原 24 家 D0 粗算边际非正应单独复报；其余 365 家未触发静态物理硬缺也要跑同一抢货/预算试验。产出前不计成品回款。

### 3.1 工资与首批钱从哪里来

348/503 的 `available < 7×日工资`，72 家恰为 0；零余额中 **63** 家 D1 实际完工，说明开局有实付委托。138 家缺料者中有 64 家同时缺七日自有工资。全 348 行单算自有金距离名义七日工资的正差合计 **23,671,819 模拟最小单位**，仅为压力上界，不是注资额度。

1. 每厂取 `W7=7×round(daily_capacity×wages_per_batch)`（已含排班，不重复乘 shifts）。设 `F7` 为未来 7 日已排定的其他刚性现金支出（运费、关税、许可等逐项留票），`M1` 为首批**仍须付款**的物料；已付款、已入库、采购委托覆盖的同笔货不重复进入。若班次缩减则同步缩排产并显示名义与已担保两列，不通过削工资断言。
2. 按用途与到期日建七日台账。工资已付款不再进应付；将同币种、已清算的企业可用金和**用途匹配、真实且唯一冻结**的代付凭证按到期日对债项一对一核销。不能拿原料专用额度当工资，不能加总企业账户与该账户内部预算视图。每一时点检查累计缺口；即使七日末够、第一天现金不到也不得开班。
3. `G = Σ 到期尚未覆盖的应付`，先从同法人未冻结实有金按优先级锁定；若不足，只用已存在且获授权的资本订金、合法转拨或有放款方真实余额的贷款，用两侧分录同时入账，同一笔资金只能认领一次。来源须附 `payer/payee/currency/voucher/amount/due/obligation/source_document`。历史可考资本额只是资助**上限**，没有真实出资者不必硬凑；农业/居民主粮、兄弟厂和税款冻结不得借用。禁止从银行储备/国家发行行无偿划钱。
4. 以“该到期日前已获保证”为开局状态：`ready` 七日工资+首批到料与运费均担保；`awaiting_capital` 可付几天显示几天、不自动借新款；`awaiting_delivery` 买妥尚未到货；`planned` 无可执行来源。零自有现金而有薪资委托的伯利恒钢厂：七日名义工资 9,114；首批库存原已付，不因自有金 0 再给 9,114。孟买染织厂旧中心为 Allahabad，先修本地劳动/厂址，不因缺钱把它迁去别国。
5. 迁移先影子对账再换账。新旧开局每币种总现金、总金银、券面、工资应付与冻结保证不变，任何新增实付分别能回溯到唯一出资账户的等额减少。后续业务验收留给实施分支：D1/7/30/90 生产与订单失败原因、90/90 天现金差 0 与无锚增量 0、WWOB 连续 30 对 15+15；不改断言用例，不把本说明称为已经通过的回归。

## 4. 合入顺序与否决条件

1. **先 IDs 后钱。** 以不可变市场/政体/货主/厂 ID 连表；分开 city、terminal、office_seat、admin 和 stock_owner；给老存档建立有日期与明确前身的别名账。阶段交付是附表 A/B/C 的逐行导入差分，现存市场 331、不丢或新增存量。
2. **先核路再激活工厂。** 删“最近站即免费可运”，按具名端点和真实可售份额调度；当日图逐连通分量输出城市数、可开边、孤立理由、可转运海/河/铁路以及禁运。缺端点或线路当日未营业应当红灯。D0 一格上限、9 城超距、41 条旧长接驳、1 条同名归并、3 个晚于场景日的政体记录分别验正反例。带有货量的旧国家账不许直接挂到首都仓。规划中心可保留、不能伪装已通。
3. **发行人迁移单独一次。** 逐权利人记录旧券面、原金银、承接义务、余额；对照 45 个非零库、10 个空库，确认新评级外观不改变 492 原价、原券面和挤兑触发。禁止按国名 if/else、为保 AAA 改金库、以国家信用覆盖停兑。
4. **开局工厂全量签收。** 503 份出具 `firm/site/market/terminal/recipe/good/locked_stock/supplier/route/eta/wage_payer/available/locked/due_date/status/first_failure`；输出各原因与交叉数，一厂一次，不把同一担保或库存给第二家。138+365=503，80+58=138，72+276=348。换顺序重放首批申请不得改变部门存量和已锁总额；不能通过弱化断言、混币或隐性提款收口。
5. **文档门禁已核，游戏门禁未跑。** 本次只统计、检索、生成文档；未来实施在独立变更里证明模拟、存档和吞吐。未核的 1900 站台、官署建筑点、真实签单、未采样货架以及所需运费/运能一律为缺数据，而不是 0、免费或无限。本规格可先实施守卫和明确坐标修正，待证行不随其余行自动启用。

## 附表 A｜331 本账逐行归属（无隐含第 332 个市场）

完整物理键为 `city:<经济辖域>/<城市>`；“汇”是账簿归属，不是新车站。“城”均须满足 5 km 本地边；“同名无独立量距”并非 0 km。线路列为一条可追溯相邻走廊，不表示只可走此一路；H/U 均不授权直接成交。

|市场（省略 market:）|规划城市键|级|角色|旧接驳 km|本地上限 km|城市参考经纬|具名方向/证据或阻断|档|
|---|---|---|---|---|---|---|---|---|
|center:hub:argentina_1900:rosario|argentina_1900/rosario|2|城|同名无独立量距|≤5|-60.66825, -32.94918|campana · rail:ar:campana_rosario|E|
|center:hub:cshapes_gw_590:port_louis|cshapes_gw_590/port_louis|2|城|同名无独立量距|≤5|57.49890, -20.16190|durban · sea:114|E|
|center:hub:dominion_of_canada:halifax|dominion_of_canada/halifax|2|城|同名无独立量距|≤5|-63.57688, 44.64269|liverpool · sea:037|E|
|center:hub:dominion_of_canada:ottawa|dominion_of_canada/ottawa|2|城|同名无独立量距|≤5|-75.69000, 45.42080|montreal · rail:ca:ottawa_montreal|E|
|center:hub:kingdom_of_denmark:copenhagen|kingdom_of_denmark/copenhagen|1|城|同名无独立量距|≤5|12.56700, 55.67700|hamburg · sea:059|E|
|center:hub:kingdom_of_portugal:lisbon|kingdom_of_portugal/lisbon|1|城|同名无独立量距|≤5|-9.13333, 38.71670|rio_de_janeiro · sea:019|E|
|center:hub:kingdom_of_romania:bucharest|kingdom_of_romania/bucharest|1|城|同名无独立量距|≤5|26.10000, 44.43330|无具名实腿；只记账不启运|U|
|center:hub:kingdom_of_spain:madrid|kingdom_of_spain/madrid|1|城|同名无独立量距|≤5|-3.68333, 40.40000|cordoba · rail:es:madrid_cordoba|E|
|center:hub:mexican_republic:mexico_city|mexican_republic/mexico_city|1|城|同名无独立量距|≤5|-99.13860, 19.43420|irapuato · rail:mx:mexico_city_irapuato|E|
|center:hub:mexican_republic:veracruz|mexican_republic/veracruz|2|城|同名无独立量距|≤5|-96.14290, 19.18095|mexico_city · rail:mx:mexico_city_veracruz|E|
|center:hub:republic_of_colombia_1900:bogota|republic_of_colombia_1900/bogota|1|城|同名无独立量距|≤5|-74.08330, 4.60000|无具名实腿；只记账不启运|U|
|center:hub:sultanate_of_zanzibar:zanzibar_city|sultanate_of_zanzibar/zanzibar|1|城|同名无独立量距|≤5|39.19560, -6.16698|bombay · sea:017|E|
|center:hub:swiss_confederation:basel|swiss_confederation/basel|2|城|同名无独立量距|≤5|7.57327, 47.55839|lucerne · rail:ch:lucerne_basel|E|
|center:hub:swiss_confederation:bern|swiss_confederation/bern|1|城|同名无独立量距|≤5|7.46667, 46.91670|无具名实腿；只记账不启运|U|
|center:hub:united_states_1900:baltimore|united_states_1900/baltimore|2|城|同名无独立量距|≤5|-76.61219, 39.29038|washington · rail:us:baltimore_washington|E|
|center:hub:united_states_1900:buffalo|united_states_1900/buffalo|2|城|同名无独立量距|≤5|-78.87837, 42.88645|erie · rail:us:buffalo_erie|E|
|center:hub:united_states_1900:detroit|united_states_1900/detroit|2|城|同名无独立量距|≤5|-83.04575, 42.33143|toledo · rail:us:toledo_detroit|E|
|center:hub:united_states_1900:memphis|united_states_1900/memphis|2|城|同名无独立量距|≤5|-90.04898, 35.14953|st_louis · river:mississippi:1|E|
|center:place:abbeville|country_fra/abbeville|3|城|90.6|≤5|1.83547, 50.10521|amiens · FR98|H|
|center:place:adelaide|cshapes_gw_903/adelaide|2|城|同名无独立量距|≤5|138.59806, -34.93304|serviceton · rail:au:serviceton_adelaide|E|
|center:place:alexandria|khedivate_of_egypt/alexandria|2|城|同名无独立量距|≤5|29.94805, 31.20197|cairo · rail:eg:alexandria_cairo|E|
|center:place:algiers|cshapes_gw_615/algiers|2|城|同名无独立量距|≤5|3.04861, 36.76501|constantine · rail:dz:algiers_constantine|E|
|center:place:allahabad|cshapes_gw_750/allahabad|2|城|同名无独立量距|≤5|81.83806, 25.45694|cawnpore · rail:in:allahabad_cawnpore|E|
|center:place:amiens|country_fra/amiens|2|城|97.3|≤5|2.30000, 49.90000|paris · FR98|H|
|center:place:amsterdam|kingdom_of_netherlands/amsterdam|1|城|同名无独立量距|≤5|4.91469, 52.35191|utrecht · rail:nl:amsterdam_utrecht|E|
|center:place:antwerp|kingdom_of_belgium/antwerp|2|城|同名无独立量距|≤5|4.41307, 51.22232|roosendaal · rail:be:antwerp_roosendaal|E|
|center:place:argentan|country_fra/argentan|3|城|83.9|≤5|-0.02023, 48.74441|dreux · FR98|H|
|center:place:arras|country_fra/arras|3|城|42.2|≤5|2.78186, 50.29301|douai · FR98|H|
|center:place:auxerre|country_fra/auxerre|3|城|148.1|≤5|3.57033, 47.79960|sens · FR98|H|
|center:place:beauvais|country_fra/beauvais|3|城|67.0|≤5|2.08333, 49.43333|paris · FR98|H|
|center:place:beijing|qing_empire/beijing|1|城|同名无独立量距|≤5|116.39420, 39.90172|lugouqiao · rail:cn:beijing_lugouqiao|E|
|center:place:benares|cshapes_gw_750/benares|3|城|同名无独立量距|≤5|82.99809, 25.33194|patna · river:ganges_brahmaputra:2|E|
|center:place:bergen|sweden_norway_union/bergen|3|城|同名无独立量距|≤5|5.32452, 60.39100|无具名实腿；只记账不启运|U|
|center:place:berlin|german_empire/berlin|1|城|同名无独立量距|≤5|13.39960, 52.52376|breslau · rail:de:berlin_breslau|E|
|center:place:bernay|country_fra/bernay|3|城|53.6|≤5|0.59858, 49.08888|lisieux · FR98|H|
|center:place:birmingham|british_isles_1900/birmingham|2|城|同名无独立量距|≤5|-1.92194, 52.47692|liverpool · rail:gb:birmingham_liverpool|E|
|center:place:bloemfontein|orange_free_state/bloemfontein|2|城|同名无独立量距|≤5|26.22991, -29.11999|de_aar · rail:cape:de_aar_bloemfontein|E|
|center:place:blois|country_fra/blois|3|城|159.5|≤5|1.32912, 47.59432|orleans · FR98|H|
|center:place:bombay|cshapes_gw_750/bombay|2|城|同名无独立量距|≤5|72.87584, 19.06841|bhusaval · rail:in:bhusaval_bombay|E|
|center:place:bordeaux|country_fra/bordeaux|2|城|同名无独立量距|≤5|-0.59696, 44.85196|toulouse · rail_bordeaux_toulouse|E|
|center:place:boston|united_states_1900/boston|2|城|同名无独立量距|≤5|-71.07196, 42.33191|liverpool · sea:033|E|
|center:place:bourges|country_fra/bourges|2|城|197.2|≤5|2.40000, 47.08333|orleans · FR98|H|
|center:place:brest|country_fra/brest|2|城|同名无独立量距|≤5|-4.48610, 48.39040|无具名实腿；只记账不启运|U|
|center:place:brussels|kingdom_of_belgium/brussels|1|城|同名无独立量距|≤5|4.33137, 50.83526|antwerp · rail:be:brussels_antwerp|E|
|center:place:budapest|austria_hungary/budapest|1|城|同名无独立量距|≤5|19.08138, 47.50195|bratislava · rail:ah:bratislava_budapest|E|
|center:place:buenos_aires|argentina_1900/buenos_aires|1|城|同名无独立量距|≤5|-58.43251, -34.61071|campana · rail:ar:buenos_aires_campana|E|
|center:place:caen|country_fra/caen|2|城|48.2|≤5|-0.35912, 49.18585|lisieux · FR98|H|
|center:place:cairo|khedivate_of_egypt/cairo|2|城|同名无独立量距|≤5|31.24802, 30.05191|alexandria · rail:eg:alexandria_cairo|E|
|center:place:calais|country_fra/calais|3|城|同名无独立量距|≤5|1.85870, 50.95130|lille · rail_lille_calais|E|
|center:place:cambrai|country_fra/cambrai|3|城|51.9|≤5|3.23472, 50.17596|douai · FR98|H|
|center:place:canton|qing_empire/guangzhou|1|城|同名无独立量距|≤5|113.26179, 23.12472|shanghai · sea:030|E|
|center:place:cape_town|cshapes_gw_561/cape_town|2|城|同名无独立量距|≤5|18.43304, -33.91806|de_aar · rail:cape:cape_town_de_aar|E|
|center:place:chalons_sur_marne|country_fra/chalons_sur_marne|3|城|42.5|≤5|4.36724, 48.95393|epernay · FR98|H|
|center:place:chantilly|country_fra/chantilly|3|城|38.6|≤5|2.47124, 49.19461|paris · FR98|H|
|center:place:chartres|country_fra/chartres|3|城|78.1|≤5|1.48925, 48.44685|le_mans · FR98|H|
|center:place:chateau_thierry|country_fra/chateau_thierry|3|城|51.6|≤5|3.40304, 49.04636|epernay · FR98|H|
|center:place:chicago|united_states_1900/chicago|1|城|同名无独立量距|≤5|-87.63524, 41.84796|alton · rail:us:chicago_alton|E|
|center:place:cologne|german_empire/cologne|1|城|同名无独立量距|≤5|6.94806, 50.93195|aachen · rail:de:cologne_aachen|E|
|center:place:compiegne|country_fra/compiegne|3|城|71.3|≤5|2.82606, 49.41794|paris · FR98|H|
|center:place:cordoba|argentina_1900/cordoba|3|城|0.0|≤5|-64.18424, -31.39801|villa_maria · rail:ar:villa_maria_cordoba|E|
|center:place:delhi|cshapes_gw_750/delhi|2|城|同名无独立量距|≤5|77.19998, 28.60002|amritsar · rail:in:amritsar_delhi|E|
|center:place:denver|united_states_1900/denver|2|城|同名无独立量距|≤5|-104.98596, 39.74113|cheyenne · rail:us:cheyenne_denver|E|
|center:place:dieppe|country_fra/dieppe|3|城|53.2|≤5|1.07772, 49.92160|rouen · FR98|H|
|center:place:douai|country_fra/douai|3|城|28.8|≤5|3.07922, 50.37069|lille · FR98|H|
|center:place:dover|british_isles_1900/dover|3|城|同名无独立量距|≤5|1.30001, 51.13371|无具名实腿；只记账不启运|U|
|center:place:dreux|country_fra/dreux|3|城|73.5|≤5|1.36566, 48.73649|paris · FR98|H|
|center:place:dunkerque|country_fra/dunkirk|2|城|同名无独立量距|≤5|2.37681, 51.03440|无具名实腿；只记账不启运|U|
|center:place:durban|cshapes_gw_562/durban|2|城|同名无独立量距|≤5|31.01094, -29.86066|pietermaritzburg · rail:natal:durban_pietermaritzburg|E|
|center:place:edinburgh|british_isles_1900/edinburgh|2|城|同名无独立量距|≤5|-3.21909, 55.94833|glasgow · rail:gb:edinburgh_glasgow|E|
|center:place:epernay|country_fra/epernay|3|城|25.5|≤5|3.95922, 49.04000|reims · FR98|H|
|center:place:etampes|country_fra/etampes|3|城|48.9|≤5|2.16233, 48.43507|orleans · FR98|H|
|center:place:evreux|country_fra/evreux|3|城|46.7|≤5|1.15082, 49.02414|mantes · FR98|H|
|center:place:fontainebleau|country_fra/fontainebleau|3|城|56.0|≤5|2.70177, 48.40908|melun · FR98|H|
|center:place:frankfurt|german_empire/frankfurt|2|城|同名无独立量距|≤5|8.67502, 50.09998|mannheim · rail:de:frankfurt_mannheim|E|
|center:place:ghent|kingdom_of_belgium/ghent|2|城|同名无独立量距|≤5|3.71740, 51.05430|brussels · rail:be:brussels_ghent|E|
|center:place:glasgow|british_isles_1900/glasgow|1|城|同名无独立量距|≤5|-4.23910, 55.86227|edinburgh · rail:gb:edinburgh_glasgow|E|
|center:place:hamburg|german_empire/hamburg|1|城|同名无独立量距|≤5|9.99805, 53.55197|berlin · rail:de:berlin_hamburg|E|
|center:place:hankow|qing_empire/hankou|1|城|同名无独立量距|≤5|114.26807, 30.58198|nanjing · river:yangtze:2|E|
|center:place:hiroshima|empire_of_japan/hiroshima|2|城|同名无独立量距|≤5|132.44097, 34.38978|okayama · rail:jp:okayama_hiroshima|E|
|center:place:irkutsk|russian_empire/irkutsk|2|城|同名无独立量距|≤5|104.28387, 52.28460|krasnoyarsk · rail:ru:krasnoyarsk_irkutsk|E|
|center:place:istanbul|ottoman_empire/istanbul|1|城|40.8（旧 T）|≤5|28.97428, 41.01760|odessa · sea:013|E|
|center:place:johannesburg|south_african_republic/johannesburg|2|城|同名无独立量距|≤5|28.02806, -26.16810|bloemfontein · rail:ofs:bloemfontein_johannesburg|E|
|center:place:karachi|cshapes_gw_750/karachi|3|城|同名无独立量距|≤5|66.98806, 24.87194|kotri · rail:in:karachi_kotri|E|
|center:place:kazan|russian_empire/kazan|2|城|同名无独立量距|≤5|49.12440, 55.75189|nizhny_novgorod · river:volga_caspian:1|E|
|center:place:kimberley|cshapes_gw_561/kimberley|2|城|同名无独立量距|≤5|24.77000, -28.74684|francistown · rail:bechuanaland:kimberley_francistown|E|
|center:place:kobe|empire_of_japan/kobe|2|城|同名无独立量距|≤5|135.16998, 34.67999|himeji · rail:jp:kobe_himeji|E|
|center:place:kolkata|cshapes_gw_750/kolkata|2|城|同名无独立量距|≤5|88.36913, 22.56958|patna · river:ganges_brahmaputra:1|E|
|center:place:kortrijk|kingdom_of_belgium/kortrijk|3|城|同名无独立量距|≤5|3.26490, 50.82800|无具名实腿；只记账不启运|U|
|center:place:kyoto|empire_of_japan/kyoto|2|城|同名无独立量距|≤5|135.74805, 35.03194|osaka · rail:jp:kyoto_osaka|E|
|center:place:lahore|cshapes_gw_750/lahore|2|城|同名无独立量距|≤5|74.34808, 31.56192|amritsar · rail:in:lahore_amritsar|E|
|center:place:laon|country_fra/laon|3|城|44.0|≤5|3.62714, 49.56310|soissons · FR98|H|
|center:place:le_havre|country_fra/le_havre|2|城|同名无独立量距|≤5|0.10790, 49.49440|rouen · rail_rouen_le_havre|E|
|center:place:le_mans|country_fra/le_mans|2|城|157.9|≤5|0.20251, 48.00210|tours · FR98|H|
|center:place:leipzig|german_empire/leipzig|2|城|同名无独立量距|≤5|12.40998, 51.33541|halle · rail:de:halle_leipzig|E|
|center:place:lille|country_fra/lille|2|城|同名无独立量距|≤5|3.05730, 50.62920|calais · rail_lille_calais|E|
|center:place:lima|peru_1900/lima|1|城|同名无独立量距|≤5|-77.05201, -12.04607|callao · rail:pe:callao_lima|E|
|center:place:lisieux|country_fra/lisieux|3|城|39.7|≤5|0.22925, 49.14660|bernay · FR98|H|
|center:place:liverpool|british_isles_1900/liverpool|1|城|同名无独立量距|≤5|-2.96193, 53.40507|birmingham · rail:gb:birmingham_liverpool|E|
|center:place:london|british_isles_1900/london|1|城|同名无独立量距|≤5|-0.11867, 51.50194|birmingham · rail:gb:london_birmingham|E|
|center:place:lucknow|cshapes_gw_750/lucknow|3|城|同名无独立量距|≤5|80.91305, 26.85699|cawnpore · rail:in:cawnpore_lucknow|E|
|center:place:lyon|country_fra/lyon|1|城|同名无独立量距|≤5|4.82808, 45.77195|marseille · rail_lyon_marseille|E|
|center:place:madras|cshapes_gw_750/madras|2|城|同名无独立量距|≤5|80.27805, 13.09193|bangalore · rail:in:madras_bangalore|E|
|center:place:manchester|british_isles_1900/manchester|2|城|同名无独立量距|≤5|-2.24869, 53.47532|liverpool · rail:gb:liverpool_manchester|E|
|center:place:mantes|country_fra/mantes|3|城|48.8|≤5|1.71670, 48.99048|rouen · FR98|H|
|center:place:marseille|country_fra/marseille|1|城|同名无独立量距|≤5|5.37306, 43.29192|lyon · rail_lyon_marseille|E|
|center:place:meaux|country_fra/meaux|3|城|40.2|≤5|2.87885, 48.96014|paris · FR98|H|
|center:place:melbourne|cshapes_gw_904/melbourne|2|城|同名无独立量距|≤5|144.97307, -37.81809|albury · rail:au:albury_melbourne|E|
|center:place:melun|country_fra/melun|3|城|41.0|≤5|2.65356, 48.54570|paris · FR98|H|
|center:place:milan|kingdom_of_italy/milan|2|城|同名无独立量距|≤5|9.20306, 45.47192|como · rail:it:como_milan|E|
|center:place:montargis|country_fra/montargis|3|城|99.6|≤5|2.73261, 47.99696|paris · FR98|H|
|center:place:montevideo|uruguay_1900/montevideo|1|城|同名无独立量距|≤5|-56.18682, -34.90538|buenos_aires · river:parana_plata:3|E|
|center:place:montreal|dominion_of_canada/montreal|2|城|同名无独立量距|≤5|-73.58524, 45.50194|ottawa · rail:ca:ottawa_montreal|E|
|center:place:moscow|russian_empire/moscow|1|城|同名无独立量距|≤5|37.61358, 55.75411|nizhny_novgorod · rail:ru:moscow_nizhny_novgorod|E|
|center:place:munich|german_empire/munich|2|城|同名无独立量距|≤5|11.57305, 48.13189|salzburg · rail:ah:salzburg_munich|E|
|center:place:nagoya|empire_of_japan/nagoya|2|城|同名无独立量距|≤5|136.91305, 35.15694|kyoto · rail:jp:nagoya_kyoto|E|
|center:place:nanking|qing_empire/nanjing|2|城|同名无独立量距|≤5|118.77803, 32.05197|shanghai · river:yangtze:1|E|
|center:place:nantes|country_fra/nantes|2|城|同名无独立量距|≤5|-1.59002, 47.21039|bordeaux · rail_nantes_bordeaux|E|
|center:place:new_orleans|united_states_1900/new_orleans|2|城|同名无独立量距|≤5|-90.08837, 29.96891|houston · rail:us:houston_new_orleans|E|
|center:place:new_york|united_states_1900/new_york|1|城|同名无独立量距|≤5|-73.99572, 40.72156|albany · rail:us:new_york_albany|E|
|center:place:newcastle|british_isles_1900/newcastle|2|城|同名无独立量距|≤5|-1.61163, 54.98974|edinburgh · rail:gb:newcastle_edinburgh|E|
|center:place:nizhny_novgorod|russian_empire/nizhny_novgorod|2|城|同名无独立量距|≤5|43.99815, 56.33495|moscow · rail:ru:moscow_nizhny_novgorod|E|
|center:place:oakland|united_states_1900/oakland|2|城|同名无独立量距|≤5|-122.27804, 37.80472|sacramento · rail:us:sacramento_oakland|E|
|center:place:odessa|russian_empire/odessa|1|城|同名无独立量距|≤5|30.70806, 46.49196|constantinople · sea:013|E|
|center:place:ogden|united_states_1900/ogden|2|城|同名无独立量距|≤5|-111.96803, 41.23238|cheyenne · rail:us:cheyenne_ogden|E|
|center:place:omaha|united_states_1900/omaha|2|城|同名无独立量距|≤5|-96.00999, 41.24000|council_bluffs · rail:us:council_bluffs_omaha|E|
|center:place:omsk|russian_empire/omsk|2|城|同名无独立量距|≤5|73.39801, 54.99193|kurgan · rail:ru:kurgan_omsk|E|
|center:place:oran|cshapes_gw_615/oran|3|城|同名无独立量距|≤5|-0.62192, 35.71195|algiers · rail:dz:algiers_oran|E|
|center:place:orleans|country_fra/orleans|2|城|111.1|≤5|1.90407, 47.90248|paris · FR98|H|
|center:place:osaka|empire_of_japan/osaka|1|城|同名无独立量距|≤5|135.50375, 34.69109|kyoto · rail:jp:kyoto_osaka|E|
|center:place:oslo|sweden_norway_union/oslo|3|城|同名无独立量距|≤5|10.74803, 59.91864|无具名实腿；只记账不启运|U|
|center:place:paris|country_fra/paris|1|城|同名无独立量距|≤5|2.35220, 48.85660|lille · rail_paris_lille|E|
|center:place:philadelphia|united_states_1900/philadelphia|1|城|同名无独立量距|≤5|-75.17984, 39.94594|baltimore · rail:us:philadelphia_baltimore|E|
|center:place:pontoise|country_fra/pontoise|3|城|28.3|≤5|2.10000, 49.05000|paris · FR98|H|
|center:place:poona|cshapes_gw_750/poona|2|城|同名无独立量距|≤5|73.85189, 18.51639|bombay · rail:in:bombay_poona|E|
|center:place:port_said|khedivate_of_egypt/port_said|2|城|同名无独立量距|≤5|32.29001, 31.25999|ismailia · rail:eg:ismailia_port_said|E|
|center:place:prague|austria_hungary/prague|2|城|同名无独立量距|≤5|14.42294, 50.08697|brno · rail:ah:brno_prague|E|
|center:place:pretoria|south_african_republic/pretoria|1|城|同名无独立量距|≤5|28.22748, -25.70498|johannesburg · rail:sar:johannesburg_pretoria|E|
|center:place:rambouillet|country_fra/rambouillet|3|城|45.0|≤5|1.82992, 48.64374|chartres · FR98|H|
|center:place:reims|country_fra/reims|2|城|同名无独立量距|≤5|4.02853, 49.26526|paris · rail:fr:paris_reims|E|
|center:place:riga|russian_empire/riga|2|城|同名无独立量距|≤5|24.09997, 56.95002|无具名实腿；只记账不启运|U|
|center:place:rio_de_janeiro|brazil_1900/rio_de_janeiro|1|城|同名无独立量距|≤5|-43.21212, -22.90731|sao_paulo · rail:br:rio_de_janeiro_sao_paulo|E|
|center:place:rome|kingdom_of_italy/rome|1|城|同名无独立量距|≤5|12.48131, 41.89790|florence · rail:it:florence_rome|E|
|center:place:rosario|argentina_1900/rosario|2|城|同名无独立量距|≤5|-60.66825, -32.94918|campana · rail:ar:campana_rosario|E|
|center:place:rouen|country_fra/rouen|2|城|同名无独立量距|≤5|1.09930, 49.44310|paris · rail_paris_rouen|E|
|center:place:sacramento|united_states_1900/sacramento|2|城|同名无独立量距|≤5|-121.47198, 38.57697|bakersfield · rail:us:bakersfield_sacramento|E|
|center:place:saigon|cshapes_gw_815/saigon|2|城|同名无独立量距|≤5|106.70298, 10.76212|phnom_penh · river:lower_mekong:1|E|
|center:place:saint_denis|country_fra/saint_denis|3|城|8.8|≤5|2.35387, 48.93564|paris · FR98|H|
|center:place:saint_quentin|country_fra/saint_quentin|3|城|84.1|≤5|3.28757, 49.84889|compiegne · FR98|H|
|center:place:salt_lake_city|united_states_1900/salt_lake_city|2|城|同名无独立量距|≤5|-111.93200, 40.77696|ogden · rail:us:ogden_salt_lake_city|E|
|center:place:samara|russian_empire/samara|2|城|同名无独立量距|≤5|50.14935, 53.19695|moscow · rail:ru:moscow_samara|E|
|center:place:santiago|chile_1900/santiago|1|城|同名无独立量距|≤5|-70.65050, -33.44020|valparaiso · rail:cl:valparaiso_santiago|E|
|center:place:santos|brazil_1900/santos|2|城|同名无独立量距|≤5|-46.32850, -23.96184|sao_paulo · rail:br:sao_paulo_santos|E|
|center:place:sens|country_fra/sens|3|城|100.4|≤5|3.28328, 48.19738|melun · FR98|H|
|center:place:shanghai|qing_empire/shanghai|1|城|同名无独立量距|≤5|121.43456, 31.21840|nanjing · river:yangtze:1|E|
|center:place:soissons|country_fra/soissons|3|城|52.7|≤5|3.32361, 49.38167|paris · FR98|H|
|center:place:st_louis|united_states_1900/st_louis|2|城|同名无独立量距|≤5|-90.24193, 38.63696|alton · rail:us:alton_st_louis|E|
|center:place:st_petersburg|russian_empire/st_petersburg|1|城|同名无独立量距|≤5|30.33510, 59.93430|moscow · rail:ru:st_petersburg_moscow|E|
|center:place:stockholm|sweden_norway_union/stockholm|1|城|同名无独立量距|≤5|18.06630, 59.32413|copenhagen · sea:060|E|
|center:place:sydney|cshapes_gw_901/sydney|2|城|同名无独立量距|≤5|151.21255, -33.87137|albury · rail:au:sydney_albury|E|
|center:place:tianjin|qing_empire/tianjin|2|城|同名无独立量距|≤5|117.19661, 39.08277|lugouqiao · rail:cn:lugouqiao_tianjin|E|
|center:place:tokyo|empire_of_japan/tokyo|1|城|同名无独立量距|≤5|139.74946, 35.68696|sendai · rail:jp:tokyo_sendai|E|
|center:place:toronto|dominion_of_canada/toronto|2|城|同名无独立量距|≤5|-79.38946, 43.66465|sudbury · rail:ca:sudbury_toronto|E|
|center:place:toulouse|country_fra/toulouse|2|城|同名无独立量距|≤5|1.44798, 43.62190|bordeaux · rail_bordeaux_toulouse|E|
|center:place:tournai|kingdom_of_belgium/tournai|3|城|同名无独立量距|≤5|3.38930, 50.60560|无具名实腿；只记账不启运|U|
|center:place:tours|country_fra/tours|2|城|171.3|≤5|0.70398, 47.39484|blois · FR98|H|
|center:place:troyes|country_fra/troyes|3|城|107.3|≤5|4.08524, 48.30073|paris · FR98|H|
|center:place:tunis|beylicate_of_tunis/tunis|2|城|同名无独立量距|≤5|10.17968, 36.80278|ghardimaou · rail:tn:ghardimaou_tunis|E|
|center:place:turin|kingdom_of_italy/turin|2|城|同名无独立量距|≤5|7.66801, 45.07233|milan · rail:it:milan_turin|E|
|center:place:valenciennes|country_fra/valenciennes|3|城|44.7|≤5|3.52506, 50.35909|douai · FR98|H|
|center:place:valparaiso|chile_1900/valparaiso|2|城|同名无独立量距|≤5|-71.61703, -33.04774|santiago · rail:cl:valparaiso_santiago|E|
|center:place:vancouver|dominion_of_canada/vancouver|2|城|同名无独立量距|≤5|-123.12359, 49.27536|calgary · rail:ca:vancouver_calgary|E|
|center:place:venice|kingdom_of_italy/venice|3|城|同名无独立量距|≤5|12.33500, 45.43866|verona · rail:it:verona_venice|E|
|center:place:versailles|country_fra/versailles|3|城|17.0|≤5|2.13424, 48.80359|rambouillet · FR98|H|
|center:place:vienna|austria_hungary/vienna|1|城|同名无独立量距|≤5|16.36469, 48.20196|bratislava · rail:ah:vienna_bratislava|E|
|center:place:warsaw|russian_empire/warsaw|1|城|同名无独立量距|≤5|21.00535, 52.23087|vilna · rail:ru:vilna_warsaw|E|
|center:place:washington|united_states_1900/washington|1|城|同名无独立量距|≤5|-77.01136, 38.90149|baltimore · rail:us:baltimore_washington|E|
|center:place:winnipeg|dominion_of_canada/winnipeg|2|城|同名无独立量距|≤5|-97.16599, 49.88299|regina · rail:ca:regina_winnipeg|E|
|center:place:yokohama|empire_of_japan/yokohama|2|城|同名无独立量距|≤5|139.60202, 35.43066|tokyo · rail:jp:tokyo_yokohama|E|
|center:place:york|british_isles_1900/york|2|城|同名无独立量距|≤5|-1.07210, 53.95117|london · rail:gb:london_york|E|
|center:place:zurich|swiss_confederation/zurich|3|城|同名无独立量距|≤5|8.54806, 47.38193|lucerne · rail:ch:lucerne_zurich|E|
|legacy_aggregate:argentina_1900|argentina_1900/buenos_aires|1|汇|非实体|不适用|-58.43251, -34.61071|campana · rail:ar:buenos_aires_campana|E|
|legacy_aggregate:austria_hungary|austria_hungary/vienna|1|汇|非实体|不适用|16.36469, 48.20196|bratislava · rail:ah:vienna_bratislava|E|
|legacy_aggregate:beylicate_of_tunis|beylicate_of_tunis/tunis|2|汇|非实体|不适用|10.17968, 36.80278|ghardimaou · rail:tn:ghardimaou_tunis|E|
|legacy_aggregate:bolivia_1900|bolivia_1900/la_paz|1|汇|非实体|不适用|-68.15000, -16.50000|无具名实腿；只记账不启运|U|
|legacy_aggregate:brazil_1900|brazil_1900/rio_de_janeiro|1|汇|非实体|不适用|-43.21212, -22.90731|sao_paulo · rail:br:rio_de_janeiro_sao_paulo|E|
|legacy_aggregate:british_isles_1900|british_isles_1900/london|1|汇|非实体|不适用|-0.11867, 51.50194|birmingham · rail:gb:london_birmingham|E|
|legacy_aggregate:chile_1900|chile_1900/santiago|1|汇|非实体|不适用|-70.65050, -33.44020|valparaiso · rail:cl:valparaiso_santiago|E|
|legacy_aggregate:colony_of_newfoundland|colony_of_newfoundland/st_john_s|2|汇|非实体|不适用|-52.68100, 47.58500|halifax · sea:150|E|
|legacy_aggregate:congo_free_state|congo_free_state/boma|1|汇|非实体|不适用|13.05000, -5.82999|matadi · river:congo:2|E|
|legacy_aggregate:costa_rica_1900|costa_rica_1900/san_jose|1|汇|非实体|不适用|-84.08330, 9.93333|无具名实腿；只记账不启运|U|
|legacy_aggregate:country_fra|country_fra/paris|1|汇|非实体|不适用|2.35220, 48.85660|lille · rail_paris_lille|E|
|legacy_aggregate:cshapes_gw_110|cshapes_gw_110/georgetown|2|汇|非实体|不适用|-58.16670, 6.80000|port_of_spain · sea:162|E|
|legacy_aggregate:cshapes_gw_115|cshapes_gw_115/paramaribo|2|汇|非实体|不适用|-55.16670, 5.83333|georgetown · sea:163|E|
|legacy_aggregate:cshapes_gw_120|cshapes_gw_120/cayenne|2|汇|非实体|不适用|-52.33000, 4.93299|paramaribo · sea:164|E|
|legacy_aggregate:cshapes_gw_3|cshapes_gw_3/sitka|2|汇|非实体|不适用|缺坐标；锁定|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_31|cshapes_gw_31/nassau|2|汇|非实体|不适用|-77.34300, 25.07740|new_york · sea:151|E|
|legacy_aggregate:cshapes_gw_338|cshapes_gw_338/valletta|2|汇|非实体|不适用|14.51470, 35.89970|marseille · sea:065|E|
|legacy_aggregate:cshapes_gw_3461|cshapes_gw_3461/sarajevo|2|汇|非实体|不适用|18.38300, 43.85000|slavonski_brod · rail:bosna:brod_sarajevo|E|
|legacy_aggregate:cshapes_gw_3462|cshapes_gw_3462/mostar|2|汇|非实体|不适用|17.80000, 43.33330|sarajevo · rail:neretva:sarajevo_mostar|E|
|legacy_aggregate:cshapes_gw_4|cshapes_gw_4/honolulu|2|汇|非实体|不适用|-157.85600, 21.30750|auckland · sea:142|E|
|legacy_aggregate:cshapes_gw_402|cshapes_gw_402/praia|2|汇|非实体|不适用|-23.51670, 14.91670|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_404|cshapes_gw_404/bolama|2|汇|非实体|不适用|-15.48280, 11.58290|banjul · sea:076|E|
|legacy_aggregate:cshapes_gw_411|cshapes_gw_411/santa_isabel|2|汇|非实体|不适用|8.78166, 3.75578|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_420|cshapes_gw_420/bathurst|2|汇|非实体|不适用|-16.57803, 13.45274|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_430|cshapes_gw_430/saint_louis|2|汇|非实体|不适用|-16.51000, 16.02000|dakar · rail:senegal:dakar_saint_louis|E|
|legacy_aggregate:cshapes_gw_433|cshapes_gw_433/dakar|2|汇|非实体|不适用|-17.45530, 14.70890|saint_louis · rail:senegal:dakar_saint_louis|E|
|legacy_aggregate:cshapes_gw_434|cshapes_gw_434/porto_novo|2|汇|非实体|不适用|2.61667, 6.48333|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_437|cshapes_gw_437/grand_bassam|2|汇|非实体|不适用|-3.74999, 5.20039|monrovia · sea:081|E|
|legacy_aggregate:cshapes_gw_438|cshapes_gw_438/conakry|2|汇|非实体|不适用|-13.66190, 9.55133|bolama · sea:077|E|
|legacy_aggregate:cshapes_gw_451|cshapes_gw_451/freetown|2|汇|非实体|不适用|-13.23420, 8.49000|dakar · sea:078|E|
|legacy_aggregate:cshapes_gw_452|cshapes_gw_452/accra|2|汇|非实体|不适用|-0.21667, 5.55000|grand_bassam · sea:082|E|
|legacy_aggregate:cshapes_gw_460|cshapes_gw_460/lome|2|汇|非实体|不适用|1.23136, 6.17250|accra · sea:083|E|
|legacy_aggregate:cshapes_gw_470|cshapes_gw_470/duala|2|汇|非实体|不适用|9.70999, 4.06041|malabo · sea:090|E|
|legacy_aggregate:cshapes_gw_4781|cshapes_gw_4781/lagos|2|汇|非实体|不适用|3.38587, 6.50722|cotonou · sea:085|E|
|legacy_aggregate:cshapes_gw_4783|cshapes_gw_4783/old_calabar|2|汇|非实体|不适用|8.31667, 4.95000|burutu · sea:088|E|
|legacy_aggregate:cshapes_gw_4784|cshapes_gw_4784/lokoja|2|汇|非实体|不适用|6.73994, 7.80039|burutu · river:lower_niger:1|E|
|legacy_aggregate:cshapes_gw_481|cshapes_gw_481/libreville|2|汇|非实体|不适用|9.45000, 0.38333|duala · sea:091|E|
|legacy_aggregate:cshapes_gw_484|cshapes_gw_484/brazzaville|2|汇|非实体|不适用|15.28470, -4.25917|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_500|cshapes_gw_500/entebbe|2|汇|非实体|不适用|32.47949, 0.05621|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_501|cshapes_gw_501/mombasa|2|汇|非实体|不适用|39.69960, -4.03688|zanzibar · sea:105|E|
|legacy_aggregate:cshapes_gw_51|cshapes_gw_51/kingston|2|汇|非实体|不适用|-76.80000, 18.00000|new_york · sea:153|E|
|legacy_aggregate:cshapes_gw_510|cshapes_gw_510/dar_es_salaam|2|汇|非实体|不适用|39.26951, -6.82349|mozambique_island · sea:103|E|
|legacy_aggregate:cshapes_gw_52|cshapes_gw_52/port_of_spain|2|汇|非实体|不适用|-61.51670, 10.65000|bridgetown · sea:160|E|
|legacy_aggregate:cshapes_gw_5200|cshapes_gw_5200/mogadishu|2|汇|非实体|不适用|45.31820, 2.04693|mombasa · sea:106|E|
|legacy_aggregate:cshapes_gw_521|cshapes_gw_521/berbera|2|汇|非实体|不适用|45.01640, 10.43550|aden · sea:108|E|
|legacy_aggregate:cshapes_gw_522|cshapes_gw_522/djibouti|2|汇|非实体|不适用|43.15060, 11.57040|aden · sea:109|E|
|legacy_aggregate:cshapes_gw_53|cshapes_gw_53/bridgetown|2|汇|非实体|不适用|-59.61670, 13.10000|fort_de_france · sea:159|E|
|legacy_aggregate:cshapes_gw_531|cshapes_gw_531/asmara|2|汇|非实体|不适用|38.93330, 15.33330|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_540|cshapes_gw_540/luanda|2|汇|非实体|不适用|13.23440, -8.83833|boma · sea:094|E|
|legacy_aggregate:cshapes_gw_541|cshapes_gw_541/lourenco_marques|2|汇|非实体|不适用|32.58322, -25.96553|durban · sea:100|E|
|legacy_aggregate:cshapes_gw_5518|cshapes_gw_5518/fort_jameson|2|汇|非实体|不适用|32.65000, -13.63333|前身未核；锁定|H|
|legacy_aggregate:cshapes_gw_5519|cshapes_gw_5519/lealui|2|汇|非实体|不适用|缺坐标；锁定|前身未核；锁定|H|
|legacy_aggregate:cshapes_gw_552|cshapes_gw_552/salisbury|2|汇|非实体|不适用|31.05337, -17.82772|前身未核；锁定|H|
|legacy_aggregate:cshapes_gw_553|cshapes_gw_553/zomba|2|汇|非实体|不适用|35.31880, -15.38596|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_561|cshapes_gw_561/cape_town|2|汇|非实体|不适用|18.43304, -33.91806|de_aar · rail:cape:cape_town_de_aar|E|
|legacy_aggregate:cshapes_gw_562|cshapes_gw_562/pietermaritzburg|2|汇|非实体|不适用|30.39000, -29.61000|durban · rail:natal:durban_pietermaritzburg|E|
|legacy_aggregate:cshapes_gw_565|cshapes_gw_565/windhoek|2|汇|非实体|不适用|17.08360, -22.57000|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_570|cshapes_gw_570/maseru|2|汇|非实体|不适用|27.48330, -29.31670|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_571|cshapes_gw_571/francistown|2|汇|非实体|不适用|27.50778, -21.17000|bulawayo · rail:bechuanaland:francistown_bulawayo|E|
|legacy_aggregate:cshapes_gw_572|cshapes_gw_572/bremersdorp|2|汇|非实体|不适用|31.38004, -26.49884|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_580|cshapes_gw_580/antananarivo|2|汇|非实体|不适用|47.51670, -18.91670|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_585|cshapes_gw_585/saint_denis|2|汇|非实体|不适用|55.45510, -20.89070|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_590|cshapes_gw_590/port_louis|2|汇|非实体|不适用|57.49890, -20.16190|durban · sea:114|E|
|legacy_aggregate:cshapes_gw_6|cshapes_gw_6/san_juan|2|汇|非实体|不适用|-66.10570, 18.46550|new_york · sea:152|E|
|legacy_aggregate:cshapes_gw_610|cshapes_gw_610/villa_cisneros|2|汇|非实体|不适用|-15.93680, 23.71410|las_palmas · sea:071|E|
|legacy_aggregate:cshapes_gw_615|cshapes_gw_615/algiers|2|汇|非实体|不适用|3.04861, 36.76501|constantine · rail:dz:algiers_constantine|E|
|legacy_aggregate:cshapes_gw_625|cshapes_gw_625/khartoum|2|汇|非实体|不适用|32.53420, 15.58810|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_65|cshapes_gw_65/basse_terre|2|汇|非实体|不适用|-61.72000, 15.99660|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_66|cshapes_gw_66/fort_de_france|2|汇|非实体|不适用|-61.05880, 14.61610|pointe_a_pitre · sea:158|E|
|legacy_aggregate:cshapes_gw_750|cshapes_gw_750/kolkata|2|汇|非实体|不适用|88.36913, 22.56958|patna · river:ganges_brahmaputra:1|E|
|legacy_aggregate:cshapes_gw_780|cshapes_gw_780/colombo|2|汇|非实体|不适用|79.84780, 6.93194|aden · sea:121|E|
|legacy_aggregate:cshapes_gw_781|cshapes_gw_781/male|2|汇|非实体|不适用|73.50000, 4.16667|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_80|cshapes_gw_80/belize_city|2|汇|非实体|不适用|-88.18840, 17.49870|kingston · sea:165|E|
|legacy_aggregate:cshapes_gw_811|cshapes_gw_811/phnom_penh|2|汇|非实体|不适用|104.91700, 11.55000|saigon · river:lower_mekong:1|E|
|legacy_aggregate:cshapes_gw_812|cshapes_gw_812/vientiane|2|汇|非实体|不适用|102.60000, 17.96670|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_815|cshapes_gw_815/hue|2|汇|非实体|不适用|107.58000, 16.47000|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_821|cshapes_gw_821/kuala_lumpur|2|汇|非实体|不适用|101.70000, 3.16667|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_822|cshapes_gw_822/johor_bahru|2|汇|非实体|不适用|103.74100, 1.49270|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_823|cshapes_gw_823/sandakan|2|汇|非实体|不适用|118.10800, 5.84296|brunei_town · sea:132|E|
|legacy_aggregate:cshapes_gw_824|cshapes_gw_824/kuching|2|汇|非实体|不适用|110.33000, 1.52997|singapore · sea:130|E|
|legacy_aggregate:cshapes_gw_827|cshapes_gw_827/singapore|2|汇|非实体|不适用|103.85200, 1.29027|colombo · sea:125|E|
|legacy_aggregate:cshapes_gw_840|cshapes_gw_840/manila|2|汇|非实体|不适用|120.98200, 14.60420|singapore · sea:133|E|
|legacy_aggregate:cshapes_gw_850|cshapes_gw_850/batavia|2|汇|非实体|不适用|106.82900, -6.17444|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_860|cshapes_gw_860/dili|2|汇|非实体|不适用|125.57400, -8.55861|makassar · sea:139|E|
|legacy_aggregate:cshapes_gw_901|cshapes_gw_901/sydney|2|汇|非实体|不适用|151.21255, -33.87137|albury · rail:au:sydney_albury|E|
|legacy_aggregate:cshapes_gw_902|cshapes_gw_902/perth|2|汇|非实体|不适用|115.84000, -31.95500|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_903|cshapes_gw_903/adelaide|2|汇|非实体|不适用|138.59806, -34.93304|serviceton · rail:au:serviceton_adelaide|E|
|legacy_aggregate:cshapes_gw_904|cshapes_gw_904/melbourne|2|汇|非实体|不适用|144.97307, -37.81809|albury · rail:au:albury_melbourne|E|
|legacy_aggregate:cshapes_gw_905|cshapes_gw_905/brisbane|2|汇|非实体|不适用|153.03500, -27.45500|wallangarra · rail:au:wallangarra_brisbane|E|
|legacy_aggregate:cshapes_gw_906|cshapes_gw_906/hobart|2|汇|非实体|不适用|147.29500, -42.85000|melbourne · sea:140|E|
|legacy_aggregate:cshapes_gw_911|cshapes_gw_911/port_moresby|2|汇|非实体|不适用|147.19300, -9.46471|sydney · sea:147|E|
|legacy_aggregate:cshapes_gw_912|cshapes_gw_912/herbertshohe|2|汇|非实体|不适用|152.26867, -4.34320|无具名实腿；只记账不启运|U|
|legacy_aggregate:cshapes_gw_920|cshapes_gw_920/wellington|2|汇|非实体|不适用|174.78300, -41.30000|longburn · rail:nz:wellington_longburn|E|
|legacy_aggregate:cshapes_gw_930|cshapes_gw_930/noumea|2|汇|非实体|不适用|166.45800, -22.27580|sydney · sea:145|E|
|legacy_aggregate:cshapes_gw_940|cshapes_gw_940/tulaghi|2|汇|非实体|不适用|160.14800, -9.08558|sydney · sea:146|E|
|legacy_aggregate:cshapes_gw_950|cshapes_gw_950/suva|2|汇|非实体|不适用|178.43000, -18.13410|auckland · sea:144|E|
|legacy_aggregate:cuba_occupation_1900|cuba_occupation_1900/havana|2|汇|非实体|不适用|-82.36420, 23.13190|new_york · sea:021|E|
|legacy_aggregate:dominican_republic_1900|dominican_republic_1900/santo_domingo|1|汇|非实体|不适用|-69.90000, 18.46670|port_au_prince · sea:155|E|
|legacy_aggregate:dominion_of_canada|dominion_of_canada/ottawa|2|汇|非实体|不适用|-75.69000, 45.42080|montreal · rail:ca:ottawa_montreal|E|
|legacy_aggregate:ecuador_1900|ecuador_1900/quito|1|汇|非实体|不适用|-78.50000, -0.21667|无具名实腿；只记账不启运|U|
|legacy_aggregate:el_salvador_1900|el_salvador_1900/san_salvador|1|汇|非实体|不适用|-89.20310, 13.70860|无具名实腿；只记账不启运|U|
|legacy_aggregate:emirate_of_afghanistan|emirate_of_afghanistan/kabul|1|汇|非实体|不适用|69.18330, 34.51670|无具名实腿；只记账不启运|U|
|legacy_aggregate:emirate_of_bukhara|emirate_of_bukhara/bukhara|2|汇|非实体|不适用|64.43000, 39.78000|无具名实腿；只记账不启运|U|
|legacy_aggregate:empire_of_japan|empire_of_japan/tokyo|1|汇|非实体|不适用|139.74946, 35.68696|sendai · rail:jp:tokyo_sendai|E|
|legacy_aggregate:ethiopian_empire|ethiopian_empire/addis_ababa|1|汇|非实体|不适用|38.77510, 9.01393|无具名实腿；只记账不启运|U|
|legacy_aggregate:german_empire|german_empire/berlin|1|汇|非实体|不适用|13.39960, 52.52376|breslau · rail:de:berlin_breslau|E|
|legacy_aggregate:grand_duchy_of_luxembourg|grand_duchy_of_luxembourg/luxembourg|1|汇|非实体|不适用|6.13000, 49.61170|无具名实腿；只记账不启运|U|
|legacy_aggregate:guatemala_1900|guatemala_1900/guatemala_city|1|汇|非实体|不适用|-90.52690, 14.62110|无具名实腿；只记账不启运|U|
|legacy_aggregate:haiti_1900|haiti_1900/port_au_prince|1|汇|非实体|不适用|-72.33500, 18.53920|kingston · sea:154|E|
|legacy_aggregate:honduras_1900|honduras_1900/tegucigalpa|1|汇|非实体|不适用|-87.21670, 14.10000|无具名实腿；只记账不启运|U|
|legacy_aggregate:iceland_under_denmark|iceland_under_denmark/reykjavik|2|汇|非实体|不适用|-21.95000, 64.15000|copenhagen · sea:061|E|
|legacy_aggregate:khanate_of_khiva|khanate_of_khiva/khiva|2|汇|非实体|不适用|60.35570, 41.39110|无具名实腿；只记账不启运|U|
|legacy_aggregate:khedivate_of_egypt|khedivate_of_egypt/cairo|2|汇|非实体|不适用|31.24802, 30.05191|alexandria · rail:eg:alexandria_cairo|E|
|legacy_aggregate:kingdom_of_belgium|kingdom_of_belgium/brussels|1|汇|非实体|不适用|4.33137, 50.83526|antwerp · rail:be:brussels_antwerp|E|
|legacy_aggregate:kingdom_of_bhutan|kingdom_of_bhutan/punakha|1|汇|非实体|不适用|89.87743, 27.59137|无具名实腿；只记账不启运|U|
|legacy_aggregate:kingdom_of_denmark|kingdom_of_denmark/copenhagen|1|汇|非实体|不适用|12.56700, 55.67700|hamburg · sea:059|E|
|legacy_aggregate:kingdom_of_greece|kingdom_of_greece/athens|1|汇|非实体|不适用|23.73330, 37.98330|无具名实腿；只记账不启运|U|
|legacy_aggregate:kingdom_of_italy|kingdom_of_italy/rome|1|汇|非实体|不适用|12.48131, 41.89790|florence · rail:it:florence_rome|E|
|legacy_aggregate:kingdom_of_nepal|kingdom_of_nepal/kathmandu|1|汇|非实体|不适用|85.31670, 27.71670|无具名实腿；只记账不启运|U|
|legacy_aggregate:kingdom_of_netherlands|kingdom_of_netherlands/amsterdam|1|汇|非实体|不适用|4.91469, 52.35191|utrecht · rail:nl:amsterdam_utrecht|E|
|legacy_aggregate:kingdom_of_portugal|kingdom_of_portugal/lisbon|1|汇|非实体|不适用|-9.13333, 38.71670|rio_de_janeiro · sea:019|E|
|legacy_aggregate:kingdom_of_romania|kingdom_of_romania/bucharest|1|汇|非实体|不适用|26.10000, 44.43330|无具名实腿；只记账不启运|U|
|legacy_aggregate:kingdom_of_serbia|kingdom_of_serbia/belgrade|1|汇|非实体|不适用|20.46810, 44.81860|budapest · river:danube:2|E|
|legacy_aggregate:kingdom_of_siam|kingdom_of_siam/bangkok|1|汇|非实体|不适用|100.51700, 13.75000|ayutthaya · river:chao_phraya_mekong:1|E|
|legacy_aggregate:kingdom_of_spain|kingdom_of_spain/madrid|1|汇|非实体|不适用|-3.68333, 40.40000|cordoba · rail:es:madrid_cordoba|E|
|legacy_aggregate:korean_empire|korean_empire/seoul|1|汇|非实体|不适用|127.00000, 37.56640|无具名实腿；只记账不启运|U|
|legacy_aggregate:mexican_republic|mexican_republic/mexico_city|1|汇|非实体|不适用|-99.13860, 19.43420|irapuato · rail:mx:mexico_city_irapuato|E|
|legacy_aggregate:moroccan_sultanate|moroccan_sultanate/fez|1|汇|非实体|不适用|-5.00028, 34.03313|无具名实腿；只记账不启运|U|
|legacy_aggregate:nicaragua_1900|nicaragua_1900/managua|1|汇|非实体|不适用|-86.26830, 12.15080|无具名实腿；只记账不启运|U|
|legacy_aggregate:orange_free_state|orange_free_state/bloemfontein|2|汇|非实体|不适用|26.22991, -29.11999|de_aar · rail:cape:de_aar_bloemfontein|E|
|legacy_aggregate:ottoman_empire|ottoman_empire/istanbul|1|汇|非实体|不适用|28.97428, 41.01760|odessa · sea:013|E|
|legacy_aggregate:paraguay_1900|paraguay_1900/asuncion|1|汇|非实体|不适用|-57.66670, -25.26670|rosario · river:parana_plata:1|E|
|legacy_aggregate:persia_qajar|persia_qajar/tehran|1|汇|非实体|不适用|51.42440, 35.67190|无具名实腿；只记账不启运|U|
|legacy_aggregate:peru_1900|peru_1900/lima|1|汇|非实体|不适用|-77.05201, -12.04607|callao · rail:pe:callao_lima|E|
|legacy_aggregate:principality_of_bulgaria|principality_of_bulgaria/sofia|1|汇|非实体|不适用|23.31670, 42.68330|无具名实腿；只记账不启运|U|
|legacy_aggregate:principality_of_montenegro|principality_of_montenegro/cetinje|1|汇|非实体|不适用|18.91160, 42.39310|无具名实腿；只记账不启运|U|
|legacy_aggregate:qing_empire|qing_empire/beijing|1|汇|非实体|不适用|116.39420, 39.90172|lugouqiao · rail:cn:beijing_lugouqiao|E|
|legacy_aggregate:republic_of_colombia_1900|republic_of_colombia_1900/bogota|1|汇|非实体|不适用|-74.08330, 4.60000|无具名实腿；只记账不启运|U|
|legacy_aggregate:republic_of_liberia|republic_of_liberia/monrovia|1|汇|非实体|不适用|-10.80470, 6.31056|freetown · sea:080|E|
|legacy_aggregate:russian_empire|russian_empire/st_petersburg|1|汇|非实体|不适用|30.33510, 59.93430|moscow · rail:ru:st_petersburg_moscow|E|
|legacy_aggregate:south_african_republic|south_african_republic/pretoria|1|汇|非实体|不适用|28.22748, -25.70498|johannesburg · rail:sar:johannesburg_pretoria|E|
|legacy_aggregate:sultanate_of_brunei|sultanate_of_brunei/brunei_town|2|汇|非实体|不适用|114.94006, 4.89035|kuching · sea:131|E|
|legacy_aggregate:sultanate_of_muscat_oman|sultanate_of_muscat_oman/masqat|1|汇|非实体|不适用|58.59330, 23.61330|bombay · sea:118|E|
|legacy_aggregate:sultanate_of_zanzibar|sultanate_of_zanzibar/zanzibar|1|汇|非实体|不适用|39.19560, -6.16698|bombay · sea:017|E|
|legacy_aggregate:sweden_norway_union|sweden_norway_union/stockholm|1|汇|非实体|不适用|18.06630, 59.32413|copenhagen · sea:060|E|
|legacy_aggregate:swiss_confederation|swiss_confederation/bern|1|汇|非实体|不适用|7.46667, 46.91670|无具名实腿；只记账不启运|U|
|legacy_aggregate:taiwan_under_japan|taiwan_under_japan/taipei|2|汇|非实体|不适用|121.52500, 25.03920|无具名实腿；只记账不启运|U|
|legacy_aggregate:trucial_states|trucial_states/abu_dhabi|2|汇|非实体|不适用|54.36670, 24.46670|无具名实腿；只记账不启运|U|
|legacy_aggregate:united_states_1900|united_states_1900/washington|1|汇|非实体|不适用|-77.01136, 38.90149|baltimore · rail:us:baltimore_washington|E|
|legacy_aggregate:uruguay_1900|uruguay_1900/montevideo|1|汇|非实体|不适用|-56.18682, -34.90538|buenos_aires · river:parana_plata:3|E|
|legacy_aggregate:venezuela_1900|venezuela_1900/caracas|1|汇|非实体|不适用|-66.91670, 10.50000|无具名实腿；只记账不启运|U|

### 没有原库存市场的新增枢纽

不复制货架、企业、现金。与上表去重并集为 369 个规划城市。

|新增城市键|级|城市参考经纬|城市点来源|接入方向|档|
|---|---|---|---|---|---|
|austria_hungary/trieste|2|13.77678, 45.64953|G:trieste|ljubljana · rail:ah:ljubljana_trieste|E|
|british_isles_1900/aberdeen|2|-2.09814, 57.14369|GN:2657832|dundee · GB99|H|
|british_isles_1900/belfast|2|-5.92541, 54.59682|G:belfast|dublin · GB99|H|
|british_isles_1900/bradford|2|-1.75206, 53.79391|GN:2654993|leeds · GB99|H|
|british_isles_1900/brighton|2|-0.13716, 50.82253|R:rail:gb:london_brighton|london · rail:gb:london_brighton|E|
|british_isles_1900/bristol|2|-2.59665, 51.45523|R:rail:gb:london_bristol|london · rail:gb:london_bristol|E|
|british_isles_1900/cardiff|2|-3.18000, 51.48000|GN:2653822|bristol · GB99|H|
|british_isles_1900/dublin|2|-6.24889, 53.33306|GN:2964574|liverpool · GB99|H|
|british_isles_1900/dundee|2|-2.97489, 56.46913|GN:2650752|edinburgh · GB99|H|
|british_isles_1900/hull|2|-0.33525, 53.74460|GN:2645425|york · GB99|H|
|british_isles_1900/leeds|2|-1.54785, 53.79648|GN:2644688|york · GB99|H|
|british_isles_1900/leicester|2|-1.13169, 52.63860|GN:2644668|london · GB99|H|
|british_isles_1900/nottingham|2|-1.15047, 52.95360|GN:2641170|leicester · GB99|H|
|british_isles_1900/sheffield|2|-1.46590, 53.38297|GN:2638077|manchester · GB99|H|
|british_isles_1900/southampton|2|-1.40428, 50.90395|G:southampton|london · rail:gb:london_southampton|E|
|british_isles_1900/swansea|2|-3.94323, 51.62079|GN:2636432|cardiff · GB99|H|
|country_fra/nancy|2|6.18300, 48.69300|R:rail:fr:paris_nancy|paris · rail:fr:paris_nancy|E|
|country_fra/nice|2|7.26608, 43.70313|R:rail:fr:toulon_nice|toulon · rail:fr:toulon_nice|E|
|country_fra/saint_etienne|2|4.38800, 45.43500|R:rail:fr:lyon_saint_etienne|lyon · rail:fr:lyon_saint_etienne|E|
|country_fra/toulon|2|5.93000, 43.12200|R:rail:fr:marseille_toulon|marseille · rail:fr:marseille_toulon|E|
|empire_of_japan/nagasaki|2|129.88333, 32.75000|G:nagasaki|shanghai · sea:046|E|
|german_empire/aachen|2|6.08342, 50.77664|R:rail:de:cologne_aachen|liege · rail:be:liege_aachen|E|
|german_empire/braunschweig|2|10.52677, 52.26888|R:rail:de:hanover_braunschweig|hanover · rail:de:hanover_braunschweig|E|
|german_empire/bremen|2|8.80717, 53.07582|G:bremen|hamburg · rail:de:hamburg_bremen|E|
|german_empire/breslau|2|17.03333, 51.11667|R:rail:de:berlin_breslau|berlin · rail:de:berlin_breslau|E|
|german_empire/chemnitz|2|12.91667, 50.83333|R:rail:de:leipzig_chemnitz|leipzig · rail:de:leipzig_chemnitz|E|
|german_empire/dortmund|2|7.46600, 51.51494|R:rail:de:dusseldorf_dortmund|hanover · rail:de:dortmund_hanover|E|
|german_empire/dresden|2|13.73832, 51.05089|R:rail:de:leipzig_dresden|prague · rail:ah:prague_dresden|E|
|german_empire/dusseldorf|2|6.77616, 51.22172|R:rail:de:cologne_dusseldorf|cologne · rail:de:cologne_dusseldorf|E|
|german_empire/halle|2|11.96670, 51.48330|R:rail:de:magdeburg_halle|leipzig · rail:de:halle_leipzig|E|
|german_empire/hanover|2|9.73400, 52.37500|R:rail:de:dortmund_hanover|dortmund · rail:de:dortmund_hanover|E|
|german_empire/karlsruhe|2|8.40400, 49.00900|R:rail:de:mannheim_karlsruhe|basel · rail:de:karlsruhe_basel|E|
|german_empire/kiel|2|10.13489, 54.32133|G:kiel|hamburg · rail:de:hamburg_kiel|E|
|german_empire/magdeburg|2|11.62888, 52.13081|R:rail:de:berlin_magdeburg|berlin · rail:de:berlin_magdeburg|E|
|german_empire/mainz|2|8.27100, 49.99300|R:rail:de:cologne_mainz|cologne · rail:de:cologne_mainz|E|
|german_empire/mannheim|2|8.46694, 49.48910|G:mannheim|frankfurt · rail:de:frankfurt_mannheim|E|
|german_empire/nuremberg|2|11.07675, 49.45203|R:rail:de:munich_nuremberg|munich · rail:de:munich_nuremberg|E|
|german_empire/stettin|2|14.55302, 53.42894|G:stettin|berlin · rail:de:berlin_stettin|E|
|german_empire/stuttgart|2|9.17702, 48.78232|R:rail:de:karlsruhe_stuttgart|karlsruhe · rail:de:karlsruhe_stuttgart|E|
|german_empire/ulm|2|9.99000, 48.40100|R:rail:de:stuttgart_ulm|stuttgart · rail:de:stuttgart_ulm|E|
|qing_empire/baoding|2|115.46700, 38.85100|R:rail:cn:lugouqiao_baoding|lugouqiao · rail:cn:lugouqiao_baoding|E|
|qing_empire/chongqing|2|106.55771, 29.56026|G:chongqing|hankou · river:yangtze:3|E|
|qing_empire/fuzhou|2|119.30611, 26.06139|G:fuzhou|shanghai · C99|H|
|qing_empire/jiujiang|2|116.00206, 29.70475|GN:1805179|hankou · C99|H|
|qing_empire/ningbo|2|121.54945, 29.87819|GN:1799397|shanghai · C99|H|
|qing_empire/shanhaiguan|2|119.75400, 40.01100|R:rail:cn:tangshan_shanhaiguan|tangshan · rail:cn:tangshan_shanhaiguan|E|
|qing_empire/shantou|2|116.67876, 23.35489|GN:1795940|guangzhou · C99|H|
|qing_empire/tangshan|2|118.18000, 39.63000|R:rail:cn:tangshan_shanhaiguan|shanhaiguan · rail:cn:tangshan_shanhaiguan|E|
|qing_empire/wenzhou|2|120.66682, 27.99942|GN:1791388|shanghai · C99|H|
|qing_empire/wuhu|2|118.42947, 31.35259|GN:1791236|nanjing · C99|H|
|qing_empire/wuzhou|2|111.28848, 23.48054|GN:1790840|guangzhou · C99|H|
|qing_empire/xiamen|2|118.08187, 24.47979|GN:1790645|shanghai · C99|H|
|qing_empire/yantai|2|121.44081, 37.47649|GN:1787093|shanghai · C99|H|
|qing_empire/yichang|2|111.28472, 30.71444|GN:1786764|hankou · C99|H|
|qing_empire/yingkou|2|122.23176, 40.66472|GN:2033370|shanghai · C99|H|
|qing_empire/zhenjiang|2|119.45508, 32.21086|GN:1784642|shanghai · C99|H|
|russian_empire/astrakhan|2|48.04076, 46.34968|G:astrakhan|samara · river:volga_caspian:3|E|
|russian_empire/chelyabinsk|2|61.42900, 55.15500|R:rail:ru:ufa_chelyabinsk|kurgan · rail:ru:chelyabinsk_kurgan|E|
|russian_empire/khabarovsk|2|135.07200, 48.48200|R:rail:ru:nikolsk_ussuriysky_khabarovsk|nikolsk_ussuriysky · rail:ru:nikolsk_ussuriysky_khabarovsk|E|
|russian_empire/krasnoyarsk|2|92.85300, 56.01500|R:rail:ru:novonikolayevsk_krasnoyarsk|irkutsk · rail:ru:krasnoyarsk_irkutsk|E|
|russian_empire/kurgan|2|65.33000, 55.44000|R:rail:ru:chelyabinsk_kurgan|chelyabinsk · rail:ru:chelyabinsk_kurgan|E|
|russian_empire/nikolsk_ussuriysky|2|131.95200, 43.79800|R:rail:ru:vladivostok_nikolsk_ussuriysky|khabarovsk · rail:ru:nikolsk_ussuriysky_khabarovsk|E|
|russian_empire/novonikolayevsk|2|82.92500, 55.03200|R:rail:ru:omsk_novonikolayevsk|krasnoyarsk · rail:ru:novonikolayevsk_krasnoyarsk|E|
|russian_empire/samarkand|2|66.96445, 39.65456|R:rail:transcaspian:new_bukhara_samarkand|new_bukhara · rail:transcaspian:new_bukhara_samarkand|E|
|russian_empire/ufa|2|55.96000, 54.73500|R:rail:ru:samara_ufa|samara · rail:ru:samara_ufa|E|
|russian_empire/vilna|2|25.27900, 54.68700|R:rail:ru:st_petersburg_vilna|st_petersburg · rail:ru:st_petersburg_vilna|E|
|russian_empire/vladivostok|2|131.87353, 43.10562|G:vladivostok|nikolsk_ussuriysky · rail:ru:vladivostok_nikolsk_ussuriysky|E|
|united_states_1900/albany|2|117.88369, -35.02692|G:albany|syracuse · rail:us:albany_syracuse|E|
|united_states_1900/cleveland|2|-81.69541, 41.49950|R:rail:us:erie_cleveland|toledo · rail:us:cleveland_toledo|E|
|united_states_1900/houston|2|-95.36700, 29.76300|R:rail:us:san_antonio_houston|new_orleans · rail:us:houston_new_orleans|E|
|united_states_1900/kansas_city|2|-94.58300, 39.10200|R:rail:us:chicago_kansas_city|chicago · rail:us:chicago_kansas_city|E|
|united_states_1900/los_angeles|2|-118.24368, 34.05223|R:rail:us:los_angeles_yuma|albuquerque · rail:us:albuquerque_los_angeles|E|
|united_states_1900/pittsburgh|2|-79.99589, 40.44062|R:rail:us:philadelphia_pittsburgh|philadelphia · rail:us:philadelphia_pittsburgh|E|
|united_states_1900/rochester|2|-77.61092, 43.16103|R:rail:us:syracuse_rochester|buffalo · rail:us:rochester_buffalo|E|
|united_states_1900/san_antonio|2|-98.49300, 29.42500|R:rail:us:el_paso_san_antonio|el_paso · rail:us:el_paso_san_antonio|E|
|united_states_1900/san_francisco|1|-122.39960, 37.78426|D:place:san_francisco|yokohama · sea:023|E|
|united_states_1900/toledo|2|-83.53700, 41.65300|R:rail:us:cleveland_toledo|cleveland · rail:us:cleveland_toledo|E|

### 58 个无已核具名运输腿的规划节点：逐个核哪一段

以下是**研究与建数派单**，不是已通路线。无论港口或殖民地是否有大区虚线，未核 1900-01-01 营业、地点、服务方向、实际中转与容量前，状态仍为 U；如史料否决，保留地方节点但关闭跨城下单。城市级骨架不可按“最短直线”补边。外部史料优先：当地铁路年鉴、海关/殖民地 Blue Books、港口班期与邮船表；每条要记书名/年份/页、当年地名、原货场与足额运力。

|城市键|首选核查走廊（非无停站直达）|方式|
|---|---|---|
|kingdom_of_romania/bucharest|Ploiești/Ploiești–Galați|铁路|
|republic_of_colombia_1900/bogota|Facatativá；至 Magdalena 河另接山路|铁路/陆|
|swiss_confederation/bern|Olten|铁路|
|sweden_norway_union/bergen|Voss；不可直通尚未建成的奥斯陆全线|铁路/沿海|
|country_fra/brest|Rennes 经 Saint-Brieuc|铁路|
|british_isles_1900/dover|London 经 Canterbury 或 Folkestone|铁路|
|country_fra/dunkirk|Lille 经 Hazebrouck|铁路|
|kingdom_of_belgium/kortrijk|Ghent|铁路|
|sweden_norway_union/oslo|Drammen 或 Eidsvoll；用 Christiania 时名|铁路|
|russian_empire/riga|Dünaburg/Dvinsk|铁路|
|kingdom_of_belgium/tournai|Lille 或 Mons|铁路|
|bolivia_1900/la_paz|Oruro 经高原道路；不可倒填后来的拉巴斯铁路线|道路|
|costa_rica_1900/san_jose|Limón 经大西洋铁路|铁路|
|cshapes_gw_3/sitka|Juneau 或西北沿海班船；先查当年停靠|沿海|
|cshapes_gw_402/praia|Mindelo 或达喀尔；查班期|海港|
|cshapes_gw_411/santa_isabel|Fernando Po–西非沿海港；查停靠|海港|
|cshapes_gw_420/bathurst|冈比亚河上游 Georgetown|内河|
|cshapes_gw_434/porto_novo|拉各斯/潟湖航线；查沙洲和驳运|内水|
|cshapes_gw_484/brazzaville|上游刚果河；下游不能直航 Matadi|内河|
|cshapes_gw_500/entebbe|Port Alice/维多利亚湖；查岸站与船班|湖运|
|cshapes_gw_531/asmara|Massawa 经内陆驮路；1900 不贯通阿斯马拉铁路|驮路|
|cshapes_gw_553/zomba|Blantyre–Chiromo，河陆分开|道路/内河|
|cshapes_gw_565/windhoek|Swakopmund；1900 不得假设铁路已到温得和克|道路|
|cshapes_gw_570/maseru|Ladybrand 边境接驳；先核战时通行|道路|
|cshapes_gw_572/bremersdorp|Lourenço Marques；查战时商道|道路|
|cshapes_gw_580/antananarivo|Tamatave 经东部驮运道路|陆运|
|cshapes_gw_585/saint_denis|（留尼汪）Le Port；非巴黎 Saint-Denis|铁路/港|
|cshapes_gw_625/khartoum|北岸 Khartoum North；核渡口，不画现代桥|河陆|
|cshapes_gw_65/basse_terre|Pointe-à-Pitre/小安的列斯沿岸|沿海|
|cshapes_gw_781/male|Colombo；查具名商船与淡季|海运|
|cshapes_gw_812/vientiane|湄公河本段；不可跨孔瀑直航|内河|
|cshapes_gw_815/hue|Thuận An 泻湖口；查栈桥与换船|河港|
|cshapes_gw_821/kuala_lumpur|Klang；不倒填 1901 年开港的 Port Swettenham|铁路|
|cshapes_gw_822/johor_bahru|新加坡海峡渡运；禁用 1920 年代堤道|渡运|
|cshapes_gw_850/batavia|Tanjong Priok，铁路/运河换装|铁路/水路|
|cshapes_gw_902/perth|Fremantle；应区分外港与市内仓|铁路|
|cshapes_gw_912/herbertshohe|Blanche Bay；禁止使用未开埠的新拉包尔站|沿海|
|ecuador_1900/quito|Guayaquil；高地驮道，不倒填 1908 全通铁路|陆运|
|el_salvador_1900/san_salvador|La Libertad；核实栈桥与陆路|道路/港|
|emirate_of_afghanistan/kabul|Jalalabad 商路；不增铁路|驮路|
|emirate_of_bukhara/bukhara|New Bukhara/Kagan；老城到站另计费|道路|
|ethiopian_empire/addis_ababa|Harar–Djibouti 驮运；不倒填全程铁路|驮路|
|grand_duchy_of_luxembourg/luxembourg|Thionville/Trier；审跨境换接|铁路|
|guatemala_1900/guatemala_city|Puerto San José；区分太平洋与尚未贯通的大西洋线路|铁路|
|honduras_1900/tegucigalpa|Amapala 海湾方向；不得把北部铁路移来|道路/港|
|khanate_of_khiva/khiva|Amu Darya 对应渡口；须有具体泊地|道路/内河|
|kingdom_of_bhutan/punakha|Thimphu/山道；冬夏与牲口运力另验|驮路|
|kingdom_of_greece/athens|Piraeus 已有真实铁路；货场不得等同雅典政府|铁路|
|kingdom_of_nepal/kathmandu|Birgunj/Terai 过山商道；1900 不接加德满都铁路|驮路|
|korean_empire/seoul|Chemulpo/Incheon；1899 路段终点 Noryangjin，汉江桥当日未贯通|铁/渡|
|moroccan_sultanate/fez|Tangier 驮路；不倒填摩洛哥现代铁路|驮路|
|nicaragua_1900/managua|León/Corinto；查铁路与湖运的分段接续|铁路/水路|
|persia_qajar/tehran|Rey 短线与商道；禁止画成全国铁路|铁路/驮路|
|principality_of_bulgaria/sofia|Tsaribrod–Niš；核国境手续|铁路|
|principality_of_montenegro/cetinje|Kotor 或 Bar；山路与主权边界分开|道路|
|taiwan_under_japan/taipei|Keelung；区分当时线路与后期重线|铁路|
|trucial_states/abu_dhabi|波斯湾沿岸港；核季节、船型、港湾泊地|沿海|
|venezuela_1900/caracas|La Guaira；山地铁路与港仓分开|铁路|

## 附表 B｜原 42 个无站市场：去掉所有跨城最近站兜底

旧值直接引用审计；41 个法国城市各选同名真实站，坐标为 SNCF 线路轴位置，可能不是 1900 站房或货场正门；UIC/线路号是今天定位索引，不是旧车次。筛选同名或明确复名的站，以大圆距离最近者打破多记录平局，不把全市最近的无关站当证据。最后一列为按实际走行复验的本地上限。Córdoba 经同经济单元、同城实体和站别名解析，不是跨城路。

|本地城|旧靠站|旧 km|本站候选|UIC/线号或接点|候选位置经纬|市点→候选 km|1900 走廊待接入|上限 km|
|---|---|---|---|---|---|---|---|---|
|abbeville|place:rouen|90.6|Abbeville|87317362/311000|1.82553, 50.10085|0.86|Amiens–Abbeville；Somme|≤5|
|amiens|place:lille|97.3|Amiens|87313874/311000|2.31024, 49.88992|1.34|Paris-Nord–Longueau–Amiens|≤5|
|argentan|place:le_havre|83.9|Argentan|87444539/430000|-0.02579, 48.73858|0.77|Paris–Granville 经 Dreux、Argentan|≤5|
|arras|place:lille|42.2|Arras|87342014/301000|2.78188, 50.28670|0.70|巴黎—里尔北方干线|≤5|
|auxerre|place:paris|148.1|Auxerre-St-Gervais|87683573/753000|3.58547, 47.79761|1.15|Auxerre–Laroche-Migennes–Sens|≤5|
|beauvais|place:paris|67.0|Beauvais|87313510/325000|2.09000, 49.42629|0.92|Beauvais–Persan–Paris-Nord|≤5|
|bernay|place:rouen|53.6|Bernay|87444299/366000|0.59893, 49.08721|0.19|Mantes–Cherbourg 干线|≤5|
|blois|place:paris|159.5|Blois-Chambord|87574004/570000|1.32361, 47.58536|1.08|Orléans–Blois–Tours|≤5|
|bourges|place:paris|197.2|Bourges|87576207/690000|2.39432, 47.09462|1.33|Bourges–Vierzon–Orléans|≤5|
|caen|place:le_havre|48.2|Caen|87444000/366000|-0.34246, 49.17765|1.52|Paris–Cherbourg 干线|≤5|
|cambrai|place:lille|51.9|Cambrai|87345520/259000|3.24377, 50.17574|0.64|Cambrai–Aubigny-au-Bac–Douai|≤5|
|chalons_sur_marne|hub:country_fra:reims|42.5|Châlons-en-Champagne|87174003/070000|4.34900, 48.95525|1.34|Paris–Strasbourg 干线|≤5|
|chantilly|place:paris|38.6|Chantilly-Gouvieux|87276113/272000|2.45946, 49.18721|1.19|巴黎北站–Creil|≤5|
|chartres|place:paris|78.1|Chartres|87394007/420000|1.48217, 48.44927|0.59|Paris-Montparnasse–Chartres–Le Mans|≤5|
|chateau_thierry|hub:country_fra:reims|51.6|Château-Thierry|87116582/070000|3.40979, 49.03784|1.07|巴黎东站–Épernay|≤5|
|compiegne|place:paris|71.3|Compiègne|87276691/317000|2.82357, 49.42210|0.50|Creil–Compiègne|≤5|
|cordoba|hub:argentina_1900:córdoba|0.0|Córdoba|同名铁路端|-64.18424, -31.39801|0.00|同城重音别名；保留原铁路行|≤5|
|dieppe|place:rouen|53.2|Dieppe|87415018/330000|1.08100, 49.92103|0.24|Dieppe–Malaunay–Rouen|≤5|
|douai|place:lille|28.8|Douai|87345009/272000|3.09045, 50.37185|0.81|Douai–Lille|≤5|
|dreux|place:paris|73.5|Dreux|87393488/395000|1.37048, 48.73106|0.70|巴黎–Dreux–Granville|≤5|
|epernay|hub:country_fra:reims|25.5|Epernay|87171553/070000|3.96014, 49.04640|0.71|Épernay–Reims|≤5|
|etampes|place:paris|48.9|Étampes|87545137/570000|2.15764, 48.43608|0.36|Paris-Austerlitz–Orléans|≤5|
|evreux|place:rouen|46.7|Évreux-Embranchement|87387001/366000|1.15056, 49.01840|0.64|Mantes–Cherbourg|≤5|
|fontainebleau|place:paris|56.0|Fontainebleau-Avon|87682211/830000|2.72723, 48.41752|2.10|Paris–Lyon；Avon 站|≤5|
|laon|hub:country_fra:reims|44.0|Laon|87296012/082000|3.62459, 49.57071|0.87|Soissons–Laon|≤5|
|le_mans|place:nantes|157.9|Le Mans|87396002/420000|0.19535, 47.99468|0.98|Le Mans–Tours|≤5|
|lisieux|place:le_havre|39.7|Lisieux|87444265/390000|0.23155, 49.13876|0.89|Lisieux–Bernay–Évreux|≤5|
|mantes|place:paris|48.8|Mantes-la-Jolie|87381509/334000|1.70413, 48.98933|0.93|Mantes–Rouen|≤5|
|meaux|place:paris|40.2|Meaux|87116103/070000|2.87341, 48.95687|0.54|Paris-Est–Meaux|≤5|
|melun|place:paris|41.0|Melun|87682005/830000|2.65326, 48.52787|1.98|Paris–Melun–Montereau|≤5|
|montargis|place:paris|99.6|Montargis|87684001/750000|2.74310, 48.00692|1.36|Montargis–Moret–Paris|≤5|
|orleans|place:paris|111.1|Orléans|87543009/569000|1.90476, 47.90815|0.63|Les Aubrais–Paris-Austerlitz；非奥赛|≤5|
|pontoise|place:paris|28.3|Pontoise|87276139/330000|2.09559, 49.04673|0.49|Paris-Nord–Pontoise|≤5|
|rambouillet|place:paris|45.0|Rambouillet|87393314/420000|1.83127, 48.64325|0.11|Paris–Chartres|≤5|
|saint_denis|place:paris|8.8|St-Denis|87271015/272000|2.34556, 48.93511|0.61|Saint-Denis–Paris-Nord|≤5|
|saint_quentin|hub:country_fra:reims|84.1|St-Quentin|87296004/242000|3.29647, 49.83950|1.22|St-Quentin–Tergnier–Compiègne|≤5|
|sens|place:paris|100.4|Sens|87683003/830000|3.26736, 48.19882|1.19|Sens–Montereau–Melun|≤5|
|soissons|hub:country_fra:reims|52.7|Soissons|87271817/229000|3.33842, 49.36905|1.77|Soissons–Crépy-en-Valois–Paris|≤5|
|tours|place:nantes|171.3|Tours|87571000/564300|0.69416, 47.38915|0.97|Tours–Blois–Orléans|≤5|
|troyes|hub:country_fra:reims|107.3|Troyes|87118000/001000|4.06507, 48.29557|1.60|Troyes–Longueville–Paris-Est|≤5|
|valenciennes|place:lille|44.7|Valenciennes|87343004/254000|3.51557, 50.36210|0.75|Valenciennes–Somain–Douai|≤5|
|versailles|place:paris|17.0|Versailles-Chantiers|87393009/420000|2.13615, 48.79552|0.91|Versailles-Chantiers–Rambouillet|≤5|

最远四条不只看今日同名站：[布尔日 1847 年至 Vierzon 的客货铁路](https://www.departement18.fr/dossier-pedagogique-bourges/fiches/fiche3.php)、[Blois 市档案：1846 车站/货运](https://archives.blois.fr/article.php?laref=138&titre=la-gare)、[Tours 1896–98 年车站建筑](https://pop.culture.gouv.fr/notice/merimee/IA00071364)、[Le Mans 市档案 1854 车站](https://archive.lemans.fr/fileadmin/contributeurs/musees/images/carre/expo_faubourgs_dossier.pdf#page=8)及[1858 Tours–Le Mans 线路](https://pop.culture.gouv.fr/notice/merimee/IA37000237)。全表 41 个同城法国候选均 ≤2.10 km；公路实际 ≤5 km、当年货运能力或地块未经一一证明，未通过不得开通。巴黎营业站不可取 [1900 年晚些时候才启用的 Gare d’Orsay](https://pop.culture.gouv.fr/notice/merimee/PA00088689)。

## 附表 C｜5 km 全扫描与官署证据缺口

筛查范围：180 城市市场、151 辖域指针、54 官署、32 运输城市、51 港、246 条铁路的两端、167 个网关、64 个航线几何的首末点。匹配键为历史辖域+同城别名；候选大于 5 km（严格 >，不是四舍五入后判定）列下表。每个城市/字段对取**最大**且保留两项源键/经纬；同类可有多条铁路/海线，不把同一城市重复当多座城市。D=市场显示，T=运输城，R=铁路目录定位，P=港，S=海路几何端，G=通道字典候选，C=政治单元首都参考，O=按驻地关联的首都代理（不是独立建筑坐标）。同城有 **9** 座出现阈值差；另有 1 对 Albany 是重名假匹配；另见附表 B 的 41 处**异城旧回退**。三者不相加为互斥受害市场数。

|城市键|差值解释与本期处理|
|---|---|
|british_isles_1900/london|真泰晤士码头可在城外；保留港，加岸运分段。|
|united_states_1900/albany|排除同名异国：G 是西澳，R 是纽约州。禁用只按城市拼写的回退。|
|empire_of_japan/tokyo|查新桥/当年货场与旧城；官署城不是站址，按历史城市街路接驳。|
|qing_empire/tianjin|查老城、租界与线路起点；老城、市站、港仓不能合成一个点。|
|argentina_1900/buenos_aires|优先纠正单元首都参考点，再核官方建筑和港/站的真实位置；不移动港随错首都。|
|khedivate_of_egypt/alexandria|单查实际海运几何/进港引航点；保留海路，不把海上端点当城中心。|
|cshapes_gw_901/sydney|殖民地行政参考≠货港落点；船运/铁路按独立站台复核。|
|cshapes_gw_750/kolkata|Calcutta/Kolkata 同城、治所与具体码头分开核；不使用辖域几何中心。|
|ottoman_empire/istanbul|保留官署绑定 8459；8458 是点命中显示层。运输城 (28.5,41.1) 迁离旧占位，分开核实城市和码头。|
|uruguay_1900/montevideo|市点与首都代理有偏；按当时城市定位，码头独立。|

|城市键|字段对|源一|坐标一|源二|坐标二|大圆 km|
|---|---|---|---|---|---|---|
|british_isles_1900/london|P–R|R:rail:gb:london_birmingham|-0.12760,51.50720|P:port_london|0.00000,51.50000|8.87|
|british_isles_1900/london|R–S|R:rail:gb:london_birmingham|-0.12760,51.50720|S:shipping_channel|0.00760,51.50551|9.36|
|british_isles_1900/london|D–P|D:place:london|-0.11867,51.50194|P:port_london|0.00000,51.50000|8.22|
|british_isles_1900/london|D–S|D:place:london|-0.11867,51.50194|S:shipping_channel|0.00760,51.50551|8.75|
|british_isles_1900/london|C–P|P:port_london|0.00000,51.50000|C:british_isles_1900|-0.11667,51.50000|8.08|
|british_isles_1900/london|O–P|P:port_london|0.00000,51.50000|O:place:london|-0.11667,51.50000|8.08|
|british_isles_1900/london|G–P|P:port_london|0.00000,51.50000|G:london|-0.12574,51.50853|8.75|
|british_isles_1900/london|C–S|C:british_isles_1900|-0.11667,51.50000|S:shipping_channel|0.00760,51.50551|8.62|
|british_isles_1900/london|O–S|O:place:london|-0.11667,51.50000|S:shipping_channel|0.00760,51.50551|8.62|
|british_isles_1900/london|G–S|G:london|-0.12574,51.50853|S:shipping_channel|0.00760,51.50551|9.23|
|united_states_1900/albany|G–R|R:rail:us:new_york_albany|-73.75600,42.65200|G:albany|117.88369,-35.02692|18700.05|
|empire_of_japan/tokyo|D–R|R:rail:jp:tokyo_yokohama|139.69170,35.68950|D:place:tokyo|139.74946,35.68696|5.22|
|empire_of_japan/tokyo|C–R|R:rail:jp:tokyo_yokohama|139.69170,35.68950|C:empire_of_japan|139.75100,35.68500|5.38|
|empire_of_japan/tokyo|O–R|R:rail:jp:tokyo_yokohama|139.69170,35.68950|O:place:tokyo|139.75100,35.68500|5.38|
|qing_empire/tianjin|D–R|R:rail:cn:lugouqiao_tianjin|117.17667,39.14222|D:place:tianjin|117.19661,39.08277|6.83|
|qing_empire/tianjin|D–G|D:place:tianjin|117.19661,39.08277|G:tianjin|117.17667,39.14222|6.83|
|argentina_1900/buenos_aires|C–R|R:rail:ar:buenos_aires_campana|-58.38160,-34.60370|C:argentina_1900|-58.67250,-34.58750|26.69|
|argentina_1900/buenos_aires|O–R|R:rail:ar:buenos_aires_campana|-58.38160,-34.60370|O:place:buenos_aires|-58.67250,-34.58750|26.69|
|argentina_1900/buenos_aires|C–D|D:place:buenos_aires|-58.43251,-34.61071|C:argentina_1900|-58.67250,-34.58750|22.12|
|argentina_1900/buenos_aires|D–O|D:place:buenos_aires|-58.43251,-34.61071|O:place:buenos_aires|-58.67250,-34.58750|22.12|
|argentina_1900/buenos_aires|C–P|P:port_buenos_aires|-58.38160,-34.60370|C:argentina_1900|-58.67250,-34.58750|26.69|
|argentina_1900/buenos_aires|O–P|P:port_buenos_aires|-58.38160,-34.60370|O:place:buenos_aires|-58.67250,-34.58750|26.69|
|khedivate_of_egypt/alexandria|D–S|D:place:alexandria|29.94805,31.20197|S:shipping_mediterranean|29.87200,31.21200|7.32|
|cshapes_gw_901/sydney|C–R|R:rail:au:sydney_albury|151.21255,-33.87137|C:cshapes_gw_901|151.18500,-33.92000|5.98|
|cshapes_gw_901/sydney|C–D|D:place:sydney|151.21255,-33.87137|C:cshapes_gw_901|151.18500,-33.92000|5.98|
|cshapes_gw_901/sydney|C–P|P:port_sydney|151.21255,-33.87137|C:cshapes_gw_901|151.18500,-33.92000|5.98|
|cshapes_gw_750/kolkata|C–D|D:place:kolkata|88.36913,22.56958|C:cshapes_gw_750|88.32470,22.49500|9.47|
|cshapes_gw_750/kolkata|C–P|P:port_kolkata|88.36304,22.56263|C:cshapes_gw_750|88.32470,22.49500|8.49|
|cshapes_gw_750/kolkata|C–G|C:cshapes_gw_750|88.32470,22.49500|G:kolkata|88.36304,22.56263|8.49|
|ottoman_empire/istanbul|P–T|T:istanbul|28.50000,41.10000|P:port_istanbul|28.94966,41.01384|38.90|
|ottoman_empire/istanbul|C–T|T:istanbul|28.50000,41.10000|C:ottoman_empire|28.97950,41.01510|41.30|
|ottoman_empire/istanbul|O–T|T:istanbul|28.50000,41.10000|O:place:istanbul|28.97950,41.01510|41.30|
|ottoman_empire/istanbul|D–T|T:istanbul|28.50000,41.10000|D:place:istanbul|28.97428,41.01760|40.81|
|uruguay_1900/montevideo|C–P|P:port_montevideo|-56.18682,-34.90538|C:uruguay_1900|-56.17080,-34.85810|5.46|
|uruguay_1900/montevideo|O–P|P:port_montevideo|-56.18682,-34.90538|O:hub:uruguay_1900:montevideo|-56.17080,-34.85810|5.46|
|uruguay_1900/montevideo|C–D|C:uruguay_1900|-56.17080,-34.85810|D:place:montevideo|-56.18682,-34.90538|5.46|
|uruguay_1900/montevideo|D–O|O:hub:uruguay_1900:montevideo|-56.17080,-34.85810|D:place:montevideo|-56.18682,-34.90538|5.46|

### 九城对应的修改候选（经纬不是已测楼门）

|城市|拟锚 [lon,lat]|物理终端|动作与阻断|
|---|---|---|---|
|伦敦|−0.118668,51.501941|港 0.00000,51.50000|城市锚留原处；验实有驳船/岸路，不给 ≥8 km 免费步行|
|东京|139.749462,35.686963|待录旧新桥货场|目录 139.6917,35.6895 不是历史货站证据；暂不作同城装车|
|天津|117.196607,39.082772|核老龙头站/租界岸线|现 rail/gateway 117.17667,39.14222；不把旧城点与租界港码头压成一点|
|布宜诺斯艾利斯|−58.38160,−34.60370（候选城市基准）|港务地块需独立补点|首都代理 −58.6725,−34.5875 明显在西；用 Plaza de Mayo/Casa Rosada 同期地块校政府，不用城市点冒充港房|
|亚历山大|29.94805,31.201965|港 29.92,31.2，进港线另存|海上几何端不得反填陆地政府|
|悉尼|151.212548,−33.871373|同值只能证明登记相同|地区政府与货物分别有址后才认可；首都代理差 6 km|
|加尔各答|88.369126,22.569579|港 88.36304,22.56263|舍弃远离市区的首都参考，不改库存|
|伊斯坦布尔|28.974277,41.017602|港 28.94966,41.01384|8459 权属不变；城市终端重绑、港单独保留；8458 展示反查单列|
|蒙得维的亚|−56.186823,−34.905376|市/港当前同值，须独立验真|核对旧首都代理纬度；不得借修点生成新港仓|

17 个只以 hub 表示且没有独立同城显示点的城市市场（同城 Rosario 有另一条显式记录），不得填 0：`center:hub:cshapes_gw_590:port_louis`、`center:hub:dominion_of_canada:halifax`、`center:hub:dominion_of_canada:ottawa`、`center:hub:kingdom_of_denmark:copenhagen`、`center:hub:kingdom_of_portugal:lisbon`、`center:hub:kingdom_of_romania:bucharest`、`center:hub:kingdom_of_spain:madrid`、`center:hub:mexican_republic:mexico_city`、`center:hub:mexican_republic:veracruz`、`center:hub:republic_of_colombia_1900:bogota`、`center:hub:sultanate_of_zanzibar:zanzibar_city`、`center:hub:swiss_confederation:basel`、`center:hub:swiss_confederation:bern`、`center:hub:united_states_1900:baltimore`、`center:hub:united_states_1900:buffalo`、`center:hub:united_states_1900:detroit`、`center:hub:united_states_1900:memphis`。54 个官署的座次/区号见下；40 个 hub 驻地无显式区表键。官署表**没有单独的建筑测量坐标**，54/54 均不得验收为“官署楼门与车站实测同格”。有同期来源前用座城代理并在 UI 区分；海牙政府/阿姆斯特丹名义首都等必须双键登记，不靠首都字段覆盖机关。

|政体|官署声明座城|官署区|显式区|显示层候选|政治首都代理经纬（不可充作楼门）|基线核对|
|---|---|---|---|---|---|---|
|argentina_1900|place:buenos_aires|1517|1517|1517,9371|-58.67250,-34.58750|一致|
|austria_hungary|place:vienna|1594|1594|1593,1594,9372|16.36670,48.20000|一致|
|bolivia_1900|hub:bolivia_1900:la_paz|2073|—|2073,9374|-68.15000,-16.50000|驻地未写显式表|
|brazil_1900|place:rio_de_janeiro|9589|9589|9589,9375|-43.19640,-22.90830|一致|
|british_isles_1900|place:london|531|531|531,1254,9376|-0.11667,51.50000|一致|
|chile_1900|hub:chile_1900:santiago|2413|—|2413,9377|-70.66670,-33.45000|驻地未写显式表|
|congo_free_state|hub:congo_free_state:boma|2578|—|2577|13.05000,-5.82999|驻地未写显式表；官署区与点位图层不一致|
|costa_rica_1900|hub:costa_rica_1900:san_jose|2761|—|2761,9380|-84.08330,9.93333|驻地未写显式表|
|country_fra|place:paris|297|297|297,436,438,9381|2.33333,48.86670|一致|
|dominican_republic_1900|hub:dominican_republic_1900:santo_domingo|2968|—|2968,9465|-69.90000,18.46670|驻地未写显式表|
|ecuador_1900|hub:ecuador_1900:quito|3081|—|3081,9467|-78.50000,-0.21667|驻地未写显式表|
|el_salvador_1900|hub:el_salvador_1900:san_salvador|7636|—|7636,9468|-89.20310,13.70860|驻地未写显式表|
|emirate_of_afghanistan|hub:emirate_of_afghanistan:kabul|1327|—|1327,9469|69.18330,34.51670|驻地未写显式表|
|empire_of_japan|place:tokyo|9544|9544|9544,9471|139.75100,35.68500|一致|
|ethiopian_empire|hub:ethiopian_empire:addis_ababa|3295|—|3295,3299,9472|38.77510,9.01393|驻地未写显式表|
|german_empire|place:berlin|573|573|573,572,9473|13.40000,52.51670|一致|
|grand_duchy_of_luxembourg|hub:grand_duchy_of_luxembourg:luxembourg|5461|—|5461,596,9474|6.13000,49.61170|驻地未写显式表|
|guatemala_1900|hub:guatemala_1900:guatemala_city|4103|—|4103,9475|-90.52690,14.62110|驻地未写显式表|
|haiti_1900|hub:haiti_1900:port_au_prince|4286|—|4286,9476|-72.33500,18.53920|驻地未写显式表|
|honduras_1900|hub:honduras_1900:tegucigalpa|4192|—|4192,9477|-87.21670,14.10000|驻地未写显式表|
|kingdom_of_belgium|place:brussels|1726|1726|1726,1727,9481|4.33333,50.83330|一致|
|kingdom_of_bhutan|hub:kingdom_of_bhutan:thimphu|2200|—|2200,9482|89.60000,27.48330|驻地未写显式表|
|kingdom_of_denmark|hub:kingdom_of_denmark:copenhagen|2918|—|2918|12.56700,55.67700|驻地未写显式表；官署区归属不一致|
|kingdom_of_greece|hub:kingdom_of_greece:athens|4043|—|4043,9484|23.73330,37.98330|驻地未写显式表|
|kingdom_of_italy|place:rome|4763|4763|4763,9485|12.48330,41.90000|一致|
|kingdom_of_nepal|hub:kingdom_of_nepal:kathmandu|6589|—|6589,9486|85.31670,27.71670|驻地未写显式表|
|kingdom_of_netherlands|hub:kingdom_of_netherlands:amsterdam|6503|—|6503,9487|4.91667,52.35000|驻地未写显式表|
|kingdom_of_portugal|hub:kingdom_of_portugal:lisbon|7140|—|7140|-9.13333,38.71670|驻地未写显式表；官署区归属不一致|
|kingdom_of_romania|hub:kingdom_of_romania:bucharest|7231|—|7231,7299,9489|26.10000,44.43330|驻地未写显式表|
|kingdom_of_serbia|hub:kingdom_of_serbia:belgrade|7751|—|7751,9490|20.46810,44.81860|驻地未写显式表|
|kingdom_of_siam|hub:kingdom_of_siam:bangkok|8232|—|8232,9491|100.51700,13.75000|驻地未写显式表|
|kingdom_of_spain|hub:kingdom_of_spain:madrid|3215|—|3215,9492|-3.68333,40.40000|驻地未写显式表|
|korean_empire|hub:korean_empire:seoul|5120|—|5118,5120,9493|127.00000,37.56640|驻地未写显式表|
|mexican_republic|hub:mexican_republic:mexico_city|9613|—|9613,9497|-99.13860,19.43420|驻地未写显式表|
|moroccan_sultanate|hub:moroccan_sultanate:rabat|5608|—|5608,9498|-6.83000,34.02000|驻地未写显式表|
|nicaragua_1900|hub:nicaragua_1900:managua|6479|—|6479,9499|-86.26830,12.15080|驻地未写显式表|
|ottoman_empire|place:istanbul|8459|8459|8458|28.97950,41.01510|官署区与点位图层不一致|
|paraguay_1900|hub:paraguay_1900:asuncion|7177|—|7177,9502|-57.66670,-25.26670|驻地未写显式表|
|persia_qajar|hub:persia_qajar:tehran|4540|—|4540,9503|51.42440,35.67190|驻地未写显式表|
|peru_1900|hub:peru_1900:lima|6783|—|6783,9504|-77.05000,-12.05000|驻地未写显式表|
|principality_of_bulgaria|hub:principality_of_bulgaria:sofia|1874|—|1874,9517|23.31670,42.68330|驻地未写显式表|
|principality_of_montenegro|hub:principality_of_montenegro:cetinje|6050|—|6050,9518|18.91160,42.39310|驻地未写显式表|
|qing_empire|place:beijing|9715|9715|9715,9519|116.38800,39.92890|一致|
|republic_of_colombia_1900|hub:republic_of_colombia_1900:bogota|2662|—|2662,9520|-74.08330,4.60000|驻地未写显式表|
|republic_of_liberia|hub:republic_of_liberia:monrovia|5282|—||-10.80470,6.31056|驻地未写显式表；官署区与点位图层不一致|
|russian_empire|place:st_petersburg|1121|1121|1121,1174,9522|30.31600,59.93900|一致|
|south_african_republic|place:pretoria|9290|9290|9290,9523|28.22940,-25.70690|一致|
|sultanate_of_muscat_oman|hub:sultanate_of_muscat_oman:masqat|6685|—|6686,9512|58.59330,23.61330|驻地未写显式表；官署区与点位图层不一致；官署区归属不一致|
|sultanate_of_zanzibar|hub:sultanate_of_zanzibar:zanzibar_city|8630|—|8629|39.19560,-6.16698|驻地未写显式表；官署区与点位图层不一致|
|sweden_norway_union|hub:sweden_norway_union:stockholm|8030|—|8030,9526|18.07450,59.33990|驻地未写显式表|
|swiss_confederation|hub:swiss_confederation:bern|2379|—|2379,9527|7.46667,46.91670|驻地未写显式表|
|united_states_1900|place:washington|9643|9643|9643,9529|-77.03670,38.89500|一致|
|uruguay_1900|hub:uruguay_1900:montevideo|8876|—|8876,9530|-56.17080,-34.85810|驻地未写显式表|
|venezuela_1900|hub:venezuela_1900:caracas|9058|—|9058,9531|-66.91670,10.50000|驻地未写显式表|

伊斯坦布尔实现顺序：锁住原组织/行政主键与现金、库存；用正确城市物理锚复核 8459 以及最高精度栅格，明确 8458 的非权属展示层；把城市货运占位改为经核城站，保留真实码头 (28.94966,41.01384)，再核 `sea:013/sea:040` 首尾与本地腿。伦敦等真实外港同样不能“为了全绿”平移港口。Boma 2578/2577、Zanzibar 8630/8629、Masqat 6685/6686/9512、Monrovia 5282 未命中是**区域归属/展示层**问题，不是量出 >5 km。两条 Chiasso–Como 端缺该行坐标、13 个轨端初筛以及无航段的 Brest/Bordeaux/Calais 港牌，仍逐条对照[父报告附录 A](../audits/1900_gameplay_data_audit.md)；必须区分无点、无服务及真正海陆错绑。

## 附表 D｜138 家首批硬缺的逐厂执行单

单位：原料为毫单位；D90 列是有完工的日数，0 为重点；“直连”是已知足量/未见货架数；“现金/工资”是 D0 可用自有金和七日名义工资。所有标号为首派而非已经修复。

|厂键|原市场|缺何料|缺口/一批|直连够/未知|D90|现金/工资|首派|操作/具名对照|
|---|---|---|---|---|---|---|---|---|
|market_opening_market_center_hub_dominion_of_canada_halifax_flour_mill|center:hub:dominion_of_canada:halifax|wheat|8784/10000|0 / 1|0|7060/5264|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_hub_kingdom_of_spain_madrid_cotton_mill|center:hub:kingdom_of_spain:madrid|raw_cotton|198/5000|1 / 0|0|17502/35063|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_hub_mexican_republic_mexico_city_cotton_mill|center:hub:mexican_republic:mexico_city|raw_cotton|2088/5000|1 / 1|0|8694/17528|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_hub_mexican_republic_veracruz_oil_press|center:hub:mexican_republic:veracruz|oilseeds|6969/8000|0 / 2|0|4923/3486|U|补 2 个未采样货架及可预订多跳运力|
|market_opening_market_center_hub_united_states_1900_baltimore_cotton_mill|center:hub:united_states_1900:baltimore|raw_cotton|4537/5000|0 / 2|0|5860/11690|M|center:place:boston；对照 amoskeag，19 天|
|market_opening_market_center_hub_united_states_1900_buffalo_flour_mill|center:hub:united_states_1900:buffalo|wheat|9912/10000|0 / 1|0|2820/2107|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_hub_united_states_1900_detroit_wool_mill|center:hub:united_states_1900:detroit|wool|4184/5000|0 / 2|0|8980/10416|U|补 2 个未采样货架及可预订多跳运力|
|market_opening_market_center_hub_united_states_1900_memphis_cotton_mill|center:hub:united_states_1900:memphis|raw_cotton|4523/5000|0 / 2|0|5854/11690|M|center:place:boston；对照 amoskeag，19 天|
|market_opening_market_center_place_amiens_oil_press|center:place:amiens|oilseeds|7876/8000|0 / 10|0|3302/2324|R|place:lille 97.3 km → 本城站|
|market_opening_market_center_place_antwerp_flour_mill|center:place:antwerp|wheat|7792/10000|0 / 4|0|5636/4214|U|补 4 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_argentan_flour_mill|center:place:argentan|wheat|9808/10000|0 / 8|0|2822/2107|R|place:le_havre 83.9 km → 本城站|
|market_opening_market_center_place_arras_flour_mill|center:place:arras|wheat|9736/10000|0 / 25|0|8466/6321|R|place:lille 42.2 km → 本城站|
|market_opening_market_center_place_bernay_oil_press|center:place:bernay|oilseeds|34/80|20 / 6|0|663/455|R|place:rouen 53.6 km → 本城站|
|market_opening_market_center_place_birmingham_wool_mill|center:place:birmingham|wool|1675/5000|0 / 2|0|17948/20832|M|center:place:york；对照 salts，1 天|
|market_opening_market_center_place_blois_oil_press|center:place:blois|oilseeds|7843/8000|0 / 20|0|3302/2324|R|place:paris 159.5 km → 本城站|
|market_opening_market_center_place_bourges_flour_mill|center:place:bourges|wheat|9331/10000|0 / 36|0|7055/5264|R|place:paris 197.2 km → 本城站|
|market_opening_market_center_place_brest_flour_mill|center:place:brest|wheat|9367/10000|0 / 0|0|5644/4214|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_caen_flour_mill|center:place:caen|wheat|9657/10000|0 / 8|0|4233/3157|R|place:le_havre 48.2 km → 本城站|
|market_opening_market_center_place_calais_oil_press|center:place:calais|oilseeds|7877/8000|0 / 5|0|3302/2324|M|center:place:le_havre；对照 market_opening_market_center_place_le_havre_oil_press，1 天|
|market_opening_market_center_place_chalons_sur_marne_flour_mill|center:place:chalons_sur_marne|wheat|9547/10000|0 / 25|0|4233/3157|R|hub:country_fra:reims 42.5 km → 本城站|
|market_opening_market_center_place_chantilly_oil_press|center:place:chantilly|oilseeds|39/80|19 / 20|0|612/420|R|place:paris 38.6 km → 本城站|
|market_opening_market_center_place_compiegne_oil_press|center:place:compiegne|oilseeds|42/80|17 / 20|0|561/385|R|place:paris 71.3 km → 本城站|
|market_opening_market_center_place_denver_flour_mill|center:place:denver|wheat|9879/10000|0 / 0|0|4227/3157|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_dreux_oil_press|center:place:dreux|oilseeds|55/80|16 / 20|0|374/259|R|place:paris 73.5 km → 本城站|
|market_opening_market_center_place_edinburgh_wool_mill|center:place:edinburgh|wool|3621/5000|0 / 2|0|8974/10416|M|center:place:york；对照 salts，1 天|
|market_opening_market_center_place_etampes_oil_press|center:place:etampes|oilseeds|41/80|18 / 20|0|578/392|R|place:paris 48.9 km → 本城站|
|market_opening_market_center_place_evreux_oil_press|center:place:evreux|oilseeds|15/80|23 / 6|0|952/651|R|place:rouen 46.7 km → 本城站|
|market_opening_market_center_place_fontainebleau_oil_press|center:place:fontainebleau|oilseeds|46/80|17 / 20|0|510/350|R|place:paris 56.0 km → 本城站|
|market_opening_market_center_place_ghent_flour_mill|center:place:ghent|wheat|7843/10000|0 / 5|0|5636/4214|U|补 5 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_hamburg_wool_mill|center:place:hamburg|wool|1798/5000|1 / 3|0|31416/36449|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_kolkata_cotton_mill|center:place:kolkata|raw_cotton|4147/5000|2 / 3|0|43455/87654|D|复核 2 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_kortrijk_flour_mill|center:place:kortrijk|wheat|8315/10000|0 / 1|0|4227/3157|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_le_mans_flour_mill|center:place:le_mans|wheat|9676/10000|0 / 22|0|4233/3157|R|place:nantes 157.9 km → 本城站|
|market_opening_market_center_place_lisieux_oil_press|center:place:lisieux|oilseeds|32/80|6 / 3|0|697/476|R|place:le_havre 39.7 km → 本城站|
|market_opening_market_center_place_lyon_wool_mill|center:place:lyon|wool|2664/5000|0 / 20|0|17984/20832|U|补 20 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_mantes_oil_press|center:place:mantes|oilseeds|57/80|15 / 20|0|340/231|R|place:paris 48.8 km → 本城站|
|market_opening_market_center_place_marseille_wool_mill|center:place:marseille|wool|3908/5000|0 / 5|0|8992/10416|U|补 5 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_meaux_oil_press|center:place:meaux|oilseeds|19/80|24 / 20|0|884/602|R|place:paris 40.2 km → 本城站|
|market_opening_market_center_place_melun_oil_press|center:place:melun|oilseeds|10/80|24 / 20|0|1020/700|R|place:paris 41.0 km → 本城站|
|market_opening_market_center_place_milan_wool_mill|center:place:milan|wool|2123/5000|0 / 0|0|13437/15624|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_montargis_oil_press|center:place:montargis|oilseeds|25/80|23 / 20|0|799/546|R|place:paris 99.6 km → 本城站|
|market_opening_market_center_place_moscow_wool_mill|center:place:moscow|wool|4251/5000|0 / 1|0|26964/31248|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_munich_wool_mill|center:place:munich|wool|2467/5000|0 / 0|0|26928/31248|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_nantes_wool_mill|center:place:nantes|wool|3923/5000|0 / 22|0|8992/10416|U|补 22 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_oakland_cotton_mill|center:place:oakland|raw_cotton|4500/5000|0 / 1|0|5860/11690|M|center:place:boston；对照 amoskeag，19 天|
|market_opening_market_center_place_ogden_oil_press|center:place:ogden|oilseeds|7950/8000|0 / 0|0|3298/2324|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_omaha_flour_mill|center:place:omaha|wheat|9757/10000|0 / 0|0|7040/5264|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_omsk_flour_mill|center:place:omsk|wheat|9814/10000|0 / 0|0|5640/4214|M|center:place:irkutsk；对照 market_opening_market_center_place_irkutsk_flour_mill，3 天|
|market_opening_market_center_place_orleans_oil_press|center:place:orleans|oilseeds|11/80|24 / 20|0|1003/686|R|place:paris 111.1 km → 本城站|
|market_opening_market_center_place_pontoise_oil_press|center:place:pontoise|oilseeds|17/80|24 / 20|0|918/630|R|place:paris 28.3 km → 本城站|
|market_opening_market_center_place_pretoria_flour_mill|center:place:pretoria|wheat|3013/10000|0 / 2|0|11176/8428|U|补 2 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_rambouillet_oil_press|center:place:rambouillet|oilseeds|52/80|16 / 20|0|408/280|R|place:paris 45.0 km → 本城站|
|market_opening_market_center_place_reims_flour_mill|center:place:reims|wheat|9813/10000|0 / 25|0|2822/2107|U|补 25 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_riga_wool_mill|center:place:riga|wool|4591/5000|0 / 1|0|17976/20832|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_rome_wool_mill|center:place:rome|wool|2271/5000|0 / 1|0|13437/15624|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_rouen_oil_press|center:place:rouen|oilseeds|7853/8000|0 / 6|0|3302/2324|M|center:place:le_havre；对照 market_opening_market_center_place_le_havre_oil_press，1 天|
|market_opening_market_center_place_salt_lake_city_oil_press|center:place:salt_lake_city|oilseeds|68/80|0 / 0|0|476/322|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_samara_wool_mill|center:place:samara|wool|4692/5000|0 / 0|0|13482/15624|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_santos_cotton_mill|center:place:santos|raw_cotton|3712/5000|1 / 1|0|5796/11690|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_sens_oil_press|center:place:sens|oilseeds|23/80|24 / 20|0|833/567|R|place:paris 100.4 km → 本城站|
|market_opening_market_center_place_st_louis_cotton_mill|center:place:st_louis|raw_cotton|3952/5000|0 / 0|0|11716/23373|M|center:place:boston；对照 amoskeag，19 天|
|market_opening_market_center_place_toronto_flour_mill|center:place:toronto|wheat|4261/10000|1 / 0|0|5648/4214|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_toulouse_wool_mill|center:place:toulouse|wool|3463/5000|0 / 0|0|13488/15624|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_tournai_flour_mill|center:place:tournai|wheat|7607/10000|0 / 1|0|12681/9478|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_tours_flour_mill|center:place:tours|wheat|9611/10000|0 / 22|0|4233/3157|R|place:nantes 171.3 km → 本城站|
|market_opening_market_center_place_troyes_flour_mill|center:place:troyes|wheat|9589/10000|0 / 25|0|4233/3157|R|hub:country_fra:reims 107.3 km → 本城站|
|market_opening_market_center_place_turin_wool_mill|center:place:turin|wool|3522/5000|0 / 0|0|8958/10416|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_valenciennes_flour_mill|center:place:valenciennes|wheat|9752/10000|0 / 25|0|7055/5264|R|place:lille 44.7 km → 本城站|
|market_opening_market_center_place_vancouver_flour_mill|center:place:vancouver|wheat|9555/10000|0 / 1|0|2824/2107|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_vienna_wool_mill|center:place:vienna|wool|1656/5000|1 / 1|0|40446/46865|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_warsaw_wool_mill|center:place:warsaw|wool|4032/5000|0 / 0|0|35952/41657|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_center_place_washington_flour_mill|center:place:washington|wheat|9936/10000|0 / 2|0|2816/2107|U|补 2 个未采样货架及可预订多跳运力|
|market_opening_market_legacy_aggregate_country_fra_flour_mill|legacy_aggregate:country_fra|wheat|9810/10000|0 / 21|0|2822/2107|U|补 21 个未采样货架及可预订多跳运力|
|market_opening_market_legacy_aggregate_cshapes_gw_580_flour_mill|legacy_aggregate:cshapes_gw_580|wheat|6000/10000|0 / 0|0|4200/3157|U|查额外上游与整批余量；无证不开厂|
|market_opening_market_legacy_aggregate_dominion_of_canada_flour_mill|legacy_aggregate:dominion_of_canada|wheat|8473/10000|0 / 1|0|8472/6321|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_legacy_aggregate_german_empire_wool_mill|legacy_aggregate:german_empire|wool|184/5000|0 / 1|0|49368/57281|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_legacy_aggregate_kingdom_of_portugal_cotton_mill|legacy_aggregate:kingdom_of_portugal|raw_cotton|1683/5000|1 / 0|0|5834/11690|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_legacy_aggregate_kingdom_of_romania_flour_mill|legacy_aggregate:kingdom_of_romania|wheat|6775/10000|0 / 1|0|4236/3157|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_legacy_aggregate_sweden_norway_union_flour_mill|legacy_aggregate:sweden_norway_union|wheat|7848/10000|0 / 3|0|2826/2107|U|补 3 个未采样货架及可预订多跳运力|
|market_opening_market_legacy_aggregate_uruguay_1900_oil_press|legacy_aggregate:uruguay_1900|oilseeds|896/8000|0 / 1|0|3282/2324|U|补 1 个未采样货架及可预订多跳运力|
|market_opening_market_center_place_alexandria_cotton_mill|center:place:alexandria|raw_cotton|2444/5000|1 / 2|51|5796/11690|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_beijing_cotton_mill|center:place:beijing|raw_cotton|3465/5000|0 / 1|8|93888/186998|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_benares_cotton_mill|center:place:benares|raw_cotton|3678/5000|1 / 0|45|52146/105182|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_bordeaux_wool_mill|center:place:bordeaux|wool|3722/5000|0 / 2|1|8992/10416|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_canton_cotton_mill|center:place:canton|raw_cotton|3765/5000|0 / 3|68|72425/146090|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_chateau_thierry_oil_press|center:place:chateau_thierry|oilseeds|23/80|18 / 10|1|816/560|R|hub:country_fra:reims 51.6 km → 本城站|
|market_opening_market_center_place_dover_wool_mill|center:place:dover|wool|2489/5000|0 / 1|31|13461/15624|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_durban_flour_mill|center:place:durban|wheat|6007/10000|0 / 2|14|11280/8428|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_epernay_oil_press|center:place:epernay|oilseeds|41/80|12 / 10|1|578/392|R|hub:country_fra:reims 25.5 km → 本城站|
|market_opening_market_center_place_istanbul_cotton_mill|center:place:istanbul|raw_cotton|3767/5000|1 / 1|41|8694/17528|D|复核 1 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_karachi_cotton_mill|center:place:karachi|raw_cotton|4791/5000|2 / 0|33|8691/17528|D|复核 2 个已观测够量货架，先锁卖方实物|
|market_opening_market_center_place_kazan_wool_mill|center:place:kazan|wool|4592/5000|0 / 1|1|13482/15624|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_kyoto_cotton_mill|center:place:kyoto|raw_cotton|4216/5000|0 / 1|26|8748/17528|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_lucknow_cotton_mill|center:place:lucknow|raw_cotton|4878/5000|0 / 0|3|5794/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_nagoya_cotton_mill|center:place:nagoya|raw_cotton|4019/5000|0 / 0|29|11664/23373|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_nizhny_novgorod_wool_mill|center:place:nizhny_novgorod|wool|4613/5000|0 / 0|33|13482/15624|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_odessa_wool_mill|center:place:odessa|wool|4562/5000|0 / 2|44|17976/20832|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_paris_wool_mill|center:place:paris|wool|3685/5000|0 / 42|10|8998/10416|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_tunis_oil_press|center:place:tunis|oilseeds|5515/8000|0 / 1|71|3286/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_center_place_yokohama_cotton_mill|center:place:yokohama|raw_cotton|4376/5000|0 / 4|24|8748/17528|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_british_isles_1900_cotton_mill|legacy_aggregate:british_isles_1900|raw_cotton|2276/5000|0 / 2|1|14625/29218|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_3461_flour_mill|legacy_aggregate:cshapes_gw_3461|wheat|6000/10000|0 / 0|86|2810/2107|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_430_cotton_mill|legacy_aggregate:cshapes_gw_430|raw_cotton|2800/5000|0 / 0|43|11672/23373|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_451_oil_press|legacy_aggregate:cshapes_gw_451|oilseeds|4000/8000|0 / 0|72|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_452_oil_press|legacy_aggregate:cshapes_gw_452|oilseeds|4000/8000|0 / 0|84|6588/4648|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_470_cotton_mill|legacy_aggregate:cshapes_gw_470|raw_cotton|2800/5000|0 / 0|26|5836/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_4781_oil_press|legacy_aggregate:cshapes_gw_4781|oilseeds|4000/8000|0 / 0|85|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_4783_oil_press|legacy_aggregate:cshapes_gw_4783|oilseeds|4000/8000|0 / 0|85|6588/4648|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_4784_cotton_mill|legacy_aggregate:cshapes_gw_4784|raw_cotton|2800/5000|0 / 0|40|17508/35063|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_484_cotton_mill|legacy_aggregate:cshapes_gw_484|raw_cotton|2800/5000|0 / 0|28|5836/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_500_cotton_mill|legacy_aggregate:cshapes_gw_500|raw_cotton|2800/5000|0 / 0|23|5836/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_501_cotton_mill|legacy_aggregate:cshapes_gw_501|raw_cotton|2800/5000|0 / 0|39|5836/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_510_cotton_mill|legacy_aggregate:cshapes_gw_510|raw_cotton|2800/5000|0 / 0|44|8754/17528|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_540_cotton_mill|legacy_aggregate:cshapes_gw_540|raw_cotton|2800/5000|0 / 0|26|5836/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_541_cotton_mill|legacy_aggregate:cshapes_gw_541|raw_cotton|2800/5000|0 / 0|33|5836/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_5519_oil_press|legacy_aggregate:cshapes_gw_5519|oilseeds|4000/8000|0 / 0|81|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_552_oil_press|legacy_aggregate:cshapes_gw_552|oilseeds|4000/8000|0 / 0|85|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_553_oil_press|legacy_aggregate:cshapes_gw_553|oilseeds|4000/8000|0 / 0|85|4941/3486|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_561_flour_mill|legacy_aggregate:cshapes_gw_561|wheat|6219/10000|0 / 1|81|2820/2107|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_615_flour_mill|legacy_aggregate:cshapes_gw_615|wheat|8463/10000|0 / 1|84|2810/2107|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_625_cotton_mill|legacy_aggregate:cshapes_gw_625|raw_cotton|2800/5000|0 / 0|32|5836/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_6_oil_press|legacy_aggregate:cshapes_gw_6|oilseeds|4000/8000|0 / 0|66|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_780_cotton_mill|legacy_aggregate:cshapes_gw_780|raw_cotton|2800/5000|0 / 0|35|5796/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_811_cotton_mill|legacy_aggregate:cshapes_gw_811|raw_cotton|2800/5000|0 / 0|54|5798/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_812_cotton_mill|legacy_aggregate:cshapes_gw_812|raw_cotton|2800/5000|0 / 0|81|8754/17528|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_815_cotton_mill|legacy_aggregate:cshapes_gw_815|raw_cotton|3583/5000|0 / 1|10|17508/35063|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_821_oil_press|legacy_aggregate:cshapes_gw_821|oilseeds|4000/8000|0 / 0|84|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_840_cotton_mill|legacy_aggregate:cshapes_gw_840|raw_cotton|2800/5000|0 / 0|40|8694/17528|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_cshapes_gw_850_cotton_mill|legacy_aggregate:cshapes_gw_850|raw_cotton|2800/5000|0 / 0|28|113022/227899|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_ecuador_1900_oil_press|legacy_aggregate:ecuador_1900|oilseeds|4000/8000|0 / 0|44|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_emirate_of_bukhara_flour_mill|legacy_aggregate:emirate_of_bukhara|wheat|6000/10000|0 / 0|86|2810/2107|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_empire_of_japan_cotton_mill|legacy_aggregate:empire_of_japan|raw_cotton|2748/5000|0 / 1|71|26244/52591|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_guatemala_1900_oil_press|legacy_aggregate:guatemala_1900|oilseeds|4000/8000|0 / 0|49|4941/3486|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_haiti_1900_oil_press|legacy_aggregate:haiti_1900|oilseeds|4000/8000|0 / 0|54|3294/2324|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_khedivate_of_egypt_cotton_mill|legacy_aggregate:khedivate_of_egypt|raw_cotton|3313/5000|0 / 1|35|5796/11690|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_kingdom_of_italy_cotton_mill|legacy_aggregate:kingdom_of_italy|raw_cotton|1819/5000|0 / 1|53|17502/35063|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|market_opening_market_legacy_aggregate_taiwan_under_japan_flour_mill|legacy_aggregate:taiwan_under_japan|wheat|6000/10000|0 / 0|87|4233/3157|T|从首次完工回溯实付采购与到货；不得直接挪至 D0|
|peruvian_corporation|center:place:lima|jute|8/60|0 / 1|1|0/12243|H|利马：保留历史厂址，8 毫黄麻缺口 + 补验工资委托|

## 附表 E｜348 家现金不足者的初始化检查清单

已有 72 家零现金全部在此，0 不等于没有真实代付。按具体厂键核签发工资委托；“差”仅为忽略委托时自有现金压力，不是建议无偿注资；未列的 155 家自有现金达到七日工资，仍需通过材料、运费和刚性付款闸门。

|厂键|现金|七日名义工资|自有金差（非应拨款）|489 D1 批数|
|---|---|---|---|---|
|amoskeag|0|5845|5845|1|
|armstrong_whitworth|0|19544|19544|1|
|baldwin_locomotive|0|26054|26054|1|
|bangu|0|5845|5845|1|
|basf|0|8456|8456|1|
|bayer|0|8456|8456|1|
|bethlehem_steel|0|9114|9114|1|
|bofors|0|19544|19544|1|
|bombay_dyeing|0|5845|5845|0|
|borsig|0|26054|26054|1|
|bradford_oil_producers|0|26208|26208|2|
|branobel|0|3073|3073|1|
|buenos_aires_great_southern|0|12243|12243|1|
|canadian_pacific|0|12243|12243|1|
|carnegie_steel|0|18228|18228|2|
|central_argentine|0|12243|12243|1|
|chilean_state_railways|0|12243|12243|1|
|china_merchants|0|12243|12243|1|
|colt|0|19544|19544|1|
|congo_railway_company|0|12243|12243|0|
|cunard|0|12243|12243|1|
|dalrymple_farm|0|24164|24164|2|
|daye_iron_mine|0|15484|15484|2|
|dillinger_hutte|0|9114|9114|1|
|egyptian_state_railways|0|12243|12243|0|
|finch_pruyn_forest|0|19152|19152|2|
|fives_lille|0|26054|26054|1|
|foochoo_arsenal|0|7203|7203|1|
|fried_krupp|0|18228|18228|2|
|great_western_railway|0|26054|26054|1|
|hanyang_iron_works|0|2961|2961|2|
|henschel|0|26054|26054|1|
|hoesch|0|9114|9114|1|
|horrockses|0|5845|5845|1|
|hotchkiss|0|19544|19544|1|
|ishikawajima|0|7203|7203|1|
|jiangnan_arsenal|0|19544|19544|1|
|kaiapoi_woollen|0|5208|5208|0|
|kawasaki_dockyard|0|7203|7203|1|
|lever_brothers|0|1477|1477|1|
|magnolia_plantation|0|3934|3934|2|
|market_opening_market_center_hub_dominion_of_canada_halifax_coal_mine|10710|75075|64365|2|
|market_opening_market_center_hub_kingdom_of_denmark_copenhagen_wool_mill|8998|10416|1418|2|
|market_opening_market_center_hub_kingdom_of_portugal_lisbon_copper_mine|1556|10871|9315|1|
|market_opening_market_center_hub_kingdom_of_portugal_lisbon_cotton_mill|8751|17528|8777|1|
|market_opening_market_center_hub_kingdom_of_portugal_lisbon_cotton_plantation|5339|37345|32006|19|
|market_opening_market_center_hub_kingdom_of_romania_bucharest_wool_mill|17996|20832|2836|1|
|market_opening_market_center_hub_kingdom_of_spain_madrid_cotton_mill|17502|35063|17561|0|
|market_opening_market_center_hub_kingdom_of_spain_madrid_cotton_plantation|9273|64862|55589|7|
|market_opening_market_center_hub_mexican_republic_mexico_city_cotton_mill|8694|17528|8834|0|
|market_opening_market_center_hub_mexican_republic_mexico_city_cotton_plantation|5058|35378|30320|18|
|market_opening_market_center_hub_mexican_republic_veracruz_cotton_plantation|1405|9828|8423|5|
|market_opening_market_center_hub_republic_of_colombia_1900_bogota_cotton_mill|8694|17528|8834|1|
|market_opening_market_center_hub_republic_of_colombia_1900_bogota_cotton_plantation|4777|33418|28641|7|
|market_opening_market_center_hub_swiss_confederation_bern_wool_mill|8998|10416|1418|1|
|market_opening_market_center_hub_united_states_1900_baltimore_coal_mine|38250|268114|229864|25|
|market_opening_market_center_hub_united_states_1900_baltimore_cotton_mill|5860|11690|5830|0|
|market_opening_market_center_hub_united_states_1900_baltimore_cotton_plantation|2248|15722|13474|8|
|market_opening_market_center_hub_united_states_1900_detroit_copper_mine|1556|10871|9315|1|
|market_opening_market_center_hub_united_states_1900_detroit_iron_mine|1109|7742|6633|1|
|market_opening_market_center_hub_united_states_1900_detroit_wool_mill|8980|10416|1436|0|
|market_opening_market_center_hub_united_states_1900_memphis_cotton_mill|5854|11690|5836|0|
|market_opening_market_center_hub_united_states_1900_memphis_cotton_plantation|1967|13762|11795|7|
|market_opening_market_center_place_adelaide_copper_mine|1556|10871|9315|0|
|market_opening_market_center_place_adelaide_cotton_plantation|562|3934|3372|2|
|market_opening_market_center_place_adelaide_iron_mine|1109|7742|6633|1|
|market_opening_market_center_place_alexandria_cotton_mill|5796|11690|5894|0|
|market_opening_market_center_place_alexandria_cotton_plantation|3372|23590|20218|0|
|market_opening_market_center_place_amsterdam_wool_mill|13497|15624|2127|3|
|market_opening_market_center_place_arras_coal_mine|16830|117971|101141|8|
|market_opening_market_center_place_beijing_coal_mine|780300|5469527|4689227|48|
|market_opening_market_center_place_beijing_cotton_mill|93888|186998|93110|0|
|market_opening_market_center_place_beijing_cotton_plantation|44117|308602|264485|25|
|market_opening_market_center_place_benares_cotton_mill|52146|105182|53036|0|
|market_opening_market_center_place_benares_cotton_plantation|31191|218183|186992|19|
|market_opening_market_center_place_birmingham_coal_mine|142290|997381|855091|15|
|market_opening_market_center_place_birmingham_iron_mine|1109|7742|6633|1|
|market_opening_market_center_place_birmingham_wool_mill|17948|20832|2884|0|
|market_opening_market_center_place_bloemfontein_cotton_plantation|562|3934|3372|2|
|market_opening_market_center_place_bordeaux_wool_mill|8992|10416|1424|0|
|market_opening_market_center_place_brussels_coal_mine|61200|428981|367781|0|
|market_opening_market_center_place_brussels_wool_mill|8984|10416|1432|0|
|market_opening_market_center_place_canton_cotton_mill|72425|146090|73665|0|
|market_opening_market_center_place_canton_cotton_plantation|35125|245700|210575|25|
|market_opening_market_center_place_chalons_sur_marne_iron_mine|1109|7742|6633|1|
|market_opening_market_center_place_denver_cotton_plantation|843|5894|5051|3|
|market_opening_market_center_place_dover_wool_mill|13461|15624|2163|0|
|market_opening_market_center_place_durban_coal_mine|6120|42896|36776|0|
|market_opening_market_center_place_durban_cotton_plantation|1124|7861|6737|0|
|market_opening_market_center_place_edinburgh_coal_mine|59670|418257|358587|15|
|market_opening_market_center_place_edinburgh_wool_mill|8974|10416|1442|0|
|market_opening_market_center_place_hamburg_copper_mine|1556|10871|9315|1|
|market_opening_market_center_place_hamburg_wool_mill|31416|36449|5033|0|
|market_opening_market_center_place_istanbul_cotton_mill|8694|17528|8834|0|
|market_opening_market_center_place_istanbul_cotton_plantation|4777|33418|28641|0|
|market_opening_market_center_place_karachi_cotton_mill|8691|17528|8837|0|
|market_opening_market_center_place_karachi_cotton_plantation|5058|35378|30320|18|
|market_opening_market_center_place_kazan_wool_mill|13482|15624|2142|0|
|market_opening_market_center_place_kolkata_coal_mine|35190|246666|211476|23|
|market_opening_market_center_place_kolkata_cotton_mill|43455|87654|44199|0|
|market_opening_market_center_place_kolkata_cotton_plantation|20513|143486|122973|19|
|market_opening_market_center_place_kolkata_iron_mine|1109|7742|6633|1|
|market_opening_market_center_place_kyoto_cotton_mill|8748|17528|8780|0|
|market_opening_market_center_place_kyoto_cotton_plantation|1124|7861|6737|4|
|market_opening_market_center_place_lucknow_cotton_mill|5794|11690|5896|0|
|market_opening_market_center_place_lucknow_cotton_plantation|3091|21623|18532|11|
|market_opening_market_center_place_lyon_coal_mine|126990|890141|763151|7|
|market_opening_market_center_place_lyon_wool_mill|17984|20832|2848|0|
|market_opening_market_center_place_marseille_wool_mill|8992|10416|1424|0|
|market_opening_market_center_place_melbourne_cotton_plantation|1686|11795|10109|6|
|market_opening_market_center_place_milan_wool_mill|13437|15624|2187|0|
|market_opening_market_center_place_moscow_wool_mill|26964|31248|4284|0|
|market_opening_market_center_place_munich_wool_mill|26928|31248|4320|0|
|market_opening_market_center_place_nagoya_cotton_mill|11664|23373|11709|0|
|market_opening_market_center_place_nagoya_cotton_plantation|1967|13762|11795|7|
|market_opening_market_center_place_nantes_wool_mill|8992|10416|1424|0|
|market_opening_market_center_place_nizhny_novgorod_wool_mill|13482|15624|2142|0|
|market_opening_market_center_place_oakland_cotton_mill|5860|11690|5830|0|
|market_opening_market_center_place_oakland_cotton_plantation|2248|15722|13474|8|
|market_opening_market_center_place_odessa_iron_mine|1109|7742|6633|1|
|market_opening_market_center_place_odessa_wool_mill|17976|20832|2856|0|
|market_opening_market_center_place_ogden_cotton_plantation|281|1967|1686|1|
|market_opening_market_center_place_paris_wool_mill|8998|10416|1418|0|
|market_opening_market_center_place_pretoria_coal_mine|3060|21448|18388|1|
|market_opening_market_center_place_pretoria_cotton_plantation|1124|7861|6737|3|
|market_opening_market_center_place_riga_wool_mill|17976|20832|2856|0|
|market_opening_market_center_place_rome_iron_mine|1109|7742|6633|1|
|market_opening_market_center_place_rome_wool_mill|13437|15624|2187|0|
|market_opening_market_center_place_samara_wool_mill|13482|15624|2142|0|
|market_opening_market_center_place_santos_cotton_mill|5796|11690|5894|0|
|market_opening_market_center_place_santos_cotton_plantation|2810|19656|16846|4|
|market_opening_market_center_place_st_louis_cotton_mill|11716|23373|11657|0|
|market_opening_market_center_place_st_louis_cotton_plantation|4496|31451|26955|16|
|market_opening_market_center_place_sydney_coal_mine|32130|225218|193088|0|
|market_opening_market_center_place_sydney_copper_mine|1556|10871|9315|1|
|market_opening_market_center_place_sydney_cotton_mill|5874|11690|5816|2|
|market_opening_market_center_place_sydney_cotton_plantation|1967|13762|11795|7|
|market_opening_market_center_place_toronto_copper_mine|1556|10871|9315|1|
|market_opening_market_center_place_toulouse_wool_mill|13488|15624|2136|0|
|market_opening_market_center_place_tournai_coal_mine|27540|193039|165499|0|
|market_opening_market_center_place_tunis_cotton_plantation|1405|9828|8423|0|
|market_opening_market_center_place_turin_wool_mill|8958|10416|1458|0|
|market_opening_market_center_place_valenciennes_coal_mine|15300|107247|91947|7|
|market_opening_market_center_place_vancouver_coal_mine|4590|32172|27582|1|
|market_opening_market_center_place_vienna_coal_mine|234090|1640856|1406766|23|
|market_opening_market_center_place_vienna_iron_mine|1109|7742|6633|1|
|market_opening_market_center_place_vienna_wool_mill|40446|46865|6419|0|
|market_opening_market_center_place_warsaw_coal_mine|201960|1415645|1213685|33|
|market_opening_market_center_place_warsaw_wool_mill|35952|41657|5705|0|
|market_opening_market_center_place_washington_cotton_plantation|281|1967|1686|1|
|market_opening_market_center_place_yokohama_cotton_mill|8748|17528|8780|0|
|market_opening_market_center_place_yokohama_cotton_plantation|843|5894|5051|3|
|market_opening_market_legacy_aggregate_argentina_1900_cotton_mill|5796|11690|5894|1|
|market_opening_market_legacy_aggregate_argentina_1900_cotton_plantation|2810|19656|16846|10|
|market_opening_market_legacy_aggregate_austria_hungary_wool_mill|62916|72905|9989|1|
|market_opening_market_legacy_aggregate_bolivia_1900_copper_mine|1556|10871|9315|0|
|market_opening_market_legacy_aggregate_bolivia_1900_cotton_plantation|2248|15722|13474|2|
|market_opening_market_legacy_aggregate_brazil_1900_coal_mine|45900|321734|275834|4|
|market_opening_market_legacy_aggregate_brazil_1900_cotton_mill|34776|70126|35350|1|
|market_opening_market_legacy_aggregate_brazil_1900_cotton_plantation|15736|110075|94339|3|
|market_opening_market_legacy_aggregate_british_isles_1900_cotton_mill|14625|29218|14593|0|
|market_opening_market_legacy_aggregate_chile_1900_coal_mine|6120|42896|36776|0|
|market_opening_market_legacy_aggregate_chile_1900_copper_mine|1556|10871|9315|1|
|market_opening_market_legacy_aggregate_chile_1900_cotton_mill|5816|11690|5874|1|
|market_opening_market_legacy_aggregate_chile_1900_cotton_plantation|2248|15722|13474|8|
|market_opening_market_legacy_aggregate_colony_of_newfoundland_iron_mine|1109|7742|6633|0|
|market_opening_market_legacy_aggregate_costa_rica_1900_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_110_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_404_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_411_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_430_cotton_mill|11672|23373|11701|0|
|market_opening_market_legacy_aggregate_cshapes_gw_430_cotton_plantation|10397|72730|62333|5|
|market_opening_market_legacy_aggregate_cshapes_gw_433_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_434_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_437_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_cshapes_gw_438_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_cshapes_gw_451_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_cshapes_gw_452_cotton_plantation|3653|25550|21897|1|
|market_opening_market_legacy_aggregate_cshapes_gw_460_cotton_plantation|1124|7861|6737|0|
|market_opening_market_legacy_aggregate_cshapes_gw_470_cotton_mill|5836|11690|5854|0|
|market_opening_market_legacy_aggregate_cshapes_gw_470_cotton_plantation|4215|29484|25269|1|
|market_opening_market_legacy_aggregate_cshapes_gw_4781_cotton_plantation|1967|13762|11795|0|
|market_opening_market_legacy_aggregate_cshapes_gw_4783_cotton_plantation|3653|25550|21897|1|
|market_opening_market_legacy_aggregate_cshapes_gw_4784_cotton_mill|17508|35063|17555|0|
|market_opening_market_legacy_aggregate_cshapes_gw_4784_cotton_plantation|19108|133658|114550|7|
|market_opening_market_legacy_aggregate_cshapes_gw_481_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_484_cotton_mill|5836|11690|5854|0|
|market_opening_market_legacy_aggregate_cshapes_gw_484_cotton_plantation|4496|31451|26955|1|
|market_opening_market_legacy_aggregate_cshapes_gw_4_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_500_cotton_mill|5836|11690|5854|0|
|market_opening_market_legacy_aggregate_cshapes_gw_500_cotton_plantation|3653|25550|21897|1|
|market_opening_market_legacy_aggregate_cshapes_gw_501_cotton_mill|5836|11690|5854|0|
|market_opening_market_legacy_aggregate_cshapes_gw_501_cotton_plantation|6463|45206|38743|2|
|market_opening_market_legacy_aggregate_cshapes_gw_510_cotton_mill|8754|17528|8774|0|
|market_opening_market_legacy_aggregate_cshapes_gw_510_cotton_plantation|5339|37345|32006|3|
|market_opening_market_legacy_aggregate_cshapes_gw_5200_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_cshapes_gw_521_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_52_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_531_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_cshapes_gw_540_cotton_mill|5836|11690|5854|0|
|market_opening_market_legacy_aggregate_cshapes_gw_540_cotton_plantation|4215|29484|25269|1|
|market_opening_market_legacy_aggregate_cshapes_gw_541_cotton_mill|5836|11690|5854|0|
|market_opening_market_legacy_aggregate_cshapes_gw_541_cotton_plantation|5339|37345|32006|1|
|market_opening_market_legacy_aggregate_cshapes_gw_5518_cotton_plantation|1124|7861|6737|0|
|market_opening_market_legacy_aggregate_cshapes_gw_5519_cotton_plantation|1405|9828|8423|0|
|market_opening_market_legacy_aggregate_cshapes_gw_552_cotton_plantation|1405|9828|8423|0|
|market_opening_market_legacy_aggregate_cshapes_gw_553_cotton_plantation|1124|7861|6737|0|
|market_opening_market_legacy_aggregate_cshapes_gw_561_cotton_plantation|2810|19656|16846|1|
|market_opening_market_legacy_aggregate_cshapes_gw_565_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_570_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_571_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_572_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_580_cotton_plantation|2529|17689|15160|0|
|market_opening_market_legacy_aggregate_cshapes_gw_585_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_615_cotton_plantation|2529|17689|15160|2|
|market_opening_market_legacy_aggregate_cshapes_gw_615_iron_mine|1109|7742|6633|0|
|market_opening_market_legacy_aggregate_cshapes_gw_625_cotton_mill|5836|11690|5854|0|
|market_opening_market_legacy_aggregate_cshapes_gw_625_cotton_plantation|5058|35378|30320|1|
|market_opening_market_legacy_aggregate_cshapes_gw_6_cotton_plantation|1405|9828|8423|0|
|market_opening_market_legacy_aggregate_cshapes_gw_750_coal_mine|275400|1930418|1655018|62|
|market_opening_market_legacy_aggregate_cshapes_gw_750_cotton_mill|434550|876540|441990|1|
|market_opening_market_legacy_aggregate_cshapes_gw_750_cotton_plantation|210469|1472233|1261764|18|
|market_opening_market_legacy_aggregate_cshapes_gw_780_cotton_mill|5796|11690|5894|0|
|market_opening_market_legacy_aggregate_cshapes_gw_780_cotton_plantation|1967|13762|11795|1|
|market_opening_market_legacy_aggregate_cshapes_gw_811_cotton_mill|5798|11690|5892|0|
|market_opening_market_legacy_aggregate_cshapes_gw_811_cotton_plantation|2248|15722|13474|1|
|market_opening_market_legacy_aggregate_cshapes_gw_812_cotton_mill|8754|17528|8774|0|
|market_opening_market_legacy_aggregate_cshapes_gw_812_cotton_plantation|1405|9828|8423|3|
|market_opening_market_legacy_aggregate_cshapes_gw_815_coal_mine|22950|160867|137917|0|
|market_opening_market_legacy_aggregate_cshapes_gw_815_cotton_mill|17508|35063|17555|0|
|market_opening_market_legacy_aggregate_cshapes_gw_815_cotton_plantation|5620|39312|33692|4|
|market_opening_market_legacy_aggregate_cshapes_gw_821_cotton_plantation|1967|13762|11795|0|
|market_opening_market_legacy_aggregate_cshapes_gw_822_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_823_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_824_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_827_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_840_cotton_mill|8694|17528|8834|0|
|market_opening_market_legacy_aggregate_cshapes_gw_840_cotton_plantation|2810|19656|16846|3|
|market_opening_market_legacy_aggregate_cshapes_gw_850_coal_mine|55080|386085|331005|1|
|market_opening_market_legacy_aggregate_cshapes_gw_850_cotton_mill|113022|227899|114877|0|
|market_opening_market_legacy_aggregate_cshapes_gw_850_cotton_plantation|28662|200494|171832|8|
|market_opening_market_legacy_aggregate_cshapes_gw_902_coal_mine|4590|32172|27582|0|
|market_opening_market_legacy_aggregate_cshapes_gw_902_cotton_plantation|281|1967|1686|1|
|market_opening_market_legacy_aggregate_cshapes_gw_905_coal_mine|12240|85799|73559|0|
|market_opening_market_legacy_aggregate_cshapes_gw_905_cotton_plantation|562|3934|3372|2|
|market_opening_market_legacy_aggregate_cshapes_gw_906_copper_mine|1556|10871|9315|0|
|market_opening_market_legacy_aggregate_cshapes_gw_911_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_cshapes_gw_912_cotton_plantation|1124|7861|6737|0|
|market_opening_market_legacy_aggregate_cshapes_gw_930_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cshapes_gw_950_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_cuba_occupation_1900_cotton_mill|5796|11690|5894|1|
|market_opening_market_legacy_aggregate_cuba_occupation_1900_cotton_plantation|1124|7861|6737|3|
|market_opening_market_legacy_aggregate_dominican_republic_1900_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_dominion_of_canada_coal_mine|13770|96523|82753|1|
|market_opening_market_legacy_aggregate_ecuador_1900_cotton_plantation|1405|9828|8423|0|
|market_opening_market_legacy_aggregate_el_salvador_1900_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_emirate_of_afghanistan_cotton_mill|11596|23373|11777|1|
|market_opening_market_legacy_aggregate_emirate_of_afghanistan_cotton_plantation|5901|41279|35378|1|
|market_opening_market_legacy_aggregate_emirate_of_bukhara_cotton_plantation|1686|11795|10109|0|
|market_opening_market_legacy_aggregate_empire_of_japan_coal_mine|71910|504056|432146|6|
|market_opening_market_legacy_aggregate_empire_of_japan_cotton_mill|26244|52591|26347|0|
|market_opening_market_legacy_aggregate_empire_of_japan_cotton_plantation|1686|11795|10109|6|
|market_opening_market_legacy_aggregate_empire_of_japan_iron_mine|1109|7742|6633|1|
|market_opening_market_legacy_aggregate_ethiopian_empire_cotton_mill|23192|46746|23554|1|
|market_opening_market_legacy_aggregate_ethiopian_empire_cotton_plantation|14331|100247|85916|15|
|market_opening_market_legacy_aggregate_german_empire_coal_mine|292230|2048389|1756159|22|
|market_opening_market_legacy_aggregate_german_empire_wool_mill|49368|57281|7913|0|
|market_opening_market_legacy_aggregate_grand_duchy_of_luxembourg_iron_mine|1109|7742|6633|0|
|market_opening_market_legacy_aggregate_guatemala_1900_cotton_plantation|2529|17689|15160|0|
|market_opening_market_legacy_aggregate_haiti_1900_cotton_plantation|1967|13762|11795|0|
|market_opening_market_legacy_aggregate_honduras_1900_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_khanate_of_khiva_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_khedivate_of_egypt_cotton_mill|5796|11690|5894|0|
|market_opening_market_legacy_aggregate_khedivate_of_egypt_cotton_plantation|2248|15722|13474|8|
|market_opening_market_legacy_aggregate_kingdom_of_greece_cotton_mill|5834|11690|5856|1|
|market_opening_market_legacy_aggregate_kingdom_of_greece_cotton_plantation|3372|23590|20218|7|
|market_opening_market_legacy_aggregate_kingdom_of_italy_cotton_mill|17502|35063|17561|0|
|market_opening_market_legacy_aggregate_kingdom_of_italy_cotton_plantation|7025|49140|42115|25|
|market_opening_market_legacy_aggregate_kingdom_of_nepal_cotton_mill|11596|23373|11777|1|
|market_opening_market_legacy_aggregate_kingdom_of_nepal_cotton_plantation|5058|35378|30320|1|
|market_opening_market_legacy_aggregate_kingdom_of_portugal_cotton_mill|5834|11690|5856|0|
|market_opening_market_legacy_aggregate_kingdom_of_serbia_wool_mill|8998|10416|1418|0|
|market_opening_market_legacy_aggregate_kingdom_of_siam_cotton_mill|17394|35063|17669|1|
|market_opening_market_legacy_aggregate_kingdom_of_siam_cotton_plantation|3653|25550|21897|13|
|market_opening_market_legacy_aggregate_kingdom_of_spain_coal_mine|78030|546952|468922|8|
|market_opening_market_legacy_aggregate_kingdom_of_spain_copper_mine|1556|10871|9315|1|
|market_opening_market_legacy_aggregate_kingdom_of_spain_cotton_mill|29170|58436|29266|1|
|market_opening_market_legacy_aggregate_kingdom_of_spain_cotton_plantation|14050|98280|84230|6|
|market_opening_market_legacy_aggregate_kingdom_of_spain_iron_mine|1109|7742|6633|1|
|market_opening_market_legacy_aggregate_korean_empire_cotton_mill|35040|70126|35086|1|
|market_opening_market_legacy_aggregate_korean_empire_cotton_plantation|7868|55034|47166|28|
|market_opening_market_legacy_aggregate_mexican_republic_copper_mine|1556|10871|9315|1|
|market_opening_market_legacy_aggregate_mexican_republic_cotton_mill|20286|40908|20622|1|
|market_opening_market_legacy_aggregate_mexican_republic_cotton_plantation|11802|82558|70756|42|
|market_opening_market_legacy_aggregate_moroccan_sultanate_cotton_mill|11596|23373|11777|1|
|market_opening_market_legacy_aggregate_moroccan_sultanate_cotton_plantation|6182|43246|37064|3|
|market_opening_market_legacy_aggregate_nicaragua_1900_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_ottoman_empire_coal_mine|79560|557676|478116|7|
|market_opening_market_legacy_aggregate_ottoman_empire_cotton_mill|69552|140245|70693|1|
|market_opening_market_legacy_aggregate_ottoman_empire_cotton_plantation|19389|135625|116236|18|
|market_opening_market_legacy_aggregate_paraguay_1900_cotton_plantation|562|3934|3372|1|
|market_opening_market_legacy_aggregate_persia_qajar_cotton_mill|20293|40908|20615|1|
|market_opening_market_legacy_aggregate_persia_qajar_cotton_plantation|12364|86485|74121|20|
|market_opening_market_legacy_aggregate_peru_1900_copper_mine|1556|10871|9315|1|
|market_opening_market_legacy_aggregate_peru_1900_cotton_mill|5808|11690|5882|1|
|market_opening_market_legacy_aggregate_peru_1900_cotton_plantation|4215|29484|25269|3|
|market_opening_market_legacy_aggregate_principality_of_bulgaria_wool_mill|13497|15624|2127|1|
|market_opening_market_legacy_aggregate_republic_of_colombia_1900_cotton_plantation|562|3934|3372|2|
|market_opening_market_legacy_aggregate_republic_of_liberia_cotton_plantation|843|5894|5051|0|
|market_opening_market_legacy_aggregate_sultanate_of_muscat_oman_cotton_plantation|562|3934|3372|0|
|market_opening_market_legacy_aggregate_sweden_norway_union_copper_mine|1556|10871|9315|1|
|market_opening_market_legacy_aggregate_sweden_norway_union_iron_mine|1109|7742|6633|1|
|market_opening_market_legacy_aggregate_taiwan_under_japan_cotton_plantation|562|3934|3372|1|
|market_opening_market_legacy_aggregate_trucial_states_cotton_plantation|281|1967|1686|0|
|market_opening_market_legacy_aggregate_uruguay_1900_cotton_plantation|843|5894|5051|3|
|market_opening_market_legacy_aggregate_venezuela_1900_cotton_mill|5798|11690|5892|0|
|market_opening_market_legacy_aggregate_venezuela_1900_cotton_plantation|2529|17689|15160|8|
|mauser|0|19544|19544|1|
|midland_railway|0|26054|26054|1|
|mitsubishi_goshi|0|7805|7805|2|
|mosgiel_woollen|0|5208|5208|0|
|nippon_yusen|0|12243|12243|1|
|northern_steamship_nz|0|12243|12243|1|
|nz_refrigerating|0|28882|28882|0|
|ogilvie|0|1050|1050|0|
|p_and_o|0|12243|12243|1|
|peruvian_corporation|0|12243|12243|0|
|pullman|0|26054|26054|1|
|putilov|0|9114|9114|1|
|remington_arms|0|19544|19544|1|
|rheinmetall|0|19544|19544|1|
|saint_gobain|0|5082|5082|1|
|salts|0|5208|5208|1|
|schneider_cie|0|18228|18228|2|
|siemens_halske|0|7203|7203|1|
|skoda|0|19544|19544|1|
|standard_oil_nj|0|6146|6146|2|
|steyr_arms|0|19544|19544|1|
|suez_canal_company|0|24486|24486|2|
|sulzer|0|7203|7203|1|
|sumitomo_besshi|0|3899|3899|1|
|tata_empress_mills|0|5845|5845|1|
|thyssen_deutscher_kaiser|0|9114|9114|1|
|tula_arms|0|19544|19544|1|
|union_steamship_nz|0|12243|12243|0|
|vickers_sons_maxim|0|18228|18228|2|
|winchester|0|19544|19544|1|
|zollverein_colliery|0|21448|21448|2|

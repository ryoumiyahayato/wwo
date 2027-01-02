# 1900 年全球城市与人口分布缺口审计

**硬底线未达到。** 仅计采用 1900 年当年统计的 D 类，81 城中已有 **63 城缺独立地图点**。其中美国 28、德国 27、西班牙 5、墨西哥 2、瑞士 1。人口超过 50 万的三处缺口见下表。

| 城市 | 政体 | 经度, 纬度 | 1900 年人口 | 已有记录 | 地图点 |
| --- | --- | --- | --- | --- | --- |
| 马德里 | 西班牙王国 | -3.704, 40.417 | 539,835 | 地名、市场中心 | 缺 |
| 巴塞罗那 | 西班牙王国 | 2.159, 41.389 | 533,000 | 地名、商业登记 | 缺 |
| 巴尔的摩 | 美国 | -76.612, 39.290 | 508,957 | 地名、市场中心 | 缺 |

[西班牙 1900 年普查](https://ine.es/inebaseweb/pdfDispacher.do?td=162633#page=10)与[美国 1900 年普查表 XCIV](https://www2.census.gov/library/publications/decennial/1900/volume-2/volume-2-p3.pdf#page=22)可复查。按项目 300 城名录，**197 城缺点，103 城有点**。有点的 74 城仅靠区域名牌或首都星标，29 城允许图符。按政治总览的世界层规则，未选中时这 103 城都不能靠普通城市层显示。实际哪一帧发生文字避让无法由静态表判定。

- **197 是名录差集。** 其中 D 类 140，P 类 57。按所选人口达到 25 万的缺 36 城，其中 D 类 24。墨西拿的主城区所选值低于门槛。仅按所选数值 ≥10 万筛得 299 城，缺 196 城。另有加的斯等反证和名录外线索。历史全球漏城确数未封闭。
- **人口没有随地图点一起消失。** 美国 28 个缺点城市均有独立城市人口分区。波斯和阿富汗仅有总量。清朝和英印有分区，许多分区跨越整府或整省。115/151 个政治单元没有单元以下的开局统计叶，涉及 228,523,312 人。
- **范围。** 开工时远端 main 与 origin/main 同指 `bdfc293d3dd0b2ed236c3177f40100af11a0e3e8`。仓内数据与源码均按该提交读取，未切换现有工作树。开局 1900-01-01，项目政治底图日期 1900-03-12。外置地图单列来源。未改代码或资源，未跑 Cargo、测试或图形客户端。这里只核对数据和显示逻辑，不给出画面验收结论。

## 一　各区现有点与缺口

底图列计所有聚落。G 为有坐标的历史地名录行数，M 为首批商业城市登记数，Y 为扣除仅车站项后的市场中心数。D、P 和当年 D 列均为缺点数/对应名录数。缺 G 是缺点城市中还缺独立地名录行的数量。字/图是名录已匹配点中无常规图符/允许图符的数量。零分母表示没有入选证据。

| 区域 | 底图 | G | M | Y | 名录 | D 缺/总 | P 缺/总 | 缺点 | 缺 G | 字/图 | 缺 ≥25 万 | 当年 D 缺/总 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 清朝（不含港澳） | 8 | 50 | 1 | 6 | 25 | 0/0 | 17/25 | **17** | 1 | 8/0 | 6 | 0/0 |
| 香港、澳门 | 1 | 2 | 1 | 0 | 1 | 0/1 | 0/0 | **0** | 0 | 1/0 | 0 | 0/0 |
| 日本本土 | 7 | 21 | 0 | 7 | 8 | 1/7 | 0/1 | **1** | 0 | 6/1 | 0 | 0/0 |
| 朝鲜半岛、台湾 | 0 | 7 | 0 | 0 | 1 | 0/0 | 1/1 | **1** | 0 | 0/0 | 0 | 0/0 |
| 阿拉伯半岛 | 0 | 2 | 0 | 0 | 0 | 0/0 | 0/0 | **0** | 0 | 0/0 | 0 | 0/0 |
| 卡扎尔波斯 | 0 | 7 | 0 | 0 | 2 | 0/0 | 2/2 | **2** | 0 | 0/0 | 0 | 0/0 |
| 阿富汗 | 0 | 1 | 0 | 0 | 0 | 0/0 | 0/0 | **0** | 0 | 0/0 | 0 | 0/0 |
| 中亚 | 0 | 51 | 0 | 0 | 2 | 1/1 | 1/1 | **2** | 1 | 0/0 | 0 | 0/0 |
| 奥斯曼其余地区 | 1 | 15 | 0 | 1 | 7 | 0/0 | 6/7 | **6** | 0 | 1/0 | 0 | 0/0 |
| 印度次大陆及锡兰 | 11 | 98 | 1 | 10 | 28 | 17/28 | 0/0 | **17** | 0 | 10/1 | 1 | 0/0 |
| 东南亚（含缅甸） | 2 | 15 | 3 | 1 | 10 | 4/4 | 4/6 | **8** | 0 | 2/0 | 1 | 0/0 |
| 俄帝国其余地区 | 11 | 810 | 1 | 10 | 18 | 11/18 | 0/0 | **11** | 0 | 7/0 | 1 | 0/0 |
| 美国 | 14 | 125 | 2 | 17 | 38 | 28/38 | 0/0 | **28** | 0 | 9/1 | 7 | 28/38 |
| 加拿大、纽芬兰 | 4 | 4 | 0 | 6 | 2 | 0/2 | 0/0 | **0** | 0 | 2/0 | 0 | 0/0 |
| 北欧（含芬兰） | 3 | 13 | 0 | 4 | 4 | 0/0 | 2/4 | **2** | 0 | 1/1 | 1 | 0/0 |
| 英爱 | 9 | 63 | 0 | 9 | 37 | 30/37 | 0/0 | **30** | 7 | 6/1 | 7 | 0/0 |
| 法国本土 | 60 | 32 | 0 | 26 | 15 | 5/15 | 0/0 | **5** | 1 | 2/8 | 0 | 0/0 |
| 德意志帝国 | 6 | 61 | 0 | 6 | 33 | 27/33 | 0/0 | **27** | 5 | 5/1 | 3 | 27/33 |
| 其余欧洲 | 14 | 85 | 3 | 19 | 42 | 12/18 | 18/24 | **30** | 1 | 8/4 | 8 | 6/7 |
| 拉美、加勒比 | 10 | 38 | 2 | 13 | 14 | 3/6 | 3/8 | **6** | 0 | 4/4 | 1 | 2/3 |
| 非洲 | 12 | 154 | 0 | 14 | 9 | 0/2 | 3/7 | **3** | 0 | 2/4 | 0 | 0/0 |
| 大洋洲 | 3 | 8 | 0 | 3 | 4 | 1/4 | 0/0 | **1** | 0 | 0/3 | 0 | 0/0 |
| 全球 | 176 | 1662 | 14 | 152 | 300 | 140/214 | 57/86 | **197** | 16 | 74/29 | 36 | 63/81 |

按 1900 年疆界为主。港澳、芬兰、中亚、阿拉伯半岛、缅甸另分。中亚含俄属突厥斯坦和草原地区、布哈拉、希瓦。地名录中俄国统计记录 russia:1618–1720 按地名归入中亚，鄂木斯克归入西伯利亚。俄国其余包括波兰、波罗的海及高加索。奥斯曼其余包括萨洛尼卡。英爱包含当时全爱尔兰。美国含阿拉斯加、夏威夷，加勒比另列。法国 60 点含 1 个参考村，全球非参考聚落点合计 175。

[景观名录说明](../data/world_map/historical/city_landscape_1900/README.md)及[逐政体覆盖表](../data/world_map/historical/city_landscape_1900/coverage.jsonl)给出 1,760 个候选。D 214 为项目采用的较明确记录，P 86 为暂列，X 1,460 含未过线、重复和范围存疑。151 个单元中 86 个有城市统计，9 个仅有非城市统计，56 个缺城市统计。主窗口 1895–1905 年，保留原年，不把 1897、1901 或 1904 年读作 1900 年实测。布哈拉 1906、阿贝奥库塔 1909 超窗。若只看年份为 1900 的 D 和 P 共 155 城，缺 113 城，含二次估计。附表一列每一城的经纬度、政体、人口、原年和各表命中。附表二回溯文献，附表三核对首府和人口。

## 二　缺点发生在哪一张表

| 数据层 | 计数和用途 | 识别出的断点 |
| --- | --- | --- |
| 外置 world.json 的 places | 181 条。102 city、48 settlement、16 capital、8 admin_primary、1 town、1 village | 176 个聚落中 49 个允许图符。另有 2 站、1 桥、1 遗址、1 城堡。无按十万人自动生成城市点的步骤 |
| [旧城市表 A](../data/world_map/cities.json) | 32 城，31 个点号在外置表 | 斯特拉斯堡仅有旧标识，不能算有点 |
| [历史地名录 G](../data/historical_population_1900/gazetteer/cities.jsonl) | 1,662 行，285 行 ≥10 万。与 300 城对上 282 城 | 197 个缺点中 181 个有 G，16 个缺 G。G 可供近景布置，不能自动提供城市名牌 |
| [人口城市索引](../data/historical_population_1900/cities_1900.jsonl.gz) | 1,698 行，287 行 ≥10 万。原始 [Chandler 表](../data/historical_population_1900/collections/cities_europe/chandler_1900.csv) 631 行，281 行 ≥10 万 | 城市观测不可加总。孟买、加尔各答有别名重复。仅按阈值扫索引会漏京都并误计复合城区 |
| [中文名 Z](../data/character/prologue/place-names-zh.json) | 477 键，含 163 个 place 键。300 个名录键都有中文名 | 有翻译不保证有点。197 个缺点不能统称所有表均无 |
| [商业登记 M](../data/formal/commercial_cities_wave1_1900.json) | 14 城均在名录，仅香港、旧金山、圣保罗有普通点 | 商业布局中有 V2 端点的香港、新加坡、科伦坡才走本批新增市场入口。其余登记不保证生成市场 |
| [市场中心 Y](../data/formal/build494/market.json)及[调整](../data/formal/build495/markets.json) | 331 行含 151 个旧项和 180 个中心。去掉 28 个仅车站项，余 152 个中心。另有 28 个条件首府单位 K | 106 个名录城市命中 Y，其中 11 个缺点。K 仍需网络入口。晋级不新增同名城市 |
| [交通身份](../data/alpha/historical_transport_network_1900/map_identities.json)及[门户](../data/alpha/historical_transport_network_1900/gateway_positions.json) | 186 个身份，167 个门户。另查 [135 个铁路端点](../data/transport_v2/international_rail_1900_expanded.json)和[42 个海运端点](../data/transport_v2/maritime_corridors_1900.json) | 福州、重庆有门户，长崎有门户和海运端点。南锡有铁路端点。均缺独立城市点 |

197 个缺点中，M 命中匹兹堡、巴库、鹿特丹、巴塞罗那、新加坡、仰光、重庆、科伦坡、热那亚、哈瓦那、马尼拉。Y 命中巴尔的摩、巴塞尔、波哥大、布加勒斯特、布法罗、哥本哈根、底特律、里斯本、马德里、孟菲斯、墨西哥城。两组不重叠。罗萨里奥按[市场别名表](../data/formal/commercial_market_identity_1900.json)归并。Y 优先匹配点号，hub 再按同城名称和 8 公里内锚点识别。邻近港站不替代城市。

**从地名录反查。** 197 个缺点中，175 城有 G 且 G 达标，6 城有 G 但 G 未达标，分别为南锡、土伦、日内瓦、墨西拿、穆尔西亚、阿贝奥库塔。其余 16 城在独立 G、A、M、Y 均未命中，仍有景观名录与中文名。

| 缺点且缺独立 G 的地区 | 城市 |
| --- | --- |
| 英爱 7 | 伯肯黑德、克罗伊登、盖茨黑德、奥尔德姆、索尔福德、南希尔兹、西汉姆 |
| 德国 5 | 阿尔托纳、巴门、夏洛滕堡、埃尔伯费尔德、埃森 |
| 法国、西班牙各 1 | 圣艾蒂安、塞维利亚 |
| 中国、中亚各 1 | 武昌、布哈拉 |

反向筛 G 的 285 个过线行，274 个可归入名录。另 11 项为朗达、英国罗切斯特、鲁尔、斯托克、意大利锡拉库萨、威斯巴登、武汉、伍珀塔尔、布雷斯特、格莱维茨、奥格斯堡。涉及合并区、后世市界、同名误配或近年普查未过线。保留 X 的理由见[决策记录](../data/world_map/historical/city_landscape_1900/decisions.csv)。

**身份校正。** G 另认孟买、加尔各答、南锡、土伦四组异键。南锡、土伦在 G 的 87,000、78,000 均低于后选普查。采用候选表 existing_place_ids 的 102 项，剔除外置表不存在的斯特拉斯堡，补认 Hankou → hankow、Kyoto → kyoto，得到 103。保留当时独立的豪拉、泽西城、纽瓦克、阿勒格尼、索尔福德、夏洛滕堡。汉口不替代武昌。卡塞尔 G 的 2.48527, 50.80109 落在法国同名地点，采用名录的 9.493, 51.312。顿河畔罗斯托夫名录和 G 的 39.41394, 47.23330 偏离历史核心约 23 公里，附表列核心。孟买底图与候选相距约 15 公里，归为同城有点，位置仍有偏差。

**读取路径。** 本机 %LOCALAPPDATA%/WWO-Rust-Candidate/runtime.json 的 data_directory 指向 `D:/programs/WWO/wwo/local-artifacts/strategic-map-phase4/data`。读取其 `maps/regional-2026-11-14/world.json`，含 638 条地图分片元数据、9,058 个行政对象。外置包不受本次 Git 提交锁定。源码以下相对 [rust/strategic-host/src](../rust/strategic-host/src/)。

- [host.rs](../rust/strategic-host/src/host.rs#L293) → [map_release.rs](../rust/strategic-host/src/map_release.rs#L139) → [world.rs](../rust/strategic-host/src/world.rs#L562) 读取地图。[landmarks.rs](../rust/strategic-host/src/landmarks.rs#L375) 追加微缩参考物、站桥和地标。巴黎、伦敦的三个微缩参考物不产生普通城市名牌。
- [cold_scene/placement.rs](../rust/strategic-host/src/cold_scene/placement.rs#L75) 读取 G 供楼群布置。[formal_population/historical.rs](../rust/strategic-host/src/formal_population/historical.rs#L114) 读人口索引。[formal_bootstrap/historical_places.rs](../rust/strategic-host/src/formal_bootstrap/historical_places.rs#L189) 与 [markets.rs](../rust/strategic-host/src/formal_bootstrap/administration/markets.rs#L25) 处理身份和市场。它们没有把 300 城追加到 world.places。行政区、人口面板、建筑和市场均不能证明有普通城市标注。

## 三　有点但看不到的条件

| 层级或条件 | 静态可判定结果 |
| --- | --- |
| 日期与模式 | 176 个聚落有效期为 1900-01-01 至 1901-01-01，右端不含。普通标注须开启标签并通过当前模式筛选。选中不绕过全部前置条件 |
| 世界层 | 放大到 ≤5,500 米/像素进入区域，缩回 ≥7,000 返回世界，中间保留层级。127 个无图符点无世界层普通名牌。49 个允许图符的点中仅 16 个 capital 和 7 个 city 有世界图符资格，名录命中其中 21 个 |
| 政治总览，未选中，关闭人口调试 | 仅区域层做城市分级。世界层无分级，走 125 米/像素截止，透明度为零。此模式下不能靠缩小地图看齐全部大城，政体名仍可能出现 |
| 区域政治总览 | 首都名牌在 1,025–1,250 米/像素过渡到星标。枢纽、城市、城镇名牌分别至 1,250、625、125，上限前 18% 渐隐，还受图符配置上限约束 |
| 其他模式的区域分级名牌 | 首都、枢纽、城市、城镇的名牌分别至 3,900、1,950、1,050、390 米/像素，从上限的 55% 开始渐隐。图符和文字可分开消失 |
| 身份与识读 | 首都依据类型，或有效首府名/最高等级加 20 公里内位置。枢纽依据港口、换装、工业等状态。北京 rank 0 无图符，东京有首都图符。汉口为 settlement，未升枢纽时按城镇。仅名牌点还需可识读。普通搜索至多列 6 项，不遍历所有地名录和交通节点 |
| 冲突与限额 | 投影出屏、面板及国名等先占空间。再按选中、优先级、上一帧保留、点号排序。上帧可放宽图符距离至 1.12 倍。世界/区域共用标记上限分别为 24/160。仅名牌点也占名额。文字尝试 5 个位置，碰撞后仍可缺字 |

依据 [camera.rs](../rust/strategic-host/src/camera.rs#L276)、[ui.rs](../rust/strategic-host/src/ui.rs#L142)、[名牌分级及布局](../rust/strategic-host/src/ui/city_nameplates.rs#L84)、[可识读条件](../rust/strategic-host/src/host.rs#L1248)和[地图搜索](../rust/strategic-host/src/host/map.rs#L234)。附表一的“字”和“图”均已通过存在性核对。**197 个缺点无法用避让解释。** 有点者中，某次缺字究竟由碰撞、视角、识读还是限额引起，须知道帧状态。本次未观测到逐帧结果，避让数量未知。

## 四　区域追查与名录外缺口

### 中国和日本

同一底图上，清朝 8 点，日本 7 点。按项目[政治单元面积](../data/world_map/historical/political_units_1900.json) 11,110,800 和 370,951 平方公里折算，每百万平方公里分别为 0.72、18.87 点，日本为清朝的 26.2 倍。按每千万人口计分别为 0.20、1.59 点。清朝名录覆盖 8/25，日本 7/8。清朝八点均无普通图符，日本东京有。面积、入图率和标注层级共同造成密度差。

| 地带 | 有点 | 缺点及名录估计，单位为万人 |
| --- | --- | --- |
| 沿海与江南 | 广州、上海、天津 | 福州 25、厦门 10、宁波 25.7、杭州 35、苏州 28、无锡 20、佛山 20 |
| 长江干支流与西南 | 南京、汉口 | 镇江 16.8、武昌 25、南昌 15、长沙 22、重庆 18、成都 30、贵阳 10 |
| 北方与西北 | 北京、奉天、西安 | 济南 13.5、开封 15、兰州 11 |
| 日本本土 | 东京、横滨、名古屋、京都、大阪、神户、广岛 | 长崎 10.74。见[1898 年登记比较表](https://en.wikisource.org/wiki/Page:EB1911_-_Volume_15.djvu/181) |

清朝 G 不含港澳 50 条，过线 24 条。武汉合项 45 万不能同时算汉口、武昌、汉阳。名录改用[汉口 1899 年 80 万](https://en.wikisource.org/wiki/Page:Statesman%27s_Year-Book_1899_American_Edition.djvu/821)和武昌 1903 年 25 万，来源范围有差异，不宜直接相加。佛山与南海共键。日本 G 过线 7 条，缺京都。横滨名录用 1898 年 193,762，[横滨市统计](https://www.city.yokohama.lg.jp/city-info/yokohamashi/tokei-chosa/portal/kankobutsu/yokohamajinko/r7dotainenrei.files/26_all.pdf#page=34)列 1900 年 205,106。港澳另有维多利亚城点。朝鲜与台湾均无普通点，汉城在名录，台北在首府表。

**名录外的同时期线索。** 下表均无普通点。前两城按中外异名查 1,760 候选、人口城市索引、G、A、M、Y、Z、交通身份，均无独立行。现代 [CN 定位表](../data/world_map/city_detail/countries/CN.json) 的 GeoNames 1804651、1804386 仅供经纬度定位。

| 城市 | 政体 | 经度, 纬度 | 近年人口和范围 | 与项目差异 |
| --- | --- | --- | --- | --- |
| 云南府／昆明 | 大清 | 102.718, 25.039 | [1896–97 年含郊约 10 万，考察报告第 59 节](https://upload.wikimedia.org/wikipedia/commons/6/60/Report_of_the_mission_to_China_of_the_Blackburn_Chamber_of_commerce%2C_1896-7_-_F.S.A._Bourne%27s_section_%28IA_cu31924023448420%29.pdf#page=107) | 候选表外，市内人口未拆 |
| 湖北老河口 | 大清 | 111.668, 32.386 | [1896–97 年当地报 10–14 万，第 14 节](https://upload.wikimedia.org/wikipedia/commons/6/60/Report_of_the_mission_to_China_of_the_Blackburn_Chamber_of_commerce%2C_1896-7_-_F.S.A._Bourne%27s_section_%28IA_cu31924023448420%29.pdf#page=43) | 候选表外，属估报 |
| 芜湖 | 大清 | 118.374, 31.337 | [1901 年海关估华人约 10.2 万](https://upload.wikimedia.org/wikipedia/commons/b/bb/NLC511-027032013010955-19917_光緒二十七年通商各關華洋貿易總冊.pdf#page=67) | X 取 8 万。口岸范围待核 |

同一海关表估福州 65 万、杭州 70 万、宁波 25.5 万、厦门 9.6 万。前两城数量相差约一倍或更多，厦门跨门槛。汕头 3.8 万、九江 6.2 万、温州 8 万、梧州 5.2 万。另见[1899 年口岸表](https://en.wikisource.org/wiki/Page:Statesman%27s_Year-Book_1899_American_Edition.djvu/821)及[跨年口岸研究](https://www.nber.org/system/files/working_papers/w21886/w21886.pdf#page=15)。不能将跨年均值当作单年市区数。

**向前追查。** [ChinaW](https://doi.org/10.7910/DVN/JCT5NE) 的 [w166 城市规模档](https://geodiscovery.uwm.edu/catalog/sde-columbia-chgis_chinaw_points_gbk/metadata)中，1893 年 ≥12.8 万的 40 个治所，名录排入 19、列 X 9、未列 12。年份早于窗口。下表全属大清，均缺点，仅作追查，不并入 197。坐标为约数。

| 1893 年估计档 | 项目状态 | 治所及经度、纬度 |
| --- | --- | --- |
| 25.6–51.2 万 | 未列 | 潮州 116.623, 23.654 |
| 12.8–25.6 万 | 未列 | 昆明见上。聊城 116.002, 36.451、南通 120.875, 32.030、宜宾 104.640, 28.759、邢台 114.493, 37.062、济宁 116.581, 35.405 |
| 12.8–25.6 万 | 未列 | 衡阳 112.619, 26.889、湘潭 112.900, 27.850、潍县 119.102, 36.710、常德 111.698, 29.032、湖州 120.093, 30.870 |
| 25.6–51.2 万 | X | 太原 112.549, 37.871、芜湖见上 |
| 12.8–25.6 万 | X | 桂林 110.290, 25.274、绍兴 120.583, 30.000、汉阳 114.264, 30.549、扬州 119.417, 32.400、保定 115.465, 38.874、温州 120.667, 27.999、梧州 111.279, 23.477 |

[曹树基对清末济宁的估算](https://history.sjtu.edu.cn/SJTU/JDHistory/kindeditor/Upload/file/20200709/202007090946402010000.pdf#page=27)为至多约 5 万。单用 1893 治所档会引入假阳性。

### 阿拉伯半岛、波斯、阿富汗、中亚及奥斯曼

阿拉伯半岛普通点为零。汉志、也门、亚丁、科威特、巴林、卡塔尔等在政治显示层有区域身份，不能替代具体城市。奥斯曼其余仅君士坦丁堡有点，缺巴格达、士麦那、萨洛尼卡、贝鲁特、阿勒颇和大马士革。波斯德黑兰、大不里士均缺点。[《伊朗百科全书》大不里士条](https://www.iranicaonline.org/articles/tabriz-05-city-in-19th-cent/)给出 1890 年 17–20 万，世纪之交德黑兰已超过它。项目所选 15 万与 17.5 万的排序存疑。

| 无点城市或首府 | 政体 | 经度, 纬度 | 人口证据与判定 |
| --- | --- | --- | --- |
| 麦加 | 奥斯曼汉志 | 39.826, 21.427 | G 和 X 取 6 万。[1900/1903 年估计](https://etheses.whiterose.ac.uk/id/eprint/2197/1/uk_bl_ethos_543079.pdf#page=25)为 12 万，同表麦地那 5.6 万、吉达 2.5 万。常住和朝圣人口难分，[1917 年另估常住 7 万](https://www.qdl.qa/en/archive/81055/vdc_100037114035.0x000087)。保留过线争议 |
| 萨那 | 奥斯曼也门 | 44.207, 15.355 | G 估 5.8 万。属首府缺点 |
| 伊斯法罕 | 卡扎尔波斯 | 51.679, 32.651 | [1891 年约 7–8 万，1911 年含附近村落约 8 万](https://www.iranicaonline.org/articles/isfahan-iii1-the-qajar-period/)。[1908 年估计表](https://en.wikisource.org/wiki/Page%3AEB1911_-_Volume_21.djvu/211)列 10 万，马什哈德 8 万，设拉子、克尔曼各 6 万。不能倒推 1900 |
| 喀布尔 | 阿富汗酋长国 | 69.172, 34.528 | G 7 万。[早期 140,700 很可能覆盖全区](https://www.iranicaonline.org/articles/kabul-ii-historical-geography/)，未确证 1900 市区过线 |
| 塔什干 | 俄国 | 69.216, 41.265 | [1897 年 155,673](https://www.demoscope.ru/weekly/ssp/rus_gub_97.php?reg=86)，D，明确缺点 |
| 布哈拉 | 俄国保护下布哈拉酋长国 | 64.417, 39.775 | [1906 年约 10 万](https://www.gutenberg.org/cache/epub/73258/pg73258.txt)，P，超窗且缺 G |
| 撒马尔罕、浩罕 | 俄国 | 66.948, 39.658 和 70.932, 40.528 | [撒马尔罕 1897 年 55,128](https://www.demoscope.ru/weekly/ssp/rus_gub_97.php?reg=83)。[浩罕 1897 年 81,354，1909 年 113,636](https://static.iea.ras.ru/books/Guboglo/029.pdf#page=12)，越线年份不明 |

### 印度次大陆、东南亚

[1901 年印度普查表 IV，第 16–17 页](https://indica.akshara.ink/archives/census-of-india-1901-1931/in.gov.ignca.30982)的 Class I 有 31 个表项。班加罗尔城 69,447 加民军驻地 89,599 合 159,046，巴罗达城和驻地共用 103,790。按同城合并后 29 城共 6,605,837 人。项目次大陆 28 城去掉锡兰科伦坡，加回仰光、曼德勒，名单与总数对上。另见[《印度帝国地志》人口章](https://akshara.ink/books/imperial-gazetteer-of-india-vol-01-descriptive/chapters/12-chapter-ix-population/)。按这一统计范围，英印含缅甸 29 城缺 18 个地图点。

- 北部、东部缺坎普尔、阿姆利则、斋浦尔、豪拉、巴特那、巴雷利、斯利那加、密拉特。豪拉与加尔各答隔河，保留两城。
- 中部、西部缺海得拉巴、那格浦尔、艾哈迈达巴德、苏拉特、巴罗达。海得拉巴 448,466 含驻地，另有信德省同名城市。
- 南部及锡兰缺班加罗尔、马杜赖、蒂鲁吉拉伯利、科伦坡。次大陆及锡兰缺点的 17 城所选人口合计 2,693,727。
- 东南亚仅河内、西贡有点。曼谷、马尼拉、新加坡、仰光、曼德勒和爪哇三城缺点。法属交趾支那的堤岸 106.659, 10.752 在 X 中，缺点。[1902 年公报](https://upload.wikimedia.org/wikipedia/commons/2/25/Bulletin_du_Comit%C3%A9_de_l%27Asie_fran%C3%A7aise%2C_num%C3%A9ro_14%2C_mai_1902.pdf#page=29)列 1899 年堤岸 124,451、西贡 51,095，1901 年分别为 63,237、47,577。[另一统计](https://www.ier.hit-u.ac.jp/COE/Japanese/discussionpapers/DP98.7/7.htm)列 1900 年两城合计 166,000。不能将西贡 17 万与堤岸直接相加。

### 俄罗斯内陆和西伯利亚

**察里津有统计和行政对象，缺普通城市点。** 俄国察里津 Царицын／Tsaritsyn（今伏尔加格勒）在 44.50184, 48.71939。G 键 `reba:chandler:1520`，普查行 `russia:878`，1897-02-09 为 55,186 人。[候选第 467 行](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L467)按不足十万列 X。[1903 年资料](https://turizm34region.ru/wp-content/uploads/2021/08/nash_kraj_lekcionnyj_material.pdf#page=59)约 79,800。地图含察里津县 `administrative_region:ristat_district_683`。A、M、Y 和普通城市层均无该市。能解释景观名录为何排除，外置底图的编制取舍未见逐城说明。放大或解除避让无法补出这一点。

- 伏尔加河沿线，[喀山 129,959](https://www.demoscope.ru/weekly/knigi/rashyn/rashyn.pdf#page=56)有点，萨拉托夫 137,147、阿斯特拉罕 112,880 缺点。反向对照有点的[下诺夫哥罗德 90,053](https://www.demoscope.ru/weekly/ssp/rus_gub_97.php?reg=25)、萨马拉 89,999。底图选点没有严格按人口降序。
- 西伯利亚 G 中，鄂木斯克 37,376、伊尔库茨克 51,473 有点。托木斯克 84.974, 56.498，52,210，缺点。按 1897 年资料未发现西伯利亚明确过线漏项。过线的罗兹、哈尔科夫、第比利斯、巴库、顿河畔罗斯托夫等见附表。俄属塔什干单列中亚，俄国合并统计为 19 城缺 12。

### 北美

按[美国普查城市表](https://www2.census.gov/library/publications/decennial/1900/abstract/1900-census-1902-abstract.pdf#page=113)，38 座达标城市中 10 座有点。28 座缺点城市合计 5,497,725 人，占这 38 城 14,208,347 人的 38.7%。按当时市界统计，纽约五区合计。阿勒格尼与匹兹堡分列。

| 美国分区 | 全部现有点 | 达标有点/达标 | 缺点 |
| --- | --- | --- | --- |
| 东北诸州及马里兰、华盛顿特区 | 4 | 4/18 | 巴尔的摩、布法罗、匹兹堡、纽瓦克、泽西城、普罗维登斯、罗切斯特、阿勒格尼、伍斯特、纽黑文、锡拉丘兹、帕特森、福尔里弗、斯克兰顿 |
| 中西部 | 3 | 3/14 | 克利夫兰、辛辛那提、底特律、密尔沃基、明尼阿波利斯、圣保罗、印第安纳波利斯、堪萨斯城、托莱多、哥伦布、圣约瑟夫 |
| 南部其余 | 1 | 1/3 | 路易斯维尔、孟菲斯 |
| 西部 | 6 | 2/3 | 洛杉矶 102,479。旧金山、丹佛有点，奥克兰、萨克拉门托、盐湖城、奥格登低于门槛 |

单看大西洋沿岸城市带，波士顿、纽约、费城、华盛顿四点之间缺普罗维登斯、纽黑文、纽瓦克、泽西城、巴尔的摩等。纽约点无法覆盖独立的新泽西城市。加拿大蒙特利尔、多伦多均有点，温尼伯和温哥华也有点。渥太华和纽芬兰圣约翰斯作为首府缺点。

### 北欧、英爱和欧洲大陆

- 北欧缺哥本哈根、哥德堡。[哥德堡 1900 年 130,619](https://runeberg.org/hemarsbok/1931/0089.html)支持 P 越线。哥本哈根按[欧洲近年对照表](https://www.gutenberg.org/files/35473/35473-h/35473-h.htm)1901 年含郊约 47.7 万。赫尔辛基为俄属芬兰首府，24.941, 60.173，缺点，G 9.7 万，[市统计约 9.3 万](https://www.hel.fi/hel2/tietokeskus/julkaisut/pdf/QUARTERLY_03_11_verkko.pdf#page=40)。冰岛雷克雅未克缺点。瑞挪两都斯德哥尔摩、克里斯蒂安尼亚均有点。
- 英爱 37 城缺 30，缺点城合计 5,711,168 人。利兹、谢菲尔德、贝尔法斯特、布里斯托尔、都柏林均超过 29 万。另查[英格兰和威尔士普查的 1901 比较列](https://www.visionofbritain.org.uk/census/EW1911PRE/2)，英国米德尔塞克斯 Willesden 城区（−0.230, 51.550）114,811、Tottenham 城区（−0.070, 51.590）102,703。两者缺候选、G、人口城市索引和底图点。属大伦敦郊区，独立城市口径待定。
- [德国 1900 年 33 城表](https://www.numdam.org/item/JSFS_1901__42__210_0.pdf#page=6)中仅 6 城有点。其余 27 城共 4,903,161 人。布雷斯劳、德累斯顿均接近或超过 40 万。鲁尔总项不能再加埃森和多特蒙德，伍珀塔尔不能替代巴门和埃尔伯费尔德。法国底图 60 点，只有 10 点命中 15 城名录。最密的法国外置点群仍缺鲁贝、圣艾蒂安、尼斯、南锡、土伦。
- 其余欧洲 42 城缺 30。名录把市镇、中心区和含郊范围混用。意大利那不勒斯 1901 年中心 492,693，市镇约 56.5 万。墨西拿中心 92,410，市镇 149,778。两者不可混作一个门槛。西班牙加的斯 P 估 11.3 万，[普查仅 69,382](https://www.ine.es/inebaseweb/pdfDispacher.do?td=69543#page=4)。[卡塔赫纳 99,871](https://ine.es/inebaseweb/pdfDispacher.do?td=90738#page=2)取整成 10 万会误判。日内瓦 G 59,437、P 105,000，穆尔西亚 G 74,000、P 111,539，均须保留边界说明。西西里锡拉库萨与纽约锡拉丘兹分开处理。

### 拉美、加勒比、非洲与大洋洲

- 拉美及加勒比缺墨西哥城、瓜达拉哈拉、哈瓦那、波哥大、萨尔瓦多、累西腓。墨西哥内陆两城均有当年记录。[普埃布拉 93,521](https://www.inegi.org.mx/contenido/productos/prod_serv/contenidos/espanol/bvinegi/productos/integracion/pais/historicas/EHM%201.pdf#page=40)未过线。阿根廷科尔多瓦有点，[1895 年 54,763、1906 年 92,776](https://asihf.org/wp-content/uploads/2024/02/articulo26_06.pdf#page=5)。南美内陆拉巴斯、基多、亚松森等目录首府缺点。
- [巴西 1900 年城市排序](https://repositorio.unesp.br/bitstreams/277c43ef-a6d0-402e-996c-27cf7746625b/download#page=53)前四城过线。里约 691,565、圣保罗 239,820 有点。萨尔瓦多 205,813、累西腓 113,106 缺点，后者比项目估值少 41,894。贝伦 96,560、阿雷格里港 73,674、马瑙斯 50,300、库里蒂巴 49,755、福塔莱萨 48,369。州府缺点与十万城漏计分开。
- 非洲 9 城缺 3。伊巴丹项目 20.4 万，[另一统计约 21 万](https://sahistory.org.za/sites/default/files/archive-files3/freund_african_city_historybook4me.org_.pdf#page=78)。马拉喀什 12 万为编纂估计。阿贝奥库塔 1909 年 15 万与 G 的 6 万冲突。开罗、亚历山大港均有点。阿克拉 1901 年和达喀尔 1904 年均约 1.8 万，喀土穆三镇 1905 年合计约 7.7 万。
- 非洲另有两处 X 值得保留。摩洛哥非斯（−5.010, 34.033）缺点，项目 9.6 万，[另一估算 1900 年约 10 万](https://brill.com/previewpdf/book/edcoll/9789004280144/B9789004280144-s020.xml#page=1)。埃塞俄比亚首都亚的斯亚贝巴（38.753, 9.034）缺点，[1897 年广域聚落约 10 万](https://citeseerx.ist.psu.edu/document?doi=e51e524b1ff4995dcd6f12333a9f244b0d3043cc&repid=rep1&type=pdf#page=9)，[另一估计 1900 年 5 万](https://senseable.mit.edu/papers/pdf/20140630_Ratti_ProtectiveBubble_Fireplace.pdf#page=141)。未计入确证数。
- 大洋洲悉尼、墨尔本、阿德莱德有点。昆士兰布里斯班按 1901 年统计 119,428，缺点。西澳珀斯、塔斯马尼亚霍巴特、新西兰惠灵顿为首府缺点。

### 首府身份和首都标注

[政治目录](../data/world_map/historical/political_units_1900.json)的 151 个单元，28 个有同城点，123 个缺点。拉美及加勒比 30 个缺 25，非洲 52 个缺 46。这里计首府字段，首府共用时不等于不同城市数。附表三覆盖项目政治单元，未穷举所有下辖省、州、县首府。名录外首府不默认达到十万人。

开局外置政体表 163 条，15 条仅供显示，148 条非展示专用。南、东北、西北罗得西亚三项从 1 月 29 日生效，1 月 1 日由展示身份表示。按开局非展示专用口径 28/148 有同城点，缺 120。按首都分级条件只有 27 个点达到首都级，含 16 个 capital、8 个 admin_primary 和北京、圣彼得堡、君士坦丁堡。布宜诺斯艾利斯点 −58.432513, −34.610715，首府锚点 −58.6725, −34.5875，相距约 22.1 公里，超过 20 公里，即使同名且 rank 0 也无法靠该政体升首都级。

| 1900 年辖区 | 项目目录 | 另核的实际首府 | 城市点 |
| --- | --- | --- | --- |
| 德属东非 | 多多马 | [达累斯萨拉姆](https://digitallibrary.un.org/record/208314/files/TheChallengeOfUrbanization.pdf#page=85)，39.28, −6.82 | 缺 |
| 英属中非保护地 | 尼亚萨兰／利隆圭 | [松巴](https://zombacitycouncil.mw/about-us/)，35.32, −15.39 | 缺 |
| 塞内加尔及法属西非 | 达喀尔、圣路易 | [圣路易](https://whc.unesco.org/fr/list/956)，−16.51, 16.02，两项共用 | 缺 |

## 五　人口底数和空间分布

### 统计总量、行政分区与城市查询

1. [全球研究账户](../data/historical_population_1900/world_accounts.json)有 160 个研究单元。[经济底表](../data/alpha/historical_world_economy_1900/countries_compact.json)将其分派给 151 个单元，开局总人口 1,595,074,246。部分岛屿或殖民地通过 population_allocations 归入别处。行政或市场账户与地理居民范围会有差异。
2. [运行清单](../data/historical_population_1900/runtime-manifest.json)指定人口版本 45、市场校准 4。[45](../data/historical_population_1900/opening_v45.json) 继承 [44](../data/historical_population_1900/opening_v44.json) 和 [43](../data/historical_population_1900/opening_v43.json)。本机城市索引的 1,698 个键及人口与该提交一致，所查开局组及分区人口一致。复算按[开局分配](../rust/strategic-host/src/formal_population/opening.rs#L515)把原分区数和余额作为权重，用经济总量乘各权重占比。向下取整后按余数从大到小补齐，同余按分区编号序，余额在末。表中为静态复算的开局值。
3. [行政资源表](../data/world_map/historical/district_resources_1900.json)有 8,722 行。36 个单元有 1,470 个统计叶，其中澳大利亚 6 个殖民地各只有 1 叶。115 个无叶单元跨 3,865 个资源区。另有 8 个单元合计 54,185,244 人留在上级。合计 1,470 + 115 + 8 = 1,593 个分配项。没有下级统计叶仍可由[行政查询](../rust/strategic-host/src/formal_bootstrap/population_lookup.rs#L7)回退到上级。[市场分配](../rust/strategic-host/src/formal_bootstrap/administration/markets/alignment.rs#L502)可用剩余土地权重、境内全部权重或城市站附近资源区。派到市场的人数不等同于实测城镇人口。
4. 只按声明绑定核对，118 个地点引用中 105 个能对上外置聚落。按 [F7 查询](../rust/strategic-host/src/pop_debug_ui.rs#L692)、[同界规则](../rust/strategic-host/src/formal_population/inspection.rs#L124)和[历史档案](../rust/strategic-host/src/formal_population/historical.rs#L159)区分同界实时总量、仅有历史值、两者均无。这里的实时指开局对应账户具备取值条件。

| 查询集合 | 可取同界总量 | 仅有历史值 | 均无 |
| --- | --- | --- | --- |
| 176 个聚落 | 16 | 104 | 56 |
| 其中 103 个名录有点城市 | 15 | 87 | 1 |

[调试标记](../rust/strategic-host/src/ui.rs#L163)排除 settlement。103 个匹配点中 101 个类型可走此分支，汉口、兰斯要依靠普通名牌或对应编号。[鼠标未命中聚落时](../rust/strategic-host/src/host/map.rs#L405)可退到行政区或政体。不能把回退值当成城市人口。

京都有地图点，名录采用 1898 年 353,139，但点未绑对应 city_key。汉口档案取到武汉合计 450,000。河内和开普敦档案分别只有 72,000、77,668，与名录 103,000、169,641 不同。87 个仅有历史值的点中，48 个与名录人口不同。伯明翰档案 1,248,000，名录 522,204。曼彻斯特为 1,435,000 对 543,872。泰恩河畔纽卡斯尔为 615,000 对 215,328。年份、合并范围和统计来源均影响结果。这些大数是档案参照，不能用来证明英格兰人口账户多计。附表一列出每个匹配点能取到的数。历史数和日期能显示，也不代表界面有逐条来源。

外置 `city-models/catalogue.json` 另有 303 项，带 kit 和 plan 的 300 个编号覆盖名录，其余为伦敦、巴黎和巴黎外缘。模型目录命中不能证明帧内有城市名或已加载其城景。

### 重点抽样

| 地区 | 开局人口与分区 | 分布证据及判断 |
| --- | --- | --- |
| 清朝 | 400,629,137，89 叶，6 个汇总 | 根余额 11,264,907，另有四川 2,795,801、山东 9,281,981 明列省内未定位，合计 23,342,689，占 5.83%。后两项已经计入叶，不能重复相加到总量 |
| 清朝内陆 | 湖南 25,027,058，江苏 31,402,331，福建 11,986,678 | 武昌府 2,509,300、汉阳府 3,350,895、成都府 3,916,538、重庆府 6,470,807。均有人口。府数无法直接证明对应城区有多少人 |
| 日本本土 | 44,012,686，47 叶，无余额 | 东京府 1,935,986、大阪府 1,512,859、长崎县 881,449。按 census_districts 直接对应分区，日本 47/47，清朝 0/89。清朝仍有历史府省分区和其他关联途径 |
| 波斯、阿富汗 | 9,594,439、4,455,815 | 68、52 个资源区，均仅有上级总量。不能从正式统计分区还原德黑兰、大不里士或喀布尔在全国所占份额 |
| 阿拉伯半岛、奥斯曼 | 特鲁西尔 40,084、阿曼 262,880 均仅总量。奥斯曼 31,224,546，30 叶 | 奥斯曼余额 7,045,471，占 22.56%。未单列汉志、也门。巴格达、巴士拉、摩苏尔资料不全，未独立分配。半岛人口跨多个账户 |
| 中亚、俄国 | 布哈拉 1,167,310、希瓦 610,972，仅总量。俄国 135,382,043，132 叶 | 撒马尔罕州 908,596、费尔干纳州 1,661,015。萨拉托夫省 2,541,714、托木斯克省 2,036,557、伊尔库茨克省 543,314。缺察里津市点不等于整省空白 |
| 英印含缅甸 | 295,470,713，156 叶，余额 13,840,994，占 4.68% | 中央省 10,031,872、旁遮普及西北边区 22,317,438、巴特那区 1,650,418、海得拉巴土邦 11,243,030。没有足够的直接城市边界绑定来验证内陆城内分布 |
| 锡兰及东南亚 | 锡兰 4,078,392，仅总量。菲律宾 7,486,031，7 叶。荷属东印度 44,363,679，17 叶 | 菲律宾上级余额 5,511,725，占 73.63%。荷属东印度余额 16,271,347，占 36.68%。两项均含统计范围差异，后者不能直接等于外岛人口 |
| 美国本土 | 75,434,505，156 叶，无余额 | 巴尔的摩 508,819、克利夫兰 381,664、布法罗 352,291、洛杉矶 102,451 均有城市分区且缺点。芝加哥 1,698,114 有点。全球标记 urban_municipality 或 exact 且达到 10 万的 43 叶中，15 叶有同界点，余 28 叶即美国缺点城 |
| 英爱、法国、德国 | 41,591,826、39,211,309、55,650,279，分别 121、341、26 叶 | 法国每千万人约 15.3 个底图聚落，英爱 2.2、德国 1.1。法国内部集中布点与三国人口规模不成比例 |
| 北欧、加拿大 | 瑞挪 7,315,799，2 叶。丹麦 2,475,248，7 叶。加拿大 5,268,271，8 叶 | 统计叶的尺度不统一。丹麦经济账户另计丹属西印度 30,825。芬兰在俄国范围。冰岛与纽芬兰均仅总量 |
| 拉美、加勒比 | 30 个政治单元中仅墨西哥 30 叶、巴西 21、阿根廷 23、哥伦比亚 2 | 圣保罗州 2,210,375，市为 239,820，不可互换。其余 26 个单元缺少单元以下统计叶 |
| 非洲 | 52 个单元中 49 个仅有总量，合计 118,430,581 | 仅埃及、毛里求斯、桑给巴尔有叶。埃及仍有余额 212,457。阿尔及尔、开普敦等有点也无法仅由所在政治单元总量复原城区 |
| 大洋洲 | 12 个单元中澳洲 6 殖民地各 1 叶，其余 6 个仅有总量 | 新南威尔士、维多利亚、昆士兰有开局总量。不能据此估出悉尼、墨尔本、布里斯班的城内人口分布 |

### 与历史总量对照

- [联合国历史回顾](https://www.un.org/development/desa/pd/sites/www.un.org.development.desa.pd/files/files/documents/2025/Sep/undesa_pd_1966_world_population_prospects_as_assessed_in_1963.pdf#page=58)支持中国约 4 亿量级。经济账户含中国 400,038,694 和蒙古 590,443。[日本统计局](https://www.stat.go.jp/english/data/kokusei/2010/final_en/pdf/summary.pdf#page=4)后修数 43,847,000，项目高约 0.38%。[英印 1901 年普查](https://www.tradeshouselibrary.org/uploads/4/7/7/2/47723681/census_of_the_british_empire._1901.pdf#page=156)为 294,361,056，项目高约 0.38%，含另行分派的亚丁及索科特拉 56,085、巴林 66,589。[波斯约一千万](https://www.iranicaonline.org/articles/economy-viii-in-the-qajar-period/)与项目同量级。现有证据支持点位和分区精度不均，无法据此判定中、波、印总量严重偏低或日本总量严重偏高。
- 同一开局的英爱、法国、德国历史分区控制数为 40,994,912、38,852,748、55,619,152。经济账户分别高 1.46%、0.92%、0.06%。英国账户含香港 350,735、塞浦路斯 232,434 等。法国账户含法属印度 276,999 等。总量接近也可能有跨区归账。
- [美洲开局资料](../data/historical_population_1900/collections/americas/README.md)中墨西哥同日估计 13,447,810，经济表直接采用 ft_mexico 14,636,116，多 1,188,306 人，约 8.84%。相比[1900 年 10 月普查约 1,361 万](https://www.inegi.org.mx/contenidos/productos/prod_serv/contenidos/espanol/bvinegi/productos/historicos/2104/702825491406/702825491406_2.pdf#page=16)仍高约 7.6%。30 叶无余额也会整体偏移。锡兰从本岛开局估计 3,469,224 换用 ft_ceylon 4,078,392，高 17.56%。
- 巴巴多斯原本岛 193,861，账户 478,481。差额 284,620 全来自格林纳达 62,570、背风群岛 127,607、圣卢西亚 49,152、圣文森特 45,291。葡萄牙账户还含葡属印度 507,239、澳门 63,842、圣多美和普林西比 54,810。奥斯曼从 2,400 万控制数改用 31,224,546，含巴尔干、利比亚及其他代管范围。此类差额首先反映地理范围。

## 六　两轮审计结论

**第一轮检查目标偏移。** 用历史城市反查项目。美国、德国、英印有可比普查表。另用中国治所和海关、欧洲近年表、巴西排序、非洲及西亚估计寻找候选表之外的城市。昆明、老河口、Willesden、Tottenham 为候选表外线索。芜湖、麦加、非斯、亚的斯亚贝巴、堤岸有越线异说。对照同时发现加的斯等反例。上述项目不直接与 197 相加减。项目未覆盖全部城市统计，全球真实漏城数、全部地方首府缺口仍无封闭分母。

**第二轮对抗性复核。** 从点号、别名、图层、查询路径和人口归账反查结论。修正了南锡、土伦的异键，缺点且无 G 从 18 降至 16。将模型覆盖与有名称的聚落点分开，将普通图符与首都星标分开，将政治快照与开局有效身份分开。按静态规则确认了无法靠缩放补回的缺点。未把任何一次具体缺字归因于未经观测的碰撞。

## 附表一　300 城逐项对照

按区列缺点在前，同类按所选人口降序。点号省略 `place:`。图为允许图符，字为无常规图符，区域层可有名牌或首都星标，均受显示条件制约。表末补列各区其余底图聚落，避免把港站、邻市或小镇算作达标。

经纬度按东、北为正，十进制度，取三位小数供定位。取候选的 point，罗斯托夫改列历史核心。城市名第二项为来源或索引中的检索名，可能使用后来的写法。政体按 1900 年前后列，属邦与驻军按统计范围标明。数值保留原精度，估计值的末位不表示逐户计数。点击 D/P 行号可查 selected_observation、比较记录和选取理由。S 编号见附表二。

G 为独立地名录行，A 为旧城市表，M 为商业城市登记，Y 为市场中心，K 为另列的条件性首府入口。所有行都有名录和中文词条。其他表列的横线只表示这五类均未命中。点上人口按 F7 代码路径列同界开局人口或历史档案年份及数值。无点只表示缺少这个查询入口。无值表示点存在但未取到同界数或历史数。

### 1　清朝（不含港澳）　现有 8 点，名录缺 17/25

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 杭州 · Hangzhou | 大清 | 120.167, 30.250 | 350,000 | 1900 | [P 691](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L691) S26 | **缺** | G | 无点 |
| 成都 · Chengdu | 大清 | 104.067, 30.667 | 300,000 | 1900 | [P 578](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L578) S26 | **缺** | G | 无点 |
| 苏州 · Suzhou | 大清 | 120.600, 31.300 | 280,000 | 1900 | [P 401](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L401) S26 | **缺** | G | 无点 |
| 宁波 · Ningbo | 大清 | 121.550, 29.867 | 257,000 | 1900 | [P 257](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L257) S26 | **缺** | G | 无点 |
| 武昌 · Wuchang | 大清 | 114.300, 30.541 | 250,000 | 1903 | [P 242](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L242) S32 | **缺** | — | 无点 |
| 福州 · Fuzhou | 大清 | 119.306, 26.076 | 250,000 | 1900 | [P 653](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L653) S26 | **缺** | G | 无点 |
| 长沙 · Changsha | 大清 | 112.972, 28.196 | 220,000 | 1900 | [P 574](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L574) S26 | **缺** | G | 无点 |
| 无锡 · Wuxi | 大清 | 120.312, 31.491 | 200,000 | 1900 | [P 486](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L486) S26 | **缺** | G | 无点 |
| 佛山 · Foshan | 大清 | 113.119, 23.028 | 200,000 | 1900 | [P 873](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L873) S26 | **缺** | G | 无点 |
| 重庆 · Chongqing | 大清 | 106.578, 29.559 | 180,000 | 1900 | [P 583](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L583) S26 | **缺** | GM | 无点 |
| 镇江 · Chinkiang | 大清 | 119.417, 32.200 | 168,000 | 1900 | [P 581](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L581) S26 | **缺** | G | 无点 |
| 开封 · Kaifeng | 大清 | 114.307, 34.799 | 150,000 | 1900 | [P 738](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L738) S26 | **缺** | G | 无点 |
| 南昌 · Nanchang | 大清 | 115.883, 28.683 | 150,000 | 1900 | [P 871](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L871) S26 | **缺** | G | 无点 |
| 济南 · Jinan | 大清 | 117.120, 36.651 | 135,000 | 1900 | [P 731](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L731) S26 | **缺** | G | 无点 |
| 兰州 · Lanzhou | 大清 | 103.834, 36.061 | 110,000 | 1900 | [P 775](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L775) S26 | **缺** | G | 无点 |
| 厦门 · Xiamen | 大清 | 118.082, 24.480 | 100,000 | 1900 | [P 488](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L488) S26 | **缺** | G | 无点 |
| 贵阳 · Guiyang | 大清 | 106.630, 26.648 | 100,000 | 1900 | [P 683](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L683) S26 | **缺** | G | 无点 |
| 北京 · Beijing | 大清 | 116.397, 39.907 | 1,100,000 | 1900 | [P 430](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L430) S26 | 字 beijing | GAY | 档 1900 · 1,100,000 |
| 汉口 · Hankou | 大清 | 114.286, 30.564 | 800,000 | 1899 | [P 201](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L201) S31 | 字 hankow | Y | 档 1900 · 450,000 |
| 天津 · Tianjin | 大清 | 117.177, 39.142 | 700,000 | 1900 | [P 424](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L424) S26 | 字 tianjin | GY | 档 1900 · 700,000 |
| 上海 · Shanghai | 大清 | 121.458, 31.222 | 619,000 | 1900 | [P 371](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L371) S26 | 字 shanghai | GY | 档 1900 · 619,000 |
| 广州 · Guangzhou | 大清 | 113.250, 23.117 | 585,000 | 1900 | [P 678](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L678) S26 | 字 canton | GY | 档 1900 · 585,000 |
| 南京 · Nanjing | 大清 | 118.767, 32.050 | 270,000 | 1900 | [P 874](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L874) S26 | 字 nanking | GY | 档 1900 · 270,000 |
| 西安 · Xian | 大清 | 108.940, 34.341 | 250,000 | 1900 | [P 489](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L489) S26 | 字 singan | G | 档 1900 · 250,000 |
| 奉天 · Shenyang | 大清 | 123.433, 41.792 | 160,000 | 1900 | [P 374](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L374) S26 | 字 moukden | G | 档 1900 · 160,000 |

### 2　香港、澳门　现有 1 点，名录缺 0/1

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 维多利亚城 · City of Victoria | 英属香港 | 114.154, 22.281 | 181,918 | 1901 | [D 706](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L706) S13 | 字 hong_kong | GM | 档 1900 · 192,000 |

### 3　日本本土　现有 7 点，名录缺 1/8

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 长崎 · Nagasaki | 日本 | 129.878, 32.753 | 107,422 | 1898 | [D 867](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L867) S22 | **缺** | G | 无点 |
| 东京 · Tokyo | 日本 | 139.692, 35.690 | 1,440,121 | 1898 | [D 429](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L429) S22 | 图 tokyo | GAY | 档 1900 · 1,497,000 |
| 大阪 · Osaka | 日本 | 135.502, 34.693 | 821,235 | 1898 | [D 276](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L276) S22 | 字 osaka | GY | 档 1900 · 970,000 |
| 京都 · Kyoto | 日本 | 135.768, 35.012 | 353,139 | 1898 | [D 210](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L210) S22 | 字 kyoto | Y | 无值 |
| 名古屋 · Nagoya | 日本 | 136.906, 35.181 | 244,145 | 1898 | [D 868](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L868) S22 | 字 nagoya | GY | 档 1900 · 260,000 |
| 神户 · Kobe | 日本 | 135.183, 34.691 | 215,780 | 1898 | [D 758](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L758) S22 | 字 kobe | GY | 档 1900 · 242,000 |
| 横滨 · Yokohama | 日本 | 139.638, 35.444 | 193,762 | 1898 | [P 499](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L499) S22 | 字 yokohama | GY | 档 1900 · 245,000 |
| 广岛 · Hiroshima | 日本 | 132.460, 34.397 | 122,306 | 1898 | [D 703](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L703) S22 | 字 hiroshima | GY | 档 1900 · 118,000 |

### 4　朝鲜半岛、台湾　现有 0 点，名录缺 1/1

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 汉城 · Seoul | 大韩帝国 | 126.978, 37.568 | 195,000 | 1900 | [P 367](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L367) S26 | **缺** | GK | 无点 |

### 5　阿拉伯半岛　现有 0 点，无入选行

名录无入选行。低于门槛的城市和门槛有争议的城市见正文。

### 6　卡扎尔波斯　现有 0 点，名录缺 2/2

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 大不里士 · Tabriz | 卡扎尔波斯 | 46.292, 38.080 | 175,000 | 1900 | [P 408](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L408) S26 | **缺** | G | 无点 |
| 德黑兰 · Tehran | 卡扎尔波斯 | 51.422, 35.694 | 150,000 | 1900 | [P 418](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L418) S26 | **缺** | GK | 无点 |

### 7　阿富汗　现有 0 点，无入选行

名录无入选行。低于门槛的城市和门槛有争议的城市见正文。

### 8　中亚　现有 0 点，名录缺 2/2

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 塔什干 · Ташкент | 俄国 | 69.216, 41.265 | 155,673 | 1897 | [D 415](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L415) S27 | **缺** | G | 无点 |
| 布哈拉 · Bokhara | 布哈拉酋长国 | 64.417, 39.775 | 100,000 | 1906 | [P 192](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L192) S14 | **缺** | — | 无点 |

### 9　奥斯曼其余地区　现有 1 点，名录缺 6/7

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 士麦那 · Smyrna | 奥斯曼帝国 | 27.138, 38.413 | 201,000 | 1900 | [P 383](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L383) S26 | **缺** | G | 无点 |
| 大马士革 · Damascus | 奥斯曼帝国 | 36.291, 33.510 | 165,000 | 1900 | [P 605](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L605) S26 | **缺** | G | 无点 |
| 巴格达 · Baghdad | 奥斯曼帝国 | 44.401, 33.341 | 145,000 | 1900 | [P 294](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L294) S26 | **缺** | G | 无点 |
| 阿勒颇 · Aleppo | 奥斯曼帝国 | 37.167, 36.217 | 130,000 | 1900 | [P 585](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L585) S26 | **缺** | G | 无点 |
| 贝鲁特 · Beirut | 奥斯曼帝国 | 35.495, 33.889 | 118,000 | 1900 | [P 514](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L514) S26 | **缺** | G | 无点 |
| 萨洛尼卡 · Salonika | 奥斯曼帝国 | 22.945, 40.639 | 105,000 | 1900 | [P 422](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L422) S08 | **缺** | G | 无点 |
| 君士坦丁堡 · Istanbul | 奥斯曼帝国 | 28.977, 41.005 | 900,000 | 1900 | [P 719](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L719) S26 | 字 istanbul | GAY | 档 1900 · 900,000 |

### 10　印度次大陆及锡兰　现有 11 点，名录缺 17/28

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 海得拉巴 · Hyderabad and Cantonment | 海得拉巴土邦及驻军 | 78.456, 17.384 | 448,466 | 1901 | [D 711](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L711) S19 | **缺** | G | 无点 |
| 坎普尔 · Cawnpore and Cantonment | 英属印度 | 80.346, 26.448 | 197,170 | 1901 | [D 742](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L742) S19 | **缺** | G | 无点 |
| 艾哈迈达巴德 · Ahmedabad and Cantonment | 英属印度 | 72.566, 23.040 | 185,889 | 1901 | [D 538](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L538) S19 | **缺** | G | 无点 |
| 阿姆利则 · Amritsar and Cantonment | 英属印度 | 74.875, 31.637 | 162,429 | 1901 | [D 693](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L693) S19 | **缺** | G | 无点 |
| 斋浦尔 · Jaipur | 斋浦尔土邦 | 75.788, 26.920 | 160,167 | 1901 | [D 723](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L723) S19 | **缺** | G | 无点 |
| 班加罗尔 · Bangalore City including Civil & Mily. Stn. | 迈索尔土邦及英驻地 | 77.594, 12.972 | 159,046 | 1901 | [D 348](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L348) S19 | **缺** | G | 无点 |
| 豪拉 · Howrah | 英属印度 | 88.328, 22.584 | 157,594 | 1901 | [D 247](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L247) S19 | **缺** | G | 无点 |
| 科伦坡 · Colombo Municipality | 英属锡兰 | 79.843, 6.934 | 154,691 | 1901 | [D 592](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L592) S03 | **缺** | GM | 无点 |
| 巴特那 · Patna | 英属印度 | 85.140, 25.610 | 134,785 | 1901 | [D 249](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L249) S19 | **缺** | G | 无点 |
| 巴雷利 · Bareilly and Cantonment | 英属印度 | 79.422, 28.347 | 131,208 | 1901 | [D 375](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L375) S19 | **缺** | G | 无点 |
| 那格浦尔 · Nagpur | 英属印度 | 79.100, 21.150 | 127,734 | 1901 | [D 869](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L869) S19 | **缺** | G | 无点 |
| 斯利那加 · Srinagar | 查谟和克什米尔土邦 | 74.803, 34.088 | 122,618 | 1901 | [D 389](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L389) S19 | **缺** | G | 无点 |
| 苏拉特 · Surat | 英属印度 | 72.830, 21.196 | 119,306 | 1901 | [D 400](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L400) S19 | **缺** | G | 无点 |
| 密拉特 · Meerut and Cantonment | 英属印度 | 77.719, 28.972 | 118,129 | 1901 | [D 831](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L831) S19 | **缺** | G | 无点 |
| 马杜赖 · Madura | 英属印度 | 78.120, 9.917 | 105,984 | 1901 | [D 812](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L812) S19 | **缺** | G | 无点 |
| 蒂鲁吉拉伯利 · Trichinopoly and Cantonment | 英属印度 | 78.686, 10.805 | 104,721 | 1901 | [D 427](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L427) S19 | **缺** | G | 无点 |
| 巴罗达 · Baroda and Cantonment | 巴罗达土邦 | 73.181, 22.307 | 103,790 | 1901 | [D 453](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L453) S19 | **缺** | G | 无点 |
| 加尔各答 · Calcutta | 英属印度 | 88.363, 22.563 | 847,796 | 1901 | [D 243](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L243) S17 | 图 kolkata | GAY | 同界 832,743 |
| 孟买 · Bombay City | 英属印度 | 72.833, 18.940 | 776,006 | 1901 | [D 244](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L244) S18 | 字 bombay | GY | 同界 785,222 |
| 马德拉斯 · Madras and Cantonment | 英属印度 | 80.278, 13.088 | 509,346 | 1901 | [D 810](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L810) S19 | 字 madras | GY | 档 1901 · 509,346 |
| 勒克瑙 · Lucknow and Cantonment | 英属印度 | 80.923, 26.839 | 264,049 | 1901 | [D 803](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L803) S19 | 字 lucknow | GY | 档 1901 · 264,049 |
| 贝拿勒斯 · Benares and Cantonment | 英属印度 | 82.974, 25.318 | 209,331 | 1901 | [D 458](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L458) S19 | 字 benares | GY | 档 1901 · 209,331 |
| 德里 · Delhi and Cantonment | 英属印度 | 77.229, 28.654 | 208,575 | 1901 | [D 613](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L613) S19 | 字 delhi | GY | 档 1901 · 208,575 |
| 拉合尔 · Lahore and Cantonment | 英属印度 | 74.344, 31.550 | 202,964 | 1901 | [D 774](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L774) S19 | 字 lahore | GY | 档 1901 · 202,964 |
| 阿格拉 · Agra and Cantonment | 英属印度 | 78.017, 27.183 | 188,022 | 1901 | [D 522](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L522) S19 | 字 agra | G | 档 1901 · 188,022 |
| 阿拉哈巴德 · Allahabad and Cantonment | 英属印度 | 81.833, 25.449 | 172,032 | 1901 | [D 629](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L629) S19 | 字 allahabad | GY | 档 1901 · 172,032 |
| 浦那 · Poona and Cantonment | 英属印度 | 73.857, 18.520 | 153,320 | 1901 | [D 314](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L314) S19 | 字 poona | GY | 档 1901 · 153,320 |
| 卡拉奇 · Karachi and Cantonment | 英属印度 | 67.082, 24.906 | 116,663 | 1901 | [D 744](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L744) S19 | 字 karachi | GY | 档 1901 · 116,663 |

### 11　东南亚（含缅甸）　现有 2 点，名录缺 8/10

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 曼谷 · Bangkok | 暹罗王国 | 100.501, 13.754 | 267,000 | 1900 | [P 352](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L352) S26 | **缺** | GK | 无点 |
| 仰光 · Rangoon and Cantonment | 英印缅甸 | 96.156, 16.805 | 234,881 | 1901 | [D 493](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L493) S19 | **缺** | GM | 无点 |
| 马尼拉 · Manila city | 美占菲律宾 | 120.975, 14.591 | 219,928 | 1903 | [D 818](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L818) S25 | **缺** | GM | 无点 |
| 新加坡 · Singapore | 英属海峡殖民地 | 103.850, 1.290 | 193,089 | 1901 | [D 381](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L381) S13 | **缺** | GM | 无点 |
| 曼德勒 · Mandalay and Cantonment | 英印缅甸 | 96.084, 21.975 | 183,816 | 1901 | [D 817](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L817) S19 | **缺** | G | 无点 |
| 泗水 · Surabaya | 荷属东印度 | 112.751, -7.249 | 146,000 | 1900 | [P 398](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L398) S26 | **缺** | G | 无点 |
| 巴达维亚 · Jakarta | 荷属东印度 | 106.845, -6.215 | 115,000 | 1900 | [P 724](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L724) S26 | **缺** | GK | 无点 |
| 梭罗 · Surakarta | 荷属东印度 | 110.832, -7.556 | 109,000 | 1900 | [P 399](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L399) S26 | **缺** | G | 无点 |
| 西贡 · Saigon | 法属印度支那 | 106.704, 10.777 | 170,000 | 1900 | [P 704](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L704) S26 | 字 saigon | GY | 档 1900 · 170,000 |
| 河内 · Hà Nội | 法属印度支那 | 105.850, 21.033 | 103,000 | 1900 | [P 694](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L694) S16 | 字 hanoi | G | 档 1900 · 72,000 |

### 12　俄帝国其余地区　现有 11 点，名录缺 11/18

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 罗兹 · Лодзь | 俄国 | 19.467, 51.750 | 314,020 | 1897 | [D 795](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L795) S27 | **缺** | G | 无点 |
| 哈尔科夫 · Харьков | 俄国 | 36.230, 49.993 | 173,989 | 1897 | [D 752](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L752) S27 | **缺** | G | 无点 |
| 第比利斯 · Тифлис | 俄国 | 44.793, 41.710 | 159,590 | 1897 | [D 417](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L417) S27 | **缺** | G | 无点 |
| 维尔纳 · Вильна | 俄国 | 25.283, 54.683 | 154,532 | 1897 | [D 465](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L465) S27 | **缺** | G | 无点 |
| 萨拉托夫 · Саратов | 俄国 | 46.009, 51.541 | 137,147 | 1897 | [D 361](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L361) S27 | **缺** | G | 无点 |
| 顿河畔罗斯托夫 · Ростов-на-Дону | 俄国 | 39.714, 47.218 | 119,476 | 1897 | [D 337](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L337) S27 | **缺** | G | 无点 |
| 图拉 · Тула | 俄国 | 37.573, 54.108 | 114,733 | 1897 | [D 444](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L444) S27 | **缺** | G | 无点 |
| 阿斯特拉罕 · Астрахань | 俄国 | 48.083, 46.367 | 112,880 | 1897 | [D 820](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L820) S27 | **缺** | G | 无点 |
| 叶卡捷琳诺斯拉夫 · Екатеринослав | 俄国 | 35.046, 48.465 | 112,839 | 1897 | [D 624](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L624) S27 | **缺** | G | 无点 |
| 巴库 · Баку | 俄国 | 49.892, 40.378 | 111,904 | 1897 | [D 310](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L310) S27 | **缺** | GM | 无点 |
| 基希讷乌 · Кишинев | 俄国 | 28.842, 47.027 | 108,483 | 1897 | [D 582](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L582) S27 | **缺** | G | 无点 |
| 圣彼得堡 · Санкт-Петербург | 俄国 | 30.264, 59.894 | 1,264,920 | 1897 | [D 345](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L345) S27 | 字 st_petersburg | GAY | 档 1897 · 1,264,920 |
| 莫斯科 · Москва | 俄国 | 37.616, 55.752 | 1,038,591 | 1897 | [D 855](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L855) S27 | 字 moscow | GAY | 档 1897 · 1,038,591 |
| 华沙 · Варшава | 俄国 | 21.012, 52.230 | 683,692 | 1897 | [D 472](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L472) S27 | 字 warsaw | GY | 档 1897 · 683,692 |
| 敖德萨 · Одесса (градоначальство) | 俄国 | 30.733, 46.477 | 403,815 | 1897 | [D 265](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L265) S27 | 字 odessa | GY | 档 1897 · 403,815 |
| 里加 · Рига | 俄国 | 24.106, 56.946 | 282,230 | 1897 | [D 329](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L329) S27 | 字 riga | GY | 档 1897 · 282,230 |
| 基辅 · Киев | 俄国 | 30.524, 50.455 | 247,723 | 1897 | [D 755](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L755) S27 | 字 kiev | G | 档 1897 · 247,723 |
| 喀山 · Казань | 俄国 | 49.135, 55.790 | 129,959 | 1897 | [D 749](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L749) S27 | 字 kazan | GY | 档 1897 · 129,959 |

名录外底图点共 4 个，含下诺夫哥罗德、萨马拉、鄂木斯克、伊尔库茨克。

### 13　美国　现有 14 点，名录缺 28/38

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 巴尔的摩 · Baltimore | 美国 | -76.612, 39.290 | 508,957 | 1900 | [D 320](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L320) S29 | **缺** | GY | 无点 |
| 克利夫兰 · Cleveland | 美国 | -81.695, 41.499 | 381,768 | 1900 | [D 588](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L588) S29 | **缺** | G | 无点 |
| 布法罗 · Buffalo | 美国 | -78.849, 42.905 | 352,387 | 1900 | [D 555](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L555) S29 | **缺** | GY | 无点 |
| 辛辛那提 · Cincinnati | 美国 | -84.457, 39.162 | 325,902 | 1900 | [D 586](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L586) S29 | **缺** | G | 无点 |
| 匹兹堡 · Pittsburgh | 美国 | -79.996, 40.441 | 321,616 | 1900 | [D 295](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L295) S29 | **缺** | GM | 无点 |
| 底特律 · Detroit | 美国 | -83.046, 42.331 | 285,704 | 1900 | [D 619](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L619) S29 | **缺** | GY | 无点 |
| 密尔沃基 · Milwaukee | 美国 | -87.906, 43.039 | 285,315 | 1900 | [D 843](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L843) S29 | **缺** | G | 无点 |
| 纽瓦克 · Newark | 美国 | -74.172, 40.736 | 246,070 | 1900 | [D 1739](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L1739) S29 | **缺** | G | 无点 |
| 泽西城 · Jersey City | 美国 | -74.043, 40.719 | 206,433 | 1900 | [D 1738](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L1738) S29 | **缺** | G | 无点 |
| 路易斯维尔 · Louisville | 美国 | -85.758, 38.253 | 204,731 | 1900 | [D 799](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L799) S29 | **缺** | G | 无点 |
| 明尼阿波利斯 · Minneapolis | 美国 | -93.265, 44.980 | 202,718 | 1900 | [D 844](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L844) S29 | **缺** | G | 无点 |
| 普罗维登斯 · Providence | 美国 | -71.413, 41.824 | 175,597 | 1900 | [D 312](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L312) S29 | **缺** | G | 无点 |
| 印第安纳波利斯 · Indianapolis | 美国 | -86.158, 39.768 | 169,164 | 1900 | [D 716](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L716) S29 | **缺** | G | 无点 |
| 堪萨斯城 · Kansas City | 美国 | -94.583, 39.102 | 163,752 | 1900 | [D 743](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L743) S29 | **缺** | G | 无点 |
| 圣保罗市 · St. Paul | 美国 | -93.090, 44.946 | 163,065 | 1900 | [D 1731](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L1731) S29 | **缺** | G | 无点 |
| 罗切斯特 · Rochester | 美国 | -77.611, 43.161 | 162,608 | 1900 | [D 333](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L333) S29 | **缺** | G | 无点 |
| 托莱多 · Toledo | 美国 | -83.537, 41.653 | 131,822 | 1900 | [D 431](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L431) S29 | **缺** | G | 无点 |
| 阿勒格尼 · Allegheny | 美国 | -80.006, 40.453 | 129,896 | 1900 | [D 1750](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L1750) S29 | **缺** | G | 无点 |
| 哥伦布 · Columbus | 美国 | -82.999, 39.961 | 125,560 | 1900 | [D 593](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L593) S29 | **缺** | G | 无点 |
| 伍斯特 · Worcester | 美国 | -71.800, 42.267 | 118,421 | 1900 | [D 480](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L480) S29 | **缺** | G | 无点 |
| 锡拉丘兹 · Syracuse | 美国 | -76.147, 43.048 | 108,374 | 1900 | [D 1745](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L1745) S29 | **缺** | G | 无点 |
| 纽黑文 · New Haven | 美国 | -72.928, 41.308 | 108,027 | 1900 | [D 879](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L879) S29 | **缺** | G | 无点 |
| 帕特森 · Paterson | 美国 | -74.172, 40.917 | 105,171 | 1900 | [D 288](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L288) S29 | **缺** | G | 无点 |
| 福尔里弗 · Fall River | 美国 | -71.155, 41.701 | 104,863 | 1900 | [D 645](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L645) S29 | **缺** | G | 无点 |
| 圣约瑟夫 · St. Joseph | 美国 | -94.846, 39.766 | 102,979 | 1900 | [D 1732](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L1732) S29 | **缺** | G | 无点 |
| 洛杉矶 · Los Angeles | 美国 | -118.244, 34.052 | 102,479 | 1900 | [D 798](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L798) S29 | **缺** | G | 无点 |
| 孟菲斯 · Memphis | 美国 | -90.049, 35.150 | 102,320 | 1900 | [D 836](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L836) S29 | **缺** | GY | 无点 |
| 斯克兰顿 · Scranton | 美国 | -75.662, 41.409 | 102,026 | 1900 | [D 363](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L363) S29 | **缺** | G | 无点 |
| 纽约 · New York City (five boroughs) | 美国 | -74.006, 40.714 | 3,437,202 | 1900 | [D 881](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L881) S29 | 字 new_york | GAY | 同界 3,436,270 |
| 芝加哥 · Chicago | 美国 | -87.650, 41.850 | 1,698,575 | 1900 | [D 580](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L580) S29 | 字 chicago | GY | 同界 1,698,114 |
| 费城 · Philadelphia | 美国 | -75.167, 39.950 | 1,293,697 | 1900 | [D 293](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L293) S29 | 字 philadelphia | GY | 同界 1,293,346 |
| 圣路易斯 · St. Louis | 美国 | -90.199, 38.627 | 575,238 | 1900 | [D 391](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L391) S29 | 字 st_louis | GY | 同界 575,082 |
| 波士顿 · Boston | 美国 | -71.060, 42.358 | 560,892 | 1900 | [D 535](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L535) S29 | 字 boston | GY | 同界 560,740 |
| 旧金山 · San Francisco | 美国 | -122.419, 37.775 | 342,782 | 1900 | [D 353](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L353) S29 | 字 san_francisco | GM | 同界 342,689 |
| 新奥尔良 · New Orleans | 美国 | -90.075, 29.955 | 287,104 | 1900 | [D 880](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L880) S29 | 字 new_orleans | GY | 同界 287,026 |
| 华盛顿 · Washington | 美国 | -77.023, 38.914 | 278,718 | 1900 | [D 473](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L473) S29 | 图 washington | GAY | 档 1900 · 278,718 |
| 丹佛 · Denver | 美国 | -104.985, 39.738 | 133,859 | 1900 | [D 615](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L615) S29 | 字 denver | GY | 同界 133,823 |
| 奥马哈 · Omaha | 美国 | -95.998, 41.252 | 102,555 | 1900 | [D 268](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L268) S29 | 字 omaha | GY | 同界 102,527 |

名录外底图点共 4 个，含盐湖城、奥格登、奥克兰、萨克拉门托。

### 14　加拿大、纽芬兰　现有 4 点，名录缺 0/2

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 蒙特利尔 · Montreal | 加拿大自治领 | -73.588, 45.509 | 267,730 | 1901 | [D 852](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L852) S04 | 字 montreal | GY | 档 1900 · 325,000 |
| 多伦多 · Toronto | 加拿大自治领 | -79.416, 43.700 | 208,040 | 1901 | [D 433](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L433) S04 | 字 toronto | GY | 档 1900 · 205,000 |

名录外底图点共 2 个，含温尼伯、温哥华。

### 15　北欧（含芬兰）　现有 3 点，名录缺 2/4

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 哥本哈根 · Copenhagen | 丹麦王国 | 12.566, 55.676 | 462,000 | 1900 | [P 596](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L596) S26 | **缺** | GY | 无点 |
| 哥德堡 · Goteborg | 瑞挪联合 | 11.975, 57.709 | 130,000 | 1900 | [P 667](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L667) S26 | **缺** | G | 无点 |
| 斯德哥尔摩 · Stockholm | 瑞挪联合 | 18.065, 59.333 | 300,000 | 1900 | [P 392](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L392) S26 | 图 stockholm | GY | 档 1900 · 300,000 |
| 克里斯蒂安尼亚 · Oslo | 瑞挪联合 | 10.752, 59.914 | 227,000 | 1900 | [P 278](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L278) S26 | 字 oslo | GY | 档 1900 · 227,000 |

名录外底图点共 1 个，含卑尔根。

### 16　英爱　现有 9 点，名录缺 30/37

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 利兹 · Leeds | 英国 | -1.548, 53.796 | 428,968 | 1901 | [D 779](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L779) S13 | **缺** | G | 无点 |
| 谢菲尔德 · Sheffield | 英国 | -1.470, 53.381 | 380,793 | 1901 | [D 373](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L373) S13 | **缺** | G | 无点 |
| 贝尔法斯特 · Belfast County Borough | 英国 | -5.930, 54.597 | 349,180 | 1901 | [D 448](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L448) S20 | **缺** | G | 无点 |
| 布里斯托尔 · Bristol | 英国 | -2.597, 51.455 | 328,945 | 1901 | [D 548](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L548) S13 | **缺** | G | 无点 |
| 都柏林 · Dublin County Borough | 英国 | -6.249, 53.333 | 290,638 | 1901 | [D 627](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L627) S20 | **缺** | G | 无点 |
| 布拉德福德 · Bradford | 英国 | -1.752, 53.794 | 279,767 | 1901 | [D 536](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L536) S13 | **缺** | G | 无点 |
| 西汉姆 · West Ham | 英国 | 0.003, 51.541 | 267,358 | 1901 | [D 241](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L241) S13 | **缺** | — | 无点 |
| 赫尔河畔金斯顿 · Kingston upon Hull | 英国 | -0.335, 53.745 | 240,259 | 1901 | [D 709](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L709) S13 | **缺** | G | 无点 |
| 诺丁汉 · Nottingham | 英国 | -1.150, 52.954 | 239,743 | 1901 | [D 262](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L262) S13 | **缺** | G | 无点 |
| 索尔福德 · Salford | 英国 | -2.275, 53.486 | 220,957 | 1901 | [D 232](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L232) S13 | **缺** | — | 无点 |
| 莱斯特 · Leicester | 英国 | -1.132, 52.639 | 211,579 | 1901 | [D 782](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L782) S13 | **缺** | G | 无点 |
| 朴次茅斯 · Portsmouth | 英国 | -1.083, 50.817 | 188,133 | 1901 | [D 306](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L306) S12 | **缺** | G | 无点 |
| 博尔顿 · Bolton | 英国 | -2.433, 53.583 | 168,215 | 1901 | [D 530](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L530) S12 | **缺** | G | 无点 |
| 加的夫 · Cardiff | 英国 | -3.179, 51.482 | 164,333 | 1901 | [D 570](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L570) S13 | **缺** | G | 无点 |
| 邓迪 · Dundee | 英国 | -2.967, 56.500 | 161,173 | 1901 | [D 631](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L631) S12 | **缺** | G | 无点 |
| 阿伯丁 · Aberdeen | 英国 | -2.098, 57.144 | 153,114 | 1901 | [D 710](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L710) S13 | **缺** | G | 无点 |
| 桑德兰 · Sunderland | 英国 | -1.382, 54.905 | 146,077 | 1901 | [D 397](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L397) S12 | **缺** | G | 无点 |
| 奥尔德姆 · Oldham | 英国 | -2.111, 53.541 | 137,246 | 1901 | [D 220](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L220) S12 | **缺** | — | 无点 |
| 克罗伊登 · Croydon | 英国 | -0.101, 51.373 | 133,895 | 1901 | [D 195](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L195) S12 | **缺** | — | 无点 |
| 布莱克本 · Blackburn | 英国 | -2.488, 53.749 | 127,626 | 1901 | [D 527](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L527) S12 | **缺** | G | 无点 |
| 布赖顿 · Brighton | 英国 | -0.137, 50.823 | 123,478 | 1901 | [D 546](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L546) S12 | **缺** | G | 无点 |
| 普雷斯顿 · Preston | 英国 | -2.717, 53.767 | 112,989 | 1901 | [D 311](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L311) S12 | **缺** | G | 无点 |
| 诺里奇 · Norwich | 英国 | 1.298, 52.628 | 111,733 | 1901 | [D 261](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L261) S12 | **缺** | G | 无点 |
| 伯肯黑德 · Birkenhead | 英国 | -3.016, 53.389 | 110,915 | 1901 | [D 190](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L190) S12 | **缺** | — | 无点 |
| 盖茨黑德 · Gateshead | 英国 | -1.604, 54.961 | 109,888 | 1901 | [D 199](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L199) S12 | **缺** | — | 无点 |
| 普利茅斯 · Plymouth | 英国 | -4.143, 50.375 | 107,636 | 1901 | [D 296](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L296) S12 | **缺** | G | 无点 |
| 德比 · Derby | 英国 | -1.475, 52.923 | 105,912 | 1901 | [D 616](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L616) S12 | **缺** | G | 无点 |
| 哈利法克斯 · Halifax | 英国 | -1.858, 53.727 | 104,936 | 1901 | [D 688](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L688) S12 | **缺** | G | 无点 |
| 南安普敦 · Southampton | 英国 | -1.404, 50.904 | 104,824 | 1901 | [D 386](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L386) S12 | **缺** | G | 无点 |
| 南希尔兹 · South Shields | 英国 | -1.434, 54.995 | 100,858 | 1901 | [D 235](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L235) S12 | **缺** | — | 无点 |
| 伦敦 · London | 英国 | -0.120, 51.511 | 4,536,541 | 1901 | [D 796](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L796) S13 | 图 london | GAY | 档 1900 · 6,480,000 |
| 格拉斯哥 · Glasgow | 英国 | -4.258, 55.865 | 761,709 | 1901 | [D 663](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L663) S13 | 字 glasgow | GY | 档 1900 · 1,015,000 |
| 利物浦 · Liverpool | 英国 | -2.992, 53.408 | 684,958 | 1901 | [D 794](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L794) S13 | 字 liverpool | GY | 档 1900 · 940,000 |
| 曼彻斯特 · Manchester | 英国 | -2.237, 53.481 | 543,872 | 1901 | [D 816](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L816) S13 | 字 manchester | GY | 档 1900 · 1,435,000 |
| 伯明翰 · Birmingham | 英国 | -1.900, 52.481 | 522,204 | 1901 | [D 525](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L525) S13 | 字 birmingham | GY | 档 1900 · 1,248,000 |
| 爱丁堡 · Edinburgh | 英国 | -3.196, 55.952 | 316,837 | 1901 | [D 637](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L637) S13 | 字 edinburgh | GY | 档 1900 · 400,000 |
| 泰恩河畔纽卡斯尔 · Newcastle upon Tyne | 英国 | -1.618, 54.978 | 215,328 | 1901 | [D 883](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L883) S13 | 字 newcastle | GY | 档 1900 · 615,000 |

名录外底图点共 2 个，含多佛、约克。

### 17　法国本土　现有 60 点，名录缺 5/15

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 圣艾蒂安 · Saint-Étienne | 法兰西第三共和国 | 4.388, 45.435 | 146,559 | 1901 | [D 231](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L231) S11 | **缺** | — | 无点 |
| 鲁贝 · Roubaix | 法兰西第三共和国 | 3.178, 50.693 | 124,365 | 1901 | [D 340](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L340) S11 | **缺** | G | 无点 |
| 尼斯 · Nice | 法兰西第三共和国 | 7.266, 43.703 | 105,109 | 1901 | [D 254](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L254) S11 | **缺** | G | 无点 |
| 南锡 · Nancy | 法兰西第三共和国 | 6.183, 48.693 | 102,559 | 1901 | [D 217](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L217) S11 | **缺** | G | 无点 |
| 土伦 · Toulon | 法兰西第三共和国 | 5.930, 43.122 | 101,602 | 1901 | [D 238](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L238) S11 | **缺** | G | 无点 |
| 巴黎 · Paris | 法兰西第三共和国 | 2.352, 48.857 | 2,714,068 | 1901 | [D 287](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L287) S11 | 图 paris | GAY | 同界 2,695,184 |
| 马赛 · Marseille | 法兰西第三共和国 | 5.381, 43.297 | 491,161 | 1901 | [D 823](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L823) S11 | 图 marseille | GAY | 档 1900 · 410,000 |
| 里昂 · Lyon | 法兰西第三共和国 | 4.847, 45.748 | 459,099 | 1901 | [D 807](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L807) S11 | 图 lyon | GAY | 档 1900 · 508,000 |
| 波尔多 · Bordeaux | 法兰西第三共和国 | -0.581, 44.840 | 256,638 | 1901 | [D 532](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L532) S11 | 图 bordeaux | GAY | 档 1900 · 304,000 |
| 里尔 · Lille | 法兰西第三共和国 | 3.055, 50.628 | 210,696 | 1901 | [D 789](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L789) S11 | 图 lille | GAY | 档 1900 · 289,000 |
| 图卢兹 · Toulouse | 法兰西第三共和国 | 1.444, 43.604 | 149,841 | 1901 | [D 435](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L435) S11 | 图 toulouse | GAY | 档 1900 · 127,000 |
| 南特 · Nantes | 法兰西第三共和国 | -1.553, 47.217 | 132,990 | 1901 | [D 875](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L875) S11 | 图 nantes | GAY | 档 1900 · 151,000 |
| 勒阿弗尔 · Le Havre | 法兰西第三共和国 | 0.108, 49.494 | 130,196 | 1901 | [D 777](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L777) S11 | 字 le_havre | GAY | 档 1900 · 150,000 |
| 鲁昂 · Rouen | 法兰西第三共和国 | 1.099, 49.443 | 116,316 | 1901 | [D 341](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L341) S11 | 图 rouen | GAY | 档 1900 · 185,000 |
| 兰斯 · Reims | 法兰西第三共和国 | 4.033, 49.250 | 108,385 | 1901 | [D 324](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L324) S11 | 字 reims | GY | 档 1900 · 108,000 |

名录外底图点共 50 个，含加来、布雷斯特、Amiens、Orleans、图尔、Caen、Le Mans、圣但尼、凡尔赛、尚蒂伊、克雷伊、贡比涅、Beauvais、蓬图瓦兹、芒特、朗布依埃、枫丹白露、Melun、莫城、埃唐普、韦尔农、Evreux、Chartres、德勒、Arras、杜埃、隆戈、阿布维尔、滨海布洛涅、敦刻尔克、迪耶普、费康、圣康坦、Laon、苏瓦松、蒂耶里堡、埃佩尔奈、马恩河畔沙隆、特鲁瓦、桑斯、Auxerre、蒙塔日、Blois、Bourges、瓦朗谢讷、康布雷、利雪、贝尔奈、阿尔让唐、Barbizon（参考村）。

### 18　德意志帝国　现有 6 点，名录缺 27/33

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 布雷斯劳 · Breslau | 德意志帝国 | 17.033, 51.117 | 422,738 | 1900 | [D 481](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L481) S07 | **缺** | G | 无点 |
| 德累斯顿 · Dresden | 德意志帝国 | 13.738, 51.051 | 395,350 | 1900 | [D 626](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L626) S07 | **缺** | G | 无点 |
| 纽伦堡 · Nürnberg | 德意志帝国 | 11.077, 49.452 | 261,022 | 1900 | [D 264](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L264) S07 | **缺** | G | 无点 |
| 汉诺威 · Hannover | 德意志帝国 | 9.733, 52.371 | 235,666 | 1900 | [D 692](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L692) S07 | **缺** | G | 无点 |
| 马格德堡 · Magdeburg | 德意志帝国 | 11.629, 52.131 | 229,663 | 1900 | [D 809](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L809) S07 | **缺** | G | 无点 |
| 杜塞尔多夫 · Düsseldorf | 德意志帝国 | 6.776, 51.222 | 213,767 | 1900 | [D 635](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L635) S07 | **缺** | G | 无点 |
| 斯德丁 · Stettin | 德意志帝国 | 14.583, 53.417 | 210,680 | 1900 | [D 406](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L406) S07 | **缺** | G | 无点 |
| 开姆尼茨 · Chemnitz | 德意志帝国 | 12.917, 50.833 | 206,584 | 1900 | [D 576](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L576) S07 | **缺** | G | 无点 |
| 夏洛滕堡 · Charlottenburg | 德意志帝国 | 13.296, 52.519 | 189,290 | 1900 | [D 193](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L193) S07 | **缺** | — | 无点 |
| 柯尼斯堡 · Königsberg | 德意志帝国 | 20.517, 54.717 | 187,897 | 1900 | [D 761](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L761) S07 | **缺** | G | 无点 |
| 斯图加特 · Stuttgart | 德意志帝国 | 9.177, 48.782 | 176,318 | 1900 | [D 395](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L395) S07 | **缺** | G | 无点 |
| 不来梅 · Bremen | 德意志帝国 | 8.808, 53.075 | 163,418 | 1900 | [D 542](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L542) S07 | **缺** | G | 无点 |
| 阿尔托纳 · Altona | 德意志帝国 | 9.935, 53.545 | 161,507 | 1900 | [D 184](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L184) S07 | **缺** | — | 无点 |
| 埃尔伯费尔德 · Elberfeld | 德意志帝国 | 7.145, 51.257 | 156,937 | 1900 | [D 196](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L196) S07 | **缺** | — | 无点 |
| 哈雷 · Halle | 德意志帝国 | 11.967, 51.483 | 156,611 | 1900 | [D 689](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L689) S07 | **缺** | G | 无点 |
| 斯特拉斯堡 · Straßburg | 德意志帝国 | 7.743, 48.583 | 150,268 | 1900 | [D 394](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L394) S07 | **缺** | GA | 无点 |
| 多特蒙德 · Dortmund | 德意志帝国 | 7.466, 51.515 | 142,418 | 1900 | [D 625](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L625) S07 | **缺** | G | 无点 |
| 巴门 · Barmen | 德意志帝国 | 7.201, 51.272 | 141,947 | 1900 | [D 186](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L186) S07 | **缺** | — | 无点 |
| 但泽 · Danzig | 德意志帝国 | 18.647, 54.352 | 140,540 | 1900 | [D 657](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L657) S07 | **缺** | G | 无点 |
| 曼海姆 · Mannheim | 德意志帝国 | 8.480, 49.497 | 140,384 | 1900 | [D 819](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L819) S07 | **缺** | G | 无点 |
| 亚琛 · Aachen | 德意志帝国 | 6.083, 50.777 | 135,235 | 1900 | [D 533](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L533) S07 | **缺** | G | 无点 |
| 不伦瑞克 · Braunschweig | 德意志帝国 | 10.527, 52.269 | 128,177 | 1900 | [D 541](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L541) S07 | **缺** | G | 无点 |
| 埃森 · Essen | 德意志帝国 | 7.011, 51.456 | 118,863 | 1900 | [D 197](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L197) S07 | **缺** | — | 无点 |
| 波森 · Posen | 德意志帝国 | 16.930, 52.407 | 117,014 | 1900 | [D 308](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L308) S07 | **缺** | G | 无点 |
| 基尔 · Kiel | 德意志帝国 | 10.135, 54.321 | 107,938 | 1900 | [D 754](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L754) S07 | **缺** | G | 无点 |
| 克雷费尔德 · Krefeld | 德意志帝国 | 6.586, 51.339 | 106,928 | 1900 | [D 764](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L764) S07 | **缺** | G | 无点 |
| 卡塞尔 · Cassel | 德意志帝国 | 9.493, 51.312 | 106,001 | 1900 | [D 572](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L572) S07 | **缺** | G | 无点 |
| 柏林 · Berlin | 德意志帝国 | 13.411, 52.524 | 1,888,326 | 1900 | [D 512](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L512) S07 | 图 berlin | GAY | 档 1900 · 2,707,000 |
| 汉堡 · Hamburg | 德意志帝国 | 10.015, 53.575 | 705,738 | 1900 | [D 690](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L690) S07 | 字 hamburg | GY | 档 1900 · 895,000 |
| 慕尼黑 · München | 德意志帝国 | 11.577, 48.137 | 499,959 | 1900 | [D 861](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L861) S07 | 字 munich | GY | 档 1900 · 499,000 |
| 莱比锡 · Leipzig | 德意志帝国 | 12.371, 51.340 | 455,089 | 1900 | [D 784](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L784) S07 | 字 leipzig | GY | 档 1900 · 532,000 |
| 科隆 · Köln | 德意志帝国 | 6.960, 50.938 | 372,230 | 1900 | [D 591](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L591) S07 | 字 cologne | GAY | 档 1900 · 437,000 |
| 美因河畔法兰克福 · Frankfurt am Main | 德意志帝国 | 8.682, 50.111 | 288,289 | 1900 | [D 649](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L649) S07 | 字 frankfurt | GY | 档 1900 · 350,000 |

### 19　其余欧洲　现有 14 点，名录缺 30/42

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 马德里 · Madrid | 西班牙王国 | -3.704, 40.417 | 539,835 | 1900 | [D 811](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L811) S10 | **缺** | GY | 无点 |
| 巴塞罗那 · Barcelona | 西班牙王国 | 2.159, 41.389 | 533,000 | 1900 | [D 369](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L369) S10 | **缺** | GM | 无点 |
| 那不勒斯 · Napoli | 意大利王国 | 14.268, 40.852 | 492,693 | 1901 | [P 876](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L876) S21 | **缺** | G | 无点 |
| 里斯本 · Lisbon | 葡萄牙王国 | -9.133, 38.717 | 363,000 | 1900 | [P 793](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L793) S26 | **缺** | GY | 无点 |
| 鹿特丹 · Rotterdam | 尼德兰王国 | 4.479, 51.922 | 318,507 | 1899 | [D 339](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L339) S24 | **缺** | GM | 无点 |
| 列日 · Liege | 比利时王国 | 5.567, 50.634 | 295,000 | 1900 | [P 787](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L787) S26 | **缺** | G | 无点 |
| 布加勒斯特 · Bucharest | 罗马尼亚王国 | 26.106, 44.432 | 282,000 | 1900 | [P 552](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L552) S26 | **缺** | GY | 无点 |
| 巴勒莫 · Palermo | 意大利王国 | 13.361, 38.116 | 269,537 | 1901 | [D 285](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L285) S21 | **缺** | G | 无点 |
| 瓦伦西亚 · Valencia | 西班牙王国 | -0.376, 39.470 | 213,550 | 1900 | [D 454](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L454) S10 | **缺** | G | 无点 |
| 海牙 · The Hague | 尼德兰王国 | 4.301, 52.070 | 206,022 | 1899 | [D 421](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L421) S24 | **缺** | G | 无点 |
| 的里雅斯特 · Trieste | 奥匈帝国 | 13.800, 45.633 | 179,000 | 1900 | [P 439](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L439) S08 | **缺** | G | 无点 |
| 波尔图 · Oporto | 葡萄牙王国 | -8.627, 41.168 | 175,000 | 1900 | [P 271](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L271) S26 | **缺** | G | 无点 |
| 热那亚 · Genova | 意大利王国 | 8.946, 44.406 | 159,236 | 1901 | [P 659](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L659) S21 | **缺** | GM | 无点 |
| 伦贝格 · Lvov | 奥匈帝国 | 24.030, 49.840 | 159,000 | 1900 | [P 805](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L805) S26 | **缺** | G | 无点 |
| 佛罗伦萨 · Firenze | 意大利王国 | 11.248, 43.771 | 158,517 | 1901 | [P 648](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L648) S21 | **缺** | G | 无点 |
| 塞维利亚 · Sevilla | 西班牙王国 | -5.993, 37.386 | 148,315 | 1900 | [D 234](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L234) S10 | **缺** | — | 无点 |
| 卡塔尼亚 · Catania | 意大利王国 | 15.087, 37.502 | 143,184 | 1901 | [D 573](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L573) S21 | **缺** | G | 无点 |
| 格拉茨 · Graz | 奥匈帝国 | 15.450, 47.067 | 138,000 | 1900 | [P 671](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L671) S08 | **缺** | G | 无点 |
| 马拉加 · Málaga | 西班牙王国 | -4.421, 36.721 | 130,109 | 1900 | [D 813](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L813) S10 | **缺** | G | 无点 |
| 博洛尼亚 · Bologna | 意大利王国 | 11.339, 44.494 | 124,424 | 1901 | [D 529](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L529) S21 | **缺** | G | 无点 |
| 雅典 · Athens | 希腊王国 | 23.716, 37.979 | 123,000 | 1900 | [P 834](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L834) S08 | **缺** | GK | 无点 |
| 加的斯 · Cadiz | 西班牙王国 | -6.295, 36.530 | 113,000 | 1900 | [P 562](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L562) S26 | **缺** | G | 无点 |
| 穆尔西亚 · Murcia | 西班牙王国 | -1.130, 37.987 | 111,539 | 1900 | [P 863](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L863) S10 | **缺** | G | 无点 |
| 巴塞尔 · Basel | 瑞士联邦 | 7.573, 47.558 | 109,161 | 1900 | [D 409](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L409) S28 | **缺** | GY | 无点 |
| 布尔诺 · Brünn | 奥匈帝国 | 16.617, 49.200 | 109,000 | 1900 | [P 550](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L550) S08 | **缺** | G | 无点 |
| 克拉科夫 · Krakow | 奥匈帝国 | 19.937, 50.061 | 108,000 | 1900 | [P 762](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L762) S26 | **缺** | G | 无点 |
| 日内瓦 · Genève | 瑞士联邦 | 6.142, 46.198 | 105,000 | 1900 | [P 658](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L658) S08 | **缺** | G | 无点 |
| 乌得勒支 · Utrecht | 尼德兰王国 | 5.122, 52.091 | 102,086 | 1899 | [D 452](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L452) S24 | **缺** | G | 无点 |
| 塞格德 · Szeged | 奥匈帝国 | 20.145, 46.255 | 100,000 | 1900 | [P 407](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L407) S26 | **缺** | G | 无点 |
| 墨西拿 · Messina | 意大利王国 | 15.550, 38.193 | 92,410 | 1901 | [P 837](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L837) S21 | **缺** | G | 无点 |
| 维也纳 · Wien | 奥匈帝国 | 16.372, 48.208 | 1,675,000 | 1900 | [P 463](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L463) S08 | 图 vienna | GAY | 档 1900 · 1,698,000 |
| 布达佩斯 · Budapest | 奥匈帝国 | 19.040, 47.498 | 785,000 | 1900 | [P 553](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L553) S26 | 字 budapest | GY | 档 1900 · 785,000 |
| 布鲁塞尔 · Brussel | 比利时王国 | 4.349, 50.850 | 561,000 | 1900 | [P 551](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L551) S26 | 图 brussels | GAY | 档 1900 · 561,000 |
| 阿姆斯特丹 · Amsterdam | 尼德兰王国 | 4.890, 52.374 | 510,853 | 1899 | [D 702](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L702) S24 | 图 amsterdam | GY | 档 1900 · 510,000 |
| 米兰 · Milano | 意大利王国 | 9.199, 45.465 | 463,971 | 1901 | [D 842](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L842) S21 | 字 milan | GY | 档 1900 · 491,000 |
| 罗马 · Roma | 意大利王国 | 12.484, 41.895 | 424,860 | 1901 | [D 334](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L334) S21 | 图 rome | GY | 档 1900 · 438,000 |
| 安特卫普 · Antwerp | 比利时王国 | 4.403, 51.219 | 361,000 | 1900 | [P 757](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L757) S26 | 字 antwerp | GAY | 档 1900 · 361,000 |
| 都灵 · Torino | 意大利王国 | 7.687, 45.070 | 282,753 | 1901 | [D 446](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L446) S21 | 字 turin | GY | 档 1900 · 330,000 |
| 布拉格 · Praha | 奥匈帝国 | 14.421, 50.088 | 202,000 | 1900 | [P 309](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L309) S08 | 字 prague | GY | 档 1900 · 474,000 |
| 根特 · Gent | 比利时王国 | 3.730, 51.053 | 198,000 | 1900 | [P 660](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L660) S26 | 字 ghent | GAY | 档 1900 · 198,000 |
| 苏黎世 · Zürich | 瑞士联邦 | 8.550, 47.367 | 150,703 | 1900 | [D 508](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L508) S28 | 字 zurich | GY | 档 1900 · 150,703 |
| 威尼斯 · Venezia | 意大利王国 | 12.316, 45.441 | 145,471 | 1901 | [D 461](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L461) S21 | 字 venice | GY | 档 1900 · 171,000 |

名录外底图点共 2 个，含科特赖克、图尔奈。

### 20　拉美、加勒比　现有 10 点，名录缺 6/14

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 墨西哥城 · Ciudad de México | 墨西哥合众国 | -99.128, 19.428 | 344,721 | 1900 | [D 840](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L840) S23 | **缺** | GY | 无点 |
| 哈瓦那 · La Habana | 美占古巴 | -82.383, 23.133 | 235,981 | 1899 | [D 700](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L700) S06 | **缺** | GM | 无点 |
| 萨尔瓦多 · Salvador | 巴西合众国 | -38.511, -12.971 | 205,000 | 1900 | [P 349](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L349) S26 | **缺** | G | 无点 |
| 累西腓 · Recife | 巴西合众国 | -34.881, -8.054 | 155,000 | 1900 | [P 323](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L323) S26 | **缺** | G | 无点 |
| 波哥大 · Bogota | 哥伦比亚共和国 | -74.076, 4.598 | 110,000 | 1900 | [P 528](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L528) S26 | **缺** | GY | 无点 |
| 瓜达拉哈拉 · Guadalajara | 墨西哥合众国 | -103.343, 20.674 | 101,208 | 1900 | [D 677](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L677) S23 | **缺** | G | 无点 |
| 布宜诺斯艾利斯 · Capital Federal | 阿根廷共和国 | -58.377, -34.613 | 846,701 | 1901 | [P 554](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L554) S01 | 字 buenos_aires | GAY | 同界 772,173 |
| 里约热内卢 · Rio de Janeiro | 巴西合众国 | -43.208, -22.903 | 744,000 | 1900 | [P 330](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L330) S26 | 图 rio_de_janeiro | GY | 档 1900 · 744,000 |
| 蒙得维的亚 · Montevideo | 乌拉圭东岸共和国 | -56.159, -34.817 | 268,000 | 1900 | [P 850](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L850) S26 | 图 montevideo | GY | 档 1900 · 268,000 |
| 圣地亚哥 · Santiago | 智利共和国 | -70.667, -33.450 | 256,403 | 1895 | [D 358](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L358) S05 | 图 santiago | GY | 档 1900 · 290,000 |
| 圣保罗 · São Paulo | 巴西合众国 | -46.636, -23.547 | 239,820 | 1900 | [D 359](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L359) S02 | 字 sao_paulo | GM | 档 1900 · 239,000 |
| 瓦尔帕莱索 · Valparaíso | 智利共和国 | -71.617, -33.050 | 122,447 | 1895 | [D 457](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L457) S05 | 字 valparaiso | GY | 档 1900 · 145,000 |
| 利马 · Lima | 秘鲁共和国 | -77.028, -12.043 | 122,000 | 1900 | [P 790](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L790) S26 | 图 lima | GY | 档 1900 · 122,000 |
| 罗萨里奥 · Rosario | 阿根廷共和国 | -60.639, -32.947 | 112,000 | 1900 | [P 335](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L335) S26 | 字 rosario | GY | 档 1900 · 112,000 |

名录外底图点共 2 个，含科尔多瓦、桑托斯。

### 21　非洲　现有 12 点，名录缺 3/9

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 伊巴丹 · Ibadan | 伊巴丹（英势力下约鲁巴） | 3.896, 7.388 | 204,000 | 1900 | [P 713](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L713) S26 | **缺** | G | 无点 |
| 阿贝奥库塔 · Abeokuta | 埃格巴（阿贝奥库塔） | 3.350, 7.150 | 150,000 | 1909 | [P 668](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L668) S15 | **缺** | G | 无点 |
| 马拉喀什 · Marrakech | 摩洛哥苏丹国 | -8.000, 31.634 | 120,000 | 1900 | [P 822](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L822) S26 | **缺** | G | 无点 |
| 开罗 · Cairo | 埃及赫迪夫国 | 31.250, 30.063 | 570,062 | 1897 | [D 564](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L564) S09 | 图 cairo | GY | 同界 598,608 |
| 亚历山大港 · Alexandria | 埃及赫迪夫国 | 29.919, 31.200 | 319,766 | 1897 | [D 597](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L597) S09 | 字 alexandria | GAY | 同界 311,939 |
| 开普敦 · Cape Town | 英属开普殖民地 | 18.423, -33.926 | 169,641 | 1904 | [P 568](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L568) S13 | 图 cape_town | GY | 档 1904 · 77,668 |
| 突尼斯市 · Tunis | 突尼斯贝伊国 | 10.166, 36.819 | 156,000 | 1900 | [P 445](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L445) S26 | 图 tunis | GY | 档 1900 · 156,000 |
| 阿尔及尔 · Algiers | 法属阿尔及利亚 | 3.042, 36.752 | 140,000 | 1900 | [P 601](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L601) S26 | 图 algiers | GY | 档 1900 · 140,000 |
| 约翰内斯堡 · Johannesburg | 南非共和国（德兰士瓦） | 28.044, -26.202 | 102,078 | 1896 | [P 734](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L734) S30 | 字 johannesburg | GY | 档 1900 · 173,000 |

名录外底图点共 6 个，含塞得港、奥兰、金伯利、比勒陀利亚、布隆方丹、德班。

### 22　大洋洲　现有 3 点，名录缺 1/4

| 城市 | 当时政体 | 经度, 纬度 | 人口（人） | 年 | 证据行及源 | 底图 | 其他表 | 点上人口（人） |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 布里斯班 · Brisbane | 昆士兰殖民地 | 153.028, -27.468 | 119,428 | 1901 | [D 547](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L547) S13 | **缺** | G | 无点 |
| 墨尔本 · Melbourne | 维多利亚殖民地 | 144.963, -37.814 | 494,129 | 1901 | [D 835](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L835) S13 | 图 melbourne | GY | 档 1900 · 485,000 |
| 悉尼 · Sydney | 新南威尔士殖民地 | 151.207, -33.868 | 487,932 | 1901 | [D 404](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L404) S13 | 图 sydney | GY | 档 1900 · 478,000 |
| 阿德莱德 · Adelaide | 南澳大利亚殖民地 | 138.599, -34.929 | 162,261 | 1901 | [D 459](../data/world_map/historical/city_landscape_1900/candidates.jsonl#L459) S13 | 图 adelaide | GY | 档 1900 · 159,000 |

## 附表二　人口文献索引

来源标识沿用[人口资料目录](../data/historical_population_1900/sources.json)与[景观补充来源](../data/world_map/historical/city_landscape_1900/supplement-sources.csv)。外链为目录登记地址。原表的具体页、行或地区参数见附表一链接内 locator。所列为索引，未逐一重录所有原书。

| 号 | 登记来源 | 名录行数 | 其中缺点 |
| --- | --- | --- | --- |
| S01 | [ar_alsina_pop_1901_estimate](https://books.google.com/books?id=X1ACAAAAYAAJ&pg=PA20) | 1 | 0 |
| S02 | [br_ibge_1900](https://geoftp.ibge.gov.br/organizacao_do_territorio/estrutura_territorial/evolucao_da_divisao_territorial_do_brasil/evolucao_da_divisao_territorial_do_brasil_1872_2010/evolucao_da_populacao_segundo_os_municipios.pdf) | 1 | 0 |
| S03 | [british_empire_census_1901](https://wellcomecollection.org/works/mbq6vgjb) | 1 | 1 |
| S04 | [ca_census_1901](https://publications.gc.ca/collections/collection_2016/statcan/CS98-1901-1.pdf) | 2 | 0 |
| S05 | [cl_census_1895](https://www.memoriachilena.gob.cl/archivos2/pdfs/MC0014370.pdf) | 2 | 0 |
| S06 | [cu_census_1899](https://www2.census.gov/library/publications/decennial/island-areas/1899/1899-census-cuba.pdf) | 1 | 1 |
| S07 | [de_census_1900_table3](https://www.numdam.org/item/JSFS_1901__42__210_0.pdf) | 33 | 27 |
| S08 | [de_yearbook_municipal](https://digi.bib.uni-mannheim.de/fileadmin/statjahrb/514401303_1924/pdf/514401303_0465.pdf) | 8 | 6 |
| S09 | [egypt_historical_census_primary_tables](https://www.ier.hit-u.ac.jp/COE/Japanese/discussionpapers/DP97.22/97_22.html) | 2 | 0 |
| S10 | [es_census_1900](https://www.boe.es/gazeta/dias/1903/08/27/pdfs/GMD-1903-239.pdf) | 6 | 6 |
| S11 | [fr_census_1901](https://www.numdam.org/item/JSFS_1907__48__20_0.pdf) | 15 | 5 |
| S12 | [gb_census_1901](https://www.visionofbritain.org.uk/census/EW1901GEN/4) | 17 | 17 |
| S13 | [gb_empire_table3](https://www.tradeshouselibrary.org/uploads/4/7/7/2/47723681/census_of_the_british_empire._1901.pdf) | 25 | 13 |
| S14 | [hamilton_bukhara_1906](https://www.gutenberg.org/cache/epub/73258/pg73258.txt) | 1 | 1 |
| S15 | [hammond_1909_cities](https://www.columbia.edu/cu/lweb/digital/collections/cul/texts/ldpd_8527324_000/pages/ldpd_8527324_000_00000076.html) | 1 | 1 |
| S16 | [hanoi_hitotsubashi_table6](https://www.ier.hit-u.ac.jp/COE/Japanese/discussionpapers/DP98.7/6.htm) | 1 | 0 |
| S17 | [india_bengal_census_1901_districts](https://archive.org/details/in.ernet.dli.2015.55931) | 1 | 0 |
| S18 | [india_bombay_census_1901_districts](https://dspace.gipe.ac.in/xmlui/bitstream/handle/10973/18874/GIPE-027715.pdf?isAllowed=y&sequence=3) | 1 | 0 |
| S19 | [india_statistical_abstract_1905](https://dsal.uchicago.edu/statistics/1894_excel/index.html) | 27 | 18 |
| S20 | [ireland_general_census_1911](https://www.cso.ie/en/media/csoie/releasespublications/documents/ep/storiesfromcensus1911/census1911originalreports/459-General_report%2C_Ireland%2C_1911.pdf) | 2 | 2 |
| S21 | [it_census_1901_centers](https://ebiblio.istat.it/digibib/Censimenti%20popolazione/censpop1901/ist7957cp1901_v5_Relazione_sul_metodo_di_esecuzione_e_sui_risultati_del_censimento%2BOCR_ottimizzato.pdf) | 11 | 7 |
| S22 | [jp_registration_1898](https://www.stat.go.jp/museum/toukei150/shiryo/shiryo29.html) | 8 | 1 |
| S23 | [mx_census_1900](https://www.inegi.org.mx/contenidos/productos/prod_serv/contenidos/espanol/bvinegi/productos/historicos/1329/702825411411/702825411411_2.pdf) | 2 | 2 |
| S24 | [nl_cbs_census_1899](https://www.cbs.nl/nl-nl/cijfers/detail/7377vt?dl=AFBAF) | 4 | 3 |
| S25 | [ph_census_1903_vol2](https://www2.census.gov/library/publications/decennial/island-areas/1903/1903-census-phillipine-islands-vol2.pdf) | 1 | 1 |
| S26 | [reba_chandler_1900](https://doi.org/10.6084/m9.figshare.2059494.v3) | 64 | 43 |
| S27 | [russia_first_census](https://www.demoscope.ru/weekly/ssp/rus_gub_97.php) | 19 | 12 |
| S28 | [swiss_federal_census_comparison_1911](https://www.sses.swiss/journal/archive/pdf/1911/1911-I-8.pdf) | 2 | 1 |
| S29 | [us_census_gibson_urban](https://www.census.gov/library/working-papers/1998/demo/POP-twps0027.html) | 38 | 28 |
| S30 | [za_johannesburg_sanitary_board](https://cdn.gcro.ac.za/media/documents/GCRO_Occasional_Paper-Epidemics.pdf) | 1 | 0 |
| S31 | [zh_statesman_1899](https://en.wikisource.org/wiki/Page:Statesman%27s_Year-Book_1899_American_Edition.djvu/821) | 1 | 0 |
| S32 | [zh_wuchang_1903](https://www.academia.edu/37478543/Remapping_Chinese_Cities_From_Empire_s_Political_Centers_to_Battlefields_of_Commercial_Warfare_) | 1 | 1 |

## 附表三　151 个政治单元的首府和人口底数

按项目政治目录核对首府名和坐标。首府列沿用原字段，保留可能错代的名称。未找到同城点记为缺。此列不代表已独立确认的历史首府。资源区是资源行数。分区是开局统计叶数。余量指未分到这些叶的人数，整单元无叶时标总量。政体范围与附表一地理区可以跨界，例如英印含缅甸，俄国含芬兰。

| 政体 | 目录首府 | 经度, 纬度 | 底图点号 | 开局人口 | 资源区 | 分区 | 余量 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 大清帝国 | 北京 | 116.388, 39.929 | beijing | 400,629,137 | 150 | 89 | 11,264,907 |
| 大日本帝国 | 东京 | 139.751, 35.685 | tokyo | 44,012,686 | 133 | 47 | 0 |
| 日治台湾 | 台北 | 121.525, 25.039 | 缺 | 2,796,343 | 36 | 6 | 38,182 |
| 大韩帝国 | 汉城 | 127.000, 37.566 | 缺 | 17,078,033 | 52 | 0 | 仅总量 |
| 特鲁西尔诸酋长国 | 阿布扎比 | 54.367, 24.467 | 缺 | 40,084 | 16 | 0 | 仅总量 |
| 马斯喀特和阿曼苏丹国 | 马斯喀特 | 58.593, 23.613 | 缺 | 262,880 | 27 | 0 | 仅总量 |
| 卡扎尔波斯 | 德黑兰 | 51.424, 35.672 | 缺 | 9,594,439 | 68 | 0 | 仅总量 |
| 阿富汗酋长国 | 喀布尔 | 69.183, 34.517 | 缺 | 4,455,815 | 52 | 0 | 仅总量 |
| 布哈拉酋长国 | 布哈拉 | 64.430, 39.780 | 缺 | 1,167,310 | 28 | 0 | 仅总量 |
| 希瓦汗国 | 希瓦 | 60.356, 41.391 | 缺 | 610,972 | 8 | 0 | 仅总量 |
| 奥斯曼帝国 | 君士坦丁堡 | 28.980, 41.015 | istanbul | 31,224,546 | 516 | 30 | 7,045,471 |
| 英属印度 | 加尔各答 | 88.325, 22.495 | kolkata | 295,470,713 | 185 | 156 | 13,840,994 |
| 不丹王国 | 廷布 | 89.600, 27.483 | 缺 | 98,729 | 27 | 0 | 仅总量 |
| 英属锡兰 | 科伦坡 | 79.848, 6.932 | 缺 | 4,078,392 | 37 | 0 | 仅总量 |
| 马尔代夫苏丹国 | 马累 | 73.500, 4.167 | 缺 | 68,446 | 40 | 0 | 仅总量 |
| 尼泊尔王国 | 加德满都 | 85.317, 27.717 | 缺 | 5,218,337 | 24 | 0 | 仅总量 |
| 暹罗王国 | 曼谷 | 100.517, 13.750 | 缺 | 7,285,011 | 148 | 0 | 仅总量 |
| 柬埔寨保护国 | 金边 | 104.917, 11.550 | 缺 | 3,797,150 | 40 | 0 | 仅总量 |
| 老挝保护国 | 万象 | 102.600, 17.967 | 缺 | 6,701,959 | 47 | 0 | 仅总量 |
| 法属印度支那越南诸保护地 | 顺化 | 107.580, 16.470 | 缺 | 9,451,248 | 119 | 0 | 仅总量 |
| 马来联邦 | 吉隆坡 | 101.700, 3.167 | 缺 | 1,407,562 | 15 | 0 | 仅总量 |
| 马来属邦 | 新山 | 103.741, 1.493 | 缺 | 391,460 | 6 | 0 | 仅总量 |
| 北婆罗洲 | 山打根 | 118.108, 5.843 | 缺 | 196,783 | 5 | 0 | 仅总量 |
| 砂拉越王国 | 古晋 | 110.330, 1.530 | 缺 | 328,534 | 8 | 0 | 仅总量 |
| 海峡殖民地 | 新加坡 | 103.852, 1.290 | 缺 | 73,764 | 20 | 0 | 仅总量 |
| 文莱苏丹国 | 斯里巴加湾市 | 114.933, 4.883 | 缺 | 17,873 | 9 | 0 | 仅总量 |
| 菲律宾群岛 | 马尼拉 | 120.982, 14.604 | 缺 | 7,486,031 | 195 | 7 | 5,511,725 |
| 荷属东印度 | 巴达维亚 | 106.829, -6.174 | 缺 | 44,363,679 | 72 | 17 | 16,271,347 |
| 葡属帝汶 | 帝力 | 125.574, -8.559 | 缺 | 346,512 | 25 | 0 | 仅总量 |
| 俄罗斯帝国 | 圣彼得堡 | 30.316, 59.939 | st_petersburg | 135,382,043 | 893 | 132 | 0 |
| 美利坚合众国 | 华盛顿 | -77.037, 38.895 | washington | 75,434,505 | 127 | 156 | 0 |
| 阿拉斯加领地 | 朱诺 | -134.412, 58.304 | 缺 | 62,271 | 5 | 0 | 仅总量 |
| 夏威夷领地 | 檀香山 | -157.856, 21.308 | 缺 | 145,819 | 18 | 0 | 仅总量 |
| 加拿大自治领 | 渥太华 | -75.690, 45.421 | 缺 | 5,268,271 | 47 | 8 | 0 |
| 纽芬兰殖民地 | 圣约翰斯 | -52.681, 47.585 | 缺 | 217,969 | 5 | 0 | 仅总量 |
| 瑞典—挪威联合王国 | 斯德哥尔摩 | 18.075, 59.340 | stockholm | 7,315,799 | 76 | 2 | 0 |
| 丹麦王国 | 哥本哈根 | 12.567, 55.677 | 缺 | 2,475,248 | 20 | 7 | 0 |
| 冰岛 | 雷克雅未克 | -21.950, 64.150 | 缺 | 78,086 | 18 | 0 | 仅总量 |
| 大不列颠及爱尔兰联合王国 | 伦敦 | -0.117, 51.500 | london | 41,591,826 | 400 | 121 | 0 |
| 法兰西第三共和国 | 巴黎 | 2.333, 48.867 | paris | 39,211,309 | 504 | 341 | 0 |
| 德意志帝国 | 柏林 | 13.400, 52.517 | berlin | 55,650,279 | 117 | 26 | 0 |
| 尼德兰王国 | 阿姆斯特丹 | 4.917, 52.350 | amsterdam | 5,188,583 | 34 | 11 | 161 |
| 比利时王国 | 布鲁塞尔 | 4.333, 50.833 | brussels | 6,713,135 | 28 | 9 | 0 |
| 卢森堡大公国 | 卢森堡 | 6.130, 49.612 | 缺 | 231,321 | 12 | 0 | 仅总量 |
| 瑞士联邦 | 伯尔尼 | 7.467, 46.917 | 缺 | 3,300,846 | 63 | 25 | 0 |
| 西班牙王国 | 马德里 | -3.683, 40.400 | 缺 | 18,539,927 | 98 | 49 | 0 |
| 葡萄牙王国 | 里斯本 | -9.133, 38.717 | 缺 | 6,030,047 | 41 | 21 | 0 |
| 奥匈帝国 | 维也纳 | 16.367, 48.200 | vienna | 45,090,444 | 403 | 42 | 0 |
| 意大利王国 | 罗马 | 12.483, 41.900 | rome | 32,296,914 | 200 | 17 | 0 |
| 马耳他殖民地 | 瓦莱塔 | 14.515, 35.900 | 缺 | 182,672 | 85 | 0 | 仅总量 |
| 塞尔维亚王国 | 贝尔格莱德 | 20.468, 44.819 | 缺 | 2,471,816 | 42 | 0 | 仅总量 |
| 黑山公国 | 采蒂涅 | 18.912, 42.393 | 缺 | 184,964 | 27 | 0 | 仅总量 |
| 希腊王国 | 雅典 | 23.733, 37.983 | 缺 | 2,495,266 | 17 | 0 | 仅总量 |
| 保加利亚公国 | 索非亚 | 23.317, 42.683 | 缺 | 3,715,205 | 43 | 0 | 仅总量 |
| 罗马尼亚王国 | 布加勒斯特 | 26.100, 44.433 | 缺 | 6,001,362 | 62 | 32 | 0 |
| 波斯尼亚占领区 | 萨拉热窝 | 18.383, 43.850 | 缺 | 1,344,338 | 38 | 0 | 仅总量 |
| 黑塞哥维那占领区 | 莫斯塔尔 | 17.800, 43.333 | 缺 | 327,245 | 15 | 0 | 仅总量 |
| 波多黎各 | 圣胡安 | -66.106, 18.465 | 缺 | 960,208 | 2 | 0 | 仅总量 |
| 巴哈马 | 拿骚 | -77.343, 25.077 | 缺 | 54,404 | 51 | 0 | 仅总量 |
| 古巴军事占领区 | 哈瓦那 | -82.364, 23.132 | 缺 | 1,604,255 | 33 | 0 | 仅总量 |
| 海地共和国 | 太子港 | -72.335, 18.539 | 缺 | 1,420,323 | 23 | 0 | 仅总量 |
| 多米尼加共和国 | 圣多明各 | -69.900, 18.467 | 缺 | 449,537 | 51 | 0 | 仅总量 |
| 牙买加 | 金斯敦 | -76.800, 18.000 | 缺 | 751,583 | 33 | 0 | 仅总量 |
| 特立尼达和多巴哥 | 西班牙港 | -61.517, 10.650 | 缺 | 266,739 | 29 | 0 | 仅总量 |
| 巴巴多斯 | 布里奇敦 | -59.617, 13.100 | 缺 | 478,481 | 92 | 0 | 仅总量 |
| 瓜德罗普 | 巴斯特尔 | -61.720, 15.997 | 缺 | 180,274 | 4 | 0 | 仅总量 |
| 马提尼克 | 法兰西堡 | -61.059, 14.616 | 缺 | 212,734 | 2 | 0 | 仅总量 |
| 墨西哥合众国 | 墨西哥城 | -99.139, 19.434 | 缺 | 14,636,116 | 90 | 30 | 0 |
| 英属洪都拉斯 | 伯利兹城 | -88.188, 17.499 | 缺 | 36,671 | 14 | 0 | 仅总量 |
| 危地马拉共和国 | 危地马拉城 | -90.527, 14.621 | 缺 | 1,794,023 | 39 | 0 | 仅总量 |
| 洪都拉斯共和国 | 特古西加尔巴 | -87.217, 14.100 | 缺 | 498,932 | 42 | 0 | 仅总量 |
| 萨尔瓦多共和国 | 圣萨尔瓦多 | -89.203, 13.709 | 缺 | 799,415 | 30 | 0 | 仅总量 |
| 尼加拉瓜共和国 | 马那瓜 | -86.268, 12.151 | 缺 | 557,666 | 32 | 0 | 仅总量 |
| 哥斯达黎加共和国 | 圣何塞 | -84.083, 9.933 | 缺 | 288,686 | 16 | 0 | 仅总量 |
| 哥伦比亚共和国 | 波哥大 | -74.083, 4.600 | 缺 | 4,124,729 | 81 | 2 | 0 |
| 委内瑞拉合众国 | 加拉加斯 | -66.917, 10.500 | 缺 | 1,950,611 | 49 | 0 | 仅总量 |
| 英属圭亚那 | 乔治敦 | -58.167, 6.800 | 缺 | 294,027 | 24 | 0 | 仅总量 |
| 荷属圭亚那 | 帕拉马里博 | -55.167, 5.833 | 缺 | 92,224 | 22 | 0 | 仅总量 |
| 法属圭亚那 | 卡宴 | -52.330, 4.933 | 缺 | 32,254 | 5 | 0 | 仅总量 |
| 厄瓜多尔共和国 | 基多 | -78.500, -0.217 | 缺 | 1,100,787 | 40 | 0 | 仅总量 |
| 秘鲁共和国 | 利马 | -77.050, -12.050 | lima | 3,596,660 | 51 | 0 | 仅总量 |
| 巴西合众国 | 里约热内卢 | -43.196, -22.908 | rio_de_janeiro | 17,157,332 | 94 | 21 | 0 |
| 玻利维亚共和国 | 拉巴斯 | -68.150, -16.500 | 缺 | 1,692,478 | 27 | 0 | 仅总量 |
| 巴拉圭共和国 | 亚松森 | -57.667, -25.267 | 缺 | 495,903 | 26 | 0 | 仅总量 |
| 智利共和国 | 圣地亚哥 | -70.667, -33.450 | santiago | 2,890,099 | 47 | 0 | 仅总量 |
| 阿根廷共和国 | 布宜诺斯艾利斯 | -58.672, -34.587 | buenos_aires | 4,624,686 | 61 | 23 | 0 |
| 乌拉圭东岸共和国 | 蒙得维的亚 | -56.171, -34.858 | montevideo | 908,090 | 32 | 0 | 仅总量 |
| 佛得角 | 普拉亚 | -23.517, 14.917 | 缺 | 146,008 | 40 | 0 | 仅总量 |
| 葡属几内亚 | 博拉马 | -15.483, 11.583 | 缺 | 298,545 | 25 | 0 | 仅总量 |
| 西属几内亚 | 马拉博 | 8.737, 3.750 | 缺 | 176,698 | 14 | 0 | 仅总量 |
| 冈比亚殖民地 | 班珠尔 | -16.592, 13.454 | 缺 | 168,451 | 18 | 0 | 仅总量 |
| 法属西非内陆领地 | 圣路易 | -16.510, 16.020 | 缺 | 10,639,834 | 131 | 0 | 仅总量 |
| 塞内加尔 | 达喀尔 | -17.455, 14.709 | 缺 | 373,327 | 36 | 0 | 仅总量 |
| 达荷美 | 波多诺伏 | 2.617, 6.483 | 缺 | 221,312 | 31 | 0 | 仅总量 |
| 象牙海岸 | 大巴萨姆 | -3.750, 5.200 | 缺 | 612,014 | 41 | 0 | 仅总量 |
| 法属几内亚 | 科纳克里 | -13.662, 9.551 | 缺 | 466,796 | 61 | 0 | 仅总量 |
| 利比里亚共和国 | 蒙罗维亚 | -10.805, 6.311 | 缺 | 504,635 | 38 | 0 | 仅总量 |
| 塞拉利昂殖民地 | 弗里敦 | -13.234, 8.490 | 缺 | 1,098,136 | 16 | 0 | 仅总量 |
| 黄金海岸殖民地 | 阿克拉 | -0.217, 5.550 | 缺 | 2,701,470 | 28 | 0 | 仅总量 |
| 德属多哥兰 | 洛美 | 1.231, 6.173 | 缺 | 746,934 | 23 | 0 | 仅总量 |
| 德属喀麦隆 | 杜阿拉 | 9.710, 4.060 | 缺 | 3,218,312 | 30 | 0 | 仅总量 |
| 加蓬 | 利伯维尔 | 9.450, 0.383 | 缺 | 405,473 | 23 | 0 | 仅总量 |
| 法属刚果 | 布拉柴维尔 | 15.285, -4.259 | 缺 | 3,475,715 | 92 | 0 | 仅总量 |
| 刚果自由邦 | 博马 | 13.050, -5.830 | 缺 | 9,473,612 | 80 | 0 | 仅总量 |
| 乌干达保护国 | 坎帕拉 | 32.566, 0.316 | 缺 | 2,872,764 | 122 | 0 | 仅总量 |
| 东非保护国 | 蒙巴萨 | 39.700, -4.037 | 缺 | 4,972,658 | 20 | 0 | 仅总量 |
| 德属东非 | 多多马 | 35.742, -6.173 | 缺 | 8,129,247 | 83 | 0 | 仅总量 |
| 桑给巴尔苏丹国 | 桑给巴尔城 | 39.196, -6.167 | 缺 | 198,804 | 10 | 2 | 0 |
| 英属索马里兰 | 柏培拉 | 45.016, 10.435 | 缺 | 264,126 | 8 | 0 | 仅总量 |
| 法属索马里海岸 | 吉布提市 | 43.151, 11.570 | 缺 | 42,647 | 16 | 0 | 仅总量 |
| 埃塞俄比亚帝国 | 亚的斯亚贝巴 | 38.775, 9.014 | 缺 | 11,175,771 | 35 | 0 | 仅总量 |
| 厄立特里亚殖民地 | 阿斯马拉 | 38.933, 15.333 | 缺 | 534,731 | 15 | 0 | 仅总量 |
| 葡属安哥拉 | 罗安达 | 13.234, -8.838 | 缺 | 3,226,044 | 42 | 0 | 仅总量 |
| 葡属莫桑比克 | 马普托 | 32.589, -25.965 | 缺 | 4,190,253 | 53 | 0 | 仅总量 |
| 南罗得西亚 | 哈拉雷 | 31.045, -17.818 | 缺 | 1,058,790 | 21 | 0 | 仅总量 |
| 尼亚萨兰 | 利隆圭 | 33.783, -13.983 | 缺 | 2,091,714 | 42 | 0 | 仅总量 |
| 开普殖民地 | 开普敦 | 18.435, -33.920 | cape_town | 2,257,826 | 14 | 0 | 仅总量 |
| 纳塔尔殖民地 | 彼得马里茨堡 | 30.390, -29.610 | 缺 | 926,797 | 6 | 0 | 仅总量 |
| 南非共和国 | 比勒陀利亚 | 28.229, -25.707 | pretoria | 1,395,224 | 21 | 0 | 仅总量 |
| 奥兰治自由邦 | 布隆方丹 | 26.230, -29.120 | bloemfontein | 388,669 | 12 | 0 | 仅总量 |
| 德属西南非洲 | 温得和克 | 17.084, -22.570 | 缺 | 195,140 | 28 | 0 | 仅总量 |
| 巴苏陀兰 | 马塞卢 | 27.483, -29.317 | 缺 | 219,865 | 14 | 0 | 仅总量 |
| 贝专纳兰 | 哈博罗内 | 25.912, -24.646 | 缺 | 156,945 | 28 | 0 | 仅总量 |
| 斯威士兰 | 姆巴巴内 | 31.133, -26.317 | 缺 | 103,058 | 10 | 0 | 仅总量 |
| 法属马达加斯加 | 塔那那利佛 | 47.517, -18.917 | 缺 | 2,644,620 | 35 | 0 | 仅总量 |
| 留尼汪 | 圣但尼 | 55.455, -20.891 | 缺 | 269,843 | 6 | 0 | 仅总量 |
| 毛里求斯殖民地 | 路易港 | 57.499, -20.162 | 缺 | 387,887 | 53 | 10 | 0 |
| 摩洛哥苏丹国 | 拉巴特 | -6.830, 34.020 | 缺 | 4,723,473 | 28 | 0 | 仅总量 |
| 西属西非 | 西斯内罗斯镇 | -15.937, 23.714 | 缺 | 7,342 | 9 | 0 | 仅总量 |
| 法属阿尔及利亚 | 阿尔及尔 | 3.051, 36.763 | algiers | 4,882,736 | 71 | 0 | 仅总量 |
| 突尼斯贝伊国 | 突尼斯市 | 10.180, 36.803 | tunis | 1,713,013 | 43 | 0 | 仅总量 |
| 英埃苏丹 | 喀土穆 | 32.534, 15.588 | 缺 | 3,997,185 | 60 | 0 | 仅总量 |
| 埃及赫迪夫国 | 开罗 | 31.250, 30.050 | cairo | 10,110,129 | 48 | 25 | 212,457 |
| 拉各斯殖民地 | 拉各斯 | 3.386, 6.507 | 缺 | 1,470,076 | 13 | 0 | 仅总量 |
| 南尼日利亚保护国 | 老卡拉巴尔 | 8.317, 4.950 | 缺 | 2,676,616 | 24 | 0 | 仅总量 |
| 北尼日利亚保护国 | 洛科贾 | 6.740, 7.800 | 缺 | 14,935,219 | 36 | 0 | 仅总量 |
| 意属索马里兰 | 摩加迪沙 | 45.318, 2.047 | 缺 | 570,375 | 18 | 0 | 仅总量 |
| 东北罗得西亚 | 詹姆森堡 | 32.633, -13.650 | 缺 | 701,927 | 20 | 0 | 仅总量 |
| 西北罗得西亚 | 利文斯通 | 25.860, -17.860 | 缺 | 908,615 | 15 | 0 | 仅总量 |
| 新南威尔士殖民地 | 悉尼 | 151.185, -33.920 | sydney | 1,383,044 | 5 | 1 | 0 |
| 西澳大利亚殖民地 | 珀斯 | 115.840, -31.955 | 缺 | 175,850 | 3 | 1 | 0 |
| 南澳大利亚殖民地 | 阿德莱德 | 138.600, -34.935 | adelaide | 371,049 | 3 | 1 | 0 |
| 维多利亚殖民地 | 墨尔本 | 144.975, -37.820 | melbourne | 1,227,408 | 2 | 1 | 0 |
| 昆士兰殖民地 | 布里斯班 | 153.035, -27.455 | 缺 | 502,231 | 3 | 1 | 0 |
| 塔斯马尼亚殖民地 | 霍巴特 | 147.295, -42.850 | 缺 | 177,996 | 4 | 1 | 0 |
| 英属新几内亚 | 莫尔兹比港 | 147.193, -9.465 | 缺 | 660,635 | 19 | 0 | 仅总量 |
| 德属新几内亚 | 科科波 | 152.274, -4.350 | 缺 | 782,172 | 74 | 0 | 仅总量 |
| 新西兰殖民地 | 惠灵顿 | 174.783, -41.300 | 缺 | 806,326 | 55 | 0 | 仅总量 |
| 法属新喀里多尼亚 | 努美阿 | 166.458, -22.276 | 缺 | 70,460 | 21 | 0 | 仅总量 |
| 英属所罗门群岛 | 图拉吉 | 160.148, -9.086 | 缺 | 79,247 | 21 | 0 | 仅总量 |
| 斐济殖民地 | 苏瓦 | 178.430, -18.134 | 缺 | 158,562 | 18 | 0 | 仅总量 |

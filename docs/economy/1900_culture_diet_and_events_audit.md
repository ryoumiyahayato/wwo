# 1900 年饮食提案与事件、意识形态覆盖审计

基点 `98b6d2bb`。按 [政治名册](../../data/world_map/historical/political_units_1900.json) 的 `id` 与[经济表](../../data/alpha/historical_world_economy_1900/countries_compact.json) 的 `entity_id` 对齐。共 151 个单位，1,595,074,246 人。人口取经济表的 `population_value`。计数按 ID 去重，覆盖率按单位等权。[JSON 明细](1900_culture_diet_and_events_audit.json)含全部单位及各自的事件、覆写和空白 ID。

开局日 1900-01-01 有效 148 个。东北罗得西亚、西北罗得西亚和南罗得西亚的有效期从 1 月 29 日开始。三者都保留在经济分母内。

| 统计项 | 覆盖 | 覆盖率 | 空白 |
|---|---:|---:|---:|
| 事件直接引用政府或市场 | 38/151 | 25.17% | 113 |
| 事件含可回查的开局关联 | 39/151 | 25.83% | 112 |
| 意识形态政体默认值 | 53/151 | 35.10% | 98 |

事件按含开局关联口径统计。事件与意识形态都空白的有 87 个。其中 71 个还使用 `Other`，合计 **110,774,063 人**。按这三项同时缺失的人口排序，前三位为北尼日利亚保护国（14,935,219）、法属西非内陆领地（10,639,834）、法属印度支那越南诸保护地（9,451,248）。

## 饮食分类

[需求审计 c812d7d8](https://github.com/ryoumiyahayato/wwo/blob/c812d7d8/docs/economy/1900_household_and_org_demand_audit.json)按人口池汇总地区。本次读取 [Region::at 和 staples](../../rust/strategic-host/src/formal_population/profiles.rs) 的根 ID 分支。只有大清按人口池再分南北，两支均有专门规则。俄罗斯帝国已匹配 `Continental`，奥斯曼帝国已匹配 `NorthAfrica`。二者均不计入本次提案。

`Other` 共 **95 个单位、175,090,309 人**。现有 13 套规则含兜底。建议 21 个单位（43,536,166 人）复用 5 套，74 个单位（131,554,143 人）按 25 类新增。每个单位只计一次。地区按食物生产和交换区归类，英埃苏丹归入萨赫勒。

| 地区 | 单位 | 人口 | 复用单位 | 新增单位 |
|---|---:|---:|---:|---:|
| 西非与萨赫勒 | 16 | 41,056,558 | 0 | 16 |
| 东非与非洲之角 | 9 | 28,761,123 | 0 | 9 |
| 东南亚 | 10 | 26,200,706 | 9 | 1 |
| 中非与安哥拉 | 6 | 19,975,854 | 0 | 6 |
| 西亚与北非 | 6 | 19,510,954 | 2 | 4 |
| 非洲南部 | 11 | 11,410,200 | 3 | 8 |
| 中亚与阿富汗 | 3 | 6,234,097 | 0 | 3 |
| 南亚 | 3 | 5,385,512 | 0 | 3 |
| 加勒比与圭亚那 | 13 | 5,229,459 | 0 | 13 |
| 中美洲 | 5 | 3,938,722 | 5 | 0 |
| 南美洲 | 3 | 3,547,301 | 1 | 2 |
| 欧洲 | 4 | 2,039,219 | 1 | 3 |
| 大洋洲 | 5 | 1,738,333 | 0 | 5 |
| 北美洲 | 1 | 62,271 | 0 | 1 |
| **合计** | **95** | **175,090,309** | **21** | **74** |

### 提案的适用范围

复用表示可从已有主粮组合起算，仍需校准比例。新增表示主粮结构或渔牧依赖差异较大。组合依据历史地理和食物史推断。后期资料仅辅助识别作物区，不外推 1900 年消费量。大区内部差异保留在各行。资料码对应文末来源，区域参照不等于逐地当年调查。

[市场篮子](../../rust/strategic-host/src/formal_population/households.rs)按面包、面粉、稻米、玉米、马铃薯、黑麦分主粮热量。[商品目录](../../data/alpha/commodity_market_1900.json)没有粟、高粱、苔麸、木薯、山药、芋和大蕉等独立商品。薯蕉区不能直接用马铃薯代表，渔牧区还需另估鱼、肉、乳和自给量。提案只涉及饮食。现有地区枚举同时决定燃料、年龄类比和就业结构，后续接入时需分开处理。

### 逐单位映射

#### 西非与萨赫勒

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 佛得角 | `cshapes_gw_402` | 146,008 | 佛得角旱岛 | 新增 `AtlanticMaize` | 旱岛玉米豆炖食与海鱼，歉收时受输入粮约束。 | [AF] [MZ] |
| 达荷美 | `cshapes_gw_434` | 221,312 | 几内亚湾薯粮 | 新增 `GuineaYam` | 南部玉米、油棕和木薯，中北部山药及旱粮。 | [AF] [WA] [MZ] |
| 象牙海岸 | `cshapes_gw_437` | 612,014 | 几内亚湾薯粮 | 新增 `GuineaYam` | 森林带大蕉和山药，西部稻作与北部旱粮另计。 | [AF] [WA] [MZ] |
| 黄金海岸殖民地 | `cshapes_gw_452` | 2,701,470 | 几内亚湾薯粮 | 新增 `GuineaYam` | 森林带大蕉、山药和木薯，沿岸玉米与鱼。 | [AF] [WA] [MZ] |
| 德属多哥兰 | `cshapes_gw_460` | 746,934 | 几内亚湾薯粮 | 新增 `GuineaYam` | 沿海玉米和木薯，内陆山药、粟与高粱。 | [AF] [WA] [MZ] |
| 拉各斯殖民地 | `cshapes_gw_4781` | 1,470,076 | 几内亚湾薯粮 | 新增 `GuineaYam` | 拉各斯港及约鲁巴腹地的山药、木薯制品、玉米与鱼。 | [AF] [WA] [MZ] |
| 南尼日利亚保护国 | `cshapes_gw_4783` | 2,676,616 | 几内亚湾薯粮 | 新增 `GuineaYam` | 南部山药、棕榈油与大蕉。木薯扩散有地区时差。 | [AF] [WA] [MZ] |
| 法属西非内陆领地 | `cshapes_gw_430` | 10,639,834 | 萨赫勒与苏丹草原 | 新增 `SahelGrains` | 内陆旱地粟、高粱和豇豆。尼日尔河灌区另有米。 | [AF] [WA] [NI] |
| 塞内加尔 | `cshapes_gw_433` | 373,327 | 萨赫勒与苏丹草原 | 新增 `SahelGrains` | 旱地粟与花生，南部稻作和达喀尔购米另计。 | [AF] [WA] [NI] |
| 北尼日利亚保护国 | `cshapes_gw_4784` | 14,935,219 | 萨赫勒与苏丹草原 | 新增 `SahelGrains` | 豪萨城镇腹地粟、高粱和豆类。牧区乳品与河谷稻米有别。 | [AF] [WA] [NI] |
| 英埃苏丹 | `cshapes_gw_625` | 3,997,185 | 萨赫勒与苏丹草原 | 新增 `SahelGrains` | 尼罗河中游高粱饼与西部粟。北段麦食、南部牧业需分区。 | [AF] [WA] [NI] |
| 葡属几内亚 | `cshapes_gw_404` | 298,545 | 上几内亚稻作 | 新增 `UpperGuineaRice` | 潮滩水稻和鱼，内陆粟与花生补充。 | [RI] [AF] [WA] |
| 冈比亚殖民地 | `cshapes_gw_420` | 168,451 | 上几内亚稻作 | 新增 `UpperGuineaRice` | 冈比亚河稻米与高地粟并用。花生贸易不等于主粮。 | [RI] [AF] [WA] |
| 法属几内亚 | `cshapes_gw_438` | 466,796 | 上几内亚稻作 | 新增 `UpperGuineaRice` | 沿海及森林稻作，富塔贾隆高地另有丰尼奥米。 | [RI] [AF] [WA] |
| 塞拉利昂殖民地 | `cshapes_gw_451` | 1,098,136 | 上几内亚稻作 | 新增 `UpperGuineaRice` | 稻米、鱼和棕榈油。河口与内陆轮作并存。 | [RI] [AF] [WA] |
| 利比里亚共和国 | `republic_of_liberia` | 504,635 | 上几内亚稻作 | 新增 `UpperGuineaRice` | 旱稻和水稻配棕榈油，木薯与蕉类补充。 | [RI] [AF] [WA] |

#### 东非与非洲之角

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 东非保护国 | `cshapes_gw_501` | 4,972,658 | 东非谷物与豆类 | 新增 `EastAfricanGrains` | 内陆粟、高粱、豆和玉米。沿海稻椰与牧区乳肉另计。 | [EA] [AF] [MZ] |
| 德属东非 | `cshapes_gw_510` | 8,129,247 | 东非谷物与豆类 | 新增 `EastAfricanGrains` | 内陆高粱、粟与玉米，湖区蕉类和沿岸稻米另计。 | [EA] [AF] [MZ] |
| 乌干达保护国 | `cshapes_gw_500` | 2,872,764 | 大湖区蕉作 | 新增 `GreatLakesBanana` | 布干达烹调蕉与豆类。北部粟、高粱区另计。 | [EA] [AF] |
| 厄立特里亚殖民地 | `cshapes_gw_531` | 534,731 | 东北非高原 | 新增 `HornHighlands` | 高原苔麸、大麦与高粱饼，红海沿岸另看输入粮。 | [ET] [AF] |
| 埃塞俄比亚帝国 | `ethiopian_empire` | 11,175,771 | 东北非高原 | 新增 `HornHighlands` | 高地苔麸、大麦及豆类，南部假香蕉、低地高粱另计。 | [ET] [AF] |
| 意属索马里兰 | `cshapes_gw_5200` | 570,375 | 非洲之角牧区 | 新增 `HornPastoral` | 牧区乳肉和交易谷物，朱巴河与谢贝利河沿岸另有农耕。 | [SO] [AF] |
| 英属索马里兰 | `cshapes_gw_521` | 264,126 | 非洲之角牧区 | 新增 `HornPastoral` | 北部牧区驼乳、羊奶和肉，港口交易米谷。 | [SO] [AF] |
| 法属索马里海岸 | `cshapes_gw_522` | 42,647 | 非洲之角牧区 | 新增 `HornPastoral` | 吉布提港输入粮与腹地牧民乳食分开看。 | [SO] [AF] |
| 桑给巴尔苏丹国 | `sultanate_of_zanzibar` | 198,804 | 斯瓦希里海岛 | 新增 `IndianOceanIslands` | 港口输入米、椰子、鱼与木薯。丁香为出口作物。 | [ZA] [EA] |

#### 东南亚

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 葡属帝汶 | `cshapes_gw_860` | 346,512 | 帝汶旱作 | 新增 `TimorDryland` | 旱地玉米、豆和块根。河谷种稻，不能全岛按高稻米份额处理。 | [TM] [SE] |
| 老挝保护国 | `cshapes_gw_812` | 6,701,959 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 湄公河沿岸糯米、鱼与山地旱稻。 | [SE] [MY] |
| 法属印度支那越南诸保护地 | `cshapes_gw_815` | 9,451,248 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 红河和湄公河三角洲以米、鱼及鱼制调味品为主。 | [SE] [MY] |
| 马来联邦 | `cshapes_gw_821` | 1,407,562 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 矿区与种植园依赖购米，村落另有稻田和鱼。 | [SE] [MY] |
| 马来属邦 | `cshapes_gw_822` | 391,460 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 北部稻田与东岸渔村并存，米与鱼互补。 | [SE] [MY] |
| 北婆罗洲 | `cshapes_gw_823` | 196,783 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 沿岸米、鱼，内陆旱稻与西米。西米区单独估计。 | [SE] [MY] |
| 砂拉越王国 | `cshapes_gw_824` | 328,534 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 长屋旱稻与河鱼为一支，沿海西米区另计。 | [SE] [MY] |
| 海峡殖民地 | `cshapes_gw_827` | 73,764 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 新加坡、槟城等港市购入米粮，配鱼和豆制品。 | [SE] [MY] |
| 暹罗王国 | `kingdom_of_siam` | 7,285,011 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 湄南河平原稻米与鱼。北部和东北部另分糯米。 | [SE] [MY] |
| 文莱苏丹国 | `sultanate_of_brunei` | 17,873 | 中南半岛与马来稻作 | 复用 `TropicalAsia` | 河口鱼和购入米，保留当地西米消费差异。 | [SE] [MY] |

#### 中非与安哥拉

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 刚果自由邦 | `congo_free_state` | 9,473,612 | 赤道森林与刚果河流域 | 新增 `CongoForest` | 河网木薯、鱼与林地大蕉并存。东部蕉区和南部谷物区需拆分。 | [AF] [EA] [MZ] |
| 西属几内亚 | `cshapes_gw_411` | 176,698 | 赤道森林与刚果河流域 | 新增 `CongoForest` | 比奥科岛与大陆沿海的芋、山药、大蕉和鱼。 | [AF] [EA] [MZ] |
| 德属喀麦隆 | `cshapes_gw_470` | 3,218,312 | 赤道森林与刚果河流域 | 新增 `CongoForest` | 南部森林带大蕉、块根与棕榈油。北部高粱区宜拆出。 | [AF] [EA] [MZ] |
| 加蓬 | `cshapes_gw_481` | 405,473 | 赤道森林与刚果河流域 | 新增 `CongoForest` | 河口鱼、大蕉和木薯，内陆林区依赖程度不同。 | [AF] [EA] [MZ] |
| 法属刚果 | `cshapes_gw_484` | 3,475,715 | 赤道森林与刚果河流域 | 新增 `CongoForest` | 刚果河沿线木薯制品、鱼与大蕉。北部草原另看旱粮。 | [AF] [EA] [MZ] |
| 葡属安哥拉 | `cshapes_gw_540` | 3,226,044 | 赤道森林与刚果河流域 | 新增 `CongoForest` | 北部木薯与中部高原玉米并重，南部旱粮及畜牧另估。 | [AF] [EA] [MZ] |

#### 西亚与北非

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 马斯喀特和阿曼苏丹国 | `sultanate_of_muscat_oman` | 262,880 | 阿拉伯海岸 | 新增 `ArabianLittoral` | 马斯喀特港输入米，内陆绿洲供椰枣、麦，沿海补鱼。 | [OM] |
| 特鲁西尔诸酋长国 | `trucial_states` | 40,084 | 阿拉伯海岸 | 新增 `ArabianLittoral` | 沿海渔业与绿洲贸易相连。鱼干、椰枣和输入米麦。 | [OM] |
| 卡扎尔波斯 | `persia_qajar` | 9,594,439 | 伊朗高原麦饼 | 新增 `IranianPlateau` | 日常麦饼与豆汤。里海南岸米食单列，勿把宴席抓饭推广到全国。 | [IR] [AH] |
| 法属阿尔及利亚 | `cshapes_gw_615` | 4,882,736 | 马格里布麦食 | 复用 `NorthAfrica` | 北部麦食与蒸粗麦为主线。南部绿洲另看椰枣。 | [MA] [MD] |
| 摩洛哥苏丹国 | `moroccan_sultanate` | 4,723,473 | 马格里布麦食 | 复用 `NorthAfrica` | 麦饼、蒸粗麦和豆类。山地大麦需另记。 | [MA] [MD] |
| 西属西非 | `cshapes_gw_610` | 7,342 | 撒哈拉放牧带 | 新增 `SaharanPastoral` | 西撒哈拉沿海与游牧腹地。驼乳、交易谷物和椰枣并存，沿海另有鱼。 | [SH] [AF] |

#### 非洲南部

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 巴苏陀兰 | `cshapes_gw_570` | 219,865 | 南非高原玉米与麦食 | 复用 `SouthernAfrica` | 山地玉米、高粱与麦。低地麦作不代表全境只吃面包。 | [SA] [MZ] |
| 奥兰治自由邦 | `orange_free_state` | 388,669 | 南非高原玉米与麦食 | 复用 `SouthernAfrica` | 玉米、麦面和牧业乳肉。战时供应冲击另计。 | [SA] [MZ] |
| 南非共和国 | `south_african_republic` | 1,395,224 | 南非高原玉米与麦食 | 复用 `SouthernAfrica` | 玉米糊和城镇面包。矿区购粮与乡村高粱并存。 | [SA] [MZ] |
| 葡属莫桑比克 | `cshapes_gw_541` | 4,190,253 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 北部木薯与南部高粱、玉米并存，沿海稻作另计。 | [SA] [AF] [MZ] |
| 东北罗得西亚 | `cshapes_gw_5518` | 701,927 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 高原指粟、高粱与豆类，湖畔有鱼。木薯扩散有时差。 | [SA] [AF] [MZ] |
| 西北罗得西亚 | `cshapes_gw_5519` | 908,615 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 赞比西上游洪泛地渔牧，旱地粟、高粱和玉米。 | [SA] [AF] [MZ] |
| 南罗得西亚 | `cshapes_gw_552` | 1,058,790 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 高原高粱、粟与扩种玉米。矿区购粮另计。 | [SA] [AF] [MZ] |
| 尼亚萨兰 | `cshapes_gw_553` | 2,091,714 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 尼亚萨湖鱼、粟、高粱和玉米，湖北木薯区另计。 | [SA] [AF] [MZ] |
| 德属西南非洲 | `cshapes_gw_565` | 195,140 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 北部珍珠粟与中南部牧业乳肉并存。 | [SA] [AF] [MZ] |
| 贝专纳兰 | `cshapes_gw_571` | 156,945 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 旱地高粱、粟配酸乳和畜肉，受降雨约束。 | [SA] [AF] [MZ] |
| 斯威士兰 | `cshapes_gw_572` | 103,058 | 南部非洲旱粮与牧业 | 新增 `SouthernDryland` | 高粱、玉米与酸乳并用，保留旱粮份额。 | [SA] [AF] [MZ] |

#### 中亚与阿富汗

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 阿富汗酋长国 | `emirate_of_afghanistan` | 4,455,815 | 高地麦饼 | 新增 `IranianPlateau` | 麦馕、茶和乳品。灌溉谷地另有稻米，高地用大麦。 | [AH] [CA] |
| 布哈拉酋长国 | `emirate_of_bukhara` | 1,167,310 | 中亚绿洲 | 新增 `TurkestanOasis` | 泽拉夫尚河绿洲麦馕、面食、米饭与羊乳肉并用。 | [CA] |
| 希瓦汗国 | `khanate_of_khiva` | 610,972 | 中亚绿洲 | 新增 `TurkestanOasis` | 阿姆河下游灌溉麦、稻与周边牧区乳肉互补。 | [CA] |

#### 南亚

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 不丹王国 | `kingdom_of_bhutan` | 98,729 | 喜马拉雅山地 | 新增 `HimalayanMixed` | 河谷水稻、东部玉米与高地荞麦、乳品分区。需补本地定量资料。 | [HI] [BT] |
| 尼泊尔王国 | `kingdom_of_nepal` | 5,218,337 | 喜马拉雅山地 | 新增 `HimalayanMixed` | 低地与河谷稻麦、豆类，丘陵玉米和粟，高山大麦。 | [HI] [BT] |
| 马尔代夫苏丹国 | `cshapes_gw_781` | 68,446 | 印度洋岛屿 | 新增 `IndianOceanIslands` | 环礁渔业供鱼干，搭配椰子、块根和输入米。 | [MV] [SE] |

#### 加勒比与圭亚那

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 法属圭亚那 | `cshapes_gw_120` | 32,254 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 圭亚那沿海与河谷木薯制品、鱼及输入米。 | [CB] [AM] |
| 巴哈马 | `cshapes_gw_31` | 54,404 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 巴哈马海鱼、玉米粗粉和进口面粉，耕地有限。 | [CB] [AM] |
| 牙买加 | `cshapes_gw_51` | 751,583 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 山药、青蕉和面包果配盐鱼，城镇另有面粉。 | [CB] [AM] |
| 特立尼达和多巴哥 | `cshapes_gw_52` | 266,739 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 特立尼达种植园米豆、面饼与多巴哥根薯、鱼并存。 | [CB] [AM] |
| 巴巴多斯 | `cshapes_gw_53` | 478,481 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 土地多用于甘蔗。输入玉米粉、盐鱼与本地甘薯互补。 | [CB] [AM] |
| 波多黎各 | `cshapes_gw_6` | 960,208 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 波多黎各米豆、大蕉、根薯及盐鱼。 | [CB] [AM] |
| 瓜德罗普 | `cshapes_gw_65` | 180,274 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 法属安的列斯根薯、大蕉、木薯粉和盐鱼。 | [CB] [AM] |
| 马提尼克 | `cshapes_gw_66` | 212,734 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 马提尼克自留地根薯、面包果与输入鱼粮互补。 | [CB] [AM] |
| 英属洪都拉斯 | `cshapes_gw_80` | 36,671 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 伯利兹沿海米豆、鱼和木薯，内陆玛雅玉米另计。 | [CB] [AM] |
| 多米尼加共和国 | `dominican_republic_1900` | 449,537 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 大蕉、木薯、米豆并用，沿海与内陆有别。 | [CB] [AM] |
| 海地共和国 | `haiti_1900` | 1,420,323 | 加勒比岛屿与沿岸 | 新增 `CaribbeanProvision` | 小农玉米、根薯和豆类，稻米与大蕉因地而异。 | [CB] [AM] |
| 英属圭亚那 | `cshapes_gw_110` | 294,027 | 圭亚那稻作海岸 | 新增 `GuianaRice` | 沿海稻作扩展，契约劳工米豆与大蕉、木薯并存。 | [GY] [CB] [AM] |
| 荷属圭亚那 | `cshapes_gw_115` | 92,224 | 圭亚那稻作海岸 | 新增 `GuianaRice` | 沿海种植园米食和内陆木薯、大蕉有别，勿套用后期稻产量。 | [GY] [CB] [AM] |

#### 中美洲

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 哥斯达黎加共和国 | `costa_rica_1900` | 288,686 | 中美洲玉米与豆类 | 复用 `LatinAmerica` | 中央谷地玉米与豆类、米并用，需校准米的比重。 | [MX] |
| 萨尔瓦多共和国 | `el_salvador_1900` | 799,415 | 中美洲玉米与豆类 | 复用 `LatinAmerica` | 玉米饼、豆类为日常组合，咖啡主要进入贸易。 | [MX] |
| 危地马拉共和国 | `guatemala_1900` | 1,794,023 | 中美洲玉米与豆类 | 复用 `LatinAmerica` | 高地玉米饼和豆类，麦食偏城镇，马铃薯见于高海拔。 | [MX] |
| 洪都拉斯共和国 | `honduras_1900` | 498,932 | 中美洲玉米与豆类 | 复用 `LatinAmerica` | 内陆玉米豆类，北部沿海蕉类、木薯和鱼另计。 | [MX] |
| 尼加拉瓜共和国 | `nicaragua_1900` | 557,666 | 中美洲玉米与豆类 | 复用 `LatinAmerica` | 太平洋侧玉米和米豆并存，东岸根薯另计。 | [MX] |

#### 南美洲

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 厄瓜多尔共和国 | `ecuador_1900` | 1,100,787 | 安第斯高地 | 新增 `AndeanHighlands` | 高地马铃薯、玉米、大麦和豆类。沿海大蕉与稻米另计。 | [AN] [AM] |
| 巴拉圭共和国 | `paraguay_1900` | 495,903 | 巴拉圭河流域 | 新增 `GuaraniCassava` | 木薯、玉米和奶酪互补，牧区牛肉另计。 | [AM] |
| 委内瑞拉合众国 | `venezuela_1900` | 1,950,611 | 加勒比南岸玉米 | 复用 `LatinAmerica` | 玉米饼与豆类，平原畜肉、东部木薯饼和沿岸鱼另计。 | [AM] |

#### 欧洲

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 波斯尼亚占领区 | `cshapes_gw_3461` | 1,344,338 | 西巴尔干山地 | 新增 `BalkanMaize` | 波斯尼亚乡村玉米面与乳品，城镇麦面较多。 | [BK] |
| 黑塞哥维那占领区 | `cshapes_gw_3462` | 327,245 | 西巴尔干山地 | 新增 `BalkanMaize` | 黑塞哥维那山地玉米糊、羊奶酪和乳，米肉偏节庆。 | [BK] |
| 黑山公国 | `principality_of_montenegro` | 184,964 | 西巴尔干山地 | 新增 `BalkanMaize` | 玉米糊、麦面和牧区乳酪。沿海另有鱼和油。 | [BK] |
| 马耳他殖民地 | `cshapes_gw_338` | 182,672 | 地中海中部岛屿 | 复用 `Mediterranean` | 马耳他港口麦粉与烤面包，辅以豆、油和鱼。 | [MT] [MD] |

#### 大洋洲

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 夏威夷领地 | `cshapes_gw_4` | 145,819 | 夏威夷群岛 | 新增 `HawaiiTaroRice` | 原住民芋泥、鱼与种植园移民米食并存。 | [HW] [OC] |
| 英属新几内亚 | `cshapes_gw_911` | 660,635 | 美拉尼西亚园作 | 新增 `MelanesianGardens` | 巴布亚低地西米、芋和蕉，上坡园作另计。 | [PG] [OC] |
| 德属新几内亚 | `cshapes_gw_912` | 782,172 | 美拉尼西亚园作 | 新增 `MelanesianGardens` | 新几内亚东北低地西米、岛屿芋蕉与高地甘薯分区。 | [PG] [OC] |
| 法属新喀里多尼亚 | `cshapes_gw_930` | 70,460 | 美拉尼西亚园作 | 新增 `MelanesianGardens` | 卡纳克山药、芋和海鱼与殖民城镇面粉并存。 | [PG] [OC] |
| 英属所罗门群岛 | `cshapes_gw_940` | 79,247 | 美拉尼西亚园作 | 新增 `MelanesianGardens` | 所罗门群岛芋、山药、椰子和鱼，勿用后期购米比例。 | [PG] [OC] |

#### 北美洲

| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |
|---|---|---:|---|---|---|---|
| 阿拉斯加领地 | `cshapes_gw_3` | 62,271 | 阿拉斯加渔猎 | 新增 `AlaskaSubsistence` | 沿岸鲑鱼、海兽和内陆驯鹿类猎物。矿镇输入面粉单列。 | [AK] |

## 事件与意识形态

[Wave 1-B](../../data/world_map/historical/events_1900.json) 共 300 条事件，窗口从 1900-01-01 至 1925-12-30。统计全部条件和备选效果，未模拟触发或选择。

- 政府组织涉及 26 个单位，市场圈存涉及 32 个。去重后 38 个。采购组织按实际 ID 归类。
- 按[政区注册表](../../data/world_map/historical/admin_id_registry.json)追到开局归属的有 12 个，按开局商号和任职人物分别追到 5 和 2 个。政区回退键取末尾政体 ID。合并后只增加古巴军事占领区（`cuba_occupation_1900`）。
- 189 条事件没有可回查的开局单位。`chosen` 只连接前置选项。标题、地点和背景不自动赋予覆盖。例如 `haiti_occupation` 提到海地，只有前置事件和记录效果。`maji_maji` 发生在德属东非，圈存指向桑给巴尔。
- 领土选项定义 10 个后建组织，见 JSON 的 `founded_organizations`。按定义解析引用，不增加 1900 分母。检查市场、组织、人物、政区、采购商品、事件选项和[事件链清单](../../tools/world_data/wave1_b_chains.json)引用。引用存在不保证分支可达。

[Wave 2-B](../../data/world_map/historical/ideologies_1900.json) 有 53 条政体默认值。开局 53 个独立政体中缺 0 个。64 条政区覆写归属 9 个单位。[查询](../../rust/strategic-host/src/formal_bootstrap/ideology.rs)先要求本政体默认值，再按同政体的政区 ID 覆写，不继承宗主国。检查政体、覆写归属、政区和来源 ID。

- 事件孤儿 ID 或归属异常共 0 项。
- 意识形态孤儿 ID 或归属异常共 0 项。

### 空白政体清单

下列三组互斥。各项完整清单另见 JSON 中相应的 `missing_ids`。在 `Other` 内，事件空白 87 个，意识形态空白 73 个。

#### 两项均空白（87）

- 突尼斯贝伊国 `beylicate_of_tunis`
- 纽芬兰殖民地 `colony_of_newfoundland`
- 英属圭亚那 `cshapes_gw_110`
- 荷属圭亚那 `cshapes_gw_115`
- 法属圭亚那 `cshapes_gw_120`
- 阿拉斯加领地 `cshapes_gw_3`
- 巴哈马 `cshapes_gw_31`
- 马耳他殖民地 `cshapes_gw_338`
- 波斯尼亚占领区 `cshapes_gw_3461`
- 黑塞哥维那占领区 `cshapes_gw_3462`
- 夏威夷领地 `cshapes_gw_4`
- 佛得角 `cshapes_gw_402`
- 葡属几内亚 `cshapes_gw_404`
- 西属几内亚 `cshapes_gw_411`
- 冈比亚殖民地 `cshapes_gw_420`
- 法属西非内陆领地 `cshapes_gw_430`
- 塞内加尔 `cshapes_gw_433`
- 达荷美 `cshapes_gw_434`
- 象牙海岸 `cshapes_gw_437`
- 法属几内亚 `cshapes_gw_438`
- 塞拉利昂殖民地 `cshapes_gw_451`
- 黄金海岸殖民地 `cshapes_gw_452`
- 德属多哥兰 `cshapes_gw_460`
- 德属喀麦隆 `cshapes_gw_470`
- 拉各斯殖民地 `cshapes_gw_4781`
- 南尼日利亚保护国 `cshapes_gw_4783`
- 北尼日利亚保护国 `cshapes_gw_4784`
- 加蓬 `cshapes_gw_481`
- 法属刚果 `cshapes_gw_484`
- 乌干达保护国 `cshapes_gw_500`
- 东非保护国 `cshapes_gw_501`
- 牙买加 `cshapes_gw_51`
- 德属东非 `cshapes_gw_510`
- 特立尼达和多巴哥 `cshapes_gw_52`
- 意属索马里兰 `cshapes_gw_5200`
- 英属索马里兰 `cshapes_gw_521`
- 法属索马里海岸 `cshapes_gw_522`
- 巴巴多斯 `cshapes_gw_53`
- 厄立特里亚殖民地 `cshapes_gw_531`
- 葡属安哥拉 `cshapes_gw_540`
- 葡属莫桑比克 `cshapes_gw_541`
- 东北罗得西亚 `cshapes_gw_5518`
- 西北罗得西亚 `cshapes_gw_5519`
- 南罗得西亚 `cshapes_gw_552`
- 尼亚萨兰 `cshapes_gw_553`
- 开普殖民地 `cshapes_gw_561`
- 纳塔尔殖民地 `cshapes_gw_562`
- 德属西南非洲 `cshapes_gw_565`
- 巴苏陀兰 `cshapes_gw_570`
- 贝专纳兰 `cshapes_gw_571`
- 斯威士兰 `cshapes_gw_572`
- 法属马达加斯加 `cshapes_gw_580`
- 留尼汪 `cshapes_gw_585`
- 毛里求斯殖民地 `cshapes_gw_590`
- 波多黎各 `cshapes_gw_6`
- 西属西非 `cshapes_gw_610`
- 法属阿尔及利亚 `cshapes_gw_615`
- 英埃苏丹 `cshapes_gw_625`
- 瓜德罗普 `cshapes_gw_65`
- 马提尼克 `cshapes_gw_66`
- 英属锡兰 `cshapes_gw_780`
- 马尔代夫苏丹国 `cshapes_gw_781`
- 英属洪都拉斯 `cshapes_gw_80`
- 柬埔寨保护国 `cshapes_gw_811`
- 老挝保护国 `cshapes_gw_812`
- 法属印度支那越南诸保护地 `cshapes_gw_815`
- 马来联邦 `cshapes_gw_821`
- 马来属邦 `cshapes_gw_822`
- 北婆罗洲 `cshapes_gw_823`
- 砂拉越王国 `cshapes_gw_824`
- 海峡殖民地 `cshapes_gw_827`
- 菲律宾群岛 `cshapes_gw_840`
- 荷属东印度 `cshapes_gw_850`
- 葡属帝汶 `cshapes_gw_860`
- 西澳大利亚殖民地 `cshapes_gw_902`
- 塔斯马尼亚殖民地 `cshapes_gw_906`
- 英属新几内亚 `cshapes_gw_911`
- 德属新几内亚 `cshapes_gw_912`
- 法属新喀里多尼亚 `cshapes_gw_930`
- 英属所罗门群岛 `cshapes_gw_940`
- 斐济殖民地 `cshapes_gw_950`
- 布哈拉酋长国 `emirate_of_bukhara`
- 冰岛 `iceland_under_denmark`
- 希瓦汗国 `khanate_of_khiva`
- 文莱苏丹国 `sultanate_of_brunei`
- 日治台湾 `taiwan_under_japan`
- 特鲁西尔诸酋长国 `trucial_states`

#### 仅事件空白（25）

- 哥斯达黎加共和国 `costa_rica_1900`
- 多米尼加共和国 `dominican_republic_1900`
- 厄瓜多尔共和国 `ecuador_1900`
- 萨尔瓦多共和国 `el_salvador_1900`
- 阿富汗酋长国 `emirate_of_afghanistan`
- 卢森堡大公国 `grand_duchy_of_luxembourg`
- 危地马拉共和国 `guatemala_1900`
- 海地共和国 `haiti_1900`
- 洪都拉斯共和国 `honduras_1900`
- 不丹王国 `kingdom_of_bhutan`
- 丹麦王国 `kingdom_of_denmark`
- 希腊王国 `kingdom_of_greece`
- 尼泊尔王国 `kingdom_of_nepal`
- 葡萄牙王国 `kingdom_of_portugal`
- 罗马尼亚王国 `kingdom_of_romania`
- 暹罗王国 `kingdom_of_siam`
- 西班牙王国 `kingdom_of_spain`
- 尼加拉瓜共和国 `nicaragua_1900`
- 巴拉圭共和国 `paraguay_1900`
- 保加利亚公国 `principality_of_bulgaria`
- 黑山公国 `principality_of_montenegro`
- 利比里亚共和国 `republic_of_liberia`
- 马斯喀特和阿曼苏丹国 `sultanate_of_muscat_oman`
- 瑞士联邦 `swiss_confederation`
- 乌拉圭东岸共和国 `uruguay_1900`

#### 仅意识形态空白（11）

- 英属印度 `cshapes_gw_750`
- 新南威尔士殖民地 `cshapes_gw_901`
- 南澳大利亚殖民地 `cshapes_gw_903`
- 维多利亚殖民地 `cshapes_gw_904`
- 昆士兰殖民地 `cshapes_gw_905`
- 新西兰殖民地 `cshapes_gw_920`
- 古巴军事占领区 `cuba_occupation_1900`
- 加拿大自治领 `dominion_of_canada`
- 埃及赫迪夫国 `khedivate_of_egypt`
- 奥兰治自由邦 `orange_free_state`
- 南非共和国 `south_african_republic`

## 复算与资料

在仓库根目录用 Python 3.10 以上版本运行。默认仅依赖本分支和标准库。可追加 `--demand-report PATH` 读取 c812d7d8 的需求审计 JSON，逐行核对人口和地区集合。

```text
python tools/audit_1900_culture_diet_and_events.py
python -B tools/test_audit_1900_culture_diet_and_events.py
```

- [AF] 《剑桥世界食物史》撒哈拉以南非洲
- [AH] 《伊朗百科全书》阿富汗饮食
- [AK] 美国国家公园管理局，阿拉斯加西北岸传统生计
- [AM] 《剑桥世界食物史》南美洲
- [AN] Feeding the People，安第斯马铃薯史
- [BK] 赫塞哥维那乡村饮食，含 1858 年记录
- [BT] 不丹生物多样性国家报告，后期作物区对照
- [CA] Crossroads of Cuisine，中亚饮食史
- [CB] 《剑桥世界食物史》1492 年以来的加勒比
- [EA] 东非农业史地研究，1857–1876 年记录
- [ET] 加州大学出版社，埃塞俄比亚农业起源与苔麸、假香蕉
- [GY] 圭亚那稻业发展史
- [HI] 《民族食品杂志》尼泊尔海拔分区等，后期对照
- [HW] 康奈尔大学，夏威夷农业史
- [IR] 《伊朗百科全书》卡扎尔时期饮食
- [MA] 联合国教科文组织，马格里布蒸粗麦食俗
- [MD] 《剑桥世界食物史》小麦传播史
- [MT] 联合国教科文组织，马耳他面包传统
- [MV] 皮拉尔游记，马尔代夫食物记录
- [MX] 《剑桥世界食物史》墨西哥与中美洲高地
- [MY] 《东南亚研究杂志》马来亚粮食供应，约 1900–1950
- [MZ] 《非洲史杂志》玉米在非洲的引入和扩散
- [NI] 北尼日利亚殖民地年报，1904 年河岸高粱
- [OC] 《剑桥世界食物史》太平洋岛屿
- [OM] 波斯湾与马斯喀特驻地报告，1880–1881
- [PG] FAO，新几内亚高地园作史
- [RI] 史密森学会，西非沿海稻作史
- [SA] 《非洲史杂志》南部非洲水源与农牧史
- [SE] 《剑桥世界食物史》东南亚
- [SH] 西撒哈拉萨哈拉维牧民生计背景，后期对照
- [SO] FAO 索马里农牧生计对照
- [TM] 澳大利亚国立大学出版社，帝汶玉米引入史
- [WA] FAO 西非主粮区划，后期对照
- [ZA] 伯顿《桑给巴尔》第二卷，19 世纪米粮价格

[AF]: https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/africa-south-from-the-sahara/0E7C3C13253644A2C9F4C95E63DC446E
[AH]: https://www.iranicaonline.org/articles/cooking/cooking-iv-in-afghanistan/
[AK]: https://www.nps.gov/cakr/learn/historyculture/subsistence.htm
[AM]: https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/south-america/13DB9ACF7C644CDCE8582C0382B04DF2
[AN]: https://www.cambridge.org/core/books/feeding-the-people/immigrant-potatoes/46D247BCC4281E145ADD0FF361C234D2
[BK]: https://doi.org/10.1515/9789633867716-010
[BT]: https://faolex.fao.org/docs/pdf/bhu224161.pdf#page=48
[CA]: https://brill.com/display/book/9789004432109/9789004432109_webready_content_text.pdf
[CB]: https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/caribbean-from-1492-to-the-present/D1CE95CBF5C9B8F44BF4F705DD650F10
[EA]: https://www.cambridge.org/core/journals/history-in-africa/article/mapping-agricultural-change-in-eastern-africa-a-geographic-information-systems-gis-approach-to-early-imperial-sources-185776/89A052B352DCB338B75233C525CDC4FE
[ET]: https://content.ucpress.edu/title/9780520224797/9780520224797_chapter_one.pdf
[GY]: https://ageconsearch.umn.edu/record/265013/files/wiae-1984-38.pdf
[HI]: https://doi.org/10.1186/s42779-019-0002-x
[HW]: https://ecommons.cornell.edu/bitstream/handle/1813/54888/HAWAII_ESSAY.pdf?isAllowed=y&sequence=1#page=3
[IR]: https://www.iranicaonline.org/articles/qajar-14-cuisine/
[MA]: https://ich.unesco.org/fr/RL/savoirs-savoir-faire-et-pratiques-lies-a-la-production-et-a-la-consommation-du-couscous-01602
[MD]: https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/wheat/C4AE6062156A83299C1883B75EF5362C
[MT]: https://ich.unesco.org/doc/src/43372-EN.pdf#page=6
[MV]: https://www.cambridge.org/core/books/abs/voyage-of-francois-pyrard-of-laval-to-the-east-indies-the-maldives-the-moluccas-and-brazil/chapter-xi/E62618306172BFE3215D480EB2AFD81E
[MX]: https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/mexico-and-highland-central-america/20CBBB8B460DD9FE2B7732DDC606AE7C
[MY]: https://www.cambridge.org/core/journals/journal-of-southeast-asian-studies/article/growing-your-own-vegetables-and-food-scarcity-in-colonial-malaya-c-19001950/8A0E4AFE0B97F69269589D1D780DB582
[MZ]: https://www.cambridge.org/core/journals/journal-of-african-history/article/abs/introduction-and-spread-of-maize-in-africa/472E970A12F35FD3C2A30EF0B63B2864
[NI]: https://libsysdigi.library.illinois.edu/ilharvest/Africana/Books2011-05/3064634/3064634_1904_northern_nigeria/3064634_1904_northern_nigeria_opt.pdf#page=133
[OC]: https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/pacific-islands/6F16DFAC44DD8A4DE0B6722CDBBBE161
[OM]: https://www.qdl.qa/download/pdf/81055_vdc_100000000358.0x000229_en.pdf#page=73
[PG]: https://www.fao.org/papua-new-guinea/resources/feature-stories/detail/ten-thousand-years-of-gardening/en
[RI]: https://africa.si.edu/exhibits/grassroots/gr.pdf#page=15
[SA]: https://www.cambridge.org/core/journals/journal-of-african-history/article/water-and-history-in-southern-africa/483D09926B78DCC7E9D31FF56E24EA34
[SE]: https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/southeast-asia/6E4395F1CA7C6A5F1A6AF14882E5DDB1
[SH]: https://pmc.ncbi.nlm.nih.gov/articles/PMC3561205/
[SO]: https://www.fao.org/4/aq045e/aq045e.pdf#page=15
[TM]: https://press-files.anu.edu.au/downloads/press/n7094/html/ch06.xhtml
[WA]: https://www.fao.org/4/i3222e/i3222e01.pdf
[ZA]: https://www.gutenberg.org/files/70032/70032-h/70032-h.htm

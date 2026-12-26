# 1900 年开局的政治身份与人口口径

## 正式数据与边界

正式入口为 `wwo-map-lab --play`。本次只阅读调用关系、转换历史资料、维护数据，未启动、编译、测试或检查运行效果。

- [WorldBootstrap](../rust/strategic-host/src/formal_bootstrap/opening.rs) 按 [historical_places.rs](../rust/strategic-host/src/formal_bootstrap/historical_places.rs) 取政治名录中 1900 年 1 月 1 日有效的身份，同时按全名录关联经济单位。正式旧地点还会读 `data/world_map/` 的 countries、regions、cities 和非纯目录港口。英属印度的加尔各答和埃及的亚历山大等有指定映射。`historical_political_entities_1900.json` 声明为样机，不能覆盖正式名录。
- [display_names.rs](../rust/strategic-host/src/display_names.rs) 优先采用 ID 绑定中文名。[opening_cities.rs](../rust/strategic-host/src/world/opening_cities.rs) 对已有地点保留资源包坐标，已有中文名也可能优先。地名更新不会增加人口、市场或运输端点。包内旧称、旧档和其他派生资源不能据此声称同步。
- 苏丹国受保护与英国直辖殖民地不同。文莱、砂拉越、北婆罗洲和英属中非沿用原控制方，分别注明保护国和保护地。桑给巴尔的史实与[政府创建条件](../rust/strategic-host/src/formal_organization_registration/territory.rs)冲突。直接改变独立类别会移除现有外交政府身份。这类冲突与真实治所不在现有城市的情形分列[待处理关系](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)。不以改名将原城移到另一座城市。
- [工作名录](../data/staging/historical_1900/README.md) 区分日期、角色和下级行政索引。查阅 [开局更正](../data/staging/historical_1900/geography/opening_names_and_relations.tsv) 可见每项史料时点、位置和边界说明。

## 人口版本和居民口径

[运行清单](../data/historical_population_1900/runtime-manifest.json) 中 v46 地理沿用 v45、v44、v43 的继承顺序。相同根 ID 整项覆盖。年龄与社会资料按各版本指定的完整文件加载，社会表没有逐行继承格式。旧版本的地理、人口结构与社会分布文件不回写，市场校准仍指向 v4。

[HistoricalOpening::load](../rust/strategic-host/src/formal_population/opening.rs) 先读历史统计量，处理澳洲、卢森堡等根对照及集体统计范围。旧统计根和映射根不重复入账。地理分区在本根余额内按最大余数法归到 [countries_compact.json](../data/alpha/historical_world_economy_1900/countries_compact.json) 的人口值。统计汇总由其成员重算。无直接对应分区的统计量不能直接认作地图人口。社会分布必须属于叶级、无下级的根或相容的统计汇总，同项不能在汇总和子项重复分配。

[社会表](../rust/strategic-host/src/formal_population/social.rs) 的每个属性单独守恒。先按原统计范围保留观测数和未覆盖数，再以地理账本的历史控制数计算分配值。正式开局的 `rebase` 对每项的各类别和 `unknown` 一起按经济控制数重标，保留原始分母、观测日期和方法。读写及城乡另有[二值归并](../rust/strategic-host/src/formal_population/social/binary.rs)，部分维度可继续由区域参照或情景估计。最终模型分配不等于人口普查直接记录，不能反推出具体个人的属性组合、就业状态、婚配或家庭人数。

## 新西兰及跨国对照

数字来自新西兰登记总署 [The New Zealand Official Year-Book 1900](https://www3.stats.govt.nz/New_Zealand_Official_Yearbooks/1900/NZOYB_1900.html)。表内 `source_anchor` 是原书网页锚点。人数按人，年率按每千人，登记婚姻按对。未列数值留空。原表历史分册术语只用于识别统计范围。

1. [年末账](../data/staging/historical_1900/population/nz_population_balance.tsv) 以 1898 年末常规册 743,463 人为起点，加 1899 年自然增加 11,155 人与净入境 1,887 人，得到 756,505 人。另按年鉴计入 1896 年毛利人口 39,854 人，合计 796,359 人。原表由分册构成，不是 1899 年重新普查。经济根 806,326 人较出版估计多 9,967 人，不给这个差额猜测地区或族群。
2. [1896 年社会边际](../data/staging/historical_1900/population/nz_social.tsv) 取年鉴末《Summary of the Results of the Census of 12th April, 1896》。各条原分类人数合并见 `printed_components`。常规册 703,360 人的选定类别与剩余项按整数最大余数法分配到 756,505 人，余数相同按类别键顺序。毛利另册 39,854 人全部留在该分项的未分配数。表中 `opening_pre_rebase` 在经济根重标之前，各项都不能与其他属性相加。
3. 宗教只取七类有明确对照的原答复。未声明宗教、拒答与其他未选教派不并入无宗教。职业按人数栏选专业、个人服务、交通仓储、初级生产。该表部分分性别栏有错位，不按性别分派。职业依附人口不等于失业。教育取不含华人的明报五岁起年龄段，可读写、仅能读、不能读分开，低龄、年龄或教育不详者不强作不识字。婚姻表总数 699,649，与常规册差 3,711 人，另有未答 557 人。未婚含儿童，已婚者不是家庭数。
4. [地区名录](../data/staging/historical_1900/population/nz_places.tsv) 保留 1896 年县、自治市辖外的镇区、无界聚落、离岛与毛利分册，以及 1899 年省区、自治市和含郊区城市估计。镇区在县内，小聚落范围不统一。县表 Stewart Island 末行网页粘连，取同节序文 244 人。年鉴序文称 561 个小中心，电子表仅录 560 行，未补缺项。Foxton 沿用表注 1898 年。估计省区时未掌握内迁，原书提示南岛可能偏高，北岛偏低。相同地名跨层不能直接合计。
5. [移民流量](../data/staging/historical_1900/population/nz_movement.tsv) 为按往来方向记录的出入境次数，不代表永久移民人数。原书提示 1890、1891 年离境漏记。[跨地区年率](../data/staging/historical_1900/population/nzoyb_comparative_rates.tsv) 按出版年份列明，南澳死亡率不含北部地区。英格兰和威尔士、苏格兰、爱尔兰及奥地利和匈牙利等分列，不能直接平均为帝国率。新西兰逐年登记不覆盖毛利另册，其他殖民地登记亦有遗漏风险。[七首府](../data/staging/historical_1900/population/nzoyb_capitals.tsv) 为含郊的年均估计，布里斯班为十英里半径。地点键仅索引原城，不能替换市界人口。

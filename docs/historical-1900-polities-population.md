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

## 英国普查汇编

英国登记总署编 [Census of the British Empire, 1901](https://wellcomecollection.org/works/mbq6vgjb)，London, HMSO, 1906，Cd. 2660。下表以印刷页码和当地表号定位。[原书扫描](https://www.tradeshouselibrary.org/uploads/4/7/7/2/47723681/census_of_the_british_empire._1901.pdf#page=139) 的 PDF 页号为印刷页码加 68。正式来源键为 `british_empire_census_1901`。

- [普查期](../data/staging/historical_1900/population/british_census_dates.tsv) 依第 71 页，不从标题推定所有地区同一时点。英国 1901 年 3 月 31 日普查夜依该表说明记为 4 月 1 日。原书对午夜人口按次日记，其他地区也保留印刷日期及精度，不补缺月或日。纽芬兰及拉布拉多本表列 12 月，既有开局根据当地资料用另一参考日，二者分别注明。列出的 80 项中 55 项列年或更细日期，24 项明列未普查，诺福克岛依殖民部名录称当年曾普查但未收到回报。未普查不代表无人。太平洋及其他岛屿的合计说明无法逐岛对应，保留空键。多任务键以逗号相隔，表示合并范围或不同时点对照，不分摊到各项。北罗得西亚和南非战后辖界尤其不能直接套入开局。
- [分区社会资料](../data/staging/historical_1900/population/british_census_social.tsv) 用本地同口径近年观测的相对分布推估开局。分类人数和未选类别余额一起按最大余数分配至历史控制数，余数相同按类别键。年龄性别按 [demography.rs](../rust/strategic-host/src/formal_population/demography.rs) 由完整的 [v46 结构](../data/historical_population_1900/opening_structure_v46.json) 直接提供普查人数，比例在分配时作用于可分类的匿名居民。已有直接观测保留，新增地方普查代替借用的地区参照分布。未报年龄单列，最高龄组按无上界存放。年龄和社会资料各自独立，无法推断交叉分布。
- 马耳他及戈佐 1901 年民籍 184,742 人。按第 76 页表 2 排除驻军 10,882、海军 11,694、商船 572 人。开局人口系列按居民口径解释，未另计随军家属差异。取第 77 页表 6、7 的年龄性别和婚姻及第 83 页表 13 的宗教。新教原项与另列教派分别保留，卫理宗取 Wesleyans。[房间与家庭人数](../data/staging/historical_1900/population/malta_tenements.tsv) 单位为住所，41,760 处，排除机构。[语言技能](../data/staging/historical_1900/population/malta_language.tsv) 仅计五岁起在当地出生或有当地亲属血统者，各语言及能力可重叠。[登记流量](../data/staging/historical_1900/population/malta_registrations.tsv) 两端不足整年，婚姻按件，出生死亡按人。

- 纽芬兰与拉布拉多合计 220,984 人。北拉布拉多传教站的 1,377 人缺年龄性别，两项可分配的观察分母为 219,607。1,377 人按历史根 218,307 人同比例留出 1,360 人不分类。婚姻原表把无详报的 1,377 人列在拉布拉多未婚 2,950 人内，按表注扣回未知。既有当地人口序列按回溯的 6 月 1 日惯例插值，汇编表间比较保留 12 月。具体年龄性别、婚姻与宗教见第 195–196 页表 4、5、8。职业有渔业兼营耕地的重叠，读写未明统计起始年龄，保留为[分项资料](../data/staging/historical_1900/population/british_census_measures.tsv)。
- [地方统计](../data/staging/historical_1900/population/british_census_local.tsv) 与[城镇人数](../data/staging/historical_1900/population/british_census_towns.tsv) 可能涵盖同一批居民。住户房屋不等于人口或家庭数，城镇名称对照只作定位，不将镇、岛、辖地或分册重新汇入经济根。

- 巴哈马第 200 页表 1、3、4 以 21 个岛或岛组计，不含特克斯和凯科斯。已婚仅有总数，余项留空。职业表计 23,183 人。读写表只有会读、会写相关项，未将余数归入不识字。性别和年龄无交叉资料。保留原岛名，San Salvador 与 Watling’s Island 在该期分列。
- 特立尼达和多巴哥第 208–210 页表 3–6、8 计两岛合册，含港船 1,628 人。职业按特立尼达男、女和多巴哥男、女次序合并，未纳入含混类别和儿童。婚姻按岛保留原报数，原编者估计约 6,000 名印度居民误报已婚，未据此改变登记数。
- 英属洪都拉斯第 211–213 页表 3–7、9 中，年龄从 11 岁起一组以未满 15 岁小计确定上界。婚姻表不含低龄未婚者。职业只有家佣另明报女性人数，其他职业只列男，未按全体推估。读写问项分别为能否阅读、能否签名，只采用前者。含船舶的住房数不可视为陆上房屋数。
- 锡兰沿用原年龄表 3,573,419 人控制范围。第 110 页表 1–2 将军人 3,360、船上 4,105 和战俘 4,914 与民籍 3,565,954 分列。剔除战俘，军人及船上人员不套民籍。宗教用民籍表，第 65 页注 e 警示部分泰米尔印度教徒可能计入佛教，未自行调整。职业分谋生者和受扶养者，只计前者的岗位数，减项为从全部谋生者扣除已列职业。农业取土地业主、租户和雇工小计，含[种植园](../data/staging/historical_1900/population/ceylon_estate_earners.tsv)分作物人数，棉花种植园女性业主及管理人员栏原书划线按无列报处理。第 111 页表 4 的[登记和迁移](../data/staging/historical_1900/population/ceylon_registrations.tsv)按年列流量，婚姻计件，迁移仅为印度移民入境减离境，不能据此推出全岛净迁移。官方年中估计与开局季末估计分开。
- 开普殖民地沿用原年龄表的 1904 年战后地域口径。读写为全部年龄，不作成人识字率。教派、婚姻以原报为准，原书第 159 页列为无宗教者 1,015,760，这一殖民时期归类无法证明没有地方信仰。[现行标签处理](../rust/strategic-host/src/formal_population/social/identity.rs) 对职业等剩余人数仍可能按情景及地区参照分配，故未选职业人数和人口估计不能视为当地产业雇员实测量。

## 人口分账与经济根差额

[分账表](../data/staging/historical_1900/population/economic_components.tsv) 按 [world_accounts.json](../data/historical_population_1900/world_accounts.json) 的 160 个研究 ID 对照经济表的 `population_allocations` 和 `common_methods.population` 说明，保留 190 条归账关系。每行只列分给接收方的人数，不在每个分区重列整个统计范围的总人口。单一候选 114 条，另一区代收 32 条，面积分配 29 条，波黑内部面积拆分 2 条，既有人口权重 7 条，澳洲余额分配 6 条。20 个接收方各含多项。代收栏的 `parallel_tasks` 仅指相关调查范围，逗号表示多项，不复制人数。这里的归账是研究表与现有分配说明的对读。宿主实际使用紧凑经济表中的 `rows`，分配说明自身不驱动加载。

[控制数对照](../data/staging/historical_1900/population/population_controls.tsv) 逐项列出 151 个经济根。v45 继承链中 60 个独立根和 6 个澳洲分区可以对照数值，经济表高于历史账 34 项、低于 9 项、相同 23 项。统计范围并不总是相同。波黑两项只有合并控制数 1,668,263，原表未给出分项。83 项没有对应的旧版历史人口根，不据此填零，也不把经济表自带的区间当作人口普查误差范围。例如，巴巴多斯历史账 193,861 人和经济数 478,481 人之间含多个加勒比地区代收项。奥斯曼两个数字相差 7,224,546 人，需分列欧洲、亚洲与附属政治实体。不能把差额全部解释为迁移或漏报。

[正式加载](../rust/strategic-host/src/formal_bootstrap/opening.rs) 对市场校准版、当前版和旧存档版本分别读人口快照，均将同一经济表 `populations` 传给 `HistoricalOpening::load`。后者无条件按同一根重标，`totals` 返回共享经济总量。只换人口版本不会改变经济根人口，也不能隔离既有存档与经济表改动。本次保留该表。后续应先把存档适用的经济基底与各版本一一对应，才适合按当地普查替换面积权重。此处为资料边界记录，不新增加载流程。

## 马来半岛的三个行政范围

[两期统计](../data/staging/historical_1900/population/malaya_scope.tsv) 以 1906 年英国普查汇编原表对照已有 [eastern 原始观察](../data/historical_population_1900/collections/eastern/observations.jsonl)。`group` 已含对应的 `component`。开局两端估计仅表示首期日期不详时的线性折算敏感性，按距 1900 年 1 月 1 日的天数在首末观测间内插，至整数人。下界与上界是首期最早、最晚取日算出的两个结果按数值排序。无置信区间含义，未校正移民、口径变化和普查遗漏。

1. 马来联邦仅指霹雳、雪兰莪、森美兰、彭亨。1891 年 418,509 人，各州当时尚未联合，1901 年 3 月 1 日为 678,595 人。首期只取年份，两端折算约 645,647 至 648,879。经济根却为 1,407,562。[25 个县](../data/staging/historical_1900/population/federated_malay_districts.tsv) 与[五市镇](../data/staging/historical_1900/population/british_census_towns.tsv) 分层比较。雪兰莪分县未列 899 名流动人员，彭亨 Pekan 含 1,397 名性别不详者。吉隆坡县 77,234，市镇 32,381。年龄分册另有排除项，不代替全册。
2. 海峡殖民地 1891 年 512,905 人，其中圣诞岛和科科斯合计 563 人。英国 [Colonial Office List 1900](https://archive.org/details/colonial-office-list-1900/) 第 234 页仅列槟榔屿辖地、马六甲和新加坡 512,342 人，日期至 4 月。两离岛暂同月折算。1901 年 3 月 1 日全册 573,598 人，两端折算约 566,434 至 566,491。经济根仅 73,764。不可用槟榔屿岛代整个辖地，也不可把天定重复计入。第 122 页表 2 不含两离岛的居民数 556,887。表 3 [城乡](../data/staging/historical_1900/population/straits_residents.tsv) 加回两岛后为 558,236 人。其中新加坡市 193,089 人与现有 `place:singapore` 人数相符，已超过所属经济根。不能把该市人数再加给新加坡辖区。
3. 柔佛只有约 200,000 人的估计，没有当期普查。经济根为 391,460。殖民部名录第 238 页区分英国代理外交事务和总驻扎官制度。1909 年[英暹条约](https://en.wikisource.org/wiki/Treaty_between_the_United_Kingdom_and_Siam_(1909))第 1–2 条所指吉打、玻璃市、吉兰丹和登嘉楼在开局时均不并入这三项。保留原政治来源键与辖界。[原始和更正后名称](../data/staging/historical_1900/geography/opening_names_and_relations.tsv) 可对读。

以上三项两次普查与一个约数在 1901 年合约 1,452,193 人。经济根合计 1,872,786 人，差 420,593。原经济总量的年度和边界未证明等同于三个历史行政范围。若今后替换，应以两处同口径人口序列分别定开局数，柔佛另查，差数保持未定。不能按面积或按两地普查比例把余数强行分给三地，也不能反推为北方四邦人口。

英国同时期地志 [European Settlements in the Far East](https://archive.org/details/cu31924014072791)（London, Sampson Low, Marston & Company, 1900）第 265–266 页也报[柔佛全邦约 20 万、新山约 2 万](../data/staging/historical_1900/population/johor_estimates.tsv)，明确说明没有确数。估计日期和两份材料的独立性不明，不能据相同约数断定年间人口无变化。关于北方诸邦，另见 [FRUS 1909 第 498 件](https://history.state.gov/historicaldocuments/frus1909/d498)所载条文。

## 分册与小岛

[西太平洋资料](../data/staging/historical_1900/population/western_pacific_estimates.tsv) 摘自汇编第 7 页表 2 及第 271 页，原编者采用《政治家年鉴》等估计，年份只表明汇编所指普查期。太平洋的 Christmas Island 是莱恩群岛的基里蒂马蒂，另有海峡殖民地的印度洋圣诞岛。*Union* 指托克劳。无人常驻、数字未列和无人居住不能互推。斐济与罗图马分岛人口和性别分别以第 268 页为据，原书只对部分人群报告完整年龄和职业，不能据其推全岛比例。

[巴苏陀兰学校与宗派](../data/staging/historical_1900/population/basutoland_schools.tsv) 为 1904 年战后资料，宗教没有回报的 297,970 人不按已有宗派补推。教派所办学校的学童人数和信众数各自统计。未分教派学童不代表另报宗教类别。原表复临派 15 岁及以上栏划线按无列报处理。地方统计表中巴苏陀兰的监狱和医院保留单独行，七个辖区按原书男女分栏合计。

## 俄国普查婚姻资料

[分省人数](../data/staging/historical_1900/population/russia_1897_marital.tsv) 原书为内务部中央统计委员会《Первая всеобщая перепись населения Российской империи 1897 г.》分省卷 1–89 表 V，书目年代据 [Демоскоп Weekly](https://www.demoscope.ru/weekly/ssp/rus_mar_gub_97.php) 所列 1900–1905。采用该站的数字转录，未逐页阅原书，因此只给卷序、表号、行和转录链接。卷序对应 `ru1897_` 后数字及现有分省统计目录。表 V 的 `reg` 参数和人口总表参数不同。按俄历 1897 年 1 月 28 日即公历 2 月 9 日的在场人口计，包括未成年人和未报年龄者，未含芬兰。

取全辖区 `во всей губернии` 的全龄 `все население` 行。男女相加后，四种婚姻状态和未报状态的比例按整数最大余数法折算至既有年初控制数，余数相同时按标签排序。已婚人数不表示夫妻对数。各地普查与开局相隔近三年，未另作迁移或婚姻转变假定。叶级 83 项，另有沃罗涅日、波尔塔瓦、萨马拉三省的统计汇总，未向所辖各县宣称直接观察。保留原记录中的叶卡捷琳诺斯拉夫、基辅、莫斯科三省及各自来源。阿斯特拉罕另列的草原和内吉尔吉斯部落数不另加。库页岛为当时全岛总表，不能直接称为流刑居民总数。

## 瑞士各州和半州

[1900 年主业性别分表](../data/staging/historical_1900/population/swiss_census_1900_occupations.tsv) 采用瑞士联邦内政部统计局 [《Statistisches Jahrbuch der Schweiz 1905》](https://istmat.org/files/uploads/53024/statistisches_jahrbuch_der_schweiz_1905.pdf)（1906 年出版）第二章表 2，第 8–32 页。按 1900 年 12 月 1 日常住人口统计，取 25 个当时州和半州汇总栏的 Tätige / exerçant。A 为原料生产与采掘，包括农林渔猎。B 为加工制造并含建筑，C 为商业，D 为运输与通信，E 为公共行政、司法、科学和艺术等，F 为个人服务与不能精确界定的职业合列。男女分列，A–F 合计 1,404,212 人。未将以相应职业为生的全体居民或明细行业再次计入。

第 8–9 页脚注说明苏黎世市尚未交来结果。州总常住人口 431,036 人中，主业表只覆盖市外的 280,333 人。差额 150,703 人及各州 A–F 之外人口保持职业未分配。按州的普查常住人口作分母，将六组男女合计和未分配余额用整数最大余数法回推至各自的元旦人口。v46 的 25 项新增职业分布在经济口径重分配前有 1,391,818 人进入这六组。该数不衡量劳动力供给，也不产生个人或家庭阶层。正式宿主仍可用自身假设处理未分配者。

[五大区年龄与读字人数](../data/staging/historical_1900/population/russia_1897_reading_regions.tsv) 据 Тройницкий 主编《Общий свод по Империи》第一卷（圣彼得堡，1905 年）[Демоскоп Weekly 转录](https://www.demoscope.ru/weekly/ssp/rus_age_97.php)。用男女原列，未采用该站另算的合计栏。各年龄由单岁数重组，110 岁及以上计入 70 岁及以上。年龄未报另列。全龄行取自原表，和年龄组不可累加。读字包括很初级的阅读能力，未据此推测书写。大区代码 1–5 依次为欧洲俄国、维斯瓦诸省、高加索、西伯利亚、中亚。代码 0 为总计，人口 125,640,021 人，其中登记能读者 26,569,585 人。城市和县内其余地区分列，与地域合计重叠。另列 6 为航行中及在布哈拉、希瓦、芬兰的特殊统计组，不能作当地总人口或补入帝国总数。因大区跨越许多既有省县账且部分省已有直接识字资料，这些观测未进入开局边际。

## 毛里求斯

总登记官兼普查专员 G. A. L. Banbury 的 [《Census of Mauritius and its Dependencies taken on the 1st April 1901》](https://statsmauritius.govmu.org/Documents/Census_and_Surveys/Archive%20Census/1POPULATION%20CENSUS/REPT_0395_0001.pdf) 于 1902 年刊行。附表 2 第 61 页列本岛九区，男 199,552 人、女 171,471 人。已计糖园，不含军营、船员与另列属岛。原 1891–1901 年区级人口插值保留不变。罗德里格斯岛未套用本岛资料。

v46 分区年龄与性别取附表 7 第 103–111 页的原年龄档，按明列的不足一岁、1–5 岁、6–10 岁等分至 96–99 岁、100 岁和超过 100 岁。未报另列。正文第 98 段的档界写法不够明确，未据其移动年龄。第 103、107、108、111 页的合计栏表头与分项相反，按各分项和第 115 页男、女合计确定次序。弗拉克区第 106 页 66–70 岁男小计 315 人与全区合计有差，采用第 114 页同区同档汇总重列的 51、14、280 人合计 345 人。Rivière du Rempart 区第 105 页女性各档共 11,959 人，比第 61、115 页 12,019 人少 60 人。未将差额塞进具体年龄，列入年龄未定，并与原有未报女性 2 人在来源说明中区分。开局按区使用 1901 年比例，时差约十五个月。

[九区社会分布](../data/staging/historical_1900/population/mauritius_1901_social.tsv) 中宗教据附表 8 第 116–124 页。原表分别列未定派别的基督徒与未定派别的新教徒。其余未单列的少量信仰回应并在其他，保留各区原次序的加数，其中包括无神论和自由思想。未报 252 人另列。区表帕西人合计 53 人、锡克教 28 人，与第 125 页全岛汇总的 50 人、31 人有出入。按各自区表登记，不指定冲突落在哪个区。原人数只由表中数值列读取，正式社会分布按各区开局人口以最大余数法单独折算。

## 瑞士常住人口与家庭

[各州和半州的人口、家庭和宗教](../data/staging/historical_1900/population/swiss_residents_1900.tsv) 见联邦统计局 [《Statistisches Jahrbuch der Schweiz 1903》](https://istmat.org/files/uploads/53022/statistisches_jahrbuch_der_schweiz_1903.pdf) 第二章表 1 第 6–7 页。第 2 栏为 728,929 户，第 3 栏在场 3,325,023 人，第 4 栏常住 3,315,443 人。第 10 栏外籍常住居民 383,424 人，与第 15 栏国外出生的 309,127 人不可互代。第 12–15 栏的出生地在居住公社、同州其他公社、外州、国外四选一，不能直接用作当期迁移人数。

第 16–19 栏为常住居民的宗教，按原分类取新教、天主教、犹太教。其他与不详 7,358 人合列，保持未分配。各州按本州比例和整数最大余数法折算至 1900 年元旦。沿用当时区划和原来独立的母语分布，不将户数读为住户成员人数。苏黎世市包含在这里的州表中，与职业表口径不同。

## 政体、政府驻地与旗制资料

[政制与实控](../data/staging/historical_1900/geography/governments.tsv)、[驻地](../data/staging/historical_1900/geography/administrative_seats.tsv)、[旗制](../data/staging/historical_1900/geography/flags.tsv) 的多条来源和定位按竖线顺次对应。史料称谓允许采用当时的外文名称或文献转写，不替换正式键。驻地按实际职能记，区分宫室、行政机关、法定首都、季节中心、殖民或保护当局在外地的办公地。旗制只记文字事实，国色不能推导上下次序，亲王旗、王室旗、军舰旗、商船旗不能互换。所有原旗键只作交叉引用，未改美术与装载。

- [《Almanach de Gotha》1900 年版](https://archive.org/details/almanachdegotha00unse_81) 用其 Annuaire diplomatique 分国条目。部分年代和数量在扫描转录中有缺字，凡涉及法律时点优先按法令或条约。法国佩皮尼昂大学 Digithèque MJP 收录法文和译文文本，导言中的事后叙述区别于条款本身。1911 年版《Encyclopædia Britannica》为稍后资料，使用明确可回溯的地名与地理关系。
- 1900 年不丹的名义双元政制和通萨本洛的实权分别见美国国会图书馆 [Nepal and Bhutan: Country Studies](https://tile.loc.gov/storage-services/master/frd/frdcstdy/ne/nepalbhutancount00sava/nepalbhutancount00sava_djvu.txt) 第 257、261–262 页。John Claude White 的 [Sikhim & Bhutan (1909)](https://archive.org/details/cu31924024155206) 第 220、226–227 页提及夏都及 1907 年 12 月 17 日于普纳卡的世袭君主即位文件。英文文献亦可泛称 kingdom。开局显示名采用“不丹”，保留原名索引、领土、独立政府和廷布挂接点，未将世袭国王提前到任或将廷布说成全年唯一驻地。
- 美国国会图书馆 [Indian Ocean: Five Island Countries](https://archive.org/details/indianoceanfivei00metz) 第 259 页明确载马尔代夫 1887 年保护关系、苏丹内治和英国对外务及防务的影响。1900 年英国殖民部名录的锡兰条与法文年鉴第 884 页提供同期交叉参照。沿用正式数据已有的受保护类别与原英国联系，避免将马累作为锡兰地方行政中心。协议签署日与各方生效日仍应核对原件。
- 萨摩亚王位的暂停见 [三国委员会 1899 年 6 月 10 日公告](https://history.state.gov/historicaldocuments/frus1899/d616)，离任后移交领事的权力见[美国委员 8 月 7 日报告](https://history.state.gov/historicaldocuments/frus1899/d620)第 659–660 页。[《美国法律大全》第 31 卷第 1878–1879 页](https://www.govinfo.gov/content/pkg/STATUTE-31/pdf/STATUTE-31-Pg1878.pdf)载 1899 年 12 月 2 日华盛顿公约。第 IV 条规定互换批准书后立即生效，即 1900 年 2 月 16 日。第 II 条处置三国之间的权利主张。图图伊拉与马努阿本地的让与及美方事后确认另见 [48 USC §1661](https://www.law.cornell.edu/uscode/text/48/1661)，两者在本时点均未发生。
- 波斯湾条约以英印外务部门编订的 [C. U. Aitchison, A Collection of Treaties, Engagements and Sanads, XII](https://archive.org/details/in.ernet.dli.2015.206817)（加尔各答，1909 年）第二、三部为准。第 XLIX 号附注逐个明确了 1892 年 3 月六份同式协议的日期。1902 年禁运军火协议上的五方，以及后来的七个成员，都不适宜直接替代元旦六方。巴林、科威特与马斯喀特各有自己的条款，外交通信、接纳外国代表、让地限制与领土主权分别记录。
- [J. G. Lorimer, Gazetteer of the Persian Gulf, ’Oman, and Central Arabia, I, Part I](https://archive.org/details/in.ernet.dli.2015.206962)（1915 年）按政治史章节和附录追溯更替时点。[第二卷地志](https://archive.org/details/in.ernet.dli.2015.206964)（1908 年）的地名异写、驻地与当时机构需对读，尤其哈伊马角由沙迦派官驻守的情形发生在重新合并之后。[S. M. Zwemer, Arabia: The Cradle of Islam](https://www.gutenberg.org/cache/epub/63928/pg63928-images.html)（1900 年）序称 1899 年夏在巴林定稿，用于对读地名、实地见闻与六方名录，未采用作者对地方治理的价值判断。

## 英属印度、土邦与边区

英国印度事务部编 [The India List and India Office List 1900](https://archive.org/details/indiaofficelist1900) 第 335–339 页区分总督会同参事会直接监督和地方政府转管的土邦。此处的“转管”指通过省级机构办理政治事务。各邦的自治权、世袭条件、驻扎官与例外的英方代管须另依条约、授权状和实际执行记载判断。第 149–150 页同时列土邦首领、贵族和亚丁周边首领，不能将所有头衔视为独立国家。“通常礼炮”“个人礼炮”“本境礼炮”分别记录身份、当事人或适用地点的待遇，不相加，也不代表军备数量。例见迈索尔君主、王太后摄政的不同待遇。官员表部分职位按实授而非临时代理列名，序言注明收入与编制筛选。

[土邦与管辖](../data/staging/historical_1900/geography/india_princely_relations.tsv) 以现有任务为线索对照 70 处土邦或小辖地，保留礼遇名录与分省说明的拼写差异。Nawanagar 和官表的 Navanagar 共用 `gap:navanagar`。同期另设行政官的纳瓦纳加尔、博尔本德尔没有仅凭头衔推定君主已亲政。其他未列实际行政的留空。布告中的地名等英文拼写用于查书，中文名仅用于研究名录。没有收齐所有小邦、封邑和同名飞地。曼尼普尔的名义君主、英方监督以及阿杰梅尔求学时段见 [Aitchison, Treaties, Engagements and Sanads, II](https://archive.org/details/in.ernet.dli.2015.123757)，第 263–264、269–270 页。锡金的保护条约及议事会情况见同卷第 317、331–332 页。条约签署日与换约日单列，未据法理条款推断各地日常行政一律由英方直接办理。

[年鉴人口与领土面积](../data/staging/historical_1900/population/india_princely_returns.tsv) 原录 65 处，保留年鉴的早年值、估计与缺年。年鉴既有主邦数量与表内列数不同的情况，中印度署正文说六个，表仍列达蒂亚与奥尔恰两项，也有略去小邦的情况。孟买、旁遮普等条目的小计不能用所选主邦之和代替。海得拉巴拨由英国管理的贝拉尔另有地方官和收支安排。缅甸第 334 页面积不含掸邦，第 339 页指世袭土司受缅甸副督管理，不能把 1890–1891 年估计人口额外加给原有可比普查分区。

### 拉杰普塔纳

- [《Imperial Gazetteer of India, Provincial Series, Rajputana》](https://archive.org/details/dli.ministry.08251)（加尔各答，1908 年）第 25–28 页载 18 个邦及两个更小的辖地。[1901 年分区](../data/staging/historical_1900/population/rajputana_1901.tsv) 与 [城镇](../data/staging/historical_1900/population/rajputana_towns_1901.tsv) 都在现有 `raj_rajputana_agency` 统计范围内，直属英方的阿杰梅尔梅尔瓦拉另计。1891 年 12,220,343 人包括若干部落人口的粗估，1901 年 9,723,301 人中有 11,407 人居于瓜廖尔和印多尔在梅瓦尔的飞地。两期都排除托恩克在中印度的三个区。桑巴尔镇由斋浦尔和焦特布尔共管，只计一次。[社会统计](../data/staging/historical_1900/population/rajputana_social.tsv) 区分居住人口与有人居住的房屋，部分宗教项没有列全，未补造尾差。
- [Aitchison 第三卷](https://archive.org/details/india.history.resource.84884) 第 362、366 页和第 CLXI 号授权状及附表一（第 402–404 页）给出科塔收回旧域和新贾拉瓦尔取得治权的日期、权限和村界。地方志第 395–397 页区分 Jhalrapatan Chhaoni 的官署、王宫和 Patan 的商业职能。两处同名地分列，坐标只存资料，未改地图。
- [新旧界对读](../data/staging/historical_1900/population/kotah_jhalawar_boundaries.tsv) 中，1891 年两邦合计 869,868 人，按新界回算仍合计相同，但地方志第 28 页明确质疑新贾拉瓦尔的 151,097 人。1899–1900 年饥荒、后续疾病和死亡漏报均影响解释。第 372、391 页的[分区人口和读写](../data/staging/historical_1900/population/kotah_jhalawar_subdivisions.tsv) 保留科塔原表两个合列栏，未给各小辖地平均分配。1900 年登记出生和死亡是当年的流量，不追溯到元旦存量。未重分现有全署官方统计和经济人口。

## 西非内陆与英国保护地

[英国殖民部名录 1900 年版](https://archive.org/details/colonial-office-list-1900/)第 194–198、230 页和[次年版](https://archive.org/details/ldpd_11897910_001)北、南尼日利亚条目均将两地列作保护地。1899 年末枢密令与 1900 年 1 月 1 日皇家尼日尔公司移交行政权分开记载。南部并入原尼日尔海岸保护地行政体系，拉各斯仍分立。两地的正式数据只修正保护关系和政体分类。原范围记录起期表述地图资料的时间窗，不用作设立日期。英方行政编制不能证明任命、到任或实控全境。

[Flora Shaw, A Tropical Dependency](https://archive.org/details/tropicaldependen00luga) 第 417–422 页记洛科贾的交接仪式和升旗，另列杰巴为临时总部。[Mockler-Ferryman, British Nigeria](https://archive.org/details/britishnigeriage00mockrich) 第 128–129 页则视洛科贾为总部。两处职能均收入驻地表，正式地点键保留 `place:lokoja`。同书第 156–157、173–179 页区分索科托的宗教地位、武尔诺的宫廷，以及甘杜和各属邦。结合后续行政史，[索科托及相关辖地](../data/staging/historical_1900/geography/sokoto_affiliations.tsv) 记录 18 组贡属或宗主主张，标出地方控制已转移或争议未决的例子。关联英国保护地指英方主张的交叠范围。跨境的贡属关系不依殖民地界裁切，也不能将辖民重复计入人口。

### 英属西非沿海、内陆权力和邻期普查

冈比亚和拉各斯两项正式名称采用同期机关对合并辖地的称法，现有键及地理范围不变。前者见 Cd. 2660 第 139 页总注及《殖民部名录 1900 年版》第 107–108 页。后者见 [Ordinances and Orders and Rules Thereunder in Force in the Colony of Lagos on April 30th, 1901, II](https://archive.org/details/ordinancesandor00speegoog) 中 1897 年测量条例第 781 页附表 C。第 641–646 页适用令和第 1082–1089、1091–1093 页的条约同时说明殖民范围与内陆管辖并不一致。

- 埃格巴守约时获承认独立。1899 年 2 月 21 日铁路协议与 8 月 23 日适用令限定了线路用地和相关司法权限。拉各斯一侧仅因铁路取得的权利不能推广到整个埃格巴。
- 1893 年 2 月 3 日奥约条约和 8 月 15 日伊巴丹协议分别列出阿拉芬的权威、对外权限和伊巴丹掌管的地方内政。伊巴丹与奥约在英国人口表中合列，不能按各自名义疆域重复分派。
- 塞拉利昂的内陆保护地和沿海殖民地在两期名录分列。后出 [Hertslet, The Map of Africa by Treaty, 第三版第一卷](https://archive.org/details/mapofafricabytr01hert) 第 21、56 页有合称及法令说明，暂未核得 1900 年当地机构的正式合称。该卷第 77–78 页所述阿散蒂和黄金海岸北地在 1901 年另有枢密令，不据此回填 1900 年状态。曼普鲁西君主迁驻纳莱里古与英方在甘巴加活动分见 [1899 年北地报告](https://archive.org/details/northern-territories-gold-coast-1899) 第 13–15 页。
- [Hertslet 第三卷第 277 号](https://archive.org/details/mapofafricabytre03hert) 第 919–920 页，1899 年 11 月 14 日英德协约第八条定换约即生效，实际为 1900 年 2 月 16 日。第五条另需联合勘界，第七条关于桑给巴尔的治外法权还须其他国家相应特权废除。编者注提及 1904 年北纬九度以北界线换文及 1907 年德国令。条文有关太平洋部分在该书省略，不能据非洲条款推断太平洋交接。

[分区及城镇人口](../data/staging/historical_1900/population/west_africa_returns.tsv) 以 Cd. 2660 第 71 页的日期表和第 139–145 页的分地表为据。按范围键与观测时点合看。日期缺月日则只列统计年，空白不是零。地点键只关联史实所在市镇，原表分区并非今天市界。上层合计、替代估值、子级和市镇不能放在一起求和。

| 范围 | 1901 年报数与统计局限 | 开局处理 |
|---|---|---|
| 冈比亚 | 殖民地 13,456，保护地 76,948。原书认为普查不确，另列 1903 年全域官估 163,718。 | 并存，未选定一种重置人口。 |
| 塞拉利昂 | 殖民地 76,655，1891 年与本次辖地有别。保护地 949,827 为行政估报，五区中两区连房数也未报。 | 不能用沿海男女结构补内陆。 |
| 黄金海岸 | 殖民地单列 895,350，另含阿散蒂和北地的分区合计 1,338,433，补估漏报 148,000 后为 1,486,433。1891 年北地只报阿塔布布。 | 两期基数不同。第 144 页 1891 年校正合计 1,473,559 与 1900 年名录所报 1,473,882 有异，保留本表版本。 |
| 拉各斯 | 两处实查按男女合计 41,847。其余估报合入为 1,388,847，编者认为偏高，脚注另估 125 万。1891 年镇港原报总计与男女和差 30。 | 未把联合统计强加给原面积分配的尼日利亚经济根。 |

上述比较都没有变更人口运行版、地理面积和经济重分配。黄金海岸城镇表的欧洲居民已计入原表总人口。阿帕姆合计末位在扫描件不清，取男女和并单独注明。

## 西太平洋分期交接

[太平洋沿革](../data/staging/historical_1900/geography/pacific_transfers.tsv) 以名录中的地区为索引。同一条约对多处岛群的效力可有差别。所有 1900 年 1 月 1 日之后的条目只说明后续变化。条约的签署、换约、在当地公布、实际接管和立法机关事后确认各用本身日期。

- [Die deutsche Kolonial-Gesetzgebung, IV](https://archive.org/details/bub_gb_Zc4BAAAAYAAJ_2/page/130) 第 129–132 页载英德双语协约及附声明。第 130 页英文两处作东经 171 度，1900 年英国名录亦然。1899 年 12 月 2 日签订的三国华盛顿公约第 II 条和德方接收公告均依**西经** 171 度分列。按文件本身记录异文，不用前者作岛群边界。两份公约均于 1900 年 2 月 16 日换约生效。英德协约第 III、IV 条另有领事和劳工招募安排。
- [德国《帝国法律公报》1900 年卷](https://de.wikisource.org/wiki/Deutsches_Reichsgesetzblatt_1900) 第 37、39、135–138、849 页。德皇 2 月 17 日签署的公告于 3 月 1 日在萨摩亚西部宣读。德国 9 月 25 日第 2719 号公告指东部岛屿于 4 月 17 日转归美国，从该日起停止领事裁判。美方的行政命令和各岛让与不能以德国认定日期代替。
- [图图伊拉与奥努乌文书](https://asbar.org/historical-documents/cession-of-tutuila-and-aunuu/) 序言引 4 月 2 日先行授予，署日为 4 月 17 日。[马努阿文书](https://asbar.org/historical-documents/cession-of-manua-islands/) 记 1900 年 6 月 15 日升旗，1904 年 7 月 14 日署，附 7 月 16 日法庭证明。[Watson](https://archive.org/details/historyofsamoa00wats) 第 130 页另作 7 月 15 日。[美国国会 1929 年 2 月 20 日联合决议](https://www.govinfo.gov/content/pkg/STATUTE-45/pdf/STATUTE-45-Pg1253.pdf) 第 281 章则按 1900 年 4 月 10 日和 1904 年 7 月 16 日追认。各自保留。
- 英属所罗门统一为保护地关系。英国名录的 1893 年起始不能外推至每个岛。见 [澳大利亚国立大学出版社第六章](https://press-files.anu.edu.au/downloads/press/p298111/pdf/ch063.pdf) 第 169 页和[第七章](https://press-files.anu.edu.au/downloads/press/p298111/pdf/ch073.pdf) 第 197–198、201–202 页。1898–1899 年扩围、英德协约分配及其后宣告不同步。原地图时间窗和图拉吉地点键没有改变。
- [汤加法律汇编](https://archive.org/details/lawgovernmentto00britgoog) 附录条约第 VII、VIII 条规定 1900 年 5 月 18 日签署即生效，但须在一年内批准。书载 1901 年 2 月 16 日批准。另参 [1900 年新西兰访团记载](https://archive.org/details/righthonrjseddon00well) 第 16–17 页及 [Basil Thomson, Savage Island](https://archive.org/details/savageislandacco00thomrich) 第 215–216 页。原有条约中的涉英司法条款和 1900 年新保护条约分别处理。
- [岛群人口及登记摘要](../data/staging/historical_1900/population/pacific_local_reports.tsv) 以同期官书和出访者所见为限。汤加传教统计合报 19,968 人，见 Thomson 第 179 页脚注。作者对所见出生死亡登记持疑。纽埃第 136 页引用附录的分项没有找到，暂按文中所列。新赫布里底的两个估值来源分歧很大。既有[1901 年英国汇编](../data/staging/historical_1900/population/western_pacific_estimates.tsv)另列。不同的调查范围与人口分类均未直接换算成开局值。
- 同上德国殖民法规卷 IV 第 41、79、80、83、87、119 项及[卷 V](https://archive.org/details/diedeutschekolo03germgoog)第 2 项，分别记原公司辖地接管与西班牙让与诸岛的分区。1899 年 10 月 17 日总督令签于波纳佩，11 月 4 日令签于雅浦。三次升旗仪式的日期暂据德、西语二手记载。1899 年《帝国法律公报》第 542 页第 2 条明定 1900 年元旦开始适用婚姻、身份登记规定，但排除了原住民。前一条的领事裁判法须再等一年。[卷 II](https://archive.org/details/diedeutschekolo01germgoog)第 38、80、145 页分别列马绍尔当地船只的帝国旗许可、马绍尔旗作船舶国旗的禁令及实施细则，不能代替陆上旗制。
- [Report on the Island of Guam](https://archive.org/details/reportonislandof00whee) 第 8–9、34、38–41、46–47 页，约瑟夫·惠勒于 1900 年 2 月访问，附列海军总督公告和命令。全岛约 9,000 人，六聚落约数合计 8,750 人，差额不能直接归作乡村居民。1900 年 1 月 1 日签署的禁奴及禁止债役公告至 2 月 22 日才生效。
- [Kurt Hassert, Die neuen deutschen Erwerbungen in der Südsee](https://archive.org/details/dieneuendeutsch00hassgoog) 1903 年出版，序作于 1902 年。第 19、22 页马里亚纳统计明确排除关岛。第 62、66 页所引帕劳人口系 1902 年数字，加罗林群岛的三个估数口径各异。以上均作邻期资料。

## 开局政治横向对照

[政体、驻地和旗制](../data/staging/historical_1900/geography/political_review.tsv) 以开局政体、后出快照与另列地图管辖项为范围。逐行说明史料层级，旗键只用于定位既有条目。政府驻地、法定首都、战时临时机关可能分处不同地点。另表的港口、市镇或地方机关不能直接替换在其他数据中已有固定身份的地点。

[1900 年英国殖民部名录](https://archive.org/details/colonial-office-list-1900/)引言第 xxiii 页列 11 个有选举议会和责任政府的单位。书中另附的条例第 333 页分类已由当年编者明示部分过时，故以引言和各地专章为据。纽芬兰专章 Constitution 明说 1855 年实行责任政府。沿用其余九个自治殖民地的属地字段，保留英国控制方、殖民地名义和原地点。加拿大的自治领身份另列。名录引言及各地专章中的议会和职位在年中可能变动，不能逐项作为元旦点名册。

同书第 365 页第 432 条分场合规定总督府、乘船总督、武装与非武装政府船、商船悬旗。一般规则须与[1894 年《商船法》第 73 条](https://www.legislation.gov.uk/ukpga/1894/60/section/73/enacted)明列的特许例外对读。殖民地徽章出现在船旗上，不能据以认定它同样用于总督府。

### 重新生成时可能覆盖的更正

本批只改数据。现有 `tools/historical_data/build_1900_entity_registry.py` 对有控制方的领土先给通用属地分类，再按代码单列少数例外，其中 gw21 明写直辖殖民地。按旧规则从原快照重制时，可能覆盖纽芬兰、东南亚和非洲等地的行政关系更正及历史地名。[开局更正对照表](../data/staging/historical_1900/geography/opening_names_and_relations.tsv)附原字段、来源及修正理由。后续重制时应保留这些史实差异，也要注意原始地名、现用中文名和驻地索引分别存放。没有修改生成器、旗帜美术或地图程序。

英属洪都拉斯的立法局属英王委任的一类，但英王未保留枢密令一般立法权。与锡兰、斐济、特立尼达和多巴哥、英属新几内亚的保留立法权分别记在政治对照表。英属新几内亚的章名用 Possession，Mode of Government 明说实行直辖殖民地宪制，另记昆士兰代表三出资殖民地参与监督。向风三岛共用总督，各自保留立法、收入和关税。背风群岛有联邦立法机构，但联邦章仍引 1882 年的选举条文，安提瓜和多米尼克地方章记有 1898 年废除原局改为委任制的法案。未将地方的委任直接推广到所有联邦席位。

[岛屿分期回报](../data/staging/historical_1900/population/island_returns.tsv)保留大开曼 1891 年普查人口及另两岛年份不明的点计。1899 年 1 月 1 日多巴哥改为联合殖民地之一区，不再沿用此前财政独立的范围。罗图马属斐济，所报 1891 年宗教比例为概数。各地的分期回报不重复加到后续普查总人口。

### 非洲属地的法令日期与统计边界

[罗得西亚三地时点](../data/staging/historical_1900/geography/rhodesia_administration.tsv)分列英王签令、指定公报、先行生效的事项和其余条款。南部 1898 年令据 Hertslet 条约集于 11 月 25 日生效，汇编注引的 1899 年第 81 号修正令尚待读到原件。巴罗策兰与西北部的命令虽于 1899 年 11 月 28 日签署，指定公报在次年 9 月 15 日才刊载。东北部到 1900 年 1 月 29 日才签令，且大部分条款尚需等公报公布满一个月。三地元旦的公司及在地权力另见[政治对照](../data/staging/historical_1900/geography/political_review.tsv)，不能由三条稍晚的地图起期反推。南部后出快照的首府在原地修正为索尔兹伯里。东北和西北的驻地迁移、同名堡站及王廷另见[驻地与关系候选](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)，保留原点位。

毛里求斯的罗德里格斯岛由裁判官依总督指示行政。塞舌尔财政自 1872 年分列，1897 年制诰规定毛里求斯总督不在时由行政长官行使总督权限，但开局仍为属地。1901 年制诰只据前言追溯旧制。阿米兰特、阿尔达布拉与科斯莫莱多随塞舌尔列，查戈斯及迪戈加西亚另列。产油群岛是经济地理用语，重复列举的岛屿不能再计一次。[塞舌尔受助学校](../data/staging/historical_1900/population/seychelles_education.tsv)只及受资助的教派学校。政府另有非教派学校，不能由此推全岛入学或识字率。

### 毛里求斯《蓝皮书》各表的统计日

[1899 年卷 Q1](https://archive.org/details/blue-book-mauritius-1899/page/n306/mode/1up)为[本岛九区年末估计](../data/staging/historical_1900/population/mauritius_districts_1899.tsv)，[Q3 婚姻与生命统计](../data/staging/historical_1900/population/mauritius_vital_1899.tsv)所列率则以 1899 年 1 月 1 日人口为分母。两个表的一般人口、印度人口分别对应 General Population、Indian Population，沿用登记分组，不推断国籍、母语、出生地或宗教。年末约 379,659 人，年内登记出生 13,889 人、死亡 13,222 人，另列 1,044 例死产。印本 Pamplemousses 男性合计 20,154 人与两个分项之和相差 360 人，保留原数。没有用属岛人口、年末估计或自然增长反推开局经济人口总额。

[Q2 职业](../data/staging/historical_1900/population/mauritius_occupations_1891.tsv)来自 1891 年 4 月 6 日普查。三组为 General Population、Indo-Mauritians 和 Other Indians。含未定及非生产类，不能将六类总和视为劳动力。[R1 杂项回报](../data/staging/historical_1900/population/mauritius_social_returns_1899.tsv)中的移出栏明确记往印度 746 人。农业雇用儿童 2,180 人，原表未给年龄界限。原计 70,393 的救济汇总包括 54,727 次门诊申请，不能从中推出贫困人口或患病人数。

### 驻地名称与地点身份

同一地点可由不同表用不同拼法指代。例如冈比亚首府和港口的历史显示名为巴瑟斯特（Bathurst），交通资料仍用 Banjul。宿主的 `transport/historical.rs` 第 361、412、633 行由 `political_units_1900.json` 的 `capital.name` 派生交通节点。改动原文可能切断港口连接，或把以前分立的同名节点合在一起。`display_names.rs` 第 157、225 行允许按政体键读取 `display_names_zh.json` 中的 `entities.capitals.*.name_en` 覆盖显示，并从原文派生别名。因此 411、420、541、562、文莱、850、912 及后出 552 的历史英文用显示字段，保留原文字段作技术引用。圣彼得堡两种拼法在两个读取位置均归并为 `st_petersburg`，原文字段可直接使用开局城名。开局城市表按 `id` 合并已有地点，有 `city_id` 的中文由原城市译名表提供。所有同址更正保留城市键与坐标。未接入这套翻译的原始字段或读取处仍可能使用旧的技术拼写。

### 南非高级专员辖境与战时驻地

[巴苏陀兰、贝专纳兰与斯威士兰](../data/staging/historical_1900/geography/political_review.tsv)的英文显示分别使用 Basutoland、Bechuanaland Protectorate、Swaziland，保留地理来源中的现代索引。贝专纳兰保护地的中文全名及简称消除与南部旧殖民地的歧义。三地的转交、撤员与实权记录在[驻地表](../data/staging/historical_1900/geography/administrative_seats.tsv)。

- [巴苏陀兰地方年报 1938 年版](https://archive.org/details/b31410030)第 3–4 页引 1868 年 3 月 12 日公告，明确英国领土与英国臣民身份。1871 年合入开普，1883 年开普脱离法第 3 条以公布批准为生效条件。1884 年 2 月 2 日枢密令经 3 月 18 日第 75A 号公告施行，恢复英王通过南非高级专员的直接管辖。参看 [Hertslet I 第 20 号](https://archive.org/details/mapofafricabytr01hert)第 184–186 页。1900 年[殖民部名录](https://archive.org/details/colonial-office-list-1900/)第 217 页和[次年版](https://archive.org/details/ldpd_11897910_001)第 261 页将政府着手直辖写在 3 月 13 日，保留异文。1900 年开普章 n124 的 independent colony 说明与开普分立。引言第 xxiii 页 1b 指无立法局且英王未保留一般枢密令立法权，专题载高级专员以公告立法。所查法令未直接给出 Crown Colony 称谓，正式关系使用既有一般属地类别。首领与酋长法庭及马塞卢驻地另见 [Minnie Martin 1903](https://archive.org/details/basutolanditsleg00martrich)第 66–68 页。
- 南部英属贝专纳兰并入开普的总督公告日期取 Hertslet I 第 179 页和名录开普章的 1895 年 11 月 16 日。名录保护地章作 15 日。保护地北区与南区均在该旧殖民地之外。马弗京围城中的[当地报纸](https://archive.org/details/mafekingmail00mafe)第 36 号登载简易法庭通知，驻地专员古尔德亚当斯参与当地事务。第 42 号于 1900 年元旦发行。1901 年名录第 263–264 页把驻地、军队指挥与解围分别记载。普卢默于一月初率部到帕拉派，不能断定元旦已到，也不能据军事调动迁移整个行政机关。哈博罗内的原地图挂接关系未改。
- [Hertslet I 第 32 号](https://archive.org/details/mapofafricabytr01hert)第 255–260 页，1894 年 12 月 10 日签署的协约第 II 条保留斯威士兰领土与本地习惯。南非共和国议会 1895 年 2 月 13 日批准。[Gillis](https://sahistory.org.za/sites/default/files/archive-files/d._hugh_gillis_the_kingdom_of_swaziland_studiesbook4you.pdf)第 110–116、186 页，章 11 注 9 引 1899 年 10 月 9 日茹贝尔致布努函 CO 879/57/573 no.59 enc.6，战时权力交还当地；克罗赫与英国领事斯穆茨均已撤离。[王太后传记](https://en.wikipedia.org/wiki/Labotsibeni_Mdluli)载布努卒于 12 月 10 日，Gillis 章 10 注 30 转引摄政与议事会 1900 年 1 月 24 日通知 CO 879/64/634 no.439 enc.1，作 12 月 11 日。不据撤员推定条约已经废止，也不将后来战火毁镇提前至开局。

### 巴苏陀兰普查分册和宗教

[两期年龄、房屋及邻近地区估数](../data/staging/historical_1900/population/high_commission_returns.tsv)保留历史分类。Cd. 2660 第 160 页表 1–2 的 1904 年 4 月 18 日普查共 348,848 人，男 163,873，女 184,975。分龄仅列 347,731 人。第一档未满 15 岁，第二档原文 over 15，两档穷尽整栏，按 15 岁及以上解释。其余两栏男 657、女 460 有性别无年龄。v46 年龄表保留这六格的普查人数，重分时按实际居民余额乘原比例。1891 年原报的住宅与年龄只供对照。马塞卢镇 862 人见两版名录，未见统计日期，不替换同名区或市镇人口。

[宗教分项](../data/staging/historical_1900/population/british_census_social.tsv)取第 161 页表 4 的人数，不取教会学童数。巴黎福音传教会、圣公会、天主教分别为 40,956、3,383、5,701 人。参见 Martin 第 68–69 页、[传教会史](https://archive.org/details/historyofbasutol00unse)第 22–23 页和[学校调查](https://archive.org/details/reportoneducati00sarggoog)第 143 页和第 166 页第 LII 节。科洛的[复临教会史](https://encyclopedia.adventist.org/article?id=6DCS)记 1899 年设站，1901 年 8 月 17 日才有该站第一次洗礼。[非洲卫理公会史](https://www.ame-church.com/our-church/our-history/)只证实 1896 年进入南非。上述两项顺次为 40 人和 798 人，留在[普查原表](../data/staging/historical_1900/population/basutoland_schools.tsv)。另有 297,970 人确实未报。未分配合计 298,808，按开局历史根 305,255 人折算为 261,468 人，已选三类依次 35,838、2,960、4,989。经济根仍为 219,865 人，宿主会另行重标。战后登记比例是近年参照，无法反映战时迁移和改宗。

## 法属西非的元旦改组与城镇口径

[总督府行政沿革](https://archive.org/details/lehautsngaletni00afrigoog) 91–93 页把 1899 年 10 月 17 日法令的实施日定为 1900 年 1 月 1 日。[法语沿革](https://fr.wikipedia.org/wiki/Afrique-Occidentale_fran%C3%A7aise)另列 Say 的四乡，先保留官书层级。[转隶表](../data/staging/historical_1900/geography/west_africa_transfers.tsv)以开局图幅作检索入口，行政所属另列。旧法属苏丹 11 个民政区与两个军管区的 13 个单位附属塞内加尔，款项另由卡伊管理。军务仍直隶总督。划归几内亚、象牙海岸及达荷美的各地纳入各殖民地预算。第三军管区在 1900 年 12 月才设。

[戈达年鉴](https://archive.org/details/almanachdegotha00unse_81) 780–781 页列总督驻圣路易，兼任塞内加尔总督。[Petit 主编第一卷](https://archive.org/details/lescoloniesfranc01peti) 608–610、633–636 页列圣路易和达喀尔为两个完整市镇。圣路易现挂 430，433 的达喀尔仍是另一地点。保留城市键和运输绑定，双重治所关系见[政体记录](../data/staging/historical_1900/geography/political_review.tsv)。同卷 720 页注 2 区分象牙海岸总督 11 月 25 日迁署及 12 月 1 日地方命令，开局仍用大巴萨姆。

[分地人口](../data/staging/historical_1900/population/french_west_africa_returns.tsv)保留原书的调查日与刊载口径。[Brunet、Giethlen 1900 年博览会卷](https://archive.org/details/dahomeyetdpenda01gietgoog) 44–47 页把王国及属地 13 万与波多诺伏市 5 万分开。取同期市区约数写入既有地点 `place:porto_novo` 的 `population`，只供城市人口字段使用。Petit 卷末注 1 转录 1899 年 10 至 50 岁普查，本市 16,229 已在全圈 76,786 内。卷一 640、642 页所列廷巴克图约 8,000 至 9,000，另引 1898 年固定 5,000 及流动 4,000。科纳克里全城 14,350 包括流动人口，分项少 6 人。未据此反推开局常住人口或改写法属西非合并根及其面积分配。

## 古巴和波多黎各的 1899 年普查

[巴黎和约](https://avalon.law.yale.edu/19th_century/sp1898.asp)第一条为西班牙放弃古巴主权主张和美军占领，第二条为西班牙让与波多黎各。波多黎各当时由军事总督管理，1900 年 5 月 1 日转入民政。保留其属地关系，见[管辖对照](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)。同期美国英文官书用 Porto Rico，联邦 1932 年更名决议见[47 Stat. 158](https://www.govinfo.gov/content/pkg/STATUTE-47/pdf/STATUTE-47-Pg158.pdf)。

[古巴卷](https://archive.org/details/reportofcensusof00unit)的 1899 年 10 月 16 日人口为 1,572,797，[波多黎各卷](https://archive.org/details/reportoncensusof00unitiala)的 11 月 10 日人口为 953,243。两岛仍用既有开局历史控制 1,585,419 和 960,208。波多黎各第 IX 表 174 页的[年龄分性别](../data/staging/historical_1900/population/porto_rico_1899_age.tsv)录入 v46，28 组保留男女观测人数，年龄不详男 63、女 44。旧人口根使用名义年中值，不能据此把普查日期写成年中。古巴沿用已有年龄表。

- [分省部](../data/staging/historical_1900/population/antilles_1899_districts.tsv)和[逐城数](../data/staging/historical_1900/population/antilles_1899_cities.tsv)按两份原报的城镇定义分别整理。古巴第 76 页以千人为界的全岛数 741,273 与分省合计 740,283 不同，第 190 页的哈瓦那和马坦萨斯逐城合计与分省也有异。八千人界则有分城及汇总同据。故两岛城乡分布分别取古巴 16 城 507,831 人和波多黎各 4 城 83,195 人，其他居民包括较小城镇。波多黎各第 43 页和第 IV 表将整个圣胡安市辖区算作一城，正式城市名录取 32,048。庞塞包含港区。哈瓦那 235,981 与原地点一致。
- [四项独立分布](../data/staging/historical_1900/population/antilles_1899_social.tsv)分别将原报各项及余项以整数最大余数法分至开局控制。读写取波多黎各 XVII 和古巴 XIX 直接列报，只读与读写均计识字。未满十岁、其余在校和未报不分配。后两页的读写详表把在校与未报并入能读写，未沿用。年龄表中的 107 和 85 名年龄不详者在读写表的十岁以上口径内不能拆出，不另补年龄。婚姻将自愿同居与已婚分开，未婚包括儿童。职业按五个有酬职业组，无有酬职业者留未分配。调查指示要求十岁以上才问职业，但表中另有未满十岁者，保留出版项，不反推就业率。

## 美国、阿拉斯加区与夏威夷群岛

政治资料见[横查](../data/staging/historical_1900/geography/political_review.tsv)、[称谓](../data/staging/historical_1900/geography/opening_names_and_relations.tsv)和[迁治与交接日期](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)。阿拉斯加区元旦仍治西特卡。六月法律另定朱诺为临时治所，迁移前须备妥场地与建筑。朱诺旧键绑定朱诺港及城镇，继续保留，不能据其显示位置推断当日治所。夏威夷群岛在美国接管后沿用过渡行政，组织领地政府的法令晚于开局。

[1900 年分区](../data/staging/historical_1900/population/alaska_hawaii_1900_districts.tsv)含阿拉斯加两个普查区及夏威夷五个岛或岛组与 24 个下级统计范围。夏威夷当时没有县。科洛阿区取 1910 年第三卷回列的 4,564 人。尼豪、拉奈在两次普查的合报方式不同。未将后设县界倒推至元旦。

[城村](../data/staging/historical_1900/population/us_1900_localities.tsv)录原普查阿拉斯加 78 个未建制聚落，原报只选列部分，空白不表示零。朱诺 1,864、西特卡 1,396 分列，给既有朱诺地点补前者。檀香山与同名区同界，补 39,306 人。华盛顿原值 278,718 与普查名录一致，勿和哥伦比亚特区统计根相加。以上城市采用邻近普查数，均不另改开局控制。

[社会原表](../data/staging/historical_1900/population/alaska_hawaii_1900_social.tsv)所据两地普查基数分别 63,592 和 154,001 人，v46 人口控制仍为 62,288 和 151,193。按既有年龄表的 1900 年 6 月 1 日名义普查日记录。阿拉斯加实际登记跨年，淘金人口流动剧烈。两地十岁及以上有酬职业分别 33,335 和 90,172 人，职业范围外人口不转作失业。职业表的美国军人不外推驻军。家庭与住宅单位分别为户和处，不作人口分布。

1910 年第三卷阿拉斯加表 16、27 和夏威夷表 14、27 分列 1900 年婚姻、读写的男女人数。只用回列的 1900 年栏。原报十岁及以上读写分母 55,981 和 127,768，包含年龄不详者 16,911 和 563 人。照录读写，不分派年龄。文盲分别 23,311 和 42,340 人，按原报书写标准，不能说英语不推为文盲。十五岁及以上婚姻未报 13,150 和 505 人，连同原表范围外人口保留未分配。出生地和英语能力不推作文化或母语。各维独立，含未分配数按最大余数折到开局人口，同余按类别键。

## 菲律宾群岛

1900 年 1 月美国军政府设在马尼拉。美西和约让与线与战时实控不能合并。菲律宾共和国宪法列明共和国及总统权限。1899 年 11 月后政府转移和分散作战，未指定马洛洛斯或后出的帕拉南为元旦治所。两方各自的军旗、国旗与旗帜使用见[政治表](../data/staging/historical_1900/geography/political_review.tsv)和[候选](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)，现有美旗仅识别控制方。英文显示沿用当时官书 Philippine Islands。

[七区及马尼拉](../data/staging/historical_1900/geography/philippines_provinces.tsv)沿原账号对照。1903 年 3 月 2 日普查卷二表 25、40、53 分列[婚姻、读写和有酬职业](../data/staging/historical_1900/population/philippines_1903_returns.tsv)，覆盖主表，西内格罗斯的离婚者一人按注补列。读写以十岁及以上为分母，按原报将只读不写列入文盲。婚姻含儿童，双方自愿同居独列。职业未报与无有酬职业未拆。1899 年以后战争、死亡、迁移和人口登记变化未量化。开局总数和省额均不变。

- [锡基霍尔归属](../data/staging/historical_1900/population/philippines_bohol_comparison.tsv)据省府沿革在 1892 年转入东内格罗斯。1900 年地图册与 1903 年普查均归东内格罗斯，故保和省不取仍含该岛的委员会旧值。保和岛及邻岛有 1901 年第 117 号法第一节承接省域。1903 年全省 269,223 人均有主表，v46 取表 18 二十四组年龄性别及上述三项分布，以其比例折至开局 248,000 人。小岛覆盖和战时变化仍有误差。
- 苏里高仍按原指南主表范围 89,691 人，沿用已有年龄与职业的同一普查对应。以普查主表 99,298 人补婚姻和读写，另报 15,814 人不混入。普查日早于第 787 号法划界。
- [69 个市镇](../data/staging/historical_1900/population/philippines_1903_municipalities.tsv)包含各辖区农村。邦劳岛与同名镇、苏里高省与同名镇分别记载。马尼拉原地点数与 1903 年普查全市相符，未将 1901 年临时市界提前。其余五省另列原报，保留原统计控制与缺省分布。

### 西太平洋的地方政权与分项返回

[殖民部名录](../data/staging/historical_1900/geography/western_pacific_districts.tsv)中，斐济各省实物税经省、区分至村。罗图马七区由驻岛专员另管，地方规章需斐济立法局认可。苏瓦迁治、莱武卡自治及学校管理各有时点。英属新几内亚 1900 年版称四治安区，职表列五项，下一版列六项，未将其拼成同日区表。所罗门保护地以图拉吉为驻员治所，盖佐站在次年名录出现。三地补英文显示。

[城市与分组](../data/staging/historical_1900/population/western_pacific_places.tsv)中，1900 年版第 29 页及 1901 年版政治分区章同文，将莫尔兹比港人口分为约千名当地居民及约四十名欧洲居民，另谈邻地耕作。地点取两组约数之和 1,040，未见确日、市界或独立第二次计数。苏瓦 1891 年的 834 人仅属单一群体且含郊区。1898 和 1899 年末两传教团自报不作普查宗教分布。

斐济普查沿用 1901 年 3 月 31 日普查夜，帝国汇编第 71 页日期为午夜后的 4 月 1 日。[表 1、3–5](../data/staging/historical_1900/population/fiji_rotuma_1901_people.tsv)分列斐济本群岛 117,866、罗图马 2,258。v46 的分母为 120,124，按整组和未分配人数一并折到原控制 120,255。年龄表存原报男女数，读取时按原结构换算。史料分类仅用于对应原表。

- 本群岛两张专表分别有 1,504 和 2,447 人，均为男女全龄。再计罗图马有确龄的两名男性，3,953 人可分 21 档。余 116,171 人保留性别，年龄未分档，含只有人生阶段和只有跨档范围者。
- 婚姻仅报本群岛白人 2,447 人，未婚含儿童。[表 6](../data/staging/historical_1900/population/fiji_rotuma_1901_occupations.tsv)仅列白人，取本群岛 1,161 人及罗图马 10 人的职业。罗图马另列的一名绅士和一名未报者均不分配。其他人口不套用这些比例。

### 德法太平洋辖区和努美阿

[地方名录](../data/staging/historical_1900/geography/oceania_districts.tsv)分列德国总督下的东西两区法官及原西属岛屿驻地。1900 年年鉴将马绍尔的贾卢伊特另列。新喀里多尼亚的五行政区属于 1898 年 4 月 16 日以前的区划。努美阿市博物馆第 93、242 页记改为努美阿及洛亚蒂群岛、东岸和西岸三区，5 月 20 日另定行政官职责。5 月 27 日总议会选区调整分开登记。1904 年再见第四区，未据后期地志假定旧制延续。瓦利斯的行政财务归属与王权并存。塔希提总督监督的各群岛自 1897、1899 年分设，鲁鲁图、里马塔拉的保护关系分别延续至开局后改旗。克利珀顿仲裁书可据以对读 1897 年当地活动、外交争议和后来裁决，未据 1931 年的裁决推算元旦驻员。

[法属太平洋分项](../data/staging/historical_1900/population/french_pacific_returns.tsv)保留两种书的印数。努美阿 1896 年为 6,680 人，1901 年为 8,176 人。1906 年回顾卷第 259 页列法国人 6,465 和外国人 1,711，三项身份中特列自由欧洲人 6,372，Petit 卷二第 730 页注列自由人口 6,472。两书军人、刑事相关人口和总数相同，未将差额分给任何一组。原城市键采用 1901 年的全城人口。各地估数、单一群体、上下级嵌套和同书异说均未回写经济总量。

### 阿拉伯半岛的地方权力和对外关系

[地图管辖补表](../data/world_map/historical/historical_authorities_1900.json)只改身份文字及来源。拉希德酋长国与较广的内志地区分开，卡塔尔与阿勒萨尼家族名分开。两处双称存于[原名表](../data/staging/historical_1900/geography/opening_names_and_relations.tsv)。现有 ID、图形、识别旗及驻地坐标全部保留，未增加模拟国家或经济账户。

- [政治表](../data/staging/historical_1900/geography/political_review.tsv)分别记载利雅得与哈伊勒、卡塔尔家族事务与奥斯曼驻军、科威特月牙旗及 1899 年对英排他协定、巴林地方旗和酋长轮驻。条约关系不能证明当地悬挂英旗。[城市人口估数](../data/staging/historical_1900/population/arabia_gulf_returns.tsv)区分城内、郊区、游牧人口和驻军。哈伊勒和科威特近年估计差距较大，未纳入城市表。
- Aitchison 1933 年第十一卷第 167–170 页两约的第一条分别指索科特拉及所属岛屿、基申及其属地。签约地均为基申。第三条规定自签署日起有效，即 1886 年 4 月 23 日和 1888 年 5 月 2 日。批准日晚于生效日。
- 同卷第 33–34 页及 1909 年第十三卷第 68–69 页对记奎提首领的称号。英印政府 1902 年正式改称 Sultan，亚丁官署此前已停用 Jamadar。Bent 夫妇在 1900 年出版的游记第六章已称穆卡拉的奎提统治者为苏丹，另述海得拉巴军职与家族代理。保留原中文名。[希赫尔堡与穆卡拉商港](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)分列，未因两港职能不同移动地点。1909 年版第 65 页记卡迪里未与英方立约，1918 年双方协定不能回填元旦。

## 亚丁居留地与地方条约

- [地方条约及辖权](../data/staging/historical_1900/geography/aden_local_agreements.tsv)按缔约方与时点分别列出英属印度居留地及周边各部。拉赫季代管苏拜希各部的安排在 1886 年已失效，1899 年出兵的依据只涉及部分地方。达利阿 1880 年道路协议、1888 年通行税安排与 1904 年和约分开。贝汉、上奥拉基、上雅法的后出条约不提前。
- [亚丁 1901 年普查](../data/staging/historical_1900/population/aden_1901_returns.tsv)按孟买省表第 355 行及《印度帝国地志》第五卷第 14 页拆分。亚丁分区 42,738 人和丕林岛 1,236 人共计 43,974 人，能读写者分别 7,752 和 136。省表一全列城镇，表三有 5,459 人未归入聚落规模档，地志另数六处村镇。全体人口和八项宗教分布均含丕林，不含索科特拉。经济表的合并项 `ft_aden_and_socotra` 范围不同，维持原有归账。周边各方估数不加到居留地。

## 锡兰登记、普查和读写

1900 年《锡兰政府公报》第 5,741 号[第一季报告](https://noolaham.net/project/1023/102287/102287.pdf)有两种人口估计。第 9 页[九省和 21 个登记区](../data/staging/historical_1900/population/ceylon_district_registers_1900.tsv)依 1891 年普查和其后出生死亡登记推至元旦，合计 3,196,686。第 1 页按全岛估算到 3 月末为 3,484,035，减季度自然增加 9,484 和移入印度劳工净额 5,327 得元旦 3,469,224。两种元旦估计相差 272,538，维持原全岛控制，未将差额指派给个别登记区。

- [种植园表](../data/staging/historical_1900/population/ceylon_estates_q1_1900.tsv)列八个地区的园区泰米尔人口估计和出生死亡。科伦坡一项只计 Avisawella。[27 座城镇](../data/staging/historical_1900/population/ceylon_town_registers_1900.tsv)及[科伦坡九街区](../data/staging/historical_1900/population/ceylon_colombo_wards_1900.tsv)所报人口基期为 1891 年。表 F 和表 G 的科伦坡人口差一人，医院死亡包括外区病人。1900 年季报登记区与 1901 年普查的 20 个区、112 个首领辖区、12,898 个村镇分别统计。[Denham 1911 年普查回顾](https://archive.org/details/b28069365)第 16 页列尼甘布并入科伦坡及 1909 年奇洛并普塔勒姆，东省总部 1870 年由亭可马里移往拜蒂克洛。
- [1901 年读写表](../data/staging/historical_1900/population/ceylon_literacy_1901.tsv)分列民籍、军人、船上人员及战俘。Denham 第 398–399 页重刊 1901 年二选一问法，须能读且能写任一语言。民籍能读写 773,196，另有军人 2,909、船上 2,468。英语列为其中项。正式 v46 社会分布沿用 3,573,419 人年龄表口径，不含战俘。将各年龄合计的两项比例折到开局人口，不能据此推出成年人识字率。

## 马来亚的驻地、城市及共用人口

[地方名录](../data/staging/historical_1900/geography/malaya_seats_and_districts.tsv)对读 1900 年《东方各埠行名录》、1902 年《马来联邦手册》和 1901 年分区普查。联邦约第 1、3、4、6 条分别说明保护关系、邦际权限、驻扎官制度和各邦原有权限。吉隆坡兼联邦和雪兰莪行政中心，霹雳行政中心太平与江沙王宫分开，彭亨的瓜拉立卑和北根亦分列。森美兰五个行政区与组成邦联的各地首领分开。彭亨在 1900 年名录与 1901 年普查列四区，后出手册分五区。霹雳的 New Territory 只按普查范围收录。

- [城市表](../data/world_map/historical/opening_cities_1900.jsonl)补 `place:kuala_lumpur` 市镇 32,381 人，见 Cd.2660 第 127 页表 3。同名县 77,234 人已含市镇。新加坡市 193,089 人为市政区居民。新山约两万与柔佛全邦约二十万在两本 1900 年书中有同文记载，保留为同一估计。[英文名](../data/world_map/historical/display_names_zh.json)使用 State and Territory of Johore 及 Ceylon，保留地图来源与控制字段。
- [年龄表](../data/staging/historical_1900/population/malaya_age_sex_1901.tsv)的四邦合计 670,042，未列雪兰莪 1,213 和彭亨 7,340 人。海峡殖民地表 4 年龄底数 556,605，含威省及天定流动男 99 人，但槟榔屿另有 381 人未报年龄。圣诞岛和科科斯另见脚注。八十岁以上总计栏与男女之和有差，保留原印数，不作正式分配。
- [三地人口对照](../data/staging/historical_1900/population/malaya_population_ledger.tsv)从研究表 `world_accounts.json` 的 `ft_british_malaya` 到[经济表](../data/alpha/historical_world_economy_1900/countries_compact.json)三项 `population_allocations`。研究账户本身标为 `research_only`。[清单](../data/historical_population_1900/runtime-manifest.json)的现行统计分区经 v46、v45、v44 继承 v43，未给这三地另设原报组。年龄和社会资料取当版。[开局读取](../rust/strategic-host/src/formal_population/opening.rs)按经济根重新分摊其下统计分区并重算年龄和社会分布。单增普查分区仍会回到 73,764、1,407,562 与 391,460 三项经济人口。[城市名录读取](../rust/strategic-host/src/world/opening_cities.rs)赋地点人口，不增加所属根人口。
- 若要改正海峡殖民地人口少于新加坡一市的错配，须先厘清[原重建](https://www.uc3m.es/investigacion/federico-tena-population)的马来亚与暹罗年度边界、柔佛独立估计及共同总量的未分配部分，再连同经济根和旧档人口依据统筹。尚未取得研究附录全文。不采用三地面积倒推市区或按相对人口比例消除差额。

## 马尔代夫的岛组与王廷

[贝尔 1883 年的分区](../data/staging/historical_1900/geography/maldive_divisions.tsv)列 13 个行政岛组，部分包含数个自然环礁。马累四街区中马凡努有王宫。岛组税务官可留居马累，另派代理人收税。1899 年 10 月至 1900 年 4 月加德纳考察所见的苏丹及维齐尔与殖民部 1900 年名录所记赴锡兰遣使并存。商船常用红旗，不据此改王廷标识。

[旧估与税籍](../data/staging/historical_1900/population/maldive_estimates.tsv)的范围不一，1905 年马累约四千为本岛估计。1911 年 3 月 10 日开始的[普查](../data/staging/historical_1900/population/maldive_census_1911.tsv)至 1912 年 8 月才收齐，217 个有人居住岛共 72,237 人。马累本岛 5,236 人另于同名岛组 3,027 人。Fadiffolu 岛组原印 2,886 人，但男女分别为 1,536 和 1,360，保留三栏。年龄档占全体，识字率按性别及年龄，均照录原百分比。[主要职业](../data/staging/historical_1900/population/maldive_workers_1911.tsv)的分母是本性别就业人员。未将后出普查外推至开局的经济总账、城市或驻军。

## 新几内亚的驻地及年报分项

[官署分辖](../data/staging/historical_1900/geography/new_guinea_administration.tsv)按荷文《殖民报告》1898 至 1901 年的特尔纳特章与德属新几内亚年度报告对照。荷方控制官于 1898 年 11 月 8 日在马诺夸里、12 月 1 日在法克法克就职。西南岸办事处次年仍在海边，1900 年 1 月才大部迁到山坡。拉贾安帕特两位首领一度受北区控制官监督，两岛仍属西及南区。德方 1899 年 4 月 1 日接管时，威廉皇帝领的行政驻地从施特凡斯奥特迁腓特烈威廉港。总督驻赫伯茨赫厄。

[岛组](../data/staging/historical_1900/population/bismarck_solomons_islands.tsv)与[职业身份](../data/staging/historical_1900/population/bismarck_solomons_occupations.tsv)同录 1899 年元旦俾斯麦和所罗门群岛部分外来居民 332 人，两表不可累加。[次年回报](../data/staging/historical_1900/population/german_new_guinea_returns.tsv)另列新劳恩堡当地居民以及公司分站雇工。全保护领 353 只指年报所称欧洲居民，还缺东加罗林，不作全区人口分配。

## 荷印第五次五年调查及王侯辖地

1900 年《东方各埠行名录》第 543 页用 Netherlands India。总督代表荷兰女王，巴达维亚有最高法院，茂物是总督常住地。[两王廷](../data/staging/historical_1900/geography/java_vorstenlanden.tsv)另有契约权。梭罗在三宝垄的部分飞地自元旦起交接，Sélo 暂除外，租予欧洲人的土地随租期届满陆续交接。1902 年《殖民报告》附录 A 表 I 的飞地脚注说明面积归账，未用作开局人口区界。

- [84 处行政驻地](../data/staging/historical_1900/population/java_madoera_seats_1900.tsv)据表 II。巴达维亚 115,887，泗水 146,944，梭罗 109,459。为 1901 年初资料，保留原开局城市约数。各驻地总量不等于各区城镇人口，日惹区在表中未另分区。
- [17 区职业](../data/staging/historical_1900/population/java_madoera_occupations_1900.tsv)对应[既有合区](../data/historical_population_1900/collections/java_madoera/GEOGRAPHY.md)。五对驻扎区按统计时合并口径。第五次五年调查各村实查日不同，年报正文 A 说明据变动登记订至年末。同册表 I 巴达维亚区 1,938,066 人与 CBS 年鉴 1,937,066 人相差 1,000。两表本地登记栏分别 1,831,974 和 1,830,974，开局法律登记与总量不改。
- [正式 v46 社会分项](../data/historical_population_1900/opening_social_v46.json)采用年报表 V，两组分别为驻扎区及分区首府、其余地区。只录本地登记成年男子。第 6 栏为四类农业人员小计，兼业者在其他行业有专栏标为已列入第 6 栏。按人头用第 29 栏有职业者减第 6 栏得其他职业，第 30 栏无职业，三项覆盖第 31 栏本地登记成年男子。无职业不代表失业。表 I 同区全体平民为分母，其余各登记组、女性与儿童留未分配。原报成年年龄阈值未定，[既有分龄](../data/historical_population_1900/collections/java_madoera/JAVA_AGE_FOLLOWUP.md)保留。未从其他年份推入漏报的私产人口。

## 中太平洋的取占与鸟粪矿权

[逐岛对应](../data/staging/historical_1900/geography/outlying_island_claims.tsv)据美国国务院函件汇编、英国殖民部名录、夏威夷委员会和美国司法判例。中途岛 1867 年、威克岛 1899 年由美舰占领，美国 1900 年 4 月 18 日函分别列名。1856 年美国鸟粪岛法第 4 条准许移除矿产后放弃占有，未规定自动失权。贝克和豪兰的公司分属不同证书，贾维斯同时见于美方担保材料和英方保护名单。纳瓦萨另有海地异议和 1898 年登陆受阻报告。

英国 1900 年名录第 302 页 Johnson Island 后星注称撤回保护，并在保留必要时的海缆登陆权条件下承认属夏威夷。1898 年美国委员会的群岛表列帕尔米拉，未列约翰斯顿。对两个岛分别保留有关说法。[居民史料](../data/staging/historical_1900/population/outlying_island_reports.tsv)保留彭林岛名录人数、驻留人员与来函时间，未据中途岛六名日侨或后出汇表推算元旦常住人口。

## 荷属美洲的年末登记

《Koloniaal verslag van 1900》第二编正文 B 和[附表 A b](../data/staging/historical_1900/population/suriname_settlements_1899.tsv)列 1899 年末帕拉马里博及外围街区 31,427 人，沿用该市原地点。[职业表](../data/staging/historical_1900/population/suriname_occupation_1899.tsv)中该市的 31,845 人另含 275 名军人、50 名商船人员、66 名在押者和泽兰迪亚堡 27 名平民。区官等合报全殖民地 67,128 人，年报说明迁徙通报并不齐备。[人口变动结存](../data/staging/historical_1900/population/suriname_reports_1899.tsv)为 70,248 人。上萨拉马卡的 414 人明确未计入当地马龙人和原住民。两组数字均未取代现有经济总人口。

[第三编六岛表](../data/staging/historical_1900/population/curacao_islands_1899.tsv)按库拉索岛和五个属岛分别登记，圣马丁只含荷方部分。附表 A 计 51,693 人，附表 B¹ 及元旦正文计 51,877 人，差别在库拉索岛的驻军士官及士兵。六岛的出生地、宗教和全年婚姻、出生、死亡分别沿用原表范围，未与经济代收并算。

### 波纳佩的接管日

[逐日材料](../data/staging/historical_1900/geography/pacific_transfers.tsv)补哈尔回忆与卢埃伦所记地方史。亲历者哈尔记 1899 年 10 月 11 日抵港，约定 12 日升旗，升旗次日商议政务文件交接。卢埃伦原著的 2 日可能指另一船只，编注支持 12 日升旗。德西文百科所载 13 日仍保留。17 日西军运输船和德方两船离港。[岛上人口记述](../data/staging/historical_1900/population/pacific_local_reports.tsv)区别围墙内居民、外来被押人员与 1901 年全岛原住人口，未用堡内人数定义全城。

## 法属美洲和留尼汪

[地方人口](../data/staging/historical_1900/population/french_overseas_localities.tsv)区分卡宴城、沿海乡地和马罗尼刑罚公社。Petit 第二卷第 674 页列卡宴 12,612 人，描述的城市沿海约两公里，占地约 250 公顷，同页脚注以 1901 年普查列全境人口。城市未另标统计日。Bassières 1900 年版前言约 12,000 人，1911 年《大英百科全书》第五卷第 588 页约 12,600。现有城市条采用 12,612，未另加港区、驻军或刑罚公社。[殖民地原报](../data/staging/historical_1900/population/french_guiana_returns.tsv)分开 1895 平民及婚姻、1896 军人驻地和 1901 合项。早期军人总数相同，年款不同。

留尼汪圣但尼在公社表与城市介绍中同为 28,387 人，另有 1902 年 27,392 人，未辨是否包括山上各聚落。仅去掉中文名中重复的岛别。法兰西堡与巴斯特尔的市镇表和城区介绍均有不同数字。马提尼克第 586 页岛级数字另见卷末补正，未据此折算市镇。圣皮埃尔和密克隆三中心的人口是 1897 年 11 月所报，国别表为 9 月，和马提尼克的圣皮埃尔分开。

[管辖资料](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)区分 1877 年瑞法条约和 1878 年实际接收圣巴泰勒米。保留旧经济序列名，不据此归挪威。圣马丁北部和荷兰辖地分开。1897 年法巴条约载明两套边界主张。瑞士仲裁至 1900 年 12 月 1 日才作出，未将裁定界线当作元旦已解决的实控线。

### 塔朱拉湾及索马里沿岸

- 1896 年 5 月 20 日的合并安排、旧治奥博克、塔朱拉苏丹及吉布提总督的职权见[管辖对照](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)。殖民部编撰者 Vignéras 在 [1900 年博览会官书](https://archive.org/details/noticesurlactef00vigngoog)第 5、10、12–14 页列明资料来源、殖民地名称和总督所掌行政司法。全境沿用与达荷美相同的属地配对，塔朱拉湾及内部保护关系另记。522 的元旦开局起日与 1 月 24 日底图观测起点均保留。英方 521 依当年殖民部名录索引使用 Somaliland Protectorate，522 的英文 French Somaliland 见 [Vivian](https://archive.org/details/abyssiniathrough00vivi) 第 46–47 页。英方九份协议按条文区分限制割地、设驻员、接受保护及限制对外缔约。1898 年 10 月从亚丁系统转英国外交部另记。
- [沿岸居民表](../data/staging/historical_1900/population/somali_coast_returns.tsv)将吉布提 1899 年 13,000 与 1900 年 12,000、15,000 分列。城市采用部书第 12、71 页的 15,000。[Jibuti 专条](https://en.wikisource.org/wiki/1911_Encyclop%C3%A6dia_Britannica/Jibuti)明确系于 1900 年铁路施工期，可能沿用同一估计。欧洲人 2,000 已在内，未另加。原报第 27 页的殖民地本地人口估计缺普查支撑，经济根 42,647 保留。柏培拉旺季约 30,000–35,000 人含商队，泽拉和布尔哈尔亦随季节迁入迁出。三地均未据旺季估数补常住人口。

### 摩洛哥王廷和历史城市

[1899 年《政治家年鉴》](https://en.wikisource.org/wiki/Page:Statesman%27s_Year-Book_1899_American_Edition.djvu/1156)第 800 页列非斯为首都，马拉喀什为南都。[1900 年《哥达年鉴》](https://archive.org/details/almanachdegotha00unse_81)第 962–963 页区分苏丹政府和驻丹吉尔使团，称非斯为首都。[Harris](https://archive.org/details/moroccothatwas00harrrich)第 36、41、53–54 页记王廷实驻南都及北行前后。大维齐尔掌政时和去世后的驻地相接，支持元旦王廷在马拉喀什，仍缺当日起居录。拉巴特成为常设首都较晚。正式首都仍与史实不符。[运输目录](../rust/strategic-host/src/transport/historical.rs)按首都原名与坐标生成节点，并在第 646 行另设非斯市场位置。地点键及两者的物资和交通关系有待一并处理，未以更换拉巴特名称来代替变更驻地。

[城市对照](../data/staging/historical_1900/population/moroccan_cities.tsv)记录非斯普通城市键 `place:fez` 对应[历史名录](../data/historical_population_1900/gazetteer/cities.jsonl) `reba:chandler:445`，沿用 1900 年 96,000 人及原坐标。景观名录中的 X 类决定保留。年鉴估计 14 万至 15 万，[Meakin](https://archive.org/details/landofmoorscompr00meak)第 252 页认为即使宫廷在城也不足 10 万。拉巴特按该书第 173 页作者自估 30,000 人，与北岸萨累 20,000 人分列。马拉喀什保留名录值 120,000，另存年鉴和当地地志异说。各城均不叠加到 4,723,473 的经济控制。

### 阿尔及利亚三省与两类辖区

[《哥达年鉴》1900 年版](https://archive.org/details/almanachdegotha00unse_81)第 780 页在法国省长名单后、一般殖民地条目前列阿尔及利亚总督及三省省长。[Wahl](https://archive.org/details/lalgrie00wahluoft)第 263–275 页交代总督代表共和国、阿尔及尔治所、1898 年财政代表团和 1900 年 12 月 19 日特别预算立法。元旦不套用 1901 年后财政权限或南部领地制度。保留现有法国管辖和控制方识别旗。

[1901 年法国统计年鉴](https://archive.org/details/annuaire-statistique-de-la-france_1901_21/page/n477/mode/1up)第 434–435 页列[三省十七区](../data/staging/historical_1900/population/algeria_districts_1901.tsv)和[三年人口变动](../data/staging/historical_1900/population/algeria_vital_events.tsv)。各区归入本省民政合计，省合计另含军政。阿尔及尔区 213,062 是治所聚居栏，不是单独阿尔及尔市人数。Mostaganem 一行市镇人口原印 247,080 与两种住地合数及另计人口不合。1900 年活产内项亦有异。均不据此另造数字。[既有统计整理](../data/historical_population_1900/collections/algeria_population/sources.json)保留几种范围。年鉴初报 4,739,331 与 Wahl 第 181–182 页 4,739,556 差 225 人，集中于阿尔及尔省及民政合计。另估新入绿洲 61,919 人不并入元旦。1896 年第 III 表未列低龄两档人数且合计有异，未折算。经济归账 4,882,736 不因后年报表改动。

### 西属撒哈拉海岸

[1885 年 7 月 10 日王令](https://www.boe.es/gazeta/dias/1885/07/15/pdfs/GMD-1885-196.pdf)第 1 至 5 条将 1884 年 12 月 26 日宣布保护的海岸交海外部，任王室专员。[1887 年 4 月 6 日王令](https://www.boe.es/gazeta/dias/1887/04/07/pdfs/GMD-1887-97.pdf)次日刊于第 97 号首页，第 1 条称 *territorios de la costa Sahárica*，自白角西湾至博哈多尔角划归加那利群岛军政机关。原文对后者印北纬 20 度 8 分，与地名不合，未用于划线。第 2 条称副总督为 *Subgobernador político militar de Río Oro*。第 3 条由陆军大臣执行。[沿革研究](https://ddd.uab.cat/pub/tesis/2014/hdl_10803_131287/pido1de1.pdf)第 190–192 页保留当时关于保护及实控的争议。西斯内罗斯镇仅是常设据点。正式双语名按第 1 条译为西属撒哈拉海岸、Spanish Saharan Coast，沿用旧索引和控制方，保留底稿原字符串。与[1946 年组合辖区](https://es.wikipedia.org/wiki/África_Occidental_Española)区分。

上述令不包括朱比角与萨基亚阿姆拉。圣克鲁斯小海的旧约设点权和遗址争议见研究第 103–105 页，不将后来的伊夫尼提前并入。[法西协定](https://www.boe.es/gazeta/dias/1901/03/30/pdfs/GMD-1901-89.pdf)第 1 条及附文另有半岛和伊吉勒盐场界限。协定 1900 年 6 月 27 日签订，1901 年 3 月 22 日互换批准书，3 月 30 日刊行。保留地图来源时段，不据之后划界推元旦内陆实控。

### 西班牙及非洲分报范围

[议会所存 1876 年宪法](https://www.congreso.es/cem/const1876)、[1900 年元旦政府公报](https://www.boe.es/gazeta/dias/1900/01/01/pdfs/GMD-1900-1.pdf)和[年鉴](https://archive.org/details/almanachdegotha00unse_81)第 757–761 页对读。阿方索十三世在位，玛丽亚·克里斯蒂娜摄政。红黄红三带军舰旗与黄红五带商旗分别记。军司令部单列的休达在民政统计上仍归加的斯省。梅利利亚在年鉴和普查均单列。

[普查第一卷](https://www.ign.es/web/BibliotecaIGN/Biblioteca/312-C-1900%281%29.pdf)第 72、320、323、327 页对应[北非和西海岸登记](../data/staging/historical_1900/population/spain_african_possessions.tsv)、[两城三期人口](../data/staging/historical_1900/population/ceuta_melilla_census_series.tsv)及[几内亚湾五岛两处大陆据点](../data/staging/historical_1900/population/spanish_guinea_1900.tsv)。1900 年末休达在场 13,269、法定 13,843，梅利利亚在场 8,956、法定 10,182。加的斯省原报 452,659 在场，扣休达得 439,390。第 320 页 10,412 人不含休达，里奥德奥罗在场 130 人含 49 名访客。第三卷第 292–293 页合报的 1,456 人另含 Alhucemas、Chafarinas 和 Peñón de la Gomera。几内亚湾另表在场 24,011，人中 14,658 未报性别。原报明示固定住所限制，未证全境覆盖。西班牙半岛与岛屿的原开局人口控制不变。

[1888 年 2 月 26 日公报](https://www.boe.es/gazeta/dias/1888/02/26/pdfs/GMD-1888-57.pdf)第 525–526 页，原令署 2 月 17 日，首条用 *posesiones españolas del golfo de Guinea*，英文名按此译出。总督兼海军站长，两年任期。圣伊萨贝尔咨议会由总督召集。第 5 条另定三地市镇法官委任。[1904 年令](https://www.boe.es/gazeta/dias/1904/07/12/pdfs/GMD-1904-194.pdf)序言将前令记作 18 日，采用原件日期。后令首条合并辖地与四区分法和[1900 年法西协定](https://www.boe.es/gazeta/dias/1901/03/30/pdfs/GMD-1901-89.pdf)第 4 条大陆划界均不前移。

### 西班牙各省原报分龄

[1900 年普查第三卷](https://www.ign.es/web/BibliotecaIGN/Biblioteca/312-C-1900%283%29.pdf)各省 *Resumen de la provincia* 的 *Habitantes según su edad* 两行与[第一卷](https://www.ign.es/web/BibliotecaIGN/Biblioteca/312-C-1900%281%29.pdf)第 323 页的在场男女总数对读。[四十省分龄](../data/staging/historical_1900/population/spain_1900_provincial_age.tsv)按当时省号、印页和影印页定位，省号沿用 I 卷名录。1900 年 12 月 31 日在场合计 12,593,027 人，含年龄未报 6,887 人。未满五岁合报，五至十岁逐岁，十一至五十岁按五岁一档，五十一至一百岁按十岁一档，一百岁以上和未报各一档。符号 » 表示该格无人。比斯开第 284–285 页九岁女性 3,426，亦见该列读写分项 246、1,748 和 1,432。萨拉戈萨第 290–291 页同列末字在书缝，以各互斥读写栏 272、1,026 和 2,721 合得 4,019。两处读写未报均无。

正式 `opening_structure_v46.json` 中这四十省沿用 `es_census_1900_provincial_population` 的分区、男女控制及既有年龄档编号，明细来自 `es_census_1900_age_marital`，逐省标在 locator。每档为年末实报。四十省合计开局 12,557,539 人，原开局余额和整数最大余数换算不动。另九省已有各自的年龄表，加的斯仍逐格扣除休达。49 省均有直接年龄性别原报。年内构成变化未知。c8faa66 的同名快照保留旧算法，按省别男女、在全国扣除九省后的分龄比例分配其余四十省。旧比例不与现行原报并计。

#### 省别婚姻与读写

[第三卷省别分报](../data/staging/historical_1900/population/spain_1900_provincial_social.tsv)逐栏保留合计、男、女三行。49 省、休达及扣除休达后的加的斯共 51 个口径，只有用各省净数才能合计。第 76–77 页的加的斯省 452,659 人逐格扣除第 64–65 页的休达 13,269 人。半岛、巴利阿里和加那利的 18,594,405 人包括临时到访者，排除临时离开者。第三卷第 296–297 页全国数另含北非和西非各据点。婚姻状况原报未婚 10,294,676、已婚 7,015,076、丧偶 1,278,629、未报 6,024。

各省 *Instrucción elemental* 报不会读 11,863,778、只会读 495,628、会读写 6,214,782、未报 20,217。省表 *Saben escribir* 依卷首 *Estado núm. 6* 男女两表（影印第 25–28 页）完整类别 *Saben leer y escribir* 归入会读写。采用省总表各栏在场人数，分母含幼儿。卷首按年龄计算的百分比从四至六岁起，不能用作全体分布。

正式 `opening_social_v46.json` 为每省增读写分布。保留原有九省婚姻分布，其余四十省改用各自的婚姻分布，同时移除原 `es_1900_civil_status_scope` 的合并婚姻分配。该统计组及成员关系仍在原人口控制表。旧合并分配及推算出处见 c8faa66 的同名快照。省别原数依各省开局人数按最大余数法分别换算，未报亦参与换算。总开局 18,511,807 人，婚姻与读写未报折合 5,985 和 20,100 人，二者独立，不推断个人交叉属性。

#### 加那利市镇和几内亚湾岛陆

第一卷第 73 页名录将[九十个市镇](../data/staging/historical_1900/population/canary_municipalities_1900.tsv)分别按七司法区、七个主要岛屿和有人居住的 Alegranza 小岛列出。第 74–75 页逐市镇男女、暂离、临时到访、在场和法定数，» 记零。cédulas 是收回的登记表份数。[按岛汇计](../data/staging/historical_1900/population/canary_island_totals_1900.tsv)将 Alegranza 随 Teguise 并入兰萨罗特。司法区并非岛界，Guía 两个同名市镇分别见大加那利的第 30 号和特内里费的第 31 号。拉斯帕尔马斯市镇在场 44,517，省会圣克鲁斯-德特内里费 38,419，后者含临时到访 4,544，另见第 324 页省会表。未取市镇人数充作城区常住人数。

[圣伊萨贝尔及费尔南多波旧数](../data/staging/historical_1900/population/fernando_po_estimates.tsv)中，[Labra 第 23 页](https://archive.org/details/lasposesioneses00labrgoog/page/n30)和 [Baumann 第 119 页](https://archive.org/details/fernandopounddie00baum)分别将 1,106 人记为 1877 年不含内陆的登记和 1879 年城镇人口。年代和范围未定，留原城名及原有空缺。两作者对殖民当局和地方社会的叙述均受其立场影响。1900 年末岛上在场 20,742 人，按固定住所限制和未分性别项单列，年末原报不替代全岛估计。

[Coll 第 39、77 页](https://archive.org/details/segundamemoriade00coll)记圣胡安角传教站与河岸邻村，1899 年沿岸范围尚有分歧。[López 第 6–9 页](https://archive.org/details/fernandopoylagui00lpez)叙委员从加的斯出发和 7 月 20 日巴塔交接，[北界报告第 55 页](https://archive.org/details/demarcacindelaf00dalgoog)明记该法西勘界委员会活动在 1901 年。结合 1901 年 3 月互换批准书的日期，区分王令、协定、驻队更替、地方村落及探测范围。1900 年末巴塔登记 54 名临时到访者，圣胡安角 248 人，均不能据以推断元旦已接管大陆全境。

### 丹麦本土与北大西洋、西印度各地

[冰岛特别事务宪法](https://web.archive.org/web/20150910110505/http://www.forsaetisraduneyti.is/media/stjornarskra/1874_stjornarskra.pdf)与[1900 年《哥达年鉴》](https://archive.org/details/almanachdegotha00unse_81)的 Danemark 章分别说明特别事务的立法权、议会和官署。岛上的南、西两区共一官，北、东两区共一官。[法罗地志](https://runeberg.org/trap/3-5/0877.html)记郡议会选举依七教区，警务另分六区。格陵兰西岸监察区与统计所及东岸分开记载。丹属西印度按 [1863 年殖民法沿革](https://runeberg.org/salmonsen/2/5/0869.html)记录两个议会，普查仍分三岛。

[两期人口对照](../data/staging/historical_1900/population/danish_dependencies_1901.tsv)沿用[人口库已存丹麦统计年鉴转录](../data/historical_population_1900/collections/danish/README.md)，本次丹麦统计局影印链接未能重开。[法罗地方表](https://runeberg.org/trap/3-5/0867.html)另载 1901 年 2 月 1 日总人口 15,230、托尔斯港 1,656。其[生计表](../data/staging/historical_1900/population/faroe_livelihoods_1901.tsv)按户主主要生计计全家，不作个人就业分布。法罗、格陵兰和丹属西印度均未新增开局人口根。

冰岛 1901 年 11 月 1 日终数 78,470。四镇 10,113 人、乡村 68,357 人，按两类比例分配原开局 78,086 人，整数最大余数法得城市 10,064、农村 68,022。v46 仅增此项边际分布。雷克雅未克城镇行 6,682 人，沿用实际观测数补原城市。它已包含在四镇中。[后出百科](https://en.wikisource.org/wiki/1911_Encyclop%C3%A6dia_Britannica/Iceland)所载全岛 78,489 与首府约 6,700 另存异文。东部 Seyðisfjörður 自 1894 年单列，1890 年在东北乡村内。

### 联合王国与三个王室属地

[大不列颠](https://www.legislation.gov.uk/apgb/Geo3/39-40/67)和[爱尔兰](https://www.legislation.gov.uk/aip/Geo3/40/38)两份联合法第一条明载 1801 年 1 月 1 日合并，王国英文名 United Kingdom of Great Britain and Ireland。沿用原源名与键，补显示名。[1901 年普查总报告附表 45–46](https://archive.org/details/b32183161_0001/page/n315/mode/1up)将联合王国 41,458,721 人与马恩岛 54,752、海峡群岛 95,618 及海外军人和商船海员 367,736 分列。未把它们加至英国既有本土人口。

[三地普查及地方资料](../data/staging/historical_1900/population/british_seas_1901.tsv)另列马恩岛六区、十七教区、四镇及三岁以上人口的马恩语使用率。地志表所列全岛 54,613、道格拉斯 19,149 低于普查汇编的 54,752、19,223。尚缺分区普查原件说明差异，未拆派余额。泽西、根西本岛分列十二、十教区。根西辖区还包括奥尔德尼等岛，地志所列根西本岛 40,446 人不能视为整个辖区。

### 苏格兰民政郡的语言、居住和家庭

[1901 年普查卷一附表 XV](https://archive.org/details/op1254516-1001/page/n31/mode/1up)所列 33 个民政郡与人口库 `scottish_civil_*` 的同名范围相接，Elgin 沿用人口库 Elgin (Moray) 键。未按登记郡、选区或市镇重分。[盖尔语表](../data/staging/historical_1900/population/scotland_1901_gaelic.tsv)记全境 4,472,103 人中仅说盖尔语 28,106、兼说英语 202,700，题项限年满三岁者。以各郡全体人口为分母，未满三岁和两类之外的所有人归未分配，不据余额推断英语单语。

[主表 XI 第 262–263 页](https://archive.org/details/op1254516-1001/page/n305/mode/1up)地理分组含船上人口。[镇、村庄和农村](../data/staging/historical_1900/population/scotland_1901_residence.tsv)分列 3,120,241、466,053 和 885,809 人。原报以 2,000 人为镇的起点，村庄从 300 人起。正式城乡取原报 Town 组，另两组合并沿用[主表 XVI 第 328 页](https://archive.org/details/op1254516-1001/page/n371/mode/1up)的 Rural and Village 范围，与市镇行政辖区内外划法有别。两项独立按郡以最大余数法分配已有开局余额，全境总计不再接入第二次。Berwick 村庄的 1,814 户、1,606 所有人居住房屋另见[同表郡细目第 282 页](https://archive.org/details/op1254516-1001/page/n325/mode/1up)。

[家庭人数](../data/staging/historical_1900/population/scotland_1901_families.tsv)与[住房房间数](../data/staging/historical_1900/population/scotland_1901_rooms.tsv)记录的是户数。[附表 XI、XIII 脚注](https://archive.org/details/op1254516-1001/page/n30/mode/1up)明确排除帐篷、篷车等处的家庭和船上人员。家庭表全境 964,940 户，其中镇 677,626 户。包含船舶的主表 XI 分别为 967,200 和 678,786，不强行补差。[机构及特殊住宿表](../data/staging/historical_1900/population/scotland_1901_institutions.tsv)保留男女合计、收住者等和包括职员与家属等在内的其余人员。军营 5,768 人中收住者等 3,933 人，其余 1,835 人。皇家海军在场者 1,035 人含女性 9 人。均不据以改动军事编制。

### 苏格兰全市数与市内分区

[八市对照](../data/staging/historical_1900/population/scotland_1901_cities.tsv)采用 1901 年 3 月 31 日普查[卷一表 VII](https://archive.org/details/op1254516-1001/page/n253/mode/1up)，含船上人口。阿伯丁横跨两郡，整市 153,503 人。旧数 153,114 出现在[表 VIII 第 216 页](https://archive.org/details/op1254516-1001/page/n259/mode/1up)的不含船上人口合计中。原城市名录所引《英帝国普查》表 3 第 8 页的苏格兰栏只见爱丁堡与格拉斯哥。邓迪、爱丁堡、格拉斯哥沿用原有全市人口。另列[86 个市内区](../data/staging/historical_1900/population/scotland_1901_city_wards.tsv)，不拆派船上人数。

[历史城市名录](../data/historical_population_1900/gazetteer/cities.jsonl)的 `reba:chandler:1071`、`315`、`954` 分别接普通城市 `place:paisley`、`place:coatbridge`、`place:motherwell`，沿用原地点坐标。三市在[第 212–213 页](https://archive.org/details/op1254516-1001/page/n255/mode/1up)单列，未含在格拉斯哥全市数中。旧名录的综合估计与普查市界不必相同，原始选择记录保留。格里诺克仅有邻岸定位，暂存市镇与市内区资料。无新增统计根或上级人口。

### 德属东非首府的地点和市场关联

[《哥达年鉴》1900 年版第 518 页](https://archive.org/details/almanachdegotha00unse_81/page/n555/mode/1up)和 [Fitzner 1901 年版第 272–273 页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n285/mode/1up)均列总督驻达累斯萨拉姆。手册称 Dar-es-Salâm，原报居民约 20,000，十一栏合称 Europäer 397，另报印度人约 600、两类阿拉伯人合计 150。原表未标同一普查日。[驻地关系](../data/staging/historical_1900/geography/seat_candidates.tsv)保留 Dar-es-Salaam、Dar es Salaam 与港口对应，[人口分栏](../data/staging/historical_1900/population/east_africa_local_returns.tsv)以 source_date 表示手册版本或原报日期。

首府替换有架构阻碍，须先处理下列关联。

- `cshapes_1900_snapshot.json` 和 `political_units_1900.json` 的 510 记录指向内陆多多马。后者及 `opening_cities_1900.jsonl` 的 `place:dodoma` 都在 35.7419°E、6.173°S，`display_names_zh.json` 的首府条目覆盖中文。沿海总督驻地与多多马异址。用达累斯萨拉姆替换中文会把历史城市标在内陆。
- `city_landscape_1900/political-screening.csv` 记录四个检索地名，`coverage.jsonl` 的 510 项为 `no_city_statistics_located`。没有一条候选记录确认该城的既有地点键或明确其不存在。现代 `world_admin1.json` 的 TZA-3378 是区名。宿主 `world.rs` 的 `World::open` 先读外置 `world.json`，随后 `world/opening_cities.rs` 按地点键匹配，已有地点沿用发布坐标，参考点不能升格。另补普通城市也须先取得原地点名录，排除同地异键和参考点。
- `historical_transport_network_1900/gateway_positions.json` 的 `geonames:160263` 坐标为 39.26951°E、6.82349°S。`transport_compact.json` 第 93、261–262 行用 Dar es Salaam 承接莫桑比克岛的 sea:103 和往桑给巴尔的 sea:104。`map_identities.json` 的 `state:cshapes_gw_510` 只标政体。宿主 `transport/historical.rs` 中 `key`、`register`、`city` 以同一范围和标准化地名建键，先以首府经纬度建立节点，再读门户。直接改首府原文时两种拼写都会落入 `hub:cshapes_gw_510:dar_es_salaam`，原有 `hub:cshapes_gw_510:dodoma` 将不再生成，港口的城市点优先采用新首府坐标。须保留旧档节点对应和原有海运连接。
- 宿主 `formal_bootstrap/administration.rs` 的 `market:center:{place}`、`administration/markets.rs` 的 `market_capital`、`formal_telegraph.rs` 和 `formal_organization_registration/directory.rs` 都会引用首府节点。现有 `government_offices_1900.json` 和 `diplomacy_1900.json` 未提供该城的独立席位键。`civic_organizations_1900.json` 的 `organization:civic_doag_dar_es_salaam` 为商业活动所在地，`seat` 为空，采用政体回退区，不能作为总督驻地的地点绑定。
- [人口控制](../data/staging/historical_1900/population/population_controls.tsv)无本地普查根。[经济分量](../data/staging/historical_1900/population/economic_components.tsv)把德属东非 4,998,859 人与卢旺达及布隆迪合报 3,130,388 人归入 510，共 8,129,247 人。未据首府人口和手册全境约数替换、叠加或拆分两项。

[王廷和辖区](../data/staging/historical_1900/geography/great_lakes_authorities.tsv)另作区域登记。[卢旺达官方旅游资料](https://visitrwanda.com/destinations/nyanza/)将固定王都定于 1899 年的尼安扎。Kandt 在 1898 年 6 月 14 日致信时已到 Mkingo 王廷，1900 年 10 月 20 日的报告另述王太后和亲族权力。德方乌松布拉分站据手册设于 1897 年 10 月，Kandt 于 1898 年 9 月 6 日到访，晚出比方回述称 1899 年设军站。两说均保留，不据此把营站、军政辖区和地方王廷混为同一机构。

#### 爱尔兰按郡和郡自治市分列读写

《Census of Ireland, 1901》第二部（Dublin, 1902）[表 169，第 583 页](https://archive.org/details/op1254515-1001/page/n628/mode/1up)按男女列满五岁的能读写、仅读、既不能读也不能写三类，全岛各 3,187,768、276,580、551,715 人。1901 年 3 月 31 日全龄 4,458,775 人，差额 442,712 人未满五岁。[表 84，第 376–393 页](https://archive.org/details/op1254515-1001/page/n421/mode/1up)中 Illiterate 一栏包括这些儿童。两个口径的逐项依据见 [教育表](../data/staging/historical_1900/population/ireland_1901_education.tsv)及[分界表](../data/staging/historical_1900/population/ireland_1901_education_boundaries.tsv)。

科克、利默里克、沃特福德、伦敦德里四地在表 169 并报郡和市。表 84 分列，扣除未满五岁后以表 169 同界男女各栏为据补读模糊处。利默里克郡女栏按市郡合数扣市报，不据此推单岁。基尔肯尼市、郡合为 79,159 人。蒂珀雷里北、南合为 160,232 人，两地沿用表 169 范围。都柏林和贝尔法斯特分别照录。

v46 只在 32 个郡级统计范围和 6 个郡自治市增加读写分类。按各自普查全龄分母含未满五岁折算到既有开局人数，以最大余数法取整。未满五岁记作 unknown。其余三类为五岁及以上人数。全岛既有职业、语言、宗教边际和各地由全岛共用比例分配的年龄档均未改动。部分单岁数字在影本中有异读，不能按表尾合计指定到某个年龄。

#### 爱尔兰城镇门槛与市界

[总报告第 14–15 页](https://archive.org/details/op1254515-1001/page/n33/mode/1up)以[表 53–57](https://archive.org/details/op1254515-1001/page/n223/mode/1up)的 107 处聚落构成城镇人口，按各镇至少 2,000 人计 1,384,929 人。表 58 另列有地方政府的 21 个小镇共 33,865 人，属于全岛 4,458,775 人中的非城镇部分。开局只在全岛既有 4,489,395 人范围增加一道城乡分布。没有把同一属性再分配到 38 个统计分区。

[1898 年法第 21 条及附表二](https://www.irishstatutebook.ie/eli/1898/act/37/enacted/en/print.html)列六个郡自治市。科克独立于同名郡，报告在比较都柏林和贝尔法斯特的扩界影响后，另报科克在 1891–1901 年增加 777 人。结合[地方议会扩界年表](https://en.wikipedia.org/wiki/Cork_City_Council)和表 47a、53，用 1901 年 3 月 31 日普查 76,122 人作为相邻年份的城市人数。原地点名录 `reba:chandler:332` 的选用记录是 `britain:7`，编纂数为 76,000，同址普通城市 `place:cork` 沿用该点。[六市表](../data/staging/historical_1900/population/ireland_1901_city_areas.tsv)保留名录键。名录 X 等级不变。

[表 47a](https://archive.org/details/op1254515-1001/page/n216/mode/1up)明确都柏林按 1900 年扩市法后的范围。既有 290,638 人是扩大后的郡自治市口径。警区 382,471 人、登记区 375,135 人及另列的 Pembroke、Rathmines and Rathgar 两市区均不得与它直接累加。

#### 爱尔兰各区的宗教申报

1901 年普查第二部[表 142 第 496–497 页](https://archive.org/details/op1254515-1001/page/n541/mode/1up)两年分栏，各用当年边界。只取 1901 栏，全龄人口 4,458,775 人中天主教 3,308,661 人、圣公会 581,089 人、长老会 443,276 人、卫理公会 62,006 人。其余宗派合报 63,743 人，沿当前四主类分类保留为未分配，不能视作无宗教。[原报底稿](../data/staging/historical_1900/population/ireland_1901_religion.tsv)保留省合计和弱字来源，特别是[表 146 第 508 页](https://archive.org/details/op1254515-1001/page/n553/mode/1up)都柏林男女末栏与表 142 合计同为 4,914。

同表分出贝尔法斯特、都柏林、科克、利默里克、伦敦德里和沃特福德六个郡自治市。其余 32 个统计分区内，基尔肯尼包括市区，蒂珀雷里南北两区共用一个分区。都柏林郡市按 1901 年扩界后实报，未把市镇另加到郡总额中。开局沿原分区控制人口，逐区按各项含未分配比例取整。全岛人数 4,489,395 不变。全岛此前按 1911 年表 29a 回列的 1901 年占比作一次取整，其[旧五项分配](../data/staging/historical_1900/population/ireland_1901_religion_previous.tsv)已另存。v46 在该层撤下宗教这一项，保留语言、职业和城乡。地方分配只对应 38 个分区，未另立人口统计根。

### 博拉马、比热戈斯和富塔贾隆

1886 年 5 月 12 日[法葡约](https://archive.org/details/mapofafricabytre02hert/page/674/mode/1up)第 2 条的英译与 1899 年《Africa Pilot》卷一[印 288](https://archive.org/details/africapilotvol1-1899/page/n319/mode/1up)同称 Portuguese Guinea。据此补英文显示，保留原图源键。博拉马由葡方地志和英海军共同列为首府。1900 年《哥达年鉴》印 1011 指区长官在比绍，留作官署异说。1892 年改军区，1895 年复省名仍沿军区建制。[分区与聚落表](../data/staging/historical_1900/geography/guinea_local_authorities.tsv)把首府、原军事指挥区、城镇和街区分列。1870 年交接不证明群岛各首领均由葡方直接管辖。

葡方承认法国在富塔贾隆的保护关系。1898 年后阿尔马米保留的是廷博、布里亚和科伦三省首领的管辖权，法方在廷博、拉贝、卡代另设三级别相同的区。福昆巴长老会议另记。廷博和拉贝的统计人口沿原表，不将 N’Dama 人口代填卡代。[葡方人口估计](../data/staging/historical_1900/population/portuguese_guinea_estimates.tsv)跨用邻区密度和后出税册，未改开局控制。

### 佛得角、圣多美和普林西比两省

葡萄牙[1892 年 12 月 24 日敕令](https://archive.org/details/organisaoadmini00portgoog/page/n14/mode/1up)及所附章程第 1–3、12–13 条与 Vasconcellos 1896 年地志[印 32](https://archive.org/details/ascoloniasportu00vascgoog/page/n42/mode/1up)均列九市镇、二十九堂区，布拉瓦等第有异，未据座次补议员。1899 年英国海军《Africa Pilot》卷一第七章及[印 245](https://archive.org/details/africapilotvol1-1899/page/n276/mode/1up)为 Cape Verde Islands 的来源。普拉亚镇人口取当版的约 4,000，无另列调查年。普拉亚辖圣地亚哥岛南部和马约岛，城市数不补入市镇或两岛合计。圣维森特岛 1895 年 6,211 人，明德卢镇 1896 年 6,666 人，两数在同版相邻页。各岛异期估数均不重建经济控制。

[两省分区](../data/staging/historical_1900/geography/portuguese_atlantic_districts.tsv)另记圣多美总督兼区长、普林西比另有区长和维达堡的葡方行政隶属，不以堡地代整城。[人口估数](../data/staging/historical_1900/population/portuguese_atlantic_islands.tsv)中圣多美岛五类 22,100 较全岛多 100，亦混用劳工、法律身份与族群口径，未以分项改总量。普林西比 2,662 是全岛人口。

### 大湖区站址和南阿拉伯地理范围

[Van der Burgt 1903 年专书印 64–65](https://archive.org/details/ldpd_11899050_000/page/64/mode/1up)记本人所经各站。1898 年 5 月 25 日米苏吉站迁穆亚加。另一路的乌松布拉圣安多尼站在 1898 年 1 月撤离，1899 年 2 月 11 日于中部穆盖拉设同奉献名站。德方手册正文的 Urundi 和附录的 Misugi 分存于[驻地原表](../data/staging/historical_1900/geography/great_lakes_authorities.tsv)，不再据名录推定旧址开局仍驻。伊萨维站在 1900 年 2 月才设。

[下奥拉基条约](https://archive.org/details/in.ernet.dli.2015.206824/page/n150/mode/1up)第 1 条与[1900 年海军领航书印 419](https://archive.org/details/redseaadenpilot1900/page/n619/mode/1up)分列艾赫沃尔属地、首领驻地、镇上约 5,000 人和海岸。另列鲁卜哈利沙漠的地理索引，详见[区域条目](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)。以 7454 检索的井路不计入英属印度资源或通行。

### 12 月 28 日南印度洋及两极的开局取舍

[十项管辖资料](../data/staging/historical_1900/geography/jurisdiction_candidates.tsv)沿用[原单](../data/staging/historical_1900/progress/gaps_8c09069.tsv)任务键。南乔治亚依1900年殖民部名录联系福克兰，[福克兰1901年居民表](../data/staging/historical_1900/population/british_census_local.tsv)的2,043人不再拆给该岛。南设得兰、南奥克尼不得与苏格兰同名岛组混用。阿代尔角及鲁道夫岛有元旦在地考察队，营地只作临时活动地点。法国占有声明、获准经营与岛上常驻机关分别记录。未新增正式城市、人口、市场或行政编号。

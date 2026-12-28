# 1900 年开局历史资料

基准日为公历 1900 年 1 月 1 日。这里按原始统计范围、时点和单位存放工作数据。各分表引用的历史记录、现代重建、近年代理值与未核候选应分开使用。本目录未接入正式启动或存档。实际修改过的正式文件沿用各自原路径和标识。资料中的来源名、史料标题、统计限定和现代参照名不作游戏显示名。

## 本阶段收口

2026 年 12 月 28 日按用户决定提前结束收集，不自动续跑。[用途说明与独立审计](../../../docs/historical-1900-data-use.md)及[分类明细](disposition/)为总量入口，分类与总数以明细为准。[交接](../../../docs/WWO_GLOBAL_HISTORICAL_1900_HANDOFF.md)列出 47 项空白及主要限制。旧快照按当时口径保存。今日仅新增 10 行管辖候选，另合并 1 组重复机构，未改正式数据。

## 进度如何读

- [world.tsv](progress/world.tsv) 依地区列出十个领域的进度。与 [identities.tsv](progress/identities.tsv) 用地区和名称对读，后者给出稳定的 `task_id`。同一实体的不同年份、拼写、经济代码和别名不另立任务。旧键见[合并对照](progress/aliases.tsv)。柔佛的单列索引已并入同一开局政体。跨洲帝国本部只排一次，另列属地和需要单独考察的地方。
- [work.tsv](progress/work.tsv) 按任务、领域、具体分项给出调查范围、文件定位和第二轮问题。相对路径从本目录起算，以 `data/` 或 `docs/` 开头的从仓库根起算。统计按任务和领域去重。只有名录的项保留“尚未开始”。“直接调查”表示已查原始资料或输入，“部分有据”表示具体分项可追溯，两者均可仍在进行。某份史料有一项数据，不足以结束整个领域。
- 每个领域只用“尚未开始”“正在进行”“已完成调查并修改”“已完成调查且无需修改”“资料不足暂时保留”。“已完成调查并修改”和“已完成调查且无需修改”的判据是该领域范围内资料与既有输入均查过、该改的已改或有据无需改。缺资料不能称为无需修改。十个领域全部完成才计该任务完成。遗留问题列优先记实际调查发现，详细限定见分表。

## 身份分母

1. [政治名录](../../world_map/historical/political_units_1900.json) 是 1900 年 3 月 12 日的 151 条地理身份。宿主开局按有效期激活其中 148 条，包含属地及其他非独立身份。另三条 `cshapes_gw_552`、`cshapes_gw_5518`、`cshapes_gw_5519` 至 1 月 29 日才开始。在[地图管辖补表](../../world_map/historical/historical_authorities_1900.json)中分别对应 `map_authority:gw_552`、`map_authority:gw_5518`、`map_authority:gw_5519`。这三项跟踪公司管辖与后出快照的差异，不能倒推机构生效日或另加三份人口。
2. 补表中另列九项阿拉伯管辖关系，保留原 `map_authority:` 键。地方管理、名义主权和控制证据分别判断，不产生新经济单位。其余 `gap:` 键只供查找待厘定范围，含小国、殖民地、地方政权、租借地、争议区域和偏远岛屿。它们可能嵌套在已有范围内，也可能只代表部分实际活动。所列名称本身不证明独立性、主权、实控或人口。初次筛选参照[多年份索引](https://en.wikipedia.org/wiki/List_of_sovereign_states_in_the_1900s)、仓库[岛屿参考](../../world_map/historical/island_political_references_1900.json)和[统计范围](../../historical_population_1900/world_accounts.json)。跨年索引含时点错误，不能直接作开局证据。
3. [下级地区名录](progress/subregions.tsv) 收录 7,353 条参考记录。其中 5,372 条的文件名从 `data/world_map/historical/` 下取对应的 JSON。优先沿用英、法、德、俄的历史身份及全球二级矢量名录，其余按历史一级名录的 `entity_id::名称` 引用。不同层级、联合县、历史郡、自治市和面积近似记录不可相加。空编号表示未在该层建立编号映射。另 120 条沿用人口库的分区标识，为瑞士 25 州及半州、葡萄牙 21 区、罗马尼亚 32 县、台湾 6 县厅、阿根廷 20 处、毛里求斯 9 区及罗德里格斯岛、菲律宾 6 个图册省份。各自资料目录见来源列。只列可对应的历史分区，未把几省合列或普查遗漏余额当成行政实体。这些引用与统计范围重合，不累加覆盖数。另列 46 个西非官书分区，沿用 [1901 年统计](population/west_africa_returns.tsv) 的调查范围键。保护地和普查地理单元的口径分别标注，均未生成地图编号。按[1901 年地方表](population/british_census_local.tsv)另列 67 项马耳他及戈佐、纽芬兰及拉布拉多、巴哈马、特立尼达和多巴哥、英属洪都拉斯、斐济和罗图马、北婆罗洲及巴苏陀兰地方范围。岛组不等同法定行政区，罗图马同时有单列的调查任务。法属西非另增 86 项，见[元旦转隶](geography/west_africa_transfers.tsv)和[分区与城镇人口](population/french_west_africa_returns.tsv)。同一区的转隶与统计尽量共用引用，合报和城镇子项不另计。另有[关岛六个居民地和德辖马里亚纳七岛](population/marianas_census.tsv)，按 1901 年及 1902 年普查分列，前者仅计常住居民。按 1899 年两份美国战争部普查另列[古巴六省和波多黎各七部](population/antilles_1899_districts.tsv)。[153 城](population/antilles_1899_cities.tsv)与辖区有包含关系，城镇数不计入下级名录。锡兰另按[季报](population/ceylon_district_registers_1900.tsv)列九省、21 个登记区及[科伦坡九个街区](population/ceylon_colombo_wards_1900.tsv)。1901 年普查只列 20 个区，尼甘布的登记边界与普查范围有别。[海峡殖民地七处与马来联邦 25 区](geography/malaya_seats_and_districts.tsv)按普查地理与地方名录分别对照。四邦沿用原任务键。[马尔代夫](geography/maldive_divisions.tsv)另列 13 个行政岛组和马累四街区。[荷印特尔纳特驻扎区](geography/new_guinea_administration.tsv)另列新几内亚两区，行政区、控制官巡访与临时代管分列。荷属美洲按 1899 年末地方表列[苏里南首府与 12 区](population/suriname_settlements_1899.tsv)及[库拉索六岛](population/curacao_islands_1899.tsv)，圣马丁限荷方。波纳佩五个首领辖区和其中两处地方辖地共用[原组织名录键](organizations/pohnpei_nanpei.json)，上下级不相加。另据[法属海外地方资料](population/french_overseas_localities.tsv)列法属圭亚那 15 公社、留尼汪 21 公社、马提尼克 10 市镇、瓜德罗普三个属岛或群岛和圣皮埃尔密克隆三处居民中心。法属圣马丁与圣巴泰勒米沿用任务键。另据[丹麦年鉴](population/danish_dependencies_1901.tsv)及 [Trap 丹麦地志](https://runeberg.org/trap/3-5/0878.html)列冰岛三个普查分区、格陵兰西岸南北两个监察区、丹属西印度三岛和法罗六警区。格陵兰南东合报及城市行不作新增下级区。[英国王室属地](population/british_seas_1901.tsv)列马恩岛 6 区和 17 教区、泽西 12 教区、根西 10 教区和 4 个属岛，镇与教区同址不另增城镇索引。苏格兰[八市](population/scotland_1901_cities.tsv)中七市沿用市镇名录，另补马瑟韦尔和[八市的 86 区](population/scotland_1901_city_wards.tsv)。
   按原表续列 171 条。西班牙[加那利九十市镇](population/canary_municipalities_1900.tsv)的引用为省号与原市镇号，省在名录中已有记录。七个司法区和按岛汇计均不增加计数。[法属阿尔及利亚](population/algeria_districts_1901.tsv)三省十七区沿 1901 年报，初报和修订表同名省不重复，文武辖地总数与区数不相加。[科塔十五区与贾拉瓦尔五区](population/kotah_jhalawar_subdivisions.tsv)只列 1901 年普查具名项，科塔另两项合报未拆。西属几内亚按[五岛](population/spanish_guinea_1900.tsv)登记，巴塔和圣胡安角据点不当作正式行政区。
   [西太平洋名录](geography/western_pacific_districts.tsv)另收 1900 年版英属新几内亚五处驻地治安官辖地、斐济两自治市和有具名记录的十一处省级辖地。两市不充十七省的缺数。[大洋洲辖区](geography/oceania_districts.tsv)另收瓦利斯和霍恩两岛组、塔希提总督所涉五个分设岛群、帕皮提和两个保护岛、德属五处行政司法辖地、新喀里多尼亚改制后三辖区。各项只列原报范围，不将后出勘界或普查地理倒置为元旦的有效辖境。上级、居民地、驻员辖地和岛群之间存在包含关系，不能据条数换算地域或人口。
4. [行政索引](progress/administrative_links.tsv) 根据[自然属性表](../../resource-geography/district_natural_traits_1900.json)所用 9,058 个编号连到[编号注册表](../../world_map/historical/admin_id_registry.json)。其中 `catalogue` 为 1,429 个既有名录键，`qing_proxy` 为 11 个以现代行政参考合并的清代名录键，`coextensive` 为与阿拉斯加、夏威夷、纽芬兰和六个澳洲殖民地对应的 9 个整区键。另有 `modern` 7,448 个现代参考回退及 `polity` 161 个政治整区回退。注册表另存 671 个未在自然属性表使用的现代键。这些数目不衡量历史边界准确率。8,722 个资源表市场归属仅作索引，不能代替统治关系。未改编号、栅格或水陆界。
5. [人口范围](progress/population_scopes.tsv) 为 v45 继承链中 1,470 条统计分区引用。名称来自历史统计口径，地点绑定不是市界相等的证据。澳洲六殖民地共用统计根并各有分区。卢森堡的旧根名不反映政体。波斯尼亚、黑塞哥维那共用一份区域统计。人口根、上下级、城市、港口和常住人口不能相加。经济根重分配见[政治与人口口径](../../../docs/historical-1900-polities-population.md)。

## 跨地区资料的口径

[毛里求斯和塞舌尔电缆价目](transport/mauritius_seychelles_cable.tsv)给出 1899 年按目的地及路由计收的每词报价。价目不能推出两地直接连接，沿途接入、实际线路和启用日期须另取当地记录。表内 Northern Rhodesia、Southern Rhodesia 的开局管辖只对应[罗得西亚三项](geography/rhodesia_administration.tsv)。[西非人口报告](population/west_africa_returns.tsv)将伊巴丹与奥约列作一省合报，其他地区依各自统计时点及辖境处理。[海峡殖民地](population/malaya_scope.tsv)的市镇、辖区及开局经济根按不同统计范围留录。[南部非洲社会组织](organizations/southern_africa_civic.json)以开普为主，其他地区仅据具体往来登记。

[古拉拉、图阿特和提迪凯勒特](geography/saharan_oases_history.tsv)各设一个待厘定范围。三地的地方议事会、摩洛哥苏丹委任及法军实际进驻无法按 430 整幅或其旧索引统一归属。资源、产业、经济和交通的 algeria 表按 local_task_id 读三地，旧 task_id 仅供原图查找，合报不重复计。此次名录由 515 项增至 518 项，先前快照保留原分母。

[分区人口](population/saharan_oases_summary.tsv)、[1906 年 3 月年龄性别及原报分类](population/saharan_oases_age_1906.tsv)及[回历 1323 年出生死亡](population/saharan_oases_vital_1323.tsv)各有分母。马丁第 215–216、218–219 页按当地人生阶段大致对应至 12 岁、13–18、19–28、29–45、45 及以上，45 岁两端照原报。男性和女性使用同一估计界线，女性另在第 220 页重分类表有异。原报社会类别仅留法文史料名，» 为印表记号。各区小计、领地行和原列值照录。回历区间按原著换算，图阿特有 6,588 人缺出生死亡记录。

[葡属东非](geography/jurisdiction_candidates.tsv)新列巴鲁埃王国，沿 518 项快照增至 519 项。[特许公司分区](geography/mozambique_company_districts.tsv)按 1899 年刊本所述 13 处名义区列下级索引，含 1898 年初已裁去唯一岗位的 Barué。公司没有划定这些边界，不能将名义区与实际王权相加，也不能据名录推定开局在职或设治。[城市与征税所及人口](population/mozambique_local_returns.tsv)分列旧估、普查与按税反推的原著约数。

[尼亚萨公司辖区](geography/nyassa_districts.tsv)以 1894 年四县、1898 年奔巴、1899 年 Medo 六项计下级参考，1901 年起新设的五县只作异期对照。1903 年[伊博县 29 聚落](population/nyassa_ibo_villages_1903.tsv)另计下级索引，沿登记册原序，不能作元旦行政边界。原表把居民数注明为约数。[三组征收处](population/nyassa_ibo_registers_1903.tsv)和[昌加内 28 屋明细](population/nyassa_changane_huts_1903.tsv)重复同批人户，均不加计下级。原表短横按零，女童栏被书缝遮挡者留空，非儿童年龄表。

[葡属安哥拉两版名录](geography/angola_districts.tsv)按 1896 年总督辖省五区、刚果区五驻地和七派驻地、罗安达二十县、本格拉六县三长官区、莫桑梅德斯七县，合计 53 项下级索引。卡宾达、卡孔戈在飞地，刚果区另有飞地以外辖境。1903 年版新列七项只作比较，含 1901 年分出的韦拉区。后版列出的军站及原书作者另拟的分区均不充作独立元旦行政区。[罗安达与卡宾达人口](population/angola_local_returns.tsv)区分城区、飞地及全省推计。

[下刚果勘界记录及隆达约](geography/congo_portugal_delimitation.tsv)的 29 条具名村落按 1893 年 4 月 18 日勘界记录入下级参考，其中卡宾达 12、诺基葡方 8、刚果自由邦 9。葡文地志误分的 Spita-Gagandjime 按法文和英文合计一村。另一个称为 Nokki 的地点、河岛五组、1891 年里斯本约九个内陆地方政权均未另计村。与 1891 年同日的布鲁塞尔约、1894 年两份批准声明对照，未把外部划界当成内陆执政。

[刚果自由邦十四区](geography/congo_districts.tsv)按 1898 年元旦统计，另列[十一个分区](geography/congo_zones.tsv)，含当年 7 月转隶的 Kabambare 与博马区内的 Mayumbe。1895 年令列十五个区名，卢阿拉巴与开赛已合报。[124 处主要聚落](population/congo_localities.tsv)中 Palabala 与葡刚勘界的 Palaballa 按可能同地只计一次，新增下级索引 148 项含区及分区。总表列有欧洲人居住的 265 地，未具名的不增索引。[居民登记与博马城区](population/congo_residents.tsv)区分原报的非本地人、欧洲人口、外籍与当地全体居民。马塔迪区及金沙萨的原书异数分列，不勾稽补差。拉多租地另附雷贾夫一处，已含在当地逐条记录。

[法属刚果分区](geography/french_congo_regions.tsv)按 Petit 第二卷 1902 年刊本列六区域、直属利伯维尔圈及九个附列名称，其中三个仅以括号列名，分圈或驻地待证。加蓬与刚果两幅共用一个总署，跨幅的 Loango 沿原书整组列一次，未按分幅复算。[1898 年学校](population/french_congo_schools_1898.tsv)按办学组织原序录 39 行，» 记零，跨幅联合键只对应一份原报。教区不作行政区。逐校表尾 57 所、正文 52 所、后出 Petit 转述 42 所均报 2,654 人，师资各栏照录，未将异文相加。[总表与利伯维尔](population/french_congo_returns.tsv)保留全辖人口估计上限及当地分项，近郊人数未算作城区实报。

[阿哈加尔、阿杰尔与廷杜夫](geography/jurisdiction_candidates.tsv)各列一个实地范围，沿 519 项快照增至 522 项。3007、3004、2993 和市场 430 保留原图检索，不表明开局当地实控。加特沿奥斯曼原键，驻防与贾奈分列。[营地与绿洲](population/sahara_encampments.tsv)按原报保留帐篷数与持械能力，四项与 sahara_ahaggar_herds 同一来源，营地、家族、可持械人数不混作总人口。数字以原书约数计，同值两端不提高精度，空格未报。Tedjehé-n-Efis 有全组上限及三地内数，不能重复加总。廷杜夫房屋数记录在袭击以前，贾奈系六处合报。

[阿哈加尔关系名册](population/ahaggar_family_registers.tsv)据 Benhazera 第 140–143、170–172 页。以 1905 年调查为背景的 1908 年刊本，两表各限贵族，54 和 28 是原序条目数，不代表住户总数，不另算村落或编制。亲属说明中的数字指本表序号，另一表明列组名。婚姻按原书直述，配偶栏含亡故及离异者。明确无子女才填双零。空格可指未报、无法确定总数、只有个别亲属关系等。前婚子女、异地和同住另记。Abbah ag Emmed 两处同名且妻族对应，Ichadh ag Ouankila 两处同名而婚姻不合，暂不汇总。

[沙里河及乍得湖附近](geography/chari_authorities.tsv)按原报分列 17 处，含旧都、王廷、驻地、沿途村镇和后出教团据点。卡涅姆的授职、留兵及异议同作一个待厘定范围，原 522 项增至 523 项。法德 1894 年 2 月 4 日议定书（[Hertslet II 第 198 件](https://archive.org/details/mapofafricabytre02hert)第 658–660 页）以沙里河至湖及可航主汊为界，保留经差调整，未证明两国分别控制沿途城市。英法 1899 年声明另见第 796–797 页。地名挂靠仅指查找路径，尤其库塞里附近的村庄，不能由行程直接确认驻军。[人口分项](population/chari_localities.tsv)保留估数与迁移。迪夸名录归属未解析，城、驻军和营地不能累加。

[喀麦隆四区及驻地](geography/kamerun_districts.tsv)按 1900 年《哥达年鉴》和 Fitzner 1901 年版列四区，首府另列一处政厅台地和六村。原法令作 Kamerunstadt，航程作 Kamerun-Stadt。[五期定居者](population/kamerun_residents.tsv)保留表内横线及合计，[1899 年身份及职业](population/kamerun_occupations_1899.tsv)德国籍明定 1 月 1 日，其余据表末说明归年，未推定同日。英国籍分项 37 人，国籍表列 36 人。原报各年合计与分项不尽相符。

[喀麦隆地方名录](geography/kamerun_places.tsv)沿 Fitzner 第 94 至 118 页分组，146 行中新增 139 个下级地点。首府复用开局地点，Bonambasi 村与同名分站只建一键。Abo 名录中的 Mbombo、Bonaku 未断定与 Mungo 河畔站和首府村落为同一地点，暂不另计。已撤两站和临时撤站 Lobe 不列入下级，Yoko 和 Ngoko 分别于 1899 年 4 月、3 月设站，仅按名录篇章列在 Kribi 之后。经营点和村名属地方资料，名录引用的关系不当然构成行政隶属。[分地居民、学校和教会](population/kamerun_local_returns.tsv)原列全镇、分国籍、机构学生和含分站合报，不逐列相加。首府 174 人仅为欧洲居民，未作全城人口。

[多哥沿海两区、内地五站区及三个附站](geography/togo_districts.tsv)按 1901 年手册分区，沿海两区另有 1900 年名录。英德关于中立区的协约在 1900 年 2 月 16 日换约，不能用后定边界说明元旦实控。[逐年年初在地外来居民](population/togo_residents.tsv)及[职业居住地、城市异说](population/togo_enumerations.tsv)列 1899 年初 118 名在地德籍与外籍者的两类分组。洛美 52 人是其中一个居住地分项。Hassert 地理志 1899 年版报全镇约 4,000 人，英法维基年表另列 1900 年约 3,000 人，逐项依据待查。

[多哥地方名录](geography/togo_places.tsv)列 78 行，按地点关系新增 72 个键。洛美、Kpandu、Bassari 用旧键，Kpando 沿原报回指 Kpandu。政府学校 1898 年自小波波迁 Sebbe-vi，按原书挂靠 Sebbe。Aufoe 的拼法及站址未定，不加新键。Ho 附近平原的 Sokode 与北方同名站分列。[逐地原报](population/togo_local_returns.tsv)列 129 项。Kratschi 和 Kete 分别报告人口及小屋，政府站另列。Sansanne-Mangu 旺季商旅不作全城人口。村落房屋与教区学校分开，未按屋数推户数或人数，附站不与总报相加。

[德属西南非洲区署与邻区](geography/southwest_africa_districts.tsv)登记六个行政区，三个司法区仅存驻地联系，另列两处温得和克聚落与开普殖民地沃尔维斯湾两地。1890 年条约规定港区南界争议段未决时中立。[1891–1900 年居民表](population/southwest_africa_residents.tsv)和[元旦职业表](population/southwest_africa_occupations_1900.tsv)仅及原报德籍和外籍者，横线照录，空格为该年无栏。1900 年全项 3,388 人内含成年男性 2,146 人。职业表德国籍分项少 3，矿工逐行共 7，原总栏 10，不将差额强补至某格。两表对瑞挪、俄芬及其他人群合分不同。职业不外推给全境人口。[地方分项](population/southwest_africa_local_returns.tsv)不合并外籍数、原报居民类别、房屋、教会成员。

[西南非洲地方首领与旧约程序](geography/southwest_africa_jurisdictions.tsv)按手册正文、卷末名录及 1898 年末区署训令分列。社区、管辖关系与官站驻地各有含义，名录不作为聚落重复计数。1899 年赊账规例的暂缓公告在两份官文中相差一天，另见[条约、牧地与诉讼](geography/jurisdiction_candidates.tsv)。[社群与聚落分录](population/southwest_africa_communities.tsv)沿用原书史称及 Mann、Seelen 等不同单位，空格表示无明数或该格未重申单位。迁俘、分支、席屋、驻地国籍和全社群约数不相加。

[西南非洲聚落与驻地](geography/southwest_africa_places.tsv)按 Fitzner 原书六个行政区的分章联系，不把驻地一律升为辖区。覆盖温得和克、吉贝翁、基特曼斯胡普、斯瓦科普蒙德、奥马鲁鲁和奥乔六章。原文跨页沿用同键，先前已录的大、小温得和克不再建键。第 175 页的 Aub 与第 169 页 Ongeama 别名相同，先留无键分项。[在地分项](population/southwest_africa_local_returns.tsv)与[社群](population/southwest_africa_communities.tsv)互见。第 173 页 Okahandja 会众 1,320 内含驻地 600。第 186 页 Berseba 会众 1,138 含受洗儿童，另报可领圣餐者 440；手册该地 Khauas 与第 138 页分支沿革不一致，原留待核。外地邮程、附站名、国籍小计、校舍与会众均不增计驻地。

手册索引分别合引 Heusis 和 Okombahe 的两处记录。各地共用一个检索键，保留两次列报的章节和数字。Grootfontein 和 Rietfontein 各有不同地区的同名地，按 Geigab、Upingtonia 与南部教站、北部往 Ngami 湖哨站分列。Amboland 的 Omupanda、Ondjiva 教站暂不挂奥乔区，任务键仅指德文资料来源。Ovakuanjama 约 25,000 至 30,000 指整个社群，未计入德方区域总人口。1901 版铁路站及其他地点名单均保留原版时点，未据此推定各站 1900 年初通行。

[德属东非分区](geography/east_africa_districts.tsv)依 1901 版手册概表与逐区章节登记八个区署和十四个驻站区，附录林迪和米金达尼在 1899 年 6 月合并后的三 Wilayet、十六 Kreis 和一个独立列项的 Stadtkreis。分署不重复计，同名治所与政区别列。[三处人口](population/east_africa_local_returns.tsv)中的达累斯萨拉姆约两万、Wilhelmsthal 约两百和 Kisaki 1899 年元旦 330 均指当地条目。基翁加河口以南的德葡实界另据法规汇编 II 第 124 项原文，1895 年现场确定与 1896 年移置一处界桩分列。

[大湖地区的王廷与地方辖地](geography/great_lakes_authorities.tsv)分列尼安扎王都、周边省份、首领辖地与布隆迪境内的德方驻站和教站。1898 年到访与后年所称的设站或分治日期不能等同。[人口与社群分项](population/great_lakes_estimates.tsv)区分全国估数、教站周边两小时行程、教士和劳动时间，未分摊经济控制。达累斯萨拉姆异址首府的资料关系见[专题](../../../docs/historical-1900-polities-population.md)。

[乌干达保护地与各王国](geography/uganda_local_divisions.tsv)收布干达 1900 年 3 月约 20 县、托罗 6 月约 6 区、安科莱 1901 年约 10 项 12 地和布尼奥罗 12 地方分区。50 个原报范围只按其各自时点登记，边地及跨王国同名处未作互斥地块。英国 1894、1896 年公告、王廷与英方机关迁置另见[管辖表](geography/jurisdiction_candidates.tsv)。[人口各项](population/uganda_local_returns.tsv)分门戈七山估计、布尼奥罗行政区上限和布索加语言群估计。

[英属东非 1897 年分省区表](population/east_africa_protectorate_1897.tsv)保存专员报告第 26–27 页原栏和各级合计，原文分类只反映当时编表口径。空格为未单报，末栏是印刷数。未直接治理区 115 万为猜估，内地资料也不及沿岸。Kitui 原行分项比印合计多一千，未按上级数改写。[分区与驻地](geography/east_africa_districts.tsv)兼及维图两名地方官的驻地。[城镇、各人群和市场点对照](population/east_africa_local_returns.tsv)中蒙巴萨镇依 Newman 第 127 页约两万人，同期航海志 1.5 万至 2 万。岛、区和未明范围的 24,711 人原表各自保留，原表欧洲人与英属印度人两项小计均异于逐栏之和。表中各层不得相加。德属东非达累斯萨拉姆另有 1899 年约 1.5 万的海军补报。

## 当前进度摘要

12 月 28 日以 `8c09069` 接续。[原始空白 57 项](progress/gaps_8c09069.tsv)按稳定键追踪后续分项，分属南欧 1、俄罗斯及北亚 1、东亚 2、东南亚 11、南亚 1、中亚 2、西亚 3、北非 2、西非 12、中非 1、南部非洲 2、北美洲 1、中美洲及加勒比地区 1、南美洲 6、澳大利亚及新西兰 1、其他地区 10。基准 524 项中已调查 467，至少部分有据 461，完整 0。下级及统计参考交叉去重后有材料 2,207 项，分组见[增改统计](progress/record_counts.md)。

### 12 月 27 日末批归账

- B114 的吕宋铁路[账目 14 行](economy/luzon_rail_accounts.tsv)、[工资 80 行](economy/luzon_rail_wages.tsv)、[设施运量 49 行](transport/luzon_rail_operations.tsv)均归菲律宾群岛，经济和交通已有分项。B115 只存[战时通行线索](../../../docs/historical-1900-resources-economy.md)，1902 年主干里程不代填元旦。
- C109 将[加扎哨长](characters/gaza_district.json)与[尼亚萨征募差事](characters/nyassa_survey.json)分存，尚不能判同异。[萨韦教站](organizations/rwanda_white_fathers.json)用 `rw_isavi`，1900 年 2 月始设。[乌松布拉分站](organizations/burundi_stations.json)保留 `bi_usumbura`，`bi_kajaga` 仅作早期驻地。
- C110 将[比利时国家银行](organizations/belgium_smet.json)旧键 `organization:be_banque_nationale` 并入[财政表](economy/treasury_european_banks_1899.tsv)的 `organization:banque_nationale_belgique`，组织目录仍只计一条。上述末批不增已调查的任务或领域数。

### 十领域覆盖

下表以 [工作明细](progress/work.tsv) 为限，按任务去重。身份行按至少一个领域计入调查或有据，须十个领域均完整才计完成。分领域行按该领域计。调查数包含有据数，有据数包含能定位的修改和未接入的候选。后出快照与待厘定范围不算新的开局政体。各行彼此有交集。

| 范围 | 列入名录 | 已调查 | 至少部分有据 | 完成 |
|---|---:|---:|---:|---:|
| 所有任务 | 524 | 477 | 471 | 0 |
| 开局政体 | 148 | 148 | 148 | 0 |
| 后出快照与开局管辖对照 | 3 | 3 | 3 | 0 |
| 开局地图管辖项 | 9 | 9 | 9 | 0 |
| 待厘定范围 | 364 | 317 | 311 | 0 |
| 政治 | 524 | 384 | 384 | 0 |
| 人口 | 524 | 359 | 269 | 0 |
| 资源 | 524 | 169 | 169 | 0 |
| 产业 | 524 | 116 | 116 | 0 |
| 经济 | 524 | 161 | 161 | 0 |
| 交通 | 524 | 219 | 219 | 0 |
| 组织 | 524 | 130 | 122 | 0 |
| 人物 | 524 | 134 | 129 | 0 |
| 科技 | 524 | 89 | 89 | 0 |
| 军事 | 524 | 128 | 116 | 0 |

下级地区参考 7,353 条中，2,141 条对应已开展的分项调查，0 条完成。其中法国 16 省有[1899 年消费合作社价格](economy/france_cooperative_retail_1899.tsv)，仅计经济分项。美国部分另有[阿拉斯加普查区和夏威夷各岛分区](population/alaska_hawaii_1900_districts.tsv)，[80 行城村记录](population/us_1900_localities.tsv)及[社会原表](population/alaska_hawaii_1900_social.tsv)与其交叉。另计汉堡与符腾堡[工会驻址](organizations/civic_affiliations.json)，密歇根、威斯康星、俄亥俄及加利福尼亚四州矿区和阿根廷[圣克鲁斯牧业](resources/argentina_santa_cruz_stock.tsv)。弗吉尼亚、西弗吉尼亚的[煤矿](industry/us_virginias_coal.tsv)、哥伦比亚特区、日德九处地方参考仅按人口、舰船、矿业或任职等直接涉及分项登记。
统计分区参考 1,470 条中，283 条对应已开展的分项调查，0 条完成。西班牙[四十省年龄性别](population/spain_1900_provincial_age.tsv)和[四十九省婚姻与读写](population/spain_1900_provincial_social.tsv)同时列出下级行政区和统计分区原键，两个名录重合。人口范围表保留原统计父级，现行社会分布已分省。苏格兰 33 个民政郡按[原报盖尔语](population/scotland_1901_gaelic.tsv)和[城乡表](population/scotland_1901_residence.tsv)登记，只计统计分区。历史郡、市和民政郡界不直接互代。爱尔兰[五岁起读写](population/ireland_1901_education.tsv)和[市郡口径](population/ireland_1901_education_boundaries.tsv)对应 38 个统计分区、39 个下级行政参考。蒂珀雷里南北两区合用一个统计分区，其他地区一一对应。爱尔兰[128 镇](population/ireland_1901_towns.tsv)中 6 个郡自治市和 2 个市区沿用已有关联。另列[都柏林两种辖区与六市](population/ireland_1901_city_areas.tsv)，两区与城镇重叠。威尔士[五郡同界人口](population/wales_1901_county_scopes.tsv)与[语言原表](population/wales_1901_language.tsv)采用历史郡键，行政区和统计分区重合。旧分配见 c8faa66 同名 v46 快照。西班牙加的斯省[在场人数与休达分报](population/spain_african_possessions.tsv)另列，省级统计与行政身份使用不同键。菲律宾的六省和苏里高统计区均有[同名省域对读](geography/philippines_provinces.tsv)及[战后分项](population/philippines_1903_returns.tsv)。[两省市镇](population/philippines_1903_municipalities.tsv)不纳入元旦政区计数。爪哇、马都拉 17 个统计区新增[原报职业](population/java_madoera_occupations_1900.tsv)及[驻地人口](population/java_madoera_seats_1900.tsv)，17 区只在统计分区中计一次。

[法国内河跨境货重](transport/france_inland_international.tsv)按法国进出口方向列示。比利时和德国各只关联本国对应列，三方均仅计交通分项。

一个任务可含多个分项和多个时期。不同人口观察、地方层级、跨境线路、驻外活动及联合统计的范围不得彼此累加。这些数目说明本轮调查进度，未接入正式路径的统计不会改变开局。

见[政治、城市和人口正式增改明细](progress/formal_changes.tsv)和[分阶段去重口径](progress/record_counts.md)。快照只统计文件标明时点以前的分项工作，完成状态仍看分领域进度。

## 主要表

- [同地异名与保护关系](geography/opening_names_and_relations.tsv) 记录可写入既有数据结构的更正。[异地治所与统治关系](geography/jurisdiction_candidates.tsv) 需分别处理原地点绑定、实际管辖和名义关系。候选不会改变地图或组织状态。
- [人口资料](population/) 分开记原始人数、比率、居民及流量。表中出现的原始分类有时代局限，不能用宗主国、居住地、国籍或语言代替自报身份。
- [资源、产业、经济与交通](../../../docs/historical-1900-resources-economy.md) 分列实物单位、原产地、时点及与正式参数的差别。
- [组织、人物、科技与军事](../../../docs/historical-1900-institutions.md) 记录机构与任职者、技术和军务资料的来源及未接入范围。

[阿德拉尔五处聚落和三地群体](population/mauritania_oases_and_groups.tsv)中，城市与游牧联合体有交叉。两版条约、特拉扎与布拉克纳的首领议事及耕地争端见[管辖材料](geography/jurisdiction_candidates.tsv)。旧索引 430 可检索[莱夫里耶湾沿岸](resources/mauritania_levrier_coast.tsv)、[锚地](transport/mauritania_levrier_harbours.tsv)、[渔业](industry/mauritania_levrier_fish.tsv)、[多内行程](resources/mauritania_donnet_shore.tsv)和[海岸物产](industry/mauritania_donnet_coast.tsv)。未定实属的沿海地点和[展品](industry/mauritania_adrar_salt_exhibits.tsv)不转记西非腹地资源。

[埃塞俄比亚、厄立特里亚近年人数](population/horn_ethiopia_eritrea.tsv)中，亚的斯亚贝巴只用常住约数。阿斯马拉取同段两类估数。殖民地旧报合计的调查年次有异，另存[1905 年语言与宗教](population/eritrea_1905_distribution.tsv)。[奥萨三辖区和驻地](geography/awsa_provinces.tsv)据当地历史研究列出，驻帐与部族范围不相加。

[索马里沿岸站及港口](geography/somalia_localities.tsv)把桑给巴尔四处租管港、意方报告的七站、地方苏丹所辖港口和签约地分别列出。摩加迪沙用[1897 年离任报告](population/somalia_benadir_stations.tsv)的全城估数 8,000，两个城区分列仅共 7,000。另有 9,000 的传闻估计。部落辖区、租让界与驻站不相加。

[爱尔兰各郡及郡自治市宗教](population/ireland_1901_religion.tsv)记录 38 区、四省和全岛，不累加。四主类按各区比例写入开局，保留[改用地方统计前的全岛分配](population/ireland_1901_religion_previous.tsv)供对照。

[厄立特里亚行政辖区](geography/eritrea_administrative_returns.tsv)区分 1898 年划设与总督后来整编。[马萨瓦及四村](population/eritrea_massaua.tsv)、[塞拉埃 20 区](population/eritrea_serae.tsv)及[六地另表](population/eritrea_serae_localities.tsv)、[马雷布五区](population/eritrea_mareb_1905.tsv)保留原报宗教、村数、年龄性别和驻军范围。塞拉埃和马萨瓦未明确统计日，马雷布为 1905 年。13 个辖地及调查范围标签中两项有后出同名改区，按原键合列。三处塞拉埃组名不增列行政实体。

[葡属几内亚与富塔贾隆](geography/guinea_local_authorities.tsv)区分同名管区与市镇、廷博阿尔马米所辖三省和法方三行政区。原表中廷博、拉贝两条沿旧统计区索引。卡代不与 N’Dama 人口合并。[葡属几内亚估数](population/portuguese_guinea_estimates.tsv)保留面积与邻区密度、口述异数及后期茅屋税册口径，均不代填首府人数。

[葡属大西洋岛屿区划](geography/portuguese_atlantic_districts.tsv)并列佛得角九个市镇及治所、二十九堂区、两司法区，以及圣多美和普林西比行政区、区治和属地。市镇与全岛同名同域时，[各岛人口](population/portuguese_atlantic_islands.tsv)沿市镇键检索。圣地亚哥跨两个市镇，马约并在普拉亚，均增单岛统计索引。镇、岛和省的数字分别保存。

[大湖区驻地沿革](geography/great_lakes_authorities.tsv)以传教士著述区分米苏吉迁穆亚加和乌松布拉旧堂名在穆盖拉沿用。军站、教站与王廷按不同范围检索。[下奥拉基约及鲁卜哈利资料](geography/jurisdiction_candidates.tsv)另列艾赫沃尔城和上岸点，沙漠一项是跨区资料索引，沿 523 项快照增至 524 项。旧市场 7454、7460 不是统一行政区。此项不计入 160 项政体横查。

## 12 月 28 日原单进度

原单 57 项中已调查 10，至少部分有据 10，尚未开始 47。按[原单](progress/gaps_8c09069.tsv)的 task_id 查[管辖候选](geography/jurisdiction_candidates.tsv)和[分项](progress/work.tsv)。可用预设仅指已有依据的指定用途，待确认的控制、界线和人数不补值。暂不用的后出事实只限辨别时点。未改正式路径。

# 1900 年元旦的组织、人物、技术与军事史料

## 正式开局的范围

`rust/strategic-host` 的新局由 `formal_bootstrap/opening.rs` 建立。`OrganizationDirectory::load` 读取正式组织和政府席位，`finish_opening` 才会把名簿中的在职者登记为居民。旧 Godot 的人物、试验市场、演习和战场不作这些表的史实来源。

- `data/world_map/historical/government_offices_1900.json` 每人必须有独立 ID，同一政府内职称不能重复。英、日、美另有索尔兹伯里、山县有朋、麦金莱三位首脑，身份在 `formal_organization_registration/historical_offices.rs`。驻地是既有登记节点，不足以证明当日行踪。
- 恢复时 `formal_save_native.rs` 使用存档居民。`formal_bootstrap.rs` 的 `RuntimePerson::identity` 比对姓名、席位、出生年，`opening.rs` 的 `bind_historical_officer` 要求任职开局的首位人物存在。`formal_regime/governance.rs` 按居民身份筛选开局内阁，`governance/restore.rs` 比对存档中的创始内阁。既有人名与出生年即便有误，也要把更正意见与直接改写存档身份分开。上述为源码阅读，未做运行或存档试验。
- `civic_organizations_1900.json` 的成员数、法律和职业分类含场景估计。只接纳已登记政体、地区和名簿身份。`civic_organizations_1900.supplement.json` 对应 1 月 29 日的登记范围。正式社会组织入口不读此表，`tech_v2/opening_loader.rs` 会读取组织和政体标识。
- `navies_1900.json` 的舰队是合并估算，`ports.json` 与 `shipping_routes.json` 另管港口和航线。`data/formal/regimental_opening_stations_1900.json` 原有法国第 157 步兵团驻地。历史军费、兵力和舰历不能直接改成战力、燃料、库存、补给或战备值。
- `tech_tree_1900.json`、`data/tech_v2/opening_knowledge_1900.json` 和 `milestones_1900.json` 分别涉及技术目录、持有人和游戏达成条件。历史事例仅在有对应主题时关联，不新增达成条件、事件或能力。

## 候选资料的读法

`data/staging/historical_1900/` 下的 `organizations`、`characters`、`technology`、`milestones`、`military` 分别保存机构与职务、人物、技术应用、历史事例和军事记录。这些表不接入启动或存档。各表顶层的 `reference_date` 是研究基准日。编纂、出版、查点、当选和到任日期各有自己的含义。

- `polity_id` 沿用政治单位表。`task_id` 对照同级 `progress/identities.tsv`，含 `gap:` 的任务没有据此取得政体身份。`district_id` 是已登记地区。`government_reference_id` 只作地区归类，不能据以推断任命权或内阁资格。
- `organization_id`、`person_id`、`office_id`、`site_id`、`record_id` 分别识别组织、个人、职务、地点和观察记录。新 ID 只在候选表内有效。企业优先复用工业表 `sites.key` 对应的 `organization:` 身份。一个人可兼多职，同一职务可有历任人。只有明确记载上下级时才填 `parent_id`。
- `name_original` 可为当时名录的爵称、缩写或历史拼法。`name_zh` 为中文名称或译名。生卒与亲属信息只作传记资料，家庭成员未按亲属名自动建人。人物的 `opening_office` 表示有基准日前后依据的职务。`reported_offices` 是同期名录所载，仍可能有代理、调动或未到任。`appointed` 是任命，`from` 是开始任职，`elected` 是当选。日期仅知年或月时不补日期。缺项不代表零。
- 表内 `source_ids` 对应本文件顶层 `sources`，章节锚点、页码及原表行名共同定位资料。各记录优先采用原始事实和当地部门数据。参考书出版于 1900 年不保证记载的是元旦当天。

## 资料批次与遗留

**瑞士**　`swiss_federal_council.json` 和 `swiss_federal_departments.json` 按德、法文《瑞士历史辞典》人物条目、人物传记和德文联邦委员年表关联 7 位委员及 7 个主管部门。原政府表复用 5 人，末尾补入 1899 年 12 月 14 日当选、1900 年 1 月 1 日上任的孔泰斯与吕谢。豪泽尔轮值主席并掌政治部，米勒回掌军事部。同期《哥达年鉴》[瑞士篇](https://archive.org/details/almanachdegotha00unse_81) 的委员会名单明列 1897 至 1899 年，保留为换届前参照。州、市任职及机构预算仍欠。

**英国殖民部名录**　`colonial_offices.json` 与 `colonial_officeholders.json` 据 1900 年第 39 版 [第 xx 页](https://archive.org/details/colonial-office-list-1900/page/n38/mode/1up)和[第 xxi 页](https://archive.org/details/colonial-office-list-1900/page/n39/mode/1up)列 56 位新增候选人物、58 个具名职务，未复用既有政府人物 ID。加拿大各省省督及纽芬兰另联 8 个既有行政区。名录中的 `took_office_recorded` 指到任日期见载。米尔纳和奥布赖恩各兼一职。按原表区分到任有载、仅载委任和只列姓名，薪额与津贴分开。爱德华王子岛一项到任日期早于委任，暂未采用。纳闽只知 1900 年到任，蒙特塞拉特只知元旦委任。两者不能认作元旦已任。维多利亚与海峡殖民地总督姓名空栏，未由副职或相邻行补入。全名、任职终点及代理情况仍需当地档案复核。

**新西兰**　`organizations/new_zealand.json` 和 `characters/new_zealand.json` 详列 19 个机构、10 位新增候选人物，另复用殖民部名录的总督。两次行政会议名册分别为 1899 年 4 月和 1900 年 1 月 23 日，另据国家传记辞典追溯 1899 年 12 月人事变化。众议院两组投票另见 `new_zealand_elections.json`。普通选区投票率的分母排除无竞争选区，毛利选区另有四席，不能以 1896 年普查总人口代替选民数。

`new_zealand_coastal_lights.json` 关联海事部和既有灯塔技术身份，28 个应用地点、1 个在建地点。斯蒂芬斯岛灯光周期两版不一，未采信具体值。`military/new_zealand.json` 分列两版名录中的 11 个部队类别或地区分项、15 个财政年度的实际支出、第一支赴南非分遣队出航记录。常备编制与志愿队所报人数、学员与现役、出航与驻地分读。没有精确元旦点名册或逐舰服役资料。

**跨国军政统计**　美国《世界年鉴》1900 年版[第 352 至 354 页](https://archive.org/details/worldalmanacency1900newy/page/n389/mode/1up)的统计系汉密尔顿按 1899 年 12 月美国陆军部所存资料汇编。陆军 25 栏见 `army_establishments.json`，另在 `army_recruitment_1897.json` 收录 5 国 1897 年兵役登记。英国陆军表截至当年 7 月，印度与英国两栏可能交叠。海军 22 栏见 `naval_returns.json`，瑞典与挪威分栏。两表都保留原书口径，荷兰等国分项与合计有出入。清军概数未细分军制，日本战列舰未分在建和在役，比利时的炮舰归属待查。未收战时预测。另有 `reported_rifle_names.json` 41 个国家或军种行索引，供转查当地军械史用，不能直接证明具体型号或配发范围。四表合共 93 条历史记录，不增加任何作战单位或装备实例。

**国际组织和计量合作**　`organizations/international_bureaux.json` 内有 25 个机构、部门或考察队，包括年鉴专章及计量合作涉及的大学、企业和实验单位。`characters/international_bureaux.json` 录 11 位新增人物。比利时外交部另关联正式政府表的法弗罗，未复制人物。国际铁路运输局的年鉴名单仍列德罗兹，但[瑞士历史辞典](https://hls-dhs-dss.ch/fr/articles/004637/2006-02-14/)确认其 1899 年 12 月 13 日已去世，现任者留缺。纪尧姆的卒日按瑞士辞典，附诺贝尔奖旧传记的异文。

`milestones/international_agreements.json` 记录邮政、电报、计量、知识产权、禁止奴隶贸易、关税出版和铁路货运的 18 项公约和机构沿革。凡非初签方名单，均按编纂时的列名范围读。`technology/international_telegraph.json` 收 25 处享有条约便利的地区与 4 处另列的接网地区。两类都不能据以确认技术所有权或元旦服务范围。

`technology/metrology.json` 有 12 项研究、制造、标准和应用记录。[迈克耳孙原文及附录](https://archive.org/details/dterminationex00mich)记录从沃尔瑟姆制造到克拉克大学试用、塞夫尔安装和比对的分工。[纪尧姆回忆](https://www.nobelprize.org/uploads/2018/06/guillaume-lecture.pdf)第 464 至 465 页引 1899 年 9 月 13 日的信，记录法国试制的因瓦丝用于斯瓦尔巴考察的基线测量。考察站没有据此取得主权或行政身份。

**英国海军名册**　英国海军部 1900 年 1 月版[扉页](https://archive.org/details/navylist1900/F1NavyList1900Jan/page/n7/mode/1up)明记校订至 1899 年 12 月 18 日。[第 812 页](https://archive.org/details/navylist1900/F1NavyList1900Jan/page/n856/mode/1up)还有生效日期延至 1900 年 1 月中的人事命令。未提前采用接任者。与正式表的五支英国舰队没有一一对应关系。

- `royal_navy_commands.json` 记 15 个指挥范围或单位，`characters/royal_navy.json` 记 32 位新增候选人物。香港、牙买加与马耳他的将官同时见于舰表和岸勤名单。表中将旗、舰长与挂籍是不同关系。
- `royal_navy_vessels.json` 按[第 216 至 219 页](https://archive.org/details/navylist1900/F1NavyList1900Jan/page/n247/mode/1up)列 188 个独立舰名，Hussar、Nymphe 的返航命令与原编组分列。此数包括训练、接收、测量等用途，远未涵盖全海军。单舰资料另参第 220 页起按字母排序的名录，其编号仅用于找人。各舰职能、编役、制造和元旦所在位置须分别追索。
- `royal_navy_establishments.json` 收[第 433 至 439 页](https://archive.org/details/navylist1900/F1NavyList1900Jan/page/n467/mode/1up)的 20 个船厂表条目、14 个给养条目和 25 个医疗条目，含皇家印度海军孟买、加尔各答两厂。不同职能可同址。加拿大哈利法克斯只联当地港口，城市表中同英文名的点在英格兰。

**美国国务院与驻外使节**　`organizations/us_department_of_state.json` 增列国务院这一部门。`characters/us_diplomatic_service.json` 据[国务院历史办公室任免资料](https://github.com/HistoryAtState/pocom)、[同期年鉴薪额表](https://archive.org/details/worldalmanacency1900newy/page/n457/mode/1up)及法文《哥达年鉴》录 35 位新增候选人物和既有国务卿约翰·海。共 41 项职务，含本部 4 项和 37 项驻外职务。另有 6 人关联国会生平编号和开局前议会经历。

同一人兼驻各地只录一笔薪额。哈迪已向希腊履职，同时获派塞尔维亚与罗马尼亚，但后两地在元旦尚未递交国书。另有阿根廷和埃及两地的新任尚未正式履职，奥斯曼宫廷使节于 1899 年 12 月 20 日离任。这五项仅作排除说明，未据此增加人物或推断使馆空缺。

**日本电力与通信**　四个目录下同名的 `japan_electric_industry.json` 录 12 个组织、10 位新增人物、30 项技术及应用、4 项地方里程碑史例。组织包括美国西部电气在内，三吉电机工场只作出售前的历史身份。东京电灯经营供电，东京电气制造灯泡，日本电气以通信设备为业。三者分别登记。

- [日本电气七十年史](https://jpn.nec.com/profile/corp/history/pdf/history-70.pdf)第 17 至 21 页分列电话申请数、实际开通数和交换局设备。第 36、43 至 50 页分别是 1898 年合资会社和 1899 年株式会社。后者创立时西部电气一方的 216 股由两名董事持有，前田武四郎职称按该书而录为监事。
- [冲电气年史](https://www.oki.com/jp/Home/JIS/Profile/120y/pdf/OkiH1_4.pdf)第 22 至 23 页有扩建记与三年产量。大阪电灯年度表的装灯数和电动机马力分列。两组年度子项均不另计独立对象。前者记在企业改组前的工厂名下，后者未把马力折为电机台数。
- [蹴上发电所分期表](https://www.kepco.co.jp/corporate/pr/2016/__icsFiles/afieldfile/2016/09/12/0912_1j_02.pdf)将 1891 年部分投运与 1897 年一期竣工分开。上野博览会电车演示与[京都伏见线营业](https://www2.city.kyoto.lg.jp/somu/rekishi/fm/nenpyou/htmlsheet/toshi28.html)另记。伏见线初期车辆数有异说，留缺。技术记录里 `site_id` 是候选厂址，`related_milestone_id` 只对应主题。

**矿山、大学与钢铁工业**　`japan_iron_mining.json` 分表录 13 个组织、13 位新增人物、16 项技术和产业史记录、5 项里程碑史例。含德国好望公司的订货与技术传入、釜石官营到民营的转折、八幡筹建、台湾金矿经营与矿区信仰。分厂计为组织条目，不增加独立企业数。田中安太郎 1901 年才承袭父名，父子分别登记。

- [日本钢铁协会刊物](https://doi.org/10.2355/tetsutohagane1915.16.3_270)第 272 至 273 页与[明治工业遗产资料](https://www.japansmeijiindustrialrevolution.com/en/site/yawata/component01.html)均记八幡一号高炉于 1901 年 2 月投运。1899 年落成的是本事务所。1901 年和 1903 年的两条投产史例标为 `later_reference`。没有以设计产能推算出货量。
- [新北市立黄金博物馆《金瓜石神社与山神祭》](https://www.gep.ntpc.gov.tw/files/file_pool/1/0G252699153376675762/金瓜石神社與山神祭電子書.pdf)第 12、17、20 页分别说明矿区分置、事务所作业与神社沿革。1896 年取得矿权，1897 年 10 月 15 日开始经营，1898 年 3 月 2 日神社镇座。
- 两组日文传记中，改历前生辰仅有单一出处或有异说时，`birth_date_reports` 同时保留原历和资料所载公历。北垣国道的[国会图书馆传记](https://www.ndl.go.jp/portrait/datas/6457/)记天保七年八月二十七日，日文传记作八月七日。和田维四郎的[馆传](https://www.ndl.go.jp/portrait/datas/428/)与[东京大学博物馆](https://umdb.um.u-tokyo.ac.jp/DKoubutu/FWada/hajimeni.php)亦相差两天。两人只取生年。大岛道太郎职务变更月存异，野吕景义的生年和受聘年均待考。
## 不丹

[《昆色尔报》人物年表](https://web.archive.org/web/20240724204543/https://kuenselonline.com/gongsar-ugyen-wangchuck/)与[英文人物条目](https://en.wikipedia.org/wiki/Ugyen_Wangchuck)均将世袭王政起点置于 1907 年 12 月 17 日。正式表显示名改为不丹政府，沿用既有组织和人物 ID。廷布仍是登记点。乌颜·旺楚克的职称通萨本洛指地方长官。人物候选 `characters/bhutan.json` 保留帕罗、通萨两次任职的不同起年说法。

## 马来半岛与海峡殖民地

五个专题目录的 `malaya.json` 共用人物和机构 ID，均为候选。[1900 年商政名录](https://archive.org/details/directorychina1900)逐页定位到 `d` 后的印刷页码。[Jennings’ Guide](https://archive.org/details/jennings-guide-to-singapore-penang-malac)的时刻、价目和厂商广告用 `j` 标识。州、城和跨辖区业务分别以 `local_task_id`、`seat_id`、`other_task_ids` 补充。无独立城市键的地点保留原刊地名。

- 霹雳、雪兰莪、双溪芙蓉和麻坡铁路线对照 `transport/malaya_rail_scope.tsv` 的 `operator_id`。霹雳兼管威省部分线路。1901 年 6 月 21 日《霹雳政府公报》刊登斯普纳改任联邦铁路总经理的任命，生效日是 1901 年 5 月 15 日。麻坡机车厂号随订单记录，无法据此确认交货。
- [名录第 515 页](https://archive.org/details/directorychina1900/page/n593/mode/1up)右栏 J. C. Campbell 兼任麻坡铁路车务和机车主管。左栏 Inchi Mohamed Arif b. Yahya 管王宫。海事署所列两艘炮艇与右栏军事编制各记一次。四所学校按名录栏头和教学类别区分，校名沿革待核。
- 新加坡两家轮船公司董事有重叠，各自保留经营地址和人员。Lee Cheng Yan 和 Lee Choon Guan 父子未核准汉字本名，暂只录原刊拼法。[父传](https://www.nlb.gov.sg/main/article-detail?cmsuuid=c0622c4c-33b7-4ce4-a575-b24088692b38)所记退居幕后早于[子传](https://www.nlb.gov.sg/main/article-detail?cmsuuid=b9416945-ab4f-4b00-bb51-bb182b616267)所记独资继承。轮船公司初创船额不能用作元旦运力。
- [黄亚福藏品目录](https://iseas.edu.sg/wp-content/uploads/2015/07/Wong_Ah_Fook_Collection-A_Descriptive_Catalogue_website.pdf)第 xxi 至 xxiii 页，结合原契 VI/1、VI/2、VI/6、VI/8 的编目说明，区分建造、地契、包税、捐赠。目录换算的生辰月日有疑，保留原文。陆佑生年、惹化就任年与阿都拉曼·安达卒年有异说。任职只见缩写时，保留在所属条目，不另建同名人物。

## 巴西的农业、学校与卫生机构

`brazil_science_education.json` 跨四个专题，巴西机构与事件分别对照州或联邦区的 `district_id`。达费特回维也纳后的任职归奥匈，履历与坎皮纳斯同一人。其生月以[奥地利传记辞典](https://www.biographien.ac.at/oebl_1/166.pdf)及[德国传记辞典](https://www.deutsche-biographie.de/gnd117616885.html#ndbcontent)为据，获博士的城市有分歧。

- [圣保罗州 1898 年第 523 号法令](https://www.al.sp.gov.br/repositorio/legislacao/decreto/1898/decreto-523-03.02.1898.html)明确改名和归属，规程第 40 至 46 条载预拨、报账与登记，第 48 至 54 条载刊物交换及种苗供应。1899 年农学所月刊[三月名录](https://archive.org/details/mobot31753002205943/page/n196/mode/1up)与[五月名录](https://archive.org/details/mobot31753002205943/page/n383/mode/1up)的 Bolliger 名字不同。保留原文和职衔，未据两个拼法另建两人。小区试验、种子引进和推广分列。
- [1896 年第 394 号法令](https://www.al.sp.gov.br/repositorio/legislacao/decreto/1896/decreto-394-07.10.1896.html)正文所附卫生规程第 4 至 14 条分州、市职责。实际名单复核 [1900 年《Almanak Laemmert》第 324 页](https://archive.org/details/almanak-laemmert-1900_202509/page/n348/mode/1up)及[第 325 页](https://archive.org/details/almanak-laemmert-1900_202509/page/n349/mode/1up)。财政厅与州财政署、市议会与市政府均分列。同卷 1897 年经费不作开局实支。
- [州议会第 863-A 号法令](https://www.al.sp.gov.br/repositorio/legislacao/decreto/1900/decreto-863A-29.12.1900.html)署 1900 年 12 月 29 日，[圣保罗大学校史](https://www.esalq.usp.br/linha-do-tempo/)简写为 863 号。农庄捐赠人凯罗斯在 1898 年已故，独立保留生平，不计作在任。皮拉西卡巴农校开课、[布坦坦独立建制](https://butantan.gov.br/institucional/historico)和[里约联邦机构创立](https://portal.fiocruz.br/trajetoria-do-medico-dedicado-ciencia)均晚于基准日。

## 巴西联邦政府与文学院

[《Almanak Laemmert》联邦政府总表](https://archive.org/details/almanak-laemmert-1900_202509/page/n141/mode/1up)列正副总统及六部部长。正式政府保留原有总统、副总统和财政部长，增加陆军、工业交通和公共工程、司法和内政、海军四位部长。外交部长任职明确，但[瓦加斯基金会传记辞典](https://cpdoc.fgv.br/sites/default/files/verbetes/primeira-republica/MAGALH%C3%83ES,%20Olinto%20de.pdf)与[葡语条目](https://pt.wikipedia.org/wiki/Olinto_de_Magalhães)的生年相差一年，仅存候选。罗萨·席尔瓦生年依[联邦参议院](https://www25.senado.leg.br/web/senadores/senador/-/perfil/1660)维持 1856 年。

`brazil_federal.json` 三表按同一人物键记 13 人、22 个机构和 6 项沿革。人物沿用原有三人，四人与本次新添任职共用键，另六人仅供查阅。陆军部长 1 月 5 日晋元帅、四月至五月病休，以及司法部长十二月兼代他部均晚于开局。[工业交通和公共工程部专页](https://archive.org/details/almanak-laemmert-1900_202509/page/n197/mode/1up)已经改列马亚，[维埃拉传](https://cpdoc.fgv.br/sites/default/files/verbetes/primeira-republica/VIEIRA,%20Severino.pdf)明确其 1 月 27 日离任。马沙多·德阿西斯的秘书和附属人员记载与[文学院院长](https://archive.org/details/almanak-laemmert-1900_202509/page/n735/mode/1up)同属一人。文学院和国家医学院同址，二者与医学教育机构分列。

## 巴西商贸、拉普拉塔航运及欧洲往来银行

`brazil_trade.json` 四表列机构 79 行，其中里约商业协会复用正式键，英格兰银行及葡萄牙银行与 `economy/treasury_european_banks_1899.tsv` 共用键。其余为候选。四份人物传记中，金蒂诺·德拉塞尔达和德拉布尔已经去世。十条技术与制度资料和七项沿革按应用、章程、授权、提案和后续参考分列。

- [年鉴第 676 页](https://archive.org/details/almanak-laemmert-1900_202509/page/n598/mode/1up)说明机构名称和地址免费刊登，管理与业务详情可能由机构付费提供。[第 680 页](https://archive.org/details/almanak-laemmert-1900_202509/page/n602/mode/1up)巴西共和国银行数字有年末日期，其他机构未标明日期的数字不作 1899 年末实测。第 681 页首部为历史纸币签名。下方另行列出里约及马托格罗索银行，只有首批五万股已经发行。
- [里约证券经纪人公会通告](https://archive.org/details/almanak-laemmert-1900_202509/page/n606/mode/1up)区分 1899 年 12 月 21 日公布和 1900 年 1 月 1 日生效。费率表另有日期。[伦敦大学学院馆藏说明](https://archives.ucl.ac.uk/CalmView/Record.aspx?src=CalmView.Catalog&id=BOLSA)区分档案 D、E、G，D 与 G 到 1923 年才合并。年鉴仍列德拉布尔为董事长，[西语传记](https://diarioactualidad.com/blog/2020/07/19/george-drabble-un-burgues-moderno-y-visionario-de-ambos-margenes-del-rio-de-la-plata-se-instalo-el-primer-frigorifico-de-sudamerica-el-river-plate-fresh-meat-company/)指明其 1899 年 10 月去世。乌拉圭肉厂停产日期待核。
- 圣保罗铁路与水运公司 1899 年[报告开篇](https://archive.org/details/ciapaulista1899efjun/page/n1/mode/1up)与[董事署名](https://archive.org/details/ciapaulista1899efjun/page/n13/mode/1up)可互证选举与任期。[1900 年提案](https://archive.org/details/ciapaulista1900efdez/page/n1/mode/1up)载上年末股本，[署名](https://archive.org/details/ciapaulista1900efdez/page/n28/mode/1up)已换一人。圣保罗联合银行的持有工厂以[厂家广告](https://archive.org/details/almanak-laemmert-1900_202509/page/n979/mode/1up)和[行业目录](https://archive.org/details/almanak-laemmert-1900_202509/page/n356/mode/1up)统一厂名，保留银行栏异拼。
- [佩雷拉 2011 年硕士论文](https://www.historia.uff.br/stricto/td/1488.pdf)引述金蒂诺 1886 年庭审证词、1895 年桑托斯市议会记录和 1898 年遗产清单，出生地取其自述的州。参与聚落、租地、履职及清洁管理分列，不将主持特别会议推作常任议长。

## 南非教育、报业与独立教会

`southern_africa_civic.json` 四表列 44 个组织、16 位人物、19 条教学与技术记录、14 条沿革。44 个组织含历史机构、校内分部与跨国合作方。贾巴武的选举支持关系另复用正式阿非利卡人联盟键。蒂约·索加于 1871 年去世，[报刊史](https://en.wikipedia.org/wiki/Xhosa_language_newspapers)记《民声报》后任主编为其子。未采纳[后出报道](https://www.thejournalist.org.za/pioneers/samuel-edward-krune-mqhayi-piercing-curtains-of-modernity)中父亲参与 1897 年创刊的说法。

- [《洛夫代尔教会学校》1894 年刊本](https://archive.org/details/lovedalemissiona00stew/page/n13/mode/1up)主要出自校方。[第 11 页](https://archive.org/details/lovedalemissiona00stew/page/n14/mode/1up)的藏书逾八千、[图版说明](https://archive.org/details/lovedalemissiona00stew/page/n54/mode/1up)的逾七千分别保留。图版有把 1892 年称作上年者。出版年只供定位。邮电收发合计含信件、报纸、包裹和电讯，排除当地两份月刊。[制车](https://archive.org/details/lovedalemissiona00stew/page/n82/mode/1up)和[脱粒](https://archive.org/details/lovedalemissiona00stew/page/n88/mode/1up)的动力设备状态不同。未把校方所列培训项目推广到开普全境。
- [南非历史在线莫科内传](https://www.sahistory.org.za/people/rev-mangena-maake-mokone)和德韦恩传记关于 1896 年赴美代表人数有出入。[曼尼娅传](https://sahistory.org.za/people/charlotte-maxeke)讨论出生地和出生年异文。联系美方见[非洲卫理公会会史](https://www.ame-church.com/our-church/our-history/)及斯蒂芬·安杰尔的[特纳传](https://www.georgiaencyclopedia.org/articles/arts-culture/henry-mcneal-turner-1834-1915/)。接洽、联合、转会和受任的时点分列。
- 另参阅 J. A. Millard 的 [Dwane, James Mata](https://dacb.org/stories/southafrica/dwane-james/)、[Mokone, Mangena Maake](https://dacb.org/stories/southafrica/mokone-mangena/)、[Mzimba, Pambani Jeremiah](https://dacb.org/stories/southafrica/mzimba-pambani/)、[Napo, Joseph Mutunye Kanyane](https://dacb.org/stories/southafrica/napo-joseph/)、[Maxeke, Charlotte Manye](https://dacb.org/stories/southafrica/maxeke-charlotte/)。各条载于 *Dictionary of African Christian Biography*，原载 *Malihambe – Let the Word Spread*，Unisa Press，1999。2026 年 12 月 26 日参阅，见[使用说明](https://dacb.org/about/usage/)。本表仅按事实另写，未转载辞典正文。1903 至 1905 年[南非事务委员会报告第 319 至 321 条](https://archive.org/details/southafricannati00sout/page/n70/mode/1up)和[韦尔斯传记](https://archive.org/details/stewartoflovedal00welluoft/page/n364/mode/1up)各有立场，未把评论、财产权主张或政治归因写进人物属性。
- [奥伯林学院](https://www2.oberlin.edu/175/didyouknow-dube.html)记约翰·杜贝入读预科。[诺库泰拉传](https://www.sahistory.org.za/people/nokutela-nee-mdima-dube)另述夫妻在美募款。筹款早于元旦，伊南达实业学校开办和纳塔尔地区大会均在元旦之后。[马基瓦内市方资料](https://www.raymondmhlaba.gov.za/tourism/alice/cecelia-makiwane)与[地方传记](https://www.sahistory.org.za/people/cecilia-makiwane)在 1903 年入读或进修上有别，1898 年试办、1902 年开设三年制课程及 1908 年注册分列。

## 列支敦士登与境外办事机构

`liechtenstein.json` 五表收 43 个组织、15 位人物、22 条技术与制度资料、9 项沿革和一份开局前撤编记录。四位人物已故。境内条目用 `gap:liechtenstein`，跨境机构以所在地或本职辖区对照。维也纳的亲王宫廷办事处受理政府通信，其职员与上诉机构部分重叠。瓦杜兹的政府与教育委员会平行，行政长官兼主席。储蓄贷款所由国库经营。民间射击协会和警员均不计为军队。

- [1900 年《哥达年鉴》第 959 页](https://archive.org/details/almanachdegotha00unse_81/page/959/mode/1up)与[国家档案中的因德毛尔](https://www.e-archiv.li/personDetail.aspx?backurl=auto&eID=8&etID=45831&persID=30216)、[汉佩](https://www.e-archiv.li/personDetail.aspx?persID=30219&backurl=auto)对读。1896 年代理复任和政府表中 1897 年起算均保留。约翰二世另见[亲王府](https://fuerstenhaus.li/die-biographien-aller-fuersten/19-jahrhundert/)及[瑞士历史辞典](https://hls-dhs-dss.ch/de/articles/021120)。本年鉴的数字版用印刷页码定位，原始扫描序号与网页所见序号有差异。
- 延尼纺织业主生于 1819 年，[瑞士历史辞典 005379](https://hls-dhs-dss.ch/de/articles/005379/2008-01-30/)记载的同名政治家生于 1812 年，未合并。老施珀里在 1899 年已故，纺厂技术主管为同名儿子。工厂专线、政府和公众电话、日后跨境通话分别定年。两厂 1905 年才合并。厂区水轮机动力未作为发电量。1886 年工人保险概述与 1891 年纺厂基金单列。
- 参考 *Historisches Lexikon des Fürstentums Liechtenstein online*，Liechtenstein-Institut，2026 年 12 月 26 日查阅。下表为作者、篇名及修订日期。仅据历史事实另写中文，未转载辞典正文、表图或媒体。原文[使用说明](https://historisches-lexikon.li/Nutzungshinweise)列 CC BY-NC-SA 及第三方权利例外。

| 篇名 | 作者与修订日期 |
|---|---|
| [Regierung](https://historisches-lexikon.li/Regierung) | Paul Vogt，31.12.2011 |
| [Verfassung](https://historisches-lexikon.li/Verfassung) | Herbert Wille，31.12.2011 |
| [In der Maur auf Strelburg und zu Freifeld, Karl von](https://historisches-lexikon.li/In_der_Maur_auf_Strelburg_und_zu_Freifeld,_Karl_von) | Karl Heinz Burmeister，31.12.2011 |
| [Ospelt, Meinrad (1844–1934)](https://historisches-lexikon.li/Ospelt,_Meinrad_(1844%E2%80%931934)) | Donat Büchel，31.12.2011 |
| [Kind, Lorenz](https://historisches-lexikon.li/Kind,_Lorenz) | Donat Büchel，31.12.2011 |
| [Liechtenstein, Johann II. von](https://historisches-lexikon.li/Liechtenstein,_Johann_II._von) | Evelin Oberhammer，31.12.2011 |
| [Schlegel, Wilhelm](https://historisches-lexikon.li/Schlegel,_Wilhelm) | Rudolf Rheinberger，31.12.2011 |
| [Stellwag von Carion, Friedrich](https://historisches-lexikon.li/Stellwag_von_Carion,_Friedrich) | Harald Wanger，31.12.2011 |
| [Hofkanzlei](https://historisches-lexikon.li/Hofkanzlei) | Konrad Kindle，31.12.2011 |
| [Landtag](https://historisches-lexikon.li/Landtag) | Paul Vogt，31.12.2011 |
| [Schädler, Albert](https://historisches-lexikon.li/Sch%C3%A4dler,_Albert) | Rudolf Rheinberger，31.12.2011 |
| [Schädler, Karl (1850–1907)](https://historisches-lexikon.li/Sch%C3%A4dler,_Karl_(1850%E2%80%931907)) | Redaktion，31.12.2011 |
| [Landtagsgebäude](https://historisches-lexikon.li/Landtagsgeb%C3%A4ude) | Cornelia Herrmann，31.12.2011 |
| [Gerichtswesen](https://historisches-lexikon.li/Gerichtswesen) | Karin Schamberger-Rogl, Herbert Wille, Cyrus Beck，2.9.2026 |
| [Landesschulrat](https://historisches-lexikon.li/Landesschulrat) | Donat Büchel，31.12.2011 |
| [Schulwesen](https://historisches-lexikon.li/Schulwesen) | Annette Bleyle，31.12.2011 |
| [Schädler, Rudolf (1845–1930)](https://historisches-lexikon.li/Sch%C3%A4dler,_Rudolf_(1845%E2%80%931930)) | Rudolf Rheinberger，31.12.2011 |
| [Realschule](https://historisches-lexikon.li/Landesschule) | Annette Bleyle，31.12.2011 |
| [Ospelt, Fidel (1845–1931)](https://historisches-lexikon.li/Ospelt,_Fidel_(1845%E2%80%931931)) | Josef Frommelt，31.12.2011 |
| [Barmherzige Schwestern des heiligen Vinzenz von Paul in Zams](https://historisches-lexikon.li/Barmherzige_Schwestern_des_heiligen_Vinzenz_von_Paul_in_Zams) | Franz Näscher，31.12.2011 |
| [Liechtensteinische Landesbank (LLB)](https://historisches-lexikon.li/Liechtensteinische_Landesbank_(LLB)) | Alexander Meili，31.12.2011 |
| [Post](https://historisches-lexikon.li/Post) | Redaktion，31.12.2011 |
| [Liechtensteinisches Landesmuseum](https://historisches-lexikon.li/Liechtensteinisches_Landesmuseum) | Markus Burgmeier，31.12.2011 |
| [Liechtensteiner Volksblatt](https://historisches-lexikon.li/Liechtensteiner_Volksblatt) | Wilfried Marxer，8.1.2025 |
| [Liechtensteiner Bauernverband (Buurabund)](https://historisches-lexikon.li/Landwirtschaftlicher_Verein) | Julius Ospelt，31.12.2011 |
| [Landesausstellungen](https://historisches-lexikon.li/Landesausstellungen) | Wolfgang Vogt，31.12.2011 |
| [Rheinberger, Peter](https://historisches-lexikon.li/Rheinberger,_Peter) | Rudolf Rheinberger，31.12.2011 |
| [Gesundheitswesen](https://historisches-lexikon.li/Gesundheitswesen) | Friedrich Besl，31.12.2011 |
| [Spital](https://historisches-lexikon.li/Spital) | Friedrich Besl，31.12.2011 |
| [Wuhrsysteme](https://historisches-lexikon.li/Wuhrsysteme) | Bernd Marquardt，31.12.2011 |
| [Telekommunikation](https://historisches-lexikon.li/Telekommunikation) | Walter Staub，31.12.2011 |
| [Jenny, Caspar](https://historisches-lexikon.li/Jenny,_Caspar) | Julia Frick，31.12.2011 |
| [Jenny, Spoerry & Cie.](https://historisches-lexikon.li/Jenny,_Spoerry_%26_Cie.) | Hubert Weitensfelder，31.12.2011 |
| [Jenny-Spoerry-Areal](https://historisches-lexikon.li/Jenny-Spoerry-Areal) | Hans-Peter Bärtschi，31.12.2011 |
| [Spoerry, Johann Jakob (1827–1899)](https://historisches-lexikon.li/Spoerry,_Johann_Jakob_(1827%E2%80%931899)) | Julia Frick，31.12.2011 |
| [Spoerry, Johann Jakob (1855–1918)](https://historisches-lexikon.li/Spoerry,_Johann_Jakob_(1855%E2%80%931918)) | Julia Frick，31.12.2011 |
| [Krankenversicherung](https://historisches-lexikon.li/Krankenversicherung) | Hilmar Hoch，31.12.2011 |
| [Militär](https://historisches-lexikon.li/Milit%C3%A4r) | Fabian Frommelt, Rupert Quaderer，31.12.2011 |
| [Eisenbahn](https://historisches-lexikon.li/Eisenbahn) | Lothar Beer，31.12.2011 |
| [Wasserversorgung](https://historisches-lexikon.li/Wasserversorgung) | Werner Steiner，31.12.2011 |

## 印度土邦军队

`military/indian_states_forces.json` 取 Stuart Beatson 1903 年 [A History of the Imperial Service Troops of Native States](https://archive.org/details/in.ernet.dli.2015.278494/page/n182/mode/1up) 附录四第167至170页，逐项回看各邦专章。23 邦共50行，其中41行有1900年前记录、5行是此前已撤销或改编的旧部、4行是此后组建的部队。表中有合列数，例如海得拉巴两团骑兵合列，不能按行数换算团数。主键采用各邦任务编号，英印地域键只用于跨表定位。[Imperial Gazetteer of India IV](https://archive.org/details/imperialgazettee04grea/page/374/mode/1up) 说明土邦出资维持部队，印度政府另派督察人员。该系列也未包括各邦全部地方军警。

`initial_accepted` 是最初接受规模，未必等于提议数。`later_reference` 是1902年4月1日报数。两栏均不得填作1900年元旦实数。马莱尔科特拉改编、克什米尔裁团和斋浦尔车数等异文留在原行。[卡提阿瓦尔行政年报](https://archive.org/details/india.history.resource.109024) 两个年度在包纳加尔、纳瓦纳加尔与朱纳格特提供六条可独立对照的人员记录。`honours_listing` 摘自 [Indian Army List, January 1900, p.675a](https://archive.org/details/in.ernet.dli.2015.284977/page/n691/mode/1up) 的15条长官受勋记载，保留原拼写。名录未能单独确定任期和完整身份，故此栏暂不分配人物键。

## 拉贾普塔纳工程与公共服务

`rajputana_engineering.json` 分置于组织、人物、科技和里程碑四个目录。13个机构、2个人物、45条技术记录与5条阶段节点主要依据 [1897至1900年拉贾普塔纳政务报告合订本](https://archive.org/details/india.history.resource.109154) 地方分报告及第五编。补充 [印度灌溉委员会土邦证词](https://archive.org/details/dli.csl.1774) 中回述的实际年份。工程师、地方行政官出席1901年听证，听证时的职衔未据此回填。只见姓名缩写的官员在机构下按原文列职务，未创建同名人物。

斋浦尔公共工程司1899年12月31日的铁路材料、灌溉工程、煤气、棉花打包和城市供水情况见报告第141至144页。巴拉特普尔公共工程第145至146页仅报1899年4月1日至9月20日。比卡内尔帕拉纳煤矿的开工、固定动力机械应用、机车试烧与后续产能分开。科塔段赈工铁路土方于元旦开工，此后至3月31日的土方量不计入元旦。跨邦铁路运营机构与出资方分列。灌溉技术未强配地下暗渠，清运轻轨未推定电力牵引。

斋浦尔大君马多·辛格二世的生年在 [1900年人物辞典](https://archive.org/details/goldenbookofindi00lethrich/page/n149/mode/1up) 与后出的传记中有1861和1862两说。两者均保留，未填单一生日。1890年[建筑图集署名页](https://archive.org/details/india.history.resource.100471/page/n3/mode/1up) 记录大君资助与工程师雅各布的职衔。其出版与公共工程任职分别列出处。

## 中非、东非与罗得西亚

五个目录中的 `central_africa_1899.json` 依据 [1899年2月英属中非保护地摘要](https://archive.org/details/in.ernet.dli.2015.279145/page/n37/mode/1up) 正文及附录、[1899年1月南罗得西亚摘要](https://archive.org/details/southernrhodesia1899/page/n53/mode/1up)、[1900年1月印度陆军名册](https://archive.org/details/in.ernet.dli.2015.284977/page/n61/mode/1up)、[格拉斯哥大学公司档案说明](https://archiveshub.jisc.ac.uk/data/gb248-ugc193) 和 [James W. Jack 的传教史](https://archive.org/details/daybreakinliving00jack/page/n353/mode/1up)。各书对当地社会的看法有明显立场，摘录仅限可定位的机构、人员、活动、数量和日期。英方所载德葡驻军尚需当地官报互证。

22个机构、2份人物资料、28条技术记录、3条里程碑。布坎南1896年已故。劳斯与洛夫代尔校长斯图尔特交接的记载区分了同名助手。学院的装机、印刷教学及出版分列。河轮数按年度、河段和经营者记，不跨水域相加。铁路测查与通车、牵引机通行条件与实际运营分开。

军事有15条记录及4艘保护地炮艇。格温多伦号的异名、下水年份分歧及当时尚未完成舾装的情况见舰条。另两艘皇家海军河防艇沿用一月舰册原键。德方政府轮船见技术记录。第48页警察首项取影印30人，第38页鸽子号定员取影印16人。北罗得西亚军警数字不能拆给后来的两个行政区，所列锡克人员已含在印度派出总数。罗得西亚首日对应关系与法令时间另见 `geography/rhodesia_administration.tsv`。

## 殖民部名录的地方军力与驻军范围

`military/colonial_defence_returns.json` 取 [1901年版无页码合表](https://archive.org/details/ldpd_11897910_001/page/n50/mode/1up) 的27个有数辖区，另列一艘舰。合表注一所称地方军力包括民兵、志愿兵等。第211、217、228页的马耳他、毛里求斯、纳塔尔驻军与合表对应数字相同，马耳他只计士官与士兵，毛里求斯含各衔级。纳塔尔明确是1899年英军驻屯数。不能将全栏视为各殖民地自有兵员。数值未标日期时只记版本，不用电报栏的日期。

- [1900年版第35页](https://archive.org/details/colonial-office-list-1900/page/n101/mode/1up)与次版第93页的加拿大常备与现役民兵分项不包括按法律描述的预备义务人口。拉各斯第135页与次版第195页列豪萨警察844人，次版合表741人，民警从329变为421，配枪亦异。未确定变化日期。
- 新南威尔士第178页与次版第7页、[昆士兰第202页](https://archive.org/details/colonial-office-list-1900/page/n306/mode/1up)与次版第20至21页区分预备人员及学员。昆士兰后表1900年7月31日陆军实有4,108人，已含赴南非375人。[澳大利亚战争纪念馆藏品说明](https://www.awm.gov.au/collection/C238967)记盖恩达号1899年拆除六英寸炮。两期舰上报数和舰型资料的额数分开使用。
- [毛里求斯1899年蓝皮书 G1至G2](https://archive.org/details/blue-book-mauritius-1899/page/n113/mode/1up)列津贴日率和军费十一项。军费总额132,168英镑同[次版名录第217页](https://archive.org/details/ldpd_11897910_001/page/n312/mode/1up)，殖民地分担以原币分别记录。两堡和两座炮台已完工并设炮，但原文没有逐项完工日。1900年第6号条例另定35,000卢比，未提前代入1899年关税返还替代津贴。

## 英属中非保护地人事

两表 `central_africa_offices.json` 沿用专员署和保护地舰队，补两处部门、八职、三人。英国殖民部[1900年版第294页](https://archive.org/details/colonial-office-list-1900/page/n424/mode/1up)与[次版第309页](https://archive.org/details/ldpd_11897910_001/page/n422/mode/1up)均列曼宁兼任军警长官。科布、戈弗雷及曼宁另与[印度陆军名册第60页](https://archive.org/details/in.ernet.dli.2015.284977/page/n61/mode/1up)的派出单位对读。戈弗雷、卡伦等四名只留职务栏印本拼法。

[外交部履历表](https://archive.org/details/foreign-office-list-1900) Statement of Services 按 Manning 和 Sharpe 姓名定位。夏普两段代理均早于1897年7月15日实授。曼宁地方军衔、名誉晋升及官书仍沿用的旧衔分列。[1899年10月3日伦敦公报](https://www.thegazette.co.uk/London/issue/27122/page/6005/data.pdf)给出的晋升日期是次日。

## 毛里求斯互助与抚恤

`organizations/mauritius_friendly_societies.json` 依[1898](https://archive.org/details/blue-book-mauritius-1898/page/n319/mode/1up)、[1899](https://archive.org/details/blue-book-mauritius-1899/page/n311/mode/1up)、[1900](https://archive.org/details/blue-book-mauritius-1900/page/n307/mode/1up)三期蓝皮书R2列11家组织、32个年度回报。公共工程署工人互助会的44名会员另有亲属42名、子女105名。公务员遗属基金与公务员互助会分立，前者的所据条例年份有两说，修正条例见[1899年I1第32项](https://archive.org/details/blue-book-mauritius-1899/page/n124/mode/1up)。

Tiong Foah Fooykoon 早在1898年表就有800人。该表列1887年公告，后两期改列1899年1月31日的法人特许，见[I2第9项](https://archive.org/details/blue-book-mauritius-1899/page/n125/mode/1up)。只按同名回报存录，不取后一个日期作活动起点。会名无法核定汉字原名的仅存原刊拼法。互助宗旨和会员数不提供正式组织所需的政治与职业分类。

## 毛里求斯两局、商会和农学活动

四表 `mauritius_councils.json` 列10个机构、6份人物资料、4个沿革节点和6条技术资料。机构有一处沿用正式农业商会、两处沿用产业表的皇家植物园和农学试验站，另七处为本批候选。查尔斯·布鲁斯直接引用先前总督名册。罗列委员、审计及代理人时保留未建人物的印本姓名。

- [1899年蓝皮书E1至E4](https://archive.org/details/blue-book-mauritius-1899/page/n90/mode/1up)分列路易港市政会、三个市政委员会、商会、农业商会的法源和管理名单。农业商会的二十名理事含两位审计员。另有会长、两名副会长、财务和秘书。[E4](https://archive.org/details/blue-book-mauritius-1899/page/n93/mode/1up)据此为正式 `civic_organizations_1900.json` 的业务协调人员估计提供25人的依据，替换原估计32人，不表示全体会员。表头的业务网络口径限协调人员与代表，`formal_organization_registration/civic.rs` 要求非零。会史所载[1853年的筹建与1893年的正式定名](https://mauritius-chamber-of-agriculture.org/about-us/origin/)与法人依据分列。
- [J1](https://archive.org/details/blue-book-mauritius-1899/page/n128/mode/1up)的1899年登记选民6,011人，1896年上次大选投票4,566人。两区无竞争没有投票。九区与十个席位逐一对照[K1](https://archive.org/details/blue-book-mauritius-1899/page/n132/mode/1up)，大港区保留补选及辞职记录。[当地首次全岛选举史](https://www.lemauricien.com/actualites/magazine/histoire-les-premi%C3%A8res-%C3%A9lections-g%C3%A9n%C3%A9rales-opposent-oligarques-et-d%C3%A9mocrates/131649/)与[牛顿传记](https://histoiresmauriciennes.com/sir-william-newton-instaurateur-de-la-premiere-democratie-mauricienne/)分别说明1885年改革与1886年选举。
- 科克1899年12月1日启程赴南非，K1脚注与[英国殖民部1900年版军官栏](https://archive.org/details/colonial-office-list-1900/page/n255/mode/1up)均列杰塞普。鲍尔的[任命指示](https://www.thegazette.co.uk/London/issue/27002/page/5321/data.pdf)、[殖民司记录](https://archive.org/details/blue-book-mauritius-1899/page/n172/mode/1up)与两局成员日期各异。政府局委任议员纳什与农业商会第二副会长及[X6农业报告署名者](https://archive.org/details/blue-book-mauritius-1899/page/n455/mode/1up)共用人物键。制糖设备应用、推广及建议各自登记。

## 日本第二次山县内阁与中央机关

`characters/japan_cabinet.json` 关联十五人，`organizations/japan_cabinet.json` 十二个机构中内阁沿用既有身份。农商务省和递信省另外沿用冶铁、电业专题的机构键。日本政府名簿追加内务、司法、文部、农商务、递信五位大臣及枢密院议长，保留在前的人物顺序。山县有朋已由内阁名簿单独登记。安广伴一郎、平田东助分任内阁书记官长、法制局长官，仅在参考表记职。

- [1898年11月8日《官报》号外](https://dl.ndl.go.jp/pid/2947898/1/10)与[首相官邸名册存档](https://web.archive.org/web/19980415153520/https://www.kantei.go.jp/jp/rekidai/kakuryo/09.html)对读。桂太郎留任，未随另九人重发任命。任期另据日文人物年表，分工亦见[《哥达年鉴》1900年第949页](https://archive.org/details/almanachdegotha00unse_81/page/949/mode/1up)。芳川显正的旧历生日天保十二年十二月初十折公历已到[1842年1月21日](https://www.ndl.go.jp/portrait/datas/471/)。
- [1895年3月17日《官报》号外](https://dl.ndl.go.jp/pid/2946785/1/2)载黑田清隆由递信大臣改任枢密院议长，[年鉴第950页](https://archive.org/details/almanachdegotha00unse_81/page/950/mode/1up)仍列其为正职。日文年表所用卸任日与国会图书馆的卒日相差两天，均在1900年8月，未据此推定代理人或元旦出席情况。
- 伊藤博文原职称误列枢密院议长，改为帝室制度调查局总裁，姓名、生年和身份键照旧。[塩川彩香，第34至35页](https://www.jstage.jst.go.jp/article/shintostudies/2024/273/2024_23/_pdf/-char/ja)区分1899年8月24日设局、9月5日定员和9月11日首次总会。[国分航士，第1545、1548页](https://www.jstage.jst.go.jp/article/shigaku/124/9/124_KJ00010133323/_pdf/-char/ja)说明伊藤在出任立宪政友会总裁时才辞去调查局总裁，1903年再任枢密院议长并回到调查局。三名内阁外中央官员的实际机构各自列出。现有登记机制把政府名簿成员归入同一创始班子，不能据此认定各人皆为国务大臣。

## 德国工会、日本与乌拉圭政党

`organizations/civic_affiliations.json` 与 `characters/civic_affiliations.json` 关联五个既有组织及四人。正式社会组织表调整五条沿革，三项名称的派系或通称留在史料表。人物关系不另绑定职务。

- [艾伯特基金会德国工会编年史，1890年11月18日](https://library.fes.de/fulltext/bibliothek/tit00148/00148024.htm)记选举莱金及选定会址。[1899年末](https://library.fes.de/fulltext/bibliothek/tit00148/00148031.htm)55家中央工会共580470会籍，内含女性19280、金属工人协会约85000会籍。两项正式开局估计分别采用总数与分项。5月大会代表约50万工人，时间及对象均不同。[1902年6月大会](https://library.fes.de/fulltext/bibliothek/tit00148/00148033.htm)决定迁址，[《德意志新传记》莱金条](https://www.deutsche-biographie.de/gnd11857101X.html#ndbcontent)记1903年迁至柏林。1900年总部在汉堡，正式柏林锚点保持不动。
- [《改订新版世界大百科事典》憲政党条](https://kotobank.jp/word/憲政党-60769)将1898年6月合党与10月29日分裂后袭用党名分开，旧进步党派11月3日另组宪政本党。星亨、大隈重信的政治关联与正式党首身份分开记录。
- [乌拉圭民族党年表](https://partidonacional.org.uy/linea_tiempo.html?v=2)区分1836年白色标记、1891年党章和1897年拉克鲁斯和约。[西文和约条目](https://es.wikipedia.org/wiki/Pacto_de_la_Cruz)所记六省人事口头约定不能替代地方职官名册。

## 日本海军编制、造船与外购

五个专题中的 `japan_naval_programme.json` 共计五条指挥机关、七名军官、十处船厂、十九艘舰、七条造舰和引进记录、五个时间节点。海军省沿用内阁专题。承造地点同一而厂主更替时按厂址归并，未将订造国视为制造国。

- [《官报》1899年1月20日](https://dl.ndl.go.jp/pid/2947955/1/2)、[2月2日](https://dl.ndl.go.jp/pid/2947965/1/2)及[9月27日](https://dl.ndl.go.jp/pid/2948163/1/2)与[《哥达年鉴》第951页](https://archive.org/details/almanachdegotha00unse_81/page/951/mode/1up)相参。鲛岛员规掌常备舰队，东乡平八郎掌佐世保镇守府；两人对调及横须贺、吴改任见[1900年5月21日刊令](https://dl.ndl.go.jp/pid/2948356/1/2)。正式舰队键 `fleet:japanese_combined` 是合并登记，不能据此将联合舰队当作元旦常设编队。
- [海军省《海军制度沿革》卷八第9页](https://dl.ndl.go.jp/pid/1886716/1/24)载扩张计划、建造国与完工年。[第60至61页](https://dl.ndl.go.jp/pid/1886716/1/50)明治三十一年达第三十五号、三十二年达第一七八号列名时，部分舰只尚未下水。[1897年11月2日《官报》](https://dl.ndl.go.jp/pid/2947590/1/7)和[12月1日《国民新闻》](https://dl.ndl.go.jp/pid/1920411/1/99)分记富士、八岛抵达横须贺。其余四艘一等战舰到1900至1902年才完工。舰籍、下水、交接、回航与抵港分别有时日，完工或到港仍不足以推断元旦可出动。
- 出云下水日期取[1899年9月21日《官报》](https://dl.ndl.go.jp/pid/2948159/1/2)所记9月19日。朝日、八云等舰的异说按来源保留。日本船厂方面，横须贺完成须磨、明石，吴完成宫古，千早仍在建。这些船厂1903年才与造兵或兵器设施合并为海军工厂。未按舰数折算生产能力或改动正式舰队。

## 德意志帝国和普鲁士的分职

`organizations/germany_imperial_prussian.json` 与 `characters/germany_imperial_prussian.json` 记11个机构和16人，其中4人复用正式政府表原身份，6人随本批进入该表，另6人仅列史料。柏林与普鲁士王国、阿尔萨斯-洛林辖区按已有地区键分别关联。

- [《哥达年鉴》1900年版第505页](https://archive.org/details/almanachdegotha00unse_81/page/505/mode/1up)分列联邦参议院普鲁士正任全权代表和候补。[第585页](https://archive.org/details/almanachdegotha00unse_81/page/585/mode/1up)为普鲁士国务部。《普鲁士国务部会议记录》[第8卷下册人名索引](https://webarchive.bbaw.de/default/20181026084735id_/http://preussenprotokolle.bbaw.de//bilder/Band%208-2.pdf)列有任职时间及兼任分工。普鲁士内务大臣赖因巴本与宗教教育及医务大臣施图特均在1899年9月2日到任。原米克尔一职保留。现有正式政府登记会将全部具名成员纳入同一班子，故未继续把仅有邦国行政职和联邦代表资格的大臣列为帝国执政成员。
- 正式登记增加帝国内务、司法、邮政、财政四位国务秘书，其中内务国务秘书兼副宰相。两名铁路机关首长分列。[年鉴第513至514页](https://archive.org/details/almanachdegotha00unse_81/page/513/mode/1up)把林克街44号舒尔茨的帝国铁路局与威廉街79号蒂伦的铁路管理机关分别列出，另有斯特拉斯堡总管理处。会议记录索引第638、655页和[蒂伦传记](https://de.wikipedia.org/wiki/Karl_von_Thielen)显示两人1890、1891年已分别就任。
- 蒂伦于1900年1月1日受封，[提尔皮茨](https://de.wikipedia.org/wiki/Alfred_von_Tirpitz)到6月12日才获贵族身份。后者仅调整中文显示，原居民身份名和出生年均保留。波德别尔斯基出生地在[《德意志新传记》](https://www.deutsche-biographie.de/gnd116247479.html)与德文人物条目间有异说，史料表并列。

### 德国海军的职务交接与跨年修舰

五个专题目录同名 `germany_naval_commands.json` 记录 10 个机构与船厂、11 名军官、14 艘舰艇、4 项动力技术实绩与 5 条年表。帝国海军局与斯德丁伏尔铿厂沿用既有键。[《哥达年鉴》1900 年版第 518 页](https://archive.org/details/almanachdegotha00unse_81/page/518/mode/1up)的卡歇尔、汤姆森、本德曼等人已发生调动，按[德国传记](https://www.deutsche-biographie.de/gnd116301147.html)、普鲁士国务部会议记录第八卷下册人名索引及德英任职表、分舰队与单舰舰历分列前后任。东亚分舰队在 1 月 4 日、2 月 17 日两度交接，基准日仍由海因里希亲王指挥。

威廉二世皇帝号已下水而未服役，沃尔特号在威廉港修理。部分舰艇的入役日及旗舰转换日期记载有分歧，未把列名、编入和可用等同。动力材料只记装舰、试航与复役。保留场景舰队原键、港口和规模，不把演习舰队视为元旦的常设合编。

### 达荷美教育与传教机构

`organizations`、`characters`、`milestones` 中的 `dahomey_education.json` 记录 13 个机构，其中维达学校复用正式键，另有 6 名人物、7 项年表。按 [Brunet 与 Giethlen 1900 年第 194 至 196 页](https://archive.org/details/dahomeyetdpenda01gietgoog/page/n212/mode/1up)及第 241 至 245 页另列 11 个有男女合校的地点。原书提到的伊斯兰宗教教师、北部通译及地方办学未给独立校名，故不按地点追加机构。

[贝宁 Mêtinhoué 引博尔盖罗日记的第 41 注](https://bec.uac.bj/uploads/publication/53365471ec0b68aac799daa735320668.pdf#page=7)区分 1862 年 1 月 25 日商议与 2 月 10 日开学。正式维达学校只改简介和来源，保留原身份和规模。波多诺伏卫斯理宗传教站创建于 1862 年，天主教学校于 1865 年开课，分属两个系统。教团规模、在校人数和校务参与者分别处理。

### 达荷美元旦行政会和地方公共服务

五个专题目录的 `dahomey_council.json` 收录 18 个机构、14 人、4 个军警及运输单位、3 艘具名公务艇、5 项技术活动、5 条年表。[元旦行政会名册](https://archive.org/details/dahomeyetdpenda01gietgoog/page/n534/mode/1up)列主席、官员、地方正选、候补及档案秘书共 13 人，另列 1900 年 9 月才获任命的利奥塔尔。巴洛名列主席，秘书长帕斯卡尔在总督缺席时代理。代理起日另据历任表，未见委任原件。与 `industry/dahomey_merchant_directory.tsv` 对照的蒙泰尼亚克、博德里仅是同姓同业候选。

卫生处、医院、四处医疗站和三港卫生理事会分列。印刷厂、装订工场和受训人员据[第 199 页](https://archive.org/details/dahomeyetdpenda01gietgoog/page/n217/mode/1up)。正规驻军、民事卫队、警察及公务船队分列，后出著作的 480 人编制未加入元旦人数。日期只精确到刊本的事项不按元旦实绩使用。

### 博法与科纳克里教育、医疗和地方捐地

`organizations`、`characters`、`milestones`、`technology` 下的 `guinea_boffa_conakry.json` 收录 15 个机构（博法复用正式键）、12 名人物、12 条年表和一项女校职业训练。[科纳克里教区所录来信、赠地协议及修女回忆](https://www.archidiocese-conakry.org/histoire.html)与[另一版沿革](https://www.archidioceseconakry.fr/archidiocese-de-conakry.html)可区分筹建、祝福礼、会院设立及捐地。卡蒂国王的印记与让-雅克签署分列。正式博法简介只取 1875 年致信主教和 1877 年 6 月祝福礼。教区版本间主教职掌所指待考。

[Famechon 1900 年刊第 124 至 125 页](https://archive.org/details/noticesurlaguin00fameuoft/page/n127/mode/1up)与 Petit 第 667 至 668 页分列已办学、建校拨款及教师派遣。女子教育从借屋开课开始，迁居和校舍建成另计。医院原址、另建新院与护理人员也分别记录。

### 塞拉利昂教育与报刊

`organizations`、`characters`、`technology` 和 `milestones` 下的 `sierra_leone_education.json` 有 12 个机构及报刊条目，福拉湾学院复用正式键。另列 17 名人物并引用既有卡迪尤、2 项技术、8 项年表。[塞拉利昂法令第 106 章](https://www.sierra-leone.org/Laws/Cap%20106.pdf)追溯学院的创办，正式简介补入创办、教育职能与加入达勒姆大学的年份。原始规模估计和身份不变。

[《殖民部名录》1900 年第 212 至 214 页](https://archive.org/details/colonial-office-list-1900/page/n322/mode/1up)的教育委员名单以职务及人名混列，书记员另记。督学马克兼委员，[教育家梅的传记](https://dacb.org/stories/sierra-leone/may-joseph/)记他曾谢绝督学职务。卫斯理男校速记教学、梅氏兄弟办报和政府印刷职员分列。报刊注明创办与停刊年份，不把已停刊的报纸计作元旦业务。

### 里奥庞戈传教会与洛斯群岛寄宿教育

`organizations`、`characters`、`technology`、`milestones` 的 `rio_pongo_mission.json` 新列 21 个机构、21 名人物、6 项技术及教育活动、7 条年表。另引用已有达勒姆大学、泰勒·史密斯与克劳瑟。以英格兰委员会秘书 [Barrow 1900 年原书](https://archive.org/details/fiftyyearsinwest00barriala/page/151/mode/1up)及附录为主，结合[巴巴多斯科德林顿学院校史](https://www.codringtoncollege.edu.bb/history/)及《殖民部名录》区分 1899 年关闭决定与筹款后继续办学。苏苏语教材分别标作者、出版者及活动阶段。

九个站点跨时期、跨辖区。里奥努涅斯已于 1877 年撤站。科纳克里于 1899 年设站，教堂至 1900 年 1 月 4 日才举行礼拜。洛斯群岛沿用 `be_sierra_los`，区分卡萨设站、男校开办与女校开办。迟至 1891 年的法语教学要求已使部分学校停课，不能按早期教堂名录推在办学校。

### 几内亚油料、产胶植物与马赛研究机构

四张 `guinea_marseille_research.json` 分存 14 个组织及附属设施、12 位人物、14 项技术记录、8 条年表。经[1900 年马赛馆方自述](https://archive.org/details/linstitutetlemus00inst/page/n13/mode/1up)、[几内亚海关负责人法默雄的记载](https://archive.org/details/noticesurlaguin00fameuoft/page/n106/mode/1up)、朱梅勒 1898 年专著和埃克尔 1902 年回述，把当地食用、手工制皂、外来引种、研究与工业试用分开。[1896 年向鹿特丹试运拉米籽](https://archive.org/details/lesgrainesgrass00heckgoog/page/181/mode/1up)后商号停止采购，次季收购预测和巴黎展品均不记为元旦产量。

博物馆和研究所按当时自述合记，1893 年创设与 1896 年揭幕分列，馆书第 5 页补贴各分项与合计有出入。企业键 `organization:cfao` 与经济专题协调。未按塞内加尔花生藏品将努涅斯匿名引种商号定为该公司。人物履历并用法国 CTHS 学者名录与 [Daumalin 对博恩的研究](https://journals.openedition.org/cdlm/8278)，迪博夫斯基与博恩日期分歧保留原说。

### 西非与加勒比人物补传

在 `characters/{rio_pongo_mission,guinea_boffa_conakry,dahomey_council,sierra_leone_education}.json` 按原键补 13 人。以[《牛津大学校友录》](https://archive.org/details/b24873275_0005/page/n138/mode/1up)和本人著作扉页补宾德利全名及学位，以 [Caswall 1857 年传记](https://archive.org/details/martyrofpongasbe00caswiala)勘误订利科克执事年、卷末信件补杜波特署名。用[巴莱论文扉页](https://archive.org/details/BIUSante_TPAR1880x410/page/n0/mode/1up)、[非洲人物传记](https://dacb.org/stories/sierra-leone/may-joseph/)及《伦敦公报》补任职、教育、家庭与著作，后出任命不提前。刘易斯出任市长年份的分歧未消。

`organizations` 和 `milestones` 的 `sierra_leone_education.json` 另增两机构及三件事。用[利比里亚大学校史](https://ul.edu.lr/new/about-us/)区分首任校长就职与正式开课，布莱登的[就职演讲](https://archive.org/details/aimsmethodsoflib00blyd)只定演讲日期。弗里敦市议会[1899 年借款获准](https://archive.org/details/cu31924071240505/page/1632/mode/1up)不代表已借足款项。

### 法属几内亚的地方首领、行政会和卫戍

`guinea_administration.json` 按四专题新增 18 个组织或管辖机构、12 名人物、5 项军事与公务编制记录、7 条年表。沿用总督巴莱和海关负责人法默雄。以[法默雄原书](https://archive.org/details/noticesurlaguin00fameuoft/page/n123/mode/1up)、1900 年哥达年鉴、[法国国家档案馆努瓦罗档案](https://www.siv.archives-nationales.culture.gouv.fr/siv/NP/FRAN_NP_050573)及 1902 年 Petit 卷一追述对照。库斯蒂里耶代任期仅有后编历任表，职位与代任不相互覆盖。原苏丹辖地移交民政后仍留军官管辖，富塔贾隆地方首领的权力范围与行政区分列。

两连未列实到人数，拉贝北部约百人属民兵分遣队。海关边防员不重计，政府船队与商业注册船、战斗舰队分列，克罗扎号之外的拟购轮船未作交付。1901 年司法改制不回填。

### 几内亚公路、铁路与富塔贾隆测绘

四表 `guinea_surveys.json` 关联法属几内亚邮电、公共工程、政府印刷与勘察。以萨莱斯1898年12月9日报告及1899年刊本补记、1900年法默雄概况和1902年Petit汇编互证。1895至1896年勘察车路，1897至1898年测铁路，1898至1899年诺代再勘替代线。公路达弗里吉亚贝135公里，沿线富拉赶车人用役牛运货。铁路初拟680公里，其中详测带据汇编另记550公里。复测445公里有重合，不能相加。1900年开工和预计1901年通车均不能折回元旦。马克洛在富塔贾隆的五万分之一路线勘测另记，地形、标本和运输调查可追溯到同一考察。

### 英属新几内亚两局、驻地与兼任

`british_new_guinea.json` 的机构、人物、军警和节点表按1900年《殖民部名录》28至30页及1901年60至62页分期。另在 `characters/colonial_officeholders.json` 补原有勒亨特经历。行政局与立法局共有五人，前者另有赫利，后者另有一名非官守议员。两版分别印作W. Gore和W. Gors，后者可与伯恩斯菲尔普公司经理联系。两版书记均作J. R. Barton，私人秘书均作F. R. Barton，先保留异文。职表21项中梅凯奥未列姓名，兼任按同一薪项。西区默里、行政局罗素均按后续记载处理。驻地治安官与地方代理按原职联系 `geography/western_pacific_districts.tsv`。

武装警队约110名本地人员，另有村警。政府蒸汽船船长的预备役身份不改变船只用途。任职年月和暂代职务取同书个人履历，两局兼任、出生地及约达矿区巡逻另对读《澳大利亚传记辞典》摘要和纳尔逊引用的年度报告。帕帕基事件发生在1900年内，避免成为年初状态。

### 莫尔兹比港传教站及师资培训

`papua_mission_schools.json` 四表沿用伦敦传道会及莫尔兹比港站原键。穆雷亲历记叙和金的传记分清1873年11月四名岛民教师赴两村、1874年11月劳斯夫妇到港及12月迁居。正式简介据此细化。查默斯记通加内独立主持学校、安德雷亚翻译凯雷普努读物；劳斯书信和语法书分别说明本地手印和悉尼付印。

金记代表团在1897年走访。会刊1899年4、5、7月各篇的德莱纳13名住校生、图普塞莱68名识读者、瓦托拉塔20栋学生住房、莫尔兹比港约460名地区聚会到场者分别入档。均不用于替换传教站核心人数。库克群岛培训、悉尼印刷与当地学校按籍贯、驻地和出版关系相连。

### 莫图希里航行和巴布亚湾村落

`papua_hiri.json` 记录莫图女性制陶与个人标记、亲属间分装和季节贸易、商船构造、装载及村落会屋。查默斯1883年10月乘凯瓦乌巴达号，原记四个舟体、乘客与船员共35人。1884年1月回顾另一趟所见三艘回程船，分别由10、12、14个舟体组成。平均载西米31吨和全港预计约190吨均是观察者估计，吨重计量方法不明。另据巴布亚新几内亚资料库所存《The Hiri in History》区分出资筹备、交换、船上分工和实际操船。组织表仅描述合作关系；不建新政体，不列战舰，不以一次航行代表元旦运力。

### 德属新几内亚的拉卢姆种植站和福赛思商行

`ralum_forsayth.json` 四表按帕金森1887年著述第91至92页、德属新几内亚年报第93、174至175、200至204页及家族资料分开记录购地、建园、建宅和贸易。1899年4月拉卢姆四站共1010公顷。正式组织地名沿用首府地区定位，改列当时的赫伯茨赫厄，既有组织键与经纬不变。名录的雇员及劳工不是核心参与人数。

1900年4月的调查将托库卡、马塔纳塔尔等归在拉瓦利恩下。菲比的毛拉帕奥园与埃玛名下拼写相近的马拉帕奥站分列。阿卡尼的种植和贸易名录列同一批雇工。公司合伙、亲属关系和作者身份分别留在内部资料。古南坦布设备、试验作物和福赛思机帆船只记载至原报告期。

### 新几内亚公司经营区与行政权移交

`new_guinea_company.json` 四表把1899年股东会选出的董事会、新章拟任人与帝国行政官分列。公司年报第148页说明，1898至1899财年决算之外还追记至成稿时。1900年2月的法人决议、3月接替主管计划及无日的设备投产不能按财年标题回填。

四个经营区的范围按公司授权，不沿用司法区界。赫伯茨赫厄区746名劳工中544人在园内，其余202人包括配船、商栈、分站和考察等职。1899年4月帝国报告和公司稍后表格时间范围不同。造艇场仍在建，瓦朗戈伊锯木厂分订货、起运和续报投运。另将帕金森转送植物的引文定位到《植物志补编》题名页1905年和前言1906年2月，转送日未详。

### 俾斯麦群岛各商行、教会园和跨岛往来

`bismarck_traders.json` 以帝国年报第174至177、202至205页为共同口径。1899年4月按岛群列报，次年4月按商行列报，独立往来商人另列。穆通回忆录第118至119页明确区分私人种植园、商栈与合伙企业。基尼古南1899年报400公顷为业主报数，后来实测350公顷，回忆录编者第27页亦将1898年面积列作约350公顷。

马图皮、米奥科、贾卢伊特各依分部及1888年协议列示。政府权力与王室、地方首领、商人之间的贸易关系分别记录。马绍尔语论稿依据1880年版题名页、目录与出版者序言。穆通回忆录注84补全科尔贝身份，注93所记1893年婚期与德文资料有异，继续留存。

### 德属新几内亚旧保护地官署与警队

`german_new_guinea_offices.json` 按施内1904年德文本第7至8、117、141至143、152至153、160至161页和哈尔回忆录第56至58页补职官、代理、商船搭载及海军行动。1899年4月政权交接、7月25日总督到任、8月8日高院迁驻公告分列。年鉴列名的卡维恩站长先在赫伯茨赫厄主持营建，1900年6月30日方乘船抵努萨港。公司商站与政府站分列。

90人为旧保护地警队未满的编制。赫伯茨赫厄1898年12月约30人与交接时约三打是不同日期的当地约数。亚历山德拉号23人和海鸥号两次各20人为三次随船人数。施特凡号购置和在当地可用分开，哈尔回忆的抵达期与政府财政年度的无船可用记录并存。地方首领截至1900年7月1日的任命人数只作后续资料。

### 波纳佩本地学校、经营和首领关系

`pohnpei_nanpei.json` 对读本地作者卢埃伦第66至67章及注释卷、保罗·埃利希的南佩传记和哈尔第62至71页。五处首领辖区和另两处较自治的辖地不新增政体。基蒂女校由卡罗琳主持，男校由另一名助手负责。南佩组织的五人联系圈、商栈、乡间产业与教堂分列。南佩协助教员与是否正式任教的异文保留。

1899年12月16日哈尔承认南佩对安特环礁的独有权，后来争议延续。1900年美国传教士回访所见设施不按回访日填成立日期。缝纫机、留声机等器物记载没有购入日，不据此推论全岛普及或本地制造。

### 密克罗尼西亚各岛官署、交接和船运

`micronesia_offices.json` 五表沿用美洲豹号舰键。哈尔第59至60页与卢埃伦第67章注1记1899年10月11日抵波纳佩，12日升旗，舰史有13日说。地方著作正文的2日、行政文书交接与运输船出港另存。过境的46名望加锡人不等于驻地26名马来人与20名美拉尼西亚人，其他关于警队40、50人或25名马来人的资料不取平均。瓦尔坎普于12月28日抵达，梅兰德从香港运回物资在次年4月。

贾卢伊特公司与帝国官署分开。马绍尔原有代理职与1900年2月22日后的正式职衔分期。安东妮的收藏据汉堡地方史家族资料，吉尔施纳据罗斯托克大学1885年冬季学期第36号入学记录及地方行医经历。

## C26 阶段统计

以 `c8faa66` 为分界。复工首批为 `colonial_defence_returns`，本节截止 `micronesia_offices`。下表统计 `data/staging/historical_1900/` 五个专题目录。只计各表主数组，正文引用、别名、兼任和既有传记增补均不另加。正式登记是其中的交集，不能再相加。

|统计对象|分界前既有|复工至 C26 新列|合计|
|---|---:|---:|---:|
|organizations 中按 organization_id 去重的目录项|393|312|705|
|其中按主体记载的机构、机关和团体|279|137|416|
|其中按分支、附属单位或场所记载|104|142|246|
|其中网络、辖区、报刊、调查队和其他|10|33|43|
|characters 中按 person_id 去重的人物|248|297|545|
|其中沿用此前正式人物身份|10|11|21|
|其中本阶段新入正式政府名簿|6|12|18|
|其余尚未按上述正式人物登记|232|274|506|
|technology 中 records|243|106|349|
|milestones 中 records|88|160|248|
|military 中 records|159|27|186|

**机构的层次。** 初分按记录的主要对象。第一组包括分立记载的政府机关、议院、学校、协会与公司，机构相互隶属仍可能各有条目。第二组包括按驻站或特定设施记载的学校、医院、船厂、园地、内部委员会及舰队分队。第三组还包括临时航次人员、首领辖区、筹设项目等。`papua_hiri` 的一处会所归第二组，三项群体或网络归第三组。`new_guinea_company` 分为一家公司、十一项附属单位或场所、四个管理区和一份刊物。分类不判断法人资格，也不要求开局仍在运营。

可确认单列主体的保守下限为100个。既有表中可直接指认的81个包括 `brazil_trade` 与 `japan_iron_mining` 中62个银行或银行商号主体、英属南非公司、非洲湖泊公司、柏林传教会、伦敦传道会、巴西六部、日本两省和瑞士七部。复工表另可直接列举毛里求斯十家互助会、日本七省、马赛商会及毛里求斯商会。往来银行按商号计，驻外分行与本行不重复。该下限只列举一部分，不能把416或705直接当作独立机构数。

**身份复用。** 既有目录含里约商业协会一个正式社会组织键，复工另有11个正式社会组织键及日本内阁原键。与同期 `economy`、`industry`、`transport`、`resources` 的 TSV 中 `organization:` 引用相交，既有目录10键，复工目录30键。包括铁路、植物园与庄园，以首次列入本专题目录的时间归组，不能据此推断建键先后或企业数量。仅作外部引用的经营者不计。人物包含已故者，明列卒年早于1900年的两组至少各9、16人。复工组的正式旧键含首相山县有朋，沿用开局职位登记。

**另表与嵌套。** 组织目录另有既有58职、复工8职及11处达荷美学区。技术另有既有29处灯塔站点，沿革另有2条新西兰选举观察。军事既有另列194条船舶、59处站点、16项指挥、11项分支和15条经费，复工另列17个单位、34条顶层船舶及8条单位内船舶。船舶含历史、在建、未交付及政府运输船，不能求和作现役舰数。指挥机关引用与组织目录重合。

**正式资料。** `data/world_map/historical/government_offices_1900.json` 既有新增瑞士2人、巴西4人。复工新增日本与德国各6人，改伊藤博文1项职称。中文显示表同步12个新增名及伊藤、提尔皮茨原有身份。`civic_organizations_1900.json` 复工修订11个原键的简介或出处，内含3项规模调整、3项名称括注移出、1处首府名订正，未新增社会组织。军事、科技与沿革仍为资料候选。

### C27　努美阿商会与两级议会

`noumea_councils.json` 组织18项，含16项机关团体、1个社群、1个临时调查委员会。商会复用正式键，余17项新列。人物新增15份候选，沿革15条。累计组织目录723键、人物560键、沿革263条。正式社会组织修订累计12键。

[努美阿市博物馆地方史第16页](https://christianeterriercom.files.wordpress.com/2017/09/livre-noumc3a9a-nouvelel-calc3a9donie-1900.pdf#page=16)和[第200页所引商会自述](https://christianeterriercom.files.wordpress.com/2017/09/livre-noumc3a9a-nouvelel-calc3a9donie-1900.pdf#page=200)均称努美阿商会。正式表按此修订名称及简介。1894年11月14日商会起草海运请愿，1895年2月28日获公司答复。[第229页](https://christianeterriercom.files.wordpress.com/2017/09/livre-noumc3a9a-nouvelel-calc3a9donie-1900.pdf#page=229)的1893年2月16日信件则出自总议会议长。保留22人的代表规模估计。

[《哥达年鉴》第782页](https://archive.org/details/almanachdegotha00unse_81/page/782/mode/1up)与地方史第65页对读，总议会19席含主席，议长姓取Caulry，另存印本Caubry。市议会按第86页1899年3月2日栏，1900年换届另记。总督任命、卒日及代理交接有异文。瓦加普调查截至开局已经枢密院审议，公开刊登结果在1月6日。

### C28　努美阿照明、港工和报刊

`noumea_press_works.json` 四表新增15个目录键，按主体6、附属2、报刊及临时委员会7，另6份人物、8项技术、8条沿革。累计目录738键，人物566键，技术357条，沿革271条。

[Angleviel与Tuck第125页](https://www.persee.fr/doc/outre_1631-0438_2002_num_89_334_3928)记1882年许可，煤气照明从1883年起计。1899年商号电话据[《努美阿1900》第234页](https://christianeterriercom.files.wordpress.com/2017/09/livre-noumc3a9a-nouvelel-calc3a9donie-1900.pdf#page=234)图录说明。第226页引1899年10月26日《喀里多尼亚报》记轻便轨道已达港务码头。第221页及[Petit第二卷第720页](https://archive.org/details/lescoloniesfran02petiuoft/page/720/mode/1up)记布拉伊干线动工迟至1901年8月17日。

地方史第78至81页区分办报、社论、印刷设备租赁和刊物发行。迪朗1899年1月已离境，布里东6月退出新闻业。乌莱后来担任的市长、总议会议长均按后续履历列出。

### C29　利富岛、努美阿的学校和教会

`noumea_lifou_schools.json` 四表新增17个目录键，按主体3、分支和场所9、项目及其他5，另6人、4项技术和9条沿革。累计目录755键、人物572键、技术361条、沿革280条。沿用几内亚的克吕尼圣若瑟修女会，回补 `characters/noumea_councils.json` 的德旺贝与 `characters/noumea_press_works.json` 的弗雷斯两名旧人物。

[地方史第242页](https://christianeterriercom.files.wordpress.com/2017/09/livre-noumc3a9a-nouvelel-calc3a9donie-1900.pdf#page=242)区别1899年6月22日原则赞成亚韦农校、7月18日决定设利富岛师范学校、12月28日批准职业课。亚韦设校令为1900年2月8日。利富岛纳塔洛双语半月刊已在1894年停办。[Petit第712页](https://archive.org/details/lescoloniesfran02petiuoft/page/712/mode/1up)没有把乡村师生数定位到元旦。

[弗雷斯教阶记录](https://www.catholic-hierarchy.org/bishop/bfray.html)的卒月与[法国国家图书馆](https://data.bnf.fr/ark:/12148/cb116586139)及地方史不同，保留两说。德旺贝任职据地方史第63页图注和正文补入。畜主联合会1896年提议禁输澳牛未获议会多数通过。

### C30　新喀里多尼亚博物调查与法国学会

`noumea_lyon_naturalists.json` 四表新增20个目录键，按主体11、附属单位及场所8、刊物1，另5人、6条技术与研究资料、8条沿革。累计目录775键，其中主体452、分支或场所265、网络及其他58。人物577键，明确早于开局去世者至少27人。技术367条，沿革288条。

[蒙特鲁齐耶履历](https://cths.fr/an/savant.php?id=110260)与[哈佛植物学家名录](https://kiki.huh.harvard.edu/databases/botanist_search.php?mode=details&id=45383)有出生年异文。1853年通讯会籍归里昂林奈学会。索引另一条同年植物学会会籍早于[1872年建会](https://cths.fr/an/societe.php?id=100025)，不采用该起年。蒙特鲁齐耶和老师德塞尔均已去世。

[1860年调查刊本第229至230页](https://archive.org/details/biostor-157430)列1858年会议、杜埃导言和学会审订分工。[博维萨日1891年自述](https://archive.org/details/BIUSante_110133x132x09)区分里昂市内和学院两个植物园。[法国参议院传记](https://www.senat.fr/senateur-3eme-republique/beauvisage_georges1129r3.html)和[学术名录](https://cths.fr/an/savant.php?id=2560)有卒日异文，参议员与正教授身份均晚于开局。

### C31　蒂奥、内普伊及跨国镍业

`thio_nepoui_mining.json` 四表在本目录新列25键，按主体14、矿区和厂址11。沿用 `industry/new_caledonia_operations.tsv` 两个公司键及 `economy/treasury_european_banks_1899.tsv` 的法兰西银行键。人物新增11，技术14，沿革12。累计目录800键，主体466、附属和场所276、其他58。人物588键，技术381条，沿革300条。

[卡罗尔第38至39页](https://archive.org/details/enqutescolonial00carogoog/page/n73/mode/1up)将伦敦国际矿业业务分为四支。内普伊的英国出资公司只采用书中经营名称，不能与1902年成立的美国控股公司混同。[特里耶第208页](https://christianeterriercom.files.wordpress.com/2017/09/livre-noumc3a9a-nouvelel-calc3a9donie-1900.pdf#page=208)载贝恩海姆转让后继续任经理至1900年1月，未给确日。议长科尔里的原记录 `characters/noumea_councils.json` 只补同姓工程师为可能关联。

[Bencivengo第11至12段及33至38段](https://journals.openedition.org/ephaistos/11874)区分服刑劳工合同上限与实际到岗，沙莱角、乌鲁埃两厂已停，勒阿弗尔和英德生产线分列。蒂奥海上转运设备1906年建成，蒂奥传教站冶炼厂1912年才投用。[德意志传记](https://www.deutsche-biographie.de/gnd116613173.html#ndbcontent)区分伊瑟隆与施韦特两厂。开局前的研究与工业化、当地使用与跨国处理分别记录。

### C32　荷属东印度民团与宫廷武装

`military/indies_auxiliaries.json` 据[1900年报告附录A表19](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n208/mode/1up)列1899年末民团驻地15行、两宫龙骑卫队2行、芒库内加拉军团3行、马都拉地方军3行。军事 records 累计209条。内拉与艾岛共用编制、实有人数分报。日惹士官及兵实数原印5，与[正文](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n68/mode/1up)有出入，故保留字面、数值待定。军团炮兵已于1898年裁撤，英文名录沿用的三兵种说未采。此表不含专任警察与正规军。

### C33　爪哇王廷和井里汶王室

`java_courts.json` 三表列机构主体5、人物新增7、沿革11。对应 `geography/java_vorstenlanden.tsv` 的两处调查键及井里汶王室一支。四家王公和井里汶家长均不当作荷印中央内阁成员。[日惹王宫](https://www.kratonjogja.id/)记哈孟古布沃诺七世1877年8月13日继位，荷文传记另记父卒及登位日。[1900年报告](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n9/mode/1up)区分布米佐代理与实授，确认芒库内加拉财政已于1899年6月交还，飞地互换和警务改组尚待落实。[1901年报告](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1901/page/n11/mode/1up)区分帕库阿拉姆五世卒日、六世签誓约日与任命日。

### C34　巴达维亚艺术科学学会

正式社会组织沿 `civic_batavia_genootschap` 更新简介和两项出处，复工以来累计修订13处。理事名册、会务骨干和全体会籍不宜混同。四份 `batavia_genootschap.json` 资料列目录12键，包括正式学会一键、司法机关两键、馆藏六键、出版物三键，新增人物15、技术与学术实践3、沿革7。累计目录817键，主体474、附属和场所282、网络及其他61。人物610键、技术384、沿革318。

[1899年12月31日名册附录XXIII](https://archive.org/details/notulenvandealg14indogoog/page/n429/mode/1up)全录九名理事。[1900年12月31日附录XX](https://archive.org/details/notulenvandealg14indogoog/page/n792/mode/1up)已换副会长、学报编辑并增手稿保管职位。两卷合订，分别在次年印行。[《荷兰传记辞典》阿本达农条](https://resources.huygens.knaw.nl/bwn1880-2000/lemmata/bwn3/abendanon)区分高院法官与1900年3月以后教育主管职务。[布兰德斯传](https://www.dbnl.org/tekst/_jaa003190601_01/_jaa003190601_01_0012.htm)另记返爪哇后引入莱顿图书编目法。

### C35　日惹宫廷摄影、古迹调查与铁路工程人员

`java_archaeology.json` 四表列目录11键，包括6个既设主体、2处设施、1座遗迹及2个后设委员会，后两类共3键计入其他。新增6人、技术10、沿革10。沿原键补 `characters/batavia_genootschap.json` 布兰德斯与范龙克尔的职务、`technology/batavia_genootschap.json` 词典卷次。第三卷年报记1900年末，传记记1901年，两说均晚于开局。

[格罗内曼1895年庆典图册序言及第83至84页](https://archive.org/details/gri_33125010084040)可辨塞法斯受苏丹许可摄影、序写于1888年及队列暂驻的缘由。 [Getty档案2002.R.40](https://hdl.handle.net/10020/cifa2002r40)的18张蛋白照片不是底片或浮雕总数。[1899年10月会报](https://archive.org/details/notulenvandealg14indogoog/page/n210/mode/1up)与[格罗内曼1901年英文版第70页](https://archive.org/details/hinduruinsplain00gron)均区分博览会委托与日惹学会任务。

[艾泽尔曼传记](https://parlement.com/node/18479)与[矿业附表](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n606/mode/1up)串联国铁、考古及石油公司。穆阿拉埃尼姆管道已成而穆阿拉普拉朱炼厂尚未投产，上游巴巴特的泵站、管线进度另记。

### C36　日惹王宫仪仗

`military/yogyakarta_prajurit.json` 按[庆典书](https://archive.org/details/gri_33125010084040)正文第11至12页、图IV至XX说明及宫殿平面图列12个队列或分项。军事 records 累计221行。曼特里杰罗的持枪兵和长矛兵同属复合队。储君和首席大臣队伍另列。[王宫历史](https://www.kratonjogja.id/prajurit-kraton/3-dari-penjaga-kedaulatan-hingga-pengawal-budaya/)说明其礼仪职能。原著所叙和今日编制均不作为开局兵额，也与龙骑卫队分开。

### C37　爪哇学校、助学及官印厂

`java_schools_press.json` 四表新增目录17键，包括主体11、校内分部及实验室3、基金3。新增人物7含已故1，技术4、沿革3。回补 `batavia_genootschap.json` 人物3处学校或官署关联、科技2处原键关联及出版信息。目录累计845键，主体491、附属和场所287、其他67。人物623键，技术398、沿革331。

[附录O](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n328/mode/1up)按五年制中学分校列正式生、旁听及单科、女生与毕业考试。[正文第96页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n103/mode/1up)与附表的女生数相差2。乙部、女校与夜校另列。印厂决算见次卷东印度篇 Landsdrukkerij。词典[卷二](https://archive.org/details/kawibalineeschn02tuukgoog)题名页1899，[卷三](https://archive.org/details/kawibalineeschn01tuukgoog)布兰德斯的序署1900年12月，题名页1901。莱顿收藏指引正文及书目与[荷语传记](https://nl.wikipedia.org/wiki/Herman_Neubronner_van_der_Tuuk)同取原编者卒于1894年，馆方传记末句有异文。

### C38　荷兰皮尔松内阁

正式政府原有威廉明娜、皮尔松和德博福特，补司法、内政、海军、陆军、水利商业及工业、殖民地六位大臣。复工以来正式名簿新增18人。原三人、阿姆斯特丹定位和人员池不动。[政府及议会实际驻海牙](https://en.wikisource.org/wiki/1911_Encyclop%C3%A6dia_Britannica/Hague,_The)。`netherlands_pierson.json` 三表新增13个主体目录键，含正式政府及经济表荷兰银行原键。九人均与正式人物对应，其中六人为本批新增，三人沿用。另列六项沿革。

[1900年年鉴第983页](https://archive.org/details/almanachdegotha00unse_81/page/983/mode/1up)以1897年7月26日为题。[内阁条](https://parlement.com/kabinet-pierson-1897-1901)明确27日宣誓，皮尔松28日起兼任大臣会议主席。陆军大臣埃兰曾兼代海军至1898年1月12日，此后由前内阁主席的兄弟雅各布·亚历山大·鲁埃尔出任海军大臣。议会、国务委员会和名誉国务大臣不列入八部。

### C39　卢森堡艾申政府与军警

正式补内政、财政、公共工程三人，细化艾申本人的三项兼任。保留大公、政府组织与人员原键。商会按[自述](https://www.cc.lu/en/missions/our-history)交代1841年设立及首任会长的主张，人数估计移至来源说明，数字保留。复工后政府新增21、原职称改2，社会组织修订14。

五目录同名 `luxembourg_eyschen.json` 新增主体10键，含正式政府、商会原键。人物7键，含正式5位中的原2及新增3。技术3、沿革6、军事编制2。[年鉴960页](https://archive.org/details/almanachdegotha00unse_81/page/960/mode/1up)与[政府沿革53页](https://sip.gouvernement.lu/dam-assets/publications/brochure-livre/minist-etat/sip/livre/gouvernements_depuis_1848_-_version_2011/Gouvernements_depuis_1848-version_2011.pdf#page=54)合读。国务委员会和高等法院院长兼任，独立于四人政府。电话1897、电报1898、军警法定编制见[962页](https://archive.org/details/almanachdegotha00unse_81/page/962/mode/1up)。志愿兵包括军乐手，250人为特殊情况上限。累计868目录键，主体514、分支场所287、网络等67。人物639含正式53，技术401、沿革343、军事223，军队单位及舰船档数未变。

### C40　比利时德斯梅特·德纳耶尔第二届内阁

[年鉴692页](https://archive.org/details/almanachdegotha00unse_81/page/692/mode/1up)首席大臣兼财政、公共工程。工业及劳工写 Liebaert，代铁路邮电写 Libaert。[荷语表](https://nl.wikipedia.org/wiki/Regering-De_Smet_de_Naeyer_II)明列1900年2月5日才分任，[法语表](https://fr.wikipedia.org/wiki/Gouvernement_de_Smet_de_Naeyer_II)也作一人。农业大臣依荷语传记全名 Maurice Louis，陆军大臣的两种拼写保留。利奥波德二世兼任刚果自由邦君主，原总督继续分列。

正式政府新增4人，首席大臣补兼职，复工以来共新增25、原职称改3。三目录 `belgium_smet.json` 新增主体15键，含政府与天主教党两原键。人物8均对应正式表，含原4及新增4，沿革2。累计883目录键，主体529、分支场所287、网络等67。人物647含正式61，沿革345。

### C41　社会组织简介第一组

从穆罕默德查伊至法国激进派区段，33条正式简介将人数假设、角色边界、后世同名与登记口径等保留在各自原来源的内部说明，数字、名称、领导关系与身份不动。原资料的整体说明同步调整限定所在字段。现有宿主载入 `opening_note`，未据此认定所有界面均展示。复工以来社会组织累计47处不同记录。

[1900年天津名录123页](https://archive.org/details/directorychina1900/page/123/mode/1up)同列招商局与开平矿务局，后者分唐山、林西、天津、塘沽等处职员。官商网络、企业、矿场分列。报刊《新时代》的[法语资料](https://fr.wikipedia.org/wiki/Les_Temps_nouveaux_(journal))另列创办人与首期。

### C42　洪都拉斯至美国区段

整理44条正式组织简介，累计91条不同记录。保留身份、人数及内部估算范围。[英国职工大会](https://www.tuc.org.uk/sites/default/files/extras/congresspresidents.pdf#page=1)第32届普利茅斯列384名代表、181个工会、代表会员120万，与开局量相同，不能与所属工会相加。[贝尔福](https://www.gov.uk/government/history/past-prime-ministers/arthur-james-balfour)1891年初任下院领袖，1895年复任。

[大原社会问题研究所](https://oisr-org.ws.hosei.ac.jp/research/dglb/explanation/exp_detail/?exp_id=4-012-9000232)明确1897年7月5日劳动组合期成会及其与铁工的关系，未提供原说明中1899年约5700人的数额，暂留内部待追，5000初值不动。[商务社](https://encykorea.aks.ac.kr/Article/E0027082)分负商左社、褓商右社。[伊朗兄弟协会](https://www.iranicaonline.org/articles/anjoman-e-okowwat/)所述同一回历日期分别折为12月19、21日，采用月份，110为首次正式会议的到会人数。

### C43　属地和地方社会组织简介

斯卡圭至希瓦段55条简介采用原档案、章程、会史和研究所载的具体活动，保留原始链接、原有来源说明、人数及限定。复工后社会组织累计146条不同记录，含三批简介集中处理132条。按原有组织记录计，不将商站、学校等统一算作独立法人。西奥塔圣路加男校在1900年内停办，放入内部依据。

[苏里南篇第11页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n677/mode/1up)补银行1899年输入铸币，10万盾荷兰银币及144500盾外国铸币。帕拉马里博商贸人员网络与银行主体分开，铸币输入额与年平均金属准备也分开。

### C44　苏里南行政、警察与驻军

`suriname_administration.json` 四目录新增15键，治理、议会、法院等14个主体和军医院一处附属设施。人物8，含5份完整生卒日、籍贯与履历。议会13席任期与通译6人列在机关档内，未按行另建人物。沿革4，军事7。目录累计898键，主体543、分支场所288、其他67。人物655，沿革349，军事230，单舰巡驻作为事件资料，无新增舰艇基础档。

[《1900年苏里南年鉴》第26页](https://www.dbnl.org/tekst/_sur001190001_01/_sur001190001_01.pdf#page=45)刊印时代理总督任末留空。[总督传](https://parlement.com/node/21224)载1896年5月12日正式上任。[殖民报告](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n669/mode/1up)明确代理至1899年12月18日止。教育督学1月才返回，3月与工程局长的新任命后列。

[警察附表E¹](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n714/mode/2up)列1900年元旦21个外派栏、8级编制，含4人休假。[驻军](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n668/mode/1up)两张表按兵种、驻地各述一遍，另有17名士官兵住院。海军据[库拉索第3页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n941/mode/1up)与苏里南第3页互证，索默尔斯代克号不在元旦的苏里南驻地数内。

### C45　帕拉马里博病助、演艺与测绘

`paramaribo_societies.json` 三表新增目录58键。主体44含银行、公产局、25家以本身名义列管理或医药人员的病助组织、两协会、12家演艺团体、两教师组织及射击协会。另列总会分支2、共济会阅览场所1、救济和收容机构场所5、专项基金及委员会6。5份专业人士职务记录。沿原人物档补洛特与范奥斯特泽，技术4。累计956目录键，主体587、附属与场所296、其他73。人物660，技术405。

[《1900年苏里南年鉴》影印本第107至113页](https://www.dbnl.org/arch/_sur001190001_01/pag/_sur001190001_01.pdf#page=111)的26条病助记录含第7416分会。该分会在110页另有专条，首席与秘书同名，按一键记。两家基金自设药房，年鉴省略职员的空格未据次年补入。仅塔利亚剧社在所列演艺团体中自有会所。1899年9月教师协会普通会员136名，名誉会员6名另列。[《西方报》1916年9月29日洛特讣闻](https://resolver.kb.nl/resolve?urn=ddd:011091076:mpeg21:a0021)将民兵、道路与地图履历串联，刊载年份见[荷语传记](https://nl.wikipedia.org/wiki/Willem_Lodewijk_Loth)。

### C46　苏里南保险代理与医务顾问

`suriname_insurance.json` 两表新增目录30键。保险、承保人协会等主体23和代理商行3，医疗委员会2，另列劳合社市场及未明法人形式的纽约海险条目。人物3，沿行政和社团表回补4人。累计986键，主体613、附属与场所298、其他75。人物663。

[1900年版第106至107页](https://www.dbnl.org/arch/_sur001190001_01/pag/_sur001190001_01.pdf#page=110)25个保险条目中24个列代理或代表。公平人寿已撤代理，苏里南银行只代收旧保费。银行为纽约人寿及标准人寿的财务代理，另列业务代理与医生。[次版第110至111页](https://www.dbnl.org/tekst/_sur001190101_01/_sur001190101_01.pdf#page=207)皇家、劳合社、曼海姆、纽约承保人委员会代理不同，次版新增或补缺不倒填。商行键沿B线约定，境外承保人不作本地独立分公司。

### C47　帕拉马里博学校与技术教学

`paramaribo_education.json` 四表新增目录34键，工艺学校基金主体1、其他学校及馆舍32、裁剪班1。含元旦尚未开学的奥兰治学校。新增教师5人，回补行政及医务人物4人、教师协会1条，技术3，事件4。累计1020键，主体614、附属与场所330、其他76。人物668，技术408，事件353。

[学校名录](https://www.dbnl.org/arch/_sur001190001_01/pag/_sur001190001_01.pdf#page=166)按统计日与[次版](https://www.dbnl.org/tekst/_sur001190101_01/_sur001190101_01.pdf#page=294)分列。天主教市区女校两版合数1008、930，均与四校分列不合，不分摊差额。[教育督察报告](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n722/mode/1up)说明旧生转学、威廉学校改制与奥兰治学校1月8日开学；1899年底教师协会普通会员135人，名誉5人。植物学试课与尚待实施的园内实习分开。工艺学校开学18名学生、35名旁听者。赫尔斯通据[列乌温传记及所录毕业证书](https://www.dbnl.org/tekst/_ema001eman01_01/_ema001eman01_01_0009.php/)保留生年异文。

### C48　苏里南外区公校、教会学校与社区学校

`suriname_district_schools.json` 四表新增学校场所41、人物1、技术1、事件2。累计1061键，主体614、附属与场所371、其他76。人物669，技术409，事件355。

[年报附表G¹第6至8页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n726/mode/1up)分别列外区29校1652人、马罗恩社区8校185人和英属印度移民子女4校148人。仅第一项在7140名普通与扩展小学学生之内。市区女生附表2765，正文2767。两版年鉴辨明克莱维亚迁校及斯帕尔堡转任。同一糖业统计单元内马里恩堡两校与祖伦一校分列。[范肯彭书目](https://www.dbnl.org/tekst/kemp009suri02_01/kemp009suri02_01_0019.php)与[作者档案](https://www.dbnl.org/auteurs/auteur.php?id=spal003)补足斯帕尔堡著述和生卒。

### C49　苏里南电话网、海缆与军警

`suriname_telecommunications.json` 五表增电话处与法国电报电缆公司2主体，堡垒、7站、电报站9个场所，人物3，技术8，事件1，军事3。累计1072键，主体616、附属与场所380、其他76。人物672、技术417、事件356、军事233。

[1898年电话报告](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1899/page/n789/mode/1up)的14名军职人员不滚用。[年鉴电话名录](https://www.dbnl.org/arch/_sur001190001_01/pag/_sur001190001_01.pdf#page=69)按7局站与警察收件点区分。市区号码只摘组织和公用点。[元旦136部电话](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n686/mode/1up)含政府专用47部。新阿姆斯特丹堡木杆处理和电话机维修为当地应用，采购地与制造地分开，海缆修船离港日不作完工日。年鉴驻堡名录与年末分驻数分开。

### C50　库拉索及属岛行政、司法及军警

`curacao_administration.json` 四表按 `gap:curacao` 新增24键，行政与法院16、军警4、附属场所4。新增人物4、任命5、军事6。累计1096键，主体636、附属与场所384、其他76。人物676、技术417、事件361、军事239。无正式政体键，未改政府或舰队配置。

[《哥达年鉴》第987页](https://archive.org/details/almanachdegotha00unse_81/page/987/mode/1up)仍列旧财政主管与旧秘书，按[《殖民报告》第三篇第2页](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n940/mode/1up)分列1899年10月及12月改任、1900年1月检察长变动。[巴尔热传记](https://parlement.com/id/vg09lkxqcotx)区分任命与到任。六岛的九所法院另见[附表B²](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n953/mode/1up)。驻军士官兵编制225，实有175，军医、药剂及军官分栏。泽兰号3月到访不作元旦驻舰，原索默尔斯代克号仍在苏里南表。

### C51　库拉索六岛学校、宗教与照护

`curacao_education_welfare.json` 三表新增47键，教育委员会、宗教社群4、医疗委员会及市民医院计7主体，学校、分部与照护场所40。人物2含开局前已故创办人1，事件4。累计1143键，主体643、附属与场所424、其他76。人物678含已故29，技术417，事件365，军事239。

[学校附表D](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n956/mode/1up)列本岛23校3402人，两组院属学校各有四部。撤并旧校、修院与孤儿院人数均未另加。[其他五岛2058人](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n943/mode/1up)含荷属圣马丁首府公校57人。[基金会院史](https://www.sef.cw/ziekenzorg-voor-het-st-elisabeth-hospitaal)及[基肯斯传记](https://www.sef.cw/biografieen)载1855年创院、1856年授权购地、1857年首栋院舍建成。

### C52　荷属安的列斯公共工程、矿业与电报

`curacao_works.json` 三表新增7键，矿业公司3含后任受让人，银行2、停产砖窑1、渔户群体1。技术13、事件6。累计1150键，主体648、附属与场所425、其他77。人物678，技术430，事件371，军事239。

[阿鲁巴前期合同](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1899/page/n798/mode/1up)、[延期复工](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n945/mode/1up)、[1900年6月16日让渡](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1901/page/n798/mode/1up)、[出口附注](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1901/page/n828/mode/1up)分述旧公司停工、新公司接收与整修。风力抽水机属进口应用，铁矿化验与剑麻试种不作投产。[驻军造艇及港工](https://archive.org/details/UNIVERSITEITLEIDEN-DIG-KOLONIAAL-VERSLAG-1900/page/n943/mode/1up)不增舰数。电报沿用苏里南表的法国电报电缆公司。

### C53　莫桑比克公司与贝拉铁路

`mozambique_company.json` 三表新增21键，特许公司、三家铁路及承包商5，董事会下设委员会及监事会4、领地政府与11总署12。11名人物，6事件。累计1171键，主体653、附属与场所441、其他77。人物689，技术430，事件377，军事239。

[档案指南](https://www.aatt.org/site/index.php?op=Nucleo&id=1640)与[前总稽查的名册](https://archive.org/details/lacompagniedemoz00bonn/page/n31/mode/1up)分清1888年前身、1891年特许、1892年法定组成。1898年葡法英董事、监事及政府专员分列，未假定两年后全员在职。[1899年末律师函](https://archive.org/details/documentosoffic00mogoog/page/n17/mode/1up)与[1900年5月报告](https://archive.org/details/documentosoffic00mogoog/page/n32/mode/1up)区别两名董事缺席、委托与换任，两条葡境铁路的4名共同董事各一键。英国南非公司复用英属中非表。

### C54　贝拉改轨、通信与警务

`beira_works.json` 五表新增7键，葡监督署1、军屯民屯及交通场所5与电报局1。人物6均有开局后签报或职务，未视为元旦同职。技术8、事件4、军事4。累计1178键，主体654、附属与场所447、其他77。人物695，技术438，事件381，军事243。

[改轨协议回引](https://archive.org/details/documentosoffic00mogoog/page/n120/mode/1up)记旧轨两英尺，同[铁路史研究](https://utahrails.net/articles/central-africa-railroads.php)，与[伦敦律师函](https://archive.org/details/documentosoffic00mogoog/page/n13/mode/1up)差两英寸。海关卸料轻轨、正线翻修、新轨试行和1900年8月首车分列。[1898年初已撤军屯](https://archive.org/details/lacompagniedemoz00bonn/page/n37/mode/1up)与[1900年2月军事警察驻队](https://archive.org/details/documentosoffic00mogoog/page/n10/mode/1up)不能合并。

### C55　贝拉铁路董事与英属南非公司

`characters/mozambique_company.json` 原键深补2人，`organizations/central_africa_1899.json` 补英属南非公司董事及总办处，`organizations/beit_businesses.json` 新增4主体含前身，均有业务沿革。累计1182键，主体658、附属与场所447、其他77。人物仍695，技术438，事件381，军事243。

[殖民部1900年册](https://archive.org/details/colonial-office-list-1900/page/n333/mode/1up)与[1899年12月28日函](https://archive.org/details/documentosoffic00mogoog/page/n17/mode/1up)列不同董事会。贝特离开英属南非公司董事会后仍为它提名的铁路董事，见[Albrecht专著](https://archive.org/details/oapen-20.500.12657-27587)及[德文传记](https://www.deutsche-biographie.de/117583391.html)。马圭尔教育与执业据[牛津校友录](https://archive.org/details/alumnioxonienses03univ_0)及[律师名册](https://archive.org/details/cu31924096849850)同名条，未将家庭住址作出生地。

### C56　尼亚萨公司的特许、监督与董事

`nyassa_company.json` 五表15键，承办商、特许公司和驻地司法监督机关4，附属11。人物6含葡萄牙政府原键1及下批待入内阁1，技术1、事件7、军事1。累计1197键，主体662、附属与场所458、其他77。人物701，技术439，事件388，军事244。

[1899年公司专章](https://archive.org/details/portuguesenyass00edgcgoog/page/n92/mode/1up)与[所附法令](https://archive.org/details/portuguesenyass00edgcgoog/page/n320/mode/1up)分清董事会、监督专员、领地总督和驻地政府监督署。王令正文及编注日期不同，依正文，保留异文。[总督报告题页1905](https://archive.org/details/companhiadenyas00vilhgoog/page/n10/mode/1up)，序为1904。伊博迁治分步进行，未把阿梅利亚港选址当作迁治日。

### C57　葡萄牙内阁改组

正式政府补5人，细化2人兼管事务。阿尔波因、维拉萨的1897年董事任命复用C56。自恢复政府成员新增30、职衔修订5，另提尔皮茨仅译名。候选 `portugal_cabinet.json` 三表列部7、人5、事件4。累计1204键，主体662、附属与场所465、其他77。人物706，其中正式身份68，技术439，事件392，军事244。

[1900年《哥达年鉴》第1009页](https://archive.org/details/almanachdegotha00unse_81/page/1009/mode/1up)与[葡方政府沿革](https://web.archive.org/web/20130921060507/http://www.iscsp.utl.pt/~cepp/governos_portugueses/rotativismo/jose_luciano_2.htm)对读，首相自1897年兼内政，贝朗自1898年4月掌外交，8月18日另五人接任。布里托工程经历见[人物研究](https://www.academia.edu/1432265/Biografia_do_MOPCI_Elvino_de_Brito)，维拉萨与特莱斯任职另参考葡政治观察站。

### C58　尼亚萨勘察与地方工艺

`nyassa_survey.json` 四表增学会1、沿线生产者合记1、考察队2、人物10、技术12、事件4。累计1208键，主体663、附属与场所465、其他80。人物716，技术451，事件396，军事244。

[科普兰来函](https://archive.org/details/portuguesenyass00edgcgoog/page/n164/mode/1up)记录村庄手艺。[化验表](https://archive.org/details/portuguesenyass00edgcgoog/page/n240/mode/1up)与[总督报告](https://archive.org/details/companhiadenyas00vilhgoog/page/n334/mode/1up)分辨拉里科河淘样、卢里奥河北送验石英及后续勘探。铁路桥位均为勘察，电报材料按发运记录。

### C59　尼亚萨内地首领与军队

`nyassa_chiefs.json` 五表增首领辖地4、县署与摄政会2、远征队2、人物13、技术1、事件7、军事8。累计1216键，主体667、附属与场所467、其他82。人物729，技术452，事件403，军事252。

[葡方远征报告](https://archive.org/details/companhiadenyas00vilhgoog/page/n251/mode/1up)载1899年焚毁村庄后撤走。1900年维加斯纵队按葡方集结名册与[英手册](https://archive.org/details/handbkportuguesenyasaland)回述分列，不相加。[马塔卡、姆塔里卡两家继承](https://archive.org/details/companhiadenyas00vilhgoog/page/n295/mode/1up)均在1903年，前者三种异报保留，后者区分摄政和继位。

### C60　安戈谢岛、内陆及桑加热

`angoche_succession.json` 三表增王廷与谢赫领2、营地和学校2、氏族与网络3、人物键11、事件5。累计1223键，主体669、附属与场所469、其他85。人物键740，含开局前已故30，桑加热两名是否同人待定。技术452，事件408，军事252。

[博纳特《安戈谢的兴起》第133、136至139页](https://www.researchgate.net/publication/270795025_the_Ascendance_of_Angoche)区分岛上苏丹易卜拉欣与经营内陆商路的兄弟法雷莱。[卢皮第225页](https://archive.org/details/angochebrevemem00lupigoog/page/n230/mode/1up)记法雷莱于1902年第三季度末在姆卢利受推举。1895年博德金带装备进港却未见实勘，土地文件不作矿权。

### C61　安戈谢驻军、港测与工艺

`angoche_ports.json` 五表增海军及区政府2、分支场所5、生产者合记1、人物8、技术10、事件4、军事10。旧档 `characters/angoche_succession.json` 两人补同期称谓。累计1231键，主体671、附属与场所474、其他86。人物键748，技术462，事件412，军事262。

[1897年军报第33页](https://archive.org/details/acampanhacontra00ultrgoog/page/n38/mode/1up)与[第78页](https://archive.org/details/acampanhacontra00ultrgoog/page/n83/mode/1up)均称易卜拉欣为苏丹，后页载马托斯测量港口入口。[舰员名录](https://archive.org/details/acampanhacontra00ultrgoog/page/n85/mode/1up)有卢皮早年海军任职。技术分开局前港测2、后续调查4、后出地方手艺记录4。1899年三站不套用后续十三处计划。

### C62　葡属莫桑比克市政及区署

`mozambique_municipal.json` 组织、人物、里程碑与军事四表增15键、1人、7事件、2军情。累计1246键，主体682、附属与场所478、其他86。人物键749，技术462，事件419，军事264。主体含已撤销的历史机关，不等同开局仍在运作的机关总数。

[1896年12月10日令](https://archive.org/details/providenciaspub00albugoog/page/n39/mode/1up)第1至7条适用太特、安戈谢、伊博，第8条另定塞纳、索法拉市产处理。接续[莫苏里尔分离](https://archive.org/details/providenciaspub00albugoog/page/n327/mode/1up)、[洛伦索马贵斯市地](https://archive.org/details/providenciaspub00albugoog/page/n638/mode/1up)和[马夸纳新署](https://archive.org/details/providenciaspub00albugoog/page/n654/mode/1up)。条例与实际办理分开。

### C63　加扎军区与纳马赖斯战地工程

`gaza_district.json` 五表增10键、3人、4技术、3事件、8军情。累计1256键，主体685、附属与场所485、其他86。人物键752，技术466，事件422，军事272。技术分战地实作2、邮电章程与岗位表2。

[1897年10月9日令](https://archive.org/details/providenciaspub00albugoog/page/n645/mode/1up)船艇与警队属法定编制。另据[辅助队报告](https://archive.org/details/acampanhacontra00ultrgoog/page/n158/mode/1up)和[葡总统博物馆](https://www.museu.presidencia.pt/pt/conhecer/presidentes-da-republica-biografias/presidentes-da-ditadura/gomes-da-costa/)分辨在希布托署名的上尉与北部同姓区长，分列签报地和实际作业地。

### C64　洛伦索马贵斯与伊尼扬巴内港务

`lourenco_marques_ports.json` 五表增12键、1人、4项设备与勤务规定、6事件、4军情。累计1268键，主体688、附属与场所494、其他86。人物键753，技术470，事件428，军事276。

[引航员公会](https://archive.org/details/providenciaspub00albugoog/page/n376/mode/1up)早于新章。公会管理委员会和收款柜持钥人是两组职务。[港章第3条](https://archive.org/details/providenciaspub00albugoog/page/n664/mode/1up)代理顺序与8月临时任事分开。[奥尔内拉斯署名](https://archive.org/details/providenciaspub00albugoog/page/n702/mode/1up)和军报均称参谋长，葡文百科导语的总督说未采。

### C65　葡属刚果区长与驻地官署

`cabinda_governors.json` 组织、人物、里程碑三表增11键、13人、10事件。累计1279键，主体693、附属与场所500、其他86。人物档案键766，技术470，事件438，军事276。

[卡宾达驻地医生所编名表](https://archive.org/details/contribuioparao00silvgoog/page/n168/mode/1up)的到任、离港栏与任免脚注有时相隔数月。以[1900年鉴](https://archive.org/details/almanachdegotha00unse_81/page/1011/mode/1up)补各区署年鉴职称和驻地，另据葡文传记分开未到任人选与相邻地区实职。卡宾达港、驻地与葡属刚果区沿用地理表层级。

人物计数修订。C54贝拉与C61安戈谢原各计一档，误用了同一键。C64时753份对应752键。本批将 `angoche_ports.json` 人物、里程碑及军事三表的全名军官分至 `mz_eduardo_ferreira_costa`，贝拉电文仍用 `mz_eduardo_costa`。拆分1，合并0。[美国国会图书馆著者记录](https://id.loc.gov/authorities/names/no97008640.json)证实军官著作使用简称，未足以确认贝拉署名也指此人。累计按档案键，不能据此断定为两位不同人物。

### C66　恩戈约摄政会议与两家署名

`ngoio_regency.json` 组织、人物、里程碑、技术四表增1个摄政机构、2个亲属群体、18份人物档案、3事件和1项后出航海实务记载。累计1282键，主体694、附属与场所500、其他88。人物784，其中开局前已故新增3人。技术471，事件441，军事276。

[摄政说明](https://archive.org/details/contribuioparao00silvgoog/page/n156/mode/1up)、[当地亲属辨析](https://archive.org/details/contribuioparao00silvgoog/page/n14/mode/1up)与[签名及附证](https://archive.org/details/contribuioparao00silvgoog/page/n161/mode/1up)对读。叔侄均称希科，卢恩巴另有同名者，两组各占两档。西梅兰布科请愿、条约列名和实际出席各有范围。[葡爵谱卷一](https://archive.org/details/resenhadasfamili01silvuoft/page/325/mode/1up)载1871年封爵与儿子姓名，地方继嗣另议。

### C67　卡宾达医院、供水与驻防

`cabinda_hospital.json` 五表增10键、1人、8项技术应用、6事件、2军情。回接C65、C66两张事件表的医生身份。累计1292键，主体698、附属与场所506、其他88。人物785，技术479，事件447，军事278。

[驻地医生记述](https://archive.org/details/contribuioparao00silvgoog/page/n58/mode/1up)以1897年离任为界，四栋建成，第五栋只有铁柱。[供水](https://archive.org/details/contribuioparao00silvgoog/page/n368/mode/1up)按井与院内地面两个参照点记水箱高度。`organizations/cabinda_hospital_months.tsv` 依[横排原表](https://archive.org/details/contribuioparao00silvgoog/page/n63/mode/1up)转录1891年1月至1896年6月共66个月，每日最高与日均在院人数、在院人日和入院人次各列。原表横线与两处辨读未明留空，未据平均值回填。医生休假时另有人主持，月表未作医生个人业绩或常住人口。

### C68　上海棉纺业与稽查公局

`shanghai_cotton.json` 组织、技术、里程碑三表增12个主体、11项应用与生产记录、7事件。累计1304键，主体710、附属与场所506、其他88。人物785、技术490、事件454、军事278。12个目录键全部复用工业及资本表引用，含2家旧厂和1个业务停顿的公局，未按元旦同期开业数计。

[十年报告印513](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=306)把厂产和专利分列，[清史稿卷471](https://zh.wikisource.org/wiki/清史稿/卷471)记盛宣怀筹办华盛。商录夹广告处按扫描序号回到[华盛](https://archive.org/details/directorychina1900/page/n266/mode/1up)与[浦东茂生](https://archive.org/details/directorychina1900/page/n269/mode/1up)。据英文商名保留不同来源的中文题名，尤须注意大纯与大生、洋行与同名纱厂、丝厂与棉厂之别。

### C69　洋行、厂务与文友辅仁会

`shanghai_cotton_staff.json` 组织、人物两表增6个主体、19份人物档案。累计1310键，主体716、附属与场所506、其他88。人物804、技术490、事件454、军事278。怡和复用香港行业表，另4家洋行及1社团新增。

[上海商录](https://archive.org/details/directorychina1900/page/n241/mode/1up)列瑞记经理棉纺与缫丝两业，[香港部分](https://archive.org/details/directorychina1900/page/n413/mode/1up)列怡和各项代理。洋行在企业所任总经理与厂内另列的个人经理均保留。[文友辅仁会](https://archive.org/details/directorychina1900/page/n272/mode/1up)所列丹福思与工程人员同地同名缩写合记一档。老公茂经理和梳棉主管只凭同姓不能归并，后者保留在关系说明。

### C70　两广督署交接

`liangguang.json` 组织、人物、里程碑三表增2个主体、2档、6事件。累计1312键，主体718、附属与场所506、其他88。人物806，含69个正式身份。技术490、事件460、军事278。正式表将原李鸿章的职衔改为署理两广总督，至本批恢复后职衔订正6项。省级暂署人员只列候选。

[疆臣年表](https://zh.wikisource.org/wiki/清史稿/卷200)与史语所[李鸿章](https://newarchive.ihp.sinica.edu.tw/sncaccgi/sncacFtp?ACTION=TQ,sncacFtpqf,SN=002242,2nd,search_simple)、[德寿](https://newarchive.ihp.sinica.edu.tw/sncaccgi/sncacFtp?ACTION=TQ,sncacFtpqf,SN=001402,2nd,search_simple)资料分列署、暂署。李鸿章于[1900年1月16日赴督署](https://web.archive.org/web/20210125081259/https://hk.history.museum/documents/54401/4077214/Dec+2015.pdf)，[四月丁酉实授](https://zh.wikisource.org/wiki/清史稿/卷24)。未见日记或交代册证明接印日。

### C71　南洋公学与轮电助学

`nanyang.json` 组织、人物、里程碑、技术四表增4个主体、1个开局后附属班、4档、8事件、2项电报应用。累计1317键，主体722、附属与场所507、其他88。人物810，技术492，事件468，军事278。

[交大校史](https://web.archive.org/web/20111109133459/http://jdxiaoshi.sjtu.edu.cn/szdjwz_view.jsp?id=2)区分1896年拟设两馆经费与谕旨。[海关报告印505](https://archive.org/download/CustomsDecennialReports18921901Vol1/Customs%2C%20Decennial_Rept_1892-1901%20vol%201.pdf#page=302)记学校1897年9月开学与轮电两局各年拨五万两，和早先两馆合计十万两提议分列。按[商录](https://archive.org/details/directorychina1900/page/n277/mode/1up)区分督办、总理和监院。福开森1902年博士学位与[战乱中设班](https://sjtuhistory.sjtu.edu.cn/info/1011/1464.htm)均后置。津沪电报竣工与营业保留原记农历日次。

### C72　经正女学与电报沪局

`jingzheng.json` 组织、人物、里程碑、技术四表增3个主体、2个分支、3人、5事件及1项技术训练与运营。累计1322键，主体725、附属与场所509、其他88。人物813，技术493，事件473，军事278。

[刘广京《商人与经世》](https://web.archive.org/web/20200823161628/http://www.mh.sinica.edu.tw/MHDocument/Publication/Publication_592.pdf#page=32)与[上海职业技术教育志](https://web.archive.org/web/20190420082201/http://www.shtong.gov.cn/newsite/node2/node2245/node76660/node76666/node76697/node78789/userobject1ai95727.html)对照。总局与沪局、经正集与女学校分列。经正女学总校和时化分校停办有时间差，开学日公历异说存于候选。1900年1月24日立储与其后经元善等联署不混为一日。

### C73　格致书院、江南制造局翻译馆与科技刊物

`gezhi.json` 组织、人物、里程碑、技术四表增3主体、1附属机构、1种刊物、3档、4事件、5项科技传播记录。累计1327键，主体728、附属与场所510、其他89。人物816，含开局前去世34档。技术498，事件477，军事278。

[翻译馆研究](https://cssn.cn/skgz/bwyc/202503/t20250303_5855187.shtml)区分试译、开馆、出版与中文术语拟定，未据译书推机器投产。[格致书院研究](https://doi.org/10.1017/S0007087400033835)与沪志分别涉及傅兰雅、徐寿的办学分工。[1900年商录](https://archive.org/details/directorychina1900/page/n249/mode/1up)仍有《格致汇编》，未将停刊后的列名当作新刊面世。狄考文在沪讲课与在登州办学分开。

### C74　斯威士兰王廷与摄政

`swazi_regency.json` 组织、人物、里程碑三表增1主体、1个正式顾问网络原键、11档、7事件。累计1329键，主体729、附属与场所510、其他90。人物827，含开局前去世36档。技术498，事件484，军事278。

[Gillis 印186注30](https://sahistory.org.za/sites/default/files/archive-files/d._hugh_gillis_the_kingdom_of_swaziland_studiesbook4you.pdf#page=203)据王廷署函记布努12月11日卒。[Jones 战时研究](https://samilitaryhistory.org/vol113hj.html)写作10日夜，同时记19日已有顾问报丧。[纪念公园所述](https://web.archive.org/web/20150302103153/http://www.sntc.org.sz/cultural/sobhuza.asp)幼儿获选与1921年12月22日移交政务是两个阶段。王廷署名的议事会未逐人指认为利科科成员。

正式 `events_1900.json` 修订 `zombodze_gift` 的背景及标题所用亲属称谓，依据 Jones 的 Swazi diplomacy 段。去除交易处理说明，区分克罗赫与格罗布勒两次赠牛。选项 `refusal` 仍带记账提示，单记此处，未动选项及互动资料。

### C75　战前官署、撤离和民团

`swazi_offices.json` 五表增7个组织键、8份人物档案、6事件、6军警记录、1项机枪使用证据。累计1336键，主体733、附属与场所513、其他90。人物835，技术499，事件490，军事284。

[1900年哥达印1090](https://archive.org/details/almanachdegotha00unse_81/page/n1127/mode/1up)仍列布努及战前职官，[Jones](https://samilitaryhistory.org/vol113hj.html)载1899年10月3日官署停办和4日撤离通告。将驻地专员署、法院、警队和共和国民团列主体，邮电处、英方领事馆及边区交战警站列分支。后者仅据交战地关联。英国领事 Johannes Smuts 与共和国国家检察长 Jan Smuts 各有其人。1898年警队扩员、1899年演练和战时民团人数各有时点，未推算元旦兵额。

### C76　斯威士兰矿商、报刊和传教站

`swazi_business.json` 组织、人物、里程碑、技术四表增6个主体、6个分支或场所、1报刊、8档、6事件、2项运输实务。累计1349键，主体739、附属与场所519、其他91。人物843，技术501，事件496，军事284。

复用工业表皮格斯峰公司、矿业工商会两键。[特许权变动](https://sahistory.org.za/sites/default/files/archive-files/d._hugh_gillis_the_kingdom_of_swaziland_studiesbook4you.pdf#page=68)与生产经营分别处理。[Jones 第2节](https://samilitaryhistory.org/vol113hj.html)记录车队人数及备车、牲畜，不能折作雇员或机具。报纸依[驻地媒体介绍](https://web.archive.org/web/20131202233453/http://www.sz.one.un.org/index.php/about-swaziland/media/125-times-of-swaziland-newspaper)与撤离材料分建刊、停刊。[马拉·莫](https://dacb.org/stories/eswatini/moe-malla/)按在任地与离站期处理。

### C77　南非共和国行政委员会

正式政府新增布尔格、沃尔马兰斯两人，茹贝尔原职兼副总统。恢复工作以来正式政府共增32人，7条旧职称订正。组织、人物、里程碑三表 `transvaal_executive.json` 增行政委员会和两院3主体、8档和5个时点。累计1352键，主体742、附属与场所519、其他91。人物851，含正式政府71人、已故37人，事件501，技术501，军事284。

[1900年哥达印1088](https://archive.org/details/almanachdegotha00unse_81/page/n1125/mode/1up)列两名非当然委员。[1889年宪法第82、83条](https://archive.org/details/cu31924030542165/page/485/mode/1up)所列两席表决权相同，正式名册按沃尔马兰斯的补选经历区分职称。克鲁格1899年5月1日议会讲话[第2至3项](https://archive.org/details/memoirsofpaulkru00kruguoft/page/368/mode/1up)及[第13项](https://archive.org/details/memoirsofpaulkru00kruguoft/page/371/mode/1up)区分兄长病退与本人当选，补缺关系参[南非语传记](https://af.wikipedia.org/wiki/A.D.W._Wolmarans)。[5月31日两人同赴布隆方丹](https://archive.org/details/memoirsofpaulkru00kruguoft/page/273/mode/1up)。[次年议会报告](https://archive.org/details/memoirsofpaulkru00kruguoft/page/385/mode/1up)区分科克、茹贝尔死亡和副总统、总司令继任。克龙涅的当然席位见[1897年决议](https://archive.org/details/cu31924030542165/page/514/mode/1up)，待查后法。史末资仍依原表登记为国家检察长。

### C78　奥兰治自由邦行政委员会与法院

`orange_free_state_executive.json` 组织、人物、里程碑、军事四表增4个主体、1个附属处、9档、5事件及1条随军履历。累计1357键，主体746、附属与场所520、其他91。人物860，事件506，技术501，军事285。

[原宪法第42至47条](https://archive.org/details/cu31924030542165/page/293/mode/1up)、[1856年补充规定](https://archive.org/details/cu31924030542165/page/305/mode/1up)与[1900年哥达印977](https://archive.org/details/almanachdegotha00unse_81/page/n1014/mode/1up)区分两名当然委员、三名议会选举委员及记录员。[克鲁格回忆录印264](https://archive.org/details/memoirsofpaulkru00kruguoft/page/264/mode/1up)明确费舍尔拒任邻国国务秘书，故1898年的当选与赖茨实际任职分别存录。[1900年4月2日总统咨文](https://archive.org/details/memoirsofpaulkru00kruguoft/page/381/mode/1up)说明临时迁政府，未改元旦驻点。[赫尔佐格](https://web.archive.org/web/20181003011358/https://www.afrikanergeskiedenis.co.za/generaals/biografiese-profiele/profiel-generaal-jbm-hertzog/)随军法律事务与原法官席位共用身份。

`gw_564`、`orange_free_state`、`organization:gov_orange_free_state`、`place:bloemfontein` 有既有登记。首府节点未见直接对应的正式官署行政区。红十字会使用政体兜底区9500且无席位绑定，未按该号或现代区位补政府原表。

### C79　历史事件中的接口说明

正式 `events_1900.json` 仅修订54条背景，累计涉及55个事件。原条目的 `source` 是各史实的出处，位于同一事件内。宣战、赔款、军舰、人物生死、政权交接等背景删去接口、结算、底图和分支处理说明，保留历史叙述。参见[古巴政权交接](https://history.state.gov/historicaldocuments/frus1902/d6)、[墨西哥革命年表](https://www.loc.gov/exhibits/mexican-revolution-and-the-united-states/timeline.html)、[日韩吞并条约文件](https://history.state.gov/historicaldocuments/frus1910/d705)、[七月危机](https://encyclopedia.1914-1918-online.net/article/july-crisis-1914-1-1/)、[华盛顿会议](https://history.state.gov/milestones/1921-1936/naval-conference)及原条其他链接。地方约束、莫雷洛斯、调停与后续会议、会议派、复辟及两条制宪路径共8条假设仍用条件句，与历史已发生的行动区别。

`russo_japanese_war/hostilities` 与 `july_ultimatum/escalate` 选项带外交状态提示，`barbados_agricultural_conference/minutes`、`isabel_choiseul_transfer/islands` 等仍有材料范围或操作说明。涉及政区、款额、留款时长的选项保留玩家决策所需的范围。所有选项与效果均未改动。

`qing_abdication` 据[宣统三年十二月二十五日退位诏书](https://zh.wikisource.org/wiki/清帝退位詔書)所载「定為共和立憲國體」「與民軍協商統一辦法」叙及1912年2月12日诏令，不把南北统一协商当成南京临时政府的成立日期。

### C80　年度统计与跨地材料说明

正式 `events_1900.json` 续清理41条背景，累计涉及96个事件。删去统计运算、不应如何解读的旁白及模拟说明，保留所述事项、原引资料及适用单位。如[巴哈马贸易](https://en.wikisource.org/wiki/The_New_International_Encyclop%C3%A6dia/Bahamas)是进出口额，路易港601人是城市死亡登记中的疟疾项，[瓜德罗普等地的展项](https://cnum.cnam.fr/pgi/redir.php?ident=4XAE69.4&onglet=d)出自巴黎世博会行政技术总报告第四卷印317、341至342页。喀麦隆和法属刚果边界测量用德国联邦档案馆照片档号137-022146。其余仍按各事件内 `source` 定位，仅本格拉铁路一条同时更正题名，未变动选项及事件规则。

本格拉铁路据[葡萄牙《铁路公报》第309号第6页](https://www.cp.pt/info/documents/d/cp/1900-gazeta-n309?download=true#page=6)所刊1900年10月20日部令及第10页工程会商，区分1899年授权、1900年勘测方案及指令所定的1901年元旦预计开工日期，不据此认定如期开工。原题误把国王经海军与海外部下达开工命令写成授权环节，故改为拟定开工日期。

### C81　西班牙海军整顿、建造与改装

`spain_armada.json` 组织、军事、技术、里程碑四表增4个主体、5处设施、40份舰艇档案、7项工程记录、5个时点。累计1366键，主体750、附属与场所525、其他91。人物860，事件511，技术508，军事285条另列舰艇，恢复以来增82舰档。泰晤士铁工造船厂复用日本海军表原键。正式 `fleet:spanish_home` 为合并估算，无具名舰艇可按此直接调整。

- [1900年5月19日《马德里公报》印836至837页](https://www.boe.es/gazeta/dias/1900/05/19/pdfs/GMD-1900-139.pdf#page=3)第1条依次列5巡洋舰、4鱼雷炮舰、1运输舰、7炮舰、4鱼雷艇、5缉私船，共26个舰名。部分舰史称25。按王令保留 General Valdés 的运输船类别，与[布拉西年鉴](https://archive.org/details/brassey-s-naval-annual-1901/page/68/mode/1up)有异。第2条换炉或大修时除籍者3名，其中 Numancia 和 Vitoria 亦在第3条可先增员的5舰内。第4条为 Lepanto 实习学校。前三条与第4条去重共33名，另列引进、建造、改名停建等7舰。未据5月在册反推元旦可用。
- [1901年1月4日公报印38页](https://www.boe.es/gazeta/dias/1901/01/04/pdfs/GMD-1901-4.pdf#page=2)第一栏底至第二栏顶，授权提交 Isabel II、Temerario、Vicente Yáñez Pinzón 和 Martín Alonso Pinzón 的法案。不同于[西语舰史](https://es.wikipedia.org/wiki/Isabel_II_(1889))直接写作撤销前令。同号印42页另有物资局在1900年12月31日签发的第二次拍卖公告。
- [西班牙舰史整理](https://vidamaritima.com/2011/09/los-cruceros-acorazados-de-la-clase-princesa-de-asturias/)引1893年4月15日《航海与商业杂志》、1894年《自然》及1955年厂史。两舰动力来源与在制状态据同期材料，技术数值区分设计与试航。外购、试航、下水、交付和训练用途分开存录。

### C82　西班牙摄政与西尔韦拉内阁

正式政府补5人，西尔韦拉增兼外交一职，复工共新增37人、8条原职衔更正。三表 `spain_silvela.json` 增7部、9份同身份履历、8个时点。累计1373键，主体757、附属与场所525、其他91。人物869，含正式政府80人。事件519，技术508，军事285及另列舰档。

- [年鉴印758](https://archive.org/details/almanachdegotha00unse_81/page/n795/mode/1up)与[1899年3月7日公报印889至890](https://www.boe.es/gazeta/dias/1899/03/07/pdfs/GMD-1899-66.pdf)对读。组阁3月4日，海军大臣王令5日。此后[10月2日陆军部更替](https://www.boe.es/gazeta/dias/1899/10/05/pdfs/GMD-1899-278.pdf)与[10月24日司法部更替](https://www.boe.es/gazeta/dias/1899/10/25/pdfs/GMD-1899-298.pdf)另记。西尔韦拉在[1900年4月18日](https://www.boe.es/gazeta/dias/1900/04/19/pdfs/GMD-1900-109.pdf#page=5)才由外交兼职转掌海军，故5月舰籍王令的签署人未回填元旦的海军部。后续任止参[西班牙研究机构大臣任职表](https://web.archive.org/web/20160303165043/http://humanidades.cchs.csic.es/ih/paginas/jrug/diccionario/titulares/depar_mn.htm)。
- [皇家学院](https://www.rae.es/academico/francisco-silvela)记西尔韦拉1845年生，保留原值。阿斯卡拉加出生年月日依西语传记正文，未按附表卒年年龄倒推。另据参议院档案[戈麦斯·伊马斯](https://www.senado.es/web/conocersenado/senadohistoria/senado18341923/senadores/fichasenador/index.html?id1=1252)、[德拉托雷](https://www.senado.es/web/conocersenado/senadohistoria/senado18341923/senadores/fichasenador/index.html?id1=2930)、[皮达尔](https://www.senado.es/web/conocersenado/senadohistoria/senado18341923/senadores/fichasenador/index.html?id1=2241)分录选举、受洗及出生证明，未借同姓人物补亲属或履历。

### C83　贝专纳兰保护地的派驻机构与警队

`bechuanaland_authorities.json` 四表新增5个目录键、5人、3项沿革、3条军事资料。`characters/colonial_officeholders.json` 沿古尔德-亚当斯原键补出生、亲属、教育、战职和调任。累计1378键，主体759、附属与场所528、其他91。人物874，事件522，技术508，军事288及另列舰档。

- [1900版印219](https://archive.org/details/colonial-office-list-1900/page/n331/mode/1up)与[1901版印263](https://archive.org/details/ldpd_11897910_001/page/n370/mode/1up)并读。马弗京是署址，南北两区驻地另列。分部人数与 `military/central_africa_1899.json` 的第一分部沿同一单位互引，军官总数、名册列名及本地警队人数三者未相加。实地桥防与撤离另据[南非军事史学会刊](https://www.samilitaryhistory.org/vol132rb.html)。
- [阿什伯纳姆](https://archive.org/details/ldpd_11897910_001/page/n516/mode/1up)与[古尔德-亚当斯](https://archive.org/details/ldpd_11897910_001/page/n554/mode/1up)所列履历另与[任期汇编](https://www.worldstatesmen.org/Botswana.html)比对。南区瑟蒙卒年与汇编所列任止年相冲突，后出书记员升迁未写回开局。

### C84　贝专纳兰铁路工程与边境战事

五表 `bechuanaland_rail.json` 增6个主体键含运输表已有2键、4人、4项沿革、5条技术、5条军事。累计1384键，主体765、附属与场所528、其他91。人物878，事件526，技术513，军事293及另列舰档。

- [博茨瓦纳铁路年表](https://www.botswanarailways.co.bw/timeline)和[工程史](https://www.tothevictoriafalls.com/vfpages/railway/bulawayo.html)区分业主、开普官铁、施工队与勘测队。分段长度、公告班次和改名口径沿 `transport/bechuanaland_rail.tsv`。陶尔勘线、进口夹板误期、木栈桥、河床临时轨和钢枕道砟为5项具体工程事实，合同速度、改名登记及各桥永久改建未另算。罗得斯的董事身份据[殖民部名录印221](https://archive.org/details/colonial-office-list-1900/page/n333/mode/1up)，[当地传记](https://www.sahistory.org.za/people/cecil-john-rhodes)所述金伯利活动不当作军衔。
- [Burrett](https://www.samilitaryhistory.org/vol132rb.html)记 HM Powerful 为装甲列车。斯瓦特一方遭该列车攻击。1899年10月鳄鱼潭桥防、11月底德兰士瓦一方增援和1900年1月罗得西亚团抵达在两批依时分列，未由战后估计倒推元旦驻军。

### C85　贝专纳兰地方首领与教育

`bechuanaland_dikgosi.json` 四表新增10键、7人、7节点、4项技术。C83组织表对齐帕拉派译名。累计1394键，主体772、附属与场所531、其他91。人物885，事件533，技术517，军事293及另列舰档。五部以治理主体计，不将群体名称解释为正式社团或全部独立政体。

- [劳埃德1895年修订增补本](https://archive.org/details/threegreatafric00lloygoog)，印20页洗礼簿、111至117页迁治与亲属、134页恩加米湖亲属和授课许可。卡马的父亲、外甥和儿子有相近的译写，分开处理。印155至176页、246至255页与两版名册对读，保留巴托恩住处与卡涅活动、塞贝莱起年异说。
- 印265、273至282页述9月6日抵英，11月6日仅两位首领出席，7日复函原文、回函异议及20日三人觐见。与马圭尔、维多利亚及张伯伦旧身份相连。拟划线不是交地或通车日。[1893年卡马传](https://archive.org/details/storyanafricanc00brugoog)印60、68页述牛拉犁、分区教室与电报局。[哈里斯1922年传记](https://archive.org/details/khamagreatafrica00harr)印82及97页回溯教室、通报和迁都申请。卡涅学校讲授见闻按知识传播计。

### C86　马弗京围城期间的派驻官员、治安与报馆

`mafeking_siege.json` 五表增9键、4人、4节点、2项技术、4条军事。人物旧表 `colonial_officeholders.json` 和 `bechuanaland_authorities.json` 补古尔德-亚当斯、沃尔福德和潘泽拉的战时职务。累计1403键，主体779、附属与场所532、其他92。人物889，事件537，技术519，军事297及另列舰档。

- 《马弗京邮报》[12月9日令](https://archive.org/details/mafekingmail00mafe/page/n73/mode/1up)、[第36号所刊20日令与21日勘误](https://archive.org/details/mafekingmail00mafe/page/n85/mode/1up)列法庭轮值、参谋长代理与铁路控制。莫尔的资序限现场可任事的官铁人员。[1月9日](https://archive.org/details/mafekingmail00mafe/page/n110/mode/1up)已见塞西尔本人签令，[次日](https://archive.org/details/mafekingmail00mafe/page/n112/mode/1up)始见潘泽拉获任法庭成员。通令排班未直接当作次日实到。
- [元旦第42号](https://archive.org/details/mafekingmail00mafe/page/n96/mode/1up)载图书馆委员会募款消息与印行署名。[合订本序言](https://archive.org/details/mafekingmail00mafe/page/n2/mode/1up)载排字、机印与员工轮值守城。[步枪队与铁路分队名册](https://archive.org/details/mafekingmail00mafe/page/n4/mode/1up)分栏标题不通用，后编名册不作元旦人数。对读[贝利围城日记](https://archive.org/details/mafekingadiaryof00bail)印12、28至31、69至71及101页，城防队、保护地团与警察分列。

### C87　巴苏陀兰驻地专员和骑警队

`basutoland_commission.json` 四表增2键、10人、3节点、2条军事。旧人物表 `colonial_officeholders.json` 补拉格登。累计1405键，主体780、附属及场所533、其他92。人物899，事件540，技术519，军事299及另列舰档。

- [1900版印218页](https://archive.org/details/colonial-office-list-1900/page/n328/mode/1up)与[1901版印262页](https://archive.org/details/ldpd_11897910_001/page/n369/mode/1up)均列七位助理专员，复姓 Enraght-Moony 两版中间分别为句点和逗号，据 Gillis 印123至124页调出和推荐记录连读。副督察12名与拉格登[接管初期130人](https://archive.org/details/basutosmountaine02lagd/page/568/mode/1up)不合计。印659至661页所附1884年条例另有宣誓和裁判权限。
- 拉格登自述[1893年接事](https://archive.org/details/basutosmountaine02lagd/page/580/mode/1up)，同书印676页与[1919年郡族名录](https://archive.org/details/countyfamiliesof59walf)同起年。[1894年授勋](https://www.thegazette.co.uk/London/issue/26472/page/2/data.pdf)和[1897年授勋](https://www.thegazette.co.uk/London/issue/26864/page/3441/data.pdf)均列政府秘书兼会计。[履历](https://archive.org/details/ldpd_11897910_001/page/n573/mode/1up)明印1898年。保留任期汇编先代理至1894年说，实授日待任命书。斯洛利[1895年代理](https://archive.org/details/ldpd_11897910_001/page/n609/mode/1up)和接替拉格登分列。

### C88　巴索托大首领、地方首领与公众大会

`basutoland_paramount.json` 四表增2键、8人、5节点、5条军事。累计1407键，主体781、附属及场所533、其他93。人物907，事件545，技术519，军事304及另列舰档。

- [马丁1903年第一章](https://archive.org/details/basutolanditsleg00martrich)分别记述大首领和政府驻地、年度大会、各支首领。[达顿印78页](https://archive.org/details/basutoofbasutola00dutt/page/78/mode/1up)、[莫里贾出版的教会史印228、231页](https://archive.org/details/centuryofmission00elle/page/228/mode/1up)、[家谱](https://web.archive.org/web/20170630221838/http://members.iinet.net.au/~royalty/states/africa/lesotho.html)与[拉格登的年表](https://archive.org/details/basutosmountaine02lagd/page/678/mode/1up)对读，保留大首领继任及卒日异说。1903年咨询机关协议和1905年组成说不前移。
- [1898年战斗](https://archive.org/details/basutosmountaine02lagd/page/596/mode/1up)中乔纳森支援马苏帕，后来英布战争中转助当地驻地官。乔尔的对外立场未当自由邦任职。[1899年10月18日斯泰恩公告](https://archive.org/details/basutosmountaine02lagd/page/601/mode/1up)与英方守边命令各列发布方。印604至610页分别记马塞卢守备、次年韦佩纳围城和医疗救援，不合算动员数。

### C89　巴苏陀兰邮政、电报与村际传讯

`basutoland_communications.json` 三表增3键、1人、3项技术。累计1410键，主体781、附属及场所535、其他94。人物908，事件545，技术522，军事304及另列舰档。马塞卢邮局与官办邮储分别按局所和附属业务登记，村际传讯人按非正式网络登记。

- C87两版名录与 `transport/basutoland_services.tsv` 同源，1901版七处电报站包含1900版所列两处。马塞卢局长未径作储蓄或电报主管。[马丁印99至100页](https://archive.org/details/basutolanditsleg00martrich/page/99/mode/1up)对比接力高声传讯和电报消息，限巴苏陀兰南部战事见闻。

### C90　莫里贾的出版、教学与工场

`basutoland_morija.json` 四表增11键、6人、4节点、6项技术。累计1421键，主体782、附属及场所544、其他95。人物914，含开局前已故38人，事件549，技术528，军事304及另列舰档。巴黎福音传教会、当地分支、传教站、学校、出版设施与报刊分层归档。阿道夫·马比耶只记生前经历。

- [莫里贾档案馆](https://www.morijamuseum.org/archivalcollection)的馆藏说明与[1908年分站表](https://archive.org/details/75thanniversaryo00pari/page/n1/mode/1up)、[法册印264、378页](https://archive.org/details/livredordelamiss00boeg/page/378/mode/1up)对读。[印637页](https://archive.org/details/livredordelamiss00boeg/page/637/mode/1up)明确圣经学校校长与休假代职。莫福洛据[百科传记](https://www.britannica.com/biography/Thomas-Mokopu-Mofolo)及[印659页](https://archive.org/details/livredordelamiss00boeg/page/659/mode/1up)，战时中断日期未定。
- [印653至655页](https://archive.org/details/livredordelamiss00boeg/page/654/mode/1up)转引卡萨利斯1900年报告，书局年度销售与印刷所印本书价分列供经济专题复用。[英译第三版印28页](https://archive.org/details/historyofbasutol00unse/page/28/mode/1up)职工数为1890年。大型机移装两说、1882年引进滚筒机、1904年组装工场及1905年已投入运转的动力设备另列。对读[英册印15至16页](https://archive.org/details/75thanniversaryo00pari/page/n17/mode/1up)与[1938年史印276至277页](https://archive.org/details/centuryofmission00elle/page/276/mode/1up)，后期周刊和双周刊异说不倒推。

### C91　莱洛阿伦与马塞卢的实业教育

`basutoland_industrial_schools.json` 四表增4键、4人、4节点、7项技术。累计1425键，主体782、附属及场所548、其他95。人物918，含开局前已故39人，事件553，技术535，军事304及另列舰档。马塞卢学校是后续主体，当前人物分别保留退休、已故与代理状态。

- [贝尔希署名的印628至631页](https://archive.org/details/livredordelamiss00boeg/page/630/mode/1up)写明前任1898年10月4日身故，与[履历](https://archive.org/details/livredordelamiss00boeg/page/379/mode/1up)和1938年英译校史印262、275页吻合。[1908年册](https://archive.org/details/75thanniversaryo00pari/page/n25/mode/1up)所记1904年卒与此冲突。机械工普伦的塞内加尔经历和退休年份见法册印325页。
- [萨金特1905年11月30日实地记录](https://archive.org/details/reportoneducati00sarggoog/page/n141/mode/1up)印125至127页列31名学徒、分科及施工范围。[1906年4月5日](https://archive.org/details/reportoneducati00sarggoog/page/n204/mode/1up)印188至192页记政府学校1月底收徒、主楼上月奠基，五工种29人在读与一人将到分开。法册记1905年运作，不能将当时任教人员与实际招生合为一事。拉格登印612、617页的募款与奠基另列。

### C92　当地牧师、教师与教会决策

`basutoland_pastors.json` 三表增11个附属机关、学校及驻站键，11人、6节点。累计1436键，主体782、附属及场所559、其他95。人物929，事件559，技术535，军事304及另列舰档。曾任骑警的莫泰邦、赴洛夫代尔的约翰·莫哈佩洛阿及莫福洛的教师塞戈埃特沿用已有机关。未给试任三人按行序分配空缺站。

- [法册印413至420页](https://archive.org/details/livredordelamiss00boeg/page/415/mode/1up)与[645至648页](https://archive.org/details/livredordelamiss00boeg/page/648/mode/1up)区分欧洲传教士会议、教区代表会议和塞索托语联席会议。1896年3月神学结业、4月试任、1899及1901年按立分开。两次招生的 John 与 Joël 不以姓名缩写合并。
- 旧版[《巴索托民间故事》](https://archive.org/details/contespopulaires00jaco)序言署1893年8月，印IV页明确由本地教师 Salomon Tau 帮助校订口述文本。另据[1906年科埃嫩访校原报](https://archive.org/details/reportoneducati00sarggoog/page/n176/mode/1up)补塞戈埃特的代课经历。出版、校订与教学分列。

### C93　雷霍博特共同体与驻站

`southwest_africa_rehoboth.json` 五表增5键、3人、8节点、3技术和2军制条目。累计1441键，主体784、附属及场所562、其他95。人物932，事件567，技术538，军事306及另列舰档。

- [范韦克传](https://www.klausdierks.com/Biographies/Biographies_V.htm)、[海德曼传](https://www.klausdierks.com/Biographies/Biographies_H.htm)、[纳米比亚地方报刊](https://web.archive.org/web/20120331025848/http://www.newera.com.na/article.php?articleid=38914)和[手册印171页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n184/mode/1up)对读。1868年越河、1870年主支抵达、1871年传教站所记定居和1872年首领资格确认分别处理。美利奴羊限采购，引水改造与拟爆破扩建有别。
- [勒特魏因印216至217页](https://archive.org/details/elfjahregouvern00leutgoog/page/n245/mode/1up)民兵训练期和[手册印378页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n394/mode/1up)驻地职务分列。巴斯特首领、德国区长、莱茵传教站负责人各有不同权限。区长只记编册职务。

### C94　马林塔尔农场、驻站及跨区商行

`southwest_africa_marienthal.json` 五表增4键、6人、6节点、4技术、1驻站史实。累计1445键，主体786、附属及场所564、其他95。人物938，事件573，技术542，军事307及另列舰档。

- [纳米比亚辞典 B](https://www.klausdierks.com/Biographies/Biographies_B.htm)及[M](https://www.klausdierks.com/Biographies/Biographies_M.htm)与[手册印375页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n391/mode/1up)对读。1895年合购农场、名册业主和同姓商店分开。筑坝与来水调查关联经济表，1902年4月是预计工期。当地15名德国居民不能直接计作军人。
- [商行年表](https://weckevoigts.com/history/)与[德国不伦瑞克市史](https://www.braunschweig.de/kultur/erinnerungskultur/orte-der-erinnerung/kolonialdenkmal-jasperallee/hintergrund-kolonialdenkmal.php)首店、赴非与退伙年有异。分店沿用单一商号。古斯塔夫在德军一方参与缴械，1898年将弹带交存市立博物馆，均不列为商行业务。

### C95　兽医顾问、官马场与储备站

`southwest_africa_nauchas.json` 五表增5键、2人、5节点、3技术与1军职史实。累计1450键，主体788、附属及场所567、其他95。人物940，事件578，技术545，军事308及另列舰档。

- 里克曼传从[辞典卷三印171页末](https://archive.org/details/bub_gb_bY4zAQAAMAAJ/page/171/mode/1up)起，与[加马姆斯](https://archive.org/details/bub_gb_jYszAQAAMAAJ/page/n793/mode/1up)所记1906年退休、1907年止任有差。军马兽医和总督署顾问沿用一个人键。
- [辞典卷二](https://archive.org/details/bub_gb_roszAQAAMAAJ)印621页 Nauchas 记1895年，[卷一印725页](https://archive.org/details/bub_gb_jYszAQAAMAAJ/page/n843/mode/1up)与[卷三印53页](https://archive.org/details/bub_gb_bY4zAQAAMAAJ/page/53/mode/1up)记1899年。廷卡斯迁址未据此分配年份。[勒特魏因印354至355页](https://archive.org/details/elfjahregouvern00leutgoog/page/n393/mode/1up)与[1903年年表](https://www.klausdierks.com/Chronology/60.htm)将存量、调出、回场留种与场外服务人数分开。

### C96　西南非洲总督署与野战部队

`southwest_africa_field_force.json` 组织、人物、里程碑和军事四表增9个附属机关与部队键、6人、2节点、6军制和部署记录。累计1459键，主体788、附属及场所576、其他95。人物946，事件580，技术545，军事314及另列舰档。

- [哥达年鉴印518至519页](https://archive.org/details/almanachdegotha00unse_81/page/n555/mode/1up)仍列林德奎斯特兼代总督、区长和财政军需，但殖民辞典卷二印456至457页记1898年底返德。[德国传记](https://www.deutsche-biographie.de/gnd117025259.html#ndbcontent)确认他曾回外交部，管理开普敦总领馆与正式授衔亦非同时。[勒特魏因](https://www.deutsche-biographie.de/gnd118779745.html#ndbcontent)正式掌军有异说，元旦兼职可证。[弗兰克](https://www.deutsche-biographie.de/gnd124436595.html#ndbcontent)与克利福特分记两版奥乔名册。
- [手册印165页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n178/mode/1up)两连与一名兽医，对照印167、371、374、376、377页驻地名册另有四连及两名兽医。[前总督印211至212页](https://archive.org/details/elfjahregouvern00leutgoog/page/n241/mode/1up)可见1896至1898年逐步移驻和1902年后增额，驻地和上级建制分开记，不折算开局实员。

### C97　温得和克报业、工务与奥奇宾圭造车业

`southwest_africa_windhoek.json` 组织、人物、里程碑和技术四表增5键、4人、4节点、1技术。累计1464键，主体789、附属及场所579、其他96。人物950，事件584，技术546，军事314及另列舰档。

- [德国期刊目录](https://ld.zdb-services.de/resource/972824-7)与[继刊](https://ld.zdb-services.de/resource/972996-3)卷次连贯。手册和1899年1月2日总督公文均用 Anzeiger，避免据后出传记混入 Nachrichten。律师兼主编与后来任区长的同名军官分开。
- [手册印370页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n386/mode/1up)、[377页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n393/mode/1up)、[雷德克父子传](https://www.klausdierks.com/Biographies/Biographies_R.htm)区分商店、造车厂和承建工程师，未用单姓缩写确定商店业主。矿务官杜夫特早年雇主复用经济线商号键。

### C98　师范教育、传教站与气象观测

`southwest_africa_augustineum.json` 组织、人物、里程碑和技术四表增6个附属学校与传教站键、6人、5节点、3技术。累计1470键，主体789、附属及场所585、其他96。人物956，事件589，技术549，军事314及另列舰档。

- [1866年创办](https://www.klausdierks.com/Biographies/Biographies_H.htm)、[1890年4月14日迁校](https://www.klausdierks.com/Chronology/45.htm)、[手册印173页课程](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n186/mode/1up)分开。手工课程不作生产规模。奥马鲁鲁传教所设气象站不据后出首创说定全国优先权。
- [南非传教人员表](https://safrika.org/Names/RhenMiss.html)、[菲厄传](https://www.klausdierks.com/Biographies/Biographies_V.htm)与[当地墓碑说明](https://www.klausdierks.com/Chronology/58.htm)对读。奥尔普父子和两位迪尔分清。1899年7月牧师批评售地按争议记载，不据此确认土地交割。

### C99　赫雷罗首领与地方辖权

`southwest_africa_ovaherero.json` 组织、人物、里程碑与军事四表增4个地方治理键、5人、7节点、2军事条目。累计1474键，主体793、附属及场所585、其他96。人物961，事件596，技术549，军事316及另列舰档。

- [手册印140页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n153/mode/1up)与[1899年11月纪事](https://www.klausdierks.com/Chronology/55.htm)区分塞缪尔名义总首领与各地实际权限。[勒特魏因印27页](https://archive.org/details/elfjahregouvern00leutgoog/page/n44/mode/1up)、印165至166及314页与[蒂塞塞塔传](https://www.klausdierks.com/Biographies/Biographies_T.htm)合证1898年迈克尔继父位。1900年末北行另见奥乔克利福特，未提前。
- [印504页](https://archive.org/details/elfjahregouvern00leutgoog/page/n549/mode/1up)1904年3月11日发令节录，迈克尔一方约1000支枪，传记约500支。均为德方估计，不作人数。

### C100　维特博伊的驻地、通信与军役

`southwest_africa_witbooi.json` 组织、人物、里程碑及军事四表增4键、4人、5节点、5军事条目。累计1478键，主体795、附属及场所587、其他96。人物965，事件601，技术549，军事321及另列舰档。

- [勒特魏因回忆录印54至59页](https://archive.org/details/elfjahregouvern00leutgoog/page/n71/mode/1up)分列1894年9月3日来函、15日条约及1895年11月16日增订条文。1895年1月戈哈斯70骑是另次到场，未据增订条文推定役额。
- [同书印166至169页](https://archive.org/details/elfjahregouvern00leutgoog/page/n195/mode/1up)及[1901年地方年表](https://www.klausdierks.com/Chronology/58.htm)将南赫鲁特方丹冲突记作1901年，印300页表列1900年。斯瓦特一方枪数、勒科一方人数分列，驻地与北方同名地分开。

### C101　纳马首领与1898年争议

`southwest_africa_nama.json` 五表增8键、9人、4节点、2军事及1技术。累计1486键，主体802、附属及场所588、其他96。人物974，事件605，技术550，军事323及另列舰档。

- [汉斯、扬兄弟传](https://www.klausdierks.com/Biographies/Biographies_H.htm)与[驻地名录](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n394/mode/1up)记录不同支系，未定唯一在任。威廉·克里斯蒂安卒日采用父子传与[1901年年表](https://www.klausdierks.com/Chronology/58.htm)，另留前总督所记1902年。
- [前总督印154至156页](https://archive.org/details/elfjahregouvern00leutgoog/page/n184/mode/1up)区分1898年10月首领会议、费用摊派、园地抵费和后续换地。诺姆察斯养蚕仍属计划，技术只计已经种桑。

### C102　卢旺达王廷、摄政与使者接见

`gap:rwanda` 的组织、人物、里程碑与军事四表 `rwanda_court.json` 增王廷1、礼官及氏族群体2、人物7含已故前王2、事件4、军事2。累计1489键，主体803、附属及场所588、其他98。人物981含已故41，事件609，技术550，军事325及另列舰档。

- [卢旺达全国团结与和解委员会《卢旺达史》印182、209至212页](https://francegenocidetutsi.org/ByanafasheRwandaHistory.pdf)记鲁春舒政变发生在1896年12月，却将随后加冕写成同年2月。[非洲博物馆穆辛加档案](https://archives.africamuseum.be/agents/people/742)记1897年2月加冕，1899年起驻尼安扎，与[当地王都沿革](https://visitrwanda.com/destinations/nyanza/)一致。
- [康特1900年10月来信印115至117页](https://archive.org/details/mittheilungenvon14unse/page/115/mode/1up)分辨国王称号、王号、常用名及代王会客的礼仪人员。1897年拉姆赛来员分士兵和挑夫，[费特尔印92页](https://archive.org/details/dieergebnisseder00vett/page/92/mode/1up)的军政分立为后出资料。

### C103　基伍湖考察站与北岸哨站

`gap:rwanda` 五表 `rwanda_kivu.json` 增2处站点、人物2含已故1、事件4、军事1、技术5。累计1491键，主体803、附属及场所590、其他98。人物983含已故42，事件613，技术555，军事326及另列舰档。C102四表沿用 `rw_nyanza`，主名尼安扎，恩延扎作别称，军事拉姆赛行另设接待方标识。

- [康特报告印258至264页](https://archive.org/details/mittheilungenvon13unse/page/259/mode/1up)记绕湖陆测、水上复测、设哨与运粮。[费特尔印73页](https://archive.org/details/dieergebnisseder00vett/page/73/mode/1up)明记1899年11月开始气象观测。[1900年10月来信印117至119页](https://archive.org/details/mittheilungenvon14unse/page/117/mode/1up)区分汇流处已测与上游尚缺段。
- [德国人物辞典](https://www.deutsche-biographie.de/gnd118843184.html)列康特旧姓，按[德文生平](https://de.wikipedia.org/wiki/Richard_Kandt)补教育及医学经历。后任驻扎官不前推。

### C104　白衣神父会与卢旺达首批传教站

`gap:rwanda` 四表 `rwanda_white_fathers.json` 增传教会与代牧区2、教站5、人物4、事件6、技术1。累计1498键，主体805、附属及场所595、其他98。人物987，事件619，技术556，军事326及另列舰档。C103 人物档在康特印259页补林佩特建哨原句，不据此认定其后驻防职务。

- [传教会史](https://peresblancs.org/histoi1a.htm)与[教区沿革](https://www.catholic-hierarchy.org/diocese/dmwan.html)分列总会、代牧区与当地站点。跨地采用德属东非 `doa_bez_15`。[1901年手册印398页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n414/mode/1up)仅列姓氏 Huwiler，[瑞士历史辞典](https://hls-dhs-dss.ch/de/articles/009878)载布尔卡德·胡维勒1899至1904年回国养病。未合为驻站者。
- [康特来信印116至119页](https://archive.org/details/mittheilungenvon14unse/page/119/mode/1up)及[卢旺达史印168至169、202页](https://francegenocidetutsi.org/ByanafasheRwandaHistory.pdf)所记首次会见月份存异。只确立1900年萨韦与扎扎设站，石造房屋按访问所见记载。

### C105　布隆迪王廷与地方职役

`gap:burundi` 组织、人物、里程碑及军事四表 `burundi_court.json` 增王廷1、附属法庭与王军2、各类首领及礼官等群体6、人物5、事件4、军事3。累计1507键，主体806、附属及场所597、其他104。人物992，事件623，技术556，军事329及另列舰档。

- [Net Press 王国史](https://www.netpress.bi/hist/mzgi.htm)的 Ururimbi 是王廷上诉法庭，Sentare 见于各首领驻地，社区长老另有职权。[当地史专栏](https://www.yaga-burundi.com/mwezi-gisabo-roi/)补早年摄政和争位经过。基里马自述的王族血缘未接入亲属关系。
- [当地殖民史](https://www.netpress.bi/hist/colale.htm)配合[Iwacu 的基甘达协议访谈](https://www.iwacu-burundi.org/du-passe-compose-au-futur-simple-vae-victis/)分开1899年遭焚、1900年战事及1903年议和。不录口述伤亡总数。里里库穆蒂马参与摄政是1908年继承后的事。

### C106　布隆迪传教站与调查者

`gap:burundi` 组织、人物与里程碑三表 `burundi_missions.json` 增1代牧区、6处场所、5档含已故1、9事件。累计1514键，主体807、附属及场所603、其他104。人物997含已故43，事件632，技术556，军事329及另列舰档。C104 的萨韦里程碑补印65页所记建站月份。

- [范德布尔赫特1903年序](https://archive.org/details/ldpd_11899050_000)说明范登比森遗稿与1898年8月火灾。[同书印64至65页](https://archive.org/details/ldpd_11899050_000/page/64/mode/1up)区分1898年5月25日米苏吉迁穆亚加、乌济盖弃站和1899年2月11日另建穆盖拉圣安多尼站。[当地总教区史](https://archidiocesedebujumbura.bi/fr/at1297/9/)分别列1898与1899年。
- [德国手册印335页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n348/mode/1up)和[人名附录印404页](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n420/mode/1up)的地名、奉献名和恢复时间不尽对应。保留异文，未把两处名录人数重复计入实际驻员。

### C107　布隆迪手工业与湖区渔业

`gap:burundi` 里程碑和技术两表 `burundi_crafts.json` 增2个调查节点、12项工艺记录。累计人物997，组织目录1514键，事件634，技术568，军事329及另列舰档。

- [原书序与卷首书信](https://archive.org/details/ldpd_11899050_000)明记1896年9月13日收到问卷，1898年1月15日之前已有合作者对陶业、渔业和锻造的口述。1899年2月13日柏林来函确认读到手稿。未把每条1903年刊载的具体工艺都推为开局现状。
- [印14页](https://archive.org/details/ldpd_11899050_000/page/14/mode/1up)分舟体制造、跨湖购入与修补，[印51至52页](https://archive.org/details/ldpd_11899050_000/page/51/mode/1up)分进口铁器改锻与拉丝仿效。另据印99至100、104页及图说录渔具、鱼干与制陶分工。记录工匠群体，不将调查机构记作技术主体。

### C108　乌松布拉与乌吉吉军政区

`gap:burundi` 组织、人物、里程碑和军事四表 `burundi_stations.json` 增区站1、附属单位及驻站3、人物3、事件3、军事3。累计1518键，主体808、附属及场所606、其他104。人物1000含已故43，事件637，技术568，军事332及另列舰档。

- [乌吉吉编成](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n347/mode/1up)与[乌松布拉派遣人员](https://archive.org/details/bub_gb_sBQOAAAAIAAJ/page/n420/mode/1up)分列。[康特印330页](https://archive.org/details/caputnilieineemp00kanduoft/page/n363/mode/1up)明确分站长和来访区长身份。乌吉吉和乌松布拉商号拼法不同，未据此新增企业。
- C102 人物、C103 技术据[1900年10月20日信印122页](https://archive.org/details/mittheilungenvon14unse/page/122/mode/1up)补卡巴雷辖地旁证和贝格弗里登观测起月疑点。最早报告时间与后出推算观察期可能不符。

### C109　莫桑比克任职疑名与大湖驻点

- `characters/gaza_district.json` 据[军报印152页](https://archive.org/details/acampanhacontra00ultrgoog/page/n157/mode/1up)补安东尼奥·特林达德·多斯桑托斯任伊布拉伊莫哨长。`characters/nyassa_survey.json` 将同键的[1899年征募差事](https://archive.org/details/companhiadenyas00vilhgoog/page/n334/mode/1up)改存为一项未决任职。另两处同姓来客与公司上尉不足证明转任和晋升。累计人物条由1000改为999，键仍999，未断定同人或异人。
- `organizations/rwanda_white_fathers.json` 的萨韦教站沿用 `rw_save`，地点由父区细化到 `rw_isavi`。`organizations/burundi_stations.json` 的乌松布拉分站仅另引德方初驻地 `bi_kajaga`，正式驻站仍为 `bi_usumbura`。鲁蒙盖、穆亚加和穆盖拉教站已有同名地键，Kawanga 未作独立机构。

## C110　截至 C109 的第二次分项统计与比利时银行对照

仍以 `c8faa66` 为分界。人物按 C65、C109 的处理回算，机构含本次比利时银行键对齐。每一小类只计本类主记录，不把已纳入正式名册者或从属资料再加到总计。

|资料范围|分界前既有|复工新增|累计|
|---|---:|---:|---:|
|组织目录不同键|393|1125|1518|
|其中机关、公司与团体等主体|279|529|808|
|分支、附属单位与场所|104|502|606|
|网络、辖区、报刊与其他|10|94|104|
|人物主档条数|248|751|999|
|其中不同人物键|248|751|999|
|人物键中原有正式身份|10|31|41|
|人物键中同期新进正式政府名册|6|37|43|
|其余人物键|232|683|915|
|技术、工艺与相关史料 records|243|325|568|
|沿革节点 records|88|549|637|
|军事资料 records|159|173|332|
|另列具名船舶主档|194|82|276|

### 主体和人物的复用

- 按 C26 同一口径，能够直接指认的单列主体下限从100增至136。另列举荷兰、比利时各八部，葡萄牙、西班牙各七部，荷兰和比利时各一所国家银行，根特和鲁汶两所大学、卢森堡商会和卢森堡艺术社，共36。部委虽非独立法人，仍属不同机关。名录中仅列职责、所属或驻地者也计目录，不代表已有完整沿革。目录累计沿用正式社会组织17键、政府表3键及日本内阁1键。
- `organizations/belgium_smet.json` 中的 Banque nationale 与 `economy/treasury_european_banks_1899.tsv` 比利时项的 National Bank of Belgium 同属该国国家银行。跨表合并1组，前者原键 `organization:be_banque_nationale` 归入后者 `organization:banque_nationale_belgique`。组织目录原仅一条，数量不减。
- 12月27日约08:25 UTC，经济、工业、运输、资源四目录 TSV 的 `organization:` 显式引用共1862次、178键。按上述对齐后计，640次、71键在组织目录，148次、15键对应正式工业或社会组织，交集为拉卢姆庄园8次、1键。合计780次、85键可按这两组查到。另1082次、93键未在这两组直接对应，含商号、场所和其他单位，不能直接计作缺少93家企业。未将裸站点键或无前缀的经营名计入。
- 人物含开局前已故至少43档。正式身份84档含政府表83、首相山县有朋1。C77曾只计南非共和国两名新入册者，原同批四位正式成员仍有传记，故 C82 的80应为84。C65有一组简称疑名拆为两个档案键，无法据此认定为两人。C109另有一组共同键撤下一份简名资料，留一条未决差事。上述两组均未判同人，人物合并0组。未决差事不在999档内，别名、兼任、补传均不另计。

### 史料层次与军事分组

- 技术568项中，29项为国际电报条约受益或仅通信关系，539项有阶段标注。其中两项厂商广告、一项地质推测、五项设想或预案（动力资源、糖厂、油籽试验、铁路估价及电话扩建）不能证明实产。内普伊索道可证明使用，首创传闻未计作发明。其他项还含规划设计、试验、法规、技术教育和后出进展，未完成逐项年代及证据分级。另有新西兰灯塔29处、选举观察2条。
- 军事159条既有记录为编制25、招募5、印度土邦50、步枪名称41、海军统计22、英属中非15和列支敦士登1。新增173条为殖民地防务27、卢森堡及荷属各地53、葡属非洲39、斯威士兰等南部非洲26、德属西南非洲19、大湖地区9。另列既有站点59、指挥16、分支11、经费15，新增单位17、日本指挥5，德国8项指挥键及荷印3项指挥说明不计独立单位。
- 船舶既有英国海军188、马来亚2、英属中非4。复工新增日本19、德国14、西班牙40、昆士兰1，另有达荷美3、德属新几内亚3、法属几内亚1、英属新几内亚1嵌于单位内。跨表引用 Herald、Mosquito、Jaguar、Devastation、Monarch、Centurion、Warspite、Liffey、Royal Arthur 共9键均只计一次。记录含政府运输船及历史舰。日本7艘已抵日、3艘本土竣工、6艘下水未完工、3艘仍在船台。德国含下水未就役和修理舰，西班牙20艘元旦状态尚无确证。盖恩达号1892年转预备，1899年拆炮。不能将276档当作现役舰数。
- 复工正式政府新增37人（日本6、德国6、荷兰6、卢森堡3、比利时4、葡萄牙5、南非共和国2、西班牙5），旧职衔修订8项，另提尔皮茨只改显示译名。正式社会组织累计修订146条，含132条集中整理、3项规模调整、3处名称括注移出、努美阿商会名称及一处驻地名订正。历史事件修订96条背景，其中2条题名同步更正。未新增正式舰队或科技机制。

### 暂停交接

2026年12月27日08:26 UTC 用户要求立即暂停。C109 已交，C110 仅保存上述在建统计和银行对齐。全线未完成、未测试、未验收。明日须等用户明确恢复后，从中小国现有政府名簿和海军名录接续，对读实任、船舶启退与部署，后续补东非王廷、技术采用分期及经济目录尚未对齐的主体。沿用原身份，勿将未决差事、预计产量及后出日期直接当作开局实况。

## 12 月 28 日既有机构归并

C110 保留 12 月 27 日原统计时点。12 月 28 日将[国际局名录](../data/staging/historical_1900/organizations/international_bureaux.json)的 `organization:intl_be_foreign` 作为[比利时外交部](../data/staging/historical_1900/organizations/belgium_smet.json) `organization:be_etrangeres` 的别称键。两录均属比利时政府，按《哥达年鉴》1900 年版第 692 页及外交大臣 Paul Favereau 对应。主档保留两种法文名称、布鲁塞尔驻地、负责人和第 1188–1189 页的条约资料职责。禁止奴隶贸易局仍单列，直接隶属主键。合并 1 组，组织主档从 1,518 减至 1,517，未增新机构或人物。

C110 约 08:25 UTC 的四目录显式引用未含随后保存的 B114。[吕宋铁路账目](../data/staging/historical_1900/economy/luzon_rail_accounts.tsv)、[工资](../data/staging/historical_1900/economy/luzon_rail_wages.tsv)及[设施运量](../data/staging/historical_1900/transport/luzon_rail_operations.tsv)增加 `organization:ph_manila_railway` 130 次、`organization:ph_tranvias` 13 次。两键均在原直接对应范围以外。计入后资源、产业、经济、交通四目录共 2,005 次、180 键，已直接对应 780 次、85 键，未直接对应 1,225 次、95 键。后者含场所等不同性质的引用，不能视为缺少 95 家组织。

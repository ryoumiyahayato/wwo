# WWO 第二项持续任务交接｜全球历史基础数据

## 2026-12-27 08:26 UTC 用户要求立即暂停

**已暂停，未完成，未验收。须等用户明确恢复。** 不按原计划自动续跑，不在后台调查。2026-12-27 00:06 UTC 从 `c8faa66` 恢复，08:26 UTC 停下。保留原目标、分工及硬边界。此前的预计结束时间和旧恢复步骤均不能视为授权。

- 云端 `/workspace/wwo`，唯一任务分支 [data/global-historical-1900-completion](https://github.com/ryoumiyahayato/wwo/tree/data/global-historical-1900-completion)。今日已推至 [2732a94](https://github.com/ryoumiyahayato/wwo/commit/2732a94)，随后已推 C109 [5f6fbb9](https://github.com/ryoumiyahayato/wwo/commit/5f6fbb9) 和 B114 [e393042](https://github.com/ryoumiyahayato/wwo/commit/e393042)。暂停收尾已推 B115 在建说明 [3743659](https://github.com/ryoumiyahayato/wwo/commit/3743659)、C110 在建统计及比利时银行 [8c1bd83](https://github.com/ryoumiyahayato/wwo/commit/8c1bd83)。本文提交前最后一次数据提交为 `8c1bd83`。获准恢复后可用 `git log -1 -- docs/WWO_GLOBAL_HISTORICAL_1900_HANDOFF.md` 定位交接提交，用 `git ls-remote --heads origin data/global-historical-1900-completion` 定位远端任务分支。保留在建修改，不重建分支。
- 主代理统筹、审阅、管理提交和推送。A `a_polities`（high）负责政治、人口、城市、中文显示联动和进度。B `b_economy`（medium）负责资源、产业、经济、交通。C `c_institutions`（medium）负责组织、人物、科技、军事及关联史事。具体调查、联网、转换与数据修改均由子代理执行。不得运行测试、检查、构建、模拟、编译、性能、指纹、额外验收、探针、CI 或游戏，不改代码、界面或地图视觉资产。
- [当前资料目录](../data/staging/historical_1900/README.md)和[分项表](../data/staging/historical_1900/progress/work.tsv)同步到 A 布隆迪及南阿拉伯批、B113、C108。此后 B114、C109 和收尾整理单列在下文。候选表仍未接入正式启动或存档，不将候选、调查范围或名录行视为已完成的游戏数据。

### 暂停时存量

沿用暂停前最后一次进度汇总，未再处理数据。524 个任务中 467 个至少有一领域开展，461 个至少部分有据，57 个尚未开始，十领域均完整的任务为 0。160 个开局政体和管辖对照中有 96 个经[政治横查](../data/staging/historical_1900/geography/political_review.tsv)；364 个待厘定范围含鲁卜哈利跨区检索，不代表另有 364 个国家。下级参考已涉及 2,141/7,353，含聚落与站点；人口统计分区已涉及 283/1,470。两者重合，不能合计。[正式与候选增改统计](../data/staging/historical_1900/progress/record_counts.md)是 **07:50 UTC** 版本，其后爱尔兰宗教、红海及葡属非洲等增改未重汇。

| 分项 | 已开展 | 至少部分有据 | 完整完成 |
|---|---:|---:|---:|
| 政治 | 374 | 374 | 0 |
| 人口 | 357 | 267 | 0 |
| 资源 | 169 | 169 | 0 |
| 产业 | 116 | 116 | 0 |
| 经济 | 161 | 161 | 0 |
| 交通 | 219 | 219 | 0 |
| 组织 | 130 | 122 | 0 |
| 人物 | 134 | 129 | 0 |
| 科技 | 89 | 89 | 0 |
| 军事 | 128 | 116 | 0 |

### 下次获准后的接续位置

1. [A 政治及人口](historical-1900-polities-population.md)已补西班牙分省原报、爱尔兰 38 区读写和宗教及全岛城乡、佛得角首府普拉亚等正式人口和多地历史名称。末批按传教士原记区分布隆迪旧址和迁站，分列下奥拉基首领属地、艾赫沃尔镇与鲁卜哈利沿边。接续先处理下列马斯喀特在建证据，再回到奈季兰 `gap:najran`、穆罕默拉 `gap:muhammara` 两项空白及其邻近政体。穆罕默拉可接洛里默历史卷 1897 年继任、1900 年关税交涉和地理卷印 1262–1264，区分波斯授权与地方权力。德属东非错误首府与港口身份异址、海峡殖民地人口继承口径仍待解决。接续时另将 B114、C109 以后实际分项并到进度，刷新正式修改、候选和下级地区分类统计。
2. [B 资源产业经济交通](historical-1900-resources-economy.md)已补铁路营业里程与分段日期、矿场投产、跨洲贸易、沿海和内陆资源。法国八表已补专题 `78f1914`、进度 `209e43b`，已订第一季合作社家数和摩泽尔船筏、货重，1899 年内河记录里程仍待拆出浮运。B114 为菲律宾 `cshapes_gw_840` 吕宋铁路账目、工资、设施运量三表共 143 行，见 `economy/luzon_rail_{accounts,wages}.tsv` 和 `transport/luzon_rail_operations.tsv`。B115 无新增表。先追马尼拉至达古潘各段战时军民运输日期，经济和交通两张正式表的里程未改。再查鲁卜哈利 X1 的 7444、7447、6678、6679，旧市场不作控制证据。
3. [C 组织人物科技军事](historical-1900-institutions.md)已补多国内阁、地方官署与首领、社团学校、舰艇及驻防、通信和生产技术。C109 把 `characters/nyassa_survey.json` 的 1899 年征募职员与 1897 年同名中尉分开，未确定身份的差事不计人物。C110 收尾涉及专题在建汇总及 `organizations/belgium_smet.json` 国家银行键统一为 `organization:banque_nationale_belgique`。据 C 手头汇总，组织 1,518、人物 999 另未决差事 1、沿革 637、技术 568、军事 332，舰船档另列 276。保留原计数层级，未验收。接续中小国政府名册、舰艇实际服役地点与东非地方资料。

**A 在建的马斯喀特资料**保留在此处，未改 `place:muscat`，未另建表。1908 年洛里默地理卷二[印 1185，影印 n1259](https://archive.org/details/in.ernet.dli.2015.206964/page/n1259/mode/1up)写冬季城内 3,000、郊区 5,000、访客 2,000，合计约 10,000。原页郊区为 5,000，OCR 误作 6,000。前两项相加 8,000 只作待论证的城郊人数。英方《波斯湾驻地及马斯喀特政治代办处行政报告》1899–1900 年度[印 24](https://archive.org/details/india.history.resource.108380/page/n261/mode/1up)及[印 25](https://archive.org/details/india.history.resource.108380/page/n262/mode/1up)也估约 10,000，但该统计范围含 Sadab、Kalbha 两村、Makalla 季节渔户和郊区，另报 Matrah。两数不能互证同一城区。恢复后先对读原报分地表和近年同城居民数，排除辖境与访客重叠。临时原料在 `/workspace/scratch/a/omwinter.png`、`muscat1mx.pages` 及 `/workspace/scratch/b/sarlo.pp`，跨环境以原书链接为准。

## 2026-12-26 暂停时的历史快照

以下位置、恢复步骤与各项数字均按当时情况存档。当前接续以本文开头和分项表为准。

## 位置及恢复顺序

1. 仓库 [ryoumiyahayato/wwo](https://github.com/ryoumiyahayato/wwo)，唯一工作分支 [data/global-historical-1900-completion](https://github.com/ryoumiyahayato/wwo/tree/data/global-historical-1900-completion)。开始时取得的 `origin/main` 为 `60ab37e2fd28467ead4587f078a54909d02474dc`。已确认仓库可读写。全程云端，本次工作树在 `/workspace/wwo`，采用稀疏检出。未检出的大型资源不能据此判定为仓库缺失。
2. 暂停前的数据提交为 [fc4b976d369aa18b4119f3e16f2c04021e8944a0](https://github.com/ryoumiyahayato/wwo/commit/fc4b976d369aa18b4119f3e16f2c04021e8944a0)，已推送。其前两次提交 `28e1279` 保存进度及驻地对照，`80dbfbe` 保存中非资料。此交接文档单独提交在数据提交之后。用 `git log -1 -- docs/WWO_GLOBAL_HISTORICAL_1900_HANDOFF.md` 查本文的提交，用 `git ls-remote --heads origin data/global-historical-1900-completion` 查远端位置。
3. 收到恢复指令后，先确认访问、当前分支及工作树，读取最新主线的约束和本分支已有进度。在已有工作树继续同名分支。若换了云环境，直接检出上述远端分支并设置跟踪。先看是否有更新或未提交内容，保留原成果。禁止重新从 main 建分支覆盖进度，禁止强推、合入主线或触碰其他分支。阶段提交沿用 `[skip ci]`，只推送 `HEAD:refs/heads/data/global-historical-1900-completion`。
4. 必读 [AGENTS.md](../AGENTS.md)、[WWO_EXECUTION_MEMO.md](WWO_EXECUTION_MEMO.md)、[数据目录与进度口径](../data/staging/historical_1900/README.md)、[政治与人口](historical-1900-polities-population.md)、[资源产业经济交通](historical-1900-resources-economy.md)、[组织人物科技军事](historical-1900-institutions.md)。资源另读 [Batch X](batch-x-static-audit.md)、[X1](batch-x1-district-resource-audit.md) 和 [逐区依据](batch-x1-district-resource-evidence.tsv)。三个专题文件保存具体来源、读表路径、换算、冲突与未决问题。

## 原任务及硬边界

按公历 **1900 年 1 月 1 日** 整理 WWO 全球历史基础数据，纠错、补缺、去重、统一身份和来源，保留长期可复用的候选资料。覆盖西欧、中欧、东欧、北欧、南欧、俄罗斯与北亚、东亚、东南亚、南亚、中亚、西亚、北非、西非、中非、东非、南部非洲、北美、中美与加勒比、南美、澳大利亚与新西兰、太平洋诸岛及其他有记载的活动地区。逐一细分小国、殖民地、保护国、属地、土邦、实权政权和必要下级区。清单仍可扩展，不能用大国或样例代表全球。

- 只在云端工作。主代理做规划、调度、进度、材料审阅、整合和 Git 管理。实际调查、跨语言网络检索、资料处理及修改交给子代理。统一用 **GPT-6.3 Astra**，只许 low、medium、high，本轮三个均用 high。原会话代理名仅代表责任范围，新会话可按下文重建。每文件一名写入者。传达用户全部约束及仓库执行规则。恢复后有空位即接续未完分项，主动换来源，分批保存并持续推进。第一轮后按缺口进行第二轮。
- **全程禁止测试**。不启动游戏、不编译构建、不模拟、不运行单元、集成、回归、性能或其他测试，不加脚本型验收工具、探针、门禁、指纹或主动触发 CI。不做性能优化。本轮均未运行。只允许读资料与相关源码、对照历史来源、批量转换整理和数据修改。不得启动或改动并行地图任务、渲染、视觉、界面、按钮、美术、音乐、音效。禁改运行代码、算法、结算、物流、战斗和任何玩法。
- 正式读表以 Rust 宿主 `rust/strategic-host` 的 `wwo-map-lab --play` 入口静态调用关系为准。考察 `data/world_map/`、`data/historical_population_1900/`、`data/alpha/`、`data/resource-geography/`、`data/formal/`、`data/provenance/`、`tools/historical_data/`、`docs/` 及实际关联路径。旧 Godot、样机、地图快照、生成工具和游戏假设不得代替正式数据或史料。能安全落实的直接修既有数据。涉及绑定冲突、机制或用途未明的只记录，不擅改或删除。
- 优先多语维基及当地语言条目，追查其引用的普查、官报、年鉴、档案、历史地图、地方志、报刊与学术数据库。记来源、页码、日期、地域、单位、适用限制与异文。区分实录、近年估计、换算、模型和游戏参数。资料不足留缺省，不填造数值、人物、关系或出处。勿倒套现代边界，勿将后出的活动、任职和疆域提前。正式可见名称及描述禁止附括注、缺数提示、计算或开发说明。出处与限制限内部资料。
- `data/staging/historical_1900/` 下均为独立历史资料，不接入开局、运行或存档。沿用已有政体、地区、组织、人物、地点与商品键。新建候选只在资料内有效。禁为不同组织类型另设体系，禁造科技树、研究、加成、里程碑触发、编制或军事机制。普通人口、士兵、工人不转为人物。不按后世成就赋开局能力，不生成主观特质或虚构关系。许可受限的派生资料按专题所列限制隔离，勿直接移入正式数据。

## 暂停时的进度

以下相对路径均从 [历史资料目录](../data/staging/historical_1900/) 起算。按 [world.tsv](../data/staging/historical_1900/progress/world.tsv) 的地区、政治实体、十领域、遗留问题和完成状态接续。[identities.tsv](../data/staging/historical_1900/progress/identities.tsv) 给出稳定键，[work.tsv](../data/staging/historical_1900/progress/work.tsv) 为分项、文件和二轮问题。另读同目录的 `aliases.tsv`、`subregions.tsv`、`administrative_links.tsv`、`population_scopes.tsv`。只用“尚未开始”“正在进行”“已完成调查并修改”“已完成调查且无需修改”“资料不足暂时保留”。资料不足不计完成。

- 进度快照有 **515 个调查范围，388 已开展，374 至少部分有据，十领域完整 0**。分母含 148 个元旦有效政体、3 个后出快照、9 个额外地图管辖项、355 个待厘定或嵌套范围。`gap:` 仅为检索键。不能称为 515 个国家。下级名录 5,605 条中 246 条已有分项调查，统计分区 1,470 条中 133 条已有分项，两者重合。9,058 个资源行政索引也不作为已调查政区数。
- 各领域已调查数与至少部分有据数依次为政治 256/256、人口 303/158、资源 155/155、产业 47/47、经济 92/92、交通 169/169、组织 97/87、人物 103/98、科技 63/63、军事 82/69。此为任务覆盖，不能代替独立对象数或完成数。进度已含毛里求斯与中非，**末批法国八表尚未补进分项和专题说明**。接续先处理这项差异。

## 按原责任线接续

### A　polities_population

负责 `geography/`、`population/`、`progress/`、资料目录 README、政治人口专题及实际政治、城市、人口表。独占 `data/world_map/historical/display_names_zh.json`，其他代理把双语名称需求交 A。维护下级身份和所有领域进度。

- 已修政体名称及保护、直辖关系，保留正式控制方、时点与原编号。`geography/political_review.tsv` 对照名称、建制、实权、治所和旗制 **37/160**。末组为 500、501、510、511、553。另有土邦、贡属、太平洋条约、三处罗得西亚的原件生效日和实际交接。旗制仅做史料，船旗、官旗和陆上使用分开。
- `geography/seat_candidates.tsv` 对照 11 项异地驻所。松巴和达累斯萨拉姆等缺可安全替换的地点键。交通 `historical.rs` 从 `capital.name` 派生节点，八处同址历史名称已在 `9190794` 改为保留原英文键并走 `entities.capitals.*.name_en` 和中文覆盖。不可再直接改原键或把旧城改成另一座。旧生成器也会覆盖部分关系。
- 已维护 `data/historical_population_1900/runtime-manifest.json`、`opening_v46.json`、`opening_structure_v46.json`、`opening_social_v46.json` 与来源。沿用 v45 地理继承与旧校准，结构和社会表需完整快照。已补新西兰、加勒比、锡兰、开普、俄国 86 个范围、瑞士 25 州及半州、毛里求斯等分项。151 个经济人口根与统计范围已对照，海峡殖民地等错配未直接重分。不得重复计入属地、城市和上下级人口。
- **下一处** 从 570 巴苏陀兰法律地位、571 马弗京围城、572 战时撤员与摄政、430/433 法属西非辖区生效日接续。继续余下 123 项横查和各地历史城市、坐标、职能与下级区。补年龄性别、语言民族文化、宗教、教育、职业阶层、劳力、城乡、家庭生活水平及出生死亡迁移。核对历史口径与经济再分配后再落正式表。

### B　resources_economy

负责 `resources/`、`industry/`、`economy/`、`transport/`、对应专题和正式资源、企业、经济、交通、运输身份表。仅可改矿点纯数据 JSON，禁改 Rust 代码。

- 已对照 X1 的 330 个未决区。原定位有 35 处落海、16 处落内水，24 区与正值区面积交叠，分类相交。201 区有本区独立陆点。火地岛、香港、毛里求斯已补地方证据，未凭代表点填资源。WWOB v2 区分 Legacy 和 Batch X，未分隔后续基底，直接改原面积有旧档差量风险。延续真零、重叠、未开发、地理缺测、待查的分别记录。区分矿藏、发现、商业开采与当期产量。
- 已改四处矿业时点、四家企业名称、具名铁路日期、38 个经济单元铁路里程及四国年度钢产量参考。两张正式紧凑表分别为 `data/alpha/historical_world_economy_1900/countries_compact.json` 和 `data/alpha/historical_transport_network_1900/transport_compact.json`。毛里求斯以四线 105 英里约 169 公里为准，原 104 英里异文保留。已对照 151 个市场，其中 96 行共用收入等设定，39 行共用资源组合。财政、货币、贸易、价格、工资、港航和通信原报另存。不要拿存量、全年流量、记账汇率或船舶吨位直接替代机制参数。
- **下一处** 先复阅 `fc4b976` 的 `economy/france_cooperative_retail_1899.tsv`、`france_mine_building_wages.tsv` 共 400 行，及 `transport/france_inland_{cargo,flows,international,lengths,lines,reaches}.tsv` 共 304 行。均为待核候选。核合作社第一季家数、第三季煤量、摩泽尔河船数和吨数、模糊末位，补专题及 `country_fra` 进度，跨境只关联实际对应的比利时与德国。
- [法国统计年鉴 1900 卷](https://archive.org/details/annuaire-statistique-de-la-france_1900_20)印刷页 225–230 与次卷对读。1899 年有通行记录的河湖 7,284 公里、运河 4,851 公里。另按主线 6,007 和支线 6,128 分类，汽船 4,557 是子集。**12,135 仅为候选**，先辨法定可航总长度，正式两表仍为 8,500。后续线索为 Internet Archive 的 `statistiquedela00frangoog`。继续非英辖地区、关岛、X1 地方史、土地水文与气候、矿场农场工厂、产能原料和劳力、商品库存与消费、财政金融及内河陆路港口邮电。英印煤场可复用 C 的 `rajputana_engineering.json`。

### C　history_institutions

负责 `organizations/`、`characters/`、`technology/`、`milestones/`、`military/`、对应专题与原有政府、社会组织、人物、海军资料。正式政府表已补瑞士 2 席和巴西 4 席。其他候选按原表共用身份，含殖民地名录、外交官、国际机构、皇家海军、东亚工业、南美金融科研、非洲学校教会、列支敦士登、印度土邦工程与军队。最近 `central_africa_1899.json` 跨五目录，22 个机构、2 份人物资料、28 条技术、3 条里程碑、15 条军事记录及 4 艘炮艇。复用旧键与已故者须分别统计。

**下一处为尚未录表的影印线索，以下数字不计成果。** 回看 [1900 版殖民部名录](https://archive.org/details/colonial-office-list-1900/) 和 [1901 版](https://archive.org/details/ldpd_11897910_001)，以下 n 为扫描定位，须核印刷页、日期和单位。

- 1900 版 n101 加拿大常备民兵 986、现役 36,650。n221 拉各斯豪萨警察 844、民警 329。n278 新南威尔士陆军 8,722、陆海军 9,288。n306 昆士兰 1899 年 7 月 31 日陆军定额 3,762、实有 3,098，海军定额 612、实有 610。n424 英属中非曼宁、科布、戈弗雷、卡伦的职位。
- 1901 版 n50 地方军力合表与分地统计不可叠加。复核 n312 毛里求斯 1899 年底驻军 2,547、警察 709 和军费 132,168 英镑，对照 [1899 蓝皮书](https://archive.org/details/blue-book-mauritius-1899) 影印 113 及互助会材料。继续其他小国、属地与非欧洲驻军，再补各地政府、企业、银行、政党、工会、宗教教育机构及人物生卒、任职与重要关系。
- 各领域科技区分理论、发明、实际应用、工业化、普及、进口与自主制造。记录相关人地机构、时间、后续节点。军事补常备与预备、编制、驻地、军港、军费、舰历、装备服役与军工。区分编制定额、实有、派遣、借调、退役和后出资料。仅作史料候选。

## 资料恢复与最终交付

旧云环境若仍在，`/workspace/scratch/a/` 有 `ht1.html`、`haut.html`、`centaf1899.pdf`、`col1901.n`、`uganda1.html`、`swazim.txt`、`us1899.pdf` 和 `m99p306–308、310–311.html`。B 的 `/workspace/scratch/b/` 有 `fra00.pdf`、`fra01.pdf`、`frn1–4`、`frreaches`、`frnavmeta`，两卷印刷页转 PDF 页分别加 38、44。C 的 `/workspace/scratch/c/` 有 `cl0_page/`、`cl0n*.jpg`、`cl0v*.png`、`cl150.png`。这些是临时来源缓存和工作副本，未作为数据包上传或删除。换机器后可按表内来源、上述书目和页码重新取得，无需原会话或临时脚本。影印、OCR 和后出汇编冲突时保留异文。

恢复后先同步末批，再按清单找尚未开展的实体及领域，首轮后继续对默认值、边界冲突、来源空白、孤立身份、旧表和重复统计开展第二轮。原任务最终只交简短中文汇总，列实查国家、政治实体及下级区，十类实数与覆盖，新增、修改、补充、清理量，组织和人物唯一数，技术、里程碑、军事记录数，偏移冗余、缺口、分支提交及文件。正式与候选分列，不把跨表引用、继承快照、异文、总分项或 Git 行数计为独立事实。不虚报全球完成或测试。

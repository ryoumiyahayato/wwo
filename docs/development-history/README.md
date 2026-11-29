# WWO 开发沿革、实机截图与后续方向

WWO 从 1900 年开局。当前 Windows 正式入口是 `wwo-map-lab --play`。玩家可以从个人序章找工作、买口粮、乘车迁居，也可以从任职开局处理科研和外交。两种开局进入同一个人界面。世界时钟、人口、货批、组织权限和存档由 Rust 宿主管理。[游戏介绍](../../README.md) · [启动与资源恢复](../BUILD_AND_RECOVERY.md)

**主线快照为 2026 年 11 月 29 日 18:00（UTC+8），截至 [#368](https://github.com/ryoumiyahayato/wwo/pull/368)。** 17:44 的首稿以外交扩充 #364 为界；发布前历史事件和科技两项也已合入。 时间线从本地 Git 留存的 7 月 12 日记录起。截图注明当时的构建或场景。后续候选列在计划中。文末可按月份展开截至该快照的全部 PR，并进入旧版本、直接提交和本机工作线的记录。[固定版本](https://github.com/ryoumiyahayato/wwo/tree/623bfadcd72dcf8e242367cb7213d03968d080cf)

[更新沿革](#更新沿革) · [当前功能与覆盖](#当前功能与覆盖) · [实机截图](#实机截图) · [下一步方向](#下一步方向) · [本机工作线和资料](#本机工作线和资料) · [原始更新记录](#原始更新记录)

## 更新沿革

| 时段（2026 年） | 项目发生了什么 | 当时达到的范围及出处 |
| --- | --- | --- |
| 7 月 12–15 日 | Godot 原型建立时钟、人物行动、组织与存档。修复行动入口、状态一致性和跨场景保留世界。 | 早期地图为 2 国、8 地区、80 个控制单元。7 月 15 日仍有用户侧实机复验项。[最早可见提交](https://github.com/ryoumiyahayato/wwo/commit/16ad755adee7378c572380209859ea1af6fd12b9) · [分阶段结果](../ROADMAP.md) |
| 7 月 16–30 日 | V2.1 至 V2.3 将里尔的计划、到场、日程、工作和延迟反应串起来。随后整合 V0.001 地图资料、1900 年政体和旗帜、人口关联市场与物流。 | 里尔阶段的重要事件只记一个直接原因；Alpha 盘点仍有普通界面无法完成的行动。[社会沙盒盘点](../SOCIAL_SANDBOX_CONFORMANCE_AUDIT_2026-07-20.md) · [V2.3](../v2_3/V2_3_IMPLEMENTATION_STATUS.md) · [#8](https://github.com/ryoumiyahayato/wwo/pull/8) · [#13](https://github.com/ryoumiyahayato/wwo/pull/13) · [#15](https://github.com/ryoumiyahayato/wwo/pull/15) · [#17](https://github.com/ryoumiyahayato/wwo/pull/17) |
| 8 月 | 正式时间和存档事务逐步统一。vNext 独立运行容器接入权限、个人经济、信息、旅行、政治、人口和组织。世界资料按来源、名称、地图、交通分别建目录。 | 8 月 12 日的城市资料有 144 个索引条目、156 个分片和 88,927 条城市引用。这里统计的是数据引用。[世界资料盘点](../performance/world_data_quality_audit_20260812.md) · [#42](https://github.com/ryoumiyahayato/wwo/pull/42) · [#46](https://github.com/ryoumiyahayato/wwo/pull/46) · [#56](https://github.com/ryoumiyahayato/wwo/pull/56) · [#62](https://github.com/ryoumiyahayato/wwo/pull/62) · [#70](https://github.com/ryoumiyahayato/wwo/pull/70) |
| 8 月下旬至 9 月 | 正式世界接入具名人物、组织任职与决策。分支继续研究领地身份、人口和基础设施。9 月的设计工作转向组织怎样取得权限、持续供给，以及玩家如何观察结果。 | 连续世界 W00–W21 留作历史提案。9 月底的玩家体验候选可单独追溯。[组织场景设计](../architecture/ORGANIZATION_SCENARIOS_20260908.md) · [连续世界提案](../architecture/world_simulation_20260908/README.md) · [#81](https://github.com/ryoumiyahayato/wwo/pull/81) · [#89](https://github.com/ryoumiyahayato/wwo/pull/89) · [#94](https://github.com/ryoumiyahayato/wwo/pull/94) · [#97](https://github.com/ryoumiyahayato/wwo/pull/97) |
| 10 月上中旬 | 军事分线研究二维观察、编组、补给、延迟命令。地图 R13–R56 逐步处理区域水文、海岸、投影、跨尺度显示与相机。 | 军事研究保留独立分支；R39 记录资源归属和相机更改，当轮没有实跑。[地图逐代记录](../map/) · [R39](../map/R39_MAP_RUNTIME_ARCHITECTURE_REPAIR.md) · [沙盒迁移基线](../RUST_SANDBOX_MIGRATION_BASELINE.md) |
| 10 月 21–28 日 | R57 修复湖面切换，并把工资、口粮和企业交割搬到可操作窗口。巴黎候选从一名工人走到两名工人，再试有限续期。 | 单人场景无人给供应工坊值班，45 日没有交付；双工人场景第 23 日首单成交，8 份粮耗尽后第 34 日停产。R57 留作候选，R56 留作回退。[R57 实际交割](../map/R57_ORDINARY_MATERIAL_TRADE_2026-10-24.md) · [单人场景的供料记录](../maintenance/PARIS_UNATTENDED_SUPPLY_2026-10-25.md) · [两名工人的 60 日记录](../maintenance/PARIS_SECOND_WORKER_SUPPLY_2026-10-25.md) · [续期范围](../maintenance/PARIS_FINITE_MATERIAL_RENEWAL_2026-10-25.md) |
| 11 月 12–20 日 | R68 留存旧源码和资源。Rust 接管时钟、人物、生计、地图与原生槽位。全球地貌从 Z0 概览铺到 Z7 近景，整理河岸、水面和层级接替。 | 11 月 15 日 Windows 隔离实跑在法国查到 65 项报价，买入面包，工作两小时获得 6 生丁。关闭重启后保留现金、库存和合同。随后主线切到 Rust。[实跑记录](../RUST_HOST_RUNTIME_REVIEW.md) · [逐层地貌](../RUST_TERRAIN_LAYER_QUALITY.md) · [#185](https://github.com/ryoumiyahayato/wwo/pull/185) |
| 11 月 21 日 | 客运、通勤、企业货运、人口生计和地图进入同一时钟。人口 v10 和两条并行分支整合进 [#216](https://github.com/ryoumiyahayato/wwo/pull/216)。 | Windows 实跑巴黎→鲁昂一吨面包，第 15 分钟存档并重启，第 495 分钟到货。进价与售价均为 265 生丁，运费 47，净亏 47。当天交通归档计 1,102 个身份节点、353 段运营线路。[正式交通](../RUST_TRANSPORT_PHASE_2.md) · [全球交通归档口径](../RUST_GLOBAL_TRANSPORT.md) · [#223](https://github.com/ryoumiyahayato/wwo/pull/223) |
| 11 月 21–25 日 | 人口底账从 v1 分批扩到 v41。v42 改版 F7 地区与城市查看；v44 加入更多城市独立账户、人口需求和潜在工时。人生序章、结薪提示与地图选址同步更新。 | v44 从美国既有州级总量划出 107 个城市，避免重复入账。旧档按其冻结版本读取。[v44 方法与缺口](../../data/historical_population_1900/OPENING_MODELS_V44.md) · [运行版本清单](../../data/historical_population_1900/runtime-manifest.json) · [#258](https://github.com/ryoumiyahayato/wwo/pull/258) · [#260](https://github.com/ryoumiyahayato/wwo/pull/260) · [#262](https://github.com/ryoumiyahayato/wwo/pull/262) |
| 11 月 25–27 日 | 经济地图增加矿点、历史农业与可选作物适宜度。巴黎和伦敦接入测绘道路、街区及地标，随后补区域地表流送、田界、道路和植被接替。冻结 300 城名录。 | Build 144 复拍沙兰湖。20 公里至 100 米七档显示湖面，50 公里沿用父级概览。冻结城市来自 1,760 条候选；151 个政治单位中，56 个仍缺城市统计。[#265](https://github.com/ryoumiyahayato/wwo/pull/265) · [#267](https://github.com/ryoumiyahayato/wwo/pull/267) · [#268](https://github.com/ryoumiyahayato/wwo/pull/268) · [#270](https://github.com/ryoumiyahayato/wwo/pull/270) · [#295](https://github.com/ryoumiyahayato/wwo/pull/295) · [#302](https://github.com/ryoumiyahayato/wwo/pull/302) · [城市名录](../../data/world_map/historical/city_landscape_1900/README.md) |
| 11 月 28–29 日，地图 | QWG 统一水陆判定，QPK 提供高程和坡度。300 城按 38、99、163 城分三批生成。第十批把地图货流、政区市场、实控变化及工业和军事地块接入正式状态。 | R11 有 22,616 个程序建筑页。R14 对 18 城做地标避让。戈尔韦、东京、华盛顿在同一游戏分钟移交，保存恢复后在正式窗口复核。[#318](https://github.com/ryoumiyahayato/wwo/pull/318) · [#324](https://github.com/ryoumiyahayato/wwo/pull/324) · [#325](https://github.com/ryoumiyahayato/wwo/pull/325) · [#327](https://github.com/ryoumiyahayato/wwo/pull/327) · [#329](https://github.com/ryoumiyahayato/wwo/pull/329) · [#336](https://github.com/ryoumiyahayato/wwo/pull/336) · [#339](https://github.com/ryoumiyahayato/wwo/pull/339) · [#356](https://github.com/ryoumiyahayato/wwo/pull/356) |
| 11 月 29 日，玩法 | 任职开局、政务簿、四筹码谈判、政权继承、政府收支、历史事件、科技与军团陆续合入。节点交易增加远距贸易、当地劳动、资源和阶层消费，外交开局扩为 120 条关系。 | 一笔谈判可从提案追到生效条约；一次采购能否成交取决于价格、现款、原料与运力。各系统的实际覆盖见下表。[#346](https://github.com/ryoumiyahayato/wwo/pull/346) · [#347](https://github.com/ryoumiyahayato/wwo/pull/347) · [#348](https://github.com/ryoumiyahayato/wwo/pull/348) · [#351](https://github.com/ryoumiyahayato/wwo/pull/351) · [#352](https://github.com/ryoumiyahayato/wwo/pull/352) · [#357](https://github.com/ryoumiyahayato/wwo/pull/357) · [#358](https://github.com/ryoumiyahayato/wwo/pull/358) · [#360](https://github.com/ryoumiyahayato/wwo/pull/360) · [#361](https://github.com/ryoumiyahayato/wwo/pull/361) · [#363](https://github.com/ryoumiyahayato/wwo/pull/363) · [#364](https://github.com/ryoumiyahayato/wwo/pull/364) |

## 当前功能与覆盖

| 系统 | 玩家或世界现在能做什么 | 已知边界 |
| --- | --- | --- |
| 人物与工作 | 可在法、英、德、俄、清、日走普通人生序章。法国实机中，不识字的玩家可预约教师代读招聘公告，再凭口述消息应聘。完成三次识字课后可读法语，重启保留代读记录。班次工资进入个人账本。也可为登记主权政府任职开局，办理科研和外交。 | 丹麦、海地、日本有任职开局短启动记录。缺历史在任者时由系统生成具名人物。43 位登记在任者覆盖 20 个政体。家庭独立资产与可互动亲缘仍待接入。[序章与识字实跑](../../rust/strategic-host/README.md#人生序章与人物存档) · [人物与工作窗口](../organization-life/README.md) · [#334](https://github.com/ryoumiyahayato/wwo/pull/334) · [#351](https://github.com/ryoumiyahayato/wwo/pull/351) · [#353](https://github.com/ryoumiyahayato/wwo/pull/353) |
| 人口与家庭 | F7 可按地点查人口、年龄性别和职业等资料；实名人物从当地人口池登记。住户有工资、支出、存粮和未满足的需求。 | 普查来源、边界和年份各异。潜在工时与消费需求含模型估算；缺项保留未知。[人口运行清单](../../data/historical_population_1900/runtime-manifest.json) · [#262](https://github.com/ryoumiyahayato/wwo/pull/262) · [#335](https://github.com/ryoumiyahayato/wwo/pull/335) · [#361](https://github.com/ryoumiyahayato/wwo/pull/361) |
| 企业、生产与消费 | 67 种商品、48 条配方和 14 家登记工业企业进入当前目录。8,722 个行政区域登记资源条件，民间生产者与企业共用当地开采上限。家庭优先采购生存品。 | 14 家指工业企业目录。六城开局的商号与互助会另有登记。局部用例中，加工厂可因跨区货物到达而复工，也可因加工亏损而停工。[商品与配方](../../data/alpha/commodity_market_1900.json) · [工业企业](../../data/world_map/historical/industrial_enterprises_1900.json) · [#363](https://github.com/ryoumiyahayato/wwo/pull/363) |
| 市场、客运与货运 | 旅行与发货共用路网。订单占用运力，货物按运单到站。政区中心市场有商品报价、时限及上级市场。桥断、封锁、关税和运费会改变路线或收益。 | 伦敦商行的一吨煤到巴黎，已付货款 85、运费 144 生丁，目的市场现金不足，未能卖出。运输成功与成交分别记账。[交易实机记录](../organization-life/README.md) · [#331](https://github.com/ryoumiyahayato/wwo/pull/331) · [#339](https://github.com/ryoumiyahayato/wwo/pull/339) · [#352](https://github.com/ryoumiyahayato/wwo/pull/352) |
| 组织、政治与财政 | 政府的持续身份与任职人分开。可修正政体条款、处理继承、征收税费、支付债息和赔款。地图保留法理与实控两种归属。 | 奉天同档对照保留清国法理归属并显示大韩帝国实控。修正案与继承另有定向用例。[#333](https://github.com/ryoumiyahayato/wwo/pull/333) · [#348](https://github.com/ryoumiyahayato/wwo/pull/348) · [#358](https://github.com/ryoumiyahayato/wwo/pull/358) · [#359](https://github.com/ryoumiyahayato/wwo/pull/359) |
| 外交、AI、科技与事件 | 双边谈判按物质、权力、理念和威胁估值，成交后登记条约或变更领土。开局 120 条关系连接 53 个独立国家和 2 个交战政体。主线有 109 项科技、54 个政府科技开局，以及 1900–1925 年的 300 项事件和 628 个选项。[科技开局](https://github.com/ryoumiyahayato/wwo/pull/365) · [事件分支](https://github.com/ryoumiyahayato/wwo/pull/367) | 外交关系强度是模拟估计；未列关系没有历史中立认定。AI 的外交评估按周期推进。俄美贸易协定有正式客户端成交记录。[#346](https://github.com/ryoumiyahayato/wwo/pull/346) · [#347](https://github.com/ryoumiyahayato/wwo/pull/347) · [#349](https://github.com/ryoumiyahayato/wwo/pull/349) · [#354](https://github.com/ryoumiyahayato/wwo/pull/354) · [#357](https://github.com/ryoumiyahayato/wwo/pull/357) · [#364](https://github.com/ryoumiyahayato/wwo/pull/364) |
| 地貌、政区与城市 | 四种地图共用底座。政区目录有 8,713 条二级政区，8,318 个 ID 有实际可拾取像素。300 城共用生成入口，41 处奇观另加 4 处独立地标。 | 部分边界用现代省州参考裁回 1900 政体。R12/R13 的交通接入除巴黎、纽约外新增 45 城，其余 253 城沿名录主轴布置。程序生成数量不能证明街道均有历史测绘。[#336](https://github.com/ryoumiyahayato/wwo/pull/336) · [#343](https://github.com/ryoumiyahayato/wwo/pull/343) · [#356](https://github.com/ryoumiyahayato/wwo/pull/356) |
| 军事与存档 | 世界地图使用 50、25、5、1 公里格。正式军团可征募、行军、占领；演习可退出、重入和读档。铁路与港运影响补给状态。 | 特鲁瓦实机记录涵盖选格、进入演习、推进、返回世界及重启恢复。补给通断与科技修正有定向用例；更多单位和跨场景交接仍见 [#316](https://github.com/ryoumiyahayato/wwo/issues/316)。[Windows 实跑与归档](../RUST_HOST_RUNTIME_REVIEW.md) · [#332](https://github.com/ryoumiyahayato/wwo/pull/332) · [#350](https://github.com/ryoumiyahayato/wwo/pull/350) · [#360](https://github.com/ryoumiyahayato/wwo/pull/360) |

地图性能有两种不同记录。第六批在三个大洲的 27 轮专题视图采样中，引擎提交帧的间隔 P95 均低于 10 毫秒。地貌材质修订另有 10 组同机位对照：喜马拉雅山麓五档缩放的中心实际使用 Z4、Z5、Z5/Z6 混合、Z6 和 Z7。前者记录提交间隔，后者记录画面和所用层级。[第六批测量](https://github.com/ryoumiyahayato/wwo/pull/324) · [材质与层级对照](https://github.com/ryoumiyahayato/wwo/pull/355)

## 实机截图

以下沿用开发时保存的窗口原图和同机位对照图。图注注明所见画面；点击图片可查看原尺寸。

### 从个人账本到政府任职

| R57 的物资交割 | Rust 商号的巴黎到货记录 |
| --- | --- |
| ![R57 巴黎物资交割窗口](../archive/main-wwo-r57-g21-20261024/evidence/r57-living-ui-2026-10-23/material-candidate/material_delivered.png) | ![伦敦商行煤货抵达巴黎，市场现款不足](../organization-life/03-paris-freight.png) |
| 10 月候选。企业交割粮食的记录可追溯到实际库存。[当期报告](../map/R57_ORDINARY_MATERIAL_TRADE_2026-10-24.md) | 货物已到巴黎，但收购受买方资金约束。[同组五张原图与账目](../organization-life/README.md) |

| 丹麦任职开局 | 科研与现有效果 |
| --- | --- |
| ![丹麦王国开局，可选择以现任身份开始或走人生序章](denmark-opening-20261129.png) | ![科研页显示在研项目、剩余进度和已解锁项目](research-20261129.png) |
| 11 月 29 日。国家选择页提供任职和人生序章两种入口。[#351](https://github.com/ryoumiyahayato/wwo/pull/351) | 11 月 29 日。科研页显示项目工期、加成与所需前置。[#347](https://github.com/ryoumiyahayato/wwo/pull/347) · [#351](https://github.com/ryoumiyahayato/wwo/pull/351) |

**俄美贸易协定，11 月 29 日。** 尼古拉二世与约翰·海会谈。图中净估值为 61，门槛为 50，按钮显示可提交。该次运行随后在外交页登记了长期贸易协定。[#357](https://github.com/ryoumiyahayato/wwo/pull/357)

![俄美谈判的报价、四类条件、当前估值和接受门槛](trade-agreement-20261129.png)

### 同一张地图上的地点、政区和水岸

| 交通设施 | 政区与经济 |
| --- | --- |
| ![11 月 25 日车站标记和设施操作卡](station-20261125.png) | ![11 月 29 日默伦政区的人口、市场报价与地块占用](district-20261129.png) |
| 11 月 25 日。点车站可定位设施或查看资料。[地点筛选](https://github.com/ryoumiyahayato/wwo/pull/282) | 11 月 29 日。默伦面板并列显示实控政府、辖区人口、报价有效期与地块状态。[#339](https://github.com/ryoumiyahayato/wwo/pull/339) |

**奉天占领，11 月 29 日。** 正式命令改变占领状态后，旗纹跟随实控方，原法理边界仍可查询。图为同档、同镜头对照中的修改后画面。[#359](https://github.com/ryoumiyahayato/wwo/pull/359)

![奉天占领后政治地图上的旗纹和占领斜纹](fengtian-occupation-20261129.png)

**马赛近岸，11 月 29 日。** 左右为同机位修复前后，比例尺均为 11.48 米/像素。中心实际使用 Z7/131/33，QWG 两页均已驻留。该轮比较岸边阶梯和混色，没有测帧时。[#330](https://github.com/ryoumiyahayato/wwo/pull/330)

![马赛地中海岸的修复前后游戏画面](marseille-shore-20261129.png)

更多历史原图可按主题查看。[新游戏世界地图](../gameplay/world-map.jpg) · [普通人生序章](../gameplay/prologue.jpg) · [市场](../gameplay/market.jpg) · [装甲演习](../gameplay/armored-exercise.jpg) · [Z7 七洲与固定地点](../RUST_TERRAIN_Z7_DETAIL.md) · [Z7 同机位地貌对照](../RUST_TERRAIN_Z7_VISUAL.md) · [R14 地标实机取景记录](https://github.com/ryoumiyahayato/wwo/pull/356)

## 下一步方向

11 月 29 日的执行总纲将组织、人口与市场、人物操作列为三个主攻方向。地图已交付第七至十批，军事优先维持与同一政区状态表的连接。下面列出各线尚要完成的具体动作及其前置条件。[执行总纲](../WWO_EXECUTION_MEMO.md) · [五组总控](https://github.com/ryoumiyahayato/wwo/issues/312)

| 工作线 | 已经具备 | 预期能力和待解决条件 |
| --- | --- | --- |
| 组织制度与技术发明 | 政府有持续身份、任职权限、财产和政体修正规则。本机组织分支还有试制、蓝图复制及转让实现。 | 将各类组织的决议、实物投入、试制结果和蓝图持有者接到正式世界。同一项发明应能追到出资组织、耗用物料及权利人。[#313](https://github.com/ryoumiyahayato/wwo/issues/313) |
| 人口、生产与物流 | 当地劳力、中心市场、企业库存和运费已影响生产。 | 区分农户自产、地租与受雇收入；把短驳、装卸、货损、货权转移和具体承运车船连接到同一运单。跨区盈利要能从出发地到目的地逐项对账。[#314](https://github.com/ryoumiyahayato/wwo/issues/314) |
| 人物与玩家交涉 | 政府间谈判可签约，人物可受雇异地赴任，政权可继承。 | 把个人和组织岗位也接入承诺、信用、履约与违约后果；扩展非政府任职的历史人物。人物承担损失或取得资产时需要正式账户和权限。[#315](https://github.com/ryoumiyahayato/wwo/issues/315) · [#362](https://github.com/ryoumiyahayato/wwo/pull/362) |
| 军事与世界结算 | 格网、占领、地块损毁与修复已有正式接口。 | 接通边缘格补给运单、持续单位身份和普通士兵晋升权限。空战有独立 Rust 研究线，海上交战还需载具、水面行为及状态接口。[#316](https://github.com/ryoumiyahayato/wwo/issues/316) · [迁移范围](../RUST_SANDBOX_MIGRATION_BASELINE.md) · [宿主施工依赖](../RUST_HOST_RUNTIME_REVIEW.md) |
| 地图、城市和史料 | 300 城及第十批联调已经入库，沙兰湖和马赛等地有同机位实拍。 | 优先补有来源的交通端点、缺统计城市和约 1900 年的行政界线。七洲抽样只覆盖记录所列机位、实际分片与回退。巴黎三轮性能条件已按第六批收口决定撤销；现有引擎提交间隔不代表所有城市的前台显示帧时。[#297](https://github.com/ryoumiyahayato/wwo/issues/297) · [#303](https://github.com/ryoumiyahayato/wwo/pull/303) · [#336](https://github.com/ryoumiyahayato/wwo/pull/336) · [#343](https://github.com/ryoumiyahayato/wwo/pull/343) · [全球地图验收口径](../../rust/strategic-host/README.md#全球地图验收) |

**11 月 29 日首波资料扩充。** 17:44 合入外交关系，17:54 合入事件链，17:55 合入科技目录。截至 18:00，人物与企业、远洋运输仍在各自分支。

| 方向 | 已提出的范围 | 该阶段的缺口 |
| --- | --- | --- |
| 1-A 历史人物与企业 · [#362](https://github.com/ryoumiyahayato/wwo/pull/362) | 从正式 ID 预检推进到数据候选。分支登记 159 位人物、66 个企业或厂址，人物覆盖 53 个主权政体及南非共和国。 | 新增人物限政府任职者，银行仍缺业务商品与配方。66 个厂址为该分支口径，正式主线工业目录此时为 14 家。 |
| 1-B 历史事件 · [#367](https://github.com/ryoumiyahayato/wwo/pull/367) | 已合入。从 92 项事件、203 个选项增至 300 项、628 个，覆盖 1900–1925 年，含 246 条前置关系和 8 处互斥选择。 | 事件效果限记事、实控移交、采购和市场周转金预留。已发生的旧事件如受新条件影响，可能需要重新开局。 |
| 1-C 海运 · [#366](https://github.com/ryoumiyahayato/wwo/pull/366) | 候选从 30 条远洋服务扩到 58 条，涉及 46 港、六洲。 | 四条旧线缺坐标。该稿尚需处理原有定向用例的线路数假设，并补运行核对。 |
| 1-D 外交 · [#364](https://github.com/ryoumiyahayato/wwo/pull/364) | 已合入。关系从 12 条扩到 120 条，保留原有关系、方向与史料来源。 | 分值记录为模拟估计；资料覆盖不能代替各国 AI 的长期行为记录。[关系资料图与统计](../../local-artifacts/world-data-audit/wave1/) |
| 1-E 科技 · [#365](https://github.com/ryoumiyahayato/wwo/pull/365) | 已合入。科技从 88 项扩到 109 项，共 114 条前置依赖；53 个独立国家和 1 个交战政体均有科技开局。 | 新增前置可能使部分已解锁的旧档无法恢复。本次扩容沿用原研究引擎，未加入旧档迁移。 |

### 更长期的玩法设想

早期重设计路线还保留了三个跨度较长的目标。它们可用于判断一次局部改动能支持什么玩家经历，排期以当期执行总纲为准。[重设计路线](../DEVELOPMENT_ROADMAP_REDESIGN.md)

- **失业后怎样继续生活。** 欠薪、失业、破产或住房风险要落实到住户现金、债务和照料支出。玩家仍能借助亲属、互助会或新岗位恢复生计。[住户与家庭](../HOUSEHOLD_AND_FAMILY_MODEL.md) · [失败后的恢复](../FAILURE_RECOVERY_AND_DIFFICULTY.md)
- **消息和法律怎样抵达当地。** 消息需有来源、延迟和可信度。即使中央作出决定，地方落实仍取决于组织权限、人员及预算。玩家从自己的职位和关系取得信息并执行行动。[信息与知识](../INFORMATION_KNOWLEDGE_AND_MEDIA.md) · [法律与地方执行能力](../LAW_RIGHTS_AND_STATE_CAPACITY.md)
- **技术与社会身份怎样跨代延续。** 技术可经贸易、教育与人员流动传播，再由组织决定是否采用。退休、失能或死亡后，接班人须有自己的社会关系、权限和可继承财产。[技术路径与长期世界](../DEVELOPMENT_ROADMAP_REDESIGN.md)

## 本机工作线和资料

整理时有 30 个注册工作树。除本次文档工作树外，10 个保留了未提交改动。下表给出查找原始记录的本机目录和对应的正式交付入口。

| 本机保留位置（相对 WWO 工作区） | 记录及用途 |
| --- | --- |
| `management-20261121/交付记录.md`、`next-20261121/施工与验收.md` | #213–216 整合、旧 PR 留存、巴黎→鲁昂在途读档、七洲抽样、尼罗河帧时和有盈有亏的贸易实例。日本茶运清朝净利 93 生丁，澳洲羊毛运伦敦净亏 291，二者为引擎定向用例。[#216](https://github.com/ryoumiyahayato/wwo/pull/216) · [#223](https://github.com/ryoumiyahayato/wwo/pull/223) |
| `wwo`、`wwo-character-integration`、`wwo-population-foundation`、`wwo-population-foundation-v33` | 分别留有旧经济节点、Z7 地貌、v7 人口底账、法国与普鲁士职业等资料和未提交改动。当前人口版本以 v44 正式清单为准。[历史分支留存](../RUST_HOST_RUNTIME_REVIEW.md#分支留存) |
| `wwo-organization-government`、`wwo-global-administrative-identity`、`wwo-global-military-grid`、`wwo-armor-timing-baseline` | 保留政府及蓝图试制候选、行政接口、全球格网和装甲计时基线。组织分支里的试制代码仍须与主线区分。[#313](https://github.com/ryoumiyahayato/wwo/issues/313) · [#316](https://github.com/ryoumiyahayato/wwo/issues/316) |
| `wwo-player-prologue`、`wwo-formal-map-transport`、`wwo-rust-armor`、`wwo-land-friendly-fire`、`wwo-execution-memo` | 保留个人序章、地图交通、演习时钟和友军判定等历次分线，以及工作总纲的独立提交。对应的整合范围可从[宿主迁移记录](../RUST_HOST_RUNTIME_REVIEW.md)、[交通记录](../RUST_TRANSPORT_PHASE_2.md)和[执行总纲](../WWO_EXECUTION_MEMO.md)追溯。 |
| `wwo-hydrology-overlay`、`wwo-qwg-river-edge`、`wwo-qpk-polar-visibility`、`offline-map-sources` | 保留河岸、极区、水文重放和来源资料。可以追到海岸与历史港口对照、城市测绘、HYDE 及区域地表。[水域交接](../../rust/strategic-host/WATER_HANDOFF.md) · [地貌分层记录](../RUST_TERRAIN_LAYER_QUALITY.md) |
| `wwo-297-*`、`wwo-city-*`、`wwo-road-source-seam`、`wwo-r4-raster-road-handoff`、`wwo-298-recovery`、`wwo-qwg-city-generator`、`wwo-301-map-closeout` | 分别保存 GPU 驻留、城市页解码/复用、道路接替、批次恢复、生成器和第十批联调。部分施工由压缩提交进入主线；旧 [#304](https://github.com/ryoumiyahayato/wwo/pull/304) 标为未完成，后续正式交付见 [#324](https://github.com/ryoumiyahayato/wwo/pull/324)、[#329](https://github.com/ryoumiyahayato/wwo/pull/329) 和 [#339](https://github.com/ryoumiyahayato/wwo/pull/339)。 |
| `WWO-landscape-review`、`WWO-road-review`、`WWO-urban-ground-review`、`WWO-rural-ground-review` | 各批正式或候选的原帧、对照与运行记录。第四批交付记录保留 Build 143/144 的多尺度复拍及失败画面。[#291](https://github.com/ryoumiyahayato/wwo/pull/291) · [#292](https://github.com/ryoumiyahayato/wwo/pull/292) · [#294](https://github.com/ryoumiyahayato/wwo/pull/294) · [#295](https://github.com/ryoumiyahayato/wwo/pull/295) · [#302](https://github.com/ryoumiyahayato/wwo/pull/302) |
| `WWO-地图标识实机-2026-11-25`、`WWO-Gameplay-UI-20261129`、`WWO-Political-Flags-20261129` | 保留地点筛选、港口与车站、人物 HUD、政务簿、谈判和占领原图。本页收录对应场景的代表帧。工作区另存法国开局视频及 11 月 25 日地图标识 HTML 图册。 |
| 工作区的磁盘记录、`WWO-手动上传说明.md`、`wwo-cold-restore` | 这些记录分别对应地貌生成、归档分卷及阶段恢复。11 月 17 日上传说明当时只确认第 001 卷 35/39 片，不能据此认定其余分卷已恢复。发布包、源数据及私有草稿附件各有独立恢复条件。[构建与恢复](../BUILD_AND_RECOVERY.md) |

## 原始更新记录

- **直接提交与归档。** [主线截至本快照的逐提交历史](https://github.com/ryoumiyahayato/wwo/commits/623bfadcd72dcf8e242367cb7213d03968d080cf/)可按提交检索。11 月 25 日的三个例子可与 [#275](https://github.com/ryoumiyahayato/wwo/pull/275)、[#276](https://github.com/ryoumiyahayato/wwo/pull/276)、[#277](https://github.com/ryoumiyahayato/wwo/pull/277) 对读，分别为[伦敦与巴黎城市重建](https://github.com/ryoumiyahayato/wwo/commit/26c008846)、[中尺度街区](https://github.com/ryoumiyahayato/wwo/commit/11ffdfc9a)、[地图标识与地点索引](https://github.com/ryoumiyahayato/wwo/commit/70f378afa)。
- **旧 Godot 记录。** [P0-R1 与 V2.1.2 更新日志](https://github.com/ryoumiyahayato/wwo/blob/e5ad57d882e33debc367b1f5154948e888ef3c2a/CHANGELOG.md)、[清理前的历史文档目录](https://github.com/ryoumiyahayato/wwo/tree/898ccb7073e2ee002f98eff69606bef349c03d93/docs)、[R57 归档](../archive/main-wwo-r57-g21-20261024/)、[R68 固定源码](https://github.com/ryoumiyahayato/wwo/tree/archive/godot-r68-source-20261120)保留各阶段的实现、失败和回退。
- **运行与发布。** [Rust 宿主](../../rust/strategic-host/README.md)、[经济/军事迁移来源](../RUST_SANDBOX_MIGRATION_BASELINE.md)、[Windows 交通阶段预览](https://github.com/ryoumiyahayato/wwo/releases/tag/global-transport-1900-20261121)分别记录当前运行入口、隔离研究线及有版本号的可恢复程序。

### 按月查阅 PR

以下按建单月份收录截至 #368 的全部 348 个 PR，包含已合并、未合并关闭和当时仍开放的条目。状态取上述快照时点。点标题可查看原说明、提交、讨论和后续状态。

<details>
<summary>2026-07 · 35 项</summary>

| 建单日 | 快照状态 | PR 与原始标题 |
| --- | --- | --- |
| 07-13 | 已合并 | [#1 fix: repair first state consistency batch](https://github.com/ryoumiyahayato/wwo/pull/1) |
| 07-19 | 已合并 | [#2 Restore formal world map authority and quarantine grid Alpha](https://github.com/ryoumiyahayato/wwo/pull/2) |
| 07-20 | 已合并 | [#3 Complete the formal social sandbox execution loop](https://github.com/ryoumiyahayato/wwo/pull/3) |
| 07-20 | 已合并 | [#4 Use official Godot template storage for releases](https://github.com/ryoumiyahayato/wwo/pull/4) |
| 07-20 | 已合并 | [#5 Build the Windows installer before merge](https://github.com/ryoumiyahayato/wwo/pull/5) |
| 07-20 | 已合并 | [#6 Align formal social sandbox tests and clean merged branches](https://github.com/ryoumiyahayato/wwo/pull/6) |
| 07-22 | 已合并 | [#7 Expand city map detail, improve small-screen UI, and audit runtime code](https://github.com/ryoumiyahayato/wwo/pull/7) |
| 07-22 | 已合并 | [#8 Optimize map density and integrate the V0.001 historical workspace](https://github.com/ryoumiyahayato/wwo/pull/8) |
| 07-24 | 已合并 | [#9 Prototype holographic hemisphere and layered spatial workspace](https://github.com/ryoumiyahayato/wwo/pull/9) |
| 07-24 | 已关闭 | [#10 Polish holographic workspace background visibility](https://github.com/ryoumiyahayato/wwo/pull/10) |
| 07-24 | 已合并 | [#11 Polish holographic workspace background visibility](https://github.com/ryoumiyahayato/wwo/pull/11) |
| 07-25 | 已合并 | [#12 Resolve historical data labels, flag identity, HUD polish, and Escape behavior](https://github.com/ryoumiyahayato/wwo/pull/12) |
| 07-27 | 已合并 | [#13 Build source-backed 1900 GIS and historical flag registry](https://github.com/ryoumiyahayato/wwo/pull/13) |
| 07-27 | 已合并 | [#14 Generalize 1900 country detail and add major-state administration](https://github.com/ryoumiyahayato/wwo/pull/14) |
| 07-27 | 已合并 | [#15 Build 1900 population-linked market economy core](https://github.com/ryoumiyahayato/wwo/pull/15) |
| 07-28 | 已合并 | [#16 Fix historical territory navigation after economy audit](https://github.com/ryoumiyahayato/wwo/pull/16) |
| 07-28 | 已合并 | [#17 Unify 1900 commodity cash enterprise labor logistics and world calibration](https://github.com/ryoumiyahayato/wwo/pull/17) |
| 07-28 | 已关闭 | [#18 Connect commodity flows to cash, enterprises, labor and sparse logistics](https://github.com/ryoumiyahayato/wwo/pull/18) |
| 07-28 | 已合并 | [#19 Make the historical hemisphere the formal 1900 world](https://github.com/ryoumiyahayato/wwo/pull/19) |
| 07-29 | 已合并 | [#20 Audit variable ownership and state data flow](https://github.com/ryoumiyahayato/wwo/pull/20) |
| 07-29 | 已合并 | [#21 Add pure member inventory section 01](https://github.com/ryoumiyahayato/wwo/pull/21) |
| 07-29 | 已合并 | [#22 Add pure member inventory section 02](https://github.com/ryoumiyahayato/wwo/pull/22) |
| 07-29 | 已合并 | [#23 Add pure member inventory section 03](https://github.com/ryoumiyahayato/wwo/pull/23) |
| 07-29 | 已合并 | [#24 Add pure member inventory sections 04-05](https://github.com/ryoumiyahayato/wwo/pull/24) |
| 07-29 | 已合并 | [#25 Add pure member inventory sections 06-07](https://github.com/ryoumiyahayato/wwo/pull/25) |
| 07-29 | 已合并 | [#26 Add pure member inventory section 08](https://github.com/ryoumiyahayato/wwo/pull/26) |
| 07-29 | 已合并 | [#27 Add pure member inventory section 09](https://github.com/ryoumiyahayato/wwo/pull/27) |
| 07-29 | 已合并 | [#28 Add pure member inventory sections 10-11](https://github.com/ryoumiyahayato/wwo/pull/28) |
| 07-29 | 已合并 | [#29 Establish variable-state behavior baseline](https://github.com/ryoumiyahayato/wwo/pull/29) |
| 07-29 | 已合并 | [#30 Remove duplicated player country state](https://github.com/ryoumiyahayato/wwo/pull/30) |
| 07-29 | 已合并 | [#31 Establish formal time behavior baseline](https://github.com/ryoumiyahayato/wwo/pull/31) |
| 07-30 | 已合并 | [#32 Characterize and stabilize the Alpha three-year performance gate](https://github.com/ryoumiyahayato/wwo/pull/32) |
| 07-31 | 已合并 | [#33 Make formal simulation time the single source of truth](https://github.com/ryoumiyahayato/wwo/pull/33) |
| 07-31 | 已关闭 | [#34 Audit retained V2.3 dependencies in the formal product](https://github.com/ryoumiyahayato/wwo/pull/34) |
| 07-31 | 已合并 | [#35 Remove retired V2.3 product remnants](https://github.com/ryoumiyahayato/wwo/pull/35) |

</details>

<details>
<summary>2026-08 · 44 项</summary>

| 建单日 | 快照状态 | PR 与原始标题 |
| --- | --- | --- |
| 08-02 | 已关闭 | [#36 Temporary: inspect fixed master synchronization conflicts](https://github.com/ryoumiyahayato/wwo/pull/36) |
| 08-02 | 已合并 | [#37 Synchronize master changes into formal world integration](https://github.com/ryoumiyahayato/wwo/pull/37) |
| 08-03 | 已合并 | [#38 Audit repository variable and state inventory](https://github.com/ryoumiyahayato/wwo/pull/38) |
| 08-04 | 已合并 | [#39 Audit formal product system completeness and maintainability](https://github.com/ryoumiyahayato/wwo/pull/39) |
| 08-06 | 已合并 | [#40 Refactor formal world public interface](https://github.com/ryoumiyahayato/wwo/pull/40) |
| 08-06 | 已合并 | [#41 Fix formal economy restore transaction and day boundaries](https://github.com/ryoumiyahayato/wwo/pull/41) |
| 08-06 | 已合并 | [#42 Use atomic recovery for formal world saves](https://github.com/ryoumiyahayato/wwo/pull/42) |
| 08-06 | 已合并 | [#43 Fix formal save result handling in UI audit](https://github.com/ryoumiyahayato/wwo/pull/43) |
| 08-07 | 已关闭 | [#44 Retarget retained validation workflows to master](https://github.com/ryoumiyahayato/wwo/pull/44) |
| 08-07 | 已合并 | [#45 Retarget retained validation workflows to master](https://github.com/ryoumiyahayato/wwo/pull/45) |
| 08-07 | 已合并 | [#46 Add deterministic vNext runtime foundation](https://github.com/ryoumiyahayato/wwo/pull/46) |
| 08-07 | 已合并 | [#47 Add vNext snapshot persistence boundary](https://github.com/ryoumiyahayato/wwo/pull/47) |
| 08-07 | 已合并 | [#48 Unify vNext validation](https://github.com/ryoumiyahayato/wwo/pull/48) |
| 08-07 | 已合并 | [#49 Add vNext stable ID and catalog contract](https://github.com/ryoumiyahayato/wwo/pull/49) |
| 08-07 | 已合并 | [#50 Map existing systems to vNext reuse boundaries](https://github.com/ryoumiyahayato/wwo/pull/50) |
| 08-08 | 已合并 | [#51 Fix vNext runtime JSON round-trip restore](https://github.com/ryoumiyahayato/wwo/pull/51) |
| 08-09 | 已合并 | [#52 Add vNext player authority and actions](https://github.com/ryoumiyahayato/wwo/pull/52) |
| 08-09 | 已合并 | [#53 Add vNext personal economy](https://github.com/ryoumiyahayato/wwo/pull/53) |
| 08-09 | 已合并 | [#54 Add vNext event and knowledge state](https://github.com/ryoumiyahayato/wwo/pull/54) |
| 08-09 | 已合并 | [#55 Add vNext location and travel boundary](https://github.com/ryoumiyahayato/wwo/pull/55) |
| 08-09 | 已合并 | [#56 Integrate the vNext core gameplay loop](https://github.com/ryoumiyahayato/wwo/pull/56) |
| 08-09 | 已合并 | [#57 Build the vNext state politics system](https://github.com/ryoumiyahayato/wwo/pull/57) |
| 08-10 | 已合并 | [#58 Build the vNext strategic military system](https://github.com/ryoumiyahayato/wwo/pull/58) |
| 08-10 | 已合并 | [#59 Build the vNext market economy system](https://github.com/ryoumiyahayato/wwo/pull/59) |
| 08-11 | 已合并 | [#60 feat: add vNext macro population](https://github.com/ryoumiyahayato/wwo/pull/60) |
| 08-11 | 已合并 | [#61 Add VNext organization core](https://github.com/ryoumiyahayato/wwo/pull/61) |
| 08-11 | 已合并 | [#62 Add VNext spatial and infrastructure foundation](https://github.com/ryoumiyahayato/wwo/pull/62) |
| 08-12 | 已合并 | [#63 data: add 1900 historical world source pack batches 1-4](https://github.com/ryoumiyahayato/wwo/pull/63) |
| 08-12 | 已合并 | [#64 chore: audit data and asset provenance](https://github.com/ryoumiyahayato/wwo/pull/64) |
| 08-12 | 已合并 | [#65 chore(world-data): publish foundation audit batches 1-4](https://github.com/ryoumiyahayato/wwo/pull/65) |
| 08-12 | 已合并 | [#66 chore: add map asset preprocessing foundation](https://github.com/ryoumiyahayato/wwo/pull/66) |
| 08-12 | 已合并 | [#67 chore: add WWO world data dictionary batch 1](https://github.com/ryoumiyahayato/wwo/pull/67) |
| 08-12 | 已合并 | [#68 chore: add world data performance baseline and regression tooling](https://github.com/ryoumiyahayato/wwo/pull/68) |
| 08-12 | 已合并 | [#69 data: add world names and aliases foundation](https://github.com/ryoumiyahayato/wwo/pull/69) |
| 08-12 | 已合并 | [#70 chore: add world transport topology audit tooling](https://github.com/ryoumiyahayato/wwo/pull/70) |
| 08-12 | 已合并 | [#71 chore: exclude non-runtime staging from variable-state audit discovery](https://github.com/ryoumiyahayato/wwo/pull/71) |
| 08-13 | 已合并 | [#72 Harden player-visible release journey](https://github.com/ryoumiyahayato/wwo/pull/72) |
| 08-13 | 已关闭 | [#73 Optimize formal world visible map hot paths](https://github.com/ryoumiyahayato/wwo/pull/73) |
| 08-13 | 已关闭 | [#74 Add minimum playable supply vertical slice](https://github.com/ryoumiyahayato/wwo/pull/74) |
| 08-19 | 已关闭 | [#75 Wave 0: add multi-role historical political authority model](https://github.com/ryoumiyahayato/wwo/pull/75) |
| 08-24 | 已关闭 | [#76 Handle repay_favor commitments and position/commitment revalidation; add corresponding tests](https://github.com/ryoumiyahayato/wwo/pull/76) |
| 08-24 | 已关闭 | [#77 feat: derive military capability from world state](https://github.com/ryoumiyahayato/wwo/pull/77) |
| 08-24 | 已关闭 | [#78 Unify dated political authority in formal runtime](https://github.com/ryoumiyahayato/wwo/pull/78) |
| 08-24 | 已关闭 | [#79 Integrate emergent politics with dated world authority](https://github.com/ryoumiyahayato/wwo/pull/79) |

</details>

<details>
<summary>2026-09 · 21 项</summary>

| 建单日 | 快照状态 | PR 与原始标题 |
| --- | --- | --- |
| 09-01 | 已关闭 | [#80 Promote Current World to master](https://github.com/ryoumiyahayato/wwo/pull/80) |
| 09-09 | 已合并 | [#81 Formal Current World named-person overlay integration](https://github.com/ryoumiyahayato/wwo/pull/81) |
| 09-11 | 已合并 | [#82 Organization Authority & Decision Foundation](https://github.com/ryoumiyahayato/wwo/pull/82) |
| 09-12 | 已合并 | [#83 Formal Military Authorized Defend Integration](https://github.com/ryoumiyahayato/wwo/pull/83) |
| 09-13 | 已合并 | [#84 Player-Optional Autonomous World Baseline: Economic Soak](https://github.com/ryoumiyahayato/wwo/pull/84) |
| 09-16 | 已合并 | [#86 Fix exact Formal authoritative persistence roundtrip](https://github.com/ryoumiyahayato/wwo/pull/86) |
| 09-19 | 已关闭 | [#87 Formal Organization World Composition / Evidence Baseline](https://github.com/ryoumiyahayato/wwo/pull/87) |
| 09-19 | 已合并 | [#88 Formal Organization World Composition / Evidence Baseline](https://github.com/ryoumiyahayato/wwo/pull/88) |
| 09-19 | 已合并 | [#89 Formal Organization Standing Responsibility Baseline: Economic Supply Continuity](https://github.com/ryoumiyahayato/wwo/pull/89) |
| 09-21 | 已关闭 | [#90 Record PR #89 canonical checkpoint](https://github.com/ryoumiyahayato/wwo/pull/90) |
| 09-23 | 已合并 | [#91 Formal Spatial Authority & Infrastructure Integration](https://github.com/ryoumiyahayato/wwo/pull/91) |
| 09-23 | 已关闭 | [#92 Formal Production TerritoryUnit Identity Foundation](https://github.com/ryoumiyahayato/wwo/pull/92) |
| 09-23 | 已合并 | [#93 Production Territory Identity / TerritoryUnitCatalog Evidence Audit](https://github.com/ryoumiyahayato/wwo/pull/93) |
| 09-23 | 已关闭 | [#94 Formal Current World Population Authority Integration](https://github.com/ryoumiyahayato/wwo/pull/94) |
| 09-23 | 已合并 | [#95 Production Territory Evidence Contract / Source Registry](https://github.com/ryoumiyahayato/wwo/pull/95) |
| 09-24 | 已关闭 | [#96 Pinned OHM planet acquisition record and byte verification contract](https://github.com/ryoumiyahayato/wwo/pull/96) |
| 09-29 | 已关闭 | [#97 Player Experience R2 formal integration review](https://github.com/ryoumiyahayato/wwo/pull/97) |
| 09-29 | 已合并 | [#98 Preserve master-only WWO design documents before branch retirement](https://github.com/ryoumiyahayato/wwo/pull/98) |
| 09-29 | 已合并 | [#99 Retire obsolete PR58 branch-writing workflow](https://github.com/ryoumiyahayato/wwo/pull/99) |
| 09-29 | 已合并 | [#100 Retarget default-branch workflow triggers to canonical/current-world](https://github.com/ryoumiyahayato/wwo/pull/100) |
| 09-29 | 已关闭 | [#101 Retarget default-branch workflows to canonical/current-world](https://github.com/ryoumiyahayato/wwo/pull/101) |

</details>

<details>
<summary>2026-10 · 25 项</summary>

| 建单日 | 快照状态 | PR 与原始标题 |
| --- | --- | --- |
| 10-03 | 已合并 | [#102 Retire remaining obsolete workflow branch references](https://github.com/ryoumiyahayato/wwo/pull/102) |
| 10-07 | 已合并 | [#103 EXPERIMENT: deterministic event-driven land war resolver v0](https://github.com/ryoumiyahayato/wwo/pull/103) |
| 10-07 | 已合并 | [#104 EXPERIMENT: person-bound military role decision overrides](https://github.com/ryoumiyahayato/wwo/pull/104) |
| 10-07 | 已关闭 | [#105 EXPERIMENT: standalone 2D land war observation sandbox v0 (task 3)](https://github.com/ryoumiyahayato/wwo/pull/105) |
| 10-07 | 已关闭 | [#106 EXPERIMENT: formation and spatial aggregation resolver v0 (task 4)](https://github.com/ryoumiyahayato/wwo/pull/106) |
| 10-07 | 已关闭 | [#107 EXPERIMENT: real unit split, merge and temporary attachment v0 (task 5)](https://github.com/ryoumiyahayato/wwo/pull/107) |
| 10-07 | 已关闭 | [#108 EXPERIMENT: military supply and equipment readiness contract v0 (task 6)](https://github.com/ryoumiyahayato/wwo/pull/108) |
| 10-07 | 已关闭 | [#109 EXPERIMENT: military information, delayed reports and orders v0 (task 7)](https://github.com/ryoumiyahayato/wwo/pull/109) |
| 10-07 | 已关闭 | [#110 EXPERIMENT: bounded person decision and command contract v0 (task 8)](https://github.com/ryoumiyahayato/wwo/pull/110) |
| 10-08 | 已合并 | [#111 EXPERIMENT: spatial causality and bounded continuous war iteration from task 9](https://github.com/ryoumiyahayato/wwo/pull/111) |
| 10-12 | 已关闭 | [#112 撤回 #103：恢复主线与 Task1 实验隔离](https://github.com/ryoumiyahayato/wwo/pull/112) |
| 10-12 | 已关闭 | [#113 撤回 #104：恢复 Task1 与 Task2 角色实验隔离](https://github.com/ryoumiyahayato/wwo/pull/113) |
| 10-12 | 已关闭 | [#114 撤回 #111：恢复 Task8 与 Task9 实验隔离](https://github.com/ryoumiyahayato/wwo/pull/114) |
| 10-14 | 已关闭 | [#115 迁入历史 Economy Lab 研究基线，保留来源与复现入口](https://github.com/ryoumiyahayato/wwo/pull/115) |
| 10-19 | 已关闭 | [#116 人物手册与主体建设清单：地图之外的18项工作（仅文档与交互原型）](https://github.com/ryoumiyahayato/wwo/pull/116) |
| 10-25 | 已合并 | [#117 将主WWO迁移到 main PR、有界CI及手动发布流程](https://github.com/ryoumiyahayato/wwo/pull/117) |
| 10-25 | 已关闭 | [#118 test: 验证巴黎无人供料的真实劳动约束](https://github.com/ryoumiyahayato/wwo/pull/118) |
| 10-25 | 已合并 | [#119 feat: 显式接入巴黎第二名独立劳动者，验证60日有限供料](https://github.com/ryoumiyahayato/wwo/pull/119) |
| 10-25 | 已合并 | [#120 feat: 巴黎双劳动者候选的一次有限供料授权续期](https://github.com/ryoumiyahayato/wwo/pull/120) |
| 10-25 | 已关闭 | [#121 feat: 显式巴黎粮食—面包循环与60日有限首期授权](https://github.com/ryoumiyahayato/wwo/pull/121) |
| 10-25 | 已关闭 | [#122 在现有工程加入地图资源验收并整理经济地图工具栏](https://github.com/ryoumiyahayato/wwo/pull/122) |
| 10-25 | 已关闭 | [#123 菜单空闲省电、可选刷新率及地图验收功耗复测](https://github.com/ryoumiyahayato/wwo/pull/123) |
| 10-26 | 已关闭 | [#124 原生F12完整截图与非抢焦点GPU视觉观察](https://github.com/ryoumiyahayato/wwo/pull/124) |
| 10-26 | 已关闭 | [#125 feat: formal economic node network and bounded development opening](https://github.com/ryoumiyahayato/wwo/pull/125) |
| 10-26 | 已关闭 | [#126 分层军事地貌与原生装甲对抗：同源规则、车组连续和慢帧定位](https://github.com/ryoumiyahayato/wwo/pull/126) |

</details>

<details>
<summary>2026-11 · 223 项</summary>

| 建单日 | 快照状态 | PR 与原始标题 |
| --- | --- | --- |
| 11-12 | 已关闭 | [#127 同步当前 WWO 源码、运行资源与引擎迁移评估](https://github.com/ryoumiyahayato/wwo/pull/127) |
| 11-14 | 已合并 | [#128 feat: 新增 Rust 人物系统核心（能力、社会条件、健康寿命与存档）](https://github.com/ryoumiyahayato/wwo/pull/128) |
| 11-14 | 已合并 | [#129 Run the playable clock scheduler in Rust](https://github.com/ryoumiyahayato/wwo/pull/129) |
| 11-14 | 已合并 | [#130 Connect Rust holdings to formal consumption](https://github.com/ryoumiyahayato/wwo/pull/130) |
| 11-14 | 已合并 | [#131 Settle Rust health using the completed formal food record](https://github.com/ryoumiyahayato/wwo/pull/131) |
| 11-14 | 已合并 | [#132 Run the shared formal world from the Windows Rust game](https://github.com/ryoumiyahayato/wwo/pull/132) |
| 11-15 | 已合并 | [#133 同步 Rust 正式宿主、Z7 候选和云端交付规则](https://github.com/ryoumiyahayato/wwo/pull/133) |
| 11-15 | 已合并 | [#134 Recover existing battlefield terrain in Rust and document migration gaps](https://github.com/ryoumiyahayato/wwo/pull/134) |
| 11-15 | 已合并 | [#135 Expose completed firm work for native production costing](https://github.com/ryoumiyahayato/wwo/pull/135) |
| 11-15 | 已合并 | [#136 更新 Rust Windows 接手入口和阶段恢复说明](https://github.com/ryoumiyahayato/wwo/pull/136) |
| 11-15 | 已合并 | [#137 Render original R68 landmarks in the Rust map](https://github.com/ryoumiyahayato/wwo/pull/137) |
| 11-15 | 已合并 | [#138 Restore R40 city modules and layouts in the Rust map](https://github.com/ryoumiyahayato/wwo/pull/138) |
| 11-15 | 已合并 | [#139 Review global terrain layers offscreen](https://github.com/ryoumiyahayato/wwo/pull/139) |
| 11-15 | 已合并 | [#140 Fix permanent snow classification in global terrain](https://github.com/ryoumiyahayato/wwo/pull/140) |
| 11-15 | 已合并 | [#141 记录 Z0–Z6 全球地貌逐层验收](https://github.com/ryoumiyahayato/wwo/pull/141) |
| 11-16 | 已合并 | [#142 完成 Z7 全球地貌验收与反经线修复](https://github.com/ryoumiyahayato/wwo/pull/142) |
| 11-16 | 已合并 | [#143 Keep visible terrain at the requested LOD within budget](https://github.com/ryoumiyahayato/wwo/pull/143) |
| 11-16 | 已合并 | [#144 Blend Z7 terrain across the viewport](https://github.com/ryoumiyahayato/wwo/pull/144) |
| 11-16 | 已合并 | [#145 Fix Z6 viewport seams and preserve Z7 zoom fallback](https://github.com/ryoumiyahayato/wwo/pull/145) |
| 11-16 | 已合并 | [#146 Validate Z5 terrain and synchronize viewport refinement](https://github.com/ryoumiyahayato/wwo/pull/146) |
| 11-16 | 已合并 | [#147 Stabilize Z4 terrain LOD and verify global skeleton](https://github.com/ryoumiyahayato/wwo/pull/147) |
| 11-16 | 已合并 | [#148 Synchronize Z3 terrain LOD and verify global skeleton](https://github.com/ryoumiyahayato/wwo/pull/148) |
| 11-16 | 已合并 | [#149 Synchronize Z2 terrain LOD and verify global skeleton](https://github.com/ryoumiyahayato/wwo/pull/149) |
| 11-16 | 已合并 | [#150 Synchronize Z1 with the base globe and verify global skeleton](https://github.com/ryoumiyahayato/wwo/pull/150) |
| 11-16 | 已合并 | [#151 Verify Z0 base globe and integrated terrain skeleton](https://github.com/ryoumiyahayato/wwo/pull/151) |
| 11-16 | 已合并 | [#152 完善 Z7 浮冰架和快速缩放退层](https://github.com/ryoumiyahayato/wwo/pull/152) |
| 11-16 | 已合并 | [#153 Refine global Z6 Antarctic shelf colors and verify LOD transitions](https://github.com/ryoumiyahayato/wwo/pull/153) |
| 11-16 | 已合并 | [#154 Refine Z7 Antarctic ice-shelf edges and review the first 64 global pages](https://github.com/ryoumiyahayato/wwo/pull/154) |
| 11-16 | 已合并 | [#155 Record the second Z7 visual review batch](https://github.com/ryoumiyahayato/wwo/pull/155) |
| 11-16 | 已合并 | [#156 Record the third Z7 visual review batch](https://github.com/ryoumiyahayato/wwo/pull/156) |
| 11-16 | 已合并 | [#157 Record fourth Z7 visual batch and source evidence](https://github.com/ryoumiyahayato/wwo/pull/157) |
| 11-16 | 已合并 | [#158 Record fifth Z7 visual batch](https://github.com/ryoumiyahayato/wwo/pull/158) |
| 11-16 | 已合并 | [#159 Record the sixth Z7 GPU visual review batch](https://github.com/ryoumiyahayato/wwo/pull/159) |
| 11-16 | 已合并 | [#160 Record seventh Z7 visual batch and Arctic depth trace](https://github.com/ryoumiyahayato/wwo/pull/160) |
| 11-16 | 已合并 | [#161 Review Z7 batch 08 and compare polar bathymetry](https://github.com/ryoumiyahayato/wwo/pull/161) |
| 11-16 | 已合并 | [#162 Record Z7 Arctic visual batch 9 and Wootton coast checks](https://github.com/ryoumiyahayato/wwo/pull/162) |
| 11-16 | 已合并 | [#163 Record Z7 Arctic visual batch 10 and Ward Hunt depth checks](https://github.com/ryoumiyahayato/wwo/pull/163) |
| 11-16 | 已合并 | [#164 Record Z7 Arctic visual batch 11 and Humboldt drainage](https://github.com/ryoumiyahayato/wwo/pull/164) |
| 11-16 | 已合并 | [#165 Record Z7 Arctic visual batch 12 before mainland review](https://github.com/ryoumiyahayato/wwo/pull/165) |
| 11-16 | 已合并 | [#166 Z7 第十三批：陆地优先与欧洲首批逐页验收](https://github.com/ryoumiyahayato/wwo/pull/166) |
| 11-17 | 已合并 | [#167 Reconnect the Z7 Vistula outlet to the Baltic](https://github.com/ryoumiyahayato/wwo/pull/167) |
| 11-17 | 已合并 | [#168 Restore documented inland water across Z7](https://github.com/ryoumiyahayato/wwo/pull/168) |
| 11-17 | 已合并 | [#169 Use terrain and cover to refine global Z7 land materials](https://github.com/ryoumiyahayato/wwo/pull/169) |
| 11-17 | 已合并 | [#170 细化 Z7 近景陆地材质和 Z6 共用地表配色](https://github.com/ryoumiyahayato/wwo/pull/170) |
| 11-17 | 已合并 | [#171 Z7 四处最大倍率地表样片](https://github.com/ryoumiyahayato/wwo/pull/171) |
| 11-17 | 已合并 | [#172 正式 Rust 游戏按视口接入近景地表材质](https://github.com/ryoumiyahayato/wwo/pull/172) |
| 11-17 | 已合并 | [#173 在正式 Rust 地图显示历史河岸调查](https://github.com/ryoumiyahayato/wwo/pull/173) |
| 11-17 | 已关闭 | [#174 归档 WWO 本机地貌开发源码（草稿）](https://github.com/ryoumiyahayato/wwo/pull/174) |
| 11-19 | 已合并 | [#175 接入全球 Z7 森林和山地实例渲染](https://github.com/ryoumiyahayato/wwo/pull/175) |
| 11-19 | 已合并 | [#176 Integrate Z6/Z7 surface materials and landscape cache](https://github.com/ryoumiyahayato/wwo/pull/176) |
| 11-19 | 已合并 | [#177 Fix local QPK transitions and city model scale](https://github.com/ryoumiyahayato/wwo/pull/177) |
| 11-19 | 已合并 | [#178 Fix canopy scale and follow available map detail](https://github.com/ryoumiyahayato/wwo/pull/178) |
| 11-19 | 已合并 | [#179 恢复分层林冠与非周期草地材质](https://github.com/ryoumiyahayato/wwo/pull/179) |
| 11-19 | 已合并 | [#180 Repair global water coverage and render reference river centrelines](https://github.com/ryoumiyahayato/wwo/pull/180) |
| 11-20 | 已合并 | [#181 Stabilize urban fringes and local map streaming](https://github.com/ryoumiyahayato/wwo/pull/181) |
| 11-20 | 已合并 | [#182 Stream world water boundaries and cover Z6/Z7 ground](https://github.com/ryoumiyahayato/wwo/pull/182) |
| 11-20 | 已合并 | [#183 稳定全球水域页接替并修复裁剪错误](https://github.com/ryoumiyahayato/wwo/pull/183) |
| 11-20 | 已合并 | [#184 Correct the Norway water pages and refine river rendering](https://github.com/ryoumiyahayato/wwo/pull/184) |
| 11-20 | 已合并 | [#185 将旧 Godot 工程移出 Rust 主线](https://github.com/ryoumiyahayato/wwo/pull/185) |
| 11-20 | 已合并 | [#186 Replace WWO surface textures with reproducible procedural art](https://github.com/ryoumiyahayato/wwo/pull/186) |
| 11-20 | 已合并 | [#187 核查全球水域页并补齐嵌套池塘](https://github.com/ryoumiyahayato/wwo/pull/187) |
| 11-21 | 已合并 | [#189 接入 Rust 原生人生序章与人物机制](https://github.com/ryoumiyahayato/wwo/pull/189) |
| 11-21 | 已合并 | [#190 Rust 交通基础第一阶段：路线查询与蒸汽时代模型](https://github.com/ryoumiyahayato/wwo/pull/190) |
| 11-21 | 已合并 | [#191 Render cultivated fields from existing world cover and surveys](https://github.com/ryoumiyahayato/wwo/pull/191) |
| 11-21 | 已合并 | [#192 Rust 正式世界人口、生计与旅行](https://github.com/ryoumiyahayato/wwo/pull/192) |
| 11-21 | 已合并 | [#193 Rust 正式世界交通：旅行、通勤、实物货运与地图](https://github.com/ryoumiyahayato/wwo/pull/193) |
| 11-21 | 已合并 | [#194 从现有军事方格进入 Rust 装甲陆战](https://github.com/ryoumiyahayato/wwo/pull/194) |
| 11-21 | 已合并 | [#195 正式 Rust 地图按地区生成农田并平滑切换 QDT](https://github.com/ryoumiyahayato/wwo/pull/195) |
| 11-21 | 已合并 | [#196 1900 全球历史人口资料、地域核对与正式开局接入](https://github.com/ryoumiyahayato/wwo/pull/196) |
| 11-21 | 已合并 | [#197 接入 1900 年正式世界的全球交通、客货运力和人口流动](https://github.com/ryoumiyahayato/wwo/pull/197) |
| 11-21 | 已合并 | [#198 接入按城市登记的组织、企业经营、岗位介绍与商业往来](https://github.com/ryoumiyahayato/wwo/pull/198) |
| 11-21 | 已合并 | [#199 统一正式世界与装甲陆战时钟，保留多场战果](https://github.com/ryoumiyahayato/wwo/pull/199) |
| 11-21 | 已合并 | [#200 校正组织配置中的城市登记条件说明](https://github.com/ryoumiyahayato/wwo/pull/200) |
| 11-21 | 已合并 | [#201 归档 #197 正式游戏实测、最终地图页表与远端恢复](https://github.com/ryoumiyahayato/wwo/pull/201) |
| 11-21 | 已合并 | [#202 修正陆战单次开火、农田近景与塞纳屏缘](https://github.com/ryoumiyahayato/wwo/pull/202) |
| 11-21 | 已合并 | [#203 接入 1900 年人口账、年龄结构与生理需求参考](https://github.com/ryoumiyahayato/wwo/pull/203) |
| 11-21 | 已合并 | [#204 Integrate regional age structure and household needs into the 1900 Rust opening](https://github.com/ryoumiyahayato/wwo/pull/204) |
| 11-21 | 已合并 | [#205 Integrate formal transport across the four strategic map modes](https://github.com/ryoumiyahayato/wwo/pull/205) |
| 11-21 | 已合并 | [#206 Integrate 1900 population geography, Welsh cohorts and native needs queries](https://github.com/ryoumiyahayato/wwo/pull/206) |
| 11-21 | 已合并 | [#207 Use real-time world pacing for land battles and disable friendly fire](https://github.com/ryoumiyahayato/wwo/pull/207) |
| 11-21 | 已合并 | [#208 Connect historical population and subsistence to formal market settlement](https://github.com/ryoumiyahayato/wwo/pull/208) |
| 11-21 | 已合并 | [#209 Cross-check global map geography and runtime transitions](https://github.com/ryoumiyahayato/wwo/pull/209) |
| 11-21 | 已合并 | [#210 正式军事地图显示法国第157步兵团开局驻地](https://github.com/ryoumiyahayato/wwo/pull/210) |
| 11-21 | 已合并 | [#211 Integrate 1900 population coverage and subsistence v6](https://github.com/ryoumiyahayato/wwo/pull/211) |
| 11-21 | 已合并 | [#212 Correct confirmed glacier and island water geometry](https://github.com/ryoumiyahayato/wwo/pull/212) |
| 11-21 | 已合并 | [#213 Expand the official 1900 population opening and age coverage](https://github.com/ryoumiyahayato/wwo/pull/213) |
| 11-21 | 已关闭 | [#214 统一正式地图运输和动态市场地点，修正海运表示](https://github.com/ryoumiyahayato/wwo/pull/214) |
| 11-21 | 已关闭 | [#215 加密全球水文复查并减少地貌加载回退](https://github.com/ryoumiyahayato/wwo/pull/215) |
| 11-21 | 已合并 | [#216 Integrate the formal Rust world and refine near terrain and water](https://github.com/ryoumiyahayato/wwo/pull/216) |
| 11-21 | 已合并 | [#217 Expand historical population coverage for v11](https://github.com/ryoumiyahayato/wwo/pull/217) |
| 11-21 | 已合并 | [#218 Admit the Dutch census and Indian occupational data in POP v12](https://github.com/ryoumiyahayato/wwo/pull/218) |
| 11-21 | 已合并 | [#219 Admit French districts and historical census groups into POP v13](https://github.com/ryoumiyahayato/wwo/pull/219) |
| 11-21 | 已合并 | [#220 Add princely-state and provincial census population to the 1900 opening](https://github.com/ryoumiyahayato/wwo/pull/220) |
| 11-21 | 已合并 | [#221 Allocate Russian districts and Indian age cohorts in 1900 POP v15](https://github.com/ryoumiyahayato/wwo/pull/221) |
| 11-21 | 已合并 | [#222 Load Austrian and Prussian 1900 population structures](https://github.com/ryoumiyahayato/wwo/pull/222) |
| 11-21 | 已合并 | [#223 预加载陆战地貌并改善高纬地图渲染](https://github.com/ryoumiyahayato/wwo/pull/223) |
| 11-21 | 已合并 | [#224 Reconcile French districts and assign British occupation counts](https://github.com/ryoumiyahayato/wwo/pull/224) |
| 11-22 | 已合并 | [#225 Integrate Hungarian Crown census populations into the 1900 opening](https://github.com/ryoumiyahayato/wwo/pull/225) |
| 11-22 | 已合并 | [#226 Integrate Qing prefectural populations and local census structures (POP v19)](https://github.com/ryoumiyahayato/wwo/pull/226) |
| 11-22 | 已合并 | [#227 Assign regional Egyptian and European census population in opening v20](https://github.com/ryoumiyahayato/wwo/pull/227) |
| 11-22 | 已合并 | [#228 Assign Italian and Mexican age structure and Taiwan districts in v21](https://github.com/ryoumiyahayato/wwo/pull/228) |
| 11-22 | 已合并 | [#229 Assign Italian and Indian local population and Canadian ancestry](https://github.com/ryoumiyahayato/wwo/pull/229) |
| 11-22 | 已合并 | [#230 Assign Brazilian state ages, Italian settlement, and Mysore sex counts](https://github.com/ryoumiyahayato/wwo/pull/230) |
| 11-22 | 已合并 | [#231 Populate Oudh districts and 1900 census attributes](https://github.com/ryoumiyahayato/wwo/pull/231) |
| 11-22 | 已合并 | [#232 将西班牙、比利时、法尤姆与巴西普查接入人口开局 v25](https://github.com/ryoumiyahayato/wwo/pull/232) |
| 11-22 | 已合并 | [#233 Allocate 1900 population to Portuguese districts and Agra counties](https://github.com/ryoumiyahayato/wwo/pull/233) |
| 11-22 | 已合并 | [#234 Integrate Bengal districts and regional POP distributions (v27)](https://github.com/ryoumiyahayato/wwo/pull/234) |
| 11-22 | 已合并 | [#235 Integrate Bombay districts, Taiwan age groups, and Bengal social census data](https://github.com/ryoumiyahayato/wwo/pull/235) |
| 11-22 | 已合并 | [#236 Extend 1900 population accounts for Sichuan and the Philippines](https://github.com/ryoumiyahayato/wwo/pull/236) |
| 11-22 | 已合并 | [#237 Model Australian and Argentine ages and expand Indian occupations](https://github.com/ryoumiyahayato/wwo/pull/237) |
| 11-22 | 已合并 | [#238 WWO 人口 v31 阿根廷地域与宗教、爪哇性别和印度职业](https://github.com/ryoumiyahayato/wwo/pull/238) |
| 11-22 | 已合并 | [#239 WWO 人口 v32 爪哇和阿根廷地方年龄及识字](https://github.com/ryoumiyahayato/wwo/pull/239) |
| 11-22 | 已合并 | [#240 复用 Rust 构建缓存并外置人口版本资料](https://github.com/ryoumiyahayato/wwo/pull/240) |
| 11-22 | 已合并 | [#241 修正 Lynn Ø 海陆几何与 Z5–Z7 缩放交接](https://github.com/ryoumiyahayato/wwo/pull/241) |
| 11-22 | 已合并 | [#242 WWO 人口 v33 爪哇、埃及和阿根廷及离线 F7](https://github.com/ryoumiyahayato/wwo/pull/242) |
| 11-22 | 已合并 | [#243 1900 年人口 v34：清代府州、埃及省级年龄、阿根廷职业](https://github.com/ryoumiyahayato/wwo/pull/243) |
| 11-22 | 已合并 | [#244 1900 年人口 v35：奥斯曼登记区与罗马尼亚人口结构](https://github.com/ryoumiyahayato/wwo/pull/244) |
| 11-22 | 已合并 | [#245 Publish 1900 population v36: Romanian counties and Egyptian literacy](https://github.com/ryoumiyahayato/wwo/pull/245) |
| 11-22 | 已合并 | [#246 Publish 1900 population v37: Beheira, Surigao, Romanian marriage and Prussian occupations](https://github.com/ryoumiyahayato/wwo/pull/246) |
| 11-22 | 已合并 | [#247 WWO 人口 v38 · 江西府州、爪哇年龄、法国职业和城乡](https://github.com/ryoumiyahayato/wwo/pull/247) |
| 11-22 | 已合并 | [#248 Publish v39 Java age returns and Bombay City census distributions](https://github.com/ryoumiyahayato/wwo/pull/248) |
| 11-22 | 已合并 | [#249 Publish v40 Japanese prefecture sex controls and Bombay religion detail](https://github.com/ryoumiyahayato/wwo/pull/249) |
| 11-22 | 已合并 | [#250 Population v41 assigns Berar districts, Sind religions, and Tottori ages](https://github.com/ryoumiyahayato/wwo/pull/250) |
| 11-22 | 已合并 | [#251 保留热 Cargo 缓存并记录正常构建写入量](https://github.com/ryoumiyahayato/wwo/pull/251) |
| 11-24 | 已合并 | [#252 接通历史地域的正式市场并记录 Rust 整合基线](https://github.com/ryoumiyahayato/wwo/pull/252) |
| 11-24 | 已合并 | [#254 缓解山地景观实例入场跳变](https://github.com/ryoumiyahayato/wwo/pull/254) |
| 11-24 | 已合并 | [#255 收敛 Rust 正式世界推进、运输报价与结算](https://github.com/ryoumiyahayato/wwo/pull/255) |
| 11-24 | 已合并 | [#256 Open population inspection locally and clarify payday](https://github.com/ryoumiyahayato/wwo/pull/256) |
| 11-24 | 已合并 | [#257 Restore formal map markers and close-range rendering](https://github.com/ryoumiyahayato/wwo/pull/257) |
| 11-24 | 已合并 | [#258 Expand formal population foundation to v42](https://github.com/ryoumiyahayato/wwo/pull/258) |
| 11-25 | 已合并 | [#260 Connect historical opening places and redesign the native prologue](https://github.com/ryoumiyahayato/wwo/pull/260) |
| 11-25 | 已合并 | [#261 恢复近景地图细节并完善历史首页、开局和表盘](https://github.com/ryoumiyahayato/wwo/pull/261) |
| 11-25 | 已合并 | [#262 Expand v44 population accounts, demand and workforce](https://github.com/ryoumiyahayato/wwo/pull/262) |
| 11-25 | 已合并 | [#263 拆分原生宿主与正式世界开局装配](https://github.com/ryoumiyahayato/wwo/pull/263) |
| 11-25 | 已合并 | [#264 Add historical resource geography to the economic map](https://github.com/ryoumiyahayato/wwo/pull/264) |
| 11-25 | 已合并 | [#265 Add dated MRDS mineral locations to the resource map](https://github.com/ryoumiyahayato/wwo/pull/265) |
| 11-25 | 已合并 | [#266 Render historic London density and align administrative selection](https://github.com/ryoumiyahayato/wwo/pull/266) |
| 11-25 | 已合并 | [#267 Add global HYDE historical agriculture map](https://github.com/ryoumiyahayato/wwo/pull/267) |
| 11-25 | 已合并 | [#268 Display GAEZ crop suitability in the economy map](https://github.com/ryoumiyahayato/wwo/pull/268) |
| 11-25 | 已合并 | [#269 Render historic Paris built-up areas and surveyed roads](https://github.com/ryoumiyahayato/wwo/pull/269) |
| 11-25 | 已合并 | [#270 Show dated London roads and Thames crossings](https://github.com/ryoumiyahayato/wwo/pull/270) |
| 11-25 | 已合并 | [#271 docs: add task fidelity and disclosure rules](https://github.com/ryoumiyahayato/wwo/pull/271) |
| 11-25 | 已合并 | [#272 修正面板关闭叉号和飘动国旗残线](https://github.com/ryoumiyahayato/wwo/pull/272) |
| 11-25 | 已合并 | [#273 更新 WWO 仓库首页与游戏实机图](https://github.com/ryoumiyahayato/wwo/pull/273) |
| 11-25 | 已合并 | [#274 清理主线的旧 Godot 文档与更新日志](https://github.com/ryoumiyahayato/wwo/pull/274) |
| 11-25 | 已合并 | [#275 重建伦敦和巴黎城市地图，统一 Windows 游戏运行环境](https://github.com/ryoumiyahayato/wwo/pull/275) |
| 11-25 | 已合并 | [#276 增强巴黎和伦敦的中尺度街区表现](https://github.com/ryoumiyahayato/wwo/pull/276) |
| 11-25 | 已合并 | [#277 统一正式地图标识与政治地图地点索引](https://github.com/ryoumiyahayato/wwo/pull/277) |
| 11-25 | 已合并 | [#278 Keep strategic map zoom and base terrain continuous](https://github.com/ryoumiyahayato/wwo/pull/278) |
| 11-25 | 已合并 | [#279 Use WWO map materials, city meshes, and shared map drawers](https://github.com/ryoumiyahayato/wwo/pull/279) |
| 11-25 | 已合并 | [#280 Reduce city zoom frame time with persistent GPU instances](https://github.com/ryoumiyahayato/wwo/pull/280) |
| 11-25 | 已合并 | [#281 Expose existing city geometry for local scene authoring](https://github.com/ryoumiyahayato/wwo/pull/281) |
| 11-25 | 已合并 | [#282 Nest political place filters and move map search next to the dial](https://github.com/ryoumiyahayato/wwo/pull/282) |
| 11-25 | 已合并 | [#283 Unify terrain and city materials across zoom levels](https://github.com/ryoumiyahayato/wwo/pull/283) |
| 11-25 | 已合并 | [#284 Reconstruct regional land cover for the strategic map](https://github.com/ryoumiyahayato/wwo/pull/284) |
| 11-26 | 已合并 | [#285 Add layered woodland geometry and streamline cover decoding](https://github.com/ryoumiyahayato/wwo/pull/285) |
| 11-26 | 已合并 | [#286 Render Paris and London historic park landscapes](https://github.com/ryoumiyahayato/wwo/pull/286) |
| 11-26 | 已合并 | [#287 Reconstruct Paris fringe settlements along historical streets](https://github.com/ryoumiyahayato/wwo/pull/287) |
| 11-26 | 已合并 | [#288 Place location filters under their map modes](https://github.com/ryoumiyahayato/wwo/pull/288) |
| 11-26 | 已合并 | [#289 Stream an external regional land-cover pack](https://github.com/ryoumiyahayato/wwo/pull/289) |
| 11-26 | 已合并 | [#290 Build Beijing palace landscape and catalogue 1900 capitals](https://github.com/ryoumiyahayato/wwo/pull/290) |
| 11-26 | 已合并 | [#291 Resolve historical ground coverage in Paris and London](https://github.com/ryoumiyahayato/wwo/pull/291) |
| 11-26 | 已合并 | [#292 Rebuild rural holdings around terrain and land cover](https://github.com/ryoumiyahayato/wwo/pull/292) |
| 11-26 | 已合并 | [#293 Archive requested main Windows builds without publishing them](https://github.com/ryoumiyahayato/wwo/pull/293) |
| 11-26 | 已合并 | [#294 Unify historical road rendering across map scales](https://github.com/ryoumiyahayato/wwo/pull/294) |
| 11-26 | 已合并 | [#295 Unify woodland and rural landscape transitions](https://github.com/ryoumiyahayato/wwo/pull/295) |
| 11-27 | 已合并 | [#302 Restore the surveyed shore of Lac de Chalain](https://github.com/ryoumiyahayato/wwo/pull/302) |
| 11-27 | 已合并 | [#303 第五批交付：1900 年全球城市景观名录](https://github.com/ryoumiyahayato/wwo/pull/303) |
| 11-27 | 开放 | [#304 第六批城市资源与有界加载（未完成、不可合并）](https://github.com/ryoumiyahayato/wwo/pull/304) |
| 11-28 | 已合并 | [#310 Restore the opening prologue button label](https://github.com/ryoumiyahayato/wwo/pull/310) |
| 11-28 | 已合并 | [#311 Add opening transition controls](https://github.com/ryoumiyahayato/wwo/pull/311) |
| 11-28 | 已合并 | [#317 平滑 Z7 雪冰材质边缘](https://github.com/ryoumiyahayato/wwo/pull/317) |
| 11-28 | 已合并 | [#318 落实 QWG 水陆边界与五组施工规则](https://github.com/ryoumiyahayato/wwo/pull/318) |
| 11-28 | 已合并 | [#319 减少专题地图的普通建筑与植被绘制](https://github.com/ryoumiyahayato/wwo/pull/319) |
| 11-28 | 已合并 | [#320 近景水陆分类改用全球 QWG](https://github.com/ryoumiyahayato/wwo/pull/320) |
| 11-28 | 已关闭 | [#321 Generate six pilot city areas from QWG and QPK](https://github.com/ryoumiyahayato/wwo/pull/321) |
| 11-28 | 已关闭 | [#322 Add global military grid bands and subdivisions](https://github.com/ryoumiyahayato/wwo/pull/322) |
| 11-28 | 已合并 | [#323 Keep QWG and primary roads in thematic city views](https://github.com/ryoumiyahayato/wwo/pull/323) |
| 11-28 | 已合并 | [#324 第六批全球地图与程序城市整合（#297）](https://github.com/ryoumiyahayato/wwo/pull/324) |
| 11-29 | 已合并 | [#325 第七批：生成并入库 38 城（#298）](https://github.com/ryoumiyahayato/wwo/pull/325) |
| 11-29 | 已合并 | [#326 docs: 固化 WWO 执行总纲](https://github.com/ryoumiyahayato/wwo/pull/326) |
| 11-29 | 已合并 | [#327 第八批：生成并入库 99 城（#299）](https://github.com/ryoumiyahayato/wwo/pull/327) |
| 11-29 | 已合并 | [#328 扩充 300 城区域建筑 Kit 与九处 1900 年地标](https://github.com/ryoumiyahayato/wwo/pull/328) |
| 11-29 | 已合并 | [#329 第九批：生成并入库 163 城（#300）](https://github.com/ryoumiyahayato/wwo/pull/329) |
| 11-29 | 已合并 | [#330 平滑全球河海岸线并改善近景水面质感](https://github.com/ryoumiyahayato/wwo/pull/330) |
| 11-29 | 已合并 | [#331 第十批：接通正式商品报价、货运筛选与地图格网](https://github.com/ryoumiyahayato/wwo/pull/331) |
| 11-29 | 已合并 | [#332 #316：接通政区实控与城市地块战损事件](https://github.com/ryoumiyahayato/wwo/pull/332) |
| 11-29 | 已合并 | [#333 接通组织实控与企业地块工程记录（#313）](https://github.com/ryoumiyahayato/wwo/pull/333) |
| 11-29 | 已合并 | [#334 Connect formal character appointments and work travel](https://github.com/ryoumiyahayato/wwo/pull/334) |
| 11-29 | 已合并 | [#335 接通全球政区人口、中心市场和物价](https://github.com/ryoumiyahayato/wwo/pull/335) |
| 11-29 | 已合并 | [#336 按开局交通网补齐 45 城民用交通接入](https://github.com/ryoumiyahayato/wwo/pull/336) |
| 11-29 | 已合并 | [#337 正式世界科技系统与 1900–1915 年科技开局](https://github.com/ryoumiyahayato/wwo/pull/337) |
| 11-29 | 已合并 | [#338 历史事件与活动引擎及 1900–1905 年全球事件](https://github.com/ryoumiyahayato/wwo/pull/338) |
| 11-29 | 已合并 | [#339 地图联调：正式路网货流、政区市场与动态预留地块](https://github.com/ryoumiyahayato/wwo/pull/339) |
| 11-29 | 已合并 | [#340 Add four-kind negotiation scale UI animation](https://github.com/ryoumiyahayato/wwo/pull/340) |
| 11-29 | 已合并 | [#341 组织外交与条约接入 1900 正式世界](https://github.com/ryoumiyahayato/wwo/pull/341) |
| 11-29 | 已合并 | [#342 正式世界：政府预算、企业停复工与战时自主决策](https://github.com/ryoumiyahayato/wwo/pull/342) |
| 11-29 | 已合并 | [#343 补齐全球玩法二级政区边界与市场拾取](https://github.com/ryoumiyahayato/wwo/pull/343) |
| 11-29 | 已合并 | [#344 接入二级政区市场归属，修复主线财政调度编译](https://github.com/ryoumiyahayato/wwo/pull/344) |
| 11-29 | 已合并 | [#345 保留既有政区政治归属读取接口](https://github.com/ryoumiyahayato/wwo/pull/345) |
| 11-29 | 已合并 | [#346 扩写 1900–1914 年六洲历史事件与决策](https://github.com/ryoumiyahayato/wwo/pull/346) |
| 11-29 | 已合并 | [#347 扩充 1900–1925 年科技树至 88 项，配置 28 个开局政府](https://github.com/ryoumiyahayato/wwo/pull/347) |
| 11-29 | 已合并 | [#348 政府财政：税收与关税入账、国债及和约赔款](https://github.com/ryoumiyahayato/wwo/pull/348) |
| 11-29 | 已合并 | [#349 外交与筹码博弈二期：政府自主外交与差异化成交](https://github.com/ryoumiyahayato/wwo/pull/349) |
| 11-29 | 已合并 | [#350 战略军团征募、格网行军与 #316 战斗结算](https://github.com/ryoumiyahayato/wwo/pull/350) |
| 11-29 | 已合并 | [#351 保留个人主 HUD，接通任职开局、科研与外交](https://github.com/ryoumiyahayato/wwo/pull/351) |
| 11-29 | 已合并 | [#352 按中心市场价差生成跨洲海运与铁路货批](https://github.com/ryoumiyahayato/wwo/pull/352) |
| 11-29 | 已合并 | [#353 扩充 1900 年在任人物与历史企业，接入多成员政府和配方日结](https://github.com/ryoumiyahayato/wwo/pull/353) |
| 11-29 | 已合并 | [#354 外交军力比较接入战略编队实员](https://github.com/ryoumiyahayato/wwo/pull/354) |
| 11-29 | 已合并 | [#355 打散全球海陆材质平铺，柔化 Z5–Z6 地表过渡](https://github.com/ryoumiyahayato/wwo/pull/355) |
| 11-29 | 已合并 | [#356 扩充 1900 年六大洲历史奇观并避让原址](https://github.com/ryoumiyahayato/wwo/pull/356) |
| 11-29 | 已合并 | [#357 使双边谈判天平采用毛玻璃地图与可拖放条款](https://github.com/ryoumiyahayato/wwo/pull/357) |
| 11-29 | 已合并 | [#358 政体逐条修正、竞争政府与玩家意志继承](https://github.com/ryoumiyahayato/wwo/pull/358) |
| 11-29 | 已合并 | [#359 按实控政权连通国土统一政治视图旗面](https://github.com/ryoumiyahayato/wwo/pull/359) |
| 11-29 | 已合并 | [#360 军团补给线与交通、军事科技结算](https://github.com/ryoumiyahayato/wwo/pull/360) |
| 11-29 | 已合并 | [#361 接通地方劳动、节点库存与人口演进，修复拥堵货运排期](https://github.com/ryoumiyahayato/wwo/pull/361) |
| 11-29 | 开放 | [#362 WWO 1-A：53 国 + 南非共和国、159 位人物与 66 家实体企业扩容](https://github.com/ryoumiyahayato/wwo/pull/362) |
| 11-29 | 已合并 | [#363 接通政区资源、雇工生产与阶层消费](https://github.com/ryoumiyahayato/wwo/pull/363) |
| 11-29 | 已合并 | [#364 WWO 第1波 1-D：补全1900年53国外交关系网](https://github.com/ryoumiyahayato/wwo/pull/364) |
| 11-29 | 已合并 | [#365 WWO 第1波·1-E：补全53国科技开局，深化109项科技依赖](https://github.com/ryoumiyahayato/wwo/pull/365) |
| 11-29 | 开放 | [#366 WWO 任务 1-C-海运：扩充 1900 年正式远洋网络至 58 条服务](https://github.com/ryoumiyahayato/wwo/pull/366) |
| 11-29 | 已合并 | [#367 WWO Wave 1-B: expand 1900–1925 history to 300 branching events](https://github.com/ryoumiyahayato/wwo/pull/367) |
| 11-29 | 已合并 | [#368 汇总 WWO 开发沿革、实机截图与后续方向](https://github.com/ryoumiyahayato/wwo/pull/368) |

</details>

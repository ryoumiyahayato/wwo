# 军事技术逐项接入

按[研究资料](../../data/technology_foundation/research.json)中方向的 `domain = military` 取 101 项。原 22 项见[原目录](../../data/world_map/historical/tech_tree_1900.json)。其中 10 项未找到正式选题用途。增 79 项中，70 项进入付费目录，9 项只有资料。表中记录正式代码的条件和结果，未统计自然世界的实际发生次数。

## 读表

源码相对 [strategic-host/src](../../rust/strategic-host/src/)。A 指 `formal_army/`，M 指 `formal_army/motor/`，F 指 `formal_army/aviation/`，N 指 `formal_navy/`，V 指 `formal_technology_v2/`，X 指 `formal_technology_exchange/`。函数名可在对应文件内定位。

- 年份为最早开题年。斜线后列全部直接前置，未列即无。默认政府选题。**前**指从到年的实际用途倒推缺项。**无用途**指目录有定价，未找到正式选题或下游用途。**未登**指 `formal_tech_foundation.rs::Foundation::activate` 没有将资料加入 `SERVICE_TRIALS`。借用原项目工期不会提供原项目的技术或效果。
- `formal_tech.rs::government_routes / ranked_effects / missing_research / can_study` 按用途、年份、本组织已知和前置筛选。`commission_government_study / assign_research / pay_selected_study` 要求可用名额、权限和可支配资金。议程只排已有候选。**研**为付费到期后记入本组织。**开**为部分政府开局即知。见 `settle_research_day / technology_known_by`。
- **军习**为合格驻军领用、有当日实付弹药及相应装备或底盘保养记录。见 `X/service.rs::observe_service_issue`、`A/service_equipment.rs::service_observers`、`M/chassis.rs::chassis_drill_crew`。**车习**为实付车次接触炮兵后行军，或接触受训架桥队。见 `M/practice.rs::motor_contact / observe_motor_march / observe_motor_crew`。**海习**为实付补燃料、离港、观察、返航。见 `X/naval.rs::log_naval_station / log_coastal_search / log_submarine_contact / accept_naval_return`。三类均须到年、有前置、未付费在研，分隔五次才掌握。见 `formal_technology_v2.rs::dated_holder_learning`。
- 传播栏 **—** 表示未见正式跨组织掌握渠道。表内另写实物接触或报告交付，均不转授技术。`formal_technology_v2.rs::settle_technology_v2_contacts` 的通用接触日结只推进铁路。`formal_tech_institutes.rs::shared_topic` 的联合研究不含军题。开局、订购、观摩、接受指令均不计新掌握。
- 陆军选题见 `A/service_equipment.rs::service_research_subjects`。**驻**要求能驻守、无交战、今天或昨天有步兵补给。**散**再要求实领制式步枪的步兵、本方已掌握步枪、有效指挥和口粮联系、组织度与组织效率均至少 75%。**班**要求散、至少 8 步兵、8 份枪、2 份弹药。**组**要求散且有可用支援组。见 `A/field_defense.rs::field_trial_site / skirmishers / support_capacity`。
- 表内的**战斗**指 `A/field_defense.rs::field_defense` 把当日可用兵力、装备、补给和阵位送入 `land_battle.rs::FieldDefense::burst / support_delta / cover` 和 `formal_tactical_2d.rs::volley / exchange / step_turn`。支援组占用实领枪炮。同一组的近射、曲射、校射取适用值，不能重复相加。
- **车厂**须有实交底盘、厂址和合格乘员。车型改装另付钢料、工时、燃油。按实车状态和剩余出动次数使用。见 `M/chassis.rs::accept_chassis`、`M/tank.rs::tank_kit / checked_sorties / record_tank_use`、`M/variants.rs::TankModel::subject`。**船厂**指本国船坞与海运需求。水面舰须另核授权、在港、空坞、材料、经费、完工。见 `N/destroyers.rs::naval_research_subjects / surface_quote`。
- **航班**指对应军航作业有合格场站、工班和报价。采用另核授权、排班、有效付款、机材、油料和任务条件。见 `A/aviation.rs::air_jobs`、`F/ledger.rs::reserve_air_watches / settle_air_watches / pay_air_watch`。直管政府可自主排既有航测、配套教练机改装与检修。遵守停研、和平期限制和次日撤单。手令优先。战术出击仍须命令。水上侦察机的客运前置仍依赖玩家实际申请。

## 原有 22 项

| 技术 ID | 中文 | 来源 | 正式可研究及条件 | 掌握 | 传播 | 采用条件及实际效果 | 依赖或缺口 |
|---|---|---|---|---|---|---|---|
| `field_telegraph` | 军用有线电报 | 原 | 1900/民用电报，散或连续防线需求，也可作前置 | 开、研 | — | 合格步兵可散开，驻守火力组能连线 | `A/field_defense.rs::field_defense`，未见电报独立缩短传令 |
| `field_hospital` | 野战医院与伤员收治 | 原 | 1900，驻军有医院工单报价，或前·分级救护 | 开、研 | — | 付料建站、装配、实训后六床收治，普通班最多归队 3 人 | `A/care/station.rs::field_station_subject / Work::cases / settle_post_duty` |
| `observation_balloon` | 系留观测气球 | 原 | 1900，无用途 | 开 | — | 未见气球升空和校射 | `A/field_defense.rs::field_defense` 的校射不读气球 |
| `triangulation_mapping` | 军用三角测绘 | 原 | 1900，政府常备候选 | 开、研 | — | 电话、速射炮、观测齐备后校射。另与机床等约束矿勘 | `A/field_defense.rs::field_defense`、`formal_bootstrap/minerals.rs::dispatch_mineral_survey_as`，无通用行军纠偏 |
| `hospital_ships` | 海上医院船 | 原 | 1900/野战医院，无用途 | 开 | — | 未见舰上收治 | 缺医院船床位和伤员交接。陆军医院不含船舶 |
| `field_telephone` | 军用有线电话 | 原 | 1900/军用电报、民用电话，前·炮兵校射或交换台 | 开、研 | — | 驻止支援组须有电话才接受校射 | `A/field_defense.rs::field_defense`，未见独立请求往返计时 |
| `military_nursing` | 常设军队护理队 | 原 | 1901/野战医院，护理课或前·分级救护 | 研 | — | 建护理学堂、训练组队，伤员至少 4 人时开护理班，最多归队 6 人 | `A/care/station.rs::field_station_subject / Work::cases / settle_post_duty` |
| `naval_wireless` | 海军舰岸无线电报 | 原 | 1903/军用电报，前·护航、远洋潜艇或野战无线电 | 研 | — | 与远洋潜艇一并核验订造资格 | `N/submarines.rs::boat_offer`，未见舰岸改令 |
| `military_aviation` | 军用飞机与飞行员训练 | 原 | 1909/动力飞行，场站完成第二次试飞或前·军航 | 研 | — | 实付建训练队，带飞返场后可承担后续军航 | `V/aviation/orders.rs::flight_topic`、`V/aviation/flights.rs::sortie`、`V/aviation/service.rs::military_airfields` |
| `motor_ambulance` | 汽车救护车队 | 原 | 1914/野战医院、内燃机，无用途 | 无 | — | 未见道路接运伤员 | `A/care.rs::settle_rear` 不调救护汽车 |
| `mobile_radiology` | 流动放射诊断车 | 原 | 1914/野战医院、发电机，无用途 | 无 | — | 未见现场诊断 | 缺设备调度、诊断需求及转运位结算 |
| `ambulance_trains` | 铁路伤员后送 | 原 | 1914/蒸汽铁路、野战医院，无用途 | 无 | — | 未见伤员乘车和转床 | `A/composition.rs::reinforcement_order` 运补兵。借用工期不接运伤员 |
| `steel_helmet` | 制式钢盔 | 原 | 1915/炼铁，无用途 | 无 | — | 未见领盔和对应伤害减免 | `A/rearm.rs::rearm_present_group` 无钢盔配发。步枪等只借工期 |
| `aerial_survey_photography` | 航空摄影测图 | 原 | 1915/三角测绘、军用飞机，两次有效交图相隔至少 4 天 | 研 | — | 实拍、冲印、绘图、核图后可读水陆格网 | `F/survey.rs::photo_study_record / photo_rows`，未见道路改写或行军效果 |
| `fracture_splints` | 伤员转运骨折固定 | 原 | 1915/野战医院，医院可报样架或夹板工单 | 研 | — | 制夹板、占床、付往返工时，501 至 4500 米转运一人归队 | `A/care/station.rs::field_station_subject / Work::cases / settle_post_duty`，未分骨折恶化率 |
| `service_weather` | 军用气象观测勤务 | 原 | 1917/军用电报，无用途 | 无 | — | 未见部队按预报改期 | 既有天气限制不读取此技术 |
| `military_switchboards` | 军用交换台与接线勤务 | 原 | 1918/军用电话，已能航空侦察，有接线作业 | 研 | 多队收报 | 装台、接通 2 至 16 支部队，符合现场条件者可获同次侦察预警 | `F/circuit.rs::board_study / live_patches`、`F/sortie.rs::air_notice`。未见排队耗时模型 |
| `military_rehabilitation` | 军医院伤后功能康复 | 原 | 1918/常设护理队，医院能报价康复工单 | 研 | — | 装康复室、训练人员，后送伤员占床，单班最多归队 3 人 | `A/care/station.rs::field_station_subject / Work::cases / settle_post_duty` |
| `aircrew_parachutes` | 飞行员背负式救生伞 | 原 | 1919/军用飞机，无用途 | 无 | — | 未见机组配伞与生还结算 | 战机损伤记录未接人员跳伞 |
| `aviation_medicine` | 航空军医与飞行体检 | 原 | 1921/军用飞机、野战医院，无用途 | 无 | — | 未见体检筛选机组 | 航空医疗后送也无选题用途 |
| `air_medical_transport` | 航空医疗后送 | 原 | 1923/航空军医、汽车救护，无用途 | 无 | — | 未见伤员登机和目的地接收 | 两前置均无用途。缺载位与床位对接 |
| `naval_echo_survey` | 海军水道回声测深 | 原 | 1925/船用陀螺罗盘、三极管，前·主动声呐 | 研 | — | 与驱逐舰和主动声呐共同限制装机 | `N/sonar.rs::sonar_offer / fit_sonar`，未见测深改航 |

## 新增 79 项

| 技术 ID | 中文 | 来源 | 正式可研究及条件 | 掌握 | 传播 | 采用条件及实际效果 | 依赖或缺口 |
|---|---|---|---|---|---|---|---|
| `service_rifles` | 制式步枪 | 增 | 1900/机床，有实领制式枪的人员 | 研、军习·持枪步兵 | 领枪不授技 | 实领比例、训练、当日弹药和维护共同决定基础火力 | `A/service_equipment.rs::service_firepower_bp`。兵工厂另核 `formal_technology_v2.rs::arsenal_pattern_eligible` |
| `heavy_machine_guns` | 重机枪 | 增 | 1900/制式步枪，组 | 研 | — | 驻防支援组对开阔目标提供直射 | 战斗 `support_delta`，占用组内实领枪炮 |
| `light_machine_guns` | 轻机枪 | 增 | 1915/制式步枪，班 | 研 | — | 新领枪分配到班，移动且近距或目标在开阔地时支援 | `A/sections.rs::designate_sections`、战斗 `burst` |
| `submachine_guns` | 冲锋枪 | 增 | 1918/制式步枪，班 | 研 | — | 实际分配后，对城镇近距目标射击 | `A/sections.rs::designate_sections`、战斗 `burst` |
| `semi_automatic_rifles` | 半自动步枪 | 增 | 1936/制式步枪、硬质合金刀具，班 | 研 | — | 有替换余量和新枪，换装后可向非全装甲目标速射 | `A/rifles.rs::issue_rapid / rapid_strength`、战斗 `burst` |
| `assault_rifles` | 突击步枪 | 增 | 1944/轻机枪、半自动步枪，班 | 研 | — | 实领突击枪和专用弹包，移动或近距突击消耗弹包 | `A/assault.rs::issue_assault / spend_assault_packet`、战斗 `burst` |
| `quick_firing_field_guns` | 速射野炮 | 增 | 1900/机床、公制、砂轮，有实领完整炮组 | 研、军习·炮组 | 领炮不授技 | 炮手、机械及钢料配齐，按训练和保障折算火力 | `A/sections.rs::issued_field_sets`、`A/service_equipment.rs::service_firepower_bp` |
| `heavy_howitzers` | 重型榴弹炮 | 增 | 1905/速射野炮，散、4 套炮、2 份弹药及已备阵位 | 研 | — | 新配两套炮组成重炮，满两日可从固定阵位射击敌方工事 | `A/sections.rs::assign_heavy / deployed_heavy`、战斗 `burst` |
| `mortars` | 迫击炮 | 增 | 1915/速射野炮，组 | 研 | — | 驻止支援组对近距战壕或非开阔目标曲射 | 战斗 `support_delta`，与直射争用同组 |
| `artillery_spotting` | 炮兵观测校射 | 增 | 1917/速射野炮、三角测绘、军用电话，组 | 研 | — | 支援组驻止，按目标观测新鲜度修正炮火 | 战斗 `support_delta`、`land_battle.rs::step` |
| `motorized_artillery` | 牵引炮兵 | 增 | 1935/速射野炮、卡车，车队与实领炮兵间有牵引路线 | 研、车习·炮兵 | — | 预留车辆、司机、燃料，按炮组数增加可行军距离 | `M/tow.rs::tow_study_site / finish_tow`，遇敌停用 |
| `self_propelled_artillery` | 自行火炮 | 增 | 1941/牵引炮兵、中型坦克，车厂、轧板、可试车和挂炮 | 研 | — | 占一套炮和炮手，支援远处步兵或近距工事 | `M/medium.rs::medium_study_site`、`M/tank.rs::mount_ready`、战斗 `burst` |
| `rocket_artillery` | 火箭炮兵 | 增 | 1942/牵引炮兵，车队能报发射组工单 | 研 | — | 付费运架和弹药，原地部署后集中射击一次，需再补充 | `M/rockets.rs::rocket_study_site / launcher_ready / spend_rocket` |
| `armoured_cars` | 装甲汽车 | 增 | 1904/内燃机、合金钢，有效侦察车报价 | 研 | — | 实造、派车、侦察和交报后，接敌部队得到预警 | `M/scout.rs::scout_study_site / dispatch_scouts / scout_notice` |
| `tracked_chassis` | 履带底盘 | 增 | 1910/内燃机、机床，农机厂有实时报价，政府须已收无争议底盘 | 研、军习·保养 | 厂交军，另作军习 | 装有农机设备的厂具备班产、钢料、工时和订单后可交付底盘 | `M/chassis.rs::chassis_study_site / chassis_quote / accept_chassis`，无直接战力 |
| `early_tanks` | 早期坦克 | 增 | 1916/履带底盘、合金钢、机床，车厂可组装 | 研、军习·六人车组保养 | 底盘到站后另练 | 实车、六人、燃料和出动余量齐备，对近距工事突击 | `M/tank.rs::tank_study_site / checked_sorties`、战斗 `burst` |
| `light_tanks` | 轻型坦克 | 增 | 1917/早期坦克，车厂有可用设计条件 | 研 | — | 轻型车在开阔地机动或远距出击，可边走边观测 | `M/variants.rs::tank_design_site`、战斗 `burst`、`formal_tactical_2d.rs::exchange` 的轻车损失 |
| `infantry_tanks` | 步兵坦克 | 增 | 1930/早期坦克，车厂有可用设计条件 | 研 | — | 伴随步兵接近阵地，近距掩护和对壕攻击 | `M/variants.rs::tank_design_site`、战斗 `burst`、`formal_tactical_2d.rs::volley` |
| `medium_tanks` | 中型坦克 | 增 | 1935/轻型坦克、连续轧板，车厂、钢板和可用试车线路 | 研 | — | 通过整车路试，距有效线路端点 1.5 公里内可机动直射 | `M/medium.rs::medium_study_site / settle_medium / medium_approach`，粗糙地形限制 |
| `heavy_tanks` | 重型坦克 | 增 | 1939/早期坦克、连续轧板，已有平车采购且有重车路线 | 研 | — | 调防须运抵，停稳后近攻含步兵的工事 | `M/heavy.rs::heavy_tank_site`、战斗 `burst`，行军无该火力 |
| `armoured_personnel_carriers` | 装甲输送车 | 增 | 1940/履带底盘、卡车，车厂有输送车型适用队伍 | 研 | — | 接续先行坦克，按座位分批接运，实乘人员受护 | `M/carrier.rs::carrier_site / carried_now / group_passengers` |
| `universal_tanks` | 通用坦克 | 增 | 1945/中型坦克、精密磨床，车厂有中坦和可行改型路线 | 研 | — | 实付换型，按线路距离采用中坦机动或步兵伴随角色 | `M/universal.rs::universal_site / universal_role`，旧车不自动替换 |
| `armoured_vehicle_standards` | 装甲车辆标准化 | 增 | 1950/通用坦克、互换件标准，有装配记录、车间和配对车 | 研 | — | 统一轴座、制包、发运后，同规格车安装一包抵 60 千克钢，净省 6 工时 | `M/standard.rs::armour_parts_site / dispatch_parts / settle_parts / Fitting::hours` |
| `anti_tank_rifles` | 反坦克步枪 | 增 | 1918/制式步枪，班 | 研 | — | 实领后近距驻止对装甲射击，防护越强收益越小 | `A/sections.rs::designate_sections`、战斗 `burst`，未细分装甲厚度 |
| `anti_tank_guns` | 反坦克炮 | 增 | 1932/速射野炮，驻、有可用炮位、组织度至少 75%、牵引车能到 | 研 | — | 付牵引成本并部署，驻止对装甲目标射击 | `M/guns.rs::gun_study_site / deploy_guns`、战斗 `burst` |
| `tank_destroyers` | 坦克歼击车 | 增 | 1940/中型坦克、反坦克炮，车厂、轧板、挂炮和试车路线 | 研 | — | 实装另占一套炮和一名炮手，拦击装甲，粗糙地形须停 | `M/medium.rs::medium_study_site`、`M/tank.rs::mount_ready`、战斗 `burst` |
| `infantry_anti_tank_weapons` | 单兵反坦克装备 | 增 | 1943/反坦克步枪，班且有炮组 | 研 | — | 实配并占用炮组份额，近距驻止、有掩护或非开阔地时反装甲 | `A/sections.rs::designate_sections`、战斗 `burst` |
| `field_fortification` | 野战筑垒 | 增 | 1900，驻 | 研 | — | 受补给步兵留驻逐步备阵，按实备人数获得掩护，离开清除 | `A/field_defense.rs::close_field_post / leave_post`、战斗 `cover` |
| `bridging_engineers` | 架桥工兵 | 增 | 1908/三角测绘，有工兵站、器材及过河需求或集训条件 | 研 | — | 常规补兵路线不可用时核实桥队、物料和座位，分批订过河运力 | `A/bridging.rs::bridge_muster_site / book_bridge_batch` |
| `mechanized_engineers` | 机械化工兵 | 增 | 1938/架桥工兵、卡车，工兵有车辆和作业位置 | 研、车习·架桥队 | — | 实付司机、油料、物料，修复受损陆路一单位 | `M/engineers.rs::engineer_study_site / settle_motor_engineers`，勘察不修路 |
| `field_radio` | 野战无线电 | 增 | 1917/舰岸无线电、三极管，驻队有增益调试记录和电台报价 | 研 | 传令 | 付费装备、值班、有覆盖与收报班，静止部队接收行军目标 | `M/radio.rs::radio_topic / radio_record / receive_radio` |
| `vehicle_radio` | 车载电台 | 增 | 1933/野战无线电、装甲汽车，有背负机记录和装车报价 | 研 | 传令 | 同一车体、机组、电台和余油齐备，行军中改向并消耗出动次数 | `M/radio.rs::radio_topic / receive_radio` |
| `air_ground_radio` | 空地通信 | 增 | 1941/野战无线电、军用飞机，联络航班或改装、电台记录及联络课 | 研 | 传请求 | 指定基地有机和电台，地面请求 5 分钟到达，另计起飞准备 | `F/support.rs::support_study / Call::times / receive_support`，未出动无打击 |
| `aerial_reconnaissance` | 航空侦察 | 增 | 1911/军用飞机，可报价的巡察航班 | 研 | 部队收报 | 目视发现并交送，接敌且目标位置仍有效时帮助步兵预警展开 | `A/aviation.rs::air_watch_site`、`F/sortie.rs::observe_air_patrols / air_notice` |
| `aerial_photo_interpretation` | 航照判读 | 增 | 1938/航空摄影测图，两次有效交图相隔至少 4 天 | 研 | — | 实付判读班对照同幅公开兵力和工事增减，形成报告 | `F/survey.rs::photo_study_record / Plates::report / photo_rows`，未见改变作战决策 |
| `railway_mobilization` | 铁路动员 | 增 | 1900/蒸汽铁路、铁路标准时，有可调部队及铁路集结站 | 研 | — | 补兵另询全程铁路，按运价、到达时间选车，实际预订占座后到队 | `A/composition.rs::rail_muster_site / reinforcement_order / settle_troop_transits` |
| `motor_supply` | 汽车补给 | 增 | 1914/卡车，既有车队、合格厂报价或可组织补给的驻军 | 研 | 车辆交付 | 预留司机、车辆、燃料和货物，按实运量补给 | `A/motor.rs::motor_study_site / reserve_motor_drivers / dispatch_motor_load` |
| `armoured_recovery` | 装甲抢修 | 增 | 1935/早期坦克、汽车补给，有回收订单条件、车队课程或铁路回收条件 | 研 | — | 实派回收车或平车，按回运到站部件重量入账 | `M/recovery.rs::recovery_study_site / dispatch_recovery / settle_recovery`，重装另付 |
| `aerial_resupply` | 空中补给 | 增 | 1942/远程客机、军用飞机，未登 | 无 | — | 未接空运军需 | 远程客机未登。缺运输机载重、起点扣货和部队到货结算 |
| `mobile_fuel_depots` | 移动油料站 | 增 | 1944/汽车补给，至少两车且能安排前移或课程 | 研 | — | 另派油车和司机，给牵引或载人车交付返程油，油车本身另耗油 | `M/fuel.rs::mobile_fuel_site / reserve_relay / pay_relay` |
| `echeloned_casualty_care` | 分级救护 | 增 | 1916/野战医院、常设护理队，有救护站训练或后送报价 | 研 | — | 实付后送工时和物料，从后送队列归队 1 至 2 人 | `A/care.rs::rear_site / settle_rear`，未分独立伤情等级 |
| `field_blood_banks` | 战地血库 | 增 | 1937/离心式集中制冷、野战医院，未登 | 无 | — | 未接失血救治 | `A/care/station.rs::Work::cases` 未区分失血、时限及冷藏血库存取 |
| `infection_treatment` | 抗感染治疗 | 增 | 1944/药品批量生产、野战医院，未登 | 无 | — | 未接感染减员 | 药品批量生产未登。缺医院收药、按疗程耗药及感染结局 |
| `open_order_tactics` | 散兵战术 | 增 | 1905/制式步枪，散且有军用电报 | 研、军习·散兵 | — | 口粮和联络有效时按训练与预警展开，开阔地降低集中伤害 | `A/field_defense.rs::field_defense`、战斗 `cover` |
| `positional_defence` | 阵地防御 | 增 | 1915/野战筑垒、重机枪，散、军用电报和两组已备阵位 | 研 | — | 受掩护驻军连接至少两组，对开阔目标形成联防火力 | `A/field_defense.rs::prepared_teams`、战斗 `support_delta` |
| `infantry_artillery_coordination` | 步炮协同 | 增 | 1917/炮兵观测校射、散兵战术，组且有军用电报 | 研 | — | 步兵展开、支援组驻止，进攻且有全新观测时提高校射效果 | 战斗 `support_delta`，过期观测无同步收益 |
| `defence_in_depth` | 纵深防御 | 增 | 1925/阵地防御，散、军用电报及可留预备队 | 研 | — | 两组连防后从已备步兵中扣除组员，再留预备队参与接替 | `A/field_defense.rs::depth_reserve`、`land_battle.rs::unit_order` |
| `motorized_infantry` | 摩托化步兵 | 增 | 1932/卡车、汽车补给，车队和适乘步兵间有通路 | 研 | — | 司机、燃油和分批载位齐备，非接敌行军延长当日位移 | `M/tow.rs::ride_study_site / finish_tow`，不加步战火力 |
| `armoured_formations` | 装甲集群 | 增 | 1938/中型坦克、车载电台、汽车补给，有电台和相隔不超过 60 公里的两支可用车队 | 研 | — | 电台集结、同向推进到敌阵，扣两支部队参战车次和弹药，削减敌备阵位 | `M/group.rs::group_site / close_groups / record_breach` |
| `mechanized_combined_arms` | 机械化合成作战 | 增 | 1942/装甲输送车、装甲集群、步炮协同，集群另有炮和附近载兵车 | 研 | — | 同一目标、实乘步兵和炮兵到位后加强突破，卸载并扣出动和火力份额 | `M/group.rs::group_site / record_breach / group_spent` |
| `guerrilla_organization` | 游击战组织 | 增 | 1944/散兵战术、野战无线电，地方联络站可报价且有电台记录 | 研 | 地方联络 | 有效地方组织、纸张、值勤电台及兵力支持，按覆盖人数帮助预警展开 | `M/liaison.rs::liaison_site / liaison_coverage`、`A/field_defense.rs::field_defense` |
| `ocean_cruisers` | 远洋巡洋舰 | 增 | 1900/合金钢，船厂有远洋任务需求 | 研、海习·远海本方商船 | 观察船流 | 实舰在适用航线、战备和返航煤足，额外耗煤瞭望，单航次可规避一次损伤的八分之一 | `N/cruisers.rs::cruiser_demand / cruiser_evasion` |
| `dreadnoughts` | 无畏舰 | 增 | 1906/远洋巡洋舰、汽轮发电，空闲舰队停在具备主力舰条件的港口 | 研 | — | 大泊位造舰，购弹后对敌战列舰集中齐射，战备、舰况、弹数和伤害上限约束 | `N/dreadnoughts.rs::capital_study / capital_salvo` |
| `destroyers` | 驱逐舰 | 增 | 1910/船用陀螺罗盘，船厂 | 研、海习·护航舰出海 | — | 实付建造和交舰，补煤备勤后能参与护航和声呐任务 | `N/destroyers.rs::order_surface / deliver_destroyer`、`N/convoy.rs::escort_on_station` |
| `fast_battleships` | 快速战列舰 | 增 | 1922/无畏舰、船用陀螺罗盘，有主力舰训练或无畏舰试航记录 | 研 | — | 已试航无畏舰与同港支援舰另付物料联合高速航行，封航时同停 | `N/fast.rs::fast_study_record / fast_plan / advance_fast`，沿用原舰 |
| `standardized_escort_ships` | 批量护航舰 | 增 | 1942/分段造船、驱逐舰，已交双分段样舰且有护航记录或需求 | 研 | — | 复造另核原护航记录和船坞，用料付款后同坞交付两艘独立护航舰 | `N/serial_escorts.rs::series_record / review_series / deliver_series` |
| `coastal_submarines` | 近海潜艇 | 增 | 1900/压燃机，船厂 | 研、海习·近岸敌船 | 观察船流 | 实艇、燃料和开放水域，搜索窗口内遇敌商船且未被屏护才截运 | `N/submarines.rs::boat_offer / search_coast`、`N/track.rs::advance_coastal_clock` |
| `ocean_submarines` | 远洋潜艇 | 增 | 1914/近海潜艇、舰岸无线电，远洋航路需求 | 研、海习·近海潜艇接触商船 | 观察船流 | 实造远洋艇、往返路线和油料齐备，远海窗口遇敌船并突破屏护才截运 | `N/ocean.rs::ocean_demand / advance_expedition` |
| `convoy_escort` | 商船护航 | 增 | 1917/驱逐舰、舰岸无线电，在役驱逐舰或巡洋舰有需求 | 研、海习·驱逐舰遇本方商船 | 观察船流 | 舰队集结占船，实际会合且同段同区才计封锁掩护与反潜警戒 | `N/convoy.rs::assemble_convoy / convoy_cover / escort_on_station` |
| `active_sonar` | 主动声呐 | 增 | 1928/回声测深、驱逐舰，已知商船护航且有在役驱逐舰和需求 | 研、海习·护航遇潜艇 | 接触报告 | 实装试毕、航段正常且有额外煤，在目视警戒时段外也可阻止截运 | `N/sonar.rs::sonar_offer / fit_sonar / screen_submarine` |
| `maritime_anti_submarine_patrol` | 海空反潜 | 增 | 1943/商船护航、主动声呐、航空侦察，有反潜航班或海上课程 | 研 | 航机报护航舰 | 巡机与实艇、商船、护航舰时空重合，护航声呐耗煤提前接触 | `F/maritime.rs::sea_air_study / deliver_sea_signals`、`N/air_search.rs::signal_escort` |
| `floatplane_reconnaissance` | 水上侦察机 | 增 | 1914/航空侦察、水上飞机定期客运，有水面航道和可行航班 | 研 | 飞机投递舰报 | 建滑道、造机、装浮筒、训练后出动，在观测点发现目标并向舰队投报 | `F/float.rs::float_study / deliver_float_reports`、`N/surface_fix.rs::observe`，未见直接改伤害 |
| `aircraft_carriers` | 航空母舰 | 增 | 1922/远洋巡洋舰、军用飞机，已建航空学校，有大泊位、机场和在港舰队 | 研 | — | 完工提供甲板容量，实际调机到舰才有舰载机 | `N/carriers.rs::carrier_study / carrier_capacity`、`F/deck.rs::receive_deck_aircraft` |
| `carrier_aircrew_training` | 舰载机训练 | 增 | 1926/航空母舰，已有转场上舰记录及可行训练班 | 研 | — | 在舰机组实际执行甲板训练、试飞返舰，形成编队值勤资格 | `F/deck_training.rs::deck_training_site / training_jobs`、`F/deck_group.rs::naval_group_record`。训练本身不减损 |
| `carrier_task_groups` | 航母编队 | 增 | 1942/舰载机训练、驱逐舰、野战无线电，第三次甲板试飞返舰并可编组 | 研 | 舰载机报告 | 航母和警戒舰仍在编，报告匹配当面对手时一次规避损伤的十分之一，最多 100 点 | `F/deck_group.rs::naval_group_site / deck_reports / cover_loss` |
| `anti_aircraft_guns` | 高射炮 | 增 | 1914/速射野炮、军用飞机，航站可组织炮位作业 | 研 | — | 制炮、训练、备弹、设防，能见度允许时对覆盖内真正在飞的敌机射击，内圈可中止任务 | `F/battery.rs::flak_candidate / battery_jobs / engage_air_posts` |
| `air_warning_radar` | 对空雷达 | 增 | 1935/三极管、野战无线电，有雷达作业和操作员 | 研 | 预警报告 | 装站、校准、供电值勤，每 5 分钟扫实际在飞敌机并记警报 | `F/radar.rs::radar_study / sweep_airfields`，无待命机不拦截 |
| `air_defence_network` | 防空指挥网 | 增 | 1940/对空雷达、军用交换台、战斗机，同场雷达、交换台、战斗机及电话班可值勤 | 研 | 交换台接警 | 实警后 5 分钟接线，再 5 分钟起飞，须能在班内返航 | `F/network.rs::net_study / patch_alerts / wheels`，未飞保留储油 |
| `fighter_aircraft` | 战斗机 | 增 | 1915/军用飞机，有战斗机航班 | 研 | — | 造机训练、备油弹、实际在空且接敌，可拦截一次并按距离判损 | `F/fighter.rs::fighter_study / encounter_fighters` |
| `radar_directed_interception` | 雷达引导拦截 | 增 | 1944/防空指挥网、空地通信，有引导航班或合格记录与课程 | 研 | 连续回波 | 已接警且同一目标两次扫描有效、距拦截位不超 3 公里，可在部分低能见度条件下接敌 | `F/guidance.rs::vector_study / can_acquire`，洪灾仍阻断，沿用原交火 |
| `tactical_bombers` | 战术轰炸机 | 增 | 1914/军用飞机，有轰炸机航班 | 研 | — | 实造、训练、出动并抵达有效目标，未中止时扣敌军组织度 | `F/bomber.rs::bomber_study / strike_posts`，不直接扣兵员 |
| `long_range_bombers` | 远程轰炸机 | 增 | 1935/远程客机、战术轰炸机，未登 | 无 | — | 未接纵深运输设施攻击 | 远程客机未登。`F/bomber.rs::strike_posts` 只扣部队组织度，缺航程载荷与设施损伤 |
| `all_metal_fighters` | 全金属战斗机 | 增 | 1938/战斗机、金属机体，未登 | 无 | — | 未接金属战机换装 | 金属机体未登。`F/fighter.rs::encounter_fighters` 无新旧机体耐久差异 |
| `jet_fighters` | 喷气战斗机 | 增 | 1944/全金属战斗机、涡轮喷气发动机，未登 | 无 | — | 未接喷气拦截 | 两前置均未登。缺对应机型交付、速度、巡航耗油与维护 |
| `helicopter_evacuation` | 直升机救护 | 增 | 1948/航空医疗后送、军用飞机，未登 | 无 | — | 未接无跑道转运 | 航空医疗后送无用途。缺旋翼机、野外接人、载位和救护站交接 |
| `formation_escort` | 编队护航 | 增 | 1917/战斗机、战术轰炸机，可配对出动，或两机种均演练返航且有课程 | 研 | — | 同场两机同航，战斗机可替轰炸机挡一次追击，自身可受损 | `F/escort.rs::escort_study / escort_plan`、`F/fighter.rs::encounter_fighters` |
| `close_air_support` | 近距空中支援 | 增 | 1939/战术轰炸机、野战无线电，可近援，或电台和轰炸演练记录加课程 | 研 | 前沿请求 | 有前沿台、进攻部队已移动至目标附近且请求有效，命中扣敌组织度 | `F/close.rs::close_study / close_live`、`F/bomber.rs::strike_posts`，过时计划失效 |
| `long_range_escort` | 远程护航 | 增 | 1943/编队护航、远程客机，未登 | 无 | — | 未接分段护航 | 远程客机未登。`F/escort.rs::escort_plan` 只安排同程双机，缺航段覆盖和独立返航 |
| `jet_rotation` | 喷气机轮换 | 增 | 1950/喷气战斗机、防空指挥网，未登 | 无 | — | 未接跨基地轮值 | 喷气战斗机未登。`F/network.rs::network_jobs` 按单机场值班，缺跨场机组、飞机、燃料排班 |

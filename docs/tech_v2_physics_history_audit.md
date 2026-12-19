# 1900 科技底账：物化因果、史实与玩家文案审计

**结论：5 个必改问题组、8 个待核问题组。** 优先处理高炉试制的矿料、未登记的成果 ID、固定医院被登记为野战医院知识三件事。审计不会给模拟增加新生产能力，也没有修改一条开局授予。后台测试验证的是“能识别这些问题”，不是“目录已经修好了”。

基线：`49379362080e4e4721a40134a65d8d44f138042c`（`parts/v2-systems-bundle`）。与旧基线 `d79e8695` 逐 blob 对照，六个指定输入相同。仅审计本基线，不把并发分支的新增配方或文案算入现状。

|读了什么|范围 / 结果|
|---|---|
|试制|29 个不同项目，逐项核对材料/场地/工具/工种和定位；结论不是 29 张一级蓝图。|
|实体 PM|51 项，16 件设备、14 种载体、11 个机构、10 处设施。区分建造投入、日常运行投入、已完成外部服务和产出的**服务容量**。|
|桥接|88 行（31 项已有 PM、51 项拟接、6 项封存）+ 21 项前置；114 条依赖均有目标且采用年份不倒置。引用某 PM 不是仅凭一个前置就能启用整个 PM。|
|开局|对照政体注册表：53 个主权政体、19 个 dependency、1 个 colony、1 个 dominion。103 个主体、186 笔持有：183 份记忆、3 份纸本，23 种技术；逐项比对技术年代、证据键与归属。|
|里程碑及视图|17 个事实定义；检查试制标题、彗星标题、编年史标题与摘要，以及视图的字段投影。17 项均不因标题中出现某项技术就自动变成开局技术。|
|通过口径|后台定向测试 **11/11**；四类确定性台账检查（商品合法/定量为正、ID 唯一、采用年无倒置、开局授予无未来技术）通过。不等于 74 个政体都做过逐份原始档案鉴定。|

按**独立整改原因**计红/黄，不按出现次数凑数。下表前十项按修复优先级排；黄项需补证或落实边界后再放行，不能凭本报告直接改变经济参数。表中定位采用“文件短名 / 数组 / 业务 ID / 字段”（末尾附全量逐条索引）。物理规律与机制推断分开，参考链接只留后台。

## 先处理这十项

|优先级|定位 / 判定|证据、玩家影响和验收方法|
|---|---|---|
|1 **红 R1**|bridge / entries / `ironworks` / trial.materials|“近代高炉炼铁”列 `coke,limestone,pig_iron`，缺目录中已有的 `iron_ore`，反而要求先拿到产物生铁。不是说仓库里的既有钢厂不吃矿石；有问题的是将桥接试制清单当作新炼铁能力凭据。下一轮建试制改用真实矿料凭证；若做重熔，单独标清，不交付首次从矿到铁的成果。[世界钢铁协会：高炉原料](https://worldsteel.org/about-steel/raw-materials/)。|
|2 **红 R2**|prototype / projects / `timber_testing`；bridge 全 ID|这个项目有木材、试验架和验证周期，工艺本身成立；它既不是 88 个桥接 ID，也不是 21 个前置。试制完成时门面原样登记该 ID 和纸本，不能把它计作 83 张核心蓝图之一。给独立成果建明确命名空间/可消费映射，或列为目录外成果；不得硬改成某种无关农业科技。[美国林务局木材实验室](https://research.fs.usda.gov/fpl/about)支持 1910 年背景，不支持任意桥接 ID。|
|3 **红 R3**|opening / dated_evidence / `gov_kingdom_of_nepal:field_hospital:knowledge`|1889 年比尔医院的建院证据支持固定站点诊疗，不足以证明可迁移的野战医院组织知识。源记录自己限定“驻点收治”；加载后知识只留下 `technology_id`，转授时文字限定不随资格走。把普通医院服务作为地点能力，或取得独立档案再授予较宽的模板；保留原医院，不抹去本地医疗史。[医院自述](https://birhospital.gov.np/en/pages/background)。|
|4 **红 R4**|prototype / projects / */reference；opening / */source|要求开发出处只进后台，但基线已有 **219** 个出处字段：29 个试制链接 + 190 个开局出处（120 个仓库路径、70 个外部链接）。另有 29 个 `context_year`，其中 16 个晚于 1900。年份现在作背景，不是时间锁，不能连同 51 个 PM 的功能性采用年一刀删。后台保存“实体 ID → 引据、日期、范围”；待维护加载器契约后再移除出处，保留既有校验强度。当前未证实 UI 直出链接或背景年份。证据：本基线 JSON、`prototyping.rs::Definition`、`opening_loader.rs::Source`。|
|5 **红 R5**|prototype / units_note；opening / policy_zh、context_zh、scope_zh、reason_zh|严格禁词命中 0，不等于没有开发腔。扩展筛查命中 **140** 个字符串位置，附录保留全部位置。特别明确的例子是“玩法设定”与“情景单位”；其余含否定动词者需人审，不能断言 140 句均应删除。拆分真实地点限制与开发论证，后台保留论证，游戏只保留有效结构或自然文案。**已追踪可见标题/摘要命中 0**。证据：`ui_viewmodel.rs` 的 TrialView / Comet / ChronicleView 投影。|
|6 **黄 Y1**|bridge / `electrolytic_aluminium`、`stainless_steel` / trial + held|铝条目只有电力与钢，耐蚀钢条目同样只有电力与钢。前者不含含铝料，后者不证明合金原料来源。两项本来就已封存，**不是实际在炼铝或凭空产钢**。维持封存；若外购成品只验证使用/检验知识，不由该批耗材授权冶炼。不新增第 68 商品。[ACS 霍尔工艺](https://www.acs.org/education/whatischemistry/landmarks/aluminumprocess.html)、[行业史：耐蚀合金](https://worldstainless.org/wp-content/uploads/2025/02/History_of_Stainless_Steels.pdf)。|
|7 **黄 Y2**|prototype 与 bridge / `abrasive_wheels`|试制使用通用化工品、钢、磨削工具；可能是**购入磨料进行磨削**，也可能被误读为从原料制造磨料。前者可成立，后者未被证明。把成果和耗材凭证限定为“使用既得磨料加工”或独立核证材料生产；不能因已有磨床就取得制磨料知识。[Acheson 原专利 US492767A](https://patents.google.com/patent/US492767A/en)区分制造磨料与使用磨料。|
|8 **黄 Y3**|PM / `ocean_diesel,flying_boat_service,scheduled_airmail,powered_flight` / operate|柴油轮每航段直接投入只有 2 milli 纸、声明 `paid_motor_ship_leg`，给的是 800 货吨航段的**容量**，不是 800 吨货。后三项也引用已核证航段/飞行。不能仅据表说无偿开船；也不能把条件名当作已扣燃料的证据。接入时用不可重放的对应航段事实，核对日期/载体/路段/支付，缺事实则无产能；上游已扣就不再扣。[DieselHouse：1912 年 Selandia](https://dieselhouse.dk/en/videnom/)、[史密森原机档案](https://airandspace.si.edu/multimedia-gallery/image/gl-107-280-015jpg)。|
|9 **黄 Y4**|bridge / `gauge_blocks` / requires 对照 prototype 同名条目、`prototyping.rs::propose`|桥表声明需要磨削与标准传递；项目只校现场、量具、工匠、人时与实物。**有外购可追溯的基准量具，可以不掌握量具制造技术**。接线应接受已校准的实物或同等本地验证，不应仅凭工具字符串跳过，也不应用固定年份或国家锁阻止独立研究。[BIPM 米定义与基准传递](https://www.bipm.org/en/history-si/metre)；实际两行规则见桥表与试制表。|
|10 **黄 Y5**|opening / holdings / basis = `opening_profile,registered_enterprise`|120 笔只挂旧开局表路径；21 笔按企业注册与营业地挂靠，其中 16 笔出处域名为维基百科。它们均通过“谁在何地持有何技术”的结构检查，但不能当成 141 笔独立的一手档案。优先核对归属到政府、可跨国转授的稀有知识；为每笔补“主体、地点、当时实际业务”，不是用国家平均工业化率补发。可比的合格证据：[美国人口普查局 1890 实际制表作业](https://www.census.gov/programs-surveys/decennial-census/decade/1890/about-1890.html)。|

## 其余三项待核

|编号|定位与执行标准|
|---|---|
|**Y6**|prototype / `chemical_processing`：棉布、通用化工品、染槽适合验证“用现成染料染布”，不证明能制造上游化工品。bridge 将它列为前置专用而非独立蓝图。限制为实际验证的染整操作；不要由染整授予整个基础化工体系。[BASF 档案年表](https://www.basf.com/global/en/who-we-are/history/chronology/1865-1901/1865)能证明当时确有独立染料工业，不能反推所有购入染料的染坊会制造染料。|
|**Y7**|PM / `electric_canal_locks`、`interregional_highways`：前者建造用 320000 milli 水泥（320 吨）+ 15000 milli 钢（15 吨）及其他投入；后者产物为 1 段道路，运行产出 1 单位维护公里。没有闸门尺寸、工程既有程度或公路断面，不能把工程包直接当全套大运河、也不能据此断言材料少了某个固定倍数。建造/改装/维护分开，后端先规定工程包边界、单位再比史料；[巴拿马运河管理局：原有船闸](https://pancanal.com/en/design-of-the-locks/)。|
|**Y8**|opening / `sultanate_of_muscat_oman,persia_qajar` 的 `unassigned/qanat_irrigation`。当地有暗渠和水权共同体，并非王室全国持有相同知识。此处暂不授予是正确的，未登记实际持有人仍是覆盖缺口；先找可定位社群及履职记录。不丹无授予也不意味着没有技术。[UNESCO 阿曼 aflaj](https://whc.unesco.org/en/list/1207/)、[波斯 qanat](https://whc.unesco.org/en/list/1506/)。|

## 反例与判断边界

- 截止日是 **1900-01-01**，不是“1900 年内”。186/186 个持有 ID 均能在时代目录查到，最早可用年均 ≤1900。45/45 个定年键按同一政体、主体、技术及纸本/知识精确匹配，标注年份最晚 1899。120 笔继承映射和 21 笔企业条目没有同等强度的逐笔日期凭证。51 个后续 PM 中有 7 项在 1921–25；它们是后续选项，不是当日发放。未检出 1930–50 年代技术注入开局的**目录年证据**；无逐条档案的行不能据此获史实认证。
- 大国也只认实际主体。美国人口制表与美方普查局史料相符；德国 BASF 的记录在路德维希港染料业；汉阳铁厂的 `ironworks` 有[汉阳区地方史 1894 首炉铁水](https://www.hanyang.gov.cn/mlhy/lsyg/202101/t20210120_1603668.html)，没有推给全国官署。[加拿大试验农场](https://agriculture.canada.ca/en/contact-agriculture-and-agri-food-canada/central-experimental-farm/about-central-experimental-farm)区分 1886 建场和 1887 实际试种，两者均早于开局。瑞士联邦种子检验与 [Agroscope 机构史，第 14 页](https://www.agroscope.admin.ch/dam/agroscope/en/dokumente/ueber-uns/historisches/historisches.pdf.download.pdf/historisches.pdf#page=14)相符。这是点对点凭证，不是给整个国家的通行证。
- 染布需要染色的基材；检验现成金属、量具或纺织品不等于制造它们。51 项 PM 的运行输出是容量而非 51 种新商品，不拿“无原棉”误判布制品检验；医疗、防护、通信和机构服务检查其持有与服务凭证，不以可操作的武器、弹药或危险化学配方做回归夹具。没有对应危险工艺的可执行配方，勿把安全缺测写成已通过的制造工艺认证。
- `milli_market_unit` 是各商品自有单位的千分之一。仓库钢与纸的单位质量为 1000 kg，机械机组 3500 kg，标准车组 18000 kg；所以 1 milli 钢 = 1 kg，而 1 milli 机械 = 3.5 kg。禁止把输入数字直接相加当公斤；运营容量、试样、设备存量、纸面事实不是质量产出，资料不够不硬填损耗率。
- 3 份纸本是带持有主体的副本，并非全国普及，也不等于持有工厂、设备或工人。29 个试制与桥表实际交集为 25 个 Layer1、2 个 Layer2 关联（流水线与固氮）、1 个前置专用（基础化工）、1 个目录外（木材试验）。不要把 29 + 补充文件行数直接当一级蓝图总数。

## 文案追踪与复跑

基线开发文本严格黑名单：`仅供参考 / 模型估计 / 测试口径 / 待核 / 历史依据 / 待人工复核 / historical_basis`。五份 JSON 的字段名、字符串值与视图源的非测试片段均未命中。宽筛另含“玩法设定、情景单位、情景抽样、游戏设定、本表、桥接表、旧档、不推及、不推断、不把、不授予、不代表、不因、原机关、不含”。同一 JSON Pointer 多次命中只算一次。140 处中，129 个 `scope_zh`、7 个 `context_zh`、2 个 `reason_zh`、1 个 `policy_zh`、1 个 `units_note`。这是审阅队列，不是 140 次上屏；不把 219 个出处字段另算为 219 句开发腔。

视图 `ui_viewmodel.rs:191` 从试制定义投影标题，`:328,343` 投影彗星短标题，`:395,397` 投影编年史标题和摘要。静态目录文案是 29 标题 + 17 标题 + 17 摘要 = 63 字段，宽严两表均无命中。情报报告主题等动态、自由输入不是这 63 条；本次没有 UI 运行截图，也不声称对其他客户端或外部自由文本做了污点证明。不可把运行时 JSON 整包发送前端替代这些 DTO。

仅运行独立后台模块，不动 `mod.rs`。复现：在工作树**外部**新建临时 Cargo 包，`[lib].path` 指向工作树的 `rust/strategic-host/src/tech_v2/physics_sanity_audit.rs`，依赖 `serde_json` 取宿主锁定版（本次 1.0.154），复制宿主锁文件用于离线依赖解析。以 `RUSTFLAGS=-Dwarnings RAYON_NUM_THREADS=4 CARGO_BUILD_JOBS=1` 串行执行临时包的 `cargo check --offline --tests`、`cargo test --offline --locked --lib -- --test-threads=1`。新回归必须修复，不允许提高债务上限来“变绿”；减少已知文本债不应使测试失败。只验后台定向层，未跑全仓或正式场景。

## 附录 A：逐记录索引

索引中的“—”只表示没有本报告单列的问题，不是工艺或档案已被逐笔证实。顺序与基线 JSON 相同；各表 ID 可直接搜索定位。

### 试制 29 项

|ID|名称|背景年|桥接位置|专项问题|
|---|---|---:|---|---|
|metric_standards|公制长度基准传递|1900|Layer1Blueprint|—|
|gauge_blocks|组合量块校准|1901|Layer1Blueprint|Y4|
|abrasive_wheels|碳化硅磨料加工|1900|Layer1Blueprint|Y2|
|foundry_reference_samples|铸铁成分标准样品|1906|Layer1Blueprint|—|
|self_aligning_bearings|调心球轴承|1907|Layer1Blueprint|—|
|moving_assembly|移动装配线|1913|Layer2Milestone|—|
|turbine_generation|汽轮发电机组|1900|Layer1Blueprint|—|
|seed_testing|种子纯度与发芽检验|1900|Layer1Blueprint|—|
|grain_grading|商品谷物统一分级|1916|Layer1Blueprint|—|
|field_trials|农事试验站与田间对照|1900|Layer1Blueprint|—|
|cream_separator|乳品离心分离|1900|Layer1Blueprint|—|
|farm_tractors|批量制造农用拖拉机|1917|Layer1Blueprint|—|
|timber_testing|结构用材试验|1910|目录外|R2|
|railway_post|铁路邮车途中分拣|1900|Layer1Blueprint|—|
|rail_air_brakes|列车自动空气制动|1900|Layer1Blueprint|—|
|refrigerated_shipping|冷藏船舱运输|1900|Layer1Blueprint|—|
|electric_tramway|城市有轨电车|1900|Layer1Blueprint|—|
|ocean_diesel|远洋柴油机货轮|1912|Layer1Blueprint|Y3|
|electric_canal_locks|大型运河电动船闸|1913|Layer1Blueprint|Y7|
|fracture_splints|伤员转运骨折固定|1915|Layer1Blueprint|—|
|motor_ambulance|汽车救护车队|1914|Layer1Blueprint|—|
|ambulance_trains|铁路伤员后送|1914|Layer1Blueprint|—|
|hospital_ships|海上医院船|1900|Layer1Blueprint|—|
|steel_helmet|制式钢盔|1915|Layer1Blueprint|—|
|chemical_processing|基础化工与染料工艺|1900|仅前置|Y6|
|phenolic_moulding|酚醛树脂模塑|1907|Layer1Blueprint|—|
|butterfat_testing|收奶乳脂定量检验|1900|Layer1Blueprint|—|
|synthetic_nitrogen|合成氨氮肥工业|1913|Layer2Milestone|—|
|municipal_disinfection|城市供水常规消毒|1908|Layer1Blueprint|—|

### PM 51 项

“凭证”是声明的条件名称，不代表本次已跑宿主结算；产出单位是容量，不是新增库存。

|ID|采用年|建造产物|运行凭证|容量单位|专项问题|
|---|---:|---|---|---|---|
|ac_mainline|1907|electric_traction_substation|active_rail_section|energized_track_section_shift|—|
|aerial_survey_photography|1915|aerial_survey_camera|completed_survey_flight|survey_photo_sheet|—|
|aerodrome_control|1920|aerodrome_control_tower|operating_airfield|movement_slot|—|
|air_medical_transport|1923|medical_transport_aircraft|certified_flight_leg|patient_seat_leg|—|
|aircrew_parachutes|1919|aircrew_lifesaving_parachute|present_issued_kit|person_kit_inspection|—|
|ambulance_trains|1914|ambulance_train|paid_rail_traction|patient_berth_leg|—|
|aviation_medicine|1921|aviation_medical_board|present_applicant|completed_fitness_record|—|
|birth_statistics|1915|regional_birth_register|source_birth_register|district_birth_return|—|
|census_tabulation|1900|punched_card_census_office|enumerated_cards|census_card_batch|—|
|civil_air_navigation|1919|civil_air_navigation_office|surveyed_route|route_standard_file|—|
|coastal_lights|1900|coastal_lighthouse|surveyed_station|lit_beacon_watch|—|
|crop_reporting|1900|district_crop_report_office|actual_field_returns|district_crop_return|—|
|electric_canal_locks|1913|powered_canal_lock|operating_waterway|lockage_slot|Y7|
|electric_metro|1900|underground_electric_train|energized_rail_leg|passenger_seat_leg|—|
|electric_tramway|1900|urban_electric_tram|energized_rail_leg|passenger_seat_leg|—|
|field_hospital|1900|field_hospital_station|present_patients|staffed_bed_shift|—|
|field_telegraph|1900|field_telegraph_set|connected_line|accepted_telegram|—|
|field_telephone|1900|field_telephone_set|connected_line|completed_call_slot|—|
|flying_boat_service|1914|passenger_flying_boat|certified_water_flight_leg|passenger_seat_leg|Y3|
|fracture_splints|1915|transport_splint|present_patients|patient_fitting|—|
|hospital_ships|1900|hospital_ship|paid_sea_passage|patient_berth_leg|—|
|interregional_highways|1921|linked_highway_section|surveyed_road_alignment|maintained_road_km|Y7|
|lighted_airways|1924|airway_beacon_station|surveyed_airway|lit_beacon_watch|—|
|marine_gyrocompass|1908|ship_navigation_compass|present_vessel|vessel_navigation_watch|—|
|maritime_radio|1906|ship_shore_radio_station|participating_ship_pair|logged_ship_message|—|
|military_aviation|1909|military_flight_training_unit|certified_training_flight|supervised_training_seat|—|
|military_nursing|1901|nursing_corps|present_patients|staffed_nursing_shift|—|
|military_rehabilitation|1918|rehabilitation_ward|present_patients|supervised_therapy_session|—|
|military_switchboards|1918|field_switchboard|connected_line|patched_call_slot|—|
|milk_hygiene|1924|milk_inspection_station|identified_dairy_lot|inspected_milk_lot_record|—|
|mobile_radiology|1914|mobile_imaging_vehicle|present_patients|diagnostic_appointment|—|
|motor_ambulance|1914|motor_ambulance_vehicle|paid_motor_leg|patient_berth_leg|—|
|municipal_disinfection|1908|municipal_water_treatment_works|metered_raw_water_batch|treated_water_batch|—|
|naval_echo_survey|1925|hydrographic_echo_sounder|completed_hydrographic_leg|hydrographic_sheet|—|
|naval_wireless|1903|naval_radio_station|participating_ship_pair|logged_ship_message|—|
|observation_balloon|1900|observation_balloon_unit|available_lift_service|observation_log|—|
|ocean_diesel|1912|diesel_cargo_ship|paid_motor_ship_leg|cargo_tonne_leg|Y3|
|powered_flight|1903|powered_trial_aircraft|certified_trial_flight|observed_test_flight|Y3|
|rail_air_brakes|1900|train_brake_equipment|present_rail_vehicle|inspected_car_set|—|
|rail_standard_time|1900|railway_time_office|verified_time_signal|station_timetable|—|
|railway_post|1900|railway_sorting_car|paid_rail_traction|sorted_mail_sack_leg|—|
|refrigerated_shipping|1900|refrigerated_cargo_ship|paid_cold_chain_leg|chilled_cargo_tonne_leg|—|
|road_inventory|1907|road_survey_office|surveyed_road_alignment|road_inventory_sheet|—|
|scheduled_airmail|1918|mail_aircraft|certified_flight_leg|mail_sack_leg|Y3|
|service_weather|1917|service_weather_station|observed_station_weather|station_weather_return|—|
|steam_railway|1900|steam_passenger_train|operating_rail_leg|passenger_seat_leg|—|
|steel_helmet|1915|service_helmet|present_issued_kit|issued_protective_kit|—|
|telephone_repeaters|1914|trunk_line_repeater|connected_line|staffed_trunk_circuit_shift|—|
|triangulation_mapping|1900|triangulation_survey_set|surveyed_station|survey_control_sheet|—|
|uniform_road_signs|1925|numbered_road_signpost|surveyed_road_alignment|maintained_signed_junction|—|
|vital_registers|1900|civil_death_registry|source_death_register|district_death_return|—|

### 桥接 88 + 前置 21 项

|ID|目录角色|绑定|采用年|前置数|专项问题|
|---|---|---|---:|---:|---|
|abrasive_wheels|Layer1Blueprint|existing_pm|1900|1|Y2|
|ac_mainline|Layer1Blueprint|proposed|1907|3|—|
|aerial_survey_photography|Layer1Blueprint|proposed|1915|2|—|
|aerodrome_control|Layer1Blueprint|proposed|1920|1|—|
|air_medical_transport|Layer1Blueprint|proposed|1923|2|—|
|aircrew_parachutes|Layer1Blueprint|proposed|1919|1|—|
|ambulance_trains|Layer1Blueprint|proposed|1914|2|—|
|aviation_medicine|Layer1Blueprint|proposed|1921|2|—|
|birth_statistics|Layer1Blueprint|proposed|1915|1|—|
|butterfat_testing|Layer1Blueprint|existing_pm|1900|0|—|
|census_tabulation|Layer1Blueprint|proposed|1900|0|—|
|centrifugal_chillers|Layer1Blueprint|existing_pm|1922|1|—|
|civil_air_navigation|Layer1Blueprint|proposed|1919|2|—|
|coastal_lights|Layer1Blueprint|proposed|1900|0|—|
|cream_separator|Layer1Blueprint|existing_pm|1900|0|—|
|crop_reporting|Layer1Blueprint|proposed|1900|0|—|
|crystal_analysis|Layer1Blueprint|existing_pm|1915|1|—|
|double_cross_maize|Layer1Blueprint|existing_pm|1918|2|—|
|early_wheat|Layer1Blueprint|existing_pm|1906|2|—|
|electric_canal_locks|Layer1Blueprint|proposed|1913|1|Y7|
|electric_metro|Layer1Blueprint|proposed|1900|2|—|
|electric_tramway|Layer1Blueprint|proposed|1900|1|—|
|electrical_recording|Layer1Blueprint|held|1925|1|—|
|electrolytic_aluminium|Layer1Blueprint|held|1900|1|Y1（保持封存）|
|electrostatic_collection|Layer1Blueprint|existing_pm|1907|1|—|
|experimental_plot_statistics|Layer1Blueprint|existing_pm|1925|2|—|
|farm_extension|Layer1Blueprint|existing_pm|1914|1|—|
|farm_tractors|Layer1Blueprint|existing_pm|1917|3|—|
|field_hospital|Layer1Blueprint|proposed|1900|0|—|
|field_telegraph|Layer1Blueprint|proposed|1900|1|—|
|field_telephone|Layer1Blueprint|proposed|1900|2|—|
|field_trials|Layer1Blueprint|existing_pm|1900|0|—|
|flying_boat_service|Layer1Blueprint|proposed|1914|1|Y3|
|foundry_reference_samples|Layer1Blueprint|existing_pm|1906|1|—|
|fracture_splints|Layer1Blueprint|proposed|1915|1|—|
|froth_flotation|Layer1Blueprint|existing_pm|1905|1|—|
|gauge_blocks|Layer1Blueprint|existing_pm|1901|2|Y4|
|grain_grading|Layer1Blueprint|existing_pm|1916|1|—|
|hospital_ships|Layer1Blueprint|proposed|1900|1|—|
|interregional_highways|Layer1Blueprint|proposed|1921|1|Y7|
|ironworks|Layer1Blueprint|existing_pm|1900|0|R1|
|lighted_airways|Layer1Blueprint|proposed|1924|1|—|
|marine_gyrocompass|Layer1Blueprint|proposed|1908|1|—|
|maritime_radio|Layer1Blueprint|proposed|1906|1|—|
|meat_inspection|Layer1Blueprint|existing_pm|1906|0|—|
|mendelian_breeding|Layer1Blueprint|existing_pm|1900|1|—|
|metric_standards|Layer1Blueprint|existing_pm|1900|0|—|
|military_aviation|Layer2Milestone|proposed|1909|1|—|
|military_nursing|Layer1Blueprint|proposed|1901|1|—|
|military_rehabilitation|Layer1Blueprint|proposed|1918|1|—|
|military_switchboards|Layer1Blueprint|proposed|1918|1|—|
|milk_hygiene|Layer1Blueprint|proposed|1924|2|—|
|mobile_radiology|Layer1Blueprint|proposed|1914|2|—|
|motor_ambulance|Layer1Blueprint|proposed|1914|2|—|
|moving_assembly|Layer2Milestone|existing_pm|1913|1|—|
|municipal_disinfection|Layer1Blueprint|proposed|1908|1|—|
|naval_echo_survey|Layer1Blueprint|proposed|1925|2|—|
|naval_wireless|Layer1Blueprint|proposed|1903|1|—|
|observation_balloon|Layer1Blueprint|proposed|1900|0|—|
|ocean_diesel|Layer1Blueprint|proposed|1912|1|Y3|
|phenolic_moulding|Layer1Blueprint|held|1907|1|—|
|powered_flight|Layer2Milestone|proposed|1903|1|Y3|
|process_air_control|Layer1Blueprint|existing_pm|1902|1|—|
|qanat_irrigation|Layer1Blueprint|held|1900|0|Y8（归属）|
|rail_air_brakes|Layer1Blueprint|proposed|1900|1|—|
|rail_standard_time|Layer1Blueprint|proposed|1900|1|—|
|railway_post|Layer1Blueprint|proposed|1900|1|—|
|refinery_cracking|Layer1Blueprint|existing_pm|1913|1|—|
|refrigerated_shipping|Layer1Blueprint|proposed|1900|0|—|
|road_inventory|Layer1Blueprint|proposed|1907|1|—|
|row_crop_tractors|Layer1Blueprint|existing_pm|1924|1|—|
|scheduled_airmail|Layer1Blueprint|proposed|1918|2|Y3|
|seed_testing|Layer1Blueprint|existing_pm|1900|0|—|
|self_aligning_bearings|Layer1Blueprint|existing_pm|1907|1|—|
|service_weather|Layer1Blueprint|proposed|1917|1|—|
|soil_survey|Layer1Blueprint|existing_pm|1900|1|—|
|stainless_steel|Layer1Blueprint|held|1913|1|Y1（保持封存）|
|statistical_process_control|Layer1Blueprint|existing_pm|1924|1|—|
|steam_railway|Layer2Milestone|proposed|1900|0|—|
|steel_helmet|Layer1Blueprint|proposed|1915|1|—|
|synthetic_graphite|Layer1Blueprint|existing_pm|1900|1|—|
|synthetic_nitrogen|Layer2Milestone|existing_pm|1913|2|—|
|telephone_repeaters|Layer1Blueprint|proposed|1914|2|—|
|thermionic_diode|Layer1Blueprint|held|1904|1|—|
|triangulation_mapping|Layer1Blueprint|proposed|1900|0|—|
|turbine_generation|Layer1Blueprint|existing_pm|1900|2|—|
|uniform_road_signs|Layer1Blueprint|proposed|1925|1|—|
|vital_registers|Layer1Blueprint|proposed|1900|0|—|
|ac_distribution|仅前置|—|1900|1|—|
|automatic_exchange|仅前置|—|1900|1|—|
|budget_audit|仅前置|—|1900|1|—|
|cadastral_survey|仅前置|—|1900|1|—|
|chemical_processing|仅前置|—|1900|0|Y6|
|civil_telegraph|仅前置|—|1900|0|—|
|civil_telephone|仅前置|—|1900|1|—|
|compression_ignition|仅前置|—|1900|1|—|
|electric_generators|仅前置|—|1900|0|—|
|executive_budget|仅前置|—|1921|3|—|
|high_pressure_catalysis|仅前置|—|1913|2|—|
|internal_combustion|仅前置|—|1900|1|—|
|machine_tools|仅前置|—|1900|0|—|
|mechanical_reaping|仅前置|—|1900|0|—|
|petroleum_distillation|仅前置|—|1900|1|—|
|professional_civil_service|仅前置|—|1900|0|—|
|rail_block_signalling|仅前置|—|1900|2|—|
|rail_dispatch|仅前置|—|1900|2|—|
|superphosphate|仅前置|—|1900|1|—|
|tax_assessment|仅前置|—|1900|1|—|
|thermionic_triode|仅前置|—|1906|1|—|

### 74 个政体逐项归属

下表“定/企/旧”分别是有定年证据、按企业注册地点归属及回引旧开局表的笔数；“纸”包含在这三列里，不能再加一次。资料不足的空行不补发。

|政体 ID|名 / 状态|分层|持有主体/占位|定/企/旧|纸|未授/待核|
|---|---|---|---:|---:|---:|---|
|argentina_1900|阿根廷共和国 / sovereign|regional_nodes|3/0|0/2/3|0|—|
|austria_hungary|奥匈帝国 / sovereign|secondary_industry|3/0|0/2/6|0|—|
|bolivia_1900|玻利维亚共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|brazil_1900|巴西合众国 / sovereign|regional_nodes|1/0|0/0/3|0|—|
|british_isles_1900|大不列颠及爱尔兰联合王国 / sovereign|frontier_industry|3/0|1/2/5|1|—|
|chile_1900|智利共和国 / sovereign|regional_nodes|2/0|0/1/2|0|—|
|colony_of_newfoundland|纽芬兰殖民地 / colony|dependent_local_node|1/0|1/0/0|0|—|
|congo_free_state|刚果自由邦 / sovereign|local_traditions|1/1|0/1/0|0|—|
|costa_rica_1900|哥斯达黎加共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|country_fra|法兰西第三共和国 / sovereign|frontier_industry|3/0|0/2/5|0|—|
|cshapes_gw_561|开普殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_562|纳塔尔殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_615|法属阿尔及利亚 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_750|英属印度 / dependency|dependent_local_node|1/0|2/0/0|1|—|
|cshapes_gw_780|英属锡兰 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_815|法属印度支那越南诸保护地 / dependency|dependent_local_node|1/0|1/0/0|0|steam_railway 未授|
|cshapes_gw_821|马来联邦 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_827|海峡殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_840|菲律宾群岛 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_850|荷属东印度 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_901|新南威尔士殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_902|西澳大利亚殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_903|南澳大利亚殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_904|维多利亚殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_905|昆士兰殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_906|塔斯马尼亚殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|cshapes_gw_920|新西兰殖民地 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|dominican_republic_1900|多米尼加共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|dominion_of_canada|加拿大自治领 / dominion|dependent_local_node|2/0|2/0/0|0|—|
|ecuador_1900|厄瓜多尔共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|el_salvador_1900|萨尔瓦多共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|emirate_of_afghanistan|阿富汗酋长国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|empire_of_japan|大日本帝国 / sovereign|secondary_industry|3/0|1/2/5|0|—|
|ethiopian_empire|埃塞俄比亚帝国 / sovereign|local_traditions|1/0|1/0/0|0|—|
|german_empire|德意志帝国 / sovereign|frontier_industry|4/0|2/1/5|0|—|
|grand_duchy_of_luxembourg|卢森堡大公国 / sovereign|specialized_industry|1/0|0/0/5|0|—|
|guatemala_1900|危地马拉共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|haiti_1900|海地共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|honduras_1900|洪都拉斯共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|khedivate_of_egypt|埃及赫迪夫国 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|kingdom_of_belgium|比利时王国 / sovereign|frontier_industry|1/0|2/0/5|0|—|
|kingdom_of_bhutan|不丹王国 / sovereign|local_traditions|0/1|0/0/0|0|无授予|
|kingdom_of_denmark|丹麦王国 / sovereign|specialized_industry|1/0|0/0/5|0|—|
|kingdom_of_greece|希腊王国 / sovereign|regional_nodes|1/0|0/0/3|0|—|
|kingdom_of_italy|意大利王国 / sovereign|secondary_industry|2/0|1/0/5|0|—|
|kingdom_of_nepal|尼泊尔王国 / sovereign|local_traditions|1/0|1/0/0|0|R3|
|kingdom_of_netherlands|尼德兰王国 / sovereign|specialized_industry|1/0|0/0/5|0|—|
|kingdom_of_portugal|葡萄牙王国 / sovereign|regional_nodes|1/0|0/0/4|0|—|
|kingdom_of_romania|罗马尼亚王国 / sovereign|regional_nodes|1/0|0/0/2|0|—|
|kingdom_of_serbia|塞尔维亚王国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|kingdom_of_siam|暹罗王国 / sovereign|regional_nodes|1/0|0/0/2|0|—|
|kingdom_of_spain|西班牙王国 / sovereign|regional_nodes|1/0|0/0/4|0|—|
|korean_empire|大韩帝国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|mexican_republic|墨西哥合众国 / sovereign|regional_nodes|1/0|0/0/2|0|—|
|moroccan_sultanate|摩洛哥苏丹国 / sovereign|local_traditions|1/0|1/0/0|0|coastal_lights 未授|
|nicaragua_1900|尼加拉瓜共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|ottoman_empire|奥斯曼帝国 / sovereign|regional_nodes|1/0|0/0/3|0|—|
|paraguay_1900|巴拉圭共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|persia_qajar|卡扎尔波斯 / sovereign|local_traditions|1/0|0/0/1|0|Y8；qanat_irrigation 未授|
|peru_1900|秘鲁共和国 / sovereign|local_traditions|2/0|0/1/1|0|—|
|principality_of_bulgaria|保加利亚公国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|principality_of_montenegro|黑山公国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|qing_empire|大清帝国 / sovereign|localized_modernization|3/1|3/0/0|0|—|
|republic_of_colombia_1900|哥伦比亚共和国 / sovereign|local_traditions|1/0|0/0/1|0|—|
|republic_of_liberia|利比里亚共和国 / sovereign|local_traditions|1/0|1/0/0|0|—|
|russian_empire|俄罗斯帝国 / sovereign|secondary_industry|3/0|0/2/4|0|—|
|sultanate_of_muscat_oman|马斯喀特和阿曼苏丹国 / sovereign|local_traditions|0/1|0/0/0|0|Y8；qanat_irrigation 未授；无授予|
|sultanate_of_zanzibar|桑给巴尔苏丹国 / sovereign|local_traditions|1/0|1/0/0|0|—|
|sweden_norway_union|瑞典—挪威联合王国 / sovereign|specialized_industry|2/0|0/1/6|0|—|
|swiss_confederation|瑞士联邦 / sovereign|frontier_industry|2/0|2/0/5|0|—|
|taiwan_under_japan|日治台湾 / dependency|dependent_local_node|1/0|1/0/0|0|—|
|united_states_1900|美利坚合众国 / sovereign|frontier_industry|5/0|5/4/4|1|—|
|uruguay_1900|乌拉圭东岸共和国 / sovereign|regional_nodes|1/0|0/0/3|0|—|
|venezuela_1900|委内瑞拉合众国 / sovereign|local_traditions|1/0|0/0/1|0|—|

### 17 个里程碑

|ID|类别|标题|定义事实种类|
|---|---|---|---|
|integrated_steelworks|industry_energy|联合钢厂连续出钢|integrated_steelworks|
|public_electric_grid|industry_energy|公共电网投运|public_electric_grid|
|industrial_nitrogen_fixation|industry_energy|工业固氮走出试验场|industrial_nitrogen_fixation|
|moving_assembly_line|industry_energy|移动流水线量产|moving_assembly_line|
|first_working_locomotive|transport_communication|机车完成可重复牵引|first_working_locomotive|
|interregional_rail_network|transport_communication|跨区铁路网贯通|interregional_rail_network|
|ocean_steam_service|transport_communication|定期远洋汽船通航|ocean_steam_service|
|public_telephone_network|transport_communication|公共电话跨局互通|public_telephone_network|
|wireless_ocean_link|transport_communication|远洋无线电讯获回执|wireless_ocean_link|
|powered_flight|transport_communication|动力载人飞行获复验|powered_flight|
|mechanized_formation|warfare|装甲编队实际成军|mechanized_formation|
|operational_military_aviation|warfare|军用航空进入常设勤务|operational_military_aviation|
|fleet_subsurface_service|warfare|水下舰艇进入舰队常备序列|fleet_subsurface_service|
|constitutional_settlement|institutions_ideas|新政体经受稳定期|constitutional_settlement|
|mass_electoral_participation|institutions_ideas|扩权后的公民参加普选|mass_electoral_participation|
|national_social_insurance|institutions_ideas|全国社会保险开始履约|national_social_insurance|
|universal_primary_schooling|institutions_ideas|普及初等教育落地|universal_primary_schooling|

## 附录 B：开发文案筛查的全部位置

下列是基线文件名、数组下标、精确 JSON Pointer 及命中词；同一位置只计一次。出处字段另按 R4 处理，不混入本表。

|文件|JSON Pointer|命中词|
|---|---|---|
|prototypes_1900|/units_note|玩法设定|
|opening_knowledge_1900|/policy_zh|情景单位、桥接表、不授予、原机关|
|opening_knowledge_1900|/polities/0/context_zh|不把|
|opening_knowledge_1900|/polities/0/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/0/holders/1/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/0/holders/2/holdings/0/scope_zh|不含|
|opening_knowledge_1900|/polities/0/holders/2/holdings/1/scope_zh|不授予|
|opening_knowledge_1900|/polities/0/holders/2/holdings/2/scope_zh|不推断|
|opening_knowledge_1900|/polities/1/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/1/holders/0/holdings/3/scope_zh|不含|
|opening_knowledge_1900|/polities/1/holders/0/holdings/4/scope_zh|不授予|
|opening_knowledge_1900|/polities/1/holders/0/holdings/5/scope_zh|不推断|
|opening_knowledge_1900|/polities/1/holders/1/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/1/holders/2/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/2/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/3/holders/0/holdings/0/scope_zh|不含|
|opening_knowledge_1900|/polities/3/holders/0/holdings/1/scope_zh|不授予|
|opening_knowledge_1900|/polities/3/holders/0/holdings/2/scope_zh|不推断|
|opening_knowledge_1900|/polities/4/context_zh|不把|
|opening_knowledge_1900|/polities/4/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/4/holders/0/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/4/holders/0/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/4/holders/0/holdings/4/scope_zh|不推断|
|opening_knowledge_1900|/polities/4/holders/1/holdings/1/scope_zh|不推及|
|opening_knowledge_1900|/polities/4/holders/2/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/5/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/5/holders/1/holdings/0/scope_zh|不含|
|opening_knowledge_1900|/polities/5/holders/1/holdings/1/scope_zh|不授予|
|opening_knowledge_1900|/polities/7/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/8/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/9/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/9/holders/1/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/9/holders/1/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/9/holders/1/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/9/holders/1/holdings/4/scope_zh|不推断|
|opening_knowledge_1900|/polities/9/holders/2/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/12/context_zh|不推断|
|opening_knowledge_1900|/polities/15/unassigned/0/reason_zh|不把|
|opening_knowledge_1900|/polities/24/context_zh|不把|
|opening_knowledge_1900|/polities/27/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/29/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/30/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/32/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/32/holders/0/holdings/3/scope_zh|不含|
|opening_knowledge_1900|/polities/32/holders/0/holdings/4/scope_zh|不授予|
|opening_knowledge_1900|/polities/32/holders/0/holdings/5/scope_zh|不推断|
|opening_knowledge_1900|/polities/32/holders/1/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/32/holders/2/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/34/holders/1/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/34/holders/2/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/34/holders/2/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/34/holders/2/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/34/holders/2/holdings/4/scope_zh|不推断|
|opening_knowledge_1900|/polities/35/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/35/holders/0/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/35/holders/0/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/35/holders/0/holdings/4/scope_zh|不推断|
|opening_knowledge_1900|/polities/36/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/37/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/40/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/40/holders/0/holdings/3/scope_zh|不含|
|opening_knowledge_1900|/polities/40/holders/0/holdings/5/scope_zh|不授予|
|opening_knowledge_1900|/polities/40/holders/0/holdings/6/scope_zh|不推断|
|opening_knowledge_1900|/polities/42/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/42/holders/0/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/42/holders/0/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/42/holders/0/holdings/4/scope_zh|不推断|
|opening_knowledge_1900|/polities/43/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/43/holders/0/holdings/1/scope_zh|不含|
|opening_knowledge_1900|/polities/43/holders/0/holdings/2/scope_zh|不授予|
|opening_knowledge_1900|/polities/44/holders/1/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/44/holders/1/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/44/holders/1/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/44/holders/1/holdings/4/scope_zh|不推断|
|opening_knowledge_1900|/polities/46/context_zh|不因|
|opening_knowledge_1900|/polities/46/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/46/holders/0/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/46/holders/0/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/46/holders/0/holdings/4/scope_zh|不推断|
|opening_knowledge_1900|/polities/47/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/47/holders/0/holdings/1/scope_zh|不含|
|opening_knowledge_1900|/polities/47/holders/0/holdings/2/scope_zh|不授予|
|opening_knowledge_1900|/polities/47/holders/0/holdings/3/scope_zh|不推断|
|opening_knowledge_1900|/polities/48/context_zh|不把|
|opening_knowledge_1900|/polities/48/holders/0/holdings/1/scope_zh|不授予|
|opening_knowledge_1900|/polities/49/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/50/holders/0/holdings/0/scope_zh|不含|
|opening_knowledge_1900|/polities/50/holders/0/holdings/1/scope_zh|不授予|
|opening_knowledge_1900|/polities/51/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/51/holders/0/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/51/holders/0/holdings/3/scope_zh|不授予|
|opening_knowledge_1900|/polities/52/holders/0/holdings/0/scope_zh|不把|
|opening_knowledge_1900|/polities/53/holders/0/holdings/0/scope_zh|不含|
|opening_knowledge_1900|/polities/53/holders/0/holdings/1/scope_zh|不授予|
|opening_knowledge_1900|/polities/55/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/56/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/56/holders/0/holdings/1/scope_zh|不含|
|opening_knowledge_1900|/polities/56/holders/0/holdings/2/scope_zh|不授予|
|opening_knowledge_1900|/polities/57/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/58/unassigned/0/reason_zh|本表、不把|
|opening_knowledge_1900|/polities/59/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/59/holders/1/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/60/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/61/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/62/context_zh|不把|
|opening_knowledge_1900|/polities/63/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/polities/65/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/65/holders/1/holdings/1/scope_zh|不含|
|opening_knowledge_1900|/polities/65/holders/1/holdings/2/scope_zh|不授予|
|opening_knowledge_1900|/polities/65/holders/1/holdings/3/scope_zh|不推断|
|opening_knowledge_1900|/polities/65/holders/2/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/68/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/68/holders/1/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/68/holders/1/holdings/3/scope_zh|不含|
|opening_knowledge_1900|/polities/68/holders/1/holdings/4/scope_zh|不授予|
|opening_knowledge_1900|/polities/68/holders/1/holdings/5/scope_zh|不推断|
|opening_knowledge_1900|/polities/69/holders/0/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/69/holders/0/holdings/2/scope_zh|不含|
|opening_knowledge_1900|/polities/69/holders/0/holdings/4/scope_zh|不授予|
|opening_knowledge_1900|/polities/69/holders/0/holdings/5/scope_zh|不推断|
|opening_knowledge_1900|/polities/71/holders/0/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/71/holders/1/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/71/holders/2/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/71/holders/3/holdings/0/scope_zh|不代表|
|opening_knowledge_1900|/polities/71/holders/3/holdings/3/scope_zh|不含|
|opening_knowledge_1900|/polities/71/holders/3/holdings/7/scope_zh|不授予|
|opening_knowledge_1900|/polities/71/holders/3/holdings/8/scope_zh|不推断|
|opening_knowledge_1900|/polities/71/holders/4/holdings/0/scope_zh|不推及|
|opening_knowledge_1900|/polities/72/holders/0/holdings/0/scope_zh|不含|
|opening_knowledge_1900|/polities/72/holders/0/holdings/1/scope_zh|不授予|
|opening_knowledge_1900|/polities/72/holders/0/holdings/2/scope_zh|不推断|
|opening_knowledge_1900|/polities/73/holders/0/holdings/0/scope_zh|不授予|
|opening_knowledge_1900|/dated_evidence/1/scope_zh|不推及|
|opening_knowledge_1900|/dated_evidence/3/scope_zh|不推及|
|opening_knowledge_1900|/dated_evidence/12/scope_zh|不把|
|opening_knowledge_1900|/dated_evidence/21/scope_zh|不把|
|opening_knowledge_1900|/dated_evidence/26/scope_zh|不授予|
|opening_knowledge_1900|/dated_evidence/29/scope_zh|旧档|
|opening_knowledge_1900|/dated_evidence/37/scope_zh|情景抽样|
|opening_knowledge_1900|/dated_evidence/41/scope_zh|不因|

## 附录 C：输入标识

相对仓库根目录，Git blob ID：

|路径|blob|
|---|---|
|data/tech_v2/prototypes_1900.json|495261dfc4c46a35ff2553b7d6e15fbb704e7f66|
|data/tech_v2/pm_expansion_51.json|481994bb93fcd171f5ecedc600e7a2cceda777cb|
|data/tech_v2/tech_pm_bridge_1900.json|4ec919239ce87c8771ab7515d58b09e0d2233f0a|
|data/tech_v2/opening_knowledge_1900.json|e0629ab98c463372f3cd63c3464e265971bfcbda|
|data/tech_v2/milestones_1900.json|0fbfb8fcc5482b178e83ea88c244142525551ff5|
|rust/strategic-host/src/tech_v2/ui_viewmodel.rs|2589d89c672815fafc8c882d5a2cc41c347ec8ef|

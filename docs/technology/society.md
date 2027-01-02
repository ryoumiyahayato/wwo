# 社会技术逐项接入

按[研究资料](../../data/technology_foundation/research.json)的方向字段 `domain = society` 取 94 项。原 26 项的名称、年份和前置见[原目录](../../data/world_map/historical/tech_tree_1900.json)。增 68 项中，6 项按运输研究计价，61 项按社会研究计价。电视播送只收录资料。[社会参考资料](../../data/technology_foundation/society.json)里的思潮和文化实践不另算研究。

## 读表

源码相对 [strategic-host/src](../../rust/strategic-host/src/)。表内按文件名和函数定位。省略前缀时，A 为 `formal_ai/`，C 为 `formal_bootstrap/council/`，P 为 `formal_character_actions/`，T 为 `formal_telegraph/`，V 为 `formal_technology_v2/`，X 为 `formal_technology_exchange/`。结论来自正式代码路径。本表没有实测世界发生次数。

- 年份是最早开题年。斜线后列全部直接前置，未列即无。**前**指本组织有已到年的下游用途，倒推缺项。**无用途**指原目录有价格，未见正式选题路径。**未登**指没有进入付费目录。见 `formal_tech_foundation.rs::Foundation::activate`、`formal_tech_social.rs::social_research_subjects / member_research_uses`、`formal_tech.rs::general_research_subjects / government_routes / ranked_effects / missing_research`。
- 政府、企业、会员组织各用自己的年度、前置、名额和可支配资金。会员课题须有会务研究经费。直接指令同样检查用途。开局议程只调整候选顺序。**研**指付款后完成规定天数，记入本组织。**合**指有近期实付实习、当日工班和余裕师资，双方均有同一用途，政府与企业共付并完成有效工作日。见 `formal_tech.rs::can_study / assign_research / pay_selected_study / settle_research_day / technology_known_by`，`formal_tech_institutes.rs::shared_topic / sign_partnership / close_partnerships`。
- **习**指非付费在研时按日期、前置、间隔和实据积累的本组织实践。见 `formal_technology_v2.rs::dated_holder_learning`。双地市政实付对照需五期，见 `X/municipal.rs::observe_municipal_review`。会费与印件实领需六期，按文官、决算、会员审计依次观察，见 `X/member_audits.rs::observe_civic_issue`。出版、轮阅、校样和夜校需五期，见 `P/reading_practice.rs::reading_mastered / observe_print_sale` 和 `P/evening_practice.rs`。
- 传播栏的**—**表示未见正式跨组织学习途径。异地读报、听广播、投保、签约或使用公共设施不转授技术。传播栏写明接触能改变什么。开局持有、议程、试制、旧运力回读、用途说明均不计新应用。采用栏区分实际业务和仅有前置。既有编辑、读者、会员或签字人有具体要求的路径，不能据此认定无人参与也会发生。
- 船岸无线电、灯标航路和干线标志只在 `formal_tech.rs` 的 `LEGACY_BOOKED_TRANSPORT_BP` 回读旧运力。地籍测绘出现在 `tech_v2/opening_loader.rs::gov_domain` 的开局资格判断。两处均不产生新用途。

## 原有 26 项

定班航空邮运、国际民航技术标准、机场塔台调度共用飞行场。直管政府保留机场自主排班。明确撤单覆盖原签单期。可用邮袋、合格机组、供应方和经费仍须逐班核实。

| 技术 ID | 中文 | 来源 | 正式可研究及条件 | 掌握 | 传播 | 采用条件及实际效果 | 依赖或缺口 |
|---|---|---|---|---|---|---|---|
| `telephone_repeaters` | 长途电话电子管中继 | 原 | 1914/三极管、人工电话。财政辖区有两处通电站点，或会务录音获准租局 | 研 | — | T/telephone.rs 的 phone_site、settle_phones 付工料，装中继并验收回线 | 跨区通话另须长线、双方和局费 |
| `electrical_recording` | 唱片电气录音 | 原 | 1925/电话中继。T/disc_room.rs 的 recording_subject 要录音租房、清账与预算。亦为有声电影前置 | 研 | — | P/recording.rs 的 close_recordings 按稿源、录制班、运单和异地放盘记录听众 | 依赖现有出版方、会所与听众 |
| `census_tabulation` | 穿孔卡人口制表 | 原 | 1900。财政主体有两个完整辖区人口市场，或前置于预算、调查 | 研、习双地 | — | X/municipal.rs 的 observe_municipal_review 写两地报表。V/statistics.rs 的 collect_schedules 收四地以上实付表 | 核表还需人时或机器 |
| `crop_reporting` | 农情通讯员月报 | 原 | 1900。无用途 | 未见新掌握 | — | 未见播种、缺收按地区交稿并到报社 | 缺农情采集、送达和截稿消费 |
| `vital_registers` | 死亡登记与人口统计 | 原 | 1900。财政双市场，或前置于卫生站、住房调查、养老金 | 研 | — | X/municipal.rs 的 observe_municipal_review 在制表时附单辖区池上日正数死亡登记 | 无记录不代表零死亡。未见减死亡效果 |
| `municipal_disinfection` | 城市供水常规消毒 | 原 | 1908/化学加工。无用途 | 未见新掌握 | — | 未见供水结算读取该项 | 缺消毒投入、供水覆盖与对应风险结算 |
| `birth_statistics` | 跨地区出生登记汇编 | 原 | 1915/死亡登记。须有本政府统计局前日或更早核清的跨区原表，未停办，原表和工资票有效 | 研 | — | V/statistics/births.rs 的 close_birth_table 从已结原表汇编同日出生数，分别记已报、零出生和缺报。采用记录保留原表日期和实报合计 | 至少两处报送、两个辖区。原池重复、人口对不上或原票失效时不认。未验证跨年自然运行 |
| `milk_hygiene` | 市售乳品卫生规程 | 原 | 1924/肉检、乳脂检测。无付费用途 | 习。X/practice.rs 的 subjects、observe_industrial_practice 要牧场产奶实班五次和两前置 | 同配方转岗可优先观察，见 X/contacts.rs 的 employees、compare | 未见零售检验或问题货批拦截 | 乳线未必取得肉检前置。未证自然达到 |
| `rail_standard_time` | 铁路标准时刻制 | 原 | 1900/蒸汽铁路。前，铁路动员或调度 | 研、习。同站双向实到避让五次 | — | formal_finance/signals/time.rs 的 compare_arrivals 记录学习。掌握后满足调度、动员前置 | 未见据此减少误接 |
| `railway_post` | 铁路邮车途中分拣 | 原 | 1900/蒸汽铁路。前，乡村投递或航空邮运。P/post.rs 的 received_rail_post 另查已收铁路刊物 | 研 | — | V/aviation/civil/route.rs 的 civil_candidate 要本项及定班邮运才接民航邮袋 | 铁路收刊本身依赖乡村投递。未见途中分拣缩短等候 |
| `maritime_radio` | 船岸无线电互通 | 原 | 1906/有线电报。无用途 | 未见新掌握 | — | 未见靠泊前船位、延误报告进入港口调度 | 缺船岸双端和改排。军用无线电另计 |
| `road_inventory` | 公路里程与路面调查 | 原 | 1907/三角测量。前，跨区公路建设 | 研、习。formal_finance/roads/learning.rs 的 observe_road 核五次道路记录 | — | 可继续研究跨区公路 | 未见商户凭调查报告筛路 |
| `scheduled_airmail` | 定班航空邮运 | 原 | 1918/动力飞行、铁路邮车。V/aviation/orders.rs 的 mail_topic 要已有飞行记录的机场和邮袋需求，或跨境实单 | 研 | — | V/aviation/civil/route.rs 的 civil_candidate 按选址、整地、认证、造机和天气派邮班 | 邮件、工班、航材及拨款另核 |
| `civil_air_navigation` | 国际民航技术标准 | 原 | 1919/动力飞行、三角测量。首机完成且航程超90公里或邮袋超2，或前置于国际航管 | 研 | — | 同文件 civil_candidate 绘图、校飞、备案后容许超90公里邮路 | 未见全球互认 |
| `aerodrome_control` | 机场塔台调度 | 原 | 1920/民航标准。航图备案、超2袋、既往载两袋且当地供电，或国际航管前置 | 研 | — | 同文件 civil_candidate 建塔及第二架机。电力、双端人手和天气允许时双机载至多4袋 | 仅当期邮班 |
| `lighted_airways` | 灯标航路与夜间邮航 | 原 | 1924/定班邮运。无用途 | 未见新掌握 | — | 未见灯标投用和夜间邮班 | 缺夜航设施、班次及截稿判断 |
| `uniform_road_signs` | 干线公路编号与标志 | 原 | 1925/跨区公路。无用途 | 未见新掌握 | — | 未见路号互认改变绕行 | 缺标志部署和跨区改道核对 |
| `cadastral_survey` | 近代地籍测绘 | 原 | 1900/三角测量。无用途 | 允许开局持有，未见新掌握 | — | 未见测绘资料参与地块核对 | 缺边界登记、争议处理 |
| `professional_civil_service` | 专业文官与行政文书 | 原 | 1900。前，自治、申诉、审计、税籍 | 研、习会费印件 | — | 满足后续行政研究前置 | 未见事务工时单独扣减 |
| `budget_audit` | 年度决算与财政审计 | 原 | 1900/专业文官。前，行政预算、会员审计、文艺资助、收入核算 | 研、习会费印件 | — | 满足后续预算和审计研究前置 | 未见本项核对政府批准额与实付 |
| `tax_assessment` | 近代税籍与征收记录 | 原 | 1900/专业文官。前，统一行政预算 | 研 | — | 满足行政预算前置 | 未见欠缴核查时效变化 |
| `executive_budget` | 统一行政预算编制 | 原 | 1921/决算、税籍、人口制表。A/civic_upkeep.rs 的 executive_budget_site 核近28日住房与服务实付、余款。也作后续前置 | 研 | — | 同文件 review_civic_upkeep 在两项均拨款时按库存和完整项目成本调剂不可用余款 | 不增加总预算 |
| `civil_telegraph` | 有线电报网络 | 原 | 1900。商户有货种、经办者和往返线路，或前置于通讯社、电话、调度 | 研、习 | formal_freight/contact.rs 的 settle_market_contact 核跨区行情吻合且交货五次 | formal_freight/inquiries.rs 的 send_inquiries、close_inquiries 扣费并在回电后取报价 | 须有可达线路及新报价 |
| `rail_dispatch` | 铁路时刻表与电报调度 | 原 | 1900/铁路标准时刻、有线电报。前，联运票据或有近期海铁交货 | 研 | — | 可继续研究联运票据 | 未见据此在晚点或封线后改排 |
| `civil_telephone` | 人工交换电话网 | 原 | 1900/有线电报。前，中继或自动交换 | 研 | — | T/telephone.rs 的 phone_site 同时核本项、中继及站点后准许建局 | 未见单靠人工交换开通问答 |
| `automatic_exchange` | 步进式自动电话交换 | 原 | 1900/人工电话。前，电传打字 | 研 | — | 满足电传研究前置 | 未见高峰转接排队缩短 |

## 新增 68 项

| 技术 ID | 中文 | 来源 | 正式可研究及条件 | 掌握 | 传播 | 采用条件及实际效果 | 依赖或缺口 |
|---|---|---|---|---|---|---|---|
| `submarine_cable_network` | 海底电缆网 | 增 | 1901/有线电报。商户有已结算且适用的航线，见 formal_trade_arbitrage.rs 的 cable_research_site | 研 | — | 同文件 cable_repeat_signal 对照售后两份港口行情和含利息成本，改变复购判断 | 两信号分歧仍按普通两单规则。未见铺缆施工 |
| `long_distance_telephony` | 远程电话网 | 增 | 1927/电话中继。政府有已通长线和可接用户，见 T/phone_calls.rs 的 long_phone_site | 研 | — | 同文件 connect_calls 核两端值班、线路、签字和收费。回传报价并复核采购，或办工资磋商 | 商户需既往实单。磋商另核授权 |
| `teleprinters` | 电传打字 | 增 | 1935/有线电报、自动交换。T/teleprinter.rs 的 printer_demand 还需已知长话和可办业务或近28日清账通话 | 研 | — | dual_terminal 和 wait 要两端装机且纸电实付，转抄从15分钟降至5分钟 | 不能改已签班次 |
| `rural_post` | 乡村投递 | 增 | 1900/铁路邮车。P/post.rs 的 rural_study_site 核乡村地址、余刊、可达路线和已批订费 | 研 | — | send_public_copies 占货运名额，支付刊价和运费。到站后核当地可读会员 | 依赖在地编辑、签收者和同国地址 |
| `international_postal_agreements` | 国际邮路协定 | 增 | 1930/定班邮运。V/aviation/foreign/history.rs 的 postal_trial_record 核一年内无争议分价交邮 | 研、习 | V/aviation/foreign/practice.rs 的 observe_air_post 核双方六期分价交邮，各自积累 | foreign/orders.rs 的 exchange_offer 在两局均掌握时取平均邮价，签后等候从2日减至1日 | 仍需双签、双向实件及可飞条件 |
| `intermodal_bills` | 联运票据 | 增 | 1931/铁路调度。formal_freight/intermodal.rs 的 intermodal_site、intermodal_record 核有效交接与无争议运费 | 研、习 | formal_freight/contact.rs 的 settle_market_contact 按海铁实运五次，商户与承运船方各核前置 | resume_through_cargo 要船、站均掌握且货主等三方同意，按票续运原货 | 缺签、争议或线路失效不能续转 |
| `international_air_traffic_control` | 国际航管 | 增 | 1945/民航标准、机场调度。V/aviation/foreign/control.rs 的 aviation_control_record 查一年内实付交邮、备降场和双地供电 | 研、习 | 同目录 practice.rs 的 observe_air_post 核六期未联控交邮及双地塔班 | controlled_offer 要双方掌握、塔班、备降和本地邮班，排国内班后跨境交邮 | 核备降油料、人员和天气 |
| `cost_of_living_surveys` | 生活费调查 | 增 | 1910/人口制表。政府同经济区同城镇比例档至少两地有市政和消费样本 | 研、习双地 | — | A/civic_surveys.rs 的 survey_research_sites、compare_local_prices 按负担从低地向高地转移部分市政权重 | 无可比样本不调 |
| `sample_surveys` | 抽样调查 | 增 | 1935/人口制表、试验田统计。地方分会有听证市场和名册，纲领差至少500基点 | 研 | — | formal_organization_registration/parties/hearings.rs 的 estimate_position 按表单和轮换起点抽至多32人，估计250基点调整 | 限一次听证的既有成员，不代替表决 |
| `national_income_accounting` | 国民收入核算 | 增 | 1941/决算、生活费调查。同档至少两地有可核收入表 | 研 | — | A/income_accounts.rs 的 income_return、rank_income_returns 用家庭收入、产业工资和市政实付调整分配次序 | 两收入列有重叠。未推算全国总量 |
| `community_clinics` | 社区卫生站 | 增 | 1900/死亡登记。A/clinic.rs 的 clinic_site 查住房拨款、当地候诊与可支付班次，或试办条件 | 研 | — | 同文件 settle_clinic 支付工料，登记在地申请人一小时照护 | 需实际请求、本人在地及余款。无全池自动治疗 |
| `housing_surveys` | 城市住房调查 | 增 | 1920/死亡登记、生活费调查。政府同档两地有住房数据且至少一处拥挤 | 研、习双地 | — | A/civic_surveys.rs 的 surveyed_crowding 提交可比区拥挤人数给市政评审 | 缺样不推断。住房另需实建 |
| `public_health_network` | 公共医疗网络 | 增 | 1946/社区卫生站、统一行政预算。A/short_stay.rs 的 network_site 要实付门诊和可负担转诊 | 研 | — | stay_offer、pay_stay 核病床、照护和转诊费用，结算短住与分担 | 限已有就诊记录的个人 |
| `local_self_government` | 地方自治 | 增 | 1900/专业文官。C/home_rule.rs 的 home_acts 有可授权下级和市政事项 | 研 | — | 双层议决后 local_construction_order 让地方选择辖区市政工程 | 仍核上级授权、工料和预算 |
| `administrative_appeals` | 行政申诉 | 增 | 1911/专业文官。C/appeals.rs 的 appeals_site 查上下级关系和披露案记录 | 研 | — | resolve_disclosure_appeal 在控制度低于70且下级异议成立时撤销强制公开案 | 限原案。恢复权限需重提 |
| `public_works_planning` | 公共工程计划 | 增 | 1932/统一行政预算。政府有救济地区和同地道路用工机会 | 研 | — | formal_regime/public_works.rs 的 road_relief_priority、record_road_relief 优先用闲工，核路班工资 | 须有实际路工订单和工时 |
| `postwar_reconstruction` | 战后重建 | 增 | 1947/统一行政预算、收入核算。V/reconstruction.rs 的 rebuilding_study 核首笔修复工料付款 | 研 | — | rebuild_before_expansion 对战损住房、铁路、厂房至少两类需求排序，按余款和实料修复 | 无战损、无款或仅一类时不重排 |
| `collective_bargaining` | 集体谈判 | 增 | 1900。C/bargain.rs 的 wage_proposal 找到可议工资与工种 | 研 | — | wage_agenda、settle_bargains 经授权、雇主签收和付款处理议薪 | 依赖实际工人、雇主和支付能力 |
| `strike_funds` | 罢工基金 | 增 | 1900/集体谈判。C/strike_aid.rs 的 aid_authority 有工人支持和可支会费 | 研 | — | follow_aid 核本人停工损失、决议限额和会费余额后支付 | 仅合条件参事者 |
| `labour_arbitration` | 劳动仲裁 | 增 | 1906/集体谈判。C/bargain/arbitration.rs 有可调争议或已结谈判复核 | 研 | — | arbitration_agenda、sign_arbitration 形成调解建议，双方签收后进入议薪 | 未签不强制改薪 |
| `sectoral_agreements` | 行业联约 | 增 | 1912/集体谈判。C/bargain/sector.rs 的 sector_start 有已接洽的同业对方 | 研 | — | sector_agenda、join_sector_rolls 由两会协调工资底线，再由各厂签约 | 不覆盖未签厂 |
| `eight_hour_day` | 八小时工作制 | 增 | 1919/集体谈判。C/bargain/hours.rs 的 mine_hours_site 要实付超时矿班和谈判代表 | 研 | — | sign_mine_hours 双签后保留已排班，后续超时班补普工，缺员限产 | 限签约矿点及时段 |
| `collective_agreement_enforcement` | 团体协约保障 | 增 | 1949/劳动仲裁。C/bargain/enforcement.rs 的 enforcement_site 核协约欠薪或已结谈判 | 研 | — | file_complaint、recovered 按原班提出追薪并核实际补差 | 申诉不等于收回款项 |
| `industrial_injury_aid` | 工伤互助 | 增 | 1900。C/injury.rs 的 injury_ceiling 有合格在岗会员与可留会费 | 研 | — | 通过授权并投保后，settle_injury_cover 按本人实班、损伤与准备金结算 | 限已投保会员 |
| `old_age_insurance` | 养老保险 | 增 | 1908/死亡登记。C/pensions.rs 的 pension_candidate 有实薪缴存和配补条件 | 研 | — | pension_agenda、sign_pension 经授权和参加后办理缴存、配补与领取 | 受余额、资格和领取期约束 |
| `unemployment_insurance` | 失业保险 | 增 | 1911/工伤互助。C/income.rs 的 income_study_site 有可保对象或综合互助条件 | 研 | — | take_income_cover、record_factory_layoff、daily_income_gap 按投保后解约和口粮差额核付 | 依赖既有劳动关系与实际储备 |
| `integrated_social_insurance` | 综合社会保险 | 增 | 1942/养老、失业、统一行政预算。C/income/pool.rs 的 pooled_study_site 要已筹养老和可行担保 | 研 | — | pool_agenda、enroll_volunteer 冻结基础保额及异业担保，按失业缺口分摊 | 已担保、旧债占用资金，不合并所有账户 |
| `public_primary_schools` | 公共小学 | 增 | 1900。政府或自营企业已授课，单一辖区人口池有师资、识字需求且无迁移预留 | 研、合、习同池3期 | 实习合作双方合研。X/classes.rs 的 observe_closed_class 另记出资方 | formal_bootstrap/economic_population/development.rs 的 buy_located_term 优先续读生，实付教薪、煤和纸 | 仍需可用师时和座位 |
| `workers_evening_schools` | 工人夜校 | 增 | 1900。P/evening.rs 的 evening_research_sites 核当日在岗会员、阅读预算和教材 | 研、习试排 | 购他社刊物用于试排，五期才可掌握 | settle_evening_classes 按实际教材、出勤、工时安排夜课 | 依赖已有在岗会员与授课者 |
| `vocational_education` | 职业教育 | 增 | 1905/公共小学。formal_bootstrap/economic_population/development.rs 的 school_research_conditions 核已上实习课、当地师资、技能缺口 | 研、合、习同池12期 | 合研或 X/classes.rs 核付费课程与厂岗，后者只记出资方 | development.rs 的 allocate_seats 将首类技工实习初配上限从座位的1/4调至1/2 | 另须实习容量、学习者和结业 |
| `university_research_institutes` | 大学研究所 | 增 | 1910。formal_tech_institutes.rs 的 institute_site 要近期有已付实习的企业和双方可研课题 | 研 | — | partnership_quotes、sign_partnership 允许双方分担成本，共研四项工业或两项教育技术 | 共享的是具体成果。研究所本身不转授 |
| `adult_literacy` | 成人扫盲 | 增 | 1930/工人夜校。P/evening.rs 的 evening_research_sites 核当日成人班与教材 | 研、习实授 | 购刊实授五期，实际参加者另计学习 | settle_evening_classes 按实到成年工人和练习机会结算学习 | 不批量改全区识字率 |
| `public_higher_education` | 公费高等教育 | 增 | 1945/大学研究所。政府有近期实习合作、工程岗位及可办班条件 | 研 | — | formal_bootstrap/economic_population/higher.rs 的 plan_engineering_class、settle_engineering_class 按实岗和公费开工程班 | 取得资格另核完成学期和实习 |
| `delegate_mandates` | 代表授权 | 增 | 1900。C/mandates.rs 的 delegation_site 有会员和可委任事项，或政府有分区选举用途 | 研 | — | use_mandate 允许受托人按授权提一案或投一次咨询票。C/budget_seats.rs 用于财政议席 | 不额外增加票数 |
| `member_audits` | 会员审计 | 增 | 1900/年度决算。X/member_audits.rs 的 audit_research_site 核近期无争议会费和会务印件实领 | 研、习会费印件 | — | member_audit_lines 供查账。formal_bootstrap/allocation/execution.rs 的 association_supply_batch 跳过有争议的活动采购 | 不撤销旧合同 |
| `federated_associations` | 联合会制 | 增 | 1907/代表授权。C/conference.rs 的 conference_offer 核会费、联络、章程和两方代表 | 研 | — | settle_conference 经双方授权和签字取共同条款，分别立案追认 | 两会独立表决 |
| `works_councils` | 车间委员会 | 增 | 1918/集体谈判、代表授权。C/bargain/works.rs 的 works_site 核工会谈判人、会员班薪和比较对象 | 研 | — | works_agenda、shop_case 将车间底薪和实名工人送交谈判 | 补一班差额另要雇方签付 |
| `delegate_recall` | 代表罢免 | 增 | 1930/代表授权。C/recall.rs 的 recall_choices 核现任、剩余任期和接替人 | 研 | — | recall_delegate 在决议通过后撤换代表并交接 | 只改对应席位 |
| `secret_ballots` | 秘密投票 | 增 | 1900。C/secrecy.rs 的 secret_ballot_site 核会员选举章程、至少两派和签署修章权限 | 研 | — | 修章后 ballot_authority 对合规会员议案封票计票 | 不覆盖其他权力来源 |
| `proportional_representation` | 比例代表制 | 增 | 1900/代表授权。C/budget_seats.rs 的 budget_seat_site 要两份以上名单及至少两区合格人选 | 研 | — | 获批选举后 follow_poll、allocate 可按总票比例分配财政议席 | 限财政议会 |
| `party_branches` | 政党支部 | 增 | 1910/代表授权。P/branch.rs 的 chapter_quote 核支部议案与全国听证送达条件 | 研 | — | 有效决议送达后 branch_program 改听证纲领的一项主张 | 不直接改政府政策 |
| `coalition_government` | 联合执政 | 增 | 1920/比例代表制。formal_regime/governance/coalition.rs 的 coalition_site 核财政议席任期及联合邀约，或分裂议会与实付财期 | 研 | — | sign_joint 要双方同意，办理联合提名及共同收支主张 | 须实际交接。限一档预算 |
| `cooperative_economics` | 合作经济 | 增 | 1900。C/cooperative.rs 的 consumer_start 核会员出资和可执行采购 | 研 | — | deliver_store 按实购库存向会员分货，结余另议 | 受资金和存货限制 |
| `trade_protection` | 保护贸易 | 增 | 1900。A/trade_protection.rs 的 trade_protection_site 核企业批次、国内销路与到岸进口 | 研、习。review_tariff_learning 对照三期工资、税款和货批 | 进口提供观察样本 | tariff_requests 汇集企业意见，保护请求可加一档，反对可减一档 | 当地依赖进口可阻止加税。跳过玩家指挥企业 |
| `economic_planning` | 计划经济 | 增 | 1918/人口制表。A/municipal_works.rs 的 planning_research_site 要无争议辖区、城镇人口至少500、两项市政服务、工资与预算 | 研 | — | buy_municipal_term 用 coal_plan 按实际煤量分配市政用煤 | 限市政设施 |
| `effective_demand` | 有效需求理论 | 增 | 1936/生活费调查。formal_finance/effective_demand.rs 的 demand_study_site 核可支付方案或救济实付和签署权 | 研 | — | review_demand_order 按剩余救济缺口和闲工发四周短券追加采购 | 需要实际供货并偿还本息 |
| `balance_of_payments_coordination` | 国际收支协调 | 增 | 1944/统一行政预算、国民收入核算。formal_finance/settlement_pacts.rs 的 settlement_site 核签署资格、已结货运和短券报价 | 研 | — | review_settlement_pacts 要两国掌握并签约，实付融资，到期偿债 | 单边掌握不能成交 |
| `cheap_press` | 廉价报刊 | 增 | 1900。P/reading.rs 的 reading_research_sites 要有效刊物、在地编辑、有预算和读者的订户 | 研、习实售 | P/reading_practice.rs 的 editor_copy 核编辑在座读他社廉价刊物或调查报道，可缩短实售观察间隔 | paid_edition 每份用纸由10克降至5克，同量供刊翻倍，去掉一档加价 | 要实付纸款及购刊款 |
| `news_agencies` | 现代通讯社 | 增 | 1900/有线电报。P/agency.rs 的 agency_site 核实售和跨报馆报价。政府另有战时报务用途 | 研 | — | review_wire_news、buy_news 扣报费，电稿送达后供编辑使用 | 依赖电路、稿源和编辑 |
| `investigative_reporting` | 调查报道 | 增 | 1905/廉价报刊。P/reading.rs 的 reporting_opportunity 核公开刊物、编辑资格和近28日会费及印件凭据 | 研 | — | offer_public_reading 随刊附上可核对的账款和争议 | 限实际读者。不直接裁决争议 |
| `daily_newspapers` | 日报发行 | 增 | 1910/廉价报刊、现代通讯社。P/daily.rs 的 daily_press_site 查实读、四日授权和纸款 | 研 | — | close_daily_press、print_daily 在编辑到岗、支付纸款后本地加印 | 不自动覆盖外地 |
| `illustrated_weeklies` | 图片周刊 | 增 | 1925/廉价报刊。P/illustrated.rs 的 illustrated_site 要本地付费阅览室、展图校样和教学用本 | 研、习校样 | 出版方与订户交图校印，凭实付校样积累 | picture_pair 用有图插页配对教学 | 须有校样、刊款和到场人 |
| `wartime_press_censorship` | 战时新闻审查 | 增 | 1939/现代通讯社。P/bulletin.rs 的 government_press_site 查政府签字权、合规电稿与授权或市场 | 研 | — | sign_brief 缓发单份在途战报，影响当期参与。编辑可抗议解限 | 不改原稿 |
| `radio_broadcasting` | 无线电广播 | 增 | 1920/三极管。T/broadcast.rs 的 studio_study_site 查政府电话站、供电、三人班和稿源或试播 | 研 | — | broadcast_step、reserve_studios 建台、配收听端，值班后会所共听节目 | 限声音和实际共听点 |
| `national_broadcast_network` | 全国联播 | 增 | 1927/无线电广播、电话中继。T/relay.rs 的 network_options 查两台与长途线路 | 研 | — | reserve_relays、relay_destination 预占两台班次、电力和纸张，每台三人八小时，同步后转播 | 单端出工仍花费，不能单端联播 |
| `television_broadcasting` | 电视播送 | 增 | 1936/无线电广播。未登。research.json 有资料，formal_tech_social.rs 的 TRIALS 和 formal_tech_foundation.rs 的 activate 未纳入 | 未见计价、工期或掌握入口 | — | 资料写城市试播现场演出和新闻，初期仅少数场所有收视设备。未见正式业务消费 | 缺研究用途、摄像与图像发射、场所收视设备、覆盖和观众结算。广播共听和电影放映均不产生电视收视 |
| `public_broadcasting_charters` | 公共广播章程 | 增 | 1948/全国联播。C/broadcast_charter.rs 的 public_radio_site 查近期联播和政府两派表决条件 | 研 | — | broadcast_agenda 获批后 T/relay.rs 的 local_evening 隔晚保留地方时段，published_radio_accounts 公示播音实账 | 既有授权例外 |
| `film_projection` | 电影放映 | 增 | 1900。P/cinema.rs 的 film_study_site 要实付可映拷贝、操作员和承办方 | 研 | — | close_cinema 按场租、燃料、座位、入场和操作员出勤结算 | 须有实际场地和观众 |
| `newsreels` | 新闻短片 | 增 | 1910/电影放映。P/newsreel.rs 的 news_study_site 核摄影设备、有效事件和耗材报价 | 研 | — | sign_news、finish_shoot 现场开拍冲印，P/cinema.rs 的 close_cinema 在实际场次加映 | 会费委派也要实付和现场记录 |
| `film_montage` | 电影蒙太奇 | 增 | 1920/电影放映。P/montage.rs 的 montage_study_site 要非会费出资的三批素材、有效事件和短片条件 | 研 | — | cut_bids、sign_edit 剪接同源两段，重印后 film_questions 改放映提问 | 剪接报价要求玩家是操作员 |
| `sound_film` | 有声电影 | 增 | 1927/电影放映、唱片电气录音。P/dialogue.rs 的 sound_study_site 查会费影片、录音室和自愿配音者 | 研 | — | finish_dialogue、play_dialogue 录盘、运输、同步放盘，核听懂对白的观众 | 缺盘或不同步仍为默片 |
| `documentary_film` | 纪录电影 | 增 | 1935/新闻短片。P/location_film.rs 的 location_study 核可用摄影机、纸、化料和实付外景或已核实工地镜头 | 研 | — | sign_location 或 P/film_assignment.rs 的 record_assigned_scene 按在建路段实付工班取景。film_policy_floor 复映后可引出工务议题 | 须有在场观众兼读者和在业者 |
| `neorealist_cinema` | 新现实主义 | 增 | 1945/电影放映。P/location_film.rs 的 location_study 核摄影耗材、旧外景与近期公屋实租和缺口，或已核实住房镜头 | 研 | — | housing_shot 查和约后实租，个人或会费委派取景。复映后 film_policy_floor 可引出住房议题 | 放映地仍有住房缺口且观众在座 |
| `public_libraries` | 公共图书馆 | 增 | 1900。P/reading.rs 的 reading_research_sites 核在读刊物、多名本地读者和购刊预算 | 研、习轮阅 | P/reading_practice.rs 的 observe_print_sale 核实购他社刊物，至少两名读者参与 | offer_public_reading 开室后每份最多由一人增至两人轮阅 | 受预算、刊本和识字者限制 |
| `mother_tongue_education` | 母语教育 | 增 | 1910/公共小学。P/bilingual.rs 的 bilingual_site 要政府办学、本地工人夜校、两种文字人选和表决条件 | 研 | — | 决议后 written_groups 用新刊和志愿师资分组对读 | 只核书面练习，不证明口语熟练 |
| `arts_funding` | 文艺资助 | 增 | 1925/年度决算。P/arts.rs 的 arts_claim 核本周会费阅览室、实课或展览和政府签字权 | 研 | — | sign_arts 按周资助一期刊款，已有受助者排序靠后 | 签署要求玩家有政府签字资格 |
| `cultural_censorship` | 文化审查 | 增 | 1933。C/screen_rights.rs 的 distribution_docket 核政府民选议会、有效首映或接映记录 | 研 | — | 通过后 screen_rule 对指定影片和场所限映28日，可申诉复映 | 不撤既有订场 |
| `cultural_exchange` | 文化交流 | 增 | 1950/公共图书馆。P/evening.rs 的 exchange_class_site 核实课、转载或来稿和翻译资格 | 研 | — | settle_evening_classes 在批准后用余本配对加练翻译 | 不新增基本座位。稿件流动不传授技术 |

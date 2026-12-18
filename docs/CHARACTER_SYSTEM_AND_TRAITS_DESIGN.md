# WWO 人物系统与全量特质目录设计文档（P79）

> 本文档由权威数据文件 `data/character/traits_catalog_v1.json` 直接生成并对应 Rust 实现，统一人物属性、特质图谱、NPC 异质化倾向、破局金手指与跨系统联动。

## 1. 总体架构与跨模块接线

本次重构将原分散在 4 处孤立结构的人物与特质体系收拢为单一数据源与运行时模型：

- **单一权威目录**：[traits_catalog_v1.json](file:///d:/programs/WWO/wwo-p79-character/data/character/traits_catalog_v1.json) + [traits.rs](file:///d:/programs/WWO/wwo-p79-character/rust/character-core/src/traits.rs)
  - 共定义 **8 项基础属性**、**12 大特质分类**、**17 个互斥组**、**174 个独立特质**。
  - 完整保留原有 22 个序章特质 ID 与 `CharacterTrait` 6 个破局特质 ID，确保旧档与现有测试向后兼容。
- **人物核心层 (`wwo-character-core`)**：[model.rs](file:///d:/programs/WWO/wwo-p79-character/rust/character-core/src/model.rs)、[system.rs](file:///d:/programs/WWO/wwo-p79-character/rust/character-core/src/system.rs)、[health.rs](file:///d:/programs/WWO/wwo-p79-character/rust/character-core/src/health.rs)、[player.rs](file:///d:/programs/WWO/wwo-p79-character/rust/character-core/src/player.rs)
  - `PersonRecord.traits: Vec<TraitInstance>` 为玩家与命名 NPC 共有；`PlayerDevelopment` 与 `Literacy` 仍维持独立边界，避免给 NPC 或继承人伪造玩家属性。
  - 自动推导各领域参数截面：`NegotiationAppetite`（对手谈判敏感度）、`ProposerModifiers`（提案加成与透视标志）、`OrgLeaderProfile`（组织贪腐/狂热/效率/苛刻度）、`MilitaryProfile`（参战损血与战功倍率）、`ResearchSuccessionProfile`（科研与殉道声望）、`ActionBehaviorProfile`（社交/舆论/隐蔽衰减）。
  - 为主角提供 `transfer_player_mantle`：在 `WillSuccession` 时保留非仅限死亡损耗的天赋并继承 `PlayerOnly` 金手指，殉道时额外授予 `martyrs_torch` 与 `heir_of_the_cause`。
- **序章与开局填充**：[opening.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_bootstrap/opening.rs)、[prologue_ui.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/prologue_ui.rs)、[menus.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/host/menus.rs)、[native_start.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/native_start.rs)
  - 序章新增第 5 步「破局天赋」，分页展示 10 项开局可选主角金手指。
  - `InitialWorld::seed_opening_npc_traits` 在 `finish_opening` 按政府首脑/部长、亲信副手、公民组织领袖、普通居民等角色为所有非玩家 NPC 确定性生成初始特质（仅写 NPC，不污染无序章默认开局测试中的玩家费用与声望基线）。
- **外交与军事谈判**：[formal_negotiation.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_negotiation.rs)、[world.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_negotiation/world.rs)、[military.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_negotiation/military.rs)
  - 废弃硬编码 `ChipSensitivity = 100`，改由 `apply_character_profiles` 注入受方 4 类筹码偏好、阈值偏移及提议方特质倍率；账本只记实际 `PendingTransfer` 数额，防止特质数值凭空印钱。
  - 新增 `inspect_negotiation_counterparty`，仅当玩家拥有 `transparent_insight`（天眼通）时解锁 NPC 谈判诉求与特质标签。
- **组织治理、军队、继承与行动**：[leaders.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/org_core/leaders.rs)、[succession.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_regime/succession.rs)、[player_service.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_army/player_service.rs)、[formal_character_actions.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_character_actions.rs)
  - 组织领袖性格、战场战损与功勋倍率、政治/自然意志继承、主动行动报价（含新增 `CharacterAction::TrainCatalogTrait` 研习任意可培养特质）、舆论思潮偏移与每日暴露衰减全部接入统一特质截面。
- **局内 UI 展示**：[formal_ui.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_ui.rs) 与 [actions.rs](file:///d:/programs/WWO/wwo-p79-character/rust/strategic-host/src/formal_ui/gameplay/operations/actions.rs) 提供主角金手指高亮与 12 分类 174 项特质图谱浏览/研习入口。

## 2. 基础属性定义（8 项）

| ID | 名称 | 维度 | 基线 | 机制说明 |
|---|---|---|---|---|
| `wu_xing` | 悟性 | 学习 | 500 | 学习进度每高于基准10点提高6% |
| `pan_duan` | 判断 | 辨识 | 500 | 证据判断相关判定每10点提高3.5个百分点 |
| `mou_lue` | 谋略 | 筹划 | 500 | 计划执行相关判定每10点提高3.5个百分点 |
| `kou_cai` | 口才 | 沟通 | 500 | 说服谈判相关判定每10点提高3.5个百分点 |
| `qin_he` | 亲和 | 关系 | 500 | 正向关系积累每10点提高8% |
| `tong_yu` | 统御 | 组织 | 500 | 协同行动相关判定每10点提高3.5个百分点 |
| `yi_zhi` | 意志 | 抗压 | 500 | 抵抗行动中断的判定每10点提高3.5个百分点 |
| `ti_zhi` | 体质 | 身体 | 500 | 同等损伤造成的永久健康上限损失每10点相对减少10% |

## 3. 互斥组与约束规则（17 组）

| 互斥组 ID | 组内特质 |
|---|---|
| `attention_style` | `focused`(专注)、`obsessive_tunnel_vision`(偏执钻牛角) |
| `authority_style` | `iron_fisted`(铁腕)、`merciful_lenient`(宽厚) |
| `body_type` | `robust`(强健)、`frail`(体弱) |
| `class_origin` | `impoverished_scholar`(寒门苦读)、`aristocratic_lineage`(世家门阀)、`merchant_house_scion`(商贾门第)、`officer_family`(军官世家)、`seminary_trained`(教士出身)、`guild_artisan`(工坊匠籍)、`political_exile_roots`(流亡侨民)、`comprador_background`(殖民买办)、`rural_gentry`(乡绅地主)、`dockyard_coolie`(码头苦力出身)、`petty_clerk_roots`(官僚书吏出身)、`street_orphan`(孤儿流浪出身) |
| `credit_reputation` | `golden_credit_name`(信用金字招牌)、`serial_defaulter`(破产老赖) |
| `decision_tempo` | `decisive`(果断)、`indecisive_hesitant`(优柔寡断) |
| `fiscal_integrity` | `clean_administrator`(清廉干吏)、`embezzling_rat`(硕鼠贪墨) |
| `greed_axis` | `greedy`(贪婪)、`incorruptible`(廉洁) |
| `grudge_axis` | `vindictive`(记仇)、`forgiving_nature`(宽容大度) |
| `labor_relations` | `union_buster`(工会死敌)、`paternal_employer`(良心东家) |
| `learning_tempo` | `quick_study`(敏学)、`slow_study`(迟学) |
| `lifestyle_discipline` | `dissipated_body`(酒色掏空)、`ascetic_discipline`(苦行禁欲) |
| `national_stance` | `internationalist_envoy`(国际主义者)、`chauvinist_hawk`(民族沙文主义者) |
| `recovery_type` | `resilient`(坚韧)、`slow_healing`(慢愈) |
| `secrecy_nerve` | `loose_lipped_informer`(泄密叛徒)、`iron_jawed_martyr`(铁嘴死士) |
| `work_temperament` | `hardworking`(勤奋)、`careless_work`(散漫) |
| `worldview_axis` | `pragmatic_realist`(审时度势)、`zealous_fanatic`(教条狂热)、`opportunist_fence_sitter`(投机骑墙) |

## 4. 全量特质目录（12 大类，共 174 项）

| 分类 ID | 分类名称 | 数量 | 定位说明 |
|---|---|---|---|
| `innate_mind` | 先天禀赋与心智 | 14 | 决定人物学习速率、研判直觉、算学与语言天赋 |
| `body_health` | 体格、伤病与生死 | 16 | 影响体格上限、日恢复、永久损伤、疾病恶化与战地存活 |
| `personality` | 性格与行事风格 | 20 | 直接驱动四筹码天平胃口倍率、组织贪腐/狂热与决策节奏 |
| `origin_background` | 出身、阶层与早期履历 | 14 | 塑造识字起点、初始人脉倾向与跨阶层起步条件 |
| `commerce_industry` | 商业、工业与金融 | 16 | 影响办厂成本、商贸谈判、信贷信用与物质筹码估值 |
| `organization_governance` | 组织经营与官僚治理 | 16 | 改变组织效率、控制力增长、派系不满、税款漏损与人事任免 |
| `ideology_press` | 舆论、演说与思想传播 | 16 | 强化演说、办报思潮偏移、游说动员与理念共鸣权重 |
| `intrigue_clandestine` | 秘密斗争与地下网络 | 14 | 改变渗透、搜集把柄、策反、隐蔽消退与威慑筹码效力 |
| `military_warfare` | 军事服役、统帅与战地 | 16 | 影响战地伤亡存活、服役资历、军中交涉门槛与游击/逃亡 |
| `diplomacy_international` | 外交与跨国秩序 | 10 | 塑造条约谈判、外债斡旋、多语沟通与跨境协作 |
| `science_invention` | 科技试制与知识扩散 | 10 | 加速技术研发、工艺改良与试制蓝图洞察 |
| `golden_finger_legacy` | 破局金手指与意志遗产 | 12 | 玩家专属破局能力与跨代意志继承烙印 |

### 先天禀赋与心智（`innate_mind`，14 项）

决定人物学习速率、研判直觉、算学与语言天赋

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `quick_study` | 敏学 | Quick Study | 正面 | 常备 | 天生 / 全员通用 | `learning_tempo` | 更容易掌握新知识，学习所得增加15%，语言学习加快12%。<br>效果：`learning.any` ×1.15 (+15%)；`learning.language` ×1.12 (+12%) |
| `slow_study` | 迟学 | Slow Study | 负面 | 微末 | 天生 / 全员通用 | `learning_tempo` | 掌握新知识较慢，学习所得减少10%，但按部就班使计划失误略降。<br>效果：`learning.any` ×0.90 (-10%)；`decision.risk_detect` add_pp_tenths +15 |
| `curious` | 好学 | Curious | 正面 | 微末 | 天生 / 全员通用 | - | 主动求知欲旺盛，主动学习进度增加10%，特质培养成功率提升4%。<br>效果：`learning.study` ×1.10 (+10%)；`action.train.success` add_bps +400 |
| `focused` | 专注 | Focused | 正面 | 微末 | 天生 / 全员通用 | `attention_style` | 做事聚精会神，主动学习进度增加12%，抵抗工作中断判定提高3个百分点。<br>效果：`learning.study` ×1.12 (+12%)；`stress.interruption` add_pp_tenths +30 |
| `eidetic_memory` | 博闻强记 | Eidetic Memory | 正面 | 显著 | 天生 / 全员通用 | - | 过目不忘的记忆力：学习提升18%，识破欺骗+5个百分点，研发速度+6%。<br>效果：`learning.any` ×1.18 (+18%)；`information.fraud_detect` add_pp_tenths +50；`tech.research_speed` add_bps +600 |
| `analytical_mind` | 推演成竹 | Analytical Mind | 正面 | 显著 | 天生 / 全员通用 | - | 擅长拆解复杂因果：计划推演+6个百分点，风险辨识+4个百分点，不易受空洞理念打动。<br>效果：`plan.resolution` add_pp_tenths +60；`decision.risk_detect` add_pp_tenths +40；`negotiation.appetite.ideology` -15% |
| `sharp_intuition` | 直觉敏锐 | Sharp Intuition | 正面 | 常备 | 天生 / 全员通用 | - | 极擅长察言观色：识破欺骗+6个百分点，暗中搜集线索成功率+8%。<br>效果：`information.fraud_detect` add_pp_tenths +60；`action.infiltration.success` add_bps +800 |
| `obsessive_tunnel_vision` | 偏执钻牛角 | Obsessive Focus | 双刃 | 常备 | 天生 / 全员通用 | `attention_style` | 认准一件事便死磕到底：抗中断+7个百分点，研发速度+10%，但组织协调-4个百分点。<br>效果：`stress.interruption` add_pp_tenths +70；`tech.research_speed` add_bps +1000；`organization.coordination` add_pp_tenths -40 |
| `pragmatic_realist` | 审时度势 | Pragmatic Realist | 双刃 | 常备 | 天生 / 全员通用 | `worldview_axis` | 极少为教条所困：看重物质与实权筹码（+15%），轻视空泛理念（-25%），商业谈判+4个百分点。<br>效果：`negotiation.appetite.material` +15%；`negotiation.appetite.power` +15%；`negotiation.appetite.ideology` -25%；`commerce.negotiation` add_pp_tenths +40 |
| `dull_witted` | 迟钝木讷 | Slow-Witted | 负面 | 微末 | 天生 / 全员通用 | - | 反应较慢：说服与欺骗辨识各下降4个百分点，学习语言速度降低15%。<br>效果：`social.persuasion` add_pp_tenths -40；`information.fraud_detect` add_pp_tenths -40；`learning.language` ×0.85 (-15%) |
| `math_prodigy` | 算学奇才 | Mathematical Prodigy | 正面 | 显著 | 天生 / 全员通用 | - | 对数字、账簿与炮兵弹道天生敏感：商业谈判+6个百分点，研发速度+8%，建厂成本省8%。<br>效果：`commerce.negotiation` add_pp_tenths +60；`tech.research_speed` add_bps +800；`commerce.workshop_cost` ×0.92 (-8%) |
| `polyglot_gift` | 语言天才 | Polyglot Gift | 正面 | 常备 | 天生 / 全员通用 | - | 对异邦文法与方言触类旁通：语言学习速度+45%，外交说服+3个百分点。<br>效果：`learning.language` ×1.45 (+45%)；`social.persuasion` add_pp_tenths +30 |
| `farsighted_vision` | 目光如炬 | Farsighted | 正面 | 显著 | 天生 / 全员通用 | - | 能从蛛丝马迹预判大势：计划推演+5个百分点，风险辨识+5个百分点，可更早洞察试制原型条件。<br>效果：`plan.resolution` add_pp_tenths +50；`decision.risk_detect` add_pp_tenths +50；`tech.prototype_insight` = 开启 |
| `neurasthenia` | 神经衰弱 | Neurasthenia | 负面 | 微末 | 境遇 / 全员通用 | - | 长期思虑过度导致心神不宁：抗中断-6个百分点，紧迫决策-3个百分点，日恢复率略降5%。<br>效果：`stress.interruption` add_pp_tenths -60；`decision.deadline` add_pp_tenths -30；`health.daily_recovery` ×0.95 (-5%) |

### 体格、伤病与生死（`body_health`，16 项）

影响体格上限、日恢复、永久损伤、疾病恶化与战地存活

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `robust` | 强健 | Robust | 正面 | 常备 | 天生 / 全员通用 | `body_type` | 身板结实：同等伤势的永久健康上限损失降低15%，体质基础+80。<br>效果：`injury.permanent_loss` ×0.85 (-15%)；`health.constitution` add_scale +80 |
| `frail` | 体弱 | Frail | 负面 | 微末 | 天生 / 全员通用 | `body_type` | 底子单薄：同等伤势永久健康上限损失增加20%，体质基础-70。<br>效果：`injury.permanent_loss` ×1.20 (+20%)；`health.constitution` add_scale -70 |
| `resilient` | 坚韧 | Resilient | 正面 | 常备 | 天生 / 全员通用 | `recovery_type` | 恢复力出众：具备休息与营养条件时日恢复量增加10%，战地生存+5%。<br>效果：`health.daily_recovery` ×1.10 (+10%)；`military.battle_survival` add_bps +500 |
| `slow_healing` | 慢愈 | Slow Healing | 负面 | 微末 | 天生 / 全员通用 | `recovery_type` | 伤口与病体难愈：具备恢复条件时日恢复量减少15%，疾病伤害+10%。<br>效果：`health.daily_recovery` ×0.85 (-15%)；`disease.damage` ×1.10 (+10%) |
| `old_injury` | 旧伤 | Old Injury | 负面 | 微末 | 境遇 / 全员通用 | - | 开局健康上限降低20点（2%），留下既往损伤的身体烙印。<br>效果：`health.creation_ceiling` add_scale -20 |
| `chronic_illness` | 久病 | Chronic Illness | 负面 | 微末 | 境遇 / 全员通用 | - | 宿疾缠身：生理恢复效率下降10%，日常死亡风险略升10%。<br>效果：`health.daily_recovery` ×0.90 (-10%)；`mortality.risk` ×1.10 (+10%) |
| `iron_constitution` | 铁打筋骨 | Iron Constitution | 正面 | 显著 | 天生 / 全员通用 | - | 经历严寒饥馑而不倒：体质+150，永久伤损减少25%，死亡风险降低20%。<br>效果：`health.constitution` add_scale +150；`injury.permanent_loss` ×0.75 (-25%)；`mortality.risk` ×0.80 (-20%) |
| `disease_hardened` | 百病难侵 | Disease Hardened | 正面 | 常备 | 境遇 / 全员通用 | - | 在疫区与兵营摸爬滚打过：疾病每日伤害降低30%，日常死亡风险降低10%。<br>效果：`disease.damage` ×0.70 (-30%)；`mortality.risk` ×0.90 (-10%) |
| `latent_consumption` | 肺痨潜伏 | Latent Consumption | 负面 | 常备 | 境遇 / 全员通用 | - | 世纪之交常见的肺疾阴影：日恢复下降15%，疾病伤害提高35%，死亡风险上升25%。<br>效果：`health.daily_recovery` ×0.85 (-15%)；`disease.damage` ×1.35 (+35%)；`mortality.risk` ×1.25 (+25%) |
| `trench_foot` | 战壕足疾 | Trench Foot | 负面 | 微末 | 境遇 / 全员通用 | - | 久蹲湿冷战壕留下的脚疾：健康上限-35，行动耗时延长8%。<br>效果：`health.creation_ceiling` add_scale -35；`action.any.time_reduction` add_bps -800 |
| `maimed_limb` | 断指残臂 | Maimed Limb | 负面 | 常备 | 境遇 / 全员通用 | - | 工伤或炮火留下的残缺：健康上限-80，体力实践学习降低20%，但战地老兵自带3点威慑。<br>效果：`health.creation_ceiling` add_scale -80；`learning.work` ×0.80 (-20%)；`negotiation.offer_weight.leverage` ×1.10 (+10%) |
| `embedded_shrapnel` | 弹片留体 | Embedded Shrapnel | 负面 | 微末 | 境遇 / 全员通用 | - | 无法取出的弹片时常隐痛：健康上限-40，抗中断-3个百分点，但面对生死压力更镇定。<br>效果：`health.creation_ceiling` add_scale -40；`stress.interruption` add_pp_tenths -30；`military.morale_retention` add_bps +400 |
| `dissipated_body` | 酒色掏空 | Dissipated | 负面 | 微末 | 境遇 / 全员通用 | `lifestyle_discipline` | 声色犬马耗空元气：体质-90，日恢复-15%，抵抗中断-4个百分点。<br>效果：`health.constitution` add_scale -90；`health.daily_recovery` ×0.85 (-15%)；`stress.interruption` add_pp_tenths -40 |
| `ascetic_discipline` | 苦行禁欲 | Ascetic Discipline | 双刃 | 常备 | 可培养 / 全员通用 | `lifestyle_discipline` | 清教徒般的严苛作息：抗中断+6个百分点，物质贿赂难动其心（-20%），亲和积累略缓。<br>效果：`stress.interruption` add_pp_tenths +60；`negotiation.appetite.material` -20%；`relation.gain` ×0.90 (-10%) |
| `boundless_stamina` | 精力过人 | Boundless Stamina | 正面 | 显著 | 天生 / 全员通用 | - | 日理万机而不倦：所有主动行动耗时缩短15%，日恢复率提高15%。<br>效果：`action.any.time_reduction` add_bps +1500；`health.daily_recovery` ×1.15 (+15%) |
| `premature_ageing` | 未老先衰 | Premature Ageing | 负面 | 微末 | 境遇 / 全员通用 | - | 风霜早摧：健康上限-60，死亡风险增加20%。<br>效果：`health.creation_ceiling` add_scale -60；`mortality.risk` ×1.20 (+20%) |

### 性格与行事风格（`personality`，20 项）

直接驱动四筹码天平胃口倍率、组织贪腐/狂热与决策节奏

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `hardworking` | 勤奋 | Hardworking | 正面 | 常备 | 天生 / 全员通用 | `work_temperament` | 踏实肯干：完成真实工作后实践所得增加10%，组织效率+4%。<br>效果：`learning.work` ×1.10 (+10%)；`org.efficiency` add_bps +400 |
| `careless_work` | 散漫 | Careless | 负面 | 微末 | 天生 / 全员通用 | `work_temperament` | 敷衍塞责：完成真实工作后实践所得减少10%，组织效率-4%，跳过复核更易出错。<br>效果：`learning.work` ×0.90 (-10%)；`org.efficiency` add_bps -400；`decision.skipped_review_error_risk` add_pp_tenths +30 |
| `eloquent` | 善辩 | Eloquent | 正面 | 常备 | 可培养 / 全员通用 | - | 口若悬河：说服判定增加6个百分点，公开演说与游说成功率+8%。<br>效果：`social.persuasion` add_pp_tenths +60；`action.campaign.success` add_bps +800；`action.lobby.success` add_bps +800 |
| `affable` | 亲善 | Affable | 正面 | 常备 | 天生 / 全员通用 | - | 平易近人：正向关系积累增加12%，感恩指数+15，更难记仇（违约怒意减20%）。<br>效果：`relation.gain` ×1.12 (+12%)；`org.leader.gratitude` add_pp +15；`negotiation.breach_grudge` ×0.80 (-20%) |
| `suspicious` | 多疑 | Suspicious | 双刃 | 常备 | 天生 / 全员通用 | - | 生性猜忌：识破欺骗+5个百分点，初交信任增长减少20%；但威慑把柄额外敏锐，不易轻信期票。<br>效果：`information.fraud_detect` add_pp_tenths +50；`relation.new_contact_trust_gain` ×0.80 (-20%)；`negotiation.appetite.power` -15% |
| `prudent` | 审慎 | Prudent | 双刃 | 常备 | 天生 / 全员通用 | - | 三思而后行：风险辨识+5个百分点，核查时间延长20%（向上取整），谈判反价余地+2。<br>效果：`decision.risk_detect` add_pp_tenths +50；`decision.review_time` mul_bps_ceil +12000；`negotiation.counteroffer_margin` add_points +2 |
| `decisive` | 果断 | Decisive | 双刃 | 常备 | 天生 / 全员通用 | `decision_tempo` | 当机立断：紧迫执行判定+5个百分点，但跳过复核失误风险+4个百分点，行动耗时缩减6%。<br>效果：`decision.deadline` add_pp_tenths +50；`decision.skipped_review_error_risk` add_pp_tenths +40；`action.any.time_reduction` add_bps +600 |
| `greedy` | 贪婪 | Greedy | 双刃 | 常备 | 天生 / 全员通用 | `greed_axis` | 重利轻义：物质筹码胃口+45%（极易被金钱收买），理念胃口-30%；掌管组织时贪欲+30、税款漏损+8%。<br>效果：`negotiation.appetite.material` +45%；`negotiation.appetite.ideology` -30%；`org.leader.greed` add_pp +30；`org.tax_leakage` add_bps +800；`commerce.negotiation` add_pp_tenths +40 |
| `incorruptible` | 廉洁 | Incorruptible | 双刃 | 显著 | 天生 / 全员通用 | `greed_axis` | 油盐不进的清流：物质筹码胃口-55%（砸钱极难收买），威慑底线硬朗；组织贪欲-25、不漏税。<br>效果：`negotiation.appetite.material` -55%；`negotiation.threshold` add_points +4；`org.leader.greed` add_pp -25；`org.tax_leakage` add_bps -500 |
| `zealous_fanatic` | 教条狂热 | Zealous Fanatic | 双刃 | 常备 | 天生 / 全员通用 | `worldview_axis` | 为信仰倾尽一切：理念共鸣胃口+60%、政治狂热+35；但跨路线谈判门槛+4、违约记恨倍增。<br>效果：`negotiation.appetite.ideology` +60%；`org.leader.zeal` add_pp +35；`negotiation.threshold` add_points +4；`negotiation.breach_grudge` ×1.40 (+40%) |
| `opportunist_fence_sitter` | 投机骑墙 | Opportunist | 双刃 | 常备 | 天生 / 全员通用 | `worldview_axis` | 哪边风大往哪边倒：权力期票胃口+30%、物质+15%、理念-35%，反价余地+4，极少因理念翻脸。<br>效果：`negotiation.appetite.power` +30%；`negotiation.appetite.material` +15%；`negotiation.appetite.ideology` -35%；`negotiation.counteroffer_margin` add_points +4 |
| `iron_fisted` | 铁腕 | Iron-Fisted | 双刃 | 常备 | 天生 / 全员通用 | `authority_style` | 高压驭下：组织效率+8%、抗中断+5个百分点；但激起下属不满+8、派系诉求推进加快15%。<br>效果：`org.efficiency` add_bps +800；`stress.interruption` add_pp_tenths +50；`org.discontent_delta` add_pp +8；`org.demand_pace` ×1.15 (+15%) |
| `merciful_lenient` | 宽厚 | Lenient | 双刃 | 常备 | 天生 / 全员通用 | `authority_style` | 待人宽仁：降低组织不满-8、缓和派系冲突节奏-15%，感恩+15；但对把柄威慑稍显心软。<br>效果：`org.discontent_delta` add_pp -8；`org.demand_pace` ×0.85 (-15%)；`org.leader.gratitude` add_pp +15；`negotiation.appetite.leverage` -15% |
| `vindictive` | 记仇 | Vindictive | 负面 | 微末 | 天生 / 全员通用 | `grudge_axis` | 睚眦必报：对方违约后记恨翻倍（+80%），谈判起始门槛+2，但自身使用把柄威慑更具杀伤力。<br>效果：`negotiation.breach_grudge` ×1.80 (+80%)；`negotiation.threshold` add_points +2；`negotiation.offer_weight.leverage` ×1.15 (+15%) |
| `forgiving_nature` | 宽容大度 | Forgiving | 双刃 | 微末 | 天生 / 全员通用 | `grudge_axis` | 不念旧恶：违约记恨-45%，谈判门槛-2，正向关系积累+10%。<br>效果：`negotiation.breach_grudge` ×0.55 (-45%)；`negotiation.threshold` add_points -2；`relation.gain` ×1.10 (+10%) |
| `vain_glory_seeker` | 虚荣好名 | Vain | 双刃 | 微末 | 天生 / 全员通用 | - | 嗜好头衔与排场：权力期票胃口+35%，声望获取+20%，但容易被捧杀（风险辨识-3个百分点）。<br>效果：`negotiation.appetite.power` +35%；`action.reputation_gain` ×1.20 (+20%)；`decision.risk_detect` add_pp_tenths -30 |
| `scheming_fox` | 老谋深算 | Scheming Fox | 双刃 | 显著 | 天生 / 全员通用 | - | 深谙权谋：把柄筹码胃口-20%（老狐狸不易被吓住），但自身打把柄与期票权重+25%，谋略+6个百分点。<br>效果：`negotiation.appetite.leverage` -20%；`negotiation.offer_weight.leverage` ×1.25 (+25%)；`negotiation.offer_weight.power` ×1.25 (+25%)；`plan.resolution` add_pp_tenths +60 |
| `reckless_hothead` | 莽撞冲动 | Reckless | 负面 | 微末 | 天生 / 全员通用 | - | 急躁冒进：紧迫执行+3个百分点，但风险辨识-6个百分点、暴露度消退更慢、跳过复核失误+6个百分点。<br>效果：`decision.deadline` add_pp_tenths +30；`decision.risk_detect` add_pp_tenths -60；`decision.skipped_review_error_risk` add_pp_tenths +60 |
| `stubborn_reactionary` | 顽固守旧 | Stubborn | 双刃 | 微末 | 天生 / 全员通用 | - | 拒绝妥协：谈判门槛+5、反价余地-3、组织需求爆发放缓，但学习新事物慢10%。<br>效果：`negotiation.threshold` add_points +5；`negotiation.counteroffer_margin` add_points -3；`learning.any` ×0.90 (-10%) |
| `indecisive_hesitant` | 优柔寡断 | Indecisive | 负面 | 微末 | 天生 / 全员通用 | `decision_tempo` | 临阵狐疑：紧迫执行-5个百分点，核查耗时+35%，交涉易被反客为主。<br>效果：`decision.deadline` add_pp_tenths -50；`decision.review_time` mul_bps_ceil +13500 |

### 出身、阶层与早期履历（`origin_background`，14 项）

塑造识字起点、初始人脉倾向与跨阶层起步条件

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `literacy` | 识字 | Literate | 中性 | 常备 | 履历 / 全员通用 | - | 按具体语言掌握阅读；不识字时遮蔽世界内所有未经口述获得的书面信息。<br>效果：`information.reading` = 开启 |
| `apprentice` | 学徒 | Apprentice | 正面 | 微末 | 履历 / 全员通用 | - | 拥有真实工场学徒履历：相关岗位实践所得额外增加10%，办厂成本省5%。<br>效果：`learning.work` ×1.10 (+10%)；`commerce.workshop_cost` ×0.95 (-5%) |
| `impoverished_scholar` | 寒门苦读 | Impoverished Scholar | 双刃 | 常备 | 出身 / 全员通用 | `class_origin` | 出身清寒仍手不释卷：学习速度+15%，对贫困群体更易共情（说服+3 pp），但资金行动费用敏感。<br>效果：`learning.any` ×1.15 (+15%)；`social.persuasion` add_pp_tenths +30；`org.leader.zeal` add_pp +10 |
| `aristocratic_lineage` | 世家门阀 | Aristocratic Lineage | 双刃 | 显著 | 出身 / 全员通用 | `class_origin` | 名门之后自带门第光环：声望获取+25%、政治期票权重+15%，但对底层工运与平民拉拢略逊。<br>效果：`action.reputation_gain` ×1.25 (+25%)；`negotiation.offer_weight.power` ×1.15 (+15%)；`action.organize.success` add_bps -1000 |
| `merchant_house_scion` | 商贾门第 | Merchant Scion | 正面 | 常备 | 出身 / 全员通用 | `class_origin` | 自幼耳濡目染账本与行市：商业行动费用降12%，商业谈判+4个百分点，信贷信任+10。<br>效果：`action.business.cost_reduction` add_bps +1200；`commerce.negotiation` add_pp_tenths +40；`commerce.credit_trust` add_pp +10 |
| `officer_family` | 军官世家 | Officer Family | 正面 | 常备 | 出身 / 全员通用 | `class_origin` | 将门之风：军事筹划+4个百分点，参军晋升资历增长+15%，军中交涉门槛-2。<br>效果：`plan.military_relevant` add_pp_tenths +40；`military.merit_gain` ×1.15 (+15%)；`military.bargain_threshold` add_points -2 |
| `seminary_trained` | 教士出身 | Seminary Trained | 双刃 | 常备 | 出身 / 全员通用 | `class_origin` | 神学院的经院辩论训练：说服+4 pp，理念演说+6%，语言学习+15%，但对世俗贪贿抗拒。<br>效果：`social.persuasion` add_pp_tenths +40；`action.lobby.success` add_bps +600；`learning.language` ×1.15 (+15%)；`negotiation.appetite.material` -15% |
| `guild_artisan` | 工坊匠籍 | Guild Artisan | 正面 | 常备 | 出身 / 全员通用 | `class_origin` | 熟稔行会规矩与车床手艺：作坊成本降10%，工作实践+12%，工业组织协调+3 pp。<br>效果：`commerce.workshop_cost` ×0.90 (-10%)；`learning.work` ×1.12 (+12%)；`organization.coordination` add_pp_tenths +30 |
| `political_exile_roots` | 流亡侨民 | Political Exile | 双刃 | 常备 | 出身 / 全员通用 | `class_origin` | 辗转租界与异国流亡：地下隐蔽度削减暴露+15%，多语学习+20%，秘密办报更稳。<br>效果：`action.any.exposure_reduction` add_bps +1500；`learning.language` ×1.20 (+20%)；`action.press.success` add_bps +800 |
| `comprador_background` | 殖民买办 | Comprador Background | 双刃 | 常备 | 出身 / 全员通用 | `class_origin` | 周旋于洋行与本地官场之间：商业成功率+10%、人脉获取+15%，但本地民意不满略增。<br>效果：`action.business.success` add_bps +1000；`action.contacts_gain` ×1.15 (+15%)；`org.discontent_delta` add_pp +5 |
| `rural_gentry` | 乡绅地主 | Rural Gentry | 双刃 | 常备 | 出身 / 全员通用 | `class_origin` | 扎根地方宗族田产：组织动员+6%，地方感恩+10，但对激进变革天然警惕。<br>效果：`action.organize.success` add_bps +600；`org.leader.gratitude` add_pp +10；`negotiation.appetite.ideology` -20% |
| `dockyard_coolie` | 码头苦力出身 | Dockyard Laborer | 双刃 | 微末 | 出身 / 全员通用 | `class_origin` | 扛大包熬出来的硬身板：体质+90，底层工运组织+8%，初接触读书较吃力。<br>效果：`health.constitution` add_scale +90；`action.organize.success` add_bps +800；`learning.study` ×0.90 (-10%) |
| `petty_clerk_roots` | 官僚书吏出身 | Petty Clerk | 正面 | 微末 | 出身 / 全员通用 | `class_origin` | 熟背公文格式与衙门门道：游说与渗透耗时减10%，风险辨识+3个百分点。<br>效果：`action.lobby.time_reduction` add_bps +1000；`action.infiltration.time_reduction` add_bps +1000；`decision.risk_detect` add_pp_tenths +30 |
| `street_orphan` | 孤儿流浪出身 | Street Orphan | 双刃 | 微末 | 出身 / 全员通用 | `class_origin` | 街头求生练就警觉：识破欺骗+4 pp，地下隐蔽+15%，但对陌生人极度防备（初交信任-25%）。<br>效果：`information.fraud_detect` add_pp_tenths +40；`action.any.exposure_reduction` add_bps +1500；`relation.new_contact_trust_gain` ×0.75 (-25%) |

### 商业、工业与金融（`commerce_industry`，16 项）

影响办厂成本、商贸谈判、信贷信用与物质筹码估值

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `financial_broker` | 金融掮客 | Financial Broker | 正面 | 显著 | 可培养 / 全员通用 | - | 熟稔票号、银行贴现与股权撮合：商业行动成功率+18%、耗时-25%、费用-30%，物质筹码权重+10%。<br>效果：`action.business.success` add_bps +1800；`action.business.time_reduction` add_bps +2500；`action.business.cost_reduction` add_bps +3000；`action.business.exposure_reduction` add_bps +1000；`negotiation.offer_weight.material` ×1.10 (+10%) |
| `merchant` | 商历 | Merchant Experience | 正面 | 常备 | 履历 / 全员通用 | - | 有真实经商履历：商业谈判+6个百分点，信贷信任+8。<br>效果：`commerce.negotiation` add_pp_tenths +60；`commerce.credit_trust` add_pp +8 |
| `master_accountant` | 精算账房 | Master Accountant | 正面 | 常备 | 可培养 / 全员通用 | - | 寸分必究：识破欺诈+5 pp，查账反贪减少组织漏损-6%，商业行动费用-15%。<br>效果：`information.fraud_detect` add_pp_tenths +50；`org.tax_leakage` add_bps -600；`action.business.cost_reduction` add_bps +1500 |
| `hoarder_speculator` | 囤积居奇 | Hoarder & Speculator | 双刃 | 常备 | 可培养 / 全员通用 | - | 专趁青黄不接与战乱囤货：商业谈判+5 pp、物质筹码胃口+25%，但民怨+6。<br>效果：`commerce.negotiation` add_pp_tenths +50；`negotiation.appetite.material` +25%；`org.discontent_delta` add_pp +6 |
| `industrial_magnate_mind` | 实业狂人 | Industrial Magnate | 正面 | 显著 | 可培养 / 全员通用 | - | 大机器与垂直整合信徒：设厂成本省18%、组织效率+6%、研发速度+8%。<br>效果：`commerce.workshop_cost` ×0.82 (-18%)；`org.efficiency` add_bps +600；`tech.research_speed` add_bps +800 |
| `union_buster` | 工会死敌 | Union Buster | 双刃 | 常备 | 可培养 / 全员通用 | `labor_relations` | 严禁车间串联：组织压制不满暂时提效+6%，但工人积怨+12、罢工诉求节奏+25%。<br>效果：`org.efficiency` add_bps +600；`org.discontent_delta` add_pp +12；`org.demand_pace` ×1.25 (+25%) |
| `paternal_employer` | 良心东家 | Paternal Employer | 双刃 | 常备 | 可培养 / 全员通用 | `labor_relations` | 按时足额发薪并设学徒夜校：降低组织不满-10、缓和诉求-20%、信贷信任+10，利润略让渡。<br>效果：`org.discontent_delta` add_pp -10；`org.demand_pace` ×0.80 (-20%)；`commerce.credit_trust` add_pp +10 |
| `veteran_smuggler` | 走私老手 | Veteran Smuggler | 双刃 | 常备 | 可培养 / 全员通用 | - | 熟悉关隘暗道：所有行动暴露度降低15%，渗透与商业隐蔽+20%，税关漏损+5%。<br>效果：`action.any.exposure_reduction` add_bps +1500；`action.business.exposure_reduction` add_bps +2000；`org.tax_leakage` add_bps +500 |
| `railway_baron_eye` | 铁路大亨眼界 | Railway Baron | 正面 | 显著 | 可培养 / 全员通用 | - | 一眼看穿干线节点与运力瓶颈：计划推演+5 pp，商业行动时间-18%，组织协调+4 pp。<br>效果：`plan.resolution` add_pp_tenths +50；`action.business.time_reduction` add_bps +1800；`organization.coordination` add_pp_tenths +40 |
| `labor_contractor` | 包工头手腕 | Labor Contractor | 双刃 | 微末 | 可培养 / 全员通用 | - | 擅长凑齐短工与压低工钱：开办作坊成本省10%，组织效率+4%，但下属不满+7。<br>效果：`commerce.workshop_cost` ×0.90 (-10%)；`org.efficiency` add_bps +400；`org.discontent_delta` add_pp +7 |
| `usurer_shark` | 高利贷主 | Loan Shark | 双刃 | 常备 | 可培养 / 全员通用 | - | 钱生钱、利滚利：物质筹码权重+15%、商业谈判+4 pp，但违约记恨+50%、关系积累-15%。<br>效果：`negotiation.offer_weight.material` ×1.15 (+15%)；`commerce.negotiation` add_pp_tenths +40；`negotiation.breach_grudge` ×1.50 (+50%)；`relation.gain` ×0.85 (-15%) |
| `golden_credit_name` | 信用金字招牌 | Golden Credit | 正面 | 显著 | 履历 / 全员通用 | `credit_reputation` | 十里八乡皆知其签字必兑：信贷信任+25，权力期票权重+15%，谈判起始门槛-2。<br>效果：`commerce.credit_trust` add_pp +25；`negotiation.offer_weight.power` ×1.15 (+15%)；`negotiation.threshold` add_points -2 |
| `serial_defaulter` | 破产老赖 | Serial Defaulter | 负面 | 微末 | 境遇 / 全员通用 | `credit_reputation` | 债主避之唯恐不及：信贷信任-30，商业费用+15%，他人对其期票几乎不信（门槛+5）。<br>效果：`commerce.credit_trust` add_pp -30；`action.business.cost_reduction` add_bps -1500；`negotiation.threshold` add_points +5 |
| `maritime_shipping_hand` | 航运通 | Maritime Hand | 正面 | 常备 | 可培养 / 全员通用 | - | 熟悉港口装卸与远洋提单：商业与组织协调+4 pp，商业行动耗时-12%。<br>效果：`commerce.negotiation` add_pp_tenths +40；`organization.coordination` add_pp_tenths +40；`action.business.time_reduction` add_bps +1200 |
| `ore_prospector` | 矿脉猎手 | Ore Prospector | 正面 | 常备 | 可培养 / 全员通用 | - | 擅识矿石与地层：重工与矿冶相关作坊成本-12%，研究速度+6%。<br>效果：`commerce.workshop_cost` ×0.88 (-12%)；`tech.research_speed` add_bps +600 |
| `patent_hunter` | 专利捕手 | Patent Hunter | 正面 | 常备 | 可培养 / 全员通用 | - | 紧盯各国最新专利公报：研发速度+10%，商业行动成功率+8%，商业谈判+3 pp。<br>效果：`tech.research_speed` add_bps +1000；`action.business.success` add_bps +800；`commerce.negotiation` add_pp_tenths +30 |

### 组织经营与官僚治理（`organization_governance`，16 项）

改变组织效率、控制力增长、派系不满、税款漏损与人事任免

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `organizer` | 任职 | Seasoned Official | 正面 | 常备 | 履历 / 全员通用 | - | 曾在组织担任实职：组织协作判定+5个百分点，组织控制力获取+15%。<br>效果：`organization.coordination` add_pp_tenths +50；`org.influence_gain` ×1.15 (+15%) |
| `iron_bureaucrat` | 铁腕官僚 | Iron Bureaucrat | 双刃 | 显著 | 可培养 / 全员通用 | - | 把科层机器拧紧到极致：组织效率+10%、协作+5 pp、防贪漏-5%；但死板引起不满+5。<br>效果：`org.efficiency` add_bps +1000；`organization.coordination` add_pp_tenths +50；`org.tax_leakage` add_bps -500；`org.discontent_delta` add_pp +5 |
| `cadre_kingmaker` | 人事操盘手 | Cadre Kingmaker | 正面 | 显著 | 可培养 / 全员通用 | - | 擅长把握组织人事、发展基层骨干：组织控制力获取+35%，组织动员成功率+15%，竞选耗时-20%。<br>效果：`org.influence_gain` ×1.35 (+35%)；`action.organize.success` add_bps +1500；`action.campaign.time_reduction` add_bps +2000 |
| `clean_administrator` | 清廉干吏 | Clean Administrator | 正面 | 显著 | 可培养 / 全员通用 | `fiscal_integrity` | 一钱不私：税务漏损-10%、组织贪欲-20、降低不满-6，但难以用重金私贿他人。<br>效果：`org.tax_leakage` add_bps -1000；`org.leader.greed` add_pp -20；`org.discontent_delta` add_pp -6 |
| `embezzling_rat` | 硕鼠贪墨 | Embezzling Official | 负面 | 常备 | 境遇 / 全员通用 | `fiscal_integrity` | 雁过拔毛：税款漏损+15%、组织贪欲+35、激起民众不满+10；但极易被重金或把柄拿捏。<br>效果：`org.tax_leakage` add_bps +1500；`org.leader.greed` add_pp +35；`org.discontent_delta` add_pp +10；`negotiation.appetite.material` +35%；`negotiation.appetite.leverage` +30% |
| `faction_mediator` | 派系调停人 | Faction Mediator | 正面 | 常备 | 可培养 / 全员通用 | - | 能在对立山头间找到最大公约数：延缓诉求爆发-25%、不满-5、说服+4 pp。<br>效果：`org.demand_pace` ×0.75 (-25%)；`org.discontent_delta` add_pp -5；`social.persuasion` add_pp_tenths +40 |
| `red_tape_pedant` | 文牍主义者 | Red-Tape Pedant | 负面 | 微末 | 天生 / 全员通用 | - | 凡事必走三道审批：决策核查耗时+30%，所有行动耗时延长10%，但跳过复核几乎不发生。<br>效果：`decision.review_time` mul_bps_ceil +13000；`action.any.time_reduction` add_bps -1000；`information.fraud_detect` add_pp_tenths +20 |
| `emergency_mobilizer` | 紧急动员专家 | Emergency Mobilizer | 正面 | 显著 | 可培养 / 全员通用 | - | 危机时刻能迅速拉起队伍与物资：紧迫执行+6 pp，组织动员耗时-25%，效率+6%。<br>效果：`decision.deadline` add_pp_tenths +60；`action.organize.time_reduction` add_bps +2500；`org.efficiency` add_bps +600 |
| `secret_society_mentor` | 秘密结社导师 | Secret Society Mentor | 双刃 | 显著 | 可培养 / 全员通用 | - | 深谙地下支部与单线联系：渗透耗时-20%、隐蔽+25%、成员控制力+20%，公开竞选稍逊。<br>效果：`action.infiltration.time_reduction` add_bps +2000；`action.infiltration.exposure_reduction` add_bps +2500；`org.influence_gain` ×1.20 (+20%) |
| `brotherhood_loyalty` | 草莽义气 | Brotherhood Loyalty | 双刃 | 常备 | 天生 / 全员通用 | - | 重情重义、抱团护短：感恩+30、军团士气保持+8%、人脉+15%，但极其痛恨背叛（记恨+60%）。<br>效果：`org.leader.gratitude` add_pp +30；`military.morale_retention` add_bps +800；`action.contacts_gain` ×1.15 (+15%)；`negotiation.breach_grudge` ×1.60 (+60%) |
| `oligarch_client` | 寡头门客 | Oligarch Client | 双刃 | 微末 | 出身 / 全员通用 | - | 背靠大财阀或权臣行事：商业费用-10%、物质胃口+20%，但缺乏独立号召力（理念-15%）。<br>效果：`action.business.cost_reduction` add_bps +1000；`negotiation.appetite.material` +20%；`negotiation.appetite.ideology` -15% |
| `customs_veteran` | 税关老手 | Customs Veteran | 正面 | 常备 | 可培养 / 全员通用 | - | 火眼金睛查私货与假账：税款漏损-8%、识破欺诈+5 pp、商业谈判+3 pp。<br>效果：`org.tax_leakage` add_bps -800；`information.fraud_detect` add_pp_tenths +50；`commerce.negotiation` add_pp_tenths +30 |
| `provincial_strongman` | 地方实权派 | Provincial Strongman | 双刃 | 显著 | 履历 / 全员通用 | - | 在地方盘根错节：地方组织控制力+25%、感恩+15、权力期票胃口+20%，但对中央命令打折扣。<br>效果：`org.influence_gain` ×1.25 (+25%)；`org.leader.gratitude` add_pp +15；`negotiation.appetite.power` +20%；`negotiation.threshold` add_points +3 |
| `charter_drafter` | 制度起草人 | Charter Drafter | 正面 | 显著 | 可培养 / 全员通用 | - | 懂得把实际权力写进修正案条款：游说成功率+15%、组织协调+5 pp、计划推演+4 pp。<br>效果：`action.lobby.success` add_bps +1500；`organization.coordination` add_pp_tenths +50；`plan.resolution` add_pp_tenths +40 |
| `ruthless_purger` | 冷酷清洗者 | Ruthless Purger | 双刃 | 常备 | 境遇 / 全员通用 | - | 不惜以极端手段清除异己：控制力+20%、叛变威胁威慑+25%，但组织不满+12、人脉增长-20%。<br>效果：`org.influence_gain` ×1.20 (+20%)；`negotiation.offer_weight.leverage` ×1.25 (+25%)；`org.discontent_delta` add_pp +12；`action.contacts_gain` ×0.80 (-20%) |
| `rubber_stamp_figurehead` | 橡皮图章 | Figurehead | 负面 | 微末 | 境遇 / 全员通用 | - | 挂名高官实则无心无力：组织效率-8%、协调-4 pp，谈判门槛-3（容易顺水推舟签字）。<br>效果：`org.efficiency` add_bps -800；`organization.coordination` add_pp_tenths -40；`negotiation.threshold` add_points -3 |

### 舆论、演说与思想传播（`ideology_press`，16 项）

强化演说、办报思潮偏移、游说动员与理念共鸣权重

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `orator` | 演说家 | Orator | 正面 | 显著 | 可培养 / 全员通用 | - | 广场与议会的声音主宰：竞选与游说成功率+16%、耗时-20%、费用-15%、暴露-10%，理念权重+15%。<br>效果：`action.campaign.success` add_bps +1600；`action.campaign.time_reduction` add_bps +2000；`action.campaign.cost_reduction` add_bps +1500；`action.campaign.exposure_reduction` add_bps +1000；`action.lobby.success` add_bps +1600；`action.lobby.time_reduction` add_bps +2000；`action.lobby.cost_reduction` add_bps +1500；`action.lobby.exposure_reduction` add_bps +1000；`negotiation.offer_weight.ideology` ×1.15 (+15%) |
| `clandestine_editor` | 秘密报人 | Clandestine Editor | 正面 | 显著 | 可培养 / 全员通用 | - | 一手办地下印刷厂的能手：办报成功率+18%、耗时-30%、费用-25%、暴露-50%，思潮偏移+25%。<br>效果：`action.press.success` add_bps +1800；`action.press.time_reduction` add_bps +3000；`action.press.cost_reduction` add_bps +2500；`action.press.exposure_reduction` add_bps +5000；`action.press_ideology_shift` ×1.25 (+25%) |
| `street_demagogue` | 街头煽动家 | Street Demagogue | 双刃 | 显著 | 可培养 / 全员通用 | - | 在动荡人群中点燃怒火：竞选/煽动+15%、期票与威慑权重+20%、狂热+20，但暴露略增。<br>效果：`action.campaign.success` add_bps +1500；`negotiation.offer_weight.power` ×1.20 (+20%)；`negotiation.offer_weight.leverage` ×1.20 (+20%)；`org.leader.zeal` add_pp +20；`action.campaign.exposure_reduction` add_bps -1000 |
| `ideological_theorist` | 理论奠基人 | Ideological Theorist | 正面 | 显著 | 可培养 / 全员通用 | - | 能写出传世小册子与纲领：游说+12%、报刊思潮偏移+30%、理念筹码权重+25%。<br>效果：`action.lobby.success` add_bps +1200；`action.press_ideology_shift` ×1.30 (+30%)；`negotiation.offer_weight.ideology` ×1.25 (+25%) |
| `underground_printer` | 地下印刷通 | Underground Printer | 正面 | 常备 | 可培养 / 全员通用 | - | 熟稔油墨、蜡版与纸张调度：办报费用-20%、暴露-25%、思潮偏移+15%。<br>效果：`action.press.cost_reduction` add_bps +2000；`action.press.exposure_reduction` add_bps +2500；`action.press_ideology_shift` ×1.15 (+15%) |
| `satirical_pamphleteer` | 讽刺杂文家 | Satirical Pamphleteer | 双刃 | 常备 | 可培养 / 全员通用 | - | 笔锋如匕首刺穿官僚体面：报刊思潮偏移+20%、声望+15%，但容易被掌权者记恨。<br>效果：`action.press_ideology_shift` ×1.20 (+20%)；`action.reputation_gain` ×1.15 (+15%)；`negotiation.breach_grudge` ×1.20 (+20%) |
| `rigid_dogmatist` | 教条主义者 | Rigid Dogmatist | 负面 | 微末 | 天生 / 全员通用 | - | 逐字背诵教条却不懂变通：说服-4 pp，与异见者交涉门槛+4，但狂热+20。<br>效果：`social.persuasion` add_pp_tenths -40；`negotiation.threshold` add_points +4；`org.leader.zeal` add_pp +20 |
| `united_front_master` | 统战大师 | United Front Master | 正面 | 显著 | 可培养 / 全员通用 | - | 化敌为友、求同存异：说服+7 pp，游说+15%，理念与权力筹码权重+20%，关系增长+15%。<br>效果：`social.persuasion` add_pp_tenths +70；`action.lobby.success` add_bps +1500；`negotiation.offer_weight.ideology` ×1.20 (+20%)；`negotiation.offer_weight.power` ×1.20 (+20%)；`relation.gain` ×1.15 (+15%) |
| `soapbox_preacher` | 街头布道者 | Soapbox Preacher | 正面 | 微末 | 可培养 / 全员通用 | - | 任何广场木箱都是讲台：竞选成本降15%，人脉获取+15%，说服+3 pp。<br>效果：`action.campaign.cost_reduction` add_bps +1500；`action.contacts_gain` ×1.15 (+15%)；`social.persuasion` add_pp_tenths +30 |
| `salon_celebrity` | 沙龙名士 | Salon Celebrity | 双刃 | 常备 | 可培养 / 全员通用 | - | 上流客厅与知识界红人：声望+25%、关系增长+15%、人脉+15%，但地下隐蔽度差（暴露+10%）。<br>效果：`action.reputation_gain` ×1.25 (+25%)；`relation.gain` ×1.15 (+15%)；`action.contacts_gain` ×1.15 (+15%)；`action.infiltration.exposure_reduction` add_bps -1000 |
| `press_censor` | 书刊审查官 | Press Censor | 双刃 | 常备 | 可培养 / 全员通用 | - | 熟知违禁词条与暗语：识破欺骗+4 pp，渗透抓把柄+10%，理念共鸣极低（-30%）。<br>效果：`information.fraud_detect` add_pp_tenths +40；`action.infiltration.success` add_bps +1000；`negotiation.appetite.ideology` -30% |
| `telegraph_cipher_clerk` | 密电译员 | Cipher Clerk | 正面 | 常备 | 可培养 / 全员通用 | - | 能从海量电报截取信息：报刊/渗透暴露减20%，识破欺诈+3 pp，风险辨识+3 pp。<br>效果：`action.press.exposure_reduction` add_bps +2000；`action.infiltration.exposure_reduction` add_bps +2000；`information.fraud_detect` add_pp_tenths +30；`decision.risk_detect` add_pp_tenths +30 |
| `leaflet_distributor` | 传单撒播者 | Leaflet Distributor | 正面 | 微末 | 可培养 / 全员通用 | - | 一夜之间贴满街角：办报与动员耗时-15%，每日暴露消退加快。<br>效果：`action.press.time_reduction` add_bps +1500；`action.organize.time_reduction` add_bps +1500；`action.exposure_daily_decay` add_bps +10 |
| `mercenary_pen` | 双面笔杆子 | Mercenary Pen | 双刃 | 微末 | 可培养 / 全员通用 | - | 谁出钱就替谁写社论：物质筹码胃口+30%、办报费用-15%、理念权重-15%。<br>效果：`negotiation.appetite.material` +30%；`action.press.cost_reduction` add_bps +1500；`negotiation.offer_weight.ideology` ×0.85 (-15%) |
| `vernacular_writer` | 大众通俗作家 | Vernacular Writer | 正面 | 常备 | 可培养 / 全员通用 | - | 用贩夫走卒听得懂的话讲大道理：报刊思潮偏移+22%、人脉增长+15%。<br>效果：`action.press_ideology_shift` ×1.22 (+22%)；`action.contacts_gain` ×1.15 (+15%) |
| `heretic_prophet` | 异端先知 | Heretic Prophet | 双刃 | 显著 | 境遇 / 全员通用 | - | 提出超越时代的危险学说：理念权重+30%、报刊偏移+25%、狂热+25，但开局便惹怒主流（门槛+3）。<br>效果：`negotiation.offer_weight.ideology` ×1.30 (+30%)；`action.press_ideology_shift` ×1.25 (+25%)；`org.leader.zeal` add_pp +25；`negotiation.threshold` add_points +3 |

### 秘密斗争与地下网络（`intrigue_clandestine`，14 项）

改变渗透、搜集把柄、策反、隐蔽消退与威慑筹码效力

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `underground_courier` | 地下交通员 | Underground Courier | 正面 | 显著 | 可培养 / 全员通用 | - | 穿行封锁线如入无人之境：渗透与办报成功率+9%、耗时-25%、费用-10%、暴露-45%，日消退+15。<br>效果：`action.infiltration.success` add_bps +900；`action.infiltration.time_reduction` add_bps +2500；`action.infiltration.cost_reduction` add_bps +1000；`action.infiltration.exposure_reduction` add_bps +4500；`action.press.success` add_bps +900；`action.press.time_reduction` add_bps +2500；`action.press.cost_reduction` add_bps +1000；`action.press.exposure_reduction` add_bps +4500；`action.exposure_daily_decay` add_bps +15 |
| `labor_organizer` | 工运组织者 | Labor Organizer | 正面 | 显著 | 可培养 / 全员通用 | - | 深入车间与矿井串联：组织、渗透与游说成功率+14%、耗时-25%、费用-20%、暴露-20%。<br>效果：`action.organize.success` add_bps +1400；`action.organize.time_reduction` add_bps +2500；`action.organize.cost_reduction` add_bps +2000；`action.organize.exposure_reduction` add_bps +2000；`action.infiltration.success` add_bps +1400；`action.infiltration.time_reduction` add_bps +2500；`action.infiltration.cost_reduction` add_bps +2000；`action.infiltration.exposure_reduction` add_bps +2000；`action.lobby.success` add_bps +1400；`action.lobby.time_reduction` add_bps +2500；`action.lobby.cost_reduction` add_bps +2000；`action.lobby.exposure_reduction` add_bps +2000 |
| `kompromat_hunter` | 把柄猎手 | Kompromat Hunter | 正面 | 显著 | 可培养 / 全员通用 | - | 专盯账目漏洞与私下密约：渗透成功率+16%、耗时-15%，自身威慑筹码权重+25%。<br>效果：`action.infiltration.success` add_bps +1600；`action.infiltration.time_reduction` add_bps +1500；`negotiation.offer_weight.leverage` ×1.25 (+25%) |
| `counter_surveillance_pro` | 反侦察老手 | Counter-Surveillance | 正面 | 常备 | 可培养 / 全员通用 | - | 随时察觉暗探尾巴：所有行动暴露度减25%、每日暴露加速消退+25、风险辨识+4 pp。<br>效果：`action.any.exposure_reduction` add_bps +2500；`action.exposure_daily_decay` add_bps +25；`decision.risk_detect` add_pp_tenths +40 |
| `double_agent` | 双面间谍 | Double Agent | 双刃 | 显著 | 可培养 / 全员通用 | - | 在两派情报网中左右逢源：渗透+12%、暴露-20%、欺骗辨识+5 pp，但双方都难完全信任（初交信任-30%）。<br>效果：`action.infiltration.success` add_bps +1200；`action.infiltration.exposure_reduction` add_bps +2000；`information.fraud_detect` add_pp_tenths +50；`relation.new_contact_trust_gain` ×0.70 (-30%) |
| `shadow_assassin_tie` | 暗杀阴影 | Shadow Operative | 双刃 | 显著 | 境遇 / 全员通用 | - | 名字本身就让人夜不能寐：把柄威慑权重+30%、他人对其畏惧度+20%，但声望增长减20%。<br>效果：`negotiation.offer_weight.leverage` ×1.30 (+30%)；`negotiation.appetite.leverage` +20%；`action.reputation_gain` ×0.80 (-20%) |
| `dead_drop_specialist` | 暗号专家 | Dead-Drop Specialist | 正面 | 微末 | 可培养 / 全员通用 | - | 从不在明面留字据：渗透与办报暴露-20%，每日暴露消退+12。<br>效果：`action.infiltration.exposure_reduction` add_bps +2000；`action.press.exposure_reduction` add_bps +2000；`action.exposure_daily_decay` add_bps +12 |
| `safehouse_keeper` | 安全屋网络 | Safehouse Keeper | 正面 | 常备 | 可培养 / 全员通用 | - | 掌握一串后巷阁楼与地下室：每日暴露消退+30，行动暴露-15%，逃亡隐蔽+15%。<br>效果：`action.exposure_daily_decay` add_bps +30；`action.any.exposure_reduction` add_bps +1500；`military.desertion_stealth` add_bps +1500 |
| `wildcat_strike_spark` | 罢工火种 | Wildcat Strike Spark | 双刃 | 常备 | 可培养 / 全员通用 | - | 一声哨响就能停掉整座厂房：组织行动+12%、派系诉求推进+20%、不满+6。<br>效果：`action.organize.success` add_bps +1200；`org.demand_pace` ×1.20 (+20%)；`org.discontent_delta` add_pp +6 |
| `concession_refuge_net` | 租界庇护网 | Concession Refuge | 正面 | 常备 | 可培养 / 全员通用 | - | 借治外法权街区躲避本国军警：办报与渗透暴露-30%，日消退+15。<br>效果：`action.press.exposure_reduction` add_bps +3000；`action.infiltration.exposure_reduction` add_bps +3000；`action.exposure_daily_decay` add_bps +15 |
| `loose_lipped_informer` | 泄密叛徒 | Loose-Lipped | 负面 | 微末 | 境遇 / 全员通用 | `secrecy_nerve` | 酒后或受压时管不住嘴：所有行动暴露度增加25%，把柄威慑极易吓住他（+40%）。<br>效果：`action.any.exposure_reduction` add_bps -2500；`negotiation.appetite.leverage` +40% |
| `iron_jawed_martyr` | 铁嘴死士 | Iron-Jawed | 正面 | 显著 | 可培养 / 全员通用 | `secrecy_nerve` | 严刑之下绝不吐字：威慑把柄胃口-45%（极难威胁），抗中断+7 pp，暴露消退+10。<br>效果：`negotiation.appetite.leverage` -45%；`stress.interruption` add_pp_tenths +70；`action.exposure_daily_decay` add_bps +10 |
| `passport_forger` | 伪造证件手 | Document Forger | 正面 | 常备 | 可培养 / 全员通用 | - | 通行证与商号介绍信以假乱真：渗透费用-20%、暴露-25%、逃兵脱逃隐蔽+20%。<br>效果：`action.infiltration.cost_reduction` add_bps +2000；`action.infiltration.exposure_reduction` add_bps +2500；`military.desertion_stealth` add_bps +2000 |
| `black_market_arms_dealer` | 黑市军火商 | Arms Smuggler | 双刃 | 常备 | 可培养 / 全员通用 | - | 绕过官仓弄来步枪弹药：策反/渗透+10%、游击截流+15%，但暴露+15%且易招忌。<br>效果：`action.infiltration.success` add_bps +1000；`military.guerrilla_intercept` add_bps +1500；`action.infiltration.exposure_reduction` add_bps -1500 |

### 军事服役、统帅与战地（`military_warfare`，16 项）

影响战地伤亡存活、服役资历、军中交涉门槛与游击/逃亡

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `veteran` | 军旅 | Veteran | 双刃 | 常备 | 履历 / 全员通用 | - | 确有正式服役履历：相关军务计划执行+4个百分点，战地生存+6%。<br>效果：`plan.military_relevant` add_pp_tenths +40；`military.battle_survival` add_bps +600 |
| `military_contacts` | 军中人脉 | Military Contacts | 正面 | 显著 | 可培养 / 全员通用 | - | 军营里有旧部与同窗：渗透与竞选+10%、耗时-15%、费用-10%、暴露-25%，军中交涉门槛-3。<br>效果：`action.infiltration.success` add_bps +1000；`action.infiltration.time_reduction` add_bps +1500；`action.infiltration.cost_reduction` add_bps +1000；`action.infiltration.exposure_reduction` add_bps +2500；`action.campaign.success` add_bps +1000；`action.campaign.time_reduction` add_bps +1500；`action.campaign.cost_reduction` add_bps +1000；`action.campaign.exposure_reduction` add_bps +2500；`military.bargain_threshold` add_points -3 |
| `battlefield_survivor` | 战地老兵 | Battlefield Survivor | 正面 | 常备 | 履历 / 全员通用 | - | 在绞肉机战线摸出保命门道：战地存活率+15%、军功资历获取+10%、士气保持+5%。<br>效果：`military.battle_survival` add_bps +1500；`military.merit_gain` ×1.10 (+10%)；`military.morale_retention` add_bps +500 |
| `trench_ghost` | 堑壕幽灵 | Trench Ghost | 正面 | 显著 | 履历 / 全员通用 | - | 炮火掩护下总能摸到侧翼或保住性命：战地存活+20%、游击截流+12%、暴露-15%。<br>效果：`military.battle_survival` add_bps +2000；`military.guerrilla_intercept` add_bps +1200；`action.any.exposure_reduction` add_bps +1500 |
| `shellproof_nerves` | 炮火免疫神经 | Shellproof Nerves | 正面 | 显著 | 天生 / 全员通用 | - | 炮弹落地也不眨眼：抗中断+8 pp，紧迫决断+5 pp，军团士气保持+10%。<br>效果：`stress.interruption` add_pp_tenths +80；`decision.deadline` add_pp_tenths +50；`military.morale_retention` add_bps +1000 |
| `quartermaster_mind` | 后勤管家 | Quartermaster | 正面 | 常备 | 可培养 / 全员通用 | - | 清楚每一箱弹药和口粮的去向：军事计划+5 pp，军饷与采办漏损-6%，商业谈判+3 pp。<br>效果：`plan.military_relevant` add_pp_tenths +50；`org.tax_leakage` add_bps -600；`commerce.negotiation` add_pp_tenths +30 |
| `blocking_commissar` | 铁血督战官 | Blocking Commissar | 双刃 | 常备 | 可培养 / 全员通用 | - | 后退一步即军法处置：军团士气保持+15%、效率+6%，但士兵不满+10、哗变压力加快。<br>效果：`military.morale_retention` add_bps +1500；`org.efficiency` add_bps +600；`org.discontent_delta` add_pp +10 |
| `guerrilla_fox` | 游击之狐 | Guerrilla Fox | 正面 | 显著 | 可培养 / 全员通用 | - | 专打敌后铁路与孤立据点：敌后补给截流+25%、地下行动暴露-25%、战地存活+10%。<br>效果：`military.guerrilla_intercept` add_bps +2500；`action.infiltration.exposure_reduction` add_bps +2500；`military.battle_survival` add_bps +1000 |
| `mutiny_agitator` | 哗变煽动者 | Mutiny Agitator | 双刃 | 常备 | 可培养 / 全员通用 | - | 欠饷断粮时最先点燃兵变：组织控制力+15%、士兵不满加速+20%、军中威慑权重+15%。<br>效果：`org.influence_gain` ×1.15 (+15%)；`org.demand_pace` ×1.20 (+20%)；`negotiation.offer_weight.leverage` ×1.15 (+15%) |
| `deserter_stigma` | 逃兵污点 | Deserter Stigma | 负面 | 微末 | 境遇 / 全员通用 | - | 曾在战线擅离职守：正规军交涉门槛+6、把柄威慑更痛（+30%），但逃亡隐蔽反倒熟门熟路。<br>效果：`military.bargain_threshold` add_points +6；`negotiation.appetite.leverage` +30%；`military.desertion_stealth` add_bps +1000 |
| `general_staff_graduate` | 参谋学院派 | Staff Academy Graduate | 正面 | 显著 | 可培养 / 全员通用 | - | 沙盘推演与兵棋调度科班出身：军事与普通计划+7 pp，组织协调+5 pp。<br>效果：`plan.resolution` add_pp_tenths +70；`plan.military_relevant` add_pp_tenths +70；`organization.coordination` add_pp_tenths +50 |
| `cavalry_dash` | 骑兵突击魂 | Cavalry Dash | 双刃 | 常备 | 天生 / 全员通用 | - | 迷信一往无前的冲击：紧迫执行+6 pp、军功资历+15%，但风险辨识-4 pp。<br>效果：`decision.deadline` add_pp_tenths +60；`military.merit_gain` ×1.15 (+15%)；`decision.risk_detect` add_pp_tenths -40 |
| `scorched_earth_executor` | 焦土执行者 | Scorched Earth | 双刃 | 常备 | 境遇 / 全员通用 | - | 撤退时炸毁铁路工厂毫不动容：军事效率+5%，但当地居民不满+15、民心极度对立。<br>效果：`org.efficiency` add_bps +500；`org.discontent_delta` add_pp +15；`relation.gain` ×0.85 (-15%) |
| `soldiers_beloved_officer` | 爱兵如子 | Beloved Officer | 正面 | 显著 | 可培养 / 全员通用 | - | 与士卒同吃糙饭、抢着背伤员：士气保持+15%、降低不满-10、感恩+20、服役晋升门槛-2。<br>效果：`military.morale_retention` add_bps +1500；`org.discontent_delta` add_pp -10；`org.leader.gratitude` add_pp +20；`military.bargain_threshold` add_points -2 |
| `warlord_retainer_chief` | 军阀私兵主 | Warlord Retainer | 双刃 | 常备 | 履历 / 全员通用 | - | 靠发饷赏银维系私人部队：物质筹码胃口+30%、军事指令门槛-3，但贪腐漏损+8%。<br>效果：`negotiation.appetite.material` +30%；`military.bargain_threshold` add_points -3；`org.tax_leakage` add_bps +800 |
| `field_medic_hand` | 战地医护熟手 | Field Medic | 正面 | 常备 | 可培养 / 全员通用 | - | 在炮火下保住断肢与感染士兵的性命：日恢复+15%，伤病永久损失-15%，战地存活+8%。<br>效果：`health.daily_recovery` ×1.15 (+15%)；`injury.permanent_loss` ×0.85 (-15%)；`military.battle_survival` add_bps +800 |

### 外交与跨国秩序（`diplomacy_international`，10 项）

塑造条约谈判、外债斡旋、多语沟通与跨境协作

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `career_diplomat` | 职业外交官 | Career Diplomat | 正面 | 显著 | 可培养 / 全员通用 | - | 老练的外交礼仪与条约起草者：说服+6 pp，反价余地+3，关系积累+15%，语言学习+15%。<br>效果：`social.persuasion` add_pp_tenths +60；`negotiation.counteroffer_margin` add_points +3；`relation.gain` ×1.15 (+15%)；`learning.language` ×1.15 (+15%) |
| `treaty_calculator` | 条约精算师 | Treaty Calculator | 正面 | 常备 | 可培养 / 全员通用 | - | 逐字抠清关税、租界与赔款条款：商业谈判+5 pp、识破欺诈+5 pp、物质权重+10%。<br>效果：`commerce.negotiation` add_pp_tenths +50；`information.fraud_detect` add_pp_tenths +50；`negotiation.offer_weight.material` ×1.10 (+10%) |
| `colonial_proconsul` | 殖民总督做派 | Colonial Proconsul | 双刃 | 常备 | 履历 / 全员通用 | - | 习惯用炮舰与总督令压人：权力权重+15%、组织效率+5%，但激起地方不满+10、说服-3 pp。<br>效果：`negotiation.offer_weight.power` ×1.15 (+15%)；`org.efficiency` add_bps +500；`org.discontent_delta` add_pp +10；`social.persuasion` add_pp_tenths -30 |
| `internationalist_envoy` | 国际主义者 | Internationalist | 双刃 | 常备 | 可培养 / 全员通用 | `national_stance` | 跨越国界联络工人与进步团体：多语学习+25%、理念权重+15%、办报偏移+15%，受沙文派排斥。<br>效果：`learning.language` ×1.25 (+25%)；`negotiation.offer_weight.ideology` ×1.15 (+15%)；`action.press_ideology_shift` ×1.15 (+15%) |
| `chauvinist_hawk` | 民族沙文主义者 | Chauvinist Hawk | 双刃 | 常备 | 天生 / 全员通用 | `national_stance` | 煽动排外与强硬扩张：狂热+25、竞选+10%、军人交涉门槛-2，但外语学习-25%、他国交涉门槛+4。<br>效果：`org.leader.zeal` add_pp +25；`action.campaign.success` add_bps +1000；`learning.language` ×0.75 (-25%)；`negotiation.threshold` add_points +4 |
| `multilingual_interpreter` | 通晓多语 | Multilingual Interpreter | 正面 | 常备 | 可培养 / 全员通用 | - | 能直接阅读并翻译多国电报与合同：学习语言+35%，人脉增长+12%，说服+3 pp。<br>效果：`learning.language` ×1.35 (+35%)；`action.contacts_gain` ×1.12 (+12%)；`social.persuasion` add_pp_tenths +30 |
| `sovereign_debt_broker` | 外债斡旋人 | Sovereign Debt Broker | 正面 | 显著 | 可培养 / 全员通用 | - | 周旋于国际银团与财政部之间：信贷信任+20、商业行动+12%、物质筹码权重+15%。<br>效果：`commerce.credit_trust` add_pp +20；`action.business.success` add_bps +1200；`negotiation.offer_weight.material` ×1.15 (+15%) |
| `extraterritorial_fixer` | 领事特权通 | Consular Fixer | 双刃 | 常备 | 可培养 / 全员通用 | - | 深谙领事裁判权与租界灰区：商业与渗透暴露-20%、人脉+15%，但引发民族不满+5。<br>效果：`action.business.exposure_reduction` add_bps +2000；`action.infiltration.exposure_reduction` add_bps +2000；`action.contacts_gain` ×1.15 (+15%)；`org.discontent_delta` add_pp +5 |
| `secret_treaty_architect` | 秘密协定推手 | Secret Treaty Architect | 双刃 | 显著 | 可培养 / 全员通用 | - | 桌面之下敲定密约：权力期票与威慑权重+15%，暴露-20%，违约被揭露时记恨+50%。<br>效果：`negotiation.offer_weight.power` ×1.15 (+15%)；`negotiation.offer_weight.leverage` ×1.15 (+15%)；`action.any.exposure_reduction` add_bps +2000；`negotiation.breach_grudge` ×1.50 (+50%) |
| `exile_comintern_link` | 流亡国际联络人 | Exile Networker | 正面 | 常备 | 可培养 / 全员通用 | - | 联络各国流亡支部与印刷所：地下交通暴露-20%，办报与组织+10%，人脉+15%。<br>效果：`action.any.exposure_reduction` add_bps +2000；`action.press.success` add_bps +1000；`action.organize.success` add_bps +1000；`action.contacts_gain` ×1.15 (+15%) |

### 科技试制与知识扩散（`science_invention`，10 项）

加速技术研发、工艺改良与试制蓝图洞察

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `mechanical_tinkerer` | 机械巧匠 | Mechanical Tinkerer | 正面 | 常备 | 可培养 / 全员通用 | - | 动手改装齿轮与锅炉：研发速度+12%、工作实践+15%、办厂成本-8%。<br>效果：`tech.research_speed` add_bps +1200；`learning.work` ×1.15 (+15%)；`commerce.workshop_cost` ×0.92 (-8%) |
| `chemical_experimenter` | 化学实验狂 | Chemical Experimenter | 双刃 | 常备 | 可培养 / 全员通用 | - | 在烧瓶与硝化槽边试错：研发速度+18%、技术洞察，但偶尔伤身（健康上限-15）。<br>效果：`tech.research_speed` add_bps +1800；`tech.prototype_insight` = 开启；`health.creation_ceiling` add_scale -15 |
| `ordnance_designer` | 军工设计局灵魂 | Ordnance Designer | 正面 | 显著 | 可培养 / 全员通用 | - | 能把内燃机、履带和火炮拼成新武器：研发速度+15%、军务计划+5 pp、原型洞察。<br>效果：`tech.research_speed` add_bps +1500；`plan.military_relevant` add_pp_tenths +50；`tech.prototype_insight` = 开启 |
| `agronomy_reformer` | 农艺改良家 | Agronomy Reformer | 正面 | 常备 | 可培养 / 全员通用 | - | 钻研良种轮作与化肥：研发速度+10%、作坊与农垦成本-10%、降低地方不满-5。<br>效果：`tech.research_speed` add_bps +1000；`commerce.workshop_cost` ×0.90 (-10%)；`org.discontent_delta` add_pp -5 |
| `metallurgy_master` | 冶金行家 | Metallurgy Master | 正面 | 常备 | 可培养 / 全员通用 | - | 精通平炉炼钢与合金配比：研发速度+12%、设厂成本-12%、工作实践+10%。<br>效果：`tech.research_speed` add_bps +1200；`commerce.workshop_cost` ×0.88 (-12%)；`learning.work` ×1.10 (+10%) |
| `electrical_pioneer` | 电气先驱 | Electrical Pioneer | 正面 | 显著 | 可培养 / 全员通用 | - | 走在1900年发电与无线电前沿：研发速度+18%、学习+12%、原型洞察。<br>效果：`tech.research_speed` add_bps +1800；`learning.any` ×1.12 (+12%)；`tech.prototype_insight` = 开启 |
| `medical_innovator` | 医学革新者 | Medical Innovator | 正面 | 显著 | 可培养 / 全员通用 | - | 推广消毒与血清疗法：自身与随行恢复+25%、疾病伤害-25%、研发速度+10%。<br>效果：`health.daily_recovery` ×1.25 (+25%)；`disease.damage` ×0.75 (-25%)；`tech.research_speed` add_bps +1000 |
| `blueprint_smuggler` | 图纸窃取者 | Blueprint Smuggler | 双刃 | 常备 | 可培养 / 全员通用 | - | 跳过漫长摸索直接弄来他国蓝图：研发速度+14%、渗透+12%、曝光风险+10%。<br>效果：`tech.research_speed` add_bps +1400；`action.infiltration.success` add_bps +1200；`action.infiltration.exposure_reduction` add_bps -1000 |
| `academic_authority` | 学术权威 | Academic Authority | 正面 | 显著 | 履历 / 全员通用 | - | 著作等身的院系泰斗：学习速度+15%、游说+10%、声望+20%、研发+10%。<br>效果：`learning.any` ×1.15 (+15%)；`action.lobby.success` add_bps +1000；`action.reputation_gain` ×1.20 (+20%)；`tech.research_speed` add_bps +1000 |
| `tech_evangelist` | 技术布道者 | Tech Evangelist | 正面 | 常备 | 可培养 / 全员通用 | - | 善于把新工艺推广到各地工场：报刊与游说+10%、组织效率+5%、研发+8%。<br>效果：`action.press.success` add_bps +1000；`action.lobby.success` add_bps +1000；`org.efficiency` add_bps +500；`tech.research_speed` add_bps +800 |

### 破局金手指与意志遗产（`golden_finger_legacy`，12 项）

玩家专属破局能力与跨代意志继承烙印

| ID | 中文名 | 英文名 | 极性 | 阶位 | 获取/适用范围 | 互斥组 | 描述与核心效果 |
|---|---|---|---|---|---|---|---|
| `transparent_insight` | 明牌洞察 | Transparent Insight | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局核心：在四筹码天平上直接看穿交涉对象的4项胃口倍率、底线门槛与性格弱点；识破欺诈+8 pp。<br>效果：`negotiation.reveal_npc_appetite` = 开启；`information.fraud_detect` add_pp_tenths +80；`decision.risk_detect` add_pp_tenths +50；`succession.heir_imprint` = 开启 |
| `zeitgeist_catalyst` | 时代弄潮儿 | Zeitgeist Catalyst | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：你的理念共鸣在天平上自带1.75倍权重，游说与办报思潮偏移+35%。<br>效果：`negotiation.offer_weight.ideology` ×1.75 (+75%)；`action.press_ideology_shift` ×1.35 (+35%)；`action.lobby.success` add_bps +1500；`succession.heir_imprint` = 开启 |
| `empty_handed_broker` | 空手套白狼 | Empty-Handed Broker | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：在权力期票与人情交换上自带1.70倍说服权重（不凭空印钱），商业与人脉谈判+8 pp。<br>效果：`negotiation.offer_weight.power` ×1.70 (+70%)；`commerce.negotiation` add_pp_tenths +80；`social.persuasion` add_pp_tenths +80；`succession.heir_imprint` = 开启 |
| `mass_line_mobilizer` | 群众路线 | Mass-Line Mobilizer | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：从农工草根迅速拉起骨干班底——组织动员+25%、耗时-30%、控制力增长+50%。<br>效果：`action.organize.success` add_bps +2500；`action.organize.time_reduction` add_bps +3000；`org.influence_gain` ×1.50 (+50%)；`succession.heir_imprint` = 开启 |
| `iron_will_protagonist` | 钢铁意志 | Iron Will | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：抗中断+12 pp，日恢复+25%，永久伤损-25%，压低无意义战地随机暴毙风险-30%。<br>效果：`stress.interruption` add_pp_tenths +120；`health.daily_recovery` ×1.25 (+25%)；`injury.permanent_loss` ×0.75 (-25%)；`mortality.risk` ×0.70 (-30%)；`succession.heir_imprint` = 开启 |
| `historical_foresight` | 历史先见 | Historical Foresight | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：在条件尚不完备时提前看见试制蓝图，研发速度+25%，学习+20%，计划推演+8 pp。<br>效果：`tech.prototype_insight` = 开启；`tech.research_speed` add_bps +2500；`learning.any` ×1.20 (+20%)；`plan.resolution` add_pp_tenths +80；`succession.heir_imprint` = 开启 |
| `tribune_of_the_people` | 天命演说 | Tribune of the People | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：极强的个人号召力——说服+10 pp、竞选耗时-30%、理念与期票权重各+45%。<br>效果：`social.persuasion` add_pp_tenths +100；`action.campaign.time_reduction` add_bps +3000；`negotiation.offer_weight.ideology` ×1.45 (+45%)；`negotiation.offer_weight.power` ×1.45 (+45%)；`succession.heir_imprint` = 开启 |
| `clandestine_architect` | 密网宗师 | Clandestine Architect | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：渗透/把柄/策反成功率+22%、暴露-40%、把柄威慑权重+50%，每日暴露迅速消退。<br>效果：`action.infiltration.success` add_bps +2200；`action.infiltration.exposure_reduction` add_bps +4000；`negotiation.offer_weight.leverage` ×1.50 (+50%)；`action.exposure_daily_decay` add_bps +30；`succession.heir_imprint` = 开启 |
| `born_commander` | 将星降世 | Born Commander | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：大头兵或基层军官破局王牌——战地存活+25%、军功资历+50%、军中交涉门槛-4。<br>效果：`military.battle_survival` add_bps +2500；`military.merit_gain` ×1.50 (+50%)；`military.bargain_threshold` add_points -4；`plan.military_relevant` add_pp_tenths +80；`succession.heir_imprint` = 开启 |
| `class_breaker` | 阶层跃迁者 | Class Breaker | 正面 | 破局金手指 | 破局开局可选 / 仅主角/继承人 | - | 玩家破局：出身低微也能跨行成事——所有行动费用-25%、办厂成本-20%、学习与实践各+20%。<br>效果：`action.any.cost_reduction` add_bps +2500；`commerce.workshop_cost` ×0.80 (-20%)；`learning.any` ×1.20 (+20%)；`learning.work` ×1.20 (+20%)；`succession.heir_imprint` = 开启 |
| `martyrs_torch` | 烈士遗志 | Martyr's Torch | 正面 | 破局金手指 | 意志传承 / 仅主角/继承人 | - | 前任在政治斗争或战火中殉道后留下的火种：政治威望+3、理念权重+40%、组织动员+15%。<br>效果：`succession.martyr_prestige` add_points +3；`negotiation.offer_weight.ideology` ×1.40 (+40%)；`action.organize.success` add_bps +1500；`succession.heir_imprint` = 开启 |
| `heir_of_the_cause` | 衣钵传人 | Heir of the Cause | 正面 | 破局金手指 | 意志传承 / 仅主角/继承人 | - | 亲近圈意志继承人烙印：承接前任政治遗产、组织控制力增长+25%、全行动成功率+8%。<br>效果：`org.influence_gain` ×1.25 (+25%)；`action.any.success` add_bps +800；`relation.gain` ×1.10 (+10%)；`succession.heir_imprint` = 开启 |

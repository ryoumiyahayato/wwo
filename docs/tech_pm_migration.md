# 生产科技基点迁移清单

基线为 `005da228`。[原科技树](../data/world_map/historical/tech_tree_1900.json)有 48 项科技涉及生产，合计 49 条加成。工业产能 14 条，生产效率 21 条，作物产量 14 条。`synthetic_nitrogen` 同时占两列。下表数字单位为基点，100 基点相当于 1%。

## 已有代码路径

1. [formal_tech.rs](../rust/strategic-host/src/formal_tech.rs#L185) 汇总开局和截至指定日已完成科技的 `modifiers`。
2. [economic_population.rs](../rust/strategic-host/src/formal_bootstrap/economic_population.rs#L84) 按市场内各所有者份额加权，除以 10,000 后写入 `efficiency`、`industry`、`crops`。
3. [formal_macro/local.rs](../rust/strategic-host/src/formal_macro/local.rs#L1354) 将效率和行业加成乘入统计产能。[market_production.rs](../rust/strategic-host/src/formal_enterprise/market_production.rs#L106) 用效率和作物加成折算初级品工时。
4. [settlement.rs](../rust/strategic-host/src/formal_enterprise/settlement.rs#L224) 按生产率反算班组人数并向上取整。农业取作物项，加工取工业项，采掘只取通用效率。

迁移时按厂址选择一条计算路径。已使用 PM 表的厂址应直接读取工种人数、班次、投入和可售产出，移除上述三类科技乘数，避免重复计入。危机、组织、运输、健康、税务等独立因素须分别处理。本次保留既有公式及原数据。

## 完整清单

最后一列列出 [PM 目录](../data/alpha/tech_pm_1900_1925.json) 的直接前置关系。同一工艺可能还需要其他科技。标记“待迁移”的行只有设计去向，不授予新工艺。旧科技树中的 27 条运输能力加成不在这三类生产加成中。`meat_inspection` 只在原树提供人口健康效果，在 PM 目录同时作为肉皮路线的采用条件。

| 科技 ID | 名称 | 工业产能 | 生产效率 | 作物产量 | 直接解锁的 PM 或待迁移去向 |
|---|---|---:|---:|---:|---|
| `ironworks` | 近代高炉炼铁 | +180 | — | — | `steelworks`、`steelworks.puddling`、`steelworks.converter`、`steelworks.open_hearth`、`steelworks.electric_arc`、`coal_mine`、`iron_mine`、`copper_mine`、`coke_works` |
| `turbine_generation` | 汽轮发电机组 | +120 | — | — | `thermal_power.turbine` |
| `metric_standards` | 公制长度基准传递 | — | +40 | — | 待迁移。量块校准的前置。精加工按机床、量具和技师列账。 |
| `abrasive_wheels` | 碳化硅磨料加工 | — | +65 | — | 待迁移。磨料精加工。按磨耗件与返工废料列账。 |
| `synthetic_graphite` | 电炉人造石墨 | +70 | — | — | `steelworks.electric_arc` |
| `electrolytic_aluminium` | 电解炼铝 | +105 | — | — | 待迁移。电解铝。缺铝土矿及铝商品，暂缓。 |
| `gauge_blocks` | 组合量块校准 | — | +70 | — | `machine_works.assembly` |
| `process_air_control` | 车间空气调湿 | — | +70 | — | `paper_mill.electric`、`cotton_mill.electric` |
| `thermionic_diode` | 热电子整流管 | +45 | — | — | 待迁移。整流设备装配。缺电子元件商品，暂缓。 |
| `froth_flotation` | 泡沫浮选选矿 | — | +90 | — | 待迁移。铜矿浮选。需区分原矿与精矿。 |
| `foundry_reference_samples` | 铸铁成分标准样品 | — | +55 | — | `steelworks.open_hearth` |
| `phenolic_moulding` | 酚醛树脂模塑 | +90 | — | — | 待迁移。酚醛模塑件。需定义树脂与零件用途。 |
| `self_aligning_bearings` | 调心球轴承 | — | +75 | — | `wool_mill.electric` |
| `electrostatic_collection` | 工业烟尘静电捕集 | — | +60 | — | 待迁移。水泥窑收尘回用。按捕集物和用电量列账。 |
| `moving_assembly` | 移动装配线 | — | +220 | — | `machine_works.assembly`、`machine_works.inspected` |
| `stainless_steel` | 耐蚀铬钢冶炼 | +90 | — | — | 待迁移。铬钢冶炼。需先补合金原料与钢种。 |
| `refinery_cracking` | 炼油厂热裂化 | +100 | — | — | 待迁移。热裂化炼油。按油品及残余分别计量。 |
| `telephone_repeaters` | 长途电话电子管中继 | — | +55 | — | 待迁移。转交通信服务目录，取消对一般生产的影响。 |
| `crystal_analysis` | X射线晶体结构分析 | — | +50 | — | 待迁移。材料检验。需有检验用工和废品去向。 |
| `centrifugal_chillers` | 离心式集中制冷 | +85 | — | — | `farm_livestock.chilled` |
| `statistical_process_control` | 生产质量控制图 | — | +95 | — | `machine_works.inspected` |
| `electrical_recording` | 唱片电气录音 | +50 | — | — | 待迁移。录音服务。无录音商品，暂缓。 |
| `field_trials` | 农事试验站与田间对照 | — | — | +100 | `farm_wheat` |
| `mendelian_breeding` | 孟德尔作物杂交育种 | — | — | +140 | 待迁移。育种制种。按良种、留种和田间工时列账。 |
| `qanat_irrigation` | 坎儿井自流灌溉 | — | — | +95 | 待迁移。自流灌溉。需水源和维护工时约束。 |
| `soil_survey` | 农业土壤调查制图 | — | — | +75 | 待迁移。分区施肥的研究前置。按地块列肥料和工时。 |
| `seed_testing` | 种子纯度与发芽检验 | — | — | +65 | 待迁移。种子筛检。按合格种、淘汰种列账。 |
| `cream_separator` | 乳品离心分离 | — | +70 | — | 待迁移。乳脂分离。需同时计入脱脂乳去向。 |
| `butterfat_testing` | 收奶乳脂定量检验 | — | +40 | — | `farm_livestock`、`farm_livestock.dairy`、`farm_livestock.chilled` |
| `early_wheat` | 短生育期春小麦选育 | — | — | +95 | 待迁移。早熟春麦。需接入生长期和收获季节。 |
| `synthetic_nitrogen` | 合成氨氮肥工业 | +50 | — | +240 | `chemical_works.haber`、`farm_wheat.tractor`、`farm_wheat.precision` |
| `farm_extension` | 农业试验与推广网络 | — | — | +95 | 待迁移。保留知识传播，移除所有农场的统一增产。 |
| `grain_grading` | 商品谷物统一分级 | — | +65 | — | 待迁移。谷物分级。需区分各等级去向。 |
| `farm_tractors` | 批量制造农用拖拉机 | — | — | +110 | `farm_wheat.tractor`、`farm_wheat.precision` |
| `double_cross_maize` | 玉米双交制种 | — | — | +120 | 待迁移。玉米制种与播种。需区分亲本和商品玉米。 |
| `row_crop_tractors` | 中耕作物通用拖拉机 | — | — | +85 | 待迁移。中耕作物机械化。按燃料、维修和驾驶岗位列账。 |
| `experimental_plot_statistics` | 田间试验方差分析 | — | — | +80 | `farm_wheat.precision` |
| `machine_tools` | 机床与互换零件 | — | +60 | — | `steelworks.converter`、`chemical_works.solvay`、`paper_mill`、`paper_mill.electric`、`machine_works`、`coal_mine.electric`、`iron_mine.electric`、`copper_mine.electric`、`coke_works.recovery`、`cotton_mill`、`wool_mill`、`cement_works`、`cement_works.jute_sacks` |
| `electric_generators` | 发电机与城市供电 | +45 | — | — | `thermal_power`、`thermal_power.diesel` |
| `ac_distribution` | 交流输配电 | +60 | — | — | `steelworks.electric_arc`、`paper_mill.electric`、`coal_mine.electric`、`iron_mine.electric`、`copper_mine.electric`、`cotton_mill.electric`、`wool_mill.electric`、`cement_works.jute_sacks` |
| `chemical_processing` | 基础化工与染料工艺 | — | +55 | — | `chemical_works`、`chemical_works.leblanc`、`chemical_works.solvay`、`coke_works.recovery` |
| `petroleum_distillation` | 石油分馏炼制 | +55 | — | — | 待迁移。分馏炼制。按原油和各馏分列账。 |
| `internal_combustion` | 四冲程内燃机 | — | +65 | — | 待迁移。压燃机和拖拉机的研究前置。燃料与机修在终端工艺列账。 |
| `compression_ignition` | 实用压燃柴油机 | — | +60 | — | `thermal_power.diesel` |
| `thermionic_triode` | 三极管信号放大 | — | +45 | — | 待迁移。放大器装配。缺电子元件商品，暂缓。 |
| `high_pressure_catalysis` | 工业高压催化设备 | — | +55 | — | `chemical_works.haber` |
| `mechanical_reaping` | 畜力收割与脱粒机械 | — | — | +65 | `farm_wheat.reaper` |
| `superphosphate` | 过磷酸钙施肥 | — | — | +65 | `farm_wheat.reaper` |

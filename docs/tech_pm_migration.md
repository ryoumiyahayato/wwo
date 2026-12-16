# 生产科技基点迁移清单

下表记录 P72 提交 82622857 的历史值。48 项科技共有 49 条生产加成。其中工业产能 14 条，生产效率 21 条，作物产量 14 条。`synthetic_nitrogen` 同时占两列。100 基点相当于 1%。

## P76 与 491-B 迁移结果

[科技树](../data/world_map/historical/tech_tree_1900.json) 已删除这 49 条加成。[科技系统](../rust/strategic-host/src/formal_tech.rs) 不再接受这三类字段。统计市场、上游直供、工厂排班均已取消对应乘数。491-B 同时取消了工艺前置科技通过科研首报获得的 5% 工业加成。组织、运输、健康和税务仍走原有独立规则。

[生产日结](../rust/strategic-host/src/formal_enterprise/production_methods.rs) 按目录中的 `requires` 和可用年份筛选工艺。P76 接入 23 项。491-B 按现有商品与工艺增补 17 项，合计 40 项。其余 8 项仍待迁移。[工艺说明](tech_pm.md) 列出物量、工价、投资和停工口径。

## 完整清单

最后一列列出 [PM 目录](../data/alpha/tech_pm_1900_1925.json) 的直接前置关系。同一工艺可能还需要其他科技。标记“待迁移”的行只有设计去向，不授予新工艺。旧科技树中的 27 条运输能力加成不在这三类生产加成中。`meat_inspection` 只在原树提供人口健康效果，在 PM 目录同时作为肉皮路线的采用条件。

| 科技 ID | 名称 | 工业产能 | 生产效率 | 作物产量 | 直接解锁的 PM 或待迁移去向 |
|---|---|---:|---:|---:|---|
| `ironworks` | 近代高炉炼铁 | +180 | — | — | `steelworks`、`steelworks.puddling`、`steelworks.converter`、`steelworks.open_hearth`、`steelworks.electric_arc`、`coal_mine`、`iron_mine`、`copper_mine`、`coke_works`、`steelworks.inspected` |
| `turbine_generation` | 汽轮发电机组 | +120 | — | — | `thermal_power.turbine` |
| `metric_standards` | 公制长度基准传递 | — | +40 | — | `machine_works.ground` |
| `abrasive_wheels` | 碳化硅磨料加工 | — | +65 | — | `machine_works.ground` |
| `synthetic_graphite` | 电炉人造石墨 | +70 | — | — | `steelworks.electric_arc` |
| `electrolytic_aluminium` | 电解炼铝 | +105 | — | — | 待迁移。电解铝。缺铝土矿及铝商品，暂缓。 |
| `gauge_blocks` | 组合量块校准 | — | +70 | — | `machine_works.assembly` |
| `process_air_control` | 车间空气调湿 | — | +70 | — | `paper_mill.electric`、`cotton_mill.electric` |
| `thermionic_diode` | 热电子整流管 | +45 | — | — | 待迁移。整流设备装配。缺电子元件商品，暂缓。 |
| `froth_flotation` | 泡沫浮选选矿 | — | +90 | — | `copper_mine.flotation` |
| `foundry_reference_samples` | 铸铁成分标准样品 | — | +55 | — | `steelworks.open_hearth` |
| `phenolic_moulding` | 酚醛树脂模塑 | +90 | — | — | 待迁移。酚醛模塑件。需定义树脂与零件用途。 |
| `self_aligning_bearings` | 调心球轴承 | — | +75 | — | `wool_mill.electric` |
| `electrostatic_collection` | 工业烟尘静电捕集 | — | +60 | — | `cement_works.precipitator` |
| `moving_assembly` | 移动装配线 | — | +220 | — | `machine_works.assembly`、`machine_works.inspected` |
| `stainless_steel` | 耐蚀铬钢冶炼 | +90 | — | — | 待迁移。铬钢冶炼。需先补合金原料与钢种。 |
| `refinery_cracking` | 炼油厂热裂化 | +100 | — | — | `oil_refinery.cracking` |
| `telephone_repeaters` | 长途电话电子管中继 | — | +55 | — | 待迁移。转交通信服务目录，取消对一般生产的影响。 |
| `crystal_analysis` | X射线晶体结构分析 | — | +50 | — | `steelworks.inspected` |
| `centrifugal_chillers` | 离心式集中制冷 | +85 | — | — | `farm_livestock.chilled` |
| `statistical_process_control` | 生产质量控制图 | — | +95 | — | `machine_works.inspected` |
| `electrical_recording` | 唱片电气录音 | +50 | — | — | 待迁移。录音服务。无录音商品，暂缓。 |
| `field_trials` | 农事试验站与田间对照 | — | — | +100 | `farm_wheat`、`farm_maize` |
| `mendelian_breeding` | 孟德尔作物杂交育种 | — | — | +140 | `farm_wheat.spring` |
| `qanat_irrigation` | 坎儿井自流灌溉 | — | — | +95 | 待迁移。自流灌溉。需水源和维护工时约束。 |
| `soil_survey` | 农业土壤调查制图 | — | — | +75 | `farm_wheat.zoned` |
| `seed_testing` | 种子纯度与发芽检验 | — | — | +65 | `farm_maize.hybrid`、`farm_wheat.screened` |
| `cream_separator` | 乳品离心分离 | — | +70 | — | `farm_livestock.separated` |
| `butterfat_testing` | 收奶乳脂定量检验 | — | +40 | — | `farm_livestock`、`farm_livestock.dairy`、`farm_livestock.chilled`、`farm_livestock.separated` |
| `early_wheat` | 短生育期春小麦选育 | — | — | +95 | `farm_wheat.spring` |
| `synthetic_nitrogen` | 合成氨氮肥工业 | +50 | — | +240 | `chemical_works.haber`、`farm_wheat.tractor`、`farm_wheat.precision` |
| `farm_extension` | 农业试验与推广网络 | — | — | +95 | `farm_wheat.zoned` |
| `grain_grading` | 商品谷物统一分级 | — | +65 | — | `farm_wheat.graded` |
| `farm_tractors` | 批量制造农用拖拉机 | — | — | +110 | `farm_wheat.tractor`、`farm_wheat.precision` |
| `double_cross_maize` | 玉米双交制种 | — | — | +120 | `farm_maize.hybrid` |
| `row_crop_tractors` | 中耕作物通用拖拉机 | — | — | +85 | `farm_maize.row_crop` |
| `experimental_plot_statistics` | 田间试验方差分析 | — | — | +80 | `farm_wheat.precision` |
| `machine_tools` | 机床与互换零件 | — | +60 | — | `steelworks.converter`、`chemical_works.solvay`、`paper_mill`、`paper_mill.electric`、`machine_works`、`coal_mine.electric`、`iron_mine.electric`、`copper_mine.electric`、`coke_works.recovery`、`cotton_mill`、`wool_mill`、`cement_works`、`cement_works.jute_sacks`、`machine_works.ground` |
| `electric_generators` | 发电机与城市供电 | +45 | — | — | `thermal_power`、`thermal_power.diesel` |
| `ac_distribution` | 交流输配电 | +60 | — | — | `steelworks.electric_arc`、`paper_mill.electric`、`coal_mine.electric`、`iron_mine.electric`、`copper_mine.electric`、`cotton_mill.electric`、`wool_mill.electric`、`cement_works.jute_sacks`、`copper_mine.flotation`、`cement_works.precipitator` |
| `chemical_processing` | 基础化工与染料工艺 | — | +55 | — | `chemical_works`、`chemical_works.leblanc`、`chemical_works.solvay`、`coke_works.recovery` |
| `petroleum_distillation` | 石油分馏炼制 | +55 | — | — | `oil_refinery`、`oil_refinery.cracking` |
| `internal_combustion` | 四冲程内燃机 | — | +65 | — | `farm_maize.row_crop` |
| `compression_ignition` | 实用压燃柴油机 | — | +60 | — | `thermal_power.diesel` |
| `thermionic_triode` | 三极管信号放大 | — | +45 | — | 待迁移。放大器装配。缺电子元件商品，暂缓。 |
| `high_pressure_catalysis` | 工业高压催化设备 | — | +55 | — | `chemical_works.haber` |
| `mechanical_reaping` | 畜力收割与脱粒机械 | — | — | +65 | `farm_wheat.reaper` |
| `superphosphate` | 过磷酸钙施肥 | — | — | +65 | `farm_wheat.reaper` |

# 1900 年开局历史资料

基准日为公历 1900 年 1 月 1 日。这里按原始统计范围、时点和单位存放工作数据。各分表引用的历史记录、现代重建、近年代理值与未核候选应分开使用。本目录未接入正式启动或存档。实际修改过的正式文件沿用各自原路径和标识。资料中的来源名、史料标题、统计限定和现代参照名不作游戏显示名。

## 进度如何读

- [world.tsv](progress/world.tsv) 依地区列出十个领域的进度。与 [identities.tsv](progress/identities.tsv) 用地区和名称对读，后者给出稳定的 `task_id`。同一实体的不同年份、拼写、经济代码和别名不另立任务。旧键见[合并对照](progress/aliases.tsv)。柔佛的单列索引已并入同一开局政体。跨洲帝国本部只排一次，另列属地和需要单独考察的地方。
- [work.tsv](progress/work.tsv) 按任务、领域、具体分项给出调查范围、文件定位和第二轮问题。相对路径从本目录起算，以 `data/` 或 `docs/` 开头的从仓库根起算。统计按任务和领域去重。只有名录的项保留“尚未开始”。“直接调查”表示已查原始资料或输入，“部分有据”表示具体分项可追溯，两者均可仍在进行。某份史料有一项数据，不足以结束整个领域。
- 每个领域只用“尚未开始”“正在进行”“已完成调查并修改”“已完成调查且无需修改”“资料不足暂时保留”。“已完成调查并修改”和“已完成调查且无需修改”的判据是该领域范围内资料与既有输入均查过、该改的已改或有据无需改。缺资料不能称为无需修改。十个领域全部完成才计该任务完成。遗留问题列优先记实际调查发现，详细限定见分表。

## 身份分母

1. [政治名录](../../world_map/historical/political_units_1900.json) 是 1900 年 3 月 12 日的 151 条地理身份。宿主开局按有效期激活其中 148 条，包含属地及其他非独立身份。另三条 `cshapes_gw_552`、`cshapes_gw_5518`、`cshapes_gw_5519` 至 1 月 29 日才开始。在[地图管辖补表](../../world_map/historical/historical_authorities_1900.json)中分别对应 `map_authority:gw_552`、`map_authority:gw_5518`、`map_authority:gw_5519`。这三项跟踪公司管辖与后出快照的差异，不能倒推机构生效日或另加三份人口。
2. 补表中另列九项阿拉伯管辖关系，保留原 `map_authority:` 键。地方管理、名义主权和控制证据分别判断，不产生新经济单位。其余 `gap:` 键只供查找待厘定范围，含小国、殖民地、地方政权、租借地、争议区域和偏远岛屿。它们可能嵌套在已有范围内，也可能只代表部分实际活动。所列名称本身不证明独立性、主权、实控或人口。初次筛选参照[多年份索引](https://en.wikipedia.org/wiki/List_of_sovereign_states_in_the_1900s)、仓库[岛屿参考](../../world_map/historical/island_political_references_1900.json)和[统计范围](../../historical_population_1900/world_accounts.json)。跨年索引含时点错误，不能直接作开局证据。
3. [下级地区名录](progress/subregions.tsv) 收录 5,372 条参考记录。文件名从 `data/world_map/historical/` 下取对应的 JSON。优先沿用英、法、德、俄的历史身份及全球二级矢量名录，其余按历史一级名录的 `entity_id::名称` 引用。不同层级、联合县、历史郡、自治市和面积近似记录不可相加。空编号表示未在该层建立编号映射。
4. [行政索引](progress/administrative_links.tsv) 根据[自然属性表](../../resource-geography/district_natural_traits_1900.json)所用 9,058 个编号连到[编号注册表](../../world_map/historical/admin_id_registry.json)。其中 `catalogue` 为 1,429 个既有名录键，`qing_proxy` 为 11 个以现代行政参考合并的清代名录键，`coextensive` 为与阿拉斯加、夏威夷、纽芬兰和六个澳洲殖民地对应的 9 个整区键。另有 `modern` 7,448 个现代参考回退及 `polity` 161 个政治整区回退。注册表另存 671 个未在自然属性表使用的现代键。这些数目不衡量历史边界准确率。8,722 个资源表市场归属仅作索引，不能代替统治关系。未改编号、栅格或水陆界。
5. [人口范围](progress/population_scopes.tsv) 为 v45 继承链中 1,470 条统计分区引用。名称来自历史统计口径，地点绑定不是市界相等的证据。澳洲六殖民地共用统计根并各有分区。卢森堡的旧根名不反映政体。波斯尼亚、黑塞哥维那共用一份区域统计。人口根、上下级、城市、港口和常住人口不能相加。经济根重分配见[政治与人口口径](../../../docs/historical-1900-polities-population.md)。

## 主要表

- [同地异名与保护关系](geography/opening_names_and_relations.tsv) 记录可写入既有数据结构的更正。[异地治所与统治关系](geography/jurisdiction_candidates.tsv) 需分别处理原地点绑定、实际管辖和名义关系。候选不会改变地图或组织状态。
- [人口资料](population/) 分开记原始人数、比率、居民及流量。表中出现的原始分类有时代局限，不能用宗主国、居住地、国籍或语言代替自报身份。
- [资源、产业、经济与交通](../../../docs/historical-1900-resources-economy.md) 分列实物单位、原产地、时点及与正式参数的差别。
- [组织、人物、科技与军事](../../../docs/historical-1900-institutions.md) 记录机构与任职者、技术和军务资料的来源及未接入范围。

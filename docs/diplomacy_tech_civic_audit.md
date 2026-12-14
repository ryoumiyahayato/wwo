# 1900 年开局外交、科技与公民组织审计

名册取自 1900-03-12 的 political_units_1900.json。覆盖率统一以 151 个正式 ID 为分母。1900-01-01 有效 148 个。开局登记政府 55 个，含 53 个独立政体的政府和交战方政府。

三项均无直接记录的政体共 3 个。其中开局日不在有效期内的 ID 为 cshapes_gw_5518、cshapes_gw_5519、cshapes_gw_552。分项空白清单见 [JSON 报告](diplomacy_tech_civic_audit.json) 的 blank_ids，文末列出逐政体明细。

| 数据 | 原始条数 | 覆盖 | 空白 | 孤儿条目 | 其他无效 | 独立政体覆盖 |
|---|---:|---:|---:|---:|---:|---:|
| 外交关系 | 120 | 55/151（36.42%） | 96 | 0 | 0 | 53/53 |
| 科技配置 | 55 | 55/151（36.42%） | 96 | 0 | 0 | 53/53 |
| 公民组织 | 296 | 148/151（98.01%） | 3 | 0 | 0 | 53/53 |

外交和科技按 organization:gov_ 加正式 ID 精确匹配开局登记政府。公民组织直接匹配 polity。未映射的引用按原始条目计孤儿。孤儿和其他无效条目均不计覆盖。

## 外交（wave1_d_diplomacy）

| 关系 | 条数 | 去重参与政体 |
|---|---:|---:|
| 通商协定 | 62 | 42/151（27.81%） |
| 同盟 | 10 | 11/151（7.28%） |
| 宗藩 | 4 | 7/151（4.64%） |
| 竞争 | 42 | 34/151（22.52%） |
| 战争 | 2 | 3/151（1.99%） |

条约（通商、同盟）覆盖 46/151（30.46%），加上宗藩后覆盖 49/151（32.45%）。宗藩关系第一方为宗主。只涉及竞争或战争的政体为 chile_1900、ecuador_1900、guatemala_1900、kingdom_of_spain、nicaragua_1900、principality_of_montenegro。

名册另有 93 条开局有效的 controller_id 关系，含殖民、保护和占领等，双方覆盖 106/151（70.20%）。与条约、宗藩合并覆盖 143/151（94.70%），与全部外交记录合并覆盖 148/151（98.01%）。两类记录皆无的开局有效政体为 无。外交空白仅按双边表判定。

## 科技（wave1_e_tech）

开局至少解锁一项科技的覆盖率为 54/151（35.76%）。解锁列表为空但已有配置的政体为 kingdom_of_bhutan。

独立政体缺少配置会触发开局诊断。缺项共 0 个。交战方缺项共 0 个（无），按政府 ID 查询研究资格时回退到空研究状态。

另有 93 个有效政体无登记政府，3 个政体的有效期不含开局日。这两组没有独立科技配置。运输按控制方取加成时，不计作当地科技开局。

## 公民组织（civic_organizations_1900）

296/296 条通过政体映射检查。核对开局有效期、组织 ID 唯一性、登记地区、政府驻地和回退地区归属。按[公民组织校验规则](../tools/validate_civic_organizations_1900.py)解析回退地区。阿曼和特鲁西尔诸酋长国分别使用 political_map_region:oman 和 political_map_region:trucial。

| 每个政体的组织数 | 政体数 |
|---:|---:|
| 0 | 3 |
| 1 | 105 |
| 2 | 16 |
| 3 | 7 |
| 4 | 7 |
| 5 | 2 |
| 6 | 3 |
| 7 | 1 |
| 9 | 1 |
| 10 | 3 |
| 11 | 1 |
| 12 | 1 |
| 13 | 1 |

## 逐政体明细

外交和组织列为有效记录数，0 表示空白。科技列为已解锁数 / 议程数，横线表示无有效配置。控制方仅列开局有效的名册关系。

| 正式 ID | 名称 | 开局身份 | 控制方 | 外交 | 科技 | 组织 |
|---|---|---|---|---:|---:|---:|
| argentina_1900 | 阿根廷共和国 | independent_state | — | 5 | 16 / 13 | 5 |
| austria_hungary | 奥匈帝国 | independent_state | — | 7 | 27 / 8 | 7 |
| beylicate_of_tunis | 突尼斯贝伊国 | protected_territory | country_fra | 0 | — | 1 |
| bolivia_1900 | 玻利维亚共和国 | independent_state | — | 4 | 5 / 2 | 2 |
| brazil_1900 | 巴西合众国 | independent_state | — | 4 | 14 / 10 | 4 |
| british_isles_1900 | 大不列颠及爱尔兰联合王国 | independent_state | — | 27 | 36 / 23 | 13 |
| chile_1900 | 智利共和国 | independent_state | — | 3 | 14 / 12 | 4 |
| colony_of_newfoundland | 纽芬兰殖民地 | crown_colony | british_isles_1900 | 0 | — | 1 |
| congo_free_state | 刚果自由邦 | independent_state | — | 2 | 2 / 4 | 2 |
| costa_rica_1900 | 哥斯达黎加共和国 | independent_state | — | 1 | 7 / 2 | 1 |
| country_fra | 法兰西第三共和国 | independent_state | — | 14 | 35 / 18 | 10 |
| cshapes_gw_110 | 英属圭亚那 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_115 | 荷属圭亚那 | controlled_territory | kingdom_of_netherlands | 0 | — | 1 |
| cshapes_gw_120 | 法属圭亚那 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_3 | 阿拉斯加领地 | controlled_territory | united_states_1900 | 0 | — | 1 |
| cshapes_gw_31 | 巴哈马 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_338 | 马耳他殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_3461 | 波斯尼亚占领区 | administered_territory | austria_hungary | 0 | — | 1 |
| cshapes_gw_3462 | 黑塞哥维那占领区 | administered_territory | austria_hungary | 0 | — | 1 |
| cshapes_gw_4 | 夏威夷领地 | controlled_territory | united_states_1900 | 0 | — | 1 |
| cshapes_gw_402 | 佛得角 | controlled_territory | kingdom_of_portugal | 0 | — | 1 |
| cshapes_gw_404 | 葡属几内亚 | controlled_territory | kingdom_of_portugal | 0 | — | 1 |
| cshapes_gw_411 | 西属几内亚 | controlled_territory | kingdom_of_spain | 0 | — | 1 |
| cshapes_gw_420 | 冈比亚殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_430 | 法属西非内陆领地 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_433 | 塞内加尔 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_434 | 达荷美 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_437 | 象牙海岸 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_438 | 法属几内亚 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_451 | 塞拉利昂殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_452 | 黄金海岸殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_460 | 德属多哥兰 | controlled_territory | german_empire | 0 | — | 1 |
| cshapes_gw_470 | 德属喀麦隆 | controlled_territory | german_empire | 0 | — | 1 |
| cshapes_gw_4781 | 拉各斯殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_4783 | 南尼日利亚保护国 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_4784 | 北尼日利亚保护国 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_481 | 加蓬 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_484 | 法属刚果 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_500 | 乌干达保护国 | protected_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_501 | 东非保护国 | protected_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_51 | 牙买加 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_510 | 德属东非 | controlled_territory | german_empire | 0 | — | 1 |
| cshapes_gw_52 | 特立尼达和多巴哥 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_5200 | 意属索马里兰 | controlled_territory | kingdom_of_italy | 0 | — | 1 |
| cshapes_gw_521 | 英属索马里兰 | protected_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_522 | 法属索马里海岸 | protected_territory | country_fra | 0 | — | 1 |
| cshapes_gw_53 | 巴巴多斯 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_531 | 厄立特里亚殖民地 | controlled_territory | kingdom_of_italy | 0 | — | 1 |
| cshapes_gw_540 | 葡属安哥拉 | controlled_territory | kingdom_of_portugal | 0 | — | 1 |
| cshapes_gw_541 | 葡属莫桑比克 | controlled_territory | kingdom_of_portugal | 0 | — | 1 |
| cshapes_gw_5518 | 东北罗得西亚 | 开局日不在有效期内 | — | 0 | — | 0 |
| cshapes_gw_5519 | 西北罗得西亚 | 开局日不在有效期内 | — | 0 | — | 0 |
| cshapes_gw_552 | 南罗得西亚 | 开局日不在有效期内 | — | 0 | — | 0 |
| cshapes_gw_553 | 尼亚萨兰 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_561 | 开普殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_562 | 纳塔尔殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_565 | 德属西南非洲 | controlled_territory | german_empire | 0 | — | 1 |
| cshapes_gw_570 | 巴苏陀兰 | protected_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_571 | 贝专纳兰 | protected_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_572 | 斯威士兰 | protected_territory | south_african_republic | 0 | — | 1 |
| cshapes_gw_580 | 法属马达加斯加 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_585 | 留尼汪 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_590 | 毛里求斯殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_6 | 波多黎各 | controlled_territory | united_states_1900 | 0 | — | 1 |
| cshapes_gw_610 | 西属西非 | controlled_territory | kingdom_of_spain | 0 | — | 1 |
| cshapes_gw_615 | 法属阿尔及利亚 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_625 | 英埃苏丹 | dual_control | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_65 | 瓜德罗普 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_66 | 马提尼克 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_750 | 英属印度 | controlled_territory | british_isles_1900 | 0 | — | 2 |
| cshapes_gw_780 | 英属锡兰 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_781 | 马尔代夫苏丹国 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_80 | 英属洪都拉斯 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_811 | 柬埔寨保护国 | protected_territory | country_fra | 0 | — | 1 |
| cshapes_gw_812 | 老挝保护国 | protected_territory | country_fra | 0 | — | 1 |
| cshapes_gw_815 | 法属印度支那越南诸保护地 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_821 | 马来联邦 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_822 | 马来属邦 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_823 | 北婆罗洲 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_824 | 砂拉越王国 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_827 | 海峡殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_840 | 菲律宾群岛 | controlled_territory | united_states_1900 | 0 | — | 1 |
| cshapes_gw_850 | 荷属东印度 | controlled_territory | kingdom_of_netherlands | 0 | — | 1 |
| cshapes_gw_860 | 葡属帝汶 | controlled_territory | kingdom_of_portugal | 0 | — | 1 |
| cshapes_gw_901 | 新南威尔士殖民地 | controlled_territory | british_isles_1900 | 0 | — | 2 |
| cshapes_gw_902 | 西澳大利亚殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_903 | 南澳大利亚殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_904 | 维多利亚殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_905 | 昆士兰殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_906 | 塔斯马尼亚殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_911 | 英属新几内亚 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_912 | 德属新几内亚 | controlled_territory | german_empire | 0 | — | 1 |
| cshapes_gw_920 | 新西兰殖民地 | controlled_territory | british_isles_1900 | 0 | — | 2 |
| cshapes_gw_930 | 法属新喀里多尼亚 | controlled_territory | country_fra | 0 | — | 1 |
| cshapes_gw_940 | 英属所罗门群岛 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cshapes_gw_950 | 斐济殖民地 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| cuba_occupation_1900 | 古巴军事占领区 | military_occupation | united_states_1900 | 0 | — | 1 |
| dominican_republic_1900 | 多米尼加共和国 | independent_state | — | 1 | 4 / 4 | 2 |
| dominion_of_canada | 加拿大自治领 | self_governing_dominion | british_isles_1900 | 0 | — | 3 |
| ecuador_1900 | 厄瓜多尔共和国 | independent_state | — | 1 | 5 / 2 | 3 |
| el_salvador_1900 | 萨尔瓦多共和国 | independent_state | — | 1 | 6 / 2 | 1 |
| emirate_of_afghanistan | 阿富汗酋长国 | independent_state | — | 2 | 2 / 5 | 1 |
| emirate_of_bukhara | 布哈拉酋长国 | protected_state | russian_empire | 0 | — | 1 |
| empire_of_japan | 大日本帝国 | independent_state | — | 9 | 24 / 18 | 11 |
| ethiopian_empire | 埃塞俄比亚帝国 | independent_state | — | 3 | 1 / 13 | 1 |
| german_empire | 德意志帝国 | independent_state | — | 13 | 38 / 20 | 10 |
| grand_duchy_of_luxembourg | 卢森堡大公国 | independent_state | — | 1 | 19 / 7 | 1 |
| guatemala_1900 | 危地马拉共和国 | independent_state | — | 1 | 6 / 2 | 1 |
| haiti_1900 | 海地共和国 | independent_state | — | 1 | 3 / 5 | 2 |
| honduras_1900 | 洪都拉斯共和国 | independent_state | — | 1 | 3 / 4 | 1 |
| iceland_under_denmark | 冰岛 | controlled_territory | kingdom_of_denmark | 0 | — | 1 |
| khanate_of_khiva | 希瓦汗国 | protected_state | russian_empire | 0 | — | 1 |
| khedivate_of_egypt | 埃及赫迪夫国 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| kingdom_of_belgium | 比利时王国 | independent_state | — | 2 | 26 / 10 | 4 |
| kingdom_of_bhutan | 不丹王国 | independent_state | — | 1 | 0 / 6 | 1 |
| kingdom_of_denmark | 丹麦王国 | independent_state | — | 3 | 26 / 9 | 4 |
| kingdom_of_greece | 希腊王国 | independent_state | — | 2 | 11 / 6 | 2 |
| kingdom_of_italy | 意大利王国 | independent_state | — | 5 | 24 / 13 | 6 |
| kingdom_of_nepal | 尼泊尔王国 | independent_state | — | 1 | 1 / 5 | 1 |
| kingdom_of_netherlands | 尼德兰王国 | independent_state | — | 2 | 26 / 12 | 4 |
| kingdom_of_portugal | 葡萄牙王国 | independent_state | — | 1 | 14 / 10 | 4 |
| kingdom_of_romania | 罗马尼亚王国 | independent_state | — | 4 | 15 / 5 | 2 |
| kingdom_of_serbia | 塞尔维亚王国 | independent_state | — | 5 | 7 / 1 | 1 |
| kingdom_of_siam | 暹罗王国 | independent_state | — | 4 | 10 / 13 | 3 |
| kingdom_of_spain | 西班牙王国 | independent_state | — | 2 | 17 / 8 | 5 |
| korean_empire | 大韩帝国 | independent_state | — | 4 | 5 / 11 | 2 |
| mexican_republic | 墨西哥合众国 | independent_state | — | 4 | 13 / 12 | 3 |
| moroccan_sultanate | 摩洛哥苏丹国 | independent_state | — | 4 | 2 / 12 | 2 |
| nicaragua_1900 | 尼加拉瓜共和国 | independent_state | — | 1 | 5 / 2 | 2 |
| orange_free_state | 奥兰治自由邦 | belligerent_state | — | 2 | 3 / 9 | 1 |
| ottoman_empire | 奥斯曼帝国 | independent_state | — | 7 | 12 / 9 | 6 |
| paraguay_1900 | 巴拉圭共和国 | independent_state | — | 2 | 4 / 2 | 2 |
| persia_qajar | 卡扎尔波斯 | independent_state | — | 3 | 4 / 12 | 1 |
| peru_1900 | 秘鲁共和国 | independent_state | — | 3 | 8 / 10 | 3 |
| principality_of_bulgaria | 保加利亚公国 | independent_state | — | 4 | 7 / 1 | 3 |
| principality_of_montenegro | 黑山公国 | independent_state | — | 2 | 3 / 4 | 1 |
| qing_empire | 大清帝国 | independent_state | — | 8 | 8 / 17 | 9 |
| republic_of_colombia_1900 | 哥伦比亚共和国 | independent_state | — | 1 | 7 / 2 | 3 |
| republic_of_liberia | 利比里亚共和国 | independent_state | — | 3 | 1 / 6 | 2 |
| russian_empire | 俄罗斯帝国 | independent_state | — | 20 | 23 / 14 | 10 |
| south_african_republic | 南非共和国 | belligerent_state | — | 2 | 5 / 9 | 1 |
| sultanate_of_brunei | 文莱苏丹国 | controlled_territory | british_isles_1900 | 0 | — | 1 |
| sultanate_of_muscat_oman | 马斯喀特和阿曼苏丹国 | independent_state | — | 2 | 1 / 6 | 2 |
| sultanate_of_zanzibar | 桑给巴尔苏丹国 | independent_state | — | 1 | 2 / 5 | 1 |
| sweden_norway_union | 瑞典—挪威联合王国 | independent_state | — | 2 | 28 / 9 | 6 |
| swiss_confederation | 瑞士联邦 | independent_state | — | 3 | 27 / 10 | 4 |
| taiwan_under_japan | 日治台湾 | controlled_territory | empire_of_japan | 0 | — | 1 |
| trucial_states | 特鲁西尔诸酋长国 | protected_territory | british_isles_1900 | 0 | — | 1 |
| united_states_1900 | 美利坚合众国 | independent_state | — | 26 | 41 / 22 | 12 |
| uruguay_1900 | 乌拉圭东岸共和国 | independent_state | — | 2 | 13 / 6 | 2 |
| venezuela_1900 | 委内瑞拉合众国 | independent_state | — | 1 | 7 / 2 | 1 |

## 数据与复算

数据文件位于 data/world_map/historical/。加载口径取自 rust/strategic-host/src/ 下的 formal_bootstrap/historical_places.rs、formal_organization_registration/territory.rs、formal_organization_diplomacy.rs、formal_tech.rs 和 formal_organization_registration/civic.rs。

- [political_units_1900.json](../data/world_map/historical/political_units_1900.json)
- [diplomacy_1900.json](../data/world_map/historical/diplomacy_1900.json)
- [tech_tree_1900.json](../data/world_map/historical/tech_tree_1900.json)
- [civic_organizations_1900.json](../data/world_map/historical/civic_organizations_1900.json)
- [government_offices_1900.json](../data/world_map/historical/government_offices_1900.json)
- [admin_id_registry.json](../data/world_map/historical/admin_id_registry.json)
- [arabia_political_map_regions_1900.json](../data/presentation/arabia_political_map_regions_1900.json)

在仓库根目录运行以下命令。

```sh
python -B scripts/audit_diplomacy_tech_civic.py
python -B -m unittest discover -s tests -p test_diplomacy_tech_civic_audit.py
```

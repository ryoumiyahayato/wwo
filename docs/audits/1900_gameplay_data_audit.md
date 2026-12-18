# 1900 开局玩法与历史数据体检

**审计基线：** GitHub `main` 的 `08af024454eb06a3579b51eab3c8bae3aae6f789`（Build 492）。正式英国开局，1900-01-01。单代理、只读扫描；未运行 Cargo、未启动或覆盖正式 EXE，未修改业务源码、相机、开局数据或断言。本文只提出后续修复。

## 先修什么

| 优先级 | 发现 | 落地动作 | 验收门槛 |
|---|---|---|---|
| P0 货币 | 45 家有券，30 家 AAA；英国 68.97%、美国 66.67% 都是 B；清 103.91% 却是 AAA | 把「金属兑付安全」与「票据国际信用」拆开；增加有日期、有来源的制度与国际报价资格，不统一下调阈值 | 无危机英国 AAA；小余额高覆盖不能自动 AAA；清不以虚构金兑付拿顶级；保留危机优先级、25%/40% 和金银券面守恒 |
| P0 地图 | 331 市场名义同一连通分量，但 42 个靠近站接驳，其中 8 个 ≥100 km；伊斯坦布尔已绑定 8459，显示点仍落 8458，运输城市点偏 40.8 km | 统一显示、官署及站点各自的定位依据；保留政区 ID；先补真正有史料的长接驳与换装腿，不批量平移 | 伊斯坦布尔城市与码头不再串到错误区域；官署仍 8459，港口维持原账本和航段；针对连接跑正反例而非只验有节点 |
| P0 工厂 | **138/503** 家厂的厂内存料＋本地货架不足一批，全部 489 D1 未完工；**80/138** 家在同一自然 90 天里从未完工 | 停止把「只配足开工预算但无整批原料」的自动厂标为可开工；先物料/路线，再结算资金；没有条件的设为待投产或缩批重算 | 503 原名单逐厂重审；活跃厂至少可签下一批实物和资金；不消耗同一货的两份库存、不挤主粮、不凭空生产或增发 |
| P1 现金与地理 | **348/503** 自有可用金不足七日满产工资，含历史厂 72 家全部零现金；但其中 63 家 D1 确实完工。孟买染织厂绑定阿拉哈巴德，489 90 天无完工 | 先查错误厂址/劳动力池和真实付款人，按首班刚性缺口做可追溯认缴或委托，不给每座厂统一灌钱 | 两种对照：账面 0 但市场真实付得起可生产；厂账、工资委托、库存/签单都不足则不得虚开 |

### 证据层次

- **实际快照。** `Build489-raw-inputs.zip` 内 `opening.json` 包含 151 一级经济市场、331 本地/汇总节点、503 工业厂档的 D0 原始导出；`on/plants.tsv` 用正批次数的实际完工行辨别 D1、D1–7、D1–90（不是「有委托」）。该证据为 [10d92050 的历史实测](https://github.com/ryoumiyahayato/wwo/commit/10d92050)，不是本次重跑 Build 492。
- **现版复算。** 发券主体、评级及取整按 492 源码；使用原始开局可兑准备金，金/银/票面与既有 [493 联验](https://github.com/ryoumiyahayato/wwo/commit/10cde3182b7164f7645c8a3c731e530494b69b85) 的 `reserves.csv` D0 对比，**55/55×3 字段吻合**，55 条均无停兑。英国另与 [492 联验记录](https://github.com/ryoumiyahayato/wwo/blob/08af0244/docs/parts492-joint-integration.md) 的实测相符。490、492 的同口径开局数据说明在 `docs/parts491-a-warehouse.md` 等文档有记录。
- **现版源表与名义拓扑。** 读取已安装正式区域地图目录（9058 政区、181 显式点）和 492 出厂数据表。几何使用目录中的显示多边形，不等同于最高精度行政栅格或地形；多边形未覆盖不是断言点落海。路网是从仓库各层及接驳规则重建，不是逐单调用引擎。能连不等于有当日余量、可过禁运或有钱装运。
- **边界。** 489 与 492 的企业和市场种子大部分共用，但 492 有 PM 注册和买方/仓储/关税变更。因此 503 个逐厂行是确证的 489 D0 底账配 492 规则与地理交叉核对；不把旧完工情况升级为 492 实测。缺少 492 D0 全商品全市场可出售库存、首日逐笔签单和全厂 PM 快照，不能宣称穷尽所有实时缺货、拒运或破产。保留无法证明的项目，供下一轮用**现成**快照交叉验收。

## 一、银行券：准备金、评级与历史校准

源码路径：[`formal_currency/banknotes/world.rs`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes/world.rs#L4-L39)、[`formal_macro.rs`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_macro.rs#L373-L421)、[`banknotes.rs`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes.rs#L96-L230)、[`fiscal_standing`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance.rs#L425-L442)。

1. 151 个经济单元不等于 151 个发券国。开局登记筛在位独立/交战政府并连接人口经济单元，得到 55 个发行库；45 个未偿票面 >0，10 个未发行。金额都是游戏账本最小货币单位的价值，不是公斤、英镑或真实央行报表。现版按同一 4:1 假设分割金银，不能倒推历史国库。
2. 开局分配：`S=可兑余额//10`；`银原量=S//5`；`金=(S−银原量)*2//3`；`银=银原量*2//3`；`券=(金+银)*(7000+min(GDPpc,6000))//10000`。覆盖率 `金*10000//券`；发生停兑时停兑优先，无券时未发行。
3. 评分 `min(黄金覆盖bp,10000)*财政信用bp//10000`；财政无违约的开局是 10000。AAA ≥9000，A ≥7500，B ≥5000。故英国 **6,897**、美国 **6,667** 就是 B；同样黄金覆盖上限 100%，低收入使模型发行相对更少，微小余额也可得顶级。30 AAA / 10 A / 5 B / 0 C，真实发券 45。把 AAA 降到 6,500 会让 **45/45** 家 AAA。
4. 日后拆分显示等级与成交价：现票价调用同一 `quality`，正常报价为 `8200+quality/5`。不要为了牌面 AAA 默默给所有票上涨价，也不要把评级阈值用作停兑/复兑条件。

### 校准方案（建议值，未写入源码）

- **三条数据轴。** ① 兑换制度（黄金兑付、黄金平价但未正式兑换、银制/混合、未核实，均有起止日期）；② 按货币单位匹配的真实储备/券面资料及可信区间，缺证据明示，不拿 4:1 当史实；③ 1900 开局国际市场报价覆盖和核心交易深度。货币资格绑定货币/发行制度，不绑定国家名字。用 [Flandreau 与 Jobst 的 1890–1910 外汇报价网络研究](https://www.cambridge.org/core/journals/journal-of-economic-history/article/abs/ties-that-divide-a-network-analysis-of-the-international-monetary-system-18901910/FD74CCE2123EEE4B009E3D2D9D3478AD) 的 1900 年数据分层，先完成原始引文录入，再校准档。不能拿近代国家尺寸或今日评级替代。
- **初版闸门建议。** 黄金制 AAA 同时要求：可兑、无逾期/压力、黄金覆盖 ≥65%、财政信用 ≥95%，且属于独立验证的最高国际报价层；A 要求可兑、黄金覆盖 ≥50%、财政信用 ≥90%，并有可验证的跨境/区域流动性；无跨境证据或新制数据薄者最多 B，B 可试覆盖 ≥40%、信用 ≥75%，其余 C/资料不足。未知制度不允许自动升档。银制单看有证据的银兑付能力（不得冒充黄金制）；停兑和未发行仍覆盖评级。给跌破、恢复单独设定迟滞，不让数值抖动一天多次跳档。**这不是历史信用等级。** 用同一 D0 双跑再公布新分布，不能把建议档写成实测。
- **史实锚。** 英镑在伦敦这一当时核心市场可以进入 AAA 验收；法郎、德国马克依报价网络单独核，不因门槛下降无条件给 AAA。美国 1900-01-01 与当年法案日期要分开，已有事实黄金标准并不等于当年成文法已经生效，亦不等于美元已达到英镑的国际地位。[联储历史说明](https://www.federalreserve.gov/boarddocs/speeches/2001/20011205/)。日本与俄国 1897 金本位，[日本财务省年表](https://www.mof.go.jp/english/about_mof/councils/customs_foreign_exchange/e1b064c3.htm)、[日本银行博物馆](https://www.imes.boj.or.jp/cm/english/history/content/)，不能仅凭当前 97% 推成最高档。奥匈在制度切换/金平价下，金本位立法与事实汇兑稳定、法定兑付须区分，[奥地利央行史](https://www.oenb.at/en/die-oenb/geschichte-der-oenb/unternehmensgeschichte.html)、[BIS 历史货币统计](https://www.bis.org/ifc/hmfs/hmfs_at.pdf#page=8)。清的 103.91% 只是程序产物，不应凭此构造统一黄金承兑，[Li 与 Yan](https://www.cambridge.org/core/books/abs/cambridge-economic-history-of-china/money-and-the-macroeconomy/B140BA209339A37CEBFECF25D3ACEC22)。
- **不改账红线。** 挤兑看金 <25%，战争财务压力另看金银合计 <25% 并满足原危机条件；恢复仍按原黄金 ≥40% 与原因已消失要求。补历史校准数据必须有来源、日期、币制单位，同一真实资产不得同时计入市场准备金和发行库。验收增加英国 68.97%、无券、极小券面高覆盖、银制、危机及清偿边界的正反例。

### 发行库全表

首列为经济/政治标识（表内两者一致时只列一次；如不一致用「政治 → 经济」）；发行人 ID 为 `organization:gov_` 加政治标识。信用评级为按 492 规则复算，不是历史评级。


| 发行主体/经济 ID | 标识名 | GDPpc 输入 | 金 | 银 | 未偿 | 黄金覆盖 | 492 评级 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| british_isles_1900 | 大不列颠及爱尔兰联合王国 | 4600 | 5452 | 1362 | 7904 | 68.97% | B |
| country_fra | 法兰西第三共和国 | 3400 | 3798 | 949 | 4936 | 76.94% | A |
| german_empire | 德意志帝国 | 3300 | 5234 | 1308 | 6738 | 77.67% | A |
| united_states_1900 | 美利坚合众国 | 5000 | 10762 | 2690 | 16142 | 66.67% | B |
| russian_empire | 俄罗斯帝国 | 1200 | 4261 | 1064 | 4366 | 97.59% | AAA |
| austria_hungary | 奥匈帝国 | 2400 | 3084 | 770 | 3622 | 85.14% | A |
| empire_of_japan | 大日本帝国 | 1200 | 1496 | 374 | 1533 | 97.58% | AAA |
| qing_empire | 大清帝国 | 700 | 6560 | 1639 | 6313 | 103.91% | AAA |
| argentina_1900 | 阿根廷共和国 | 3800 | 497 | 124 | 670 | 74.17% | B |
| bolivia_1900 | 玻利维亚共和国 | 1100 | 42 | 10 | 42 | 100.00% | AAA |
| brazil_1900 | 巴西合众国 | 1100 | 534 | 133 | 540 | 98.88% | AAA |
| chile_1900 | 智利共和国 | 2400 | 194 | 48 | 227 | 85.46% | A |
| congo_free_state | 刚果自由邦 | 500 | 96 | 23 | 89 | 107.86% | AAA |
| costa_rica_1900 | 哥斯达黎加共和国 | 600 | 0 | 0 | 0 | — | 未发行 |
| dominican_republic_1900 | 多米尼加共和国 | 600 | 0 | 0 | 0 | — | 未发行 |
| ecuador_1900 | 厄瓜多尔共和国 | 600 | 1 | 0 | 0 | — | 未发行 |
| el_salvador_1900 | 萨尔瓦多共和国 | 600 | 0 | 0 | 0 | — | 未发行 |
| emirate_of_afghanistan | 阿富汗酋长国 | 650 | 66 | 16 | 62 | 106.45% | AAA |
| ethiopian_empire | 埃塞俄比亚帝国 | 600 | 152 | 38 | 144 | 105.55% | AAA |
| grand_duchy_of_luxembourg | 卢森堡大公国 | 3500 | 16 | 3 | 19 | 84.21% | A |
| guatemala_1900 | 危地马拉共和国 | 600 | 3 | 0 | 2 | 150.00% | AAA |
| haiti_1900 | 海地共和国 | 600 | 2 | 0 | 1 | 200.00% | AAA |
| honduras_1900 | 洪都拉斯共和国 | 600 | 0 | 0 | 0 | — | 未发行 |
| kingdom_of_belgium | 比利时王国 | 3600 | 684 | 170 | 905 | 75.58% | A |
| kingdom_of_bhutan | 不丹王国 | 600 | 0 | 0 | 0 | — | 未发行 |
| kingdom_of_denmark | 丹麦王国 | 3200 | 221 | 55 | 281 | 78.64% | A |
| kingdom_of_greece | 希腊王国 | 1600 | 99 | 24 | 105 | 94.28% | AAA |
| kingdom_of_italy | 意大利王国 | 1800 | 1653 | 412 | 1817 | 90.97% | AAA |
| kingdom_of_nepal | 尼泊尔王国 | 600 | 70 | 17 | 66 | 106.06% | AAA |
| kingdom_of_netherlands | 尼德兰王国 | 3800 | 558 | 139 | 752 | 74.20% | B |
| kingdom_of_portugal | 葡萄牙王国 | 1400 | 236 | 58 | 246 | 95.93% | AAA |
| kingdom_of_romania | 罗马尼亚王国 | 1200 | 201 | 50 | 205 | 98.04% | AAA |
| kingdom_of_serbia | 塞尔维亚王国 | 1100 | 66 | 16 | 66 | 100.00% | AAA |
| kingdom_of_siam | 暹罗王国 | 900 | 149 | 36 | 146 | 102.05% | AAA |
| kingdom_of_spain | 西班牙王国 | 1800 | 947 | 236 | 1041 | 90.97% | AAA |
| korean_empire | 大韩帝国 | 850 | 338 | 84 | 331 | 102.11% | AAA |
| mexican_republic | 墨西哥合众国 | 1400 | 579 | 144 | 607 | 95.38% | AAA |
| moroccan_sultanate | 摩洛哥苏丹国 | 750 | 81 | 20 | 78 | 103.84% | AAA |
| nicaragua_1900 | 尼加拉瓜共和国 | 600 | 0 | 0 | 0 | — | 未发行 |
| orange_free_state | 奥兰治自由邦 | 1800 | 14 | 3 | 14 | 100.00% | AAA |
| ottoman_empire | 奥斯曼帝国 | 900 | 653 | 163 | 644 | 101.39% | AAA |
| paraguay_1900 | 巴拉圭共和国 | 900 | 7 | 1 | 6 | 116.66% | AAA |
| persia_qajar | 卡扎尔波斯 | 800 | 178 | 44 | 173 | 102.89% | AAA |
| peru_1900 | 秘鲁共和国 | 1300 | 108 | 26 | 111 | 97.29% | AAA |
| principality_of_bulgaria | 保加利亚公国 | 1100 | 102 | 25 | 102 | 100.00% | AAA |
| principality_of_montenegro | 黑山公国 | 600 | 0 | 0 | 0 | — | 未发行 |
| republic_of_colombia_1900 | 哥伦比亚共和国 | 1200 | 112 | 28 | 114 | 98.24% | AAA |
| republic_of_liberia | 利比里亚共和国 | 600 | 4 | 0 | 3 | 133.33% | AAA |
| south_african_republic | 南非共和国 | 3000 | 92 | 22 | 114 | 80.70% | A |
| sultanate_of_muscat_oman | 马斯喀特和阿曼苏丹国 | 600 | 0 | 0 | 0 | — | 未发行 |
| sultanate_of_zanzibar | 桑给巴尔苏丹国 | 900 | 0 | 0 | 0 | — | 未发行 |
| sweden_norway_union | 瑞典—挪威联合王国 | 2800 | 580 | 144 | 709 | 81.80% | A |
| swiss_confederation | 瑞士联邦 | 4000 | 369 | 92 | 507 | 72.78% | B |
| uruguay_1900 | 乌拉圭东岸共和国 | 3000 | 60 | 14 | 74 | 81.08% | A |
| venezuela_1900 | 委内瑞拉合众国 | 1200 | 52 | 12 | 52 | 100.00% | AAA |


## 二、市场、官署和港口/铁路

**全表交叉：** 正式目录显式点 181/181，官署登记 54/54，开局市场 331/331（151 一级市场＋162 地点中心＋18 历史枢纽中心），港口登记 51/51、航线明细 64/64，命名铁路两端 492/492（245 条命名线和 1 条跨境样表）。另外纳入 172 条海运骨架、16 条内河走廊和 151 个国内交通统计；名义重建合并港城装卸为一节点，保留本国接驳、实证跨境及已知航段，排除未被正式源替换的纯原型边。各层行数不能相加当独立航段数。

- **名义孤岛 0/331，331 个都在同一名义分量；127 个市场的第一跳不是另一个库存市场。** 第一跳通常先过非库存站。按 [`freight_catchments`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/transport/operations.rs#L1055-L1088) 弥补之前，42 个地点没有独立的有效站点；补上同经济单元、≤2°（约 222 km）的邻站接驳后这些都可以挂图。接驳仅替代货运终端，原交易方和库存地址不变；共享终端也不等于两家市场共享库存。42 个中 23 个 ≥50 km、8 个 ≥100 km、4 个 ≥150 km。不要把覆盖当作真实运力，也不要拿内陆市场没港误判断链。
- **7 个地点中心无本经济单元可达海港**，仍有跨域名义通路，逐个见附表（含瑞士、南非内陆等）。对内陆和共用外港的修正方向是补一条有据的国内/跨境接驳，不是画一个本国虚拟港。确切船期、停运、商品每批吨位、包销和税费必须另行查实。另有 **4 个源码刻意不连的河段**，如下表；它们是河段覆盖缺口，不是市场全断。
- **官署。** 54 个命名官署都能在运行目录找到声明区号；14 个同时存在显式地点绑定且与官署登记相同，另外 40 个通常用 `hub:` 座位，不在 181 点表，不能当 40 个坏绑。三个源码内置首脑（伦敦、东京、华盛顿）和这张表是同三个座位，不另加三座。用行政记录、地图多边形命中、经济节点三列分别检查；`market_polity_id` 是经济提示，不是法律主权。

| 优先 | 记录 | 已证实/待核 | 修复与验收 |
|---|---|---|---|
| P0 | `place:istanbul` / `port_istanbul` | 官署和安装目录的显式绑定都是 **8459**。点 (28.974277,41.017602) 与港点 (28.94966,41.01384) 命中显示层 **8458**（同母区 TUR-2265 的非权属回退）；城市运输源 [`cities.json`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/data/world_map/cities.json#L27) 写 **(28.5,41.1)**，离正式市场点约 **40.8 km** | 不把 8459 改回 8458。对齐港、城、市场和历史多边形/高精度区号，分别验证官署查找、港口靠泊和贸易入口 |
| P1 | `hub:congo_free_state:boma`；`hub:sultanate_of_zanzibar:zanzibar_city` | 分别登记 **2578 / 8630**；近似点命中同母区无定年权属层 **2577 / 8629**。类似伊斯坦布尔的双层代理，不足以证明交易已错属 | 看高精度区号及 dated seat；先确认权属登记及港城别名，再改渲染/反查，不能覆盖现有主权 |
| P1 | `hub:sultanate_of_muscat_oman:masqat` | 官署登记 **6685**，点命中 **6686 / 9512**，后两者是 `political_map_region:oman`。6685 既无法律权属也无经济提示 | 核对真实驻地和经济单元代理，明确登记「历史政府驻地」与「地理展示区域」的双键，不把两个 ID 互换 |
| P1 | `hub:republic_of_liberia:monrovia` | 登记 **5282**，采用的点未被本显示多边形覆盖 | 优先查港城点落岸、历史聚落和行政栅格，覆核 5282，未核前不把它判成海外领土 |
| P2 | 里斯本 7140、哥本哈根 2918 | 点落原登记区，法律字段空，但 `market_polity_id` 分别是葡萄牙、丹麦 | 保留经济代理，人工补来源字段或调校验说明，不能武断补成法律主权 |
| 对照 | 伦敦 Surrey **531** 与另一地图版本 Middlesex **503** | 本次正式目录的伦敦显式、官署、显示命中不冲突；Wave 9-B 地图留有不同底座的已知代理 | 保持现版 531；在数据包清单上固定版本，不能靠扫描脚本把两套地图合并 |
| P1 | 42 个邻站接驳 | 布尔日→巴黎 197.2 km、图尔→南特 171.3、布卢瓦→巴黎 159.5、勒芒→南特 157.9；没有给第一段虚构运价 | 优先查这 4 个的 1900 历史站点/可用线路，增加有据的集疏运时长与收费；保留 1900 未开通的负对照 |
| P2 | 波尔多、布雷斯特、加来三条港口标牌 | 51 个登记港口中，三条没有名义航段引用，不能由港口符号推断已运营；城市可能有可达的其他站 | 区分港口地标、可换装码头和有班期的贸易港；查明再补航段，不给三地一键设国际港 |
| P1 | 跨境铁路的边界/时代问题 | Chiasso 边界、Albury 两段、Chardjui、新布哈拉段以及 Dakar–Saint-Louis 等见逐端表；港边和边界误差不全是错绑 | Chiasso 两处缺点位可用命名表同站/同实体补证，不能复制为同一国家；Albury 查南北口换装，Chardjui 查线路和当时控制口径，Dakar–Saint-Louis 分当时经营者与今日行政 |
 
**刻意留空的内河段：** 贝拿勒斯→孟加拉三角洲、阿斯旺→亚历山大三角洲、斯坦利池→马塔迪、阿瑜陀耶→湄公河边界。前三角/边区类缺可定位终端，刚果河段有急流且源规则明确禁直接导航。仅在得到真实换装点与行程证据时增加陆运绕行，不能把亦不可航的河段标成已通。

## 三、503 家厂：缺料、接驳与本金

**判定不混口径：**

- **一批实物硬缺** = `每批毫单位−厂内实际毫库存−floor(本地货架×1000)` 大于 0。厂内预备料和本地同币种货架用 D0 原始值；这一算法甚至慷慨地把整个货架给一座厂，因此结果不依赖份额和价格，实缺可信。反过来，够一批不代表多厂竞争后仍都有料。
- **直连** = 同货运终端或一个目录运载边（折叠港城换装），不同库存市场；单独列有库存证据/仅潜在生产者/货架未知。不开引擎，距离、账与能运一批仍待核。没有可见库存不写「全球无货」。没有一跳也不等于无多跳。
- **自有钱不足** = 可用余额（不含冻结）小于 `7×round(名义日批数×单批工资)`。另列连一批工资都付不起；这是余额压力，不是实际工资票据违约，且不能把市场净发票和本厂资金相加冒充两份钱。日批数已经按开局档定义，不再乘一遍班数。
- **489 已完工** = `on/plants.tsv` 有 `batches>0`。D1、首周和 90 天是历史回放对照。没有完工也可能是负毛利、需求/劳动/买方配额中任一关拒绝，不单凭静态数据判破产。


| 扫描范围 | 家数 | 一批实物硬缺 | 自有钱不足七天 | 自有钱不足一批 | 489 D1 完工 | 489 首周完工 | 489 90 日未完工 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 历史登记厂 | 72 | 1 | 72 | 72 | 63 | 64 | 6 |
| 市场自动开局厂 | 431 | 137 | 276 | 0 | 198 | 250 | 126 |
| 总计 | **503** | **138** | **348** | **72** | **261** | **314** | **132** |

138 家硬缺的原料是一厂一项：原棉 39、油料 39、小麦 35、羊毛 24、黄麻 1；其中 64 家还不足七天自有工资。30 家在直连的**已观察**货架上找得到足额单一货源，108 家没找到；108 中，47 家直连可得证据为零或不够（包含没有直连库存节点的情形），61 家还存在未观测的直连货架。所有 138 家 489 D1 无完工，但 58 家后来完工，80 家 90 日始终没完工。**可证实的是第一批本地实物缺口，不是 138 家永久僵死。**

### 优先逐笔修

| 场景 | 可复核证据（金额为模拟最小货币单位） | 优先动作 |
|---|---|---|
| 自动厂批量生成空壳 | [`market_plants`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_enterprise/industry.rs#L275-L377) 允许很低的支持下限，又先留班次钱，再从剩余预算按整批预付非本地原料；没有形成整批时仍登记。138 家均缺首批，137 是市场自动生成 | 拆成「实物/采购可验证后开工」和「等待首批采购」两个状态。排序先验整批、已付物资、同日有效委托与航线；缺则缩配方规模（守原配方比例与最小批）或先转待投产；无真实供应不得给库存 |
| 缓解后仍亏的面粉厂 | Buffalo 小麦每批 10,000 毫单位、货架 88，缺 9,912；自有 2,820，七日满产工资 3,150；按 D0 补料报价每批约 –193，90 日未开。多伦多小麦缺 4,261，直连有可见货架，毛差约 –8，90 日也未开 | 两级验收：实物能到之后，还要核成品/工资/到底运费后的实际替代边际。24 家硬缺厂在 D0 粗算边际不正，不能只补货让长期亏损自动运行。缓冲应从实际库存按已成交配给，不抽走居民主粮 |
| 先看两处远接驳 | 布尔日面粉厂缺 9,331 毫单位小麦，名义接巴黎 **197 km**，初始替代边际约 –53，90 日未完工；图尔面粉厂缺 9,611，接南特 **171 km**，同样 90 日未完工 | 先用历史站/集运资料纠正物理采购路径，再查价格。二者都不应该被归类为「加钱就复工」 |
| 孟买染织厂 `firm:bombay_dyeing` | 厂址叫孟买，劳动池是全印度根，正式母表生产中心却是 `place:allahabad`；原材料不缺首批，自有 0，七日工资 5,845，90 日未完工 | 在工厂登记使用唯一可核的孟买厂址/本地劳动力池；核验 `plant_market` 优先级及实付委托，不能让买家市场名修饰厂址错误 |
| 巴库 Branobel 对照 | 名称在巴库，结算落俄国汇总市场，非证实地理错绑；自有 0、首批工资 439，却 D1 完工、90 日中 85 天有完工 | 单独登记历史厂点到负责库存/码头的中心；不把「没有本地玩家地名」当天生停工 |
| 秘鲁铁路 `firm:peruvian_corporation` | 利马、黄麻 60 毫单位用量，厂内 0、货架 52，缺 8；自有 0、首批工资 1,749，D1 0，不过 90 日里有 1 日完工 | 先校准黄麻的已有本地库存或可签整批运输，再核谁支付工资。两个原因分别追踪，不用很小的缺料量掩盖资金问题 |
| 伯利恒钢厂反例 | 自有 0、七日工资 9,114，但原材料已备，489 D1 1 批；72 个历史厂中 63 个 D1 有完工 | [`open_industry_accounts`](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_enterprise/industry.rs#L530-L536) 默认零金；[市场结算](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_enterprise/market_production.rs#L574-L676) 有实付委托/批次资金检查。**不向 72 家齐刷刷补一周工资。** 记下真实付款人、未付工资、未接单金额及本业务可动资金，再算缺口，只走已存在的现金或有对手方的借贷 |
 
**验收导出（后续开发单，不在本报告更改源码）：** 一行/厂/商品输出 `firm/site/PM/center/physical_terminal/lot_milli/prepaid_milli/local_available_milli/supplier_center/supplier_available_milli/required_slots/bookable_slots/budget_source/wage_payer/first_stop_code`，逐项记录库存扣减与失败原因。将静态 138 家和其余 365 家一起回填，分别验「有料无钱」「有钱无料」「有料有钱但不能整批装运」「自有余额 0 但实付委托启动」；扣除预付料，过同一现金守恒和 67 商品白名单。不动历史原厂，先把没有预备条件的自动厂改成可识别的待投产状态。旧 90 天只能作为对照，不应作为 492/493 验收门槛的替代。

### 可复核输入和算法

| 输入 | SHA-256 或版本 |
|---|---|
| 安装正式地图 `world.json` | `5fb81a9710b480596067cc157548f8f97ced9265bb16b467c1cbc0e9e52fa809` |
| 原始 `Build489-raw-inputs.zip/opening.json` | `070634600f3e1f3ea7a23807d7f1b39e958493f5ef16a9fabcee4c87a5dfb31d` |
| 原始 `Build489-raw-inputs.zip/on/plants.tsv` | `027b945fa79b988a72121242a965be14cf5eaf3cf2cce1b2fb1b7641421ff861` |
| 493 既有 `reserves.csv` 头行及 D0 行抽取（UTF-8） | `e4dcca6e594c74cba09950c498a90e405240106a9aa57c5eb6c1cef2863f5051` |
| `data/world_map/historical/{political_units_1900,major_economy_polity_crosswalk_1900,government_offices_1900,industrial_enterprises_1900}.json`；`data/alpha/{historical_transport_network_1900,historical_world_economy_1900}`；国内道路/海运/铁路目录 | `08af024454eb06a3579b51eab3c8bae3aae6f789` |

几何以 [经度,纬度] 做边界包含判断，先记录同一坐标可能命中的不同展示层，不能凭第一条候选判断法定区。运输按 1900 有效表、期初明细、显式别名接点建图，检查节点的正容量连通分量；最近运营站按大圆距离在同单元内计算。缺坐标不得用 0，0 代替。先验证 D0 散列及目录数，再对比本报告各类计数。以下清单保留机器可检索的 ID。


## 附录 A：点、官署、港口与铁路明细

### 54 个官署驻地逐行

| 政治单元 | 驻地 | 官署声明区 | 显式绑定区 | 几何候选区（前五） | 备注 |
| --- | --- | --- | --- | --- | --- |
| argentina_1900 | place:buenos_aires | 1517 | 1517 | 1517,9371 | 一致 |
| austria_hungary | place:vienna | 1594 | 1594 | 1593,1594,9372 | 一致 |
| bolivia_1900 | hub:bolivia_1900:la_paz | 2073 | — | 2073,9374 | 驻地未写显式表 |
| brazil_1900 | place:rio_de_janeiro | 9589 | 9589 | 9589,9375 | 一致 |
| british_isles_1900 | place:london | 531 | 531 | 531,1254,9376 | 一致 |
| chile_1900 | hub:chile_1900:santiago | 2413 | — | 2413,9377 | 驻地未写显式表 |
| congo_free_state | hub:congo_free_state:boma | 2578 | — | 2577 | 驻地未写显式表；官署区与点位图层不一致 |
| costa_rica_1900 | hub:costa_rica_1900:san_jose | 2761 | — | 2761,9380 | 驻地未写显式表 |
| country_fra | place:paris | 297 | 297 | 297,436,438,9381 | 一致 |
| dominican_republic_1900 | hub:dominican_republic_1900:santo_domingo | 2968 | — | 2968,9465 | 驻地未写显式表 |
| ecuador_1900 | hub:ecuador_1900:quito | 3081 | — | 3081,9467 | 驻地未写显式表 |
| el_salvador_1900 | hub:el_salvador_1900:san_salvador | 7636 | — | 7636,9468 | 驻地未写显式表 |
| emirate_of_afghanistan | hub:emirate_of_afghanistan:kabul | 1327 | — | 1327,9469 | 驻地未写显式表 |
| empire_of_japan | place:tokyo | 9544 | 9544 | 9544,9471 | 一致 |
| ethiopian_empire | hub:ethiopian_empire:addis_ababa | 3295 | — | 3295,3299,9472 | 驻地未写显式表 |
| german_empire | place:berlin | 573 | 573 | 573,572,9473 | 一致 |
| grand_duchy_of_luxembourg | hub:grand_duchy_of_luxembourg:luxembourg | 5461 | — | 5461,596,9474 | 驻地未写显式表 |
| guatemala_1900 | hub:guatemala_1900:guatemala_city | 4103 | — | 4103,9475 | 驻地未写显式表 |
| haiti_1900 | hub:haiti_1900:port_au_prince | 4286 | — | 4286,9476 | 驻地未写显式表 |
| honduras_1900 | hub:honduras_1900:tegucigalpa | 4192 | — | 4192,9477 | 驻地未写显式表 |
| kingdom_of_belgium | place:brussels | 1726 | 1726 | 1726,1727,9481 | 一致 |
| kingdom_of_bhutan | hub:kingdom_of_bhutan:thimphu | 2200 | — | 2200,9482 | 驻地未写显式表 |
| kingdom_of_denmark | hub:kingdom_of_denmark:copenhagen | 2918 | — | 2918 | 驻地未写显式表；官署区归属不一致 |
| kingdom_of_greece | hub:kingdom_of_greece:athens | 4043 | — | 4043,9484 | 驻地未写显式表 |
| kingdom_of_italy | place:rome | 4763 | 4763 | 4763,9485 | 一致 |
| kingdom_of_nepal | hub:kingdom_of_nepal:kathmandu | 6589 | — | 6589,9486 | 驻地未写显式表 |
| kingdom_of_netherlands | hub:kingdom_of_netherlands:amsterdam | 6503 | — | 6503,9487 | 驻地未写显式表 |
| kingdom_of_portugal | hub:kingdom_of_portugal:lisbon | 7140 | — | 7140 | 驻地未写显式表；官署区归属不一致 |
| kingdom_of_romania | hub:kingdom_of_romania:bucharest | 7231 | — | 7231,7299,9489 | 驻地未写显式表 |
| kingdom_of_serbia | hub:kingdom_of_serbia:belgrade | 7751 | — | 7751,9490 | 驻地未写显式表 |
| kingdom_of_siam | hub:kingdom_of_siam:bangkok | 8232 | — | 8232,9491 | 驻地未写显式表 |
| kingdom_of_spain | hub:kingdom_of_spain:madrid | 3215 | — | 3215,9492 | 驻地未写显式表 |
| korean_empire | hub:korean_empire:seoul | 5120 | — | 5118,5120,9493 | 驻地未写显式表 |
| mexican_republic | hub:mexican_republic:mexico_city | 9613 | — | 9613,9497 | 驻地未写显式表 |
| moroccan_sultanate | hub:moroccan_sultanate:rabat | 5608 | — | 5608,9498 | 驻地未写显式表 |
| nicaragua_1900 | hub:nicaragua_1900:managua | 6479 | — | 6479,9499 | 驻地未写显式表 |
| ottoman_empire | place:istanbul | 8459 | 8459 | 8458 | 官署区与点位图层不一致 |
| paraguay_1900 | hub:paraguay_1900:asuncion | 7177 | — | 7177,9502 | 驻地未写显式表 |
| persia_qajar | hub:persia_qajar:tehran | 4540 | — | 4540,9503 | 驻地未写显式表 |
| peru_1900 | hub:peru_1900:lima | 6783 | — | 6783,9504 | 驻地未写显式表 |
| principality_of_bulgaria | hub:principality_of_bulgaria:sofia | 1874 | — | 1874,9517 | 驻地未写显式表 |
| principality_of_montenegro | hub:principality_of_montenegro:cetinje | 6050 | — | 6050,9518 | 驻地未写显式表 |
| qing_empire | place:beijing | 9715 | 9715 | 9715,9519 | 一致 |
| republic_of_colombia_1900 | hub:republic_of_colombia_1900:bogota | 2662 | — | 2662,9520 | 驻地未写显式表 |
| republic_of_liberia | hub:republic_of_liberia:monrovia | 5282 | — |  | 驻地未写显式表；官署区与点位图层不一致 |
| russian_empire | place:st_petersburg | 1121 | 1121 | 1121,1174,9522 | 一致 |
| south_african_republic | place:pretoria | 9290 | 9290 | 9290,9523 | 一致 |
| sultanate_of_muscat_oman | hub:sultanate_of_muscat_oman:masqat | 6685 | — | 6686,9512 | 驻地未写显式表；官署区与点位图层不一致；官署区归属不一致 |
| sultanate_of_zanzibar | hub:sultanate_of_zanzibar:zanzibar_city | 8630 | — | 8629 | 驻地未写显式表；官署区与点位图层不一致 |
| sweden_norway_union | hub:sweden_norway_union:stockholm | 8030 | — | 8030,9526 | 驻地未写显式表 |
| swiss_confederation | hub:swiss_confederation:bern | 2379 | — | 2379,9527 | 驻地未写显式表 |
| united_states_1900 | place:washington | 9643 | 9643 | 9643,9529 | 一致 |
| uruguay_1900 | hub:uruguay_1900:montevideo | 8876 | — | 8876,9530 | 驻地未写显式表 |
| venezuela_1900 | hub:venezuela_1900:caracas | 9058 | — | 9058,9531 | 驻地未写显式表 |

### 51 港登记逐行（不等于 51 个可交易港）

| 港口 | 经济单元 | 城市/终端代理 | 目录点 | 几何候选区 | 现场筛查 |
| --- | --- | --- | --- | --- | --- |
| port_adelaide | cshapes_gw_903 | hub:cshapes_gw_903:adelaide | 138.59806, -34.93304 | 9581,9454 | 未见此类异常 |
| port_alexandria | khedivate_of_egypt | place:alexandria | 29.92000, 31.20000 | 3118,9480 | 未见此类异常 |
| port_antwerp | kingdom_of_belgium | place:antwerp | 4.40026, 51.22047 | 1742,9481 | 未见此类异常 |
| port_bombay | cshapes_gw_750 | hub:cshapes_gw_750:bombay | 72.88261, 19.07283 | 4425,9437 | 未见此类异常 |
| port_bordeaux | country_fra | place:bordeaux | -0.58000, 44.84000 | 124,395,9381 | 无航段引用 |
| port_boston | united_states_1900 | hub:united_states_1900:boston | -71.05977, 42.35843 | 9656,9529 | 未见此类异常 |
| port_bremen | german_empire | hub:german_empire:bremen | 8.80717, 53.07582 | 570,568,9473 | 未见此类异常 |
| port_brest | country_fra | place:brest | -4.49000, 48.39000 | 102,392,9381 | 无航段引用 |
| port_buenos_aires | argentina_1900 | place:buenos_aires | -58.38160, -34.60370 | 1517,9371 | 未见此类异常 |
| port_busan | korean_empire | hub:korean_empire:busan | 129.03004, 35.10168 | 5132 | 落在异属区候选 |
| port_cadiz | kingdom_of_spain | hub:kingdom_of_spain:cadiz | -6.28910, 36.52672 |  | 未见此类异常 |
| port_calais | country_fra | place:calais | 1.85000, 50.96000 | 251,429 | 无航段引用 |
| port_callao | peru_1900 | hub:peru_1900:callao | -77.14000, -12.05000 | 6736,9504 | 未见此类异常 |
| port_cartagena | republic_of_colombia_1900 | hub:republic_of_colombia_1900:cartagena | -75.52000, 10.37000 | 2680,9520 | 未见此类异常 |
| port_genoa | kingdom_of_italy | hub:kingdom_of_italy:genoa | 8.94439, 44.40478 | 4667,9485 | 未见此类异常 |
| port_guangzhou | qing_empire | hub:qing_empire:guangzhou | 113.25000, 23.11667 | 9707,9519 | 未见此类异常 |
| port_halifax | dominion_of_canada | hub:dominion_of_canada:halifax | -63.57688, 44.64269 | 9700 | 未见此类异常 |
| port_hamburg | german_empire | hub:german_empire:hamburg | 9.99302, 53.55073 | 574,572,9473 | 未见此类异常 |
| port_havana | cuba_occupation_1900 | hub:cuba_occupation_1900:havana | -82.38304, 23.13302 | 2792,9464 | 未见此类异常 |
| port_istanbul | ottoman_empire | place:istanbul | 28.94966, 41.01384 | 8458 | 落在异属区候选 |
| port_kobe | empire_of_japan | hub:empire_of_japan:kobe | 135.18300, 34.69130 | 9559,9471 | 未见此类异常 |
| port_kolkata | cshapes_gw_750 | place:kolkata | 88.36304, 22.56263 | 4446,9437 | 未见此类异常 |
| port_la_guaira | venezuela_1900 | hub:venezuela_1900:la_guaira | -66.93000, 10.60000 | 9056 | 落在异属区候选 |
| port_le_havre | country_fra | place:le_havre | 0.10000, 49.49000 | 301,439 | 未见此类异常 |
| port_lisbon | kingdom_of_portugal | hub:kingdom_of_portugal:lisbon | -9.14980, 38.72509 | 7141,9488 | 未见此类异常 |
| port_liverpool | british_isles_1900 | hub:british_isles_1900:liverpool | -2.97794, 53.41058 | 499,1254,9376 | 未见此类异常 |
| port_london | british_isles_1900 | place:london | 0.00000, 51.50000 | 494,1254,9376 | 未见此类异常 |
| port_marseille | country_fra | place:marseille | 5.37000, 43.29000 | 27,375,9381 | 未见此类异常 |
| port_melbourne | cshapes_gw_904 | hub:cshapes_gw_904:melbourne | 144.97307, -37.81809 | 9582,9455 | 未见此类异常 |
| port_montevideo | uruguay_1900 | hub:uruguay_1900:montevideo | -56.18682, -34.90538 | 8875 | 落在异属区候选 |
| port_montreal | dominion_of_canada | hub:dominion_of_canada:montreal | -73.58781, 45.50884 | 2318,9466 | 未见此类异常 |
| port_nagasaki | empire_of_japan | hub:empire_of_japan:nagasaki | 129.88333, 32.75000 | 9573,9471 | 未见此类异常 |
| port_naples | kingdom_of_italy | hub:kingdom_of_italy:naples | 14.26811, 40.85216 | 4719,9485 | 未见此类异常 |
| port_new_york | united_states_1900 | place:new_york | -74.00000, 40.70000 |  | 未见此类异常 |
| port_odessa | russian_empire | hub:russian_empire:odessa | 30.70806, 46.49196 | 734,1198,9522 | 未见此类异常 |
| port_port_said | khedivate_of_egypt | hub:khedivate_of_egypt:port_said | 32.29001, 31.25999 | 3108,9480 | 未见此类异常 |
| port_rio_de_janeiro | brazil_1900 | hub:brazil_1900:rio_de_janeiro | -43.21212, -22.90731 | 9589,9375 | 未见此类异常 |
| port_rotterdam | kingdom_of_netherlands | hub:kingdom_of_netherlands:rotterdam | 4.47917, 51.92250 | 6501,9487 | 未见此类异常 |
| port_san_francisco | united_states_1900 | hub:united_states_1900:san_francisco | -122.41942, 37.77493 | 9640,9529 | 未见此类异常 |
| port_santos | brazil_1900 | hub:brazil_1900:santos | -46.32850, -23.96184 | 9604,9375 | 未见此类异常 |
| port_shanghai | qing_empire | hub:qing_empire:shanghai | 121.45806, 31.22222 | 9710,9519 | 未见此类异常 |
| port_southampton | british_isles_1900 | hub:british_isles_1900:southampton | -1.40428, 50.90395 | 489,1254,9376 | 未见此类异常 |
| port_st_petersburg | russian_empire | place:st_petersburg | 30.31413, 59.93863 | 1121,1174,9522 | 未见此类异常 |
| port_sydney | cshapes_gw_901 | hub:cshapes_gw_901:sydney | 151.21255, -33.87137 | 9579,9452 | 未见此类异常 |
| port_trieste | austria_hungary | hub:austria_hungary:trieste | 13.77678, 45.64953 | 4825,9372 | 未见此类异常 |
| port_valparaiso | chile_1900 | hub:chile_1900:valparaiso | -71.61703, -33.04774 | 2416,9377 | 未见此类异常 |
| port_vancouver | dominion_of_canada | hub:dominion_of_canada:vancouver | -123.11934, 49.24966 | 9688,9466 | 未见此类异常 |
| port_veracruz | mexican_republic | hub:mexican_republic:veracruz | -96.14290, 19.18095 | 9633 | 未见此类异常 |
| port_vladivostok | russian_empire | hub:russian_empire:vladivostok | 131.87353, 43.10562 | 7410,9522 | 未见此类异常 |
| port_yokohama | empire_of_japan | hub:empire_of_japan:yokohama | 139.65000, 35.43333 | 9545 | 未见此类异常 |
| port_zanzibar | sultanate_of_zanzibar | hub:sultanate_of_zanzibar:zanzibar | 39.19000, -6.16000 | 8629 | 落在异属区候选 |

经济别名复核：釜山 5132、拉瓜伊拉 9056、蒙得维的亚 8875、桑给巴尔 8629 的 market_polity_id 对上港口经济单元，故只属「几何候选没有法定权属字段」，不是已证实落在外国；伊斯坦布尔见正文。

### 492 个铁路端点中的 13 条初筛异常

| 航段 ID | 一端 | 站 | 经济单元 | 目录点 | 命中区 | 疑点 |
| --- | --- | --- | --- | --- | --- | --- |
| rail:chiasso_como_san_giovanni | origin | Chiasso | swiss_confederation | — |  | 该行定位缺失 |
| rail:chiasso_como_san_giovanni | destination | Como | kingdom_of_italy | — |  | 该行定位缺失 |
| rail:it:verona_venice | destination | Venice | kingdom_of_italy | 12.33265, 45.43713 |  | 无显示多边形覆盖 |
| rail:ch:chiasso_bellinzona | origin | Chiasso | swiss_confederation | 9.03119, 45.83203 | 4813,9485 | 落在异属区候选 |
| rail:es:seville_cadiz | destination | Cádiz | kingdom_of_spain | -6.28910, 36.52672 |  | 无显示多边形覆盖 |
| rail:cape:cape_town_de_aar | origin | Cape Town | cshapes_gw_561 | 18.43304, -33.91806 | 9278 | 落在异属区候选 |
| rail:tn:tunis_la_goulette | destination | La Goulette | beylicate_of_tunis | 10.30700, 36.81900 |  | 无显示多边形覆盖 |
| rail:au:sydney_albury | destination | Albury | cshapes_gw_901 | 146.91800, -36.08100 | 9582,9455 | 落在异属区候选 |
| rail:au:albury_melbourne | origin | Albury | cshapes_gw_901 | 146.91800, -36.08100 | 9582,9455 | 落在异属区候选 |
| rail:bechuanaland:francistown_bulawayo | destination | Bulawayo | cshapes_gw_552 | 28.58333, -20.15000 | 9365,9496 | 落在异属区候选 |
| rail:transcaspian:chardjui_new_bukhara | origin | Chardjui | emirate_of_bukhara | 63.57861, 39.07328 | 8324,9479 | 落在异属区候选 |
| rail:senegal:dakar_saint_louis | origin | Dakar | cshapes_gw_433 | -17.45530, 14.70890 | 7552 | 落在异属区候选 |
| rail:senegal:dakar_saint_louis | destination | Saint-Louis | cshapes_gw_430 | -16.51000, 16.02000 | 6173,9396 | 落在异属区候选 |

复核降级：Cape Town 9278、Dakar 7552、Bulawayo 9365 等显示行已给出对应 market_polity_id 或地图权属别名；这些不是已证实跨国绑错。Como、Chiasso 的跨境旧行是缺本行经纬，并不证明节点缺失；水岸三处需校核站址与高精度栅格。

## 附录 B：331 市场全表

下表市场 ID 统一省略 market:。近站为源码支持的同单元接驳，距离为约值；直连计其他库存节点，同终端算候选，不代表已成交。本域港表示名义可达同经济单元海运端点。

| 市场 ID | 单元 | 显式行政区 | 货运节点 | 接驳 km | 直连候选数 | 本域港 | 异常/观察 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| center:hub:argentina_1900:rosario | argentina_1900 | — | hub:argentina_1900:rosario | — | 2 | 有 | — |
| center:hub:cshapes_gw_590:port_louis | cshapes_gw_590 | — | hub:cshapes_gw_590:port_louis | — | 2 | 有 | — |
| center:hub:dominion_of_canada:halifax | dominion_of_canada | — | hub:dominion_of_canada:halifax | — | 2 | 有 | — |
| center:hub:dominion_of_canada:ottawa | dominion_of_canada | — | hub:dominion_of_canada:ottawa | — | 2 | 有 | — |
| center:hub:kingdom_of_denmark:copenhagen | kingdom_of_denmark | — | hub:kingdom_of_denmark:copenhagen | — | 3 | 有 | — |
| center:hub:kingdom_of_portugal:lisbon | kingdom_of_portugal | — | hub:kingdom_of_portugal:lisbon | — | 2 | 有 | — |
| center:hub:kingdom_of_romania:bucharest | kingdom_of_romania | — | hub:kingdom_of_romania:bucharest | — | 1 | 无 | 无本单元可达海港 |
| center:hub:kingdom_of_spain:madrid | kingdom_of_spain | — | hub:kingdom_of_spain:madrid | — | 1 | 有 | — |
| center:hub:mexican_republic:mexico_city | mexican_republic | — | hub:mexican_republic:mexico_city | — | 2 | 有 | — |
| center:hub:mexican_republic:veracruz | mexican_republic | — | hub:mexican_republic:veracruz | — | 2 | 有 | — |
| center:hub:republic_of_colombia_1900:bogota | republic_of_colombia_1900 | — | hub:republic_of_colombia_1900:bogota | — | 1 | 有 | — |
| center:hub:sultanate_of_zanzibar:zanzibar_city | sultanate_of_zanzibar | — | hub:sultanate_of_zanzibar:zanzibar_city | — | 1 | 有 | — |
| center:hub:swiss_confederation:basel | swiss_confederation | — | hub:swiss_confederation:basel | — | 1 | 无 | 无本单元可达海港 |
| center:hub:swiss_confederation:bern | swiss_confederation | — | hub:swiss_confederation:bern | — | 1 | 无 | 无本单元可达海港 |
| center:hub:united_states_1900:baltimore | united_states_1900 | — | hub:united_states_1900:baltimore | — | 2 | 有 | — |
| center:hub:united_states_1900:buffalo | united_states_1900 | — | hub:united_states_1900:buffalo | — | 2 | 有 | — |
| center:hub:united_states_1900:detroit | united_states_1900 | — | hub:united_states_1900:detroit | — | 2 | 有 | — |
| center:hub:united_states_1900:memphis | united_states_1900 | — | hub:united_states_1900:memphis | — | 3 | 有 | — |
| center:place:abbeville | country_fra | 320 | place:rouen | 90.6 | 29 | 有 | 邻站接驳 |
| center:place:adelaide | cshapes_gw_903 | 9581 | hub:cshapes_gw_903:adelaide | — | 2 | 有 | — |
| center:place:alexandria | khedivate_of_egypt | 3118 | place:alexandria | — | 4 | 有 | — |
| center:place:algiers | cshapes_gw_615 | 3020 | hub:cshapes_gw_615:algiers | — | 3 | 有 | — |
| center:place:allahabad | cshapes_gw_750 | 4438 | hub:cshapes_gw_750:allahabad | — | 1 | 有 | — |
| center:place:amiens | country_fra | 321 | place:lille | 97.3 | 28 | 有 | 邻站接驳 |
| center:place:amsterdam | kingdom_of_netherlands | 6503 | hub:kingdom_of_netherlands:amsterdam | — | 1 | 有 | — |
| center:place:antwerp | kingdom_of_belgium | 1742 | place:antwerp | — | 4 | 有 | — |
| center:place:argentan | country_fra | 245 | place:le_havre | 83.9 | 9 | 有 | 邻站接驳 |
| center:place:arras | country_fra | 249 | place:lille | 42.2 | 28 | 有 | 邻站接驳 |
| center:place:auxerre | country_fra | 361 | place:paris | 148.1 | 44 | 有 | 邻站接驳 |
| center:place:beauvais | country_fra | 239 | place:paris | 67.0 | 44 | 有 | 邻站接驳 |
| center:place:beijing | qing_empire | 9715 | place:beijing | — | 1 | 有 | — |
| center:place:benares | cshapes_gw_750 | 4438 | hub:cshapes_gw_750:benares | — | 1 | 有 | — |
| center:place:bergen | sweden_norway_union | 6546 | hub:sweden_norway_union:bergen | — | 1 | 有 | — |
| center:place:berlin | german_empire | 573 | place:berlin | — | 2 | 有 | — |
| center:place:bernay | country_fra | 94 | place:rouen | 53.6 | 29 | 有 | 邻站接驳 |
| center:place:birmingham | british_isles_1900 | 534 | hub:british_isles_1900:birmingham | — | 2 | 有 | — |
| center:place:bloemfontein | orange_free_state | 9288 | hub:orange_free_state:bloemfontein | — | 3 | 无 | 无本单元可达海港 |
| center:place:blois | country_fra | 159 | place:paris | 159.5 | 44 | 有 | 邻站接驳 |
| center:place:bombay | cshapes_gw_750 | 4425 | hub:cshapes_gw_750:bombay | — | 5 | 有 | — |
| center:place:bordeaux | country_fra | 124 | place:bordeaux | — | 4 | 有 | — |
| center:place:boston | united_states_1900 | 9656 | hub:united_states_1900:boston | — | 2 | 有 | — |
| center:place:bourges | country_fra | 51 | place:paris | 197.2 | 44 | 有 | 邻站接驳 |
| center:place:brest | country_fra | 102 | place:brest | — | 1 | 有 | — |
| center:place:brussels | kingdom_of_belgium | 1726 | place:brussels | — | 3 | 有 | — |
| center:place:budapest | austria_hungary | 4295 | hub:austria_hungary:budapest | — | 1 | 有 | — |
| center:place:buenos_aires | argentina_1900 | 1517 | place:buenos_aires | — | 6 | 有 | — |
| center:place:caen | country_fra | 30 | place:le_havre | 48.2 | 9 | 有 | 邻站接驳 |
| center:place:cairo | khedivate_of_egypt | 3099 | hub:khedivate_of_egypt:cairo | — | 2 | 有 | — |
| center:place:calais | country_fra | 251 | place:calais | — | 6 | 有 | — |
| center:place:cambrai | country_fra | 233 | place:lille | 51.9 | 28 | 有 | 邻站接驳 |
| center:place:canton | qing_empire | 9707 | hub:qing_empire:guangzhou | — | 3 | 有 | — |
| center:place:cape_town | cshapes_gw_561 | 9278 | hub:cshapes_gw_561:cape_town | — | 1 | 有 | — |
| center:place:chalons_sur_marne | country_fra | 203 | hub:country_fra:reims | 42.5 | 28 | 有 | 邻站接驳 |
| center:place:chantilly | country_fra | 242 | place:paris | 38.6 | 44 | 有 | 邻站接驳 |
| center:place:chartres | country_fra | 98 | place:paris | 78.1 | 44 | 有 | 邻站接驳 |
| center:place:chateau_thierry | country_fra | 62 | hub:country_fra:reims | 51.6 | 28 | 有 | 邻站接驳 |
| center:place:chicago | united_states_1900 | 9650 | hub:united_states_1900:chicago | — | 1 | 有 | — |
| center:place:cologne | german_empire | 580 | place:cologne | — | 0 | 有 | — |
| center:place:compiegne | country_fra | 241 | place:paris | 71.3 | 44 | 有 | 邻站接驳 |
| center:place:cordoba | argentina_1900 | 1483 | hub:argentina_1900:córdoba | 0.0 | 0 | 有 | 邻站接驳 |
| center:place:delhi | cshapes_gw_750 | 4407 | hub:cshapes_gw_750:delhi | — | 0 | 有 | — |
| center:place:denver | united_states_1900 | 9641 | hub:united_states_1900:denver | — | 0 | 有 | — |
| center:place:dieppe | country_fra | 300 | place:rouen | 53.2 | 29 | 有 | 邻站接驳 |
| center:place:douai | country_fra | 234 | place:lille | 28.8 | 28 | 有 | 邻站接驳 |
| center:place:dover | british_isles_1900 | 494 | place:dover | — | 1 | 有 | — |
| center:place:dreux | country_fra | 100 | place:paris | 73.5 | 44 | 有 | 邻站接驳 |
| center:place:dunkerque | country_fra | 235 | hub:country_fra:dunkirk | — | 1 | 有 | — |
| center:place:durban | cshapes_gw_562 | 9304 | hub:cshapes_gw_562:durban | — | 2 | 有 | — |
| center:place:edinburgh | british_isles_1900 | 482 | hub:british_isles_1900:edinburgh | — | 2 | 有 | — |
| center:place:epernay | country_fra | 204 | hub:country_fra:reims | 25.5 | 28 | 有 | 邻站接驳 |
| center:place:etampes | country_fra | 315 | place:paris | 48.9 | 44 | 有 | 邻站接驳 |
| center:place:evreux | country_fra | 95 | place:rouen | 46.7 | 29 | 有 | 邻站接驳 |
| center:place:fontainebleau | country_fra | 308 | place:paris | 56.0 | 44 | 有 | 邻站接驳 |
| center:place:frankfurt | german_empire | 2853 | hub:german_empire:frankfurt | — | 0 | 有 | — |
| center:place:ghent | kingdom_of_belgium | 1736 | place:ghent | — | 7 | 有 | — |
| center:place:glasgow | british_isles_1900 | 487 | hub:british_isles_1900:glasgow | — | 1 | 有 | — |
| center:place:hamburg | german_empire | 574 | hub:german_empire:hamburg | — | 4 | 有 | — |
| center:place:hankow | qing_empire | 2463 | hub:qing_empire:hankou | — | 2 | 有 | — |
| center:place:hiroshima | empire_of_japan | 9565 | hub:empire_of_japan:hiroshima | — | 0 | 有 | — |
| center:place:irkutsk | russian_empire | 1248 | hub:russian_empire:irkutsk | — | 0 | 有 | — |
| center:place:istanbul | ottoman_empire | 8459 | place:istanbul | — | 3 | 有 | 市场/站点偏移>20km；绑定区与点位不符 |
| center:place:johannesburg | south_african_republic | 9290 | hub:south_african_republic:johannesburg | — | 2 | 无 | 无本单元可达海港 |
| center:place:karachi | cshapes_gw_750 | 6705 | hub:cshapes_gw_750:karachi | — | 2 | 有 | — |
| center:place:kazan | russian_empire | 1023 | hub:russian_empire:kazan | — | 3 | 有 | — |
| center:place:kimberley | cshapes_gw_561 | 9273 | hub:cshapes_gw_561:kimberley | — | 0 | 有 | — |
| center:place:kobe | empire_of_japan | 9559 | hub:empire_of_japan:kobe | — | 5 | 有 | — |
| center:place:kolkata | cshapes_gw_750 | 4446 | place:kolkata | — | 5 | 有 | — |
| center:place:kortrijk | kingdom_of_belgium | 1740 | place:kortrijk | — | 1 | 有 | — |
| center:place:kyoto | empire_of_japan | 9557 | hub:empire_of_japan:kyoto | — | 2 | 有 | — |
| center:place:lahore | cshapes_gw_750 | 6703 | hub:cshapes_gw_750:lahore | — | 0 | 有 | — |
| center:place:laon | country_fra | 67 | hub:country_fra:reims | 44.0 | 28 | 有 | 邻站接驳 |
| center:place:le_havre | country_fra | 301 | place:le_havre | — | 9 | 有 | — |
| center:place:le_mans | country_fra | 286 | place:nantes | 157.9 | 24 | 有 | 邻站接驳 |
| center:place:leipzig | german_empire | 2879 | hub:german_empire:leipzig | — | 0 | 有 | — |
| center:place:lille | country_fra | 236 | place:lille | — | 28 | 有 | — |
| center:place:lima | peru_1900 | 6783 | hub:peru_1900:lima | — | 1 | 有 | — |
| center:place:lisieux | country_fra | 31 | place:le_havre | 39.7 | 9 | 有 | 邻站接驳 |
| center:place:liverpool | british_isles_1900 | 499 | hub:british_isles_1900:liverpool | — | 7 | 有 | — |
| center:place:london | british_isles_1900 | 531 | place:london | — | 11 | 有 | — |
| center:place:lucknow | cshapes_gw_750 | 4438 | hub:cshapes_gw_750:lucknow | — | 0 | 有 | — |
| center:place:lyon | country_fra | 272 | place:lyon | — | 22 | 有 | — |
| center:place:madras | cshapes_gw_750 | 4462 | hub:cshapes_gw_750:madras | — | 0 | 有 | — |
| center:place:manchester | british_isles_1900 | 499 | hub:british_isles_1900:manchester | — | 1 | 有 | — |
| center:place:mantes | country_fra | 314 | place:paris | 48.8 | 44 | 有 | 邻站接驳 |
| center:place:marseille | country_fra | 27 | place:marseille | — | 6 | 有 | — |
| center:place:meaux | country_fra | 305 | place:paris | 40.2 | 44 | 有 | 邻站接驳 |
| center:place:melbourne | cshapes_gw_904 | 9582 | hub:cshapes_gw_904:melbourne | — | 5 | 有 | — |
| center:place:melun | country_fra | 306 | place:paris | 41.0 | 44 | 有 | 邻站接驳 |
| center:place:milan | kingdom_of_italy | 4811 | hub:kingdom_of_italy:milan | — | 1 | 有 | — |
| center:place:montargis | country_fra | 177 | place:paris | 99.6 | 44 | 有 | 邻站接驳 |
| center:place:montevideo | uruguay_1900 | 8875 | hub:uruguay_1900:montevideo | — | 3 | 有 | — |
| center:place:montreal | dominion_of_canada | 2318 | hub:dominion_of_canada:montreal | — | 4 | 有 | — |
| center:place:moscow | russian_empire | 1204 | place:moscow | — | 3 | 有 | — |
| center:place:munich | german_empire | 2873 | hub:german_empire:munich | — | 0 | 有 | — |
| center:place:nagoya | empire_of_japan | 9554 | hub:empire_of_japan:nagoya | — | 2 | 有 | — |
| center:place:nanking | qing_empire | 9710 | hub:qing_empire:nanjing | — | 3 | 有 | — |
| center:place:nantes | country_fra | 172 | place:nantes | — | 24 | 有 | — |
| center:place:new_orleans | united_states_1900 | 9655 | hub:united_states_1900:new_orleans | — | 1 | 有 | — |
| center:place:new_york | united_states_1900 | 9671 | place:new_york | — | 9 | 有 | — |
| center:place:newcastle | british_isles_1900 | 511 | hub:british_isles_1900:newcastle | — | 2 | 有 | — |
| center:place:nizhny_novgorod | russian_empire | 1003 | hub:russian_empire:nizhny_novgorod | — | 2 | 有 | — |
| center:place:oakland | united_states_1900 | 9640 | hub:united_states_1900:oakland | — | 1 | 有 | — |
| center:place:odessa | russian_empire | 734 | hub:russian_empire:odessa | — | 2 | 有 | — |
| center:place:ogden | united_states_1900 | 9681 | hub:united_states_1900:ogden | — | 1 | 有 | — |
| center:place:omaha | united_states_1900 | 9666 | hub:united_states_1900:omaha | — | 0 | 有 | — |
| center:place:omsk | russian_empire | 1252 | hub:russian_empire:omsk | — | 0 | 有 | — |
| center:place:oran | cshapes_gw_615 | 2981 | hub:cshapes_gw_615:oran | — | 1 | 有 | — |
| center:place:orleans | country_fra | 178 | place:paris | 111.1 | 44 | 有 | 邻站接驳 |
| center:place:osaka | empire_of_japan | 9558 | hub:empire_of_japan:osaka | — | 2 | 有 | — |
| center:place:oslo | sweden_norway_union | 6560 | hub:sweden_norway_union:oslo | — | 1 | 有 | — |
| center:place:paris | country_fra | 297 | place:paris | — | 44 | 有 | — |
| center:place:philadelphia | united_states_1900 | 9675 | hub:united_states_1900:philadelphia | — | 1 | 有 | — |
| center:place:pontoise | country_fra | 311 | place:paris | 28.3 | 44 | 有 | 邻站接驳 |
| center:place:poona | cshapes_gw_750 | 4425 | hub:cshapes_gw_750:poona | — | 1 | 有 | — |
| center:place:port_said | khedivate_of_egypt | 3108 | hub:khedivate_of_egypt:port_said | — | 3 | 有 | — |
| center:place:prague | austria_hungary | 2835 | hub:austria_hungary:prague | — | 0 | 有 | — |
| center:place:pretoria | south_african_republic | 9290 | hub:south_african_republic:pretoria | — | 2 | 无 | 无本单元可达海港 |
| center:place:rambouillet | country_fra | 312 | place:paris | 45.0 | 44 | 有 | 邻站接驳 |
| center:place:reims | country_fra | 205 | hub:country_fra:reims | — | 28 | 有 | — |
| center:place:riga | russian_empire | 671 | hub:russian_empire:riga | — | 1 | 有 | — |
| center:place:rio_de_janeiro | brazil_1900 | 9589 | hub:brazil_1900:rio_de_janeiro | — | 4 | 有 | — |
| center:place:rome | kingdom_of_italy | 4763 | hub:kingdom_of_italy:rome | — | 1 | 有 | — |
| center:place:rosario | argentina_1900 | 1512 | hub:argentina_1900:rosario | — | 2 | 有 | — |
| center:place:rouen | country_fra | 302 | place:rouen | — | 29 | 有 | — |
| center:place:sacramento | united_states_1900 | 9640 | hub:united_states_1900:sacramento | — | 1 | 有 | — |
| center:place:saigon | cshapes_gw_815 | 9181 | hub:cshapes_gw_815:saigon | — | 2 | 有 | — |
| center:place:saint_denis | country_fra | 298 | place:paris | 8.8 | 44 | 有 | 邻站接驳 |
| center:place:saint_quentin | country_fra | 73 | hub:country_fra:reims | 84.1 | 28 | 有 | 邻站接驳 |
| center:place:salt_lake_city | united_states_1900 | 9681 | hub:united_states_1900:salt_lake_city | — | 1 | 有 | — |
| center:place:samara | russian_empire | 1052 | hub:russian_empire:samara | — | 2 | 有 | — |
| center:place:santiago | chile_1900 | 2413 | hub:chile_1900:santiago | — | 2 | 有 | — |
| center:place:santos | brazil_1900 | 9604 | hub:brazil_1900:santos | — | 2 | 有 | — |
| center:place:sens | country_fra | 363 | place:paris | 100.4 | 44 | 有 | 邻站接驳 |
| center:place:shanghai | qing_empire | 9710 | hub:qing_empire:shanghai | — | 5 | 有 | — |
| center:place:soissons | country_fra | 78 | hub:country_fra:reims | 52.7 | 28 | 有 | 邻站接驳 |
| center:place:st_louis | united_states_1900 | 9661 | hub:united_states_1900:st_louis | — | 1 | 有 | — |
| center:place:st_petersburg | russian_empire | 1121 | place:st_petersburg | — | 3 | 有 | — |
| center:place:stockholm | sweden_norway_union | 8029 | hub:sweden_norway_union:stockholm | — | 2 | 有 | — |
| center:place:sydney | cshapes_gw_901 | 9579 | hub:cshapes_gw_901:sydney | — | 4 | 有 | — |
| center:place:tianjin | qing_empire | 9715 | hub:qing_empire:tianjin | — | 0 | 有 | — |
| center:place:tokyo | empire_of_japan | 9544 | place:tokyo | — | 2 | 有 | — |
| center:place:toronto | dominion_of_canada | 9701 | hub:dominion_of_canada:toronto | — | 1 | 有 | — |
| center:place:toulouse | country_fra | 114 | place:toulouse | — | 1 | 有 | — |
| center:place:tournai | kingdom_of_belgium | 1724 | place:tournai | — | 1 | 有 | — |
| center:place:tours | country_fra | 145 | place:nantes | 171.3 | 24 | 有 | 邻站接驳 |
| center:place:troyes | country_fra | 10 | hub:country_fra:reims | 107.3 | 28 | 有 | 邻站接驳 |
| center:place:tunis | beylicate_of_tunis | 8407 | hub:beylicate_of_tunis:tunis | — | 1 | 有 | — |
| center:place:turin | kingdom_of_italy | 4784 | hub:kingdom_of_italy:turin | — | 1 | 有 | — |
| center:place:valenciennes | country_fra | 237 | place:lille | 44.7 | 28 | 有 | 邻站接驳 |
| center:place:valparaiso | chile_1900 | 2416 | hub:chile_1900:valparaiso | — | 2 | 有 | — |
| center:place:vancouver | dominion_of_canada | 9688 | hub:dominion_of_canada:vancouver | — | 1 | 有 | — |
| center:place:venice | kingdom_of_italy | 4833 | hub:kingdom_of_italy:venice | — | 0 | 有 | — |
| center:place:versailles | country_fra | 313 | place:paris | 17.0 | 44 | 有 | 邻站接驳 |
| center:place:vienna | austria_hungary | 1594 | place:vienna | — | 2 | 有 | — |
| center:place:warsaw | russian_empire | 1184 | hub:russian_empire:warsaw | — | 0 | 有 | — |
| center:place:washington | united_states_1900 | 9643 | place:washington | — | 2 | 有 | — |
| center:place:winnipeg | dominion_of_canada | 9697 | hub:dominion_of_canada:winnipeg | — | 0 | 有 | — |
| center:place:yokohama | empire_of_japan | 9545 | hub:empire_of_japan:yokohama | — | 5 | 有 | — |
| center:place:york | british_isles_1900 | 540 | hub:british_isles_1900:york | — | 2 | 有 | — |
| center:place:zurich | swiss_confederation | 2370 | hub:swiss_confederation:zurich | — | 0 | 无 | 无本单元可达海港 |
| legacy_aggregate:argentina_1900 | argentina_1900 | — | area:argentina_1900 | — | 1 | 有 | — |
| legacy_aggregate:austria_hungary | austria_hungary | — | area:austria_hungary | — | 1 | 有 | — |
| legacy_aggregate:beylicate_of_tunis | beylicate_of_tunis | — | area:beylicate_of_tunis | — | 1 | 有 | — |
| legacy_aggregate:bolivia_1900 | bolivia_1900 | — | area:bolivia_1900 | — | 0 | 无 | — |
| legacy_aggregate:brazil_1900 | brazil_1900 | — | area:brazil_1900 | — | 1 | 有 | — |
| legacy_aggregate:british_isles_1900 | british_isles_1900 | — | area:british_isles_1900 | — | 2 | 有 | — |
| legacy_aggregate:chile_1900 | chile_1900 | — | area:chile_1900 | — | 1 | 有 | — |
| legacy_aggregate:colony_of_newfoundland | colony_of_newfoundland | — | area:colony_of_newfoundland | — | 0 | 有 | — |
| legacy_aggregate:congo_free_state | congo_free_state | — | area:congo_free_state | — | 0 | 有 | — |
| legacy_aggregate:costa_rica_1900 | costa_rica_1900 | — | area:costa_rica_1900 | — | 0 | 有 | — |
| legacy_aggregate:country_fra | country_fra | — | area:country_fra | — | 23 | 有 | — |
| legacy_aggregate:cshapes_gw_110 | cshapes_gw_110 | — | area:cshapes_gw_110 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_115 | cshapes_gw_115 | — | area:cshapes_gw_115 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_120 | cshapes_gw_120 | — | area:cshapes_gw_120 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_3 | cshapes_gw_3 | — | area:cshapes_gw_3 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_31 | cshapes_gw_31 | — | area:cshapes_gw_31 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_338 | cshapes_gw_338 | — | area:cshapes_gw_338 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_3461 | cshapes_gw_3461 | — | area:cshapes_gw_3461 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_3462 | cshapes_gw_3462 | — | area:cshapes_gw_3462 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_4 | cshapes_gw_4 | — | area:cshapes_gw_4 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_402 | cshapes_gw_402 | — | area:cshapes_gw_402 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_404 | cshapes_gw_404 | — | area:cshapes_gw_404 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_411 | cshapes_gw_411 | — | area:cshapes_gw_411 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_420 | cshapes_gw_420 | — | area:cshapes_gw_420 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_430 | cshapes_gw_430 | — | area:cshapes_gw_430 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_433 | cshapes_gw_433 | — | area:cshapes_gw_433 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_434 | cshapes_gw_434 | — | area:cshapes_gw_434 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_437 | cshapes_gw_437 | — | area:cshapes_gw_437 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_438 | cshapes_gw_438 | — | area:cshapes_gw_438 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_451 | cshapes_gw_451 | — | area:cshapes_gw_451 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_452 | cshapes_gw_452 | — | area:cshapes_gw_452 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_460 | cshapes_gw_460 | — | area:cshapes_gw_460 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_470 | cshapes_gw_470 | — | area:cshapes_gw_470 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_4781 | cshapes_gw_4781 | — | area:cshapes_gw_4781 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_4783 | cshapes_gw_4783 | — | area:cshapes_gw_4783 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_4784 | cshapes_gw_4784 | — | area:cshapes_gw_4784 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_481 | cshapes_gw_481 | — | area:cshapes_gw_481 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_484 | cshapes_gw_484 | — | area:cshapes_gw_484 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_500 | cshapes_gw_500 | — | area:cshapes_gw_500 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_501 | cshapes_gw_501 | — | area:cshapes_gw_501 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_51 | cshapes_gw_51 | — | area:cshapes_gw_51 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_510 | cshapes_gw_510 | — | area:cshapes_gw_510 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_52 | cshapes_gw_52 | — | area:cshapes_gw_52 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_5200 | cshapes_gw_5200 | — | area:cshapes_gw_5200 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_521 | cshapes_gw_521 | — | area:cshapes_gw_521 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_522 | cshapes_gw_522 | — | area:cshapes_gw_522 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_53 | cshapes_gw_53 | — | area:cshapes_gw_53 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_531 | cshapes_gw_531 | — | area:cshapes_gw_531 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_540 | cshapes_gw_540 | — | area:cshapes_gw_540 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_541 | cshapes_gw_541 | — | area:cshapes_gw_541 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_5518 | cshapes_gw_5518 | — | area:cshapes_gw_5518 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_5519 | cshapes_gw_5519 | — | area:cshapes_gw_5519 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_552 | cshapes_gw_552 | — | area:cshapes_gw_552 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_553 | cshapes_gw_553 | — | area:cshapes_gw_553 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_561 | cshapes_gw_561 | — | area:cshapes_gw_561 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_562 | cshapes_gw_562 | — | area:cshapes_gw_562 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_565 | cshapes_gw_565 | — | area:cshapes_gw_565 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_570 | cshapes_gw_570 | — | area:cshapes_gw_570 | — | 1 | 无 | — |
| legacy_aggregate:cshapes_gw_571 | cshapes_gw_571 | — | area:cshapes_gw_571 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_572 | cshapes_gw_572 | — | area:cshapes_gw_572 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_580 | cshapes_gw_580 | — | area:cshapes_gw_580 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_585 | cshapes_gw_585 | — | area:cshapes_gw_585 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_590 | cshapes_gw_590 | — | area:cshapes_gw_590 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_6 | cshapes_gw_6 | — | area:cshapes_gw_6 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_610 | cshapes_gw_610 | — | area:cshapes_gw_610 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_615 | cshapes_gw_615 | — | area:cshapes_gw_615 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_625 | cshapes_gw_625 | — | area:cshapes_gw_625 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_65 | cshapes_gw_65 | — | area:cshapes_gw_65 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_66 | cshapes_gw_66 | — | area:cshapes_gw_66 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_750 | cshapes_gw_750 | — | area:cshapes_gw_750 | — | 4 | 有 | — |
| legacy_aggregate:cshapes_gw_780 | cshapes_gw_780 | — | area:cshapes_gw_780 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_781 | cshapes_gw_781 | — | area:cshapes_gw_781 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_80 | cshapes_gw_80 | — | area:cshapes_gw_80 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_811 | cshapes_gw_811 | — | area:cshapes_gw_811 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_812 | cshapes_gw_812 | — | area:cshapes_gw_812 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_815 | cshapes_gw_815 | — | area:cshapes_gw_815 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_821 | cshapes_gw_821 | — | area:cshapes_gw_821 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_822 | cshapes_gw_822 | — | area:cshapes_gw_822 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_823 | cshapes_gw_823 | — | area:cshapes_gw_823 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_824 | cshapes_gw_824 | — | area:cshapes_gw_824 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_827 | cshapes_gw_827 | — | area:cshapes_gw_827 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_840 | cshapes_gw_840 | — | area:cshapes_gw_840 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_850 | cshapes_gw_850 | — | area:cshapes_gw_850 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_860 | cshapes_gw_860 | — | area:cshapes_gw_860 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_901 | cshapes_gw_901 | — | area:cshapes_gw_901 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_902 | cshapes_gw_902 | — | area:cshapes_gw_902 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_903 | cshapes_gw_903 | — | area:cshapes_gw_903 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_904 | cshapes_gw_904 | — | area:cshapes_gw_904 | — | 1 | 有 | — |
| legacy_aggregate:cshapes_gw_905 | cshapes_gw_905 | — | area:cshapes_gw_905 | — | 0 | 无 | — |
| legacy_aggregate:cshapes_gw_906 | cshapes_gw_906 | — | area:cshapes_gw_906 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_911 | cshapes_gw_911 | — | area:cshapes_gw_911 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_912 | cshapes_gw_912 | — | area:cshapes_gw_912 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_920 | cshapes_gw_920 | — | area:cshapes_gw_920 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_930 | cshapes_gw_930 | — | area:cshapes_gw_930 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_940 | cshapes_gw_940 | — | area:cshapes_gw_940 | — | 0 | 有 | — |
| legacy_aggregate:cshapes_gw_950 | cshapes_gw_950 | — | area:cshapes_gw_950 | — | 0 | 有 | — |
| legacy_aggregate:cuba_occupation_1900 | cuba_occupation_1900 | — | area:cuba_occupation_1900 | — | 0 | 有 | — |
| legacy_aggregate:dominican_republic_1900 | dominican_republic_1900 | — | area:dominican_republic_1900 | — | 0 | 有 | — |
| legacy_aggregate:dominion_of_canada | dominion_of_canada | — | area:dominion_of_canada | — | 2 | 有 | — |
| legacy_aggregate:ecuador_1900 | ecuador_1900 | — | area:ecuador_1900 | — | 0 | 有 | — |
| legacy_aggregate:el_salvador_1900 | el_salvador_1900 | — | area:el_salvador_1900 | — | 0 | 有 | — |
| legacy_aggregate:emirate_of_afghanistan | emirate_of_afghanistan | — | area:emirate_of_afghanistan | — | 1 | 无 | — |
| legacy_aggregate:emirate_of_bukhara | emirate_of_bukhara | — | area:emirate_of_bukhara | — | 0 | 无 | — |
| legacy_aggregate:empire_of_japan | empire_of_japan | — | area:empire_of_japan | — | 1 | 有 | — |
| legacy_aggregate:ethiopian_empire | ethiopian_empire | — | area:ethiopian_empire | — | 0 | 无 | — |
| legacy_aggregate:german_empire | german_empire | — | area:german_empire | — | 1 | 有 | — |
| legacy_aggregate:grand_duchy_of_luxembourg | grand_duchy_of_luxembourg | — | area:grand_duchy_of_luxembourg | — | 1 | 无 | — |
| legacy_aggregate:guatemala_1900 | guatemala_1900 | — | area:guatemala_1900 | — | 0 | 有 | — |
| legacy_aggregate:haiti_1900 | haiti_1900 | — | area:haiti_1900 | — | 0 | 有 | — |
| legacy_aggregate:honduras_1900 | honduras_1900 | — | area:honduras_1900 | — | 0 | 有 | — |
| legacy_aggregate:iceland_under_denmark | iceland_under_denmark | — | area:iceland_under_denmark | — | 0 | 有 | — |
| legacy_aggregate:khanate_of_khiva | khanate_of_khiva | — | area:khanate_of_khiva | — | 0 | 无 | — |
| legacy_aggregate:khedivate_of_egypt | khedivate_of_egypt | — | area:khedivate_of_egypt | — | 1 | 有 | — |
| legacy_aggregate:kingdom_of_belgium | kingdom_of_belgium | — | area:kingdom_of_belgium | — | 3 | 有 | — |
| legacy_aggregate:kingdom_of_bhutan | kingdom_of_bhutan | — | area:kingdom_of_bhutan | — | 1 | 无 | — |
| legacy_aggregate:kingdom_of_denmark | kingdom_of_denmark | — | area:kingdom_of_denmark | — | 1 | 有 | — |
| legacy_aggregate:kingdom_of_greece | kingdom_of_greece | — | area:kingdom_of_greece | — | 0 | 有 | — |
| legacy_aggregate:kingdom_of_italy | kingdom_of_italy | — | area:kingdom_of_italy | — | 1 | 有 | — |
| legacy_aggregate:kingdom_of_nepal | kingdom_of_nepal | — | area:kingdom_of_nepal | — | 1 | 无 | — |
| legacy_aggregate:kingdom_of_netherlands | kingdom_of_netherlands | — | area:kingdom_of_netherlands | — | 1 | 有 | — |
| legacy_aggregate:kingdom_of_portugal | kingdom_of_portugal | — | area:kingdom_of_portugal | — | 1 | 有 | — |
| legacy_aggregate:kingdom_of_romania | kingdom_of_romania | — | area:kingdom_of_romania | — | 1 | 无 | — |
| legacy_aggregate:kingdom_of_serbia | kingdom_of_serbia | — | area:kingdom_of_serbia | — | 0 | 无 | — |
| legacy_aggregate:kingdom_of_siam | kingdom_of_siam | — | area:kingdom_of_siam | — | 0 | 有 | — |
| legacy_aggregate:kingdom_of_spain | kingdom_of_spain | — | area:kingdom_of_spain | — | 1 | 有 | — |
| legacy_aggregate:korean_empire | korean_empire | — | area:korean_empire | — | 0 | 有 | — |
| legacy_aggregate:mexican_republic | mexican_republic | — | area:mexican_republic | — | 1 | 有 | — |
| legacy_aggregate:moroccan_sultanate | moroccan_sultanate | — | area:moroccan_sultanate | — | 0 | 有 | — |
| legacy_aggregate:nicaragua_1900 | nicaragua_1900 | — | area:nicaragua_1900 | — | 0 | 有 | — |
| legacy_aggregate:orange_free_state | orange_free_state | — | area:orange_free_state | — | 1 | 无 | — |
| legacy_aggregate:ottoman_empire | ottoman_empire | — | area:ottoman_empire | — | 1 | 有 | — |
| legacy_aggregate:paraguay_1900 | paraguay_1900 | — | area:paraguay_1900 | — | 0 | 无 | — |
| legacy_aggregate:persia_qajar | persia_qajar | — | area:persia_qajar | — | 0 | 有 | — |
| legacy_aggregate:peru_1900 | peru_1900 | — | area:peru_1900 | — | 1 | 有 | — |
| legacy_aggregate:principality_of_bulgaria | principality_of_bulgaria | — | area:principality_of_bulgaria | — | 0 | 有 | — |
| legacy_aggregate:principality_of_montenegro | principality_of_montenegro | — | area:principality_of_montenegro | — | 0 | 有 | — |
| legacy_aggregate:qing_empire | qing_empire | — | area:qing_empire | — | 5 | 有 | — |
| legacy_aggregate:republic_of_colombia_1900 | republic_of_colombia_1900 | — | area:republic_of_colombia_1900 | — | 1 | 有 | — |
| legacy_aggregate:republic_of_liberia | republic_of_liberia | — | area:republic_of_liberia | — | 0 | 有 | — |
| legacy_aggregate:russian_empire | russian_empire | — | area:russian_empire | — | 4 | 有 | — |
| legacy_aggregate:south_african_republic | south_african_republic | — | area:south_african_republic | — | 1 | 无 | — |
| legacy_aggregate:sultanate_of_brunei | sultanate_of_brunei | — | area:sultanate_of_brunei | — | 0 | 有 | — |
| legacy_aggregate:sultanate_of_muscat_oman | sultanate_of_muscat_oman | — | area:sultanate_of_muscat_oman | — | 0 | 有 | — |
| legacy_aggregate:sultanate_of_zanzibar | sultanate_of_zanzibar | — | area:sultanate_of_zanzibar | — | 1 | 有 | — |
| legacy_aggregate:sweden_norway_union | sweden_norway_union | — | area:sweden_norway_union | — | 3 | 有 | — |
| legacy_aggregate:swiss_confederation | swiss_confederation | — | area:swiss_confederation | — | 2 | 无 | — |
| legacy_aggregate:taiwan_under_japan | taiwan_under_japan | — | area:taiwan_under_japan | — | 0 | 有 | — |
| legacy_aggregate:trucial_states | trucial_states | — | area:trucial_states | — | 0 | 无 | — |
| legacy_aggregate:united_states_1900 | united_states_1900 | — | area:united_states_1900 | — | 3 | 有 | — |
| legacy_aggregate:uruguay_1900 | uruguay_1900 | — | area:uruguay_1900 | — | 1 | 有 | — |
| legacy_aggregate:venezuela_1900 | venezuela_1900 | — | area:venezuela_1900 | — | 0 | 有 | — |

## 附录 C：138 家开局缺一批的工厂

长 ID 在此及下表省略 firm:；市场省略 market:。用量/库存均为毫单位。直连观测数据：已知够量/未知货架，0/0 可表示没有直连库存节点；没有把容量、采购和刊价静态连通当成已签订单。首周/90 日见附录 D。

| 厂 ID | 材料 | 一批需 | 厂存 | 本地架 | 硬缺 | 直连已知够 / 未观测 | 489 完工天数 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| market_opening_market_center_hub_dominion_of_canada_halifax_flour_mill | wheat | 10000 | 0 | 1216 | 8784 | 0 / 1 | 0 |
| market_opening_market_center_hub_kingdom_of_spain_madrid_cotton_mill | raw_cotton | 5000 | 0 | 4802 | 198 | 1 / 0 | 0 |
| market_opening_market_center_hub_mexican_republic_mexico_city_cotton_mill | raw_cotton | 5000 | 0 | 2912 | 2088 | 1 / 1 | 0 |
| market_opening_market_center_hub_mexican_republic_veracruz_oil_press | oilseeds | 8000 | 0 | 1031 | 6969 | 0 / 2 | 0 |
| market_opening_market_center_hub_united_states_1900_baltimore_cotton_mill | raw_cotton | 5000 | 0 | 463 | 4537 | 0 / 2 | 0 |
| market_opening_market_center_hub_united_states_1900_buffalo_flour_mill | wheat | 10000 | 0 | 88 | 9912 | 0 / 1 | 0 |
| market_opening_market_center_hub_united_states_1900_detroit_wool_mill | wool | 5000 | 0 | 816 | 4184 | 0 / 2 | 0 |
| market_opening_market_center_hub_united_states_1900_memphis_cotton_mill | raw_cotton | 5000 | 0 | 477 | 4523 | 0 / 2 | 0 |
| market_opening_market_center_place_amiens_oil_press | oilseeds | 8000 | 0 | 124 | 7876 | 0 / 10 | 0 |
| market_opening_market_center_place_antwerp_flour_mill | wheat | 10000 | 0 | 2208 | 7792 | 0 / 4 | 0 |
| market_opening_market_center_place_argentan_flour_mill | wheat | 10000 | 0 | 192 | 9808 | 0 / 8 | 0 |
| market_opening_market_center_place_arras_flour_mill | wheat | 10000 | 0 | 264 | 9736 | 0 / 25 | 0 |
| market_opening_market_center_place_bernay_oil_press | oilseeds | 80 | 0 | 46 | 34 | 20 / 6 | 0 |
| market_opening_market_center_place_birmingham_wool_mill | wool | 5000 | 0 | 3325 | 1675 | 0 / 2 | 0 |
| market_opening_market_center_place_blois_oil_press | oilseeds | 8000 | 0 | 157 | 7843 | 0 / 20 | 0 |
| market_opening_market_center_place_bourges_flour_mill | wheat | 10000 | 0 | 669 | 9331 | 0 / 36 | 0 |
| market_opening_market_center_place_brest_flour_mill | wheat | 10000 | 0 | 633 | 9367 | 0 / 0 | 0 |
| market_opening_market_center_place_caen_flour_mill | wheat | 10000 | 0 | 343 | 9657 | 0 / 8 | 0 |
| market_opening_market_center_place_calais_oil_press | oilseeds | 8000 | 0 | 123 | 7877 | 0 / 5 | 0 |
| market_opening_market_center_place_chalons_sur_marne_flour_mill | wheat | 10000 | 0 | 453 | 9547 | 0 / 25 | 0 |
| market_opening_market_center_place_chantilly_oil_press | oilseeds | 80 | 0 | 41 | 39 | 19 / 20 | 0 |
| market_opening_market_center_place_compiegne_oil_press | oilseeds | 80 | 0 | 38 | 42 | 17 / 20 | 0 |
| market_opening_market_center_place_denver_flour_mill | wheat | 10000 | 0 | 121 | 9879 | 0 / 0 | 0 |
| market_opening_market_center_place_dreux_oil_press | oilseeds | 80 | 0 | 25 | 55 | 16 / 20 | 0 |
| market_opening_market_center_place_edinburgh_wool_mill | wool | 5000 | 0 | 1379 | 3621 | 0 / 2 | 0 |
| market_opening_market_center_place_etampes_oil_press | oilseeds | 80 | 0 | 39 | 41 | 18 / 20 | 0 |
| market_opening_market_center_place_evreux_oil_press | oilseeds | 80 | 0 | 65 | 15 | 23 / 6 | 0 |
| market_opening_market_center_place_fontainebleau_oil_press | oilseeds | 80 | 0 | 34 | 46 | 17 / 20 | 0 |
| market_opening_market_center_place_ghent_flour_mill | wheat | 10000 | 0 | 2157 | 7843 | 0 / 5 | 0 |
| market_opening_market_center_place_hamburg_wool_mill | wool | 5000 | 0 | 3202 | 1798 | 1 / 3 | 0 |
| market_opening_market_center_place_kolkata_cotton_mill | raw_cotton | 5000 | 0 | 853 | 4147 | 2 / 3 | 0 |
| market_opening_market_center_place_kortrijk_flour_mill | wheat | 10000 | 0 | 1685 | 8315 | 0 / 1 | 0 |
| market_opening_market_center_place_le_mans_flour_mill | wheat | 10000 | 0 | 324 | 9676 | 0 / 22 | 0 |
| market_opening_market_center_place_lisieux_oil_press | oilseeds | 80 | 0 | 48 | 32 | 6 / 3 | 0 |
| market_opening_market_center_place_lyon_wool_mill | wool | 5000 | 0 | 2336 | 2664 | 0 / 20 | 0 |
| market_opening_market_center_place_mantes_oil_press | oilseeds | 80 | 0 | 23 | 57 | 15 / 20 | 0 |
| market_opening_market_center_place_marseille_wool_mill | wool | 5000 | 0 | 1092 | 3908 | 0 / 5 | 0 |
| market_opening_market_center_place_meaux_oil_press | oilseeds | 80 | 0 | 61 | 19 | 24 / 20 | 0 |
| market_opening_market_center_place_melun_oil_press | oilseeds | 80 | 0 | 70 | 10 | 24 / 20 | 0 |
| market_opening_market_center_place_milan_wool_mill | wool | 5000 | 0 | 2877 | 2123 | 0 / 0 | 0 |
| market_opening_market_center_place_montargis_oil_press | oilseeds | 80 | 0 | 55 | 25 | 23 / 20 | 0 |
| market_opening_market_center_place_moscow_wool_mill | wool | 5000 | 0 | 749 | 4251 | 0 / 1 | 0 |
| market_opening_market_center_place_munich_wool_mill | wool | 5000 | 0 | 2533 | 2467 | 0 / 0 | 0 |
| market_opening_market_center_place_nantes_wool_mill | wool | 5000 | 0 | 1077 | 3923 | 0 / 22 | 0 |
| market_opening_market_center_place_oakland_cotton_mill | raw_cotton | 5000 | 0 | 500 | 4500 | 0 / 1 | 0 |
| market_opening_market_center_place_ogden_oil_press | oilseeds | 8000 | 0 | 50 | 7950 | 0 / 0 | 0 |
| market_opening_market_center_place_omaha_flour_mill | wheat | 10000 | 0 | 243 | 9757 | 0 / 0 | 0 |
| market_opening_market_center_place_omsk_flour_mill | wheat | 10000 | 0 | 186 | 9814 | 0 / 0 | 0 |
| market_opening_market_center_place_orleans_oil_press | oilseeds | 80 | 0 | 69 | 11 | 24 / 20 | 0 |
| market_opening_market_center_place_pontoise_oil_press | oilseeds | 80 | 0 | 63 | 17 | 24 / 20 | 0 |
| market_opening_market_center_place_pretoria_flour_mill | wheat | 10000 | 0 | 6987 | 3013 | 0 / 2 | 0 |
| market_opening_market_center_place_rambouillet_oil_press | oilseeds | 80 | 0 | 28 | 52 | 16 / 20 | 0 |
| market_opening_market_center_place_reims_flour_mill | wheat | 10000 | 0 | 187 | 9813 | 0 / 25 | 0 |
| market_opening_market_center_place_riga_wool_mill | wool | 5000 | 0 | 409 | 4591 | 0 / 1 | 0 |
| market_opening_market_center_place_rome_wool_mill | wool | 5000 | 0 | 2729 | 2271 | 0 / 1 | 0 |
| market_opening_market_center_place_rouen_oil_press | oilseeds | 8000 | 0 | 147 | 7853 | 0 / 6 | 0 |
| market_opening_market_center_place_salt_lake_city_oil_press | oilseeds | 80 | 0 | 12 | 68 | 0 / 0 | 0 |
| market_opening_market_center_place_samara_wool_mill | wool | 5000 | 0 | 308 | 4692 | 0 / 0 | 0 |
| market_opening_market_center_place_santos_cotton_mill | raw_cotton | 5000 | 0 | 1288 | 3712 | 1 / 1 | 0 |
| market_opening_market_center_place_sens_oil_press | oilseeds | 80 | 0 | 57 | 23 | 24 / 20 | 0 |
| market_opening_market_center_place_st_louis_cotton_mill | raw_cotton | 5000 | 0 | 1048 | 3952 | 0 / 0 | 0 |
| market_opening_market_center_place_toronto_flour_mill | wheat | 10000 | 0 | 5739 | 4261 | 1 / 0 | 0 |
| market_opening_market_center_place_toulouse_wool_mill | wool | 5000 | 0 | 1537 | 3463 | 0 / 0 | 0 |
| market_opening_market_center_place_tournai_flour_mill | wheat | 10000 | 0 | 2393 | 7607 | 0 / 1 | 0 |
| market_opening_market_center_place_tours_flour_mill | wheat | 10000 | 0 | 389 | 9611 | 0 / 22 | 0 |
| market_opening_market_center_place_troyes_flour_mill | wheat | 10000 | 0 | 411 | 9589 | 0 / 25 | 0 |
| market_opening_market_center_place_turin_wool_mill | wool | 5000 | 0 | 1478 | 3522 | 0 / 0 | 0 |
| market_opening_market_center_place_valenciennes_flour_mill | wheat | 10000 | 0 | 248 | 9752 | 0 / 25 | 0 |
| market_opening_market_center_place_vancouver_flour_mill | wheat | 10000 | 0 | 445 | 9555 | 0 / 1 | 0 |
| market_opening_market_center_place_vienna_wool_mill | wool | 5000 | 0 | 3344 | 1656 | 1 / 1 | 0 |
| market_opening_market_center_place_warsaw_wool_mill | wool | 5000 | 0 | 968 | 4032 | 0 / 0 | 0 |
| market_opening_market_center_place_washington_flour_mill | wheat | 10000 | 0 | 64 | 9936 | 0 / 2 | 0 |
| market_opening_market_legacy_aggregate_country_fra_flour_mill | wheat | 10000 | 0 | 190 | 9810 | 0 / 21 | 0 |
| market_opening_market_legacy_aggregate_cshapes_gw_580_flour_mill | wheat | 10000 | 0 | 4000 | 6000 | 0 / 0 | 0 |
| market_opening_market_legacy_aggregate_dominion_of_canada_flour_mill | wheat | 10000 | 0 | 1527 | 8473 | 0 / 1 | 0 |
| market_opening_market_legacy_aggregate_german_empire_wool_mill | wool | 5000 | 0 | 4816 | 184 | 0 / 1 | 0 |
| market_opening_market_legacy_aggregate_kingdom_of_portugal_cotton_mill | raw_cotton | 5000 | 0 | 3317 | 1683 | 1 / 0 | 0 |
| market_opening_market_legacy_aggregate_kingdom_of_romania_flour_mill | wheat | 10000 | 0 | 3225 | 6775 | 0 / 1 | 0 |
| market_opening_market_legacy_aggregate_sweden_norway_union_flour_mill | wheat | 10000 | 0 | 2152 | 7848 | 0 / 3 | 0 |
| market_opening_market_legacy_aggregate_uruguay_1900_oil_press | oilseeds | 8000 | 0 | 7104 | 896 | 0 / 1 | 0 |
| market_opening_market_center_place_alexandria_cotton_mill | raw_cotton | 5000 | 0 | 2556 | 2444 | 1 / 2 | 51 |
| market_opening_market_center_place_beijing_cotton_mill | raw_cotton | 5000 | 0 | 1535 | 3465 | 0 / 1 | 8 |
| market_opening_market_center_place_benares_cotton_mill | raw_cotton | 5000 | 0 | 1322 | 3678 | 1 / 0 | 45 |
| market_opening_market_center_place_bordeaux_wool_mill | wool | 5000 | 0 | 1278 | 3722 | 0 / 2 | 1 |
| market_opening_market_center_place_canton_cotton_mill | raw_cotton | 5000 | 0 | 1235 | 3765 | 0 / 3 | 68 |
| market_opening_market_center_place_chateau_thierry_oil_press | oilseeds | 80 | 0 | 57 | 23 | 18 / 10 | 1 |
| market_opening_market_center_place_dover_wool_mill | wool | 5000 | 0 | 2511 | 2489 | 0 / 1 | 31 |
| market_opening_market_center_place_durban_flour_mill | wheat | 10000 | 0 | 3993 | 6007 | 0 / 2 | 14 |
| market_opening_market_center_place_epernay_oil_press | oilseeds | 80 | 0 | 39 | 41 | 12 / 10 | 1 |
| market_opening_market_center_place_istanbul_cotton_mill | raw_cotton | 5000 | 0 | 1233 | 3767 | 1 / 1 | 41 |
| market_opening_market_center_place_karachi_cotton_mill | raw_cotton | 5000 | 0 | 209 | 4791 | 2 / 0 | 33 |
| market_opening_market_center_place_kazan_wool_mill | wool | 5000 | 0 | 408 | 4592 | 0 / 1 | 1 |
| market_opening_market_center_place_kyoto_cotton_mill | raw_cotton | 5000 | 0 | 784 | 4216 | 0 / 1 | 26 |
| market_opening_market_center_place_lucknow_cotton_mill | raw_cotton | 5000 | 0 | 122 | 4878 | 0 / 0 | 3 |
| market_opening_market_center_place_nagoya_cotton_mill | raw_cotton | 5000 | 0 | 981 | 4019 | 0 / 0 | 29 |
| market_opening_market_center_place_nizhny_novgorod_wool_mill | wool | 5000 | 0 | 387 | 4613 | 0 / 0 | 33 |
| market_opening_market_center_place_odessa_wool_mill | wool | 5000 | 0 | 438 | 4562 | 0 / 2 | 44 |
| market_opening_market_center_place_paris_wool_mill | wool | 5000 | 0 | 1315 | 3685 | 0 / 42 | 10 |
| market_opening_market_center_place_tunis_oil_press | oilseeds | 8000 | 0 | 2485 | 5515 | 0 / 1 | 71 |
| market_opening_market_center_place_yokohama_cotton_mill | raw_cotton | 5000 | 0 | 624 | 4376 | 0 / 4 | 24 |
| market_opening_market_legacy_aggregate_british_isles_1900_cotton_mill | raw_cotton | 5000 | 0 | 2724 | 2276 | 0 / 2 | 1 |
| market_opening_market_legacy_aggregate_cshapes_gw_3461_flour_mill | wheat | 10000 | 0 | 4000 | 6000 | 0 / 0 | 86 |
| market_opening_market_legacy_aggregate_cshapes_gw_430_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 43 |
| market_opening_market_legacy_aggregate_cshapes_gw_451_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 72 |
| market_opening_market_legacy_aggregate_cshapes_gw_452_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 84 |
| market_opening_market_legacy_aggregate_cshapes_gw_470_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 26 |
| market_opening_market_legacy_aggregate_cshapes_gw_4781_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 85 |
| market_opening_market_legacy_aggregate_cshapes_gw_4783_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 85 |
| market_opening_market_legacy_aggregate_cshapes_gw_4784_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 40 |
| market_opening_market_legacy_aggregate_cshapes_gw_484_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 28 |
| market_opening_market_legacy_aggregate_cshapes_gw_500_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 23 |
| market_opening_market_legacy_aggregate_cshapes_gw_501_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 39 |
| market_opening_market_legacy_aggregate_cshapes_gw_510_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 44 |
| market_opening_market_legacy_aggregate_cshapes_gw_540_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 26 |
| market_opening_market_legacy_aggregate_cshapes_gw_541_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 33 |
| market_opening_market_legacy_aggregate_cshapes_gw_5519_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 81 |
| market_opening_market_legacy_aggregate_cshapes_gw_552_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 85 |
| market_opening_market_legacy_aggregate_cshapes_gw_553_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 85 |
| market_opening_market_legacy_aggregate_cshapes_gw_561_flour_mill | wheat | 10000 | 0 | 3781 | 6219 | 0 / 1 | 81 |
| market_opening_market_legacy_aggregate_cshapes_gw_615_flour_mill | wheat | 10000 | 0 | 1537 | 8463 | 0 / 1 | 84 |
| market_opening_market_legacy_aggregate_cshapes_gw_625_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 32 |
| market_opening_market_legacy_aggregate_cshapes_gw_6_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 66 |
| market_opening_market_legacy_aggregate_cshapes_gw_780_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 35 |
| market_opening_market_legacy_aggregate_cshapes_gw_811_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 54 |
| market_opening_market_legacy_aggregate_cshapes_gw_812_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 81 |
| market_opening_market_legacy_aggregate_cshapes_gw_815_cotton_mill | raw_cotton | 5000 | 0 | 1417 | 3583 | 0 / 1 | 10 |
| market_opening_market_legacy_aggregate_cshapes_gw_821_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 84 |
| market_opening_market_legacy_aggregate_cshapes_gw_840_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 40 |
| market_opening_market_legacy_aggregate_cshapes_gw_850_cotton_mill | raw_cotton | 5000 | 0 | 2200 | 2800 | 0 / 0 | 28 |
| market_opening_market_legacy_aggregate_ecuador_1900_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 44 |
| market_opening_market_legacy_aggregate_emirate_of_bukhara_flour_mill | wheat | 10000 | 0 | 4000 | 6000 | 0 / 0 | 86 |
| market_opening_market_legacy_aggregate_empire_of_japan_cotton_mill | raw_cotton | 5000 | 0 | 2252 | 2748 | 0 / 1 | 71 |
| market_opening_market_legacy_aggregate_guatemala_1900_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 49 |
| market_opening_market_legacy_aggregate_haiti_1900_oil_press | oilseeds | 8000 | 0 | 4000 | 4000 | 0 / 0 | 54 |
| market_opening_market_legacy_aggregate_khedivate_of_egypt_cotton_mill | raw_cotton | 5000 | 0 | 1687 | 3313 | 0 / 1 | 35 |
| market_opening_market_legacy_aggregate_kingdom_of_italy_cotton_mill | raw_cotton | 5000 | 0 | 3181 | 1819 | 0 / 1 | 53 |
| market_opening_market_legacy_aggregate_taiwan_under_japan_flour_mill | wheat | 10000 | 0 | 4000 | 6000 | 0 / 0 | 87 |
| peruvian_corporation | jute | 60 | 0 | 52 | 8 | 0 / 1 | 1 |

## 附录 D：503 家工厂全表

代号：料 = 附录 C 的物理缺口；钱 = 不足七日自有现金；一批钱 = 连一批自有工资不足；周停/90停 仅指 Build 489 原观察未完工。不是停工判决。名册保留所有正常项与反例。

| 厂 ID | 厂址区 | 结算中心 | PM/配方 | 可用现金 | 七日工资 | D1 批数 | 90 日完工天数 | 标记 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| amoskeag | 9667 | center:place:boston | cotton_mill | 0 | 5845 | 1 | 19 | 钱、一批钱 |
| armstrong_whitworth | 511 | center:place:newcastle | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| baldwin_locomotive | 9675 | center:place:philadelphia | railway_works | 0 | 26054 | 1 | 1 | 钱、一批钱 |
| bangu | 2146 | center:place:rio_de_janeiro | cotton_mill | 0 | 5845 | 1 | 14 | 钱、一批钱 |
| basf | 2851 | center:place:frankfurt | chemical_works | 0 | 8456 | 1 | 14 | 钱、一批钱 |
| bayer | 2847 | center:place:cologne | chemical_works | 0 | 8456 | 1 | 13 | 钱、一批钱 |
| bethlehem_steel | 9675 | center:place:philadelphia | steelworks | 0 | 9114 | 1 | 1 | 钱、一批钱 |
| bofors | 8009 | center:place:stockholm | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| bombay_dyeing | 9437 | center:place:allahabad | cotton_mill | 0 | 5845 | 0 | 0 | 钱、一批钱、周停、90停 |
| borsig | 2880 | center:place:leipzig | railway_works | 0 | 26054 | 1 | 1 | 钱、一批钱 |
| bradford_oil_producers | 9675 | center:place:philadelphia | oil_well | 0 | 26208 | 2 | 1 | 钱、一批钱 |
| branobel | 1609 | legacy_aggregate:russian_empire | oil_refinery | 0 | 3073 | 1 | 85 | 钱、一批钱 |
| buenos_aires_great_southern | 1517 | center:place:buenos_aires | freight_network | 0 | 12243 | 1 | 14 | 钱、一批钱 |
| canadian_pacific | 2318 | center:place:montreal | freight_network | 0 | 12243 | 1 | 3 | 钱、一批钱 |
| carnegie_steel | 9675 | center:place:philadelphia | steelworks | 0 | 18228 | 2 | 1 | 钱、一批钱 |
| central_argentine | 1512 | center:place:rosario | freight_network | 0 | 12243 | 1 | 7 | 钱、一批钱 |
| chilean_state_railways | 2413 | center:place:santiago | freight_network | 0 | 12243 | 1 | 9 | 钱、一批钱 |
| china_merchants | 2485 | center:place:nanking | freight_network | 0 | 12243 | 1 | 16 | 钱、一批钱 |
| colt | 9642 | center:place:new_york | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| congo_railway_company | 2578 | legacy_aggregate:congo_free_state | freight_network | 0 | 12243 | 0 | 0 | 钱、一批钱、周停、90停 |
| cunard | 499 | center:place:liverpool | freight_network | 0 | 12243 | 1 | 15 | 钱、一批钱 |
| dalrymple_farm | 9665 | legacy_aggregate:united_states_1900 | farm_wheat | 0 | 24164 | 2 | 10 | 钱、一批钱 |
| daye_iron_mine | 2463 | center:place:hankow | iron_mine | 0 | 15484 | 2 | 1 | 钱、一批钱 |
| dillinger_hutte | 2869 | center:place:frankfurt | steelworks | 0 | 9114 | 1 | 1 | 钱、一批钱 |
| egyptian_state_railways | 3099 | center:place:cairo | freight_network | 0 | 12243 | 0 | 0 | 钱、一批钱、周停、90停 |
| finch_pruyn_forest | 9671 | center:place:new_york | timber_camp | 0 | 19152 | 2 | 6 | 钱、一批钱 |
| fives_lille | 234 | center:place:douai | railway_works | 0 | 26054 | 1 | 1 | 钱、一批钱 |
| foochoo_arsenal | 2444 | legacy_aggregate:qing_empire | machine_works | 0 | 7203 | 1 | 4 | 钱、一批钱 |
| fried_krupp | 580 | center:place:cologne | steelworks | 0 | 18228 | 2 | 2 | 钱、一批钱 |
| great_western_railway | 538 | center:place:london | railway_works | 0 | 26054 | 1 | 1 | 钱、一批钱 |
| hanyang_iron_works | 2463 | center:place:hankow | blast_furnace | 0 | 2961 | 2 | 1 | 钱、一批钱 |
| henschel | 2853 | center:place:frankfurt | railway_works | 0 | 26054 | 1 | 1 | 钱、一批钱 |
| hoesch | 2847 | center:place:cologne | steelworks | 0 | 9114 | 1 | 2 | 钱、一批钱 |
| horrockses | 499 | center:place:liverpool | cotton_mill | 0 | 5845 | 1 | 14 | 钱、一批钱 |
| hotchkiss | 298 | center:place:saint_denis | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| ishikawajima | 9544 | center:place:tokyo | machine_works | 0 | 7203 | 1 | 7 | 钱、一批钱 |
| jiangnan_arsenal | 2485 | center:place:nanking | arms_factory | 0 | 19544 | 1 | 3 | 钱、一批钱 |
| kaiapoi_woollen | 6636 | legacy_aggregate:cshapes_gw_920 | wool_mill | 0 | 5208 | 0 | 0 | 钱、一批钱、周停、90停 |
| kawasaki_dockyard | 9559 | center:place:kobe | machine_works | 0 | 7203 | 1 | 5 | 钱、一批钱 |
| lever_brothers | 468 | center:place:manchester | soap_works | 0 | 1477 | 1 | 1 | 钱、一批钱 |
| magnolia_plantation | 9655 | center:place:new_orleans | cotton_plantation | 0 | 3934 | 2 | 24 | 钱、一批钱 |
| market_opening_market_center_hub_cshapes_gw_590_port_louis_oil_press | 6190 | center:hub:cshapes_gw_590:port_louis | oil_press | 765 | 525 | 3 | 83 | — |
| market_opening_market_center_hub_dominion_of_canada_halifax_coal_mine | 9700 | center:hub:dominion_of_canada:halifax | coal_mine | 10710 | 75075 | 2 | 3 | 钱 |
| market_opening_market_center_hub_dominion_of_canada_halifax_flour_mill | 2321 | center:hub:dominion_of_canada:halifax | flour_mill | 7060 | 5264 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_hub_kingdom_of_denmark_copenhagen_wool_mill | 2912 | center:hub:kingdom_of_denmark:copenhagen | wool_mill | 8998 | 10416 | 2 | 1 | 钱 |
| market_opening_market_center_hub_kingdom_of_portugal_lisbon_copper_mine | 7133 | center:hub:kingdom_of_portugal:lisbon | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_center_hub_kingdom_of_portugal_lisbon_cotton_mill | 3172 | center:hub:kingdom_of_portugal:lisbon | cotton_mill | 8751 | 17528 | 1 | 2 | 钱 |
| market_opening_market_center_hub_kingdom_of_portugal_lisbon_cotton_plantation | 7133 | center:hub:kingdom_of_portugal:lisbon | cotton_plantation | 5339 | 37345 | 19 | 7 | 钱 |
| market_opening_market_center_hub_kingdom_of_romania_bucharest_wool_mill | 1883 | center:hub:kingdom_of_romania:bucharest | wool_mill | 17996 | 20832 | 1 | 1 | 钱 |
| market_opening_market_center_hub_kingdom_of_spain_madrid_cotton_mill | 3170 | center:hub:kingdom_of_spain:madrid | cotton_mill | 17502 | 35063 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_hub_kingdom_of_spain_madrid_cotton_plantation | 3189 | center:hub:kingdom_of_spain:madrid | cotton_plantation | 9273 | 64862 | 7 | 4 | 钱 |
| market_opening_market_center_hub_mexican_republic_mexico_city_cotton_mill | 5802 | center:hub:mexican_republic:mexico_city | cotton_mill | 8694 | 17528 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_hub_mexican_republic_mexico_city_cotton_plantation | 9619 | center:hub:mexican_republic:mexico_city | cotton_plantation | 5058 | 35378 | 18 | 58 | 钱 |
| market_opening_market_center_hub_mexican_republic_veracruz_cotton_plantation | 9633 | center:hub:mexican_republic:veracruz | cotton_plantation | 1405 | 9828 | 5 | 2 | 钱 |
| market_opening_market_center_hub_mexican_republic_veracruz_oil_press | 5815 | center:hub:mexican_republic:veracruz | oil_press | 4923 | 3486 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_hub_republic_of_colombia_1900_bogota_cotton_mill | 2651 | center:hub:republic_of_colombia_1900:bogota | cotton_mill | 8694 | 17528 | 1 | 1 | 钱 |
| market_opening_market_center_hub_republic_of_colombia_1900_bogota_cotton_plantation | 2700 | center:hub:republic_of_colombia_1900:bogota | cotton_plantation | 4777 | 33418 | 7 | 3 | 钱 |
| market_opening_market_center_hub_sultanate_of_zanzibar_zanzibar_city_oil_press | 8608 | center:hub:sultanate_of_zanzibar:zanzibar_city | oil_press | 901 | 616 | 2 | 33 | — |
| market_opening_market_center_hub_swiss_confederation_basel_oil_press | 2333 | center:hub:swiss_confederation:basel | oil_press | 1428 | 973 | 18 | 1 | — |
| market_opening_market_center_hub_swiss_confederation_bern_wool_mill | 2330 | center:hub:swiss_confederation:bern | wool_mill | 8998 | 10416 | 1 | 1 | 钱 |
| market_opening_market_center_hub_united_states_1900_baltimore_coal_mine | 9657 | center:hub:united_states_1900:baltimore | coal_mine | 38250 | 268114 | 25 | 1 | 钱 |
| market_opening_market_center_hub_united_states_1900_baltimore_cotton_mill | 8962 | center:hub:united_states_1900:baltimore | cotton_mill | 5860 | 11690 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_hub_united_states_1900_baltimore_cotton_plantation | 9657 | center:hub:united_states_1900:baltimore | cotton_plantation | 2248 | 15722 | 8 | 1 | 钱 |
| market_opening_market_center_hub_united_states_1900_buffalo_flour_mill | 8971 | center:hub:united_states_1900:buffalo | flour_mill | 2820 | 2107 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_hub_united_states_1900_detroit_copper_mine | 9659 | center:hub:united_states_1900:detroit | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_center_hub_united_states_1900_detroit_iron_mine | 9659 | center:hub:united_states_1900:detroit | iron_mine | 1109 | 7742 | 1 | 2 | 钱 |
| market_opening_market_center_hub_united_states_1900_detroit_wool_mill | 8955 | center:hub:united_states_1900:detroit | wool_mill | 8980 | 10416 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_hub_united_states_1900_memphis_cotton_mill | 8952 | center:hub:united_states_1900:memphis | cotton_mill | 5854 | 11690 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_hub_united_states_1900_memphis_cotton_plantation | 9638 | center:hub:united_states_1900:memphis | cotton_plantation | 1967 | 13762 | 7 | 1 | 钱 |
| market_opening_market_center_place_abbeville_oil_press | 252 | center:place:abbeville | oil_press | 1190 | 812 | 1 | 1 | — |
| market_opening_market_center_place_adelaide_copper_mine | 9581 | center:place:adelaide | copper_mine | 1556 | 10871 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_center_place_adelaide_cotton_plantation | 9581 | center:place:adelaide | cotton_plantation | 562 | 3934 | 2 | 1 | 钱 |
| market_opening_market_center_place_adelaide_iron_mine | 9581 | center:place:adelaide | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_center_place_adelaide_oil_press | 9581 | center:place:adelaide | oil_press | 1479 | 1008 | 58 | 2 | — |
| market_opening_market_center_place_alexandria_cotton_mill | 3111 | center:place:alexandria | cotton_mill | 5796 | 11690 | 0 | 51 | 料、钱、周停 |
| market_opening_market_center_place_alexandria_cotton_plantation | 3115 | center:place:alexandria | cotton_plantation | 3372 | 23590 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_center_place_amiens_oil_press | 321 | center:place:amiens | oil_press | 3302 | 2324 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_amsterdam_wool_mill | 1737 | center:place:amsterdam | wool_mill | 13497 | 15624 | 3 | 1 | 钱 |
| market_opening_market_center_place_antwerp_flour_mill | 1735 | center:place:antwerp | flour_mill | 5636 | 4214 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_argentan_flour_mill | 134 | center:place:argentan | flour_mill | 2822 | 2107 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_arras_coal_mine | 250 | center:place:arras | coal_mine | 16830 | 117971 | 8 | 3 | 钱 |
| market_opening_market_center_place_arras_flour_mill | 249 | center:place:arras | flour_mill | 8466 | 6321 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_beauvais_oil_press | 239 | center:place:beauvais | oil_press | 1190 | 812 | 1 | 1 | — |
| market_opening_market_center_place_beijing_coal_mine | 9715 | center:place:beijing | coal_mine | 780300 | 5469527 | 48 | 80 | 钱 |
| market_opening_market_center_place_beijing_cotton_mill | 9715 | center:place:beijing | cotton_mill | 93888 | 186998 | 0 | 8 | 料、钱、周停 |
| market_opening_market_center_place_beijing_cotton_plantation | 9715 | center:place:beijing | cotton_plantation | 44117 | 308602 | 25 | 1 | 钱 |
| market_opening_market_center_place_benares_cotton_mill | 4438 | center:place:benares | cotton_mill | 52146 | 105182 | 0 | 45 | 料、钱 |
| market_opening_market_center_place_benares_cotton_plantation | 4438 | center:place:benares | cotton_plantation | 31191 | 218183 | 19 | 42 | 钱 |
| market_opening_market_center_place_bernay_oil_press | 94 | center:place:bernay | oil_press | 663 | 455 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_birmingham_coal_mine | 486 | center:place:birmingham | coal_mine | 142290 | 997381 | 15 | 2 | 钱 |
| market_opening_market_center_place_birmingham_iron_mine | 510 | center:place:birmingham | iron_mine | 1109 | 7742 | 1 | 2 | 钱 |
| market_opening_market_center_place_birmingham_wool_mill | 460 | center:place:birmingham | wool_mill | 17948 | 20832 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_bloemfontein_cotton_plantation | 9288 | center:place:bloemfontein | cotton_plantation | 562 | 3934 | 2 | 1 | 钱 |
| market_opening_market_center_place_bloemfontein_oil_press | 5417 | center:place:bloemfontein | oil_press | 1547 | 1057 | 9 | 1 | — |
| market_opening_market_center_place_blois_oil_press | 141 | center:place:blois | oil_press | 3302 | 2324 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_bordeaux_wool_mill | 40 | center:place:bordeaux | wool_mill | 8992 | 10416 | 0 | 1 | 料、钱 |
| market_opening_market_center_place_bourges_flour_mill | 51 | center:place:bourges | flour_mill | 7055 | 5264 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_brest_flour_mill | 69 | center:place:brest | flour_mill | 5644 | 4214 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_brussels_coal_mine | 1747 | center:place:brussels | coal_mine | 61200 | 428981 | 0 | 43 | 钱 |
| market_opening_market_center_place_brussels_wool_mill | 1726 | center:place:brussels | wool_mill | 8984 | 10416 | 0 | 1 | 钱 |
| market_opening_market_center_place_caen_flour_mill | 29 | center:place:caen | flour_mill | 4233 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_calais_oil_press | 251 | center:place:calais | oil_press | 3302 | 2324 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_canton_cotton_mill | 4154 | center:place:canton | cotton_mill | 72425 | 146090 | 0 | 68 | 料、钱、周停 |
| market_opening_market_center_place_canton_cotton_plantation | 9707 | center:place:canton | cotton_plantation | 35125 | 245700 | 25 | 90 | 钱 |
| market_opening_market_center_place_chalons_sur_marne_flour_mill | 203 | center:place:chalons_sur_marne | flour_mill | 4233 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_chalons_sur_marne_iron_mine | 218 | center:place:chalons_sur_marne | iron_mine | 1109 | 7742 | 1 | 2 | 钱 |
| market_opening_market_center_place_chantilly_oil_press | 242 | center:place:chantilly | oil_press | 612 | 420 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_chartres_oil_press | 98 | center:place:chartres | oil_press | 1241 | 847 | 1 | 1 | — |
| market_opening_market_center_place_chateau_thierry_oil_press | 62 | center:place:chateau_thierry | oil_press | 816 | 560 | 0 | 1 | 料、周停 |
| market_opening_market_center_place_compiegne_oil_press | 241 | center:place:compiegne | oil_press | 561 | 385 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_denver_cotton_plantation | 9641 | center:place:denver | cotton_plantation | 843 | 5894 | 3 | 3 | 钱 |
| market_opening_market_center_place_denver_flour_mill | 8911 | center:place:denver | flour_mill | 4227 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_dieppe_oil_press | 300 | center:place:dieppe | oil_press | 1598 | 1092 | 1 | 1 | — |
| market_opening_market_center_place_dover_wool_mill | 494 | center:place:dover | wool_mill | 13461 | 15624 | 0 | 31 | 料、钱、周停 |
| market_opening_market_center_place_dreux_oil_press | 100 | center:place:dreux | oil_press | 374 | 259 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_durban_coal_mine | 9304 | center:place:durban | coal_mine | 6120 | 42896 | 0 | 10 | 钱 |
| market_opening_market_center_place_durban_cotton_plantation | 9304 | center:place:durban | cotton_plantation | 1124 | 7861 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_center_place_durban_flour_mill | 5428 | center:place:durban | flour_mill | 11280 | 8428 | 0 | 14 | 料 |
| market_opening_market_center_place_edinburgh_coal_mine | 484 | center:place:edinburgh | coal_mine | 59670 | 418257 | 15 | 2 | 钱 |
| market_opening_market_center_place_edinburgh_wool_mill | 450 | center:place:edinburgh | wool_mill | 8974 | 10416 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_epernay_oil_press | 204 | center:place:epernay | oil_press | 578 | 392 | 0 | 1 | 料、周停 |
| market_opening_market_center_place_etampes_oil_press | 179 | center:place:etampes | oil_press | 578 | 392 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_evreux_oil_press | 95 | center:place:evreux | oil_press | 952 | 651 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_fontainebleau_oil_press | 308 | center:place:fontainebleau | oil_press | 510 | 350 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_ghent_flour_mill | 1736 | center:place:ghent | flour_mill | 5636 | 4214 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_hamburg_copper_mine | 574 | center:place:hamburg | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_center_place_hamburg_wool_mill | 570 | center:place:hamburg | wool_mill | 31416 | 36449 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_irkutsk_flour_mill | 1248 | center:place:irkutsk | flour_mill | 15 | 14 | 1 | 3 | — |
| market_opening_market_center_place_istanbul_cotton_mill | 1860 | center:place:istanbul | cotton_mill | 8694 | 17528 | 0 | 41 | 料、钱、周停 |
| market_opening_market_center_place_istanbul_cotton_plantation | 8474 | center:place:istanbul | cotton_plantation | 4777 | 33418 | 0 | 29 | 钱、周停 |
| market_opening_market_center_place_karachi_cotton_mill | 6704 | center:place:karachi | cotton_mill | 8691 | 17528 | 0 | 33 | 料、钱、周停 |
| market_opening_market_center_place_karachi_cotton_plantation | 6705 | center:place:karachi | cotton_plantation | 5058 | 35378 | 18 | 9 | 钱 |
| market_opening_market_center_place_kazan_wool_mill | 697 | center:place:kazan | wool_mill | 13482 | 15624 | 0 | 1 | 料、钱、周停 |
| market_opening_market_center_place_kolkata_coal_mine | 4446 | center:place:kolkata | coal_mine | 35190 | 246666 | 23 | 75 | 钱 |
| market_opening_market_center_place_kolkata_cotton_mill | 1849 | center:place:kolkata | cotton_mill | 43455 | 87654 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_kolkata_cotton_plantation | 4446 | center:place:kolkata | cotton_plantation | 20513 | 143486 | 19 | 3 | 钱 |
| market_opening_market_center_place_kolkata_iron_mine | 4446 | center:place:kolkata | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_center_place_kortrijk_flour_mill | 1738 | center:place:kortrijk | flour_mill | 4227 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_kyoto_cotton_mill | 4936 | center:place:kyoto | cotton_mill | 8748 | 17528 | 0 | 26 | 料、钱、周停 |
| market_opening_market_center_place_kyoto_cotton_plantation | 9556 | center:place:kyoto | cotton_plantation | 1124 | 7861 | 4 | 36 | 钱 |
| market_opening_market_center_place_le_havre_oil_press | 301 | center:place:le_havre | oil_press | 1513 | 1036 | 1 | 1 | — |
| market_opening_market_center_place_le_mans_flour_mill | 195 | center:place:le_mans | flour_mill | 4233 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_lisieux_oil_press | 31 | center:place:lisieux | oil_press | 697 | 476 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_lucknow_cotton_mill | 4437 | center:place:lucknow | cotton_mill | 5794 | 11690 | 0 | 3 | 料、钱 |
| market_opening_market_center_place_lucknow_cotton_plantation | 6584 | center:place:lucknow | cotton_plantation | 3091 | 21623 | 11 | 5 | 钱 |
| market_opening_market_center_place_lyon_coal_mine | 165 | center:place:lyon | coal_mine | 126990 | 890141 | 7 | 68 | 钱 |
| market_opening_market_center_place_lyon_wool_mill | 13 | center:place:lyon | wool_mill | 17984 | 20832 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_mantes_oil_press | 314 | center:place:mantes | oil_press | 340 | 231 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_marseille_wool_mill | 25 | center:place:marseille | wool_mill | 8992 | 10416 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_meaux_oil_press | 305 | center:place:meaux | oil_press | 884 | 602 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_melbourne_cotton_plantation | 9582 | center:place:melbourne | cotton_plantation | 1686 | 11795 | 6 | 1 | 钱 |
| market_opening_market_center_place_melbourne_flour_mill | 1566 | center:place:melbourne | flour_mill | 4236 | 3157 | 0 | 0 | 周停、90停 |
| market_opening_market_center_place_melun_oil_press | 306 | center:place:melun | oil_press | 1020 | 700 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_milan_wool_mill | 2353 | center:place:milan | wool_mill | 13437 | 15624 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_montargis_oil_press | 177 | center:place:montargis | oil_press | 799 | 546 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_moscow_wool_mill | 609 | center:place:moscow | wool_mill | 26964 | 31248 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_munich_wool_mill | 547 | center:place:munich | wool_mill | 26928 | 31248 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_nagoya_cotton_mill | 4922 | center:place:nagoya | cotton_mill | 11664 | 23373 | 0 | 29 | 料、钱、周停 |
| market_opening_market_center_place_nagoya_cotton_plantation | 9552 | center:place:nagoya | cotton_plantation | 1967 | 13762 | 7 | 40 | 钱 |
| market_opening_market_center_place_nantes_wool_mill | 47 | center:place:nantes | wool_mill | 8992 | 10416 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_nizhny_novgorod_wool_mill | 627 | center:place:nizhny_novgorod | wool_mill | 13482 | 15624 | 0 | 33 | 料、钱、周停 |
| market_opening_market_center_place_oakland_cotton_mill | 8908 | center:place:oakland | cotton_mill | 5860 | 11690 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_oakland_cotton_plantation | 9640 | center:place:oakland | cotton_plantation | 2248 | 15722 | 8 | 11 | 钱 |
| market_opening_market_center_place_odessa_iron_mine | 735 | center:place:odessa | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_center_place_odessa_wool_mill | 727 | center:place:odessa | wool_mill | 17976 | 20832 | 0 | 44 | 料、钱、周停 |
| market_opening_market_center_place_ogden_cotton_plantation | 9681 | center:place:ogden | cotton_plantation | 281 | 1967 | 1 | 3 | 钱 |
| market_opening_market_center_place_ogden_oil_press | 8917 | center:place:ogden | oil_press | 3298 | 2324 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_omaha_flour_mill | 9666 | center:place:omaha | flour_mill | 7040 | 5264 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_omsk_flour_mill | 1092 | center:place:omsk | flour_mill | 5640 | 4214 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_orleans_oil_press | 178 | center:place:orleans | oil_press | 1003 | 686 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_paris_wool_mill | 297 | center:place:paris | wool_mill | 8998 | 10416 | 0 | 10 | 料、钱 |
| market_opening_market_center_place_pontoise_oil_press | 311 | center:place:pontoise | oil_press | 918 | 630 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_pretoria_coal_mine | 9295 | center:place:pretoria | coal_mine | 3060 | 21448 | 1 | 1 | 钱 |
| market_opening_market_center_place_pretoria_cotton_plantation | 9295 | center:place:pretoria | cotton_plantation | 1124 | 7861 | 3 | 1 | 钱 |
| market_opening_market_center_place_pretoria_flour_mill | 2240 | center:place:pretoria | flour_mill | 11176 | 8428 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_rambouillet_oil_press | 312 | center:place:rambouillet | oil_press | 408 | 280 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_reims_flour_mill | 205 | center:place:reims | flour_mill | 2822 | 2107 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_riga_wool_mill | 665 | center:place:riga | wool_mill | 17976 | 20832 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_rome_iron_mine | 4694 | center:place:rome | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_center_place_rome_wool_mill | 4691 | center:place:rome | wool_mill | 13437 | 15624 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_rouen_oil_press | 93 | center:place:rouen | oil_press | 3302 | 2324 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_salt_lake_city_oil_press | 8918 | center:place:salt_lake_city | oil_press | 476 | 322 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_samara_wool_mill | 1029 | center:place:samara | wool_mill | 13482 | 15624 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_santos_cotton_mill | 2090 | center:place:santos | cotton_mill | 5796 | 11690 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_santos_cotton_plantation | 9604 | center:place:santos | cotton_plantation | 2810 | 19656 | 4 | 30 | 钱 |
| market_opening_market_center_place_sens_oil_press | 363 | center:place:sens | oil_press | 833 | 567 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_st_louis_cotton_mill | 8922 | center:place:st_louis | cotton_mill | 11716 | 23373 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_st_louis_cotton_plantation | 9661 | center:place:st_louis | cotton_plantation | 4496 | 31451 | 16 | 2 | 钱 |
| market_opening_market_center_place_sydney_coal_mine | 9579 | center:place:sydney | coal_mine | 32130 | 225218 | 0 | 2 | 钱 |
| market_opening_market_center_place_sydney_copper_mine | 9579 | center:place:sydney | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_center_place_sydney_cotton_mill | 1549 | center:place:sydney | cotton_mill | 5874 | 11690 | 2 | 1 | 钱 |
| market_opening_market_center_place_sydney_cotton_plantation | 9579 | center:place:sydney | cotton_plantation | 1967 | 13762 | 7 | 2 | 钱 |
| market_opening_market_center_place_toronto_copper_mine | 9701 | center:place:toronto | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_center_place_toronto_flour_mill | 8973 | center:place:toronto | flour_mill | 5648 | 4214 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_toulouse_wool_mill | 14 | center:place:toulouse | wool_mill | 13488 | 15624 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_tournai_coal_mine | 1724 | center:place:tournai | coal_mine | 27540 | 193039 | 0 | 2 | 钱 |
| market_opening_market_center_place_tournai_flour_mill | 1724 | center:place:tournai | flour_mill | 12681 | 9478 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_tours_flour_mill | 140 | center:place:tours | flour_mill | 4233 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_troyes_flour_mill | 8 | center:place:troyes | flour_mill | 4233 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_tunis_cotton_plantation | 8425 | center:place:tunis | cotton_plantation | 1405 | 9828 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_center_place_tunis_oil_press | 2998 | center:place:tunis | oil_press | 3286 | 2324 | 0 | 71 | 料 |
| market_opening_market_center_place_turin_wool_mill | 2346 | center:place:turin | wool_mill | 8958 | 10416 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_valenciennes_coal_mine | 237 | center:place:valenciennes | coal_mine | 15300 | 107247 | 7 | 3 | 钱 |
| market_opening_market_center_place_valenciennes_flour_mill | 232 | center:place:valenciennes | flour_mill | 7055 | 5264 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_vancouver_coal_mine | 9688 | center:place:vancouver | coal_mine | 4590 | 32172 | 1 | 3 | 钱 |
| market_opening_market_center_place_vancouver_flour_mill | 9688 | center:place:vancouver | flour_mill | 2824 | 2107 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_versailles_oil_press | 313 | center:place:versailles | oil_press | 1513 | 1036 | 1 | 1 | — |
| market_opening_market_center_place_vienna_coal_mine | 2844 | center:place:vienna | coal_mine | 234090 | 1640856 | 23 | 67 | 钱 |
| market_opening_market_center_place_vienna_iron_mine | 1581 | center:place:vienna | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_center_place_vienna_wool_mill | 1580 | center:place:vienna | wool_mill | 40446 | 46865 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_warsaw_coal_mine | 1187 | center:place:warsaw | coal_mine | 201960 | 1415645 | 33 | 77 | 钱 |
| market_opening_market_center_place_warsaw_wool_mill | 1164 | center:place:warsaw | wool_mill | 35952 | 41657 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_center_place_washington_cotton_plantation | 8958 | center:place:washington | cotton_plantation | 281 | 1967 | 1 | 14 | 钱 |
| market_opening_market_center_place_washington_flour_mill | 8957 | center:place:washington | flour_mill | 2816 | 2107 | 0 | 0 | 料、周停、90停 |
| market_opening_market_center_place_winnipeg_oil_press | 9697 | center:place:winnipeg | oil_press | 986 | 672 | 7 | 1 | — |
| market_opening_market_center_place_yokohama_cotton_mill | 4930 | center:place:yokohama | cotton_mill | 8748 | 17528 | 0 | 24 | 料、钱、周停 |
| market_opening_market_center_place_yokohama_cotton_plantation | 9553 | center:place:yokohama | cotton_plantation | 843 | 5894 | 3 | 34 | 钱 |
| market_opening_market_legacy_aggregate_argentina_1900_cotton_mill | 1461 | legacy_aggregate:argentina_1900 | cotton_mill | 5796 | 11690 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_argentina_1900_cotton_plantation | 1477 | legacy_aggregate:argentina_1900 | cotton_plantation | 2810 | 19656 | 10 | 1 | 钱 |
| market_opening_market_legacy_aggregate_austria_hungary_wool_mill | 1576 | legacy_aggregate:austria_hungary | wool_mill | 62916 | 72905 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_bolivia_1900_copper_mine | 2073 | legacy_aggregate:bolivia_1900 | copper_mine | 1556 | 10871 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_bolivia_1900_cotton_plantation | 2085 | legacy_aggregate:bolivia_1900 | cotton_plantation | 2248 | 15722 | 2 | 1 | 钱 |
| market_opening_market_legacy_aggregate_bolivia_1900_oil_press | 1487 | legacy_aggregate:bolivia_1900 | oil_press | 4932 | 3486 | 1 | 1 | — |
| market_opening_market_legacy_aggregate_brazil_1900_coal_mine | 9602 | legacy_aggregate:brazil_1900 | coal_mine | 45900 | 321734 | 4 | 89 | 钱 |
| market_opening_market_legacy_aggregate_brazil_1900_cotton_mill | 1506 | legacy_aggregate:brazil_1900 | cotton_mill | 34776 | 70126 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_brazil_1900_cotton_plantation | 9598 | legacy_aggregate:brazil_1900 | cotton_plantation | 15736 | 110075 | 3 | 3 | 钱 |
| market_opening_market_legacy_aggregate_british_isles_1900_cotton_mill | 463 | legacy_aggregate:british_isles_1900 | cotton_mill | 14625 | 29218 | 0 | 1 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_chile_1900_coal_mine | 2425 | legacy_aggregate:chile_1900 | coal_mine | 6120 | 42896 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_chile_1900_copper_mine | 2407 | legacy_aggregate:chile_1900 | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_chile_1900_cotton_mill | 1463 | legacy_aggregate:chile_1900 | cotton_mill | 5816 | 11690 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_chile_1900_cotton_plantation | 2419 | legacy_aggregate:chile_1900 | cotton_plantation | 2248 | 15722 | 8 | 2 | 钱 |
| market_opening_market_legacy_aggregate_colony_of_newfoundland_iron_mine | 9699 | legacy_aggregate:colony_of_newfoundland | iron_mine | 1109 | 7742 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_colony_of_newfoundland_oil_press | 2317 | legacy_aggregate:colony_of_newfoundland | oil_press | 442 | 301 | 2 | 85 | — |
| market_opening_market_legacy_aggregate_costa_rica_1900_cotton_plantation | 2766 | legacy_aggregate:costa_rica_1900 | cotton_plantation | 562 | 3934 | 0 | 1 | 钱、周停 |
| market_opening_market_legacy_aggregate_costa_rica_1900_oil_press | 2750 | legacy_aggregate:costa_rica_1900 | oil_press | 578 | 392 | 0 | 81 | — |
| market_opening_market_legacy_aggregate_country_fra_flour_mill | 57 | legacy_aggregate:country_fra | flour_mill | 2822 | 2107 | 0 | 0 | 料、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_110_cotton_plantation | 4138 | legacy_aggregate:cshapes_gw_110 | cotton_plantation | 562 | 3934 | 0 | 9 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_110_oil_press | 2108 | legacy_aggregate:cshapes_gw_110 | oil_press | 595 | 406 | 2 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_115_oil_press | 2109 | legacy_aggregate:cshapes_gw_115 | oil_press | 187 | 126 | 0 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_120_oil_press | 2158 | legacy_aggregate:cshapes_gw_120 | oil_press | 68 | 49 | 0 | 84 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_31_oil_press | 1931 | legacy_aggregate:cshapes_gw_31 | oil_press | 119 | 84 | 0 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_338_oil_press | 5928 | legacy_aggregate:cshapes_gw_338 | oil_press | 374 | 259 | 1 | 84 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_3461_flour_mill | 1982 | legacy_aggregate:cshapes_gw_3461 | flour_mill | 2810 | 2107 | 0 | 86 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_3462_oil_press | 1985 | legacy_aggregate:cshapes_gw_3462 | oil_press | 663 | 455 | 2 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_3_flour_mill | 2303 | legacy_aggregate:cshapes_gw_3 | flour_mill | 15 | 14 | 0 | 11 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_402_oil_press | 2710 | legacy_aggregate:cshapes_gw_402 | oil_press | 306 | 210 | 1 | 83 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_404_cotton_plantation | 4016 | legacy_aggregate:cshapes_gw_404 | cotton_plantation | 562 | 3934 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_404_oil_press | 3922 | legacy_aggregate:cshapes_gw_404 | oil_press | 612 | 420 | 2 | 81 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_411_cotton_plantation | 4030 | legacy_aggregate:cshapes_gw_411 | cotton_plantation | 281 | 1967 | 0 | 1 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_411_oil_press | 2558 | legacy_aggregate:cshapes_gw_411 | oil_press | 357 | 245 | 1 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_420_oil_press | 3990 | legacy_aggregate:cshapes_gw_420 | oil_press | 340 | 231 | 1 | 84 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_430_cotton_mill | 1754 | legacy_aggregate:cshapes_gw_430 | cotton_mill | 11672 | 23373 | 0 | 43 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_430_cotton_plantation | 6365 | legacy_aggregate:cshapes_gw_430 | cotton_plantation | 10397 | 72730 | 5 | 2 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_433_cotton_plantation | 7561 | legacy_aggregate:cshapes_gw_433 | cotton_plantation | 562 | 3934 | 0 | 1 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_433_oil_press | 3959 | legacy_aggregate:cshapes_gw_433 | oil_press | 748 | 511 | 3 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_434_cotton_plantation | 1755 | legacy_aggregate:cshapes_gw_434 | cotton_plantation | 281 | 1967 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_434_oil_press | 1751 | legacy_aggregate:cshapes_gw_434 | oil_press | 459 | 315 | 2 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_437_cotton_plantation | 2499 | legacy_aggregate:cshapes_gw_437 | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_437_oil_press | 1828 | legacy_aggregate:cshapes_gw_437 | oil_press | 1241 | 847 | 5 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_438_cotton_plantation | 3988 | legacy_aggregate:cshapes_gw_438 | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_438_oil_press | 2503 | legacy_aggregate:cshapes_gw_438 | oil_press | 935 | 637 | 4 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_451_cotton_plantation | 7619 | legacy_aggregate:cshapes_gw_451 | cotton_plantation | 843 | 5894 | 0 | 36 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_451_oil_press | 3935 | legacy_aggregate:cshapes_gw_451 | oil_press | 3294 | 2324 | 0 | 72 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_452_cotton_plantation | 3889 | legacy_aggregate:cshapes_gw_452 | cotton_plantation | 3653 | 25550 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_452_oil_press | 1804 | legacy_aggregate:cshapes_gw_452 | oil_press | 6588 | 4648 | 0 | 84 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_460_cotton_plantation | 8155 | legacy_aggregate:cshapes_gw_460 | cotton_plantation | 1124 | 7861 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_460_oil_press | 1758 | legacy_aggregate:cshapes_gw_460 | oil_press | 1496 | 1022 | 6 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_470_cotton_mill | 2267 | legacy_aggregate:cshapes_gw_470 | cotton_mill | 5836 | 11690 | 0 | 26 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_470_cotton_plantation | 2538 | legacy_aggregate:cshapes_gw_470 | cotton_plantation | 4215 | 29484 | 1 | 14 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_4781_cotton_plantation | 6427 | legacy_aggregate:cshapes_gw_4781 | cotton_plantation | 1967 | 13762 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_4781_oil_press | 1768 | legacy_aggregate:cshapes_gw_4781 | oil_press | 3294 | 2324 | 0 | 85 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_4783_cotton_plantation | 6437 | legacy_aggregate:cshapes_gw_4783 | cotton_plantation | 3653 | 25550 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_4783_oil_press | 2544 | legacy_aggregate:cshapes_gw_4783 | oil_press | 6588 | 4648 | 0 | 85 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_4784_cotton_mill | 1752 | legacy_aggregate:cshapes_gw_4784 | cotton_mill | 17508 | 35063 | 0 | 40 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_4784_cotton_plantation | 6390 | legacy_aggregate:cshapes_gw_4784 | cotton_plantation | 19108 | 133658 | 7 | 2 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_481_cotton_plantation | 3538 | legacy_aggregate:cshapes_gw_481 | cotton_plantation | 281 | 1967 | 0 | 2 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_481_oil_press | 2560 | legacy_aggregate:cshapes_gw_481 | oil_press | 816 | 560 | 3 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_484_cotton_mill | 1359 | legacy_aggregate:cshapes_gw_484 | cotton_mill | 5836 | 11690 | 0 | 28 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_484_cotton_plantation | 8147 | legacy_aggregate:cshapes_gw_484 | cotton_plantation | 4496 | 31451 | 1 | 20 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_4_cotton_plantation | 9647 | legacy_aggregate:cshapes_gw_4 | cotton_plantation | 281 | 1967 | 0 | 7 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_4_oil_press | 1529 | legacy_aggregate:cshapes_gw_4 | oil_press | 306 | 210 | 1 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_500_cotton_mill | 2568 | legacy_aggregate:cshapes_gw_500 | cotton_mill | 5836 | 11690 | 0 | 23 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_500_cotton_plantation | 5016 | legacy_aggregate:cshapes_gw_500 | cotton_plantation | 3653 | 25550 | 1 | 21 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_501_cotton_mill | 3287 | legacy_aggregate:cshapes_gw_501 | cotton_mill | 5836 | 11690 | 0 | 39 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_501_cotton_plantation | 5014 | legacy_aggregate:cshapes_gw_501 | cotton_plantation | 6463 | 45206 | 2 | 31 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_510_cotton_mill | 1698 | legacy_aggregate:cshapes_gw_510 | cotton_mill | 8754 | 17528 | 0 | 44 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_510_cotton_plantation | 8612 | legacy_aggregate:cshapes_gw_510 | cotton_plantation | 5339 | 37345 | 3 | 28 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_51_oil_press | 2802 | legacy_aggregate:cshapes_gw_51 | oil_press | 1513 | 1036 | 6 | 52 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_5200_cotton_plantation | 7701 | legacy_aggregate:cshapes_gw_5200 | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_5200_oil_press | 3302 | legacy_aggregate:cshapes_gw_5200 | oil_press | 1156 | 791 | 5 | 83 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_521_cotton_plantation | 7673 | legacy_aggregate:cshapes_gw_521 | cotton_plantation | 562 | 3934 | 0 | 3 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_521_oil_press | 2884 | legacy_aggregate:cshapes_gw_521 | oil_press | 544 | 371 | 2 | 81 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_522_oil_press | 2883 | legacy_aggregate:cshapes_gw_522 | oil_press | 102 | 70 | 0 | 82 | 周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_52_cotton_plantation | 8379 | legacy_aggregate:cshapes_gw_52 | cotton_plantation | 281 | 1967 | 0 | 2 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_52_oil_press | 8361 | legacy_aggregate:cshapes_gw_52 | oil_press | 544 | 371 | 2 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_531_cotton_plantation | 3143 | legacy_aggregate:cshapes_gw_531 | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_531_oil_press | 2896 | legacy_aggregate:cshapes_gw_531 | oil_press | 1071 | 735 | 4 | 72 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_53_oil_press | 1378 | legacy_aggregate:cshapes_gw_53 | oil_press | 969 | 665 | 4 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_540_cotton_mill | 1336 | legacy_aggregate:cshapes_gw_540 | cotton_mill | 5836 | 11690 | 0 | 26 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_540_cotton_plantation | 1371 | legacy_aggregate:cshapes_gw_540 | cotton_plantation | 4215 | 29484 | 1 | 21 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_541_cotton_mill | 6124 | legacy_aggregate:cshapes_gw_541 | cotton_mill | 5836 | 11690 | 0 | 33 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_541_cotton_plantation | 6148 | legacy_aggregate:cshapes_gw_541 | cotton_plantation | 5339 | 37345 | 1 | 22 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_5518_cotton_plantation | 9348 | legacy_aggregate:cshapes_gw_5518 | cotton_plantation | 1124 | 7861 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_5518_oil_press | 2589 | legacy_aggregate:cshapes_gw_5518 | oil_press | 1411 | 966 | 6 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_5519_cotton_plantation | 9340 | legacy_aggregate:cshapes_gw_5519 | cotton_plantation | 1405 | 9828 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_5519_oil_press | 2594 | legacy_aggregate:cshapes_gw_5519 | oil_press | 3294 | 2324 | 0 | 81 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_552_cotton_plantation | 9361 | legacy_aggregate:cshapes_gw_552 | cotton_plantation | 1405 | 9828 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_552_oil_press | 2236 | legacy_aggregate:cshapes_gw_552 | oil_press | 3294 | 2324 | 0 | 85 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_553_cotton_plantation | 6225 | legacy_aggregate:cshapes_gw_553 | cotton_plantation | 1124 | 7861 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_553_oil_press | 6125 | legacy_aggregate:cshapes_gw_553 | oil_press | 4941 | 3486 | 0 | 85 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_561_cotton_plantation | 9279 | legacy_aggregate:cshapes_gw_561 | cotton_plantation | 2810 | 19656 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_561_flour_mill | 2230 | legacy_aggregate:cshapes_gw_561 | flour_mill | 2820 | 2107 | 0 | 81 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_565_cotton_plantation | 6351 | legacy_aggregate:cshapes_gw_565 | cotton_plantation | 281 | 1967 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_565_oil_press | 1366 | legacy_aggregate:cshapes_gw_565 | oil_press | 391 | 266 | 1 | 84 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_570_cotton_plantation | 5426 | legacy_aggregate:cshapes_gw_570 | cotton_plantation | 281 | 1967 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_570_oil_press | 5415 | legacy_aggregate:cshapes_gw_570 | oil_press | 442 | 301 | 2 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_571_cotton_plantation | 2248 | legacy_aggregate:cshapes_gw_571 | cotton_plantation | 281 | 1967 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_571_oil_press | 2226 | legacy_aggregate:cshapes_gw_571 | oil_press | 323 | 224 | 1 | 84 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_572_cotton_plantation | 8045 | legacy_aggregate:cshapes_gw_572 | cotton_plantation | 281 | 1967 | 0 | 3 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_572_oil_press | 6155 | legacy_aggregate:cshapes_gw_572 | oil_press | 221 | 154 | 1 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_580_cotton_plantation | 5706 | legacy_aggregate:cshapes_gw_580 | cotton_plantation | 2529 | 17689 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_580_flour_mill | 5692 | legacy_aggregate:cshapes_gw_580 | flour_mill | 4200 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_585_cotton_plantation | 3352 | legacy_aggregate:cshapes_gw_585 | cotton_plantation | 281 | 1967 | 0 | 1 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_585_oil_press | 2707 | legacy_aggregate:cshapes_gw_585 | oil_press | 544 | 371 | 2 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_610_oil_press | 5625 | legacy_aggregate:cshapes_gw_610 | oil_press | 17 | 14 | 0 | 73 | 周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_615_cotton_plantation | 3052 | legacy_aggregate:cshapes_gw_615 | cotton_plantation | 2529 | 17689 | 2 | 1 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_615_flour_mill | 2977 | legacy_aggregate:cshapes_gw_615 | flour_mill | 2810 | 2107 | 0 | 84 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_615_iron_mine | 2996 | legacy_aggregate:cshapes_gw_615 | iron_mine | 1109 | 7742 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_625_cotton_mill | 2285 | legacy_aggregate:cshapes_gw_625 | cotton_mill | 5836 | 11690 | 0 | 32 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_625_cotton_plantation | 7505 | legacy_aggregate:cshapes_gw_625 | cotton_plantation | 5058 | 35378 | 1 | 24 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_65_oil_press | 2034 | legacy_aggregate:cshapes_gw_65 | oil_press | 374 | 259 | 1 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_66_oil_press | 3345 | legacy_aggregate:cshapes_gw_66 | oil_press | 442 | 301 | 1 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_6_cotton_plantation | 7092 | legacy_aggregate:cshapes_gw_6 | cotton_plantation | 1405 | 9828 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_6_oil_press | 7091 | legacy_aggregate:cshapes_gw_6 | oil_press | 3294 | 2324 | 0 | 66 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_750_coal_mine | 4444 | legacy_aggregate:cshapes_gw_750 | coal_mine | 275400 | 1930418 | 62 | 89 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_750_cotton_mill | 1289 | legacy_aggregate:cshapes_gw_750 | cotton_mill | 434550 | 876540 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_750_cotton_plantation | 4458 | legacy_aggregate:cshapes_gw_750 | cotton_plantation | 210469 | 1472233 | 18 | 3 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_780_cotton_mill | 5378 | legacy_aggregate:cshapes_gw_780 | cotton_mill | 5796 | 11690 | 0 | 35 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_780_cotton_plantation | 5398 | legacy_aggregate:cshapes_gw_780 | cotton_plantation | 1967 | 13762 | 1 | 28 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_781_oil_press | 5727 | legacy_aggregate:cshapes_gw_781 | oil_press | 153 | 105 | 0 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_80_oil_press | 2042 | legacy_aggregate:cshapes_gw_80 | oil_press | 85 | 56 | 0 | 74 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_811_cotton_mill | 5039 | legacy_aggregate:cshapes_gw_811 | cotton_mill | 5798 | 11690 | 0 | 54 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_811_cotton_plantation | 5053 | legacy_aggregate:cshapes_gw_811 | cotton_plantation | 2248 | 15722 | 1 | 68 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_812_cotton_mill | 2468 | legacy_aggregate:cshapes_gw_812 | cotton_mill | 8754 | 17528 | 0 | 81 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_812_cotton_plantation | 5213 | legacy_aggregate:cshapes_gw_812 | cotton_plantation | 1405 | 9828 | 3 | 84 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_815_coal_mine | 9078 | legacy_aggregate:cshapes_gw_815 | coal_mine | 22950 | 160867 | 0 | 28 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_815_cotton_mill | 2437 | legacy_aggregate:cshapes_gw_815 | cotton_mill | 17508 | 35063 | 0 | 10 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_815_cotton_plantation | 9124 | legacy_aggregate:cshapes_gw_815 | cotton_plantation | 5620 | 39312 | 4 | 3 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_821_cotton_plantation | 6311 | legacy_aggregate:cshapes_gw_821 | cotton_plantation | 1967 | 13762 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_821_oil_press | 6282 | legacy_aggregate:cshapes_gw_821 | oil_press | 3294 | 2324 | 0 | 84 | 料 |
| market_opening_market_legacy_aggregate_cshapes_gw_822_cotton_plantation | 6297 | legacy_aggregate:cshapes_gw_822 | cotton_plantation | 562 | 3934 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_822_oil_press | 6295 | legacy_aggregate:cshapes_gw_822 | oil_press | 799 | 546 | 3 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_823_cotton_plantation | 6320 | legacy_aggregate:cshapes_gw_823 | cotton_plantation | 281 | 1967 | 0 | 7 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_823_oil_press | 4335 | legacy_aggregate:cshapes_gw_823 | oil_press | 408 | 280 | 1 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_824_cotton_plantation | 6325 | legacy_aggregate:cshapes_gw_824 | cotton_plantation | 562 | 3934 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_824_oil_press | 2178 | legacy_aggregate:cshapes_gw_824 | oil_press | 663 | 455 | 2 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_827_cotton_plantation | 6305 | legacy_aggregate:cshapes_gw_827 | cotton_plantation | 281 | 1967 | 0 | 4 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_827_oil_press | 4473 | legacy_aggregate:cshapes_gw_827 | oil_press | 153 | 105 | 0 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_840_cotton_mill | 6792 | legacy_aggregate:cshapes_gw_840 | cotton_mill | 8694 | 17528 | 0 | 40 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_840_cotton_plantation | 6854 | legacy_aggregate:cshapes_gw_840 | cotton_plantation | 2810 | 19656 | 3 | 20 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_850_coal_mine | 4389 | legacy_aggregate:cshapes_gw_850 | coal_mine | 55080 | 386085 | 1 | 59 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_850_cotton_mill | 4332 | legacy_aggregate:cshapes_gw_850 | cotton_mill | 113022 | 227899 | 0 | 28 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_850_cotton_plantation | 4354 | legacy_aggregate:cshapes_gw_850 | cotton_plantation | 28662 | 200494 | 8 | 4 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_860_oil_press | 4365 | legacy_aggregate:cshapes_gw_860 | oil_press | 697 | 476 | 3 | 86 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_902_coal_mine | 9580 | legacy_aggregate:cshapes_gw_902 | coal_mine | 4590 | 32172 | 0 | 19 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_902_cotton_plantation | 9580 | legacy_aggregate:cshapes_gw_902 | cotton_plantation | 281 | 1967 | 1 | 14 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_902_flour_mill | 1535 | legacy_aggregate:cshapes_gw_902 | flour_mill | 2822 | 2107 | 0 | 0 | 周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_905_coal_mine | 9583 | legacy_aggregate:cshapes_gw_905 | coal_mine | 12240 | 85799 | 0 | 2 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_905_cotton_plantation | 9583 | legacy_aggregate:cshapes_gw_905 | cotton_plantation | 562 | 3934 | 2 | 80 | 钱 |
| market_opening_market_legacy_aggregate_cshapes_gw_905_flour_mill | 1569 | legacy_aggregate:cshapes_gw_905 | flour_mill | 5648 | 4214 | 0 | 21 | 周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_906_copper_mine | 9584 | legacy_aggregate:cshapes_gw_906 | copper_mine | 1556 | 10871 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_906_oil_press | 1548 | legacy_aggregate:cshapes_gw_906 | oil_press | 901 | 616 | 53 | 1 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_911_cotton_plantation | 7032 | legacy_aggregate:cshapes_gw_911 | cotton_plantation | 562 | 3934 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_911_oil_press | 4401 | legacy_aggregate:cshapes_gw_911 | oil_press | 1326 | 903 | 5 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_912_cotton_plantation | 7006 | legacy_aggregate:cshapes_gw_912 | cotton_plantation | 1124 | 7861 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_cshapes_gw_912_oil_press | 3520 | legacy_aggregate:cshapes_gw_912 | oil_press | 1581 | 1078 | 6 | 84 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_930_cotton_plantation | 9461 | legacy_aggregate:cshapes_gw_930 | cotton_plantation | 281 | 1967 | 0 | 5 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_930_oil_press | 6359 | legacy_aggregate:cshapes_gw_930 | oil_press | 153 | 105 | 0 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_940_oil_press | 7020 | legacy_aggregate:cshapes_gw_940 | oil_press | 170 | 119 | 0 | 85 | — |
| market_opening_market_legacy_aggregate_cshapes_gw_950_cotton_plantation | 3342 | legacy_aggregate:cshapes_gw_950 | cotton_plantation | 281 | 1967 | 0 | 6 | 钱、周停 |
| market_opening_market_legacy_aggregate_cshapes_gw_950_oil_press | 3335 | legacy_aggregate:cshapes_gw_950 | oil_press | 323 | 224 | 1 | 86 | — |
| market_opening_market_legacy_aggregate_cuba_occupation_1900_cotton_mill | 2769 | legacy_aggregate:cuba_occupation_1900 | cotton_mill | 5796 | 11690 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_cuba_occupation_1900_cotton_plantation | 2780 | legacy_aggregate:cuba_occupation_1900 | cotton_plantation | 1124 | 7861 | 3 | 84 | 钱 |
| market_opening_market_legacy_aggregate_dominican_republic_1900_cotton_plantation | 2972 | legacy_aggregate:dominican_republic_1900 | cotton_plantation | 281 | 1967 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_dominican_republic_1900_oil_press | 2922 | legacy_aggregate:dominican_republic_1900 | oil_press | 901 | 616 | 0 | 79 | — |
| market_opening_market_legacy_aggregate_dominion_of_canada_coal_mine | 9689 | legacy_aggregate:dominion_of_canada | coal_mine | 13770 | 96523 | 1 | 6 | 钱 |
| market_opening_market_legacy_aggregate_dominion_of_canada_flour_mill | 2295 | legacy_aggregate:dominion_of_canada | flour_mill | 8472 | 6321 | 0 | 0 | 料、周停、90停 |
| market_opening_market_legacy_aggregate_ecuador_1900_cotton_plantation | 3077 | legacy_aggregate:ecuador_1900 | cotton_plantation | 1405 | 9828 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_ecuador_1900_oil_press | 2646 | legacy_aggregate:ecuador_1900 | oil_press | 3294 | 2324 | 0 | 44 | 料 |
| market_opening_market_legacy_aggregate_el_salvador_1900_cotton_plantation | 7654 | legacy_aggregate:el_salvador_1900 | cotton_plantation | 562 | 3934 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_el_salvador_1900_oil_press | 4116 | legacy_aggregate:el_salvador_1900 | oil_press | 1615 | 1106 | 2 | 81 | — |
| market_opening_market_legacy_aggregate_emirate_of_afghanistan_cotton_mill | 1268 | legacy_aggregate:emirate_of_afghanistan | cotton_mill | 11596 | 23373 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_emirate_of_afghanistan_cotton_plantation | 1271 | legacy_aggregate:emirate_of_afghanistan | cotton_plantation | 5901 | 41279 | 1 | 2 | 钱 |
| market_opening_market_legacy_aggregate_emirate_of_bukhara_cotton_plantation | 8303 | legacy_aggregate:emirate_of_bukhara | cotton_plantation | 1686 | 11795 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_emirate_of_bukhara_flour_mill | 1275 | legacy_aggregate:emirate_of_bukhara | flour_mill | 2810 | 2107 | 0 | 86 | 料 |
| market_opening_market_legacy_aggregate_empire_of_japan_coal_mine | 9574 | legacy_aggregate:empire_of_japan | coal_mine | 71910 | 504056 | 6 | 23 | 钱 |
| market_opening_market_legacy_aggregate_empire_of_japan_cotton_mill | 4904 | legacy_aggregate:empire_of_japan | cotton_mill | 26244 | 52591 | 0 | 71 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_empire_of_japan_cotton_plantation | 9577 | legacy_aggregate:empire_of_japan | cotton_plantation | 1686 | 11795 | 6 | 90 | 钱 |
| market_opening_market_legacy_aggregate_empire_of_japan_iron_mine | 9534 | legacy_aggregate:empire_of_japan | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_ethiopian_empire_cotton_mill | 2886 | legacy_aggregate:ethiopian_empire | cotton_mill | 23192 | 46746 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_ethiopian_empire_cotton_plantation | 3276 | legacy_aggregate:ethiopian_empire | cotton_plantation | 14331 | 100247 | 15 | 2 | 钱 |
| market_opening_market_legacy_aggregate_german_empire_coal_mine | 582 | legacy_aggregate:german_empire | coal_mine | 292230 | 2048389 | 22 | 2 | 钱 |
| market_opening_market_legacy_aggregate_german_empire_wool_mill | 544 | legacy_aggregate:german_empire | wool_mill | 49368 | 57281 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_legacy_aggregate_grand_duchy_of_luxembourg_iron_mine | 5461 | legacy_aggregate:grand_duchy_of_luxembourg | iron_mine | 1109 | 7742 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_grand_duchy_of_luxembourg_oil_press | 1733 | legacy_aggregate:grand_duchy_of_luxembourg | oil_press | 935 | 637 | 55 | 1 | — |
| market_opening_market_legacy_aggregate_guatemala_1900_cotton_plantation | 4091 | legacy_aggregate:guatemala_1900 | cotton_plantation | 2529 | 17689 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_guatemala_1900_oil_press | 2050 | legacy_aggregate:guatemala_1900 | oil_press | 4941 | 3486 | 0 | 49 | 料 |
| market_opening_market_legacy_aggregate_haiti_1900_cotton_plantation | 4276 | legacy_aggregate:haiti_1900 | cotton_plantation | 1967 | 13762 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_haiti_1900_oil_press | 2933 | legacy_aggregate:haiti_1900 | oil_press | 3294 | 2324 | 0 | 54 | 料 |
| market_opening_market_legacy_aggregate_honduras_1900_cotton_plantation | 4199 | legacy_aggregate:honduras_1900 | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_honduras_1900_oil_press | 4115 | legacy_aggregate:honduras_1900 | oil_press | 1003 | 686 | 0 | 79 | — |
| market_opening_market_legacy_aggregate_iceland_under_denmark_oil_press | 4626 | legacy_aggregate:iceland_under_denmark | oil_press | 170 | 119 | 0 | 81 | — |
| market_opening_market_legacy_aggregate_khanate_of_khiva_cotton_plantation | 8324 | legacy_aggregate:khanate_of_khiva | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_khanate_of_khiva_oil_press | 8318 | legacy_aggregate:khanate_of_khiva | oil_press | 1224 | 833 | 5 | 84 | — |
| market_opening_market_legacy_aggregate_khedivate_of_egypt_cotton_mill | 3112 | legacy_aggregate:khedivate_of_egypt | cotton_mill | 5796 | 11690 | 0 | 35 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_khedivate_of_egypt_cotton_plantation | 3127 | legacy_aggregate:khedivate_of_egypt | cotton_plantation | 2248 | 15722 | 8 | 1 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_bhutan_oil_press | 2190 | legacy_aggregate:kingdom_of_bhutan | oil_press | 204 | 140 | 0 | 76 | — |
| market_opening_market_legacy_aggregate_kingdom_of_greece_cotton_mill | 4040 | legacy_aggregate:kingdom_of_greece | cotton_mill | 5834 | 11690 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_greece_cotton_plantation | 4052 | legacy_aggregate:kingdom_of_greece | cotton_plantation | 3372 | 23590 | 7 | 3 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_italy_cotton_mill | 4675 | legacy_aggregate:kingdom_of_italy | cotton_mill | 17502 | 35063 | 0 | 53 | 料、钱、周停 |
| market_opening_market_legacy_aggregate_kingdom_of_italy_cotton_plantation | 4742 | legacy_aggregate:kingdom_of_italy | cotton_plantation | 7025 | 49140 | 25 | 1 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_nepal_cotton_mill | 2451 | legacy_aggregate:kingdom_of_nepal | cotton_mill | 11596 | 23373 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_nepal_cotton_plantation | 6582 | legacy_aggregate:kingdom_of_nepal | cotton_plantation | 5058 | 35378 | 1 | 2 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_portugal_cotton_mill | 3226 | legacy_aggregate:kingdom_of_portugal | cotton_mill | 5834 | 11690 | 0 | 0 | 料、钱、周停、90停 |
| market_opening_market_legacy_aggregate_kingdom_of_romania_flour_mill | 1887 | legacy_aggregate:kingdom_of_romania | flour_mill | 4236 | 3157 | 0 | 0 | 料、周停、90停 |
| market_opening_market_legacy_aggregate_kingdom_of_serbia_wool_mill | 1876 | legacy_aggregate:kingdom_of_serbia | wool_mill | 8998 | 10416 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_kingdom_of_siam_cotton_mill | 5037 | legacy_aggregate:kingdom_of_siam | cotton_mill | 17394 | 35063 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_siam_cotton_plantation | 8271 | legacy_aggregate:kingdom_of_siam | cotton_plantation | 3653 | 25550 | 13 | 3 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_spain_coal_mine | 3169 | legacy_aggregate:kingdom_of_spain | coal_mine | 78030 | 546952 | 8 | 61 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_spain_copper_mine | 3199 | legacy_aggregate:kingdom_of_spain | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_spain_cotton_mill | 1425 | legacy_aggregate:kingdom_of_spain | cotton_mill | 29170 | 58436 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_spain_cotton_plantation | 3173 | legacy_aggregate:kingdom_of_spain | cotton_plantation | 14050 | 98280 | 6 | 4 | 钱 |
| market_opening_market_legacy_aggregate_kingdom_of_spain_iron_mine | 3247 | legacy_aggregate:kingdom_of_spain | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_korean_empire_cotton_mill | 2474 | legacy_aggregate:korean_empire | cotton_mill | 35040 | 70126 | 1 | 57 | 钱 |
| market_opening_market_legacy_aggregate_korean_empire_cotton_plantation | 5137 | legacy_aggregate:korean_empire | cotton_plantation | 7868 | 55034 | 28 | 90 | 钱 |
| market_opening_market_legacy_aggregate_mexican_republic_copper_mine | 9628 | legacy_aggregate:mexican_republic | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_mexican_republic_cotton_mill | 2047 | legacy_aggregate:mexican_republic | cotton_mill | 20286 | 40908 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_mexican_republic_cotton_plantation | 9623 | legacy_aggregate:mexican_republic | cotton_plantation | 11802 | 82558 | 42 | 3 | 钱 |
| market_opening_market_legacy_aggregate_moroccan_sultanate_cotton_mill | 2985 | legacy_aggregate:moroccan_sultanate | cotton_mill | 11596 | 23373 | 1 | 41 | 钱 |
| market_opening_market_legacy_aggregate_moroccan_sultanate_cotton_plantation | 5620 | legacy_aggregate:moroccan_sultanate | cotton_plantation | 6182 | 43246 | 3 | 2 | 钱 |
| market_opening_market_legacy_aggregate_nicaragua_1900_cotton_plantation | 6466 | legacy_aggregate:nicaragua_1900 | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_nicaragua_1900_oil_press | 2753 | legacy_aggregate:nicaragua_1900 | oil_press | 1122 | 770 | 0 | 81 | — |
| market_opening_market_legacy_aggregate_ottoman_empire_coal_mine | 8521 | legacy_aggregate:ottoman_empire | coal_mine | 79560 | 557676 | 7 | 88 | 钱 |
| market_opening_market_legacy_aggregate_ottoman_empire_cotton_mill | 1392 | legacy_aggregate:ottoman_empire | cotton_mill | 69552 | 140245 | 1 | 48 | 钱 |
| market_opening_market_legacy_aggregate_ottoman_empire_cotton_plantation | 8522 | legacy_aggregate:ottoman_empire | cotton_plantation | 19389 | 135625 | 18 | 3 | 钱 |
| market_opening_market_legacy_aggregate_paraguay_1900_cotton_plantation | 7201 | legacy_aggregate:paraguay_1900 | cotton_plantation | 562 | 3934 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_paraguay_1900_oil_press | 1497 | legacy_aggregate:paraguay_1900 | oil_press | 3282 | 2324 | 0 | 19 | 周停 |
| market_opening_market_legacy_aggregate_persia_qajar_cotton_mill | 1272 | legacy_aggregate:persia_qajar | cotton_mill | 20293 | 40908 | 1 | 46 | 钱 |
| market_opening_market_legacy_aggregate_persia_qajar_cotton_plantation | 4580 | legacy_aggregate:persia_qajar | cotton_plantation | 12364 | 86485 | 20 | 1 | 钱 |
| market_opening_market_legacy_aggregate_peru_1900_copper_mine | 6768 | legacy_aggregate:peru_1900 | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_peru_1900_cotton_mill | 2075 | legacy_aggregate:peru_1900 | cotton_mill | 5808 | 11690 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_peru_1900_cotton_plantation | 6754 | legacy_aggregate:peru_1900 | cotton_plantation | 4215 | 29484 | 3 | 3 | 钱 |
| market_opening_market_legacy_aggregate_principality_of_bulgaria_wool_mill | 1858 | legacy_aggregate:principality_of_bulgaria | wool_mill | 13497 | 15624 | 1 | 45 | 钱 |
| market_opening_market_legacy_aggregate_principality_of_montenegro_oil_press | 1398 | legacy_aggregate:principality_of_montenegro | oil_press | 374 | 259 | 0 | 84 | — |
| market_opening_market_legacy_aggregate_republic_of_colombia_1900_cotton_plantation | 2650 | legacy_aggregate:republic_of_colombia_1900 | cotton_plantation | 562 | 3934 | 2 | 1 | 钱 |
| market_opening_market_legacy_aggregate_republic_of_colombia_1900_oil_press | 2102 | legacy_aggregate:republic_of_colombia_1900 | oil_press | 1003 | 686 | 10 | 41 | — |
| market_opening_market_legacy_aggregate_republic_of_liberia_cotton_plantation | 5288 | legacy_aggregate:republic_of_liberia | cotton_plantation | 843 | 5894 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_republic_of_liberia_oil_press | 2506 | legacy_aggregate:republic_of_liberia | oil_press | 3282 | 2324 | 0 | 78 | 周停 |
| market_opening_market_legacy_aggregate_sultanate_of_brunei_oil_press | 2177 | legacy_aggregate:sultanate_of_brunei | oil_press | 51 | 35 | 0 | 83 | — |
| market_opening_market_legacy_aggregate_sultanate_of_muscat_oman_cotton_plantation | 9512 | legacy_aggregate:sultanate_of_muscat_oman | cotton_plantation | 562 | 3934 | 0 | 4 | 钱、周停 |
| market_opening_market_legacy_aggregate_sultanate_of_muscat_oman_oil_press | 1439 | legacy_aggregate:sultanate_of_muscat_oman | oil_press | 527 | 357 | 0 | 85 | — |
| market_opening_market_legacy_aggregate_sweden_norway_union_copper_mine | 6542 | legacy_aggregate:sweden_norway_union | copper_mine | 1556 | 10871 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_sweden_norway_union_flour_mill | 2225 | legacy_aggregate:sweden_norway_union | flour_mill | 2826 | 2107 | 0 | 0 | 料、周停、90停 |
| market_opening_market_legacy_aggregate_sweden_norway_union_iron_mine | 8022 | legacy_aggregate:sweden_norway_union | iron_mine | 1109 | 7742 | 1 | 1 | 钱 |
| market_opening_market_legacy_aggregate_taiwan_under_japan_cotton_plantation | 8568 | legacy_aggregate:taiwan_under_japan | cotton_plantation | 562 | 3934 | 1 | 46 | 钱 |
| market_opening_market_legacy_aggregate_taiwan_under_japan_flour_mill | 8563 | legacy_aggregate:taiwan_under_japan | flour_mill | 4233 | 3157 | 0 | 87 | 料 |
| market_opening_market_legacy_aggregate_trucial_states_cotton_plantation | 1457 | legacy_aggregate:trucial_states | cotton_plantation | 281 | 1967 | 0 | 23 | 钱、周停 |
| market_opening_market_legacy_aggregate_trucial_states_oil_press | 1440 | legacy_aggregate:trucial_states | oil_press | 85 | 56 | 0 | 70 | 周停 |
| market_opening_market_legacy_aggregate_uruguay_1900_cotton_plantation | 8859 | legacy_aggregate:uruguay_1900 | cotton_plantation | 843 | 5894 | 3 | 4 | 钱 |
| market_opening_market_legacy_aggregate_uruguay_1900_oil_press | 1508 | legacy_aggregate:uruguay_1900 | oil_press | 3282 | 2324 | 0 | 0 | 料、周停、90停 |
| market_opening_market_legacy_aggregate_venezuela_1900_cotton_mill | 2103 | legacy_aggregate:venezuela_1900 | cotton_mill | 5798 | 11690 | 0 | 0 | 钱、周停、90停 |
| market_opening_market_legacy_aggregate_venezuela_1900_cotton_plantation | 9037 | legacy_aggregate:venezuela_1900 | cotton_plantation | 2529 | 17689 | 8 | 2 | 钱 |
| mauser | 2851 | center:place:frankfurt | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| midland_railway | 474 | center:place:manchester | railway_works | 0 | 26054 | 1 | 1 | 钱、一批钱 |
| mitsubishi_goshi | 9558 | center:place:osaka | copper_smelter | 0 | 7805 | 2 | 1 | 钱、一批钱 |
| mosgiel_woollen | 6650 | legacy_aggregate:cshapes_gw_920 | wool_mill | 0 | 5208 | 0 | 0 | 钱、一批钱、周停、90停 |
| nippon_yusen | 9544 | center:place:tokyo | freight_network | 0 | 12243 | 1 | 26 | 钱、一批钱 |
| northern_steamship_nz | 6632 | legacy_aggregate:cshapes_gw_920 | freight_network | 0 | 12243 | 1 | 7 | 钱、一批钱 |
| nz_refrigerating | 6650 | legacy_aggregate:cshapes_gw_920 | meat_processing | 0 | 28882 | 0 | 14 | 钱、一批钱 |
| ogilvie | 2318 | center:place:montreal | flour_mill | 0 | 1050 | 0 | 11 | 钱、一批钱、周停 |
| p_and_o | 531 | center:place:london | freight_network | 0 | 12243 | 1 | 14 | 钱、一批钱 |
| peruvian_corporation | 6736 | center:place:lima | freight_network | 0 | 12243 | 0 | 1 | 料、钱、一批钱、周停 |
| pullman | 9650 | center:place:chicago | railway_works | 0 | 26054 | 1 | 2 | 钱、一批钱 |
| putilov | 7323 | center:place:st_petersburg | steelworks | 0 | 9114 | 1 | 8 | 钱、一批钱 |
| remington_arms | 9671 | center:place:new_york | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| rheinmetall | 2847 | center:place:cologne | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| saint_gobain | 67 | center:place:laon | glassworks | 0 | 5082 | 1 | 1 | 钱、一批钱 |
| salts | 540 | center:place:york | wool_mill | 0 | 5208 | 1 | 1 | 钱、一批钱 |
| schneider_cie | 278 | center:place:auxerre | steelworks | 0 | 18228 | 2 | 2 | 钱、一批钱 |
| siemens_halske | 2880 | center:place:leipzig | machine_works | 0 | 7203 | 1 | 14 | 钱、一批钱 |
| skoda | 2819 | center:place:prague | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| standard_oil_nj | 9668 | center:place:new_york | oil_refinery | 0 | 6146 | 2 | 37 | 钱、一批钱 |
| steyr_arms | 1584 | center:place:prague | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| suez_canal_company | 3108 | center:place:port_said | freight_network | 0 | 24486 | 2 | 8 | 钱、一批钱 |
| sulzer | 2370 | center:place:zurich | machine_works | 0 | 7203 | 1 | 11 | 钱、一批钱 |
| sumitomo_besshi | 9569 | center:place:hiroshima | copper_smelter | 0 | 3899 | 1 | 1 | 钱、一批钱 |
| tata_empress_mills | 4425 | center:place:bombay | cotton_mill | 0 | 5845 | 1 | 16 | 钱、一批钱 |
| thyssen_deutscher_kaiser | 2847 | center:place:cologne | steelworks | 0 | 9114 | 1 | 2 | 钱、一批钱 |
| tula_arms | 7344 | legacy_aggregate:russian_empire | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| union_steamship_nz | 6650 | legacy_aggregate:cshapes_gw_920 | freight_network | 0 | 12243 | 0 | 0 | 钱、一批钱、周停、90停 |
| vickers_sons_maxim | 540 | center:place:york | steelworks | 0 | 18228 | 2 | 3 | 钱、一批钱 |
| winchester | 9642 | center:place:new_york | arms_factory | 0 | 19544 | 1 | 1 | 钱、一批钱 |
| zollverein_colliery | 580 | center:place:cologne | coal_mine | 0 | 21448 | 2 | 3 | 钱、一批钱 |


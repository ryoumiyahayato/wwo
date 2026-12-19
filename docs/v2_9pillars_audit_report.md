# R3 · V2 九模块反出戏、1900 史实与守恒审计

基线 `7f4f34776ffb34c784225ffb46d69df1125d3619`（PR #463），独立分支 `parts/v2-systems-bundle-r3`。开局时间锚为 1900-01-01。后续事件窗口不作为开局事实；参考资料后来印行也不等于当时已经通车或生效。只改九模块、跨模块测试及离线文档。不接正式玩法主循环，不改科技、地图、旧经济账本或镜头。

## 必改已清零 · 运行期元数据

| 模块 | R2 → R3 出处及编校键 | 备注 |
|---|---:|---|
| 政体改制 | 0 → 0 | 另移出 1 条编辑说明 |
| 人物交涉 | 0 → 0 | 另移出 1 条编辑说明 |
| 动态事件 | 39 → 0 | 仅改写文案，不改变玩法效应 |
| 国际交通 | 459 → 0 | 铁路 315，海运 144；保留坐标权威及机制 ID |
| 个人情报 | 0 → 0 | 无独立运行期 JSON |
| 报业 | 0 → 0 | 无独立运行期 JSON |
| 组织 | 0 → 0 | 无独立运行期 JSON |
| 外交 | 23 → 0 | 11 个出处列表、12 个编校范围 |
| 文化与信仰 | 39 → 0 | 1 个说明对象及其 6 个子键、32 个说明键 |
| **合计** | **560 → 0** | 递归键计数，不按 URL 条数计 |

原片段见 [离线档案](v2_9pillars_provenance_archive.md)。开局数据及九模块的直接运行文本加入禁用词回归。正常坐标绑定、图节点、时序条件、货物 ID 等机制字段不计入出处。

## 外交与交通审计

- **外交**：保留 11 份文书、13 个独立政体、43 条模拟条款；把 11 个 `references` 和 12 个 `scope` 从运行期迁往离线档案。保留签约日、模拟生效日、失效日与所有条款。测试以[萨摩亚公约](https://history.state.gov/historicaldocuments/frus1899/d625)的实际时间界线拒绝开局后生效的条约：1899-12-02 签署，1900-02-16 交换批准书。它没有加进开局表。
- **交通**：保留 45 条跨境铁路、5 条国内衔接、36 条海运走廊、9 条铁路与 1 条海运限制记录；保留轨距、换装分钟、坐标数值及历史辖区。防止重复使用同一铁路区段（含端点不同的线路里反走同段）、使用不存在的辖区、同一端点互相矛盾的辖区，以及把已有地图/网关坐标的节点标成独立地名坐标来规避绑定校核。正式核验开普—罗得西亚战时限制。葡属印度只作为 Londa–Marmagao 的真实历史关区，不生成虚构经济政体。
- **运行期递归键**：外交 23→0；铁路 315→0（135 坐标出处、59 证据引用、59 注释、29×2 出处子键、1 来源表、3 说明键）；海运 144→0（42 坐标出处、37 证据引用、37 注释、12×2 出处子键、1 来源表、3 说明键）。结构化坐标权威与身份键保留，不含自由注释、历史来源链接。
- **1900 政体锚**：[挪威议会档案](https://www.stortinget.no/en/In-English/About-the-Storting/historical-highlights/milestones-in-norways-democratic-history/)证实 1905 才解散联盟；[澳洲国家博物馆](https://www.nma.gov.au/defining-moments/resources/federation)保留 1901-01-01 联邦成立材料；[美国国务院史料](https://history.state.gov/milestones/1899-1913/panama-canal)证实 1900 的巴拿马仍属哥伦比亚。均未发现错误的现代缔约主体；港名 ID 的现代地标前缀不构成主权字段。
- **铁路与海峡锚**：1900 年西伯利亚路线还未贯通，[美国国会图书馆同期地图](https://www.loc.gov/item/2018694173/)；东清铁路保留开局不通、1903 正式通车两条限制；鸭绿江桥（1911）与安第斯横断线（1910）同样禁用。巴拿马海运双向均关闭，1914-08-15 才通航，[巴拿马运河管理局](https://pancanal.com/en/panama-canal-turns-90/)；1855 年已通铁路并不等于海峡可走，[1899–1901 美国地峡运河委员会资料](https://www.govinfo.gov/content/pkg/GOVPUB-Y3_IS7-c559d85acbeb2c144e6d618763781035/pdf/GOVPUB-Y3_IS7-c559d85acbeb2c144e6d618763781035.pdf#page=199)。西班牙 1672 mm、华沙以东 1524 mm 与西侧 1435 mm 的边界维持。
- **条款核查**：[德比议会批准报告](https://www.dekamer.be/FLWB/PDF/digidoc/DPS/K2321/K23211666/K23211666.pdf#page=1)及[帝国公报德比合同转录第 13 条](https://de.wikisource.org/wiki/Handels-_und_Zollvertrag_zwischen_dem_Deutschen_Reich_und_Belgien)支持 1892-02-01 生效；[德—奥斯曼帝国公报](https://pbc.gda.pl/Content/76552/Nr_17.pdf#page=1)及[第 V 条转录](https://de.wikisource.org/wiki/Freundschafts-,_Handels-_und_Schiffahrtsvertrag_zwischen_dem_Deutschen_Reich_und_der_T%C3%BCrkei)验证每 100 kg 60/48/27/18 金皮阿斯特；[法俄军事协定原文](https://avalon.law.yale.edu/19th_century/frrumil.asp)、[三国同盟 1891 节录](https://mjp.univ-perp.fr/traites/1891triplice2.htm)、[清英 1858 税则原文](https://worldjpn.net/documents/texts/pw/18581108.T1E.html)与[清美原文](https://www.govinfo.gov/content/pkg/STATUTE-12/pdf/STATUTE-12-Pg1069.pdf#page=9)及原档案稳定 ID 对照。

### 待人工拍板

1. 1858 清朝原章程的盐禁与分类条款范围大于现阶段三种免税商品和进口限制的抽象；不要扩展成全球禁售、军需复合品自动归类或推定内地过境税。
2. 德比第 12 条外部关税待遇的适用范围与德卢内部免税不是一回事。是否另行把卢森堡—比利时的互惠纳入，及怎样模拟后续续订，留作设计裁决；[卢森堡国家档案馆](https://anlux.public.lu/dam-assets/pdf-statiques/tableau-tri-ada-2023.pdf#page=3)和[巴黎和会史料整理](https://history.state.gov/historicaldocuments/frus1919Parisv13/ch12subch2)都支持 1872 延长协定的开局选择。
3. 历史走廊是城镇/港口间拓扑而非逐站坐标、1900-01-01 当天班次或有效容量；后成资料只能证明它所具体覆盖的时间与机制，不能单靠路线表推定战时可发运。没有声称对所有引文逐页独立复核，原引文与注记仍完整迁往离线档案。


## events_v2、culture_v2

### 必改已清零
- 13 链、39 节、78 选项。移走每链 source/source_title/historical_context 共 39 项，改写 14 个事件的 15 处出戏文字，所有实际条件、费用、分叉和选项种类无改动。
- 39/39 节必须读取当地观测事实；缺失不是零，后续还要求已选择的有效先决路径。澳洲 1901 年必须实际看到联邦税则与税争；[澳洲政府法律意见 317 原件](https://legalopinions.ags.gov.au/legalopinion/opinion-317)区分 1901-10-08 开征与 1902 年成文。巴拿马 1903 年窗口仍要实际授权，[FRUS 原件](https://history.state.gov/historicaldocuments/frus1904/ch130)区分 1903 年签署/巴方批准与 1904 年交换批准书；此链不授予主权或开放航道。
- 40 个支付选项必须绑定不同账目、未清服务债权与足额现款；新增逐选项现款－1、债权－1 和无债权回归。30 个是派系诉求，8 个是外交提议，不会生成钱货或直接使条约生效。
- 文化 120 权重、10 禁忌全部对应 67 标准商品。去除 calibration 容器、6 个子字段（sources 内含 7 条原值）和 32 条 scope_note，共 39 个属性；维持原 87 个普查标签、亲和矩阵、18/14 名称及示例政体。现有规约不禁整类肉；校验现拒跨来源整类肉禁忌，专类酒与烟才允许整项排除。肉规约必须是明确猪/牛，未知来源继续待识别，不全禁；规约只显式采用。

### 逐链条件核对
| 事件链 | 观察窗口 | 首节事实 | 分支事实 |
|---|---|---|---|
| yangtze | 1900–1902 | diplomatic_strain ≥ 35、petitions ≥ 1 | unrest ≥ 55 ／ unrest < 55、treasury_deficit < 1、food_shortfall < 1 |
| british_reconstruction | 1902–1910 | peace_in_force ≥ 1、petitions ≥ 1 | food_shortfall ≥ 1 ／ food_shortfall < 1 |
| preference | 1902–1911 | petitions ≥ 1、tariff_disputes ≥ 1 | trade_balance ≥ 1 ／ trade_balance < 1 |
| manchuria | 1904–1908 | diplomatic_strain ≥ 40、rail_claims ≥ 1 | diplomatic_strain ≥ 65 ／ diplomatic_strain < 65 |
| duma | 1905–1909 | petitions ≥ 1、unrest ≥ 25 | representation_in_force ≥ 1 ／ representation_in_force < 1 |
| morocco | 1905–1912 | diplomatic_strain ≥ 30、tariff_disputes ≥ 1 | treasury_deficit ≥ 1 ／ treasury_deficit < 1 |
| balkan | 1912–1915 | boundary_claims ≥ 1、diplomatic_strain ≥ 30 | diplomatic_strain ≥ 65 ／ diplomatic_strain < 65 |
| canal | 1903–1915 | works_authorized ≥ 1、contracts_pending ≥ 1 | sanitation_backlog ≥ 1 ／ sanitation_backlog < 1 |
| mexico | 1910–1915 | petitions ≥ 1、unrest ≥ 25 | representation_in_force ≥ 1 ／ representation_in_force < 1 |
| sichuan | 1911–1913 | rail_claims ≥ 1、petitions ≥ 1 | treasury_deficit ≥ 1 ／ treasury_deficit < 1、food_shortfall < 1 |
| ny_credit | 1907–1910 | clearing_arrears ≥ 1、withdrawal_pressure ≥ 35 | redemption_suspended ≥ 1 ／ redemption_suspended < 1 |
| andes | 1900–1908 | boundary_claims ≥ 1、petitions ≥ 1 | survey_disputes ≥ 1 ／ survey_disputes < 1 |
| australia | 1901–1908 | federal_customs_in_force ≥ 1、tariff_disputes ≥ 1 | treasury_deficit ≥ 1 ／ treasury_deficit < 1 |


### 待拍板
- 事件模块目前是独立的结算协议；主宿主不得用测试适配器或仅信快照，未来接线须原子核验授权、实付与未清债权及回执。R3 未动宿主，不声称已接真实主循环。
- 巴拿马授权要不要区分法国旧工程、条约生效后的美方工程与通航，由正式宿主提供不同事实，不能把只看年份写成机制。
- 文化权重非普查测值。维持现有商品颗粒度（没有普通啤酒/清酒分项，没有肉品洁食认证）；不拿泛宗派或示例市场给个人自动套身份或禁忌。

## 政体、谈判与情报

- 运行期出处字段 0 → 0；纯开发元叙事说明 2 → 0。两个目录的机制字段原样保留。情报模块无独立运行期 JSON。
- 修复异常情报缓存回读跳过视图等级限制：验证报告对象、日期、积分、字段等级和合法兵力档位；正常存档格式不变，低权限回读输出逐字节一致。
- 原谈判回执的签署日、义务、唯一回执号、时窗及已兑付状态检查保留；增加回读后重放不结转、同号跨期票复用失败且状态逐字节不变的回归。
- 原改制机制当天实施且稳定命名无前置锁；增加第 30 日再改制时条款即时生效、稳定窗口重新计时的回归。
- 待人工：允许按以后玩法事实生成的政体称谓（如苏维埃共和制）是否需要更通用的跨国称谓。它不是 1900 开局政体分配或按年解锁。
- 新增 3 项目标回归；未自行运行 Cargo。

### 原运行期文字
- data/gov_amendments/regime_templates_1900.json → $.description：规则族目录，不是开局国家名册或历史解锁日期。连续30日是玩法参数，不是历史统计；未列举的四轴组合也可实施并稳定。
- data/character_v2/trait_bargaining_weights.json → $.description_zh：游戏估值参数，非历史统计；100 为中性。多特质按维度求算术平均，清廉拒绝私贿，但不拒绝正式报酬。
### 报业与舆论：0 → 0，无需迁档
两份 Rust 文件，无同名运行期 JSON，无出处或指定禁用词。修复异常存档可恢复孤立、越时或与铁路/电报/邮船链条不符的在途消息和发行回执：回读维持原形状，核对节点、前序实际到达与链路延迟、事实及回执关联。新增损坏存档与最大整数印量 / 传单溢出原子回滚回归。既有联合账本回读重放回归原样保留。印刷纸扣真实克数，现金同币种等额借贷，失败不部分扣款。通信速率与识字率由宿主提供，不将抽象玩法参数宣称为历史精确值。
### 组织派系：0 → 0，无需迁档
两份 Rust 文件，无同名运行期 JSON，无出处或指定禁用词。上缴与截留逐币种守恒，分裂逐键整数守恒，不足一整件的归属不会分割复制；本轮未发现内核额外扣款或铸造。新增白银最大整数余额、单件资产分别留驻与转移、第三方账未动及分裂回执跨上缴重放拒绝的回归。正式宿主未来接线仍应投影实际资产 ID、排除冻结及第三方资产，并将分账与回执纳入同一事务。

## 验收

- 正式宿主定向测试：363 通过、0 失败、0 忽略（保留原 347 项，新增 16 项）。
- 正式宿主 cargo check：退出码 0；21 条既有告警，新增 0。未跑全仓回归。

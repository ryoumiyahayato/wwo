# 1900 年工业设施与供应

厂址沿用[工业企业表](../data/world_map/historical/industrial_enterprises_1900.json)和[克利希分区电站](../data/world_map/historical/industrial_paris_clichy_v1.json)的键。下表区分史料范围和可在开局使用的能力。原[工业 V2 首日记录](../audit/batch3/industrial-supply/evidence/joint-v2-d0-d1-080df819/README.md)保留。

## 机械制造与采购

| 厂址 | 有据可查的能力 | 适用范围 |
|---|---|---|
| `siemens_halske` | [西门子公司史，第 59 页](https://assets.new.siemens.com/siemens/assets/api/uuid%3Ad68dfbae-7d96-4c01-b9c2-133486ec2185/107-siemens-175-years-english-digital.pdf#page=60)记载大型发电机和电动机由夏洛滕堡厂迁出 | 1899 年投产的施普雷河畔电缆厂单列，不能重复计算电机 |
| `sulzer` | [苏尔寿公司史](https://www.sulzer.com/en/about-us/our-company/history/19th-century)记录温特图尔蒸汽机业务及与狄塞尔的合作 | 自制蒸汽设备和合作开发柴油机需分开核权 |
| `foochoo_arsenal` | [马尾船政工场](https://www.mawei.gov.cn/xjwz/zjmw/rwls/202508/t20250806_5058367.htm)有铸造、轮机和锅炉制造工序。[安澜号](https://lib.ygu.edu.cn/info/1032/3348.htm)使用厂造 150 马力轮机及锅炉 | 进口机床、自制产品、军用订单余量分别计。实际外售还需货权和放行 |
| `kawasaki_dockyard` | [川崎社史](https://global.kawasaki.com/en/history/dna/)载兵库工场整合时 618 名雇员、3 个船台、2 个滑道、5 座锅炉合计 111 马力。1896 年公司化 | 早期设备清单不能直接定为 1900 年在岗数。神户干船坞 1902 年才竣工 |
| `ishikawajima` | [IHI 2019 年报，第 6 页](https://www.ihi.co.jp/i/pdf/integrated2019_all.pdf#page=6)列 1896 年国产大容量 200 kW 发电机，交东京电灯浅草发电所。[2024 年产品年表](https://www.ihi.co.jp/ir/pdf/IHI_Integrated_Report2024_open.pdf#page=9)也列 1896 年 | [2015 年报](https://www.ihi.co.jp/ir/library/annual/pdf/integrated2015_all.pdf#page=4)将初次供应火电设备列于 1890 年，未明确机组。按可定位的 1896 年交付计一次。没有巴库采购合同记录 |

V2 的标准机组是通用商品。厂内机器、当天产出的商品、市场可售现货、已付款在途和已交付待安装设备分别记账。制造商能生产某类设备，不授予买方制造技术。使用既有设备的资格不能代替新建、扩建或工艺改造资格。

## 炼油与煤油运输

| 经营主体 | 记录 | 对生产和供货的约束 |
|---|---|---|
| `branobel` | [1900 年公司数据](https://www.visions.az/en/news/1085/96932bcb/)列 113 口生产井，采原油 8,690 万普特，产煤油 3,010 万普特。[企业史](https://www.branobelhistory.com/production/petrochemical-production-on-a-grand-scale/)另记外购原油 | 公司采油量没有覆盖外购料。两数相除不能确定单套蒸馏设备收率。年产不计入首日可售库存 |
| `standard_oil_nj` | [贝永厂研究及注 9](https://www.cambridge.org/core/journals/international-review-of-social-history/article/defeated-bayonne-refinery-strikes-of-19151916-and-the-rise-of-welfare-capitalism/8CE1D15DD095124788CF9D013C665CFF)载 1880 年代初日加工原油最高 37.4 万美制加仑。1893 年有 300 名制桶工参与罢工 | 前者是较早时期的原油处理量。后者只涉及一个工种。1900 年的开工日数、全厂工资和成品率仍待核 |
| 贝永外运 | [1899 年油轮 Maverick 航次，第 22 页](https://bnaps.org/ore/Fitzgerald-ImperialOil/documents/Fitzgerald-ImperialOil.pdf#page=22)从贝永抵加拿大哈利法克斯的贝德福德湾 | 可定位散装油交付方向。船舶登记吨位不能代替装货重量，也不能据此预置每日运量 |

美国 1899 年州级照明油产量及出口口径见[原调查](../audit/batch3/industrial-supply/README.md)。原油桶 42 美制加仑，照明油产品桶 50 美制加仑。原料、成品与出口要分开核算。纽约市场有库存时，贝永能否继续开工取决于本地已支付销量、可支付缺口、实际出口及扣除现货后的净委托。

## 巴黎克利希广场分区

达姆街 53 号为厂址。用户范围按供电区划分。巴黎市场中心还包含其他分区。

| 日期与口径 | 史料 | 可用信息 |
|---|---|---|
| 1892–93 财年电量 | [Maréchal，第 343 页](https://www.e-rara.ch/download/pdf/22131150.pdf#page=13) | 售电计量 6,486,221 百瓦时，公共照明 689,970 百瓦时，合计 717.6191 MWh。计量收入平均 0.1241 法郎/百瓦时，折 1.241 法郎/kWh |
| 同期费用 | 同页 | 营运 391,204.95 法郎，管理 68,772.75，利息 117,952.20，折旧 131,468.20，市政款 40,547.50。合计 749,945.60。全成本约 1.045 法郎/kWh，含固定支出 |
| 1894–95 财年设备与收入 | [《L’Éclairage électrique》，1895 年，第 287 页](https://cnum.cnam.fr/pgi/redir.php?ident=P91.5&onglet=c) | 增装两套各 500 电马力机组及配套锅炉。公共照明收入约 5.09 万法郎，私人照明约 136.27 万，其他约 10.40 万。新馈线服务爱丽舍宫。蓄电池当时尚待投入 |
| 1896 年 6 月 30 日 | [MEGE 刊载的分区经营资料，第 2 页](https://mege-paris.fr/wp-content/uploads/2021/06/InfoMEGE20.pdf#page=2) | 67 公里网络、373,316 米电缆。2,161 个订户，2,168 只表，1,641 套已供电住宅，119,000 盏灯，105 部电梯。接线的 3,000 栋楼约有 18,000 套住宅 |
| 1900 年设备 | [Hachette，第 101–102 页](https://brittlebooks.library.illinois.edu/brittlebooks_open/books2009-05/hach0001parhac/hach0001parhacv01900i00001/hach0001parhacv01900i00001.pdf#page=111) | 五线直流电网，机组有 80 和 350 kW 两档。不得把较早的增装记录再次相加 |
| 1900 年起的外购电 | [MEGE，第 2 页](https://mege-paris.fr/wp-content/uploads/2021/06/InfoMEGE20.pdf#page=2) | 向阿涅尔的 Le Triphasé 购电，转换成直流后供区内使用。年初起供日期、合同和运转负荷尚缺，不设免费输入 |
| 分红人员 | [美国劳工局 1901 年第 34 号公报](https://fraser.stlouisfed.org/files/docs/publications/bls/bls_v06_0034_1901.pdf#page=73) | 142 人参加分红。范围覆盖公司，不能作为每班用工或工资 |

1896 年已供电住宅占接线楼内住宅约 9.1%。分母未涵盖全区，更未涵盖全巴黎。不能将这个比例乘全市家庭需求。计量收入包括多类订户，公共照明单列。历史法郎与游戏生丁的换算还需工资和燃料等同口径价格。

V2 只取一台 80 kW 机组。每日最多 10 小批，每批 60 kWh，合计 600 kWh，折满载 7.5 小时。按配方每批用煤 50 kg，约 0.833 kg/kWh。该值来自场景，尚缺该厂燃煤账。开班须支付工资和采购成本。实际电费按用户结算时的购电量和当时价格归集，不能把整篮付款重复入账。余电日终清除。

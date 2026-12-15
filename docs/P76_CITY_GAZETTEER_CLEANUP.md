# P76　1900 年城市名录清洗

基线为 `origin/main` 的 `37de34fa`。输入为 [城市史料目录](../data/historical_population_1900/cities_1900.jsonl.gz)。输出在 [gazetteer](../data/historical_population_1900/gazetteer/)。原目录、冻结的景观名录和运行时读取路径均未改变。

## 结果

1,698 条输入中，624 条已有坐标。其余 1,074 条分为 1,038 座新增、10 条别名和 26 条隔离。可用城市共 1,662 座。主键为 `city_key`。

| 洲 | 原有 | 待清洗 | 新增 | 清洗后 | 去重 | 隔离 |
|---|---:|---:|---:|---:|---:|---:|
| 非洲 | 25 | 152 | 129 | 154 | 8 | 15 |
| 亚洲 | 194 | 164 | 158 | 352 | 2 | 4 |
| 欧洲 | 299 | 685 | 682 | 981 | 0 | 3 |
| 北美洲 | 75 | 72 | 68 | 143 | 0 | 4 |
| 南美洲 | 23 | 0 | 0 | 23 | 0 | 0 |
| 大洋洲 | 8 | 1 | 1 | 9 | 0 | 0 |
| 南极洲 | 0 | 0 | 0 | 0 | 0 | 0 |
| 合计 | 624 | 1,074 | 1,038 | 1,662 | 10 | 26 |

洲别按地理位置分组。加勒比归北美洲，夏威夷归大洋洲。俄国按乌拉尔山、乌拉尔河和大高加索山分区。隔离项按原表所指地区计数，争议地名不据此定址。

## 数据与复现

- [review.csv](../data/historical_population_1900/gazetteer/review.csv) 按原键记录 1,074 项人工裁决，含外部地名标识、坐标、政区、别名目标或隔离原因。
- [cities.jsonl](../data/historical_population_1900/gazetteer/cities.jsonl) 保留原有 624 条的全部原字段。新增项以 `name` 保存史料名称，`locator_label` 保存定位对象，`admin_1900` 保存当时所属政区。原始观察键、日期和人口口径可回查。
- [aliases.json](../data/historical_population_1900/gazetteer/aliases.json) 用 `city_key → canonical_key` 直连主表。别名的人口不再累加。
- [unverified_quarantine.json](../data/historical_population_1900/gazetteer/unverified_quarantine.json) 保留原行、证据键和原因。坐标保持空值。
- [landmark_links.json](../data/historical_population_1900/gazetteer/landmark_links.json) 同列原关联键和解析后的键。

在仓库根目录用 Python 3.12 执行。第一条只校验，第二条从原目录和裁决表重建并校验。默认离线，仅用标准库。

```powershell
python3.12 tools/world_map/clean_city_gazetteer.py
python3.12 tools/world_map/clean_city_gazetteer.py --write
```

## 去重和人口

沿用 [原目录](../data/historical_population_1900/cities.py) 的开局日前后五年取值窗口。新增人口来自 1897 年 878 条、1900 年 72 条、1901 年 63 条、1904 年 25 条。保留原日期和统计边界，未推算到同一日。城市、郊区与行政区人数不可直接相加。

| 原键或名称 | 处理依据 |
|---|---|
| Calcutta、Bombay City | [景观裁决](../data/world_map/historical/city_landscape_1900/decisions.csv) 确认分别与 `reba:chandler:249` 的 847,796 人、`reba:chandler:958` 的 776,006 人同口径。沿用有坐标的原键。Howrah 单列。 |
| Aswan、Asyut、Mallawi、Faiyum、Mahalla Kubra、Suhaj、Ashumun、Miniya | 按埃及普查上级辖区和镇名对照，将 1907 年的 Town、Madina、简写及异拼指向 1897 年同镇。包含其他村庄的合计行不直接合并。 |
| Hyderabad、Kansas City、Syracuse | 分别核对信德与海得拉巴土邦、堪萨斯州与密苏里州、纽约州与西西里岛。密苏里州原点落在堪萨斯一侧，按兼容要求保留。堪萨斯州一行取 [Riverview 旧教堂街口](https://www.hmdb.org/m.asp?m=69461)。 |
| Brooklyn | 1898 年并入纽约。原证据仅有 1890 年独立市人口，隔离。与五区纽约是包含关系。 |

原目录有 31 条未选定人口。8 条为上述埃及同镇异名。7 条按[美国第十二次普查第 11 号公报表 3](https://www2.census.gov/library/publications/decennial/1900/bulletins/demographic/11-population-cities-25000-inhabitants.pdf)补录，另与[同表续页](https://www2.census.gov/prod2/decennial/documents/03322287no1-60ch2.pdf#page=4)核对。其余 16 条隔离，含 12 条仅见 1907 年的埃及记录、Brooklyn 和 [Chandler 三条争议地名](../data/historical_population_1900/collections/cities_europe/README.md)。另有 10 条虽有人口，旧址、政区或精度未核定。

## 历史定位及精度

坐标为 WGS84 十进制度。新增经纬度均保留至少三位小数。988 条用历史地名、辖区和异名定位到 [GeoNames](https://www.geonames.org/export/) 聚落点（CC BY 4.0，`geonames:N` 对应 `https://www.geonames.org/N`）。11 条沿用仓库景观裁决点。39 条逐行给出定位网址。地名库坐标表示聚落位置。小数位数不能证明 1900 年市中心的实测误差小于 0.001°。

俄国普查 808 条中采用 801 条。按[普查上级单位](../data/historical_population_1900/collections/russia/observations.jsonl)定省或州。参照[1897 城市对照表](https://ru.wikipedia.org/wiki/Список_городов_Российской_империи_в_1897_году)辨别旧名和同名异地。用仓库 [RISTAT 1897 边界](../data/world_map/historical/russian_empire_1897_boundaries/)核对县界，缺县级关联时用省界。投影为 EPSG:2154，按仓库偏移量换算。按投影距离取一位小数，760 条为零，24 条在界外 5 公里内，4 条超过 5 公里，13 条缺可用边界关联。此距离只用于筛查。Kronstadt、Vladivostok、Sarahs、Kolyvan 按岛屿、港口、河岸或旧地名另行识别。未把 1897 年县界当作 1900 年精确边界。

迁建城市优先取旧址。伏尔加河畔斯塔夫罗波尔取[被淹没的三一主教座堂](https://sobory.ru/article/?object=43545)，莫洛加取 [GeoNames 历史聚落](https://www.geonames.org/11608651)。[巴拉甘斯克](https://sobory.ru/article/?object=39185)与[吉日加旧城](https://sobory.ru/article/?object=48562)只有注明近似位置的旧址线索，均隔离。

## 局部校验

[清洗脚本](../tools/world_map/clean_city_gazetteer.py) 核对原键完整分流、主键唯一、别名直达、坐标范围、近岸范围和地标引用。624 条原行的 ID、坐标及其他原字段均逐项相等。无重复主键和重复坐标。

[自然地球 1:10m 陆地](https://www.naturalearthdata.com/downloads/10m-physical-vectors/10m-land/)（公有领域）栅格化为 0.02° 位图。中心及周围八格全为海时校验失败。105 条在水陆混合网格，标记 `coastal_review=shoreline_grid_no_shift`。实际微调 0 条。此规则筛查远离陆地的误点，不测水深。需要重制位图时，安装 pyshp、Pillow，给重建命令追加 `--land-zip 本地路径/ne_10m_land.zip`。

基线 [protected-places.json](../data/world_map/historical/city_landscape_1900/protected-places.json) 包含 16 条模型引用、39 个 OSM 保护区和 32 个地标保护区。[吉萨独立分片](../data/local/giza_pyramids_1900.json) 另有金字塔模型。共核对 88 项，其中 5 项保留 `landscape:` 专用键。维多利亚总站保留原键 `raj_bombay_bombay_city` 并解析到 `reba:chandler:958`。未找到单列的 56 项地标清单，无法确认其口径。未运行 Rust 构建或游戏。

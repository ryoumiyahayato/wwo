# P77 全球跨城廊道，1900 年开局

基线为 `parts/76-city-gazetteer-cleanup` 的 `74533155`，其基线为 `main` 的 `37de34fa`。管线全程读取本地文件。数据位于 [corridors_1900](../data/world_map/corridors_1900/)。

## 结果

| 检查 | 结果 |
| --- | ---: |
| P76 城市主键，节点表与村簇表分别核对 | 1,662 / 1,662 |
| 正式市场主键 | 331 / 331 |
| 含水运的无向图中不可达市场 | 0 |
| 陆路折线段，含平滑后的折点及相邻直线段 | 134,236 |
| 与水域相交的陆路段 | 0 |
| 地理节点 / 廊道 / 出城接口 | 1,999 / 2,932 / 5,864 |
| 含海运段的廊道 | 152 |
| 城郊村簇 | 5,895 |
| 距原始城市坐标的球面距离 | 2.001022–7.999875 km |
| 两次独立构建，直接比较文件字节 | 4 / 4 一致 |

| 开局等级 | 廊道数 | 赋值规则 |
| --- | ---: | --- |
| 0 乡间土路或骡马道 | 1,236 | 其余陆路连接 |
| 1 碎石公路或官道 | 1,450 | 一端有正式市场或城市人口至少 50,000 |
| 2 单线铁路 | 135 | 有具名线路，开局运力低于 120 |
| 3 复线干线或运河航道 | 111 | 有具名铁路，开局运力至少 120。本批无运河等级推定 |

等级是开局参数。铁路来自 `named_rail.json` 的 245 条和 `international_rail.json` 的 1 条。运力用作干线等级代理，不能据此确认历史股道数。道路走向、分级、换运和村簇均为模型推算。

| 分段类型 | 段数 | 长度 km | 使用方式 |
| --- | ---: | ---: | --- |
| `land` | 30,103 | 406,997.912 | 仅此类可绘制陆路 |
| `sea` | 258 | 44,839.892 | QWG 水段触及 Natural Earth 海面，显式海运 |
| `ferry` | 27,011 | 8,534.067 | 河湖等水段，需要渡运。每次进出水域独立分段 |
| `shore_access` | 171 | 100.249 | QWG 判陆但粗网格判水的岸线衔接区，排除于陆路 |

水运段表示网络连接需求，不提供班次、运力或历史港口证据。不可达市场按包括换运的完整网络计算。全网有 1,869 条廊道含非陆路段。计入水运才可连通全球。

## 输入与主键

- 直接读 `data/historical_population_1900/gazetteer/cities.jsonl` 的 `city_key` 和原坐标。欧洲 981、亚洲 352、非洲 154、北美洲 143、南美洲 23、大洋洲 9。
- [market_ids_1900.txt](../tools/world_map/market_ids_1900.txt) 固定正式地图的 331 个市场。原始输入为 P66 的 `p66-8t-after-day90.bin`，开局 `british_isles_1900`。按 WWOB v2 读取 `local_markets` 的键并排序，只保留 ID。管线不需要存档。无行政地图的仓库审计表仅有 230 个市场，不能用它定义全集。
- 162 个 `place` 和 18 个 `hub` 先取 `map_identities.json`。未列出的 13 个枢纽取 `docs/market_graph_and_resource_audit.json` 对应的 `station_lon_lat`。151 个汇总市场按 `network_geometry.json` 的 `area_reference_points` 定位，标为 `area_reference`，不据此认定车站。交通数据位于 `data/alpha/historical_transport_network_1900/`。
- 265 个铁路端点使用线路自带坐标或 `gateway_positions.json`。按站名和所属实体归并。原始坐标保存在节点成员中。线路锚点取附近可通行格心。最大偏移 7.69 km。212 个格心有多条身份记录，其中 2 个格心各有两座城市。共址成员共享出城接口，各自保留主键、原坐标和村簇表。
- 复用本地 GMT 1′ 高程、Natural Earth 1:10m 湖泊与河流、P76 的 `ne10m_land.bits.gz` 和正式 `WWOWAT01` 水域几何。陆海判定以 QWG 为准，粗掩膜与湖泊栅格进一步限制可用陆路。结果受输入年代和分辨率限制。

## 几何与寻路

1. 按球面弦长取最小生成树和每个节点最近的两个邻点，去重后叠加具名铁路。候选端点间的直线不作为输出道路。
2. 在 0.02° 八邻域上用 Dijkstra 求最小成本。大窗口先取粗路径，再沿路径带回到原分辨率重算。东西步长随纬度缩放。相邻格中心高差和高程中心差分分别限制纵坡和地表坡度，陆地上限均为 30%。禁止对角抄过禁行格。
3. 陆格权重为 `1 + 18s + 170s² − 0.38v`。s 为坡度，v 等权合并局地凹度和邻近河道。步长乘两端平均权重，并对陆路按纵坡追加成本。水格权重 2.8，换岸加 65。遇到至少 1 km 的细水域时，对其中及附近 QWG 判水的粗陆格加 25 后再寻路。
4. 出城接口沿首尾步向外退让。目标半径为 `min(1.8, 0.38 + 0.0008√人口)` km，限于首步的 30%，遇水向锚点收回。接口是城内主干道可连接的预留点。未接入城内路网。折角在本格内切角平滑。恰在 QWG 子格分界的折点向所属格内偏移 0.00000001°，消除边界歧义。
5. 按掩膜格边、QWG 分页子格、岸线交点和水平边端点纬度分割。用奇偶规则判断每个区间。陆路端点在岸边最多回退 0.5 m。重新读回成品，逐点逐段复核 QWG、掩膜和坡度。再按实际分段和共址关系遍历全图。

## 村簇

优先按城市的 `source_parent_id` 取 `population_1900.jsonl.gz` 中最接近 1900 年的政区记录。缺少适用记录时，8 座取同 ID 的政体人口，416 座用最近的正式资源区县定位政体，再取 `countries_compact.json` 的人口。后者是空间估计，边境归属可能有误。每行保存 `admin_id` 和 `population_basis`。人口只用于权重，不可跨行加总。

目标数为 `floor(log10(人口)) − 2`，限制在 2–6。以原始城市为圆心筛选 2–8 km 内可用格心。按 HYDE 1900 耕地占比、河谷、坡度和固定 CRC32 扰动排序。城市按主键依次占点，禁止重用，城内各村簇间隔至少 1.5 km。无运行时随机数、组织或人物。存读档可按城市键取同一份静态表。本次没有运行游戏存读档测试。

## 只读接口

| 文件 | 读取规则 |
| --- | --- |
| `nodes.jsonl.gz` | `members[].id → node_id`。市场另有 `transport_node_id`。用 `exits[].edge_id` 查衔接点 |
| `corridors.jsonl.gz` | `edge_id` 标识廊道，`(edge_id, leg)` 唯一标识段。按 `leg` 递增连接 `from_id → to_id`。反向同时反转段序和坐标序 |
| `villages_deterministic.jsonl.gz` | `city_key` 唯一。按行内顺序读取 `lon_lat` 数组 |
| `manifest.json` | 输入版本、统计、坐标约定和文件名 |

`lon_lat` 为 WGS84 十进制度，经度在前。廊道两端为 `corridor_from`、`corridor_to`。段间换运键使用 `transfer/` 前缀。`corridor_grade_1900` 在各段保持一致，非陆段的 `grade_1900` 为空。禁止把相邻陆段越过中间水段直接连线。

具名铁路复用正式边 ID，例如 `rail_paris_lille`。其余 `p77/` 键为新增地理边，不能直接当作已运营线路。可由 `formal_freight` 的起止站和预约路径反查对应边。断流由运输预约及 P75 的 `detention.rs` 处理，P77 不存实时流量或断流状态。基线未包含 P75 的该模块。本次没有改动 Rust、可执行文件或存档格式。

## 离线复现

本机使用 Python 3.12.14、NumPy 2.5.4、SciPy 1.18.1、Rasterio 1.5.2、pyshp 3.1.7、zstandard 0.25.0。复现时固定依赖、压缩库和资源版本。外部输入沿用 WWO 本机资源，不随本分支重复提交。

```powershell
$env:PYTHONPATH = 'D:/programs/WWO/offline-map-sources/python-libs'
$python = "$HOME/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/python.exe"
& $python tools/world_map/build_road_corridors.py `
  --sources D:/programs/WWO/offline-map-sources `
  --water D:/programs/WWO/p70-data/worldcrs84quad-15s-v2-hydrology/water-geometry.qwg
```

`--sources` 下需要 `natural-terrain/gmt-1m-nju.grd`、`native-globe/us10-lakes.zip` 和 `native-globe/us10-rivers_lake_centerlines.zip`。可用 `--output` 指向另一目录。每次运行使用独立临时目录。gzip 不写文件名，时间固定为 0。JSON 按键排序，使用 UTF-8 和 LF。仓库仅为此目录固定清单换行和压缩文件的二进制检出。

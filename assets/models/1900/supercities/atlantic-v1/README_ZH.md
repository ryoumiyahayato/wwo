# WWO 1900 超级都会多点地标集群包

## 第 4 批：美德英工业港都

本包包含纽约、芝加哥、汉堡、利物浦各 4 件独立地标，共 16 个 GLB。资产由 Python 程序生成，在 **Blender 4.3.2 无头模式**中建立真实网格并导出 glTF 2.0 二进制文件；预览使用导出后的 GLB 重新导入 Blender 渲染。

这些资产是面向历史沙盘地图的低面、风格化建筑符号。它们保留各城市主要的天际线、桥塔、铜绿塔冠、砖仓和港口结构特征，同时压缩建筑数量与细节。模型单位为 **stylized game units（风格化游戏单位）**，不是测绘米制；经纬度是用户指定的地图放置锚点，不表示模型中的所有建筑均经过原址测绘。

## 完整清单与放置坐标

以下数据与 `source/asset_catalog.py` 保持一致。`lat` 为纬度、`lon` 为经度；负经度代表西经。用户指定的数值原样保留，没有重新地理编码或自动移动锚点。

| 城市 | GLB 文件 | 主要内容 | lat | lon |
|---|---|---|---:|---:|
| 纽约 | `nyc_lower_manhattan.glb` | 曼哈顿早期砖石摩天楼群 | 40.7105 | -74.0085 |
| 纽约 | `nyc_brooklyn_bridge.glb` | 双尖拱石桥塔、桥面与钢索跨度 | 40.7061 | -73.9969 |
| 纽约 | `nyc_liberty_ellis.glb` | 自由女神、火炬、七冠芒与 Fort Wood 星形石堡 | 40.6892 | -74.0445 |
| 纽约 | `nyc_hudson_piers.glb` | 哈德逊河突堤、砖仓与轮船 | 40.7280 | -74.0120 |
| 芝加哥 | `chicago_loop_towers.glb` | 芝加哥学派商厦群与高架铁路 | 41.8818 | -87.6298 |
| 芝加哥 | `chicago_water_tower.glb` | 城堡式水塔与窄幅密歇根大道 | 41.8972 | -87.6244 |
| 芝加哥 | `chicago_union_stockyards.glb` | 砖石肉联厂、烟囱与编组棚 | 41.8180 | -87.6550 |
| 芝加哥 | `chicago_lake_port.glb` | 大湖谷物港、提升塔与吊机 | 41.8895 | -87.6140 |
| 汉堡 | `hamburg_rathaus.glb` | 双翼市政厅、铜绿坡顶与中央尖塔 | 53.5504 | 9.9924 |
| 汉堡 | `hamburg_speicherstadt.glb` | 深红砖尖山墙货仓、吊货梁与空水道 | 53.5438 | 9.9918 |
| 汉堡 | `hamburg_st_michael.glb` | 圣米迦勒教堂、钟面与巴洛克铜绿塔冠 | 53.5484 | 9.9788 |
| 汉堡 | `hamburg_blohm_voss.glb` | 工业桁架、开放船坞与未完工船体 | 53.5405 | 9.9610 |
| 利物浦 | `liverpool_pier_head.glb` | 古典穹顶与柱廊港务群意象 | 53.4055 | -2.9958 |
| 利物浦 | `liverpool_albert_dock.glb` | 围合红砖货仓与铸铁柱廊 | 53.4000 | -2.9920 |
| 利物浦 | `liverpool_st_george.glb` | 圣乔治大厅柱廊与莱姆街拱顶车站 | 53.4084 | -2.9802 |
| 利物浦 | `liverpool_mersey_yards.glb` | 默西河工业船厂、起重设备与煤运码头 | 53.4210 | -3.0010 |

每件的最终三角面数、包围盒、顶点数、文件字节数及 SHA-256 以 `manifest.json` 和 `validation_report.json` 为准。

## 统一几何与材质约定

| 项目 | 约定 |
|---|---|
| 文件格式 | glTF 2.0 / GLB，全部数据内嵌 |
| 网格与绘制单元 | 每件 1 mesh、1 primitive、1 material、1 mesh node |
| 三角面预算 | 每件 350–650 tris，使用真实建筑与结构细节分配预算 |
| 坐标系 | 右手坐标系，Y-up，正面朝 +Z |
| 水平原点 | 水平包围盒中心为 `(X,Z)=(0,0)` |
| 地面接口 | 暗色裙边顶面 `Y=0`，封闭至 `Y=-0.35` |
| 裙边外扩 | 紧贴各建筑外墙、星形石堡或码头轮廓，外扩不超过 0.25 单位 |
| 着色 | 平坦法线；标准 `COLOR_0` 顶点色，无平滑着色依赖 |
| 顶点色空间 | `COLOR_0` 使用线性 RGB；生成脚本中的美术 sRGB 色值在导出前转换 |
| PBR | `metallicFactor=0`，`roughnessFactor=0.94`，不发光、不透明 |
| 贴图 | 无外部贴图，也无内嵌图片或纹理资源 |
| 其他运行资源 | 无骨骼、动画、相机或灯光 |

色板采用烟熏红砖、深灰石材、低饱和铜绿、锈黑钢和暗青灰屋面。铜绿与钢铁通过低饱和顶点色区分，本包的材质金属度统一为 0，以维持粗糙、压暗的微缩沙盘表现。

地基由各个建筑或码头轮廓分别生成，不用一块覆盖整个资产的亮色方形托盘。仓库之间的水道、船坞内部及建筑群之间的空隙保留为空间；预览中的灰色背景不属于模型。星形石堡是自由女神地标自身的建筑组成，其裙边沿星形轮廓闭合。

按标准 glTF 方式读取顶点色即可；自定义着色器应保持 `COLOR_0` 的线性 RGB 语义，避免重复执行 sRGB 到线性的转换。

## 年代与表达边界

### 利物浦码头顶

用户要求的“码头顶古典穹顶港务大楼群”存在年代取舍：通常与该位置关联的 Port of Liverpool Building 是 **1907 年**建筑。本包采用 **1900 年以前旧海关建筑的穹顶与柱廊语汇重新组合**，保留用户给定的 Pier Head 锚点 `53.4055, -2.9958`。

因此，`liverpool_pier_head.glb` 是用于沙盘地图识别的古典港务群符号，**不是旧海关大楼在原址的精确复原，也不是 1907 年港务大楼的模型**。它也没有采用皇家利物浦大厦或 Cunard 大楼的标志性造型。

与这一取舍直接相关的资料：

- [Historic England：Port of Liverpool Building，条目 1068223](https://historicengland.org.uk/listing/the-list/list-entry/1068223/)：用于核对港务大楼的 1907 年年代。
- [Project Gutenberg：19 世纪图文原著](https://www.gutenberg.org/cache/epub/34867/pg34867-images.html)中的 **“CANNING DOCK AND CUSTOM-HOUSE”** 一节：用于参考当时海关大楼的穹顶及古典建筑语汇。

### 自由女神文件名

`nyc_liberty_ellis.glb` 按用户要求保留原文件名中的 `ellis`。实际内容是指定的自由女神像与 Fort Wood 星形石堡，没有额外虚构或拼入另一座 Ellis Island 岛屿模型。

其余建筑群同样经过微缩化与布局压缩；本包不声称对所有历史建筑作逐栋、逐窗或地籍级还原。

## 交付结构

| 路径 | 内容 |
|---|---|
| `glb/` | 16 个独立 GLB |
| `renders/` | 16 张从最终 GLB 重导入得到的独立预览 |
| `source/` | 几何构建、Blender 导出与渲染、GLB 回读及打包所需 Python 源码 |
| `manifest.json` | 资产清单、精确锚点、包围盒、面数、字节数与 SHA-256 |
| `geometry_contract.json` | 源几何与窄裙边契约检查记录 |
| `foundation_report.json` | 对全部裙边直接从 GLB 二进制回读的轮廓、闭合性、外扩、顶底高度与颜色检查 |
| `validation_report.json` | 可机器读取的 GLB 二进制回读结果 |
| `validation_report.txt` | 可直接阅读的验证摘要与逐件结果 |
| `preview_supercities_atlantic.png` | 深灰底色、45° 视角的 4×4 接触表 |
| `checksums.sha256` | 包内交付文件的 SHA-256 清单 |
| `README_ZH.md` | 本说明 |

整包另附 `wwo-1900-supercities-atlantic-v1.zip.sha256`，用于检查 ZIP 下载文件本身。ZIP 自身的 SHA-256 文件放在压缩包外，不将它放入同一个 ZIP，避免产生循环哈希依赖。

## 预览的阅读方式

接触表使用深灰工作室背景，正交相机的方位角与俯角均为 45°。每一格独立居中和取景，以便看清跨度很大的桥梁与细长的钟塔，**格与格之间不是等比例展示**。需要进行尺寸比较时，请读取 `manifest.json` 中的包围盒数据。

预览的灰色接触地面、照明和相机只存在于渲染场景，均不在 GLB 内。预览显示的是导出的 GLB 材质与几何，没有在重导入后替换模型颜色。

## 复现构建

在解压后的包根目录运行，确保 `blender` 和 `python3` 已加入命令路径。生成步骤使用 Blender 4.3.2；接触表与打包步骤还需要 Python 的 Pillow 库。

```bash
blender -b -t 8 --python source/build_blender.py -- --output rebuilt --size 1000 --samples 64
python3 source/package_release.py --build rebuilt --source source --output ./release
```

第一条命令构建并导出 16 件资产，再将 GLB 重新导入并渲染。第二条命令整理 manifest、验证报告、接触表和校验清单，并生成可交付压缩包。

独立检查已解压的交付包，在其根目录运行：

```bash
python3 source/verify_glb.py .
python3 source/verify_foundations.py .
```

该复核脚本使用 Python 标准库直接解析 GLB 二进制，不依赖 Blender，也不直接相信建模函数报告的面数。它核对资产集合、网格/primitive/材质数量、索引、有限坐标、三角面数、零面积退化面、平坦法线、顶点色、地面接口、中心和材质属性，并将实际字节、包围盒、面数及坐标与 manifest 对照。执行会更新本目录的验证报告。

交付版的几何检查以随包报告的 `PASS` 为依据；退化面的判定阈值及浮点容差记录在 JSON 报告内。此验证覆盖文件和几何契约，未在 WWO 游戏进程中进行运行、相机缩放或地图 LOD 验证。实际的缩放倍率、地形贴合与可见距离由游戏侧根据场景确定。

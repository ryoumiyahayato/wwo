# WWO 1900 · 超级都会多点地标集群包

## 第 1 批：西欧核心（伦敦、巴黎、柏林、维也纳）

版本：`wwo-1900-supercities-west-europe-v1`。本包为原创程序化微缩建筑，使用 Python 建模、Blender 4.3.2 无头构建与回读渲染。四城各 4 件，共 16 个独立 GLB；全部模型采用真实建筑体量、开放院落或地标间隙，没有统一城市托盘、草坪板或河面板。

## 文件

- `models/`：16 个独立 `.glb`，保留需求中的全部文件名。
- `manifest.json`：逐件名称、精确输入坐标、Y-up 包围盒、三角面数、字节数及 SHA-256。
- `preview_supercities_west_europe.png`：4096 × 4352 高清 45° 接触表。每城一行，每件单独适配画幅。
- `src/`：完整 Python 源码，包括公共几何、四城模型、Blender 构建、GLB 读写、校验、渲染、拼图和打包脚本。
- `reports/validation.json`：对交付 GLB 二进制缓冲区独立回读后的逐项校验结果。
- `reports/blender_readback.json`：标准 Blender glTF 导入器的第二次回读结果。
- `reports/foundations.json`：逐个石基的实际墙体轮廓、裙边轮廓及三角形区间。
- `reports/actual_contact_audit.json`：对石基与实际建筑接地三角形的独立距离抽样复核。
- `reports/` 内同时包含构建、校验和渲染日志。
- `SHA256SUMS.txt`：包内每个交付文件的 SHA-256。
- 整包 `.zip.sha256` 另附在 ZIP 外，校验最终压缩包本身；ZIP 无法在内部包含自己的最终哈希。

## 技术契约

| 项目 | 约定 |
|---|---|
| 坐标 | 右手坐标系，`+Y` 向上，局部正面 `+Z` |
| 水平原点 | XZ 包围盒中心 `(0,0)`；不是建筑入口坐标 |
| 落地平面 | `Y=0` |
| 石基 | 顶面 `Y=0`，封闭至 `Y=-0.35`；按独立建筑或柱脚轮廓制作 |
| 外扩上限 | 不超过墙体轮廓 `0.25` 游戏单位；普通矩形角部外扩约 `0.141421` |
| 单件预算 | 350–650 tris；本批实际为 514–640 tris |
| 全包几何 | 16 件，共 9,162 tris |
| 结构 | 每个文件 1 node、1 mesh、1 primitive、1 material |
| 顶点属性 | `POSITION`、`NORMAL`、标准 `COLOR_0` |
| 法线 | 每个三角形使用一致的平面法线，无平滑插值圆化 |
| 顶点色 | `COLOR_0` 为线性光 `FLOAT VEC4`，Alpha 恒为 1 |
| 材质 | `baseColorFactor=[1,1,1,1]`，乘顶点色；Metallic=0、Roughness=0.92、OPAQUE |
| 纹理与扩展 | 无内嵌纹理、无外部纹理、无外部缓冲区、无压缩或材质扩展依赖 |
| 几何层次 | 主楼、翼楼、塔体、屋顶、穹顶、鼓座、柱廊、桥梁或吊机均使用三维几何 |

`baseColorFactor` 的白色是顶点色乘法的单位因子，模型可见颜色来自 `COLOR_0`。调色使用灰蓝板岩、做旧砂岩、暗红砖、氧化铜绿、深灰铸铁和压暗赭黄；没有白色或发光黄色建筑面。所有色板通道的 sRGB 最大值不超过 0.555。

## 放入 WWO

1. 读取 `manifest.json` 的 `file`、`lat` 和 `lon`。经纬度原样保存用户给定的锚点；西经为负数。
2. 把 GLB 的局部 `Y=0` 放在该锚点的地形表面，石基自然向下进入地形 `0.35` 单位。组内街隙、宫廷院落、铁塔支脚间隙及桥下继续显示游戏自身地形。
3. 按项目的球面切平面约定映射本地 `+Y`，再设置本地朝向。`+Z` 表示建筑主立面，不自动代表地理正北。
4. 渲染时将 `COLOR_0` 乘入材质底色。顶点色缓冲区已是线性光数据，不要再执行一次 sRGB 转线性，否则会过暗。
5. 尺寸单位是风格化游戏单位，不是实测米。每件保留自己的宽、高、深，使用 `bbox` 计算投影、选择碰撞或缩放。接触表逐件适配画幅，并非统一比例尺地图。

这些子地标是压缩后的识别性建筑组合；同一 GLB 中的宫殿、教堂、车站或城楼之间的距离，不代表现实中的精确街区距离。

## 16 件目录

| 文件 | tris | lat | lon |
|---|---:|---:|---:|
| `london_westminster.glb` | 563 | 51.4995 | -0.1248 |
| `london_st_pauls.glb` | 634 | 51.5138 | -0.0984 |
| `london_tower_bridge.glb` | 585 | 51.5055 | -0.0754 |
| `london_docklands.glb` | 640 | 51.5060 | -0.0250 |
| `paris_eiffel.glb` | 606 | 48.8584 | 2.2945 |
| `paris_louvre_notre_dame.glb` | 598 | 48.8566 | 2.3450 |
| `paris_arc_triomphe.glb` | 558 | 48.8738 | 2.2950 |
| `paris_opera_gare.glb` | 552 | 48.8720 | 2.3316 |
| `berlin_reichstag_gate.glb` | 616 | 52.5175 | 13.3770 |
| `berlin_dom_palace.glb` | 538 | 52.5180 | 13.4015 |
| `berlin_siegessaule.glb` | 578 | 52.5145 | 13.3501 |
| `berlin_rail_works.glb` | 562 | 52.5035 | 13.3818 |
| `vienna_hofburg.glb` | 528 | 48.2065 | 16.3653 |
| `vienna_stephansdom.glb` | 514 | 48.2085 | 16.3731 |
| `vienna_parliament_rathaus.glb` | 536 | 48.2095 | 16.3580 |
| `vienna_schonbrunn.glb` | 554 | 48.1845 | 16.3122 |

## 历史造型说明

制作遵循用户指定的外观和定位，同时明确记录以下年代差异：

- **埃菲尔铁塔**采用用户要求的压暗暖黄棕／赭黄色艺术方案。严格的 1900 历史涂装是 1899 年启用的五级黄色渐变；正式称为 yellow-brown 的方案始于 1907 年。本模型不包含现代高长天线。[埃菲尔铁塔官方颜色史](https://www.toureiffel.paris/en/the-monument/painting-eiffel-tower)
- **柏林国会大厦**使用 1894 年 Paul Wallot 原始高耸穹顶轮廓与四角楼，没有使用现代 Foster 玻璃穹顶。[德国联邦议院建筑史](https://www.bundestag.de/besuche/architektur/reichstag/geschichte/geschichte-198850)
- **柏林大教堂**按用户点名的完整穹顶群制作；该建筑于 1905 年 2 月 27 日落成，因此属于本包明确保留的“1900 年代”造型例外。[柏林大教堂官方建筑史](https://www.berlinerdom.de/en/visiting/about-the-cathedral/construction-history-up-to-1905/)
- **胜利纪念柱**原样保留用户给定坐标。1900 年它位于 Königsplatz，1938–1939 年才迁至 Großer Stern；本模型仍使用较早的三段柱身概括，不加入后来增建的第四段或隧道入口。[柏林市官方迁建说明](https://www.berlin.de/kunst-und-kultur-mitte/geschichte/erinnerungskultur/gedenktafel-datenbank/id-1133_umsetzung-siegessaeule.pdf)

卢浮宫未加入现代玻璃金字塔。地标识别轮廓服从微缩游戏的三角面预算，没有复制现代玻璃幕墙或高亮灯光效果。

## 重建与复核

在解压目录执行以下命令。建模、导出与渲染使用 Blender 自带 Python；独立校验只用 Python 标准库；接触表拼图另外需要 Pillow。

```bash
blender -b -t 8 --python src/build.py -- --output .
python3 src/validate.py --root .
python3 src/contact_audit.py --root .
blender -b -t 8 --python src/render.py -- --root . --size 1024 --samples 32
python3 src/compose.py --root .
python3 src/package.py --root . --destination ..
```

`render.py` 默认使用 Cycles CPU 渲染，也支持在具备兼容图形后端的机器上用 `--engine BLENDER_EEVEE_NEXT`。图形驱动和 Blender 版本可能改变预览像素；模型几何、材质和校验标准由源码固定。需要原样重新打包日志时，可将各命令标准输出重定向到相应的 `reports/*.log`。

Blender glTF 导入器可能给带有显式自定义法线的面标记“平滑”；回读检查比较的是实际角点法线与面法线，不用该界面标记判断效果。交付文件中的三角形法线是平坦的。

接触表由实际交付 GLB 通过标准导入器重新渲染。深灰地面、摄影灯和相机只存在于预览场景，不在任何 GLB 中。最终实机亮度仍由 WWO 的光照、曝光和顶点色管线决定；本包提供的证据是 Blender 回读、几何校验和深灰场景预览。

## 校验范围

独立回读逐件核验 GLB 头、缓冲区、索引、属性长度、三角形面积、法线长度与绕序、平坦法线、颜色范围、节点变换、纹理数量、精确锚点、包围盒和 SHA-256。每个石基额外核验闭合边、正体积、上下表面高度，以及实际解码顶点对墙体轮廓的最大外扩。

接地复核使用实际建筑 `Y=0` 三角形，而不是只相信声明的矩形边界；报告明确记录边界采样步长。打包完成后，再次回读 ZIP 内全部条目，核验 CRC 和每个成员的 SHA-256。

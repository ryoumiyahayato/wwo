# WWO 1900 · 超级都会多点地标集群包

## 第 3 批：东亚核心 v1

本包由 Python 程序生成原创微缩几何，使用 Blender 4.3.2 无头模式导出 GLB，并将导出的文件重新导入 Blender 后渲染。北京、上海、东京、广州各 4 件，共 16 件可独立定位的地标。

## 文件与规格

- `models/`：16 个独立 GLB，文件名严格对应任务清单。
- `manifest.json`：用户原始经纬度、实际 GLB 包围盒、尺寸、面数、字节数、SHA-256、材质与顶点色统计。
- `preview_supercities_east_asia.png`：深灰底色 4×4 接触表；正交视图、俯角 45°、从正面向右方位角 45°。
- `source/`：四城建模源码、共用几何库、Blender 导出/回读/渲染脚本、独立 GLB 校验器、接触表及打包脚本、四城历史参考说明。
- `reports/`：二进制回读验证、Blender 回读验证、源几何石基清单。
- `logs/`：成功的 Blender 导出与回读渲染日志。
- `SHA256SUMS.txt`：包内所有交付文件的逐文件校验值。整包的 `.zip.sha256` 单独提供，避免自引用。

坐标为 Y-up 右手系，前方 +Z；每件 XZ 包围盒中心都置于 (0,0)。地面 Y=0，暗色石基顶面 Y=0、封闭到底部 Y=-0.35。尺寸是艺术化游戏单位，不宣称测绘比例。节点无额外旋转、缩放或负行列式变换。

每件严格为 1 mesh / 1 primitive / 1 material，使用平坦法线和 glTF 标准线性 RGB `COLOR_0`。粗糙度 1、金属度 0、不发光、不透明；没有图像、贴图、UV 依赖、外链材质、骨骼或动画。

## 验证结果

16 / 16 通过。共 **9,103 tris**，每件 **398–650 tris**，退化面 **0**。16 个 GLB 合计 **1,057,592 字节**。

89 段石基逐段核验：全部闭合、绕序一致、顶部/底部位置正确，并在导出 GLB 中匹配到全部基础三角形。最大保守水平外扩距离 **0.183847763**，小于 0.25；该值对矩形角点使用对角线距离计算，而不是只检查单边外扩。

独立校验直接读取 GLB 的 JSON/BIN 块和实际索引三角形，核验退化面积、法线、顶点色及源几何对应关系。随后另用 Blender 回读全部 GLB 并检查面数、最小三角形面积、单网格、单材质与颜色属性。预览直接来自这些导出文件。

配色采用压暗、低饱和度色系；源 sRGB 任一通道最大值为 0.55。导出前进行 sRGB → 线性 RGB 转换，避免将显示色值误当线性顶点色导致实机偏亮。

## 资产清单

| 城市 | 文件 | 纬度 | 经度 | tris |
|---|---|---:|---:|---:|
| 北京 | `beijing_forbidden_city.glb` | 39.9163 | 116.3972 | 650 |
| 北京 | `beijing_qianmen_wall.glb` | 39.8990 | 116.3978 | 596 |
| 北京 | `beijing_temple_heaven.glb` | 39.8822 | 116.4066 | 626 |
| 北京 | `beijing_bell_drum_legation.glb` | 39.9403 | 116.3958 | 398 |
| 上海 | `shanghai_bund_customs.glb` | 31.2385 | 121.4905 | 609 |
| 上海 | `shanghai_old_walled_city.glb` | 31.2272 | 121.4922 | 600 |
| 上海 | `shanghai_jiangnan_arsenal.glb` | 31.2005 | 121.4885 | 554 |
| 上海 | `shanghai_hongkou_docks.glb` | 31.2460 | 121.4945 | 600 |
| 东京 | `tokyo_imperial_palace.glb` | 35.6852 | 139.7528 | 448 |
| 东京 | `tokyo_marunouchi_brick.glb` | 35.6780 | 139.7610 | 498 |
| 东京 | `tokyo_asakusa_pagoda.glb` | 35.7148 | 139.7967 | 592 |
| 东京 | `tokyo_shinbashi_port.glb` | 35.6660 | 139.7585 | 621 |
| 广州 | `guangzhou_zhenhai_wall.glb` | 23.1408 | 113.2650 | 551 |
| 广州 | `guangzhou_shamian_bund.glb` | 23.1088 | 113.2435 | 622 |
| 广州 | `guangzhou_sacred_heart.glb` | 23.1155 | 113.2588 | 610 |
| 广州 | `guangzhou_whampoa_docks.glb` | 23.0950 | 113.4100 | 528 |

## 造型与落位约定

每个子地标由数个有实际建筑含义的体量组合而成，并单独放置石基。院落、街道和水面留给游戏地形；本包没有共用方形底盘、大片空白平板或预制水面。长条城墙、堤岸、栈桥，以及天坛三层圆台是建筑本体，均不作为填满空隙的展示托盘。

接触表中的灰色承影地面只存在于预览场景，未导出到任何 GLB。脚线的标准下埋深度为 0.35；江南制造局的小蒸汽船船底下探至 Y=-0.16，属于船体吃水部分，不是基座。

各 GLB 的经纬度逐位保留用户给定数值；这些数值作为多点落位锚点，不进行未经请求的测绘校正。单件内部体量间距经过微缩压缩，不能按真实城市建筑间距使用。北京四件共同表达中轴与城墙关系，不能替代一张完整老北京城垣地图。

## 年代与参考

这些模型为 1900 历史沙盘的低面风格化重构，重点是可读轮廓、建筑类型与多点配置，不是文物测绘复原。四城原始参考链接与形制说明见 `source/*_notes.json`。

**已明确保留的一项年代例外：** 用户指定外白渡桥采用钢桁架。本包按该造型制作，但上海市档案馆记载钢桥于 1907 年底竣工，1900 年对应的是 1873 年建成的木制花园桥。`shanghai_hongkou_docks.glb` 的清单中显式记录这个例外，不将钢桥标为 1900 年既有建筑。

参考：[上海市档案馆：上海人的“外婆桥”——外白渡桥](https://www.shda.gov.cn/archives/gdxw/202601/t20260120_76430.html)。

外滩海关采用 1893 年红砖楼和带垛口钟塔轮廓，参考 [静安区图书馆：上海的海关建筑](https://www.shjinganlib.net/JaImpressionHistoryContent.aspx?ColumnNameEn=CUSTOMSLIBRARY&id=138)。东京砖楼采用明治丸之内类型；浅草寺以战前本堂、五重塔为设计背景；新桥站房采用 1872 年终点站类型。广州黄埔以低矮税馆、货栈与港口吊机表达港口。

正阳门组表达 1900 年火灾前的城楼—箭楼—瓮城关系。现存两塔包含 1906 年重建，其比例未被当成 1900 年的实测值；详见 [北京市文物局：正阳门的重建](https://wwj.beijing.gov.cn/bjww/362760/362770/623147/index.html)。

## 从源码重建

依赖：Blender 4.3 或更高版本（含内置 glTF 2 导出器）；普通 Python 3 安装 `numpy` 和 `Pillow`。Blender 建模与渲染脚本只使用 Blender 自带模块和本包源码。接触表使用系统中文字体，可通过 `--font` 指定字体文件。

在包根目录依次执行：

```bash
blender -b -t 8 --python source/build_supercities_east_asia.py -- --output . --export
blender -b -t 8 --python source/build_supercities_east_asia.py -- --output . --render --samples 64
python source/validate_glbs.py --root .
python source/make_contact_sheet.py --output .
python source/package_assets.py --output . --deliver ../deliverables
```

渲染使用 CPU Cycles，默认不依赖 OpenImageDenoise。16 件按顺序处理，不并发启动 Blender。最后的打包程序检查 ZIP CRC，并逐个比对 ZIP 内字节与原文件；完成后计算整包 SHA-256。

跨 Blender 版本可能产生不同的导出顶点顺序或 PNG 字节，重建后应使用重新生成的 manifest 与 SHA-256。交付包的验收以包内实际文件和校验记录为准。

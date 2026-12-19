# WWO 1900 全球通用组件包 v1

14 个 GLB 分为 4 个村落、6 个 P74 据点、4 个交通载体。文件名见 `manifest.json`。本包不改动游戏加载逻辑。

## 放置

- 右手系，+Y 向上，+Z 向前。模型原点位于完整几何包围盒的 XZ 中心。采用游戏比例。
- 村落和据点的独立石基从 Y = −0.35 延伸到地面 Y = 0。石基属于同一网格。
- 列车轮缘最低点和船体水线均为 Y = 0。移动和转向作用于唯一根节点。
- 白色基材乘以线性浮点 `COLOR_0`。粗糙度 0.94，金属度 0，无自发光。无纹理和外部依赖。
- 接触表按单件取景，方位角和俯角均为 45°。地面、相机与灯光只用于预览。

## 复建

使用 Blender 4.3.2、Python 3.11 或以上版本及 Pillow。Windows 使用 Georgia、Consolas 和微软雅黑。其他系统可用环境变量 `WWO_FONT_DIR` 指向包含 DejaVuSerif.ttf、DejaVuSansMono.ttf、NotoSansCJK-Bold.ttc 的目录。

在含有此文件的目录执行以下命令。

```powershell
blender -b --factory-startup --python-exit-code 1 -P source/build.py -- --size 1280 --samples 16
python -B source/package_release.py
```

第一步建立 Blender 网格，按三角面顺序写入 GLB。每次回读前清空场景，再用 Blender glTF 导入器和 Cycles 渲染。临时单图和回读记录存放在同级的“当前目录名-renders”目录。

第二步读取 GLB 二进制数据，核对面数、颜色、法线、坐标和石基，写入 `validation_report.json`，排版接触表，并在上级目录生成 `wwo-1900-world-kit-v1.zip` 和 `wwo-1900-world-kit-v1.zip.sha256`。校验文件对应最终 ZIP 的完整字节。

几何工具、GLB 写入和渲染代码沿用 WWO 1900 西欧超级都会包。色板复用西欧、大西洋、东亚和东地中海四组超级都会资产。14 件组合造型由 `source/models.py` 定义。

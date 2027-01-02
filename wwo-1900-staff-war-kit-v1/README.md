# WWO 1900 参谋部沙盘军事与战场小件包 v1

六件均为静态刚体。兵牌用交叉纹、马首和辐轮区分兵种。前缘三角指向 +Z。兵牌正面铭牌上双竖线表示师，单竖线表示旅。这是本套沙盘的图例。

## 放置与渲染

- 右手系，+Y 向上，+Z 向前。原点位于 XZ 包围盒中心，按游戏比例制作。
- 兵牌和战场遗址的底面位于 Y = 0。堑壕和海防炮台的闭合基座从 Y = −0.35 延伸至 Y = 0。放置时将 Y = 0 对齐地表。
- site_battle_ruins 对应 P74 战场遗留层。游戏内的生成与消退由宿主决定。
- 单节点、单网格、单图元、单材质。无需外部资源、贴图、骨骼或动画。移动与旋转作用于根节点。
- 白色基材乘以线性浮点 COLOR_0。RGB 由 sRGB 色板按标准传递函数转换，第四分量恒为 1。粗糙度 0.94，金属度 0，无自发光。硬边使用平坦法线。
- 接触表从导出的六个 GLB 分别回读。正交相机方位角和俯角均为 45°。逐件取景，图中尺寸不可直接比较。预览地面、相机与灯光仅用于渲染。
- manifest.json 记录清单、坐标和包围盒。validation_report.json 记录逐件几何检查和 Blender 导入结果。封闭性检查针对两座下沉基座，模型包含同一网格内的独立构件和表面装饰。

## 从源文件复建

使用 Blender 4.3.2、Python 3.10 或更高版本和 Pillow。接触表默认使用 Windows 的 Georgia、Consolas、微软雅黑粗体。也可将 WWO_FONT_DIR 指向含 DejaVuSerif.ttf、DejaVuSansMono.ttf 和 NotoSansCJK-Bold.ttc 的目录。

解压到单独目录，在本文件所在目录运行以下命令。第二步会重写上级目录中的同名压缩包与校验文件。

```powershell
blender -b --factory-startup --python-exit-code 1 -P source/build.py -- --size 1536 --samples 18
python -B source/package_release.py
```

第一步在 Blender 中构造网格，写入 GLB，再逐件清空场景、导入并用 Cycles 渲染。单图和本轮导入记录写到同级目录，目录名为当前文件夹名加上 -renders。第二步读取最终 GLB 的二进制数据，校验几何，合成接触表并打包。ZIP 的 SHA-256 文件保存在 ZIP 旁边。

六件造型定义在 source/models.py。几何工具、二进制读写、渲染和校验代码基于 WWO 1900 全球通用组件包 v1 调整。

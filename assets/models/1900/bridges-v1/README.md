# WWO 1900 桥梁组件 v1

按等级 0 至 3 排列。右手系，+Y 向上，+Z 顺跨，XZ 包围盒中心为零。Z 轴范围为 −6 至 6。沿 Z 缩放 span_meters / 12，按正北顺时针 bearing_deg 定向。桥墩底部 Y = −0.5。各件桥面或轨面高度见 manifest.json 的 deck_y。横向和竖向按场景比例设置。模型单位不直接等于米。

使用 World Kit 的几何、GLB 写入、回读和 Cycles 预览代码。桥型由 source/models.py 定义。Blender 4.3.2 无头运行。打包需要 Python、Pillow、微软雅黑、Georgia 和 Consolas。

~~~powershell
blender -b --factory-startup --python-exit-code 1 -P source/build.py -- --size 1600 --samples 20
python -B source/package_release.py
~~~

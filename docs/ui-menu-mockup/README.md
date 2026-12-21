# 界面主题与预览

Build 728 已接入 A、B 两套主题和加载动画。查看[双主题实机截图与缩放复测](runtime/README.md)和[实机界面逐文件清单](runtime-inventory.md)。C 保留为静态方案。

## 初版静态预览

![A 与 B 主菜单徽标对比](AB-menu.png)

| 方案 | 主菜单徽标 | 界面处理 |
| --- | --- | --- |
| [A · 总参谋部](A-staff.png) | 炭黑版画机车、象牙白烟雾与哑光黄铜细线，隔条压住车轮 | 炭黑铸铁、直角黄铜细线、象牙金选中态 |
| [B · 维多利亚](B-walnut.png) | [02 条约火漆原印局部修补](B-wax.png)，隔条遮住下缘 | 深胡桃木、黄铜浮雕框、暗铜红选中态 |
| [C · 皇家珐琅](C-enamel.png) | 保留初稿完整火漆，供比较 | 深蓝珐琅、鎏金切角、酒红高亮 |

每张图为 2640 × 1590 像素。左上主菜单，右上设置，左下国家目录，右下丹麦开局的状态牌、政务簿与罗盘。← 返回上一级，× 关闭面板。右上钟表沿用实机原图。

火漆、骑士和机车均以本次提供的素材为基础。内置 imagegen 生成三种框面、机车版画和火漆补片。B 撤下平面字形，恢复原图金箔压印。仅在下方 W 的内侧缺口与两处底脚衬线使用补片。中文和控件以实机截图为底排版。

[加载框动画](loading-dialog.gif) · [全屏加载动画](loading-full.gif)

按提供的加载框参考排版，左侧沿用彩色机车。全屏页采用现有圣拉扎尔车站油画。右下沙漏流沙 1.36 秒，再用 0.72 秒翻转 180°。进度条循环扫光。两份 GIF 均为 25 FPS，仅供预览。

<details>
<summary>框面、机车和火漆的生成提示词</summary>

**框面共用提示词**

Create one beautiful production-quality ORIGINAL blank ornamental UI panel texture for a historical grand-strategy game set in 1900. This is a graphic design component, straight-on flat orthographic view, vertical portrait 2:3 ratio. A single tall rectangular panel tightly fills the ENTIRE image edge to edge. Its outer perimeter is flush with all four edges. Outer corners square, very fine raised molding around all four sides, visually balanced 1900 detailing. Fully opaque, deliberately dark quiet central material suitable for laying out legible ivory typography and controls later. All ornament confined to a very narrow border and the extreme corners, maximum width 7 percent on either side, maximum height 7 percent at top and bottom. Center 85% remains unbroken high-quality material. Very small exquisite centered finial at top edge and bottom edge. No center image, no placeholder outlines, no title bar, no empty text fields, no lettering, no numerals, no shields, no crowns, no clock, no emblems, no buttons. No background outside the panel, no white margins, no perspective, no physical book, no parchment, no medieval fantasy, no steampunk gears, no artificial grunge. Clean crisp metal edges, authentic manufacturing details, subtle realistic material and microscopic specular highlights.

**A**

AUSTRO-HUNGARIAN GENERAL STAFF headquarters circa 1900. Severe military drafting instruments and Vienna Secession metalwork. Satin charcoal BLACK cast iron, very subtle gunmetal stipple on the uninterrupted almost-black body, slender precise pale champagne brass geometric hairlines. Massively restrained and architectural. Delicate angular fan with three tall lines, nested right angles, grids and small brass studs in corners, squared railway-bridge details, signature 1900 geometry. No wood, no red, no blue, no florid scrollwork, no large ornaments.

**B**

LATE VICTORIAN LUXURY RAILWAY SALOON 1898. Deep, warm, unmistakable French-polished chocolate walnut veneered panel with natural bookmatched vertical walnut grain on body and dark copper-red mahogany raised molding around outer perimeter. Deep rich wooden material, never pale. Raised warm golden brass embossed corner mounts with flowing acanthus and scroll engraved tendrils, cabinetmaker marquetry and small bright gilded bead-and-reel edging. Far more lushly sculptural than a metal frame. Elegantly lit, antique furniture craftsmanship, precise wood and brass, not a fantasy illustration.

**C**

ROYAL BLUE VITREOUS ENAMEL 1900 naval instrument case. Richly saturated dark navy ultramarine blue fired enamel face with a very subtle deep blue luminous gradation, smooth and glossy in the light. Absolutely clean, slim high-polish warm gold gilt double outline with chamfered inner corners, a tiny restrained gilded laurel sprig at each corner, delicate jewel-like gold inlay. Straight taut navy and gilt edges, extremely fine royal blue guilloché band at perimeter only. Distinctly blue and gold. No turquoise or green, no cyan, no wood or leather, no ornate rococo curls.

**机车**

Edit the supplied 'Continental Railway' locomotive icon into a very refined original 1900 railway timetable masthead illustration in a FLAT two-ink vintage copperplate engraving technique. Full isolated silhouette on transparent alpha, no background, no mount. EXACTLY the same three-quarter steam train facing diagonally left, big cylindrical front boiler and curling light steam to the right, in a tightly fitted square 1:1 canvas. Keep the striking clean shapes of the reference. Make this a graphic print using matte soot-black ink for almost the entire locomotive and warm ivory ink for the billowing white plume, with only a few sparse HAIRLINE strokes of muted matte ochre along one or two rails and around the lamp. White steam is airy and printed flat like cloud shapes in a turn-of-the-century wood engraving with a few clean short etched black contour hatch marks, no shine. Preserve the warm ivory keyline outlining the charcoal silhouette for legibility on dark grey. Flat charcoal black iron train filled with strong solid black masses and crisp ivory negative space details in the wheel, door, cabin windows. Strong readable detail at small size. No lettering, no date, no digits, no scene, no circle around it. No other color. NO RED, no cyan. NO 3D. No metallic finish, no gold smoke, no shiny gold or glossy reflections, no sculpture, no steampunk, no embossing, no gradients, no bevels, no highlights, no rendered lighting. It must look like a beautifully inked 1900 black-and-ivory railway engraving printed from a flat block, never a physical badge.

**火漆局部修补**

Precise conservation retouch of this exact uploaded PNG. Treat it as an existing original, never redesign or redraw. Identity, size, registration, transparent background, 1:1 framing, ragged wax perimeter, red gloss, BOTH W letters, gold foil grain and all light reflections MUST stay unchanged. Repair ONLY this tiny manufacturing defect in the inner left diagonal of the lower gold W: in the original 1254x1254 image at about x520 y726 there is an extraneous triangular gold spur sticking up into the narrow red channel between the two Ws. Remove that spur flush with the correct straight continuous left boundary of the diagonal stroke that runs from x460 y865 to x625 y563, filling the tiny notch with matching wax red and the original chamfer shadow. Keep the downward point of the upper W separate. Make the two gold serif feet at the very bottom of the lower W continuous at their base, clean up only broken specks and stray protruding burrs from the very tips. Preserve original luminous dimensional raised stamped foil, highlights and bevel details on the repaired pixels. The top W, both crossbars, diagonals, original typography, layout, scale and all other pixels stay where they are. No new text or artwork. Match the supplied original with high fidelity.

</details>

## 旧版预览

[首轮暖色方案，已搁置](1900-warm.png)

以基线主菜单与设置的两张实机截图为参照，用内置 imagegen 生成一张合屏静态图。左侧取车站拱架轮廓，右侧用暖黄纸面和红色选中态。合屏只供配色与边框评审。游戏代码及运行资源未更改这两个界面。

<details>
<summary>生成提示词</summary>

以两张实机截图为素材，制作 16:9 横向高分辨率静态游戏 UI 美术提案图，仅一张无纸张或设备外框的完整屏幕。并排展示同套 1900 火车站主菜单和已打开的设置窗。保留第一张左侧约29%宽的竖直主菜单及右侧的原印象派火车站油画。将第二张截图的设置窗口放在油画区域正中，窗口占全屏宽34%、高78%，周围要看得出车站、铁架、蒸汽。不要遮住左菜单。保留油画蓝灰冷色衬托暖色控件，画上不要加文字或版本号。主菜单采用暗绯红压纹皮革和勃艮第红珐琅按钮、香槟金高光和象牙黄文字。带有1900年巴黎新艺术风格的烫金鸢尾、麦穗与铸铁弧线边饰，细而清晰，转角有层叠框线，温暖但克制，旧铁路票券的质感。标题是优雅的大号金色衬线“1900”，下面五个等宽按钮分别只写“开始”“加载”“主题管理”“设置”“退出”，选中设置。右侧设置采用暖黄色羊皮纸底色、深褐字、酒红和黄铜内外双框，分组留白清楚，选中项使用朱红填充与米黄字，音量用金黄色轨道与立体黄铜滑块。禁止使用冷蓝黑小框、青绿色条。布局严格遵循参考2，标题“设置”，从上到下只有“主音量 · 80%”和滑杆、“窗口”、“地图名称 · 开启”、“语言”下两列“简体中文”和“English”、“地图画风”下两列“油画地形图”和“写实自然”、“减少开局动效 · 关闭”、“返回”。简体中文和油画地形图为选中项。中文为清晰端正的宋体。只使用指定的字词，确保中文准确可读、字间距均衡，UI适合桌面实机阅读。禁止添加额外副标题、说明、图标、logo或水印。

</details>

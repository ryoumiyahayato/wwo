#!/usr/bin/env python3
"""Render the native Wave 10 geometry without a GPU or a fabricated game world.

The temporary Rust program imports the production layout module and emits each
rectangle, including ListLayout::rows, newspaper columns and crisis controls.
Chinese labels use the production copy; dynamic fields are explicitly placeholders.
Only the requested PNGs are retained. No game save, test suite or CI is involved.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[3]
LAYOUT = ROOT / "rust/strategic-host/src/ui_layout.rs"
DEFAULT_OUTPUT = ROOT / "local-artifacts/world-data-audit/wave10"
FONT = Path("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc")
BOLD = Path("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc")

# Text is the production interface copy. Bracketed fields are unpopulated data,
# not observations of a live world. Buttons illustrate their real layout slots.
SCENARIOS = {
    "main": ("主界面常规状态", []),
    "telegraph-crisis": ("1900 世界电讯报与动态危机", []),
    "actions": ("个人行动与秘密斗争", [
        ("a4", ["行动与特质", "组织与舆论", "经商办厂", "秘密斗争"]),
        ("h", "［人物姓名］"),
        ("t", "破局特质：［待读取］"),
        ("t", "声望［待读取］  人脉［待读取］  隐蔽度［待读取］"),
        ("p", "［进行中的主动行动］ · 进度待读取"),
        ("n", "预计完成：［世界日期与时刻］"),
        ("b", "取消此行动"),
        ("h", "培养特质"),
        ("b", "培养 · 演说家"),
        ("b", "培养 · 地下交通员"),
        ("b", "培养 · 军中人脉"),
        ("b", "培养 · 金融掮客"),
        ("b", "培养 · 秘密报人"),
        ("b", "培养 · 工运组织者"),
    ]),
    "government": ("政务、政体与意志继承", [
        ("a3", ["政务概览", "政体修正", "意志继承"]),
        ("h", "［当前政府］"),
        ("t", "当前政体：［现行章程］"),
        ("t", "政府首长：［在任人物］"),
        ("p", "战争疲惫［待读取］"),
        ("h", "所在政区：［所在地］"),
        ("t", "动荡信号：［待读取］ / 3 项"),
        ("p", "政区动荡度［待读取］"),
        ("p", "保守［思潮比例］"),
        ("p", "自由［思潮比例］"),
        ("p", "民族［思潮比例］"),
        ("p", "社会主义［思潮比例］"),
        ("p", "军国主义［思潮比例］"),
        ("b", "地区危机与决策"),
    ]),
    "forces": ("军团与海军指挥", [
        ("a3", ["陆军军团", "海军舰队", "跨海行动"]),
        ("h", "［可指挥政府］ · ［驻屯政区］"),
        ("a3", ["军团列表", "下达行军命令", "复员此军团"]),
        ("t", "四兵种编制：步［人数］ · 骑［人数］ · 炮［人数］ · 装甲［人数］"),
        ("n", "编制按人员统计；炮兵与装甲数字不是装备辆数。"),
        ("p", "士气［待读取］"),
        ("p", "弹药［待读取］"),
        ("p", "军工装备［待读取］"),
        ("p", "维护补给［待读取］"),
        ("t", "补给：［当前状态］ · 伤员［人数］"),
        ("t", "最近军需支出［金额］生丁 · ［行军状态］"),
    ]),
    "finance": ("银行信贷与企业经营", [
        ("a3", ["企业经营", "贷款与银行", "破产与兼并"]),
        ("h", "［企业名称］"),
        ("b", "返回企业列表"),
        ("t", "日产能［批数］批 · 累计完成［批数］批"),
        ("t", "企业现金［金额］生丁 · 可用［金额］生丁"),
        ("t", "近二十八天经营净现金流［金额］生丁"),
        ("t", "经营状态：［当前状态］ · 设备账面值［金额］生丁"),
        ("t", "就业［人数］人 · 流动性不足［天数］天"),
        ("b", "申请扩产贷款"),
    ]),
}

RUST = r'''
#![allow(dead_code)]
#[path = "__LAYOUT__"] mod layout;
use layout::{Layout,ChromeLayout,ListLayout,Rect};
fn rect(name:&str,r:Rect) { println!("R|{name}|{}|{}|{}|{}",r[0],r[1],r[2],r[3]); }
fn main() {
    let args:Vec<_>=std::env::args().collect();
    let size=[args[1].parse().unwrap(),args[2].parse().unwrap()];
    let l=Layout::new(size);
    for (n,r) in [("top",l.top),("navigation",l.navigation),("bottom",l.bottom),("main",l.main),("ticker",l.ticker),("content",l.content)] {rect(n,r);}
    let c=ChromeLayout::new(size);
    for (n,r) in [("flag",c.flag),("identity",c.identity),("money",c.money),("date",c.date)] {rect(n,r);}
    for (prefix,rows) in [("clock",c.clock.as_slice()),("shortcut",c.shortcuts.as_slice()),("nav",c.navigation.as_slice()),("mode",c.modes.as_slice())] {
        for (i,&r) in rows.iter().enumerate(){rect(&format!("{prefix}-{i}"),r);}
    }
    for (i,label) in layout::NAV_LABELS.iter().enumerate(){println!("L|nav-{i}|{label}");}
    for (i,label) in layout::MAP_LABELS.iter().enumerate(){println!("L|mode-{i}|{label}");}
    let list=ListLayout::new(l.main,false);
    for (n,r) in [("list-title",list.title),("list-close",list.close),("list-body",list.body),("list-previous",list.previous),("list-next",list.next)] {rect(n,r);}
    let kinds:Vec<_>=args[3].split(',').filter(|s|!s.is_empty()).collect();
    let heights:Vec<_>=kinds.iter().map(|s|match *s {
        "t"|"n"|"h"=>layout::TEXT_ROW_HEIGHT,
        "d"=>layout::DISABLED_ROW_HEIGHT,
        _=>layout::CONTROL_ROW_HEIGHT,
    }).collect();
    for (i,r) in list.rows(&heights,0) {
        rect(&format!("row-{i}"),r);
        if let Some(count)=kinds[i].strip_prefix('a') {
            let count:usize=count.parse().unwrap();
            for j in 0..count {rect(&format!("row-{i}-tab-{j}"),layout::columns([r[0],r[1],r[2],r[3]-5.],count,6.,j));}
        }
    }
    let n=layout::news::ReaderLayout::new(size);
    for (name,r) in [("news-panel",n.panel),("news-title",n.title),("news-close",n.close),("news-headlines",n.headlines),("news-article",n.article),("news-previous",n.previous),("news-next",n.next)] {rect(name,r);}
    for (i,r) in n.filters.iter().enumerate(){rect(&format!("news-filter-{i}"),*r);}
    let k=layout::news::CrisisLayout::new(size,true,3);
    for (name,r) in [("crisis-panel",k.panel),("crisis-title",k.title),("crisis-later",k.later),("crisis-status",k.status),("crisis-summary",k.summary),("crisis-share-label",k.share_label),("crisis-message",k.message),("crisis-locate",k.locate)] {rect(name,r);}
    for (name,rows) in [("crisis-share",k.shares.as_slice()),("crisis-option",k.option_buttons.as_slice()),("crisis-detail",k.option_details.as_slice())] {
        for (i,r) in rows.iter().enumerate(){rect(&format!("{name}-{i}"),*r);}
    }
}
'''

COLORS = {
    "background": (17, 27, 35), "panel": (15, 25, 34), "button": (31, 43, 52),
    "active": (63, 66, 58), "text": (241, 230, 206), "muted": (166, 186, 183),
    "brass": (183, 151, 95), "line": (92, 94, 84), "disabled": (123, 133, 137),
}

class Canvas:
    def __init__(self, size):
        self.size = size
        self.scale = 2
        self.image = Image.new("RGB", tuple(n*self.scale for n in size), COLORS["background"])
        self.draw = ImageDraw.Draw(self.image)
        self.fonts = {}

    def font(self, size=18, bold=False):
        key = (size, bold)
        if key not in self.fonts:
            self.fonts[key] = ImageFont.truetype(str(BOLD if bold else FONT), max(1, round(size*self.scale)))
        return self.fonts[key]

    def box(self, rect, fill="panel", outline="line", radius=5, width=1):
        x,y,w,h = rect
        if w <= 0 or h <= 0: return
        color = lambda c: COLORS.get(c,c)
        self.draw.rounded_rectangle((x*self.scale,y*self.scale,(x+w)*self.scale,(y+h)*self.scale),
            radius=radius*self.scale, fill=color(fill), outline=color(outline), width=width*self.scale)

    def text(self, rect, value, color="text", size=18, bold=False, center=False, wrap=False):
        x,y,w,h = rect
        if w <= 0 or h <= 0: return
        font=self.font(size,bold)
        draw=self.draw
        color=COLORS.get(color,color)
        lines=[]
        for paragraph in str(value).splitlines():
            if not wrap:
                while paragraph and draw.textlength(paragraph,font=font)>w*self.scale:
                    paragraph=paragraph[:-1]
                lines.append(paragraph)
                continue
            line=""
            for ch in paragraph:
                if line and draw.textlength(line+ch,font=font)>w*self.scale:
                    lines.append(line);line=ch
                else:line+=ch
            if line:lines.append(line)
        advance=(size+6)*self.scale
        for index,line in enumerate(lines):
            yy=y*self.scale+index*advance
            if yy+size*self.scale>(y+h)*self.scale:break
            xx=x*self.scale
            if center:xx+=(w*self.scale-draw.textlength(line,font=font))/2
            draw.text((xx,yy),line,font=font,fill=color,anchor="lt")

    def button(self, rect, label, active=False, disabled=False):
        self.box(rect,"active" if active else "button","brass" if active else "line")
        x,y,w,h=rect
        size=min(18,(w-12)/max(1,len(label)))
        self.text((x+6,y+(h-size)/2,w-12,size+3),label,"disabled" if disabled else "text",size=max(10,size),center=True)

    def finish(self,path):
        self.image.resize(self.size,Image.Resampling.LANCZOS).save(path)

def geometry(binary,size,rows):
    result=subprocess.run([str(binary),str(size[0]),str(size[1]),",".join(row[0] for row in rows)],
        check=True,capture_output=True,text=True)
    rects={};labels={}
    for line in result.stdout.splitlines():
        parts=line.split("|")
        if parts[0]=="R":rects[parts[1]]=tuple(float(x) for x in parts[2:])
        elif parts[0]=="L":labels[parts[1]]=parts[2]
    return rects,labels

def background(canvas):
    w,h=canvas.size
    # A neutral drafting surface, explicitly not a map or an in-game terrain capture.
    for xx in range(0,w,80):
        canvas.draw.line((xx*2,0,xx*2,h*2),fill=(26,40,47),width=1)
    for yy in range(0,h,80):
        canvas.draw.line((0,yy*2,w*2,yy*2),fill=(26,40,47),width=1)

def shell(canvas,rects,labels,active):
    background(canvas)
    for key in ("top","navigation","bottom","ticker"):canvas.box(rects[key],outline="brass",radius=9)
    canvas.box(rects["flag"],"button")
    canvas.text(rects["flag"],"国旗",size=14,center=True)
    canvas.text(rects["identity"],"［角色姓名］ · ［国家］",size=17)
    canvas.text(rects["money"],"核心资金：［待读取］",color="muted",size=16)
    canvas.text(rects["date"],"［世界日期］  ［时刻］",size=17,center=True)
    for i,label in enumerate(["继续","一倍","二倍","三倍","四倍"]):canvas.button(rects[f"clock-{i}"],label,active=i==1)
    for i,label in enumerate(["世界电讯报","危机","存档","菜单"]):canvas.button(rects[f"shortcut-{i}"],label)
    for i in range(8):canvas.button(rects[f"nav-{i}"],labels[f"nav-{i}"],active=i==active)
    for i in range(10):canvas.button(rects[f"mode-{i}"],labels[f"mode-{i}"],active=i==0)
    x,y,w,h=rects["ticker"]
    canvas.text((x+12,y+7,84,24),"电讯快讯",color="brass",size=17)
    canvas.text((x+100,y+7,w-112,22),"［最新头条电讯］",size=17)
    canvas.text((x+100,y+29,w-112,22),"点击展开世界电讯报",color="muted",size=15)
    # The caption lives in the free map area, not inside a game panel.
    mx,my,mw,mh=rects["main"]
    free_x=mx+mw+24
    free_w=canvas.size[0]-free_x-24
    canvas.text((free_x,my+22,free_w,95),"战略地图区域\n此图只检查界面布局，不含地形渲染。",color="muted",size=18,wrap=True)
    canvas.text((free_x,my+mh-144,free_w,132),"生产布局计算图\n非 GPU 实机截图\n\n［括号］均为字段位置示例，未载入正式世界状态。",color="brass",size=16,wrap=True)

def list_scene(canvas,rects,title,rows):
    canvas.box(rects["main"],outline="brass",radius=11)
    canvas.text(rects["list-title"],title,size=20,bold=True)
    canvas.button(rects["list-close"],"关闭")
    visible=0
    for index,(kind,label) in enumerate(rows):
        key=f"row-{index}"
        if key not in rects:break
        visible+=1
        x,y,w,h=rects[key]
        if kind.startswith("a"):
            for j,tab in enumerate(label):canvas.button(rects[f"row-{index}-tab-{j}"],tab,active=index==0 and j==0)
        elif kind=="b":canvas.button((x,y,w,h-5),label)
        elif kind=="d":
            canvas.button((x,y,w,29),label[0],disabled=True)
            canvas.text((x+8,y+32,w-16,20),label[1],color="muted",size=15)
        elif kind=="p":
            canvas.text((x,y+2,w,24),label,size=18)
            canvas.box((x,y+27,w,4),"button",radius=0)
        else:canvas.text((x,y+2,w,h-2),label,color="brass" if kind=="h" else "muted" if kind=="n" else "text",size=17)
    if visible<len(rows):canvas.button(rects["list-next"],"下一页")

def newspaper(canvas,rects):
    canvas.box(rects["news-panel"],outline="brass",radius=11)
    canvas.text(rects["news-title"],"1900 世界电讯报",size=20,bold=True)
    canvas.button(rects["news-close"],"关闭")
    for i,label in enumerate(["全部","外交","商情","军情","科工","社会"]):canvas.button(rects[f"news-filter-{i}"],label,active=i==0)
    canvas.text(rects["news-headlines"],"［电讯日期与版面］\n［标题列表］\n\n点选标题阅读全文",size=18,wrap=True)
    canvas.text(rects["news-article"],"［电讯标题］\n［日期 · 发报地点］\n\n［电讯正文］\n\n电讯中的地点可直接定位到战略地图。",size=18,wrap=True)
    # The visible card is explicitly a layout example, with no invented occurrence.
    overlay=Image.new("RGBA",canvas.image.size,(3,8,13,130))
    canvas.image=Image.alpha_composite(canvas.image.convert("RGBA"),overlay).convert("RGB")
    canvas.draw=ImageDraw.Draw(canvas.image)
    canvas.box(rects["crisis-panel"],outline="brass",radius=11)
    canvas.text(rects["crisis-title"],"饥荒 · ［受影响政区］",size=20,bold=True)
    canvas.button(rects["crisis-later"],"稍后")
    canvas.text(rects["crisis-status"],"持续［天数］ · 决策卡字段位置示例",color="brass",size=17)
    canvas.text(rects["crisis-summary"],"触发时：粮食可支撑［天数］，食价指数［比例］，营养满足［比例］。",color="muted",size=17,wrap=True)
    canvas.text(rects["crisis-share-label"],"调拨份额",color="muted",size=17)
    for i,label in enumerate(["10%","25%","50%","100%"]):canvas.button(rects[f"crisis-share-{i}"],label,active=i==1)
    options=[("开仓赈灾","［当地粮种与数量］，按现价购买并转入公共配给储备。"),
        ("紧急免税进口","持续30日免税；须有实际贸易供给，不能立即增加粮食。"),
        ("强力征粮","无偿征入公共配给储备；将增加激进倾向。")]
    for i,(label,detail) in enumerate(options):
        canvas.button(rects[f"crisis-option-{i}"],label)
        canvas.text(rects[f"crisis-detail-{i}"],detail,color="muted",size=15,wrap=True)
    canvas.button(rects["crisis-locate"],"定位受影响地区")
    canvas.text(rects["crisis-message"],"",size=15)
    x,y,w,h=rects["crisis-panel"]
    canvas.text((x+w+16,y+36,canvas.size[0]-x-w-28,180),
        "生产布局计算图\n非 GPU 实机截图\n\n危机卡为字段位置示例。",color="brass",size=15,wrap=True)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output",type=Path,default=DEFAULT_OUTPUT)
    parser.add_argument("--scene",nargs="+",choices=tuple(SCENARIOS),default=list(SCENARIOS))
    args=parser.parse_args()
    args.output.mkdir(parents=True,exist_ok=True)
    if not FONT.is_file():raise SystemExit(f"Chinese font missing: {FONT}")
    compiler=shutil.which("rustc") or str(Path.home()/".cargo/bin/rustc")
    with tempfile.TemporaryDirectory(prefix="wwo-wave10-layout-") as tmp:
        source=Path(tmp)/"layout.rs";binary=Path(tmp)/"layout"
        source.write_text(RUST.replace("__LAYOUT__",str(LAYOUT)),encoding="utf-8")
        subprocess.run([compiler,"--edition=2021",str(source),"-o",str(binary)],check=True)
        for size in [(1920,1080),(1280,720)]:
            for scene in args.scene:
                title,rows=SCENARIOS[scene]
                rects,labels=geometry(binary,size,rows)
                canvas=Canvas(size)
                active={"actions":0,"government":1,"forces":2,"finance":3,"telegraph-crisis":4}.get(scene,-1)
                shell(canvas,rects,labels,active)
                if scene=="telegraph-crisis":newspaper(canvas,rects)
                elif rows:list_scene(canvas,rects,title,rows)
                path=args.output/f"{scene}-{size[0]}x{size[1]}.png"
                canvas.finish(path)
                print(path)

if __name__=="__main__":main()

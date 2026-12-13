#!/usr/bin/env python3
"""Offline audit of 1900 market profiles, Wave 1-B events and Wave 2-B ideology.

Run with Python 3.10+. Optionally supply the JSON from c812d7d8 with
--demand-report PATH. The other branch is never needed to regenerate the files.
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import json
from pathlib import Path
import re

if __package__:
    from .wave1_b_links import BASE_COUNT, check_originals, checked_links
else:
    from wave1_b_links import BASE_COUNT, check_originals, checked_links

ROOT = Path(__file__).resolve().parents[1]
HIST = ROOT / "data/world_map/historical"
ALPHA = ROOT / "data/alpha"
SRC = ROOT / "rust/strategic-host/src"
REPORT = ROOT / "docs/economy/1900_culture_diet_and_events_audit"
DAY = "1900-01-01"
REGIONS = SRC / "formal_population/profiles.rs"
ECONOMY = ALPHA / "historical_world_economy_1900/countries_compact.json"

# References support geography and food traditions, not numerical calorie shares.
CAMBRIDGE = "https://www.cambridge.org/core/books/abs/cambridge-world-history-of-food/"
SOURCES = {
    "NI": ("北尼日利亚殖民地年报，1904 年河岸高粱", "https://libsysdigi.library.illinois.edu/ilharvest/Africana/Books2011-05/3064634/3064634_1904_northern_nigeria/3064634_1904_northern_nigeria_opt.pdf#page=133"),
    "ZA": ("伯顿《桑给巴尔》第二卷，19 世纪米粮价格", "https://www.gutenberg.org/files/70032/70032-h/70032-h.htm"),
    "SO": ("FAO 索马里农牧生计对照", "https://www.fao.org/4/aq045e/aq045e.pdf#page=15"),
    "SH": ("西撒哈拉萨哈拉维牧民生计背景，后期对照", "https://pmc.ncbi.nlm.nih.gov/articles/PMC3561205/"),
    "BT": ("不丹生物多样性国家报告，后期作物区对照", "https://faolex.fao.org/docs/pdf/bhu224161.pdf#page=48"),
    "MT": ("联合国教科文组织，马耳他面包传统", "https://ich.unesco.org/doc/src/43372-EN.pdf#page=6"),
    "AF": ("《剑桥世界食物史》撒哈拉以南非洲", CAMBRIDGE + "africa-south-from-the-sahara/0E7C3C13253644A2C9F4C95E63DC446E"),
    "WA": ("FAO 西非主粮区划，后期对照", "https://www.fao.org/4/i3222e/i3222e01.pdf"),
    "RI": ("史密森学会，西非沿海稻作史", "https://africa.si.edu/exhibits/grassroots/gr.pdf#page=15"),
    "EA": ("东非农业史地研究，1857–1876 年记录", "https://www.cambridge.org/core/journals/history-in-africa/article/mapping-agricultural-change-in-eastern-africa-a-geographic-information-systems-gis-approach-to-early-imperial-sources-185776/89A052B352DCB338B75233C525CDC4FE"),
    "ET": ("加州大学出版社，埃塞俄比亚农业起源与苔麸、假香蕉", "https://content.ucpress.edu/title/9780520224797/9780520224797_chapter_one.pdf"),
    "MZ": ("《非洲史杂志》玉米在非洲的引入和扩散", "https://www.cambridge.org/core/journals/journal-of-african-history/article/abs/introduction-and-spread-of-maize-in-africa/472E970A12F35FD3C2A30EF0B63B2864"),
    "SA": ("《非洲史杂志》南部非洲水源与农牧史", "https://www.cambridge.org/core/journals/journal-of-african-history/article/water-and-history-in-southern-africa/483D09926B78DCC7E9D31FF56E24EA34"),
    "MA": ("联合国教科文组织，马格里布蒸粗麦食俗", "https://ich.unesco.org/fr/RL/savoirs-savoir-faire-et-pratiques-lies-a-la-production-et-a-la-consommation-du-couscous-01602"),
    "IR": ("《伊朗百科全书》卡扎尔时期饮食", "https://www.iranicaonline.org/articles/qajar-14-cuisine/"),
    "OM": ("波斯湾与马斯喀特驻地报告，1880–1881", "https://www.qdl.qa/download/pdf/81055_vdc_100000000358.0x000229_en.pdf#page=73"),
    "AH": ("《伊朗百科全书》阿富汗饮食", "https://www.iranicaonline.org/articles/cooking/cooking-iv-in-afghanistan/"),
    "CA": ("Crossroads of Cuisine，中亚饮食史", "https://brill.com/display/book/9789004432109/9789004432109_webready_content_text.pdf"),
    "HI": ("《民族食品杂志》尼泊尔海拔分区等，后期对照", "https://doi.org/10.1186/s42779-019-0002-x"),
    "MV": ("皮拉尔游记，马尔代夫食物记录", "https://www.cambridge.org/core/books/abs/voyage-of-francois-pyrard-of-laval-to-the-east-indies-the-maldives-the-moluccas-and-brazil/chapter-xi/E62618306172BFE3215D480EB2AFD81E"),
    "SE": ("《剑桥世界食物史》东南亚", CAMBRIDGE + "southeast-asia/6E4395F1CA7C6A5F1A6AF14882E5DDB1"),
    "MY": ("《东南亚研究杂志》马来亚粮食供应，约 1900–1950", "https://www.cambridge.org/core/journals/journal-of-southeast-asian-studies/article/growing-your-own-vegetables-and-food-scarcity-in-colonial-malaya-c-19001950/8A0E4AFE0B97F69269589D1D780DB582"),
    "TM": ("澳大利亚国立大学出版社，帝汶玉米引入史", "https://press-files.anu.edu.au/downloads/press/n7094/html/ch06.xhtml"),
    "BK": ("赫塞哥维那乡村饮食，含 1858 年记录", "https://doi.org/10.1515/9789633867716-010"),
    "MD": ("《剑桥世界食物史》小麦传播史", CAMBRIDGE + "wheat/C4AE6062156A83299C1883B75EF5362C"),
    "CB": ("《剑桥世界食物史》1492 年以来的加勒比", CAMBRIDGE + "caribbean-from-1492-to-the-present/D1CE95CBF5C9B8F44BF4F705DD650F10"),
    "GY": ("圭亚那稻业发展史", "https://ageconsearch.umn.edu/record/265013/files/wiae-1984-38.pdf"),
    "MX": ("《剑桥世界食物史》墨西哥与中美洲高地", CAMBRIDGE + "mexico-and-highland-central-america/20CBBB8B460DD9FE2B7732DDC606AE7C"),
    "AM": ("《剑桥世界食物史》南美洲", CAMBRIDGE + "south-america/13DB9ACF7C644CDCE8582C0382B04DF2"),
    "AN": ("Feeding the People，安第斯马铃薯史", "https://www.cambridge.org/core/books/feeding-the-people/immigrant-potatoes/46D247BCC4281E145ADD0FF361C234D2"),
    "AK": ("美国国家公园管理局，阿拉斯加西北岸传统生计", "https://www.nps.gov/cakr/learn/historyculture/subsistence.htm"),
    "HW": ("康奈尔大学，夏威夷农业史", "https://ecommons.cornell.edu/bitstream/handle/1813/54888/HAWAII_ESSAY.pdf?isAllowed=y&sequence=1#page=3"),
    "OC": ("《剑桥世界食物史》太平洋岛屿", CAMBRIDGE + "pacific-islands/6F16DFAC44DD8A4DE0B6722CDBBBE161"),
    "PG": ("FAO，新几内亚高地园作史", "https://www.fao.org/papua-new-guinea/resources/feature-stories/detail/ten-thousand-years-of-gardening/en"),
}


# A number here abbreviates only the literal cshapes_gw_<number> key.
# Keep one row per economic unit. Notes preserve variation within a proposed class.
# Region, target, food zone, bibliography keys, (polity, local rationale).
GROUPS = [
    ("西亚与北非", "NorthAfrica", "马格里布麦食", "MA MD", [
        ("moroccan_sultanate", "麦饼、蒸粗麦和豆类。山地大麦需另记。"),
        (615, "北部麦食与蒸粗麦为主线。南部绿洲另看椰枣。"),
    ]),
    ("西亚与北非", "SaharanPastoral", "撒哈拉放牧带", "SH AF", [
        (610, "西撒哈拉沿海与游牧腹地。驼乳、交易谷物和椰枣并存，沿海另有鱼。"),
    ]),
    ("西亚与北非", "IranianPlateau", "伊朗高原麦饼", "IR AH", [
        ("persia_qajar", "日常麦饼与豆汤。里海南岸米食单列，勿把宴席抓饭推广到全国。"),
    ]),
    ("西亚与北非", "ArabianLittoral", "阿拉伯海岸", "OM", [
        ("trucial_states", "沿海渔业与绿洲贸易相连。鱼干、椰枣和输入米麦。"),
        ("sultanate_of_muscat_oman", "马斯喀特港输入米，内陆绿洲供椰枣、麦，沿海补鱼。"),
    ]),
    ("中亚与阿富汗", "IranianPlateau", "高地麦饼", "AH CA", [
        ("emirate_of_afghanistan", "麦馕、茶和乳品。灌溉谷地另有稻米，高地用大麦。"),
    ]),
    ("中亚与阿富汗", "TurkestanOasis", "中亚绿洲", "CA", [
        ("emirate_of_bukhara", "泽拉夫尚河绿洲麦馕、面食、米饭与羊乳肉并用。"),
        ("khanate_of_khiva", "阿姆河下游灌溉麦、稻与周边牧区乳肉互补。"),
    ]),
    ("南亚", "HimalayanMixed", "喜马拉雅山地", "HI BT", [
        ("kingdom_of_nepal", "低地与河谷稻麦、豆类，丘陵玉米和粟，高山大麦。"),
        ("kingdom_of_bhutan", "河谷水稻、东部玉米与高地荞麦、乳品分区。需补本地定量资料。"),
    ]),
    ("南亚", "IndianOceanIslands", "印度洋岛屿", "MV SE", [
        (781, "环礁渔业供鱼干，搭配椰子、块根和输入米。"),
    ]),
    ("东南亚", "TropicalAsia", "中南半岛与马来稻作", "SE MY", [
        ("kingdom_of_siam", "湄南河平原稻米与鱼。北部和东北部另分糯米。"),
        (812, "湄公河沿岸糯米、鱼与山地旱稻。"),
        (815, "红河和湄公河三角洲以米、鱼及鱼制调味品为主。"),
        (821, "矿区与种植园依赖购米，村落另有稻田和鱼。"),
        (822, "北部稻田与东岸渔村并存，米与鱼互补。"),
        (823, "沿岸米、鱼，内陆旱稻与西米。西米区单独估计。"),
        (824, "长屋旱稻与河鱼为一支，沿海西米区另计。"),
        (827, "新加坡、槟城等港市购入米粮，配鱼和豆制品。"),
        ("sultanate_of_brunei", "河口鱼和购入米，保留当地西米消费差异。"),
    ]),
    ("东南亚", "TimorDryland", "帝汶旱作", "TM SE", [
        (860, "旱地玉米、豆和块根。河谷种稻，不能全岛按高稻米份额处理。"),
    ]),
    ("欧洲", "Mediterranean", "地中海中部岛屿", "MT MD", [
        (338, "马耳他港口麦粉与烤面包，辅以豆、油和鱼。"),
    ]),
    ("欧洲", "BalkanMaize", "西巴尔干山地", "BK", [
        ("principality_of_montenegro", "玉米糊、麦面和牧区乳酪。沿海另有鱼和油。"),
        (3461, "波斯尼亚乡村玉米面与乳品，城镇麦面较多。"),
        (3462, "黑塞哥维那山地玉米糊、羊奶酪和乳，米肉偏节庆。"),
    ]),
    ("西非与萨赫勒", "SahelGrains", "萨赫勒与苏丹草原", "AF WA NI", [
        (430, "内陆旱地粟、高粱和豇豆。尼日尔河灌区另有米。"),
        (433, "旱地粟与花生，南部稻作和达喀尔购米另计。"),
        (4784, "豪萨城镇腹地粟、高粱和豆类。牧区乳品与河谷稻米有别。"),
        (625, "尼罗河中游高粱饼与西部粟。北段麦食、南部牧业需分区。"),
    ]),
    ("西非与萨赫勒", "UpperGuineaRice", "上几内亚稻作", "RI AF WA", [
        (404, "潮滩水稻和鱼，内陆粟与花生补充。"),
        (420, "冈比亚河稻米与高地粟并用。花生贸易不等于主粮。"),
        (438, "沿海及森林稻作，富塔贾隆高地另有丰尼奥米。"),
        ("republic_of_liberia", "旱稻和水稻配棕榈油，木薯与蕉类补充。"),
        (451, "稻米、鱼和棕榈油。河口与内陆轮作并存。"),
    ]),
    ("西非与萨赫勒", "GuineaYam", "几内亚湾薯粮", "AF WA MZ", [
        (434, "南部玉米、油棕和木薯，中北部山药及旱粮。"),
        (437, "森林带大蕉和山药，西部稻作与北部旱粮另计。"),
        (452, "森林带大蕉、山药和木薯，沿岸玉米与鱼。"),
        (460, "沿海玉米和木薯，内陆山药、粟与高粱。"),
        (4781, "拉各斯港及约鲁巴腹地的山药、木薯制品、玉米与鱼。"),
        (4783, "南部山药、棕榈油与大蕉。木薯扩散有地区时差。"),
    ]),
    ("西非与萨赫勒", "AtlanticMaize", "佛得角旱岛", "AF MZ", [
        (402, "旱岛玉米豆炖食与海鱼，歉收时受输入粮约束。"),
    ]),
    ("中非与安哥拉", "CongoForest", "赤道森林与刚果河流域", "AF EA MZ", [
        (411, "比奥科岛与大陆沿海的芋、山药、大蕉和鱼。"),
        (470, "南部森林带大蕉、块根与棕榈油。北部高粱区宜拆出。"),
        (481, "河口鱼、大蕉和木薯，内陆林区依赖程度不同。"),
        (484, "刚果河沿线木薯制品、鱼与大蕉。北部草原另看旱粮。"),
        ("congo_free_state", "河网木薯、鱼与林地大蕉并存。东部蕉区和南部谷物区需拆分。"),
        (540, "北部木薯与中部高原玉米并重，南部旱粮及畜牧另估。"),
    ]),
    ("东非与非洲之角", "GreatLakesBanana", "大湖区蕉作", "EA AF", [
        (500, "布干达烹调蕉与豆类。北部粟、高粱区另计。"),
    ]),
    ("东非与非洲之角", "EastAfricanGrains", "东非谷物与豆类", "EA AF MZ", [
        (501, "内陆粟、高粱、豆和玉米。沿海稻椰与牧区乳肉另计。"),
        (510, "内陆高粱、粟与玉米，湖区蕉类和沿岸稻米另计。"),
    ]),
    ("东非与非洲之角", "IndianOceanIslands", "斯瓦希里海岛", "ZA EA", [
        ("sultanate_of_zanzibar", "港口输入米、椰子、鱼与木薯。丁香为出口作物。"),
    ]),
    ("东非与非洲之角", "HornPastoral", "非洲之角牧区", "SO AF", [
        (521, "北部牧区驼乳、羊奶和肉，港口交易米谷。"),
        (522, "吉布提港输入粮与腹地牧民乳食分开看。"),
        (5200, "牧区乳肉和交易谷物，朱巴河与谢贝利河沿岸另有农耕。"),
    ]),
    ("东非与非洲之角", "HornHighlands", "东北非高原", "ET AF", [
        ("ethiopian_empire", "高地苔麸、大麦及豆类，南部假香蕉、低地高粱另计。"),
        (531, "高原苔麸、大麦与高粱饼，红海沿岸另看输入粮。"),
    ]),
    ("非洲南部", "SouthernDryland", "南部非洲旱粮与牧业", "SA AF MZ", [
        (541, "北部木薯与南部高粱、玉米并存，沿海稻作另计。"),
        (5518, "高原指粟、高粱与豆类，湖畔有鱼。木薯扩散有时差。"),
        (5519, "赞比西上游洪泛地渔牧，旱地粟、高粱和玉米。"),
        (552, "高原高粱、粟与扩种玉米。矿区购粮另计。"),
        (553, "尼亚萨湖鱼、粟、高粱和玉米，湖北木薯区另计。"),
        (565, "北部珍珠粟与中南部牧业乳肉并存。"),
        (571, "旱地高粱、粟配酸乳和畜肉，受降雨约束。"),
        (572, "高粱、玉米与酸乳并用，保留旱粮份额。"),
    ]),
    ("非洲南部", "SouthernAfrica", "南非高原玉米与麦食", "SA MZ", [
        ("south_african_republic", "玉米糊和城镇面包。矿区购粮与乡村高粱并存。"),
        ("orange_free_state", "玉米、麦面和牧业乳肉。战时供应冲击另计。"),
        (570, "山地玉米、高粱与麦。低地麦作不代表全境只吃面包。"),
    ]),
    ("北美洲", "AlaskaSubsistence", "阿拉斯加渔猎", "AK", [
        (3, "沿岸鲑鱼、海兽和内陆驯鹿类猎物。矿镇输入面粉单列。"),
    ]),
    ("加勒比与圭亚那", "CaribbeanProvision", "加勒比岛屿与沿岸", "CB AM", [
        (6, "波多黎各米豆、大蕉、根薯及盐鱼。"),
        (31, "巴哈马海鱼、玉米粗粉和进口面粉，耕地有限。"),
        ("haiti_1900", "小农玉米、根薯和豆类，稻米与大蕉因地而异。"),
        ("dominican_republic_1900", "大蕉、木薯、米豆并用，沿海与内陆有别。"),
        (51, "山药、青蕉和面包果配盐鱼，城镇另有面粉。"),
        (52, "特立尼达种植园米豆、面饼与多巴哥根薯、鱼并存。"),
        (53, "土地多用于甘蔗。输入玉米粉、盐鱼与本地甘薯互补。"),
        (65, "法属安的列斯根薯、大蕉、木薯粉和盐鱼。"),
        (66, "马提尼克自留地根薯、面包果与输入鱼粮互补。"),
        (80, "伯利兹沿海米豆、鱼和木薯，内陆玛雅玉米另计。"),
        (120, "圭亚那沿海与河谷木薯制品、鱼及输入米。"),
    ]),
    ("加勒比与圭亚那", "GuianaRice", "圭亚那稻作海岸", "GY CB AM", [
        (110, "沿海稻作扩展，契约劳工米豆与大蕉、木薯并存。"),
        (115, "沿海种植园米食和内陆木薯、大蕉有别，勿套用后期稻产量。"),
    ]),
    ("中美洲", "LatinAmerica", "中美洲玉米与豆类", "MX", [
        ("guatemala_1900", "高地玉米饼和豆类，麦食偏城镇，马铃薯见于高海拔。"),
        ("honduras_1900", "内陆玉米豆类，北部沿海蕉类、木薯和鱼另计。"),
        ("el_salvador_1900", "玉米饼、豆类为日常组合，咖啡主要进入贸易。"),
        ("nicaragua_1900", "太平洋侧玉米和米豆并存，东岸根薯另计。"),
        ("costa_rica_1900", "中央谷地玉米与豆类、米并用，需校准米的比重。"),
    ]),
    ("南美洲", "LatinAmerica", "加勒比南岸玉米", "AM", [
        ("venezuela_1900", "玉米饼与豆类，平原畜肉、东部木薯饼和沿岸鱼另计。"),
    ]),
    ("南美洲", "AndeanHighlands", "安第斯高地", "AN AM", [
        ("ecuador_1900", "高地马铃薯、玉米、大麦和豆类。沿海大蕉与稻米另计。"),
    ]),
    ("南美洲", "GuaraniCassava", "巴拉圭河流域", "AM", [
        ("paraguay_1900", "木薯、玉米和奶酪互补，牧区牛肉另计。"),
    ]),
    ("大洋洲", "HawaiiTaroRice", "夏威夷群岛", "HW OC", [
        (4, "原住民芋泥、鱼与种植园移民米食并存。"),
    ]),
    ("大洋洲", "MelanesianGardens", "美拉尼西亚园作", "PG OC", [
        (911, "巴布亚低地西米、芋和蕉，上坡园作另计。"),
        (912, "新几内亚东北低地西米、岛屿芋蕉与高地甘薯分区。"),
        (930, "卡纳克山药、芋和海鱼与殖民城镇面粉并存。"),
        (940, "所罗门群岛芋、山药、椰子和鱼，勿用后期购米比例。"),
    ]),
]


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def index(rows, key):
    result = {}
    for row in rows:
        value = row[key]
        if not value or value in result:
            raise ValueError(f"Missing or duplicate {key}: {value}")
        result[value] = row
    return result


def roster():
    units = index(read(HIST / "political_units_1900.json")["units"], "id")
    table = read(ECONOMY)
    economies = index((dict(zip(table["field_order"], row, strict=True))
                       for row in table["rows"]), "entity_id")
    if units.keys() != economies.keys() or len(units) != 151:
        raise ValueError(f"Expected 151 matching IDs: {sorted(units.keys() ^ economies.keys())}")
    return {
        key: {"name_zh": row["name_zh"], "relationship": row["relationship"],
              "active": row["valid_from"] <= DAY <= row["valid_to"],
              "population": economies[key]["population_value"]}
        for key, row in sorted(units.items())
    }


def profiles(text):
    """Read Region::at. Only Qing has a pool guard and both arms are non-Other."""
    body = text.split("match root {", 1)[1].split("}", 1)[0]
    # Retain both Qing destinations without mistaking province substrings for roots.
    body = re.sub(r'("qing_empire")\s+if\s+\[.*?\]\.iter\(\)\.any\(.*?\)\s*=>',
                  r"\1 =>", body, flags=re.S)
    roots = defaultdict(list)
    arms = [arm.strip() for arm in body.split(",") if arm.strip()]
    if arms.pop() != "_ => Other":
        raise ValueError("Review Region::at fallback")
    for arm in arms:
        match = re.fullmatch(r'("\w+"(?:\s*\|\s*"\w+")*)\s*=>\s*(\w+)', arm)
        if not match:
            raise ValueError(f"Unrecognized Region::at arm: {arm}")
        for root in re.findall(r'"(\w+)"', match[1]):
            roots[root].append(match[2])
    rules = set(re.findall(r'(\w+)\s*=>\s*\[', text.split("fn staples", 1)[1].split("fn fuel", 1)[0]))
    if len(rules) != 13 or {p for v in roots.values() for p in v} != rules - {"Other"}:
        raise ValueError("Review Region::staples and Region::at")
    return roots, sorted(rules)


def proposals(units, rules, groups=GROUPS):
    targets = {k for k, row in units.items() if row["profiles"] == ["Other"]}
    rows = []
    for area, profile, zone, sources, members in groups:
        if not set(sources.split()) <= SOURCES.keys() or profile == "Other":
            raise ValueError(f"Invalid proposal for {zone}")
        for key, note in members:
            key = f"cshapes_gw_{key}" if isinstance(key, int) else key
            rows.append({"polity_id": key, "area": area, "zone": zone, "current_profile": "Other",
                         "proposed_profile": profile,
                         "action": "reuse" if profile in rules else "new",
                         "rationale": note, "source_ids": sources.split()})
    by_id = index(rows, "polity_id")
    if by_id.keys() != targets:
        raise ValueError(f"Proposal mismatch: {sorted(targets ^ by_id.keys())}")
    for key, row in by_id.items():
        row.update(name_zh=units[key]["name_zh"], population=units[key]["population"])
    return sorted(rows, key=lambda row: (row["area"], row["proposed_profile"], row["polity_id"]))


def compare_prior(units, prior):
    """Optional full per-ID reconciliation, including both Qing household profiles."""
    if prior["base"] != "98b6d2bb" or prior["date"] != DAY or prior["polities"].keys() != units.keys():
        raise ValueError("Incompatible demand audit")
    for key, row in units.items():
        old = prior["polities"][key]
        mix = old["region_counts"]
        if (row["population"] != old["residents"] or sum(mix.values()) != old["residents"]
                or set(row["profiles"]) != {k.split(".")[0] for k, n in mix.items() if n}):
            raise ValueError(f"Demand audit mismatch: {key}")


def summarize(rows):
    return {"count": len(rows), "population": sum(r["population"] for r in rows)}


def diet_audit(units, prior=None):
    roots, rules = profiles(REGIONS.read_text(encoding="utf-8"))
    for key, row in units.items():
        row["profiles"] = roots.get(key, ["Other"])
    if prior is not None:
        compare_prior(units, prior)
    rows = proposals(units, rules)
    areas = defaultdict(list)
    by_profile = defaultdict(list)
    for row in rows:
        areas[row["area"]].append(row)
        by_profile[row["proposed_profile"]].append(row)
    actions = {}
    for action in ("reuse", "new"):
        selected = [r for r in rows if r["action"] == action]
        actions[action] = {**summarize(selected),
                           "profiles": sorted({r["proposed_profile"] for r in selected})}
    breakdown = []
    for area, members in areas.items():
        reuse = sum(r["action"] == "reuse" for r in members)
        breakdown.append({"area": area, **summarize(members), "reuse": reuse, "new": len(members) - reuse})
    return {
        "existing_profiles": rules, "other": summarize(rows), "actions": actions,
        "profile_totals": {key: {**summarize(members), "action": members[0]["action"]}
                           for key, members in by_profile.items()},
        "areas": sorted(breakdown, key=lambda r: (-r["population"], r["area"])),
        "proposals": rows,
        "sources": {key: {"title": title, "url": url} for key, (title, url) in SOURCES.items()},
    }


def district_owners():
    """Match Wave 2-B identities plus the political suffix of registered fallback areas."""
    registry = read(HIST / "admin_id_registry.json")
    owners = {k: k.rsplit(":", 1)[-1] for k in registry if k.startswith("modern_admin1_fallback:")}
    for file in ("britain_historic_counties_identity.json", "france_administrative_identity_1900.json",
                 "german_administration_1900_identity.json", "russian_empire_1897_identity.json"):
        for row in read(HIST / file)["units"]:
            owners[row["id"]] = row["polity_id"].removeprefix("state:")
    for row in read(HIST / "global_admin2_1900.json")["regions"]:
        owners[row["id"]] = row["polity"]
    for row in read(HIST / "qing_admin2_reference.json"):
        owners["administrative_region:qing_reference_" + row["id"]] = "qing_empire"
    return registry, owners


def participants(units):
    governments = {"organization:gov_" + key: key for key, row in units.items()
                   if row["active"] and row["relationship"] in ("independent_state", "belligerent_state")}
    people = {m["person"]: g["polity"] for g in read(HIST / "government_offices_1900.json")["governments"]
              for m in g["members"]}
    source = (SRC / "formal_organization_registration/historical_offices.rs").read_text(encoding="utf-8")
    legacy = source.split("const OPENING_OFFICES:", 1)[1].split("];", 1)[0]
    for block in re.findall(r"OpeningOffice\s*\{(.*?)\n\s*\}", legacy, re.S):
        office = dict(re.findall(r'(person|organization|polity):\s*"([^"]+)"', block))
        governments[office["organization"]] = people[office["person"]] = office["polity"]
    bootstrap = (SRC / "formal_bootstrap.rs").read_text(encoding="utf-8")
    openings = bootstrap.split("pub const OPENINGS:", 1)[1].split("];", 1)[0]
    merchants = {f"organization:opening_{city}_merchant": root
                 for root, city in re.findall(r'\("([^"]+)", "([^"]+)"\)', openings) if city != "paris"}
    return governments, merchants, people


def coverage(units, matched):
    ids = set(matched) & units.keys()
    return {"covered": len(ids), "denominator": len(units),
            "percent": round(100 * len(ids) / len(units), 2),
            "covered_ids": sorted(ids), "missing_ids": sorted(units.keys() - ids)}


def ideology_audit(units, data, registry, owners):
    if data["snapshot_date"] != DAY:
        raise ValueError("Ideology date mismatch")
    defaults = index(data["polity_defaults"], "polity_id")
    overrides = index(data["district_overrides"], "district_id")
    active = {k for k, u in units.items() if u["active"]}
    sovereigns = {k for k in active if units[k]["relationship"] == "independent_state"}
    matched = defaults.keys() & units.keys()
    orphans = defaultdict(set)
    districts = defaultdict(list)
    for row in [*defaults.values(), *overrides.values()]:
        key = row["polity_id"]
        if key not in units:
            orphans["polity"].add(key)
        orphans["source"].update(set(row["source_ids"]) - data["metadata"]["sources"].keys())
        if "district_id" in row:
            district = row["district_id"]
            if key not in defaults:
                orphans["override_without_default"].add(key)
            if district not in registry:
                orphans["district"].add(district)
            elif owners.get(district) != key:
                orphans["district_owner_mismatch"].add(district)
            elif key in defaults and key in units:
                districts[key].append(district)
    return {
        **coverage(units, defaults), "default_rows": len(defaults),
        "sovereign_count": len(sovereigns), "sovereign_missing_ids": sorted(sovereigns - defaults.keys()),
        "outside_sovereign_scope": sorted(matched - sovereigns),
        "active_count": len(active), "active_covered": len(matched & active),
        "inactive_default_ids": sorted(matched - active),
        "override_rows": len(overrides), "overrides_by_polity": {k: sorted(v) for k, v in districts.items()},
        "orphan_ids": {k: sorted(v) for k, v in orphans.items() if v},
    }


def event_audit(units, events, registry, owners, chains=None, *, links=None):
    governments, merchants, people = participants(units)
    admins = {v: k for k, v in registry.items()}
    if len(admins) != len(registry):
        raise ValueError("Ambiguous admin IDs")
    goods = {r["commodity_id"] for r in read(ALPHA / "commodity_market_1900.json")["commodities"]}
    choices = {eid: index(e["options"], "id") for eid, e in index(events, "id").items()}

    # A post-1900 seed is a definition, not a failed lookup in the opening roster.
    founded = {}
    for event in events:
        for option in event["options"]:
            change = option["effect"].get("change", {})
            seed = change.get("founded") or change.get("controller", {}).get("founded")
            if seed:
                key = seed["id"]
                if key in governments or key in merchants or key in founded:
                    raise ValueError(f"Duplicate event organization: {key}")
                founded[key] = {"event": event["id"], "option": option["id"], "name": seed["name"]}

    hits = defaultdict(lambda: defaultdict(set))
    orphan = defaultdict(lambda: defaultdict(set))
    if chains is not None:
        for group, members in chains["groups"].items():
            for unknown in set(members) - choices.keys():
                orphan["chain_event"][unknown].add(group)
        for pos, path in enumerate(chains["required_paths"]):
            for unknown in set(path) - choices.keys():
                orphan["chain_event"][unknown].add(f"required_paths[{pos}]")

    def hit(eid, kind, key):
        if key in units:
            hits[key][kind].add(eid)
        else:
            orphan[kind][key].add(eid)

    def organization(eid, org):
        if org in governments:
            hit(eid, "government", governments[org])
        elif org in merchants:
            hit(eid, "merchant", merchants[org])
        elif org not in founded:
            orphan["organization"][org].add(eid)

    def district(eid, number):
        if number not in admins:
            orphan["admin"][str(number)].add(eid)
        elif admins[number] not in owners:
            orphan["admin_owner"][admins[number]].add(eid)
        else:
            hit(eid, "district", owners[admins[number]])

    for event in events:
        eid = event["id"]
        if "default_option" in event and event["default_option"] not in choices[eid]:
            orphan["option"][eid + "/" + event["default_option"]].add(eid)
        for condition in event["conditions"]:
            kind = condition["type"]
            if kind == "organization_active":
                organization(eid, condition["id"])
            elif kind == "controller":
                district(eid, condition["admin"])
                if condition["government"] is not None:
                    organization(eid, condition["government"])
            elif kind == "person_alive":
                person = condition["id"]
                if person in people:
                    hit(eid, "officeholder", people[person])
                else:
                    orphan["person"][person].add(eid)
            elif kind == "chosen":
                ref, option = condition["event"], condition["option"]
                if ref not in choices:
                    orphan["event"][ref].add(eid)
                elif option not in choices[ref]:
                    orphan["option"][ref + "/" + option].add(eid)
            else:
                raise ValueError(f"Unknown condition: {kind}")
        for option in event["options"]:
            fx = option["effect"]
            if fx["type"] == "market_reserve":
                hit(eid, "market", fx["unit"])
            elif fx["type"] == "procurement":
                organization(eid, fx["organization"])
                if fx["good"] not in goods:
                    orphan["good"][fx["good"]].add(eid)
            elif fx["type"] == "territory":
                change = fx["change"]
                if change["action"] not in {"initialize", "transfer", "secede", "merge"}:
                    raise ValueError(f"Unknown territorial action: {change['action']}")
                for field in ("from", "to", "into"):
                    if field in change:
                        organization(eid, change[field])
                if "existing" in change.get("controller", {}):
                    organization(eid, change["controller"]["existing"])
                for number in change.get("regions", []):
                    district(eid, number)
            elif fx["type"] != "record":
                raise ValueError(f"Unknown effect: {fx['type']}")

    direct = {key for key, channels in hits.items() if {"government", "market"} & channels.keys()}
    seen = {eid for channels in hits.values() for ids in channels.values() for eid in ids}
    native = set(hits)
    active = {key: row for key, row in units.items() if row["active"]}
    native_unlinked = choices.keys() - seen
    context = checked_links(links, choices, units) if links is not None else {}
    for eid, keys in context.items():
        for key in keys:
            hit(eid, "context", key)
    return {
        **coverage(units, hits), "direct": coverage(units, direct),
        "native": coverage(units, native), "active_native": coverage(active, native),
        "active": coverage(active, hits), "context_only_ids": sorted(hits.keys() - native),
        "context_events": len(context), "context_refs": sum(map(len, context.values())),
        "events_without_native_link": sorted(native_unlinked),
        "indirect_only_ids": sorted(native - direct),
        "event_count": len(events), "first_day": min(r["first_day"] for r in events),
        "last_day": max(r["last_day"] for r in events), "events_without_opening_link": sorted(native_unlinked - context.keys()),
        "channel_counts": {kind: sum(kind in channels for channels in hits.values())
                           for kind in ("government", "market", "district", "merchant", "officeholder", "context")},
        "by_polity": {key: {kind: sorted(ids) for kind, ids in channels.items()} for key, channels in hits.items()},
        "founded_organizations": founded,
        "orphan_ids": {kind: {key: sorted(ids) for key, ids in refs.items()} for kind, refs in orphan.items()},
    }


def audit(prior=None):
    units = roster()
    diet = diet_audit(units, prior)
    registry, owners = district_owners()
    doc = read(HIST / "events_1900.json")
    check_originals(doc)
    rows = doc["events"]
    baseline = event_audit(units, rows[:BASE_COUNT], registry, owners)
    events = event_audit(units, rows, registry, owners, read(ROOT / "tools/world_data/wave1_b_chains.json"),
                         links=read(HIST / "events_1900.polities.json"))
    events["baseline"] = {**baseline["native"], "event_count": BASE_COUNT,
                          "active_covered": baseline["active_native"]["covered"],
                          "direct_covered": baseline["direct"]["covered"],
                          "events_without_opening_link": baseline["events_without_opening_link"]}
    events["added_count"] = len(rows) - BASE_COUNT
    events["backfilled_count"] = len(set(baseline["events_without_opening_link"])
                                     - set(events["events_without_opening_link"]))
    ideology = ideology_audit(units, read(HIST / "ideologies_1900.json"), registry, owners)
    both_missing = set(events["missing_ids"]) & set(ideology["missing_ids"])
    other = {r["polity_id"] for r in diet["proposals"]}
    for key, row in units.items():
        row["event_count"] = len({e for ids in events["by_polity"].get(key, {}).values() for e in ids})
        row["ideology_default"] = key in ideology["covered_ids"]
        row["district_overrides"] = len(ideology["overrides_by_polity"].get(key, []))
    return {
        "base": "38ff2cda", "demand_reference": "c812d7d8", "snapshot_date": DAY,
        "roster": {**summarize(units.values()), "inactive_ids": [k for k, u in units.items() if not u["active"]]},
        "polities": units, "diet": diet, "wave1_b_events": events, "wave2_b_ideology": ideology,
        "gaps": {"both_missing_ids": sorted(both_missing), "other_and_both_missing_ids": sorted(other & both_missing),
                 "other_and_both_missing_population": sum(units[k]["population"] for k in other & both_missing),
                 "other_missing_events": sorted(other & set(events["missing_ids"])),
                 "other_missing_ideology": sorted(other & set(ideology["missing_ids"]))},
    }


def markdown(report):
    units, diet, gaps = report["polities"], report["diet"], report["gaps"]
    roster_info = report["roster"]
    events, ideology = report["wave1_b_events"], report["wave2_b_ideology"]
    direct = events["direct"]
    baseline = events["baseline"]
    other = diet["other"]
    reuse, new = diet["actions"]["reuse"], diet["actions"]["new"]
    joint = gaps["other_and_both_missing_ids"]
    joint_pop = gaps["other_and_both_missing_population"]
    channels = events["channel_counts"]
    lines = [
        "# 1900 年饮食提案与事件、意识形态覆盖审计",
        "",
        f"基点 `{report['base']}`。按 [政治名册](../../data/world_map/historical/political_units_1900.json) 的 `id` "
        f"与[经济表](../../data/alpha/historical_world_economy_1900/countries_compact.json) 的 `entity_id` 对齐。"
        f"共 {len(units)} 个单位，{roster_info['population']:,} 人。人口取经济表的 `population_value`。"
        "计数按 ID 去重，覆盖率按单位等权。"
        "[JSON 明细](1900_culture_diet_and_events_audit.json)含全部单位及各自的事件、覆写和空白 ID。",
        "",
        f"开局日 {DAY} 有效 {len(units) - len(roster_info['inactive_ids'])} 个。"
        "东北罗得西亚、西北罗得西亚和南罗得西亚的有效期从 1 月 29 日开始。三者都保留在经济分母内。",
        "",
        "| 统计项 | 覆盖 | 覆盖率 | 空白 |",
        "|---|---:|---:|---:|",
    ]
    for label, section in (("事件扩充前：原生字段", baseline), ("事件直接引用政府或市场", direct),
                           ("事件原生字段含政区等回查", events["native"]),
                           ("事件原生字段：仅开局有效单位", events["active_native"]),
                           ("事件含人工历史索引", events), ("意识形态政体默认值", ideology)):
        lines.append(f"| {label} | {section['covered']}/{section['denominator']} | "
                     f"{section['percent']:.2f}% | {len(section['missing_ids'])} |")
    lines += [
        "",
        f"按开局关联口径，事件与意识形态同时缺失的政体有 {len(gaps['both_missing_ids'])} 个。",
    ]
    if joint:
        largest = sorted(joint, key=lambda k: (-units[k]["population"], k))[:3]
        lines[-1] += f"其中 {len(joint)} 个还使用 `Other`，合计 **{joint_pop:,} 人**。按人口降序列出" + "、".join(
            f"{units[k]['name_zh']}（{units[k]['population']:,}）" for k in largest) + "。"
    lines += [
        "",
        "## 饮食分类",
        "",
        f"[需求审计 c812d7d8](https://github.com/ryoumiyahayato/wwo/blob/c812d7d8/docs/economy/1900_household_and_org_demand_audit.json)"
        "按人口池汇总地区。本次读取 [Region::at 和 staples](../../rust/strategic-host/src/formal_population/profiles.rs)"
        " 的根 ID 分支。只有大清按人口池再分南北，两支均有专门规则。俄罗斯帝国已匹配 `Continental`，"
        "奥斯曼帝国已匹配 `NorthAfrica`。二者均不计入本次提案。",
        "",
        f"`Other` 共 **{other['count']} 个单位、{other['population']:,} 人**。"
        f"现有 {len(diet['existing_profiles'])} 套规则含兜底。建议 {reuse['count']} 个单位（{reuse['population']:,} 人）"
        f"复用 {len(reuse['profiles'])} 套，{new['count']} 个单位（{new['population']:,} 人）"
        f"按 {len(new['profiles'])} 类新增。每个单位只计一次。地区按食物生产和交换区归类，英埃苏丹归入萨赫勒。",
        "",
        "| 地区 | 单位 | 人口 | 复用单位 | 新增单位 |",
        "|---|---:|---:|---:|---:|",
    ]
    for area in diet["areas"]:
        lines.append(f"| {area['area']} | {area['count']} | {area['population']:,} | {area['reuse']} | {area['new']} |")
    lines += [
        f"| **合计** | **{other['count']}** | **{other['population']:,}** | **{reuse['count']}** | **{new['count']}** |",
        "",
        "### 提案的适用范围",
        "",
        "复用表示可从已有主粮组合起算，仍需校准比例。新增表示主粮结构或渔牧依赖差异较大。"
        "组合依据历史地理和食物史推断。后期资料仅辅助识别作物区，不外推 1900 年消费量。"
        "大区内部差异保留在各行。资料码对应文末来源，区域参照不等于逐地当年调查。",
        "",
        "[市场篮子](../../rust/strategic-host/src/formal_population/households.rs)按面包、面粉、稻米、玉米、马铃薯、黑麦分主粮热量。"
        "[商品目录](../../data/alpha/commodity_market_1900.json)没有粟、高粱、苔麸、木薯、山药、芋和大蕉等独立商品。"
        "薯蕉区不能直接用马铃薯代表，渔牧区还需另估鱼、肉、乳和自给量。"
        "提案只涉及饮食。现有地区枚举同时决定燃料、年龄类比和就业结构，后续接入时需分开处理。",
        "",
        "### 逐单位映射",
    ]
    for area in diet["areas"]:
        lines += [
            "", f"#### {area['area']}", "",
            "| 经济单位 | ID | 人口 | 饮食圈 | 建议 | 依据与区域差异 | 资料 |",
            "|---|---|---:|---|---|---|---|",
        ]
        for row in diet["proposals"]:
            if row["area"] != area["area"]:
                continue
            action = "复用" if row["action"] == "reuse" else "新增"
            refs = " ".join(f"[{key}]" for key in row["source_ids"])
            lines.append(f"| {row['name_zh']} | `{row['polity_id']}` | {row['population']:,} | {row['zone']} | "
                         f"{action} `{row['proposed_profile']}` | {row['rationale']} | {refs} |")
    lines += [
        "", "## 事件与意识形态", "",
        f"[Wave 1-B](../../data/world_map/historical/events_1900.json) 共 {events['event_count']} 条事件，"
        f"窗口从 {events['first_day']} 至 {events['last_day']}。统计全部条件和备选效果，未模拟触发或选择。",
        "",
        f"- 扩充前政府或市场直连 {baseline['direct_covered']} 个，计入政区等共 {baseline['covered']} 个，"
        f"其中年初有效 {baseline['active_covered']} 个。原先缺少事件的 {len(baseline['missing_ids'])} 个单位"
        "均在新增事件的原生字段中查到。西属西非和西属几内亚的旧市场 ID 只到 6 月 26 日，"
        "法西划界以签约前核图为响应窗口；三条罗得西亚记录仅用于 1 月 29 日后的事件。",
        f"- 政府组织涉及 {channels['government']} 个单位，市场圈存涉及 {channels['market']} 个。"
        f"去重后 {direct['covered']} 个。采购组织按实际 ID 归类。",
        f"- 按[政区注册表](../../data/world_map/historical/admin_id_registry.json)追到开局归属的有 {channels['district']} 个，"
        f"按开局商号和任职人物分别追到 {channels['merchant']} 和 {channels['officeholder']} 个。"
        "政区回退键取末尾政体 ID。",
        f"- 保留原有 {baseline['event_count']} 条事件及顺序、条件、全部选项，新增 {events['added_count']} 条。"
        "原始目录以规范化 SHA-256 校验。新增事件各自的 `source` 链接为背景史料；"
        "年度报表按所统计的年度编排，响应窗口不是刊行日期。选项、金额和期限是游戏设定，默认记录不扣款。",
        f"- [独立历史索引](../../data/world_map/historical/events_1900.polities.json) 收录 {events['context_events']} 条事件、"
        f"{events['context_refs']} 组事件与政体关联，补齐原缺关联事件 {events['backfilled_count']}/"
        f"{len(baseline['events_without_opening_link'])}。原生字段没有开局关联的事件仍有 "
        f"{len(events['events_without_native_link'])} 条；含索引后为 {len(events['events_without_opening_link'])} 条。",
        "- 索引以 `event_id`、`polity_ids` 连接原文所指的地区、当事方或历史前身，不是 Rust 触发器。"
        "例如 `haiti_occupation` 可按海地查询而不新增资金效果，`maji_maji` 关联德属东非，原圈存仍在桑给巴尔。"
        "不把标题匹配、选项前置关系或宗主国身份当作属地覆盖。",
        f"- 原生字段以政府、市场、政区、商号或任职人物回查；只靠历史索引覆盖 {len(events['context_only_ids'])} 个单位。"
        "开局有效只限定政体分母，并非要求所有事件在元旦触发。统计口径及原空白名单见 JSON 的 "
        "`wave1_b_events.baseline`、`native`、`active_native` 与 `by_polity`。",
        f"- 领土选项定义 {len(events['founded_organizations'])} 个后建组织，见 JSON 的 `founded_organizations`。"
        "按定义解析引用，不增加 1900 分母。检查市场、组织、人物、政区、采购商品、事件选项和"
        "[事件链清单](../../tools/world_data/wave1_b_chains.json)引用。"
        "引用存在不保证分支可达。",
        "",
        f"[Wave 2-B](../../data/world_map/historical/ideologies_1900.json) 有 {ideology['default_rows']} 条政体默认值。"
        f"开局日有效名册覆盖 {ideology['active_covered']}/{ideology['active_count']}，"
        f"另有 {len(ideology['inactive_default_ids'])} 条预设供稍后生效的单位使用。"
        f"开局 {ideology['sovereign_count']} 个独立政体中缺 {len(ideology['sovereign_missing_ids'])} 个。"
        f"{ideology['override_rows']} 条政区覆写归属 {len(ideology['overrides_by_polity'])} 个单位。"
        "按本政体的默认值计覆盖，覆写和宗主国均不能补足缺行。检查政体、覆写归属、政区和来源 ID。",
        "",
        "**运行限制**　本表仅验证数据与 Python 口径。"
        "[Rust 事件测试](../../rust/strategic-host/src/formal_event_chain_tests.rs#L27)仍断言最多 300 条，"
        "扩容后须另行同步测试；本分支未改动 Rust 或运行 Cargo。"
        "[Rust 加载器](../../rust/strategic-host/src/formal_bootstrap/ideology.rs)仅接受开局 53 个独立政体，"
        "会拒绝整份扩充后的目录。原有政体的查询也受影响。",
        "",
    ]
    for label, section in (("事件", events), ("意识形态", ideology)):
        issues = section["orphan_ids"]
        count = sum(len(ids) for ids in issues.values())
        lines.append(f"- {label}孤儿 ID 或归属异常共 {count} 项。" +
                     (f" `{json.dumps(issues, ensure_ascii=False, sort_keys=True)}`" if issues else ""))
    lines += [
        "", "### 空白政体清单", "",
        "下列三组互斥。各项完整清单另见 JSON 中相应的 `missing_ids`。"
        f"在 `Other` 内，事件空白 {len(gaps['other_missing_events'])} 个，意识形态空白 {len(gaps['other_missing_ideology'])} 个。",
    ]
    event_gap, ideology_gap = set(events["missing_ids"]), set(ideology["missing_ids"])
    for title, keys in (("两项均空白", event_gap & ideology_gap), ("仅事件空白", event_gap - ideology_gap),
                        ("仅意识形态空白", ideology_gap - event_gap)):
        lines += ["", f"#### {title}（{len(keys)}）", ""]
        if keys:
            lines.extend(f"- {units[k]['name_zh']} `{k}`" for k in sorted(keys))
        else:
            lines.append("无。")
    lines += [
        "", "## 复算与资料", "",
        "在仓库根目录用 Python 3.10 以上版本运行。默认仅依赖本分支和标准库。"
        "可追加 `--demand-report PATH` 读取 c812d7d8 的需求审计 JSON，逐行核对人口和地区集合。",
        "", "```text", "python tools/audit_1900_culture_diet_and_events.py",
        "python -B tools/test_audit_1900_culture_diet_and_events.py", "```", "",
        "另用已安装 jsonschema 的 Python 运行原始事件与索引校验：", "", "```text",
        "python -B tools/audit_wave1_b.py", "python -B tools/test_wave1_b_events.py", "```", "",
    ]
    sources = diet["sources"]
    lines.extend(f"- [{key}] {sources[key]['title']}" for key in sorted(sources))
    lines.append("")
    lines.extend(f"[{key}]: {sources[key]['url']}" for key in sorted(sources))
    return "\n".join(lines) + "\n"


def render(report):
    return {".json": json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
            ".md": markdown(report)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--demand-report", type=Path, help="c812d7d8 demand JSON for per-unit reconciliation")
    args = parser.parse_args()
    report = audit(read(args.demand_report) if args.demand_report else None)
    if report["wave1_b_events"]["orphan_ids"] or report["wave2_b_ideology"]["orphan_ids"]:
        raise ValueError("Unresolved event / ideology references")
    REPORT.parent.mkdir(parents=True, exist_ok=True)
    for ext, content in render(report).items():
        REPORT.with_suffix(ext).write_text(content, encoding="utf-8", newline="\n")
    print(f"Units: {report['roster']['count']}, Other: {report['diet']['other']}, "
          f"events: {report['wave1_b_events']['covered']}, ideology: {report['wave2_b_ideology']['covered']}")


if __name__ == "__main__":
    main()

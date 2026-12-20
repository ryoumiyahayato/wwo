# V2 九模块：离线出处与原文档案

基线：`7f4f34776ffb34c784225ffb46d69df1125d3619`。此文档只供开发复核，不是游戏加载输入。引用是原数据携带的资料线索，不等于 R3 认定该文献已逐页复核。原文里的编校字样保留在本文件。

## 外交与交通：从运行数据移出的编校记录

以下按原文件与稳定 ID 保留。

### `data/diplomacy_v2/treaties_1900.json`

```json
{
  "scope": "Selected verified instruments still in force 1900-01-01. modeled_from is the scenario's coverage start, not ratification. Null end means no termination scheduled by this opening data, not a perpetual historical claim. Only clauses with represented conditions are executable. No synthetic peacetime embargo/blockade, future alliance, or retroactive claims.",
  "instruments": {
    "anglo_argentine_1825": {
      "references": [
        "https://static.ign.gob.ar/anida/01AYEM/05malv/d_ayem_malv_1825_tratadoamistad_notas_1970.pdf#page=6 — Argentine official treaty collection, article IV"
      ],
      "scope": "United Provinces represented by Argentina. Reciprocal no-higher import duties on like goods of third states within the treaty's scope. No universal fixed tariff or automatic extension to all colonial markets."
    },
    "constantinople_indemnity_1882": {
      "references": [
        "https://legal.un.org/riaa/cases/vol_XI/421-447.pdf#page=16 — Permanent Court of Arbitration, convention art I: 100 annual installments, 350000 Turkish pounds, no interest"
      ],
      "scope": "Documentary sovereign war indemnity only, not Russian private claims and not cash credited to the treasury. The host supplies the reconciled installment ordinal; no invented opening arrears or exchange rate."
    },
    "dual_alliance_1879": {
      "references": [
        "https://avalon.law.yale.edu/19th_century/dualalli.asp — articles I–II"
      ],
      "scope": "Reciprocal obligation against Russian attack or an external attack effectively backed by Russia. Benevolent neutrality alone is not an aid obligation."
    },
    "franco_russian_1892": {
      "references": [
        "https://avalon.law.yale.edu/19th_century/frrumil.asp — convention article 1",
        "https://mek.oszk.hu/07100/07162/pdf/secret02pribuoft.pdf#page=231 — exchange completing acceptance, 1893–94"
      ],
      "scope": "Opening includes the approved 1892 convention, not merely negotiations. Italy attacking France or Austria-Hungary attacking Russia requires German support. Mobilization/consultation is not automatic entry."
    },
    "german_belgian_1891": {
      "references": [
        "https://www.dekamer.be/FLWB/PDF/digidoc/DPS/K3030/K30300172/K30300172.pdf#page=91 — Belgian parliamentary treaty collection, 1891 commercial convention, articles II–III"
      ],
      "scope": "General reciprocal MFN for like goods. Article III specific tariff tables not reconstructed as one percentage; does not extend the German–Luxembourg internal frontier exemption."
    },
    "german_luxembourg_union_1872": {
      "references": [
        "https://anlux.public.lu/dam-assets/pdf-statiques/tableau-tri-ada-2023.pdf#page=3 — Luxembourg customs authority, 1872 renewal",
        "https://history.state.gov/historicaldocuments/frus1919Parisv13/ch12subch2 — later termination of the customs convention of 1872"
      ],
      "scope": "Union-internal ordinary customs duty only for goods in free circulation. This is not an excise waiver or MFN comparator for outside exporters."
    },
    "german_ottoman_1890": {
      "references": [
        "https://pbc.gda.pl/Content/76552/Nr_17.pdf?handler=pdf — Reichs-Gesetzblatt 1891 Nr.17, articles V–VI, XXV and final protocol",
        "https://api.parliament.uk/historic-hansard/commons/1900/may/22/turkey-proposed-increased-duties-on — 8% general reference, not a uniform ceiling for the German schedule"
      ],
      "scope": "German-origin goods into the Ottoman Empire: Art V caps (all imposts included) for specified sugar/flour grades per 100 kg; no fabricated equivalent percentage. Other tariff schedules, excise and monopolies are not inferred. Only comparable general MFN concessions are eligible, not customs-union rates."
    },
    "qing_britain_tariff_1858": {
      "references": [
        "https://worldjpn.net/documents/texts/pw/18581108.T1E.html — tariff rules I–II",
        "https://worldjpn.net/documents/texts/pw/18580626.T1E.html — article LIV",
        "https://history.state.gov/historicaldocuments/frus1922v01/d88 — Chinese delegation on 1858 specific tariff until 1902"
      ],
      "scope": "Rule I: 5% market value only for unenumerated taxable goods, not articles on the specific schedule, exempt goods or every good at its current value. Direction limited to imports into China; no invented commodity classifications. Rules II–III: the foreign treaty-port import duty is waived on flour, butter and soap. Salt imports under this instrument are prohibited. No blanket arms restriction or identical rule for separate frontier conventions."
    },
    "qing_us_tariff_1858": {
      "references": [
        "https://www.govinfo.gov/content/pkg/STATUTE-12/pdf/STATUTE-12-Pg1069.pdf#page=9 — treaty tariff and appended trade rules, Shanghai 8 Nov 1858",
        "https://history.state.gov/historicaldocuments/frus1922v01/d88 — 1858 schedule context"
      ],
      "scope": "United States tariff and Rule 1: only unenumerated taxable imports into China. No Boxer Protocol indemnity in the 1900-01-01 opening. Rules II–III: the foreign treaty-port import duty is waived on flour, butter and soap. Salt imports under this instrument are prohibited. No blanket arms restriction or identical rule for separate frontier conventions."
    },
    "triple_alliance_1891": {
      "references": [
        "https://mjp.univ-perp.fr/traites/1891triplice2.htm — articles II, III, X and XIV; 1902 renewal is a different instrument"
      ],
      "scope": "Article II asymmetric; article III requires two outside great powers, not just two opponents. Article X is a requested, fact-dependent exception. No unrestricted rights of way. 1902 replacement excluded from opening."
    },
    "windsor_1386": {
      "references": [
        "https://history.blog.gov.uk/2016/05/09/historys-unparalleled-alliance-the-anglo-portuguese-treaty-of-windsor-9th-may-1386/ — UK National Archives E 30/310; text and later confirmations"
      ],
      "scope": "England's rights represented by the British sovereign; conservative on-request external defense subset. Not a standing supply, transit or blanket offensive permission."
    }
  }
}
```

### `data/transport_v2/international_rail_1900_expanded.json`

```json
{
  "coordinate_basis": "WGS84 [longitude, latitude]; GeoNames CC BY 4.0 (https://www.geonames.org/; https://creativecommons.org/licenses/by/4.0/). Existing WWO place/gateway/city_detail points preferred; remaining toponyms from GeoNames cities500. Settlement centroids are NOT station, berth, track or parcel coordinates. Modern country codes in node keys disambiguate toponyms only.",
  "distance_basis": "Great-circle km (IUGG mean radius 6371.0088 km), rounded to 0.1 km: endpoint lower bound and sum along the indicated waypoints. Neither is a measured track length, navigable chart, timetable, tariff or freight-capacity claim. Bidirectional topology only; intermediate calls can be omitted.",
  "handling_basis": "Gauge lists describe networks approaching the interchange; not a claim about rails on the exact boundary. 120 min is a uniform gameplay assumption, not an archival dwell time. Same-gauge borders can still have customs delays. Never inherit another gauge at a shared node: require positive transfer handling between differing approach gauges (notably Warsaw). Entity code portuguese_india is a historical label without a distinct baseline economic unit. No automatic market binding.",
  "sources": [
    {
      "id": "wave1_pr",
      "citation": "Commercial Wave 1, transport_v2 PR description",
      "url": "https://github.com/ryoumiyahayato/wwo/pulls?q=is%3Apr+head%3Aparts%2Ftransport-v2-11-cities-wire"
    },
    {
      "id": "sncf",
      "citation": "Archives SNCF, original CIWL contracts and map of the direct Orient Express (continuous from 1889).",
      "url": "https://www.archives.sncf.com/de-lexpress-dorient-a-lorient-express-les-origines-dun-train-mythique/"
    },
    {
      "id": "orient",
      "citation": "CIWL contemporary Paris–Constantinople service poster / timetable, Qatar National Library HC.GM.P.2019.0171.",
      "url": "https://ediscovery.qnl.qa/islandora/object/QNL%3A00047789"
    },
    {
      "id": "orient98",
      "citation": "Reichs-Kursbuch 1898: Paris–Wien–Budapest–Belgrad–Sofia–Constantinopel timetable, facsimile fig. 14.",
      "url": "https://kolonialmarken.de/wp-content/uploads/2022/10/EB_096.pdf#page=23"
    },
    {
      "id": "nord",
      "citation": "SNCB archive Le Rail, Belgian 1897 indicator, Paris/Ostend–Cologne–Berlin–East Prussia–Russia; change of gauge at the frontier.",
      "url": "https://nmbs.adlibhosting.com/Content/GetContent?command=getcontent&server=pdf&value=Bibliotheek%2FPDF%2F2017%2F201706%2FK38664.pdf"
    },
    {
      "id": "bel",
      "citation": "Belgian State Railway account to parliament, international interchange offices, France and the Rhineland, p.53.",
      "url": "https://www.lachambre.be/digidoc/DPS/K2238/K22380722/K22380722.pdf#page=53"
    },
    {
      "id": "de",
      "citation": "Reichs-Eisenbahn-Amt, Uebersichts-Karte der Eisenbahnen Deutschlands, 1899; Herder-Institut map record.",
      "url": "https://dbs.herder-institut.de/karten/list/id/494712066?lang=de"
    },
    {
      "id": "eu",
      "citation": "J. Ravenstein, Eisenbahn- und Dampfschiffrouten-Karte von Europa (1889), ETH-Bibliothek map.",
      "url": "https://www.e-rara.ch/zut/content/titleinfo/19253097"
    },
    {
      "id": "it",
      "citation": "Pozzo, Orario ufficiale delle strade ferrate, March 1899. International tariff and station tables, especially frontier sections (p.71).",
      "url": "https://www.lcartello.it/Orari-pdf/1899_03_Pozzo_ufficiale.pdf#page=71"
    },
    {
      "id": "ch",
      "citation": "Baedeker, Switzerland and adjacent portions, 1885; route tables incl. Pontarlier via Vallorbe and the Gotthard.",
      "url": "https://books.google.com/books/about/Switzerland_and_the_Adjacent_Portions_of.html?id=uhRHAAAAIAAJ"
    },
    {
      "id": "como",
      "citation": "Italy, Regio Ispettorato Generale, Relazione sull'esercizio (1899), prospetto 1 bis: Como–Chiasso; also base international_rail.json.",
      "url": "https://www.trenidicarta.it/archivi/assets/pdf/4/1899_Relazione_sull_esercizio_delle_strade_ferrate.pdf"
    },
    {
      "id": "iberia",
      "citation": "Basque Railway Museum, international Bidasoa services from 1864 and Portbou from 1878; contemporary station and change-of-gauge arrangements.",
      "url": "https://www.docutren.com/historiaferroviaria/Vitoria2012/pdf/4020.pdf"
    },
    {
      "id": "nl",
      "citation": "Liemers Museum, Zevenaar/Emmerich station and 1865 municipal report.",
      "url": "https://levenindeliemers.nl/verhalen-archief/het-grensstation-zevenaar"
    },
    {
      "id": "dk",
      "citation": "Kongeå heritage trail, Vamdrup's pre-1920 frontier station (passengers and freight); Danish–Prussian frontier, not Flensburg in 1900.",
      "url": "https://kongeaastien.dk/article/stationsbyen-vamdrup/"
    },
    {
      "id": "galicia",
      "citation": "Galician Carl Ludwig Railway, printed 1885 timetable: Vienna through Kraków to Podwołoczyska.",
      "url": "https://jbc.bj.uj.edu.pl/Content/123161/PDF/NDIGCZAS003778_1885_006.pdf#page=2"
    },
    {
      "id": "russia",
      "citation": "Guide to rail communications on the western Russian frontier, 1905, listing border contacts and standard-gauge exceptions.",
      "url": "https://mcoecbamcoepwprd01.blob.core.usgovcloudapi.net/library/CavalryArmorJournal/1902-1909/1905Jul_Oct.pdf#page=5"
    },
    {
      "id": "na",
      "citation": "National Railway Publication Co., Official Guide: July 1898 and October 1900, named railway's station table; not a modern road alignment.",
      "url": "https://timetableworld.com/nam-official-guide/"
    },
    {
      "id": "namap",
      "citation": "Matthews, Northrup & Co., official railroad map, USA, Dominion of Canada and Mexico, 1890, Library of Congress.",
      "url": "https://www.loc.gov/item/gm71000843/"
    },
    {
      "id": "cp",
      "citation": "Canadian Pacific Railway Company's Annotated Time Table, corrected March 18 1898; transcontinental routes, border connections and ferry notes.",
      "url": "https://manuals.plus/m/8683bfd6c866f630e846a45ddb762d0b7ea9c70fe9098d5ebd609284b5db8c78.pdf"
    },
    {
      "id": "mx",
      "citation": "National Railroad of Mexico annual report for 1903: conversion from three feet to standard to Mexico City, via Laredo.",
      "url": "https://fraser.stlouisfed.org/files/docs/publications/cfc/cfc_19040416.pdf#page=36"
    },
    {
      "id": "andes",
      "citation": "Chilean National Library, railway engineering account: Antofagasta–Uyuni–Oruro completed by 1892, original gauge 2 ft 6 in.",
      "url": "https://www.bibliotecanacionaldigital.gob.cl/colecciones/BND/00/SM/SM0000609.pdf#page=75"
    },
    {
      "id": "goa",
      "citation": "South Western Railway historical collection, quoting the 1887–88 and 1891–92 Railway Administration Reports; Londa, Castle Rock and Portuguese West of India line.",
      "url": "https://swr.indianrailways.gov.in/uploads/files/1582349171967-Railway%20in%20Goa%20final.pdf"
    },
    {
      "id": "nzasm",
      "citation": "Dutch Nationaal Archief, NZASM archive 2.18.18.02: Johannesburg / Pretoria / Delagoa Bay timetable.",
      "url": "https://www.nationaalarchief.nl/onderzoeken/archief/2.18.18.02?page=12"
    },
    {
      "id": "pretoria",
      "citation": "Thames Star, 25 January 1900, contemporary description of active Delagoa Bay–Pretoria rail/mail link.",
      "url": "https://paperspast.natlib.govt.nz/newspapers/THS19000125.2.3"
    },
    {
      "id": "cape",
      "citation": "Transnet railway chronology, Cape rail network and Cape Town to Bulawayo (1897); opening does not imply unrestricted wartime service.",
      "url": "https://www.transnet.net/RenderPage.aspx?id=4812087"
    },
    {
      "id": "cer",
      "citation": "Manchuria Year Book, railway table: regular operation of Manchouli–Pogranichnaya trunk July 1903.",
      "url": "https://upload.wikimedia.org/wikipedia/commons/3/33/CNTS-00048024127_1_Manchuria%2C_%28The%29%2Cyear_book.pdf#page=178"
    },
    {
      "id": "yalu",
      "citation": "Japan Society of Civil Engineers, original research on the First Yalu Railway Bridge, completed 1911.",
      "url": "https://www.jstage.jst.go.jp/article/jscejseee/76/4/76_I_320/_pdf"
    },
    {
      "id": "transandine",
      "citation": "Archivo Nacional de Chile, receipted final international connection 5 April 1910.",
      "url": "https://www.archivonacional.gob.cl/colecciones/expansion-ferroviaria-en-chile/ferrocarril-trasandino"
    },
    {
      "id": "sudan",
      "citation": "Sudan Government, The Anglo-Egyptian Sudan, vol. I: Halfa–Khartoum North finished 31 December 1899; Aswan–Halfa by steamer.",
      "url": "https://www.gutenberg.org/files/74584/74584-h/74584-h.htm"
    },
    {
      "id": "plate",
      "citation": "The Montevideo Times, 19 Dec 1899, port/mail departures to Buenos Aires by steamer.",
      "url": "https://anaforas.fic.edu.uy/jspui/bitstream/123456789/99884/1/TMT18991219_3151.pdf#page=2"
    }
  ],
  "nodes": {
    "at_arnoldstein": {
      "coordinate_source": "GeoNames cities500"
    },
    "at_linz": {
      "coordinate_source": "city_detail/AT.json"
    },
    "at_salzburg": {
      "coordinate_source": "city_detail/AT.json"
    },
    "at_vienna": {
      "coordinate_source": "gateway_positions"
    },
    "be_brussels": {
      "coordinate_source": "map_identities"
    },
    "be_erquelinnes": {
      "coordinate_source": "city_detail/BE.json"
    },
    "be_liege": {
      "coordinate_source": "city_detail/BE.json"
    },
    "be_mons": {
      "coordinate_source": "city_detail/BE.json"
    },
    "be_mouscron": {
      "coordinate_source": "city_detail/BE.json"
    },
    "be_quievrain": {
      "coordinate_source": "city_detail/BE.json"
    },
    "be_verviers": {
      "coordinate_source": "city_detail/BE.json"
    },
    "bg_plovdiv": {
      "coordinate_source": "city_detail/BG.json"
    },
    "bg_sofia": {
      "coordinate_source": "city_detail/BG.json"
    },
    "bg_svilengrad": {
      "coordinate_source": "city_detail/BG.json"
    },
    "bo_oruro": {
      "coordinate_source": "GeoNames cities500"
    },
    "bo_uyuni": {
      "coordinate_source": "GeoNames cities500"
    },
    "ca_cloverdale": {
      "coordinate_source": "city_detail/CA.json"
    },
    "ca_fort_erie": {
      "coordinate_source": "city_detail/CA.json"
    },
    "ca_hamilton": {
      "coordinate_source": "city_detail/CA.json"
    },
    "ca_montreal": {
      "coordinate_source": "gateway_positions"
    },
    "ca_moose_jaw": {
      "coordinate_source": "city_detail/CA.json"
    },
    "ca_saint_jean_sur_richelieu": {
      "coordinate_source": "city_detail/CA.json"
    },
    "ca_sarnia": {
      "coordinate_source": "city_detail/CA.json"
    },
    "ca_sault_ste_marie": {
      "coordinate_source": "city_detail/CA.json"
    },
    "ca_toronto": {
      "coordinate_source": "map_identities"
    },
    "ca_winnipeg": {
      "coordinate_source": "map_identities"
    },
    "ch_basel": {
      "coordinate_source": "gateway_positions"
    },
    "ch_chiasso": {
      "coordinate_source": "gateway_positions"
    },
    "ch_geneva": {
      "coordinate_source": "city_detail/CH.json"
    },
    "ch_vallorbe": {
      "coordinate_source": "GeoNames cities500"
    },
    "cl_antofagasta": {
      "coordinate_source": "gateway_positions"
    },
    "cl_calama": {
      "coordinate_source": "GeoNames cities500"
    },
    "cz_bohumin": {
      "coordinate_source": "city_detail/CZ.json"
    },
    "cz_decin": {
      "coordinate_source": "city_detail/CZ.json"
    },
    "cz_prague": {
      "coordinate_source": "map_identities"
    },
    "de_aachen": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_bad_bentheim": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_berlin": {
      "coordinate_source": "map_identities"
    },
    "de_dresden": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_emmerich": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_flensburg": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_hamburg": {
      "coordinate_source": "gateway_positions"
    },
    "de_hannover": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_kaldenkirchen": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_karlsruhe": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_koln": {
      "coordinate_source": "gateway_positions"
    },
    "de_munich": {
      "coordinate_source": "map_identities"
    },
    "de_rosenheim": {
      "coordinate_source": "city_detail/DE.json"
    },
    "de_stuttgart": {
      "coordinate_source": "city_detail/DE.json"
    },
    "dk_kolding": {
      "coordinate_source": "city_detail/DK.json"
    },
    "dk_vamdrup": {
      "coordinate_source": "GeoNames cities500"
    },
    "dk_vojens": {
      "coordinate_source": "city_detail/DK.json"
    },
    "es_irun": {
      "coordinate_source": "city_detail/ES.json"
    },
    "es_portbou": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_avricourt": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_bellegarde_sur_valserine": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_cervera_de_la_marenda": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_hautmont": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_hendaye": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_jeumont": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_lille": {
      "coordinate_source": "map_identities"
    },
    "fr_menton": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_modane": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_mulhouse": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_nancy": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_paris": {
      "coordinate_source": "map_identities"
    },
    "fr_pontarlier": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_quievrechain": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_saint_quentin": {
      "coordinate_source": "map_identities"
    },
    "fr_strasbourg": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_tourcoing": {
      "coordinate_source": "GeoNames cities500"
    },
    "fr_valenciennes": {
      "coordinate_source": "map_identities"
    },
    "hu_budapest": {
      "coordinate_source": "gateway_positions"
    },
    "hu_gyor": {
      "coordinate_source": "city_detail/HU.json"
    },
    "in_londa": {
      "coordinate_source": "city_detail/IN.json"
    },
    "in_mormugao": {
      "coordinate_source": "city_detail/IN.json"
    },
    "it_ala": {
      "coordinate_source": "city_detail/IT.json"
    },
    "it_bardonecchia": {
      "coordinate_source": "GeoNames cities500"
    },
    "it_como": {
      "coordinate_source": "gateway_positions"
    },
    "it_cormons": {
      "coordinate_source": "city_detail/IT.json"
    },
    "it_gorizia": {
      "coordinate_source": "city_detail/IT.json"
    },
    "it_pontebba": {
      "coordinate_source": "GeoNames cities500"
    },
    "it_trento": {
      "coordinate_source": "city_detail/IT.json"
    },
    "it_udine": {
      "coordinate_source": "city_detail/IT.json"
    },
    "it_ventimiglia": {
      "coordinate_source": "city_detail/IT.json"
    },
    "it_verona": {
      "coordinate_source": "city_detail/IT.json"
    },
    "lt_kybartai": {
      "coordinate_source": "city_detail/LT.json"
    },
    "lt_vilnius": {
      "coordinate_source": "city_detail/LT.json"
    },
    "mx_ciudad_juarez": {
      "coordinate_source": "city_detail/MX.json"
    },
    "mx_monterrey": {
      "coordinate_source": "city_detail/MX.json"
    },
    "mx_nogales": {
      "coordinate_source": "city_detail/MX.json"
    },
    "mx_nuevo_laredo": {
      "coordinate_source": "city_detail/MX.json"
    },
    "mx_piedras_negras": {
      "coordinate_source": "city_detail/MX.json"
    },
    "mz_maputo": {
      "coordinate_source": "gateway_positions"
    },
    "nl_arnhem": {
      "coordinate_source": "city_detail/NL.json"
    },
    "nl_oldenzaal": {
      "coordinate_source": "city_detail/NL.json"
    },
    "nl_venlo": {
      "coordinate_source": "city_detail/NL.json"
    },
    "nl_zevenaar": {
      "coordinate_source": "city_detail/NL.json"
    },
    "pl_aleksandrow_kujawski": {
      "coordinate_source": "city_detail/PL.json"
    },
    "pl_jaworzno": {
      "coordinate_source": "city_detail/PL.json"
    },
    "pl_krakow": {
      "coordinate_source": "city_detail/PL.json"
    },
    "pl_poznan": {
      "coordinate_source": "city_detail/PL.json"
    },
    "pl_torun": {
      "coordinate_source": "city_detail/PL.json"
    },
    "pl_warsaw": {
      "coordinate_source": "map_identities"
    },
    "rs_belgrade": {
      "coordinate_source": "gateway_positions"
    },
    "rs_nis": {
      "coordinate_source": "city_detail/RS.json"
    },
    "rs_novi_sad": {
      "coordinate_source": "city_detail/RS.json"
    },
    "rs_pirot": {
      "coordinate_source": "city_detail/RS.json"
    },
    "rs_subotica": {
      "coordinate_source": "city_detail/RS.json"
    },
    "rs_zemun": {
      "coordinate_source": "city_detail/RS.json"
    },
    "ru_kaliningrad": {
      "coordinate_source": "city_detail/RU.json"
    },
    "ru_saint_petersburg": {
      "coordinate_source": "gateway_positions"
    },
    "tr_edirne": {
      "coordinate_source": "city_detail/TR.json"
    },
    "tr_istanbul": {
      "coordinate_source": "gateway_positions"
    },
    "ua_lviv": {
      "coordinate_source": "city_detail/UA.json"
    },
    "ua_odesa": {
      "coordinate_source": "map_identities"
    },
    "ua_pidvolochysk": {
      "coordinate_source": "city_detail/UA.json"
    },
    "ua_ternopil": {
      "coordinate_source": "city_detail/UA.json"
    },
    "ua_volochysk": {
      "coordinate_source": "city_detail/UA.json"
    },
    "us_bellingham": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_buffalo": {
      "coordinate_source": "gateway_positions"
    },
    "us_eagle_pass": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_el_paso": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_grand_forks": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_laredo": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_minot": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_nogales": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_plattsburgh": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_port_huron": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_rouses_point": {
      "coordinate_source": "GeoNames cities500"
    },
    "us_saint_albans": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_sault_ste_marie": {
      "coordinate_source": "city_detail/US.json"
    },
    "us_seattle": {
      "coordinate_source": "city_detail/US.json"
    },
    "za_komatipoort": {
      "coordinate_source": "GeoNames cities500"
    },
    "za_pretoria": {
      "coordinate_source": "map_identities"
    }
  },
  "edges": {
    "rail:az_baku__ge_tiflis": {"evidence": "wave1_pr"},
    "rail:br_sao_paulo__br_santos": {"evidence": "wave1_pr"},
    "rail:es_barcelona__es_portbou": {"evidence": "wave1_pr"},
    "rail:ge_tiflis__ge_batumi": {"evidence": "wave1_pr"},
    "rail:it_genoa__it_milan": {"evidence": "wave1_pr"},
    "rail:it_milan__it_como": {"evidence": "wave1_pr"},
    "rail:mm_rangoon__mm_mandalay": {"evidence": "wave1_pr"},
    "rail:nl_rotterdam__nl_arnhem": {"evidence": "wave1_pr"},
    "rail:us_buffalo__us_new_york_city": {"evidence": "wave1_pr"},
    "rail:us_chicago__us_pittsburgh": {"evidence": "wave1_pr"},
    "rail:us_ogden__us_omaha": {"evidence": "wave1_pr"},
    "rail:us_omaha__us_chicago": {"evidence": "wave1_pr"},
    "rail:us_pittsburgh__us_buffalo": {"evidence": "wave1_pr"},
    "rail:us_pittsburgh__us_jersey_city": {"evidence": "wave1_pr"},
    "rail:us_sacramento__us_ogden": {"evidence": "wave1_pr"},
    "rail:us_san_francisco__us_sacramento": {"evidence": "wave1_pr"},
    "rail:fr_paris__be_brussels": {
      "evidence": [
        "bel",
        "nord"
      ],
      "route_note": "Chemin de fer du Nord via Quévy; main French–Belgian postal trunk."
    },
    "rail:be_brussels__de_koln": {
      "evidence": [
        "bel",
        "nord"
      ],
      "route_note": "Herbesthal frontier; Belgian/Rhenish trunk."
    },
    "rail:de_koln__de_berlin": {
      "evidence": [
        "nord",
        "de"
      ],
      "route_note": "Domestic connection of the Nord-Express."
    },
    "rail:fr_lille__be_mouscron": {
      "evidence": [
        "bel"
      ],
      "route_note": "Tourcoing–Mouscron international interchange."
    },
    "rail:fr_valenciennes__be_quievrain": {
      "evidence": [
        "bel"
      ],
      "route_note": "Northern France to Belgian Hainaut via Quiévrain."
    },
    "rail:fr_jeumont__be_erquelinnes": {
      "evidence": [
        "bel"
      ],
      "route_note": "Sambre valley border interchange, separate from Quévy."
    },
    "rail:fr_paris__de_munich": {
      "evidence": [
        "sncf",
        "orient98"
      ],
      "route_note": "The frontier was at Avricourt; Strasbourg already belonged to Germany. Not a modern Franco-German crossing at the Rhine."
    },
    "rail:de_munich__at_vienna": {
      "evidence": [
        "orient98",
        "sncf"
      ],
      "route_note": "Bavarian line into Austria at Salzburg."
    },
    "rail:at_vienna__hu_budapest": {
      "evidence": [
        "orient98",
        "orient"
      ],
      "route_note": "Two halves of the same Dual Monarchy, not an international edge."
    },
    "rail:hu_budapest__rs_belgrade": {
      "evidence": [
        "orient98",
        "orient"
      ],
      "route_note": "Cross Sava from Semlin in Hungary to the Serbian capital."
    },
    "rail:rs_belgrade__bg_sofia": {
      "evidence": [
        "orient98",
        "orient"
      ],
      "route_note": "Via Tsaribrod; Principality of Bulgaria treated as distinct customs territory."
    },
    "rail:bg_sofia__tr_istanbul": {
      "evidence": [
        "orient98",
        "sncf"
      ],
      "route_note": "Via Philippopolis and Ottoman Mustafa Pasha to the city terminus at Sirkeci (coordinates denote towns)."
    },
    "rail:nl_arnhem__de_emmerich": {
      "evidence": [
        "nl",
        "de"
      ],
      "route_note": "Dutch Rhine railway international section."
    },
    "rail:nl_oldenzaal__de_bad_bentheim": {
      "evidence": [
        "de",
        "eu"
      ],
      "route_note": "Almelo–Salzbergen frontier section."
    },
    "rail:nl_venlo__de_kaldenkirchen": {
      "evidence": [
        "de",
        "eu"
      ],
      "route_note": "Lower Rhine interchange."
    },
    "rail:dk_vojens__dk_vamdrup": {
      "evidence": [
        "dk",
        "de"
      ],
      "route_note": "Woyens was on the German side; Vamdrup held the Danish border station."
    },
    "rail:fr_menton__it_ventimiglia": {
      "evidence": [
        "it",
        "eu"
      ],
      "route_note": "Riviera border at Ventimiglia (not modern motorway)."
    },
    "rail:fr_modane__it_bardonecchia": {
      "evidence": [
        "it"
      ],
      "route_note": "Mont Cenis/Fréjus tunnel; Modane customs."
    },
    "rail:ch_chiasso__it_como": {
      "evidence": [
        "como",
        "it"
      ],
      "route_note": "Only crossing inherited from the base catalogue; identity rail:chiasso_como_san_giovanni, not an extra physical line."
    },
    "rail:it_pontebba__at_arnoldstein": {
      "evidence": [
        "it"
      ],
      "route_note": "Old frontier Pontebba–Pontafel; onward through Tarvis."
    },
    "rail:it_udine__it_gorizia": {
      "evidence": [
        "it"
      ],
      "route_note": "Austrian Gorizia (Görz); administrative frontier west of Cormons in 1900."
    },
    "rail:it_verona__it_trento": {
      "evidence": [
        "it"
      ],
      "route_note": "Trentino then Austrian; Ala interchange on Brenner route."
    },
    "rail:fr_hendaye__es_irun": {
      "evidence": [
        "iberia",
        "eu"
      ],
      "route_note": "Bidasoa crossing. Spanish six Castilian feet rounded in mm, not the modern Iberian nominal standard."
    },
    "rail:fr_cervera_de_la_marenda__es_portbou": {
      "evidence": [
        "iberia",
        "eu"
      ],
      "route_note": "Mediterranean change of gauge between France and Spain."
    },
    "rail:ch_geneva__fr_bellegarde_sur_valserine": {
      "evidence": [
        "ch",
        "eu"
      ],
      "route_note": "Geneva–Lyon via Bellegarde; not the later CFF Annemasse link."
    },
    "rail:ch_vallorbe__fr_pontarlier": {
      "evidence": [
        "ch"
      ],
      "route_note": "Via Jougne, not the later Mont d'Or tunnel."
    },
    "rail:ch_basel__fr_mulhouse": {
      "evidence": [
        "ch",
        "de"
      ],
      "route_note": "Mülhausen in German Alsace; crossing into Switzerland north of Basel."
    },
    "rail:de_dresden__cz_prague": {
      "evidence": [
        "de",
        "eu"
      ],
      "route_note": "Saxon–Bohemian Elbe valley at Bodenbach."
    },
    "rail:de_berlin__pl_warsaw": {
      "evidence": [
        "de",
        "russia"
      ],
      "route_note": "Berlin–Warsaw via Thorn and Alexandrowo, connected to the standard-gauge Warsaw–Vienna system."
    },
    "rail:at_vienna__pl_warsaw": {
      "evidence": [
        "russia",
        "eu"
      ],
      "route_note": "Via Oderberg and Granica (Maczki); Vienna Railway standard gauge within Russian Poland."
    },
    "rail:pl_warsaw__ru_saint_petersburg": {
      "evidence": [
        "russia",
        "eu"
      ],
      "route_note": "Internal Warsaw–Petersburg trunk; transfer in Warsaw from the standard-gauge Vienna lines."
    },
    "rail:de_berlin__ru_saint_petersburg": {
      "evidence": [
        "nord",
        "russia"
      ],
      "route_note": "East Prussian Eydtkuhnen–Wirballen/Kybartai transfer. Not an unbroken standard-gauge train."
    },
    "rail:at_vienna__ua_odesa": {
      "evidence": [
        "galicia",
        "eu"
      ],
      "route_note": "Galician railway → Podwołoczyska/Volochysk gauge break → Russian lines to Odessa; intermediate connections may be required."
    },
    "rail:de_hamburg__dk_vojens": {
      "evidence": [
        "de",
        "dk"
      ],
      "route_note": "German Jutland approach to Woyens in 1900."
    },
    "rail:dk_vamdrup__dk_kolding": {
      "evidence": [
        "dk"
      ],
      "route_note": "Danish domestic approach from the old frontier."
    },
    "rail:us_buffalo__ca_toronto": {
      "evidence": [
        "na",
        "namap"
      ],
      "route_note": "International Railway Bridge across the Niagara River (not a ferry)."
    },
    "rail:us_saint_albans__ca_montreal": {
      "evidence": [
        "na",
        "namap"
      ],
      "route_note": "Central Vermont–Grand Trunk connection via St Johns/Richelieu."
    },
    "rail:us_plattsburgh__ca_montreal": {
      "evidence": [
        "na",
        "namap"
      ],
      "route_note": "Delaware & Hudson corridor via the Rouses Point border."
    },
    "rail:us_port_huron__ca_sarnia": {
      "evidence": [
        "na"
      ],
      "route_note": "Grand Trunk St Clair tunnel; not Detroit's later tunnel."
    },
    "rail:us_sault_ste_marie__ca_sault_ste_marie": {
      "evidence": [
        "na",
        "cp"
      ],
      "route_note": "Soo international bridge to Canadian Pacific."
    },
    "rail:us_minot__ca_moose_jaw": {
      "evidence": [
        "cp",
        "na"
      ],
      "route_note": "Soo–CP route via Portal / North Portal."
    },
    "rail:us_grand_forks__ca_winnipeg": {
      "evidence": [
        "cp",
        "namap"
      ],
      "route_note": "Red River Valley via Emerson at the border."
    },
    "rail:us_seattle__ca_cloverdale": {
      "evidence": [
        "na"
      ],
      "route_note": "Via Whatcom and the original New Westminster Southern alignment. The Fraser still required a transfer for central Vancouver; no 1900 rail bridge."
    },
    "rail:us_el_paso__mx_ciudad_juarez": {
      "evidence": [
        "na",
        "namap"
      ],
      "route_note": "Mexican Central at El Paso del Norte / Ciudad Juárez."
    },
    "rail:us_eagle_pass__mx_piedras_negras": {
      "evidence": [
        "na",
        "namap"
      ],
      "route_note": "Mexican International; the Mexican town was Ciudad Porfirio Díaz in 1900."
    },
    "rail:us_nogales__mx_nogales": {
      "evidence": [
        "na",
        "namap"
      ],
      "route_note": "Sonora Railway junction at Ambos Nogales."
    },
    "rail:us_laredo__mx_monterrey": {
      "evidence": [
        "na",
        "mx"
      ],
      "route_note": "Mexican National narrow gauge from the Laredo complex; 1903 conversion excluded. Incoming US standard-gauge traffic requires handling."
    },
    "rail:cl_antofagasta__bo_oruro": {
      "evidence": [
        "andes"
      ],
      "route_note": "Antofagasta and Bolivia Railway via Ollagüe to the Altiplano. Not the later metric gauge."
    },
    "rail:in_londa__in_mormugao": {
      "evidence": [
        "goa"
      ],
      "route_note": "British India to Portuguese India via Castle Rock and the Ghats; period metre gauge."
    },
    "rail:mz_maputo__za_pretoria": {
      "evidence": [
        "nzasm",
        "pretoria"
      ],
      "route_note": "Delagoa Bay to Pretoria; attested wartime neutral-port service, not a guarantee of reserved freight."
    }
  },
  "excluded": {
    "cer_west": {
      "evidence": "cer",
      "note": "Regular through traffic on the Chinese Eastern was not an opening-day service."
    },
    "cer_east": {
      "evidence": "cer",
      "note": "Construction frontier; do not infer a through connection from local works trains."
    },
    "yalu": {
      "evidence": "yalu",
      "note": "No international rail bridge at scenario opening."
    },
    "transandine": {
      "evidence": "transandine",
      "note": "Lines approaching the Andes are not the completed international crossing."
    },
    "rio_plata": {
      "evidence": "plate",
      "note": "Steamers documented; no cross-estuary rail edge."
    },
    "nile": {
      "evidence": "sudan",
      "note": "Khartoum North–Halfa local line existed; Nile steamers connect Egyptian and Sudanese railheads. No continuous Cairo–Sudan railway."
    },
    "cape_rand": {
      "evidence": "cape",
      "note": "Prewar infrastructure was not proof of unrestricted civilian through service during the South African War. No dispatch edge."
    },
    "cape_rhodesia": {
      "evidence": "cape",
      "note": "Network opened 1897 but Mafeking siege interrupts the through route at game opening."
    },
    "fraser": {
      "evidence": "na",
      "note": "Do not connect two rail networks over the Fraser by a fictitious 1900 railway bridge."
    }
  }
}
```

### `data/transport_v2/maritime_corridors_1900.json`

```json
{
  "coordinate_basis": "WGS84 [longitude, latitude]; GeoNames CC BY 4.0 (https://www.geonames.org/; https://creativecommons.org/licenses/by/4.0/). Existing WWO place/gateway/city_detail points preferred; remaining toponyms from GeoNames cities500. Settlement centroids are NOT station, berth, track or parcel coordinates. Modern country codes in node keys disambiguate toponyms only.",
  "distance_basis": "Great-circle km (IUGG mean radius 6371.0088 km), rounded to 0.1 km: endpoint lower bound and sum along the indicated waypoints. Neither is a measured track length, navigable chart, timetable, tariff or freight-capacity claim. Bidirectional topology only; intermediate calls can be omitted.",
  "handling_basis": "Historical service corridors, not proof of freight slots. Ocean turning points are schematic geometry only. Connecting edges may require a different vessel. Junctions do not convey rights to load or dispatch.",
  "sources": [
    {
      "id": "wave1_pr",
      "citation": "Commercial Wave 1, transport_v2 PR description",
      "url": "https://github.com/ryoumiyahayato/wwo/pulls?q=is%3Apr+head%3Aparts%2Ftransport-v2-11-cities-wire"
    },
    {
      "id": "post",
      "citation": "Reichspostamt, Karte der grossen Postdampfschifflinien im Weltpostverkehr, 1899, routes on the German Imperial Post map.",
      "url": "https://www.davidrumsey.com/luna/servlet/detail/RUMSEY~8~1~356421~90123334"
    },
    {
      "id": "times",
      "citation": "The Times Atlas 1900, commercial routes, insets: West Indies, western European and Mediterranean steamships.",
      "url": "https://www.davidrumsey.com/luna/servlet/detail/RUMSEY~8~1~253732~5519192"
    },
    {
      "id": "cunard",
      "citation": "Cunard's sailing advertisement, New-York Tribune, 15 Nov 1899: New York, Queenstown, Liverpool.",
      "url": "https://tile.loc.gov/storage-services/service/ndnp/dlc/batch_dlc_lotus_ver02/data/sn83030214/00175037093/1899111501/0298.pdf"
    },
    {
      "id": "channel",
      "citation": "CIWL and channel rail operators' contemporary timetable/poster at Qatar National Library (London–Paris).",
      "url": "https://ediscovery.qnl.qa/islandora/object/QNL%3A00047789"
    },
    {
      "id": "po",
      "citation": "New South Wales Parliamentary Papers, postal packet contract arrangements via Brindisi–Aden, Indian and China mails (p. 6).",
      "url": "https://files.parliament.nsw.gov.au/fileapi/ParlFiles/GetArtifact/PA000585_025.pdf?serverRelativeUrl=%2Fhistorictabledpapers%2Ffiles%2F119137%2FPA000585_025.pdf#page=6"
    },
    {
      "id": "china",
      "citation": "The China Mail, 16 Nov 1898, steamship sailing advertisements naming Suez, Aden, Colombo, Singapore and Far East calls.",
      "url": "https://hkintexts.histsyn.com/series/histsyn-china-mail-engine/items/1898-11-16?p=3"
    },
    {
      "id": "empress",
      "citation": "Canadian Pacific Railway's contemporary advertisement, British Columbia Mining Record, December 1899, named ports of call.",
      "url": "https://upload.wikimedia.org/wikipedia/commons/5/5e/British_Columbia_Mining_Record_%28IA_britishcolumbidec1899victuoft%29.pdf#page=16"
    },
    {
      "id": "cape",
      "citation": "US Public Health Reports, 30 March 1900, contemporary report with Union/Castle itinerary, Madeira to the Cape and Natal.",
      "url": "https://stacks.cdc.gov/view/cdc/66610/cdc_66610_DS1.pdf#page=44"
    },
    {
      "id": "psnc",
      "citation": "Pacific Steam Navigation Company, published itinerary, Montevideo Times, 18 February 1899, north and southbound port calls.",
      "url": "https://anaforas.fic.edu.uy/jspui/bitstream/123456789/96943/1/TMT18990218_2906.pdf#page=2"
    },
    {
      "id": "plate",
      "citation": "Montevideo Times 19 Dec 1899, departures for Buenos Aires; waterborne River Plate leg, not a railway.",
      "url": "https://anaforas.fic.edu.uy/jspui/bitstream/123456789/99884/1/TMT18991219_3151.pdf#page=2"
    },
    {
      "id": "panamail",
      "citation": "Panama Railroad Steamship Line, sailing notice 1 May 1900: New York, Colón and rail transfer to separate Pacific steamers from Panama.",
      "url": "https://tile.loc.gov/storage-services/service/rbc/rbpe/rbpe13/rbpe131/13100100/13100100.pdf"
    },
    {
      "id": "pancanal",
      "citation": "Panama Canal Authority, official opening on 15 August 1914.",
      "url": "https://pancanal.com/en/end-of-the-construction/"
    }
  ],
  "nodes": {
    "ar_buenos_aires": {
      "coordinate_source": "map_identities"
    },
    "au_port_adelaide": {
      "coordinate_source": "GeoNames cities500"
    },
    "br_recife": {
      "coordinate_source": "gateway_positions"
    },
    "br_rio_de_janeiro": {
      "coordinate_source": "map_identities"
    },
    "br_salvador": {
      "coordinate_source": "gateway_positions"
    },
    "ca_vancouver": {
      "coordinate_source": "gateway_positions"
    },
    "ca_victoria": {
      "coordinate_source": "city_detail/CA.json"
    },
    "cl_coronel": {
      "coordinate_source": "GeoNames cities500"
    },
    "cl_punta_arenas": {
      "coordinate_source": "GeoNames cities500"
    },
    "cl_talcahuano": {
      "coordinate_source": "GeoNames cities500"
    },
    "cl_valparaiso": {
      "coordinate_source": "map_identities"
    },
    "cn_shanghai": {
      "coordinate_source": "gateway_positions"
    },
    "ec_guayaquil": {
      "coordinate_source": "gateway_positions"
    },
    "eg_port_said": {
      "coordinate_source": "map_identities"
    },
    "eg_suez": {
      "coordinate_source": "GeoNames cities500"
    },
    "es_santa_cruz_de_tenerife": {
      "coordinate_source": "city_detail/ES.json"
    },
    "fr_calais": {
      "coordinate_source": "map_identities"
    },
    "fr_marseille": {
      "coordinate_source": "map_identities"
    },
    "gb_dover": {
      "coordinate_source": "map_identities"
    },
    "gb_liverpool": {
      "coordinate_source": "gateway_positions"
    },
    "gb_southampton": {
      "coordinate_source": "gateway_positions"
    },
    "hk_hong_kong": {
      "coordinate_source": "map_identities"
    },
    "ie_cobh": {
      "coordinate_source": "city_detail/IE.json"
    },
    "in_mumbai": {
      "coordinate_source": "gateway_positions"
    },
    "it_brindisi": {
      "coordinate_source": "city_detail/IT.json"
    },
    "jp_kobe": {
      "coordinate_source": "gateway_positions"
    },
    "jp_nagasaki": {
      "coordinate_source": "gateway_positions"
    },
    "jp_yokohama": {
      "coordinate_source": "gateway_positions"
    },
    "lk_colombo": {
      "coordinate_source": "city_detail/LK.json"
    },
    "mz_maputo": {
      "coordinate_source": "gateway_positions"
    },
    "pa_colon": {
      "coordinate_source": "city_detail/PA.json"
    },
    "pa_panama_city": {
      "coordinate_source": "city_detail/PA.json"
    },
    "pt_funchal": {
      "coordinate_source": "city_detail/PT.json"
    },
    "pt_lisbon": {
      "coordinate_source": "gateway_positions"
    },
    "sg_singapore": {
      "coordinate_source": "city_detail/SG.json"
    },
    "us_new_york_city": {
      "coordinate_source": "city_detail/US.json"
    },
    "uy_montevideo": {
      "coordinate_source": "map_identities"
    },
    "ye_aden": {
      "coordinate_source": "gateway_positions"
    },
    "za_cape_town": {
      "coordinate_source": "map_identities"
    },
    "za_durban": {
      "coordinate_source": "map_identities"
    },
    "za_east_london": {
      "coordinate_source": "GeoNames cities500"
    },
    "za_gqeberha": {
      "coordinate_source": "gateway_positions"
    }
  },
  "edges": {
    "sea:az_baku__ru_astrakhan": {"evidence": "wave1_pr"},
    "sea:br_santos__br_rio_de_janeiro": {"evidence": "wave1_pr"},
    "sea:cn_chongqing__cn_yichang": {"evidence": "wave1_pr"},
    "sea:cn_hankou__cn_shanghai": {"evidence": "wave1_pr"},
    "sea:cn_yichang__cn_hankou": {"evidence": "wave1_pr"},
    "sea:cu_havana__us_new_orleans": {"evidence": "wave1_pr"},
    "sea:cu_havana__us_new_york_city": {"evidence": "wave1_pr"},
    "sea:es_barcelona__fr_marseille": {"evidence": "wave1_pr"},
    "sea:es_barcelona__pt_lisbon": {"evidence": "wave1_pr"},
    "sea:ge_batumi__tr_istanbul": {"evidence": "wave1_pr"},
    "sea:it_genoa__fr_marseille": {"evidence": "wave1_pr"},
    "sea:mm_rangoon__in_kolkata": {"evidence": "wave1_pr"},
    "sea:mm_rangoon__mm_mandalay": {"evidence": "wave1_pr"},
    "sea:mm_rangoon__sg_singapore": {"evidence": "wave1_pr"},
    "sea:nl_rotterdam__de_koln": {"evidence": "wave1_pr"},
    "sea:nl_rotterdam__pt_lisbon": {"evidence": "wave1_pr"},
    "sea:nl_rotterdam__us_new_york_city": {"evidence": "wave1_pr"},
    "sea:ph_manila__hk_hong_kong": {"evidence": "wave1_pr"},
    "sea:ph_manila__jp_kobe": {"evidence": "wave1_pr"},
    "sea:tr_istanbul__eg_port_said": {"evidence": "wave1_pr"},
    "sea:us_san_francisco__jp_yokohama": {"evidence": "wave1_pr"},
    "sea:gb_liverpool__ie_cobh": {
      "evidence": [
        "cunard"
      ],
      "route_note": "Cunard; Liverpool and Queenstown packet calls"
    },
    "sea:ie_cobh__us_new_york_city": {
      "evidence": [
        "cunard"
      ],
      "route_note": "Cunard Atlantic packet"
    },
    "sea:gb_dover__fr_calais": {
      "evidence": [
        "channel",
        "times"
      ],
      "route_note": "Channel steamer; disembarkation, not a rail tunnel"
    },
    "sea:gb_southampton__pt_funchal": {
      "evidence": [
        "cape"
      ],
      "route_note": "Union / Castle southbound, outward stop Madeira"
    },
    "sea:pt_funchal__es_santa_cruz_de_tenerife": {
      "evidence": [
        "cape"
      ],
      "route_note": "Madeira–Teneriffe"
    },
    "sea:es_santa_cruz_de_tenerife__za_cape_town": {
      "evidence": [
        "cape"
      ],
      "route_note": "South Atlantic trunk to Cape Table Bay"
    },
    "sea:za_cape_town__za_gqeberha": {
      "evidence": [
        "cape"
      ],
      "route_note": "South coast eastbound around Cape Agulhas, intermediate calls omitted"
    },
    "sea:za_gqeberha__za_east_london": {
      "evidence": [
        "cape"
      ],
      "route_note": "Port Elizabeth–East London"
    },
    "sea:za_east_london__za_durban": {
      "evidence": [
        "cape"
      ],
      "route_note": "Cape–Natal traffic"
    },
    "sea:za_durban__mz_maputo": {
      "evidence": [
        "cape"
      ],
      "route_note": "Natal–Delagoa Bay"
    },
    "sea:fr_marseille__eg_port_said": {
      "evidence": [
        "times",
        "china"
      ],
      "route_note": "Mediterranean line to the Suez gateway, intermediate port calls possible"
    },
    "sea:it_brindisi__eg_port_said": {
      "evidence": [
        "po",
        "post"
      ],
      "route_note": "P&O mail trunk from the Italian rail connection"
    },
    "sea:eg_port_said__eg_suez": {
      "evidence": [
        "china",
        "times"
      ],
      "route_note": "Suez Canal passage, two termini not a mileage tariff"
    },
    "sea:eg_suez__ye_aden": {
      "evidence": [
        "china",
        "po"
      ],
      "route_note": "Red Sea and Bab-el-Mandeb"
    },
    "sea:ye_aden__in_mumbai": {
      "evidence": [
        "po",
        "post"
      ],
      "route_note": "Bombay branch of the India mails"
    },
    "sea:ye_aden__lk_colombo": {
      "evidence": [
        "po",
        "china"
      ],
      "route_note": "Red Sea to Ceylon trunk"
    },
    "sea:lk_colombo__sg_singapore": {
      "evidence": [
        "china",
        "post"
      ],
      "route_note": "Strait of Malacca route, not south of Sumatra"
    },
    "sea:sg_singapore__hk_hong_kong": {
      "evidence": [
        "china",
        "post"
      ],
      "route_note": "South China Sea trunk"
    },
    "sea:hk_hong_kong__cn_shanghai": {
      "evidence": [
        "empress",
        "post"
      ],
      "route_note": "China coast; Shanghai river approach"
    },
    "sea:cn_shanghai__jp_nagasaki": {
      "evidence": [
        "empress"
      ],
      "route_note": "Empress China–Japan leg"
    },
    "sea:jp_nagasaki__jp_kobe": {
      "evidence": [
        "empress"
      ],
      "route_note": "Via Shimonoseki and the Inland Sea"
    },
    "sea:jp_kobe__jp_yokohama": {
      "evidence": [
        "empress"
      ],
      "route_note": "Kii Channel and ocean passage to Tokyo Bay"
    },
    "sea:jp_yokohama__ca_victoria": {
      "evidence": [
        "empress",
        "post"
      ],
      "route_note": "Canadian Pacific trans-Pacific service; use antimeridian not planar longitude difference"
    },
    "sea:ca_victoria__ca_vancouver": {
      "evidence": [
        "empress"
      ],
      "route_note": "Canadian passenger/mail connection in British Columbia"
    },
    "sea:br_recife__br_salvador": {
      "evidence": [
        "psnc"
      ],
      "route_note": "Pernambuco to Bahia"
    },
    "sea:br_salvador__br_rio_de_janeiro": {
      "evidence": [
        "psnc"
      ],
      "route_note": "Bahia to Rio"
    },
    "sea:br_rio_de_janeiro__uy_montevideo": {
      "evidence": [
        "psnc"
      ],
      "route_note": "South Atlantic to River Plate"
    },
    "sea:uy_montevideo__ar_buenos_aires": {
      "evidence": [
        "plate",
        "psnc"
      ],
      "route_note": "Steam service on the estuary; not a through railway"
    },
    "sea:uy_montevideo__cl_punta_arenas": {
      "evidence": [
        "psnc"
      ],
      "route_note": "River Plate–Sandy Point, east entrance Strait of Magellan"
    },
    "sea:cl_punta_arenas__cl_coronel": {
      "evidence": [
        "psnc"
      ],
      "route_note": "West via Strait of Magellan, not Panama"
    },
    "sea:cl_coronel__cl_talcahuano": {
      "evidence": [
        "psnc"
      ],
      "route_note": "Chilean coast ports"
    },
    "sea:cl_talcahuano__cl_valparaiso": {
      "evidence": [
        "psnc"
      ],
      "route_note": "Chilean coast to Valparaiso"
    },
    "sea:us_new_york_city__pa_colon": {
      "evidence": [
        "panamail"
      ],
      "route_note": "Atlantic-side Panama Railroad Steamship Line; cargo changes mode at Colón"
    },
    "sea:pa_panama_city__ec_guayaquil": {
      "evidence": [
        "panamail"
      ],
      "route_note": "Separate Pacific steamers; Panama rail transfer is not a canal"
    },
    "sea:pt_lisbon__br_recife": {
      "evidence": [
        "psnc"
      ],
      "route_note": "Lisbon–Pernambuco"
    },
    "sea:lk_colombo__au_port_adelaide": {
      "evidence": [
        "po",
        "post"
      ],
      "route_note": "Australian mail trunk via the Indian Ocean and south of Cape Leeuwin to Gulf St Vincent; intermediate calls omitted."
    }
  },
  "excluded": {
    "panama_canal": {
      "evidence": "pancanal",
      "note": "Official opening 1914-08-15. Atlantic and Pacific services were linked by railway across Colombian Panama; no sea edge at game opening."
    }
  }
}
```
## events_v2、culture_v2：迁移原值

基线 7f4f34776ffb34c784225ffb46d69df1125d3619。事件来源字段按链 ID；文化圈和信仰下的值为各条目原 scope_note；event_copy 按事件 ID。原值只供追溯。

```json
{
  "events_v2": {
    "yangtze": {
      "source": "https://history.state.gov/historicaldocuments/frus1900/d294",
      "source_title": "刘坤一、张之洞致伍廷芳电，1900（FRUS）",
      "historical_context": "东南督抚就长江地区保护通商和不干涉交换照会；是否兑现取决于地方秩序与执行能力。"
    },
    "british_reconstruction": {
      "source": "https://api.parliament.uk/historic-hansard/commons/1902/jun/02/south-african-war-terms-of-peace",
      "source_title": "英国下院：South African War—Terms of Peace，1902",
      "historical_context": "和约以复业、地方委员会和有条件拨款处理战后恢复；承诺金额不是凭空到手的资金。"
    },
    "preference": {
      "source": "https://api.parliament.uk/historic-hansard/commons/1902/jun/05/preferential-tariffs-for-empire-products",
      "source_title": "英国下院：Preferential Tariffs for Empire Products，1902",
      "historical_context": "殖民地总理会议前，议员已要求说明帝国内关税优惠的谈判权限。"
    },
    "manchuria": {
      "source": "https://history.state.gov/historicaldocuments/frus1905/d915",
      "source_title": "朴次茅斯和约文本，FRUS 1905",
      "historical_context": "和约涉及满洲铁路权益与商用原则；数据只模拟谈判，不预定任何一方胜败。"
    },
    "duma": {
      "source": "https://history.state.gov/historicaldocuments/frus1905/d805",
      "source_title": "帝国十月宣言，驻俄使馆译本，1905",
      "historical_context": "宣言提出公民自由及国家杜马参与立法；宣布与实际行使权力并非一事。"
    },
    "morocco": {
      "source": "https://wwws.loc.gov/law/help/us-treaties/bevans/m-ust000001-0464.pdf",
      "source_title": "阿尔赫西拉斯会议总议定书：银行、税收与公共工程",
      "historical_context": "会议将财政、海关和银行组织列入商议；会议本身不能替国库生成现金。"
    },
    "balkan": {
      "source": "https://history.state.gov/historicaldocuments/frus1913/d76",
      "source_title": "驻希腊使节关于争议、仲裁与和会的报告，1913",
      "historical_context": "地区各方争议涉及边界划定与仲裁；并非某个日子一到就必然爆发冲突。"
    },
    "canal": {
      "source": "https://avalon.law.yale.edu/20th_century/pan001.asp",
      "source_title": "1903 年美巴地峡运河公约，关于建设、经营及卫生的条款",
      "historical_context": "条约涉及工程权限和卫生责任，不表示线路已竣工、投运或有收费权即刻到账。"
    },
    "mexico": {
      "source": "https://inehrm.gob.mx/work/recursos/ExpedientesDigitales/DOCS_010/Documento12.pdf",
      "source_title": "《圣路易斯计划》原文（INEHRM 收藏），1910",
      "historical_context": "反连任选举纲领与地方申诉提供语境；选举改革须由本局实际政体条款证明。"
    },
    "sichuan": {
      "source": "https://history.state.gov/historicaldocuments/frus1912/d23",
      "source_title": "美国驻京使馆关于四川保路与税款的电报，1911",
      "historical_context": "四川的铁路筹资争议牵动地方权益和税收；财政、地方代表与民生决定分支。"
    },
    "ny_credit": {
      "source": "https://fraser.stlouisfed.org/files/docs/publications/comp/1900s/1907/compcurr_1907.pdf",
      "source_title": "美国货币监理署 1907 年报告，关于清算所与信用紧张",
      "historical_context": "清算受压与兑付困难须分别查证，历史上使用的清算凭证不在此生成新货币。"
    },
    "andes": {
      "source": "https://legal.un.org/riaa/cases/vol_IX/37-49.pdf",
      "source_title": "安第斯边界仲裁裁决，1902，联合国《国际仲裁裁决汇编》",
      "historical_context": "阿智边界争议经仲裁划界；地图、界桩与地方行政不是同一项事实。"
    },
    "australia": {
      "source": "https://www.legislation.gov.au/C1902A00014/asmade",
      "source_title": "澳大利亚联邦 Customs Tariff 1902，原始颁布文本",
      "historical_context": "联邦统一关税的制度背景有明文可查；游戏分支视实际权限、税争和收入而定。"
    }
  },
  "culture_v2": {
    "calibration": {
      "weight_basis": "10000 为中性消费权重；这是游戏校准，不是历史人均量、禁令、民族性格或任何个人行为的测量。未列商品不变。地方价格与可得性仍由既有消费系统决定。",
      "scope": "政治单位仅说明局部社群存在，不指派国民身份、成员关系、排他边界或信仰。不推定禁忌，须显式选择实际遵守的规约；食物来源不明时返回待核。宗教普查分类是组织归类，不是戒律执行率。",
      "affinity_basis": "对角线10000；未有校准依据的跨组中性5000。5500只表示示例社群有共享语言、往来组织或礼仪网络的游戏初值，不是政治好恶、缔约概率或个人人格。实际接触与履约史另算。",
      "sources": [
        "data/alpha/commodity_market_1900.json",
        "data/world_map/historical/political_units_1900.json",
        "data/historical_population_1900/opening_social_v42.json",
        "docs/economy/1900_culture_diet_and_events_audit.md",
        "https://www.unesco.org/en/articles/turkish-coffee-not-just-drink-culture",
        "https://quran.com/al-maidah/3",
        "https://quran.com/en/al-maidah/90"
      ],
      "matrix_links": [
        "英裔自治领圈与北美圈：相交的加拿大英语市场和跨大西洋出版网络。",
        "华北与江南华南圈：共享书面交流与部分同乡／商贸网络。",
        "两个新教分类：部分宗派、教会与出版网络相交。",
        "苏菲教团与逊尼、什叶分别有重叠；不是彼此敌意或宗派份额。"
      ],
      "census_scope": "按 v42 全部87个宗教原文标签列出。null 表示未细分、混列或无对应层级；总称穆斯林／佛教徒不拆分教派。保留原标签和未知人数，不把混合项当成可相加的新人口。"
    },
    "spheres": {
      "british_dominions": "不列颠及澳、新、加拿大的部分英语社区，非各殖民地全体居民。",
      "francophone_west": "法国、瓦隆、瑞士法语区等；语言圈不是政体分类。",
      "germanic_central": "德意志、奥地利、瑞士部分地区与低地工业区；城市与乡村篮子可不同。",
      "nordic": "北欧与北大西洋沿岸；鱼、乳制品与进口咖啡按地区供给决定。",
      "mediterranean_south": "南欧沿海及内陆，不把希腊语或正教归为拉丁语或公教。",
      "east_slavic": "俄罗斯欧洲部分及今乌克兰、白俄罗斯的多种地方市场。",
      "central_east_balkans": "波兰诸分区、中欧与巴尔干的部分市场，混居地区不得整省单配。",
      "north_american": "美国各区域与加拿大部分铁路拓殖区，与前一英语圈可重叠。",
      "latin_american": "墨西哥、中南美洲部分农牧区与城镇；玉米、可可与牛肉并非各地同时主食。",
      "north_china": "直鲁豫晋陕甘等旱作区，与南方稻作篮子分开。",
      "south_china_diaspora": "长江中下游、闽粤与部分南洋华人社群。",
      "inner_asian": "草原牧区、绿洲与高原社区的合并分组；牧区篮子不套在所有定居农户。",
      "meiji_japan": "明治日本本土部分稻作、渔业与城镇市场。",
      "korean_peninsula": "半岛各地的水田、旱作区及沿海市场；非仅两班家庭。",
      "south_asian": "印度次大陆部分稻麦产区及土邦；并非单一语言、信仰或膳食。",
      "southeast_asian": "暹罗、越南、爪哇、菲律宾等地区，示例不表示全部人口使用同一篮子。",
      "mena_bazaar": "奥斯曼城镇、埃及、波斯与马格里布的部分市场；茶与咖啡按地方分化。",
      "subsaharan": "涵盖彼此差异很大的西非、东非及南非部分地区。仅列现有商品；不把木薯、山药或高粱冒充马铃薯。"
    },
    "faiths": {
      "roman_catholic": "罗马公教礼仪与斋期习惯；具体斋日、豁免与地区风俗另判。",
      "eastern_orthodox": "东正教与部分旧礼仪社群；斋期鱼油有特许日，不以鱼油为普遍可食。",
      "mainline_protestant": "部分教会的印刷读物需求，并非自动识字或禁食。",
      "revival_temperance": "须已知当地社群参与节酒活动；宗派名称不能证明个人戒酒。",
      "sunni": "逊尼社群遍布多国；总称穆斯林的普查数据不自动归入本类。",
      "shia": "波斯与奥斯曼治下美索不达米亚等地部分社群。",
      "sufi_orders": "跨宗派教团网络，可与逊尼／什叶身份重叠；不是可以重复累计的人口数或消费倍数。",
      "judaism": "洁食实践须明确；排除猪肉仅是必要条件，不能证明其他肉类已经取得洁食认证。",
      "hindu": "乳豆类与斋食选择依地区、群体与家庭；不能假定所有信众都素食。",
      "theravada": "暹罗、缅甸、锡兰等地部分社群；泛称佛教的普查标签不自动认定上座部。",
      "chinese_ritual": "宗祠与家庭祭礼可与其他传统重叠，只在有观测的祭期应用。",
      "shinto": "明治神社祭礼，不把参拜等同排他的个人信教；无独立清酒商品，不以烈酒替代普通清酒。",
      "sikh": "旁遮普等地的锡克社群；禁烟约束仅对明确遵守者生效。",
      "local_and_secular": "设计合并项，不等于传统信仰与无宗教相同。保留原始普查标签；不假定任何共同饮食或礼仪。"
    }
  },
  "event_copy": {
    "preference.strain": {
      "text": "已有顺差的行业愿意以长期销路换取协商，但不能代替对方签字。"
    },
    "manchuria.agenda": {
      "text": "谈判代表交换经营权和通商条款的抄本。未有签署，不能先改铁路归属。"
    },
    "manchuria.accord": {
      "text": "紧张度回落，代表转谈民用贸易；协商不等于自动移交任何线路。"
    },
    "duma.strain": {
      "text": "有效的议事条款已经落实；代表要用新权力审阅财政，而非自动更名政府。"
    },
    "balkan.strain": {
      "text": "尚未得到可共同承认的边界；代表不能凭一纸议案割让城镇。"
    },
    "andes.accord": {
      "text": "技术争议已清，边市可以提出通商安排，但不能由一方自行宣称协定生效。"
    },
    "australia.strain": {
      "text": "本期支出超过收入，港务代表要求先查分账再谈优惠，不能倒填税收。"
    },
    "yangtze.accord": {
      "text": "地方秩序与财政尚能支持协商。此时不替玩家宣布全国性危机。"
    },
    "canal.accord": {
      "text": "卫生欠项已清，下一笔是复核勘验服务；没有完工事实就不开放航道。",
      "title": "工程复核而非自动通航"
    },
    "sichuan.accord": {
      "text": "税收无缺口，且当地粮食供给稳定，可以谈公开账本的改革，不强迫发生革命。"
    },
    "ny_credit.strain": {
      "text": "实际停兑使会谈更急。任何支出仍须来自现存、可支用的账户。"
    },
    "ny_credit.accord": {
      "text": "能够继续兑付的机构不应被写成已经倒闭，账上逾期事项仍待核实。"
    },
    "australia.accord": {
      "text": "收支未见缺口，关署仍须向贸易商解释新的归类；公示不产生额外货物。"
    },
    "mexico.accord": {
      "options.local.label": "为待核卷宗安排审计"
    }
  }
}
```

## 政体与交涉

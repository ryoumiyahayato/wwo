# 730 日国家交易准备金核查：保留现行规则

**结论：现有证据不支持把国家 gold 准备金视为另一个无界现金池。此次不修改税率、手续费、返还比例或增加现金回流规则。**

观察对象为 `64d61cd` 的真实 730 日运行，经济规则与 `706f652d` 相同；当前源码核查采用 `5ce4824f`。本报告不把尚未闭合的 5ce 运行当作验证结果。金额均为模拟账本最小货币单位；表中 M = 1,000,000 单位。

## 1. 余额轨迹已经出现平台

| 模拟日 | 国家 gold（M） | 地方生产者现金（M） | 家庭现金（M） |
|---:|---:|---:|---:|
| 0 | 1.283 | 1,753.774 | 292.296 |
| 28 | 88.241 | 1,308.234 | 618.687 |
| 90 | 204.020 | 864.900 | 932.240 |
| 180 | 349.264 | 620.563 | 1,021.887 |
| 365 | 466.664 | 596.036 | 913.700 |
| 500 | 476.555 | 559.692 | 927.718 |
| 730 | 471.721 | 522.449 | 950.610 |

第二年 gold 净增仅 **5.057 M**，中途还曾下降。终点其他现金包括政府 37.720 M、承运账户 49.253 M、具名企业 15.498 M、银行 0.106 M。全域现金仍为 2,047.369 M，累计漂移仅 0.000001907 单位；清算 SOURCE 计数器与非现金成本 U 均不算第二份钱。

## 2. 大额准备金主要对应已有七日周转目标

| 市场 | 终点 gold（M） | 终点每日 sales（M） | gold ÷（7 × sales） |
|---|---:|---:|---:|
| 清 `qing_empire` | 255.302 | 36.692 | 0.994 |
| `cshapes_gw_750` | 136.945 | 20.110 | 0.973 |

两者合计占全球 gold **83.15%**。国家内部的可用储备不能无授权拿去支付另一国的家庭消费或企业工资。

日结现行公式为：零售手续费 C = 实际消费支出 × 2%；目标 = 7 × 本中心当期销售额 S；返还 R = min(C, max(gold − 7S, 0))；随后 gold 增加 C + 预扣所得税 − R，生产者现金和销售额增加 R。它会在目标附近停止继续截留手续费。**R 不超过当期 C，因此不能自动退还任意历史超额**；这是规则的明确边界，目前轨迹未证明其构成长年失控沉淀。目标逐中心处理，而终点 sales 还可能包含出口和返还，表中比例只检验量级，不冒充逐笔历史准备金重建。

## 3. 税款、工资和运费具有实际出路

- **不存在已证实的 28 倍日/月换算错误。** `catchment_productivity` 已把 `domestic_bp / 10,000` 再除以 `REVIEW_DAYS = 28`，日结按实际已付家庭收入预扣。政府每 28 天按当天产值快照与当期税率征收一次。前者税基是所得，后者是总产值，二者不是严格同额税款托管，但不能把税基差异说成漏除 28。
- 国家准备金通过 `pay_order` 支付真实运费、关税、国内征收、到期实名雇主工资和合法市场收购；优先使用该国可用收款账户，只有不足部分兑换本国 gold。预约保护资金保持不可用。
- 自动贸易货值来自买方地方生产者现金，并即时清算给卖方；国家周转池承担运费。未赚运费退款回原买方国家收款账户，仍可使用。已赚运费按完成运输腿回到有明确归属的当地服务收入。
- 清算资产的新买方确实使用地方生产者现金，5ce 已将成功支出纳入 U；不从国家 gold 重扣，不新增货币。

## 来源与后续

原始证据：[730 日摘要](https://api.github.com/repos/ryoumiyahayato/wwo/git/blobs/4b8fbeaef5dbb9f87cb54554f321cd6509c1ecba)、[逐期 CSV](https://api.github.com/repos/ryoumiyahayato/wwo/git/blobs/b8146740c94e910ec0e8555cc2bb400c5cd26f76)。完整可复算明细见同目录 `round6_64d_national_reserve_audit.json`。

源码：[日税率换算](https://github.com/ryoumiyahayato/wwo/blob/5ce4824f3807b5bf1fcf4b7a582ed88c4201027e/rust/strategic-host/src/formal_bootstrap/economic_population.rs)、[日结与返还](https://github.com/ryoumiyahayato/wwo/blob/5ce4824f3807b5bf1fcf4b7a582ed88c4201027e/rust/strategic-host/src/formal_macro/local.rs)、[政府税收](https://github.com/ryoumiyahayato/wwo/blob/5ce4824f3807b5bf1fcf4b7a582ed88c4201027e/rust/strategic-host/src/formal_finance.rs)、[市场付款与贸易](https://github.com/ryoumiyahayato/wwo/blob/5ce4824f3807b5bf1fcf4b7a582ed88c4201027e/rust/strategic-host/src/formal_macro.rs)、[工资与应收兑付](https://github.com/ryoumiyahayato/wwo/blob/5ce4824f3807b5bf1fcf4b7a582ed88c4201027e/rust/strategic-host/src/formal_macro/clearing.rs)。

本次为只读核查。待 5ce 同为 730 日的结果闭合，再比较各现金桶、非现金 U、阶层余额、实际有资金支持的工业机会和信用活动；不以储蓄规模本身判定错误。

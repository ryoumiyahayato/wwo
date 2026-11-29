# 谈判筹码天平 UI

独立 Rust 展示组件，导出为 `wwo_map_lab::negotiation_balance`。不计算谈判倍率，不处分财物，不认定成交；权重由正式业务模型提供。配合 #315 使用，本组件并不代表该议题的正式谈判和履约系统已经完成。

```rust
use wwo_map_lab::negotiation_balance::{Balance, Chip, ChipKind, Pan};

let mut balance = Balance::new();
let gold = balance.add(Pan::Left, Chip {
    kind: ChipKind::Material,
    weight: 80.0,
    label: "黄金".into(),
})?;
// 每帧调用：使用 UI 的现实时间，不推进 GameClock。
balance.advance(delta_seconds);
// 主游戏 HUD：solid 使用 Ink::Solid，text 使用 Ink::HudText。
// bargaining_balance_ui::draw(&balance, [x, y, 860., 520.], skin, solid, text);
// 也可实现 drawing::Canvas 后调用 drawing::draw。
balance.transfer(gold, Pan::Right)?;
// remove(id) 平滑卸载；clear() 在关闭谈判窗口时清空。
# Ok::<(), wwo_map_lab::negotiation_balance::BalanceError>(())
```

筹码数据只有 `kind / weight / label`。左右盘是组件调用参数，ID 由组件生成。`ChipKind` 支持以下字符串解析；未知值返回错误。

| 类型 | 字符串 | 动作 |
| --- | --- | --- |
| `Material` | `material` | 金币与金锭垂直加速坠落，触盘生效，弹性回弹 |
| `PowerPromissory` | `power_promissory` | 羊皮纸轻飘贴落，仅施加 1.8% 视觉重量；延迟后暗红印章重盖、留下红印 |
| `IdeologyResonance` | `ideology_resonance` | 扩散光圈与磁力牵引，五次平滑曲线下沉，无过冲 |
| `LeverageThreat` | `leverage_threat` | 左轮手枪抛入，落盘高频颤动、快速衰减 |

也接受同名 PascalCase；`idolatry_resources`、`leverage_suite` 为输入别名，仍只对应上述四类，不增加筹码种类。

所有时长、二段延迟、落差、回弹系数、频率、阻尼、波纹半径及播放时长都在 `tuning.rs`。`dynamics.rs` 的四个独立函数按绝对动画时间取样；`drawing.rs` 的四个独立绘制函数共用天平几何。`WEIGHT_FOR_TILT` 仅调显示灵敏度，不修改输入权重。

`frame().totals` 是目标筹码总权重；`animated_loads` 是动画中的载荷，禁止用于成交判断。相同重量最终保持平衡，两盘始终连接同一横梁。新增、撤回和转移可在播放中发生；转移先卸载原盘，再在目标盘播放对应落盘。目标盘提前预留容量，避免超量。每盘最多 12 枚，全部保留且绘制；底部显示最近一枚标签，宿主可通过 `chips()` 展示完整列表。无每帧世界数据复制、资源加载或贴图依赖。

权重必须有限且非负；拒绝可能溢出的盘面总量、空标签、控制字符和超过 80 字的标签。`is_animating()` 可用于停止空闲重绘。`set_reduced_motion(true)` 直接呈现最终姿态；关闭窗口应清空组件，不写正式存档。

## 动画预览

预览使用同一 Rust 动力学和绘制代码导出矢量帧，HTML 只负责播放。包含四种单独动作、双边加码和黄金交割，支持暂停、重播和进度拖动。输入为明确的展示权重，不连接正式玩家财产。

在 `rust/strategic-host` 内运行，无地图资源或第三方依赖：

```sh
rustc --edition=2021 examples/negotiation-balance-preview.rs -O -o balance-preview
./balance-preview > balance-preview.html
```

也可通过 Cargo 编译该 example。生成的 HTML 是可重建预览，不提交大体积逐帧数据到仓库。

局部时序验证：

```sh
rustc --edition=2021 --test src/negotiation_balance/mod.rs -o balance-tests
./balance-tests
```

当前提供可调用组件和现有 `Mesh / Skin` 原生适配器。主线尚无正式筹码提交入口，因此没有向组织界面注入演示筹码或假成交按钮。谈判界面接入时由其持有 `Balance`，在真实提交/撤回事件调用上述方法。

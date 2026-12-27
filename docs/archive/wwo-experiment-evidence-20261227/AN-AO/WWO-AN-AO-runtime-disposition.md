# WWO AN/AO 观察者短测：受正式构建检查阻塞

- 基线：正式 774 源码 71cd2e45dcafdb0fde7f1a8952038ed73f7fbd76；集成精确 AN/AO 至 3a3b7dc4aeea7f4a0b97e3ee2156571a6ba949b1，保留 AL 跨日呈现探针。额外唯一测试差异为候选的独立遥测日志目录。未加入 AP。
- 编译：离线锁版本 Release 3m57s，0 错误、0 警告。未编号 EXE SHA-256 08A206BABA764CFC2E70406ACC66FFC1E307D491ACF6FAB5B782E4AC1394637D。
- 启动：一次已审批的正常窗口启动，在 startup.build_identity 被正式程序拒绝：“This WWO executable lacks a numbered build identity.” 计时器尚未启动。未编号的后台入口不启用正式性能采样，故未重开或绕过。
- 结果：完成 0 次日结；没有 AN/AO 运行数据、游戏画面或速度结论；正式 774 基准日志 SHA-256 508D11A1E2BF3FC56D57A895FBA2F3675B728B5EF07992A841D633F203BDA8EA 保持不变。候选进程已正常关闭，未写正式日志、存档、主线、构建号或快捷方式。
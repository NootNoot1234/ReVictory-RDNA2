# ReVictory-RDNA2 — Radeon RX 6000

本仓库为 **NootNoot1234/ReVictory-RDNA2**，针对 **AMD Radeon RX 6000
（RDNA 2，`gfx1030`–`gfx1036`）**。基于
[VGLALALA/ReVictory-RDNA3](https://github.com/VGLALALA/ReVictory-RDNA3)
及 **ReVIctory v0.5.0**，保留上游作者署名和许可证。

**注意：本次移植尚未在 Windows / RX 6000 实机上验证。** 用户提供的 RX 6800 XT
日志属于目标基线，不是本次修改的测试结果。旧 RDNA 3 跑分不能作为 RX 6000 性能承诺。
完整说明、环境变量与故障排查请参阅 [英文 README](README.md) 和
[工程记录](docs/rdna2-port.md)。

## 硬件与默认设置

- Windows 10/11 x64、近期 AMD 驱动、D3D12 Agility SDK **621**、SM 6.6 和硬件网格着色器。
- RX 6000 **8 / 12 / 16 GB** 显卡，建议 **32 GB 内存**、SSD 和系统管理的分页文件。
- 推荐 AVX2 + FMA，BMI2 可加速 BCPack；**无需 AVX-512**。
- 默认 **FSR 3.1.6 Balanced + FSR 3.1.6 HUD-less 补帧**（FidelityFX SDK 2.4.0）。
- 光追关闭，软件页表和流式限制开启，工作线程 **Auto**，**DLSS 5 Neural 关闭**。
- RDNA 2 没有 RDNA 3 的 WMMA 或 RDNA 4 的 FP8 加速；FSR 4 / Lite 不作为默认方案。

## 安装与显存档位

从[本仓库 Releases](https://github.com/NootNoot1234/ReVictory-RDNA2/releases)
获取已发布构建（若有），或在 Windows 使用固定 Rust 工具链编译。游戏文件和派生缓存必须放在
源代码仓库外，且需自行合法提供。启动 `victory.exe`，选择游戏，先进入世界一次，然后关闭游戏及启动器。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\rx6000-settings.ps1 -VramTier 16
# 恢复首次运行前的设置：
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\rx6000-settings.ps1 -Undo
```

| 档位 | 桌面显卡示例 | LOD / 草地 | 纹理池 / 流式批次 | BAR 窗口上限 |
|---|---|---|---|---|
| 8 GB | RX 6600 / 6600 XT / 6650 XT | 0.30 / 0.35 | 3072 MiB / 24 | 256 MiB |
| 12 GB | RX 6700 XT / 6750 XT | 0.35 / 0.45 | 4096 MiB / 32 | 512 MiB |
| 16 GB | RX 6800 / 6800 XT / 6900 XT / 6950 XT | 0.45 / 0.50 | 5120 MiB / 32 | 1024 MiB |

这些是保守起点，不是已测最优值。8 GB 建议先选 1080p 输出，12 GB 先选 1440p；
继承的启动器默认输出为 4K，并不代表 8 GB 显卡适合 4K。

不指定档位时，通过 CIM 识别单张已知桌面卡型号，不使用会截断的 32 位 `AdapterRAM`。
多显卡、未知型号、移动/OEM 或 10 GB RX 6700 需手动选择合适档位。
`-DataDir` / `-LauncherDir` 支持自定义目录。脚本只修改游戏 XML 和本地启动器文件，
不修改系统环境变量、驱动注册表或电源计划；首次备份不会被重复执行覆盖。
旧 `rx7000-settings.ps1` 仅为兼容入口，不再应用 RX 7000 设置，也不恢复旧备份。

## 架构安全与线程

- RDNA 2 的 Wave32 放宽仅用于 **至少 64 个声明的 guest VGPR、无 LDS、无跨半波通信**的
  Wave64 计算着色器。guest VGPR 是压力估计，不是驱动最终寄存器数或溢出测量。
  低压力程序保持 Wave64；跨半波/LDS 程序保持原生 Wave64，不套用 RDNA 3 双发射假设。
- 新缓存键包含架构和波策略版本；从 RDNA 3 切换后首次重建是正常现象。
- AVX-512 仅用于局部目标特性函数，并经运行时检测；空间剔除同时检查 AVX2/FMA 尾部路径。
- Auto 列表/辅助线程：6 逻辑核 **2/1**，8 核 **2/1**，12 核 **4/2**，14 核 **4/2**，
  16 核 **5/2**，24+ 核最高 **8/4**。实验性列表拆分和提交核心隔离始终默认关闭。
- BAR admission 仍位于显存驻留线下；4 MiB 根视图跨界修复默认开启（1024 KiB reach）。

## DLSS 5 Neural（高级实验功能）

保留 [RedDukeDev/dlss5-nr-amd-custom](https://github.com/RedDukeDev/dlss5-nr-amd-custom)
的 HIP/ZLUDA 运行时桥接和 Neural 页签，**默认关闭**。`gfx103x` 没有 RDNA 3 WMMA 加速，
预期单次评估延迟显著高于 RX 7900 XTX；这不是已测 RX 6000 延迟数据。异步推理仍占用 GPU。
模型、运行时需自行按上游说明安装；它不等于 NVIDIA DLSS 超分或 NVIDIA 补帧。

## 编译与验证

```powershell
cargo check --workspace --locked
cargo build --locked --release -p victory
cargo test --workspace --locked
powershell -NoProfile -ExecutionPolicy Bypass -File tests\rx6000-settings.ps1
```

当前编辑环境没有 Rust、PowerShell、Windows D3D12 或 RX 6000 GPU，不能宣称上述命令已通过。
请在 Windows / CI 执行，再进行实机稳定性和帧时间测试。

感谢 **VGLALALA/ReVictory-RDNA3**、**ReTerryDavis/ReVIctory**、**Marvisak/VIctory**。
工程代码遵循 [GPL-3.0](LICENSE)，第三方 SDK 和外部桥接保留各自许可证。
[历史调优记录](docs/my-pc/README.md) 仅供溯源，不代表当前 RX 6000 建议。

首次运行崩溃的缓存隔离、逐线程 PSO 日志和测试限制见 [后续报告](docs/rdna2-first-run.md)。

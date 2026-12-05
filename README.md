# AutoSwapWallpaper

Rust 编写的 Windows 和 macOS 壁纸定时切换工具，支持指定显示器/桌面、图片预览、固定时间和日出/日落计划。

## 运行与编译

```powershell
.\run.ps1
```

Windows 使用 PowerShell 脚本。macOS 可直接运行 `cargo run --release`；需要在“系统设置 → 隐私与安全性 → 自动化”中允许程序控制 System Events。

## 时间与地区

- 在“壁纸计划”中选择“固定时间”“日出”或“日落”；固定时间可直接调整小时和分钟。
- 在“设置”中自动获取当前地区，或搜索城市并选择结果，也可直接编辑地区名称、经纬度和 IANA 时区（例如 `Asia/Shanghai`）。仅修改地区名称不会重新查询经纬度，请使用城市搜索。
- 直接编辑地区字段后会关闭启动自动定位，避免手动设置被覆盖；需要时可重新开启。
- 自动定位通过 HTTPS 请求 ipwho.is，对方可见公网 IP；城市搜索向 Open-Meteo Geocoding 发送输入的城市名称。网络请求在后台运行，失败时可手动配置。
- IP 定位可能受 VPN、代理及运营商出口影响。定位成功后保存结果，断网时继续使用已有地区。
- 日出日落在本地按日期和经纬度计算，不需要每天联网。所有计划和右上角时钟均使用设置的时区；未配置地区时固定计划继续使用系统本地时间。IANA 时区会自动处理夏令时。
- 极昼或极夜时不存在的太阳事件会提示并跳过。同一计划每天最多尝试一次；程序需在对应分钟内保持运行，错过的计划不会补执行。
- 设置字段修改会立即用于运行中的计划；点击“保存设置”持久化，壁纸计划通过“保存”持久化。

## Git Flow

- `main`：发布分支。
- `develop`：集成分支。
- `feature/*`：从 `develop` 创建，完成验证后合并回 `develop`。
- 发布时从 `develop` 创建 `release/*`，完成发布验证后合并到 `main`、添加版本标签，并合并回 `develop`。
- `hotfix/*`：从 `main` 创建，修复后合并回 `main` 和 `develop`。

当前日出日落及设置页功能在 `feature/solar-time-settings` 开发。

## 验证

```text
cargo test --release --locked -j 1
cargo test --release --locked -j 1 live_location_services -- --ignored
cargo build --release --locked -j 1
```

第二条命令需要联网；显示器映射测试需要交互式桌面。macOS 使用 AppleScript 读取桌面数量、读写壁纸，并通过 LaunchAgent 管理登录启动。

请保留 `Cargo.lock`；其中 `url` 锁定为兼容网络库且不引入 ICU 的 `2.5.0`。

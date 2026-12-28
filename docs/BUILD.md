# Windows x64 构建与验证

仓库的 Cargo 工作区包括原生界面、配管统计、库表、文件交换、录入网格、桌面集成、CAD 联动及两层 WorkbenchKit 接口。支持的发布目标为 `x86_64-pc-windows-gnu`，Rust 2024 edition。3.0.1 在 Windows 上使用 Rust 1.101.0、MinGW-w64 和 Inno Setup 6.7.3 验证。

## 构建

在安装了 Windows GNU Rust 工具链的 PowerShell 中进入仓库根目录。确认 GCC、GNU binutils 和 windres 可用。下面的命令假定当前默认 Rust 目标为 Windows GNU。依赖首次下载后，构建和测试可添加 `--offline`。

```powershell
rustc -vV
cargo fetch --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --workspace --bins --examples --locked
```

主程序位于 `target\release\tongcai-assistant.exe`，独立 MCP 服务位于同目录的 `tc-workbench.exe`。若设置了 `CARGO_TARGET_DIR`，下文的 `target` 均指该目录。运行开发版可用 `cargo run --locked`。中文使用系统字体，图形界面使用 eframe 的 Glow 渲染器。

## 可复现的检查

- `cargo run --locked --example check_project -- --out .\qa\demo` 在全新目录生成虚构工程、报表及汇总统计。演示工程应有 5 段管线、20 条底稿、16 项汇总，同规格的演示管材合计 20.7 m。已有目录不会被覆盖。
- 加入 `--project 文件.tcproj` 可在副本中复算自有工程。使用 `--dbf 目录` 读取自有旧表，`--catalog 文件` 指定外置材料库，`--refresh` 重算附表。不要将真实工程作为公开测试样本。
- 通常测试会跳过需要外部样本的录入网格用例。完成上面的 demo 命令后，设置 `$env:TC_GRID_CASE = (Resolve-Path .\qa\demo\project.tcproj).Path`，运行 `cargo test --locked -p tc_grid supplied_project -- --ignored --nocapture`。还可传入带有 project、report 和 rows 的 JSON，逐格比对 21 列录入值。
- `cargo run --locked --example cad_delivery -- .\qa\cad` 将整套演示文件放入已存在的目标目录下的新子目录。可选的 `--dwg` 需要本机 AutoCAD 核心控制台。用 `cargo run --locked --example drawing_labels -- 文件.dxf` 回读文字候选。成套生成后按 `manifest.json` 比对哈希，并用 CAD 检查图元、文字、分页和图纸审计结果。
- `--verify` 使桌面程序在临时目录里的独立工程库运行并自动退出。在全新的测试 TEMP 目录中设置 `TC_QA_ALL=1`，可生成 24 个界面状态及 `verified.json`。可选 `TC_QA_SIZE=1366x800`、`TC_QA_SCALE=1.25` 测试布局。应用内缩放不修改操作系统设置。验收时需另查完整系统窗口和实际安装路径。

## 安装包

1. 准备 Inno Setup 6，并将 `TC_ISCC` 设为编译器 `ISCC.exe` 的完整路径。
2. [简体中文语言文件](https://raw.githubusercontent.com/jrsoftware/issrc/6ef32198ef1f7b7b375cd4b6b90896c2a58eb4c2/Files/Languages/ChineseSimplified.isl)，保存为 `TongCai-ChineseSimplified.isl`。构建脚本按原始字节校验，避免编辑器更改换行或编码。 将 `TC_LANGUAGE` 设为该文件的完整路径。3.0.1 校验的 SHA-256 为 `e0b0b350e2245f3c5e65586dfe43d574f6e7f06f2261149aba284954b3fc9a8d`。
3. 将 `TC_WORKBENCHKIT_DIR` 设为有权使用的 WorkbenchKit 1.3.0 的 Windows x64 运行目录，默认从同级 WorkbenchKit 工程的 `out/runtime` 读取。只需 Node.js 26.8.1、`wk.cjs`、`providers/dsh-readonly.yml`、`NODE-LICENSE.txt` 与 `THIRD-PARTY.txt`。构建时按 [文件清单](../crates/kitlink/src/runtime.rs) 校验长度和 SHA-256。缺文件或版本不一致会中止打包。升级框架时需同时更新清单。
4. 在根目录执行以下命令。发布时按 Windows GNU 的锁定依赖重新生成第三方声明，并审查变化。

```powershell
cargo run --locked --offline --example notices
cargo run --release --locked --example package -- --out dist
```

安装器只复制指定的主程序、MCP 适配器与清单、五个内置工作台文件、许可及使用文档。公开安装包名为 `TongCaiAssistant-Setup-x64.exe`。不要对整个工作目录递归打包。需要自有材料库的本地版本时可额外指定 `--catalog` 和独立的私有输出目录。自有库安装包具有不同的文件名和产品名，不得上传到公开发布渠道。

安装测试使用全新的临时位置和 `/TCACCEPTANCE=1`。仅为验收实例创建独立卸载项与指向 `--verify` 的入口。测试时先确认路径和卸载项与正式版分离。验证从旧版本升级、保留既有材料库、卸载重装和用原工程副本重开。

## MCP 与 WorkbenchKit

- 安装后使用 `mcp\tc-workbench.exe --mcp` 启动 stdio 服务。独立客户端应发现 6 个工具和 1 个资源。默认未授权时，`verify_engine` 应返回 6.25 和 6.875，工程查询应被拒绝。
- 在安装目录验证 `& .\mcp\runtime\node.exe .\mcp\runtime\wk.cjs check .\mcp\workbench.json --release` 和 `& .\mcp\runtime\node.exe .\mcp\runtime\wk.cjs config .\mcp\workbench.json`。输出的客户端配置必须指向安装目录里的 `mcp\runtime`，同时检查 `detect` 和 `panel --no-open`。不得依赖系统 Node.js、独立安装或 `WORKBENCHKIT_HOME`。
- 把构建生成的 `workbench_check.exe` 放在与 `mcp` 同级的验收目录运行，可检查真实的 WorkbenchKit 连接、未共享状态、计算和写入拒绝。该工具会先核对命令、脚本与业务清单的完整路径，路径不对即报错。它不会调用模型，不放入发布包。安装程序不替用户注册外部客户端。

- 运行 `cargo run --locked --release -p tc_kitlink --example kitlink_smoke` 时设置同一 `TC_WORKBENCHKIT_DIR`。脚本会在独立目录复制校验过的组件，检查连接、退出、重新启动与权限拒绝。
- 重新安装前核对运行目录属于本应用。卸载操作不接管系统 Node.js、独立 WorkbenchKit 和其他软件的文件。请勿复制开发机上的客户端配置、账号或模型文件。

## 发布检查

维护者使用独立维护的 Windows 发布密钥生成更新签名。仓库只带验证公钥。其他开发者可以编译和测试本地版本，不需要私钥。

```powershell
cargo run --release --locked --example release -- --verify dist
```

上面的验证命令需要备齐同一版本的安装程序、同名 `.sig`、`SHA256SUMS.txt` 与 `update.json`。正式版更新只接受匹配的应用、版本、安装包和发布签名。发布后可用 `release.exe --online 2.2.0` 模拟旧版本检查、下载和验签，不安装。更新签名与 Windows 可执行文件证书签名用途不同。

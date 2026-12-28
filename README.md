# 统材助手

统材助手是一款面向工艺配管人员的 Windows 材料统计工具。你可以从图纸、管号清单或旧 DBF 工程开始，按管道等级和口径匹配材料，核对法兰配套，检查绝热与防腐用量。从总材料表选中一项，就能追溯各管段的贡献和原始记录。

[下载 Windows x64 安装包](https://github.com/paopaoluo/TongCaiAssistant/releases/latest/download/TongCaiAssistant-Setup-x64.exe)　[版本记录](https://github.com/paopaoluo/TongCaiAssistant/releases)　[使用说明](使用说明.md)　[社区讨论](https://github.com/paopaoluo/TongCaiAssistant/discussions)　[反馈问题](https://github.com/paopaoluo/TongCaiAssistant/issues/new?template=bug_report.md)

![统材助手 3.0 工作台，演示工程的管段材料录入页](docs/images/workbench.png)

## 先用两段管线核对一次

1. 安装后从桌面打开“统材助手”。公开版首次运行进入有 5 个管段的教学工程，顶部标有“演示”。
2. 从“总材料汇总 → 编辑总材料表”找到两段同规格的演示管材。点“查看来源”，核对 12.5 m 和 8.2 m 合计 20.7 m。
3. 回到录入页，按 **Ctrl+F** 查找 `A002`，改动数量后查看合计。离开输入框后可用 **Ctrl+Z** 撤销，**Ctrl+S** 保存。
4. 正式工作时，从“文件 → 新建工程”选择空白自建库，或从“数据库管理 → 项目选库与差异”读入自己的 DBF 库表。

**公开版仅提供虚构教学库和空白库。** 示例数量、规格和配套规则用于演示。采购或出图前，请按项目材料等级表及设计条件复核。已有的外置材料库会保留在安装目录下。

## 从图纸取号到成套交付

![CAD 交接中心，分为读入、回查和出图三个区域](docs/images/cad.png)

- **取号**　将 DWG、文本 DXF、TXT 或 CSV 拖入工作区，或读取正在运行的 AutoCAD 的预选对象。按工程拆号顺序预览，核对重复项、未建等级与异常项后再导入。
- **回查**　从录入页或交接中心可按完整管号定位到当前图纸中的匹配文字。图中文字不能给出可靠的管长或阀门数量，这些量仍要单独核定。
- **交付**　可选单张表或整套输出，支持图纸目录、材料表、特性表、绝热与防腐表、两类设备明细、旧式文本、XLSX 底稿及校验清单。整套导出会新建目录。
- **依赖**　读文件、生成 DXF 和表格可离线使用。读取活动选区和定位需要支持 ActiveX 的 AutoCAD。生成 DWG 时调用本机已授权的 AutoCAD 2018 或以上版本的核心控制台。

## 智能复核与 MCP

![与录入页采用相同控件和主题的选区复核界面](docs/images/review.png)

当前管段的用量、配套和历史差异由本机 Rust 程序计算。默认不共享工程信息。启用共享后，客户端只可使用当前管段的匿名统计。切换管段、退出复核或关闭共享会使旧授权失效。

内置 `tc-workbench.exe --mcp` 支持只读查询和复核预览。安装 WorkbenchKit 1.3 后，可在“智能复核 → AI 问答”检测本机 AI 软件或网关，另有本地推理入口。问答由用户发起，外部工具没有写入、确认或撤销权限。

## 安装、保存和更新

- Windows 10/11 x64，需可用的 OpenGL 图形驱动和中文字体。主程序和材料计算不依赖浏览器、Node.js 或 Office。
- 工程保存在 `%LOCALAPPDATA%\TongCaiClassic\Projects`，保留上一存档。可用“辅助功能 → 数据备份”另外保存 `.tcproj`。
- **自动更新和开机自启默认关闭。** 在“设置 → 关于”可手动检查更新、查看内存、版本记录、社区、问题反馈和卸载入口。安装前请先保存工程并退出程序。
- 公开安装包提供独立更新签名和 SHA-256 校验文件。安装程序未使用 Windows Authenticode 证书签名。

[升级说明](升级说明.md) · [菜单、原始资料与推定范围](菜单与推定对照.md) · [构建与测试](docs/BUILD.md) · [第三方组件](docs/THIRD_PARTY.md)

独立编写的程序和演示样例按 [MIT 许可](LICENSE) 开源。用户的图纸、数据库、工程文件及外部软件不在此许可范围内。

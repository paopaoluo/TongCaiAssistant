# 统材助手

统材助手是一款本地运行的 Windows 配管材料统计工具。从管号清单、材料底稿或已有 DBF 工程开始，按管道等级和口径匹配材料，核对法兰配套，生成分材料表、总材料表和附表。汇总结果可以追溯到具体管段和原始行。

[下载 Windows x64 安装包](https://github.com/paopaoluo/TongCaiAssistant/releases/latest/download/TongCaiAssistant-Setup-x64.exe)　[版本记录](https://github.com/paopaoluo/TongCaiAssistant/releases)　[使用说明](使用说明.md)　[社区讨论](https://github.com/paopaoluo/TongCaiAssistant/discussions)　[反馈问题](https://github.com/paopaoluo/TongCaiAssistant/issues/new?template=bug_report.md)

![统材助手工作台，在独立制作的演示工程中录入管段材料](docs/images/workbench.png)

## 用演示工程走一遍

1. 双击安装程序，完成后从桌面打开“统材助手”。首次启动显示 5 个虚构管段，标题里有“演示”标记。
2. 进入“总材料汇总 → 编辑总材料表”，选中同组演示管材，点击“查看来源”。两段长度分别为 12.5 m 和 8.2 m，合计 20.7 m。
3. 回到录入表，按 **Ctrl+F** 查找 `A002`。改动数量，再去总表核对合计。按 **Ctrl+S** 保存。
4. 从“文件 → 新建工程”使用空白自建库，或通过“数据库管理 → 项目选库与差异”从自己的 DBF 库表创建工程。

**公开版仅附虚构教学材料库。** 示例中的规格、标准名称和配套数量仅用于验证功能。项目应使用经核定的等级表、材料库和计量规则。仓库不附客户工程、第三方商业数据库、原程序或原 CAD 图框。使用自有资料前请确认具备相应权限。

## 工作流程

| 环节 | 可以做什么 |
|---|---|
| 管号与材料 | 导入管号文本、DXF 或 DBF，维护物料、阀门、管件等级、壁厚与紧固件。 |
| 核量 | 区分未填与明确零量，按行 DN 和等级查表。规格有冲突时进入待补材料。 |
| 配套与汇总 | 逐项核对法兰、密封件、螺栓和螺母，跨页编辑系数。可从总量追溯到分表与管段。 |
| 附表与旧表 | 管道绝热、设备绝热和防腐复算。对照历史底稿、正式表、最终表和工况差异。 |
| 导出 | XLSX、CSV、DXF 和五种旧 CAD 文本。普通工程全套 16 张表，含旧表对账时 19 张。 |
| 存档 | 自动保存、恢复上次存档为独立副本、导出 `.tcproj` 备份。 |

## 设置与更新

点击右上角的“设置”或按 **Ctrl+,**。可切换清晰工作台与经典布局、调整行距、查看版本和内存，以及打开讨论、反馈和卸载入口。

**开机自启和自动更新默认关闭。** 手动检查仅查询本仓库正式版，另行选择后才下载。开启自动更新后，安装版运行期间每天检查一次。新版校验通过并正常保存退出后才开始安装。更新校验使用独立的发布签名。当前安装程序未使用 Windows Authenticode 发布者证书，下载后可对照版本页的 `SHA256SUMS.txt`。

![统材助手设置中的关于页面，内存读数随实际进程变化](docs/images/about.png)

## 系统与文件

- 支持 Windows 10/11 x64，需要 .NET Framework 4.6.2 或更高版本。轻量安装包在缺少 WebView2 Runtime 时使用微软引导程序联网安装。安装后日常计算和导出可离线完成。
- 安装在当前用户下。默认优先选择 `E:\RJ\统材助手`，没有 E 盘时使用当前用户的本地应用目录。
- 工程保存在 `%LOCALAPPDATA%\TongCaiClassic\Projects`。升级和卸载保留工程。定期将 `.tcproj` 另存至独立归档位置。
- 打开社区或反馈页面会启动默认浏览器。软件不会自动提交工程内容。反馈前请移除客户名、管号、项目文件和个人路径。
- 可直接读取文本 DXF。直接取号的 DWG 扩展依赖另行安装的 Node.js 和独立解析库，详见[构建与测试](docs/BUILD.md)。

## 开发与许可

项目由 C# WinForms、WebView2 和原生 JavaScript 组成。常用命令如下。

```powershell
npm ci --ignore-scripts
npm test
npm run test:ui
npm run test:native
```

[构建与测试](docs/BUILD.md)介绍 SDK、安装包、更新签名及测试方式。[菜单与推定对照](菜单与推定对照.md)列出兼容依据和适用边界。

项目独立编写的代码按 [MIT 许可证](LICENSE) 发布。第三方组件遵循各自的许可，详见[第三方说明](docs/THIRD_PARTY.md)。

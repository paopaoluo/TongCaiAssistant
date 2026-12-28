# 第三方组件与分发

本项目的独立代码和合成教学样例使用 [MIT 许可](../LICENSE)。Windows GNU 发布目标的依赖及其随附许可、版权声明见 [THIRD-PARTY-NOTICES.txt](../THIRD-PARTY-NOTICES.txt)。版本由 [Cargo.lock](../Cargo.lock) 锁定，重新生成说明见 [构建文档](BUILD.md)。

- 界面使用 eframe、egui、Glow 与系统字体。安装包没有附带 Windows 中文字库。
- 文件交换使用 calamine、rust_xlsxwriter、encoding_rs 等 Rust 组件。DWG 文件读取使用 cadrender-dwg。DXF 图框和表格由本项目绘制，空白结构参考 ezdxf 生成的文本格式。ezdxf 也用于离线审计。
- 安装包由 Inno Setup 编译。简体中文语言文件的固定版本与校验值见构建文档。
- AutoCAD 属于外部软件。启用活动图纸联动或 DWG 转换需使用本机可用的相应组件及许可，安装包不分发 AutoCAD 或其图框。
- WorkbenchKit 是可选的外部工作台。安装包包含本项目的 Rust 适配器、业务清单和独立 MCP 服务，不包含外部 AI 软件、模型、密钥或用户配置。

导入的材料数据库、项目、文档和图纸仍由各自的权利人管理。提交问题或测试材料前，请确认可以公开，移除客户名称、原始图纸、管号、设备位号和本机路径。

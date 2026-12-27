# 第三方组件

- [JSZip 3.10.1](https://github.com/Stuk/jszip) 用于本地读写工作簿。安装目录包含 JSZip-LICENSE.md，项目使用其 MIT 许可选项。
- [Microsoft Edge WebView2 SDK](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.4402.50) 提供桌面集成所需的 DLL。构建过程从同一 SDK 包复制 LICENSE.txt 和 NOTICE.txt。
- [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) 使用微软的安装程序。轻量版使用引导程序，离线构建可使用完整安装程序。参考[部署文档](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)。
- [Inno Setup](https://jrsoftware.org/isinfo.php) 用于构建 Windows 安装器，使用项目提供的[简体中文翻译](https://jrsoftware.org/files/istrans/)。
- [ezdxf](https://github.com/mozman/ezdxf) 用于生成独立的空白 DXF 结构并进行离线验收。运行程序不需要 Python。
- [Playwright](https://playwright.dev/) 仅用于本地界面测试。
- [@mlightcad/libredwg-web](https://www.npmjs.com/package/@mlightcad/libredwg-web) 0.10.1 是可选 DWG 读取组件，不随仓库或安装包分发。它以独立的 Node.js 进程供适配器调用，适用其自身的 GPL-3.0 许可。

项目的 MIT 许可适用于独立编写的代码及公开教学样例。用户导入的材料数据库、工程文件、图纸与其他第三方内容仍由各自的权利人管理。

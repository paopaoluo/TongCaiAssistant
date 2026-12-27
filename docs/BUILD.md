# 构建与测试

构建桌面程序使用 Windows x64、.NET Framework 编译器、Node.js 22 或以上和 npm。构建安装程序与运行原生测试还需要 Python 3.11 或以上。建议使用干净的源码目录，所有应用数据均留在构建目录之外。

## 一、安装依赖与执行测试

```powershell
npm ci --ignore-scripts
npm test
npm run test:ui
npm run test:native
```

- 业务测试使用虚构数据。`npm run demo` 仅可生成公开教学库，生成器会拒绝覆盖没有演示标记的材料文件。
- 界面测试以无头模式使用本机 Chrome。可通过 `TC_CHROME` 指向浏览器程序。如果本机没有 Chrome，也可以先执行 `npx playwright install chromium`。输出保存在 `qa`，不进入版本控制。
- 原生测试使用系统 .NET Framework 编译器和隔离测试目录。开机启动选项使用模拟存储。发布元数据和附件使用测试响应，测试不会启动安装包、访问真实的签名私钥或改动正式工程。

## 二、生成桌面程序

从 [NuGet 官方包](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.4402.50) 获取 `Microsoft.Web.WebView2.1.0.4402.50.nupkg`，无需解压。构建脚本按 `release.json` 核对其 SHA-256。文件默认从 E 盘 RJ 的 Downloads 目录读取。也可以指定其他目录。

```powershell
$env:TC_DOWNLOADS = Join-Path $env:USERPROFILE 'Downloads'
npm run build
```

程序及运行时文件生成至 `build\win-x64`。如果设置了 `TC_SDK`，该变量指向 SDK 包本身。界面由 `tools/bundle.cjs` 合并到可执行文件，桌面程序无需启动本地服务器。

## 三、制作安装包

使用 Inno Setup 6，验收采用 6.7.3。准备以下文件并放入 `TC_DOWNLOADS` 所指目录。

- [简体中文语言文件](https://raw.githubusercontent.com/jrsoftware/issrc/6ef32198ef1f7b7b375cd4b6b90896c2a58eb4c2/Files/Languages/ChineseSimplified.isl)，保存为 `TongCai-ChineseSimplified.isl`。构建脚本按原始字节校验，避免编辑器更改换行或编码。
- 轻量版使用[微软 WebView2 引导程序](https://go.microsoft.com/fwlink/p/?LinkId=2124703)，文件名 `MicrosoftEdgeWebview2Setup.exe`。
- 需要离线安装时另备[微软 WebView2 x64 离线程序](https://go.microsoft.com/fwlink/?linkid=2124701)，文件名 `MicrosoftEdgeWebView2RuntimeInstallerX64.exe`。脚本会验证运行库安装文件的签名与产品信息。

```powershell
npm run installer
python tools/package.py --offline
```

两条命令分别构建轻量版与离线版，可按需要选择。输出目录为 `build\setup`。若编译器不在默认位置，用 `--iscc` 指定，也可设置 `TC_ISCC`。轻量包检查编译后内嵌的两份库是否带有公开演示标记，构建阶段仅收录白名单内的应用文件。

安装后通过 Windows 的“已安装的应用”卸载，或从程序的“设置 → 关于”打开卸载入口。安装程序支持 [Inno Setup 安装参数](https://jrsoftware.org/ishelp/topic_setupcmdline.htm)。默认不会为用户开启自动更新或登录启动。

## 四、材料与项目

- 公开构建提供虚构的示例 A、示例 B 和空白自建库。对于实际项目，建议直接从界面导入自有 DBF 材料库。
- 另有可选的本机专用库部署方式。只有 `--offline` 才接受 `--catalog`，文件包含 `primary` 和 `revision` 两个符合既有数据模式的对象。它仅适用于这两种固定结构，不是通用格式。安装时不会替换已经存在的 `data\materials.json`。请勿把自有库或包含自有库的安装程序提交到源码仓库或公开发布。
- 可选 DWG 读取需要 Node.js，以及独立安装的 `@mlightcad/libredwg-web` 0.10.1。`TONGCAI_DWG_LIB` 指向包含 dist 和 wasm 的包根目录。适配器检查所需文件的版本指纹。遇到读取警告时请用原图逐项核对。
- 普通运行与自检模式分开。`--verify` 仅供测试人员使用，会在临时测试区生成演示文件和自检报告。勿将真实工程放进测试目录。

## 五、更新校验

桌面应用查询此仓库最新正式 Release，识别 `v主版本.次版本.修订号`。自动更新仅使用 `TongCaiAssistant-Setup-x64.exe` 和同版本的 `TongCaiAssistant-Setup-x64.exe.sig`。更新程序按版本与下载包摘要校验发布签名，安装前再次复核。没有通过校验的包不会自动执行。

`desktop/release-public.xml` 是随程序分发的验签公钥。相应私钥不在仓库内。自行编译不需要任何签名私钥。若另行维护分支并独立发布，应为本分支配置独立仓库、独立安装标识与信任公钥，不要使用本项目原有的更新通道。

## 六、单独验证公开版

以下可选命令会访问本项目的正式发布页，获取最新轻量安装程序及其签名。工具调用应用本身的版本读取和签名校验代码，下载至新目录，校验后退出，不启动安装程序。若要离线验证，可把最后一个参数改成三段版本号，运行目录中需放置同一版的安装文件和 .sig 文件。

```powershell
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $compiler /nologo /codepage:65001 /r:System.Net.Http.dll /r:System.Web.Extensions.dll /out:VerifyRelease.exe desktop\ReleaseService.cs tools\VerifyRelease.cs
$target = Join-Path $env:TEMP ([guid]::NewGuid().ToString('N'))
.\VerifyRelease.exe $target .\desktop\release-public.xml --live
```

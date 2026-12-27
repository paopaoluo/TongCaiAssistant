; tools/package.py compiles a private copy alongside the verified files below.
#include "setup-info.iss"

[Setup]
AppId=TongCai.Classic.Workbench{code:InstanceSuffix}
AppName=统材助手
AppVersion={#TCVersion}
AppVerName=统材助手 {#TCVersion}
VersionInfoVersion={#TCVersion}.0.0
VersionInfoProductName=统材助手
#ifdef TCOffline
VersionInfoDescription=统材助手 {#TCVersion} 离线安装
#else
VersionInfoDescription=统材助手 {#TCVersion} 安装程序
#endif
VersionInfoProductVersion={#TCVersion}.0.0
DefaultDirName={code:DefaultDirectory}
DefaultGroupName=统材助手
PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableStartupPrompt=yes
DisableWelcomePage=yes
DisableDirPage=yes
DirExistsWarning=no
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableFinishedPage=yes
AlwaysShowDirOnReadyPage=no
AllowCancelDuringInstall=yes
AllowNoIcons=no
UsePreviousAppDir=yes
UsePreviousLanguage=no
CloseApplications=no
RestartApplications=no
AppMutex={code:ApplicationMutexes}
SetupMutex=Local\TongCaiClassicSetup
UninstallDisplayIcon={app}\统材助手.exe
UninstallDisplayName=统材助手 {#TCVersion}
UninstallFilesDir={app}\卸载
SetupIconFile=tc.ico
OutputDir=.
OutputBaseFilename={#OutputName}
Compression=lzma2/normal
SolidCompression=no
SetupLogging=yes
WizardStyle=modern
ShowLanguageDialog=no
LanguageDetectionMethod=none
UseSetupLdr=yes

[Languages]
Name: "zh_CN"; MessagesFile: "TongCai-ChineseSimplified.isl"

[Files]
#include "setup-files.iss"
#ifdef TCOffline
#ifdef TCCatalog
Source: "materials.json"; DestDir: "{app}\data"; Flags: onlyifdoesntexist uninsneveruninstall
#endif
#endif
Source: "{#RuntimeInstaller}"; Flags: dontcopy nocompression

[Icons]
Name: "{userdesktop}\统材助手"; Filename: "{app}\统材助手.exe"; WorkingDir: "{app}"; Comment: "管段材料统计、旧工程核对与出表"; Check: not IsAcceptance
Name: "{userprograms}\统材助手\统材助手"; Filename: "{app}\统材助手.exe"; WorkingDir: "{app}"; Check: not IsAcceptance
Name: "{userprograms}\统材助手\使用说明"; Filename: "{app}\使用说明.md"; WorkingDir: "{app}"; Check: not IsAcceptance
Name: "{app}\验收入口\桌面\统材助手"; Filename: "{app}\统材助手.exe"; Parameters: "--verify"; WorkingDir: "{app}"; Check: IsAcceptance
Name: "{app}\验收入口\开始菜单\统材助手"; Filename: "{app}\统材助手.exe"; Parameters: "--verify"; WorkingDir: "{app}"; Check: IsAcceptance

[Code]
const
  ProductKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\TongCai.Classic.Workbench_is1';
  AcceptanceKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\TongCai.Classic.Workbench.Acceptance_is1';
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunName = 'TongCaiAssistant';

var
  RemovingProduct: Boolean;

function IsAcceptance: Boolean;
begin
  Result := ExpandConstant('{param:TCACCEPTANCE|0}') = '1';
end;

function InstanceSuffix(Param: String): String;
begin
  if IsAcceptance then Result := '.Acceptance' else Result := '';
end;

function ApplicationMutexes(Param: String): String;
begin
  Result := 'Local\TongCaiClassic' + InstanceSuffix('');
  if IsAcceptance then Result := Result + ',Local\TongCaiClassicQA';
end;

function DefaultDirectory(Param: String): String;
begin
  if IsAcceptance then
    Result := ExpandConstant('{localappdata}\Temp\TC-Install-Acceptance')
  else if DirExists('E:\') then
    Result := 'E:\RJ\统材助手'
  else
    Result := ExpandConstant('{localappdata}\Programs\统材助手');
end;

function Overlaps(Dir1, Dir2: String): Boolean;
begin
  Dir1 := AddBackslash(ExpandFileName(Dir1));
  Dir2 := AddBackslash(ExpandFileName(Dir2));
  Result := (CompareText(Copy(Dir1, 1, Length(Dir2)), Dir2) = 0) or
            (CompareText(Copy(Dir2, 1, Length(Dir1)), Dir1) = 0);
end;

function IsolatedTarget: Boolean;
var
  Target, OtherKey, OtherPath: String;
begin
  Result := False;
  Target := ExpandConstant('{app}');
  if Overlaps(Target, ExpandConstant('{localappdata}\TongCaiClassic')) then Exit;
  if IsAcceptance then begin
    if Overlaps(Target, 'E:\RJ\统材助手') or
       Overlaps(Target, ExpandConstant('{localappdata}\Programs\统材助手')) then Exit;
    OtherKey := ProductKey;
  end else
    OtherKey := AcceptanceKey;
  if RegQueryStringValue(HKCU64, OtherKey, 'Inno Setup: App Path', OtherPath) or
     RegQueryStringValue(HKCU64, OtherKey, 'InstallLocation', OtherPath) then
    if (OtherPath <> '') and Overlaps(Target, OtherPath) then Exit;
  Result := True;
end;

function RuntimeInstalled(RootKey: Integer): Boolean;
var
  Version: String;
  Separator: Integer;
begin
  Result := False;
  if RegQueryStringValue(RootKey,
    'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version) then begin
    Separator := Pos('.', Version);
    if Separator > 1 then Result := StrToIntDef(Copy(Version, 1, Separator-1),0) >= 100;
    Log('WebView2 Runtime ' + Version);
  end;
end;

function HasRuntime: Boolean;
begin
  Result := RuntimeInstalled(HKLM32) or RuntimeInstalled(HKCU32);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExeName, Runtime: String;
  Hi, Lo: Cardinal;
  Code: Integer;
begin
  Result := '';
  if not IsolatedTarget then begin
    Result := '安装目录与其他实例或用户数据目录重叠，已停止安装。';
    Exit;
  end;
  if CheckForMutexes(ApplicationMutexes('')) then begin
    Result := '请先保存并关闭正在运行的统材助手。';
    Exit;
  end;
  if not IsDotNetInstalled(net462, 0) then begin
    Result := '本机需要 .NET Framework 4.6.2 或更高版本。已保留原工程。';
    Exit;
  end;
  ExeName := ExpandConstant('{app}\统材助手.exe');
  if FileExists(ExeName) then begin
    if not GetVersionNumbers(ExeName, Hi, Lo) then begin
      Result := '目标目录内有无法确认版本的同名文件，安装已停止。';
      Exit;
    end;
    if (Hi > {#TCVersionHi}) or ((Hi = {#TCVersionHi}) and (Lo > 0)) then begin
      Result := '已经安装较新的统材助手，本次安装不会降级。';
      Exit;
    end;
  end;
  if HasRuntime then begin
    Log('TC: existing WebView2 runtime retained');
    Exit;
  end;
  if IsAcceptance then begin
    Result := '隔离验收要求本机已有 WebView2 运行库，未更改系统组件。';
    Exit;
  end;
  Log('TC: installing Microsoft WebView2 via {#RuntimeInstaller}');
  ExtractTemporaryFile('{#RuntimeInstaller}');
  Runtime := ExpandConstant('{tmp}\{#RuntimeInstaller}');
  if not Exec(Runtime,'/silent /install','',SW_HIDE,ewWaitUntilTerminated,Code) then begin
    Result := 'WebView2 运行库安装未能启动，请检查当前用户的安装权限。';
    Exit;
  end;
  Log('Microsoft WebView2 runtime installer exit ' + IntToStr(Code));
  if not HasRuntime then
    Result := '未检测到可用的 WebView2 运行库，未替换应用。请检查网络和设备安装限制。'
  else if CheckForMutexes(ApplicationMutexes('')) then
    Result := '请先保存并关闭正在运行的统材助手。';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  RegisteredExe, Startup, Expected: String;
begin
  { Uninstall does not inherit /TCACCEPTANCE. Check the registered production
    uninstaller before Inno removes its key. Do not touch Run during setup,
    a cancelled uninstall, or removal of any other instance. }
  if CurUninstallStep = usUninstall then begin
    RemovingProduct := RegQueryStringValue(HKCU64, ProductKey, 'UninstallString', RegisteredExe) and
      (CompareText(RemoveQuotes(RegisteredExe), ExpandConstant('{uninstallexe}')) = 0);
  end else if (CurUninstallStep = usPostUninstall) and RemovingProduct then begin
    if FileExists(ExpandConstant('{app}\统材助手.exe')) then Exit;
    Expected := '"' + ExpandConstant('{app}\统材助手.exe') + '" --startup';
    if RegQueryStringValue(HKCU64, RunKey, RunName, Startup) and (CompareText(Startup, Expected) = 0) then
      if not RegDeleteValue(HKCU64, RunKey, RunName) then Log('TC: could not remove matching startup entry');
  end;
end;

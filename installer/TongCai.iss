; The Rust packager compiles this template in a private staging folder.
#include "setup-info.iss"

[Setup]
AppId=TongCai.Classic.Workbench{code:InstanceSuffix}
AppName=统材助手
AppVersion={#TCVersion}
AppVerName=统材助手 {#TCVersion}
VersionInfoVersion={#TCVersion}.0
#ifdef TCCatalog
VersionInfoProductName=统材助手（自有材料库版）
#else
VersionInfoProductName=统材助手
#endif
VersionInfoDescription=统材助手 {#TCVersion}  原生安装程序
VersionInfoProductVersion={#TCVersion}.0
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
Compression=lzma2/max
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
#ifdef TCCatalog
Source: "materials.json"; DestDir: "{app}\data"; Flags: onlyifdoesntexist uninsneveruninstall
#endif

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
  if IsAcceptance then
    Result := Result + ',Local\TongCaiClassicQA'
  else
    Result := Result + ',Local\TongCaiWorkbenchWorker';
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

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExeName: String;
  Hi, Lo: Cardinal;
begin
  Result := '';
  if not IsolatedTarget then begin
    Result := '安装目录与其他实例或用户数据目录重叠，已停止安装。';
    Exit;
  end;
  if CheckForMutexes(ApplicationMutexes('')) then begin
    Result := '请先保存并关闭统材助手，并断开正在运行的 MCP 客户端。';
    Exit;
  end;
  ExeName := ExpandConstant('{app}\统材助手.exe');
  if FileExists(ExeName) then begin
    if not GetVersionNumbers(ExeName, Hi, Lo) then begin
      Result := '目标目录内有无法确认版本的同名文件，安装已停止。';
      Exit;
    end;
    if (Hi > {#TCVersionHi}) or ((Hi = {#TCVersionHi}) and (Lo > {#TCVersionLo})) then begin
      Result := '已经安装较新的统材助手，本次安装不会降级。';
      Exit;
    end;
  end;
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

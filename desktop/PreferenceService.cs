using System;
using System.IO;
using System.Text;
using System.Diagnostics;
using System.Reflection;
using System.Web.Script.Serialization;
using Microsoft.Win32;

namespace TongCai {
 internal sealed class Preferences {
  public bool autoUpdate {get;set;}
  public bool startup {get;set;}
  public string density {get;set;}
  public string appearance {get;set;}
  public string lastCheck {get;set;}
  public Preferences(){density="comfortable";appearance="modern";lastCheck="";}
  public Preferences Copy(){return (Preferences)MemberwiseClone();}
 }
 internal sealed class PreferenceService {
  internal const string Repository="https://github.com/paopaoluo/TongCaiAssistant";
  const string RunKey=@"Software\Microsoft\Windows\CurrentVersion\Run";
  const string RunValue="TongCaiAssistant";
  readonly string file,command;
  readonly bool test;
  readonly JavaScriptSerializer json=new JavaScriptSerializer {MaxJsonLength=4096};
  internal Preferences State {get;private set;}
  internal string Warning {get;private set;}
  internal PreferenceService(string root,bool verify){
   file=Path.Combine(root,"preferences.json");
   command="\""+Assembly.GetEntryAssembly().Location+"\" --startup";
   test=verify;
   State=new Preferences();
   Warning="";
   try{
    if(File.Exists(file)&&new FileInfo(file).Length<=4096)State=json.Deserialize<Preferences>(File.ReadAllText(file,Encoding.UTF8))??new Preferences();
    if(State.density!="compact")State.density="comfortable";
    if(State.appearance!="classic")State.appearance="modern";
   }catch(Exception){State=new Preferences();Warning="无法读取原设置，已恢复默认显示并关闭自动更新。";}
   if(!test){
    try{State.startup=String.Equals(ReadRunValue(),command,StringComparison.OrdinalIgnoreCase);}
    catch(Exception){State.startup=false;Warning="无法核实登录启动项，请检查系统权限。";}
   }
  }
  static string ReadRunValue(){
   using(var key=Registry.CurrentUser.OpenSubKey(RunKey))return key==null?null:key.GetValue(RunValue) as string;
  }
  void UpdateRun(bool enabled){
   if(test)return;
   string existing=ReadRunValue();
   if(!String.IsNullOrEmpty(existing)&&!String.Equals(existing,command,StringComparison.OrdinalIgnoreCase))
    throw new InvalidDataException("存在其他目录的统材助手启动项，未修改。请在 Windows 启动应用中核对。");
   if(enabled&&command.Length>260)throw new InvalidDataException("安装路径太长，无法写入登录启动项");
   using(var key=Registry.CurrentUser.CreateSubKey(RunKey)){
    if(enabled)key.SetValue(RunValue,command,RegistryValueKind.String);
    else key.DeleteValue(RunValue,false);
   }
   if(enabled!=String.Equals(ReadRunValue(),command,StringComparison.OrdinalIgnoreCase))
    throw new IOException("写入启动项失败，请检查系统权限");
  }
  void Commit(Preferences next){
   ProjectStore.WriteFile(file,new UTF8Encoding(false).GetBytes(json.Serialize(next)),false);
   State=next;
  }
  internal void CheckedNow(){
   var next=State.Copy();next.lastCheck=DateTime.UtcNow.ToString("o");Commit(next);
  }
  internal Preferences Set(string key,object value){
   var next=State.Copy();
   switch(key){
    case "autoUpdate":case "startup":
     if(!(value is bool))throw new InvalidDataException("开关值无效");
     if(key=="autoUpdate")next.autoUpdate=(bool)value;else next.startup=(bool)value;break;
    case "appearance":
     if((string)value!="modern"&&(string)value!="classic")throw new InvalidDataException("未知外观");
     next.appearance=(string)value;break;
    case "density":
     if((string)value!="compact"&&(string)value!="comfortable")throw new InvalidDataException("未知表格行距");
     next.density=(string)value;break;
    default:throw new InvalidDataException("没有此设置项");
   }
   var previous=State;
   if(key=="startup")UpdateRun(next.startup);
   try{Commit(next);}
   catch{if(key=="startup")UpdateRun(previous.startup);throw;}
   return State;
  }
  internal static string Link(string name){
   switch(name){
    case "community":return Repository+"/discussions";
    case "feedback":return Repository+"/issues/new?template=bug_report.md";
    case "releases":return Repository+"/releases";
    case "source":return Repository;
    default:throw new InvalidDataException("不支持此链接");
   }
  }
  internal static string Uninstaller {
   get{
    var path=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"卸载","unins000.exe");
    if(!File.Exists(path)||!File.Exists(Path.ChangeExtension(path,".dat")))return null;
    if((File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)return null;
    return path;
   }
  }
  internal static string ReadLibraries(){
   var f=new FileInfo(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"data","materials.json"));
   if(!f.Exists)return null;
   if(f.Length>6000000||(f.Attributes&FileAttributes.ReparsePoint)!=0)throw new InvalidDataException("本机材料库文件无效，未载入");
   return File.ReadAllText(f.FullName,new UTF8Encoding(false,true));
  }
 }
}

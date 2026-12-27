using System;
using System.IO;
using System.Text;
using System.Collections.Generic;
using TongCai;

class SettingsChecks {
 static int tests;
 static void Check(bool value,string label){
  if(!value)throw new Exception(label);
  tests++; Console.WriteLine("PASS "+label);
 }
 static int Main(string[] args){
  Console.OutputEncoding=new UTF8Encoding(false);
  try{
   var folder=Path.GetFullPath(args[0]);
   if(Directory.Exists(folder))throw new Exception("test directory exists");
   Directory.CreateDirectory(folder);
   var service=new PreferenceService(folder,true);
   Check(!service.State.autoUpdate&&!service.State.startup,"首次启动两项均关闭");
   Check(!File.Exists(Path.Combine(folder,"preferences.json")),"只查看不写开关");
   service.Set("density","compact");
   service.Set("startup",true);service.Set("autoUpdate",true);
   var loaded=new PreferenceService(folder,true);
   Check(loaded.State.density=="compact"&&loaded.State.startup&&loaded.State.autoUpdate,"隔离环境持久化并重开，未写真实自启项");
   bool refused=false;
   try{service.Set("startup","yes");}catch(InvalidDataException){refused=true;}
   Check(refused,"错误类型无法启用开关");
   loaded.Set("startup",false);loaded.Set("autoUpdate",false);
   var again=new PreferenceService(folder,true);
   Check(!again.State.autoUpdate&&!again.State.startup,"关闭后重开仍关闭");
   Check(PreferenceService.Link("community").EndsWith("/discussions"),"固定社区链接");
   Check(PreferenceService.Link("feedback").Contains("/issues/new"),"固定反馈链接");
   refused=false;try{PreferenceService.Link("other");}catch(InvalidDataException){refused=true;}
   Check(refused,"拒绝未知外部入口");
   File.WriteAllText(Path.Combine(folder,"preferences.json"),"{broken");
   var reset=new PreferenceService(folder,true);
   Check(!reset.State.autoUpdate&&!reset.State.startup,"配置损坏安全回落");
   Console.WriteLine("TOTAL "+tests);return 0;
  }catch(Exception e){Console.Error.WriteLine(e.Message);return 1;}
 }
}

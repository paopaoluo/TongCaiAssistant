using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;
using System.Collections.Generic;
using TongCai;

internal static class StoreChecks {
 static readonly JavaScriptSerializer Json=new JavaScriptSerializer();
 static void Check(bool ok,string name){ if(!ok)throw new Exception(name);Console.WriteLine("PASS "+name); }
 static void Refuse(Action a,string name){
  bool failed=false;
  try{a();}catch(InvalidDataException){failed=true;}catch(IOException){failed=true;}
  Check(failed,name);
 }
 static void Main(string[] args){
  Console.OutputEncoding=new UTF8Encoding(false);
  var folder=Path.GetFullPath(args[0]);
  if(Directory.Exists(folder))throw new InvalidOperationException("Use a new test directory");
  var s=new ProjectStore(folder);
  var id=new string('a',24);var other=new string('b',24);
  Func<string,string,string> doc=(i,name)=>Json.Serialize(new{format="tongcai-project",id=i,name=name,no="TEST",version=2,lines=new int[2],sample=true,updated="2026-01-01"});
  string one=doc(id,"版本甲"),two=doc(id,"版本乙"),three=doc(other,"工程丙");
  var file=Path.Combine(folder,"Projects",id+".tcproj");
  Check(s.Load()==null,"初次启动不产生正式工程");
  s.Save(id,one);Check(s.Load()==one&&!File.Exists(file+".bak"),"首次保存");
  s.Save(id,two);Check(s.Read(id,true)==one,"下一次保存只保留原始上版");
  s.Save(id,two);Check(s.Read(id,true)==one,"重复写入当前内容不覆盖上一版");
  s.Save(other,three);s.Remember(id);Check(s.Load()==two&&s.Read(id,true)==one,"切换只改当前标识");
  Refuse(()=>s.Save(id,three),"拒绝写入与标识不一致的工程");
  Refuse(()=>s.Read("错误",false),"错误标识不被接受");
  Check(s.Read(id,false)==two&&s.Read(id,true)==one,"拒绝后两个版本均保留");
  File.WriteAllText(file,"{bad",new UTF8Encoding(false));
  Refuse(()=>s.Load(),"截断的当前工程不自动保存");
  Check(s.Read(id,true)==one&&File.ReadAllText(file)=="{bad","上版仍可独立读取，保留坏文件");
  var data=Json.Serialize(s.List());
  Check(data.Contains("版本甲")&&data.Contains("工程丙")&&data.Contains("\"damaged\":true"),"有备份的损坏工程出现在列表中");
  Refuse(()=>s.Save(id,two),"坏文件不能覆盖最后可用备份");
  File.Delete(file);
  Check(Json.Serialize(s.List()).Contains("版本甲"),"仅剩备份时也在可恢复列表中");
  File.WriteAllText(file,three);
  Refuse(()=>s.Read(id,false),"错位文件不误打开");
  Check(s.Read(other,false)==three,"操作一个工程不影响另一工程");
  Check(!Directory.GetFiles(Path.Combine(folder,"Projects"),"*.tmp").Any(),"临时文件已清理");
 }
}

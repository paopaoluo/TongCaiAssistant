using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;

namespace TongCai {
 // All native project operations are dispatched in order, outside the UI thread.
 internal sealed class ProjectStore {
  readonly string directory, last;
  static readonly UTF8Encoding Utf = new UTF8Encoding(false,true);
  static readonly Regex Id = new Regex(@"\A[a-f0-9]{24}\z");
  readonly JavaScriptSerializer json = new JavaScriptSerializer {MaxJsonLength=25000000,RecursionLimit=80};
  const long MaxBytes=60000000;
  readonly Dictionary<string,Summary> summaries=new Dictionary<string,Summary>();
  string activeId, activeText;
  internal ProjectStore(string root){
   directory=Path.Combine(root,"Projects");last=Path.Combine(root,"last.txt");
   Directory.CreateDirectory(directory);
  }
  internal static void WriteFile(string dst,byte[] bytes,bool keepBackup){
   var temp=dst+"."+Guid.NewGuid().ToString("N")+".tmp";
   try{
    using(var stream=new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
     stream.Write(bytes,0,bytes.Length);stream.Flush(true);
    }
    if(File.Exists(dst))File.Replace(temp,dst,keepBackup?dst+".bak":null,true);
    else File.Move(temp,dst);
   }finally{if(File.Exists(temp))File.Delete(temp);}
  }
  string FileName(string id,bool backup){
   if(!Id.IsMatch(id??""))throw new InvalidDataException("工程标识不正确");
   return Path.Combine(directory,id+".tcproj"+(backup?".bak":""));
  }
  Dictionary<string,object> Parse(string id,string text){
   try{
    if(text.Length>json.MaxJsonLength)throw new InvalidDataException("工程超过 2500 万字符，请拆分");
    var data=json.Deserialize<Dictionary<string,object>>(text);
    if(data!=null&&String.Equals(data["format"] as string,"tongcai-project")&&
       String.Equals(data["id"] as string,id)&&data["lines"] is IList&&
       !String.IsNullOrWhiteSpace(data["name"] as string))return data;
   }catch(ArgumentException){}catch(InvalidOperationException){}catch(KeyNotFoundException){}
   throw new InvalidDataException("工程文件损坏或标识不一致，请从打开工程中恢复上一存档");
  }
  static string ReadText(string path){
   var info=new FileInfo(path);
   if(!info.Exists)throw new FileNotFoundException("工程文件不存在，可在打开工程中检查上一存档。");
   if(info.Length>MaxBytes)throw new InvalidDataException("工程文件大于 60 MB");
   if((info.Attributes & FileAttributes.ReparsePoint)!=0)throw new InvalidDataException("请选择本地工程文件");
   try{return File.ReadAllText(path,Utf);}
   catch(DecoderFallbackException){throw new InvalidDataException("工程文件字符编码无效");}
  }
  internal string Read(string id,bool backup){
   var text=ReadText(FileName(id,backup));Parse(id,text);
   if(!backup){activeId=id;activeText=text;}
   return text;
  }
  internal string Load(){
   return File.Exists(last)?Read(File.ReadAllText(last,Utf).Trim(),false):null;
  }
  internal bool Remember(string id){
   if(!File.Exists(FileName(id,false)))throw new FileNotFoundException("未找到上次打开的工程");
   if(!File.Exists(last)||File.ReadAllText(last,Utf)!=id)WriteFile(last,Utf.GetBytes(id),false);
   return true;
  }
  internal bool Save(string id,string text){
   string path=FileName(id,false);
   Parse(id,text);
   if(Utf.GetByteCount(text)>MaxBytes)throw new InvalidDataException("工程大于 60 MB，请拆分");
   if(File.Exists(path)){
    string current=ReadText(path);
    if(current==text){activeText=current;activeId=id;return Remember(id);}
    if(activeId==id&&current!=activeText)
     throw new IOException("磁盘上的工程已被其他程序更改，未覆盖。请先导出备份。");
    if(activeId!=id)Parse(id,current);
   }else if(activeId==id||File.Exists(path+".bak")){
    throw new IOException("原工程已移动或丢失，未覆盖已有备份。请先导出备份。");
   }
   WriteFile(path,Utf.GetBytes(text),true);
   activeId=id;activeText=text;
   summaries.Remove(path);summaries.Remove(path+".bak");
   return Remember(id);
  }
  sealed class Summary {
   public string Name, No, Updated;
   public bool Sample;
   public int Count;
   public DateTime Modified;
   public long Length;
  }
  Summary Describe(string id,string path){
   try{
    var file=new FileInfo(path);
    if(!file.Exists)return null;
    Summary cached;
    if(summaries.TryGetValue(path,out cached)&&cached.Length==file.Length&&cached.Modified==file.LastWriteTimeUtc)return cached;
    var data=Parse(id,ReadText(path));
    var result=new Summary{
     Name=(string)data["name"], No=data.ContainsKey("no")?data["no"] as string:"",
     Updated=data.ContainsKey("updated")?data["updated"] as string:"",
     Count=((IList)data["lines"]).Count, Sample=data.ContainsKey("sample")&&true.Equals(data["sample"]),
     Modified=file.LastWriteTimeUtc,Length=file.Length
    };
    summaries[path]=result;return result;
   }catch(InvalidDataException){return null;}catch(IOException){return null;}catch(UnauthorizedAccessException){return null;}
  }
  internal List<object> List(){
   var items=new List<object>();
   var ids=new HashSet<string>();
   foreach(var path in Directory.EnumerateFiles(directory,"*.tcproj*")){
    var name=Path.GetFileName(path);
    if(Regex.IsMatch(name,@"\A[a-f0-9]{24}\.tcproj(?:\.bak)?\z"))ids.Add(name.Substring(0,24));
   }
   foreach(string id in ids){
    string path=FileName(id,false);
    var main=Describe(id,path);
    bool backup=File.Exists(path+".bak");
    var item=main??Describe(id,path+".bak");
    if(item!=null)items.Add(new{id=id,name=item.Name,no=item.No,updated=item.Updated,sample=item.Sample,
      count=item.Count,damaged=main==null,hasBackup=backup});
    else items.Add(new{id=id,name="无法读取的工程 "+id.Substring(0,8),no="",updated="",sample=false,
      count=0,damaged=true,hasBackup=backup});
   }
   return items;
  }
 }
}

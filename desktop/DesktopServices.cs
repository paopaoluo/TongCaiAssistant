using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Web.WebView2.Core;

namespace TongCai {
 // The renderer chooses an action, never a URL, a registry location or an executable.
 internal sealed class DesktopServices : IDisposable {
  readonly bool test;
  readonly string root;
  readonly string current=Assembly.GetExecutingAssembly().GetName().Version.ToString(3);
  readonly PreferenceService preferences;
  readonly ReleaseService releases;
  CancellationTokenSource request;
  ReleaseInfo available;
  string staged;
  bool uninstall,autoStaged,autoPending;
  internal bool CanInstall {get{return PreferenceService.Uninstaller!=null;}}
  internal DesktopServices(string directory,bool verify,string publicXml){
   root=directory;test=verify;
   preferences=new PreferenceService(directory,verify);
   releases=new ReleaseService(directory,current,publicXml);
  }
  internal object Config(){
   string catalog=null,warning=preferences.Warning;
   try{catalog=PreferenceService.ReadLibraries();}
   catch(Exception){warning="未能载入本机材料库，请检查安装目录中的库文件。";}
   return new{prefs=preferences.State,version=current,installed=CanInstall,catalog=catalog,warning=warning,test=test};
  }
  internal object Memory(CoreWebView2 core){
   var ids=new HashSet<int>();
   int own;
   using(var self=Process.GetCurrentProcess()){own=self.Id;ids.Add(own);}
   bool complete=true;
   try{foreach(var child in core.Environment.GetProcessInfos())ids.Add((int)child.ProcessId);}
   catch(Exception){complete=false;}
   long total=0,host=0;int count=0;
   foreach(int id in ids){
    try{
     using(var proc=Process.GetProcessById(id)){
      long bytes=proc.WorkingSet64;total+=bytes;if(id==own)host=bytes;count++;
     }
    }catch(ArgumentException){}catch(InvalidOperationException){}catch(System.ComponentModel.Win32Exception){complete=false;}
   }
   return new{bytes=total,host=host,count=count,complete=complete};
  }
  internal object Set(string key,object value){
   var state=preferences.Set(key,value);
   if(key=="autoUpdate"&&!state.autoUpdate){
    if(request!=null&&autoPending)request.Cancel();
    if(autoStaged){staged=null;autoStaged=false;}
   }
   return state;
  }
  internal bool Link(string key){
   var address=PreferenceService.Link(key);
   if(!test)Process.Start(new ProcessStartInfo(address){UseShellExecute=true});
   return true;
  }
  internal bool QueueUninstall(){
   if(!CanInstall)throw new InvalidOperationException("当前为免安装目录。已备份工程后可自行移除该程序目录。");
   if(test)throw new InvalidOperationException("验收模式不启动卸载。");
   uninstall=true;return true;
  }
  internal void CancelExit(){uninstall=false;}
  internal void CancelDownload(){
   if(request!=null)request.Cancel();
   staged=null;autoStaged=false;
  }
  internal async Task<object> UpdateAsync(bool download,bool automatic){
   if(test)throw new InvalidOperationException("隔离验收模式不联网，也不安装更新。");
   if(automatic&&!preferences.State.autoUpdate)throw new InvalidOperationException("自动更新已关闭。");
   if(request!=null)throw new InvalidOperationException("已有更新任务正在进行。");
   if(!download&&staged!=null)return new{release=available,ready=true,automatic=autoStaged,checkedAt=preferences.State.lastCheck};
   if(download&&!CanInstall)throw new InvalidOperationException("请从发布页下载安装版后再使用自动更新。");
   var tokenSource=new CancellationTokenSource();
   tokenSource.CancelAfter(TimeSpan.FromSeconds(download?180:30));
   autoPending=automatic;request=tokenSource;
   try{
    if(!download){
     var result=await releases.CheckAsync(tokenSource.Token);
     tokenSource.Token.ThrowIfCancellationRequested();
     available=result;preferences.CheckedNow();
    }else{
     if(available==null||!available.available||!available.canInstall)throw new InvalidOperationException("请先检查可用的正式版本。");
     var path=await releases.DownloadAsync(available,tokenSource.Token);
     tokenSource.Token.ThrowIfCancellationRequested();
     if(automatic&&!preferences.State.autoUpdate)throw new OperationCanceledException();
     staged=path;autoStaged=automatic;
    }
    return new{release=available,ready=staged!=null,automatic=autoStaged,checkedAt=preferences.State.lastCheck};
   }catch(OperationCanceledException){throw new InvalidOperationException("检查或下载已取消，或网络超时。");}
   catch(System.Net.Http.HttpRequestException){throw new InvalidOperationException("无法连接 GitHub。请检查网络，或稍后重试。");}
   finally{request=null;tokenSource.Dispose();autoPending=false;}
  }
  // Executed only after a successful save, closing the application and releasing its mutex.
  internal void AfterExit(){
   if(test)return;
   string app=AppDomain.CurrentDomain.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar);
   if(uninstall){
    var path=PreferenceService.Uninstaller;
    if(path!=null)Process.Start(new ProcessStartInfo(path){UseShellExecute=true,WorkingDirectory=app});
    return;
   }
   if(staged==null||available==null||!CanInstall||(autoStaged&&!preferences.State.autoUpdate))return;
   if(!releases.VerifyReady(available,staged))throw new InvalidDataException("更新文件复核未通过，本次未安装。");
   string args="/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /DIR=\""+app+"\" /LOG=\""+Path.Combine(root,"update-install.log")+"\"";
   Process.Start(new ProcessStartInfo(staged,args){
    UseShellExecute=false,WorkingDirectory=Path.GetDirectoryName(staged),
    WindowStyle=ProcessWindowStyle.Hidden,CreateNoWindow=true
   });
  }
  public void Dispose(){
   if(request!=null)request.Cancel();
   releases.Dispose();
  }
 }
}

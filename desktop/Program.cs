using System;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;
using System.Collections.Generic;
using System.Drawing;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
[assembly: AssemblyTitle("统材助手")]
[assembly: AssemblyProduct("统材助手")]
[assembly: AssemblyDescription("工艺管道材料统计 · 本地独立实现")]
namespace TongCai {
 internal static class Entry {
  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  [STAThread] static void Main(string[] args) {
   try{SetProcessDpiAwarenessContext(new IntPtr(-4));}catch(EntryPointNotFoundException){}
   Application.EnableVisualStyles();
   Application.SetCompatibleTextRenderingDefault(false);
   bool verify=Array.IndexOf(args,"--verify")>=0;
   bool startup=Array.IndexOf(args,"--startup")>=0;
   MainForm form=null;bool created;
   using(var mutex=new Mutex(true,verify?"Local\\TongCaiClassicQA":"Local\\TongCaiClassic",out created)){
    if(!created){
     if(!verify&&!startup)MessageBox.Show("统材助手已打开。请切换到原窗口继续操作。","统材助手",MessageBoxButtons.OK,MessageBoxIcon.Information);
     return;
    }
    try{form=new MainForm(verify,startup);Application.Run(form);}
    catch(Exception ex){MainForm.Error(verify,ex.Message);}
    finally{mutex.ReleaseMutex();}
   }
   if(form!=null){
    try{form.FinishServices();}
    catch(Exception e){MainForm.Error(verify,"未能完成更新或卸载操作。"+e.Message);}
   }
  }
 }
 internal sealed class MainForm:Form{
  private readonly WebView2 web=new WebView2();
  private readonly bool verify,startup;
  private readonly DesktopServices services;
  private bool savedBeforeExit;
  private bool ready,allowClose,closing;
  private readonly string root,projects;
  private readonly ProjectStore store;
  private readonly SemaphoreSlim projectQueue=new SemaphoreSlim(1,1);
  private readonly JavaScriptSerializer json=new JavaScriptSerializer {MaxJsonLength=70000000,RecursionLimit=80};
  private static readonly UTF8Encoding Utf=new UTF8Encoding(false);
  private static readonly string qaDir=Path.Combine(Path.GetTempPath(),"TongCaiClassic-ReleaseQA");
  protected override bool ShowWithoutActivation {get{return verify||startup;}}
  internal void FinishServices(){
   try{if(savedBeforeExit)services.AfterExit();}finally{services.Dispose();}
  }
  public static void Error(bool verify,string msg){
   if(verify){Directory.CreateDirectory(qaDir);File.WriteAllText(Path.Combine(qaDir,"error.log"),msg,Utf);Environment.ExitCode=3;}
   else MessageBox.Show(msg,"统材助手",MessageBoxButtons.OK,MessageBoxIcon.Error);
  }
  internal MainForm(bool isTest,bool onLogon){
   verify=isTest;startup=onLogon&&!isTest;
   root=verify?qaDir:Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"TongCaiClassic");
   projects=Path.Combine(root,"Projects");
   store=new ProjectStore(root);
   services=new DesktopServices(root,verify,Resource("release-public.xml"));
   Text="统材助手";
   BackColor=Color.FromArgb(46,142,193);
   Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath);
   AutoScaleMode=AutoScaleMode.None;
   var area=Screen.PrimaryScreen.WorkingArea;
   MinimumSize=new Size(Math.Min(995,area.Width),Math.Min(640,area.Height));
   ClientSize=new Size(1262,846);
   if(verify){StartPosition=FormStartPosition.Manual;Location=new Point(-26000,-24000);ShowInTaskbar=false;}
   else{StartPosition=FormStartPosition.CenterScreen;if(area.Width<1300||area.Height<920)WindowState=FormWindowState.Maximized;}
   if(startup)WindowState=FormWindowState.Minimized;
   web.Dock=DockStyle.Fill;web.DefaultBackgroundColor=BackColor;
   Controls.Add(web);
   FormClosing+=OnClosing;Shown+=Start;
  }
  static string Resource(string name){
   using(var stream=Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
   using(var sr=new StreamReader(stream,Encoding.UTF8))return sr.ReadToEnd();
  }
  private async void Start(object sender,EventArgs evt){
   try{
    if(verify)Location=new Point(-26000,-24000);
    var opts=new CoreWebView2EnvironmentOptions("--disable-background-networking");
    var env=await CoreWebView2Environment.CreateAsync(null,Path.Combine(root,"WebView"),opts);
    await web.EnsureCoreWebView2Async(env);
    var core=web.CoreWebView2;
    core.Settings.IsWebMessageEnabled=true;core.Settings.AreHostObjectsAllowed=false;
    core.Settings.AreDefaultContextMenusEnabled=true;core.Settings.AreDevToolsEnabled=false;
    core.Settings.IsStatusBarEnabled=false;core.Settings.IsZoomControlEnabled=false;
    core.Settings.IsPasswordAutosaveEnabled=false;core.Settings.IsGeneralAutofillEnabled=false;
    core.WebMessageReceived+=OnWebMessage;
    core.NewWindowRequested+=(s,e)=>e.Handled=true;
    core.NavigationStarting+=(s,e)=>{
     if(verify)File.AppendAllText(Path.Combine(qaDir,"nav.log"),e.Uri.Substring(0,Math.Min(32,e.Uri.Length))+"\r\n",Utf);
     if(ready||!(e.Uri=="about:blank"||e.Uri.StartsWith("data:text/html",StringComparison.OrdinalIgnoreCase)))e.Cancel=true;
    };
    core.PermissionRequested+=(s,e)=>e.State=CoreWebView2PermissionState.Deny;
    core.DocumentTitleChanged+=(s,e)=>{string title=core.DocumentTitle;if(!String.IsNullOrEmpty(title))Text=title;};
    core.NavigationCompleted+=async(s,e)=>{
     if(!e.IsSuccess){Error(verify,"页面载入失败 "+e.WebErrorStatus);return;}
     ready=true;
     if(verify)await VerifyLaunch();
    };
    core.NavigateToString(Resource("workbench.html"));
   }catch(Exception error){
    Error(verify,"程序启动失败，请确认 WebView2 运行环境和程序文件齐全。\r\n"+error.Message);
    allowClose=true;Close();
   }
  }
  private object ProjectOperation(Dictionary<string,object> msg){
   switch((string)msg["op"]){
    case "load":return store.Load();
    case "open":return store.Read((string)msg["id"],false);
    case "previous":return store.Read((string)msg["id"],true);
    case "remember":return store.Remember((string)msg["id"]);
    case "save":return store.Save((string)msg["id"],(string)msg["text"]);
    case "list":return store.List();
    default:throw new InvalidOperationException("工程操作不存在");
   }
  }
  private async Task<object> ProjectOperationAsync(Dictionary<string,object> msg){
   await projectQueue.WaitAsync();
   try{return await Task.Run(()=>ProjectOperation(msg));}
   finally{projectQueue.Release();}
  }
  private object Dispatch(Dictionary<string,object> msg){
   var op=(string)msg["op"];
   switch(op){
    case "config":return services.Config();
    case "memory":return services.Memory(web.CoreWebView2);
    case "preference":return services.Set((string)msg["key"],msg["value"]);
    case "link":return services.Link((string)msg["key"]);
    case "cancelUpdate":services.CancelDownload();return true;
    case "uninstall":services.QueueUninstall();BeginInvoke(new Action(Close));return true;
    case "defaultTags":{
     const string path=@"D:\111";
     var f=new FileInfo(path);
     if(!f.Exists||f.Length>10000000||f.Attributes.HasFlag(FileAttributes.ReparsePoint))throw new IOException("未找到可读的 D:\\111。可点“选择源文件”或粘贴管号。");
     return Convert.ToBase64String(File.ReadAllBytes(path));
    }
    case "export":{
     var name=Path.GetFileName((string)msg["filename"]);var suffix=Path.GetExtension(name).ToLowerInvariant();
     if(!Regex.IsMatch(suffix,@"^\.(xlsx|txt|dxf|csv|tcproj|zip)$"))throw new InvalidOperationException("不支持此文件类型");
     var bytes=Convert.FromBase64String((string)msg["data"]);string output;
     if(suffix==".txt")bytes=Encoding.GetEncoding(936,EncoderFallback.ExceptionFallback,DecoderFallback.ExceptionFallback).GetBytes(Utf.GetString(bytes));
     if(verify){output=Path.Combine(qaDir,name);}
     else using(var dlg=new SaveFileDialog()){
      dlg.Title="导出成果";dlg.FileName=name;dlg.DefaultExt=suffix.TrimStart('.');dlg.Filter=suffix.Substring(1).ToUpperInvariant()+" 文件|*"+suffix;
      dlg.OverwritePrompt=true;dlg.RestoreDirectory=true;
      if(dlg.ShowDialog(this)!=DialogResult.OK)return false;
      output=dlg.FileName;
      if(!String.Equals(Path.GetExtension(output),suffix,StringComparison.OrdinalIgnoreCase))throw new IOException("文件扩展名需要为 "+suffix);
      if(output.StartsWith(projects+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase))throw new IOException("请将备份保存在项目数据目录之外");
     }
     ProjectStore.WriteFile(output,bytes,false);return true;
    }
    case "exit":BeginInvoke(new Action(Close));return true;
    case "finish":
     if(!closing)throw new InvalidOperationException("没有待完成的关闭请求");
     savedBeforeExit=true;allowClose=true;BeginInvoke(new Action(Close));return true;
    case "cancelClose":services.CancelExit();closing=false;return true;
    default:throw new InvalidOperationException("操作不存在");
   }
  }
  private string ReadDwg(byte[] data){
   if(data.Length<6||data.Length>32000000||Encoding.ASCII.GetString(data,0,4)!="AC10")throw new InvalidDataException("不是支持的 DWG 或超过 32 MB。");
   string reader=Environment.GetEnvironmentVariable("TONGCAI_DWG_LIB");
   if(String.IsNullOrWhiteSpace(reader)){
    string adjacent=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"cad","libredwg");
    reader=Directory.Exists(adjacent)?adjacent:Path.GetFullPath(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,@"..\TongCai-QA-Libs\libredwg-0.10.1\package"));
   }
   var node=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"nodejs","node.exe");
   if(!File.Exists(node)){
    var package=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),@"Microsoft\WinGet\Packages\OpenJS.NodeJS_Microsoft.Winget.Source_8wekyb3d8bbwe");
    if(Directory.Exists(package))foreach(string bin in Directory.GetDirectories(package,"node-v*-win-x64"))if(File.Exists(Path.Combine(bin,"node.exe")))node=Path.Combine(bin,"node.exe");
   }
   string script=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"cad","TCTags.mjs");
   if(!File.Exists(node)||!File.Exists(script)||!Directory.Exists(reader)||File.ReadAllText(script,Utf)!=Resource("reader.mjs"))
    throw new FileNotFoundException("未找到本机 DWG 取号扩展，可另存文本 DXF 或使用 TCID。");
   var cfg=new System.Diagnostics.ProcessStartInfo(node,"--max-old-space-size=768 --no-addons \""+script+"\" \""+reader+"\"");
   cfg.UseShellExecute=false;cfg.CreateNoWindow=true;cfg.WindowStyle=System.Diagnostics.ProcessWindowStyle.Hidden;
   cfg.RedirectStandardInput=true;cfg.RedirectStandardOutput=true;cfg.RedirectStandardError=true;cfg.StandardOutputEncoding=Utf;
   cfg.WorkingDirectory=Path.GetDirectoryName(script);cfg.EnvironmentVariables.Remove("NODE_OPTIONS");
   using(var tool=System.Diagnostics.Process.Start(cfg)){
    var output=tool.StandardOutput.ReadToEndAsync();
    var error=tool.StandardError.ReadToEndAsync();
    var pushing=Task.Run(()=>{using(var st=tool.StandardInput.BaseStream){st.Write(data,0,data.Length);}});
    if(!tool.WaitForExit(24000)){tool.Kill();tool.WaitForExit();throw new TimeoutException("读取 DWG 超时，请改用文本 DXF");}
    if(tool.ExitCode!=0||!pushing.Wait(1200)||!output.Wait(1200)||!error.Wait(1200))throw new InvalidDataException("无法完整读取此 DWG。请使用 TCID 或另存为文本 DXF。");
    return output.Result;
   }
  }
  private async void OnWebMessage(object sender,CoreWebView2WebMessageReceivedEventArgs e){
   if(e.Source!="about:blank")return;
   string request="";string result;
   try{
    string raw=e.WebMessageAsJson;
    var msg=raw.Length>65536
     ?await Task.Run(()=>new JavaScriptSerializer {MaxJsonLength=70000000,RecursionLimit=80}.Deserialize<Dictionary<string,object>>(raw))
     :json.Deserialize<Dictionary<string,object>>(raw);
    request=(string)msg["request"];
    object value;
    string op=(string)msg["op"];
    if(op=="save"||op=="load"||op=="open"||op=="remember"||op=="previous"||op=="list"){
     value=await ProjectOperationAsync(msg);
    }else if(op=="checkUpdates"||op=="downloadUpdate"){
     value=await services.UpdateAsync(op=="downloadUpdate",msg.ContainsKey("automatic")&&true.Equals(msg["automatic"]));
    }else if(op=="readDwg"){
     var drawing=Convert.FromBase64String((string)msg["data"]);
     value=await Task.Run(()=>ReadDwg(drawing));
    }else value=Dispatch(msg);
    result=value is string&&((string)value).Length>65536
     ?await Task.Run(()=>new JavaScriptSerializer {MaxJsonLength=70000000,RecursionLimit=80}.Serialize(new{request=request,value=value}))
     :json.Serialize(new{request=request,value=value});
   }catch(Exception err){result=json.Serialize(new{request=request,error=err.Message});}
   if(!web.IsDisposed&&web.CoreWebView2!=null)web.CoreWebView2.PostWebMessageAsJson(result);
  }
  private void OnClosing(object sender,FormClosingEventArgs e){
   if(!ready||allowClose||web.CoreWebView2==null)return;
   e.Cancel=true;if(closing)return;
   closing=true;
   try{web.CoreWebView2.PostWebMessageAsJson("{\"op\":\"closing\"}");}
   catch{closing=false;allowClose=true;e.Cancel=false;}
  }
  private async Task VerifyLaunch(){
   try{
    var core=web.CoreWebView2;
    for(int i=0;i<65;i++){
     if(await core.ExecuteScriptAsync("Boolean(window.tcReady)")=="true")break;
     await Task.Delay(100);
    }
    var state=await core.ExecuteScriptAsync("({title:document.title,ready:!!window.tcReady,menus:Array.from(document.querySelectorAll('.topMenu'),x=>x.textContent),count:document.querySelectorAll('.entry-grid tr[data-r]').length,width:innerWidth,height:innerHeight,dialog:document.querySelector('dialog[open]')?.textContent||''})");
    File.WriteAllText(Path.Combine(qaDir,"startup.json"),state,Utf);
    using(var s=File.Create(Path.Combine(qaDir,"entry.png")))await core.CapturePreviewAsync(CoreWebView2CapturePreviewImageFormat.Png,s);
    var probe=Path.Combine(qaDir,"read-test.dwg");
    if(File.Exists(probe))File.WriteAllText(Path.Combine(qaDir,"reader-test.json"),await Task.Run(()=>ReadDwg(File.ReadAllBytes(probe))),Utf);
    await core.ExecuteScriptAsync(Resource("check.js"));
    for(int i=0;i<120;i++){
     await Task.Delay(125);
     string result=await core.ExecuteScriptAsync("window.verifyResult||null");
     if(result!="null"){File.WriteAllText(Path.Combine(qaDir,"checks.json"),result,Utf);return;}
    }
    throw new Exception("自检未返回结果");
   }catch(Exception e){Error(true,e.ToString());}
  }
 }
}

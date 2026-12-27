// Compile with desktop/ReleaseService.cs, /r:System.Net.Http.dll /r:System.Web.Extensions.dll.
using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using TongCai;

class ReleaseChecks {
 const string Latest="https://api.github.com/repos/paopaoluo/TongCaiAssistant/releases/latest";
 const string Download="https://github.com/paopaoluo/TongCaiAssistant/releases/download/v2.10.0/";
 const string Setup="TongCaiAssistant-Setup-x64.exe";
 static readonly CancellationToken None=CancellationToken.None;
 static int tests;
 static void Check(bool condition,string label){
  if(!condition)throw new Exception(label);
  Console.WriteLine("PASS "+label);tests++;
 }

 // No network transport, even on unexpected requests.
 sealed class Fake : HttpMessageHandler {
  internal Func<string,HttpResponseMessage> Reply;
  internal int Count;
  protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request,CancellationToken token){
   Count++;
   if(request.Method!=HttpMethod.Get||request.Headers.UserAgent.Count==0)throw new Exception("请求类型或客户端标识错误");
   return Task.FromResult(Reply(request.RequestUri.AbsoluteUri));
  }
 }
 static HttpResponseMessage Release(string tag,bool draft=false,bool preview=false,object[] assets=null,string body="修复导出"){
  var json=new JavaScriptSerializer().Serialize(new {
   draft=draft,prerelease=preview,tag_name=tag,published_at="2026-12-01T00:00:00Z",
   body=body,assets=assets??new object[0]
  });
  return new HttpResponseMessage(HttpStatusCode.OK){Content=new StringContent(json,Encoding.UTF8,"application/json")};
 }
 static object Asset(string name,string url,long size){
  return new {name=name,browser_download_url=url,size=size,state="uploaded"};
 }
 static HttpResponseMessage Bytes(byte[] data){
  return new HttpResponseMessage(HttpStatusCode.OK){Content=new ByteArrayContent(data)};
 }
 static HttpResponseMessage Redirect(string to){
  var response=new HttpResponseMessage(HttpStatusCode.Redirect);
  response.Headers.Location=new Uri(to);return response;
 }
 sealed class Chunked : MemoryStream {
  internal Chunked(byte[] data):base(data){}
  public override bool CanSeek {get{return false;}}
 }
 // Simulates Framework HTTP streams which ignore cancellation after headers arrive.
 sealed class Paused : MemoryStream {
  readonly TaskCompletionSource<int> pending=new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
  readonly Action onPause;
  bool first=true;
  internal Paused(Action onPause){this.onPause=onPause;}
  public override bool CanSeek {get{return false;}}
  public override Task<int> ReadAsync(byte[] buffer,int offset,int count,CancellationToken token){
   if(first){first=false;buffer[offset]=97;return Task.FromResult(1);}
   if(onPause!=null)onPause();
   return pending.Task;
  }
  protected override void Dispose(bool disposing){
   pending.TrySetResult(0);base.Dispose(disposing);
  }
 }
 static async Task CheckCancellation(string root,string key,ReleaseInfo info,byte[] signature){
  foreach(string mode in new[]{"取消","超时","关闭服务"}){
   var fake=new Fake();
   using(var cancel=new CancellationTokenSource())
   using(var service=new ReleaseService(root,"2.2.0",key,fake,mode=="超时"?350:3000)){
    bool partial=false;
    fake.Reply=url=>url.EndsWith(".sig")?Bytes(signature):new HttpResponseMessage(HttpStatusCode.OK){
     Content=new StreamContent(new Paused(()=>{
      partial=true;
      if(mode=="取消")cancel.Cancel();
      if(mode=="关闭服务")service.Dispose();
     }))
    };
    bool stopped=false;
    var download=service.DownloadAsync(info,cancel.Token);
    if(await Task.WhenAny(download,Task.Delay(5000))!=download)throw new Exception("下载没有按时退出");
    try{await download;}
    catch(OperationCanceledException e){stopped=mode=="关闭服务"||(mode=="取消"&&e.CancellationToken==cancel.Token);}
    catch(TimeoutException e){stopped=mode=="超时"&&e.Message.Contains("超时");}
    Check(partial&&stopped&&Directory.GetFiles(root,"*",SearchOption.AllDirectories).Length==0&&
     Directory.GetDirectories(root,"*.part",SearchOption.AllDirectories).Length==0,
     mode+"后释放阻塞流并清理半成品");
   }
  }
 }
 static async Task CheckDownloads(ReleaseService service,ReleaseInfo info,Fake fake,byte[] signature){
  const string CDN="https://release-assets.githubusercontent.com/github-production-release-asset/example?token=fake";
  fake.Reply=url=>url==Latest?Redirect(CDN):null;
  await Refused(()=>service.CheckAsync(None),"版本接口不跟随重定向");
  foreach(string bad in new[]{
   "http://release-assets.githubusercontent.com/a","https://release-assets.githubusercontent.com.fake.invalid/a",
   "https://user@objects.githubusercontent.com/a","https://objects.githubusercontent.com:444/a",
   "https://github.com/other/repo/releases/download/v2.10.0/"+Setup
  }){
   fake.Reply=url=>url==Download+Setup+".sig"||url==Download+Setup?Redirect(bad):null;
   await Refused(()=>service.DownloadAsync(info,None),"拒绝非授权的重定向 "+new Uri(bad).Authority);
  }
  fake.Reply=url=>Redirect(CDN);
  await Refused(()=>service.DownloadAsync(info,None),"限制重定向次数");
  fake.Reply=url=>url.EndsWith(".sig")?Bytes(new byte[signature.Length+1]):Bytes(Encoding.ASCII.GetBytes("abc"));
  await Refused(()=>service.DownloadAsync(info,None),"签名长度必须与公钥一致","大小");
  fake.Reply=url=>url.EndsWith(".sig")?Bytes(signature):Bytes(new byte[4]);
  await Refused(()=>service.DownloadAsync(info,None),"响应头大小超出发布值","大小");
  foreach(var length in new[]{2,4}){
   fake.Reply=url=>url.EndsWith(".sig")?Bytes(signature):new HttpResponseMessage(HttpStatusCode.OK){
    Content=new StreamContent(new Chunked(new byte[length]))
   };
   await Refused(()=>service.DownloadAsync(info,None),"无长度响应也要限制并核实实际字节数 "+length,length==2?"不完整":"大小");
  }
  fake.Reply=url=>{
   if(url==Download+Setup+".sig")return Bytes(signature);
   if(url==Download+Setup)return Redirect(CDN);
   if(url==CDN)return Bytes(Encoding.ASCII.GetBytes("abc"));
   throw new Exception("意外的下载请求");
  };
  Check(service.VerifyReady(info,await service.DownloadAsync(info,None)),"接受可信 GitHub 下载重定向，仍按原版本验签");
 }
 // The known SHA-256 of ASCII "abc" fixes the exact format independently of the verifier.
 static byte[] Sign(RSACryptoServiceProvider signer,string version){
  string message="TongCaiAssistant\n"+version+"\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n";
  using(var sha=SHA256.Create())return signer.SignData(Encoding.ASCII.GetBytes(message),sha);
 }
 static async Task Refused(Func<Task> operation,string label,string expected=""){
  try{await operation();}
  catch(InvalidDataException e){
   Check(e.Message.Length>0&&!e.Message.Contains("://")&&e.Message.Contains(expected),label);return;
  }
  throw new Exception("未拒绝 "+label);
 }
 static async Task Run(string root,RSACryptoServiceProvider signer){
  var fake=new Fake();
  using(var service=new ReleaseService(root,"2.2.0",signer.ToXmlString(false),fake)){
   Check(fake.Count==0&&!Directory.Exists(root),"构造服务不联网、不写入目录");
   fake.Reply=url=>url==Latest?Release("v2.10.0"):null;
   var info=await service.CheckAsync(None);
   Check(info.version=="2.10.0"&&info.available&&!info.canInstall&&info.notes=="修复导出"
    &&info.published=="2026-12-01T00:00:00Z","仅查正式版，2.10.0 高于 2.2.0，缺少签名包只提示");
   foreach(var old in new[]{"v2.1.99","v2.2.0"}){
    fake.Reply=url=>Release(old);
    info=await service.CheckAsync(None);
    Check(!info.available&&!info.canInstall,"相同或更低版本不升级 "+old);
   }
   fake.Reply=url=>Release("v3.0.0",true);
   Check(!(await service.CheckAsync(None)).available,"忽略草稿");
   fake.Reply=url=>Release("v3.0.0-beta",false,true);
   Check(!(await service.CheckAsync(None)).available,"忽略预发布");
   fake.Reply=url=>Release("v2.10.0.1");
   await Refused(()=>service.CheckAsync(None),"拒绝四段版本号");
   fake.Reply=url=>Bytes(Encoding.UTF8.GetBytes("{\"draft\":true}"));
   Check(!(await service.CheckAsync(None)).available,"草稿即使缺少其他字段也直接跳过");
   fake.Reply=url=>Bytes(Encoding.UTF8.GetBytes("{broken"));
   await Refused(()=>service.CheckAsync(None),"损坏的发布信息有明确提示","版本信息");
   fake.Reply=url=>Bytes(new byte[1024*1024+1]);
   await Refused(()=>service.CheckAsync(None),"发布信息限制为 1 MiB","大小");
   fake.Reply=url=>new HttpResponseMessage(HttpStatusCode.Forbidden);
   await Refused(()=>service.CheckAsync(None),"GitHub 限流有明确提示","限制");
   var exe=Asset(Setup,Download+Setup,3);
   var sig=Asset(Setup+".sig",Download+Setup+".sig",signer.KeySize/8);
   foreach(var bad in new Dictionary<string,object[]>{
    {"缺少签名",new[]{exe}},
    {"签名版本不一致",new[]{exe,Asset(Setup+".sig",Download.Replace("2.10.0","2.9.0")+Setup+".sig",signer.KeySize/8)}},
    {"安装器来自其他仓库",new[]{Asset(Setup,Download.Replace("paopaoluo","other")+Setup,3),sig}},
    {"附件地址带查询参数",new[]{Asset(Setup,Download+Setup+"?other",3),sig}},
    {"大小等于 64 MiB",new[]{Asset(Setup,Download+Setup,64L*1024*1024),sig}},
    {"离线安装器",new[]{Asset("offline.exe",Download+"offline.exe",3),sig}},
    {"签名重复",new[]{exe,sig,sig}}
   }){
    fake.Reply=url=>Release("v2.10.0",assets:bad.Value);
    info=await service.CheckAsync(None);
    Check(info.available&&!info.canInstall,bad.Key+"时只显示版本");
   }
   int requests=fake.Count;
   await Refused(()=>service.DownloadAsync(info,None),"不可安装的版本禁止下载");
   Check(requests==fake.Count,"不合格附件不发起请求");
   fake.Reply=url=>Release("v2.10.0",assets:new[]{exe,sig},body:"说明 https://other.invalid/a.exe javascript:alert(1)");
   info=await service.CheckAsync(None);
   Check(info.available&&info.canInstall,"官方同版本轻量包与签名齐全");
   string shown=new JavaScriptSerializer().Serialize(info);
   Check(!shown.Contains("://")&&!shown.Contains("javascript:")&&shown.Contains("说明"),"界面只获得文案与版本状态");
   byte[] payload=Encoding.ASCII.GetBytes("abc"),signature=Sign(signer,"2.9.0");
   fake.Reply=url=>{
    if(url==Download+Setup+".sig")return Bytes(signature);
    if(url==Download+Setup)return Bytes(payload);
    throw new Exception("意外的下载地址 "+url);
   };
   await Refused(()=>service.DownloadAsync(info,None),"相同内容的旧版签名无法跨版本使用");
   signature=Sign(signer,info.version);
   payload[0]++;
   await Refused(()=>service.DownloadAsync(info,None),"下载时发现安装包被改动");
   Check(Directory.GetFiles(root,"*",SearchOption.AllDirectories).Length==0,"校验失败未保留下载文件");
   payload[0]--;
   string path=await service.DownloadAsync(info,None);
   Check(Path.IsPathRooted(path)&&Path.GetFileName(path)==Setup&&service.VerifyReady(info,path),"验签通过并复核缓存中的安装包");
   requests=fake.Count;
   Check(await service.DownloadAsync(info,None)==path&&requests==fake.Count,"已验签缓存复用前再次校验");
   using(var another=EphemeralSigner())
   using(var untrusted=new ReleaseService(root,"2.2.0",another.ToXmlString(false),new Fake()))
    Check(!untrusted.VerifyReady(info,path),"不同公钥不能验证同一份缓存");
   string other=Path.Combine(root,Setup);
   File.Copy(path,other);File.Copy(path+".sig",other+".sig");
   Check(!service.VerifyReady(info,other),"即使签名正确也拒绝缓存目录外的文件");
   Check(!service.VerifyReady(new ReleaseInfo("2.11.0",true,3),path),"缓存必须与已选版本匹配");
   signature[0]^=1;File.WriteAllBytes(path+".sig",signature);
   Check(!service.VerifyReady(info,path),"安装前复核能发现被替换的签名");
   signature[0]^=1;File.WriteAllBytes(path+".sig",signature);
   File.WriteAllText(path,"abd",new UTF8Encoding(false));
   Check(!service.VerifyReady(info,path),"安装前复核能发现同大小内容篡改");
   Check(service.VerifyReady(info,await service.DownloadAsync(info,None)),"重新下载可恢复损坏的缓存");
   var otherFake=new Fake();
   using(var otherService=new ReleaseService(Path.Combine(root,"download"),"2.2.0",signer.ToXmlString(false),otherFake))
    await CheckDownloads(otherService,info,otherFake,signature);
   await CheckCancellation(Path.Combine(root,"cancel"),signer.ToXmlString(false),info,signature);
   fake.Reply=url=>{throw new HttpRequestException("offline https://other.invalid");};
   try{await service.CheckAsync(None);throw new Exception("网络错误未上报");}
   catch(IOException ex){Check(ex.Message.Contains("网络")&&!ex.Message.Contains("://"),"网络错误显示中文且不带外部地址");}
  }
 }
 static RSACryptoServiceProvider EphemeralSigner(){
  var csp=new CspParameters(24){Flags=CspProviderFlags.CreateEphemeralKey|CspProviderFlags.NoPrompt};
  return new RSACryptoServiceProvider(3072,csp){PersistKeyInCsp=false};
 }
 static int Main(){
  Console.OutputEncoding=new UTF8Encoding(false);
  string root=Path.Combine(Path.GetTempPath(),"TongCai-ReleaseChecks-"+Guid.NewGuid().ToString("N"));
  try{
   using(var signer=EphemeralSigner()){
    Run(root,signer).GetAwaiter().GetResult();
   }
   Console.WriteLine("TOTAL "+tests);return 0;
  }catch(Exception e){Console.Error.WriteLine(e);return 1;}
  finally{if(Directory.Exists(root))Directory.Delete(root,true);}
 }
}

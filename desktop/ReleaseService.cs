using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace TongCai {
 internal class ReleaseInfo {
  public bool available {get;private set;}
  public bool canInstall {get;private set;}
  public string version {get;private set;}
  public string notes {get;private set;}
  public string published {get;private set;}
  internal readonly long SetupLength;
  internal ReleaseInfo(string version="",bool newer=false,long size=0,string notes="",string published=""){
   this.version=version;available=newer;canInstall=newer&&size>0;SetupLength=size;
   this.notes=notes;this.published=published;
  }
 }

 internal sealed class ReleaseService : IDisposable {
  const string Latest="https://api.github.com/repos/paopaoluo/TongCaiAssistant/releases/latest";
  const string Downloads="https://github.com/paopaoluo/TongCaiAssistant/releases/download/v";
  const string Setup="TongCaiAssistant-Setup-x64.exe";
  const int SetupLimit=64*1024*1024-1;
  const int MetadataLimit=1024*1024;
  readonly Version current;
  readonly RSAParameters publicKey;
  readonly HttpClient client;
  readonly string root,cache;
  readonly object publishLock=new object();
  readonly CancellationTokenSource stopping=new CancellationTokenSource();
  readonly int downloadTimeoutMs;
  readonly bool systemHttp;
  int disposed;

  internal ReleaseService(string root,string currentVersion,string publicXml)
   :this(root,currentVersion,publicXml,new HttpClientHandler{
    AllowAutoRedirect=false,UseCookies=false,UseDefaultCredentials=false
   }){
   systemHttp=true;
  }

  internal ReleaseService(string root,string currentVersion,string publicXml,HttpMessageHandler handler,int downloadTimeoutMs=180000){
   this.downloadTimeoutMs=downloadTimeoutMs;
   this.root=Path.GetFullPath(root);
   cache=Path.Combine(this.root,"Updates");
   current=VersionNumber(currentVersion);
   try{
    using(var rsa=Verifier()){
     rsa.FromXmlString(publicXml);
     if(!rsa.PublicOnly)throw new CryptographicException();
     publicKey=rsa.ExportParameters(false);
    }
   }catch(Exception ex){throw new InvalidDataException("内置的更新验签公钥无效。",ex);}
   client=new HttpClient(handler){Timeout=Timeout.InfiniteTimeSpan};
   client.DefaultRequestHeaders.UserAgent.ParseAdd("TongCaiAssistant/"+currentVersion);
  }

  public void Dispose(){
   if(Interlocked.Exchange(ref disposed,1)!=0)return;
   stopping.Cancel();client.Dispose();stopping.Dispose();
  }

  static RSACryptoServiceProvider Verifier(){
   var csp=new CspParameters(24){Flags=CspProviderFlags.CreateEphemeralKey|CspProviderFlags.NoPrompt};
   return new RSACryptoServiceProvider(csp){PersistKeyInCsp=false};
  }

  static Version VersionNumber(string value){
   Version number;
   if(!Version.TryParse(value,out number)||number.Build<0||number.Revision>=0||number.ToString()!=value)
    throw new InvalidDataException("版本号无效，应为三段数字。");
   return number;
  }

  static object Get(Dictionary<string,object> data,string name){
   object value;
   return data!=null&&data.TryGetValue(name,out value)?value:null;
  }

  // Only the exact, unique uploaded asset is eligible. Never retain a URL from JSON.
  static long AssetSize(object[] assets,string version,string name){
   if(assets==null)return 0;
   long size=0;
   foreach(var item in assets){
    var asset=item as Dictionary<string,object>;
    if(Get(asset,"name") as string!=name)continue;
    object length=Get(asset,"size"),state=Get(asset,"state");
    if(size!=0||!(length is int||length is long)||(state!=null&&!Equals(state,"uploaded"))||
     Get(asset,"browser_download_url") as string!=Downloads+version+"/"+name)return 0;
    size=Convert.ToInt64(length);
    if(size<=0)return 0;
   }
   return size;
  }

  ReleaseInfo ParseRelease(string json){
   Dictionary<string,object> data;
   try{
    data=new JavaScriptSerializer{MaxJsonLength=MetadataLimit,RecursionLimit=24}
     .DeserializeObject(json) as Dictionary<string,object>;
   }catch(Exception ex){throw new InvalidDataException("GitHub 的版本信息格式无效。",ex);}
   object draft=Get(data,"draft"),preview=Get(data,"prerelease");
   if(Equals(draft,true)||Equals(preview,true))return new ReleaseInfo();
   if(!(draft is bool)||!(preview is bool))throw new InvalidDataException("GitHub 未提供有效的发布状态。");
   string tag=Get(data,"tag_name") as string;
   if(String.IsNullOrEmpty(tag)||tag[0]!='v')throw new InvalidDataException("正式版本标签应为 vX.Y.Z。");
   string version=tag.Substring(1);
   var number=VersionNumber(version);
   var assets=Get(data,"assets") as object[];
   long size=AssetSize(assets,version,Setup);
   if(size>SetupLimit||AssetSize(assets,version,Setup+".sig")!=publicKey.Modulus.Length)size=0;
   string notes=Get(data,"body") as string??"",published=Get(data,"published_at") as string??"";
   if(notes.Length>4096)notes=notes.Substring(0,4096)+"…";
   notes=Regex.Replace(notes,@"(?:[A-Za-z][A-Za-z0-9+.\-]{0,31}:|//|\\\\)\S*","[链接已省略]")
    .Replace("<","＜").Replace(">","＞");
   if(!Regex.IsMatch(published,@"\A[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z\z"))published="";
   return new ReleaseInfo(version,number>current,size,notes,published);
  }

  // HttpClient's own timeout ends at ResponseHeadersRead. Keep one deadline through the body.
  async Task<T> TimedAsync<T>(CancellationToken token,int milliseconds,Func<CancellationToken,Task<T>> operation){
   using(var timeout=CancellationTokenSource.CreateLinkedTokenSource(token,stopping.Token)){
    timeout.CancelAfter(milliseconds);
    try{
     timeout.Token.ThrowIfCancellationRequested();
     var result=await operation(timeout.Token).ConfigureAwait(false);
     timeout.Token.ThrowIfCancellationRequested();
     return result;
    }catch(Exception ex){
     token.ThrowIfCancellationRequested();
     if(stopping.IsCancellationRequested)throw new OperationCanceledException("更新已取消。",ex);
     if(timeout.IsCancellationRequested||ex is OperationCanceledException)
      throw new TimeoutException("更新请求超时，请稍后重试。",ex);
     if(ex is InvalidDataException)throw;
     if(ex is HttpRequestException||ex is WebException)throw new IOException("无法连接 GitHub，请检查网络后重试。",ex);
     if(ex is IOException||ex is UnauthorizedAccessException)
      throw new IOException("更新读写失败，请检查网络、磁盘空间和缓存目录权限。",ex);
     if(ex is CryptographicException)throw new InvalidDataException("无法校验更新包签名。",ex);
     throw;
    }
   }
  }

  internal async Task<ReleaseInfo> CheckAsync(CancellationToken token){
   return await TimedAsync(token,20000,async ct=>{
    using(var data=new MemoryStream()){
     await FetchAsync(Latest,data,MetadataLimit,ct).ConfigureAwait(false);
     return ParseRelease(Encoding.UTF8.GetString(data.ToArray()));
    }
   }).ConfigureAwait(false);
  }

  bool Eligible(ReleaseInfo release){
   return release!=null&&release.available&&release.canInstall&&release.SetupLength<=SetupLimit&&
    VersionNumber(release.version)>current;
  }

  static void RequirePlain(string path){
   if((File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)
    throw new InvalidDataException("更新缓存不能使用链接或重解析点。");
  }

  bool VerifyPair(ReleaseInfo release,string path){
   RequirePlain(path);RequirePlain(path+".sig");
   using(var file=File.OpenRead(path))
   using(var signature=new BinaryReader(File.OpenRead(path+".sig")))
   using(var sha=SHA256.Create())
   using(var rsa=Verifier()){
    if(file.Length!=release.SetupLength||signature.BaseStream.Length!=publicKey.Modulus.Length)return false;
    byte[] bytes=signature.ReadBytes(publicKey.Modulus.Length);
    string digest=BitConverter.ToString(sha.ComputeHash(file)).Replace("-","").ToLowerInvariant();
    // SignRelease.cs signs these three ASCII lines, including the final LF.
    byte[] message=Encoding.ASCII.GetBytes("TongCaiAssistant\n"+release.version+"\n"+digest+"\n");
    rsa.ImportParameters(publicKey);
    return rsa.VerifyData(message,sha,bytes);
   }
  }

  internal bool VerifyReady(ReleaseInfo release,string path){
   try{
    if(!Eligible(release))return false;
    string folder=Path.Combine(cache,"v"+release.version);
    if(!String.Equals(path,Path.Combine(folder,Setup),StringComparison.OrdinalIgnoreCase))return false;
    RequirePlain(root);RequirePlain(cache);RequirePlain(folder);
    return VerifyPair(release,path);
   }catch(Exception){return false;}
  }

  static void RemovePair(string folder){
   RequirePlain(folder);
   string file=Path.Combine(folder,Setup);
   File.Delete(file);File.Delete(file+".sig");
   Directory.Delete(folder); // Never remove unrelated files recursively.
  }

  internal async Task<string> DownloadAsync(ReleaseInfo release,CancellationToken token){
   return await TimedAsync(token,downloadTimeoutMs,ct=>Task.Run(()=>DownloadCoreAsync(release,ct),ct)).ConfigureAwait(false);
  }

  async Task<string> DownloadCoreAsync(ReleaseInfo release,CancellationToken token){
   token.ThrowIfCancellationRequested();
   if(!Eligible(release))throw new InvalidDataException("此版本没有可用的官方轻量安装包和签名。");
   string folder=Path.Combine(cache,"v"+release.version);
   string target=Path.Combine(folder,Setup);
   if(VerifyReady(release,target)){token.ThrowIfCancellationRequested();return target;}
   Directory.CreateDirectory(root);RequirePlain(root);
   Directory.CreateDirectory(cache);RequirePlain(cache);
   string stage=Path.Combine(cache,Guid.NewGuid().ToString("N")+".part");
   string file=Path.Combine(stage,Setup);
   string url=Downloads+release.version+"/"+Setup;
   Directory.CreateDirectory(stage);
   try{
    RequirePlain(stage);
    using(var sig=new FileStream(file+".sig",FileMode.CreateNew,FileAccess.Write,FileShare.None,4096,true))
     await FetchAsync(url+".sig",sig,publicKey.Modulus.Length,token,true).ConfigureAwait(false);
    using(var output=new FileStream(file,FileMode.CreateNew,FileAccess.Write,FileShare.None,65536,true))
     await FetchAsync(url,output,(int)release.SetupLength,token,true).ConfigureAwait(false);
    if(!VerifyPair(release,file))throw new InvalidDataException("更新包签名校验失败，已拒绝此安装包。");
    // Expose the verified installer and its signature together, on the same volume.
    lock(publishLock){
     token.ThrowIfCancellationRequested();
     RequirePlain(root);RequirePlain(cache);
     if(Directory.Exists(folder)){
      if(VerifyReady(release,target))return target;
      RemovePair(folder);
     }
     Directory.Move(stage,folder);
     stage=null;
    }
    return target;
   }finally{if(stage!=null&&Directory.Exists(stage))RemovePair(stage);}
  }

  static bool TrustedAssetHost(Uri to){
   return to!=null&&to.IsAbsoluteUri&&to.Scheme==Uri.UriSchemeHttps&&to.IsDefaultPort&&
    to.UserInfo.Length==0&&to.Fragment.Length==0&&
    (to.Host=="release-assets.githubusercontent.com"||to.Host=="objects.githubusercontent.com"||
     to.Host=="github-releases.githubusercontent.com");
  }

  async Task<HttpResponseMessage> GetAsync(string url,CancellationToken token){
   // Old Framework hosts can default to TLS 1.0. Do not change system defaults at startup.
   if(systemHttp){
    var protocols=ServicePointManager.SecurityProtocol;
    if(protocols!=(SecurityProtocolType)0&&(protocols&SecurityProtocolType.Tls12)==0)
     ServicePointManager.SecurityProtocol=protocols|SecurityProtocolType.Tls12;
   }
   var uri=new Uri(url);
   for(int redirects=0;;redirects++){
    token.ThrowIfCancellationRequested();
    var response=await client.GetAsync(uri,HttpCompletionOption.ResponseHeadersRead,token).ConfigureAwait(false);
    if(response.StatusCode==HttpStatusCode.OK&&response.Content!=null)return response;
    using(response){
     int status=(int)response.StatusCode;
     if(status==403||status==429)throw new InvalidDataException("GitHub 暂时限制了请求，请稍后重试。");
     if(status!=301&&status!=302&&status!=303&&status!=307&&status!=308)
      throw new InvalidDataException("无法获取 GitHub 发布信息或附件，HTTP "+status+"。");
     uri=response.Headers.Location;
     if(url==Latest||redirects>=3||!TrustedAssetHost(uri))
      throw new InvalidDataException("已拒绝不可信或过多的更新下载重定向。");
    }
   }
  }

  async Task FetchAsync(string url,Stream output,int limit,CancellationToken token,bool exact=false){
   using(var response=await GetAsync(url,token).ConfigureAwait(false)){
    var length=response.Content.Headers.ContentLength;
    if(length>limit||(exact&&length.HasValue&&length!=limit))throw new InvalidDataException("下载大小超限或与发布信息不符。");
    using(token.Register(response.Dispose))
    using(var input=await response.Content.ReadAsStreamAsync().ConfigureAwait(false)){
     byte[] buffer=new byte[65536];
     int total=0;
     while(true){
      int count=await input.ReadAsync(buffer,0,buffer.Length,token).ConfigureAwait(false);
      if(count==0)break;
      total+=count;
      if(total>limit)throw new InvalidDataException("下载内容超过大小限制。");
      await output.WriteAsync(buffer,0,count,token).ConfigureAwait(false);
     }
     token.ThrowIfCancellationRequested();
     if(total==0||(length.HasValue&&total!=length)||(exact&&total!=limit))throw new InvalidDataException("下载内容为空或不完整。");
    }
   }
  }
 }
}

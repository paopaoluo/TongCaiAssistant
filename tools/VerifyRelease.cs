// Optional read-only check. Never launches the installer or changes application settings.
using System;
using System.IO;
using System.Text;
using System.Threading;
using TongCai;

internal static class VerifyRelease {
 static int Main(string[] args) {
  Console.OutputEncoding=new UTF8Encoding(false);
  try {
   if(args.Length!=3)throw new ArgumentException("VerifyRelease <new cache folder> <public.xml> <version or --live>");
   string dir=Path.GetFullPath(args[0]);
   if(Directory.Exists(dir))throw new IOException("Choose a new output folder.");
   Directory.CreateDirectory(dir);
   string xml=File.ReadAllText(args[1]);
   using(var service=new ReleaseService(dir,"0.0.0",xml)){
    string path;
    ReleaseInfo release;
    if(args[2]=="--live"){
     release=service.CheckAsync(CancellationToken.None).GetAwaiter().GetResult();
     if(!release.available||!release.canInstall)throw new Exception("No applicable stable signed installer for "+release.version);
     path=service.DownloadAsync(release,CancellationToken.None).GetAwaiter().GetResult();
     using(var current=new ReleaseService(dir,release.version,xml)){
      if(current.CheckAsync(CancellationToken.None).GetAwaiter().GetResult().available)
       throw new Exception("Release changed during verification");
     }
    }else{
     var version=new Version(args[2]);
     if(version.ToString(3)!=args[2])throw new InvalidDataException("Use a three-part version");
     const string filename="TongCaiAssistant-Setup-x64.exe";
     string file=Path.GetFullPath(filename);
     var target=Path.Combine(dir,"Updates","v"+args[2]);
     Directory.CreateDirectory(target);
     path=Path.Combine(target,filename);
     File.Copy(file,path);File.Copy(file+".sig",path+".sig");
     release=new ReleaseInfo(args[2],true,new FileInfo(file).Length);
    }
    if(!service.VerifyReady(release,path))throw new InvalidDataException("Verification failed");
    Console.WriteLine("Verified "+release.version+" | "+path);
    return 0;
   }
  }catch(Exception ex){
   Console.Error.WriteLine(ex.GetType().Name+": "+ex.Message);
   if(ex.InnerException!=null)Console.Error.WriteLine(ex.InnerException.GetType().Name);
   return 1;
  }
 }
}

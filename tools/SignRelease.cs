// Offline release signing utility. Build only as a separate console tool.
// The current user's Windows key container holds the private key. It is never put in a build.
using System;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
class SignRelease {
 static int Main(string[] args) {
  try{
   bool initialize=args.Length==2&&args[0]=="--init";
   if(!initialize&&args.Length!=3)throw new ArgumentException("SignRelease --init public.xml | SignRelease public.xml version setup.exe");
   string publicFile=args[initialize?1:0];
   var p=new CspParameters(24);
   p.KeyContainerName="TongCaiAssistant.Release.v1";
   p.Flags=CspProviderFlags.NoPrompt|(initialize?CspProviderFlags.UseNonExportableKey:CspProviderFlags.UseExistingKey);
   using(var signer=new RSACryptoServiceProvider(3072,p)){
    signer.PersistKeyInCsp=true;
    var xml=signer.ToXmlString(false);
    if(initialize){
     if(File.Exists(publicFile)&&File.ReadAllText(publicFile).Trim()!=xml)throw new Exception("Refusing to replace a different trust anchor.");
     File.WriteAllText(publicFile,xml+Environment.NewLine,new UTF8Encoding(false));
     Console.WriteLine("Public verification key saved ("+signer.KeySize+" bits).");return 0;
    }
    if(File.ReadAllText(publicFile).Trim()!=xml)throw new Exception("Signing identity differs from the trusted public key.");
    if(!Regex.IsMatch(args[1],@"^\d+\.\d+\.\d+$"))throw new ArgumentException("Use a three-part version.");
    byte[] payload=File.ReadAllBytes(args[2]);
    using(var sha=SHA256.Create()){
     string digest=BitConverter.ToString(sha.ComputeHash(payload)).Replace("-","").ToLowerInvariant();
     var message=Encoding.ASCII.GetBytes("TongCaiAssistant\n"+args[1]+"\n"+digest+"\n");
     byte[] signature=signer.SignData(message,sha);
     if(!signer.VerifyData(message,sha,signature))throw new Exception("Release signature verification failed.");
     File.WriteAllBytes(args[2]+".sig",signature);
     Console.WriteLine("Signed "+args[1]+" "+digest);
    }
   }
   return 0;
  }catch(Exception ex){Console.Error.WriteLine(ex.Message);return 1;}
 }
}

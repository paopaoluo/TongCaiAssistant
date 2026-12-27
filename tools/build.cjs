'use strict';
const fs=require('node:fs'),path=require('node:path'),{execFileSync}=require('node:child_process');
const root=path.resolve(__dirname,'..');
const release=require('../release.json'),crypto=require('node:crypto');
const Zip=require('jszip');
require('./bundle.cjs');
const dir=path.join(root,'build','win-x64');
fs.mkdirSync(dir,{recursive:true});
function icon(){
 const size=64, image=Buffer.alloc(40+4*size*size+size*size/8), header=Buffer.alloc(22);
 image.writeUInt32LE(40);image.writeUInt32LE(size,4);image.writeUInt32LE(size*2,8);
 image.writeUInt16LE(1,12);image.writeUInt16LE(32,14);image.writeUInt32LE(size*size*4,20);
 for(let y=0;y<size;y++)for(let x=0;x<size;x++){
  const dx=Math.max(0,Math.abs(x-31.5)-14),dy=Math.max(0,Math.abs(y-31.5)-14);
  let c=dx*dx+dy*dy<=16*16?0xff11675f:0;
  if((y>=17&&y<=24&&x>=14&&x<=49)||(x>=28&&x<=35&&y>=21&&y<=48))c=0xffeef8f6;
  if(((x>=14&&x<=17||x>=46&&x<=49)&&y>=14&&y<=27)||(x>=25&&x<=38&&y>=46&&y<=49))c=0xffffd074;
  image.writeUInt32LE(c,40+((size-y-1)*size+x)*4);
  if(!c)image[40+size*size*4+(size-y-1)*8+(x>>3)]|=128>>(x%8);
 }
 header.writeUInt16LE(1,2);header.writeUInt16LE(1,4);header[6]=header[7]=size;
 header.writeUInt16LE(1,10);header.writeUInt16LE(32,12);header.writeUInt32LE(image.length,14);header.writeUInt32LE(22,18);
 fs.writeFileSync(path.join(root,'build','tc.ico'),Buffer.concat([header,image]));
}
(async()=>{
 const sdk=fs.readFileSync(process.argv[2]||process.env.TC_SDK||path.join(process.env.TC_DOWNLOADS||(fs.existsSync('E:/RJ/Downloads')?'E:/RJ/Downloads':path.join(require('node:os').homedir(),'Downloads')),release.sdk));
 if(crypto.createHash('sha256').update(sdk).digest('hex')!==release.sdkSha256)throw Error('WebView2 SDK 与已核对的版本不一致');
 if(!/^\d+\.\d+$/.test(release.version))throw Error('版本号无效');
 const version=release.version+'.0.0';
 const attributes=['AssemblyVersion','AssemblyFileVersion'].map(k=>'[assembly: System.Reflection.'+k+'("'+version+'")]').join('\n');
 fs.writeFileSync(path.join(root,'build','version.cs'),attributes);
 const zip=await Zip.loadAsync(sdk,{checkCRC32:true});
 for(const name of ['lib/net462/Microsoft.Web.WebView2.Core.dll','lib/net462/Microsoft.Web.WebView2.WinForms.dll','runtimes/win-x64/native/WebView2Loader.dll','LICENSE.txt','NOTICE.txt']){
  const entry=zip.file(name);if(!entry)throw Error(name);
  fs.writeFileSync(path.join(dir,path.basename(name)),await entry.async('nodebuffer'));
 }
 fs.copyFileSync(path.join(path.dirname(require.resolve('jszip/package.json')),'LICENSE.markdown'),path.join(dir,'JSZip-LICENSE.md'));
 fs.mkdirSync(path.join(dir,'cad'),{recursive:true});for(const f of ['TCID.lsp','TCTags.mjs'])fs.copyFileSync(path.join(root,'cad',f),path.join(dir,'cad',f));
 icon();
 const csc=path.join(process.env.WINDIR,'Microsoft.NET','Framework64','v4.0.30319','csc.exe');
 const args=['/nologo','/target:winexe','/platform:x64','/optimize+','/codepage:65001','/win32icon:build\\tc.ico','/out:build\\win-x64\\统材助手.exe','/resource:build\\index.html,workbench.html','/resource:desktop\\check.js,check.js','/resource:cad\\TCTags.mjs,reader.mjs','/resource:desktop\\release-public.xml,release-public.xml',
 ...['System.dll','System.Drawing.dll','System.Core.dll','System.Net.Http.dll','System.Windows.Forms.dll','System.Web.Extensions.dll','build\\win-x64\\Microsoft.Web.WebView2.Core.dll','build\\win-x64\\Microsoft.Web.WebView2.WinForms.dll'].map(s=>'/reference:'+s),
 'build\\version.cs','desktop\\ProjectStore.cs','desktop\\PreferenceService.cs','desktop\\ReleaseService.cs','desktop\\DesktopServices.cs','desktop\\Program.cs'];
 execFileSync(csc,args,{cwd:root,windowsHide:true,stdio:'inherit'});
 console.log('Desktop app built at',dir);
})().catch(e=>{console.error(e.message);process.exitCode=1});

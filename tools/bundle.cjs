'use strict';
const fs=require('node:fs'), path=require('node:path');
const root=path.resolve(__dirname,'..'),web=path.join(root,'web'),out=path.join(root,'build');
fs.mkdirSync(out,{recursive:true});
const read=n=>fs.readFileSync(path.join(web,n),'utf8');
const metadata=require('../release.json');
if(!/^\d+\.\d+$/.test(metadata.version)||!Array.isArray(metadata.changes))throw Error('缺少发布元数据');
let shell=read('shell.html');
const zip=fs.readFileSync(require.resolve('jszip/dist/jszip.min.js'),'utf8');
for(const [key,value] of Object.entries({APP_STYLE:['style.css','settings.css','workbench.css'].map(read).join('\n'),JSZIP:zip,ICONS:'window.TCDXF='+read('dxf.json')+';window.PROOF='+read('provenance.json')+';',LIBRARY:'window.BASELIB='+read('library.json')+';',ENGINE:'window.TC_VERSION='+JSON.stringify(metadata.version)+';window.TC_CHANGES='+JSON.stringify(metadata.changes)+';window.TC_INSTALLED='+read('installed.json')+';\n'+read('editions.js')+'\n'+read('engine.js'),TABLEIO:read('io.js')+'\n'+read('legacy.js')+'\n'+read('oldxls.js'),SETTINGS:read('settings.js'),APP:read('app.js').replace('/* PROJECT_UI */',()=>read('project-ui.js'))})){
 const tag='/*'+key+'*/';if(!shell.includes(tag))throw Error(key);shell=shell.replace(tag,()=>value.replace(/<\/script/gi,'<\\/script'));
}
if(Buffer.byteLength(shell)>1900000)throw Error('Page too large');
fs.writeFileSync(path.join(out,'index.html'),shell);
console.log('Built',Buffer.byteLength(shell),'bytes');

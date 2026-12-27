// Optional companion. The desktop passes only the selected drawing bytes, never a project or full folder.
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import fs from 'node:fs';
import {createHash} from 'node:crypto';
export function readCandidates(entities){
 const out=[],seen=new Set();
 const read=e=>{
  if(!e||typeof e!=='object')return;
  if(e.handle){if(seen.has(e.handle))return;seen.add(e.handle)}
  if(e.type==='INSERT'&&Array.isArray(e.attribs)){for(const a of e.attribs)if(a?.type==='ATTRIB')read(a);return}
  if(!['TEXT','MTEXT','ATTRIB'].includes(e.type))return;
  const raw=typeof e.text==='string'?e.text:e.text?.text??e.textValue??e.content??e.value;
  if(typeof raw!=='string'||raw.length>50000)return;
  const s=raw.replace(/\\U\+([0-9a-f]{4})/ig,(_,c)=>String.fromCharCode(parseInt(c,16))).replace(/\\[fFHCWQA][^;]*;/g,'').replace(/[{}]/g,'');
  for(const t of s.split(/\\P|\r?\n/)){
   if(t.length<=260&&t.split(/[-－–—−‑]/).length>=4)out.push(t.trim());
   if(out.length>30000)throw Error('Too many labels');
  }
 };
 for(const e of entities)read(e);
 return out;
}
if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){
 const root=path.resolve(process.argv[2]||'');
 const files=['dist/libredwg-web.js','wasm/libredwg-web.js','wasm/libredwg-web.wasm'];
 const digests=['B346614F831806FD5DA04024F0482FD24232B82BBB94FDE1F0C123690CD3D6D9','D8149B65FD46A9D453323EFE4C8DF31423F0CBFE0AA34C80518D369213396545','C97614412E3CDF44E62F520FA877A50F2304E415C009A4567CDFB957EFA0A9F9'];
 const input=fs.readFileSync(0);
 const header=input.subarray(0,6).toString('ascii');
 if(!/^AC10\d{2}$/.test(header)||input.length>32000000)throw Error('Expected a DWG drawing under 32 MB');
 files.forEach((name,i)=>{const data=fs.readFileSync(path.join(root,name));if(createHash('sha256').update(data).digest('hex').toUpperCase()!==digests[i])throw Error('Reader module version mismatch')});
 const warnings=new Set();
 const warn=(...args)=>{const text=args.join(' '),m=text.match(/error code:\s*(\d+)/i);warnings.add(m?m[1]:'读取器提示')};
 console.warn=warn;console.log=warn;console.error=warn;
 const {LibreDwg,Dwg_File_Type}=await import(pathToFileURL(path.join(root,files[0])).href);
 const tool=await LibreDwg.create(path.join(root,'wasm')+path.sep);
 const doc=tool.dwg_read_data(input.buffer.slice(input.byteOffset,input.byteOffset+input.byteLength),Dwg_File_Type.DWG);
 if(!doc)throw Error('Unsupported drawing');
 try{
  const entities=tool.convert(doc).entities;
  const tags=readCandidates(entities);
  process.stdout.write(JSON.stringify({header,entities:entities.length,tags,warnings:[...warnings]}));
 }finally{tool.dwg_free(doc)}
}

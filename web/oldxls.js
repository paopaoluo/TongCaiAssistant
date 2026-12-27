'use strict';
// Compatibility reader for the ten literal columns on the first sheet of the shipped BIFF8 equipment template.
// Read only. Unsupported record forms are reported; no embedded code, external links, or formulas are executed.
function installXls(IO){
 function readEquipmentXls(input){
  const src=new Uint8Array(input);
  const error=(msg='格式未知或数据不全')=>{throw Error('旧设备表读取失败，'+msg+'。可另存为 XLSX 或 CSV 再导入')};
  const ok=cond=>{if(!cond)error()};
  if(src.length<512||src.length>32e6||[208,207,17,224,161,177,26,225].some((v,i)=>src[i]!==v))error('仅支持 .xls 格式的原设备保温模板');
  const view=b=>new DataView(b.buffer,b.byteOffset,b.byteLength),head=view(src);
  const sector=2**head.getUint16(30,true);ok([512,4096].includes(sector)&&src.length%sector===0);
  const count=src.length/sector-1,nt=head.getUint32(44,true),start=head.getInt32(48,true);
  const get=n=>{ok(n>=0&&n<count);return src.subarray((n+1)*sector,(n+2)*sector)};
  ok(nt>0&&nt<=count&&nt*sector<=src.length);
  const fatSec=[],fat=new Int32Array(count),word=(v,j)=>v.getInt32(j,true);
  for(let i=0;i<109&&fatSec.length<nt;i++)fatSec.push(word(head,76+4*i));
  let di=word(head,68);
  const visit=new Set();
  while(fatSec.length<nt){
   ok(di>=0&&!visit.has(di));visit.add(di);const s=view(get(di));
   for(let i=0;i<sector-4&&fatSec.length<nt;i+=4)fatSec.push(word(s,i));
   di=word(s,sector-4);
  }
  let index=0;
  for(const sec of fatSec){
   const v=view(get(sec));for(let i=0;i<sector&&index<count;i+=4)fat[index++]=word(v,i);
  }
  ok(index===count);
  function chain(id){
   const seen=new Set(),items=[];
   while(id!==-2){ok(!seen.has(id));seen.add(id);items.push(get(id));id=fat[id]}
   const block=new Uint8Array(items.length*sector);items.forEach((s,n)=>block.set(s,n*sector));return block;
  }
  const dir=chain(start),dirV=view(dir),decoder=new TextDecoder('utf-16le');
  let data;
  for(let j=0;j<dir.length;j+=128){
   if(dir[j+66]!==2)continue;
   const l=dirV.getUint16(j+64,true);ok(l>=2&&l<=64);
   if(!/^(?:Workbook|Book)$/i.test(decoder.decode(dir.subarray(j,j+l-2))))continue;
   const length=dirV.getUint32(j+120,true);if(length<4096)error('不读取迷你流工作表');
   const b=chain(dirV.getInt32(j+116,true));ok(length<=b.length);data=b.subarray(0,length);break;
  }
  if(!data)error('没有普通设备工作表');
  const stream=view(data);
  function records(pos,cb){
   while(pos+4<=data.length){
    const type=stream.getUint16(pos,true),size=stream.getUint16(pos+2,true);
    pos+=4;ok(pos+size<=data.length);const b=data.subarray(pos,pos+size);
    if(type===0x2f)error('不读取受保护的工作簿');
    if(type===0x0a)return;
    cb(type,b,view(b));pos+=size;
   }
   error();
  }
  let first=null,cont=false;const pieces=[];
  records(0,(k,b,d)=>{
   if(k===0x85&&b[5]===0&&first===null)first=d.getUint32(0,true);
   if(k===0xfc||k===0x3c&&cont){pieces.push(b);cont=true}else cont=false;
  });
  if(!pieces.length||first===null)error('没有可识别的首张表');
  const sheet=new Map(),sidx=new Set();
  const set=(row,col,val)=>{
   if(col>=10)return;
   if(!sheet.has(row))sheet.set(row,[]);
   sheet.get(row)[col]=val;
  };
  function rk(n){
   let v;
   if(n&2)v=n>>2;else {const buf=new DataView(new ArrayBuffer(8));buf.setInt32(4,n&~3,true);v=buf.getFloat64(0,true)}
   return n&1?v/100:v;
  }
  records(first,(k,b,d)=>{
   if(![0xfd,0x27e,0xbd,0x203,0x6,0x204].includes(k))return;
   const row=d.getUint16(0,true),col=d.getUint16(2,true);if(col>=10)return;
   if(k===0x6||k===0x204)error('首表含公式或未支持的文本类型，请先转成值');
   if(k===0xfd){const si=d.getUint32(6,true);sidx.add(si);set(row,col,{si})}
   if(k===0x27e)set(row,col,rk(d.getInt32(6,true)));
   if(k===0x203)set(row,col,d.getFloat64(6,true));
   if(k===0xbd)for(let j=4;j+6<=b.length-2;j+=6)set(row,col+(j-4)/6,rk(d.getInt32(j+2,true)));
  });
  let seg=0,p=8;
  const countStrings=view(pieces[0]).getUint32(4,true);
  const strs=new Map();
  const step=()=>{seg++;ok(seg<pieces.length);p=0};
  const byte=()=>{if(p>=pieces[seg].length)step();ok(p<pieces[seg].length);return pieces[seg][p++]};
  const u16=()=>byte()+256*byte(),u32=()=>u16()+65536*u16();
  const stop=Array.from(sidx).reduce((m,x)=>Math.max(m,x),-1);ok(stop>=0&&stop<countStrings&&stop<250000);
  for(let i=0;i<=stop;i++){
   const chars=u16(),flags=byte(),runs=flags&8?u16():0,extension=flags&4?u32():0;
   let wide=flags&1,v='';
   for(let c=0;c<chars;c++){
    if(p===pieces[seg].length){step();wide=byte()&1}
    const chr=wide?u16():byte();if(sidx.has(i))v+=String.fromCharCode(chr);
   }
   ok(runs*4+extension<=data.length);
   for(let j=0;j<runs*4+extension;j++)byte();
   if(sidx.has(i))strs.set(i,v);
  }
  const rows=[...sheet].sort((a,b)=>a[0]-b[0]).map(([,r])=>Array.from({length:10},(_,i)=>String((typeof r[i]==='object'?strs.get(r[i].si):r[i])??'').trim()));
  return equipmentFields(rows);
 }
 function equipmentFields(rows){
  const normalized=s=>String(s??'').replace(/\s|[()（）]/g,'').toUpperCase().replace(/MM|℃|°C/g,'');
  const keys=['设备位号','设备名称','直径','直筒高度','椭圆封头','平封头','台数','保温代号','保温厚度','介质温度'];
  const allowed=[['设备位号'],['设备名称'],['直径'],['直筒高度'],['保温封头个数','椭圆封头','椭圆封头个数'],['保温平盖个数','平封头','平封头个数'],['台数','设备台数'],['保温代号'],['保温厚度'],['介质温度']];
  const start=rows.findIndex(r=>allowed.every((a,i)=>a.includes(normalized(r[i]))));
  if(start<0)throw Error('设备保温首表应有位号、名称、直径、直筒高度、封头数、平盖数、台数、保温代号、厚度和温度');
  const out=[];
  for(const row of rows.slice(start+1)){
   if(!row.some(v=>String(v??'').trim())||row[0]==='设备位号')continue;
   if(!String(row[0]??'').trim())throw Error('设备记录缺少位号，未导入');
   out.push(Object.fromEntries(keys.map((k,i)=>[k,String(row[i]??'').trim()])));
  }
  if(!out.length)throw Error('没有设备记录');
  return out;
 }
 Object.assign(IO,{readEquipmentXls,equipmentFields});
}
if(typeof module!=='undefined')module.exports=installXls;
else installXls(TableIO);

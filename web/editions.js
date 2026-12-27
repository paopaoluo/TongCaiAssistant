'use strict';
function installEditions(T,pack,patch){
 const {code,copy}=T;
 T.version=typeof module==='undefined'?window.TC_VERSION:require('../release.json').version;
 const localNames=Object.freeze({installed:'2015 原版安装库',patched:'2019 修订 + 安装底表（试配）',patch:'2019 独立修订表（1.0）'});
 const demoNames=Object.freeze({installed:'空白自建库',patched:'示例A',patch:'示例B'});
 const sampleGrades=demo=>demo?['TC1','TC2','TC3']:['L1B','L2E','L1E'];
 let catalog;
 const check=(ok,where)=>{if(!ok)throw Error('材料库格式不正确或资料不完整（'+where+'）')};
 // Only read own data properties. In particular, do not clone untrusted input via
 // JSON.stringify, which can invoke a supplied toJSON method or accessor.
 function field(obj,key,where){
  const d=Object.getOwnPropertyDescriptor(obj,key);
  check(d?.enumerable&&Object.hasOwn(d,'value'),where);
  return d.value;
 }
 function record(obj,keys,where){
  check(obj&&typeof obj==='object'&&!Array.isArray(obj)&&Reflect.ownKeys(obj).length===keys.length,where);
  return Object.fromEntries(keys.map(k=>[k,field(obj,k,where)]));
 }
 function list(arr,count,where){
  check(Array.isArray(arr)&&arr.length===count&&Reflect.ownKeys(arr).length===count+1,where);
  return Array.from({length:count},(_,i)=>field(arr,i,where));
 }
 const validText=v=>typeof v==='string'&&v.length<=512&&!/[\x00-\x1f<>]/.test(v);
 const number=v=>/^[1-9]\d{0,4}$/.test(v);
 function table(input,key,count,packed){
  const keys=key==='tracing'?['记录号','DN1','DN2']:['记录号',...T.fields[key]];
  let fields;
  if(packed){
   const [columns,rows]=list(input,2,key);
   fields=list(columns,keys.length,key);
   check(keys.every(k=>fields.includes(k)),key);
   input=rows;
  }
  const required=key==='tracing'?['DN1','DN2']:T.keyNames(key);
  const seen=new Set(),records=new Set();
  return list(input,count,key).map((row,i)=>{
   const where=key+' #'+(i+1);
   let r;
   if(packed){
    const cells=list(row,fields.length,where);
    r=Object.fromEntries(fields.map((k,j)=>[k,cells[j]]));
   }else r=record(row,keys,where);
   check(Object.values(r).every(validText)&&number(r.记录号),where);
   check(required.every(k=>r[k].trim()),where);
   if(key==='tracing')check(number(r.DN1)&&number(r.DN2)&&+r.DN2>+r.DN1,where);
   if(key==='grades')check(['弯头名称','管子名称','法兰名称','垫片名称','螺栓螺母表'].every(k=>r[k].trim()),where);
   if(key==='pipes'||key==='bolts')check(number(r.DN),where);
   if(key==='bolts')check(number(r.螺栓数量)&&number(r.螺母数量)&&['螺栓名称','螺栓规格','螺母名称','螺母规格'].every(k=>r[k].trim()),where);
   const id=key==='tracing'?r.DN1:T.keyFor(key,r),ref=code(r.表名)+'|'+r.记录号;
   check(!seen.has(id)&&!records.has(ref),where);seen.add(id);records.add(ref);
   return r;
  });
 }
 function useCatalog(input){
  const pair=record(input,['primary','revision'],'primary / revision');
  check(pair.primary&&pair.revision,'primary / revision');
  const demo=Object.hasOwn(pair.primary,'publicDemo'),marker=demo?['publicDemo']:[];
  const a=record(pair.primary,[...marker,'source','grades','pipes','bolts','tracing'],'primary');
  const b=record(pair.revision,[...marker,'name','revision','digest','grades','pipes','bolts','gaskets'],'revision');
  if(demo)check(a.publicDemo===true&&b.publicDemo===true,'publicDemo');
  check([a.source,b.digest].every(v=>typeof v==='string'&&/^[a-f0-9]{64}$/i.test(v)),'source / digest');
  check(validText(b.name)&&b.name.trim()&&b.revision===(demo?'DEMO-B':'20190923'),'revision');
  const names=demo?demoNames:localNames;
  // The two legacy snapshots have fixed sizes. Reject partial copies, including
  // missing rows, before publishing any of the three editions.
  const first={grades:table(a.grades,'grades',demo?3:18,true),pipes:table(a.pipes,'pipes',demo?3:195,true),
   bolts:table(a.bolts,'bolts',demo?3:2468,true),tracing:table(a.tracing,'tracing',demo?2:22,true),
   gaskets:[],digest:a.source};
  const second={id:'patch',name:names.patch,revision:b.revision,digest:b.digest,
   grades:table(b.grades,'grades',demo?3:23,false),pipes:table(b.pipes,'pipes',demo?3:24,false),
   bolts:table(b.bolts,'bolts',demo?3:258,false),gaskets:list(b.gaskets,0,'gaskets'),tracing:[]};
  // The independent revision may have incomplete source references. Do not
  // invent replacements for them, or quietly borrow rows for either demo.
  const grades=new Set(first.grades.map(g=>code(g.管道等级)));
  check(sampleGrades(demo).every(k=>grades.has(k))&&!coverage(first).issues.length,'primary 等级及引用');
  let installed,patched;
  if(demo){
   installed={id:'installed',name:names.installed,revision:'自建',grades:[],pipes:[],bolts:[],tracing:[],gaskets:[]};
   patched={...first,id:'patched',name:names.patched,revision:'DEMO-A',publicDemo:true};
   second.publicDemo=true;
   check(!coverage(second).issues.length&&second.grades.every(g=>grades.has(code(g.管道等级))),'示例库引用');
  }else{
   installed={...first,id:'installed',name:names.installed,revision:'2.09.20150413'};
   patched={...first,id:'patched',name:names.patched,revision:'20190923+20150413',patchDigest:b.digest,grades:second.grades};
   for(const key of ['pipes','bolts']){
    const replaced=new Set(second[key].map(r=>code(r.表名)));
    patched[key]=second[key].concat(first[key].filter(r=>!replaced.has(code(r.表名))));
   }
  }
  // Project snapshots and previously handed out editions do not share these rows.
  catalog={demo,names,db:{installed,patched,patch:second}};
 }
 function edition(id){
  if(typeof id!=='string'||!Object.hasOwn(catalog.db,id))throw Error('请选择项目库版本');
  return copy(catalog.db[id]);
 }
 const describe=g=>g?[g.管子名称,g.管子材料,g.法兰类型,g.PN].filter(Boolean).join(' / '):'无此等级';
 function compareEditions(source,dest,lines=[]){
  const index=db=>new Map(db.grades.map(g=>[code(g.管道等级),g]));
  const a=index(source),b=index(dest),uses=new Map();
  for(const l of lines)for(const k of new Set([l.grade,...l.items.map(x=>x.grade)].filter(Boolean).map(code)))uses.set(k,(uses.get(k)||0)+1);
  return [...new Set([...a.keys(),...b.keys(),...uses.keys()])].sort().map(grade=>{
   const x=a.get(grade),y=b.get(grade);
   const changed=x&&y?T.fields.grades.filter(k=>x[k]!==y[k]):[];
   return {grade,from:describe(x),to:describe(y),changed,uses:uses.get(grade)||0,state:!y?(x?'目标缺失':'均未定义'):!x?'目标新增':changed.length?'定义不同':'定义相同'};
  });
 }
 function newProject(name,id='installed',mode=id==='patch'?'explicit':T.defaultPolicy){
  const p=T.project(name,edition(id));
  p.version=2;p.takeoff=mode;p.grouping='strict';p.formatting='original';p.createdWith=T.version;return p;
 }
 function swapCopy(p,db,policy='explicit',name=''){
  const q=copy(p);q.db=copy(db);q.version=2;q.id=T.uid();q.name=name||p.name+'（换库）';q.takeoff=policy;
  q.grouping=p.grouping||'strict';q.formatting=p.formatting||'legacy';
  q.rebasedFrom={name:p.name,library:p.db.name,when:new Date().toISOString()};
  q.catalog={};q.formal={};q.adjust={};q.factors={};delete q.factorDraft;q.manual=[];
  q.extra=q.extra.filter(x=>!x.source);q.auxSources={};q.auxAudit={};q.specTrace={};q.hideDetailedBolts=false;
  for(const l of q.lines)for(const it of l.items)it.fitChecked=false;
  return q;
 }
 function coverage(db){
  const pick=arr=>new Set(arr.map(r=>code(r.表名))),pipe=pick(db.pipes),bolt=pick(db.bolts);
  const issues=[];
  for(const g of db.grades){
   const pipeName=code(g.管子壁厚表),boltName=code(g.螺栓螺母表);
   if(pipeName!=='无'&&!pipe.has(pipeName))issues.push([g.管道等级,'管子壁厚表',g.管子壁厚表||'表名空白']);
   if(boltName!=='无'&&!bolt.has(boltName))issues.push([g.管道等级,'螺栓螺母表',g.螺栓螺母表||'表名空白']);
  }
  const suggestions=[];
  for(const [grade,field,from] of issues){
   if(field!=='螺栓螺母表'||!from.includes('（')||from.endsWith('）'))continue;
   const to=db.bolts.find(b=>code(b.表名)===code(from+'）'))?.表名;
   if(to)suggestions.push({grade,field,from,to});
  }
  return {pipe:pipe.size,bolt:bolt.size,issues,suggestions};
 }
 T.resetFit=(p,id)=>{for(const cat of ['GSK','BLT','NUT'])if(p.formal)delete p.formal[id+':'+cat]};
 T.demoV2=()=>{
  const demo=T.isPublicDemo;
  const p=newProject('管段与配套教学演示',demo?'patched':'installed','observed');
  p.sample=true;p.no='DEMO-02';p.designer='演示';
  const [main,quick,branch]=sampleGrades(demo);
  const rows=[
   ['DEMO-A001-25-'+main+'-H','演示进液','教学槽一','演示盘一','12.5','1','1','11'],
   ['DEMO2-A002-25-'+main+'-H','演示回流','演示盘一','教学槽一','8.2','1','1','1'],
   ['DEMO3-A003-20-'+quick,'演示快装','教学槽二','快装接口','6','0','2','3'],
   ['DEMO4-A004-32-'+main+'-C','演示冷液','冷源模型','演示盘二','5.8','0','1','0'],
   ['DEMO5-A005-25-'+branch,'演示支路','演示盘二','支路模型','3.5','1','2','0']];
  for(const [tag,medium,start,end,pipe,valve,elbow,flange]of rows){
   const [l]=T.insert(p,T.preview(p,tag));l.start=start;l.end=end;
   for(const it of l.items)it.qty={AGZ:pipe,BFM:valve,CWT:elbow,FFL:flange}[it.cat];
   p.media.push({物料代号:l.media,介质名称:medium});
   const valveName=l.grade===quick?'隔膜阀':l.grade===branch?'球阀':'截止阀';
   p.valves.push({物料代号:l.media,管道等级:l.grade,阀门名称:valveName,阀门型号:'演示-'+valveName,材料:'演示阀材',标准号:'演示阀规则'});
  }
  if(demo)p.thermal={hname:'演示保温层',cname:'演示保冷层',h1:'40',h2:'80',c1:'40',c2:'80',ht1:'27',ht2:'37',ht3:'47',ct1:'31',ct2:'41',ct3:'51'};
  T.initLibrary(p,'conditions');return p;
 };
 T.fitKey=(l,it,g)=>JSON.stringify([l.grade,l.dn,it.dn,it.grade,it.name,it.spec,it.pn,it.material,it.standard,g?.PN,g?.法兰名称,g?.螺栓螺母表,g?.垫片名称]);
 const rawTags={AGZ:'AGZ',BFM:'BFM',CWT:'CWT',DGJ:'DGJ',EQT:'EQT',FFL:'FFL',GSK:'GDP',BLT:'HLS',NUT:'ILM'};
 const internal=Object.fromEntries(Object.entries(rawTags).map(([k,v])=>[v,k]));
 const original=(cat)=>rawTags[cat]||cat;
 useCatalog({primary:pack,revision:patch});
 Object.defineProperties(T,{
  editions:{get:()=>catalog.names,enumerable:true},
  isPublicDemo:{get:()=>catalog.demo,enumerable:true},
  defaultPolicy:{get:()=>catalog.demo?'explicit':'observed',enumerable:true}
 });
 Object.assign(T,{useCatalog,edition,newProject,swapCopy,compareEditions,coverage,original,internal});
}
if(typeof module!=='undefined')module.exports=installEditions;
